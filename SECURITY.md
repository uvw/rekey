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

## Checking a download

Each release lists every file's SHA-256 in `checksums.txt`. Compare it with
`Get-FileHash <file>` before you run the download.
