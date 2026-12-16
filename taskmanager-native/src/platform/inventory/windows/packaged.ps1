# A failed CIM enumeration can still have streamed valid registrations.
$sid = $null
try { $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value } catch {}
$seenValues = @{}
$desktopPartial = $false
try {
    Get-CimInstance Win32_StartupCommand | ForEach-Object {
        # Only compare user accounts. A group or missing SID cannot
        # disambiguate a personal file. Never send the SID to the UI.
        $row = WriteRow $_.Name $_.User $_.Command $_.Location
        if ($sid -and $_.Location -in 'Startup','User Startup' -and
            $_.UserSID -match '^S-1-(5-21|12-1)(-\d+){4}$') {
            $scope = if ($_.UserSID -eq $sid) { 'current' } else { 'other' }
            $row + [char]9 + $scope
        } else { $row }
        if ($_.Location -match '\\Run(Once)?$') {
            $location = $_.Location -replace '^HKEY_CURRENT_USER\\','HKCU\' -replace '^HKEY_LOCAL_MACHINE\\','HKLM\' -replace '^HKEY_USERS\\','HKU\'
            $seenValues[$location + [char]0 + $_.Name] = $true
        }
    }
} catch {
    'TM-DESKTOP-PARTIAL'
    $desktopPartial = $true
}

# A successful CIM query can omit individual registrations. Keep CIM's
# display command when the same key and value name were already reported.
$registryPartial = $false
foreach ($kind in 'Run','RunOnce','Policies\Explorer\Run') {
    $run = "Microsoft\Windows\CurrentVersion\$kind"
    foreach ($root in 'HKCU\Software','HKLM\Software','HKLM\Software\WOW6432Node') {
        if ($kind -eq 'Policies\Explorer\Run' -and $root -like '*WOW6432Node') { continue }
        $location = "$root\$run"
        $personal = $root -like 'HKCU\*'
        $user = if ($personal) { [Environment]::UserName } else { '' }
        $key = $null
        try {
            $key = Get-Item -LiteralPath ($location.Insert(4, ':'))
            if (!$key) { continue }
            foreach ($name in $key.GetValueNames()) {
                if (!$name -or $seenValues[$location + [char]0 + $name]) { continue }
                if ($personal -and $sid -and $seenValues["HKU\$sid\Software\$run" + [char]0 + $name]) { continue }
                try {
                    $command = $key.GetValue($name, $null, 'DoNotExpandEnvironmentNames')
                    if ($command -is [string] -and $command.Trim()) {
                        WriteRow $name $user $command $location
                    }
                } catch { $registryPartial = $true }
            }
        } catch {
            if ($_.CategoryInfo.Category -ne 'ObjectNotFound') { $registryPartial = $true }
        } finally { if ($key -is [IDisposable]) { $key.Dispose() } }
    }
}
if ($registryPartial -and !$desktopPartial) { 'TM-REGISTRY-PARTIAL' }
# Keep directory metadata separate from resolved commands. The reader
# matches entries within each scope, even if the query stopped mid-folder.
'TM-FILES'
# A short account name alone cannot distinguish identical domain and local users.
try { 'TM-ACCOUNT' + [char]9 + [Environment]::UserDomainName + '\' + [Environment]::UserName } catch {}
$folderPartial = $false
foreach ($scope in 'Startup','CommonStartup') {
    try {
        $path = [Environment]::GetFolderPath($scope)
        if (!$path) { continue }
        $user = if ($scope -eq 'Startup') { [Environment]::UserName } else { '' }
        $location = if ($scope -eq 'Startup') { 'Startup' } else { 'Common Startup' }
        # Include hidden registrations but list only file metadata. Never resolve shortcuts or infer enabled state.
        Get-ChildItem -LiteralPath $path -File -Force | ForEach-Object {
            if ($_.Extension -in '.lnk','.exe','.bat','.cmd','.url','.website','.appref-ms','.vbs','.js','.wsf','.vbe','.jse','.wsh','.com') {
                WriteRow $_.Name $user $_.FullName $location
            }
        }
    } catch { $folderPartial = $true }
}
if ($folderPartial -and !$desktopPartial) { 'TM-FOLDER-PARTIAL' }
'TM-PACKAGES'
$partial = $false
try {
    $titles = @{}
    try {
        foreach ($app in Get-StartApps) { $titles[$app.AppID] = $app.Name }
    } catch { $titles = @{} }
    $schemas = @('http://schemas.microsoft.com/appx/manifest/desktop/windows10',
                 'http://schemas.microsoft.com/appx/manifest/uap/windows10/5')
    foreach ($pkg in Get-AppxPackage -PackageTypeFilter Main) {
        try {
            $doc = Get-AppxPackageManifest -Package $pkg.PackageFullName
            if (!$doc.DocumentElement) { throw 'Missing manifest' }
            foreach ($app in $doc.SelectNodes("/*[local-name()='Package']/*[local-name()='Applications']/*[local-name()='Application']")) {
                $id = $app.GetAttribute('Id')
                if (!$id -or !$pkg.PackageFamilyName) { $partial = $true; continue }
                $key = $pkg.PackageFamilyName + '!' + $id
                $extensions = $app.SelectNodes("./*[local-name()='Extensions']/*[local-name()='Extension' and @Category='windows.startupTask']")
                foreach ($ext in $extensions) {
                    if ($ext.NamespaceURI -notin $schemas) { continue }
                    $exe = $ext.GetAttribute('Executable')
                    if (!$exe) { $exe = $app.GetAttribute('Executable') }
                    foreach ($task in $ext.SelectNodes("./*[local-name()='StartupTask']")) {
                        if ($task.NamespaceURI -ne $ext.NamespaceURI) { continue }
                        $taskId = $task.GetAttribute('TaskId')
                        if (!$taskId) { $partial = $true; continue }
                        # A manifest default is not the user's current preference.
                        $title = $task.GetAttribute('DisplayName')
                        if (!$title -or $title -like 'ms-resource:*') { $title = $titles[$key] }
                        if (!$title) { $title = $pkg.Name }
                        if (!$title) { $title = $id }
                        WriteRow $title ([Environment]::UserName) $exe "$key · $taskId"
                    }
                }
            }
        } catch { $partial = $true }
    }
} catch { $partial = $true }
if ($partial) { 'TM-PARTIAL' } else { 'TM-END' }
