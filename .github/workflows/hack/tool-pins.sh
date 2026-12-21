#!/usr/bin/env bash
# Checks the tool versions pinned in the workflows, which Dependabot can't see,
# against each tool's latest stable release. It keeps one issue labeled
# tool-pins open with the list of pins that are behind, and closes it once none
# are.
#
# The pins are read from the files that hold them, so those files stay the one
# place each version is written. The issue also lists where docs and scripts
# name the same version, so a bump changes every mention together.
#
# Usage: .github/workflows/hack/tool-pins.sh [--dry-run] [RUN_URL]
# Needs gh, curl, and jq, with GH_TOKEN and GH_REPO set. With --dry-run, it
# prints the issue body and what it would do, and changes nothing.
set -euo pipefail

dry_run=false
if [[ ${1:-} == --dry-run ]]; then
  dry_run=true
  shift
fi
run_url=${1:-}
cd "$(dirname "$0")/../../.."

# Each pin: the tool, where its releases are, the key that holds the version,
# the action whose step holds that key (or - for a key anywhere in the file),
# and a checksum pinned beside the version (or -). A source is a GitHub
# repository, nuget:PACKAGE, or sourceforge:PROJECT/FOLDER. nuget:PACKAGE@N
# compares only with major version N.
#
# WiX stays on 6: WiX 7's builds require accepting the Open Source Maintenance
# Fee EULA, and the maintainer chose not to (docs/releasing.md).
pins=(
  "gitleaks gitleaks/gitleaks GITLEAKS_VERSION - GITLEAKS_SHA256"
  "cargo-about EmbarkStudios/cargo-about CARGO_ABOUT_VERSION - CARGO_ABOUT_SHA256"
  "zizmor zizmorcore/zizmor version zizmorcore/zizmor-action -"
  "komac russellbanks/Komac komac_version - komac_sha256"
  "msstore microsoft/msstore-cli MSSTORE_VERSION - MSSTORE_SHA256"
  "PSScriptAnalyzer PowerShell/PSScriptAnalyzer PSSCRIPTANALYZER_VERSION - PSSCRIPTANALYZER_SHA256"
  "WiX nuget:wix@6 WIX_VERSION - WIX_SHA256"
  "cargo-deny EmbarkStudios/cargo-deny CARGO_DENY_VERSION - CARGO_DENY_SHA256"
  "NSIS sourceforge:nsis/NSIS%203 NSIS_VERSION - NSIS_SHA256"
  "minisign jedisct1/minisign MINISIGN_VERSION - MINISIGN_SHA256"
)

