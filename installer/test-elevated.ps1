<#
.SYNOPSIS
  Starts test copies of Rekey as administrator and checks what each does: the plain
  rekey.exe, a sideloaded MSIX, and a Chocolatey install, upgrade, and uninstall. Asks for
  administrator rights once.

.DESCRIPTION
  Builds rekey.exe with the install-test feature, as the instance installtest-elevated-<pid>
  with its data in -Root, so nothing it starts talks to your own Rekey or another test
  run's. Then, in one elevated run:

  1. Starts rekey.exe elevated. With UAC on, it must start itself again through Explorer
     with --relaunched at medium integrity. With UAC off, it must run as it is, log the
     warning, and leave the elevated-warned marker once.
  2. Signs the MSIX with a throwaway certificate, trusts it, installs the package as
     "Rekey Install Test", starts it elevated, checks the same, and removes both.
  3. When Chocolatey is installed, installs a local "rekey" package whose portable ZIP comes
     from 127.0.0.1, upgrades it twice, and uninstalls it. It checks rekey.managed, that an
     upgrade starts Rekey again only when it ran, and what the uninstall removes. It skips
     this when a rekey package is already installed.

  Each test copy remaps no keys. Everything it made is removed at the end, also on failure,
  and the result is written to report.txt in -Root. Your own Rekey, its Run value, and its
  config stay untouched, and the script checks that at the end.

  Run it from a normal PowerShell: it shows one UAC prompt for the elevated part. Already
  elevated, as on a CI runner, it runs everything in place. -DryRun builds and prepares
  everything, then cleans up without elevating. -Expect Split or Only fails the run when
  the token isn't that kind, as a runner with UAC off checks.

  Needs cargo and pwsh 7. The MSIX needs makeappx.exe and signtool.exe from the Windows SDK,
  and is skipped without them.

.EXAMPLE
  pwsh installer/test-elevated.ps1
#>
param(
  [string]$Root = (Join-Path (Split-Path -Parent $PSScriptRoot) "target\elevatedtest"),
  [switch]$DryRun,
  [ValidateSet("", "Split", "Only")]
  [string]$Expect = "",
  # The run the UAC prompt started. Not for use by hand.
  [switch]$Elevated
)

