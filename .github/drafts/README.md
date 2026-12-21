# Drafts

This folder holds the drafted CI, release, website, and Dependabot setup:
`workflows/` (`ci.yml`, `pr-title.yml`, `security.yml`, `release-please.yml`,
`release.yml`, and `pages.yml`), `dependabot.yml`, which covers Cargo, the
GitHub Actions, `tools`, and `site`, and the release-please config and manifest.

It's off on purpose until the repository is public. GitHub ignores this folder,
so nothing here runs.

## Already set

These repository settings are in place while the repository is private:

1. Dependabot alerts and Dependabot security updates.
2. Squash merging only, with the pull request's title and body as the commit,
   delete branch on merge, and allow update branch.
3. Actions must pin every action to a full commit SHA, and the default token is
   read only.
4. The homepage, <https://uvw.github.io/rekey/>, and the topics.

## Going public

Do these in order. A skipped step leaves a link or a check broken on day one.
Run the commands from a Bash shell with `gh` signed in as the owner, whose user
ID is 1078682.

1. **Check the history.** Run `gitleaks git` over the whole history, and check
   `git ls-files` for anything that shouldn't be public, such as a `.key` file.
2. **Make the repository public** under Settings, General, Danger Zone. The
   steps below fail while it's private.
3. **Security.** Turn on private vulnerability reporting, which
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

4. **Auto-merge**, which a private repository on the Free plan can't have:

   ```sh
   gh api -X PATCH repos/uvw/rekey -F allow_auto_merge=true
   ```

