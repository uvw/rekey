<#
.SYNOPSIS
  Updates an installed Rekey to a newer version end to end, from a fake release on
  127.0.0.1, with the setup program and with the MSI.

.DESCRIPTION
  Builds rekey.exe 0.0.1 and 0.0.2 with the install-test feature, as the instance
  installtest-update-<pid> with its data in -Root, trusting only a throwaway minisign key
  made for the run. Packs both as the "Rekey Install Test" installers from
  `installer/build.ps1 -Test`, signs 0.0.2's with the key, and serves them as GitHub would:
  the release JSON, the installers, their .minisig files, and checksums.txt.

  For each installer it installs 0.0.1, starts its daemon, runs `rekey.exe update install`,
  and checks that 0.0.2 replaced it and started again, and that update.json and the logs
  record the update. The test copies remap no keys while they run.

  Your own Rekey, its Run value, config, and files stay untouched, and the script checks
  that at the end. It needs no administrator rights, cargo, NSIS 3, and the WiX .NET tool
  6. It finds makensis, wix, and minisign, downloading minisign 2.0.1 when it's missing.

  -Root is the scratch folder, target\updatetest by default. The script empties it first,
  so it refuses a folder with files but no marker from an earlier run.

.EXAMPLE
  pwsh installer/test-update.ps1
#>
param(
  [string]$Makensis = "",
  [string]$Minisign = "",
  [string]$Root = (Join-Path (Split-Path -Parent $PSScriptRoot) "target\updatetest")
)

. (Join-Path $PSScriptRoot "test-helpers.ps1")
Use-TestInstance "installtest-update-$PID"
$root = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Root)
$data = Join-Path $root "data"
$out = Join-Path $root "out"
$release = Join-Path $root "release"
$uninstallKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$installTestName"
$installKey = "HKCU:\Software\$installTestName"
$shortcut = Join-Path ([Environment]::GetFolderPath("Programs")) "$installTestName.lnk"
$upgradeCode = "{AAA2D207-E9C0-4505-A359-B83E2CFD8E9A}"
$old = "0.0.1"
$new = "0.0.2"
$failures = 0

function Check([string]$what, [bool]$ok) {
  if ($ok) { Write-Host "PASS  $what" } else { Write-Host "FAIL  $what"; $script:failures++ }
}

function Msi([string[]]$arguments) { Invoke-Hidden "msiexec.exe" ($arguments + "/qn") }

function Msi-Version() {
  $installer = New-Object -ComObject WindowsInstaller.Installer
  foreach ($product in $installer.RelatedProducts($upgradeCode)) { return $installer.ProductInfo($product, "VersionString") }
}

function Log-Text() {
  (Get-ChildItem $data -Filter "rekey*.log" -ErrorAction SilentlyContinue | ForEach-Object { Get-Content -Raw $_.FullName }) -join "`n"
}

$before = Get-OwnRekey
Reset-TestRoot $root
$Makensis = Find-Makensis $Makensis
Find-Wix
$Minisign = Find-Minisign $Minisign (Join-Path $root "tools")

# The throwaway key. No password, so signing asks nothing; it's deleted with -Root.
$keyDir = Join-Path $root "key"
New-Item -ItemType Directory $keyDir | Out-Null
$publicKey = Join-Path $keyDir "test.pub"
$secretKey = Join-Path $keyDir "test.key"
$keyArgs = (Get-MinisignKeyArgs $Minisign) + @("-p", $publicKey, "-s", $secretKey)
if ((Invoke-Hidden -Capture $Minisign $keyArgs) -ne 0) { throw "minisign -G failed" }

