<#
.SYNOPSIS
  Installs a release's setup program and MSI as a person would, checks what each leaves
  behind, and uninstalls it. Then it runs the portable ZIP's rekey.exe.

.DESCRIPTION
  The release workflow runs it on the final files, before anything is signed with the update
  key, attested, or published. -Dist holds the setup program, the MSI, the portable ZIP, and
  the SBOM. Every rekey.exe and WebView2Loader.dll in them must be the one the SBOM names.

  The real files install as "Rekey", so the script takes them only on a GitHub runner with no
  Rekey on it. With -Test it takes the "Rekey Install Test" files build.ps1 -Test makes, which
  can run beside your own Rekey, and skips the ZIP and the SBOM.

.EXAMPLE
  cargo build --release --locked -p rekey
  pwsh installer/build.ps1 -Test
  pwsh installer/test-release.ps1 -Test -Dist target/installer -Version <version>
#>
param(
  [Parameter(Mandatory)][string]$Dist,
  [Parameter(Mandatory)][string]$Version,
  [switch]$Test
)

. (Join-Path $PSScriptRoot "test-helpers.ps1")
$dist = (Resolve-Path $Dist).Path
if ($Test) {
  $name = $installTestName
  $file = "RekeyInstallTest"
  $msiExe = "rekey-installtest.exe"
  $upgradeCode = "{AAA2D207-E9C0-4505-A359-B83E2CFD8E9A}"
} else {
  $name = $file = "Rekey"
  $msiExe = "rekey.exe"
  $upgradeCode = "{CAE8F975-A3FE-4FEF-86C7-B7A206D2C034}"
}
$dir = Join-Path $env:LOCALAPPDATA "Programs\$name"
$uninstallRoot = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall"
$installKey = "HKCU:\Software\$name"
$shortcut = Join-Path ([Environment]::GetFolderPath("Programs")) "$name.lnk"
$shared = "WebView2Loader.dll", "LICENSE", "README.md", "third-party-notices.md"
$hashes = $null
$failures = 0

function Check([string]$what, [bool]$ok) {
  if ($ok) { Write-Host "PASS  $what" } else { Write-Host "FAIL  $what"; $script:failures++ }
}

# The product codes of this app's MSI that are installed.
function Get-Products() {
  @((New-Object -ComObject WindowsInstaller.Installer).RelatedProducts($upgradeCode))
}