. (Join-Path $PSScriptRoot "test-helpers.ps1")
# The elevated run takes the instance from plan.json.
if (-not $Elevated) { Use-TestInstance "installtest-elevated-$PID" }
$root = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Root)
$data = Join-Path $root "data"
$app = Join-Path $root "app"
$planFile = Join-Path $root "plan.json"
$reportFile = Join-Path $root "report.txt"
$msixName = "RekeyInstallTest"
$msixPublisher = "CN=Rekey Install Test"
$chocoLib = Join-Path $env:ProgramData "chocolatey\lib\rekey"
$chocoShortcut = Join-Path ([Environment]::GetFolderPath("CommonPrograms")) "Rekey.lnk"
$chocoFlag = Join-Path ([IO.Path]::GetTempPath()) "chocolatey-rekey-restart.txt"
$failures = 0

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class RekeyToken {
  [DllImport("kernel32", SetLastError = true)] static extern IntPtr OpenProcess(uint access, bool inherit, int pid);
  [DllImport("kernel32")] static extern bool CloseHandle(IntPtr h);
  [DllImport("advapi32", SetLastError = true)] static extern bool OpenProcessToken(IntPtr process, uint access, out IntPtr token);
  [DllImport("advapi32", SetLastError = true)] static extern bool GetTokenInformation(IntPtr token, int cls, IntPtr info, int length, out int needed);
  [DllImport("advapi32")] static extern IntPtr GetSidSubAuthority(IntPtr sid, uint index);
  [DllImport("advapi32")] static extern IntPtr GetSidSubAuthorityCount(IntPtr sid);
  [DllImport("kernel32", CharSet = CharSet.Unicode)] static extern int GetPackageFullName(IntPtr process, ref int length, StringBuilder name);

  static IntPtr Token(int pid, out IntPtr process) {
    process = OpenProcess(0x1000, false, pid);
    IntPtr token = IntPtr.Zero;
    if (process != IntPtr.Zero) OpenProcessToken(process, 0x0008, out token);
    return token;
  }

  static byte[] Info(IntPtr token, int cls) {
    int needed;
    GetTokenInformation(token, cls, IntPtr.Zero, 0, out needed);
    if (needed == 0) return null;
    var buffer = Marshal.AllocHGlobal(needed);
    try {
      if (!GetTokenInformation(token, cls, buffer, needed, out needed)) return null;
      var bytes = new byte[needed];
      Marshal.Copy(buffer, bytes, 0, needed);
      return bytes;
    } finally { Marshal.FreeHGlobal(buffer); }
  }

  // Not, Split, or Only, as rekey.exe's unelevate.rs names them; empty when unreadable.
  public static string Elevation(int pid) {
    IntPtr process;
    var token = Token(pid, out process);
    try {
      if (token == IntPtr.Zero) return "";
      var type = Info(token, 18);
      var elevation = Info(token, 20);
      if (type == null || elevation == null) return "";
      if (BitConverter.ToInt32(elevation, 0) == 0) return "Not";
      return BitConverter.ToInt32(type, 0) == 1 ? "Only" : "Split";
    } finally {
      if (token != IntPtr.Zero) CloseHandle(token);
      if (process != IntPtr.Zero) CloseHandle(process);
    }
  }

  // The integrity level's RID: 0x2000 medium, 0x3000 high; -1 when unreadable.
  public static int Integrity(int pid) {
    IntPtr process;
    var token = Token(pid, out process);
    try {
      if (token == IntPtr.Zero) return -1;
      int needed;
      GetTokenInformation(token, 25, IntPtr.Zero, 0, out needed);
      var buffer = Marshal.AllocHGlobal(needed);
      try {
        if (!GetTokenInformation(token, 25, buffer, needed, out needed)) return -1;
        var sid = Marshal.ReadIntPtr(buffer);
        var count = Marshal.ReadByte(GetSidSubAuthorityCount(sid));
        return Marshal.ReadInt32(GetSidSubAuthority(sid, (uint)(count - 1)));
      } finally { Marshal.FreeHGlobal(buffer); }
    } finally {
      if (token != IntPtr.Zero) CloseHandle(token);
      if (process != IntPtr.Zero) CloseHandle(process);
    }
  }

  // The process's package full name, or null for a process without package identity.
  public static string Package(int pid) {
    var process = OpenProcess(0x1000, false, pid);
    if (process == IntPtr.Zero) return null;
    try {
      int length = 0;
      GetPackageFullName(process, ref length, null);
      if (length == 0) return null;
      var name = new StringBuilder(length);
      return GetPackageFullName(process, ref length, name) == 0 ? name.ToString() : null;
    } finally { CloseHandle(process); }
  }
}
'@

$report = [Collections.Generic.List[string]]::new()
function Say([string]$line) { Write-Host $line; $report.Add($line) }
function Check([string]$what, [bool]$ok) {
  if ($ok) { Say "PASS  $what" } else { Say "FAIL  $what"; $script:failures++ }
}

function Process-Facts([int]$id) {
  $cim = Get-CimInstance Win32_Process -Filter "ProcessId = $id" -ErrorAction SilentlyContinue
  $parent = if ($cim) { Get-CimInstance Win32_Process -Filter "ProcessId = $($cim.ParentProcessId)" -ErrorAction SilentlyContinue }
  [pscustomobject]@{
    Id = $id
    CommandLine = $cim.CommandLine
    Path = $cim.ExecutablePath
    Parent = $parent.Name
    Elevation = [RekeyToken]::Elevation($id)
    Integrity = [RekeyToken]::Integrity($id)
    Package = [RekeyToken]::Package($id)
  }
}

function Log-Text() {
  (Get-ChildItem $data -Filter "rekey*.log" -ErrorAction SilentlyContinue | ForEach-Object { Get-Content -Raw $_.FullName }) -join "`n"
}

# The daemon of this run's instance, only when its rekey.exe is one this run installed or
# started, so a copy from another test can't pass for it.
function Get-TestDaemon() {
  $process = Get-WindowProcess $installTestDaemon
  if ($process -and ($process.Path -like "$root\*" -or $process.Path -like "$chocoLib\*" -or
      $process.Path -like "*\WindowsApps\$msixName*")) {
    return $process
  }
  return $null
}

