$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$WarningPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

function Get-VisiblePackage {
    $titles = @{}
    foreach ($app in Get-StartApps) {
        $family = ([string]$app.AppID).Split('!')[0]
        if ($titles.ContainsKey($family)) { $titles[$family] = $null }
        else { $titles[$family] = $app.Name }
    }
    foreach ($p in Get-AppxPackage -PackageTypeFilter Main) {
        $family = $p.PackageFamilyName
        if (!$titles.ContainsKey($family)) { continue }
        $title = $titles[$family]
        $allowed = $title -and $p.Status -eq 'Ok' -and
            $p.SignatureKind -in @('Store','Enterprise','Developer') -and
            $false -eq $p.NonRemovable -and $false -eq $p.IsDevelopmentMode -and
            $false -eq $p.IsFramework -and $false -eq $p.IsResourcePackage -and
            $false -eq $p.IsBundle
        if (!$title) { $title = $p.Name }
        $mode = if ($allowed) { 'allow' } else { 'deny' }
        $fields = $p.PackageFullName,$title,$p.Publisher,$p.SignatureKind,$mode
        $line = ($fields | ForEach-Object { [string]$_ -replace '[\r\n\t]', ' ' }) -join [char]9
        [PSCustomObject]@{ Id=$p.PackageFullName; Family=$family; Allowed=$allowed; Line=$line }
    }
}

function Read-Inventory {
    Get-VisiblePackage | ForEach-Object { $_.Line }
    'TM-END'
}

function Remove-ReviewedPackage {
    $apps = @(Get-VisiblePackage)
    $found = @($apps | Where-Object { $_.Id -ceq $env:TM_REVIEWED_PACKAGE })
    if ($found.Count -ne 1 -or !$found[0].Allowed) { throw 'Registration changed' }
    $item = $found[0]
    if (@($apps | Where-Object { $_.Family -eq $item.Family }).Count -ne 1) { throw 'Ambiguous package' }
    Remove-AppxPackage -Package $item.Id -ErrorAction Stop
    if (@(Get-AppxPackage -PackageTypeFilter Main | Where-Object { $_.PackageFamilyName -eq $item.Family }).Count) {
        throw 'Package still registered'
    }
    'TM-REMOVED'
}
