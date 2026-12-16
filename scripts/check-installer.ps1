# Hosted Windows runner only. Build a unique MSI containing one
# disposable registry marker. The desktop app launches its own normal /x command.
param([ValidateSet('Shared', 'User')][string]$Scope = 'Shared')
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows') {
    throw 'Requires a disposable GitHub-hosted Windows runner'
}

# Obtain the exact executable so we can verify the parent PID of each
# Installer client. Never send keystrokes or search the desktop by title.
$artifacts = cargo test --offline --no-run -p taskmanager-native --bin taskmanager --message-format=json
if ($LASTEXITCODE) { throw 'Could not locate the native test binary' }
$tests = @($artifacts | ForEach-Object { $_ | ConvertFrom-Json } |
    Where-Object { $_.executable -and $_.profile.test -and $_.target.name -eq 'taskmanager' })
if ($tests.Count -ne 1) { throw 'Expected one native test binary' }

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class InstallerPrompt {
    [DllImport("msi.dll", CharSet=CharSet.Unicode)]
    public static extern int MsiQueryProductState(string product);

    [DllImport("msi.dll", CharSet=CharSet.Unicode)]
    private static extern int MsiEnumProductsEx(string product, string sid, uint contexts, uint index,
        IntPtr code, out uint context, IntPtr userSid, IntPtr length);

    public static uint Context(string product) {
        uint context;
        int result = MsiEnumProductsEx(product, null, 7, 0, IntPtr.Zero, out context, IntPtr.Zero, IntPtr.Zero);
        if (result != 0) throw new InvalidOperationException("Could not enumerate fixture: " + result);
        return context;
    }

    private delegate bool Visit(IntPtr hwnd, IntPtr context);
    [DllImport("user32.dll")] private static extern bool EnumWindows(Visit visit, IntPtr context);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] private static extern bool IsWindowEnabled(IntPtr hwnd);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    private static extern int GetClassName(IntPtr hwnd, StringBuilder text, int count);
    [DllImport("user32.dll")] private static extern bool EnumChildWindows(IntPtr parent, Visit visit, IntPtr context);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    private static extern IntPtr SendMessageTimeout(IntPtr h, uint msg, IntPtr count, StringBuilder value, uint flags, uint timeout, out IntPtr result);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    private static extern bool PostMessage(IntPtr hwnd, uint message, IntPtr w, IntPtr l);

    private static readonly System.Collections.Generic.HashSet<string> seen = new System.Collections.Generic.HashSet<string>();
    private static string Describe(IntPtr h, uint client, out string label) {
        label = "";
        uint pid;
        var name = new StringBuilder(64);
        if (GetWindowThreadProcessId(h, out pid) == 0 || pid != client || !IsWindowVisible(h)
            || GetClassName(h, name, name.Capacity) == 0) return "";
        var text = new StringBuilder(256);
        IntPtr result;
        // WM_GETTEXT reads controls owned by the verified client process.
        SendMessageTimeout(h, 13, (IntPtr)text.Capacity, text, 2, 250, out result);
        label = text.ToString().Replace("&", "").Trim();
        string description = name + " [" + label + "]";
        if (seen.Add(description)) Console.WriteLine("Installer control: " + description);
        return name.ToString();
    }

    public static bool Answer(uint client, bool accept) {
        bool sent = false;
        EnumWindows((dialog, unused) => {
            string title;
            if (Describe(dialog, client, out title) == "" || !IsWindowEnabled(dialog)) return true;
            bool prompt = false;
            var buttons = new System.Collections.Generic.Dictionary<string, IntPtr>();
            EnumChildWindows(dialog, (child, unusedChild) => {
                string label;
                string kind = Describe(child, client, out label);
                if (label.IndexOf("uninstall this product", StringComparison.OrdinalIgnoreCase) >= 0
                    || label.IndexOf("remove this product", StringComparison.OrdinalIgnoreCase) >= 0) prompt = true;
                if ((kind == "Button" || kind == "MsiPushButton") && IsWindowEnabled(child))
                    buttons[label] = child;
                return true;
            }, IntPtr.Zero);
            if (!prompt || buttons.Count != 2) return true;
            string answer;
            if (buttons.ContainsKey("Yes") && buttons.ContainsKey("No")) answer = accept ? "Yes" : "No";
            else if (buttons.ContainsKey("OK") && buttons.ContainsKey("Cancel")) answer = accept ? "OK" : "Cancel";
            else return true;
            sent = PostMessage(buttons[answer], 0x00F5, IntPtr.Zero, IntPtr.Zero); // BM_CLICK
            return !sent;
        }, IntPtr.Zero);
        return sent;
    }
}
'@

