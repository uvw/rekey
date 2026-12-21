# Rekey design

## Summary

Rekey makes a Mac keyboard on Windows behave the way it does on macOS: Cmd+C
copies, Cmd+Q quits, Option+arrows move by word, and Caps Lock switches the
input language. It suits a Mac keyboard on a KVM switch shared between a Mac and
a Windows PC, where switching machines shouldn't change what your hands do.
Wherever macOS and Windows disagree, macOS wins.

Rekey works through a low-level keyboard hook and synthetic key presses, the
technique PowerToys Keyboard Manager uses too. It needs no driver, no admin
rights, and no restart. It's one small Rust program with a tray icon, and its
settings window opens on demand and exits when closed.

## Goals

1. Mac shortcuts work on Windows with the same keys: Cmd+C, Cmd+Q, Cmd+Tab,
   Cmd+arrows, Option+arrows, and the rest of the tables below.
2. Windows' own Win+key shortcuts stay reachable through one consistent chord:
   Ctrl+Cmd+key.
3. Caps Lock switches the input language, and Ctrl+Caps Lock toggles Caps Lock.
4. Left Option types the Birman typography characters, as on the Mac.
5. Games keep working. Rekey pauses in full-screen games from the big game
   stores and in apps the user excludes, and it uses only the keyboard hook
   technique that Easy Anti-Cheat tolerates.
6. The program that's always running stays small: a few MB of memory and no
   background work beyond the keyboard hook. A daily update check runs in a
   separate process that exits when done.

## Non-goals

1. A general-purpose remapper. Rekey ships one opinionated set. Each group of
   shortcuts can be switched off, but there's no editor for arbitrary remaps.
2. Natural scrolling. Windows 11 has it built in: Settings, Bluetooth & devices,
   Mouse, Scrolling direction.
