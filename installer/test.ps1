<#
.SYNOPSIS
  Installs, updates, and uninstalls the test builds of setup.exe and the MSI in a scratch
  folder, and checks what each step leaves behind.

.DESCRIPTION
  Runs the "Rekey Install Test" builds from `installer/build.ps1 -Test`, which use their
  own names, so the user's own Rekey, its `rekey` Run value, and its files stay untouched.
  The script checks that at the end too. Nothing here starts rekey.exe: a stand-in
  process with the test instance's window class shows that both installers close a
  running Rekey.

  Builds the 0.0.1 and 0.0.2 test installers first, from target/release.

  -Root picks the scratch folder, %TEMP%\rekey-installtest by default. Point it at a
  folder antivirus skips, such as one under target, when it quarantines the test copies.
  A relative -Root is relative to the current folder. The script empties the folder
  first, so it refuses a folder that has files in it but no marker from an earlier run.

.EXAMPLE
  cargo build --release --locked -p rekey
  pwsh installer/test.ps1
  pwsh installer/test.ps1 -Root target/installtest
#>
param(
  [string]$Makensis = "",
  [string]$Root = (Join-Path $env:TEMP "rekey-installtest")
)

$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot
# Against PowerShell's current folder; [IO.Path]::GetFullPath uses the process's.
$root = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Root)
$rootMarker = Join-Path $root ".rekey-installtest"
$data = Join-Path $root "data"
$out = Join-Path $root "out"
$name = "Rekey Install Test"
# This run's own instance, so another test run's copies never answer to it.
$instance = "installtest-test-$PID"
$runValue = "rekey.$instance"
$runKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
$uninstallKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$name"
$installKey = "HKCU:\Software\$name"
$shortcut = Join-Path ([Environment]::GetFolderPath("Programs")) "$name.lnk"
$failures = 0

function Check([string]$what, [bool]$ok) {
  if ($ok) { Write-Host "PASS  $what" } else { Write-Host "FAIL  $what"; $script:failures++ }
}

function Run-Value([string]$value) {
  (Get-ItemProperty $runKey -Name $value -ErrorAction SilentlyContinue).$value
}

