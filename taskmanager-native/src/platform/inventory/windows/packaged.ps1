# Keep desktop entries even when one current-user manifest cannot be read.
Get-CimInstance Win32_StartupCommand | ForEach-Object {
    WriteRow $_.Name $_.User $_.Command $_.Location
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
