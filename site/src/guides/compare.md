# Rekey vs PowerToys, SharpKeys, and AutoHotkey

Rekey does one job: it makes a Mac keyboard work on Windows 11 the way it does
on a Mac. PowerToys Keyboard Manager, SharpKeys, and AutoHotkey remap whatever
you tell them to. If you want to change a key or two, or to build your own
shortcuts, pick one of those.

All four are free and open source. This page describes PowerToys 0.102,
SharpKeys 3.9, AutoHotkey 2.0, and Rekey 1.0, as of December 2026. The Rekey
project wrote it, so check what it says about the other tools against the docs
it links.

## Which one to use

| You want to                                               | Use                                                                             |
| --------------------------------------------------------- | ------------------------------------------------------------------------------- |
| Turn one or two keys into others                          | SharpKeys, or PowerToys if you don't want to sign out                           |
| Change a few shortcuts, or give one app its own           | PowerToys                                                                       |
| Type text or start an app with a shortcut                 | PowerToys                                                                       |
| Write macros, or rules with conditions                    | AutoHotkey                                                                      |
| Remap keys in administrator windows                       | SharpKeys, PowerToys run as administrator, or AutoHotkey with UI access         |
| Remap keys on Windows 10                                  | [PowerToys][pt-install], [SharpKeys][sk-windows], or [AutoHotkey][ahk-program]  |
| Keep your remaps on a PC you play online games on         | Rekey, which pauses itself in games, or SharpKeys, which leaves nothing running |
| Use a Mac's shortcuts on Windows 11 without building them | Rekey                                                                           |

## PowerToys Keyboard Manager

[Keyboard Manager][km] is part of Microsoft's PowerToys. It turns a key or a
shortcut into another key, shortcut, or text. A shortcut can also [start an app
or open a link][km-app], and can work [in one app only][km-per-app]. Changes
[apply at once][km-restart].

PowerToys runs on [Windows 11 and Windows 10 version 2004 or later, on x64 and
ARM64][pt-install].

- **You build the Mac set yourself.** Its docs say [Mac profiles aren't
  included][km-mac].
- **Win+L stays Lock.** Windows [reserves that shortcut][km-reserved], so a
  remap from Win+L doesn't work.
- **Administrator windows need PowerToys to run as administrator.** There's [a
  setting for it][pt-admin], and Microsoft advises against leaving it on unless
  you need it.
- **Games.** Microsoft suggests [not using it while you play][km-games], because
  it may slow the game down.
- **AltGr.** Remapping Ctrl or Alt [can break AltGr][km-known], which many
  European layouts need.

## SharpKeys

[SharpKeys][sk] edits a registry value that Windows itself uses to remap keys.
Nothing keeps running afterward, and the remap applies [to the whole
PC][sk-wont], for every user. Windows makes the change [at the system
level][scancode-map], so it works in administrator windows and on the sign-in
screen too.

It turns one whole key into another, such as Caps Lock into Ctrl, or [swaps
two][sk-will].

