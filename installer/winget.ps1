<#
.SYNOPSIS
  Writes the winget-pkgs manifests for Rekey's first winget version and validates them.

.DESCRIPTION
  Copies installer/winget to -OutDir\manifests\u\uvw\Rekey\<version> without the
  release-please comments, and fills in each InstallerSha256 from the release's checksums.txt.
  It downloads each installer to check that its URL serves a file with that hash, then runs
  winget validate on the result. It also writes the pull request body to -OutDir\pr-body.md.

  -Push then puts the three files on the branch uvw.Rekey-<version> of the signed-in gh
  user's winget-pkgs fork, as one commit on microsoft/winget-pkgs master. It replaces the
  branch, so rerunning it refreshes the branch.

  -Placeholders skips the release and keeps the "<SHA-256 of ...>" placeholders, for a branch
  made before the release exists. It validates a copy with dummy hashes in their place.

  The release workflow's winget job takes every later version (docs/releasing.md).

.EXAMPLE
  pwsh installer/winget.ps1 -Push
#>
param(
  [string]$Version = "",
  [string]$OutDir = "target/winget",
  [switch]$Push,
  [switch]$Placeholders
)

$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot
$OutDir = if ([IO.Path]::IsPathRooted($OutDir)) { $OutDir } else { Join-Path $repo $OutDir }
$source = Join-Path $PSScriptRoot "winget"
$id = "uvw.Rekey"

if (-not $Version) {
  $Version = (Select-String -Path (Join-Path $source "$id.yaml") -Pattern '^PackageVersion:\s*(\S+)').
    Matches[0].Groups[1].Value
}
$dir = Join-Path $OutDir "manifests\u\uvw\Rekey\$Version"
Remove-Item -Recurse -Force $OutDir -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $dir | Out-Null

# winget-pkgs wants plain manifests: no release-please markers, and each URL on one line.
$files = @{}
foreach ($file in Get-ChildItem $source -Filter "*.yaml") {
  $lines = (Get-Content -Raw $file.FullName) -replace "`r`n", "`n" -split "`n"
  $kept = for ($i = 0; $i -lt $lines.Count; $i++) {
    if ($i -gt 0 -and $lines[$i] -match '^\s*#') { continue }
    $lines[$i] -replace '\s+# x-release-please-version$', ''
  }
  $text = ($kept -join "`n") -replace '"(\S+)\\\n\s+(\S+)"', '$1$2'
  if ($text -notmatch "PackageVersion: $([regex]::Escape($Version))\n") {
    throw "$($file.Name) isn't at version $Version"
  }
  $files[$file.Name] = $text
}

$installer = "$id.installer.yaml"
$names = [regex]::Matches($files[$installer], '<SHA-256 of (\S+)>') | ForEach-Object { $_.Groups[1].Value }
if (-not $Placeholders) {
  $release = "https://github.com/uvw/rekey/releases/download/v$Version"
  $sums = @{}
  foreach ($line in (Invoke-RestMethod "$release/checksums.txt") -split "`n") {
    if ($line -match '^([0-9a-f]{64})\s+\*?(\S+)$') { $sums[$Matches[2]] = $Matches[1].ToUpperInvariant() }
  }
  $download = Join-Path $OutDir "download"
  New-Item -ItemType Directory -Force -Path $download | Out-Null
  foreach ($name in $names) {
    if (-not $sums[$name]) { throw "checksums.txt has no $name" }
    if ($files[$installer] -notmatch "InstallerUrl: $([regex]::Escape("$release/$name"))\n") {
      throw "$installer has no InstallerUrl $release/$name"
    }
    $path = Join-Path $download $name
    Invoke-WebRequest "$release/$name" -OutFile $path
    $hash = (Get-FileHash $path -Algorithm SHA256).Hash
    if ($hash -ne $sums[$name]) { throw "$name is $hash, but checksums.txt says $($sums[$name])" }
    Write-Host "$name  $hash"
    $files[$installer] = $files[$installer].Replace("<SHA-256 of $name>", $hash)
  }
}

foreach ($name in $files.Keys) {
  [IO.File]::WriteAllText((Join-Path $dir $name), $files[$name])
}

