# Read desktop registrations without using registry command lines. The
# native reader verifies the product with Windows Installer before review.
function WriteApplication($entry, $scope, $code) {
    $row = WriteRow $entry.DisplayName $entry.DisplayVersion $scope $entry.InstallLocation
    $meta = WriteRow $entry.Publisher $entry.EstimatedSize $code $entry.DisplayIcon
    $kind = if ($entry.WindowsInstaller -eq 1 -and -not $entry.NoRemove -and -not $entry.SystemComponent -and -not $entry.ParentKeyName) {'MSI'} else {'-'}
    $row + [char]9 + $meta + [char]9 + $kind
}
# Use the requested registry root. PSPath can contain a drive alias
# or a product name that happens to include a hive name.
Get-ItemProperty 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*','HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*' -ErrorAction SilentlyContinue | ForEach-Object {
    if ($_.DisplayName) { WriteApplication $_ 'Shared' $_.PSChildName }
}
$personal = @{}
Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*' -ErrorAction SilentlyContinue | ForEach-Object {
    $personal[$_.PSChildName] = $true
    if ($_.DisplayName) { WriteApplication $_ 'User' $_.PSChildName }
}

# Some per-user products have only Installer's own registration. Never
# replace a personal Uninstall key (including one that forbids removal).
# Preserve the source until the native reader checks for an Installer mirror.
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
if ($sid) {
    $path = "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\UserData\$sid\Products\*\InstallProperties"
    Get-ItemProperty $path -ErrorAction SilentlyContinue | Where-Object DisplayName | ForEach-Object {
        $packed = ($_.PSParentPath -split '\\')[-1]
        if ($packed -notmatch '^[0-9a-f]{32}$') { return }
        # Each pair has its nibbles swapped relative to the Windows GUID
        # byte array. Guid handles the mixed endianness of the first fields.
        $bytes = [byte[]]::new(16)
        for ($i = 0; $i -lt 16; $i++) {
            $bytes[$i] = [Convert]::ToByte(([string]$packed[2*$i+1] + $packed[2*$i]), 16)
        }
        $code = [guid]::new($bytes).ToString('B').ToUpperInvariant()
        if (!$personal[$code]) { WriteApplication $_ 'UserData' $code }
    }
}
'TM-END'
