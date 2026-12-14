# Read-only reference for CI. Walk from each namespaced task back to
# its application instead of querying the application's extension list.
$ErrorActionPreference = 'Stop'
$WarningPreference = 'SilentlyContinue'
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$start = @(Get-StartApps | ForEach-Object { ($_.AppID -split '!',2)[0] })
$packages = @(Get-AppxPackage -PackageTypeFilter Main)
$missing = 0
foreach ($pkg in $packages) {
    if ($start -contains $pkg.PackageFamilyName) { 'app' + [char]9 + $pkg.PackageFullName }
    try {
        $xml = Get-AppxPackageManifest -Package $pkg.PackageFullName
        if (!$xml.DocumentElement) { throw 'No document' }
    } catch { $missing++; continue }
    foreach ($schema in 'desktop/windows10','uap/windows10/5') {
        $ns = 'http://schemas.microsoft.com/appx/manifest/' + $schema
        foreach ($task in $xml.GetElementsByTagName('StartupTask', $ns)) {
            $ext = $task.ParentNode
            $app = $ext.ParentNode.ParentNode
            if ($ext.Category -ne 'windows.startupTask' -or $app.LocalName -ne 'Application') { continue }
            $key = $pkg.PackageFamilyName + '!' + $app.GetAttribute('Id')
            'task' + [char]9 + $key + ' · ' + $task.GetAttribute('TaskId')
        }
    }
}
$desktop = @(Get-CimInstance -ClassName Win32_StartupCommand).Count
'counts' + [char]9 + $packages.Count + [char]9 + $missing + [char]9 + $desktop
