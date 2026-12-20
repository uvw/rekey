# Rekey design

## Summary

Rekey makes a Mac keyboard on Windows behave like it does on macOS. It's for one
setup above all: a Mac keyboard on a KVM switch shared between a MacBook and a
Windows PC, where switching machines shouldn't change what your hands do.
Wherever macOS and Windows disagree, macOS wins.

It replaces two tools:

1. PowerToys Keyboard Manager, for the Cmd and Option shortcuts. A PowerToys
   release can change or drop these remaps.
2. A compiled AutoHotkey script that turns CapsLock into the language switch.
   Easy Anti-Cheat kicks players for running AutoHotkey.

Rekey is one small Rust program with a tray icon. A settings window opens on
demand and exits when closed.

## Goals

1. Mac shortcuts work on Windows with the same keys: Cmd+C, Cmd+Q, Cmd+Tab,
   Cmd+arrows, Option+arrows, and the rest of the tables below.
2. Windows' own Win+key shortcuts stay reachable through one consistent chord:
   Ctrl+Cmd+key.
3. CapsLock switches the input language, and Ctrl+CapsLock toggles CapsLock.
4. Left Option types the Birman typography characters, as on the Mac.
5. Games keep working, and the anti-cheat software doesn't kick the player.
6. The program that's always running stays small: a few MB of memory and no
   background work beyond the keyboard hook.

## Non-goals

1. A general-purpose remapper. Rekey ships one opinionated set. Each group of
   shortcuts can be switched off, but there's no editor for arbitrary remaps.
2. Natural scrolling. Windows 11 has it built in: Settings, Bluetooth & devices,
   Mouse, Scrolling direction.