$bins = Build-InstallTestRekey $root @($old, $new) $publicKey $data
foreach ($version in $old, $new) {
  & (Join-Path $PSScriptRoot "build.ps1") -Test -Version $version -OutDir $out -Bin $bins[$version] `
    -Makensis $Makensis -DataDir $data -Instance $installTestInstance | Out-Host
}

$server = [RekeyTestServer]::new($release)
$origin = "http://127.0.0.1:$($server.Port)"
$download = Join-Path $release "uvw\rekey\releases\download\v$new"
New-Item -ItemType Directory -Force $download, (Join-Path $release "repos\uvw\rekey\releases") | Out-Null
$assets = @{
  "Rekey_${new}_x64-setup.exe" = "RekeyInstallTest_${new}_x64-setup.exe"
  "Rekey_${new}_x64.msi" = "RekeyInstallTest_${new}_x64.msi"
}
$sums = foreach ($name in $assets.Keys) {
  $file = Join-Path $download $name
  Copy-Item (Join-Path $out $assets[$name]) $file
  if ((Invoke-Hidden -Capture $Minisign @("-S", "-s", $secretKey, "-m", $file, "-t", $name)) -ne 0) { throw "minisign -S failed" }
  "$((Get-FileHash $file).Hash.ToLowerInvariant())  $name"
}
Set-Content (Join-Path $download "checksums.txt") $sums -Encoding ascii
$json = [ordered]@{
  tag_name = "v$new"
  html_url = "$origin/uvw/rekey/releases/tag/v$new"
  draft = $false
  prerelease = $false
  assets = @(Get-ChildItem $download | ForEach-Object {
      [ordered]@{ name = $_.Name; size = $_.Length; browser_download_url = "$origin/uvw/rekey/releases/download/v$new/$($_.Name)" }
    })
}
Set-Content (Join-Path $release "repos\uvw\rekey\releases\latest") ($json | ConvertTo-Json -Depth 4) -Encoding utf8NoBOM

# Installs 0.0.1 with $install, starts it, updates it, and checks what the update left.
function Test-Update([string]$kind, [string]$exe, [scriptblock]$install, [scriptblock]$version) {
  Write-Host "`n$kind"
  Remove-Item -Recurse -Force $data -ErrorAction SilentlyContinue
  Write-InertConfig $data
  Check "installs $old" ((& $install) -eq 0 -and (& $version) -eq $old)
  Start-Process -FilePath $exe -WorkingDirectory (Split-Path $exe)
  Check "$old starts as the $installTestInstance instance" (Wait-Until { Get-WindowProcess $installTestDaemon })
  $oldDaemon = Get-WindowProcess $installTestDaemon
  $asked = $server.Asked().Count
  $clock = Get-Date
  $code = Invoke-Hidden $exe @("update", "install") @{ REKEY_INSTALL_TEST_ORIGIN = $origin }
  Check "rekey.exe update install exits with 0" ($code -eq 0)
  Check "the update installs $new" (Wait-Until { (& $version) -eq $new } 400)
  Write-Host ("      the install took {0:N0} seconds" -f ((Get-Date) - $clock).TotalSeconds)
  Check "the update quits $old" ($oldDaemon.WaitForExit(30000))
  $started = Wait-Until {
    $daemon = Get-WindowProcess $installTestDaemon
    $daemon -and $daemon.Id -ne $oldDaemon.Id -and $daemon.Path -eq $exe
  } 60
  Check "the update starts $new again from the same folder" $started
  Check "the installed rekey.exe is $new" ((Get-Item $exe).VersionInfo.ProductVersion -eq $new)
  $asked = $server.Asked() | Select-Object -Skip $asked
  $installer = if ($kind -eq "MSI") { "Rekey_${new}_x64.msi" } else { "Rekey_${new}_x64-setup.exe" }
  foreach ($path in "/repos/uvw/rekey/releases/latest", "/uvw/rekey/releases/download/v$new/checksums.txt",
    "/uvw/rekey/releases/download/v$new/$installer.minisig", "/uvw/rekey/releases/download/v$new/$installer") {
    Check "it fetched $path" ($asked -contains "GET $path")
  }
  $settled = Wait-Until {
    $state = Get-Content -Raw (Join-Path $data "update.json") -ErrorAction SilentlyContinue | ConvertFrom-Json
    $state -and -not $state.pendingInstall -and -not $state.error
  } 30
  Check "update.json has no pending install and no error" $settled
  Check "the log says it updated to $new" ((Log-Text) -match "updated to rekey $([regex]::Escape($new))")
  # The MSI's waiter and `update restart` hold the installer open, so the next check
  # deletes it instead.
  if ($kind -eq "MSI") {
    Invoke-Hidden $exe @("update", "check") @{ REKEY_INSTALL_TEST_ORIGIN = $origin } | Out-Null
  }
  Check "the download folder is emptied" (-not (Get-ChildItem (Join-Path $data "rekey-update") -ErrorAction SilentlyContinue))
  Check "$new quits from its window" (Stop-RekeyWindow $installTestDaemon)
}

try {
  $dir = Join-Path $root "nsis"
  Test-Update "setup.exe" (Join-Path $dir "rekey.exe") {
    Invoke-Hidden (Join-Path $out "RekeyInstallTest_${old}_x64-setup.exe") @("/S", "/D=$dir")
  } { (Get-ItemProperty $uninstallKey -ErrorAction SilentlyContinue).DisplayVersion }
  Check "the setup program uninstalls" ((Invoke-Hidden (Join-Path $dir "uninstall.exe") @("/S", "_?=$dir")) -eq 0)
  Remove-Item -Recurse -Force $dir -ErrorAction SilentlyContinue

  $dir = Join-Path $root "msi"
  Test-Update "MSI" (Join-Path $dir "rekey-installtest.exe") {
    Msi @("/i", (Join-Path $out "RekeyInstallTest_${old}_x64.msi"), "INSTALLFOLDER=$dir\")
  } { Msi-Version }
  Check "the MSI uninstalls" ((Msi @("/x", (Join-Path $out "RekeyInstallTest_${new}_x64.msi"))) -eq 0)
}
finally {
  Stop-RekeyWindow $installTestDaemon 5 | Out-Null
  Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$root\*" } | Stop-Process -Force
  if (Test-Path (Join-Path $root "nsis\uninstall.exe")) {
    Invoke-Hidden (Join-Path $root "nsis\uninstall.exe") @("/S", "_?=$(Join-Path $root 'nsis')") | Out-Null
  }
  foreach ($version in $new, $old) {
    $msi = Join-Path $out "RekeyInstallTest_${version}_x64.msi"
    if (Test-Path $msi) { Msi @("/x", $msi) | Out-Null }
  }
  if ($server) { $server.Stop() }
  Remove-ItemProperty $runKey -Name "rekey.$installTestInstance" -ErrorAction SilentlyContinue
  Remove-Item -Recurse -Force $uninstallKey, $installKey, $shortcut -ErrorAction SilentlyContinue
  Remove-Item -Recurse -Force $keyDir -ErrorAction SilentlyContinue
}

Check "no test copy is left running" (-not (Get-WindowProcess $installTestDaemon))
Check "your own Rekey, Run value, and config are untouched" ((Get-OwnRekey) -eq $before)
if ($failures -gt 0) { Write-Host "$failures check(s) failed"; exit 1 }
Write-Host "All update checks passed"