# The names of this app's Run values.
function Get-RunValues() {
  $values = Get-ItemProperty $runKey -ErrorAction SilentlyContinue
  @($values.PSObject.Properties | Where-Object { $_.Value -is [string] -and $_.Value.Contains("$dir\") })
}

# What an install adds, and an uninstall must remove.
function Get-Traces() {
  @($dir, $shortcut, $installKey, (Join-Path $uninstallRoot $name) | Where-Object { Test-Path $_ }) +
  @(Get-Products) + @(Get-RunValues | ForEach-Object Name)
}

# Checks the copy in $folder: these files and no others, the release's version, and the
# binaries the SBOM names.
function Test-Files([string]$what, [string]$folder, [string]$exeName, [string[]]$others) {
  $want = @($exeName) + $others | Sort-Object
  $got = @(Get-ChildItem -Recurse -File $folder -ErrorAction SilentlyContinue | ForEach-Object Name | Sort-Object)
  Check "$what`: the files are $($want -join ', ')" (($got -join "|") -eq ($want -join "|"))
  $exe = Join-Path $folder $exeName
  if (-not (Test-Path $exe)) { return }
  # rekey.exe is a Windows subsystem program, so PowerShell waits for it only when its output
  # is piped.
  $printed = (& $exe --version | Out-String).Trim()
  Check "$what`: rekey.exe --version prints rekey $Version" ($LASTEXITCODE -eq 0 -and $printed -eq "rekey $Version")
  if ($hashes) {
    foreach ($binary in "rekey.exe", "WebView2Loader.dll") {
      $path = Join-Path $folder $binary
      Check "$what`: $binary is the one the SBOM names" ((Test-Path $path) -and (Get-FileHash $path).Hash -eq $hashes[$binary])
    }
  }
}

# What both installers add besides the files.
function Test-Install([string]$what, [string]$kind, [string]$exeName, $entry) {
  Check "$what`: Installed apps lists $name $Version" ($entry.DisplayName -eq $name -and $entry.DisplayVersion -eq $Version -and $entry.Publisher -eq "Max Kostovetski")
  $marker = Get-ItemProperty $installKey -ErrorAction SilentlyContinue
  Check "$what`: the updater's marker says $kind and the folder" ($marker.InstallKind -eq $kind -and "$($marker.InstallDir)".TrimEnd("\") -eq $dir)
  $target = if (Test-Path $shortcut) { (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut).TargetPath }
  Check "$what`: the Start menu shortcut starts it" ($target -eq (Join-Path $dir $exeName))
  Check "$what`: a silent install starts nothing" (-not (Get-Process | Where-Object { $_.Path -like "$dir\*" }))
  Check "$what`: a silent install leaves Start with Windows off" ((Get-RunValues).Count -eq 0)
}

$traces = @(Get-Traces)
if ($Test) {
  if ($traces) { throw "$name is already on this PC: $($traces -join ', ')" }
} else {
  $data = @((Join-Path $env:APPDATA "rekey"), (Join-Path $env:LOCALAPPDATA "rekey"))
  $own = $traces + @($data | Where-Object { Test-Path $_ }) + @(Get-Process rekey -ErrorAction SilentlyContinue | ForEach-Object Path)
  if (-not $env:GITHUB_ACTIONS -or $own) {
    throw "The real files install as Rekey, so this runs only on a GitHub runner with no Rekey. Use -Test."
  }
}

$setup = Join-Path $dist "${file}_${Version}_x64-setup.exe"
$msi = Join-Path $dist "${file}_${Version}_x64.msi"
$zip = Join-Path $dist "${file}_${Version}_x64_portable.zip"
$sbom = Join-Path $dist "${file}_${Version}_x64.spdx.json"
$needed = if ($Test) { $setup, $msi } else { $setup, $msi, $zip, $sbom }
foreach ($path in $needed) { if (-not (Test-Path $path)) { throw "No $path" } }
if (-not $Test) {
  $hashes = @{}
  foreach ($package in (Get-Content -Raw $sbom | ConvertFrom-Json).packages | Where-Object packageFileName) {
    $hashes[$package.packageFileName] = $package.checksums[0].checksumValue
  }
}

$scratch = Join-Path ([IO.Path]::GetTempPath()) "rekey-test-release-$PID"
try {
  Write-Host "Setup program"
  Check "setup: installs silently" ((Invoke-Hidden $setup @("/S")) -eq 0)
  Test-Files "setup" $dir "rekey.exe" ($shared + "uninstall.exe")
  $entry = Get-ItemProperty (Join-Path $uninstallRoot $name) -ErrorAction SilentlyContinue
  Test-Install "setup" "setup" "rekey.exe" $entry
  $uninstaller = Join-Path $dir "uninstall.exe"
  Check "setup: the entry's quiet uninstall runs uninstall.exe" ($entry.QuietUninstallString -eq "`"$uninstaller`" /S")
  # It copies itself to the temp folder and returns before that copy is done, as when
  # Installed apps runs it.
  Check "setup: uninstalls silently" ((Test-Path $uninstaller) -and (Invoke-Hidden $uninstaller @("/S")) -eq 0)
  Check "setup: the uninstall leaves nothing" (Wait-Until { -not (Get-Traces) } 60)
  Get-Traces | ForEach-Object { Write-Host "      left: $_" }

  Write-Host "`nMSI"
  Check "msi: installs silently" ((Invoke-Hidden "msiexec.exe" @("/i", $msi, "/qn", "/norestart")) -eq 0)
  Test-Files "msi" $dir $msiExe $shared
  $products = @(Get-Products)
  Check "msi: one product is installed" ($products.Count -eq 1)
  # Windows Installer lists a per-user product here too, not under HKCU.
  $entry = if ($products) { Get-ItemProperty "HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$($products[0])" -ErrorAction SilentlyContinue }
  Test-Install "msi" "msi" $msiExe $entry
  Check "msi: uninstalls silently" ($products.Count -eq 1 -and (Invoke-Hidden "msiexec.exe" @("/x", $products[0], "/qn", "/norestart")) -eq 0)
  Check "msi: the uninstall leaves nothing" (Wait-Until { -not (Get-Traces) } 60)
  Get-Traces | ForEach-Object { Write-Host "      left: $_" }

  if (-not $Test) {
    Write-Host "`nPortable ZIP"
    Expand-Archive $zip $scratch
    Check "zip: it holds one folder, rekey" ((Get-ChildItem $scratch).Name -eq "rekey")
    Test-Files "zip" (Join-Path $scratch "rekey") "rekey.exe" $shared
    & (Get-Command pwsh -CommandType Application | Select-Object -First 1).Source -NoProfile -File (Join-Path $repo "tools\smoke-test.ps1") -Exe (Join-Path $scratch "rekey\rekey.exe")
    Check "zip: rekey.exe passes the smoke test" ($LASTEXITCODE -eq 0)
    Check "none of this made Rekey's config or log folder" (-not ($data | Where-Object { Test-Path $_ }))
  }
} finally {
  # Only on a failure is anything left.
  if (Test-Path (Join-Path $dir "uninstall.exe")) { Invoke-Hidden (Join-Path $dir "uninstall.exe") @("/S") | Out-Null }
  foreach ($product in Get-Products) { Invoke-Hidden "msiexec.exe" @("/x", $product, "/qn", "/norestart") | Out-Null }
  Remove-Item -Recurse -Force $scratch -ErrorAction SilentlyContinue
}

if ($failures -gt 0) { Write-Host "$failures check(s) failed"; exit 1 }
Write-Host "All install checks passed"
