# Rekey

An opinionated keyboard remapper that makes Windows behave like macOS.

Rekey makes a Mac keyboard on Windows work the way it does on a Mac: Cmd+C
copies, Cmd+Q quits, and CapsLock switches the input language. It's one small
program with a tray icon, built for a Mac keyboard on a KVM switch shared
between a MacBook and a Windows PC.

![Rekey's settings window in dark mode][screenshot]

## Download

Rekey runs on 64-bit Windows 11. Get the latest version from the
[releases page](https://github.com/uvw/rekey/releases/latest):

1. Download `rekey_<version>_x64_portable.zip`.
2. Unzip it anywhere, such as `%LOCALAPPDATA%\Programs\rekey`.
3. Run `rekey.exe`. Its icon appears in the tray, and clicking it opens
   settings.

The builds aren't signed yet, so Windows SmartScreen warns on first launch.
Select **More info**, then **Run anyway**.

Turn off PowerToys Keyboard Manager or any AutoHotkey remapping script first, or
two remappers fight over the same keys. [Installing Rekey][install] covers
switching over, starting with Windows, updating, and uninstalling.

## Keys

"Cmd" is either Windows key and "Option" is left Alt, where a Mac keyboard puts
them. Right Alt stays AltGr.

| Mac shortcut                    | What Rekey does                                       |
| ------------------------------- | ----------------------------------------------------- |
| Cmd + any key                   | Ctrl + that key: Cmd+C copies, Cmd+S saves            |
| Cmd+Q, Cmd+Tab, Cmd+Space       | Quit the app, switch apps, open search                |
| Cmd+arrows, Option+arrows       | Line and document ends, and word by word, as on a Mac |
| Cmd+Backspace, Option+Backspace | Delete to line start, delete a word                   |
| Cmd+Shift+3, Cmd+Shift+4        | Screenshot of the screen, of an area                  |
| Ctrl+Cmd + key                  | Windows key + that key: Ctrl+Cmd+R opens Run          |
| Ctrl+Cmd+Q                      | Lock the PC                                           |
| CapsLock                        | Switch the input language                             |
| Ctrl+CapsLock                   | Turn CapsLock on or off                               |
| Left Option + a character key   | Right Alt + that key, for the typography layer        |
| Cmd alone                       | Nothing, so the Start menu never opens by accident    |

[Keys][keys] in the design lists every shortcut, the per-app ones for File
Explorer and Windows Terminal, and the groups you can switch off in settings.

While a game is in focus, Rekey pauses its shortcuts and only CapsLock keeps
switching the language. It recognizes full-screen games from Steam, Epic, GOG,
and Xbox, and any app you add to the list in settings.

## Docs

1. [Installing Rekey][install]: switching over from PowerToys and AutoHotkey,
   starting with Windows, updating, and uninstalling.
2. [Troubleshooting][troubleshooting]: stuck keys, games, admin windows, the
   log, and other keyboards.
3. [Design][design]: every shortcut, how Rekey works, and its limits.

## Contributing

Bug reports and pull requests are welcome. [CONTRIBUTING.md][contributing]
covers building from source, the checks, and the rules for changes, and the
[docs index][docs] lists every document. Report a security problem privately, as
[SECURITY.md][security] describes.

## License

Rekey is under the [MIT license](LICENSE).
[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) holds the licenses of the code
from other projects that ships with it.

[install]: https://github.com/uvw/rekey/blob/main/docs/install.md
[troubleshooting]:
  https://github.com/uvw/rekey/blob/main/docs/troubleshooting.md
[design]: https://github.com/uvw/rekey/blob/main/docs/design.md
[keys]: https://github.com/uvw/rekey/blob/main/docs/design.md#keys
[contributing]: https://github.com/uvw/rekey/blob/main/CONTRIBUTING.md
[docs]: https://github.com/uvw/rekey/blob/main/docs/README.md
[security]: https://github.com/uvw/rekey/blob/main/SECURITY.md
[screenshot]:
  https://raw.githubusercontent.com/uvw/rekey/main/docs/media/settings.png
