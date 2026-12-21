#!/usr/bin/env bash
# Commits the third-party notices that a failed CI run regenerated to the
# Dependabot cargo pull request it checked (notices.yml). It runs nothing from
# the pull request: it takes the one file CI uploaded, checks it, and commits it
# through the contents API.
#
# It commits nothing unless the pull request is open, is Dependabot's, comes
# from this repository, and still has the commit CI checked. It also stops when
# that commit is already its own, so output that differs on every run can't
# loop.
#
# Usage: .github/workflows/hack/dependabot-notices.sh
# Needs gh and jq, with GH_TOKEN to read the run and the pull request,
# PUSH_TOKEN to commit, GH_REPO, RUN_ID, BRANCH, and HEAD_SHA.
set -euo pipefail

path=docs/third-party-notices.md
name=${path##*/}
artifact=third-party-notices
message="chore(deps): regenerate the third-party notices"
max_bytes=$((1024 * 1024))

fail() {
  echo "::error::$1"
  exit 1
}

if [[ -z ${PUSH_TOKEN:-} ]]; then
  echo "::notice::No RELEASE_PLEASE_TOKEN secret, so $path needs a commit by hand"
  exit 0
fi

count=$(gh api "repos/$GH_REPO/actions/runs/$RUN_ID/artifacts?name=$artifact" --jq .total_count)
if ((count == 0)); then
  echo "CI failed for another reason: run $RUN_ID uploaded no $artifact"
  exit 0
fi

pr=$(gh api "repos/$GH_REPO/pulls?state=open&head=${GH_REPO%%/*}:$BRANCH" --jq '.[0] // empty')
if [[ -z $pr ]]; then
  echo "$BRANCH has no open pull request"
  exit 0
fi
number=$(jq -r .number <<<"$pr")
[[ $(jq -r .user.login <<<"$pr") == "dependabot[bot]" ]] || fail "#$number isn't Dependabot's"
[[ $(jq -r .head.repo.full_name <<<"$pr") == "$GH_REPO" ]] || fail "#$number comes from another repository"
if [[ $(jq -r .head.sha <<<"$pr") != "$HEAD_SHA" ]]; then
  echo "#$number moved past $HEAD_SHA, and CI checks its new commit"
  exit 0
fi
if [[ $(gh api "repos/$GH_REPO/commits/$HEAD_SHA" --jq .commit.message) == "$message" ]]; then
  fail "#$number still fails after its notices commit; regenerate $path by hand"
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
gh run download "$RUN_ID" -n "$artifact" -D "$work/notices"
file=$work/notices/$name
[[ $(ls -A "$work/notices") == "$name" && -f $file && ! -L $file ]] || fail "$artifact holds something other than $name"
(($(wc -c <"$file") <= max_bytes)) || fail "$artifact is over $max_bytes bytes"
iconv -f UTF-8 -t UTF-8 "$file" >/dev/null || fail "$artifact isn't UTF-8"
[[ $(head -n 1 "$file") == "# Third-party notices" ]] || fail "$artifact doesn't start with the notices heading"

# The blob's SHA makes the update fail when the file changed on the branch.
blob=$(gh api "repos/$GH_REPO/contents/$path?ref=$HEAD_SHA" --jq .sha)
base64 -w0 "$file" >"$work/content"
jq -n --arg message "$message" --arg branch "$BRANCH" --arg sha "$blob" --rawfile content "$work/content" \
  '{message: $message, branch: $branch, sha: $sha, content: $content}' >"$work/body.json"
commit=$(GH_TOKEN=$PUSH_TOKEN gh api -X PUT "repos/$GH_REPO/contents/$path" --input "$work/body.json" --jq .commit.sha)
echo "Committed $commit to #$number"
