# Troubleshooting

## Summary

Fixes for what can go wrong with Rekey, from stuck keys to games and Remote
Desktop. [Limits](design.md#limits) in the design explains why some of these
can't be fixed. If none of this helps, see
[Reporting a problem](#reporting-a-problem).

## A key seems stuck

A letter sends a shortcut, such as `w` closing a tab, or clicks act like
Ctrl+clicks. Rekey missed a key coming up. That happens when a KVM switch
changes machines while you hold a key, or when the Ctrl+Alt+Del screen or a UAC
prompt takes the key's release.

Tap the key that seems stuck: Cmd, Ctrl, Option, or Shift. Rekey also resets
every key when you unlock the PC, come back from the Ctrl+Alt+Del screen or a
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

## A game kicks you or misbehaves

Rekey pauses its shortcuts while a game from Steam, Epic, GOG, or Xbox is in
focus and runs full screen or borderless. A game in a window, or a game from
anywhere else, needs adding to **Apps that pause Rekey**:

1. Start the game, then find its program's file name, such as `cs2.exe`, in Task
   Manager's **Details** tab.
2. Open Rekey's settings and add the file name under **Games**. A full path, or
   a folder that holds several games, works too.

A listed app pauses Rekey whatever its window size. Check that **Pause for games
and listed apps** is on; it switches all of this on or off.

CapsLock keeps switching the input language in a game, so chat works in both
languages. If you leave a game while holding Cmd, Rekey takes Cmd back on the
next key you press, so the Start menu doesn't open.

Pausing leaves Rekey's keyboard hook installed. If a game's anti-cheat still
flags or kicks you, quit Rekey from its tray menu before you start the game.
Please [report it](#reporting-a-problem) with the game's name.

Rekey checks whether a window is full screen only when it gets focus. A game
that switches to full screen while in focus, or a browser after F11 with **Pause
in any full-screen app** on, pauses Rekey once you switch away and back.

## Shortcuts don't work in an admin window

Windows blocks a normal program from sending keys to a program running as
administrator, such as an elevated terminal, Registry Editor, or an installer.
In such a window, Cmd does nothing, and every other key works as it does without
Rekey. CapsLock turns caps on or off there instead of switching the language.
Use the Ctrl shortcuts in those windows.

To get the Mac shortcuts in admin windows too, turn on the experimental **Run as
administrator** switch in settings and accept the UAC prompt. Rekey starts
elevated from your next sign-in.
[Installing Rekey](install.md#run-as-administrator) has the details.

## Narrator's CapsLock commands don't work

Narrator uses CapsLock as its Narrator key by default, and Rekey turns CapsLock
into the language switch. Pick one:

1. Turn off **Language switch** in Rekey's settings while you use Narrator.
2. If your keyboard has an Insert key, make it the Narrator key: Windows
   Settings, Accessibility, Narrator, then set **Narrator key** to Insert.

## Another keyboard gets the Mac mapping too

Rekey can't tell keyboards apart, so every keyboard on the PC gets the Mac
mapping. On a laptop, the built-in keyboard's Windows key acts as Cmd and no
longer opens Start, and Alt acts as Option.

Pause Rekey from its tray menu while you use the other keyboard. With Rekey
running, Ctrl+Windows key + a key sends the Windows key + that key.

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

1. Check that **Start with Windows** is on in settings. It shows off when Task
   Manager's **Startup apps** page has disabled Rekey; enable it there or turn
   the switch on again.
2. If settings says the startup entry points at another copy, you moved or
   replaced the folder. Turn the switch on again from the copy you run now.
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
own `rekey-settings.log` beside it. Each keeps the previous file, ending in
`.1`. Paste `%LOCALAPPDATA%\rekey` into File Explorer's address bar to open the
folder. The logs hold no keys you press.

### Logging key events

**Tracing writes every key you press to the log, passwords included.** Turn it
on only to reproduce a problem, and turn it off right after.

1. Quit Rekey from its tray menu.
2. Start it with tracing on from PowerShell, with the path of your copy:

   ```powershell
   $env:REKEY_TRACE = "1"
   & "$env:LOCALAPPDATA\Programs\rekey\rekey.exe"
   ```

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
first. Report a security problem privately, as [SECURITY.md](../SECURITY.md)
describes.
