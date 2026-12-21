#!/usr/bin/env bash
# Runs tools/release-setup.sh under bash -x with fake secrets and a fake gh, and
# fails if the trace shows a secret. It checks that gh received each secret, so
# the secret paths really ran. It also checks that the update key check takes a
# key without a password from either minisign and names the problem with any
# other key. Nothing reaches GitHub.
#
# The keys in tools/release-setup-fixtures are throwaway test keys that nothing
# trusts, made by the real generators:
#
#   rust-crate          the minisign crate 0.7's generate_unencrypted_keypair,
#                       saved with to_box: marked scrypt, a zero checksum
#   minisign            minisign 2.0.1 -G -W -E: no KDF, a real checksum
#   minisign-password   minisign 2.0.1 -G -E, with a password
#   minisign-slh-dsa    minisign 2.0.1 -G -W, an SLH-DSA key
#
# Run it from the repository root. It needs xxd, which Git for Windows ships.
# Set MINISIGN to a minisign binary to have the script sign with each key it
# takes.
# Usage: bash tools/release-setup-test.sh [path to release-setup.sh]
set -euo pipefail

script=${1:-tools/release-setup.sh}
[[ -f $script ]] || {
  echo "No $script; run this from the repository root" >&2; exit 1
}

dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT

# The script finds rekey-update.pub from its own folder, so it runs from a copy
# beside a test key's .pub file. read_secret reads the terminal; the copy reads
# a file.
mkdir -p "$dir/repo/tools" "$dir/repo/crates/rekey-update" "$dir/bin"
# shellcheck disable=SC2016 # the copy expands it, not sed
sed 's|</dev/tty|<"$REKEY_TEST_INPUT"|' "$script" >"$dir/repo/tools/release-setup.sh"
grep -q 'REKEY_TEST_INPUT' "$dir/repo/tools/release-setup.sh" ||
  {
    echo "release-setup.sh no longer reads /dev/tty; update this test" >&2; exit 1
  }

token=fake-token-7c1e9b2d4a
printf '%s\n' "$token" >"$dir/input"

fixtures=$(cd "$(dirname "$0")/release-setup-fixtures" && pwd)
key_line() { sed -n 2p "$1" | tr -d '\r'; }
# The secret key's first 32 bytes, in hex. See key_hex in release-setup.sh.
seed_hex() { key_line "$1" | base64 -d | od -An -v -tx1 | tr -d ' \n' | cut -c125-188; }

# The Rust crate's key is marked scrypt, so the script rewrites it before
# saving. The saved copy differs only in the KDF bytes.
cp "$fixtures/rust-crate.test-pub" "$dir/repo/crates/rekey-update/rekey-update.pub"
rust_key=$fixtures/rust-crate.test-key
saved_line=$(key_line "$rust_key" | base64 -d | od -An -v -tx1 | tr -d ' \n' |
  sed 's/^\(....\)..../\10000/' | xxd -r -p | base64 -w0)
secret_hex=$(seed_hex "$rust_key")

