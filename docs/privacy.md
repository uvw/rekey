# Privacy

## Summary

Rekey sees every key you press and keeps none of them. It collects no telemetry,
sends nothing about you anywhere, and uses the network only to check for a new
version. Everything it stores stays on your PC.

This policy covers Rekey, also listed in the Microsoft Store as Rekey for Mac
Keyboards, and its website.

## Keys you press

Rekey reads each key to decide what to send instead, then forgets it. It never
writes a key to disk or sends one anywhere.

Key tracing is the exception: a debugging mode you turn on yourself by starting
Rekey with the environment variable `REKEY_TRACE=1`. While it's on, Rekey writes
every key to its log on your PC, and its tray tooltip says "key tracing on".
[Troubleshooting](troubleshooting.md#logging-key-events) explains it.

## What Rekey stores on your PC

| What                           | Where                           | Holds                                                                                                           |
| ------------------------------ | ------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| `config.toml`                  | `%APPDATA%\rekey`               | Your settings, including the apps you exclude                                                                   |
| `rekey.log` and the other logs | `%LOCALAPPDATA%\rekey`          | Starts, stops, errors, and update checks. With Diagnostic logging on, also the file names of programs in focus. |
| `update.json`                  | `%LOCALAPPDATA%\rekey`          | When Rekey last checked for updates, and the newest version it found                                            |
| The settings window's profile  | `%LOCALAPPDATA%\rekey\WebView2` | WebView2's own files for the settings window                                                                    |
| Start with Windows             | The registry, under `HKCU`      | The path of `rekey.exe`, while the switch is on                                                                 |
| How Rekey was installed        | `HKCU\Software\Rekey`           | Whether the setup program or the MSI installed it, and where                                                    |

The Microsoft Store edition uses the same folders if a GitHub copy left them.
Otherwise it keeps the same files under
`%LOCALAPPDATA%\Packages\MaxKostovetski.RekeyforMacKeyboards_ze7n70vv5w8nm\LocalCache`,
which Windows deletes when you uninstall it. It uses its package's startup task
for Start with Windows.

Diagnostic logging is off unless you turn it on in settings. Its lines name
programs and say what Rekey decided, never which keys you pressed. They record
every command Rekey runs except the language switch. Caps Lock fires one on
every tap, so their times would show when you typed in which language. Once a
minute, a line gives the hook's event count and slowest callback. Nothing leaves
your PC unless you copy it into a bug report yourself.

[Uninstall](install.md#uninstall) explains how to delete these files.

## PowerToys settings

To send Cmd+Space to the launcher you use, Rekey reads three PowerToys settings
files under `%LOCALAPPDATA%`, when they exist:
`Microsoft\PowerToys\settings.json`,
`Microsoft\PowerToys\PowerToys Run\settings.json`, and Command Palette's
`Packages\Microsoft.CommandPalette_8wekyb3d8bbwe\LocalState\settings.json`. It
takes only whether each launcher is on and its shortcut, and checks whether
PowerToys or Command Palette is running. It stores and sends nothing from them.

## Network

Rekey makes no network requests except to check for and download updates:

1. Once a day while **Updates** is on in settings, Rekey asks `api.github.com`
   for its latest release.
2. When you select **Check for updates** or **Install**, it does the same, and
   an install downloads the new version from `github.com`.
3. A copy that Chocolatey or Scoop installed, once either check finds a new
   version, asks its package manager whether it has that version yet.
   Chocolatey's copies ask `community.chocolatey.org`, and Scoop's read Scoop's
   Extras bucket from `raw.githubusercontent.com`. No other copy contacts
   either.

Each request carries Rekey's version and nothing else about you: no keys,
settings, or identifiers. GitHub sees your IP address, as with any visit, under
the [GitHub privacy statement][github-privacy], and Chocolatey sees it under the
[Chocolatey privacy policy][chocolatey-privacy].

The Microsoft Store edition makes no requests of its own, because the Store
updates it. The Store's own data handling falls under the [Microsoft privacy
statement][microsoft-privacy].

The settings window shows a page built into `rekey.exe` and loads nothing from
the internet. Its links, such as **Suggest a correction**, open in your browser.

## What Rekey doesn't do

1. No telemetry, analytics, or usage statistics.
2. No crash reports sent anywhere. A crash writes its reason to the log on your
   PC.
3. No accounts, advertising, or tracking identifiers.
4. No sharing or selling of data, since Rekey collects none.

## Website

The website, <https://uvw.github.io/rekey/>, uses no cookies, analytics, or
trackers. GitHub Pages hosts it and may log visitors' IP addresses under the
GitHub privacy statement.

## Changes and contact

Changes to this policy go into this file, and its history is on GitHub. Ask a
question in [Discussions](https://github.com/uvw/rekey/discussions), or report a
problem in an [issue](https://github.com/uvw/rekey/issues). Report a security
problem privately, as [the security policy](security.md) describes.

[github-privacy]:
  https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement
[microsoft-privacy]: https://privacy.microsoft.com/privacystatement
[chocolatey-privacy]: https://chocolatey.org/privacy
