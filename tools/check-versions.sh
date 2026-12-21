#!/usr/bin/env bash
# Fails when a version release-please writes by marker disagrees with Cargo.toml.
#
# release-please-config.json lists the files under its "generic" extra-files. In
# each, a line ending in `x-release-please-version`, and every line between
# `x-release-please-start-version` and `x-release-please-end`, must carry only
# the expected version. release-please replaces one version per line, so a line
# with two would go stale; this check catches that too.
#
# The expected version is Cargo.toml's [workspace.package] version. Before the
# first release Cargo.toml stays at 0.1.0 while the marked lines already say the
# config's initial-version, so whenever Cargo.toml sorts below initial-version,
# initial-version is expected instead.
#
# Run it from the repository root. It needs jq.
set -euo pipefail

config=.github/release-please-config.json
[[ -f $config ]] || config=.github/drafts/release-please-config.json

cargo=$(awk '
  /^\[/ { section = ($0 == "[workspace.package]") }
  section && /^version *=/ { gsub(/.*= *"|".*/, ""); print; exit }
' Cargo.toml)
[[ -n $cargo ]] || { echo "No [workspace.package] version in Cargo.toml" >&2; exit 1; }

initial=$(jq -r '."initial-version" // empty' "$config" | tr -d '\r')
expected=$cargo
if [[ -n $initial && $cargo != "$initial" ]] &&
  [[ $(printf '%s\n%s\n' "$cargo" "$initial" | sort -V | head -n1) == "$cargo" ]]; then
  expected=$initial
fi

status=0
mapfile -t files < <(jq -r '.packages[]."extra-files"[] | select(.type == "generic") | .path' "$config" | tr -d '\r')
for file in "${files[@]}"; do
  found=$(awk -v file="$file" '
    /x-release-please-end/ { block = 0; next }
    /x-release-please-start-version/ { block = 1; next }
    block || /x-release-please-version/ {
      line = $0
      while (match(line, /[0-9]+\.[0-9]+\.[0-9]+/)) {
        print file ":" FNR ": " substr(line, RSTART, RLENGTH)
        line = substr(line, RSTART + RLENGTH)
      }
    }
  ' "$file")
  if [[ -z $found ]]; then
    echo "$file: no version marker, so release-please won't update it" >&2
    status=1
    continue
  fi
  while IFS= read -r hit; do
    if [[ ${hit##* } != "$expected" ]]; then
      echo "$hit, expected $expected" >&2
      status=1
    fi
  done <<<"$found"
done

if ((status == 0)); then
  echo "Every marked version is $expected (Cargo.toml: $cargo)."
fi
exit "$status"
