<#
.SYNOPSIS
  Checks the Chocolatey package and the Scoop manifest without installing either.

.DESCRIPTION
  1. Scoop's schema accepts installer/scoop/rekey.json.
  2. PSScriptAnalyzer finds no warning or error in the Chocolatey scripts or the Scoop hooks.
  3. choco pack builds the package, when choco is on the PATH.
  4. The scripts decide right whether to start Rekey again after a Chocolatey upgrade, and
     whether to remove Start with Windows on a Scoop uninstall. They run against stand-ins
     for the registry and the process list, so nothing on this PC changes.

  It needs PSScriptAnalyzer: Install-PSResource PSScriptAnalyzer -Version 1.25.0.
  -ScoopSchema names Scoop's schema.json; without it, the script downloads Scoop 0.6.0's
  and checks its hash.

.EXAMPLE
  pwsh installer/test-packages.ps1
#>
param([string]$ScoopSchema = "")

$ErrorActionPreference = "Stop"
$failures = 0
$scratch = Join-Path ([IO.Path]::GetTempPath()) "rekey-test-packages-$PID"
New-Item -ItemType Directory -Force $scratch | Out-Null

function Check([string]$what, [bool]$ok) {
  if ($ok) { Write-Host "PASS  $what" } else { Write-Host "FAIL  $what"; $script:failures++ }
}

$manifestPath = Join-Path $PSScriptRoot "scoop\rekey.json"
$manifest = Get-Content -Raw $manifestPath | ConvertFrom-Json
$toolsDir = Join-Path $PSScriptRoot "chocolatey\tools"

