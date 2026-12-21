<#
.SYNOPSIS
  Builds Rekey's setup.exe and MSI from a release build of rekey.exe.

.DESCRIPTION
  Takes the version from Cargo.toml, stages rekey.exe, WebView2Loader.dll, LICENSE,
  README.md, and docs/third-party-notices.md, and writes Rekey_<version>_x64-setup.exe
  and Rekey_<version>_x64.msi to -OutDir. Needs NSIS 3 and the WiX .NET tool 7.

  -Test builds RekeyInstallTest_<version>_x64-setup.exe and .msi instead. They install
  "Rekey Install Test" with its own window class, Run value, uninstall entry, and data
  folder, so installer/test.ps1 can run them beside the user's own Rekey. -DataDir sets
  that data folder, %TEMP%\rekey-installtest\data by default, and -Instance the instance
  they close and start, installtest by default.

  -Msix also writes Rekey_<version>_x64.msix, the Microsoft Store package. Its identity
  defaults to the one Partner Center gave the app. It needs makeappx.exe and makepri.exe
  from the Windows SDK. -MsixOnly writes only the MSIX, and needs neither NSIS nor WiX.

.EXAMPLE
  cargo build --release --locked -p rekey
  pwsh installer/build.ps1
#>
param(
  [string]$OutDir = "target/installer",
  [string]$Bin = "target/release",
  [string]$Version = "",
  [string]$Makensis = "",
  [switch]$Test,
  [string]$DataDir = (Join-Path $env:TEMP "rekey-installtest\data"),
  [string]$Instance = "installtest",
  [switch]$Msix,
  [switch]$MsixOnly,
  [string]$MsixIdentity = "MaxKostovetski.RekeyforMacKeyboards",
  [string]$MsixDisplayName = "Rekey for Mac Keyboards",
  [string]$MsixPublisher = "CN=D088CE40-2C5C-41C3-85D3-5AE181366F34",
  [string]$MsixPublisherName = "Max Kostovetski"
)

$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot
function In-Repo([string]$path) {
  if ([IO.Path]::IsPathRooted($path)) { return $path }
  return Join-Path $repo $path
}

if (-not $Version) {
  $metadata = cargo metadata --format-version 1 --no-deps --manifest-path (In-Repo "Cargo.toml") |
    ConvertFrom-Json
  $Version = ($metadata.packages | Where-Object name -eq "rekey").version
}
# MSI and Windows file versions take only numbers.
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "$Version isn't a MAJOR.MINOR.PATCH version" }

if ($MsixOnly) { $Msix = $true }
if (-not $MsixOnly) {
  if (-not $Makensis) {
    $found = Get-Command makensis -ErrorAction SilentlyContinue
    $Makensis = if ($found) { $found.Source } else { "${env:ProgramFiles(x86)}\NSIS\makensis.exe" }
  }
  if (-not (Test-Path $Makensis)) { throw "No makensis; install NSIS 3 or pass -Makensis." }
  if (-not (Get-Command wix -ErrorAction SilentlyContinue)) {
    throw "No wix; run: dotnet tool install --global wix --version 7.0.1"
  }
  # WiX 7 runs only once its Open Source Maintenance Fee EULA is accepted. The maintainer
  # accepted it for Rekey: https://github.com/wixtoolset/wix/blob/main/OSMFEULA.txt
  $wixEula = @("-acceptEula", "wix7")
  $wixVersion = (wix --version) -replace '\+.*', ''
  # Adding an extension downloads it again, so one already cached, such as the release
  # workflow's checked copy, stays as it is.
  $utilExt = "WixToolset.Util.wixext/$wixVersion"
  $cached = wix extension list -g @wixEula 2>$null | Where-Object { $_ -eq "WixToolset.Util.wixext $wixVersion" }
  if (-not $cached) {
    wix extension add -g @wixEula $utilExt | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "wix couldn't add $utilExt" }
  }
}

$OutDir = In-Repo $OutDir
$stage = Join-Path $OutDir "stage"
Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $stage | Out-Null
$bin = In-Repo $Bin
Copy-Item "$bin/rekey.exe", "$bin/WebView2Loader.dll" $stage
Copy-Item (In-Repo "LICENSE"), (In-Repo "README.md"), (In-Repo "docs/third-party-notices.md") $stage
$icon = In-Repo "crates/rekey/assets/rekey.ico"

# Draws the icon's 256-pixel frame at $size, centered on a $width by $height image.
Add-Type -AssemblyName System.Drawing
function Save-Logo([string]$path, [int]$width, [int]$height, [int]$size, [int]$top, $background) {
  $format = if ($background) { "Format24bppRgb" } else { "Format32bppArgb" }
  $bitmap = New-Object System.Drawing.Bitmap $width, $height, ([System.Drawing.Imaging.PixelFormat]::$format)
  $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
  $graphics.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
  if ($background) { $graphics.Clear($background) }
  $logo = (New-Object System.Drawing.Icon $icon, 256, 256).ToBitmap()
  $graphics.DrawImage($logo, [int](($width - $size) / 2), $top, $size, $size)
  $graphics.Dispose()
  $kind = if ($path.EndsWith(".bmp")) { "Bmp" } else { "Png" }
  $bitmap.Save($path, [System.Drawing.Imaging.ImageFormat]::$kind)
  $bitmap.Dispose()
}

