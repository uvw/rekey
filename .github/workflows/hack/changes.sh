#!/usr/bin/env bash
# Decides which of CI's slower jobs a change needs, and writes each answer to
# GITHUB_OUTPUT. A pull request compares with its base, a push with the commit
# before it, and anything else runs every job. So does release-please's pull
# request, plus one of its own, and a release's call, whatever event started the
# release.
#
#   (no argument)  reads EVENT, BEFORE, HEAD_REF, HEAD_REPO, PR_AUTHOR, OWNER,
#                  and RELEASE_REVISION, with GITHUB_REPOSITORY, from ci.yml's
#                  changes job, run in the checkout.
#   test           checks which pull requests count as release-please's, and
#                  that it and a release's call run every job.
set -euo pipefail

out() { echo "$1=$2" | tee -a "${GITHUB_OUTPUT:-/dev/null}"; }

# release_pr succeeds for release-please's pull request. Anyone can name a
# fork's branch release-please--*, so the branch must also be in this
# repository, and the pull request opened by the owner, whose
# RELEASE_PLEASE_TOKEN release-please uses, or by github-actions[bot], which
# release-please is without that token.
release_pr() {
  [[ $EVENT == pull_request && $HEAD_REF == release-please--* && $HEAD_REPO == "$GITHUB_REPOSITORY" ]] &&
    [[ $PR_AUTHOR == "$OWNER" || $PR_AUTHOR == "github-actions[bot]" ]]
}

changes() {
  # A called workflow sees its caller's event, so this comes first.
  if [[ -n $RELEASE_REVISION ]]; then
    out release-pr false
    out rust true
    out notices true
    out site true
    out packages true
    return
  fi
  # The version it bumps can break a test, and its merge starts the release, so
  # every job the release runs must pass here first.
  if release_pr; then
    out release-pr true
    out rust true
    out notices true
    out site true
    out packages true
    return
  fi
  out release-pr false
  local base files
  if [[ $EVENT == pull_request ]]; then
    # The merge commit's first parent is the base branch.
    base=HEAD^1
  elif [[ $EVENT == push && ! $BEFORE =~ ^0*$ ]] && git cat-file -e "$BEFORE^{commit}" 2>/dev/null; then
    base=$BEFORE
  else
    out rust true
    out notices true
    out site true
    out packages true
    return
  fi
  files=$(git diff --name-only "$base" HEAD)
  match() { if grep -qE "$2" <<<"$files"; then out "$1" true; else out "$1" false; fi; }
  local ci='\.github/workflows/(ci\.yml|hack/changes\.sh)$'
  # A test compares the Store package's languages with the app's.
  match rust "^(crates/|assets/|installer/msix/AppxManifest\.xml$|third_party/|\.cargo/|Cargo\.(toml|lock)$|rust-toolchain\.toml$|rustfmt\.toml$|tools/smoke-test\.ps1$|installer/test-helpers\.ps1$|$ci)"
  match notices "^(crates/[^/]+/Cargo\.toml$|Cargo\.(toml|lock)$|rust-toolchain\.toml$|tools/about/|third_party/|\.github/workflows/hack/sbom\.sh$|docs/third-party-notices\.md$|$ci)"
  # site/src/pages.ts lists the repository files the site reads.
  match site "^(site/|docs/(design|security|privacy)\.md$|tools/\.nvmrc$|\.github/release-please-manifest\.json$|\.github/workflows/pages\.yml$|$ci)"
  match packages "^(installer/(chocolatey/|scoop/|test-packages\.ps1$)|$ci)"
}

selftest() {
  local GITHUB_REPOSITORY=uvw/rekey GITHUB_OUTPUT=/dev/null OWNER=uvw
  local EVENT HEAD_REF HEAD_REPO PR_AUTHOR BEFORE RELEASE_REVISION name want c got
  local cases=(
    "release-please's pull request|pull_request release-please--branches--main uvw/rekey uvw|yes"
    "release-please's pull request without its token|pull_request release-please--branches--main uvw/rekey github-actions[bot]|yes"
    "a fork's release-please--* branch|pull_request release-please--x someone/rekey someone|no"
    "a release-please--* branch in a fork of the owner's|pull_request release-please--x uvw-fork/rekey uvw|no"
    "another author's release-please--* branch here|pull_request release-please--x uvw/rekey someone|no"
    "another branch|pull_request fix/thing uvw/rekey uvw|no"
    "a push|push release-please--x uvw/rekey uvw|no"
  )
  for c in "${cases[@]}"; do
    name=${c%%|*}
    want=${c##*|}
    c=${c#*|}
    read -r EVENT HEAD_REF HEAD_REPO PR_AUTHOR <<<"${c%|*}"
    if release_pr; then got=yes; else got=no; fi
    [[ $got == "$want" ]] || {
      echo "::error::test: $name counted as release-please's: $got, expected $want" >&2
      exit 1
    }
    echo "ok   $name: $want"
  done

  local every='rust=true notices=true site=true packages=true'
  cases=(
    "release-please's pull request|pull_request release-please--branches--main uvw/rekey uvw||release-pr=true $every"
    "a release's call|push main uvw/rekey uvw|0123abc|release-pr=false $every"
  )
  BEFORE=
  for c in "${cases[@]}"; do
    IFS='|' read -r name c RELEASE_REVISION want <<<"$c"
    read -r EVENT HEAD_REF HEAD_REPO PR_AUTHOR <<<"$c"
    got=$(changes | paste -sd ' ' -)
    [[ $got == "$want" ]] || {
      echo "::error::test: $name gave '$got', expected '$want'" >&2
      exit 1
    }
    echo "ok   $name runs every job"
  done
  echo "All changes tests passed"
}

case ${1:-} in
'') changes ;;
test) selftest ;;
*)
  echo "usage: changes.sh [test]" >&2
  exit 2
  ;;
esac
