# Microsoft Store listing

## Summary

The text and answers to paste into Partner Center for Rekey's Store listing.
[Releasing](releasing.md#microsoft-store) covers the account, the package, and
the first submission. Partner Center's limits are in brackets after each field.

The listing is in English only, because the package declares only `en-us`.

## Product

| Field           | Value                                            |
| --------------- | ------------------------------------------------ |
| Name            | Rekey for Mac Keyboards                          |
| Category        | Utilities & tools                                |
| Website         | <https://uvw.github.io/rekey/>                   |
| Support contact | <https://github.com/uvw/rekey/issues>            |
| Questions       | <https://github.com/uvw/rekey/discussions>       |
| Privacy policy  | <https://uvw.github.io/rekey/privacy/>           |
| Pricing         | Free                                             |
| System needs    | Windows 11, x64, a keyboard                      |
| Copyright [200] | Copyright (c) 2026 Max Kostovetski. MIT license. |
| Developed by    | Max Kostovetski                                  |

The privacy policy URL is the site's page for [privacy.md](privacy.md). It
resolves only once GitHub Pages publishes the site, and the Pages workflow stays
off until the repository is public. Publish the site before the first
submission, or certification fails on a dead link.

## Short description

[1,000; the Store may show only the first 270]

```text
Mac shortcuts on Windows. Cmd+C copies, Cmd+Q quits, Option+arrows move by word, and Caps Lock switches the input language, for a Mac keyboard on a PC or a KVM switch shared with a Mac.
```

## Description

[10,000]

```text
Rekey makes a Mac keyboard on Windows work the way it does on a Mac. Cmd+C copies, Cmd+Q quits, Cmd+Tab switches apps, Option+Left moves back a word, and Caps Lock switches the input language.

It's built for one keyboard on a KVM switch shared between a Mac and a Windows PC: when you switch machines, every shortcut stays where your hands expect it. On a PC keyboard, the Windows key acts as Cmd and left Alt as Option.

Windows' own shortcuts stay one chord away: Ctrl+Cmd+key sends Windows key+key, so Ctrl+Cmd+V opens clipboard history and Ctrl+Cmd+arrows snap windows. Tapping Cmd alone does nothing, so the Start menu never opens by accident, and tapping Ctrl+Cmd opens it.

Rekey pauses in full-screen games from Steam, Epic, GOG, and Xbox, and in any app you exclude. Each group of shortcuts has its own switch in settings.

Rekey runs in the notification area. Select its icon to open settings, or right-click it to pause or quit. It needs no driver and no admin rights.

Rekey never stores or sends the keys you press. It collects no telemetry, and this edition makes no network requests of its own.

Questions and ideas: https://github.com/uvw/rekey/discussions
Bug reports: https://github.com/uvw/rekey/issues

Rekey is free and open source under the MIT license. Mac and macOS are trademarks of Apple Inc. Rekey isn't affiliated with Apple or Microsoft.
```

## Product features

[200 each, up to 20]

1. Cmd shortcuts work as on a Mac: Cmd+C, Cmd+V, Cmd+Q, Cmd+Tab, Cmd+Space
2. Option+arrows and Cmd+arrows move by word, line, and document
3. Caps Lock switches the input language; Ctrl+Caps Lock toggles caps
4. Windows key shortcuts stay reachable as Ctrl+Cmd+key, and Ctrl+Cmd opens
   Start
5. Left Option reaches the Birman layouts' typography layer
6. Pauses in full-screen games and in apps you exclude
7. Finder shortcuts in File Explorer, and a Cmd+C that copies in Windows
   Terminal
8. Each group of shortcuts can be switched off
9. No driver, no admin rights, and no keys stored or sent
10. Settings in 18 languages

## Keywords

[up to 7, 40 characters each, 21 words in all]

1. mac keyboard
2. keyboard remapper
3. mac shortcuts
4. kvm switch
5. caps lock language switch
6. cmd key
7. macos keys

## Screenshots

At least 1366 by 768 pixels, up to 10, taken from a test instance:

1. Settings, Shortcuts page, light mode
2. Settings, Shortcuts page, dark mode
3. Settings, General page
4. Settings, Excluded apps with a game added
5. The tray menu

## Age rating

The IARC questionnaire, for an app that isn't a game. Rekey has none of the
content it asks about, so the expected rating is 3+ (Everyone).

| Question                                                     | Answer                                             |
| ------------------------------------------------------------ | -------------------------------------------------- |
| Category                                                     | Utility, productivity, communication, or other app |
| Violence, fear, sexual content, crude humor, or bad language | No                                                 |
| Drugs, alcohol, tobacco, or gambling                         | No                                                 |
| Users can interact or exchange content with each other       | No                                                 |
| Shares the user's location                                   | No                                                 |
| Digital purchases                                            | No                                                 |
| Unrestricted internet access, such as a browser              | No                                                 |

## Notes to the tester

Paste this into **Notes for certification** on the submission page:

```text
Rekey is a keyboard remapper with no main window. It runs in the notification area and changes what keys do in every app.

To test it:
1. Start "Rekey for Mac Keyboards" from Start. On its first start, its settings window opens with a welcome note. Its icon, a violet Cmd symbol, sits in the notification area, possibly under the arrow that shows hidden icons.
2. Select the icon to open settings again. Starting the app from Start again also opens settings.
3. Open Notepad and type a few words. The Windows key acts as the Mac Cmd key:
   - Windows+A selects all, Windows+C copies, Windows+V pastes.
   - Windows+Left and Windows+Right go to the start and end of the line.
   - Alt+Left moves back a word.
   - Tapping the Windows key alone does nothing, so the Start menu doesn't open. Tap Ctrl+Windows key to open it, or select the Start button with the mouse.
   - Ctrl+Windows+R opens the Run dialog.
4. With two input languages installed, Caps Lock switches between them. Ctrl+Caps Lock turns caps on and off.
5. Right-click the icon and select Pause: the Windows key opens Start again. Select Pause again to resume, or Quit to stop Rekey.

Rekey needs runFullTrust because it installs a low-level keyboard hook (SetWindowsHookEx) and sends keys with SendInput, which a sandboxed app can't do. It needs no admin rights and installs no driver. Start with Windows is off until the user turns it on in settings.
```

## Resubmitting

Keep this page in step with the app. When a feature, a setting's name, or the
first launch changes, update the description, the features, and the tester notes
before the next submission.
