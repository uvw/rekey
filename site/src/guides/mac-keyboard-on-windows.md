# Use a Mac keyboard on Windows 11

A Mac keyboard types on Windows 11 without extra software, but its shortcuts
don't work. Cmd arrives as the Windows key, so Cmd+C opens Copilot or search
instead of copying. Windows has no setting that turns Cmd into Ctrl. You need a
remapping tool: PowerToys or SharpKeys for a key or two, or Rekey for the whole
set of Mac shortcuts.

This guide is also [in Russian](ru/mac-keyboard-on-windows.md).

## What the Mac keys do on Windows

Windows reads [Cmd as the Windows key and Option as Alt][apple-keys]. Your Cmd
shortcuts then run whatever Windows assigns to [the Windows
key][windows-shortcuts]:

| You press | On a Mac                | On Windows                                              |
| --------- | ----------------------- | ------------------------------------------------------- |
| Cmd+C     | Copy                    | Opens Copilot, or search when Copilot is off            |
| Cmd+V     | Paste                   | Opens clipboard history                                 |
| Cmd+X     | Cut                     | Opens the Quick Link menu, as right-clicking Start does |
| Cmd+Z     | Undo                    | Opens snap layouts                                      |
| Cmd+W     | Close the window or tab | Opens Widgets                                           |
| Cmd+Q     | Quit the app            | Opens search                                            |
| Cmd+L     | Browser address bar     | Locks the PC                                            |
| Cmd+Tab   | Switch apps             | Opens Task View                                         |
| Cmd+Space | Spotlight               | Switches the input language                             |

The keys also sit in a different order. A Mac keyboard has Cmd next to the
Spacebar, where a PC keyboard has Alt. Pressing Ctrl+C instead of Cmd+C works,
but Ctrl is in the corner, and your hands need both habits if you use both
systems.

Caps Lock changes too. On a Mac it can [switch the input language][mac-caps]. On
Windows it only turns capitals on and off.

## What Windows can do by itself

1. **Switch the input language.** Win+Space, which is Cmd+Space on a Mac
   keyboard, moves to the next language. To use Left Alt+Shift or Ctrl+Shift, go
   to **Settings** > **Time & language** > **Typing** > **Advanced keyboard
   settings** > **Input language hot keys**. Caps Lock isn't among the choices.
2. **Reverse the scrolling.** Go to **Settings** > **Bluetooth & devices** >
   **Mouse** and change **Scrolling direction**.
3. **Swap whole keys through the registry.** Windows reads a
   [`Scancode Map`][scancode-map] value at startup that turns one key into
   another. SharpKeys, below, edits it for you.

## Ways to get Mac shortcuts

### A few shortcuts with PowerToys

If you miss only copy, paste, cut, and undo, [PowerToys Keyboard
Manager][powertoys] is enough:

1. Open PowerToys Settings, select **Keyboard Manager**, turn it on, and select
   **Open editor**.
2. Select **Add new remapping**. Record Win+C under **Trigger**.
3. Under **Action**, select **Remap to key or shortcut** and record Ctrl+C.
   Select **Save**.
4. Do the same for V, X, Z, and any other letter you use.

PowerToys can't remap Win+L, because [Windows reserves it][powertoys-reserved].
Cmd+L still locks the PC.

### Cmd as Ctrl with SharpKeys

[SharpKeys][sharpkeys] can swap the left Windows key and left Ctrl. Sign out or
restart, and Cmd is Ctrl everywhere. Nothing keeps running.

The swap covers whole keys only, so shortcuts that aren't Ctrl shortcuts on
Windows still differ. Cmd+Tab sends Ctrl+Tab, which switches browser tabs
instead of apps. Cmd+Left sends Ctrl+Left, which moves one word instead of to
the start of the line.

### Caps Lock as the language switch

In the PowerToys editor, remap Caps Lock to Win+Space. With [AutoHotkey 2][ahk],
save these lines as `caps.ahk` and open the file. The second line keeps
Ctrl+Caps Lock for capitals:

```text
CapsLock::Send "#{Space}"
^CapsLock::SetCapsLockState !GetKeyState("CapsLock", "T")
```

### The whole set with Rekey

Rekey is a free, open source app with one fixed set of Mac shortcuts. It handles
the exceptions as well as Cmd as Ctrl: Cmd+Tab, Cmd+Q, text navigation,
screenshots, and Caps Lock. You can switch groups of shortcuts off, but you
can't add your own.

[Rekey vs PowerToys, SharpKeys, and AutoHotkey](compare.md) says when another
tool fits better.

