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
$commands = @(Get-CimInstance -ClassName Win32_StartupCommand)
$desktop = $commands.Count
# Independently count registrations absent from CIM using read-only .NET handles.
if (!$fixture) {
    foreach ($folder in [Environment+SpecialFolder]::Startup,[Environment+SpecialFolder]::CommonStartup) {
        $labels = if ($folder -eq [Environment+SpecialFolder]::Startup) { 'Startup','User Startup' } else { 'Common Startup' }
        $reported = @($commands | Where-Object { ([string]$_.Location).Trim() -in $labels }).Count
        $listed = 0
        $path = [Environment]::GetFolderPath($folder)
        if (!$path) { continue }
        foreach ($file in [IO.Directory]::EnumerateFiles($path)) {
            if ([IO.Path]::GetExtension($file) -notin '.exe','.lnk','.bat','.cmd','.appref-ms','.url','.website','.js','.wsf','.vbs') { continue }
            if ([IO.File]::GetAttributes($file) -band ([IO.FileAttributes]::Hidden -bor [IO.FileAttributes]::System)) { continue }
            $listed++
        }
        # On a complete inventory the desktop rows cover at least the
        # visible files, with each resolved shortcut counted only once.
        $desktop += [Math]::Max(0, $listed - $reported)
    }
    $current = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    $provided = @{}
    foreach ($command in $commands) {
        $location = $command.Location -replace '^HKLM\\','HKEY_LOCAL_MACHINE\' -replace '^HKCU\\','HKEY_CURRENT_USER\' -replace '^HKU\\','HKEY_USERS\'
        $location = $location -replace "^HKEY_USERS\\$current\\",'HKEY_CURRENT_USER\'
        $provided[$location + [char]0 + $command.Name] = $true
    }
    foreach ($base in [Microsoft.Win32.Registry]::CurrentUser,[Microsoft.Win32.Registry]::LocalMachine) {
        foreach ($prefix in 'Software','Software\WOW6432Node') {
            if ($base.Name -eq 'HKEY_CURRENT_USER' -and $prefix -ne 'Software') { continue }
            foreach ($leaf in 'Run','RunOnce','Policies\Explorer\Run') {
                if ($leaf -eq 'Policies\Explorer\Run' -and $prefix -ne 'Software') { continue }
                $key = $base.OpenSubKey("$prefix\Microsoft\Windows\CurrentVersion\$leaf", $false)
                if (!$key) { continue }
                try {
                    foreach ($name in $key.GetValueNames()) {
                        if (!$name -or $provided[$key.Name + [char]0 + $name]) { continue }
                        $value = $key.GetValue($name, $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
                        if ($value -is [string] -and ![string]::IsNullOrWhiteSpace($value)) { $desktop++ }
                    }
                } finally { $key.Dispose() }
            }
        }
    }
}
'counts' + [char]9 + $packages.Count + [char]9 + $missing + [char]9 + $desktop