# What the user's own Rekey has, to compare at the end.
function Snapshot() {
  $real = Join-Path $env:LOCALAPPDATA "Programs\Rekey\rekey.exe"
  $config = Join-Path $env:APPDATA "rekey\config.toml"
  [pscustomobject]@{
    Run = Run-Value "rekey"
    Uninstall = (Get-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Rekey" -ErrorAction SilentlyContinue).DisplayVersion
    Exe = if (Test-Path $real) { (Get-Item $real).LastWriteTimeUtc } else { $null }
    Config = if (Test-Path $config) { (Get-FileHash $config).Hash } else { $null }
  } | ConvertTo-Json -Compress
}

# A hidden window of the test instance's daemon class that quits on WM_CLOSE, run by
# $exe, so an installer can close it the way it closes Rekey.
$fakeSource = @'
using System;
using System.Runtime.InteropServices;
public static class FakeRekey {
  delegate IntPtr WndProc(IntPtr h, uint m, IntPtr w, IntPtr l);
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  struct WNDCLASS {
    public uint style; public WndProc proc; public int clsExtra; public int wndExtra;
    public IntPtr instance; public IntPtr icon; public IntPtr cursor; public IntPtr background;
    public string menu; public string name;
  }
  [StructLayout(LayoutKind.Sequential)]
  struct MSG { public IntPtr h; public uint m; public IntPtr w; public IntPtr l; public uint t; public int x; public int y; }
  [DllImport("user32", CharSet = CharSet.Unicode)] static extern ushort RegisterClassW(ref WNDCLASS c);
  [DllImport("user32", CharSet = CharSet.Unicode)] static extern IntPtr CreateWindowExW(int ex, string cls, string title, int style, int x, int y, int w, int h, IntPtr parent, IntPtr menu, IntPtr inst, IntPtr p);
  [DllImport("user32")] static extern IntPtr DefWindowProcW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32")] static extern int GetMessageW(out MSG m, IntPtr h, uint a, uint b);
  [DllImport("user32")] static extern IntPtr DispatchMessageW(ref MSG m);
  [DllImport("user32")] static extern void PostQuitMessage(int c);
  [DllImport("kernel32", CharSet = CharSet.Unicode)] static extern IntPtr GetModuleHandleW(string name);
  static readonly WndProc proc = Proc;
  static IntPtr Proc(IntPtr h, uint m, IntPtr w, IntPtr l) {
    if (m == 2) PostQuitMessage(0);
    return DefWindowProcW(h, m, w, l);
  }
  public static void Run(string cls) {
    var wc = new WNDCLASS { proc = proc, instance = GetModuleHandleW(null), name = cls };
    RegisterClassW(ref wc);
    CreateWindowExW(0, cls, cls, 0, 0, 0, 0, 0, IntPtr.Zero, IntPtr.Zero, wc.instance, IntPtr.Zero);
    MSG msg;
    while (GetMessageW(out msg, IntPtr.Zero, 0, 0) > 0) DispatchMessageW(ref msg);
  }
}
'@

function Start-Fake([string]$exe) {
  $script = "Add-Type -TypeDefinition @'`n$fakeSource`n'@; [FakeRekey]::Run('rekey.daemon.$instance')"
  $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($script))
  $process = Start-Process -FilePath $exe -ArgumentList "-NoProfile", "-EncodedCommand", $encoded `
    -WindowStyle Hidden -PassThru
  for ($i = 0; $i -lt 60 -and [Win32.Find]::FindWindowW("rekey.daemon.$instance", [NullString]::Value) -eq [IntPtr]::Zero; $i++) {
    Start-Sleep -Milliseconds 250
  }
  return $process
}

Add-Type -Namespace Win32 -Name Find -MemberDefinition @'
[DllImport("user32", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string cls, string title);
'@

function Run([string]$exe, [string[]]$arguments) {
  (Start-Process -FilePath $exe -ArgumentList $arguments -Wait -PassThru).ExitCode
}

function Msi([string[]]$arguments) { Run "msiexec.exe" ($arguments + "/qn") }

if ((Test-Path $root) -and -not (Test-Path $rootMarker) -and (Get-ChildItem -Force $root | Select-Object -First 1)) {
  throw "$root has files this script didn't make, so it won't empty it. Pick another -Root."
}
$before = Snapshot
Remove-Item -Recurse -Force $root -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Path $data, $out | Out-Null
New-Item -ItemType File -Path $rootMarker | Out-Null
foreach ($version in "0.0.1", "0.0.2") {
  & (Join-Path $PSScriptRoot "build.ps1") -Test -Version $version -OutDir $out -Makensis $Makensis `
    -DataDir $data -Instance $instance
}
$setup1 = Join-Path $out "RekeyInstallTest_0.0.1_x64-setup.exe"
$setup2 = Join-Path $out "RekeyInstallTest_0.0.2_x64-setup.exe"
$msi1 = Join-Path $out "RekeyInstallTest_0.0.1_x64.msi"
$msi2 = Join-Path $out "RekeyInstallTest_0.0.2_x64.msi"

