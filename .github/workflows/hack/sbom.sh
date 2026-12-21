#!/usr/bin/env bash
# Writes the SPDX 2.3 JSON SBOM of what every release package installs:
# rekey.exe, with the crates and the Rust standard library linked into it, and
# WebView2Loader.dll. A scan of rekey.exe finds no crates, and one of Cargo.lock
# lists the build and test crates too, so this asks cargo which crates the
# Windows build links.
#
#   make VERSION BIN_DIR OUT  describes BIN_DIR's rekey.exe and
#                             WebView2Loader.dll in OUT.
#   test                      checks the crates against
#                             docs/third-party-notices.md, and an SBOM of a
#                             stand-in rekey.exe.
#
# Needs cargo and jq.
set -euo pipefail

root=$(cd "$(dirname "$0")/../../.." && pwd)
webview=$root/third_party/webview2

die() {
  echo "::error::sbom.sh: $*" >&2
  exit 1
}

# crates EDGES prints "name version<tab>license" for each crate from a registry
# in rekey.exe's dependency graph for Windows. EDGES are cargo tree's.
crates() {
  local line name version rest
  (cd "$root" && cargo tree --locked -p rekey --target x86_64-pc-windows-msvc \
    -e "$1" --prefix none -f '{p}|{l}') | tr -d '\r' | sed 's/ (\*)$//; s/ (proc-macro)|/|/' | sort -u |
    while IFS= read -r line; do
      read -r name version rest <<<"${line%%|*}"
      case $name in
      rekey | rekey-*) continue ;;
      esac
      # A path or a git URL follows the version of a crate from elsewhere.
      [[ -z $rest ]] || die "$name comes from $rest, not a registry"
      printf '%s %s\t%s\n' "$name" "${version#v}" "${line#*|}"
    done
}

# From stdin: sha256sum puts a backslash before the hash of a name that has one.
sha256() { sha256sum <"$1" | cut -d ' ' -f 1; }

