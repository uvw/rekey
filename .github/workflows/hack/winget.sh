#!/usr/bin/env bash
# Opens the microsoft/winget-pkgs pull request for a release with komac, from
# the token owner's winget-pkgs fork, with the classic token in WINGET_TOKEN.
# komac reads each installer's type and hash from the release's files. Before
# the package's first version is in winget-pkgs it does nothing: komac update
# adds a version only to a package that exists, and the first goes in by hand
# (docs/releasing.md).
#
# Usage: .github/workflows/hack/winget.sh TAG
set -euo pipefail

tag=${1:?usage: winget.sh TAG}
version=${tag#v}
id=uvw.Rekey
komac_version=2.17.2
komac_sha256=b03b020eec98acfb0b53e284a6e21815b884be33de6785b97e7a120f0e748966

if [[ -z ${WINGET_TOKEN:-} ]]; then
  echo "::error::the release environment has no WINGET_TOKEN secret (docs/releasing.md)"
  exit 1
fi
# Only a 404 means the package is missing. Any other error, such as an expired
# token's 401, fails the job.
if ! err=$(GH_TOKEN=$WINGET_TOKEN gh api repos/microsoft/winget-pkgs/contents/manifests/u/uvw/Rekey 2>&1 >/dev/null); then
  if [[ $err == *"(HTTP 404)"* ]]; then
    echo "::notice::$id is not in winget-pkgs yet; submit its first version by hand (docs/releasing.md)"
    exit 0
  fi
  echo "::error::Looking up $id in winget-pkgs failed: $err"
  exit 1
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
archive=komac-$komac_version-x86_64-unknown-linux-gnu.tar.gz
curl -fsSL --proto '=https' --retry 3 -o "$work/$archive" \
  "https://github.com/russellbanks/Komac/releases/download/v$komac_version/$archive"
echo "$komac_sha256  $work/$archive" | sha256sum --check --strict
tar -xzf "$work/$archive" -C "$work"
komac=$(find "$work" -type f -name komac -perm -u+x | head -n 1)
[[ -n $komac ]] || {
  echo "::error::$archive holds no komac binary"
  exit 1
}

url=https://github.com/uvw/rekey/releases/download/$tag
GITHUB_TOKEN=$WINGET_TOKEN "$komac" update "$id" --version "$version" \
  --urls "$url/Rekey_${version}_x64-setup.exe" "$url/Rekey_${version}_x64.msi" \
  --submit