$code = [guid]::NewGuid().ToString('B').ToUpperInvariant()
$nonce = $code.Trim('{}')
$name = "TaskManager CI $nonce"
$root = Join-Path $env:RUNNER_TEMP $nonce
$hive = if ($Scope -eq 'User') { 'HKCU' } else { 'HKLM' }
$install = if ($Scope -eq 'User') { 'InstallScope="perUser" InstallPrivileges="limited"' } else { 'InstallScope="perMachine"' }
$marker = "${hive}:\Software\TaskManagerCI-$nonce"
$msi = Join-Path $env:SystemRoot 'System32\msiexec.exe'
$wix = if ($env:WIX) { Join-Path $env:WIX 'bin' } else {
    Join-Path ${env:ProgramFiles(x86)} 'WiX Toolset v3.14\bin'
}
if ((Test-Path -LiteralPath $marker) -or ([InstallerPrompt]::MsiQueryProductState($code) -eq 5)) {
    throw 'Fixture already exists'
}
New-Item -ItemType Directory -Path $root | Out-Null
$package = Join-Path $root 'fixture.msi'
$installed = $false
try {
    $source = Join-Path $root 'fixture.wxs'
    @"
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
  <Product Id="$code" UpgradeCode="$([guid]::NewGuid())" Name="$name" Manufacturer="TaskManager CI" Version="1.0.0" Language="1033">
    <Package InstallerVersion="500" Compressed="yes" $install/>
    <MediaTemplate EmbedCab="yes"/>
    <Directory Id="TARGETDIR" Name="SourceDir">
      <Component Id="Marker" Win64="yes" Guid="$([guid]::NewGuid())">
        <RegistryValue Root="$hive" Key="Software\TaskManagerCI-$nonce" Name="Fixture"
                       Type="string" Value="$code" KeyPath="yes"/>
      </Component>
    </Directory>
    <Feature Id="Fixture" Title="Fixture" Level="1"><ComponentRef Id="Marker"/></Feature>
  </Product>
</Wix>
"@ | Set-Content -LiteralPath $source -Encoding utf8
    $obj = Join-Path $root 'fixture.wixobj'
    & (Join-Path $wix 'candle.exe') -arch x64 -nologo -out $obj $source
    if ($LASTEXITCODE) { throw 'Fixture compilation failed' }
    & (Join-Path $wix 'light.exe') -nologo -out $package $obj
    if ($LASTEXITCODE) { throw 'Fixture linking failed' }
    # Request the intended context explicitly even under the runner's admin account.
    $properties = if ($Scope -eq 'User') { 'ALLUSERS=2 MSIINSTALLPERUSER=1' } else { 'ALLUSERS=1' }
    $setup = Start-Process $msi -Wait -PassThru -ArgumentList "/i `"$package`" /qn /norestart $properties"
    if ($setup.ExitCode) { throw "Fixture installation failed: $($setup.ExitCode)" }
    $installed = $true
    function Assert-Fixture {
        if ((Get-ItemPropertyValue -LiteralPath $marker -Name Fixture) -ne $code -or
            [InstallerPrompt]::MsiQueryProductState($code) -ne 5) {
            throw 'Fixture identity mismatch'
        }
    }
    Assert-Fixture
    $registration = "${hive}:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$code"
    $context = [InstallerPrompt]::Context($code)
    $uninstall = "Software\Microsoft\Windows\CurrentVersion\Uninstall\$code"
    $packed = -join ([guid]::Parse($code).ToByteArray() | ForEach-Object { $_.ToString('X2')[1,0] -join '' })
    $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    $personal = "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\UserData\$sid\Products\$packed\InstallProperties"
    Write-Host "Fixture context $context, HKLM $(Test-Path -LiteralPath HKLM:\$uninstall), HKCU $(Test-Path -LiteralPath HKCU:\$uninstall), personal InstallProperties $(Test-Path -LiteralPath $personal)"
    foreach ($location in @("HKLM:\$uninstall", "HKCU:\$uninstall", $personal)) {
        if (Test-Path -LiteralPath $location) {
            $record = Get-ItemProperty -LiteralPath $location
            Write-Host "Fixture metadata matches name $($record.DisplayName -eq $name), publisher $($record.Publisher -eq 'TaskManager CI'), version $($record.DisplayVersion -eq '1.0.0'), installer $($record.WindowsInstaller -eq 1), restricted $([bool]($record.NoRemove -or $record.SystemComponent -or $record.ParentKeyName))"
        }
    }
    if (($Scope -eq 'User' -and $context -notin 1,2) -or ($Scope -eq 'Shared' -and $context -ne 4)) {
        throw "Installer created the wrong context for $Scope"
    }
    # Some personal installations are visible only via InstallProperties.
    # The native test requires an exact Installer context match in either case.
    if ($Scope -eq 'Shared' -or (Test-Path -LiteralPath $registration)) {
        $entry = Get-ItemProperty -LiteralPath $registration
        if ($entry.DisplayName -ne $name -or $entry.WindowsInstaller -ne 1 -or $entry.Publisher -ne 'TaskManager CI') {
            throw "Unexpected $Scope Windows Installer registration for the fixture"
        }
        Write-Host "Verified $hive Uninstall entry for the fixture"
    } else {
        Write-Host 'Checking per-user Installer registration without an HKCU Uninstall entry'
    }
    $env:TASKMANAGER_CI_SCOPE = $Scope
    $env:TASKMANAGER_CI_PRODUCT = $code
    $test = Start-Process $tests[0].executable -NoNewWindow -PassThru -ArgumentList 'hosted_interactive_installer --nocapture --test-threads=1'
    $answered = @{}
    $observed = @{}
    $deadline = [datetime]::UtcNow.AddSeconds(150)
    while (!$test.HasExited -and [datetime]::UtcNow -lt $deadline) {
        Start-Sleep -Milliseconds 150
        if ($answered.Count -ge 2) { continue }
        $filter = "Name='msiexec.exe' AND ParentProcessId=$($test.Id)"
        foreach ($client in Get-CimInstance Win32_Process -Filter $filter) {
            if ($answered.ContainsKey($client.ProcessId)) { continue }
            if ($client.ExecutablePath -ne $msi -or
                $client.CommandLine -notmatch (' /x ' + [regex]::Escape($code) + ' /norestart$')) {
                throw 'Unexpected Windows Installer client'
            }
            if (!$observed.ContainsKey($client.ProcessId)) {
                $observed[$client.ProcessId] = $true
                Write-Host 'Verified the test process launched the system installer for the disposable product'
            }
            Assert-Fixture
            $accept = $answered.Count -eq 1
            if ([InstallerPrompt]::Answer($client.ProcessId, $accept)) {
                $answered[$client.ProcessId] = $true
                Write-Host "Answered fixture removal prompt. Accepted = $accept"
            }
        }
    }
    if (!$test.HasExited) { throw 'Timed out waiting for the fixture review' }
    if ($test.ExitCode -ne 0 -or $answered.Count -ne 2) { throw 'Expected cancellation followed by removal' }
    if (([InstallerPrompt]::MsiQueryProductState($code) -eq 5) -or
        (Test-Path -LiteralPath $registration) -or
        (Get-ItemProperty -LiteralPath $marker -Name Fixture -ErrorAction SilentlyContinue)) {
        throw 'Installer left the fixture registered or the marker present'
    }
    $installed = $false
    Write-Host 'Verified fixture removal and refreshed Installed Apps'
} finally {
    Remove-Item Env:TASKMANAGER_CI_SCOPE -ErrorAction SilentlyContinue
    Remove-Item Env:TASKMANAGER_CI_PRODUCT -ErrorAction SilentlyContinue
    if ($installed -and ([InstallerPrompt]::MsiQueryProductState($code) -eq 5)) {
        Assert-Fixture
        Start-Process $msi -Wait -ArgumentList "/x $code /qn /norestart"
    }
    # The hosted runner discards its temporary directory after the job.
}
