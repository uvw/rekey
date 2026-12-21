#!/usr/bin/env bash
# Sets up the GitHub environments, secrets, and variables the release workflows
# need on uvw/rekey, as docs/releasing.md ("One-time setup") describes:
#
#   release-approval  You as the required reviewer, no secrets.
#   release           The signing and publishing secrets.
#   release-please    RELEASE_PLEASE_TOKEN and COPILOT_TOKEN.
#
# Each takes main only. A run started on a tag uses that tag's own workflow
# file, so an old tag could skip a protection added since.
#
# With no names, it creates or corrects the three environments, then sets each
# required secret that isn't set yet: RELEASE_PLEASE_TOKEN and
# REKEY_UPDATE_SIGNING_KEY. Then it lists every optional secret and variable
# and whether it's set. Name a secret to set or renew it. Give a variable as
# NAME=value, or as NAME= to delete it.
#
#   Secrets:   RELEASE_PLEASE_TOKEN REKEY_UPDATE_SIGNING_KEY WINGET_TOKEN
#              PARTNER_CENTER_TENANT_ID PARTNER_CENTER_SELLER_ID
#              PARTNER_CENTER_CLIENT_ID PARTNER_CENTER_CLIENT_SECRET
#              SIGNPATH_API_TOKEN CHOCOLATEY_API_KEY COPILOT_TOKEN
#   Variables: WINGET_ENABLED STORE_PRODUCT_ID SIGNPATH_ORGANIZATION_ID
#              CHOCOLATEY_ENABLED
#              MSIX_IDENTITY_NAME MSIX_PUBLISHER MSIX_PUBLISHER_DISPLAY_NAME
#              MSIX_DISPLAY_NAME
#
# GitHub makes tokens only in the browser, so the script opens each token's
# page with its fields filled in, then reads the token you paste. It never
# prints a secret or puts one on a command line, even under bash -x.
# --dry-run reads what's on GitHub and checks the update key, then prints what
# it would change, and changes nothing.
#
# GitHub gives a private repository on the Free plan no environments, so the
# script stops while the repository is private, except in a dry run.
#
# The update key is the minisign key file you keep outside the repository. Give
# its path with --key-file or REKEY_UPDATE_KEY_FILE; otherwise the script asks
# for it when it needs it.
#
# Usage: tools/release-setup.sh [--dry-run] [--key-file PATH] [NAME | NAME=value ...]
# Env:   REKEY_REPO (default uvw/rekey) and REKEY_UPDATE_KEY_FILE
set -euo pipefail

