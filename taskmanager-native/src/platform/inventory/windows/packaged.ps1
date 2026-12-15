# A failed CIM enumeration can still have streamed valid registrations.
# Don't mix raw files with CIM entries from the same Startup folder.
$seenFolders = @{}
try {
    Get-CimInstance Win32_StartupCommand | ForEach-Object {
        WriteRow $_.Name $_.User $_.Command $_.Location
        if ($_.Location -in 'Startup','User Startup') { $seenFolders['Startup'] = $true }
        if ($_.Location -eq 'Common Startup') { $seenFolders['CommonStartup'] = $true }
    }
} catch {
    'TM-DESKTOP-PARTIAL'
    foreach ($scope in 'Startup','CommonStartup') {
        if ($seenFolders[$scope]) { continue }
        try {
            $path = [Environment]::GetFolderPath($scope)
            if (!$path) { continue }
            $user = if ($scope -eq 'Startup') { [Environment]::UserName } else { '' }
            $location = if ($scope -eq 'Startup') { 'Startup' } else { 'Common Startup' }
            # List the file itself. Never resolve shortcuts or infer enabled state.
            Get-ChildItem -LiteralPath $path -File | ForEach-Object {
                if ($_.Extension -in '.lnk','.exe') {
                    WriteRow $_.Name $user $_.FullName $location
                }
            }
        } catch { continue }
    }
}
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
