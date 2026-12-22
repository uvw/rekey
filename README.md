# Rekey

An opinionated keyboard remapper that makes Windows behave like macOS.

Rekey makes a Mac keyboard on Windows work the way it does on a Mac: Cmd+C
copies, Cmd+Q quits, and Caps Lock switches the input language. On a PC
keyboard, Cmd is the Windows key and Option is left Alt, so Win+C copies and
Alt+Left moves back a word. It's one small program with a tray icon, built for a
Mac keyboard on a KVM switch shared between a MacBook and a Windows PC.

![Rekey's settings window in dark mode][screenshot]

## Download

Rekey runs on 64-bit Windows 11. Get the latest version from the
[releases page](https://github.com/uvw/rekey/releases/latest):

1. Download `Rekey_<version>_x64-setup.exe`.
2. Run it. It installs Rekey for your account only, with no admin rights, and
   adds it to the Start menu.
3. Rekey starts and opens its settings with a welcome note. Its icon stays in
   the notification area; select it to open settings again.

The GitHub downloads aren't code-signed yet, so Windows SmartScreen warns on
first launch. Select **More info**, then **Run anyway**.

Rekey is also in the [Microsoft Store][store], as Rekey for Mac Keyboards.
Microsoft signs that edition, so it installs without the warning, and the Store
keeps it up to date. Run one copy only: uninstall a GitHub copy before you
install that one.

The release also has an MSI package, `Rekey_<version>_x64.msi`, and a portable
ZIP, `Rekey_<version>_x64_portable.zip`, that runs from any folder.

Turn off PowerToys Keyboard Manager or any AutoHotkey remapping script first, or
two remappers fight over the same keys. [Installing Rekey][install] covers
switching over, starting with Windows, updating, and uninstalling.

## Keys

"Cmd" is either Windows key and "Option" is left Alt. On a Mac keyboard those
are the keys labeled Cmd and Option. On a PC keyboard, use the Windows key for
Cmd and left Alt for Option. Right Alt stays AltGr.

| Mac shortcut                    | What Rekey does                                       |
| ------------------------------- | ----------------------------------------------------- |
| Cmd + any key                   | Ctrl + that key: Cmd+C copies, Cmd+S saves            |
| Cmd+Q, Cmd+Tab, Cmd+Space       | Quit the app, switch apps, open search                |
| Cmd+arrows, Option+arrows       | Line and document ends, and word by word, as on a Mac |
| Cmd+Backspace, Option+Backspace | Delete to line start, delete a word                   |
| Cmd+Shift+3, Cmd+Shift+4        | Screenshot of the screen, of an area                  |
| Ctrl+Cmd + key                  | Windows key + that key: Ctrl+Cmd+R opens Run          |
| Ctrl+Cmd+Q                      | Lock the PC                                           |
| Caps Lock                       | Switch the input language                             |
| Ctrl+Caps Lock                  | Turn Caps Lock on or off                              |
| Left Option + a character key   | Right Alt + that key, for the typography layer        |
| Cmd alone                       | Nothing, so the Start menu never opens by accident    |

[Keys][keys] in the design lists every shortcut, the per-app ones for File
Explorer and Windows Terminal, and the groups you can switch off in settings.

While a game is in focus, Rekey pauses its shortcuts and only Caps Lock keeps
switching the language. It recognizes full-screen games by their Steam, Epic,
GOG, and Xbox folders. Add any other game to Excluded apps in settings. Rekey is
designed with online games in mind, with no kernel driver, virtual input device,
or macros, though each game sets its own rules.

## Docs

1. [Installing Rekey][install]: switching over from PowerToys and AutoHotkey,
   starting with Windows, updating, and uninstalling.
2. [Troubleshooting][troubleshooting]: stuck keys, games, admin windows, the
   log, and other keyboards.
3. [Design][design]: every shortcut, how Rekey works, and its limits.

## Contributing

Ask questions and share ideas in [Discussions][discussions], and report bugs in
[Issues][issues]. Pull requests are welcome too. [Contributing][contributing]
covers building from source, the checks, and the rules for changes, and the
[docs index][docs] lists every document. Report a security problem privately, as
[the security policy][security] describes.

## License

Rekey is under the [MIT license](LICENSE). [Third-party notices][notices] holds
the licenses of the code from other projects that ships with it. The [privacy
policy][privacy] says what Rekey stores and sends: no keys, and nothing about
you.

[store]: https://apps.microsoft.com/detail/9P8N5HWP4BBX
[install]: https://github.com/uvw/rekey/blob/main/docs/install.md
[troubleshooting]:
  https://github.com/uvw/rekey/blob/main/docs/troubleshooting.md
[design]: https://github.com/uvw/rekey/blob/main/docs/design.md
[keys]: https://github.com/uvw/rekey/blob/main/docs/design.md#keys
[contributing]: https://github.com/uvw/rekey/blob/main/docs/contributing.md
[docs]: https://github.com/uvw/rekey/blob/main/docs/README.md
[discussions]: https://github.com/uvw/rekey/discussions
[issues]: https://github.com/uvw/rekey/issues
[security]: https://github.com/uvw/rekey/blob/main/docs/security.md
[notices]: https://github.com/uvw/rekey/blob/main/docs/third-party-notices.md
[privacy]: https://github.com/uvw/rekey/blob/main/docs/privacy.md
[screenshot]: docs/media/settings.png
