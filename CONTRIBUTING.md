# Contributing to Rekey

How to build Rekey, and the rules for changing it. The
[docs index](docs/README.md) lists every document. Coding agents also read
[AGENTS.md](AGENTS.md).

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

## Project layout

| Path                    | Contents                                                                               |
| ----------------------- | -------------------------------------------------------------------------------------- |
| `crates/rekey-core`     | The key engine and the config. Pure Rust, no Windows calls, no `unsafe`.               |
| `crates/rekey`          | `rekey.exe`: the hook, key injection, tray, and startup                                |
| `crates/rekey-settings` | The settings window, one HTML page shown in WebView2                                   |
| `crates/rekey-e2e`      | A dev-only program that checks a running Rekey end to end                              |
| `docs`                  | The documents the [docs index](docs/README.md) lists                                   |
| `tools`                 | The pinned Prettier and markdownlint-cli2 the checks run                               |
| `.github`               | Templates and CODEOWNERS. CI, release, and Dependabot are drafted in `.github/drafts`. |

The settings page is plain HTML, CSS, and JavaScript compiled into `rekey.exe`,
with no build step.

## Checks

Run these before you commit. Keep them clean, with zero warnings:

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
npx --prefix tools prettier --check .
npx --prefix tools markdownlint-cli2
```

CI is drafted in `.github/drafts` and stays off until the repository is public,
so these checks run only locally for now.

`npx --prefix tools prettier --write .` fixes what the Prettier check finds. It
wraps Markdown at 80 columns, so don't wrap by hand.

### The live check

`cargo run -p rekey-e2e` checks Rekey end to end. It builds `rekey.exe`, starts
its own instance named `e2e` with a scratch data folder, presses each case's
keys through it, and compares what comes out with the design. Its own keyboard
hook swallows everything, so apps don't receive the keys, though programs that
read raw input, such as the Xbox Game Bar, still see them. `--list` shows the
cases, `--case <name>` runs one, and `--trace` prints every event the hooks saw.

Before it starts, it replays each case through the engine and refuses any that
could press Win+F11 or Win+G, which open the Xbox full screen experience and
Game Bar. A step fails when its events take over 50 ms to come out of Rekey.

A full run ends by opening the settings window as the same instance and saving a
screenshot of it (`--shot <file>` picks where). `--alt-shift` sets Windows'
language hot key to left Alt+Shift for one run, checks that CapsLock really
changes the input language, switches it back, and restores the hot key.

It needs an unlocked, interactive desktop and takes over the keyboard for about
15 seconds, so CI doesn't run it. Esc stops a run; Ctrl+C can't, because the
hook swallows it. Run it after any change to the engine, the hook, or key
injection.

## Tests

Engine and config changes need unit tests in `rekey-core`, which run on any
platform. The hook and key injection need a real desktop, so the live check
covers them.

## Commits

Use Conventional Commits with a scope: `type(scope): subject`, in lowercase
imperative, such as `fix(core): release Ctrl when Cmd comes up`. Types are
`feat`, `fix`, `docs`, `test`, `refactor`, `ci`, and `chore`. Scopes are `core`,
`app`, `settings`, `e2e`, `site`, `release`, `docs`, and `deps`. Leave the scope
out only when a commit spans several areas. Keep the body to one or two
sentences on what changed and why.

Once release automation is on, release-please makes a release for `feat` and
`fix` commits and lists them in `CHANGELOG.md`.

No AI attribution. Commit messages, tags, release notes, and pull request bodies
carry no AI attribution, such as a `Co-Authored-By` trailer for an AI tool, and
no session links.

## Pull requests

Every change reaches `main` through a pull request, which squash-merges. The
title becomes the commit on `main`, so it follows the commit rules.

1. Branch from `main`: `git switch -c fix/short-name`, or
   `git worktree add <folder> -b fix/short-name origin/main`.
2. Run the [checks](#checks), push, and open the pull request with
   `gh pr create --fill`.
3. Merge with `gh pr merge --squash` once the checks pass.

## Docs

Update a doc in the same change as the code it describes, and add a new doc to
the [docs index](docs/README.md). `docs/design.md` describes how Rekey works
today.

## Website

`site/` is the website, an Astro Starlight project. `site/src/pages.ts` lists
the repository files it publishes as pages, and the shortcuts page reads the
tables under `## Keys` in `docs/design.md`. Renaming one of those headings or
changing a table's columns fails the site build. It needs Node.js at the version
in `tools/.nvmrc`.

```powershell
npm ci --prefix site           # once, and after the lockfile changes
npm run dev --prefix site      # http://localhost:4321/rekey/, with hot reload
npm run check --prefix site    # type checks
npm run build --prefix site    # builds into site\dist
npm run preview --prefix site  # serves site\dist
```

Run the check and the build after changing `site/`, `docs/design.md`, or
`SECURITY.md`. The Pages workflow is drafted in `.github/drafts` and stays off
until the repository is public.

## License

Rekey is under the [MIT license](LICENSE). The release ZIP also ships
`WebView2Loader.dll` and [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md), which
holds the DLL's BSD-3-Clause license and the license of every crate in
`rekey.exe`. When the ZIP gains another file from another project, add its
license to `about.hbs`.

After a dependency change, regenerate the notices with
[cargo-about](https://github.com/EmbarkStudios/cargo-about) 0.8.4
(`cargo install --locked cargo-about@0.8.4`) and commit the result:

```powershell
cargo about generate --locked -m crates/rekey/Cargo.toml -o THIRD-PARTY-NOTICES.md about.hbs
```