# Every test rekey.exe that runs, wherever it was started from.
function Stop-TestCopies() {
  Stop-RekeyWindow $installTestDaemon 5 | Out-Null
  Get-CimInstance Win32_Process -Filter "Name = 'rekey.exe'" -ErrorAction SilentlyContinue |
    Where-Object { $_.ExecutablePath -like "$root\*" -or $_.ExecutablePath -like "$chocoLib\*" -or $_.ExecutablePath -like "*\WindowsApps\$msixName*" } |
    ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
}

# Waits for the installtest daemon that $start leads to, and checks how it runs for a token
# of kind $elevation: relaunched through Explorer for Split, as it is for Only. Returns the
# daemon's facts.
function Test-ElevatedStart([string]$what, [scriptblock]$start, [string]$elevation, [string]$package = "") {
  $before = Get-Date
  $starter = & $start
  $daemon = $null
  $found = Wait-Until { ($script:daemonProcess = Get-TestDaemon) -ne $null } 45
  Check "$what`: the daemon starts" $found
  if (-not $found) { return $null }
  $daemon = Process-Facts $script:daemonProcess.Id
  Say "      daemon: process $($daemon.Id), parent $($daemon.Parent), elevation $($daemon.Elevation), integrity 0x$('{0:X}' -f $daemon.Integrity), package $($daemon.Package)"
  Say "      command line: $($daemon.CommandLine)"
  if ($package) {
    Check "$what`: the daemon has the package's identity" ($daemon.Package -like "$package*")
  }
  if ($elevation -eq "Split") {
    Check "$what`: it starts again with --relaunched" ($daemon.CommandLine -match '\s--relaunched(\s|$)')
    Check "$what`: Explorer starts it" ($daemon.Parent -eq "explorer.exe")
    Check "$what`: it runs at medium integrity, not elevated" ($daemon.Integrity -eq 0x2000 -and $daemon.Elevation -eq "Not")
    if ($starter) {
      Check "$what`: the elevated copy exits with 0" ($starter.WaitForExit(20000) -and $starter.ExitCode -eq 0)
    }
  } elseif ($elevation -eq "Only") {
    if ($starter) { Check "$what`: it runs as the process that was started" ($daemon.Id -eq $starter.Id) }
    Check "$what`: it runs elevated" ($daemon.Elevation -eq "Only" -and $daemon.Integrity -ge 0x3000)
    Check "$what`: it logs that it runs as administrator" (Wait-Until { (Log-Text) -match "warning: running as administrator because Windows gave rekey no standard-user token" } 10)
    Check "$what`: it leaves the elevated-warned marker" (Test-Path (Join-Path $data "elevated-warned"))
  }
  Check "$what`: it logs its start as the $installTestInstance instance" (Wait-Until { (Log-Text) -match "started, instance $([regex]::Escape($installTestInstance))" } 10)
  Check "$what`: the hook installs" ((Log-Text) -match "hook installed")
  # The copy that asked Explorer holds the relaunch guard for 10 seconds, and an elevated start
  # meanwhile would refuse.
  Wait-Until { -not (Get-CimInstance Win32_Process -Filter "Name = 'rekey.exe'" | Where-Object { $_.ProcessId -ne $daemon.Id -and $_.ExecutablePath -eq $daemon.Path }) } 20 | Out-Null
  return $daemon
}

function Write-Environment() {
  $policy = Get-ItemProperty "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System" -ErrorAction SilentlyContinue
  $session = [Diagnostics.Process]::GetCurrentProcess().SessionId
  $explorer = @(Get-Process explorer -ErrorAction SilentlyContinue | Where-Object SessionId -EQ $session)
  Say "Environment"
  Say "      user $([Security.Principal.WindowsIdentity]::GetCurrent().Name), session $session, Explorer in this session: $($explorer.Count -gt 0)"
  Say "      EnableLUA $($policy.EnableLUA), ConsentPromptBehaviorAdmin $($policy.ConsentPromptBehaviorAdmin)"
  Say "      this process: elevation $([RekeyToken]::Elevation($PID)), integrity 0x$('{0:X}' -f [RekeyToken]::Integrity($PID))"
}