## Set up Rekey

You need Windows 11 on an x64 PC. Rekey installs for your account only and needs
no admin rights.

1. If you remap keys with PowerToys Keyboard Manager, SharpKeys, or an
   AutoHotkey script, turn those remaps off. Two remappers fight over the same
   keys.
   [Installing Rekey](../../../docs/install.md#switching-over-from-powertoys-keyboard-manager)
   shows how for PowerToys and AutoHotkey.
2. If your keyboard has a Mac/Windows switch, set it to Mac. On Keychron
   keyboards, for example, [the Windows position][keychron-keymap] puts Alt next
   to the Spacebar instead of Cmd.
3. [Download the installer](/rekey/#download) and run it. The downloads aren't
   code-signed yet, so Windows may show "Windows protected your PC". Select
   **More info**, then **Run anyway**. You can
   [check the download](../../../docs/security.md#checking-a-download) first.
4. Choose whether Rekey starts with Windows. It then starts and opens its
   settings.
5. Press Cmd+C and Cmd+V in any app to check that they copy and paste.
6. Under **Shortcuts** in settings, switch off any group you don't want.

To pause Rekey or quit it, right-click its icon in the notification area.

## Shortcuts to try first

Cmd plus a key sends Ctrl plus that key, unless the Mac shortcut means something
else. "Delete" on a Mac keyboard is Backspace on Windows.

| Mac shortcut              | What it does with Rekey         |
| ------------------------- | ------------------------------- |
| Cmd+C, Cmd+V, Cmd+Z       | Copy, paste, undo               |
| Cmd+Tab                   | Switch apps                     |
| Cmd+\`                    | Next window of the same app     |
| Cmd+Q                     | Quit the app                    |
| Cmd+Space                 | Open search                     |
| Cmd+Left, Cmd+Right       | Start and end of the line       |
| Option+Left, Option+Right | One word left or right          |
| Cmd+Backspace             | Delete to the start of the line |
| Cmd+Shift+4               | Screenshot of an area           |
| Caps Lock                 | Next input language             |
| Ctrl+Caps Lock            | Turn Caps Lock on or off        |

Windows' own shortcuts move to Ctrl+Cmd: Ctrl+Cmd+R opens Run, and Ctrl+Cmd+V
opens clipboard history. Tapping Ctrl+Cmd opens Start.
[Shortcuts](/rekey/shortcuts/) lists every one.

## Limits to know about

1. **Windows 11 on x64 only.** For Windows 10, use one of the other tools.
2. **Administrator windows.** Windows hides keys typed there from Rekey, so the
   Mac shortcuts pause. Cmd is the Windows key again, and Cmd+L locks the PC.
   Use Ctrl shortcuts there.
3. **The sign-in screen and UAC prompts.** Rekey doesn't work there either.
4. **Every keyboard changes.** Rekey can't tell keyboards apart, so a laptop's
   built-in Windows key becomes Cmd too.
5. **Full-screen games.** Rekey pauses in games from Steam, Epic, GOG, and Xbox.
   Caps Lock still switches the language. Add other games to **Excluded apps**,
   and see [Games and anti-cheat](compare.md#games-and-anti-cheat).
6. **Narrator.** It uses Caps Lock for its commands by default. Turn off
   **Language switch** in Rekey's settings, or make Insert the Narrator key.

If you share the keyboard with a Mac, read
[One keyboard for a Mac and a PC with a KVM switch](kvm-switch.md).

[apple-keys]: https://support.apple.com/en-us/102221
[windows-shortcuts]:
  https://support.microsoft.com/en-us/windows/keyboard-shortcuts-in-windows-dcc61a57-8ff0-cffe-9796-cb9706c75eec
[mac-caps]: https://support.apple.com/guide/mac-help/mchl84525d76/mac
[scancode-map]:
  https://learn.microsoft.com/en-us/windows-hardware/drivers/hid/keyboard-and-mouse-class-drivers#scan-code-mapper-for-keyboards
[powertoys]:
  https://learn.microsoft.com/en-us/windows/powertoys/keyboard-manager
[powertoys-reserved]:
  https://learn.microsoft.com/en-us/windows/powertoys/keyboard-manager#keys-that-cannot-be-remapped
[sharpkeys]: https://github.com/randyrants/sharpkeys
[ahk]: https://www.autohotkey.com/
[keychron-keymap]:
  https://github.com/qmk/qmk_firmware/blob/master/keyboards/keychron/q1v2/ansi/keymaps/default/keymap.c
