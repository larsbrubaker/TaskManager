# Use one disposable signed desktop package. Never launch the packaged executable.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    $env:RUNNER_OS -ne 'Windows' -or $env:GITHUB_EVENT_NAME -ne 'push' -or $env:GITHUB_REF -ne 'refs/heads/main') {
    throw 'Requires a main push on a disposable GitHub-hosted Windows runner'
}

$nonce = [guid]::NewGuid().ToString('N')
$name = "TaskManager.CI.$nonce"
$title = "TaskManager CI $($nonce.Substring(0,8))"
$publisher = "CN=$name"
$root = Join-Path $env:RUNNER_TEMP $nonce
$src = Join-Path $root 'content'
$package = Join-Path $root 'fixture.msix'
$sdk = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" |
    Sort-Object FullName -Descending | Select-Object -First 1 -ExpandProperty DirectoryName
if (!$sdk -or (Get-AppxPackage -Name $name)) { throw 'Missing SDK or fixture identity already in use' }
New-Item -ItemType Directory -Path $src | Out-Null
$stub = Join-Path $root 'fixture.cs'
'class Fixture { static void Main() {} }' | Set-Content -LiteralPath $stub
& "$env:SystemRoot\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /target:winexe "/out:$src\fixture.exe" $stub
if ($LASTEXITCODE) { throw 'Fixture compilation failed' }
Add-Type -AssemblyName System.Drawing
$icon = [System.Drawing.Image]::FromFile((Resolve-Path 'assets/icon/taskmanager-1024.png').Path)
try {
    foreach ($edge in 44,50,150) {
        $image = [System.Drawing.Bitmap]::new($icon, $edge, $edge)
        try { $image.Save("$src\logo$edge.png", [System.Drawing.Imaging.ImageFormat]::Png) }
        finally { $image.Dispose() }
    }
} finally { $icon.Dispose() }

@"
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
         xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10"
         xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities"
         IgnorableNamespaces="uap rescap">
  <Identity Name="$name" Version="1.0.0.0" Publisher="$publisher" ProcessorArchitecture="x64"/>
  <Properties>
    <DisplayName>$title</DisplayName>
    <PublisherDisplayName>TaskManager CI</PublisherDisplayName>
    <Logo>logo50.png</Logo>
  </Properties>
  <Dependencies>
    <TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.17763.0" MaxVersionTested="10.0.26100.0"/>
  </Dependencies>
  <Resources><Resource Language="en-us"/></Resources>
  <Applications>
    <Application Id="Fixture" Executable="fixture.exe" EntryPoint="Windows.FullTrustApplication">
      <uap:VisualElements DisplayName="$title" Description="Disposable package review"
          Square150x150Logo="logo150.png" Square44x44Logo="logo44.png" BackgroundColor="transparent"/>
    </Application>
  </Applications>
  <Capabilities><rescap:Capability Name="runFullTrust"/></Capabilities>
</Package>
"@ | Set-Content -LiteralPath "$src\AppxManifest.xml" -Encoding utf8
& "$sdk\makeappx.exe" pack /d $src /p $package
if ($LASTEXITCODE) { throw 'Packaging failed' }

# Sign with a short-lived end-entity certificate. Destroy the non-exportable
# private key before trusting the public certificate on this ephemeral VM.
$signer = New-SelfSignedCertificate -Type Custom -Subject $publisher -KeyUsage DigitalSignature `
    -KeyExportPolicy NonExportable -CertStoreLocation Cert:\CurrentUser\My -NotAfter (Get-Date).AddHours(1) `
    -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3','2.5.29.19={text}')
$thumb = $signer.Thumbprint
$cer = Join-Path $root 'fixture.cer'
try {
    & "$sdk\signtool.exe" sign /fd SHA256 /sha1 $thumb $package
    if ($LASTEXITCODE) { throw 'Package signing failed' }
    Export-Certificate -Cert $signer -FilePath $cer | Out-Null
} finally {
    Remove-Item -LiteralPath "Cert:\CurrentUser\My\$thumb" -DeleteKey
}
$trust = "Cert:\LocalMachine\TrustedPeople\$thumb"
if (Test-Path -LiteralPath $trust) { throw 'Unexpected existing trust' }
try {
    Import-Certificate -FilePath $cer -CertStoreLocation Cert:\LocalMachine\TrustedPeople | Out-Null
    Add-AppxPackage -Path $package
    $app = @(Get-AppxPackage -Name $name)
    if ($app.Count -ne 1 -or $app[0].Publisher -cne $publisher -or $app[0].IsDevelopmentMode) {
        throw 'Unexpected package registration'
    }
    $family = $app[0].PackageFamilyName
    Write-Host "Verified unique package registration with signature $($app[0].SignatureKind)"
    $deadline = [datetime]::UtcNow.AddSeconds(45)
    while (!(Get-StartApps | Where-Object { $_.AppID -eq "$family!Fixture" -and $_.Name -eq $title })) {
        if ([datetime]::UtcNow -gt $deadline) { throw 'Fixture missing from Start' }
        Start-Sleep -Milliseconds 500
    }
    $env:TASKMANAGER_CI_MSIX = $nonce
    $env:TASKMANAGER_CI_MSIX_ID = $app[0].PackageFullName
    cargo test --offline -p taskmanager-native --bin taskmanager hosted_msix_review_and_removal -- --nocapture
    if ($LASTEXITCODE -or (Get-AppxPackage -Name $name)) { throw 'MSIX removal verification failed' }
    Write-Host 'Verified current-user package removal independently'
} finally {
    Remove-Item Env:TASKMANAGER_CI_MSIX,Env:TASKMANAGER_CI_MSIX_ID -ErrorAction SilentlyContinue
    try {
        Get-AppxPackage -Name $name | Where-Object { $_.Name -ceq $name -and $_.Publisher -ceq $publisher } |
            ForEach-Object { Remove-AppxPackage -Package $_.PackageFullName }
    } finally {
        if (Test-Path -LiteralPath $trust) { Remove-Item -LiteralPath $trust }
    }
}
