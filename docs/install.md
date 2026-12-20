# Installing Rekey

## Summary

Rekey is portable: a folder with `rekey.exe` and `WebView2Loader.dll`, no
installer, and no admin rights. This page covers installing it, switching over
from PowerToys Keyboard Manager or an AutoHotkey script, starting it with
Windows, updating, and uninstalling.

Rekey needs 64-bit Windows 11, which ships the WebView2 runtime the settings
window uses.

## Install

1. Download `rekey_<version>_x64_portable.zip` from the
   [releases page](https://github.com/uvw/rekey/releases/latest).
2. Unzip it into a folder you'll keep, such as `%LOCALAPPDATA%\Programs\rekey`.
   Keep `rekey.exe` and `WebView2Loader.dll` together; the settings window can't
   open without the DLL.
3. Run `rekey.exe`. The builds aren't signed yet, so SmartScreen warns on first
   launch: select **More info**, then **Run anyway**.

Rekey's icon, a Cmd symbol, appears in the tray. Click it to open settings, or
right-click it for the menu. Running `rekey.exe` again also opens settings.

Rekey keeps its files in two folders:

| Folder                 | Holds                                                   |
| ---------------------- | ------------------------------------------------------- |
| `%APPDATA%\rekey`      | `config.toml`, the settings                             |
| `%LOCALAPPDATA%\rekey` | `rekey.log`, and the settings window's WebView2 profile |

## Switching over from PowerToys Keyboard Manager

Two remappers running at once fight over the same keys. Which one wins can
change after a reboot or a PowerToys update. While Keyboard Manager runs,
Rekey's settings show "Turn off PowerToys Keyboard Manager so it doesn't fight
Rekey." For an AutoHotkey script, the notice names the script's program.

1. Open PowerToys Settings and select **Keyboard Manager**.
2. Turn Keyboard Manager off at the top of the page.

If you keep other remaps in Keyboard Manager, delete only the ones Rekey
replaces instead: the Windows key, Alt, and CapsLock remaps and their shortcuts.
The other PowerToys utilities don't conflict with Rekey.

## Switching over from an AutoHotkey script

1. Stop the script: right-click its tray icon and select **Exit**. A compiled
   script without an icon shows up under its own name in Task Manager's
   **Processes** tab; end it there.
2. Remove its startup entry, so it doesn't come back at sign-in. Open Task
   Manager's **Startup apps** page, select the script, and select **Disable**.
   If it starts from a shortcut in the Startup folder, press Win+R, run
   `shell:startup`, and delete the shortcut.

## Start with Windows

Turn on **Start with Windows** in settings, or check it in the tray menu. Rekey
then starts when you sign in. No admin rights are needed.

The switch writes a `rekey` value under
`HKCU\Software\Microsoft\Windows\CurrentVersion\Run` that holds the path of the
`rekey.exe` you turned it on from. If you move the folder, the switch shows
"Points at another copy" with the old path. Switch it on from the new copy.

Task Manager's **Startup apps** page lists Rekey too. Disabling it there stops
Rekey from starting, and the switch shows "Turned off in Task Manager's Startup
apps." Switching it on in Rekey turns it back on.

### Run as administrator

Rekey can't send keys to a program running as administrator, so by default Cmd
does nothing in those windows. The experimental **Run as administrator** switch
in settings fixes that. Rekey then starts elevated at sign-in through a Task
Scheduler task named `Rekey`, which replaces the `Run` value. Windows shows one
UAC prompt when you switch it on or off, and the change takes effect at your
next sign-in.

Switching it off deletes the task. If Start with Windows is on, Rekey goes back
to the `Run` value.

## Updating

1. Quit Rekey from its tray menu. A second `rekey.exe` started while the first
   runs only opens the first one's settings.
2. Unzip the new version into the same folder and replace both files.
3. Run `rekey.exe`.

Your settings stay in `%APPDATA%\rekey`. Start with Windows keeps working,
because the path hasn't changed. If you unzipped the new version somewhere else,
turn Start with Windows on again in it, then delete the old folder.

## Uninstall

1. Turn off **Run as administrator**, if it's on, and **Start with Windows** in
   settings. Otherwise the startup entry stays behind, pointing at a file that's
   gone.
2. Quit Rekey from its tray menu.
3. Delete the folder that holds `rekey.exe`.
4. Delete `%APPDATA%\rekey` and `%LOCALAPPDATA%\rekey`.

If you deleted the folder before step 1, open Task Manager's **Startup apps**
page and disable Rekey, or delete the `rekey` value under
`HKCU\Software\Microsoft\Windows\CurrentVersion\Run` in Registry Editor. If Run
as administrator was on, delete the task from a terminal running as
administrator:

```powershell
schtasks /delete /tn Rekey /f
```

To go back to PowerToys Keyboard Manager or your AutoHotkey script, turn it on
again once Rekey has quit.
