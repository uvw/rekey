# Microsoft Store submission

## Summary

This page lists every value to enter in Partner Center for Rekey's Microsoft
Store submission, in the order Partner Center asks for them. The listing is
"Rekey for Mac Keyboards", Store ID `9P8N5HWP4BBX`.
[Releasing](releasing.md#microsoft-store) covers the account, the product
identity, and the package build.

Partner Center's limits are in brackets after each field, as Microsoft Learn
gives them or the live form shows them. Each section links the Learn page it
follows. The package declares the app's 18 languages, and the listing is in
English only.

Start the submission under `Apps and games`, Rekey for Mac Keyboards,
`Start your submission`. Partner Center saves each page as you go.

## Pricing and availability

Source: [Set app pricing and availability][price-and-availability].

| Field                    | Value                                                                    |
| ------------------------ | ------------------------------------------------------------------------ |
| Markets                  | All possible markets, the default. Leave future markets checked.         |
| Audience                 | Public audience, the default                                             |
| Discoverability          | Make this product available and discoverable in the Microsoft Store      |
| Schedule                 | Release: as soon as possible. Stop acquisition: never. Both are defaults |
| Base price               | Free                                                                     |
| Free trial               | No free trial                                                            |
| Sale pricing             | None                                                                     |
| Organizational licensing | Leave the defaults                                                       |

A submission set to Public audience can never move to Private audience. You
choose the release moment under [Submission options](#submission-options), not
here.

## Properties

Source: [Enter app properties][enter-app-properties].

### Category

| Field              | Value             |
| ------------------ | ----------------- |
| Category           | Utilities + tools |
| Subcategory        | None              |
| Secondary category | Productivity      |

Utilities + tools has only Backup + manage and File managers as subcategories,
and neither fits.

### Privacy policy

1. Does this product access, collect, or transmit any personal information?
   **Yes.** Rekey reads every key press to remap it, though it stores and sends
   none. Store Policy 10.5.1 requires a privacy policy from every Win32 and
   Desktop Bridge product anyway.
2. Privacy policy URL: `https://uvw.github.io/rekey/privacy/`

### Website and support

| Field                | Value                                 |
| -------------------- | ------------------------------------- |
| Website              | `https://uvw.github.io/rekey/`        |
| Support contact info | `https://github.com/uvw/rekey/issues` |
| Contact details      | Leave empty; optional for individuals |
| Display mode         | Leave every box unchecked             |

### Product declarations

| Declaration                                                                                       | Value     |
| ------------------------------------------------------------------------------------------------- | --------- |
| This product allows users to make purchases, but does not use the Microsoft Store commerce system | Unchecked |
| This product has been tested to meet accessibility guidelines                                     | Unchecked |
| Customers can install this product to alternate drives or removable storage                       | Checked   |
| Windows can include this product's data in automatic backups to OneDrive                          | Checked   |
| This product supports pen and ink input                                                           | Unchecked |
| This product incorporates generative AI features                                                  | Unchecked |

Check the accessibility declaration only after testing the settings window with
Accessibility Insights for Windows. The two checked boxes are Partner Center's
defaults.

### System requirements

Under **Minimum hardware**, check **Keyboard** and nothing else. Leave
**Recommended hardware** empty. A device without a keyboard can still install
Rekey; it just can't rate or review it.

## Age ratings

Source: [Age ratings][age-ratings].

Learn doesn't list the IARC questionnaire's categories or questions, so the
wording below may differ from the live form. Rekey has none of the content the
questionnaire asks about. Expect the lowest rating everywhere, such as Everyone,
PEGI 3, and USK 0.

| Question                                                     | Answer                                          |
| ------------------------------------------------------------ | ----------------------------------------------- |
| Category                                                     | The one for utility, productivity, or other app |
| Violence, fear, sexual content, crude humor, or bad language | No                                              |
| Drugs, alcohol, tobacco, or gambling                         | No                                              |
| Users can interact or exchange content with each other       | No                                              |
| Shares the user's location                                   | No                                              |
| Shares personal information with third parties               | No                                              |
| Digital purchases                                            | No                                              |
| Unrestricted internet access, such as a browser              | No                                              |

Select **Save and generate**. Partner Center shares the publisher display name
and the account's email address with IARC, which emails the rating certificate
once the app is published.

## Packages

Source: [Upload app packages][upload-app-packages].

1. Upload `Rekey_<version>_x64.msix`, unsigned, from the `msix` artifact of the
   release workflow's run for that version. The Store signs it. Get it with:

   ```sh
   gh run download <run id> -R uvw/rekey -n msix
   ```

2. Partner Center reads the architecture (x64) and the device family from the
   package. Its version ends in `.0`, which the Store requires.
3. The package's 18 languages come from `installer/msix/AppxManifest.xml`, with
   `en-us` as the default. The Store page lists them as the app's languages. A
   test in `crates/rekey-settings/src/i18n.rs` keeps them in step with the app's
   translations.
4. Device family availability: **Windows 10/11 Desktop** is checked and the
   others can't be. The package's minimum version, 10.0.22000.0, keeps it to
   Windows 11.
5. Uncheck **Let Microsoft decide whether to make the app available to any
   future device families**. Rekey needs a desktop and a low-level keyboard
   hook, which a future device family may not have.

Gradual rollout and mandatory updates appear only for updates, not for a first
submission.

## Store listings

Source: [Create Store listings][add-and-edit-store-listing-info]. Uploading the
package adds a listing for each of its 18 languages, and each one left there
needs its own description and screenshots. Under **Add/remove languages**,
remove every language except English (United States), select **Save**, and fill
in that listing. Removing a listing leaves the package's languages as they are.

### Product name

Rekey for Mac Keyboards, from the list of reserved names.

### Description

[10,000; plain text with no HTML or URLs] 1,498 characters:

```text
Rekey makes a Mac keyboard on Windows work the way it does on a Mac. Cmd+C copies, Cmd+Q quits, Cmd+Tab switches apps, Option+Left moves back a word, and Caps Lock switches the input language.

It's built for one keyboard on a KVM switch shared between a Mac and a Windows PC: when you switch machines, every shortcut stays where your hands expect it. On a PC keyboard, the Windows key acts as Cmd and left Alt as Option.

Windows' own shortcuts stay one chord away: Ctrl+Cmd+key sends Windows key+key, so Ctrl+Cmd+V opens clipboard history and Ctrl+Cmd+arrows snap windows. Tapping Cmd alone does nothing, so the Start menu never opens by accident, and tapping Ctrl+Cmd opens it.

Rekey pauses in full-screen games from Steam, Epic, GOG, and Xbox, and in any app you exclude. Each group of shortcuts has its own switch in settings.

Rekey runs in the notification area. Select its icon to open settings, or right-click it to pause or quit. It needs no driver and no admin rights. Windows doesn't let a normal app remap keys inside an administrator window, so the shortcuts pause there.

Rekey never stores or sends the keys you press. It collects no telemetry, and this edition makes no network requests of its own. The Microsoft Store keeps it up to date.

Questions, ideas, and bug reports are welcome on Rekey's GitHub page, linked from its website.

Rekey is free and open source under the MIT license. Mac and macOS are trademarks of Apple Inc. Rekey isn't affiliated with Apple or Microsoft.
```

### What's new in this version

[1,500] Leave it empty for the first submission, as Learn advises. From the
second one on, summarize that version's release notes in `docs/release-notes/`.

### Product features

[200 each, up to 20; no bullets of your own] One per box, 43 to 78 characters
each:

1. Cmd shortcuts work as on a Mac: Cmd+C, Cmd+V, Cmd+Q, Cmd+Tab, and Cmd+Space
2. Option+arrows and Cmd+arrows move by word, line, and document
3. Caps Lock switches the input language; Ctrl+Caps Lock toggles caps
4. Windows key shortcuts stay reachable as Ctrl+Cmd+key, and Ctrl+Cmd opens
   Start
5. Cmd+Shift+3 and Cmd+Shift+4 take screenshots, and Ctrl+Cmd+Q locks the PC
6. Left Option reaches the Birman layouts' typography layer
7. Pauses in full-screen games and in apps you exclude
8. Finder shortcuts in File Explorer, and a Cmd+C that copies in Windows
   Terminal
9. Each group of shortcuts can be switched off
10. No driver, no admin rights, and no keys stored or sent
11. Settings in 18 languages, in light and dark

### Screenshots

[Up to 10 for desktop; PNG, 1366 by 768 pixels or larger, up to 3840 by 2160,
under 50 MB each; captions 200 characters each] Learn recommends at least four.

Upload these eight, 1920 by 1080 each, in this order. Each shows the settings
window's page at 150% scale, as the Store edition draws it: running, version
1.0.0, and no Updates card.

| File                     | Caption                                                     |
| ------------------------ | ----------------------------------------------------------- |
| `01-shortcuts-light.png` | Each group of Mac shortcuts has its own switch.             |
| `02-keys-light.png`      | Open a group to see each key and what it sends.             |
| `03-general-light.png`   | Start with Windows, pause in games, and pick your language. |
| `04-apps-light.png`      | Rekey pauses in the apps and games you exclude.             |
| `05-shortcuts-dark.png`  | Settings follow your Windows dark mode.                     |
| `06-keys-dark.png`       | Cmd+C copies, and Cmd+arrows move by line, as on a Mac.     |
| `07-general-dark.png`    | Rekey needs no driver and no admin rights.                  |
| `08-apps-dark.png`       | Add a file name, a full path, or a folder.                  |

To make them again after the settings window changes, start only the settings
window as a named instance with a scratch data folder. Set
`REKEY_SETTINGS_DEVTOOLS=1` and
`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=<port>`. Over the
Chrome DevTools Protocol, set the viewport to 1280 by 720 at a device scale
factor of 1.5, and emulate `prefers-color-scheme` for light and dark. With no
daemon, the page says Rekey isn't running. Make each `/api/` response that
carries `daemon` say `running`, and `update.store` say `true`, before the page
reads it. Close the window when you're done.

### Store logos

Source: [Screenshots and images][screenshots-and-images].

1. **1:1 App tile icon, 300 by 300 pixels:** upload `app-tile-icon-300.png`, the
   violet Cmd symbol on a transparent background, drawn from
   `assets/icon/app-256.svg`. Learn strongly recommends it. Without it, the
   Store shows the package's 50 by 50 `StoreLogo.png`.
2. **2:3 Poster art and 1:1 Box art:** leave them empty. Learn says neither
   applies to apps.
3. **16:9 Super hero art:** optional. Leave it empty for now.

The package's own logos come from `installer/msix/Assets`, which
`assets/icon/build.mjs` draws. `Square44x44Logo`, `Square150x150Logo`,
`Wide310x150Logo`, and `StoreLogo` each come at scales 100, 125, 150, 200,
and 400. `Square44x44Logo` also comes at target sizes 16 to 256 pixels, plated,
unplated, and light unplated, for the taskbar and Start. `installer/build.ps1`
indexes them into `resources.pri`. The largest file is under 10 KB, well under
the App Certification Kit's 200 KB limit.

### Trailers

None.

### Supplemental fields

| Field                         | Value                                                            |
| ----------------------------- | ---------------------------------------------------------------- |
| Short title [50]              | Rekey                                                            |
| Sort title [255]              | Empty                                                            |
| Voice title [255]             | Empty                                                            |
| Short description [1,000]     | The text below                                                   |
| Keywords                      | The seven below                                                  |
| Copyright and trademark [200] | Copyright (c) 2026 Max Kostovetski. MIT license. (48 characters) |
| Additional license terms      | `https://github.com/uvw/rekey/blob/main/LICENSE`                 |
| Developed by [255]            | Max Kostovetski                                                  |

Short description [1,000; keep it under 270] 185 characters:

```text
Mac shortcuts on Windows. Cmd+C copies, Cmd+Q quits, Option+arrows move by word, and Caps Lock switches the input language, for a Mac keyboard on a PC or a KVM switch shared with a Mac.
```

Learn also describes text fields for additional system requirements. The live
form has none.

Keywords [up to 7, 40 characters each, 21 words in all] 16 words. Store Policy
10.1.3 rules out other products' titles, so none names macOS.

1. mac keyboard
2. keyboard remapper
3. mac shortcuts
4. kvm switch
5. caps lock language switch
6. cmd key
7. keyboard shortcuts

## Submission options

Source: [Manage submission options][manage-submission-options].

### Publishing hold options

Choose **Don't publish this submission until I select Publish now**. Once the
app passes certification, select **Publish now** at the moment you choose.

### Notes for certification

[6,000] These go on the **Additional Testing Information** page, in its
description field. Paste this, then select **Save description**:

```text
Rekey is a keyboard remapper for people who use a Mac keyboard, or Mac habits, on Windows 11. It has no main window: it runs in the notification area and changes what shortcuts do in every app until the user pauses or quits it.

How to test it. A PC keyboard works: the Windows key acts as the Mac Cmd key.
1. Start "Rekey for Mac Keyboards" from Start. The first start opens its settings window with a welcome note that says what changed. Its icon, a violet Cmd symbol, appears in the notification area, possibly under the arrow that shows hidden icons.
2. Open Notepad and type a few words. Press Windows+A to select all, Windows+C to copy, and Windows+V to paste. They act as Ctrl+A, Ctrl+C, and Ctrl+V.
3. Windows+Left and Windows+Right go to the start and end of the line. Alt+Left moves back a word.
4. Tapping the Windows key alone does nothing, so Start doesn't open by accident. Tap Ctrl+Windows to open Start. Ctrl+Windows+R opens the Run dialog.
5. With two input languages installed, Caps Lock switches between them. Ctrl+Caps Lock turns caps on and off.
6. Right-click the icon and select Pause: the Windows key acts normally again. Select Resume, or Quit to stop Rekey. Selecting the icon, or starting the app again from Start, opens settings, where each group of shortcuts has its own switch.

Capabilities. The package declares runFullTrust and no other restricted capability. Rekey reads keys with a low-level keyboard hook (SetWindowsHookEx with WH_KEYBOARD_LL) and sends the remapped keys with SendInput, which an app container can't do. It runs as the signed-in user, asks for no admin rights, and installs no driver or service.

Updates. This edition never updates itself: it makes no update check or download, and its settings have no Updates switch. The Store delivers every update. The App Certification Kit's optional Blocked executables test finds references to cmd.exe in rekey.exe. They belong to the updater of the edition downloaded from GitHub and to the Rust standard library, and neither starts cmd.exe in this package. Rekey opens links and its config file with ShellExecute when the user selects them.

Privacy. Rekey reads each key only to decide what to send instead. It never stores or sends keys, collects no telemetry, and this edition makes no network requests. Privacy policy: https://uvw.github.io/rekey/privacy/

Start with Windows. It's off until the user turns it on in settings. It uses the package's startup task (windows.startupTask, TaskId RekeyStartup, Enabled="false"), so it shows in Task Manager's Startup apps, where the user can turn it off again.

Rekey for Mac Keyboards is the Store name of Rekey, an open-source project: https://github.com/uvw/rekey
```

### Restricted capabilities

Partner Center asks why the package declares `runFullTrust`. Paste this:

```text
Rekey is a keyboard remapper. It installs a low-level keyboard hook (SetWindowsHookEx with WH_KEYBOARD_LL) to see each key press in every app, and sends the remapped keys with SendInput. Neither works from an app container, so Rekey is a full-trust desktop app. It runs as the signed-in user with no admin rights, installs no driver or service, and never stores or sends the keys it sees.
```

The approval can add time to the first certification. Later submissions don't
repeat it unless the package declares a new capability.

### Submission notification audience

Leave the default.

## What only you can do

1. **Submit.** Select **Submit to the Store** once every section says Complete.
   Certification usually takes a few days.
2. **IARC.** The rating certificate arrives by email at the account's contact
   address. Nothing needs an answer unless you appeal the rating, through the
   link in that email.
3. **Publish.** After certification passes, select **Publish now**.
4. **Tax and payout:** not needed. Rekey is free with no add-ons or ads, and
   Partner Center needs a payout account and tax forms only to sell ([Manage
   your account][manage-account-settings-and-profile]).
5. **Automation:** after the first submission, set up the Microsoft Entra
   application and `STORE_PRODUCT_ID`, as
   [Releasing](releasing.md#microsoft-store) describes, so later releases reach
   the Store on their own.

## Before each submission

1. The `Windows App Certification Kit` job in `.github/workflows/admin.yml` runs
   the kit on the Store package, through `installer/wack.ps1`, for every pull
   request that changes the package. Run it by hand from the Actions tab before
   a release that changes `rekey.exe`. Its `wack-report` artifact holds the full
   report. The optional Blocked executables test reports the references to
   cmd.exe that the notes for certification explain; every required test passes.
2. Keep this page in step with the app. When a feature, a setting's name, or the
   first launch changes, update the description, the features, the screenshots,
   and the notes for certification.

[price-and-availability]:
  https://learn.microsoft.com/windows/apps/publish/publish-your-app/msix/price-and-availability
[enter-app-properties]:
  https://learn.microsoft.com/windows/apps/publish/publish-your-app/msix/enter-app-properties
[age-ratings]:
  https://learn.microsoft.com/windows/apps/publish/publish-your-app/msix/age-ratings
[upload-app-packages]:
  https://learn.microsoft.com/windows/apps/publish/publish-your-app/msix/upload-app-packages
[add-and-edit-store-listing-info]:
  https://learn.microsoft.com/windows/apps/publish/publish-your-app/msix/add-and-edit-store-listing-info
[screenshots-and-images]:
  https://learn.microsoft.com/windows/apps/publish/publish-your-app/msix/screenshots-and-images
[manage-submission-options]:
  https://learn.microsoft.com/windows/apps/publish/publish-your-app/msix/manage-submission-options
[manage-account-settings-and-profile]:
  https://learn.microsoft.com/partner-center/marketplace-offers/manage-account-settings-and-profile