# The finish page's side panel, in place of NSIS's own artwork.
$wizard = Join-Path $OutDir "wizard.bmp"
Save-Logo $wizard 164 314 96 64 ([System.Drawing.Color]::FromArgb(243, 243, 243))

if ($Test) {
  $file = "RekeyInstallTest"
  $upgradeCode = "AAA2D207-E9C0-4505-A359-B83E2CFD8E9A"
  $componentGuid = "C10E9001-549B-45C7-934D-32D3F6B71A60"
  $nsisNames = @("/DNAME=Rekey Install Test", "/DINSTANCE=$Instance", "/DDATA_DIR=$DataDir")
  # The MSI closes Rekey by process name, so the test copy gets a name of its own.
  $wixNames = @("-d", "Name=Rekey Install Test", "-d", "ExeName=rekey-installtest.exe",
    "-d", "RunValue=rekey.$Instance")
} else {
  $file = "Rekey"
  $upgradeCode = "CAE8F975-A3FE-4FEF-86C7-B7A206D2C034"
  $componentGuid = "20236CE0-A7B1-4FE6-995B-14BC686681D9"
  $nsisNames = @()
  $wixNames = @()
}

if (-not $MsixOnly) {
  $setup = Join-Path $OutDir "${file}_${Version}_x64-setup.exe"
  & $Makensis /V2 /WX "/DVERSION=$Version" "/DSTAGE=$stage" "/DICON=$icon" "/DWIZARD=$wizard" `
    "/DOUTFILE=$setup" "/DUPGRADE_CODE=$upgradeCode" @nsisNames (In-Repo "installer/rekey.nsi")
  if ($LASTEXITCODE -ne 0) { throw "makensis failed" }

  $msi = Join-Path $OutDir "${file}_${Version}_x64.msi"
  wix build @wixEula (In-Repo "installer/rekey.wxs") -arch x64 -ext WixToolset.Util.wixext -pdbtype none `
    -d "Version=$Version" -d "Stage=$stage" -d "Icon=$icon" -d "UpgradeCode=$upgradeCode" `
    -d "AppComponentGuid=$componentGuid" `
    @wixNames -o $msi
  if ($LASTEXITCODE -ne 0) { throw "wix build failed" }
  # ICE91 warns that a per-user folder won't follow a per-machine install, which this
  # package never does.
  wix msi validate @wixEula -sice ICE91 $msi
  if ($LASTEXITCODE -ne 0) { throw "wix msi validate failed" }

  Write-Host "Built $setup"
  Write-Host "Built $msi"
}

if ($Msix) {
  $makeAppx = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\makeappx.exe" -ErrorAction SilentlyContinue |
    Sort-Object FullName | Select-Object -Last 1
  if (-not $makeAppx) { throw "No makeappx.exe; install the Windows SDK." }
  $makePri = Join-Path $makeAppx.DirectoryName "makepri.exe"
  if (-not (Test-Path $makePri)) { throw "No makepri.exe beside $($makeAppx.FullName)" }
  $package = Join-Path $OutDir "msix"
  Remove-Item -Recurse -Force $package -ErrorAction SilentlyContinue
  New-Item -ItemType Directory -Force -Path (Join-Path $package "Assets") | Out-Null
  Copy-Item "$stage\*" $package
  $manifest = (Get-Content -Raw (In-Repo "installer/msix/AppxManifest.xml")).
    Replace("{IdentityName}", $MsixIdentity).Replace("{Publisher}", $MsixPublisher).
    Replace("{PublisherDisplayName}", $MsixPublisherName).Replace("{DisplayName}", $MsixDisplayName).
    Replace("{Version}", $Version)
  Set-Content -Path (Join-Path $package "AppxManifest.xml") -Value $manifest -Encoding utf8
  Copy-Item (In-Repo "installer/msix/Assets/*.png") (Join-Path $package "Assets")
  # The logos come at several scales and target sizes, named with MRT qualifiers such as
  # .scale-200, so Windows finds them through resources.pri.
  $pri = Join-Path $OutDir "resources.pri"
  & $makePri new /pr $package /cf (In-Repo "installer/msix/priconfig.xml") /mn (Join-Path $package "AppxManifest.xml") /of $pri /o |
    Out-Null
  if ($LASTEXITCODE -ne 0) { throw "makepri new failed" }
  Copy-Item $pri $package
  $appx = Join-Path $OutDir "${file}_${Version}_x64.msix"
  & $makeAppx.FullName pack /o /h SHA256 /d $package /p $appx | Out-Null
  if ($LASTEXITCODE -ne 0) { throw "makeappx failed" }
  Write-Host "Built $appx"
}
