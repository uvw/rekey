## TL;DR

- **Fixed:** Ctrl no longer stays down after the PC wakes from sleep (#23).
- **New:** Cmd+Shift+5 opens the Snipping Tool's screen recorder (#21).
- **New:** the settings window speaks Turkish (#22).
- **Changed:** `full_screen` in `config.toml` is now `pause_full_screen` (#24).

This release fixes a key that could stick after sleep, and brings one more macOS
screenshot shortcut. It also renames one setting to match the settings window.

## What changed

### Shortcuts

1. Cmd+Shift+5 opens the Snipping Tool ready to record the screen, as macOS
   opens its screenshot toolbar. It's part of the `system` group, so switching
   that group off gives the keys back to Windows.
2. If you held Cmd while the PC went to sleep, Ctrl stayed down after it woke,
   and every key you typed became a shortcut. Rekey now lets go of every key it
   pressed when the PC wakes.

### Languages

1. The settings window, the tray menu, and Rekey's messages come in Turkish.
   Rekey picks it when Windows runs in Turkish, or when you choose it under
   **Language**.

## Your config

`full_screen` under `[exclusions]` is now `pause_full_screen`. Rekey still reads
the old name, and the settings window renames it when it next saves. If you
write `config.toml` from a script or your dotfiles, use the new name:

```toml
[exclusions]
pause_full_screen = false
```

The full list of changes follows.