# Prints FILE:LINE:VERSION for each place KEY is set, in a step that uses
# ACTION unless ACTION is -.
find_pin() {
  awk -v key="$1" -v action="$2" '
    FNR == 1 { inside = (action == "-") }
    action != "-" && index($0, "uses: " action "@") { inside = 1; next }
    action != "-" && /^[[:space:]]*- / { inside = 0 }
    inside && match($0, "^[[:space:]]*" key "[:=][[:space:]]*") {
      value = substr($0, RSTART + RLENGTH)
      sub(/[[:space:]#].*/, "", value)
      gsub(/["\047]/, "", value)
      print FILENAME ":" FNR ":" value
    }' .github/workflows/*.yml .github/workflows/hack/*.sh
}

# Prints the latest stable version at SOURCE.
latest() {
  case $1 in
  nuget:*)
    local package=${1#nuget:} major=
    [[ $package != *@* ]] || major=${package#*@}
    curl -fsSL "https://api.nuget.org/v3-flatcontainer/${package%@*}/index.json" |
      jq -r --arg major "$major" \
        '[.versions[] | select((test("-") | not) and ($major == "" or startswith($major + ".")))] | last'
    ;;
  sourceforge:*)
    # The feed lists the newest files first, under FOLDER/VERSION/.
    local folder=${1#sourceforge:}
    curl -fsSL "https://sourceforge.net/projects/${folder%%/*}/rss?path=/${folder#*/}" |
      grep -o '<link>[^<]*' | sed -n 's|.*/files/[^/]*/\([0-9][0-9.]*\)/.*|\1|p' | sort -V | tail -n 1
    ;;
  *) gh api "repos/$1/releases/latest" --jq .tag_name ;;
  esac
}

# True when version $1 is older than version $2, ignoring a leading v.
older() {
  local a=${1#v} b=${2#v}
  [[ $a != "$b" && $(printf '%s\n%s\n' "$a" "$b" | sort -V | head -n 1) == "$a" ]]
}

# Prints FILE:LINE for each place outside the workflows that names TOOL and
# VERSION on one line.
mentions() {
  git grep -n -i -F -e "$2" -- docs installer tools README.md ':!docs/third-party-notices.md' ':!*/package-lock.json' |
    grep -i -F -- "$1" | cut -d: -f1,2 || true
}

behind=()
missing=()
for pin in "${pins[@]}"; do
  read -r tool source key action checksum <<<"$pin"
  found=$(find_pin "$key" "$action")
  if [[ -z $found ]]; then
    missing+=("$tool ($key)")
    continue
  fi
  newest=$(latest "$source")
  [[ -n $newest ]] || {
    echo "::error::Found no release of $tool at $source"
    exit 1
  }
  while IFS=: read -r file line current; do
    echo "$tool $current at $file:$line, latest $newest"
    if older "$current" "$newest"; then
      # Written the way the pin is, with or without the v.
      wanted=${newest#v}
      [[ $current != v* ]] || wanted=v$wanted
      where="\`$file:$line\`"
      [[ $checksum == - ]] || where="$where, with \`$checksum\`"
      while IFS= read -r also; do
        [[ -z $also ]] || where="$where, \`$also\`"
      done < <(mentions "$tool" "${current#v}")
      case $source in
      nuget:*) link="https://www.nuget.org/packages/${source#nuget:}" && link=${link%@*} ;;
      sourceforge:*) link="https://sourceforge.net/projects/${source#sourceforge:}" ;;
      *) link="https://github.com/$source/releases/latest" ;;
      esac
      behind+=("| [$tool]($link) | $current | $wanted | $where |")
    fi
  done <<<"$found"
done

# A pin that moved or changed shape would otherwise drop out of the check.
if ((${#missing[@]})); then
  echo "::error::Found no pin for ${missing[*]}: update the pins list in $0"
  exit 1
fi

number=$(gh issue list --label tool-pins --state open --json number --jq '.[0].number // empty')

if ((${#behind[@]} == 0)); then
  echo "Every tool pin is at its latest release"
  if [[ -n $number ]]; then
    if $dry_run; then
      echo "Would close issue #$number"
    else
      gh issue close "$number" --comment "Every tool pin is at its latest release.${run_url:+ Run: $run_url}"
    fi
  fi
  exit 0
fi

body=$(mktemp)
trap 'rm -f "$body"' EXIT
{
  echo "These pins are behind their tool's latest release, and Dependabot doesn't"
  echo "update them. Raise each one where it lives, along with every other mention"
  echo "listed. Where a checksum is listed, take its new value from the release."
  echo
  echo "| Tool | Pinned | Latest | Where |"
  echo "| ---- | ------ | ------ | ----- |"
  printf '%s\n' "${behind[@]}"
  if [[ -n $run_url ]]; then
    echo
    echo "Run: $run_url"
  fi
} >"$body"

if $dry_run; then
  echo
  cat "$body"
  echo
  if [[ -n $number ]]; then
    echo "Would update issue #$number"
  else
    echo "Would open an issue"
  fi
  exit 0
fi

gh label create tool-pins --color c5def5 \
  --description "A tool pinned in the workflows has a newer release" --force
if [[ -n $number ]]; then
  gh issue edit "$number" --body-file "$body"
else
  gh issue create --title "Tool pins are behind their latest releases" \
    --label tool-pins --body-file "$body"
fi