make_sbom() {
  local version=$1 bin=$2 out=$3 exe_hash dll_hash dll_version rust work
  exe_hash=$(sha256 "$bin/rekey.exe")
  dll_hash=$(sha256 "$bin/WebView2Loader.dll")
  grep -q "\`$dll_hash\`" "$webview/README.md" ||
    die "WebView2Loader.dll isn't the one third_party/webview2/README.md describes"
  dll_version=$(sed -n 's/^| Package .*Microsoft\.Web\.WebView2[^ ]* \([0-9.]*\).*/\1/p' "$webview/README.md")
  [[ -n $dll_version ]] || die "third_party/webview2/README.md names no package version"
  rust=$(sed -n 's/^channel = "\(.*\)"/\1/p' "$root/rust-toolchain.toml")
  [[ -n $rust ]] || die "rust-toolchain.toml names no version"

  work=$(mktemp -d)
  crates normal,no-proc-macro >"$work/crates"
  [[ -s $work/crates ]] || die "cargo tree printed no crates"
  # Cargo.lock's checksum is the SHA-256 of the .crate file crates.io serves.
  tr -d '\r' <"$root/Cargo.lock" | awk -F '"' '
    /^name = / { name = $2 }
    /^version = / { version = $2 }
    /^checksum = / { print name " " version "\t" $2 }' >"$work/checksums"

  jq -n --rawfile crates "$work/crates" --rawfile checksums "$work/checksums" \
    --arg version "$version" --arg exe "$exe_hash" --arg dll "$dll_hash" \
    --arg webview "$dll_version" --arg rust "$rust" \
    --arg created "$(date -u +%Y-%m-%dT%H:%M:%SZ)" '
    def rows($text): $text | split("\n") | map(select(. != "") | split("\t"));
    def package($id; $name; $version; $license; $location; $purl; $sha256): {
      SPDXID: "SPDXRef-\($id)",
      name: $name,
      versionInfo: $version,
      supplier: "NOASSERTION",
      downloadLocation: $location,
      filesAnalyzed: false,
      checksums: (if $sha256 then [{algorithm: "SHA256", checksumValue: $sha256}] else [] end),
      licenseConcluded: "NOASSERTION",
      licenseDeclared: $license,
      copyrightText: "NOASSERTION",
      externalRefs: [{
        referenceCategory: "PACKAGE-MANAGER",
        referenceType: "purl",
        referenceLocator: $purl
      }]
    };
    (rows($checksums) | map({key: .[0], value: .[1]}) | from_entries) as $sums
    | (rows($crates) | map(
        . as [$crate, $license]
        | ($crate | split(" ")) as [$name, $version]
        | ($sums[$crate] // error("Cargo.lock has no checksum for \($crate)")) as $sum
        | (if $license == "" then error("\($crate) names no license") else $license end) as $license
        | package("crate-\($name)-\($version)" | gsub("[^A-Za-z0-9.-]"; "-"); $name; $version;
            $license | gsub("/"; " OR "); "https://static.crates.io/crates/\($name)/\($version)/download";
            "pkg:cargo/\($name)@\($version | @uri)"; $sum)
      )) as $linked
    | (package("rekey.exe"; "rekey"; $version; "MIT"; "https://github.com/uvw/rekey/releases/tag/v\($version)";
        "pkg:github/uvw/rekey@v\($version)"; $exe)
        + {packageFileName: "rekey.exe", primaryPackagePurpose: "APPLICATION"}) as $app
    | (package("WebView2Loader.dll"; "Microsoft.Web.WebView2"; $webview; "BSD-3-Clause";
        "https://www.nuget.org/packages/Microsoft.Web.WebView2/\($webview)";
        "pkg:nuget/Microsoft.Web.WebView2@\($webview)"; $dll)
        + {packageFileName: "WebView2Loader.dll", primaryPackagePurpose: "LIBRARY"}) as $loader
    | package("rust-std"; "rust-std"; $rust; "MIT OR Apache-2.0"; "https://github.com/rust-lang/rust/tree/\($rust)";
        "pkg:github/rust-lang/rust@\($rust)"; null) as $std
    | {
        spdxVersion: "SPDX-2.3",
        dataLicense: "CC0-1.0",
        SPDXID: "SPDXRef-DOCUMENT",
        name: "Rekey_\($version)_x64",
        documentNamespace: "https://github.com/uvw/rekey/spdx/\($version)/\($exe)",
        creationInfo: {created: $created, creators: ["Tool: rekey-sbom.sh"]},
        comment: "What the setup program, the MSI, the portable ZIP, and the Store package install: rekey.exe, with the crates and the Rust standard library linked into it, and WebView2Loader.dll. The installers'"'"' own code from NSIS and WiX is not listed.",
        packages: ([$app, $loader, $std] + $linked),
        relationships: ([{
          spdxElementId: "SPDXRef-DOCUMENT", relationshipType: "DESCRIBES", relatedSpdxElement: $app.SPDXID
        }] + ([$loader, $std] + $linked | map({
          spdxElementId: $app.SPDXID, relationshipType: "DEPENDS_ON", relatedSpdxElement: .SPDXID
        })))
      }
    | (.packages | map(.SPDXID)) as $ids
    | if ($ids | unique | length) == ($ids | length) then . else error("two packages share an SPDXID") end
  ' >"$out"
  rm -rf "$work"
  echo "$out lists $(jq '.packages | length' "$out" | tr -d '\r') packages"
}

selftest() {
  local work diff
  work=$(mktemp -d)
  # cargo-about lists the proc macros too, which run in the compiler and aren't
  # linked, so this compares with them in.
  crates normal | cut -f 1 | sort -u >"$work/cargo"
  sed -n 's|^- \[\([^]]*\)\](https://crates\.io/.*|\1|p' "$root/docs/third-party-notices.md" | sort -u >"$work/notices"
  diff=$(diff "$work/cargo" "$work/notices") ||
    die "test: the crates (<) and docs/third-party-notices.md (>) differ:"$'\n'"$diff"
  echo "ok   the crates are the ones docs/third-party-notices.md lists"

  mkdir "$work/bin"
  echo stand-in >"$work/bin/rekey.exe"
  cp "$webview/WebView2Loader.dll" "$work/bin"
  make_sbom 1.2.3 "$work/bin" "$work/sbom.json"
  jq -e --arg exe "$(sha256 "$work/bin/rekey.exe")" '
    (.packages | map({key: .name, value: .}) | from_entries) as $by
    | $by.rekey.versionInfo == "1.2.3" and $by.rekey.checksums[0].checksumValue == $exe
    and ($by | has("serde") and has("ureq") and has("Microsoft.Web.WebView2") and has("rust-std"))
    and all(.packages[].checksums[]; .checksumValue | test("^[0-9a-f]{64}$"))
    # A test crate, a build crate, a proc macro, and Rekey'"'"'s own crates.
    and ($by | (has("proptest") or has("embed-resource") or has("serde_derive") or has("rekey-core")) | not)
  ' "$work/sbom.json" >/dev/null || die "test: the SBOM of a stand-in rekey.exe is wrong"
  echo "ok   the SBOM lists the linked crates and no others"

  echo changed >"$work/bin/WebView2Loader.dll"
  if (make_sbom 1.2.3 "$work/bin" "$work/sbom.json") >/dev/null 2>&1; then
    die "test: an unknown WebView2Loader.dll passed"
  fi
  echo "ok   an unknown WebView2Loader.dll is refused"
  rm -rf "$work"
  echo "All SBOM tests passed"
}

case ${1:-} in
make)
  [[ $# == 4 ]] || die "usage: sbom.sh make VERSION BIN_DIR OUT"
  make_sbom "$2" "$3" "$4"
  ;;
test) selftest ;;
*)
  echo "usage: sbom.sh make VERSION BIN_DIR OUT | test" >&2
  exit 2
  ;;
esac
