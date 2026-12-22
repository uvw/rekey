# Installing Rekey

## Summary

Rekey comes as a setup program, an MSI package, and a portable ZIP from GitHub.
All three install for your account only and need no admin rights. The Microsoft
Store has its own [edition](#microsoft-store-edition). This page covers each
one, switching over from PowerToys Keyboard Manager or an AutoHotkey script,
starting Rekey with Windows, updating, and uninstalling.

Rekey needs 64-bit Windows 11, which ships the WebView2 runtime the settings
window uses.

## Install

Get the files from the
[releases page](https://github.com/uvw/rekey/releases/latest):

| File                               | Use it when                                         |
| ---------------------------------- | --------------------------------------------------- |
| `Rekey_<version>_x64-setup.exe`    | You want the usual install. Start here.             |
| `Rekey_<version>_x64.msi`          | Your tools expect an MSI. It installs the same way. |
| `Rekey_<version>_x64_portable.zip` | You'd rather not install. It runs from any folder.  |

The GitHub downloads aren't code-signed yet, so SmartScreen may show "Windows
protected your PC" on first launch: select **More info**, then **Run anyway**.
The [security policy](security.md#checking-a-download) shows how to check a
download against the release's `checksums.txt`.

### The setup program

1. Run `Rekey_<version>_x64-setup.exe`.
2. Keep the folder it offers, `%LOCALAPPDATA%\Programs\Rekey`, or pick another.
   It adds Rekey to the Start menu and to **Settings** > **Apps** > **Installed
   apps**.
3. On the last page, choose whether to start Rekey now and whether it starts
   with Windows. Both are on for a new install, and you can change Start with
   Windows later in settings.

For a silent install, run `Rekey_<version>_x64-setup.exe /S`. Add `/AUTOSTART`
to turn on Start with Windows, `/RELAUNCH` to start Rekey afterwards, and
`/D=<folder>` last to pick the folder.

### The MSI package

Run `Rekey_<version>_x64.msi`. It installs into the same folder, adds the same
Start menu shortcut, and shows only a progress bar. It starts Rekey after an
interactive install. It has no options: turn on Start with Windows in settings.

For a silent install, run `msiexec /i Rekey_<version>_x64.msi /qn`, and add
`REKEY_RELAUNCH=1` to start Rekey afterwards. To uninstall silently, run
`msiexec /x Rekey_<version>_x64.msi /qn`.

Rekey can come from the setup program or the MSI, not both. Each refuses to
install over the other; uninstall the one you have first.

### The portable ZIP

1. Unzip `Rekey_<version>_x64_portable.zip` into a folder you'll keep.
2. Keep `rekey.exe` and `WebView2Loader.dll` together; the settings window can't
   open without the DLL.
3. Run `rekey.exe`.

The portable copy keeps its settings in the same folders as an installed one.
Neither installer touches them, so moving from the ZIP to an installer keeps
your settings.

### After installing

The first time Rekey starts, it opens its settings with a welcome note: Rekey
lives in the notification area, and the Windows key now works as Cmd. Its icon,
a Cmd symbol, may sit under the arrow next to the clock; drag it onto the
taskbar to keep it in sight. Select it to open settings, or right-click it for
the menu. Running `rekey.exe` again also opens settings.

The docs and settings name keys the Mac way. On a PC keyboard, Cmd is the
Windows key and Option is left Alt: Win+C copies, and Alt+Left moves back a
word. The Windows key's own shortcuts move to Ctrl+Win, so Ctrl+Win+R opens Run.

Rekey keeps its files in two folders. The
[Microsoft Store edition](#microsoft-store-edition) keeps them elsewhere.

| Folder                 | Holds                                                               |
| ---------------------- | ------------------------------------------------------------------- |
| `%APPDATA%\rekey`      | `config.toml`, the settings                                         |
| `%LOCALAPPDATA%\rekey` | The logs, `update.json`, and the settings window's WebView2 profile |

### Microsoft Store edition

The [Microsoft Store edition](https://apps.microsoft.com/detail/9P8N5HWP4BBX) is
listed as Rekey for Mac Keyboards. It's the same Rekey, signed by the Store, so
SmartScreen doesn't warn. It differs from the GitHub downloads in three ways:

1. **Files.** If a GitHub copy left the folders above, the Store edition uses
   them and keeps your settings. Otherwise Windows keeps its files apart, under
   `%LOCALAPPDATA%\Packages\MaxKostovetski.RekeyforMacKeyboards_ze7n70vv5w8nm\LocalCache`:
   `config.toml` in `Roaming\rekey`, and the logs in `Local\rekey`. **Open
   config file** in the tray menu opens the right file.
2. **Start with Windows** turns the app's startup task on and off, not a `Run`
   value. If you turn it off in Task Manager's **Startup apps**, turn it back on
   there.
3. **Updates** come from the Store. Rekey's own update check is off, and
   settings has no **Updates** switch.

Run one copy only. Uninstall a GitHub copy before you install the Store edition,
or both start at sign-in.

## Switching over from PowerToys Keyboard Manager

Two remappers running at once fight over the same keys. Which one wins can
change after a reboot or a PowerToys update. While Keyboard Manager runs,
Rekey's settings show "Turn off PowerToys Keyboard Manager so it doesn't fight
Rekey." For AutoHotkey, it says "Quit AutoHotkey", or names a compiled script's
program.

1. Open PowerToys Settings and select **Keyboard Manager**.
2. Turn Keyboard Manager off at the top of the page.

If you keep other remaps in Keyboard Manager, delete only the ones Rekey
replaces instead: the Windows key, Alt, and Caps Lock remaps and their
shortcuts. The other PowerToys utilities don't conflict with Rekey.

## Switching over from an AutoHotkey script

1. Stop the script: right-click its tray icon and select **Exit**. A compiled
   script without an icon shows up under its own name in Task Manager's
   **Processes** tab; end it there.
2. Remove its startup entry, so it doesn't come back at sign-in. Open Task
   Manager's **Startup apps** page, select the script, and select **Disable**.
   If it starts from a shortcut in the Startup folder, press Win+R, run
   `shell:startup`, and delete the shortcut.

## Start with Windows

Turn on **Start with Windows** in settings, or check it in the tray menu. The
setup program's last page sets it too. Rekey then starts when you sign in. No
admin rights are needed.

The switch writes a `rekey` value under
`HKCU\Software\Microsoft\Windows\CurrentVersion\Run` that holds the path of the
`rekey.exe` you turned it on from. If you move the folder, the switch shows
"Points at another copy" with the old path. Switch it on from the new copy.

Task Manager's **Startup apps** page lists Rekey too. Disabling it there stops
Rekey from starting, and the switch shows "Turned off in Task Manager's Startup
apps." Switching it on in Rekey turns it back on. The Microsoft Store edition
uses its startup task instead, which only Task Manager turns back on.

## Updating

The Microsoft Store updates the Store edition. The rest of this section is about
the GitHub downloads.

Rekey checks GitHub for a new release once a day. When one is out, the tray
icon's tooltip says "Update available: v0.2.0", and the tray menu offers
**Install Rekey 0.2.0**, with the new version. Settings shows the same under
**Updates** in General. Nothing installs until you click. Installing downloads
the setup program or MSI you installed with, checks its checksum and signature,
and runs it silently; Rekey quits and starts again on the new version. For the
portable ZIP, the item says **Download Rekey** and opens the release page
instead.

A copy that Chocolatey or Scoop installed tells you about a new version the same
way, but the package manager updates it. Settings shows the command to run,
`choco upgrade rekey` or `scoop update rekey`, with a **Copy** button instead of
**Install**. Scoop doesn't update an app that's running, so quit Rekey from its
tray menu before `scoop update rekey`, and start it again from the Start menu
afterward. `choco upgrade rekey` stops Rekey for every user signed in to the PC,
then starts it again only for you, and only if it was running. Other users start
it again from the Start menu, or at their next sign-in with Start with Windows
on.

A new version reaches Chocolatey only after its moderators approve it, which can
take days, and Scoop's Extras bucket some hours after the release. So once
GitHub has a new version, such a copy also asks its package manager which
version it has, and tells you only about one it can install. Until then, it
shows nothing.

**Updates** in settings switches the daily check off. **Check for updates**
under it checks right away, even with the switch off, and settings shows when
the last check ran. The check sends GitHub only Rekey's version; the
[security policy](security.md#network) lists what goes over the network.

To update by hand, download the new setup program or MSI, whichever you
installed with, and run it. It keeps the folder the last version went to. It
quits Rekey, replaces the files in the same folder, and keeps your settings and
Start with Windows. The setup program's last page starts Rekey again.

To update the portable ZIP:

1. Quit Rekey from its tray menu. A second `rekey.exe` started while the first
   runs only opens the first one's settings.
2. Unzip the new version into the same folder and replace the files.
3. Run `rekey.exe`.

Start with Windows keeps working, because the path hasn't changed. If you
unzipped the new version somewhere else, turn Start with Windows on again in it,
then delete the old folder.

## Uninstall

### Setup program or MSI

Go to **Settings** > **Apps** > **Installed apps**, open the menu next to Rekey,
and select **Uninstall**. It quits Rekey, deletes it, and removes its Start with
Windows entry.

1. The setup program's uninstaller offers **Also delete my settings and log**,
   which deletes `%APPDATA%\rekey` and `%LOCALAPPDATA%\rekey`. For a silent
   uninstall, run `uninstall.exe /S` from the install folder, and add
   `/DELETEDATA` to delete them too.
2. The MSI keeps your settings and log. Delete those two folders yourself if you
   want them gone.

### Microsoft Store edition

Uninstall it from **Settings** > **Apps** > **Installed apps**, or right-click
it in the Start menu. Windows deletes its settings and logs with it. If it used
the folders a GitHub copy left, they stay: delete `%APPDATA%\rekey` and
`%LOCALAPPDATA%\rekey` yourself.

### Portable ZIP

1. Turn off **Start with Windows** in settings. Otherwise the startup entry
   stays behind, pointing at a file that's gone.
2. Quit Rekey from its tray menu.
3. Delete the folder that holds `rekey.exe`.
4. Delete `%APPDATA%\rekey` and `%LOCALAPPDATA%\rekey`.

If you deleted the folder before step 1, open Task Manager's **Startup apps**
page and disable Rekey, or delete the `rekey` value under
`HKCU\Software\Microsoft\Windows\CurrentVersion\Run` in Registry Editor.

To go back to PowerToys Keyboard Manager or your AutoHotkey script, turn it on
again once Rekey has quit.
