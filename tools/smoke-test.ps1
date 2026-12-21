<#
.SYNOPSIS
  Starts rekey.exe as a named instance with a scratch data folder and checks that it logs its
  start, installs its hook, opens the settings window, reloads its config, and quits.

.DESCRIPTION
  CI runs it on a debug build, and the release workflow on the portable ZIP's rekey.exe. The
  test copy remaps nothing, checks for no updates, and answers to its own instance name, so
  your own Rekey keeps running untouched. The settings window opens for a few seconds.

  The settings page counts as open once its title is the one the config's language gives,
  which takes WebView2, the page's script, and Rekey's answers to it. The title comes from
  WebView2's debugging port, which the script turns on for this one window.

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
$strings = Get-Content -Raw (Join-Path $repoRoot "crates/rekey-settings/src/i18n/de.json") | ConvertFrom-Json -AsHashtable
$title = $strings["page.title"]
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

# The settings page's title, or $null until the page is there.
function Get-PageTitle() {
  $port = Get-Content (Join-Path $data "WebView2.$instance/EBWebView/DevToolsActivePort") -ErrorAction SilentlyContinue |
    Select-Object -First 1
  if (-not $port) { return $null }
  try {
    $pages = Invoke-RestMethod "http://127.0.0.1:$port/json/list" -TimeoutSec 2
  } catch {
    return $null
  }
  ($pages | Where-Object url -Like "https://rekey.invalid/*").title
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

  $settings = Start-Rekey @("settings") @{
    REKEY_SETTINGS_DEVTOOLS = "1"
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=0"
  }
  Check "rekey.exe settings opens its window" (Wait-Until { (Get-WindowProcess $settingsClass).Id -eq $settings.Id } 15)
  Check "the settings page loads in the config's language" (Wait-Until { (Get-PageTitle) -eq $title } 30)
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