try {
  Write-Host "Scoop manifest"
  if (-not $ScoopSchema) {
    $ScoopSchema = Join-Path $scratch "scoop-schema.json"
    Invoke-WebRequest -UseBasicParsing -OutFile $ScoopSchema `
      "https://raw.githubusercontent.com/ScoopInstaller/Scoop/e6aa3b366bdee8ed138c1e0f7b85192ebdd35d0f/schema.json"
    if ((Get-FileHash $ScoopSchema).Hash -ne "64EC829C70758D3FBA2C8C168A5901A64408A6493EFDA25F172B0FE4505CAAC0") {
      throw "Scoop's schema.json doesn't match its hash"
    }
  }
  Check "Scoop's schema accepts rekey.json" (Test-Json -Json (Get-Content -Raw $manifestPath) -SchemaFile $ScoopSchema)

  Write-Host "`nPSScriptAnalyzer"
  $hooks = foreach ($hook in "pre_install", "pre_uninstall") {
    $file = Join-Path $scratch "scoop-$hook.ps1"
    Set-Content $file ($manifest.$hook -join "`n")
    $file
  }
  # Package scripts talk to the person at the console, so Write-Host is what they need.
  $findings = @(Get-ChildItem $toolsDir -Filter *.ps1 | ForEach-Object FullName) + $hooks |
    ForEach-Object { Invoke-ScriptAnalyzer -Path $_ -Severity Warning, Error -ExcludeRule PSAvoidUsingWriteHost }
  $findings | ForEach-Object { Write-Host "  $(Split-Path -Leaf $_.ScriptPath):$($_.Line) $($_.RuleName): $($_.Message)" }
  Check "no warning or error in the Chocolatey scripts or the Scoop hooks" ($findings.Count -eq 0)

  if (Get-Command choco -ErrorAction SilentlyContinue) {
    Write-Host "`nchoco pack"
    $packOut = Join-Path $scratch "choco"
    choco pack (Join-Path $PSScriptRoot "chocolatey\rekey.nuspec") --outputdirectory $packOut --limit-output | Out-Host
    Check "choco pack builds the package" ($LASTEXITCODE -eq 0 -and (Get-ChildItem $packOut -Filter rekey.*.nupkg))
  } else {
    Write-Host "`nchoco isn't on the PATH, so choco pack is skipped"
  }

  # Stand-ins for the commands the scripts read and change state with. A function hides a
  # cmdlet of the same name from every script this one runs. They find their state by
  # dynamic scope, under a name the scripts don't use.
  $me = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
  $packageTestState = @{
    Session = [Diagnostics.Process]::GetCurrentProcess().SessionId
    Processes = @(); ProcessReads = 0; DesktopSid = $me; RunValue = $null; Removed = @()
  }
  function Get-CimInstance([string]$ClassName, [string]$Filter) {
    if ($Filter -like "*'explorer.exe'*") {
      return [pscustomobject]@{ Name = "explorer.exe"; SessionId = $packageTestState.Session }
    }
    # The process list as it was before anything quit, then empty once it has.
    if ($packageTestState.ProcessReads++ -eq 0) { return $packageTestState.Processes }
  }
  function Invoke-CimMethod($InputObject, [string]$MethodName) { [pscustomobject]@{ Sid = $packageTestState.DesktopSid } }
  function Get-ItemProperty([string]$LiteralPath, [string]$Name, $ErrorAction) {
    if ($LiteralPath -like "*\CurrentVersion\Run" -and $packageTestState.RunValue) {
      [pscustomobject]@{ rekey = $packageTestState.RunValue }
    }
  }
  function Remove-ItemProperty([string]$LiteralPath, [string]$Name, $ErrorAction) {
    $packageTestState.Removed += "$LiteralPath|$Name"
  }
  function Stop-Process([int64]$Id, [switch]$Force, $ErrorAction) { }
  foreach ($name in "Get-CimInstance", "Invoke-CimMethod", "Get-ItemProperty", "Remove-ItemProperty", "Stop-Process") {
    if ((Get-Command $name).CommandType -ne "Function") { throw "the stand-in for $name doesn't hide the cmdlet" }
  }

  Write-Host "`nChocolatey: start Rekey again after an upgrade"
  $flag = Join-Path $scratch "chocolatey-rekey-restart.txt"
  $exe = Join-Path $toolsDir "rekey\rekey.exe"
  # No such process, so the quit step's WM_CLOSE reaches no window.
  function Fake-Process([int]$sessionId, [string]$arguments) {
    [pscustomobject]@{ ProcessId = 4294967291; SessionId = $sessionId; ExecutablePath = $exe; CommandLine = "`"$exe`"$arguments" }
  }
  $session = $packageTestState.Session
  $cases = @(
    @{ What = "a daemon in this session"; Processes = @(Fake-Process $session ""); Want = "True" },
    @{ What = "a daemon in another session"; Processes = @(Fake-Process ($session + 1) ""); Want = "False" },
    @{ What = "the settings window alone"; Processes = @(Fake-Process $session " settings"); Want = "False" },
    @{ What = "nothing running"; Processes = @(); Want = "False" }
  )
  $temp = $env:TEMP, $env:TMP
  try {
    # GetTempPath reads TMP, then TEMP.
    $env:TMP = $env:TEMP = $scratch
    foreach ($case in $cases) {
      $packageTestState.Processes = $case.Processes
      $packageTestState.ProcessReads = 0
      & (Join-Path $toolsDir "chocolateybeforemodify.ps1") 6>$null
      $got = (Get-Content -Raw $flag).Trim()
      Check "with $($case.What), it restarts: $($case.Want)" ($got -eq $case.Want)
    }
  } finally {
    $env:TEMP, $env:TMP = $temp
  }

  Write-Host "`nScoop: remove Start with Windows on uninstall"
  $packageTestState.Processes = @()
  $appDir = Join-Path $scratch "scoop\apps\rekey"
  $hookText = $manifest.pre_uninstall -join "`r`n"
  # Scoop runs the hook from scoop-uninstall.ps1 or scoop-update.ps1, with $dir set.
  foreach ($command in "uninstall", "update") {
    Set-Content (Join-Path $scratch "scoop-$command.ps1") @'
param($hook, $dir)
Invoke-Command ([scriptblock]::Create($hook))
'@
  }
  $runKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
  $current = "`"$appDir\current\rekey.exe`""
  $cases = @(
    @{ What = "scoop uninstall removes a Run value that starts this app"; Command = "uninstall"; Value = $current; Removed = $true },
    @{ What = "it also removes one without quotes, in a version folder"; Command = "uninstall"; Value = "$appDir\1.0.0\rekey.exe"; Removed = $true },
    @{ What = "scoop update keeps the Run value"; Command = "update"; Value = $current; Removed = $false },
    @{ What = "scoop uninstall keeps a Run value that starts another copy"; Command = "uninstall"; Value = "`"C:\Other\rekey.exe`""; Removed = $false },
    @{ What = "scoop uninstall keeps it when another account is at the desktop"; Command = "uninstall"; Value = $current; Removed = $false; Desktop = "S-1-5-21-0-0-0-1001" }
  )
  foreach ($case in $cases) {
    $packageTestState.RunValue = $case.Value
    $packageTestState.Removed = @()
    $packageTestState.ProcessReads = 0
    $packageTestState.DesktopSid = if ($case.Desktop) { $case.Desktop } else { $me }
    & (Join-Path $scratch "scoop-$($case.Command).ps1") $hookText (Join-Path $appDir "1.0.0") 6>$null
    $removed = $packageTestState.Removed
    Check $case.What (($removed -contains "$runKey|rekey") -eq $case.Removed -and $removed.Count -in 0, 2)
  }
} finally {
  Remove-Item -Recurse -Force $scratch -ErrorAction SilentlyContinue
}

if ($failures -gt 0) { Write-Host "$failures check(s) failed"; exit 1 }
Write-Host "All package checks passed"