# Builds what the elevated run needs. Returns the plan it writes to plan.json.
function Prepare() {
  Reset-TestRoot $root
  Write-InertConfig $data
  $bins = Build-InstallTestRekey $root @("0.0.1") (Join-Path $repo "crates\rekey-update\tests\fixtures\test.pub") $data
  New-Item -ItemType Directory -Force $app | Out-Null
  Copy-Item "$($bins['0.0.1'])\*" $app
  $plan = [ordered]@{
    Instance = $installTestInstance; Exe = Join-Path $app "rekey.exe"; Msix = ""; Cer = ""; Thumbprint = ""; ChocoSource = ""
  }

  $sdk = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" -ErrorAction SilentlyContinue |
    Sort-Object FullName | Select-Object -Last 1
  if ($sdk) {
    $out = Join-Path $root "msix-out"
    & (Join-Path $PSScriptRoot "build.ps1") -Test -MsixOnly -Version "0.0.1" -Bin $app -OutDir $out `
      -MsixIdentity $msixName -MsixPublisher $msixPublisher -MsixDisplayName "Rekey Install Test" `
      -MsixPublisherName "Rekey Install Test" | Out-Host
    $cert = New-SelfSignedCertificate -Type Custom -KeyUsage DigitalSignature -Subject $msixPublisher `
      -FriendlyName "Rekey MSIX install test" -CertStoreLocation Cert:\CurrentUser\My `
      -TextExtension @("2.5.29.37={text}1.3.6.1.5.5.7.3.3", "2.5.29.19={text}") -NotAfter (Get-Date).AddDays(1)
    $plan.Thumbprint = $cert.Thumbprint
    $plan.Msix = Join-Path $out "RekeyInstallTest_0.0.1_x64.msix"
    $code = Invoke-Hidden -Capture $sdk.FullName @("sign", "/q", "/fd", "SHA256", "/sha1", $cert.Thumbprint, $plan.Msix)
    if ($code -ne 0) { throw "signtool couldn't sign the MSIX" }
    $plan.Cer = Join-Path $root "msix-test.cer"
    Export-Certificate -Cert $cert -FilePath $plan.Cer | Out-Null
    Remove-Item "Cert:\CurrentUser\My\$($cert.Thumbprint)"
  } else {
    Say "SKIP  the MSIX: no signtool.exe from the Windows SDK"
  }

  if (Get-Command choco -ErrorAction SilentlyContinue) {
    $www = Join-Path $root "www"
    $source = Join-Path $root "choco"
    New-Item -ItemType Directory -Force $www, $source | Out-Null
    foreach ($version in "0.0.1", "0.0.2", "0.0.3") {
      $stage = Join-Path $root "zip-$version\rekey"
      New-Item -ItemType Directory -Force $stage | Out-Null
      Copy-Item "$app\*", (Join-Path $repo "LICENSE") $stage
      $zip = Join-Path $www "Rekey_${version}_x64_portable.zip"
      Compress-Archive -Path $stage -DestinationPath $zip
      $package = Join-Path $root "choco-src-$version"
      Copy-Item -Recurse (Join-Path $PSScriptRoot "chocolatey") $package
      $nuspec = Join-Path $package "rekey.nuspec"
      [IO.File]::WriteAllText($nuspec, ((Get-Content -Raw $nuspec) -replace '<version>[^<]+</version>', "<version>$version</version>"))
      $install = Join-Path $package "tools\chocolateyinstall.ps1"
      $text = (Get-Content -Raw $install) -replace "\`$version = '[^']+'", "`$version = '$version'"
      $text = $text.Replace("https://github.com/uvw/rekey/releases/download/v`$version/", "__ORIGIN__/")
      $text = $text.Replace("'PORTABLE_ZIP_SHA256'", "'$((Get-FileHash $zip).Hash.ToLowerInvariant())'")
      if (-not $text.Contains("__ORIGIN__/Rekey_")) { throw "chocolateyinstall.ps1's download URL changed" }
      [IO.File]::WriteAllText($install, $text)
    }
    $plan.ChocoSource = $source
  } else {
    Say "SKIP  Chocolatey: choco isn't installed"
  }
  $plan | ConvertTo-Json | Set-Content $planFile
  return $plan
}

