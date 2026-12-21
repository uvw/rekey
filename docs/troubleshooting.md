# Troubleshooting

## Summary

Fixes for what can go wrong with Rekey, from stuck keys to games and Remote
Desktop. [Limits](design.md#limits) in the design explains why some of these
can't be fixed. If none of this helps, see
[Reporting a problem](#reporting-a-problem).

## A key seems stuck

A letter sends a shortcut, such as `w` closing a tab, or clicks act like
Ctrl+clicks. Rekey missed a key coming up. That happens when a KVM switch
changes machines while you hold a key, or when the Ctrl+Alt+Delete screen or a
UAC prompt takes the key's release.

Tap the key that seems stuck: Cmd, Ctrl, Option, or Shift. Rekey also resets
every key when you unlock the PC, come back from the Ctrl+Alt+Delete screen or a
UAC prompt, wake the PC from sleep, or a keyboard connects or disconnects. Most
KVM switches disconnect the keyboard when they change machines, so switching
back resets the keys too.

If your KVM switch keeps the keyboard connected, release every key before you
switch.

## Shortcuts stop working for a moment

Windows sometimes drops a keyboard hook without telling the program, and keys
then reach Windows unmapped. Rekey notices about 2 seconds after the next key
you press and installs its hook again. The log then shows
`the keyboard hook stopped seeing keys; installing it again`. If shortcuts stay
off, quit Rekey from its tray menu and start it again, then
[report it](#reporting-a-problem) with the log.

## Cmd+Space opens the wrong launcher

With **Cmd+Space opens** set to **Automatic**, Rekey sends Command Palette's
shortcut while Command Palette runs, PowerToys Run's while PowerToys runs with
Run on, and Win+S for Windows Search otherwise. It sees a launcher quit at once,
and a launcher you just started takes over within 30 seconds. If Cmd+Space opens
Search:

1. Start PowerToys or Command Palette, or turn on **Run at startup** in
   PowerToys so it runs after you sign in.
2. Check the launcher's own shortcut in its settings. A shortcut that opens the
   Game Bar or the full screen experience (Win+G or Win+F11), Start (Ctrl+Esc),
   or a mouse button is one Rekey never sends, and it opens Search instead. The
   log then shows `Cmd+Space won't send`.
3. Pick **Command Palette or PowerToys Run** or **Custom shortcut** for
   **Cmd+Space opens** in settings to send one shortcut whatever runs.

## A game kicks you or misbehaves

Rekey pauses its shortcuts while a game from Steam, Epic, GOG, or Xbox is in
focus and runs full screen or borderless. A game in a window, or a game from
anywhere else, needs adding to **Excluded apps**:

1. Start the game, then find its program's file name, such as `cs2.exe`, in Task
   Manager's **Details** tab.
2. Open Rekey's settings and add the file name under **Excluded apps**. A full
   path, or a folder that holds several games, works too.

A listed app pauses Rekey whatever its window size. Check that **Pause for games
and excluded apps** is on; it switches all of this on or off.

Caps Lock keeps switching the input language in a game, so chat works in both
languages. If you leave a game while holding Cmd, Rekey takes Cmd back on the
next key you press, so the Start menu doesn't open.

Pausing leaves Rekey's keyboard hook installed. If a game's anti-cheat still
flags or kicks you, quit Rekey from its tray menu before you start the game.
Please [report it](#reporting-a-problem) with the game's name.

Rekey checks whether a window is full screen only when it gets focus. A game
that switches to full screen while in focus, or a browser after F11 with **Pause
in any full-screen app** on, pauses Rekey once you switch away and back.

## Shortcuts don't work in an admin window

Windows doesn't let Rekey see keys typed into a program running as
administrator, such as an elevated terminal, Registry Editor, or an installer.
Keys reach such a window as if Rekey weren't running: Cmd acts as the Windows
key, so Cmd+L locks the PC and a lone Cmd tap opens Start. Option is Alt, and
Caps Lock turns caps on or off. Use the Ctrl shortcuts in admin windows. When
you switch back to another window, Rekey releases any key it left held.

Rekey doesn't run as administrator while User Account Control (UAC) is on.
Started with **Run as administrator**, it starts itself again as a normal app,
through Explorer. When it can't, such as when Explorer itself runs as
administrator, it says "Rekey runs as a normal app. Start it without Run as
administrator." and quits. Start it the usual way instead.

With UAC off, or on the built-in Administrator account, every program runs as
administrator, so Rekey does too, and admin windows get the Mac shortcuts. The
first time, it says that it runs as administrator because UAC is off, and that
its keyboard hook and settings window have administrator rights. To run Rekey as
a normal app, turn UAC back on in **Change User Account Control settings** and
restart the PC.

## Narrator's Caps Lock commands don't work

Narrator uses Caps Lock as its Narrator key by default, and Rekey turns Caps
Lock into the language switch. Pick one:

1. Turn off **Language switch** in Rekey's settings while you use Narrator.
2. If your keyboard has an Insert key, make it the Narrator key: Windows
   Settings, Accessibility, Narrator, then set **Narrator key** to Insert.

## An input method needs Caps Lock

Some input methods use Caps Lock themselves, such as the Japanese IME's
alphanumeric mode. Rekey turns Caps Lock into the language switch first. Turn
off **Language switch** in Rekey's settings to give Caps Lock back to the IME,
and switch languages with the hot key set in Windows' input language settings.
Right Alt, the Han/Eng key on many Korean keyboards, keeps working, because
Rekey never touches it.

## Keys from a software KVM or remote control don't get the Mac shortcuts

Rekey passes keys that other programs send through unchanged, so the On-Screen
Keyboard, a Stream Deck, or an AutoHotkey `Send` does what it says. A software
KVM, such as Mouse Without Borders, Deskflow, Synergy, Barrier, or Input Leap,
sends a shared keyboard's keys the same way. So does remote-control software
that types into this PC from another computer, such as Chrome Remote Desktop or
a VNC server like TightVNC or UltraVNC. Their keys arrive without the Mac
shortcuts. Turn on **Remap keys from other apps** in Rekey's settings. Keys from
every other program then get the Mac shortcuts too: a macro that sends Win+E
arrives as Ctrl+E, so make it send Ctrl+Win+E instead.

## A mouse button's Windows-key shortcut does the wrong thing

Logitech G Hub, Razer Synapse, and similar mouse software type through a virtual
keyboard that looks like a real one to Rekey, so a button that sends a
Windows-key shortcut gets the Mac mapping. G Hub's "Open Task View" sends
Win+Tab, which arrives as Alt+Tab and opens the app switcher.

Bind the button to a keystroke with Ctrl added instead. Rekey turns Ctrl+Cmd + a
key into the Windows key + that key, so Ctrl+Win+Tab opens Task View. That's
tested with G Hub. In an excluded app the Windows key passes through, so the
original shortcut works there unchanged.

## Another keyboard gets the Mac mapping too

Rekey can't tell keyboards apart, so every keyboard on the PC gets the Mac
mapping. On a laptop, the built-in keyboard's Windows key acts as Cmd and no
longer opens Start, and Alt acts as Option.

Pause Rekey from its tray menu while you use the other keyboard. With Rekey
running, Ctrl+Windows key + a key sends the Windows key + that key, and tapping
Ctrl+Windows key opens Start.

## Remote Desktop

When you connect from a Mac with Microsoft's Windows App, the app turns Cmd+C,
Cmd+X, Cmd+V, Cmd+A, Cmd+Z, Cmd+F, and Cmd+W into Ctrl shortcuts before they
reach Windows. Rekey on the PC sees plain Ctrl for those keys and maps the other
Cmd shortcuts itself. The two mappings stack:

1. Rekey's Ctrl+Cmd chords on those seven keys don't work in the session.
   Ctrl+Cmd+F arrives as Ctrl+F, and Ctrl+Cmd+V as Ctrl+V.
2. In Unicode keyboard mode the app sends characters, not keys, and Rekey can't
   remap them. Switch to scancode mode: **Connections**, **Keyboard Mode**,
   **Scancode**, or Control+Cmd+K.

When you connect from this PC to another one, Rekey remaps keys before the
Remote Desktop client sees them. Run Rekey on one end of the connection only.
With Rekey on both, the far one remaps what the near one sends again.

## Rekey doesn't start at sign-in

1. Check that **Start with Windows** is on in settings. If it says "Turned off
   in Task Manager's Startup apps", switch it on again. For the Microsoft Store
   edition, turn Rekey on in Task Manager's **Startup apps**.
2. If it says "Points at another copy" and a path, you moved or replaced the
   folder. Switch it on from the copy you run now.
3. If Rekey can't start, it shows a "Rekey couldn't start" message with the
   reason, and the [log](#the-log) has the same line.

## Windows says a file is missing

The settings window needs `WebView2Loader.dll` in the same folder as
`rekey.exe`. The shortcuts keep working without it, but settings won't open.
Unzip the release again and keep both files together.

If the settings window says the WebView2 Runtime is missing, install it from the
link in the message. Windows 11 ships it, so this is rare.

## The log

Rekey writes start, stop, config reloads, key resets, hook reinstalls, crashes,
and errors to `%LOCALAPPDATA%\rekey\rekey.log`. The settings window writes its
own `rekey-settings.log` beside it, and the updater writes `rekey-update.log`.
Each keeps the previous file, ending in `.1`. Paste `%LOCALAPPDATA%\rekey` into
File Explorer's address bar to open the folder. The logs hold no keys you press.

The Microsoft Store edition keeps its logs in
`%LOCALAPPDATA%\Packages\MaxKostovetski.RekeyforMacKeyboards_ze7n70vv5w8nm\LocalCache\Local\rekey`.

For a problem with pausing, focus, or stuck keys, turn on **Diagnostic logging**
in settings, reproduce the problem, and turn it off. The log then says which app
was in focus, why Rekey paused or reset, and what it did, still without the keys
you pressed.

### Logging key events

**Tracing writes every key you press to the log, passwords included.** Turn it
on only to reproduce a problem, and turn it off right after.

1. Quit Rekey from its tray menu.
2. Start it with tracing on from PowerShell, with the path of your copy:

   ```powershell
   $env:REKEY_TRACE = "1"
   & "$env:LOCALAPPDATA\Programs\Rekey\rekey.exe"
   ```

   The Microsoft Store edition can't start with tracing on. Quit it and trace
   with the portable ZIP of the same version instead.

3. Check that the tray icon's tooltip says "key tracing on", then reproduce the
   problem.
4. Quit Rekey from its tray menu, close the PowerShell window, and start
   `rekey.exe` as usual.
5. Copy the lines you need, then delete `rekey.log` and `rekey.log.1`.

Never set `REKEY_TRACE` in Windows' environment variables settings. Rekey would
then log every key from every sign-in on.

## Reporting a problem

Open an issue at <https://github.com/uvw/rekey/issues>. Say which version you
run, the keys you pressed, what happened, and which program was in focus. Add
the log lines from around that moment. Remove anything private from a trace
first. Report a security problem privately, as
[the security policy](security.md) describes.

For a question or an idea rather than a bug, start a thread in
[Discussions](https://github.com/uvw/rekey/discussions).

CI check, never merged.

This line is deliberately longer than eighty columns so that the Markdown check fails on it.
