#!/usr/bin/env bash
# Runs tools/release-setup.sh under bash -x with fake secrets and a fake gh, and
# fails if the trace shows a secret. It also checks that gh received each one,
# so the secret paths really ran, and that the update key check names the right
# problem. Nothing reaches GitHub.
#
# Run it from the repository root. It needs xxd and b2sum, which Git for Windows
# ships.
# Usage: bash tools/release-setup-test.sh [path to release-setup.sh]
set -euo pipefail

script=${1:-tools/release-setup.sh}
[[ -f $script ]] || {
  echo "No $script; run this from the repository root" >&2; exit 1
}

dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT

# The script finds rekey-update.pub from its own folder, so it runs from a copy
# beside a fake key. read_secret reads the terminal; the copy reads a file.
mkdir -p "$dir/repo/tools" "$dir/repo/crates/rekey-update" "$dir/bin"
# shellcheck disable=SC2016 # the copy expands it, not sed
sed 's|</dev/tty|<"$REKEY_TEST_INPUT"|' "$script" >"$dir/repo/tools/release-setup.sh"
grep -q 'REKEY_TEST_INPUT' "$dir/repo/tools/release-setup.sh" ||
  {
    echo "release-setup.sh no longer reads /dev/tty; update this test" >&2; exit 1
  }

token=fake-token-7c1e9b2d4a
printf '%s\n' "$token" >"$dir/input"

# A minisign key without a password but marked scrypt, so the script rewrites
# it before saving. Layout: see key_hex in release-setup.sh.
hex() { printf '%s' "$1" | od -An -v -tx1 | tr -d ' \n'; }
b64() { xxd -r -p <<<"$1" | base64 -w0; }
# secret_key KEY_ID SECRET_HALF PUBLIC_HALF prints a key file's second line in hex.
secret_key() {
  local body=$1$2$3
  printf '%s' "45645363$(hex B2)$(printf '11%.0s' {1..32})$(printf '22%.0s' {1..16})$body"
  xxd -r -p <<<"4564$body" | b2sum -l 256 | cut -c1-64
}
write_key() { printf 'untrusted comment: fake secret key\n%s\n' "$(b64 "$2")" >"$1"; }

secret_half=$(hex FAKESECRETKEYFAKESECRETKEYFAKESE)
public_half=$(hex PUBLICKEYPUBLICKEYPUBLICKEYPUBLI)
key_id=0123456789abcdef
sk_hex=$(secret_key "$key_id" "$secret_half" "$public_half")
saved_hex=${sk_hex:0:4}0000${sk_hex:8}
key_line=$(b64 "$sk_hex")
saved_line=$(b64 "$saved_hex")
write_key "$dir/update.key" "$sk_hex"
printf 'untrusted comment: fake public key\n%s\n' "$(b64 "4564$key_id$public_half")" \
  >"$dir/repo/crates/rekey-update/rekey-update.pub"

# The same key with a password: everything after the KDF's limits is scrambled.
scrambled=$(printf '%s' "${sk_hex:108}" | tr 0-9a-f 1-9a-f0)
write_key "$dir/password.key" "${sk_hex:0:108}$scrambled"
# Another key without a password.
write_key "$dir/other.key" "$(secret_key fedcba9876543210 "$secret_half" "$(hex OTHERKEYOTHERKEYOTHERKEYOTHERKEY)")"

# A gh that answers the reads the script makes and logs each secret it's given.
cat >"$dir/bin/gh" <<'EOF'
#!/usr/bin/env bash
case "$*" in
"auth status") ;;
"api user --jq"*) echo "tester|1" ;;
"api -i user") printf 'HTTP/2.0 200 OK\r\nX-Oauth-Scopes: public_repo, repo\r\n\r\n{}\n' ;;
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
  REKEY_UPDATE_KEY_FILE="$dir/update.key" MINISIGN="$dir/no-minisign" \
  bash -x "$dir/repo/tools/release-setup.sh" RELEASE_PLEASE_TOKEN REKEY_UPDATE_SIGNING_KEY \
  WINGET_TOKEN PARTNER_CENTER_CLIENT_SECRET >"$dir/out" 2>"$dir/trace" || status=$?
if ((status)); then
  echo "release-setup.sh failed with exit code $status:" >&2
  grep -v "$token" "$dir/out" "$dir/trace" | tail -n 20 >&2
  exit 1
fi

failed=0
for secret in "$token" "$secret_half" "${secret_half:24:16}" "$key_line" "$saved_line"; do
  if grep -qF -- "$secret" "$dir/trace" "$dir/out"; then
    echo "FAIL: the bash -x run printed a secret (${secret:0:6}...)" >&2
    failed=1
  fi
done
for want in "RELEASE_PLEASE_TOKEN=$token" "WINGET_TOKEN=$token" \
  "PARTNER_CENTER_CLIENT_SECRET=$token" "$saved_line"; do
  grep -qF -- "$want" "$dir/gh.log" || {
    echo "FAIL: gh didn't receive ${want%%=*}" >&2
    failed=1
  }
done

# check_key FILE MESSAGE: the script refuses the key in FILE, given with
# --key-file, and says MESSAGE. An empty FILE gives none, and the script's
# prompt reads the fake token from the input file instead of a path.
check_key() {
  local out
  if out=$(PATH="$dir/bin:$PATH" REKEY_TEST_INPUT="$dir/input" REKEY_TEST_LOG="$dir/gh.log" \
    bash "$dir/repo/tools/release-setup.sh" --dry-run ${1:+--key-file "$1"} REKEY_UPDATE_SIGNING_KEY 2>&1); then
    echo "FAIL: release-setup.sh took ${1:-no key file}" >&2
    failed=1
  elif [[ $out != *"$2"* ]]; then
    echo "FAIL: for ${1:-no key file}, release-setup.sh didn't say \"$2\": ${out##*$'\n'}" >&2
    failed=1
  fi
}
check_key "$dir/password.key" "has a password"
check_key "$dir/other.key" "isn't the key in crates/rekey-update/rekey-update.pub"
check_key "" "no update key at"

((failed)) && exit 1
echo "release-setup.sh printed no secret under bash -x and saved all four, and named"
echo "a password-protected key, another key, and a missing one as such."
