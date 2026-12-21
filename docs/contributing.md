# Contributing to Rekey

How to build Rekey, and the rules for changing it. The [docs index](README.md)
lists every document. Coding agents also read [AGENTS.md](../AGENTS.md).

## Getting started

### Prerequisites

1. Windows 11, which ships the WebView2 runtime the settings window needs.
2. [rustup](https://rustup.rs) and the Microsoft C++ Build Tools. Run
   `rustup toolchain install` in the repository to get the Rust version
   `rust-toolchain.toml` pins.
3. Node.js at the version in `tools/.nvmrc`, for the Markdown checks. Run
   `npm ci --prefix tools` once to install the pinned Prettier and
   markdownlint-cli2.
4. [cargo-deny](https://github.com/EmbarkStudios/cargo-deny):
   `cargo install --locked cargo-deny`.
5. Git Bash, which Git for Windows ships, and
   [jq](https://jqlang.org/download/), for the shell checks:
   `winget install jqlang.jq`.

### Building and running

```powershell
cargo build                     # target\debug\rekey.exe and WebView2Loader.dll
cargo run -p rekey              # the daemon: keyboard hook and tray icon
cargo run -p rekey -- settings  # the settings window
```

A running Rekey remaps every key on the machine. To keep your own copy's config
and log untouched, run a test copy as a named instance with a scratch data
folder:

```powershell
$env:REKEY_INSTANCE = "dev"
$env:REKEY_DATA_DIR = "$env:TEMP\rekey-dev"
cargo run -p rekey
```

Quit it from its tray menu when you're done. Set `REKEY_TRACE=1` to log key
events while debugging; never leave it on.

### Building the installers

`installer/` holds the setup program, an NSIS script, and the MSI, a WiX source.
Both install per user into `%LOCALAPPDATA%\Programs\Rekey` with no admin prompt.
Building them needs [NSIS](https://nsis.sourceforge.io) 3 and the WiX .NET
tool 7. NSIS can live in any folder: unzip its ZIP and pass `-Makensis`. WiX 7
runs only under its [Open Source Maintenance Fee EULA][osmf], which the
maintainer accepted for Rekey, so `build.ps1` passes `-acceptEula wix7` to each
`wix` command.

[osmf]: https://github.com/wixtoolset/wix/blob/main/OSMFEULA.txt

```powershell
dotnet tool install --global wix --version 7.0.1
cargo build --release --locked -p rekey
pwsh installer/build.ps1 -Makensis <nsis folder>\makensis.exe
pwsh installer/test.ps1 -Makensis <nsis folder>\makensis.exe
```

`build.ps1` takes the version from `Cargo.toml` and writes
`Rekey_<version>_x64-setup.exe` and `Rekey_<version>_x64.msi` to
`target\installer`. `test.ps1` builds copies named Rekey Install Test, then
installs, updates, and uninstalls them in a scratch folder,
`%TEMP%\rekey-installtest` unless `-Root` names another. They use their own Run
value, window class, and data folder, so your own Rekey keeps running untouched,
and the script checks that at the end. `build.ps1 -Test` takes the data folder
as `-DataDir` and the instance as `-Instance`.

Microsoft Defender may quarantine the unsigned test copies in a folder it scans.
If it does, run `pwsh installer/test.ps1 -Root target\installtest` with the
build folder excluded from scanning.

`pwsh installer/test-update.ps1` updates an installed copy end to end, with no
admin rights. It builds `rekey.exe` 0.0.1 and 0.0.2 with the `install-test`
feature, signs 0.0.2's installers with a throwaway minisign key, and serves them
from a fake GitHub on 127.0.0.1. For the setup program and then the MSI, it
installs 0.0.1, starts it, runs `rekey.exe update install`, and checks that
0.0.2 replaced it and started again. It works in `target\updatetest`, finds
NSIS, WiX, and minisign, and downloads minisign 2.0.1 when it's missing.

The `install-test` feature makes a debug build the instance that
`REKEY_INSTALL_TEST_INSTANCE` names at build time. Its data goes in the folder
`REKEY_INSTALL_TEST_DATA_DIR` names, so Explorer or an MSI can start it without
the test's environment. Each test run names its own instance, such as
`installtest-update-<pid>`, so two runs at once never find each other's copies.
It trusts only the key file `REKEY_INSTALL_TEST_KEY` names, and asks the server
`REKEY_INSTALL_TEST_ORIGIN` names instead of GitHub. A release build with it
fails to compile, and a test in `rekey-core` checks that no build turns it on.

`pwsh installer/test-elevated.ps1` starts these test copies as administrator,
behind one UAC prompt:

1. `rekey.exe` itself.
2. The MSIX, signed with a throwaway certificate and sideloaded.
3. When Chocolatey is installed, a local package that it installs, upgrades
   twice, and uninstalls, with the portable ZIP served from 127.0.0.1.

With UAC on, each copy must start itself again through Explorer with
`--relaunched` at medium integrity. With an elevated token that has no linked
token, as with UAC off, it must run as it is and warn once. The script removes
everything it made and writes `target\elevatedtest\report.txt`. `-DryRun` builds
and prepares everything without elevating. The Admin workflow runs it on a
hosted runner, whose job token is elevated with no linked token.

`installer/test-release.ps1` checks a release's files before they go out: it
installs, inspects, and uninstalls the setup program and the MSI, and runs the
ZIP's `rekey.exe`. The release workflow runs it on the real files, which install
as Rekey, so elsewhere it takes only the test copies:

```powershell
pwsh installer/build.ps1 -Test -Makensis <nsis folder>\makensis.exe
pwsh installer/test-release.ps1 -Test -Dist target/installer -Version <version>
```

### Checking the Chocolatey and Scoop packages

`installer/test-packages.ps1` checks the Chocolatey package and the Scoop
manifest without installing either. It runs Scoop's schema, PSScriptAnalyzer,
and `choco pack` when `choco` is on the `PATH`. It also runs the package scripts
against stand-ins for the registry and the process list, to check when they
start Rekey again and when they remove Start with Windows. Run it after changing
`installer/chocolatey` or `installer/scoop`:

```powershell
Install-PSResource PSScriptAnalyzer -Version 1.25.0  # once
pwsh installer/test-packages.ps1
```

## Project layout

| Path                    | Contents                                                                                                                |
| ----------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| `crates/rekey-core`     | The key engine and the config. Pure Rust, no Windows calls, no `unsafe`.                                                |
| `crates/rekey`          | `rekey.exe`: the hook, key injection, tray, and startup                                                                 |
| `crates/rekey-settings` | The settings window, one HTML page shown in WebView2                                                                    |
| `crates/rekey-update`   | The updater: finds, downloads, and verifies a new release                                                               |
| `crates/rekey-e2e`      | A dev-only program that checks a running Rekey end to end                                                               |
| `installer`             | The setup program, the MSI, the Store package, and the scripts that build and test them                                 |
| `site`                  | The website, an Astro Starlight project                                                                                 |
| `assets`                | The icon's SVG sources and the script that builds the icons, and the GitHub preview image                               |
| `third_party`           | `WebView2Loader.dll`, with its license and source                                                                       |
| `docs`                  | The documents the [docs index](README.md) lists                                                                         |
| `tools`                 | The pinned Prettier and markdownlint-cli2, cargo-about's settings, the version check, the smoke test, and release setup |
| `.github`               | The workflows, Dependabot, the release-please config, templates, and CODEOWNERS                                         |

The settings page is plain HTML, CSS, and JavaScript compiled into `rekey.exe`,
with no build step.

### Translations

Each language is one file, `crates/rekey-settings/src/i18n/<code>.json`, listed
in `FILES` in `crates/rekey-settings/src/i18n.rs`. English fills any key a file
lacks, and the tests check that every file has every English key with the same
placeholders. Debug builds add the `qps-ploc` pseudo-language, which accents and
pads every English string, to catch text that isn't translated or doesn't fit.
Only English and Russian have been reviewed; a fix to another language comes as
a pull request to its file.

## Checks

Run these before you commit. Keep them clean, with zero warnings:

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
npx --prefix tools prettier --check .
npx --prefix tools markdownlint-cli2
bash tools/check-versions.sh
bash tools/release-setup-test.sh
bash .github/workflows/hack/sbom.sh test
```

CI runs them again on every pull request and every push to `main`. It also runs
the [smoke test](#the-smoke-test), builds the website, checks the third-party
notices and the Chocolatey and Scoop packages, audits the workflows, and scans
for secrets. It skips a job the change doesn't need, such as the Rust checks for
a docs-only change. The release pull request runs every job. A pull request
merges only once `CI (all green)` and `Pull request title` pass.

`npx --prefix tools prettier --write .` fixes what the Prettier check finds. It
wraps Markdown at 80 columns, so don't wrap by hand.

### The smoke test

`tools/smoke-test.ps1` starts a debug `rekey.exe` as its own instance with a
scratch data folder. It checks that Rekey logs its start and installs its hook,
that `rekey.exe settings` opens the window and its page loads in WebView2, that
a broken config edit is refused and a good one picked up, and that both
processes quit with nothing left running. It takes about five seconds, and the
settings window shows for one of them:

```powershell
cargo build --locked -p rekey
pwsh tools/smoke-test.ps1
```

The test copy remaps nothing, and the script presses no keys, so CI doesn't
check remapping, key injection, or the tray menu. It can't check a start without
administrator rights either, since a hosted runner runs everything as an
administrator. The live check below covers remapping and key injection.

### The live check

`cargo run -p rekey-e2e` checks Rekey end to end. It builds `rekey.exe`, starts
its own instance named `e2e` with a scratch data folder, presses each case's
keys through it, and compares what comes out with the design. Its own keyboard
hook swallows everything, so apps don't receive the keys, though programs that
read raw input, such as the Xbox Game Bar, still see them. `--list` shows the
cases, `--case <name>` runs one, and `--trace` prints every event the hooks saw
and starts Rekey with `REKEY_TRACE=1`.

The harness presses keys through `SendInput`, which Windows flags as injected.
It starts Rekey with `REKEY_E2E_TYPED_TAG` naming the harness's tag, so Rekey
treats those keys as typed. A step with an `o` in front, such as `o+Tab`, goes
in as another program's key instead, which Rekey passes through. The harness's
hook swallows those too, so a passed-through Win+Tab never opens Task View. Only
a debug `rekey.exe`, or a release one built with the `e2e` feature, honors the
tag. A release build of the live check builds Rekey that way, so before
`--no-build` with one, run `cargo build --release -p rekey --features e2e`.

A run pauses every other running Rekey, such as your own, and resumes it when
the run ends. Windows can put a running copy's hook back in ahead of the
harness's, and an active copy would then remap the harness's keys first. Closing
the console, signing out, or shutting down mid-run still stops the scratch
Rekey, releases any key left down, and resumes your copy. So does a panic in a
release build, which aborts. If the process is killed outright, resume your copy
from its tray menu.

To chase a case that fails only now and then, `--repeat <n>` plays the chosen
cases up to `n` times, such as `--case cmd-click --repeat 30 --trace`. It stops
at the first failure, or once about 25 seconds have passed, and prints how often
each case passed and failed.

Before it starts, it replays each case through the engine and refuses any that
could press Win+F11 or Win+G, which open the Xbox full screen experience and
Game Bar. A step fails when its events take over 50 ms to come out of Rekey. The
harness presses nothing after 110 seconds and fails the run, before its hooks
give up and let input through at 120 seconds.

A failed run ends by naming the failed cases and keeps the scratch data folder.
Its `report.txt` holds every case's result and, for each failed case, the
problems, each step with the events that followed it, and what Rekey logged
meanwhile.

A full run ends by opening the settings window as the same instance and saving a
screenshot of it below the title bar (`--shot <file>` picks where). The step
fails when the page hasn't drawn within 15 seconds. `--alt-shift` sets Windows'
language hot key to left Alt+Shift for one run, checks that Caps Lock changes
the input language, switches it back, and restores the hot key.

It needs an unlocked, interactive desktop and takes over the keyboard for about
15 seconds, so CI doesn't run it. Esc stops a run; Ctrl+C can't, because the
hook swallows it. Run it after any change to the engine, the hook, or key
injection.

#### Checking an elevated window

The live check can't reach an elevated window: Windows keeps its hooks and its
injected keys away from one. Check by hand after a change to the resync, the
hook's switch out of Elevated mode, or raw input. Run your own Rekey, and open
the On-Screen Keyboard (`osk.exe`) to show which keys Windows holds:

1. Open a terminal with **Run as administrator**, and Notepad as usual.
2. Hold Cmd in Notepad, click the terminal, release Cmd there, and click
   Notepad. Typing gives plain letters, and Cmd+C copies.
3. Hold Shift in the terminal, click Notepad, release Shift, and type. The
   letters are lowercase.
4. Hold Left Arrow in the terminal, click Notepad still holding it, and press
   Cmd. The cursor jumps to the line's start, and once you let go, no key shows
   held.
5. With a layout that has AltGr, hold right Alt in the terminal, click Notepad
   still holding it, and type. You get the AltGr characters, not Alt shortcuts.
6. Hold Caps Lock in Notepad, click the terminal, release and press it again
   there, click Notepad, and let go. Caps Lock doesn't show held.

## Tests

Engine and config changes need unit tests in `rekey-core`, which run on any
platform. The hook and key injection need a real desktop, so the live check
covers them.

## Commits

Use Conventional Commits with a scope: `type(scope): subject`, in lowercase
imperative, such as `fix(core): release Ctrl when Cmd comes up`. Types are
`feat`, `fix`, `perf`, `docs`, `test`, `refactor`, `ci`, and `chore`. Scopes are
`core`, `app`, `settings`, `e2e`, `site`, `release`, `docs`, and `deps`. Leave
the scope out only when a commit spans several areas. Keep the body to one or
two sentences on what changed and why.

release-please makes a release for `feat` and `fix` commits and lists them in
`CHANGELOG.md`. The bodies of their pull requests feed the
[release notes](releasing.md#release-notes), so say there what the change means
for someone at the keyboard.

No AI attribution. Commit messages, tags, release notes, and pull request bodies
carry no AI attribution, such as a `Co-Authored-By` trailer for an AI tool, and
no session links.

## Pull requests

Every change reaches `main` through a pull request, which squash-merges. The
title becomes the commit on `main`, so it follows the commit rules, and a check
fails a title that doesn't. A change to `.github/`, `AGENTS.md`, or `CLAUDE.md`
also needs the code owner's review.

1. Branch from `main`: `git switch -c fix/short-name`, or
   `git worktree add <folder> -b fix/short-name origin/main`.
2. Run the [checks](#checks), push, and open the pull request with
   `gh pr create --fill`.
3. Merge with `gh pr merge --squash` once the checks pass.

## Docs

Update a doc in the same change as the code it describes, and add a new doc to
the [docs index](README.md). `docs/design.md` describes how Rekey works today.

## Website

`site/` is the website, an Astro Starlight project. `site/src/pages.ts` lists
the repository files it publishes as pages, and the shortcuts page reads the
tables under `## Keys` in `docs/design.md`. Renaming one of those headings or
changing a table's columns fails the site build. It needs Node.js at the version
in `tools/.nvmrc`.

The guides exist only on the site. Each is a Markdown file in `site/src/guides`,
listed in `guidePages` in `site/src/pages.ts`, which also gives its address, its
description, and its translation. Files in `site/src/guides/ru` are in Russian.
The rest of the site is in English. The guides send readers to the home page to
download Rekey, so a new way to install it needs a change only there. When it
changes what they say about signing, the SmartScreen warning, or a limit, update
the guides too.

```powershell
npm ci --prefix site           # once, and after the lockfile changes
npm run dev --prefix site      # http://localhost:4321/rekey/, with hot reload
npm run check --prefix site    # type checks
npm run build --prefix site    # builds into site\dist
npm run preview --prefix site  # serves site\dist
```

Run the check and the build after changing `site/`, `docs/design.md`,
`docs/security.md`, or `docs/privacy.md`. The Pages workflow publishes the site
after each release and when its sources change on `main`.

`site/package.json` overrides `css-what` to 8.1.0, because `svgo` 4.1.0, which
Astro pulls in, still asks for css-what 7, which has three security advisories.
Version 8 changed only to ESM packaging. Drop the override once `svgo` and
`css-select` ask for css-what 8 or later: `npm view svgo dependencies` and
`npm view css-select dependencies` show what their newest versions ask for.

## Release signing

An installed Rekey runs an update only when the update key signed it. The
release workflow's "Sign updates" job signs the setup program and the MSI with
[minisign](https://jedisct1.github.io/minisign/), reading the private key from
the `REKEY_UPDATE_SIGNING_KEY` secret of the `release` environment
([Releasing](releasing.md#the-release-environment) sets it up). Add that secret
before the first release, or the job fails. From a Bash shell, such as Git Bash:

```sh
bash tools/release-setup.sh --key-file <path to rekey-update.key> REKEY_UPDATE_SIGNING_KEY
```

The script reads the key file you keep outside the repository, from the path
`--key-file` or `REKEY_UPDATE_KEY_FILE` gives, and asks for the path without
either. It checks that the key matches `crates/rekey-update/rekey-update.pub`
and has no password, and signs a test file with it when `minisign` is on the
`PATH`. It never prints the key.

The private key never goes in the repository. Create a key pair without a
password, since the job can't type one, in a folder outside the repository, with
the [minisign](https://github.com/jedisct1/minisign/releases) command-line tool.
`.gitignore` skips `*.key` files as a backstop. Rekey verifies only Ed25519
keys, and the release job's minisign 2.0.1 signs with the Ed25519 key it's
given. minisign 2.0 and later make an SLH-DSA key unless you add `-E`; 0.12 and
earlier make Ed25519 keys without it:

```powershell
minisign -G -E -W -p rekey-update.pub -s rekey-update.key  # minisign 2.0 or later
minisign -G -W -p rekey-update.pub -s rekey-update.key     # minisign 0.12 or earlier
```

A key from the Rust `minisign` crate or `rsign` names scrypt in its header even
without a password, and the job's minisign then asks for one. The script saves
such a key marked as having no password, so don't upload the file by hand with
`gh secret set`.

`RELEASE_KEYS` in `crates/rekey-update/src/verify.rs` lists the public keys
compiled into `rekey.exe`. Today it holds
`crates/rekey-update/rekey-update.pub`. An update passes when any listed key
signed it, and the job checks each signature against `rekey-update.pub`.

### Rotating the key

1. Make a new key pair and add its public key to `RELEASE_KEYS`, keeping the old
   one. Release that version, still signed with the old key.
2. Once most users run it, make the new key `rekey-update.pub`, put the new
   private key in the secret, and sign the next release with it. Remove every
   copy of the old private key as step 2 under
   [If the private key leaks](#if-the-private-key-leaks) describes.
3. A release after that drops the old key from `RELEASE_KEYS`.

Copies older than step 1 trust only the old key. Their users install by hand
once the old key stops signing.

### If the private key leaks

Anyone holding it can sign an update every installed copy accepts. Act at once:

1. Delete the secret and make a new key pair.
2. Delete every copy and backup of the leaked private key before you save the
   new one in its place, including cloud-sync version history and recycle bins.
   A synced folder keeps an overwritten file's old content in its version
   history, and a deleted file in its recycle bin.
3. Release a version whose `RELEASE_KEYS` holds only the new key, signed with
   the new key. Copies that trust only the leaked key refuse it, so tell users
   in the release notes and on the website to install it by hand from the
   release page.
4. Check every release since the leak against `checksums.txt` and the build
   logs, and pull any you didn't make.

## License

Rekey is under the [MIT license](../LICENSE). The release ZIP also ships
`WebView2Loader.dll` and [third-party-notices.md](third-party-notices.md), which
holds the DLL's BSD-3-Clause license and the license of every crate in
`rekey.exe`. When the ZIP gains another file from another project, add its
license to `tools/about/about.hbs`.

After a dependency change, regenerate the notices with
[cargo-about](https://github.com/EmbarkStudios/cargo-about) 0.9.3
(`cargo install --locked cargo-about@0.9.3`) and commit the result:

```powershell
cargo about generate --locked -c tools/about/about.toml -m crates/rekey/Cargo.toml -o docs/third-party-notices.md tools/about/about.hbs
```

Dependabot can't run cargo-about, so its Cargo pull requests fail CI's
Third-party notices check at first. That job then uploads the file it generated,
and the Dependabot notices workflow, `.github/workflows/notices.yml`, commits it
to the pull request, which runs CI again. Dependabot stops rebasing a pull
request once it holds another author's commit, so comment `@dependabot recreate`
when it needs one, and the workflow commits the notices again.
