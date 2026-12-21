# Security

## Supported versions

Only the latest release gets fixes.

## Reporting a problem

Report it privately through GitHub's [private vulnerability reporting][report],
not in a public issue.

[report]: https://github.com/uvw/rekey/security/advisories/new

Include the Rekey version, your Windows version, what an attacker could do, and
the steps to show it.

These count as vulnerabilities:

1. **Key logging.** Rekey sees every key pressed. Any path that writes a key to
   disk or sends it anywhere without `REKEY_TRACE=1` is a bug.
2. **The settings window.** The page loads only from Rekey's own
   `https://rekey.invalid/` origin and makes no network requests. Content from
   elsewhere reaching the page, or the page reaching the network, is a bug.
3. **The config file.** A crafted `config.toml` that makes Rekey do more than
   refuse it.
4. **Other programs.** Another program making Rekey send keys or run commands it
   chose, such as through the request a second `rekey.exe` sends to open
   settings.
5. **Updates.** Rekey runs a downloaded installer only when its SHA-256 matches
   the release's `checksums.txt` and its minisign signature matches the update
   key compiled into `rekey.exe`, for that file's name. A path that runs a file
   without both checks, or lets another program choose what Rekey downloads or
   opens, is a bug.

## Network

Rekey makes network requests only to check for and download updates, and only
from the `rekey.exe update` helper process. It asks `api.github.com` for the
latest release and downloads from `github.com`'s release downloads, which
redirect to GitHub's release asset host. A copy that Chocolatey or Scoop
installed also asks `community.chocolatey.org` or `raw.githubusercontent.com`
which version its package manager has, once GitHub has a newer one. Each request
carries Rekey's version in the User-Agent and nothing else about you: no keys,
settings, or identifiers.

The settings page never reaches the network; its "Check for updates" button asks
the helper. Switching off Updates in settings stops the daily check. HTTPS goes
through Windows' own TLS and certificate store, and plain HTTP is refused,
redirects included. Requests go through the proxy that the `ALL_PROXY`,
`HTTPS_PROXY`, or `HTTP_PROXY` environment variable or Windows' proxy setting
names.

## Checking a download

Each release lists every file's SHA-256 in `checksums.txt`. Compare it with
`Get-FileHash <file>` before you run the download.

The setup program and the MSI also carry a `.minisig` signature from the update
key. Check one with [minisign](https://jedisct1.github.io/minisign/):

```powershell
minisign -Vm <file> -P RWTMzOUAtBFvIr4eX65hD3Jt6UsM02RtrQrjZa6YUXhkuE4VVI/gD5Di
```

The same public key is in `crates/rekey-update/rekey-update.pub`.

Each release file also has a build provenance attestation, which shows that
Rekey's release workflow built it from the tagged commit in this repository.
Check one with the [GitHub CLI](https://cli.github.com):

```powershell
gh attestation verify <file> --repo uvw/rekey
```

Each release also has an SBOM, `Rekey_<version>_x64.spdx.json`: SPDX 2.3 JSON
that lists `rekey.exe`, the crates and the Rust standard library linked into it,
and `WebView2Loader.dll`. It names both files by SHA-256.