try {
  Write-Host "`nsetup.exe"
  $dir = Join-Path $root "nsis"
  $exe = Join-Path $dir "rekey.exe"
  Check "installs silently" ((Run $setup1 "/S", "/AUTOSTART", "/D=$dir") -eq 0)
  foreach ($file in "rekey.exe", "WebView2Loader.dll", "LICENSE", "README.md", "third-party-notices.md", "uninstall.exe") {
    Check "installs $file" (Test-Path (Join-Path $dir $file))
  }
  $link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
  Check "the Start menu shortcut starts rekey.exe" ($link.TargetPath -eq $exe)
  $entry = Get-ItemProperty $uninstallKey -ErrorAction SilentlyContinue
  Check "the uninstall entry names version 0.0.1" ($entry.DisplayVersion -eq "0.0.1")
  Check "the uninstall entry has the install folder" ($entry.InstallLocation -eq $dir)
  Check "/AUTOSTART writes the quoted path as the Run value" ((Run-Value $runValue) -eq "`"$exe`"")
  $marker = Get-ItemProperty $installKey -ErrorAction SilentlyContinue
  Check "the updater's marker says setup and the folder" ($marker.InstallKind -eq "setup" -and $marker.InstallDir -eq $dir)

  Check "updates silently" ((Run $setup2 "/S") -eq 0)
  $entry = Get-ItemProperty $uninstallKey
  Check "the update stays in the same folder" ($entry.InstallLocation -eq $dir)
  Check "the update changes the version to 0.0.2" ($entry.DisplayVersion -eq "0.0.2")
  Check "the update keeps the Run value" ((Run-Value $runValue) -eq "`"$exe`"")

  Check "the MSI refuses to install over it" ((Msi "/i", $msi1) -ne 0)

  Set-Content (Join-Path $data "config.toml") "# test"
  $fake = Start-Fake "pwsh.exe"
  # _?= runs the uninstaller in place, so Start-Process waits for it.
  Check "uninstalls silently" ((Run (Join-Path $dir "uninstall.exe") "/S", "_?=$dir") -eq 0)
  Check "the uninstaller quits a running Rekey" $fake.WaitForExit(5000)
  Check "the uninstaller removes rekey.exe" (-not (Test-Path $exe))
  Check "the uninstaller removes the shortcut" (-not (Test-Path $shortcut))
  Check "the uninstaller removes the uninstall entry" (-not (Test-Path $uninstallKey))
  Check "the uninstaller removes the updater's marker" (-not (Test-Path $installKey))
  Check "the uninstaller removes its Run value" ($null -eq (Run-Value $runValue))
  Check "the uninstaller keeps the data by default" (Test-Path (Join-Path $data "config.toml"))
  Remove-Item -Recurse -Force $dir

  Run $setup2 "/S", "/D=$dir" | Out-Null
  $other = "`"C:\Somewhere else\rekey.exe`""
  Set-ItemProperty $runKey -Name $runValue -Value $other
  Check "uninstalls with /DELETEDATA" ((Run (Join-Path $dir "uninstall.exe") "/S", "/DELETEDATA", "_?=$dir") -eq 0)
  Check "/DELETEDATA deletes the data folder" (-not (Test-Path $data))
  Check "the uninstaller keeps a Run value that starts another copy" ((Run-Value $runValue) -eq $other)
  Remove-ItemProperty $runKey -Name $runValue
  Remove-Item -Recurse -Force $dir

  Write-Host "`nMSI"
  $dir = Join-Path $root "msi"
  $exe = Join-Path $dir "rekey-installtest.exe"
  Check "installs silently" ((Msi "/i", $msi1, "INSTALLFOLDER=$dir\") -eq 0)
  foreach ($file in "rekey-installtest.exe", "WebView2Loader.dll", "LICENSE", "README.md", "third-party-notices.md") {
    Check "installs $file" (Test-Path (Join-Path $dir $file))
  }
  $link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
  Check "the Start menu shortcut starts the exe" ($link.TargetPath -eq $exe)
  $marker = Get-ItemProperty $installKey -ErrorAction SilentlyContinue
  Check "the updater's marker says msi and the folder" ($marker.InstallKind -eq "msi" -and $marker.InstallDir -eq "$dir\")
  Check "setup.exe refuses to install over it" ((Run $setup1 "/S", "/D=$(Join-Path $root 'other')") -ne 0)

  Set-ItemProperty $runKey -Name $runValue -Value "`"$exe`""
  $fakeExe = Join-Path $root "fake\rekey-installtest.exe"
  New-Item -ItemType Directory -Force (Split-Path $fakeExe) | Out-Null
  Copy-Item "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" $fakeExe
  $fake = Start-Fake $fakeExe
  Check "updates silently" ((Msi "/i", $msi2) -eq 0)
  Check "the update quits a running Rekey" $fake.WaitForExit(5000)
  Check "the update stays in the same folder" (Test-Path $exe)
  $installer = New-Object -ComObject WindowsInstaller.Installer
  $products = $installer.RelatedProducts("{AAA2D207-E9C0-4505-A359-B83E2CFD8E9A}")
  Check "one version is installed after the update" ($products.Count -eq 1)
  Check "the update keeps the Run value" ((Run-Value $runValue) -eq "`"$exe`"")

  Check "uninstalls silently" ((Msi "/x", $msi2) -eq 0)
  Check "the uninstall removes the folder" (-not (Test-Path $dir))
  Check "the uninstall removes the shortcut" (-not (Test-Path $shortcut))
  Check "the uninstall removes its Run value" ($null -eq (Run-Value $runValue))
  Check "the uninstall removes the updater's marker" (-not (Test-Path $installKey))
}
finally {
  Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$root\*" } | Stop-Process -Force
  foreach ($msi in $msi2, $msi1) { Msi "/x", $msi | Out-Null }
  Remove-ItemProperty $runKey -Name $runValue -ErrorAction SilentlyContinue
  Remove-Item -Recurse -Force $uninstallKey, $shortcut -ErrorAction SilentlyContinue
}

Check "the user's own Rekey, Run value, and config are untouched" ((Snapshot) -eq $before)
if ($failures -gt 0) { Write-Host "$failures check(s) failed"; exit 1 }
Write-Host "All installer checks passed"