3. Shortcuts inside elevated (administrator) windows by default. Rekey runs
   unelevated, and an experimental switch runs it as administrator. See
   [Limits](#limits).
4. macOS or Linux. Rekey is Windows-only.

## Anti-goals

1. A kernel driver or anything that installs below Windows' input stack.
   Anti-cheat software flags input drivers such as Interception.
2. A program that logs keystrokes. Rekey never writes a key it sees to disk
   unless a developer turns on tracing for a debugging session.
3. A resident browser engine. The settings window's WebView2 processes exist
   only while the window is open.

## Keys

The keyboard is a Mac keyboard. On Windows, Cmd arrives as the Windows key and
Option as Alt. "Cmd" below means either Windows key and "Option" means left Alt.
Right Alt is never touched, because the Birman layouts use it as AltGr. It
passes through, and stays held through Option shortcuts.

### Rules

1. **Cmd is Cmd.** Both Windows keys act as Mac Cmd.
2. **Cmd + anything is Ctrl + the same thing**, unless a table below says
   otherwise. Shift rides along, so Cmd+Shift+T is Ctrl+Shift+T.
3. **Ctrl + Cmd + key is the Windows key + key**, for every key the tables don't
   claim. Ctrl+Cmd+R opens Run, Ctrl+Cmd+V opens clipboard history, and
   Ctrl+Cmd+arrows snap windows. Ctrl+Cmd+F11 and Ctrl+Cmd+G do nothing, with or
   without Shift or Option, so the Xbox full screen experience and Game Bar
   can't open by accident.
4. **Tapping Cmd alone does nothing**, as on a Mac. Windows never sees the
   Windows key, so the Start menu never opens by accident. Cmd+Space opens
   search.
5. **Ctrl and Shift stay as they are.** Physical Ctrl+C still interrupts a
   terminal.
6. **Both Option keys type typography.** Left Option + a character key acts as
   right Alt + that key, so the Birman layouts' typography layer works from
   either side. Option + a key from the Option table keeps its Mac meaning.
   Option + any other key, such as Tab or a function key, stays Alt.
7. **CapsLock switches the input language.** Ctrl+CapsLock toggles CapsLock.
   CapsLock never turns on by itself. With `language_switch` off, CapsLock is an
   ordinary key, so Cmd+CapsLock sends Ctrl+CapsLock.

### Cmd shortcuts that differ from Ctrl

| Mac shortcut               | What it does on a Mac         | Rekey sends                   |
| -------------------------- | ----------------------------- | ----------------------------- |
| Cmd+Q                      | Quit the app                  | Alt+F4                        |
| Cmd+Tab, Cmd+Shift+Tab     | App switcher                  | Alt+Tab, held while Cmd is    |
| Cmd+`                      | Next window of the same app   | Rekey activates it            |
| Cmd+H, Cmd+M               | Hide, minimize                | Minimize the window           |
| Cmd+Space                  | Spotlight                     | Win+S                         |
| Cmd+Left, Cmd+Right        | Line start, line end          | Home, End                     |
| Cmd+Up, Cmd+Down           | Document start, end           | Ctrl+Home, Ctrl+End           |
| Cmd+Backspace              | Delete to line start          | Shift+Home, then Backspace    |
| Cmd+Delete                 | Delete to line end            | Shift+End, then Delete        |
| Cmd+[, Cmd+]               | Back, forward                 | Alt+Left, Alt+Right           |
| Cmd+Shift+[, Cmd+Shift+]   | Previous tab, next tab        | Ctrl+Shift+Tab, Ctrl+Tab      |
| Cmd+Option+I, Cmd+Option+J | Browser dev tools, console    | Ctrl+Shift+I, Ctrl+Shift+J    |
| Cmd+Option+Esc             | Force quit                    | Ctrl+Shift+Esc (Task Manager) |
| Cmd+Shift+3                | Screenshot of the screen      | Win+PrtScn                    |
| Cmd+Shift+4, Cmd+Shift+5   | Screenshot of an area         | Win+Shift+S                   |
| Ctrl+Cmd+Q                 | Lock screen                   | Locks the PC                  |
| Ctrl+Cmd+F                 | Full screen                   | F11, sent when Cmd comes up   |
| Ctrl+Cmd+Space             | Emoji picker                  | Win+.                         |
| Cmd+click                  | Open in new tab, multi-select | Ctrl+click                    |

Shift extends the selection on the arrow rows: Cmd+Shift+Left sends Shift+Home.
Cmd+Option + a key without a row sends Ctrl+Alt + that key. Cmd+Esc does
nothing, because Ctrl+Esc would open the Start menu; Cmd+Shift+Esc still sends
Ctrl+Shift+Esc and opens Task Manager.

### Option shortcuts

| Mac shortcut                    | Rekey sends                 |
| ------------------------------- | --------------------------- |
| Option+Left, Option+Right       | Ctrl+Left, Ctrl+Right       |
| Option+Shift+arrows             | Ctrl+Shift+the same arrow   |
| Option+Backspace, Option+Delete | Ctrl+Backspace, Ctrl+Delete |

Plain Option+Up and Option+Down stay Alt+Up and Alt+Down, which is already "move
line" in VS Code on both systems.

### Per-app shortcuts

| App              | Mac shortcut  | Rekey sends                | Why                                 |
| ---------------- | ------------- | -------------------------- | ----------------------------------- |
| Explorer         | Cmd+Up        | Alt+Up                     | Parent folder, as in Finder         |
| Explorer         | Cmd+Down      | Enter                      | Open, as in Finder                  |
| Explorer         | Cmd+Backspace | Delete                     | Move to Recycle Bin, as in Finder   |
| Explorer         | Cmd+I         | Alt+Enter                  | Properties, as Get Info in Finder   |
| Windows Terminal | Cmd+C, Cmd+V  | Ctrl+Shift+C, Ctrl+Shift+V | Cmd+C never kills a running command |

### Groups

Each group can be switched off in settings. All are on by default.

| Group             | What it covers                                                 |
| ----------------- | -------------------------------------------------------------- |
| `cmd_as_ctrl`     | Rule 2, and Cmd+click                                          |
| `text_navigation` | Cmd and Option with arrows, Backspace, and Delete              |
| `apps_windows`    | Cmd+Q, Cmd+Tab, Cmd+\`, Cmd+H, Cmd+M, Cmd+Space, Cmd+[ and ]   |
| `system`          | Screenshots, lock, full screen, emoji, Task Manager, dev tools |
| `win_key_chord`   | Rule 3                                                         |
| `typography`      | Rule 6                                                         |
| `language_switch` | Rule 7                                                         |
| `finder_keys`     | The Explorer rows of the per-app table                         |
| `terminal_copy`   | The Windows Terminal row of the per-app table                  |

With every group off, Cmd still never reaches Windows alone; it just does
nothing. Pausing Rekey is the way to get the plain Windows key back.

## Games

Easy Anti-Cheat leaves PowerToys alone, and PowerToys uses the same technique
Rekey does: a low-level keyboard hook plus synthetic key presses. Every kick
report found names AutoHotkey itself. Rekey therefore uses the hook for
everything, CapsLock included, and needs no registry key remap, no admin rights,
and no restart.

Games still need care, because Rekey changes what Option does and holds Cmd
back. While a game is in focus, Rekey pauses its shortcuts and passes every key
through unchanged. CapsLock keeps switching the language, so chat in both
languages still works.

"Pause for games and listed apps" (`games.enabled`, on by default) switches all
game pausing on or off. While it's on, Rekey treats the window in focus as a
game when any of these hold:

1. Its program lives under a game library folder (`steamapps\common`,
   `Epic Games`, `GOG Games`, or `XboxGames`), and its window covers its
   monitor, full screen or borderless. A launcher or a windowed tool in those
   folders, such as the Epic launcher or Blender from Steam, keeps the
   shortcuts. On by default.
2. Its program is in "Apps that pause Rekey" (`games.programs`), named by file
   name, full path, or folder, with or without a trailing backslash. Entries
   match ignoring letter case and slash direction. A listed app pauses Rekey
   whatever its window size.
3. Its window covers its monitor, when "Pause in any full-screen app" is on. Off
   by default, because a full-screen browser video would count too.

Rekey checks a window's size when the window gets focus. See [Limits](#limits).

The tray icon shows when Rekey is paused, whether by hand or for a game.

## Architecture

Rekey is one `rekey.exe` that runs in one of two modes.

1. **The daemon** (`rekey.exe`, no arguments) installs the keyboard hook, owns
   the tray icon, and watches the config file. It's the part that's always
   running.
2. **The settings window** (`rekey.exe settings`) is a separate process the
   daemon starts from the tray. It shows a plain HTML page in WebView2 and exits
   when the window closes, which also ends WebView2's browser processes.

A second `rekey.exe` with no arguments asks the running daemon to open settings,
then exits. A second `rekey.exe settings` brings the open window to the front.

### Crates

| Crate               | What it holds                                                                                    |
| ------------------- | ------------------------------------------------------------------------------------------------ |
| `crates/rekey-core` | The key engine and the config. Pure Rust, no Windows calls, no `unsafe`, tested on any platform. |
| `crates/rekey`      | The Windows program: hook, injection, tray, settings window, startup.                            |

### The key engine

The engine is a state machine. The hook hands it each key event and the current
context: the program in focus, whether Rekey is paused, and the config. It
answers with one decision: pass the event through, or swallow it and send a list
of outputs instead. An output is a key press or release, or a command the
Windows side carries out, such as "lock the PC" or "minimize the window in
focus".

The engine tracks two sets of modifiers: the ones physically held, and the ones
Windows currently believes are held. To send Ctrl+C for Cmd+C, it moves Windows'
modifiers to the set the target needs (here, adding Ctrl), then presses the key.
Injected modifiers stay down while Cmd is held, so Cmd+C then Cmd+V in one hold
works, and Cmd+Tab keeps the app switcher open. When Cmd comes up, Windows'
modifiers go back to what's physically held, even with Option down, so Cmd+Tab,
then Option, then releasing Cmd picks the app in the switcher.

1. **Cmd is held back.** A Cmd press is swallowed and never reaches Windows.
   That stops the Start menu and Windows' own Win+key shortcuts, including
   Win+L, which a hook can't block once Windows sees the Windows key.
2. **Option goes through at once**, so games and apps that watch Alt being held
   still see it. When Option combines with a mapped key, the engine releases Alt
   and presses what the target needs. Before it releases Alt or the Windows key,
   it presses an unassigned key code (0xE8), so Windows doesn't treat the
   release as a tap that opens the menu bar or the Start menu.
3. **Ctrl and Shift go through at once** and are only adjusted when a target
   needs them gone.
4. **Every key Rekey sends carries a marker**, a fixed value in the event's
   extra information. The hook passes marked events straight through, so Rekey
   never remaps its own output.
5. **A Cmd held from a game or a pause becomes Cmd again.** While paused, Cmd
   reaches Windows as the Windows key. If it's still held when focus returns to
   an ordinary app, the first key after that releases the Windows key behind the
   unassigned key code and treats Cmd as Cmd: no Start menu, and Cmd+L sends
   Ctrl+L.

### Windows side

1. **The hook** runs on its own thread with its own message loop, and does no
   slow work inside the callback. Windows silently removes a low-level hook that
   takes too long.
2. **A worker thread** does everything slow or able to block. It watches focus
   and desktop switches through `SetWinEventHook`, looks up the program in focus
   and caches it, and runs commands such as locking. The hook only reads the
   cache.
3. **Cmd+click** installs a low-level mouse hook only while Cmd is held, so
   Rekey adds nothing to mouse input the rest of the time, which matters for
   high-polling gaming mice.
4. **The language switch** sends the chord set in Windows' "Input language hot
   keys" (`HKCU\Keyboard Layout\Toggle`): Ctrl+Shift or Left Alt+Shift. When no
   hot key is set, it asks the window in focus to switch with
   `WM_INPUTLANGCHANGEREQUEST`.
5. **Locking** calls `LockWorkStation`, and minimizing posts `SC_MINIMIZE` to
   the window in focus.
6. **Held keys reset** when the screen unlocks, after another desktop such as
   the Ctrl+Alt+Del screen or a UAC prompt, on resume from sleep, and when a
   keyboard connects or disconnects, as on a KVM switch. The engine forgets what
   it thought was held and releases any modifier it injected, so no key sticks
   when a key's release went somewhere else.
7. **A watchdog** notices when Windows drops the hook. The daemon window gets
   every key through raw input whether or not the hook runs. When keys keep
   arriving there and the hook has seen none, the daemon installs the hook
   again. Nothing is injected to test it.
8. **A crash** logs its reason and releases the modifiers Rekey held down, so no
   Ctrl or Alt stays stuck after the process is gone.
9. **The daemon needs no file beside it.** The C runtime links statically, so no
   Visual C++ Redistributable is needed, and `WebView2Loader.dll` loads only
   when the settings window opens. Load-time DLLs come only from System32, and
   later loads only from `rekey.exe`'s folder and System32.
10. **Start failures** show a "Rekey couldn't start" message with the reason, as
    well as a log line.

### Config

The config is a TOML file at `%APPDATA%\rekey\config.toml`. The daemon creates
it with the defaults on first run and rereads it when the file changes; it
checks the file's modified time every 2 seconds. The settings window edits the
same file, so a change made there applies within 2 seconds, and so does a change
made by hand. A save from the settings window changes only the values it sets,
so comments, key order, and keys from a newer Rekey survive.

```toml
# Rekey config. The settings window edits this file too.

[groups]
cmd_as_ctrl = true
text_navigation = true
apps_windows = true
system = true
win_key_chord = true
typography = true
language_switch = true
finder_keys = true
terminal_copy = true

[games]
# Pause for games and listed apps. Off turns every rule below off.
enabled = true
# Full-screen or borderless apps under a game library folder.
pause_in_game_libraries = true
# Any app whose window covers its monitor.
pause_in_full_screen = false
# Apps that pause Rekey whatever their window size: a file name such as
# "cs2.exe", a full path, or a folder.
programs = []
```

Starting with Windows isn't in the config. It's the `rekey` value under
`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, which the settings window
and tray menu switch on and off. The switch reads as off when Task Manager has
disabled the value, and the settings window flags a value that points at another
copy of `rekey.exe`. "Run as administrator", a switch in the settings window
only, replaces the value with a Task Scheduler task named `Rekey` that starts
`rekey.exe` with highest privileges at sign-in. A named instance's task is
`Rekey (<instance>)`. Switching it off deletes the task and writes the `Run`
value back if Start with Windows is on.

### Tray

The tray icon is the app icon's key with the Cmd symbol cut out, in white on a
dark taskbar and black on a light one, dimmed while paused. Its art is drawn to
the pixel grid at 16, 20, 24, 32, 40, and 48 pixels, and Rekey picks the largest
size that fits the taskbar's DPI. High contrast themes color it with their text
color. Clicking it opens settings. Its tooltip is "Rekey", with notes in
parentheses when they apply: "admin", "paused", "paused for a game", and "key
tracing on", such as "Rekey (paused, key tracing on)". Its menu holds:

1. A grayed "Rekey" header
2. Pause (checked while paused by hand)
3. Settings
4. Open config file
5. Start with Windows (checked when on)
6. Quit

The menu is Windows' own popup menu, so it matches the system theme.

### Settings window

The settings window is one HTML page compiled into `rekey.exe`. It follows the
Windows 11 look and the system's light or dark mode. It shows:

1. A header with Rekey's state (running, paused, or paused for a game).
2. A yellow notice while PowerToys Keyboard Manager or an AutoHotkey script is
   running: "Turn off PowerToys Keyboard Manager so it doesn't fight Rekey." or
   "Quit `<name>.exe`, an AutoHotkey script, so it doesn't fight Rekey."
3. General switches: start with Windows, run as administrator (experimental),
   pause for games and listed apps, pause in game libraries, and pause in any
   full-screen app. Under Start with Windows, "Turned off in Task Manager's
   Startup apps. Switch on to start with Windows again." or "Points at another
   copy: `<path>`. Switch on to start this one."
4. One switch per group, each with the shortcuts it covers.
5. "Apps that pause Rekey", with add and remove.
6. A button to open the config file.

The page talks to Rust through requests to `https://rekey.invalid/api/...`,
which the host answers from memory through WebView2's resource-request event.
The page itself is served the same way, so it has one origin and makes no
network requests. WebView2 keeps its profile in `%LOCALAPPDATA%\rekey\WebView2`.

Measured with a throwaway build on 2026-12-19: the window was ready 249 ms after
launch, used about 155 MB of private memory across seven processes while open,
and left no process behind after closing.

### Logs

The daemon writes start, stop, config reloads, key resets, hook reinstalls,
crashes, and errors to `%LOCALAPPDATA%\rekey\rekey.log`. The settings window
writes its own `rekey-settings.log` beside it. Each keeps one previous file,
ending in `.1`. A logger thread does the writing, so no caller waits on the
disk.

Key events are never logged, except with the environment variable
`REKEY_TRACE=1`, which is for debugging only. The tray tooltip says "key tracing
on" while it is.

## Limits

1. **Elevated windows.** Windows blocks a normal program from sending keys to an
   elevated one. When the window in focus belongs to an elevated program, Cmd
   does nothing there: Rekey swallows its press, its release, and every key
   pressed while it's held, so there's no Mac shortcut and no Windows key
   shortcut. Every other key passes through unchanged, so CapsLock toggles caps
   there. A Cmd hold that began in an ordinary app keeps working until Cmd comes
   up. A Windows key already held from a game and released in an elevated window
   can still open Start, because Windows blocks the key Rekey would send to stop
   it. The experimental "Run as administrator" switch starts Rekey elevated at
   sign-in through a scheduled task with highest privileges, so the shortcuts
   work in elevated windows too. Switching it on or off shows one UAC prompt.
2. **The secure desktop.** The sign-in screen, the lock screen, and UAC prompts
   don't run hooks. Mac shortcuts don't work there.
3. **Hook removal.** Windows drops a low-level hook whose callback takes too
   long, without telling the program. Rekey keeps the callback short, and its
   watchdog reinstalls the hook. Keys typed between the drop and the reinstall
   reach Windows unmapped.
4. **More than one keyboard.** A low-level hook can't tell which keyboard a key
   came from, so every keyboard on the PC gets the Mac mapping. On a laptop, the
   built-in keyboard's Windows key acts as Cmd and stops opening Start.
5. **Narrator.** Narrator's default modifier is CapsLock, which the language
   switch takes, so Narrator's CapsLock commands don't work. Switching off
   `language_switch`, or making Insert the Narrator key, avoids the clash.
6. **Remote Desktop.** Microsoft's Windows App on a Mac turns Cmd+C, X, V, A, Z,
   F, and W into Ctrl shortcuts before they reach Windows. Rekey sees plain Ctrl
   for those, so its Ctrl+Cmd chords on those keys don't work in the session. In
   the app's Unicode keyboard mode, keys arrive as characters Rekey can't remap.
   With Rekey on both ends of a connection, the far one remaps the near one's
   output again.
7. **Full-screen detection.** Rekey checks whether a window covers its monitor
   when the window gets focus, for game library apps and for "Pause in any
   full-screen app". A window that goes full screen while in focus pauses Rekey
   only after focus leaves it and comes back.

## Approaches

1. **Stack.** Rust, chosen by the user. The always-running part calls Windows
   directly through Microsoft's `windows-sys` crate.
2. **Settings toolkit.** Three were weighed: WebView2 directly (as PecoFence
   does), Slint, and Tauri. Tauri was dropped because it keeps a browser engine
   around and brings a JavaScript toolchain. Slint was dropped over its license:
   the free options are GPLv3 or a royalty-free license that needs an
   attribution badge. WebView2 directly won: the smallest exe (the engine ships
   with Windows), memory spent only while the window is open, and no license
   strings. Rekey learns from PecoFence's approach but doesn't share its code.
3. **CapsLock without the hook.** Windows' `Scancode Map` could turn CapsLock
   into F13 below every program, with no process running. It needs admin rights
   and a restart, and Easy Anti-Cheat's tolerance of PowerToys made it
   unnecessary.

## Calls made for the first version

The user asked for the first version to be built and verified without them.
These calls are the builder's, open to change:

1. Option + a key outside the Option table and outside the character keys stays
   Alt, so Option+Tab and Option+F4 keep their Windows meaning.
2. Cmd+Option + a key without a row sends Ctrl+Alt + that key.
3. Game pausing has one switch. Under it, apps in game library folders pause
   Rekey only while full screen or borderless, listed apps always pause it, and
   full-screen detection for any app is off by default. The user chose this.
4. CapsLock keeps switching the language while a game pauses the shortcuts.
5. The config is checked every 2 seconds rather than watched, which also picks
   up edits made by hand.
6. Rekey runs unelevated by default, and Cmd does nothing in elevated windows.
   Running elevated through a scheduled task is an experimental switch. The user
   chose this.
