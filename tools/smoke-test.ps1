<#
.SYNOPSIS
  Starts rekey.exe as a named instance with a scratch data folder and checks that it logs its
  start, installs its hook, opens the settings window, reloads its config, and quits.

.DESCRIPTION
  CI runs it on a debug build, and the release workflow on the portable ZIP's rekey.exe. The
  test copy remaps nothing, checks for no updates, and answers to its own instance name, so
  your own Rekey keeps running untouched. The settings window opens for a few seconds.

  The settings page counts as open once the window shows it, as the live check judges from
  a capture, and UI Automation finds a section's name in the config's language. That takes
  WebView2, the page's script, and Rekey's answers to it. WebView2 ignores its WEBVIEW2_*
  variables in an elevated process, as on a runner, so the script can't use its debugging
  port.

  It presses no keys. cargo run -p rekey-e2e checks those.

.EXAMPLE
  cargo build --locked -p rekey
  pwsh tools/smoke-test.ps1
#>
param([string]$Exe = "target/debug/rekey.exe")

$repoRoot = Split-Path -Parent $PSScriptRoot
. (Join-Path $repoRoot "installer/test-helpers.ps1")
if (-not [IO.Path]::IsPathRooted($Exe)) { $Exe = Join-Path $repoRoot $Exe }
$Exe = (Resolve-Path $Exe).Path

# With UAC on, an elevated rekey.exe has Explorer start it again without this script's
# environment, which would reach your own Rekey. A runner's token has nothing to go back to.
$me = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
if (-not $env:GITHUB_ACTIONS -and $me.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
  throw "Run this from a PowerShell without administrator rights."
}

$instance = "smoke-$PID"
$daemonClass = "rekey.daemon.$instance"
$settingsClass = "rekey.settings.$instance"
$data = Join-Path ([IO.Path]::GetTempPath()) "rekey-$instance"
$config = Join-Path $data "config.toml"
$log = Join-Path $data "rekey.log"
# The page shows this once its script has the strings for the config's language. The HTML
# has the English one.
$strings = Get-Content -Raw (Join-Path $repoRoot "crates/rekey-settings/src/i18n/de.json") | ConvertFrom-Json -AsHashtable
$section = $strings["nav.shortcuts"]
$failures = 0

function Check([string]$what, [bool]$ok) {
  if ($ok) { Write-Host "PASS  $what" } else { Write-Host "FAIL  $what"; $script:failures++ }
}

function Start-Rekey([string[]]$arguments = @(), [hashtable]$environment = @{}) {
  $info = [Diagnostics.ProcessStartInfo]::new($Exe)
  foreach ($argument in $arguments) { $info.ArgumentList.Add($argument) }
  $info.UseShellExecute = $false
  $info.Environment["REKEY_INSTANCE"] = $instance
  $info.Environment["REKEY_DATA_DIR"] = $data
  foreach ($name in "REKEY_TRACE", "REKEY_E2E_TYPED_TAG") { $info.Environment.Remove($name) | Out-Null }
  foreach ($name in $environment.Keys) { $info.Environment[$name] = $environment[$name] }
  [Diagnostics.Process]::Start($info)
}

function Test-Log([string]$pattern, [int]$seconds = 10) {
  Wait-Until { (Get-Content -Raw $log -ErrorAction SilentlyContinue) -match $pattern } $seconds
}

Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -Namespace RekeySmoke -Name Capture -MemberDefinition @'
[DllImport("user32")] static extern bool GetClientRect(IntPtr hwnd, out RECT rect);
[DllImport("user32")] static extern bool PrintWindow(IntPtr hwnd, IntPtr dc, uint flags);
[DllImport("gdi32")] static extern IntPtr CreateCompatibleDC(IntPtr dc);
[DllImport("gdi32")] static extern IntPtr CreateDIBSection(IntPtr dc, ref BITMAPINFOHEADER info, uint usage, out IntPtr bits, IntPtr section, uint offset);
[DllImport("gdi32")] static extern IntPtr SelectObject(IntPtr dc, IntPtr obj);
[DllImport("gdi32")] static extern bool DeleteObject(IntPtr obj);
[DllImport("gdi32")] static extern bool DeleteDC(IntPtr dc);
struct RECT { public int Left, Top, Right, Bottom; }
struct BITMAPINFOHEADER {
  public uint Size; public int Width, Height; public ushort Planes, BitCount;
  public uint Compression, SizeImage; public int XPels, YPels; public uint ClrUsed, ClrImportant;
}

