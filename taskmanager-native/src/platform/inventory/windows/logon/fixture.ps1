# Only in-memory data and a synthetic Windows identity.
$who = [pscustomobject]@{Name='PC\Morgan'; User=[pscustomobject]@{Value='S-1-5-21-777'}}
$principal = [pscustomobject]@{UserId=$who.User.Value; LogonType=3; RunLevel=0}
$trigger = [pscustomobject]@{Type=9; UserId=$who.Name; Enabled=$true}
$action = [pscustomobject]@{Type=0; Path='C:\Program Files\Sync.exe'}
$definition = [pscustomobject]@{
    Principal=$principal; Settings=[pscustomobject]@{Hidden=$false}
    Triggers=@($trigger); Actions=@($action)
}
$job = [pscustomobject]@{
    Path='\Studio\Cloud Sync'; Definition=$definition; Enabled=$true; Xml='reviewed'
}
function Assert-Excluded {
    if ($null -ne (Read-LogonTask $job $who)) { throw 'Unexpected editable task' }
}
$definition.Actions=@($action,$action)
Assert-Excluded
$definition.Actions=@($action)
$action.Type=5
Assert-Excluded
$action.Type=0
$trigger.Enabled=$false
Assert-Excluded
$trigger.Enabled=$true
$principal.LogonType=5
Assert-Excluded
$principal.LogonType=3
$principal.RunLevel=1
Assert-Excluded
$principal.RunLevel=0
$principal.UserId='PC\Another'
Assert-Excluded
$principal.UserId=$who.Name
$trigger.UserId=''
Assert-Excluded
$trigger.UserId=$who.Name
$trigger.Type=2
Assert-Excluded
$trigger.Type=9
$definition.Triggers=@($trigger,$trigger)
Assert-Excluded
$definition.Triggers=@($trigger)
$definition.Settings.Hidden=$true
Assert-Excluded
$definition.Settings.Hidden=$false
$job.Path='\Microsoft\Windows\System'
Assert-Excluded
$job.Path='\Studio\Cloud Sync'
$before=Read-LogonTask $job $who
if (!$before) {throw 'Missing task'}
$job.Xml='changed'
try { Set-LogonState $job $who $before.Path $before.Revision $false } catch {}
if (!$job.Enabled) { throw 'Stale review accepted' }
$job.Xml='reviewed'
Set-LogonState $job $who $before.Path $before.Revision $false
$after=Read-LogonTask $job $who
if ($job.Enabled -or $after.Revision -eq $before.Revision) {throw 'Missing update'}
$folder = [pscustomobject]@{Path='\Studio';Jobs=@($job)}
$folder | Add-Member ScriptMethod GetTasks { $this.Jobs }
$folder | Add-Member ScriptMethod GetFolders { @() }
$parent = [pscustomobject]@{Child=$folder}
$parent | Add-Member ScriptMethod GetTasks { @() }
$parent | Add-Member ScriptMethod GetFolders { @($this.Child) }
$root = $parent
$root | Add-Member ScriptMethod GetTask {
    if ($args[0] -cne $this.Child.Jobs[0].Path) {throw 'Wrong task path'}
    $this.Child.Jobs[0]
}
Read-Inventory
$env:TM_LOGON_PATH=$after.Path
$env:TM_LOGON_STATE='on'
$env:TM_LOGON_REVISION=$after.Revision
$result=Update-ReviewedTask
if ($result -cne 'TM-UPDATED') {throw 'Missing receipt'}
if (!$job.Enabled) {throw 'Failed to re-enable'}