$check = $dir
if ($Placeholders) {
  $check = Join-Path $OutDir "validate"
  New-Item -ItemType Directory -Force -Path $check | Out-Null
  foreach ($name in $files.Keys) {
    $count = @{ n = 0 }
    # Distinct values, or winget warns that two installers share a hash.
    $text = [regex]::Replace($files[$name], '<SHA-256 of \S+>', { $count.n++; "$($count.n % 10)" * 64 })
    [IO.File]::WriteAllText((Join-Path $check $name), $text)
  }
}
# winget exits nonzero on warnings too, which still pass, so its message decides.
$validation = winget validate --manifest $check --disable-interactivity | Out-String
Write-Host $validation.Trim()
if ($validation -notmatch 'Manifest validation succeeded') { throw "winget validate failed" }
Write-Host "Wrote $dir"

# The pull request body follows winget-pkgs' template. Each paragraph stays on one line,
# since GitHub shows line breaks inside one.
$body = @"
## 📖 Description

New package: uvw.Rekey version $Version. Rekey is a free, open-source (MIT) tray app that makes a Mac keyboard behave like macOS on Windows 11: Cmd+C copies, Cmd+Q quits, and Caps Lock switches the input language. Source and releases: https://github.com/uvw/rekey

The manifest lists two x64 installers from the GitHub release, both per user with no admin prompt: the NSIS setup program and an MSI. Each release file has a GitHub build provenance attestation: ``gh attestation verify <file> --repo uvw/rekey``.

## ✅ Checklist

- [ ] Signed the [Contributor License Agreement](https://cla.opensource.microsoft.com)
- [ ] Linked to an issue (if applicable)

## 📦 Manifest Checklist

- [x] Checked that there aren't other open [pull requests](https://github.com/microsoft/winget-pkgs/pulls) for the same manifest update/change
- [x] This PR only modifies one (1) manifest
- [x] Validated manifest locally with ``winget validate --manifest <path>`` ([validation guide](https://github.com/microsoft/winget-pkgs/blob/master/doc/ValidationFailureGuide.md))
- [ ] Tested manifest locally with ``winget install --manifest <path>``
- [x] Manifest conforms to the [1.28 schema](https://github.com/microsoft/winget-pkgs/tree/master/doc/manifest/schema/1.28.0)
"@
[IO.File]::WriteAllText((Join-Path $OutDir "pr-body.md"), ($body -replace "`r`n", "`n"))
Write-Host "Wrote $(Join-Path $OutDir "pr-body.md")"

if ($Push) {
  $fork = "$(gh api user --jq .login)/winget-pkgs"
  if ($LASTEXITCODE -ne 0) { throw "gh isn't signed in" }
  $branch = "$id-$Version"
  $base = gh api repos/microsoft/winget-pkgs/git/ref/heads/master --jq .object.sha
  $baseTree = gh api "repos/microsoft/winget-pkgs/git/commits/$base" --jq .tree.sha
  # A fork shares its parent's objects, so the new tree and commit can build on master.
  $tree = @{
    base_tree = $baseTree
    tree      = @($files.Keys | Sort-Object | ForEach-Object {
        @{ path = "manifests/u/uvw/Rekey/$Version/$_"; mode = "100644"; type = "blob"; content = $files[$_] }
      })
  } | ConvertTo-Json -Depth 5 | gh api -X POST "repos/$fork/git/trees" --input - --jq .sha
  if ($LASTEXITCODE -ne 0) { throw "Couldn't make the tree in $fork" }
  $commit = @{ message = "New package: $id version $Version"; tree = $tree; parents = @($base) } |
    ConvertTo-Json | gh api -X POST "repos/$fork/git/commits" --input - --jq .sha
  if ($LASTEXITCODE -ne 0) { throw "Couldn't make the commit in $fork" }
  gh api "repos/$fork/git/ref/heads/$branch" --silent 2>$null
  if ($LASTEXITCODE -eq 0) {
    gh api -X PATCH "repos/$fork/git/refs/heads/$branch" -f sha=$commit -F force=true --silent
  } else {
    gh api -X POST "repos/$fork/git/refs" -f ref="refs/heads/$branch" -f sha=$commit --silent
  }
  if ($LASTEXITCODE -ne 0) { throw "Couldn't update $fork's branch $branch" }
  Write-Host "Pushed $commit to $fork's branch $branch, on microsoft/winget-pkgs master $base"
}