repo=${REKEY_REPO:-uvw/rekey}
owner=${repo%%/*}
root=$(cd "$(dirname "$0")/.." && pwd)
pub_file=$root/crates/rekey-update/rekey-update.pub

secrets=(RELEASE_PLEASE_TOKEN REKEY_UPDATE_SIGNING_KEY WINGET_TOKEN
  PARTNER_CENTER_TENANT_ID PARTNER_CENTER_SELLER_ID PARTNER_CENTER_CLIENT_ID
  PARTNER_CENTER_CLIENT_SECRET SIGNPATH_API_TOKEN CHOCOLATEY_API_KEY COPILOT_TOKEN)
required=(RELEASE_PLEASE_TOKEN REKEY_UPDATE_SIGNING_KEY)
variables=(WINGET_ENABLED STORE_PRODUCT_ID SIGNPATH_ORGANIZATION_ID CHOCOLATEY_ENABLED
  MSIX_IDENTITY_NAME MSIX_PUBLISHER MSIX_PUBLISHER_DISPLAY_NAME MSIX_DISPLAY_NAME)

say() { printf '%s\n' "$*"; }
die() {
  printf 'release-setup: %s\n' "$*" >&2
  exit 1
}
usage() { awk 'NR > 1 && /^#/ { sub(/^# ?/, ""); print; next } NR > 1 { exit }' "$0"; }
is_one_of() {
  local word=$1
  shift
  [[ " $* " == *" $word "* ]]
}

# The environment that holds a secret. The release-please and release notes
# jobs run on every push to main, so their tokens live apart from the signing
# secrets.
secret_env() {
  case $1 in
  RELEASE_PLEASE_TOKEN | COPILOT_TOKEN) echo release-please ;;
  *) echo release ;;
  esac
}

dry_run=false
key_file=${REKEY_UPDATE_KEY_FILE:-}
wanted_secrets=()
wanted_vars=()
while (($#)); do
  arg=$1
  shift
  case $arg in
  -n | --dry-run) dry_run=true ;;
  --key-file)
    (($#)) || die "--key-file needs a path"
    key_file=$1
    shift
    ;;
  --key-file=*) key_file=${arg#*=} ;;
  -h | --help)
    usage
    exit 0
    ;;
  -*) die "unknown option $arg; see --help" ;;
  *=*)
    is_one_of "${arg%%=*}" "${variables[@]}" || die "${arg%%=*} isn't a variable this script sets; see --help"
    wanted_vars+=("$arg")
    ;;
  *)
    if is_one_of "$arg" "${variables[@]}"; then
      die "$arg is a variable: give its value as $arg=value, or $arg= to delete it"
    fi
    is_one_of "$arg" "${secrets[@]}" || die "$arg isn't a secret this script sets; see --help"
    wanted_secrets+=("$arg")
    ;;
  esac
done

open_url() {
  say "   $1"
  if command -v rundll32.exe >/dev/null 2>&1; then
    # Git Bash: Windows' URL handler opens the default browser with no shell in
    # between, so the & in a query stays. cmd's start cuts the URL at the first
    # &, and explorer.exe opens a folder window for a query.
    rundll32.exe url.dll,FileProtocolHandler "$1"
  elif command -v open >/dev/null 2>&1; then
    open "$1"
  elif command -v xdg-open >/dev/null 2>&1; then
    xdg-open "$1" >/dev/null 2>&1
  fi
}

# read_secret LABEL reads a value without echoing it, into the variable value.
read_secret() {
  value=
  while [[ -z $value ]]; do
    read -rsp "   Paste the $1 (it isn't shown): " value </dev/tty
    printf '\n'
  done
}

# save_secret NAME stores the variable value as the secret NAME in its
# environment. The value goes through a pipe from a builtin, so it never shows
# in a process list.
save_secret() {
  local env
  env=$(secret_env "$1")
  printf '%s' "$value" | gh secret set "$1" -R "$repo" --env "$env"
  value=
  have["$1"]=1
  say "   saved $1 in the $env environment"
}

command -v gh >/dev/null 2>&1 || die "the GitHub CLI (gh) isn't installed"
gh auth status >/dev/null 2>&1 || die "gh isn't signed in: run gh auth login"
IFS='|' read -r login user_id < <(gh api user --jq '"\(.login)|\(.id)"') ||
  die "can't read the signed-in GitHub user"
IFS='|' read -r private admin < <(gh api "repos/$repo" --jq '"\(.private)|\(.permissions.admin)"' 2>/dev/null) ||
  die "can't read $repo; check REKEY_REPO and gh's access"
[[ $admin == true ]] || die "$login isn't an admin of $repo, so it can't set up environments"
if $dry_run; then say "Dry run: nothing on GitHub changes."; fi

if [[ $private == true ]]; then
  say ""
  say "$repo is private. GitHub gives a private repository on the Free plan no"
  say "environments, and required reviewers need a public repository on every plan"
  say "but Enterprise. A release then has no approval step, and its secrets have no"
  say "branch rule. Make the repository public first (docs/releasing.md,"
  say "\"Repository settings\"), then run this again."
  $dry_run || exit 1
  say "The dry run goes on and shows what a run would do once it's public."
fi

today=$(date +%Y-%m-%d)

# GitHub reads that change nothing. Each one fails while an environment doesn't
# exist, which counts as empty.
declare -A have=()
for env in release release-please; do
  while IFS= read -r name; do
    if [[ -n $name && $(secret_env "$name") == "$env" ]]; then have["$name"]=1; fi
  done < <(gh secret list -R "$repo" --env "$env" --json name -q '.[].name' 2>/dev/null || true)
done
declare -A vars=()
while IFS='|' read -r name val; do
  if [[ -n $name ]]; then vars["$name"]=$val; fi
done < <(gh variable list -R "$repo" --json name,value -q '.[] | "\(.name)|\(.value)"' 2>/dev/null || true)

# ensure_env NAME REVIEWER_ID REF... creates or corrects an environment.
# REVIEWER_ID is a user ID, or - for none. Each REF is branch:NAME or tag:NAME,
# the refs that may deploy to it.
ensure_env() {
  local name=$1 reviewer=$2 state exists=true
  shift 2
  local want_reviewers=${reviewer/-/}
  state=$(gh api "repos/$repo/environments/$name" --jq '[
      ([.protection_rules[]? | select(.type == "required_reviewers") | .reviewers[]?.reviewer.id | tostring] | join(",")),
      ([.protection_rules[]? | select(.type == "required_reviewers") | .prevent_self_review][0] // false | tostring),
      (.deployment_branch_policy.custom_branch_policies // false | tostring)
    ] | join("|")' 2>/dev/null) || exists=false

  local reviewers='' self_review_blocked=false custom=false
  $exists && IFS='|' read -r reviewers self_review_blocked custom <<<"$state"
  if $exists && [[ $reviewers == "$want_reviewers" && $self_review_blocked == false && $custom == true ]]; then
    say "   $name exists with the right reviewers and branch rule"
  else
    local body
    if [[ -n $want_reviewers ]]; then
      body='{"reviewers":[{"type":"User","id":'$want_reviewers'}],"prevent_self_review":false,'
    else
      body='{"reviewers":null,'
    fi
    body+='"deployment_branch_policy":{"protected_branches":false,"custom_branch_policies":true}}'
    if $dry_run; then
      $exists && say "   $name has reviewers [${reviewers:-none}] and custom branch rule $custom"
      say "   would PUT repos/$repo/environments/$name $body"
    else
      gh api -X PUT "repos/$repo/environments/$name" --input - <<<"$body" >/dev/null
      say "   $($exists && echo updated || echo created) $name"
      # PUT can leave reviewers someone added by hand, and an extra reviewer on
      # release would mean an approval per job.
      reviewers=$(gh api "repos/$repo/environments/$name" --jq '[.protection_rules[]? | select(.type == "required_reviewers") | .reviewers[]?.reviewer.id | tostring] | join(",")')
      [[ $reviewers == "$want_reviewers" ]] ||
        die "$name still has reviewers [$reviewers]; fix them under Settings, Environments, $name"
    fi
  fi

  local -A policies=()
  local line
  if $exists; then
    while IFS= read -r line; do
      [[ -n $line ]] && policies["${line%|*}"]=${line##*|}
    done < <(gh api "repos/$repo/environments/$name/deployment-branch-policies" \
      --jq '.branch_policies[] | "\(.type // "branch"):\(.name)|\(.id)"')
  fi
  local ref
  for ref in "$@"; do
    if [[ -n ${policies[$ref]:-} ]]; then
      say "   $name allows $ref"
      unset 'policies[$ref]'
    elif $dry_run; then
      say "   would allow $ref to deploy to $name"
    else
      gh api -X POST "repos/$repo/environments/$name/deployment-branch-policies" \
        -f name="${ref#*:}" -f type="${ref%%:*}" >/dev/null
      say "   allowed $ref to deploy to $name"
    fi
  done
  # A ref beyond the expected ones could reach the environment's secrets, so
  # say so rather than leave it unseen. Deleting is left to you.
  for ref in "${!policies[@]}"; do
    say "   WARNING: $name also allows $ref. Remove it unless you meant it:"
    say "     gh api -X DELETE repos/$repo/environments/$name/deployment-branch-policies/${policies[$ref]}"
  done
}

say ""
say "1. Environments"
ensure_env release-approval "$user_id" branch:main
ensure_env release - branch:main
ensure_env release-please - branch:main

# Each set_* function sets one secret, or says what it would do in a dry run.

set_release_please_token() {
  say "   A fine-grained token for $repo with Contents and Pull requests set to"
  say "   read and write, which release-please needs to push its branch, open the"
  say "   release pull request, label it, and tag the release. Opened with your"
  say "   token, the pull request's checks start without an approval. The page"
  say "   opens with the name, owner, expiry, and both permissions filled in. Under"
  say "   Repository access, choose \"Only select repositories\" and pick $repo,"
  say "   then Generate token and copy it."
  local url="https://github.com/settings/personal-access-tokens/new?name=rekey+release-please+$today&description=release-please+opens+the+Rekey+release+pull+request&target_name=$owner&expires_in=366&contents=write&pull_requests=write"
  if $dry_run; then
    say "   would open $url"
    say "   and save the pasted token in the release-please environment"
    return
  fi
  open_url "$url"
  read_secret "release-please token"
  local push
  push=$(GH_TOKEN=$value gh api "repos/$repo" -q .permissions.push 2>/dev/null) || push=
  [[ $push == true ]] || die "that token can't write to $repo; check its repository access and Contents permission"
  GH_TOKEN=$value gh api "repos/$repo/pulls?per_page=1" >/dev/null 2>&1 ||
    die "that token can't read $repo's pull requests; check its Pull requests permission"
  save_secret RELEASE_PLEASE_TOKEN
}

# The key file's second line is minisign's secret key in base64: the signature
# algorithm (2 bytes), the KDF (2), the checksum algorithm (2), the KDF's salt
# (32) and limits (16), the key ID (8), the Ed25519 secret key (64), whose last
# 32 bytes are the public key, and a checksum (32). The public key file's second
# line is the algorithm (2), the key ID (8), and the public key (32).
key_hex() { sed -n 2p "$1" | tr -d '\r' | base64 -d 2>/dev/null | od -An -v -tx1 | tr -d ' \n'; }

# signing_key prints the key as the release job reads it. The Rust minisign
# crate marks a key without a password as scrypt ("Sc"), and the minisign the
# job runs then asks for a password. Marking it "no KDF" changes nothing else:
# the checksum doesn't cover those bytes.
signing_key() {
  sed -n 1p "$key_file" | tr -d '\r'
  xxd -r -p <<<"${sk:0:4}0000${sk:8}" | base64 -w0
  printf '\n'
}

# check_signing_key signs a scratch file with that key and checks it against
# the .pub file, as the release job does. It needs minisign, and skips without.
check_signing_key() {
  local minisign=${MINISIGN:-minisign}
  if ! command -v "$minisign" >/dev/null 2>&1; then
    say "   minisign isn't on PATH (or in MINISIGN), so the test signature is skipped"
    return
  fi
  local dir
  dir=$(mktemp -d)
  # shellcheck disable=SC2064 # expands now, so the trap removes this folder
  trap "rm -rf '$dir'" EXIT
  (umask 077 && signing_key >"$dir/update.key")
  printf 'rekey release-setup test\n' >"$dir/test.txt"
  "$minisign" -S -s "$dir/update.key" -m "$dir/test.txt" -t test.txt </dev/null >/dev/null 2>&1 ||
    die "minisign can't sign with the key as it would be saved"
  "$minisign" -V -p "$pub_file" -m "$dir/test.txt" >/dev/null 2>&1 ||
    die "minisign signed, but the signature fails against crates/rekey-update/rekey-update.pub"
  rm -rf "$dir"
  trap - EXIT
  say "   minisign signed a test file with it, and the signature checks out."
}

set_signing_key() {
  if [[ -z $key_file ]]; then
    read -rp "   Path of the update key file, rekey-update.key: " key_file </dev/tty ||
      die "no update key file; give its path with --key-file PATH or REKEY_UPDATE_KEY_FILE"
    [[ -n $key_file ]] || die "no update key file; give its path with --key-file PATH or REKEY_UPDATE_KEY_FILE"
  fi
  if command -v cygpath >/dev/null 2>&1; then key_file=$(cygpath -u "$key_file"); fi
  [[ -f $key_file ]] || die "no update key at $key_file; check the path given with --key-file or REKEY_UPDATE_KEY_FILE"
  command -v xxd >/dev/null 2>&1 || die "xxd isn't installed; Git for Windows ships it"
  say "   The minisign key in $key_file."
  local pk
  sk=$(key_hex "$key_file")
  pk=$(key_hex "$pub_file")
  [[ ${#sk} -eq 316 && ${sk:0:4} == 4564 ]] ||
    die "$key_file isn't an Ed25519 minisign secret key; make one as docs/contributing.md describes"
  [[ ${sk:4:4} == 0000 || ${sk:4:4} == 5363 ]] || die "$key_file uses a KDF minisign doesn't know"
  # A key that matches the .pub file has no password, since a password
  # encrypts the key ID and the secret key. The checksum proves nothing: the
  # Rust crate and minisign before 2.0 leave it zero on a key without a
  # password, and minisign skips it on one. A key that doesn't match has a
  # password when it names scrypt and its checksum isn't the Rust crate's zero.
  if [[ ${#pk} -ne 84 || ${sk:108:16} != "${pk:4:16}" || ${sk:188:64} != "${pk:20:64}" ]]; then
    if [[ ${sk:4:4} == 5363 && ${sk:252:64} == *[!0]* ]]; then
      die "$key_file has a password, which the release job can't type; make a key as docs/contributing.md describes"
    fi
    die "$key_file isn't the key in crates/rekey-update/rekey-update.pub, the key rekey.exe trusts"
  fi
  say "   It matches crates/rekey-update/rekey-update.pub and has no password."
  if [[ ${sk:4:4} == 5363 ]]; then
    say "   Its header names scrypt though nothing is encrypted, so it's saved marked"
    say "   as having no password, which minisign needs. The file stays as it is."
  fi
  check_signing_key
  if $dry_run; then
    sk=
    say "   would save it in the release environment"
    return
  fi
  signing_key | gh secret set REKEY_UPDATE_SIGNING_KEY -R "$repo" --env release
  sk=
  have[REKEY_UPDATE_SIGNING_KEY]=1
  say "   saved REKEY_UPDATE_SIGNING_KEY in the release environment"
}

set_winget_token() {
  say "   A classic token with the public_repo and workflow scopes. The winget job"
  say "   opens pull requests on microsoft/winget-pkgs from your fork, which a"
  say "   fine-grained token can't do. komac first syncs the fork, and GitHub"
  say "   refuses that without the workflow scope when winget-pkgs changed its own"
  say "   workflows. The page opens with both scopes ticked; set an expiry, then"
  say "   Generate token and copy it."
  local url="https://github.com/settings/tokens/new?scopes=public_repo,workflow&description=rekey+winget+releases+$today"
  local fork_exists=true
  gh repo view "$login/winget-pkgs" >/dev/null 2>&1 || fork_exists=false
  if $dry_run; then
    if $fork_exists; then
      say "   $login/winget-pkgs exists"
    else
      say "   would fork microsoft/winget-pkgs to $login/winget-pkgs"
    fi
    say "   would open $url"
    say "   and save the pasted token in the release environment"
    return
  fi
  if ! $fork_exists; then
    gh repo fork microsoft/winget-pkgs --clone=false --default-branch-only >/dev/null
    say "   forked microsoft/winget-pkgs to $login/winget-pkgs"
  fi
  open_url "$url"
  read_secret "winget token"
  local scopes
  scopes=$(GH_TOKEN=$value gh api -i user 2>/dev/null | tr -d '\r' | sed -n 's/^[Xx]-[Oo][Aa]uth-[Ss]copes: //p') || scopes=
  local scope
  for scope in public_repo workflow; do
    [[ ",${scopes// /}," == *,$scope,* ]] || die "that token lacks the $scope scope (it has: ${scopes:-none})"
  done
  save_secret WINGET_TOKEN
}

set_copilot_token() {
  say "   A fine-grained token of your account with the account permission Copilot"
  say "   Requests and no repository access. The release notes job runs Copilot CLI"
  say "   with it, and each run spends Copilot AI credits from your account"
  say "   (docs/releasing.md). The page opens with the name, owner, expiry, and the"
  say "   permission filled in; Generate token and copy it."
  local url="https://github.com/settings/personal-access-tokens/new?name=rekey+release+notes+$today&description=Copilot+CLI+writes+the+Rekey+release+notes&target_name=$login&expires_in=366&copilot_requests=write"
  if $dry_run; then
    say "   would open $url"
    say "   and save the pasted token in the release-please environment"
    return
  fi
  open_url "$url"
  read_secret "Copilot token"
  # Checking the Copilot Requests permission itself would spend a request.
  local who
  who=$(GH_TOKEN=$value gh api user -q .login 2>/dev/null) || who=
  [[ -n $who ]] || die "GitHub doesn't accept that token"
  say "   GitHub accepts it as $who's token."
  save_secret COPILOT_TOKEN
}

# For the secrets that come from Partner Center or SignPath rather than from a
# GitHub token page.
set_pasted() {
  local name=$1 where=$2
  say "   $where"
  if $dry_run; then
    say "   would ask for it and save it in the release environment"
    return
  fi
  read_secret "value of $name"
  save_secret "$name"
}

# without_xtrace COMMAND... runs a command with xtrace off, then turns it back
# on if it was on, so a bash -x run doesn't print the secrets it handles.
without_xtrace() {
  local xtrace=${-//[^x]/}
  { set +x; } 2>/dev/null
  "$@"
  if [[ -n $xtrace ]]; then set -x; fi
}

# Every secret the script reads, checks, or saves goes through here.
set_secret() {
  case $1 in
  RELEASE_PLEASE_TOKEN) set_release_please_token ;;
  REKEY_UPDATE_SIGNING_KEY) set_signing_key ;;
  WINGET_TOKEN) set_winget_token ;;
  COPILOT_TOKEN) set_copilot_token ;;
  PARTNER_CENTER_TENANT_ID) set_pasted "$1" "The tenant ID of the Microsoft Entra application in Partner Center." ;;
  PARTNER_CENTER_SELLER_ID) set_pasted "$1" "Your seller ID, under Partner Center's Account settings." ;;
  PARTNER_CENTER_CLIENT_ID) set_pasted "$1" "The client ID of the Microsoft Entra application in Partner Center." ;;
  PARTNER_CENTER_CLIENT_SECRET) set_pasted "$1" "A key of the Microsoft Entra application in Partner Center." ;;
  SIGNPATH_API_TOKEN) set_pasted "$1" "An API token of a SignPath submitter for the rekey project." ;;
  CHOCOLATEY_API_KEY) set_pasted "$1" "The API key on your community.chocolatey.org account page." ;;
  esac
}

say ""
say "2. Secrets"
n=0
if ((${#wanted_secrets[@]})); then
  for name in "${wanted_secrets[@]}"; do
    n=$((n + 1))
    say "2.$n. $name ($(secret_env "$name") environment)"
    without_xtrace set_secret "$name"
  done
else
  for name in "${required[@]}"; do
    n=$((n + 1))
    say "2.$n. $name ($(secret_env "$name") environment)"
    if [[ -n ${have[$name]:-} ]]; then
      say "   already set; name it to renew it"
    else
      without_xtrace set_secret "$name"
    fi
  done
fi
# A dry run counts the secrets it would set, so the variables below see them.
if $dry_run; then
  for name in "${required[@]}" "${wanted_secrets[@]}"; do have["$name"]=1; done
fi

# Each variable turns a route on, so it waits for the secrets that route reads.
needs_secrets() {
  case $1 in
  WINGET_ENABLED) echo WINGET_TOKEN ;;
  STORE_PRODUCT_ID) echo PARTNER_CENTER_TENANT_ID PARTNER_CENTER_SELLER_ID PARTNER_CENTER_CLIENT_ID PARTNER_CENTER_CLIENT_SECRET ;;
  SIGNPATH_ORGANIZATION_ID) echo SIGNPATH_API_TOKEN ;;
  CHOCOLATEY_ENABLED) echo CHOCOLATEY_API_KEY ;;
  esac
}

if ((${#wanted_vars[@]})); then
  say ""
  say "3. Variables"
  for pair in "${wanted_vars[@]}"; do
    name=${pair%%=*} val=${pair#*=}
    if [[ -z $val ]]; then
      if [[ -z ${vars[$name]+x} ]]; then
        say "   $name isn't set"
      elif $dry_run; then
        say "   would delete $name"
      else
        gh variable delete "$name" -R "$repo"
        say "   deleted $name"
      fi
      unset 'vars[$name]'
      continue
    fi
    [[ $name != WINGET_ENABLED || $val == true ]] || die "WINGET_ENABLED is true or unset; give WINGET_ENABLED= to turn winget off"
    [[ $name != CHOCOLATEY_ENABLED || $val == true ]] || die "CHOCOLATEY_ENABLED is true or unset; give CHOCOLATEY_ENABLED= to turn Chocolatey off"
    for need in $(needs_secrets "$name"); do
      [[ -n ${have[$need]:-} ]] || die "$name turns on a job that reads $need, which isn't set; set it first"
    done
    if [[ ${vars[$name]-} == "$val" ]]; then
      say "   $name is already $val"
    elif $dry_run; then
      say "   would set $name to $val"
    else
      gh variable set "$name" -R "$repo" --body "$val"
      say "   set $name to $val"
    fi
    vars["$name"]=$val
  done
fi

say ""
if $dry_run; then
  say "Every secret and variable the release workflows read, after a real run:"
else
  say "Every secret and variable the release workflows read:"
fi
for name in "${secrets[@]}"; do
  state="not set"
  [[ -n ${have[$name]:-} ]] && state="set"
  is_one_of "$name" "${required[@]}" || state+=", optional"
  printf '   %-30s %-16s %s\n' "$name" "$(secret_env "$name")" "$state"
done
for name in "${variables[@]}"; do
  state="not set"
  [[ $name == MSIX_* ]] && state+=", the workflow's default applies"
  [[ -n ${vars[$name]+x} ]] && state="= ${vars[$name]}"
  printf '   %-30s %-16s %s\n' "$name" "variable" "$state"
done
say ""
if $dry_run; then say "Dry run done. Nothing changed."; else say "Done."; fi