# Fills in the server's address and packs the Chocolatey packages.
function Pack-Choco($plan, [string]$origin) {
  foreach ($version in "0.0.1", "0.0.2", "0.0.3") {
    $package = Join-Path $root "choco-src-$version"
    $install = Join-Path $package "tools\chocolateyinstall.ps1"
    [IO.File]::WriteAllText($install, (Get-Content -Raw $install).Replace("__ORIGIN__", $origin))
    $code = Invoke-Hidden -Capture "choco" @("pack", (Join-Path $package "rekey.nuspec"), "--outputdirectory", $plan.ChocoSource, "--limit-output")
    if ($code -ne 0) { throw "choco pack $version failed" }
  }
}

function Choco([string[]]$arguments) {
  Invoke-Hidden -Capture "choco" ($arguments + @("--yes", "--no-progress", "--limit-output")) -seconds 300
}

function Test-Choco($plan, [string]$elevation) {
  Say "`nChocolatey"
  if ((& choco list --exact rekey --limit-output) -match '^rekey\|') {
    Say "SKIP  a rekey package is already installed, so the test leaves Chocolatey alone"
    return
  }
  if (Test-Path $chocoShortcut) {
    Say "SKIP  $chocoShortcut already exists, and the uninstall would delete it"
    return
  }
  $script:chocoInstalled = $true
  $exe = Join-Path $chocoLib "tools\rekey\rekey.exe"
  $desktop = [Diagnostics.Process]::GetCurrentProcess().SessionId -ne 0
  Check "choco install succeeds" ((Choco @("install", "rekey", "--version", "0.0.1", "--source", $plan.ChocoSource)) -eq 0)
  $marker = Join-Path (Split-Path $exe) "rekey.managed"
  Check "rekey.managed says chocolatey" ((Test-Path $marker) -and (Get-Content -Raw $marker) -eq "chocolatey")
  Check "rekey.exe gets no shim" ((Test-Path "$exe.ignore") -and -not (Test-Path (Join-Path $env:ChocolateyInstall "bin\rekey.exe")))
  Check "the Start menu shortcut is added for all users" (Test-Path $chocoShortcut)
  if (-not $desktop) {
    Check "with no desktop, the install starts no Rekey" (-not (Wait-Until { Get-TestDaemon } 10))
  } else {
    $first = Test-ElevatedStart "choco install" { $null } $elevation
    Check "choco install starts the package's rekey.exe" ($first -and $first.Path -eq $exe)

    Check "choco upgrade with Rekey running succeeds" ((Choco @("upgrade", "rekey", "--version", "0.0.2", "--source", $plan.ChocoSource)) -eq 0)
    Check "the upgrade quits the running Rekey" ($first -and -not (Get-Process -Id $first.Id -ErrorAction SilentlyContinue))
    $second = Test-ElevatedStart "choco upgrade" { $null } $elevation
    Check "the upgrade starts Rekey again" ($second -and $second.Id -ne $first.Id -and $second.Path -eq $exe)
    Check "the upgrade removes the restart flag" (-not (Test-Path $chocoFlag))

    Stop-RekeyWindow $installTestDaemon | Out-Null
    Check "choco upgrade with Rekey quit succeeds" ((Choco @("upgrade", "rekey", "--version", "0.0.3", "--source", $plan.ChocoSource)) -eq 0)
    Check "the upgrade leaves a Rekey that wasn't running stopped" (-not (Wait-Until { Get-TestDaemon } 10))
    Test-ElevatedStart "a start for the uninstall" { Start-Process -FilePath $exe -WorkingDirectory (Split-Path $exe) } $elevation | Out-Null
  }

  # A runner has no Rekey of its own, so the test can own the Run value there.
  $runValue = (Get-ItemProperty $runKey -Name rekey -ErrorAction SilentlyContinue).rekey
  $setRun = -not $runValue -and -not (Test-Path (Join-Path $env:LOCALAPPDATA "Programs\Rekey"))
  if ($setRun) {
    if (-not (Test-Path $runKey)) {
      New-Item -Force $runKey | Out-Null
      $script:runKeyMade = $true
    }
    Set-ItemProperty $runKey -Name rekey -Value "`"$exe`""
    $script:runValueSet = $true
  }
  $running = Get-TestDaemon
  Check "choco uninstall succeeds" ((Choco @("uninstall", "rekey")) -eq 0)
  if ($running) { Check "the uninstall quits Rekey" (-not (Get-Process -Id $running.Id -ErrorAction SilentlyContinue)) }
  Check "the uninstall removes the package's files" (-not (Test-Path $chocoLib))
  Check "the uninstall removes the shortcut" (-not (Test-Path $chocoShortcut))
  Check "the uninstall leaves no restart flag" (-not (Test-Path $chocoFlag))
  Check "the uninstall keeps Rekey's data" (Test-Path (Join-Path $data "config.toml"))
  if ($setRun) {
    $explorerHere = Get-Process explorer -ErrorAction SilentlyContinue | Where-Object SessionId -EQ ([Diagnostics.Process]::GetCurrentProcess().SessionId)
    $gone = $null -eq (Get-ItemProperty $runKey -Name rekey -ErrorAction SilentlyContinue).rekey
    if ($explorerHere) {
      Check "the uninstall removes a Run value that starts the package's rekey.exe" $gone
    } else {
      Check "with no desktop in this session, the uninstall keeps the Run value" (-not $gone)
    }
  } else {
    Say "      your own rekey Run value is there, so the Run value removal isn't tested here"
  }
  $script:chocoInstalled = $false
}

function Test-Msix($plan, [string]$elevation) {
  Say "`nMSIX"
  Import-Certificate -FilePath $plan.Cer -CertStoreLocation Cert:\LocalMachine\TrustedPeople | Out-Null
  $script:certTrusted = $true
  try {
    Add-AppxPackage -Path $plan.Msix
    $script:msixAdded = $true
    Check "the signed MSIX sideloads" $true
  } catch {
    Check "the signed MSIX sideloads: $($_.Exception.Message)" $false
    return
  }
  $package = Get-AppxPackage $msixName
  $family = $package.PackageFamilyName
  Say "      package $($package.PackageFullName) in $($package.InstallLocation)"
  # The Start menu's Run as administrator, then the exe by path for a shell that refuses.
  $daemon = Test-ElevatedStart "the MSIX started as administrator" {
    try {
      Start-Process "shell:AppsFolder\$family!Rekey" -Verb RunAs
      Say "      started shell:AppsFolder\$family!Rekey with Run as administrator"
    } catch {
      Say "      Run as administrator on the package failed ($($_.Exception.Message)); starting its rekey.exe by path"
      Start-Process (Join-Path $package.InstallLocation "rekey.exe")
    }
  } $elevation $msixName
  Stop-RekeyWindow $installTestDaemon | Out-Null
  Remove-AppxPackage $package.PackageFullName
  $script:msixAdded = $false
  Check "the MSIX removes" (-not (Get-AppxPackage $msixName))
}

# Everything that needs administrator rights, in one run.
function Invoke-ElevatedTests($plan) {
  Write-Environment
  $elevation = [RekeyToken]::Elevation($PID)
  if ($Expect) { Check "this process's token is $Expect" ($elevation -eq $Expect) }
  if ($elevation -eq "Not") { throw "the elevated run isn't elevated" }
  try {
    Say "`nrekey.exe started as administrator"
    $daemon = Test-ElevatedStart "rekey.exe" { $script:starter = Start-Process $plan.Exe -PassThru; $script:starter } $elevation
    Check "rekey.exe quits from its window" (Stop-RekeyWindow $installTestDaemon)
    if ($elevation -eq "Only") {
      $marker = Get-Item (Join-Path $data "elevated-warned") -ErrorAction SilentlyContinue
      $warnings = ([regex]::Matches((Log-Text), "running as administrator because Windows gave rekey no standard-user token")).Count
      Start-Process $plan.Exe
      Wait-Until { Get-TestDaemon } 45 | Out-Null
      Wait-Until { ([regex]::Matches((Log-Text), "running as administrator because Windows gave rekey no standard-user token")).Count -gt $warnings } 10 | Out-Null
      $again = Get-Item (Join-Path $data "elevated-warned") -ErrorAction SilentlyContinue
      Check "a second elevated start logs the warning again but keeps the marker it found" ($marker -and $again -and $again.LastWriteTimeUtc -eq $marker.LastWriteTimeUtc)
      Stop-RekeyWindow $installTestDaemon | Out-Null
    }
    if ($plan.Msix) { Test-Msix $plan $elevation }
    if ($plan.ChocoSource) { Test-Choco $plan $elevation }
  } finally {
    Stop-TestCopies
    if ($script:chocoInstalled) { Choco @("uninstall", "rekey", "--force") | Out-Null }
    if ($script:runValueSet) { Remove-ItemProperty $runKey -Name rekey -ErrorAction SilentlyContinue }
    if ($script:runKeyMade) { Remove-Item $runKey -ErrorAction SilentlyContinue }
    if ($script:msixAdded) { Get-AppxPackage $msixName | Remove-AppxPackage -ErrorAction SilentlyContinue }
    if ($script:certTrusted) {
      Get-ChildItem Cert:\LocalMachine\TrustedPeople | Where-Object Thumbprint -EQ $plan.Thumbprint | Remove-Item
    }
    Remove-Item -Force $chocoFlag -ErrorAction SilentlyContinue
    Check "no test copy is left running" (-not (Get-TestDaemon))
  }
}

if ($Elevated) {
  # The run the UAC prompt started: the plan and the server come from the run that asked.
  try {
    $plan = Get-Content -Raw $planFile | ConvertFrom-Json
    Use-TestInstance $plan.Instance
    Invoke-ElevatedTests $plan
  } catch {
    Check "the elevated run finishes: $($_.Exception.Message)" $false
  } finally {
    $report.Add("failures=$failures")
    Set-Content $reportFile $report
  }
  exit $(if ($failures -gt 0) { 1 } else { 0 })
}

$before = Get-OwnRekey
$server = $null
try {
  $plan = Prepare
  if ($plan.ChocoSource) {
    $server = [RekeyTestServer]::new((Join-Path $root "www"))
    Pack-Choco $plan "http://127.0.0.1:$($server.Port)"
  }
  $self = (Get-Command pwsh -CommandType Application | Select-Object -First 1).Source
  $arguments = @("-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "`"$PSCommandPath`"", "-Elevated", "-Root", "`"$root`"")
  if ($Expect) { $arguments += @("-Expect", $Expect) }
  if ($DryRun) {
    Write-Environment
    Say "`nDry run: everything is ready. The elevated run would be:"
    Say "      $self $($arguments -join ' ')"
  } elseif ([RekeyToken]::Elevation($PID) -ne "Not") {
    try {
      Invoke-ElevatedTests $plan
    } catch {
      Check "the elevated run finishes: $($_.Exception.Message)" $false
    }
  } else {
    Write-Host "`nAsking for administrator rights once, for the elevated part"
    Remove-Item $reportFile -ErrorAction SilentlyContinue
    $child = Start-Process $self -ArgumentList $arguments -Verb RunAs -WindowStyle Hidden -Wait -PassThru
    if (Test-Path $reportFile) {
      $lines = Get-Content $reportFile
      $lines | Where-Object { $_ -notmatch '^failures=' } | ForEach-Object { Write-Host $_; $report.Add($_) }
      $failures += [int](($lines | Where-Object { $_ -match '^failures=' }) -replace 'failures=', '')
    } else {
      Check "the elevated run writes its report (exit code $($child.ExitCode))" $false
    }
  }
} finally {
  if ($server) { $server.Stop() }
  Stop-TestCopies
  Get-ChildItem Cert:\CurrentUser\My | Where-Object FriendlyName -EQ "Rekey MSIX install test" | Remove-Item -ErrorAction SilentlyContinue
}

Check "your own Rekey, Run value, and config are untouched" ((Get-OwnRekey) -eq $before)
Set-Content $reportFile $report
Write-Host "Report: $reportFile"
if ($failures -gt 0) { Write-Host "$failures check(s) failed"; exit 1 }
Write-Host "All elevated checks passed"
