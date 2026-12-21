<#
.SYNOPSIS
  Runs the Windows App Certification Kit on the Microsoft Store package.

.DESCRIPTION
  Builds Rekey_<version>_x64.msix with the Store identity, as the release workflow does, from
  a release build of rekey.exe. Then runs appcert.exe on it, writes the report to -OutDir, and
  prints each test's result. Exits 1 when the kit's overall result isn't PASS, which a failed
  required test causes. A failed optional test only prints a warning, since the Store doesn't
  judge a package by those.

  Needs an elevated shell, makeappx.exe, and the App Certification Kit, which both come with
  the Windows SDK.

.EXAMPLE
  cargo build --release --locked -p rekey
  pwsh installer/wack.ps1
#>
param(
  [string]$OutDir = "target/wack",
  [string]$Bin = "target/release"
)

$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot
$OutDir = if ([IO.Path]::IsPathRooted($OutDir)) { $OutDir } else { Join-Path $repo $OutDir }

$appcert = Join-Path ${env:ProgramFiles(x86)} "Windows Kits\10\App Certification Kit\appcert.exe"
if (-not (Test-Path $appcert)) { throw "No appcert.exe; install the Windows SDK's App Certification Kit." }
$principal = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
  throw "The App Certification Kit needs an elevated shell."
}

Remove-Item -Recurse -Force $OutDir -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
& (Join-Path $PSScriptRoot "build.ps1") -MsixOnly -Bin $Bin -OutDir (Join-Path $OutDir "package") | Out-Host
$msix = Get-ChildItem (Join-Path $OutDir "package\Rekey_*_x64.msix") | Select-Object -First 1
if (-not $msix) { throw "build.ps1 made no MSIX" }

$report = Join-Path $OutDir "report.xml"
& $appcert reset | Out-Host
& $appcert test -appxpackagepath $msix.FullName -reportoutputpath $report | Out-Host
if (-not (Test-Path $report)) { throw "appcert.exe wrote no report (exit code $LASTEXITCODE)" }

[xml]$xml = Get-Content -Raw $report
$overall = $xml.REPORT.OVERALL_RESULT
Write-Host "`nWindows App Certification Kit $($xml.REPORT.VERSION) on $($msix.Name)"
foreach ($requirement in $xml.REPORT.REQUIREMENTS.REQUIREMENT) {
  foreach ($test in $requirement.TEST) {
    $result = "$($test.RESULT.'#cdata-section')$($test.RESULT.InnerText)".Trim()
    if (-not $result) { $result = "$($test.RESULT)".Trim() }
    $optional = $test.OPTIONAL -eq "TRUE"
    $name = if ($optional) { "$($test.NAME) (optional)" } else { $test.NAME }
    Write-Host ("{0,-14}{1}" -f $result, $name)
    if ($result -notin @("PASS", "NOT RUN", "NOTRUN", "SKIP")) {
      foreach ($message in $test.MESSAGES.MESSAGE) {
        $text = "$($message.TEXT)$($message.InnerText)".Trim()
        if ($text) { Write-Host "              $text" }
      }
      if ($optional) { Write-Host "::warning::WACK optional test: $($test.NAME): $result" }
    }
  }
}
Write-Host "`nOverall result: $overall"
if ($overall -ne "PASS") {
  Write-Host "::error::The Windows App Certification Kit's overall result is $overall"
  exit 1
}