// How many colors the window's client area shows, up to 1000, or -1 when it can't be drawn.
// PW_CLIENTONLY | PW_RENDERFULLCONTENT takes in WebView2's composited content.
public static int Colors(IntPtr hwnd) {
  RECT rect;
  if (!GetClientRect(hwnd, out rect) || rect.Right <= 0 || rect.Bottom <= 0) return -1;
  var info = new BITMAPINFOHEADER { Size = 40, Width = rect.Right, Height = -rect.Bottom, Planes = 1, BitCount = 32 };
  var dc = CreateCompatibleDC(IntPtr.Zero);
  IntPtr bits;
  var bitmap = CreateDIBSection(dc, ref info, 0, out bits, IntPtr.Zero, 0);
  try {
    if (bitmap == IntPtr.Zero) return -1;
    var old = SelectObject(dc, bitmap);
    var drawn = PrintWindow(hwnd, dc, 3);
    SelectObject(dc, old);
    if (!drawn) return -1;
    var pixels = new int[rect.Right * rect.Bottom];
    Marshal.Copy(bits, pixels, 0, pixels.Length);
    var seen = new System.Collections.Generic.HashSet<int>();
    for (var i = 0; i < pixels.Length && seen.Count < 1000; i += 7) seen.Add(pixels[i] & 0xFFFFFF);
    return seen.Count;
  } finally {
    if (bitmap != IntPtr.Zero) DeleteObject(bitmap);
    DeleteDC(dc);
  }
}
'@

function Get-Window([string]$class) { [RekeyTest.Win]::FindWindowW($class, [NullString]::Value) }

# Whether UI Automation finds an element named $name in the window.
function Find-Text([string]$class, [string]$name) {
  $hwnd = Get-Window $class
  if ($hwnd -eq [IntPtr]::Zero) { return $false }
  $window = [Windows.Automation.AutomationElement]::FromHandle($hwnd)
  $named = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty, $name)
  $null -ne $window.FindFirst([Windows.Automation.TreeScope]::Descendants, $named)
}

# What this run started that still runs: the two rekey.exe processes, any helper they started,
# and WebView2's processes, which name the data folder.
function Get-Leftovers() {
  $ids = @($daemon, $settings | Where-Object { $_ } | ForEach-Object Id)
  Get-CimInstance Win32_Process -Filter "Name = 'rekey.exe' OR Name = 'msedgewebview2.exe'" |
    Where-Object {
      ($_.Name -eq "rekey.exe" -and ($_.ProcessId -in $ids -or $_.ParentProcessId -in $ids)) -or
      ($_.CommandLine -and $_.CommandLine.Contains("rekey-$instance"))
    }
}

$daemon = $settings = $null
$clock = [Diagnostics.Stopwatch]::StartNew()
try {
  Write-InertConfig $data
  Add-Content $config "`n[ui]`nlanguage = `"de`"" -Encoding utf8NoBOM
  # Stands for a user who has seen the warning a runner's token brings, whose message box
  # would wait for an answer.
  New-Item -ItemType File (Join-Path $data "elevated-warned") | Out-Null

  $daemon = Start-Rekey
  Check "rekey.exe logs its start as the $instance instance" (Test-Log "rekey \S+ started, instance $instance" 30)
  Check "the keyboard hook installs" (Test-Log "hook installed")
  Check "its window is up" (Wait-Until { (Get-WindowProcess $daemonClass).Id -eq $daemon.Id } 10)

  $settings = Start-Rekey @("settings")
  Check "rekey.exe settings opens its window" (Wait-Until { (Get-WindowProcess $settingsClass).Id -eq $settings.Id } 15)
  # The window's background is one color until the page draws. A page brings dozens.
  Check "the settings page draws" (Wait-Until { [RekeySmoke.Capture]::Colors((Get-Window $settingsClass)) -ge 16 } 30)
  Check "the settings page loads in the config's language" (Wait-Until { Find-Text $settingsClass $section } 15)
  Check "the settings window quits with 0 when closed" ((Stop-RekeyWindow $settingsClass) -and $settings.HasExited -and $settings.ExitCode -eq 0)

  $good = Get-Content -Raw $config
  Set-Content $config "not a config" -Encoding utf8NoBOM
  Check "a broken config edit keeps the last good config" (Test-Log "keeping the last good config")
  Set-Content $config $good.Replace('"de"', '"en"') -Encoding utf8NoBOM
  Check "a config edit is picked up" (Test-Log "config reloaded")

  Check "rekey.exe quits with 0 when closed" ((Stop-RekeyWindow $daemonClass) -and $daemon.HasExited -and $daemon.ExitCode -eq 0)
  Check "it removes the hook and logs its stop" ((Test-Log "hook removed") -and (Test-Log "stopped\s*$"))
  Check "no process is left" (Wait-Until { -not (Get-Leftovers) } 10)
} finally {
  if ($failures -gt 0) {
    foreach ($file in Get-ChildItem $data -Filter "rekey*.log" -ErrorAction SilentlyContinue) {
      Write-Host "`n$($file.Name)"
      Get-Content $file.FullName | Write-Host
    }
  }
  Get-Leftovers | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
  # WebView2 can hold its profile for a moment after its processes end.
  Wait-Until {
    Remove-Item -Recurse -Force $data -ErrorAction SilentlyContinue
    -not (Test-Path $data)
  } 5 | Out-Null
}

Write-Host ("Took {0:N1} seconds" -f $clock.Elapsed.TotalSeconds)
if ($failures -gt 0) { Write-Host "$failures check(s) failed"; exit 1 }
Write-Host "All smoke checks passed"