3. Shortcuts inside elevated (administrator) windows. Rekey runs unelevated. See
   [Limits](#limits) and [Later](#later).
4. macOS or Linux. Rekey is Windows-only.

## Anti-goals

1. A kernel driver or anything that installs below Windows' input stack.
   Anti-cheat software flags input drivers such as Interception.
2. A program that logs keystrokes. Rekey never writes a key it sees to disk
   unless a developer turns on tracing for a debugging session.
3. A resident browser engine. The settings window's WebView2 processes exist
   only while the window is open.

## Keys

Rekey is built for a Mac keyboard. On Windows, Cmd arrives as the Windows key
and Option as Alt. "Cmd" below means either Windows key and "Option" means left
Alt.

The rules work the same on a PC keyboard, so Win+C copies and Alt+Left moves
back a word. A PC keyboard puts Alt next to the Spacebar and the Windows key
further out, the reverse of a Mac's Cmd and Option. The same shortcuts sit under
different fingers.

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
   can't open by accident. Tapping Ctrl+Cmd with no other key, click, or wheel
   turn opens Start: Ctrl and Cmd go down in either order and come up in either
   order, and Rekey taps the Windows key when Cmd comes up.
4. **Tapping Cmd alone does nothing**, as on a Mac. Windows never sees the
   Windows key, so the Start menu never opens by accident. Cmd+Space opens a
   launcher: Windows Search, or PowerToys' launcher when it's on.
5. **Ctrl and Shift stay as they are.** Physical Ctrl+C still interrupts a
   terminal.
6. **Both Option keys type typography.** Left Option + a character key acts as
   right Alt + that key, so the Birman layouts' typography layer works from
   either side. Option + a key from the Option table keeps its Mac meaning.
   Option + any other key, such as Tab or a function key, stays Alt.
7. **Caps Lock switches the input language.** Ctrl+Caps Lock toggles Caps Lock.
   Caps Lock never turns on by itself. With `language_switch` off, Caps Lock is
   an ordinary key, so Cmd+Caps Lock sends Ctrl+Caps Lock.
8. **Keys from other programs pass through.** Keys and clicks from another
   program, such as the On-Screen Keyboard, a Stream Deck, or an AutoHotkey
   `Send`, reach Windows unchanged, so a macro's Win+Tab opens Task View. A
   software KVM such as Mouse Without Borders or Deskflow sends a Mac keyboard's
   keys the same way. So does remote-control software such as Chrome Remote
   Desktop or VNC. `remap_other_programs` in `[input]` remaps them like typed
   keys.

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
| Cmd+Shift+3                | Screenshot of the screen      | Win+Print Screen              |
| Cmd+Shift+4, Cmd+Shift+5   | Screenshot of an area         | Win+Shift+S                   |
| Ctrl+Cmd+Q                 | Lock screen                   | Locks the PC                  |
| Ctrl+Cmd+F                 | Full screen                   | F11, sent when Cmd comes up   |
| Ctrl+Cmd+Space             | Emoji picker                  | Win+.                         |
| Ctrl+Cmd, tapped alone     | Nothing                       | Win, which opens Start        |
| Cmd+click                  | Open in new tab, multi-select | Ctrl+click                    |

Cmd+Space sends Win+S unless `[launcher] cmd_space` says otherwise. The default,
`auto`, sends Command Palette's shortcut while Command Palette runs, whether
PowerToys started it or not. Without it, `auto` sends PowerToys Run's shortcut
while PowerToys runs with Run on, and Win+S otherwise. Rekey reads both
shortcuts from their settings files and checks the files on the daemon thread
every 2 seconds. When a file sets no shortcut, Rekey uses the launcher's
default: Win+Alt+Space for Command Palette and Alt+Space for PowerToys Run. It
sees a launcher quit at once, through its process handle. A process snapshot
finds one that started within 30 seconds, and Rekey skips the snapshot while
Command Palette runs. `search` always sends Win+S, `powertoys` sends the
PowerToys shortcut even when PowerToys reports the module off, and `custom`
sends the shortcut in `[launcher] custom`. A shortcut the rules never send, such
as Win+G, Win+F11, Ctrl+Esc, or a mouse button, sends Win+S instead, and the log
says so.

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

A switched-off group gives its keys back to Windows. Cmd + one of its keys
reaches Windows as the Windows key + the same keys, with Ctrl, Shift, and Option
as held, as if Rekey weren't running. With `apps_windows` off, Cmd+Space is
Win+Space and Cmd+Q is Win+Q. With `cmd_as_ctrl` off, Cmd+E is Win+E. With
`win_key_chord` off, Ctrl+Cmd+Right is Ctrl+Win+Right, and a Ctrl+Cmd tap does
nothing. The per-app groups are the exception: with `finder_keys` or
`terminal_copy` off, those keys fall back to the other rules. Win+F11 and Win+G
stay blocked either way, and tapping Cmd alone still does nothing. Pausing Rekey
gives back the plain Windows key for every key. Settings says so above the
groups: Cmd+Q becomes Win+Q.

## Games

Easy Anti-Cheat tolerates programs like PowerToys that use a low-level keyboard
hook and synthetic key presses. Rekey uses the same hook for everything, Caps
Lock included, and needs no registry key remap, no admin rights, and no restart.

Games still need care, because Rekey changes what Option does and holds Cmd
back. While a game is in focus, Rekey pauses its shortcuts and passes every key
through unchanged. Caps Lock is the exception: it keeps switching the language,
so chat works in both languages.

Rekey recognizes a game only by its folder. Games from Riot, Battle.net, EA,
Ubisoft, or any other launcher pause Rekey only once the user adds them to
"Excluded apps".

"Pause for games and excluded apps" (`exclusions.enabled`, on by default)
switches all pausing for apps on or off. While it's on, Rekey treats the window
in focus as excluded when any of these hold:

1. Its program lives under a game library folder (`steamapps\common`,
   `Epic Games`, `GOG Games`, or `XboxGames`), and its window covers its
   monitor, full screen or borderless. A launcher or a windowed tool in those
   folders, such as the Epic launcher or Blender from Steam, keeps the
   shortcuts. On by default (`exclusions.game_libraries`).
2. Its program is in "Excluded apps" (`exclusions.apps`), named by file name,
   full path, or folder, with or without a trailing backslash. Entries match
   ignoring letter case and slash direction. A listed app pauses Rekey whatever
   its window size.
3. Its window covers its monitor, when "Pause in any full-screen app"
   (`exclusions.full_screen`) is on. Off by default, because a full-screen
   browser video would count too.

Rekey checks a window's size when the window gets focus. See [Limits](#limits).

The tray icon shows when Rekey is paused, whether by hand or for an excluded
app.

## Architecture

Rekey is one `rekey.exe` that runs in one of three modes.

1. **The daemon** (`rekey.exe`, no arguments) installs the keyboard hook, owns
   the tray icon, and watches the config file. It's the part that's always
   running.
2. **The settings window** (`rekey.exe settings`) is a separate process the
   daemon starts from the tray. It shows a plain HTML page in WebView2 and exits
   when the window closes, which also ends WebView2's browser processes.
3. **The updater** (`rekey.exe update check|install|restart`) is a short-lived
   process the daemon and the settings window start. It's the only part of Rekey
   that uses the network. See [Updates](#updates).

A second `rekey.exe` with no arguments asks the running daemon to open settings,
then exits. A second `rekey.exe settings` brings the open window to the front.

### Crates

| Crate                   | What it holds                                                                                                |
| ----------------------- | ------------------------------------------------------------------------------------------------------------ |
| `crates/rekey-core`     | The key engine and the config. Pure Rust, no Windows calls, no `unsafe`, tested on any platform.             |
| `crates/rekey`          | `rekey.exe`: the hook, key injection, tray, and startup. It opens the settings window from `rekey-settings`. |
| `crates/rekey-settings` | The settings window: one HTML page in WebView2, served from memory.                                          |
| `crates/rekey-update`   | The updater: asks GitHub for the latest release, picks the installer, and checks its SHA-256 and signature.  |
| `crates/rekey-e2e`      | A dev-only program that checks a running Rekey end to end.                                                   |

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
   it presses an unassigned key code (0xE8). Windows then doesn't treat the
   release as a tap that opens the menu bar or the Start menu. The Ctrl+Cmd tap
   is the one Windows key tap sent without it.
3. **Ctrl and Shift go through at once** and are only adjusted when a target
   needs them gone. When a target needs Ctrl or Shift back, the engine presses
   the one the user holds, right or left. When it pressed a left one in place of
   a right one, releasing the right one releases the left one too.
4. **Every key Rekey sends carries a marker**, a fixed value in the event's
   extra information. The hook passes marked events straight through, so Rekey
   never remaps its own output.
5. **A Cmd held from a game or a pause becomes Cmd again.** While paused, Cmd
   reaches Windows as the Windows key. If it's still held when focus returns to
   an ordinary app, the next key releases the Windows key behind the unassigned
   key code. The engine then treats Cmd as Cmd: no Start menu opens, and Cmd+L
   sends Ctrl+L.
6. **Other programs' input passes through.** Windows flags a key or click that a
   program sends with `SendInput` as injected. The hook passes an injected event
   without Rekey's marker straight through, and the engine never counts it as
   held, so another program's Windows key never becomes Cmd. When such a key
   releases a modifier Rekey or the user holds, Windows lets go of it, and the
   engine presses it again for the next key that needs it. When the program
   presses that modifier back, as `AutoHotkey`'s `Send` does, Windows holds it
   again, and the user's release or the end of the Cmd layer lets go of it. The
   engine forgets the program took the key once the user lets go of it. It also
   forgets at the user's next key press or release while no Cmd layer is up and
   the user doesn't hold that key. A modifier the program presses after that
   stays the program's. Another program's key or click, a wheel turn, and an X
   button each keep a Ctrl+Cmd hold from counting as a tap. With
   `remap_other_programs` on, injected events count as typed.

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
   high-polling gaming mice. A click, a wheel turn, or an X button also keeps a
   Ctrl+Cmd hold from counting as a tap that opens Start. The Ctrl+click it
   sends goes out from a thread of its own, so the hook thread keeps answering
   its hooks. Sent from the hook thread, the click could wait on Rekey's own
   mouse hook and get lost.
4. **The language switch** sends the chord set in Windows' "Input language hot
   keys" (`HKCU\Keyboard Layout\Toggle`): Ctrl+Shift or Left Alt+Shift. When no
   hot key is set, or a modifier is down, it asks the window in focus to switch
   with `WM_INPUTLANGCHANGEREQUEST`. That includes a modifier another program
   holds, such as the On-Screen Keyboard's Shift: Windows keeps one state per
   key, so the hot key's own release would let go of the program's key too.
5. **Locking** calls `LockWorkStation`, and minimizing posts `SC_MINIMIZE` to
   the window in focus.
6. **Held keys reset** when the screen unlocks, on resume from sleep, and when a
   keyboard connects or disconnects, as on a KVM switch. They also reset after
   another desktop, such as the Ctrl+Alt+Delete screen or a UAC prompt. The
   engine forgets what it thought was held and releases any modifier it
   injected, so no key sticks when a key's release went somewhere else.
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
11. **Run as administrator** starts Rekey again without it. An elevated daemon
    or settings window asks the desktop's Explorer to start `rekey.exe` with the
    same arguments, then exits before it reads or writes any file. The config
    and logs sit in folders any of the user's programs can change. Explorer
    starts the copy as the signed-in user at normal integrity. An elevated
    package manager such as Chocolatey then starts Rekey for the person at the
    keyboard, even when another account approved the elevation. The call goes
    through the desktop's `IShellDispatch2::ShellExecute`, reached from
    `IShellWindows::FindWindowSW`. A copy from a package, such as the Microsoft
    Store's, starts as `shell:AppsFolder\<package family>!Rekey`, so it keeps
    its package identity. Arguments are quoted the way `CommandLineToArgvW`
    splits them. The copy Explorer starts carries `--relaunched`. When that copy
    is still elevated, as under an elevated Explorer, Rekey shows "Rekey runs as
    a normal app. Start it without Run as administrator." and exits. It does the
    same when Explorer can't take the request, such as with no desktop in the
    session. The copy that asked Explorer holds a named event in the session for
    10 seconds before it exits. The event's name ends in a fixed GUID, so no
    other program holds it by chance. An elevated copy started without
    `--relaunched` meanwhile refuses the same way, so a relaunch that loses the
    marker can't loop. A named instance or a copy with `REKEY_DATA_DIR` refuses
    the same way, since the new copy gets Explorer's environment.
12. **With no standard-user token to switch to, Rekey runs as administrator.**
    Rekey reads its token's elevation type. An elevated token of type
    `TokenElevationTypeDefault` has no unelevated token linked to it: UAC is
    off, it's the built-in Administrator account without Admin Approval Mode, or
    the account signs in elevated with UAC on, as on GitHub's Windows runners.
    LocalSystem's token and a service account's have no linked token either, so
    Rekey also checks the token's user. An elevated token whose user isn't a
    person's account, local, domain, or Microsoft Entra ID, refuses like a
    relaunch that fails. For a person's account, every program the user starts
    runs elevated. The folders any of their programs can change then give an
    elevated Rekey nothing new, and there's no other user to relaunch as. Rekey
    runs as it is, logs it at each start, and shows once per data folder: "Rekey
    runs as administrator because Windows gave it no standard-user token to
    switch to, as happens when User Account Control (UAC) is off. Its keyboard
    hook and settings window have administrator rights too." An
    `elevated-warned` file in the config folder marks the warning as shown. An
    elevated window then hides no keys from the hook, so Rekey doesn't treat it
    as one, and the updater runs too.

### Config

The config is a TOML file at `%APPDATA%\rekey\config.toml`. The daemon creates
it with the defaults on first run and rereads it when the file changes; it
checks the file's modified time every 2 seconds. The settings window edits the
same file, so a change made there applies within 2 seconds, and so does a change
made by hand. A save from the settings window changes only the values it sets,
so comments, key order, and keys from a newer Rekey survive.

Each setting with its default and what it does. The file the daemon creates
holds the same values, without the comments under the first line.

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

[exclusions]
# Pause for games and excluded apps. Off turns every rule below off.
enabled = true
# Full-screen or borderless apps under a game library folder.
game_libraries = true
# Any app whose window covers its monitor.
full_screen = false
# Excluded apps, which pause Rekey whatever their window size: a file name
# such as "cs2.exe", a full path, or a folder.
apps = []

[launcher]
# What Cmd+Space opens: "auto", "search", "powertoys", or "custom". Auto picks
# PowerToys' launcher when it's on, otherwise Windows Search.
cmd_space = "auto"
# The shortcut for "custom", such as Ctrl+Alt+K. The code is a virtual-key code.
# custom = { ctrl = true, alt = true, code = 75 }

[input]
# Remap keys and clicks that other programs send, as from a software KVM such
# as Mouse Without Borders or Deskflow. Off passes them through unchanged.
remap_other_programs = false

[logging]
# Diagnostic logging: what Rekey decides and why, never the keys pressed.
diagnostics = false

[updates]
# Check GitHub for a new release once a day.
enabled = true

[ui]
# The language of the settings window, tray, and message boxes: "system" or a
# language code such as "de" or "pt-BR".
language = "system"
```

Rekey also reads a `[games]` table with `pause_in_game_libraries`,
`pause_in_full_screen`, and `programs`, and the settings window renames it to
`[exclusions]` when it next saves.

Starting with Windows isn't in the config. It's the `rekey` value under
`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, which the settings window
and tray menu switch on and off. The switch reads as off when Task Manager has
disabled the value, and the settings window flags a value that points at another
copy of `rekey.exe`. A Microsoft Store copy starts through its package's startup
task instead, which the same switch turns on and off.

### Tray

The tray icon is the app icon: a violet Cmd symbol with one loop turned into an
arrow. It's a deeper violet on a light taskbar and gray while paused. Its art is
drawn to the pixel grid at 16, 20, 24, 32, 40, and 48 pixels, and Rekey picks
the largest size that fits the taskbar's DPI. High contrast themes color it with
their text color, dimmed while paused. Clicking it opens settings. Its tooltip
is "Rekey", with notes in parentheses when they apply: "paused", "paused for an
excluded app", and "key tracing on", such as "Rekey (paused, key tracing on)".
The tooltip, the menu, and Rekey's message boxes use the settings window's
language. Its menu holds:

1. A grayed "Rekey" header
2. "Install Rekey 0.2.0", "Download Rekey 0.2.0" for the portable ZIP, or
   "Update to 0.2.0: choco upgrade rekey" for a package manager's copy, which
   opens settings, only while a newer release is out
3. Pause (checked while paused by hand)
4. Settings
5. Open config file
6. Start with Windows (checked when on)
7. Quit

The menu is Windows' own popup menu, so it matches the system theme.

### Settings window

The settings window is one HTML page compiled into `rekey.exe`, laid out like
the Windows 11 Settings app. It follows the system's light or dark mode and
opens at 1200 by 800 pixels.

The left pane holds Rekey's icon and name, which open the website, and its
state: running, paused, paused for an excluded app, or not running. Below them
sit a Pause, Resume, or Start Rekey button and three sections:

1. **General**: Start with Windows, Pause for games and excluded apps, Pause in
   game libraries, Pause in any full-screen app, Remap keys from other apps,
   Updates, Language, and Diagnostic logging. Under Updates, a card shows the
   update status, when the last check ran, a "Check for updates" button, and
   "Install" or "Download" while a release is out. A package manager's copy
   shows its update command with a Copy button instead. Under Start with
   Windows, "Turned off in Task Manager's Startup apps. Switch on to start with
   Windows again." or "Points at another copy: `<path>`. Switch on to start this
   one."
2. **Shortcuts**: one switch per group, each with its shortcuts as aligned Mac
   to Windows rows.
3. **Excluded apps**: the list, with add and remove.

On the first start of the default instance, the daemon opens settings on General
with a welcome banner the user can dismiss. It says Rekey lives in the
notification area and how to pin its icon to the taskbar. It also says the
Windows key now works as Cmd, with Ctrl+Cmd+R as the example of a Windows
shortcut and Ctrl+Cmd on its own opening Start. A first start is one with no
config file yet, so a reinstall that kept the old settings doesn't show it. The
banner takes focus once the page shows, so a screen reader reads it. Named
instances never show it.

An "Open config file" link and the version sit at the bottom of the pane. The
version opens its release page on GitHub. In a narrow window, the pane becomes a
top bar with the sections as tabs.

A yellow notice shows while PowerToys Keyboard Manager or an AutoHotkey script
is running: "Turn off PowerToys Keyboard Manager so it doesn't fight Rekey.",
"Quit AutoHotkey so it doesn't fight Rekey.", or, for a compiled script, "Quit
`<name>.exe`, an AutoHotkey script, so it doesn't fight Rekey." Another notice
shows while key tracing is on.

The page talks to Rust through requests to `https://rekey.invalid/api/...`,
which the host answers from memory through WebView2's resource-request event.
The page itself is served the same way, so it has one origin and makes no
network requests. WebView2 keeps its profile in `%LOCALAPPDATA%\rekey\WebView2`.

In a throwaway build measured on 2026-12-19, the window was ready 249 ms after
launch and used about 155 MB of private memory across seven processes while
open. Closing it left no process behind.

#### Languages

The settings page, the tray tooltip and menu, and Rekey's message boxes come in
18 languages. `[ui] language` picks one by code. Its default, `system`, follows
the display languages in Windows' order of preference and falls back to English
when Rekey has none of them. Arabic, Persian, and Hebrew lay the page out right
to left.

English and Russian have been reviewed by a person. Under the Language setting,
every other language shows a note that a machine translated it, with a "Suggest
a correction" link that opens a GitHub issue.

### Updates

Rekey checks GitHub for a new release 2 minutes after it starts, then every hour
until a check succeeds, and once a day after that. The daemon starts
`rekey.exe update check --auto`, which asks
`api.github.com/repos/uvw/rekey/releases/latest` for the latest release,
compares its version with the running one, writes the result to
`%LOCALAPPDATA%\rekey\update.json`, and exits. The daemon reads that file with
the config, every 2 seconds.

`--auto` marks the daily check, which skips:

1. When Updates is off (`[updates] enabled = false`), or when `config.toml`
   exists but can't be read or parsed, so a typo can't turn checks back on.
2. When the last successful check, `lastCheck` in `update.json`, was under 24
   hours ago. A check counts when GitHub answered with a release or with none.
3. For a named instance, a copy with `REKEY_DATA_DIR`, or a debug build.

A plain `rekey.exe update check`, which the settings window's "Check for
updates" button runs, ignores the Updates switch and the 24 hours. Only one
helper runs at a time; a second one exits at once as busy.

The helper never runs as administrator, since it downloads into and runs from
folders any of the user's programs can write.

A Microsoft Store copy never checks or installs, because the Store updates it.
Rekey knows it by its package identity, not by its folder. Settings hides
Updates, and the tray offers no update.

A copy that Chocolatey or Scoop installed is managed. The package installs the
portable ZIP and leaves `rekey.managed` beside `rekey.exe`, holding `chocolatey`
or `scoop`. Rekey ignores a marker with any other content and tells the copy as
it would without one, as below. A managed copy checks and notifies like any
other, but never downloads or runs an installer: `rekey.exe update install`
refuses and records the error. Settings shows the command that updates it,
`choco upgrade rekey` or `scoop update rekey`, with a Copy button in place of
Install. Scoop skips an app while it runs, so for a Scoop copy the card says to
quit Rekey from its tray menu first and start it again afterward. The Chocolatey
package quits Rekey itself and starts it again. Its upgrade stops every user's
copy, since the files are shared, but starts Rekey again only in its own
session, and only if it ran there. The tray item says "Update to 0.2.0: choco
upgrade rekey" and opens settings.

A managed copy offers only a version its package manager has. When GitHub's
latest release is newer than the running copy, the helper asks the package
manager, through the same HTTP client, proxy, and limits:

1. Chocolatey: the community repository's feed,
   `community.chocolatey.org/api/v2/Packages()`, filtered to the latest listed
   `rekey`. Its status must be `Approved`, or `Exempted` for a package a
   moderator exempted from review. The feed leaves out a version waiting for
   moderation, and an unlisted one shows as published in 1900, so neither
   counts. A package fix, such as `1.2.0.20261220`, repackages the same
   `rekey.exe`, so it counts as 1.2.0 and is offered only to a copy older than
   that.
2. Scoop: `bucket/rekey.json` in Scoop's Extras bucket, from
   `raw.githubusercontent.com`, and its `version`.

It offers the older of that version and GitHub's, when it's newer than the
running one. A 404, which is the answer until the package exists, a network
error, or an answer it can't read means no offer, and the log says why. The
check still counts, so the next one comes a day later. No other copy asks either
server.

winget isn't managed. It runs the setup program or the MSI, and both record the
installed version in Add/Remove Programs: the setup program as `DisplayVersion`,
the MSI as its product version. winget reads the installed version from there.
After Rekey updates itself, winget sees the new version and offers no upgrade.

When a newer release is out, the tray tooltip gains a second line, "Update
available: v0.2.0", and the tray menu gains an install item under its header.
Settings shows the same under General. Nothing installs until the user clicks.
Installing runs `rekey.exe update install`, which checks again first. When
nothing newer is out any more, it clears the offer, so a pulled release stops
showing. Otherwise it:

1. Picks the installer that matches this copy. The setup program and the MSI
   record `InstallKind` (`setup` or `msi`) and `InstallDir` under
   `HKCU\Software\Rekey`. When `InstallDir` names `rekey.exe`'s folder, that
   kind's installer downloads. A managed copy stops here. Any other copy is
   portable and gets the release page instead.
2. Downloads it from `github.com/uvw/rekey/releases/download/...`, which
   redirects to GitHub's release asset host.
3. Checks the download's SHA-256 against the release's `checksums.txt`, and its
   minisign signature against the update key compiled into `rekey.exe`. The
   signature's trusted comment must be the file's name, or hold a tab-separated
   `file:<name>` field, as both `minisign -S` and `tauri signer sign` write by
   default. The name carries the version, so an older signed installer can't
   pass as a newer one. Nothing is saved until both checks pass.
4. Starts it silently: `Rekey_<version>_x64-setup.exe /S /RELAUNCH`, or
   `msiexec /i Rekey_<version>_x64.msi /passive /norestart REKEY_RELAUNCH=1`.
   The installer quits Rekey, replaces it, and starts it again. The MSI quits
   Rekey before its InstallValidate step: with Restart Manager off, Windows
   Installer's own files-in-use check spends about a minute on a running
   `rekey.exe`. It also sets `MSIFASTINSTALL`, which skips the System Restore
   point that would take about 10 seconds. The setup program starts the old copy
   again itself when it fails. The MSI runs under a hidden `cmd.exe` waiter,
   because the helper's own `rekey.exe` can't be replaced while it waits. After
   `msiexec` exits, the waiter always runs `rekey.exe update restart`, which
   checks the installed version rather than the exit code. When the new version
   is in place, it records the success and leaves the start to the MSI. When the
   old one is still there, it records the failure and starts Rekey through the
   shell unless it's already running.

The downloaded installer waits in `%TEMP%\rekey-update`. Each check deletes
older ones there, and a successful install empties the folder. The MSI's waiter
and `update restart` keep the installer open until they exit, so for its first
minute the daemon also tries every 2 seconds to empty the folder. It does so
only while no helper runs and no install is pending, and only as the user's own
copy, since every instance shares the folder. A helper locks the folder while it
saves an installer there, and emptying it skips its turn while the lock is held,
so no instance deletes another's download halfway through.

Every request uses HTTPS through Windows' own TLS. The proxy comes from the
`ALL_PROXY`, `HTTPS_PROXY`, or `HTTP_PROXY` environment variable, then from
Windows' proxy setting. A setup script (PAC), a list with one proxy per
protocol, and a proxy that asks for a password don't work.

### Logs

The daemon writes start, stop, config reloads, key resets, hook reinstalls,
crashes, and errors to `%LOCALAPPDATA%\rekey\rekey.log`. The settings window
writes its own `rekey-settings.log` beside it, and the updater writes
`rekey-update.log`. Each keeps one previous file, ending in `.1`. A logger
thread does the writing, so no caller waits on the disk.

"Diagnostic logging" in General (`logging.diagnostics`, off by default) adds a
line for each decision: focus changes and which rule paused Rekey, pause and
resume, key resets and their cause, every command Rekey runs except the language
switch, watchdog checks, config reloads, and once a minute the hook's event
count and slowest callback. Language switches stay out because Caps Lock fires
one on every tap, so their times would show when the user typed in which
language. A line can name a program's file name but never a key, scan code, or
character.

Key events are never logged, except with the environment variable
`REKEY_TRACE=1`, which is for debugging only. The tray tooltip says "key tracing
on" while it is.

### Microsoft Store copy

The Store package runs the same `rekey.exe`, with three differences:

1. **Start with Windows** uses the package's startup task, not the `Run` value.
   Turning it off in Task Manager or Windows Settings can only be undone there.
2. **Data folders.** When `%APPDATA%\rekey` or `%LOCALAPPDATA%\rekey` doesn't
   exist yet, Windows makes it in a private place for a packaged app:
   `%LOCALAPPDATA%\Packages\<family>\LocalCache\Roaming\rekey` or
   `...\LocalCache\Local\rekey`. Uninstalling the package deletes that. When a
   GitHub copy already made the folder, the packaged one reads and writes the
   real files, and they stay after an uninstall. "Open config file" opens
   whichever copy is in use. This was measured with a probe package on Windows
   11 build 26300, not with a Store install.
3. **Updates** come from the Store. The updater does nothing, and settings and
   the tray offer no update. Rekey registers with Windows to restart after an
   update, so the Store can close it, replace it, and start it again.

## Limits

1. **Elevated windows.** Windows doesn't show a normal program's low-level hook
   the keys typed into an elevated (administrator) window, and blocks the keys
   it sends there. In such a window Rekey sees no keys, so they arrive as if
   Rekey weren't running: Cmd acts as the Windows key (a tap opens Start, and
   Cmd+L locks the PC), Option is Alt, and Caps Lock toggles caps. When focus
   leaves the window, Rekey rebuilds which modifiers are held from raw input and
   Windows' key state, and releases any it left down. A key still held from the
   admin window counts as passed through, so it comes up cleanly when its repeat
   turns into a shortcut. A left Ctrl that Windows holds for a held AltGr stays
   down, since raw input reports only the keys the keyboard sends. When Rekey
   itself had pressed a left Ctrl, it can't tell its own from AltGr's and lets
   go of it. AltGr then acts as right Alt until it comes up. Use the Ctrl
   shortcuts in admin windows.
2. **The secure desktop.** The sign-in screen, the lock screen, and UAC prompts
   don't run hooks. Mac shortcuts don't work there.
3. **Hook removal.** Windows drops a low-level hook whose callback takes too
   long, without telling the program. Rekey keeps the callback short, and its
   watchdog reinstalls the hook. Keys typed between the drop and the reinstall
   reach Windows unmapped.
4. **More than one keyboard.** A low-level hook can't tell which keyboard a key
   came from, so every keyboard on the PC gets the Mac mapping. On a laptop, the
   built-in keyboard's Windows key acts as Cmd and stops opening Start.
5. **Narrator.** Narrator's default modifier is Caps Lock, which the language
   switch takes, so Narrator's Caps Lock commands don't work. Switching off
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
8. **Keys from other programs.** Rekey remaps only keys Windows doesn't flag as
   injected, so keys that the On-Screen Keyboard, a Stream Deck, or an
   AutoHotkey `Send` inject pass through unchanged. A software KVM such as Mouse
   Without Borders or Deskflow injects too, as does remote-control software such
   as Chrome Remote Desktop or VNC. A Mac keyboard shared through one gets the
   Mac shortcuts only with `remap_other_programs` on, and then every other
   program's keys get them as well. Windows never sees a held Cmd, so a key
   another program sends while Cmd is down arrives without it.
9. **Input method editors.** Some IMEs give Caps Lock a job of their own, such
   as the Japanese IME's alphanumeric mode. With `language_switch` on, Caps Lock
   switches the input language instead, so those IME functions need it off.
   Right Alt, which Korean keyboards often use as the Han/Eng key, passes
   through untouched.
10. **Virtual keyboards.** Some mouse and macro software, such as Logitech G Hub
    and Razer Synapse, types through a virtual keyboard driver instead of
    `SendInput`. Its keys carry no injected flag and look like a real keyboard's
    in the low-level hook, so Rekey remaps them: G Hub's "Open Task View" sends
    Win+Tab, which arrives as Alt+Tab. Windows names a key's device only in raw
    input, which it makes after every low-level hook has passed the key, and
    Rekey holds Cmd back inside its hook. A button bound to the shortcut with
    Ctrl added works: Ctrl+Win+Tab arrives as Win+Tab.

## Approaches

1. **Stack.** Rust, for a small native exe with no runtime and checked memory
   safety around the Windows calls. The always-running part calls Windows
   directly through Microsoft's `windows-sys` crate.
2. **Settings toolkit.** Three were weighed: WebView2 directly, Slint, and
   Tauri. Tauri was dropped because it keeps a browser engine around and brings
   a JavaScript toolchain. Slint was dropped over its license: the free options
   are GPLv3 or a royalty-free license that needs an attribution badge. WebView2
   directly won: the smallest exe (the engine ships with Windows), memory spent
   only while the window is open, and no license strings.
3. **Caps Lock without the hook.** Windows' `Scancode Map` could turn Caps Lock
   into F13 below every program, with no process running. It needs admin rights
   and a restart, and the hook already works with Easy Anti-Cheat, as PowerToys
   shows.

## Calls made for the first version

These decisions shaped the first version. Each is open to change:

1. Option + a key outside the Option table and outside the character keys stays
   Alt, so Option+Tab and Option+F4 keep their Windows meaning.
2. Cmd+Option + a key without a row sends Ctrl+Alt + that key.
3. Game pausing has one switch. Under it, apps in game library folders pause
   Rekey only while full screen or borderless, excluded apps always pause it,
   and full-screen detection for any app is off by default.
4. Caps Lock keeps switching the language while a game pauses the shortcuts.
5. The config is checked every 2 seconds rather than watched, which also picks
   up edits made by hand.
6. Rekey runs unelevated whenever UAC is on. Started as administrator, it starts
   itself again unelevated through Explorer, or refuses when it can't. With UAC
   off, it runs as administrator and warns once, decided on 2026-12-20. A switch
   to start it elevated at sign-in waits for a safe design. See [Later](#later).
7. Updates notify and install on click, decided on 2026-12-20. The daily check
   shows "Update available" in the tray and settings, and a release installs
   only when the user clicks. The Updates switch turns the daily check off.
   There's no setting to install without asking.

## Later

### Running as administrator at sign-in

A "Run as administrator" switch would need a Task Scheduler task that starts
`rekey.exe` with highest privileges at sign-in. Rekey installs per user, so
`rekey.exe` sits in a folder the user's unelevated programs can write. Any of
them could replace it and get administrator rights at the next sign-in with no
UAC prompt.

A safe version runs a protected copy:

1. Switching it on shows one UAC prompt. The elevated step copies `rekey.exe`
   and `WebView2Loader.dll` into an admin-only folder under `Program Files` and
   creates the task, pointing at that copy.
2. After each update, Rekey shows one UAC prompt to refresh the copy. Until then
   the task keeps starting the old version.
3. Switching it off shows one UAC prompt, which deletes the task and the copy.
