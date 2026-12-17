# Read existing scheduled logon tasks and verify a reviewed state change.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.Encoding]::UTF8

function Read-LogonTask($job, $who, [switch]$Inventory) {
    $path = [string]$job.Path
    if (!$path -or $path -match '^\\Microsoft(\\|$)') { return }
    $definition = $job.Definition
    $principal = $definition.Principal
    $owners = @($who.Name, $who.User.Value)
    # Interactive token, least privilege, one enabled logon trigger and one
    # executable. Never change a shared, hidden or multi-purpose task.
    if ($false -ne $definition.Settings.Hidden -or
        3 -ne $principal.LogonType -or 0 -ne $principal.RunLevel -or
        !$principal.UserId -or $principal.UserId -notin $owners) { return }
    $triggers = @($definition.Triggers)
    $actions = @($definition.Actions)
    if (!$Inventory -and ($actions.Count -ne 1 -or $triggers.Count -ne 1)) { return }
    if (!$actions.Count) { return }
    foreach ($action in $actions) {
        if (0 -ne $action.Type -or [string]::IsNullOrWhiteSpace($action.Path) -or
            $action.Path -match '[\x00-\x1f]') { return }
    }
    $match = $false
    $anySignIn = $false
    foreach ($trigger in $triggers) {
        if (9 -ne $trigger.Type -or $true -ne $trigger.Enabled) { continue }
        if ($trigger.UserId -and $trigger.UserId -in $owners) { $match = $true }
        # An explicitly empty LogonTrigger.UserId means any sign-in.
        # Keep the current account principal above and never issue a switch.
        if ($Inventory -and $trigger.PSObject.Properties['UserId'] -and
            [string]::IsNullOrEmpty($trigger.UserId)) { $anySignIn = $true }
    }
    if (!$match -and !$anySignIn) { return }
    $enabled = $job.Enabled
    $xml = $job.Xml
    if ($enabled -isnot [bool] -or !$xml) { return }
    # The fingerprint covers arguments, conditions and triggers. Only the
    # executable path leaves this process, never the XML or arguments.
    $fields = @($path, $who.Name, $actions[0].Path, [int]$enabled)
    if ($fields -match '[\x00-\x1f]') { return }
    # Shared triggers and multi-program tasks never receive a revision.
    if ($anySignIn -or $triggers.Count -gt 1 -or $actions.Count -gt 1) {
        $scope = if ($anySignIn) { 'any-sign-in' } else { 'triggers' }
        $token = "$scope=$($triggers.Count)"
        if ($actions.Count -gt 1) { $token = "programs=$($actions.Count),$token" }
        $fields += @($token)
        for ($i = 1; $i -lt $actions.Count; $i++) { $fields += @($actions[$i].Path) }
        return [pscustomobject]@{Line=($fields -join [char]9)}
    }
    $inputText = ($fields + @($who.User.Value, $xml)) -join [char]0
    $hash = [Security.Cryptography.SHA256]::Create()
    try {
        $bytes = $hash.ComputeHash([Text.Encoding]::UTF8.GetBytes($inputText))
        $revision = [BitConverter]::ToString($bytes).Replace('-','')
    } finally { $hash.Dispose() }
    [pscustomobject]@{Path=$path; Revision=$revision; Enabled=$enabled
        Line=(($fields + @($revision)) -join [char]9)}
}

function Set-LogonState($job, $who, $path, $revision, [bool]$desired) {
    $item = Read-LogonTask $job $who
    if (!$item -or $item.Path -cne $path -or $item.Revision -cne $revision -or
        $item.Enabled -eq $desired) { throw 'Task changed' }
    $job.Enabled = $desired
}

function Read-LogonFolder($folder, $who) {
    foreach ($job in $folder.GetTasks(0)) {
        try {
            $item = Read-LogonTask $job $who -Inventory
            if ($item) { $item.Line }
        } catch { $script:partial = $true }
    }
    foreach ($child in $folder.GetFolders(0)) {
        if ($child.Path -eq '\Microsoft') { continue }
        try { Read-LogonFolder $child $who }
        catch { $script:partial = $true }
    }
}

function Read-Inventory {
    # COM errors can be wrapped by PowerShell. A failed child read
    # makes this a lower bound, while a failed root read still aborts.
    $script:partial = $false
    Read-LogonFolder $root $who
    if ($script:partial) { 'TM-PARTIAL' } else { 'TM-END' }
}
function Update-ReviewedTask {
    if ($env:TM_LOGON_STATE -cnotin @('on', 'off')) { throw 'Missing state' }
    $path = $env:TM_LOGON_PATH
    $job = $root.GetTask($path)
    Set-LogonState $job $who $path $env:TM_LOGON_REVISION ($env:TM_LOGON_STATE -ceq 'on')
    'TM-UPDATED'
}
