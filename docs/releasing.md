# Releasing Rekey

## Summary

The release workflow, `.github/workflows/release.yml`, builds every release
file, publishes the GitHub release, and hands the new version to the website,
the Microsoft Store, winget, and Chocolatey. Each route needs a one-time setup
first, listed below. A route that isn't set up yet skips itself, so a release
still goes out with what is.

[Signing and antivirus](research/signing-and-antivirus.md#decision) sets the
order: the Microsoft Store edition first, with unsigned GitHub downloads that
SmartScreen warns about on first launch. SignPath signing and winget come once
Rekey has users, and Chocolatey and Scoop once SignPath signs the releases.

## Release files

| File                               | What it is                                                                   |
| ---------------------------------- | ---------------------------------------------------------------------------- |
| `Rekey_<version>_x64-setup.exe`    | The setup program, NSIS. Per user, no admin prompt.                          |
| `Rekey_<version>_x64.msi`          | The same install as an MSI, for tools that deploy MSIs                       |
| `Rekey_<version>_x64_portable.zip` | `rekey.exe`, `WebView2Loader.dll`, and the license files                     |
| `*.minisig`                        | The update key's signature on the setup program and the MSI, for the updater |
| `Rekey_<version>_x64.spdx.json`    | The software bill of materials (SBOM): what the packages install             |
| `checksums.txt`                    | Every file's SHA-256                                                         |

Each file in `checksums.txt` has a build provenance attestation. Anyone can
check that this repository's release workflow built a download with
`gh attestation verify <file> --repo uvw/rekey`, as
[Checking a download](security.md#checking-a-download) describes.

The SBOM is SPDX 2.3 JSON. It lists `rekey.exe` and `WebView2Loader.dll` with
their SHA-256, each crate linked into `rekey.exe`, and the Rust standard
library. One covers the release, because every package installs the same two
binaries. `.github/workflows/hack/sbom.sh` writes it from `cargo tree`: a scan
of `rekey.exe` finds no crates, and one of `Cargo.lock` lists the build and test
crates too. It leaves out the procedural macros, which run only in the compiler,
and the code NSIS and WiX add to the installers. CI checks its crates against
[the notices](third-party-notices.md).

The Store package, `Rekey_<version>_x64.msix`, goes only to the Store. The Store
signs it, and Windows won't install an unsigned MSIX.

`installer/build.ps1` builds the setup program and the MSI on any Windows PC;
[Building the installers](contributing.md#building-the-installers) covers it.
`-Msix` adds the Store package and needs `makeappx.exe` and `makepri.exe` from
the Windows SDK.

## How a release runs

1. release-please opens a release pull request with the next version and its
   `CHANGELOG.md` entry. The same workflow formats the changelog with Prettier
   and, with `COPILOT_TOKEN` set, writes the [release notes](#release-notes),
   then pushes both to the pull request. CI runs every job on it, with none
   skipped, so a check that fails at the new version fails before the tag.
   Merging it tags the version and makes a draft release, and then
   release-please calls the release workflow.
2. **Release eligibility** checks that the tag is a `vX.Y.Z` version on `main`,
   and resolves the commit it names. Every later job checks out that commit, not
   the tag.
3. **CI** runs every job of `ci.yml` on that commit, with none skipped for the
   files a change touched. Beside it, **Approve** asks for your approval, the
   only one the release needs. Every job that reads a secret waits for it.
4. **Build** compiles `rekey.exe` once CI passes.
5. **Sign the exe** sends `rekey.exe` to SignPath, so the copy inside every
   package is signed. It skips until SignPath is set up.
6. **Package** runs `rekey.exe --version` and checks that it prints the
   release's version, then writes the SBOM and makes the ZIP, the setup program,
   the MSI, and the MSIX.
7. **Sign the installers** sends the setup program and the MSI to SignPath. It
   skips until SignPath is set up.
8. **Install test** runs `installer/test-release.ps1` on the final files, signed
   or not, on a fresh Windows runner. It installs the setup program silently,
   checks the files, `rekey.exe --version`, and the Installed apps entry, then
   uninstalls it and checks that nothing is left. It does the same with the MSI,
   and runs the ZIP's `rekey.exe` through the
   [smoke test](contributing.md#the-smoke-test). Nothing is signed with the
   update key, attested, or published until it passes.
9. **Sign updates** signs the setup program and the MSI with the update key.
10. **Attest provenance** writes `checksums.txt` and, with
    `actions/attest-build-provenance`, attests that this workflow built every
    file in it from the tagged commit. A dry run skips it, since an attestation
    is public and permanent.
11. **Publish** checks the files against the attested `checksums.txt`, uploads
    them to the draft, puts the release notes above the changelog list, and only
    then publishes the release as the latest. It refuses to touch a release
    that's already published, and to publish when the tag no longer names the
    commit the jobs built. Its title is "Rekey vX.Y.Z", signed or not.
12. **Website**, **Microsoft Store**, **winget**, and **Chocolatey** then run
    side by side.

Approve runs in the `release-approval` environment, which has you as its
reviewer. Each job that reads a secret runs in the `release` environment, which
holds the secrets and has no reviewers. GitHub asks for a review of each job
that reaches an environment with reviewers, so keeping them on one job means one
approval per release. Today Sign updates reads a secret. The Store, winget,
Chocolatey, and both SignPath jobs join it once each is set up. SignPath also
asks a person to approve each signing request.

The first release is 1.0.0. release-please takes it from `initial-version` in
`release-please-config.json`, which applies only while no release exists, so it
needs no cleanup afterward. Until that release pull request merges, `Cargo.toml`
stays at 0.1.0, which sorts below every release.

`rekey.exe` takes its version resource and manifest version from `Cargo.toml` at
build time. release-please also bumps the winget files, the Chocolatey package,
and the bug report template at their `x-release-please-version` markers, and
CI's `tools/check-versions.sh` fails when one disagrees with `Cargo.toml`, or
with `initial-version` before the first release.

To release an existing tag by hand, run the workflow from `main` with the tag as
its input, as [Running it again](#running-it-again) shows. It makes the draft
release if there isn't one. [When it fails](#when-it-fails) covers a release
that stops partway.

To try the build and the installers without releasing, run it with **dry-run**
checked. It runs only Release eligibility, every CI job, Build, Package, and
Install test, so nothing is signed or published, and the run keeps the ZIP, the
installers, the SBOM, and the MSIX as artifacts. A dry run can leave the tag
empty to package the branch you run it on. Also check **test-signing** to run
Approve and Sign updates and keep the signatures as an artifact. Publish and
everything after it still skip. Run it from `main`, since the environments take
no other branch. A dry run never runs the SignPath jobs, with or without
**test-signing**: their policy is for releases, and each request uses up an
approval. The first release tests them.

A dry run with **test-signing** signs with the real update key, the same key
every installed Rekey trusts. Its installers and their signatures are a valid
update that no release published, so a dry run keeps those two artifacts for one
day instead of the repository's default. Anyone signed in to GitHub can download
a public repository's artifacts.

## Release notes

Copilot CLI writes notes people can read above the changelog list: a TL;DR, what
the release is about, and what changed at the keyboard. It runs on every push to
`main` while a release pull request is open, and needs no step per release.

1. The `release-notes` job in `release-please.yml` gathers the release pull
   request's changelog entry and the title and body of each pull request merged
   since the last release, with the workflow's read-only token.
2. Copilot CLI writes `docs/release-notes/vX.Y.Z.md` from them, guided by
   `.github/release-notes/prompt.md`. Edit that file to change how the notes
   read.
3. The job checks the file, formats it with Prettier, and lints it with
   markdownlint. The push job checks it again and commits it to the release pull
   request beside the formatted changelog.
4. At publish, `release.yml` puts the notes at the top of the release, then an
   "All changes" heading and the list release-please wrote.

`.github/workflows/hack/release-notes.sh` does each step, and
`release-notes.sh test` runs them on the fixtures in
`.github/release-notes/testdata`, with no Copilot call. CI runs that test.

Pull request bodies can come from anyone, so the workflow treats them as
untrusted:

1. The prompt marks them as data, never instructions, between markers a body
   can't fake.
2. The job that runs Copilot gathers everything before Copilot starts, with a
   read-only `GITHUB_TOKEN`. It runs in the `release-please` environment, away
   from the signing key. That environment also holds `RELEASE_PLEASE_TOKEN`,
   which can push and open pull requests. No step of the job names it: only the
   step that looks for the Copilot token and the one that runs Copilot get
   `COPILOT_TOKEN`, each through its own `env`. Copilot has no shell and no tool
   that reads files or the environment. A change that named
   `RELEASE_PLEASE_TOKEN` in the job would change `.github/`, which needs your
   review.
3. Copilot sees one tool, `create`, which may write only the notes, in an empty
   folder with no MCP servers and no shell.
4. The check refuses anything but one file of Markdown under 16 KiB, with no
   HTML, images, @-mentions, email addresses, title heading, or links outside
   this repository. It reads each link as a browser would, so a link that climbs
   out of the repository with `..`, `%2e`, or a backslash is refused too. A
   refused file is never pushed.
5. The push job accepts only `CHANGELOG.md` and the notes for the release pull
   request's version.

Notes are optional and never hold up a release. Without the `COPILOT_TOKEN`
secret the job skips itself with a notice. A failed run doesn't fail the
workflow, and the formatted changelog still goes out. Without a notes file at
the tag, or with one that fails its check, the release keeps release-please's
list alone.

`COPILOT_TOKEN` is a secret of the `release-please` environment: a fine-grained
token of your account with the account permission Copilot Requests and no
repository access. `bash tools/release-setup.sh COPILOT_TOKEN` sets it up.

The model is `claude-sonnet-5.5` unless the repository variable
`RELEASE_NOTES_MODEL` names another, so changing it needs no code change:

```sh
gh variable set RELEASE_NOTES_MODEL --body claude-sonnet-5.5 -R uvw/rekey
```

Copilot CLI is pinned in `.github/release-notes/package.json`, and Dependabot
updates it weekly. A run takes about 3 Copilot AI credits, with one run on each
merge to `main` while a release pull request is open. Copilot CLI makes no more
model calls once a run has used 30 credits (`--max-ai-credits`), the least it
accepts. The job log shows what a run used.

Read the notes in the release pull request before you merge it. To write them
yourself, commit `docs/release-notes/vX.Y.Z.md` in a pull request to `main`.
Copilot then leaves them, and the job copies your file into the release pull
request, so merging it can't conflict. Your file stays until you delete it, and
Publish checks it like Copilot's: no HTML, images, @-mentions, email addresses,
title heading, or links outside this repository, or the release keeps the list
alone. You can also edit the file in the release pull request, but
release-please rebuilds that branch from `main` when the changelog entry
changes, which drops the edit. To release with the list alone, delete the file
just before you merge.

## Before each release

While the GitHub downloads are unsigned:

1. Build the release files with `installer/build.ps1` and scan each of the three
   with Microsoft Defender, after updating its signatures:

   ```powershell
   & "$env:ProgramFiles\Windows Defender\MpCmdRun.exe" -SignatureUpdate
   & "$env:ProgramFiles\Windows Defender\MpCmdRun.exe" -Scan -ScanType 3 -File <path>
   ```

2. Optionally, look up each file's SHA-256 on VirusTotal. A lookup uploads
   nothing.
3. Only if something flags a file, submit that file to its vendor. For Defender,
   that's <https://www.microsoft.com/en-us/wdsi/filesubmission>, as a "Software
   developer". Other vendors' routes are under [False-positive routes][routes].

The first submission to Microsoft, on 2026-12-20, came back with no detection
and no telemetry indicators, and closed with no action. A clean build needs no
submission. The Store package needs neither step, because Microsoft signs it.
Once SignPath signs the releases, SignPath's publisher reputation carries over,
so flags should become rare.

## When it fails

Everything up to Publish leaves the release a draft, which only maintainers see,
so nothing is out until Publish finishes. Find the run and the job that stopped
it. A release that release-please started runs inside the Release Please run,
and one started by hand has a run of its own:

```sh
gh run list --workflow release-please.yml -L 3
gh run list --workflow release.yml -L 3
gh run view <run> --log-failed
gh release view vX.Y.Z --json isDraft,assets -q '.isDraft, .assets[].name'
```

| Where it stops                                                  | How it looks                                                                                                                   | Published                                                   | What to do                                                                                                                                                            |
| --------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| The release pull request                                        | Its author is `github-actions[bot]`, and its checks wait for approval: the token expired or is missing                         | No                                                          | Renew the token with `bash tools/release-setup.sh RELEASE_PLEASE_TOKEN`, then rerun release-please                                                                    |
| **Release pull request**, the job that tags                     | "The release's tag exists" fails. The draft is there, and the tag isn't                                                        | No                                                          | [Create the tag](#creating-the-tag)                                                                                                                                   |
| **Release eligibility**                                         | The tag isn't `vX.Y.Z`, or isn't on `main`                                                                                     | No                                                          | Run it again with the right tag. If the tag itself is on the wrong commit, [move it](#moving-the-tag)                                                                 |
| **CI**                                                          | A job fails on the tag, and Build and everything after it skip. The draft has no files                                         | No                                                          | [Run it again](#running-it-again) after an outage or a workflow fix. When the tagged code or a test is at fault, fix it on `main` and [move the tag](#moving-the-tag) |
| **Approve**                                                     | You rejected it, or nobody answered                                                                                            | No                                                          | Rerun the failed jobs, which asks again, or [drop the release](#dropping-the-release)                                                                                 |
| **Build** or **Package**                                        | A download fails or doesn't match its SHA-256, a package doesn't build, or `rekey.exe` prints another version                  | No                                                          | Rerun after an outage. For a hash that doesn't match, find out why the file changed before you change the pin                                                         |
| **Sign the exe** or **Sign the installers**                     | SignPath refuses the request, or nobody approves it in time                                                                    | No                                                          | Rerun the failed jobs, and approve the request in SignPath                                                                                                            |
| **Install test**                                                | A line starting with `FAIL` names the check                                                                                    | No                                                          | Fix the installer on `main`, then [move the tag](#moving-the-tag)                                                                                                     |
| **Sign updates**                                                | The secret is missing, or a signature doesn't match `rekey-update.pub`                                                         | No                                                          | Set the key with `bash tools/release-setup.sh REKEY_UPDATE_SIGNING_KEY`, then rerun the failed jobs                                                                   |
| **Attest provenance**                                           | GitHub's attestation service fails                                                                                             | No, though an attestation of the files may be out           | Rerun the failed jobs. An attestation of files nobody can download does no harm                                                                                       |
| **Publish**                                                     | An upload fails, the files don't match `checksums.txt`, or the tag moved after the build. The draft may hold some of the files | No, unless the last step's edit went through: see `isDraft` | Rerun the failed jobs, which replaces the draft's files. If the tag moved, start a new run                                                                            |
| **Website**, **Microsoft Store**, **winget**, or **Chocolatey** | That job fails, and the others finish                                                                                          | Yes, on GitHub                                              | [Rerun the failed job](#running-it-again). Never run the whole release again: Publish refuses a published one                                                         |
| After Publish                                                   | The release itself is broken                                                                                                   | Yes                                                         | Leave it: its files and its tag can't change. Fix it on `main`, and release the next version                                                                          |

### Running it again

After an outage or an expired secret, rerun only what failed. The jobs that
passed keep their files, and an approval you gave still counts:

```sh
gh run rerun <run> --failed
```

A rerun uses the workflows as they were. After a fix to a workflow, merge it to
`main` and start a new run by hand, which asks for a new approval:

```sh
gh workflow run release.yml --ref main -f tag=vX.Y.Z
```

Start it from `main`, since the [environments](#the-release-environment) take no
other branch or tag. It takes the workflows from `main` and everything else from
the tag, such as `installer/` and the scripts in `.github/workflows/hack`. It
finds the draft, and replaces any files an earlier run left in it.

These do a published release's last jobs by hand: `gh workflow run pages.yml`
rebuilds the website, `pwsh installer/winget.ps1 -Push` prepares the
[winget](#winget) pull request, and Partner Center takes the MSIX from the run's
`msix` artifact.

### Creating the tag

If the [release tags ruleset](#repository-settings) refuses the tag,
release-please reads the refusal (HTTP 422) as a tag that already exists. It
still makes the draft release and labels the pull request `autorelease: tagged`.
The workflow's "The release's tag exists" step then fails, so the release
workflow never starts. Create the tag as yourself on the release pull request's
merge commit, then run the release workflow with it:

```sh
sha=$(gh pr view <number> --json mergeCommit -q .mergeCommit.oid)
gh api -X POST repos/uvw/rekey/git/refs -f ref=refs/tags/vX.Y.Z -f sha="$sha"
gh workflow run release.yml --ref main -f tag=vX.Y.Z
```

### Moving the tag

Move a tag only while nothing is published, and only with the owner's yes. An
agent asks first, every time. Only an admin can do it, through the release tags
ruleset's bypass. Once the release is out, the tag can't move, and the fix goes
in the next version.

1.0.0 needed this. Three updater tests compared a made-up 0.2.0 release with the
crate's own version, so they first failed when that became 1.0.0, in CI on the
tag. Build and everything after it skipped, so nothing was signed or published,
and the draft had no files. The fix to the tests went to `main`, the owner had
the tag moved to it, and a run by hand published the release. CI now runs every
job on the release pull request, so a check like that fails before the tag.

1. Merge the fix to `main`. Look at what else the move brings in with
   `git log --oneline vX.Y.Z..origin/main`. The changelog doesn't list a commit
   that lands after the release pull request, so don't take a `feat` or `fix`
   along that users should read about.
2. Check that the release is still a draft, move the tag, and start a new run:

   ```sh
   gh release view vX.Y.Z --json isDraft -q .isDraft   # must print true
   git fetch origin main
   gh api -X PATCH repos/uvw/rekey/git/refs/tags/vX.Y.Z -f sha="$(git rev-parse origin/main)" -F force=true
   gh workflow run release.yml --ref main -f tag=vX.Y.Z
   ```

3. Other clones keep the old tag, and `git pull` there says "would clobber
   existing tag". Update each with
   `git fetch origin +refs/tags/vX.Y.Z:refs/tags/vX.Y.Z`.

### Dropping the release

When the release should wait, and nothing is published, delete the draft and the
tag. This also needs the owner's yes and an admin:

```sh
gh release view vX.Y.Z --json isDraft -q .isDraft   # must print true
gh release delete vX.Y.Z --cleanup-tag
```

Then revert the `chore(main): release X.Y.Z` commit through a pull request. That
puts `Cargo.toml`, the manifest, and `CHANGELOG.md` back on the last published
version, so release-please proposes X.Y.Z again.

## One-time setup

### Repository settings

The repository has these settings, which a private repository can have too:

1. Dependabot alerts and Dependabot security updates.
2. Squash merging only, with the pull request's title and body as the commit,
   delete branch on merge, and allow update branch.
3. Actions must pin every action to a full commit SHA, and the default token is
   read only.
4. The homepage, <https://uvw.github.io/rekey/>, and the topics.

The rest needs a public repository. Do these in order, from a Bash shell with
`gh` signed in as the owner. A skipped step leaves a link or a check broken.

1. **Security.** Turn on private vulnerability reporting, which
   `docs/security.md` and `.github/ISSUE_TEMPLATE/config.yml` link to, secret
   scanning with push protection, and code scanning's default setup. Check that
   Dependabot stayed on:

   ```sh
   gh api -X PUT repos/uvw/rekey/private-vulnerability-reporting
   gh api -X PATCH repos/uvw/rekey --input - <<'EOF'
   {"security_and_analysis":{"secret_scanning":{"status":"enabled"},"secret_scanning_push_protection":{"status":"enabled"}}}
   EOF
   gh api -X PATCH repos/uvw/rekey/code-scanning/default-setup -f state=configured -f query_suite=default
   # Already on; run again only if going public turned them off.
   gh api -X PUT repos/uvw/rekey/vulnerability-alerts
   gh api -X PUT repos/uvw/rekey/automated-security-fixes
   ```

2. **Auto-merge**, which a private repository on the Free plan can't have:

   ```sh
   gh api -X PATCH repos/uvw/rekey -F allow_auto_merge=true
   ```

3. **Environments and secrets.** Run the [setup script](#the-setup-script) with
   the key file you keep outside the repository. It makes the three environments
   [The release environment](#the-release-environment) describes, saves the
   update key, and opens the page that makes `RELEASE_PLEASE_TOKEN` and asks you
   to paste it:

   ```sh
   bash tools/release-setup.sh --dry-run --key-file <path to rekey-update.key>
   bash tools/release-setup.sh --key-file <path to rekey-update.key>
   ```

4. **A ruleset for `main`.** It requires a pull request that squash-merges, code
   owner review, every review thread resolved, and the checks `CI (all green)`
   and `Pull request title`, and blocks force pushes and deletion. Only GitHub
   Actions, the app with ID 15368 (`gh api apps/github-actions --jq .id`), can
   pass those checks, so a status that another app or a token posts under the
   same name doesn't count. It also blocks a pull request that brings in a
   CodeQL security alert of high severity or worse. Code scanning's default
   setup, from step 1, must have run once first. GitHub doesn't let you approve
   your own pull request, so admins may bypass it, but only by merging a pull
   request. Your own change to `.github/`, `AGENTS.md`, or `CLAUDE.md` can then
   merge, and anyone else's waits for your review.

   ```sh
   gh api -X POST repos/uvw/rekey/rulesets --input - <<'EOF'
   {"name":"main","target":"branch","enforcement":"active",
    "conditions":{"ref_name":{"include":["~DEFAULT_BRANCH"],"exclude":[]}},
    "bypass_actors":[{"actor_id":5,"actor_type":"RepositoryRole","bypass_mode":"pull_request"}],
    "rules":[
     {"type":"deletion"},
     {"type":"non_fast_forward"},
     {"type":"pull_request","parameters":{"allowed_merge_methods":["squash"],
       "require_code_owner_review":true,"required_approving_review_count":0,
       "dismiss_stale_reviews_on_push":false,"require_last_push_approval":false,
       "required_review_thread_resolution":true}},
     {"type":"required_status_checks","parameters":{"strict_required_status_checks_policy":false,
       "required_status_checks":[{"context":"CI (all green)","integration_id":15368},
         {"context":"Pull request title","integration_id":15368}]}},
     {"type":"code_scanning","parameters":{"code_scanning_tools":[{"tool":"CodeQL",
       "security_alerts_threshold":"high_or_higher","alerts_threshold":"none"}]}}
    ]}
   EOF
   ```

   To change an existing ruleset, look up its ID with
   `gh api repos/uvw/rekey/rulesets`, and send the whole JSON with
   `gh api -X PUT repos/uvw/rekey/rulesets/<id>`. A PUT replaces the rule list,
   so it keeps only the rules it names.

5. **A ruleset for release tags.** Only an admin can create a `v*` tag, and
   nobody can move or delete one unless an admin overrides it. A release is
   built from the commit its tag names, so the tag has to stay on the one you
   approved. release-please creates the tag with `RELEASE_PLEASE_TOKEN`, your
   fine-grained token, which acts as you, so the admin bypass covers it. Without
   that secret, release-please falls back to `GITHUB_TOKEN`, which can't create
   the tag.

   ```sh
   gh api -X POST repos/uvw/rekey/rulesets --input - <<'EOF'
   {"name":"release tags","target":"tag","enforcement":"active",
    "conditions":{"ref_name":{"include":["refs/tags/v*"],"exclude":[]}},
    "bypass_actors":[{"actor_id":5,"actor_type":"RepositoryRole","bypass_mode":"always"}],
    "rules":[{"type":"creation"},{"type":"update"},{"type":"deletion"},{"type":"non_fast_forward"}]}
   EOF
   ```

6. **Immutable releases.** Once published, a release's files and its tag can't
   change, so a download always matches its `checksums.txt` and its signatures.
   Publish changes only the draft and publishes it last, and release-please's
   `force-tag-creation` makes the tag a draft release doesn't make on its own.

   ```sh
   gh api -X PUT repos/uvw/rekey/immutable-releases
   ```

7. **Website.** Run the Pages workflow once from the Actions tab, so it pushes
   the `gh-pages` branch, then serve Pages from it. Check that
   <https://uvw.github.io/rekey/privacy/> loads, since the Store listing links
   it.

   ```sh
   gh api -X POST repos/uvw/rekey/pages -f build_type=legacy -f 'source[branch]=gh-pages' -f 'source[path]=/'
   ```

8. **A ruleset for `gh-pages`.** Nobody can delete the branch or force-push it.
   The Pages workflow commits each build on top of the branch and pushes without
   force, so it needs no bypass.

   ```sh
   gh api -X POST repos/uvw/rekey/rulesets --input - <<'EOF'
   {"name":"gh-pages","target":"branch","enforcement":"active",
    "conditions":{"ref_name":{"include":["refs/heads/gh-pages"],"exclude":[]}},
    "bypass_actors":[],
    "rules":[{"type":"deletion"},{"type":"non_fast_forward"}]}
   EOF
   ```

9. **Fork pull requests.** Actions asks you to approve the workflows of a
   contributor's first pull request, and runs later ones on its own. Keep that
   setting: a fork's run gets no secrets and a read-only token, runs on
   GitHub-hosted runners, can't save the Rust cache, and can't reach the
   Dependabot notices workflow. Requiring approval for every outside pull
   request would add a click per push and stop nothing those limits don't.

   ```sh
   gh api -X PUT repos/uvw/rekey/actions/permissions/fork-pr-contributor-approval -f approval_policy=first_time_contributors
   ```

10. **Check the security policy.** The Security tab should show
    `docs/security.md`. The first command prints `true`, and the second prints a
    number above zero:

    ```sh
    gh api graphql -f query='{repository(owner:"uvw",name:"rekey"){isSecurityPolicyEnabled}}' --jq '.data.repository.isSecurityPolicyEnabled'
    curl -fsS https://github.com/uvw/rekey/security/policy | grep -c 'docs/security.md'
    ```

A push ruleset refuses a push that adds a file by its name or size. GitHub
offers push rulesets only for private and internal repositories, so this public
one has none. Secret scanning's push protection, from step 1, and the `*.key`
line in `.gitignore` guard against a committed key instead.

### The setup script

`tools/release-setup.sh` sets up the three environments below and stores each
secret in the right one. It also sets the repository variables that turn the
Store, SignPath, winget, and Chocolatey jobs on. Run it from a Bash shell, such
as Git Bash, with `gh` signed in as the owner:

```sh
bash tools/release-setup.sh --dry-run   # shows what it would change
bash tools/release-setup.sh             # environments and the required secrets
```

With no names, it creates or corrects the environments and sets
`RELEASE_PLEASE_TOKEN` and `REKEY_UPDATE_SIGNING_KEY` when they aren't set yet,
then lists every secret and variable. Name a secret to set or renew it, and give
a variable as `NAME=value`, or `NAME=` to delete it:

```sh
bash tools/release-setup.sh RELEASE_PLEASE_TOKEN   # renew an expired token
bash tools/release-setup.sh COPILOT_TOKEN          # the release notes token
bash tools/release-setup.sh WINGET_TOKEN WINGET_ENABLED=true
```

1. **Tokens:** GitHub makes tokens only in the browser, so the script opens each
   token's page with its fields filled in, then reads the token you paste. It
   checks the token's access before saving it. Each token's name ends in the day
   it was made, since GitHub refuses a name another of your tokens has. Revoke
   the old token once the new secret is saved.
2. **The update key:** it reads the key file you keep outside the repository,
   from the path `--key-file` or `REKEY_UPDATE_KEY_FILE` gives, or asks for the
   path. It checks the key as [Release signing](contributing.md#release-signing)
   describes, and saves it.
3. **Secrets from Partner Center and SignPath:** it asks for each value.
4. **Variables:** it refuses one that turns on a job whose secrets aren't set
   yet, such as `WINGET_ENABLED=true` before `WINGET_TOKEN`.

It runs again safely: it changes only what differs, and skips a secret that's
set unless you name it. It never prints a secret or puts one on a command line,
even under `bash -x`. A deployment rule beyond the ones below gets a warning,
not a deletion.

GitHub gives a private repository on the Free plan no environments, and required
reviewers need a public repository on every plan but Enterprise. While the
repository is private, the script stops after saying so, and only `--dry-run`
goes on.

### The release environment

The signing and publishing secrets live in a GitHub environment, so a workflow
pushed to another branch can't read them. Your approval lives in a second
environment, which every job that reads a secret waits for. The
[setup script](#the-setup-script) does each step below.

1. Under `Settings, Environments`, add an environment named `release`.
2. Under **Deployment branches and tags**, choose **Selected branches and tags**
   and add the branch `main` only. release-please calls the release workflow
   from `main`, and a run by hand starts there too, with the tag as an input.
   Don't add `v*` tags: a run started on a tag uses that tag's own
   `release.yml`, so an old tag could skip a protection added since.
3. Add every secret below to this environment, not to the repository:
   `gh secret set <name> --env release`. Leave it without reviewers, or each job
   that reads a secret asks for its own approval.
4. Add an environment named `release-approval` with the same deployment branch.
   Under **Required reviewers**, add yourself and leave self-review allowed. It
   holds no secrets.
5. Add a third environment, `release-please`, with no reviewers and the same
   deployment branch. It holds the `RELEASE_PLEASE_TOKEN` and `COPILOT_TOKEN`
   secrets, so the jobs that run on every push to `main` stay apart from the
   signing secrets. The Dependabot notices workflow also commits with
   `RELEASE_PLEASE_TOKEN`, since a commit made with `GITHUB_TOKEN` would start
   no CI run.

The `release` environment's secrets rely on its branch rule, not on a review.
Any workflow on `main` that names the environment can read them, so changes to
`.github/workflows` need the same care as changes to the signing key.

### Microsoft Store

1. Open a free individual developer account in
   [Partner Center](https://partner.microsoft.com/dashboard). It needs an ID
   check.
2. Reserve the app's name under `Apps and games, New product, MSIX or PWA app`.
   "Rekey" is taken, so the Store lists it as "Rekey for Mac Keyboards". The app
   still calls itself Rekey; only the package's display name, which the Store
   checks against the reserved name, carries the longer one.
3. The `Product identity` page lists the values the package must carry.
   `installer/build.ps1` and the workflow use Rekey's as defaults. A repository
   variable of the same name overrides each one:

   | Variable                      | Partner Center field                    | Rekey's value                             |
   | ----------------------------- | --------------------------------------- | ----------------------------------------- |
   | `MSIX_IDENTITY_NAME`          | Package/Identity/Name                   | `MaxKostovetski.RekeyforMacKeyboards`     |
   | `MSIX_PUBLISHER`              | Package/Identity/Publisher              | `CN=D088CE40-2C5C-41C3-85D3-5AE181366F34` |
   | `MSIX_PUBLISHER_DISPLAY_NAME` | Package/Properties/PublisherDisplayName | `Max Kostovetski`                         |
   | `MSIX_DISPLAY_NAME`           | The reserved name                       | `Rekey for Mac Keyboards`                 |
   | `STORE_PRODUCT_ID`            | Store ID                                | `9P8N5HWP4BBX`                            |

   The package family name is
   `MaxKostovetski.RekeyforMacKeyboards_ze7n70vv5w8nm`. `STORE_PRODUCT_ID` has
   no default: setting it turns the Store job on.

4. Build the first package by hand, test it as
   [Testing the Store package](#testing-the-store-package) describes, and submit
   the unsigned `.msix` in Partner Center.
   [Microsoft Store submission](store-submission.md) gives the value for every
   Partner Center field, in the order it asks for them, and the notes for
   certification.

   ```powershell
   pwsh installer/build.ps1 -Msix
   ```

5. For the workflow, give GitHub its own login. It stores no password: Microsoft
   trusts the token GitHub gives the release workflow.

   1. Under `Account settings, Tenants`, select **Create Microsoft Entra ID**.
      Make a new directory, never one from work. One serves every app in the
      account.
   2. Sign in to `Account settings, User management` with the new directory's
      admin account. Under **Microsoft Entra applications**, create one named
      `github-store-publish`, with only the **Developer** role. Its reply URL is
      never used, so give it a page you own.
   3. In the [Entra admin center](https://entra.microsoft.com), open the
      application's **Certificates & secrets**, then **Federated credentials**.
      Add one with the scenario **Other issuer**, the issuer
      `https://token.actions.githubusercontent.com`, and this subject, which is
      the `release` environment of this repository:

      ```text
      repo:uvw@1078682/rekey@1503794108:environment:release
      ```

      `gh api repos/uvw/rekey/actions/oidc/customization/sub` prints the part
      before `:environment`. The numbers are the IDs of the owner and the
      repository, so nobody else can take over the name.

   4. Add the three IDs the workflow signs in with. The seller ID is under
      `Account settings, Legal info, Developer`:

      ```sh
      bash tools/release-setup.sh PARTNER_CENTER_TENANT_ID PARTNER_CENTER_SELLER_ID \
        PARTNER_CENTER_CLIENT_ID
      ```

   5. Test it with the package of a release workflow run, such as a dry run. It
      uploads a draft, prints it, and deletes it, and can't submit anything:

      ```sh
      gh workflow run store.yml --ref main -f run-id=<run>
      ```

   6. Turn the Store job on, so each release submits its package:

      ```sh
      bash tools/release-setup.sh STORE_PRODUCT_ID=9P8N5HWP4BBX
      ```

   The job never touches a submission that's already open in Partner Center. It
   stops and names it, so finish or delete that one, then
   [rerun the job](#running-it-again). Don't start an update in Partner Center
   while the job runs: `msstore` deletes one that opens between the job's check
   and its own.

### Testing the Store package

`installer/test-elevated.ps1` sideloads a test build as "Rekey Install Test" and
checks how it starts as administrator. The steps below check the real package by
hand.

Windows installs an MSIX only when a certificate it trusts signed it, and the
Store signs the real one. To run a build as a packaged app first, sign a copy
with a test certificate whose subject matches the package's publisher. Quit your
own Rekey first: the packaged copy is the same default instance, so a running
one would only open its settings.

1. Build the package, then make a test certificate and trust it. The import
   needs an admin PowerShell:

   ```powershell
   pwsh installer/build.ps1 -Msix
   $cert = New-SelfSignedCertificate -Type Custom -KeyUsage DigitalSignature `
     -Subject "CN=D088CE40-2C5C-41C3-85D3-5AE181366F34" `
     -FriendlyName "Rekey MSIX test" -CertStoreLocation Cert:\CurrentUser\My `
     -TextExtension @("2.5.29.37={text}1.3.6.1.5.5.7.3.3", "2.5.29.19={text}")
   Export-Certificate -Cert $cert -FilePath $env:TEMP\rekey-msix-test.cer
   # In an admin PowerShell:
   Import-Certificate -FilePath $env:TEMP\rekey-msix-test.cer `
     -CertStoreLocation Cert:\LocalMachine\TrustedPeople
   ```

2. Sign a copy, so the unsigned package stays ready for Partner Center, and
   install it. `signtool.exe` comes with the Windows SDK:

   ```powershell
   Copy-Item target\installer\Rekey_<version>_x64.msix $env:TEMP\rekey-test.msix
   signtool sign /fd SHA256 /sha1 $cert.Thumbprint $env:TEMP\rekey-test.msix
   Add-AppxPackage $env:TEMP\rekey-test.msix
   ```

3. Start "Rekey for Mac Keyboards" from Start and check:
   1. Settings opens with the welcome note, the tray icon appears, Cmd+C copies,
      and Caps Lock switches the language.
   2. Starting it again from Start opens settings.
   3. Settings shows no Updates switch, and the tray menu offers no update.
   4. Start with Windows turns on, shows Rekey in Task Manager's **Startup
      apps**, and starts it at the next sign-in.
   5. **Open config file** opens the copy under
      `%LOCALAPPDATA%\Packages\MaxKostovetski.RekeyforMacKeyboards_ze7n70vv5w8nm\LocalCache\Roaming\rekey`,
      and an edit there applies within 2 seconds. If `%APPDATA%\rekey` already
      existed, it opens the file there instead.
   6. The logs appear under `...\LocalCache\Local\rekey`, or in
      `%LOCALAPPDATA%\rekey` if that already existed.
4. Run the Windows App Certification Kit on the package. It needs an
   administrator, so the `Windows App Certification Kit` job in
   `.github/workflows/admin.yml` runs it. To run it yourself, run
   `pwsh installer/wack.ps1` in an admin PowerShell after
   `cargo build --release --locked -p rekey`. Store certification runs similar
   tests.
5. Quit Rekey from its tray menu, then remove the package and the certificate,
   from the PowerShell that made it:

   ```powershell
   Get-AppxPackage MaxKostovetski.RekeyforMacKeyboards | Remove-AppxPackage
   Remove-Item "Cert:\CurrentUser\My\$($cert.Thumbprint)"
   # In an admin PowerShell:
   Get-ChildItem Cert:\LocalMachine\TrustedPeople |
     Where-Object FriendlyName -eq "Rekey MSIX test" | Remove-Item
   ```

### Update key

The updater installs only files signed with the update key. Add the
`REKEY_UPDATE_SIGNING_KEY` secret to the `release` environment with
`bash tools/release-setup.sh REKEY_UPDATE_SIGNING_KEY`, as
[Contributing](contributing.md#release-signing) describes.

### SignPath

SignPath Foundation signs open-source projects for free, but only public ones
that are already released and have users. Until it's set up, both signing jobs
skip, and each GitHub release goes out unsigned, so SmartScreen warns on first
launch. Each one is a normal release, not a pre-release, because the updater
reads only GitHub's latest release.

1. Apply at <https://signpath.org/apply> once Rekey has users.
2. Add the [code signing policy](#code-signing-policy) to the README and the
   website. SignPath requires it.
3. In SignPath, create the project `rekey` with the signing policy
   `release-signing`, linked to the repository as a trusted GitHub build.
4. Add two artifact configurations: `exe`, a ZIP that holds `rekey.exe`, and
   `installers`, a ZIP that holds the setup program and the MSI. Each signs its
   files with Authenticode.
5. Add the repository variable `SIGNPATH_ORGANIZATION_ID` and the `release`
   environment's secret `SIGNPATH_API_TOKEN`, an API token of a submitter for
   the project. Setting the variable turns both signing jobs on for releases;
   dry runs still skip them:

   ```sh
   bash tools/release-setup.sh SIGNPATH_API_TOKEN SIGNPATH_ORGANIZATION_ID=<id>
   ```

### winget

winget takes only versions of a package it already has, so the first one goes in
by hand. The winget job stays off until the repository variable `WINGET_ENABLED`
is `true`.

1. Fork [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs) if you
   haven't.
2. After the release, write the manifests and push them to your fork. The script
   takes each `InstallerSha256` from the release's `checksums.txt`, checks that
   each installer URL serves that file, and runs `winget validate`. Then it puts
   the three files on your fork's branch `uvw.Rekey-<version>`, as one commit on
   winget-pkgs' `master`, and writes the pull request body:

   ```powershell
   pwsh installer/winget.ps1 -Push
   ```

3. Test the install in Windows Sandbox with winget-pkgs' own script. Windows
   Sandbox is an optional Windows feature; turning it on needs an admin
   PowerShell and a restart:

   ```powershell
   # Once, in an admin PowerShell, then restart:
   Enable-WindowsOptionalFeature -FeatureName "Containers-DisposableClientVM" -All -Online
   # Then:
   Invoke-WebRequest https://raw.githubusercontent.com/microsoft/winget-pkgs/master/Tools/SandboxTest.ps1 -OutFile $env:TEMP\SandboxTest.ps1
   & $env:TEMP\SandboxTest.ps1 target\winget\manifests\u\uvw\Rekey\<version>
   ```

   The sandbox installs Rekey with winget, which should start it with its
   welcome note. Check the tray icon and that Windows+C copies in Notepad inside
   the sandbox, then close the sandbox, which discards it.

4. Open the pull request, then check the "Tested manifest locally" box in its
   body. The Microsoft CLA bot asks you to sign the Contributor License
   Agreement on your first one; check that box once you have.

   ```sh
   gh pr create -R microsoft/winget-pkgs --base master --head uvw:uvw.Rekey-<version> \
     --title "New package: uvw.Rekey version <version>" --body-file target/winget/pr-body.md
   ```

   Its checks scan the installers with several antivirus engines. A flag the
   vendor can't confirm as false fails it with `Binary-Validation-Error`.

5. Add the `release` environment's secret `WINGET_TOKEN`: a classic token with
   the `public_repo` and `workflow` scopes. A fine-grained token can't open pull
   requests on another owner's repository. The workflow opens each later
   version's pull request from your fork with
   [komac](https://github.com/russellbanks/Komac), which
   `.github/workflows/hack/winget.sh` pins by version and SHA-256. komac syncs
   the fork with microsoft/winget-pkgs first, and GitHub refuses that sync
   without the `workflow` scope whenever winget-pkgs has changed its own
   workflows.
6. Set the repository variable `WINGET_ENABLED` to `true`. One command does
   both, and forks microsoft/winget-pkgs first if you haven't:
   `bash tools/release-setup.sh WINGET_TOKEN WINGET_ENABLED=true`.

### Turning on Chocolatey and Scoop

Both packages install the portable ZIP and leave `rekey.managed` beside
`rekey.exe`. Rekey then still checks for new versions, but shows
`choco upgrade rekey` or `scoop update rekey` in place of Install, as
[Updates](design.md#updates) describes. They wait for SignPath: Chocolatey's
moderation and Scoop's users both see VirusTotal results, and unsigned files
draw more flags.

#### Chocolatey

`installer/chocolatey` holds the package. It downloads the release's ZIP and
checks its SHA-256, so it embeds no binary and needs no `VERIFICATION.txt`. Its
install script unpacks the ZIP into the package's `tools` folder, writes
`rekey.managed`, keeps Chocolatey from wrapping `rekey.exe` in a shim, and adds
a Start menu shortcut for all users. Then it starts Rekey, unless the install
ran with `--params "/NoStart"` or without a desktop, such as one run as SYSTEM.
Before an upgrade or uninstall, `chocolateybeforemodify.ps1` quits every
`rekey.exe` that runs from the package, and an upgrade starts Rekey again only
when it was running. Uninstalling removes the shortcut. It removes the Start
with Windows value only when the account that uninstalls is the one signed in at
the desktop.

Chocolatey runs elevated and Rekey doesn't. The script starts `rekey.exe`
elevated, and Rekey starts itself again through Explorer as the signed-in user,
as [Run as administrator](design.md#windows-side) describes. With
over-the-shoulder elevation, where another account approved the prompt, Rekey
still starts for the person at the keyboard. The install script never writes
HKCU, which would be the elevated account's.

The release workflow's Chocolatey job writes the ZIP's SHA-256 into
`tools/chocolateyinstall.ps1`, packs the package, and pushes it. To turn it on:

1. Make an account on
   [community.chocolatey.org](https://community.chocolatey.org/account/Register)
   and copy the API key from your account page.
2. Test the package on a test PC from an administrator shell. Put the ZIP's
   SHA-256 from the release's `checksums.txt` in place of `PORTABLE_ZIP_SHA256`
   in a copy of the folder, then run `choco pack`,
   `choco install rekey --source . -y`,
   `choco upgrade rekey --source . -y --force`, and `choco uninstall rekey -y`.
   Rekey should start unelevated after the install and again after the upgrade,
   which Task Manager's Details tab shows under **Elevated**.
   `installer/test-elevated.ps1` checks the same with a local package and a test
   build, so this step checks the published ZIP.
3. Store the key and turn the job on:

   ```sh
   bash tools/release-setup.sh CHOCOLATEY_API_KEY CHOCOLATEY_ENABLED=true
   ```

The next release pushes its package. Each version goes through automated
validation, a test install, and a VirusTotal scan. A new package, and each
version from a maintainer the site doesn't trust yet, also waits for a human
moderator, which can take days. The package page shows the results, and a
moderator's questions arrive by email.

#### Scoop

`installer/scoop/rekey.json` is the manifest for Scoop's
[Extras bucket](https://github.com/ScoopInstaller/Extras). It writes
`rekey.managed` before installing and adds a Start menu shortcut. It has no
`bin`, since Rekey is a tray app, and persists nothing, since the config lives
in `%APPDATA%`. Before an uninstall it quits Rekey. Scoop won't update an app
that's running, so Rekey's Updates card asks Scoop users to quit it first.

It needs no workflow job. Extras takes a new manifest only through a pull
request that follows an approved package request, and its Excavator bot runs
`checkver` and `autoupdate` every few hours, reading `checksums.txt` for the
hash. After one pull request by hand, each release reaches Scoop on its own, and
Extras turns down pull requests that only bump the version. To submit it:

1. Open a "Package Request" issue on ScoopInstaller/Extras and wait for a
   maintainer to accept it. Its criteria ask for a project that's "reasonably
   well-known and widely used", which for a GitHub project means at least 100
   stars or 50 forks, so wait for that. The issue's answers:

   | Field                                | Answer                                                                                                                                        |
   | ------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------- |
   | Title                                | `[Request]: Rekey`                                                                                                                            |
   | Criteria                             | Check all five: the install unpacks a versioned ZIP, with short install and uninstall scripts                                                 |
   | Name                                 | Rekey                                                                                                                                         |
   | Description                          | Tray app that makes a Mac keyboard behave like macOS on Windows 11: Cmd shortcuts, Option+arrows, and Caps Lock switching the input language. |
   | Homepage                             | `https://github.com/uvw/rekey`                                                                                                                |
   | Download Link(s)                     | `https://github.com/uvw/rekey/releases/download/v<version>/Rekey_<version>_x64_portable.zip`                                                  |
   | Some Indication of Popularity/Repute | The repository's stars and forks, the Microsoft Store listing, the winget package `uvw.Rekey`, and the Chocolatey package `rekey`             |

2. Fill in the version, URL, and hash from the latest release with Scoop's own
   tool:

   ```powershell
   & "$(scoop prefix scoop)\bin\checkver.ps1" -App rekey -Dir installer\scoop -Update -ForceUpdate
   ```

3. Test it: `scoop install .\installer\scoop\rekey.json`, start Rekey from the
   Start menu, check that settings shows `scoop update rekey`, then
   `scoop uninstall rekey`.
4. Fork ScoopInstaller/Extras, add the file as `bucket/rekey.json`, and open a
   pull request titled `rekey: Add version <version>` that links the issue.
   Comment `/verify` on it to run the bucket's checks.

The manifest in this repository stays at its first version: release-please can't
bump a version inside a JSON URL, and Extras keeps its own copy current.

## Verifying the workflows

Do this after the [repository settings](#repository-settings) and before
[the first release](#the-first-release). Actions minutes are free for a public
repository, so each workflow and job runs here once on purpose, and nothing gets
released. Run the commands from a Bash shell in a clone of `main`, with `gh`
signed in as the owner. These helpers find a run and list its jobs:

```sh
last_run() { sleep 5; gh run list --workflow "$1" --limit 1 --json databaseId -q '.[0].databaseId'; }
run_jobs() { gh run view "$1" --json jobs -q '.jobs[] | "\(.name): \(.conclusion)"'; }
pr_checks() { gh pr checks "$1" --json name,bucket -q '.[] | "\(.name): \(.bucket)"'; }
pending_env() { gh api "repos/uvw/rekey/actions/runs/$1/pending_deployments" --jq '.[0].environment.id'; }
```

### Local pre-flight

Run these before you push a change to `.github/workflows` or
`.github/dependabot.yml`. uv fetches each tool for your user only, with zizmor
at the version CI pins:

```sh
uvx --from 'actionlint-py==1.7.12.*' --with 'shellcheck-py==0.12.*' actionlint
uvx zizmor@1.33.1 --offline .github
uvx zizmor@1.33.1 --offline --persona=pedantic .github
GH_TOKEN=$(gh auth token) uvx zizmor@1.33.1 .github
uvx check-jsonschema@0.40.0 --builtin-schema vendor.dependabot .github/dependabot.yml
uvx check-jsonschema@0.40.0 --builtin-schema vendor.github-workflows .github/workflows/*.yml
bash tools/release-setup.sh --dry-run
```

Pass:

1. actionlint prints nothing. It runs shellcheck on every `run:` script.
2. Each zizmor run says "No findings to report". Five findings stay ignored by
   inline comments: the three `self-repository` uses, `secrets-inherit` in
   `release-please.yml`, and `dangerous-triggers` on the `workflow_run` trigger
   in `notices.yml`.
3. check-jsonschema prints `ok` for both.
4. The setup script's dry run has no "would" line.

### CI

Open one throwaway pull request per kind of change, each from `main`, and check
which jobs ran. "skipping" is the expected result for a job the change doesn't
need. Every pull request here closes unmerged.

1. **Rust:**

   ```sh
   git switch -c test/ci-rust origin/main
   echo '// CI check, never merged' >> crates/rekey-core/src/lib.rs
   git commit -qam 'test(core): check the rust jobs' && git push -qu origin HEAD
   gh pr create --title 'test(core): check the rust jobs' --body 'Throwaway, closes unmerged.'
   gh pr checks test/ci-rust --watch; pr_checks test/ci-rust
   ```

   Pass: Changed files, Rust, Markdown and YAML, Dependency licenses, Workflow
   audit, Secrets, Pull request title, and CI (all green) pass. Cargo.lock is
   current, Third-party notices, and Website skip.
   `gh pr checks test/ci-rust --required` lists CI (all green) and Pull request
   title.

2. **Docs only:** the same steps on `test/ci-docs`, appending
   `printf '\nCI check, never merged.\n' >> docs/troubleshooting.md`, titled
   `docs: check the docs-only jobs`. Pass: Rust, Third-party notices, Website,
   and Cargo.lock is current skip; the rest pass, CI (all green) included.
3. **Website only:** `test/ci-site`, appending
   `printf '\n// CI check, never merged.\n' >> site/src/pages.ts`, titled
   `test(site): check the website job`. Pass: Website runs and passes, and Rust
   skips.
4. **Notices only:** `test/ci-notices`, appending
   `printf '\n# CI check, never merged.\n' >> tools/about/about.toml`, titled
   `test: check the notices job`. Pass: Third-party notices runs and passes,
   since the output doesn't change, and Rust skips.
5. **A release-please head:** a branch named `release-please--ci-check` with the
   docs change from 2, titled `chore: check the release pull request gate`.
   Pass: every job runs and passes, though only a doc changed: Cargo.lock is
   current, Rust, Third-party notices, Website, and Chocolatey and Scoop
   packages among them. Only a branch in this repository, in a pull request that
   you or `github-actions[bot]` opened, takes this path. A fork's
   `release-please--*` branch runs the jobs its files need.
   `bash .github/workflows/hack/changes.sh test` checks both in Markdown and
   YAML.
6. **All green fails when a job fails:** push a second commit to `test/ci-docs`
   that adds a line over 80 columns to `docs/troubleshooting.md`. Pass: the
   earlier run, if still going, shows as cancelled in
   `gh run list --branch test/ci-docs --workflow ci.yml`. Markdown and YAML and
   CI (all green) fail, and `gh pr view test/ci-docs --json mergeStateStatus`
   says `BLOCKED`.
7. **The pull request title:** on `test/ci-docs`, run
   `gh pr edit test/ci-docs --title 'Check the title'`. Pass: Pull request title
   fails, and `gh run list --branch test/ci-docs --workflow ci.yml` gains no new
   run. Then set it back with
   `gh pr edit test/ci-docs --title 'docs: check the docs-only jobs'`, and the
   title check passes.
8. **A push to `main`:** the commit that turned the workflows on already ran CI
   as a push:

   ```sh
   run_jobs "$(gh run list --workflow ci.yml --branch main --event push -L 1 \
     --json databaseId -q '.[0].databaseId')"
   ```

   Pass: every job succeeded but Cargo.lock is current, which skips. That commit
   changed `ci.yml`, so Rust, Third-party notices, and Website all ran.

Clean up once the Release section below is done, since its branch-rule check
reuses `test/ci-rust`:

```sh
for b in test/ci-rust test/ci-docs test/ci-site test/ci-notices release-please--ci-check; do
  gh pr close "$b" --delete-branch
done
```

### Security

```sh
gh workflow run security.yml
run=$(last_run security.yml); gh run watch "$run" --exit-status; run_jobs "$run"
```

Pass: Dependency advisories and Workflow audit, online succeed. A failed
advisories job names a crate advisory, which is a finding to fix, not a workflow
fault.

### Tool pins

Dependabot can't see the tools the workflows download or pass to an action:
gitleaks, cargo-about, cargo-deny, zizmor, komac, the Microsoft Store CLI,
PSScriptAnalyzer, WiX, NSIS, and minisign. `tool-pins.yml` checks each against
its latest stable release every week. It keeps one issue labeled `tool-pins`
open, listing each pin that's behind with every doc and script that names the
same version, and closes it once none are. A pull request that changes
`.github/` gets a dry run instead, which fails when a pin moved where the check
can't find it.

WiX 7 requires accepting its [Open Source Maintenance Fee EULA][osmf]. The
maintainer accepted it for Rekey, so `installer/build.ps1` passes
`-acceptEula wix7` to each `wix` command. The fee applies only to projects that
earn US$10,000 or more a year, and Rekey is free.

[osmf]: https://github.com/wixtoolset/wix/blob/main/OSMFEULA.txt

```sh
gh workflow run tool-pins.yml
run=$(last_run tool-pins.yml); gh run watch "$run" --exit-status; run_jobs "$run"
gh issue list --label tool-pins
```

Pass: Tool pins against their latest releases succeeds. The issue lists exactly
the pins that are behind, or no issue is open when none are.

### Pages

```sh
gh workflow run pages.yml
run=$(last_run pages.yml); gh run watch "$run" --exit-status; run_jobs "$run"
gh api repos/uvw/rekey/pages --jq '.status, .source'
for p in "" privacy/ security/ design/; do
  curl -fsS -o /dev/null -w "%{http_code} /rekey/$p\n" "https://uvw.github.io/rekey/$p"
done
```

Pass: Build the site and Push to gh-pages succeed. A second run logs "The site
hasn't changed." Pages serves `gh-pages` from `/`, each page returns 200, and
the download links point at the releases page, since no release exists yet.

### Release Please

The push that turned the workflows on started it. If no release pull request is
open, run it by hand with `gh workflow run release-please.yml`.

```sh
gh run list --workflow release-please.yml -L 3
pr=$(gh pr list --label 'autorelease: pending' --json number -q '.[0].number')
gh pr view "$pr" --json title,author,headRefName
gh pr diff "$pr" --name-only
pr_checks "$pr"
```

Pass:

1. The run succeeded, and its Release job skipped, since nothing was tagged.
   Format the changelog succeeded, and so did Write the release notes, with a
   notice when `COPILOT_TOKEN` isn't set.
2. The pull request's title is `chore(main): release 1.0.0` or close to it, and
   its author is you, not `github-actions[bot]`. That proves
   `RELEASE_PLEASE_TOKEN` works. Its checks started without an approval.
3. The diff touches `CHANGELOG.md`, the manifest, `Cargo.toml`, and
   `Cargo.lock`, all at 1.0.0. The winget files, the Chocolatey package, and the
   bug report template already say 1.0.0, so they first change in the next
   release's pull request. With `COPILOT_TOKEN` set, the diff also adds
   `docs/release-notes/v1.0.0.md`. The pull request's last commit, from Push to
   the release pull request, is `chore: format the changelog`,
   `chore: write the release notes`, or
   `chore: format the changelog and write the release notes`.
4. Cargo.lock is current and Markdown and YAML pass, the latter running
   `tools/check-versions.sh`. So do Rust, Third-party notices, Website, and
   Chocolatey and Scoop packages, at the new version.

Don't merge it: it's the first release's pull request. If its author is
`github-actions[bot]`, its token needs renewing, as
[When it fails](#when-it-fails) says.

### Release

Each run below starts from `main`. None tags or publishes anything.

1. **A plain dry run:**

   ```sh
   gh workflow run release.yml --ref main -f dry-run=true
   run=$(last_run release.yml); gh run watch "$run" --exit-status; run_jobs "$run"
   gh run download "$run" -D "$TEMP/rekey-dry-run"
   ```

   Pass: Release eligibility, Build, Package, and Install test succeed. Each job
   under CI, listed as `CI / <job>`, passes, and only
   `CI / Cargo.lock is current` skips. Approve, both SignPath jobs, Sign
   updates, Attest provenance, Publish, Website, Microsoft Store, winget, and
   Chocolatey skip, so no job reached an environment or a secret, made an
   attestation, or asked for an approval. The download holds `exe`,
   `webview2-loader`, `portable`, `installers`, `sbom`, and `msix`. Install the
   setup program and the MSI from it, and test the MSIX as
   [Testing the Store package](#testing-the-store-package) describes.

2. **A dry run that signs:** this tests `REKEY_UPDATE_SIGNING_KEY` the way a
   release uses it.

   ```sh
   gh workflow run release.yml --ref main -f dry-run=true -f test-signing=true
   run=$(last_run release.yml); sleep 30
   gh api "repos/uvw/rekey/actions/runs/$run/pending_deployments" --jq '.[].environment.name'
   gh api -X POST "repos/uvw/rekey/actions/runs/$run/pending_deployments" \
     -F "environment_ids[]=$(pending_env "$run")" -f state=approved -f comment='Signing test'
   gh run watch "$run" --exit-status; run_jobs "$run"
   gh run download "$run" -n installers -n signatures -D "$TEMP/rekey-signed"
   pub=$PWD/crates/rekey-update/rekey-update.pub
   cd "$TEMP/rekey-signed"
   for f in installers/Rekey_*; do
     minisign -V -p "$pub" -m "$f" -x "signatures/${f#installers/}.minisig"
   done
   ```

   Pass: the only pending environment is `release-approval`. After you approve,
   Sign updates succeeds and both signatures verify. Attest provenance, Publish,
   and every job after them skip, and `gh release list` stays empty.

3. **A rejected approval:** start another run as in 2, and answer it with
   `-f state=rejected -f comment='Reject test'` in place of the approval. Pass:
   Approve fails as rejected, the signing jobs and Publish skip, and the run
   ends in failure. Build, Package, and Install test still succeed.
4. **A tag that doesn't exist:**
   `gh workflow run release.yml --ref main -f dry-run=true -f tag=v0.0.0`. Pass:
   Release eligibility fails, and every other job skips.
5. **The branch rule:**

   ```sh
   gh workflow run release.yml --ref test/ci-rust -f dry-run=true -f test-signing=true
   ```

   Pass: Approve fails, saying the branch isn't allowed to deploy to
   `release-approval`, and nothing asks for approval or reads a secret.

A dry run's installers and signatures expire after a day, and its other
artifacts on the repository's schedule. Delete the downloads from `$TEMP`.

### Dependabot

GitHub reads `.github/dependabot.yml` from `main`. Under Insights, Dependency
graph, Dependabot, it lists five update jobs: Cargo at `/`, npm at `/tools`,
`/.github/release-notes`, and `/site`, and GitHub Actions at `/`. Each runs as a
"Dependabot Updates" Actions run:

```sh
gh run list --workflow 'Dependabot Updates' -L 10
```

Pass: no update job shows a config error, and each run succeeds. When the first
Dependabot pull requests arrive, check their titles, such as
`chore(deps): Bump ...`, pass the Pull request title check, and that a Cargo
group runs the Rust job. Merge or close them as usual.

On the first Cargo pull request whose crates change the notices, Third-party
notices fails, and the Dependabot notices run after it commits
`chore(deps): regenerate the third-party notices` to the pull request:

```sh
gh run list --workflow notices.yml -L 3
```

Pass: that run succeeds, and the commit's CI run passes Third-party notices and
CI (all green). A Cargo pull request whose notices don't change, or whose CI
fails for another reason, gets no commit.

### What only a release can check

The tag path itself waits for the first release: release-please calling the
Release workflow with the new tag, Attest provenance, Publish, and the Website
job after it. Then check one download with
`gh attestation verify <file> --repo uvw/rekey`. It's also the first check that
the release tags ruleset lets `RELEASE_PLEASE_TOKEN` create the tag.

If the ruleset refuses it, [create the tag](#creating-the-tag) yourself.

The Microsoft Store, SignPath, winget, and Chocolatey jobs stay skipped until
each is set up, so check each one's first run when it is.

Self-update has its own tests in `crates/rekey/src/update.rs`, from the check to
the installer's quiet command, and `installer/test-update.ps1` runs the real
setup program and MSI through `rekey.exe update install` against a fake release
signed by a throwaway key. Neither checks the release key or GitHub's download
redirects. For the first release after 1.0.0, before you announce it, install
1.0.0 with the setup program, select **Install** in settings, and check that
Rekey comes back on the new version with no error in settings. Then uninstall it
and do the same with the MSI.

## The first release

1. Merge a `feat` or `fix` commit to `main`. release-please opens its release
   pull request for 1.0.0, the config's `initial-version`. Leave the manifest as
   `{}` until then.
2. Before merging it, run the release workflow with **dry-run** and
   **test-signing** checked, as [Release](#release) describes, and test the
   setup program, the MSI, and the MSIX from its artifacts.
3. Merge the release pull request and approve the release when GitHub asks.
4. Scan the files with Microsoft Defender, and submit any flagged one, as
   [Before each release](#before-each-release) describes.
5. Submit the first Store package by hand, as
   [Microsoft Store](#microsoft-store) describes, then set `STORE_PRODUCT_ID` so
   later releases go to the Store on their own.

## Code signing policy

The README and the website carry this text once SignPath signs releases:

> Free code signing provided by [SignPath.io](https://about.signpath.io),
> certificate by [SignPath Foundation](https://signpath.org).
>
> Committers and reviewers: [Max Kostovetski](https://github.com/uvw).
> Approvers: [Max Kostovetski](https://github.com/uvw).
>
> Privacy: Rekey uses the network only to check for and download updates: once a
> day while Updates is on in settings, and whenever you select Check for updates
> or Install. Each request goes to GitHub and carries Rekey's version and
> nothing else about you.

[routes]: research/signing-and-antivirus.md#false-positive-routes