- **No shortcuts.** It [can't remap a combination][sk-wont] such as Ctrl+C.
- **Changes need a sign-out or a restart.** You [write the change and sign in
  again][sk-start], so you can't switch a remap off for a moment.

## AutoHotkey

[AutoHotkey][ahk] is a scripting language for Windows. A script can [remap keys
and mouse buttons][ahk-remap], send text, run programs, and act differently in
each window. It can do most of what Rekey does, if you write it.

- **Anti-cheat software doesn't like it.** A script can automate play, so some
  games refuse to run beside it. AutoHotkey's docs say there's [a high chance it
  won't work][ahk-games] with a game that has cheat prevention. Battlefield 6
  [shows a warning at startup][ea-bf6] that AutoHotkey can't be used at the same
  time as the game. Close your scripts before you play.
- **You write and maintain the script.** Remapping one key takes one line. A
  full Mac set, with app switching and text navigation, takes many.
- **Administrator windows need an extra step.** Run the script [with UI
  access][ahk-uac] or as administrator.
- **A simple remap may not need it.** Its docs say remapping through the
  registry, as SharpKeys does, is [generally more effective][ahk-registry] than
  a script.

## Rekey

[Rekey](/rekey/) comes with the Mac shortcuts already set: Cmd as Ctrl, Cmd+Tab
and Cmd+Q, text navigation with Cmd and Option, screenshots, and Caps Lock for
the input language. In File Explorer and Windows Terminal, a few shortcuts
follow Finder and the Mac's Terminal. [Shortcuts](/rekey/shortcuts/) lists them
all.

- **It steps aside in games.** In a full-screen game from Steam, Epic, GOG, or
  Xbox, it pauses its shortcuts by itself. It has no scripts or macros, so it
  can't automate play. [Games and anti-cheat](#games-and-anti-cheat) has the
  details and the limits.
- **No remaps of your own.** You can switch groups of shortcuts off, and that's
  all.
- **Windows 11 on x64 only.**
- **It pauses in administrator windows.** Windows hides the keys typed there
  from Rekey, and there's no setting to run it as administrator.
- **Its downloads aren't code-signed yet.** Windows may show a SmartScreen
  warning when you run one.
- **It applies to every keyboard on the PC**, as SharpKeys and [Keyboard
  Manager][km-keyboards] do.

## Games and anti-cheat

Online games set their own rules for software that sends key presses, and some
refuse to run beside it.

- **AutoHotkey** can automate play, and some games don't allow it, as
  [its section](#autohotkey) says. EA's [August 2026 post about Battlefield
  6][ea-bf6] also lists kinds of remapping software that game prohibits, such as
  software that emulates input devices to get around anti-cheat checks.
- **SharpKeys** leaves nothing running while you play.
- **Rekey** was designed with online games in mind. It has no kernel driver,
  virtual input device, scripts, or macros, and needs no admin rights. In a
  full-screen or borderless game from a Steam, Epic, GOG, or Xbox folder, every
  key except Caps Lock passes through unchanged. The same goes for any app you
  exclude. Its author has played games that use Easy Anti-Cheat with Rekey
  running, without trouble.

That's no guarantee for Rekey:

1. No anti-cheat vendor has approved it.
2. Its keyboard hook, the same kind Keyboard Manager uses, stays installed while
   it's paused.
3. Caps Lock still sends the language hot key in a game.
4. It doesn't recognize games from the Riot, Battle.net, EA, and Ubisoft
   launchers. Add those to **Excluded apps**.
5. If a game objects to Rekey, quit it from its tray menu before you play.

## Using them together

Two tools that remap the same keys fight, and which one wins can change after a
restart. If you use Rekey, turn off Keyboard Manager's remaps of the Windows
key, Alt, and Caps Lock. The rest of PowerToys works beside it, and Cmd+Space
opens PowerToys' launcher when that's running.

Rekey leaves keys that AutoHotkey sends alone, so a macro script can run beside
it. Settings still shows a notice while a script runs, because it can't tell
which keys the script remaps.

To set Rekey up, see
[Use a Mac keyboard on Windows 11](mac-keyboard-on-windows.md#set-up-rekey).

[km]: https://learn.microsoft.com/en-us/windows/powertoys/keyboard-manager
[km-app]:
  https://learn.microsoft.com/en-us/windows/powertoys/keyboard-manager#remap-a-shortcut-to-start-an-app
[km-per-app]:
  https://learn.microsoft.com/en-us/windows/powertoys/keyboard-manager#app-specific-shortcuts
[km-mac]:
  https://learn.microsoft.com/en-us/windows/powertoys/keyboard-manager#where-are-the-maclinux-profiles
[km-reserved]:
  https://learn.microsoft.com/en-us/windows/powertoys/keyboard-manager#keys-that-cannot-be-remapped
[km-games]:
  https://learn.microsoft.com/en-us/windows/powertoys/keyboard-manager#will-this-work-on-video-games
[km-known]:
  https://learn.microsoft.com/en-us/windows/powertoys/keyboard-manager#known-issues
[km-keyboards]:
  https://learn.microsoft.com/en-us/windows/powertoys/keyboard-manager#can-i-have-different-key-mappings-across-multiple-keyboards
[km-restart]:
  https://learn.microsoft.com/en-us/windows/powertoys/keyboard-manager#do-i-have-to-restart-my-computer-or-powertoys-for-the-remapping-to-take-effect
[pt-install]:
  https://learn.microsoft.com/en-us/windows/powertoys/install#system-requirements
[pt-admin]: https://learn.microsoft.com/en-us/windows/powertoys/administrator
[sk]: https://github.com/randyrants/sharpkeys
[sk-windows]: https://github.com/randyrants/sharpkeys#original-mission
[sk-will]: https://github.com/randyrants/sharpkeys#things-that-sharpkeys-will-do
[sk-wont]:
  https://github.com/randyrants/sharpkeys#things-that-sharpkeys-will-not-do
[sk-start]:
  https://github.com/randyrants/sharpkeys#how-do-i-use-it--getting-started
[scancode-map]:
  https://learn.microsoft.com/en-us/windows-hardware/drivers/hid/keyboard-and-mouse-class-drivers#scan-code-mapper-for-keyboards
[ahk]: https://www.autohotkey.com/
[ahk-program]: https://www.autohotkey.com/docs/v2/Program.htm
[ahk-remap]: https://www.autohotkey.com/docs/v2/misc/Remap.htm
[ahk-games]: https://www.autohotkey.com/docs/v2/FAQ.htm#games
[ea-bf6]:
  https://www.ea.com/games/battlefield/battlefield-6/news/battlefield-6-anticheat-update-season-4
[ahk-registry]: https://www.autohotkey.com/docs/v2/misc/Remap.htm#registry
[ahk-uac]: https://www.autohotkey.com/docs/v2/FAQ.htm#uac
