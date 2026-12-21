# Releasing Rekey

## Summary

The drafted release workflow, `.github/drafts/workflows/release.yml`, builds
every release file, publishes the GitHub release, and hands the new version to
the website, the Microsoft Store, winget, and Chocolatey. Each route needs a
one-time setup first, listed below. A route that isn't set up yet skips itself,
so a release still goes out with what is.

The order chosen in
[Signing and antivirus](research/signing-and-antivirus.md#decision): the
Microsoft Store edition first, with the GitHub downloads labeled beta. SignPath
signing and winget come once Rekey has users, and Chocolatey and Scoop once
SignPath signs the releases.

## Release files

| File                               | What it is                                                                   |
| ---------------------------------- | ---------------------------------------------------------------------------- |
| `Rekey_<version>_x64-setup.exe`    | The setup program, NSIS. Per user, no admin prompt.                          |
| `Rekey_<version>_x64.msi`          | The same install as an MSI, for tools that deploy MSIs                       |
| `Rekey_<version>_x64_portable.zip` | `rekey.exe`, `WebView2Loader.dll`, and the license files                     |
| `*.minisig`                        | The update key's signature on the setup program and the MSI, for the updater |
| `checksums.txt`                    | Every file's SHA-256                                                         |

The Store package, `Rekey_<version>_x64.msix`, goes only to the Store. The Store
signs it, and Windows won't install an unsigned MSIX.

`installer/build.ps1` builds the setup program and the MSI on any Windows PC;
[Building the installers](contributing.md#building-the-installers) covers it.
`-Msix` adds the Store package and needs `makeappx.exe` from the Windows SDK.

## How a release runs

1. release-please opens a release pull request. Merging it tags the version and
   makes a draft release, and then release-please calls the release workflow.
2. **Build** compiles `rekey.exe`. Beside it, **Approve** asks for your
   approval, the only one the release needs. Every job that reads a secret waits
   for it.
3. **Sign the exe** sends `rekey.exe` to SignPath, so the copy inside every
   package is signed. It skips until SignPath is set up.
4. **Package** makes the ZIP, the setup program, the MSI, and the MSIX.
5. **Sign the installers** sends the setup program and the MSI to SignPath. It
   skips until SignPath is set up.
6. **Sign updates** signs the setup program and the MSI with the update key.
7. **Publish** writes `checksums.txt`, uploads the files to the draft, and only
   then publishes the release as the latest. It refuses to touch a release
   that's already published. Without SignPath, its title ends in "beta" and its
   notes open with a line saying the downloads aren't code-signed yet.
8. **Website**, **Microsoft Store**, **winget**, and **Chocolatey** then run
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

To release an existing tag by hand, run the workflow from the Actions tab with
the tag as its input. It makes the draft release if there isn't one.

To try the build and the installers without releasing, run it with **dry-run**
checked. It runs only Build and Package, so nothing is signed or published, and
the run keeps the ZIP, the installers, and the MSIX as artifacts. A dry run can
leave the tag empty to package the branch you run it on. Check **test-signing**
as well to also run Approve and Sign updates with the real update key, which
keeps the signatures as an artifact too. Publish and everything after it still
skip. Run it from `main`, since the environments take no other branch. A dry run
never runs the SignPath jobs, with or without **test-signing**: their policy is
for releases, and each request uses up an approval. The first release tests
them.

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
Once SignPath signs the releases, their publisher reputation carries over, so
flags should become rare.

## One-time setup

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
   and add the branch `main` and the tag pattern `v*`. release-please calls the
   release workflow from `main`.
3. Add every secret below to this environment, not to the repository:
   `gh secret set <name> --env release`. Leave it without reviewers, or each job
   that reads a secret asks for its own approval.
4. Add an environment named `release-approval` with the same deployment branches
   and tags. Under **Required reviewers**, add yourself and leave self-review
   allowed. It holds no secrets.
5. Add a third environment, `release-please`, with no reviewers and the branch
   `main` only, for the `RELEASE_PLEASE_TOKEN` secret, so the job that runs on
   every push to `main` stays apart from the signing secrets.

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
   the unsigned `.msix` in Partner Center. The listing text, the age rating
   answers, and the notes to the tester are in
   [Microsoft Store listing](store-listing.md).

   ```powershell
   pwsh installer/build.ps1 -Msix
   ```

   The `runFullTrust` capability needs a justification, such as: "Rekey is a
   keyboard remapper. It installs a low-level keyboard hook and sends keys with
   SendInput, which a sandboxed app can't do."

5. For the workflow, add a Microsoft Entra application with the Manager role,
   under `Account settings, User management, Microsoft Entra applications`. Add
   its values as the `release` environment's secrets `PARTNER_CENTER_TENANT_ID`,
   `PARTNER_CENTER_SELLER_ID`, `PARTNER_CENTER_CLIENT_ID`, and
   `PARTNER_CENTER_CLIENT_SECRET`, then turn the Store job on:

   ```sh
   bash tools/release-setup.sh PARTNER_CENTER_TENANT_ID PARTNER_CENTER_SELLER_ID \
     PARTNER_CENTER_CLIENT_ID PARTNER_CENTER_CLIENT_SECRET STORE_PRODUCT_ID=9P8N5HWP4BBX
   ```

### Testing the Store package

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
      and an edit there applies within 2 seconds.
   6. The logs appear under `...\LocalCache\Local\rekey`.
4. Run the Windows App Certification Kit, which comes with the Windows SDK, on
   the package. Store certification runs similar tests.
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

The updater only installs files signed with the update key. Add the
`REKEY_UPDATE_SIGNING_KEY` secret to the `release` environment with
`bash tools/release-setup.sh REKEY_UPDATE_SIGNING_KEY`, as
[Contributing](contributing.md#release-signing) describes.

### SignPath

SignPath Foundation signs open-source projects for free, but only public ones
that are already released and have users. Until it's set up, both signing jobs
skip, and each GitHub release says "beta" in its title and notes. It stays a
normal release, not a pre-release, because the updater reads only GitHub's
latest release.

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

1. After a release, copy the two `InstallerSha256` values in
   `installer/winget/uvw.Rekey.installer.yaml` from its `checksums.txt`, and
   check the version and URLs.
2. Run `winget validate --manifest installer/winget`.
3. Fork [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs), add
   the three files under `manifests/u/uvw/Rekey/<version>/`, and open a pull
   request. Its checks scan the installers with several antivirus engines.
4. Add the `release` environment's secret `WINGET_TOKEN`: a classic token with
   the `public_repo` scope. A fine-grained token can't open pull requests on
   another owner's repository. The workflow opens each later version's pull
   request from your fork.
5. Set the repository variable `WINGET_ENABLED` to `true`. One command does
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
when it was running. Uninstalling removes the shortcut, and the Start with
Windows value only when the account that uninstalls is the one signed in at the
desktop.

Chocolatey runs elevated and Rekey doesn't, so the script starts `rekey.exe`
elevated and Rekey starts itself again through Explorer as the signed-in user,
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
`rekey.managed` before installing, adds a Start menu shortcut, has no `bin`,
since Rekey is a tray app, and persists nothing, since the config lives in
`%APPDATA%`. Before an uninstall it quits Rekey. Scoop won't update an app
that's running, so Rekey's Updates card asks Scoop users to quit it first.

It needs no workflow job. Extras takes a new manifest only through a pull
request that follows an approved package request, and its Excavator bot runs
`checkver` and `autoupdate` every few hours, reading `checksums.txt` for the
hash. After one pull request by hand, each release reaches Scoop on its own, and
Extras turns down pull requests that only bump the version. To submit it:

1. Open a "Package Request" issue on ScoopInstaller/Extras and wait for a
   maintainer to accept it.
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
