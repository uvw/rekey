$ErrorActionPreference = 'Stop'

$toolsDir = Split-Path -Parent $MyInvocation.MyCommand.Definition
$version = '1.0.0' # x-release-please-version
$appDir = Join-Path $toolsDir 'rekey'
$exe = Join-Path $appDir 'rekey.exe'
# chocolateybeforemodify.ps1 writes whether Rekey was running before an upgrade.
$restartFlag = Join-Path ([IO.Path]::GetTempPath()) 'chocolatey-rekey-restart.txt'

$packageArgs = @{
  packageName    = $env:ChocolateyPackageName
  unzipLocation  = $toolsDir
  url64bit       = "https://github.com/uvw/rekey/releases/download/v$version/Rekey_${version}_x64_portable.zip"
  # The release workflow writes the ZIP's SHA-256 here before it packs.
  checksum64     = 'PORTABLE_ZIP_SHA256'
  checksumType64 = 'sha256'
}
Install-ChocolateyZipPackage @packageArgs

# Rekey reads this marker and leaves its updates to Chocolatey.
Set-Content -LiteralPath (Join-Path $appDir 'rekey.managed') -Value 'chocolatey' -Encoding Ascii -NoNewline

# No shim: a tray app started through a shim would run under the shim's process.
New-Item -ItemType File -Force -Path "$exe.ignore" | Out-Null

$programs = [Environment]::GetFolderPath('CommonPrograms')
Install-ChocolateyShortcut -ShortcutFilePath (Join-Path $programs 'Rekey.lnk') `
  -TargetPath $exe -WorkingDirectory $appDir -Description 'Makes a Mac keyboard behave like macOS'

$parameters = Get-PackageParameters
$start = $true
if (Test-Path -LiteralPath $restartFlag) {
  $start = (Get-Content -LiteralPath $restartFlag -Raw).Trim() -eq 'True'
  Remove-Item -LiteralPath $restartFlag -Force
}
if ($parameters['NoStart']) {
  $start = $false
}

if (-not $start) {
  Write-Host 'Rekey was not started. Start it from the Start menu.'
} elseif ([Diagnostics.Process]::GetCurrentProcess().SessionId -eq 0) {
  Write-Host 'Rekey was not started, because this install has no desktop. Start it from the Start menu.'
} else {
  # Started elevated, rekey.exe asks the desktop's Explorer to start it again as the
  # signed-in user, so it never writes that user's settings as administrator.
  Start-Process -FilePath $exe -WorkingDirectory $appDir
}