5. **Environments and secrets.** Run `tools/release-setup.sh`, as
   [Releasing](../../docs/releasing.md#the-setup-script) describes. It makes
   three environments, each deploying only from `main`, and the first two also
   from tags `v*`:
   1. `release-approval`, with you as the required reviewer, self-review
      allowed, and no secrets.
   2. `release`, with no reviewers. It holds `REKEY_UPDATE_SIGNING_KEY` now, and
      later the four `PARTNER_CENTER_*` secrets, `SIGNPATH_API_TOKEN`,
      `WINGET_TOKEN`, and `CHOCOLATEY_API_KEY` as each route is set up.
   3. `release-please`, with no reviewers, holding `RELEASE_PLEASE_TOKEN`: a
      fine-grained token for this repository with contents and pull requests
      write access.

   Then it saves the update key from the key file you keep outside the
   repository, and opens the page that makes `RELEASE_PLEASE_TOKEN` and asks you
   to paste it:

   ```sh
   bash tools/release-setup.sh --dry-run --key-file <path to rekey-update.key>
   bash tools/release-setup.sh --key-file <path to rekey-update.key>
   ```

6. **Switch the drafts on.** Move `workflows/*` to `.github/workflows/`, and
   `dependabot.yml` and both `release-please-*.json` files to `.github/`. Update
   the checks and pull request sections of `docs/contributing.md` and the "while
   the repository is private" lines in `AGENTS.md`, in the same commit. Run the
   [local pre-flight](#local-pre-flight) before you push it.
7. **A ruleset for `main`.** It requires a pull request that squash-merges, code
   owner review, and the checks `CI (all green)` and `Pull request title`, and
   blocks force pushes and deletion. GitHub doesn't let you approve your own
   pull request, so admins may bypass it, but only by merging a pull request.
   Your own change to `.github/`, `AGENTS.md`, or `CLAUDE.md` can then merge,
   and anyone else's waits for your review.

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
       "required_review_thread_resolution":false}},
     {"type":"required_status_checks","parameters":{"strict_required_status_checks_policy":false,
       "required_status_checks":[{"context":"CI (all green)"},{"context":"Pull request title"}]}}
    ]}
   EOF
   ```

   Once code scanning has run, a `code_scanning` rule can also block a merge on
   high-severity alerts.

8. **A ruleset for release tags.** Only an admin can create a `v*` tag, and
   nobody can move or delete one unless an admin overrides it. The `release`
   environment admits `v*` tags, so a tag anyone else pushed could otherwise run
   an edited `release.yml` with the signing key. release-please creates the tag
   with `RELEASE_PLEASE_TOKEN`, your fine-grained token, which acts as you, so
   the admin bypass covers it. Without that secret, release-please falls back to
   `GITHUB_TOKEN`, which can't create the tag.

   ```sh
   gh api -X POST repos/uvw/rekey/rulesets --input - <<'EOF'
   {"name":"release tags","target":"tag","enforcement":"active",
    "conditions":{"ref_name":{"include":["refs/tags/v*"],"exclude":[]}},
    "bypass_actors":[{"actor_id":5,"actor_type":"RepositoryRole","bypass_mode":"always"}],
    "rules":[{"type":"creation"},{"type":"update"},{"type":"deletion"},{"type":"non_fast_forward"}]}
   EOF
   ```

9. **Website.** Run the Pages workflow once from the Actions tab, so it pushes
   the `gh-pages` branch, then serve Pages from it. Check that
   <https://uvw.github.io/rekey/privacy/> loads, since the Store listing links
   it.

   ```sh
   gh api -X POST repos/uvw/rekey/pages -f build_type=legacy -f 'source[branch]=gh-pages' -f 'source[path]=/'
   ```

10. **Check the security policy.** The Security tab should show
    `docs/security.md`:

    ```sh
    gh api repos/uvw/rekey/community/profile --jq '.files.security'
    ```

## Verify the workflows

Do this after [Going public](#going-public) and before
[the first release](#the-first-release). Actions minutes are free once the
repository is public, so each workflow and job runs here once on purpose, and
nothing gets released. Run the commands from a Bash shell in a clone of `main`,
with `gh` signed in as the owner. These helpers find a run and list its jobs:

```sh
last_run() { sleep 5; gh run list --workflow "$1" --limit 1 --json databaseId -q '.[0].databaseId'; }
run_jobs() { gh run view "$1" --json jobs -q '.jobs[] | "\(.name): \(.conclusion)"'; }
pr_checks() { gh pr checks "$1" --json name,bucket -q '.[] | "\(.name): \(.bucket)"'; }
pending_env() { gh api "repos/uvw/rekey/actions/runs/$1/pending_deployments" --jq '.[0].environment.id'; }
```

### Local pre-flight

Run these after moving the files in step 6 of Going public and before pushing
that commit, and again after any workflow change. uv fetches each tool for your
user only, with zizmor at the version CI pins:

```sh
uvx --from 'actionlint-py==1.7.12.*' --with 'shellcheck-py==0.11.*' actionlint
uvx zizmor@1.32.0 --offline .github
uvx zizmor@1.32.0 --offline --persona=pedantic .github
GH_TOKEN=$(gh auth token) uvx zizmor@1.32.0 .github
uvx check-jsonschema@0.33.0 --builtin-schema vendor.dependabot .github/dependabot.yml
uvx check-jsonschema@0.33.0 --builtin-schema vendor.github-workflows .github/workflows/*.yml
bash tools/release-setup.sh --dry-run
```

Pass:

1. actionlint prints nothing. It runs shellcheck on every `run:` script.
2. Each zizmor run says "No findings to report". Three findings stay ignored by
   inline comments: both `self-repository` uses and `secrets-inherit` in
   `release-please.yml`.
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
   Rust change from 1, titled `chore: check the release pull request gate`.
   Pass: Cargo.lock is current runs and passes, and Rust, Third-party notices,
   and Website skip, though a Rust file changed.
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
8. **A push to `main`:** the step 6 commit already ran CI as a push:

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

The step 6 push started it. If no release pull request is open, run it by hand
with `gh workflow run release-please.yml`.

```sh
gh run list --workflow release-please.yml -L 3
pr=$(gh pr list --label 'autorelease: pending' --json number -q '.[0].number')
gh pr view "$pr" --json title,author,headRefName
gh pr diff "$pr" --name-only
pr_checks "$pr"
```

Pass:

1. The run succeeded, and its Release job skipped, since nothing was tagged.
2. The pull request's title is `chore(main): release 1.0.0` or close to it, and
   its author is you, not `github-actions[bot]`. That proves
   `RELEASE_PLEASE_TOKEN` works. Its checks started without an approval.
3. The diff touches `CHANGELOG.md`, the manifest, `Cargo.toml`, `Cargo.lock`,
   the winget files, the Chocolatey package, and the bug report template, all at
   1.0.0.
4. Cargo.lock is current and Markdown and YAML pass, the latter running
   `tools/check-versions.sh`. Rust skips.

Don't merge it: it's the first release's pull request. If its author is
`github-actions[bot]` and its checks wait for approval, renew the token with
`bash tools/release-setup.sh RELEASE_PLEASE_TOKEN`, then rerun release-please.

### Release

Each run below starts from `main`. None tags or publishes anything.

1. **A plain dry run:**

   ```sh
   gh workflow run release.yml --ref main -f dry-run=true
   run=$(last_run release.yml); gh run watch "$run" --exit-status; run_jobs "$run"
   gh run download "$run" -D "$TEMP/rekey-dry-run"
   ```

   Pass: Build and Package succeed. Approve, both SignPath jobs, Sign updates,
   Publish, Website, Microsoft Store, winget, and Chocolatey skip, so no job
   reached an environment or a secret, and GitHub asked for no approval. The
   download holds `exe`, `webview2-loader`, `portable`, `installers`, and
   `msix`. Install the setup program and the MSI from it, and test the MSIX as
   [Testing the Store package](../../docs/releasing.md#testing-the-store-package)
   describes.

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
   Sign updates succeeds and both signatures verify. Publish and every job after
   it skip, and `gh release list` stays empty.

3. **A rejected approval:** start another run as in 2, and answer it with
   `-f state=rejected -f comment='Reject test'` in place of the approval. Pass:
   Approve fails as rejected, the signing jobs and Publish skip, and the run
   ends in failure. Build and Package still succeed.
4. **The branch rule:**

   ```sh
   gh workflow run release.yml --ref test/ci-rust -f dry-run=true -f test-signing=true
   ```

   Pass: Approve fails, saying the branch isn't allowed to deploy to
   `release-approval`, and nothing asks for approval or reads a secret.

Dry-run artifacts expire on their own. Delete the downloads from `$TEMP`.

### Dependabot

GitHub reads `.github/dependabot.yml` when the step 6 commit lands. Under
Insights, Dependency graph, Dependabot, it lists four update jobs: Cargo at `/`,
npm at `/tools` and `/site`, and GitHub Actions at `/`. Each runs as a
"Dependabot Updates" Actions run:

```sh
gh run list --workflow 'Dependabot Updates' -L 10
```

Pass: no update job shows a config error, and each run succeeds. When the first
Dependabot pull requests arrive, check their titles, such as
`chore(deps): Bump ...`, pass the Pull request title check, and that a Cargo
group runs the Rust job. Merge or close them as usual.

### What only a release can check

The tag path itself waits for the first release: release-please calling the
Release workflow with the new tag, Publish, the Website job after it, and the
beta title and notes. It's also the first check that the release tags ruleset
lets `RELEASE_PLEASE_TOKEN` create the tag. If it doesn't, the release-please
job fails before any draft release, and nothing is signed. The Microsoft Store,
SignPath, winget, and Chocolatey jobs stay skipped until each is set up, so
check each one's first run when it is.

Self-update has its own tests in `crates/rekey/src/update.rs`: they run Install
from the check to the installer's quiet command against a local release signed
by a test key. They can't run the real installers through `rekey.exe`, or a
release-signed one. So for the first release after 1.0.0, before you announce
it, install 1.0.0 with the setup program, select **Install** in settings, and
check that Rekey comes back on the new version with no error in settings. Then
uninstall it and do the same with the MSI.

## The first release

1. Merge a `feat` or `fix` commit to `main`. release-please opens its release
   pull request for 1.0.0, the config's `initial-version`. Leave the manifest as
   `{}` until then.
2. Before merging it, run the release workflow with **dry-run** and
   **test-signing** checked, as [Release](#release) describes, and test the
   setup program, the MSI, and the MSIX from its artifacts.
3. Merge the release pull request and approve the release when GitHub asks.
4. Scan the files with Microsoft Defender, and submit any flagged one, as
   [Before each release](../../docs/releasing.md#before-each-release) describes.
5. Submit the first Store package by hand, as
   [Microsoft Store](../../docs/releasing.md#microsoft-store) describes, then
   set `STORE_PRODUCT_ID` so later releases go to the Store on their own.

## Later

1. Chocolatey and Scoop, once SignPath signs the releases, as
   [Turning on Chocolatey and Scoop](../../docs/releasing.md#turning-on-chocolatey-and-scoop)
   describes.