# A gh that answers the reads the script makes and logs each secret it's given.
cat >"$dir/bin/gh" <<'EOF'
#!/usr/bin/env bash
case "$*" in
"auth status") ;;
"api user --jq"*) echo "tester|1" ;;
"api user -q .login") echo tester ;;
"api -i user") printf 'HTTP/2.0 200 OK\r\nX-Oauth-Scopes: public_repo, repo, workflow\r\n\r\n{}\n' ;;
*"--jq"*"deployment-branch-policies"* | *"deployment-branch-policies --jq"*)
  printf 'branch:main|1\n'
  [[ $* == *release-please/* ]] || printf 'tag:v*|2\n'
  ;;
"api repos/"*"/environments/release-approval --jq"*) echo "1|false|true" ;;
"api repos/"*"/environments/"*" --jq"*) echo "|false|true" ;;
"api repos/"*" -q .permissions.push") echo true ;;
"api repos/"*"/pulls?per_page=1") echo "[]" ;;
"api repos/"*" --jq"*) echo "false|true" ;;
"secret list"* | "variable list"* | "repo view"*) ;;
"secret set"*) { printf '%s=' "$3"; cat; printf '\n'; } >>"$REKEY_TEST_LOG" ;;
*) echo "fake gh: unexpected: $*" >&2; exit 1 ;;
esac
EOF
# Token pages open in the browser; these stand in for each opener.
for opener in rundll32.exe open xdg-open; do printf '#!/bin/sh\n' >"$dir/bin/$opener"; done
chmod +x "$dir/bin/"*

status=0
PATH="$dir/bin:$PATH" REKEY_TEST_INPUT="$dir/input" REKEY_TEST_LOG="$dir/gh.log" \
  REKEY_UPDATE_KEY_FILE="$rust_key" MINISIGN="${MINISIGN:-$dir/no-minisign}" \
  bash -x "$dir/repo/tools/release-setup.sh" RELEASE_PLEASE_TOKEN REKEY_UPDATE_SIGNING_KEY \
  WINGET_TOKEN PARTNER_CENTER_CLIENT_SECRET COPILOT_TOKEN >"$dir/out" 2>"$dir/trace" || status=$?
if ((status)); then
  echo "release-setup.sh failed with exit code $status:" >&2
  grep -v "$token" "$dir/out" "$dir/trace" | tail -n 20 >&2
  exit 1
fi

failed=0
for secret in "$token" "$secret_hex" "${secret_hex:24:16}" "$(key_line "$rust_key")" "$saved_line"; do
  if grep -qF -- "$secret" "$dir/trace" "$dir/out"; then
    echo "FAIL: the bash -x run printed a secret (${secret:0:6}...)" >&2
    failed=1
  fi
done
for want in "RELEASE_PLEASE_TOKEN=$token" "WINGET_TOKEN=$token" \
  "PARTNER_CENTER_CLIENT_SECRET=$token" "COPILOT_TOKEN=$token" "$saved_line"; do
  grep -qF -- "$want" "$dir/gh.log" || {
    echo "FAIL: gh didn't receive ${want%%=*}" >&2
    failed=1
  }
done

# check_key KEY PUB MESSAGE: a dry run given KEY with --key-file and PUB as
# rekey-update.pub says MESSAGE, and takes the key only when MESSAGE says it
# has no password. An empty KEY gives none, and the script's prompt reads the
# fake token from the input file instead of a path.
check_key() {
  local out status=0 accept=false
  [[ $3 == *"has no password"* ]] && accept=true
  cp "$2" "$dir/repo/crates/rekey-update/rekey-update.pub"
  out=$(PATH="$dir/bin:$PATH" REKEY_TEST_INPUT="$dir/input" REKEY_TEST_LOG="$dir/gh.log" \
    MINISIGN="${MINISIGN:-$dir/no-minisign}" \
    bash "$dir/repo/tools/release-setup.sh" --dry-run ${1:+--key-file "$1"} REKEY_UPDATE_SIGNING_KEY 2>&1) || status=$?
  if $accept && ((status)); then
    echo "FAIL: release-setup.sh refused ${1:-no key file}: ${out##*$'\n'}" >&2
    failed=1
  elif ! $accept && ((!status)); then
    echo "FAIL: release-setup.sh took ${1:-no key file}" >&2
    failed=1
  elif [[ $out != *"$3"* ]]; then
    echo "FAIL: for ${1:-no key file}, release-setup.sh didn't say \"$3\": ${out##*$'\n'}" >&2
    failed=1
  fi
}
check_key "$fixtures/minisign.test-key" "$fixtures/minisign.test-pub" "has no password"
check_key "$fixtures/minisign-password.test-key" "$fixtures/minisign-password.test-pub" "has a password"
check_key "$fixtures/minisign.test-key" "$fixtures/rust-crate.test-pub" "isn't the key in crates/rekey-update/rekey-update.pub"
check_key "$rust_key" "$fixtures/minisign.test-pub" "isn't the key in crates/rekey-update/rekey-update.pub"
check_key "$fixtures/minisign-slh-dsa.test-key" "$fixtures/minisign.test-pub" "isn't an Ed25519 minisign secret key"
check_key "" "$fixtures/rust-crate.test-pub" "no update key at"

((failed)) && exit 1
echo "release-setup.sh printed no secret under bash -x and saved all five. It took"
echo "the keys the minisign crate and minisign make without a password, and named"
echo "a password-protected key, other keys, an SLH-DSA key, and a missing one as such."
