# One keyboard for a Mac and a PC with a KVM switch

A KVM switch moves your keyboard between computers but doesn't change what the
keys mean. Cmd+C copies on the Mac and does something else on the PC. You can
fix that in the keyboard, in the switch, or in Windows. Windows is usually the
right place, because only the PC needs to change.

## Why shortcuts break when you switch

The keyboard sends the same key codes to both computers. macOS reads one of them
as Cmd, and Windows reads the same one as the Windows key. The switch passes the
codes along, so each system runs its own shortcut.

A PC keyboard has the opposite problem: its Windows key becomes Cmd on the Mac,
but Alt sits where your thumb expects Cmd.

## Where to fix it

### In the keyboard

Some keyboards have a Mac/Windows switch or key layers you can program. On
Keychron keyboards, [the switch][keychron-keymap] changes the order of the keys
beside the Spacebar and the function row. It doesn't make Cmd+C copy on Windows,
and you'd flip it every time you change computers.

With QMK firmware you can program a Windows layer that has Ctrl beside the
Spacebar. QMK can also [guess the computer's system][qmk-os] and pick the layer.
Its docs warn that the guess can be wrong, and that some KVM switches need an
extra setting.

### In the KVM switch

Some switches translate keys. ATEN's CS1922M, for example, lets [a PC keyboard
act as a Mac keyboard][aten] on the ports you choose. That helps a PC keyboard
on a Mac. For a Mac keyboard on a PC, look in the manual for "keyboard
emulation" or "key mapping" before you rely on it.

### In Windows

A remapping tool on the PC leaves the Mac, the keyboard, and the switch alone.
It works with any switch, and nothing needs changing when you switch over.
[Use a Mac keyboard on Windows 11](mac-keyboard-on-windows.md) compares the
options, from one remapped key to the whole Mac set.

PowerToys and Rekey don't work on the PC's sign-in screen, so keys act there as
on any PC.

## What to watch for

### Keys that stick after switching

If you switch while holding a key, the first computer may never see you let go.
It then acts as if the key is still down: letters run shortcuts, or clicks act
like Ctrl+clicks.

1. Let go of every key before you switch.
2. If a key sticks, tap it on the computer that has the problem. Try Cmd, Ctrl,
   Option, and Shift in turn.
3. If your switch has a button, use it instead of a hot key. You then hold no
   keys while switching.

### Hot keys that clash

Many switches change computers when you press a key twice, often Scroll Lock.
Apple's keyboards [may not have that key][apple-keys]. Some switches offer
others: TRENDnet's TK-423K lets you [pick Caps Lock, Esc, F12, or Num
Lock][trendnet], and Level1Techs switches can [use left or right Ctrl][level1].
Avoid Caps Lock if you switch languages with it, and Ctrl if you use it in a
terminal.

### Languages and layouts

Each computer remembers its own input language. After a switch, the PC may still
be in the language you left it in, whatever the Mac uses. Install the same
layouts on both, in the same order, so one key press does the same thing on
each.

## How Rekey handles it

Rekey is a free, open source app for the PC side. It gives a Mac keyboard on
Windows its Mac shortcuts, and the Mac needs nothing.

1. **Keys reset when the keyboard reconnects.** Most KVM switches disconnect the
   keyboard when they change computers. Rekey notices, forgets which keys were
   held, and releases any it held down itself. If yours keeps the keyboard
   connected, let go of every key before you switch.
2. **Caps Lock switches the language**, as it can on a Mac. Ctrl+Caps Lock turns
   capitals on.
3. **Both Windows keys are Cmd.** A PC keyboard on the same switch works too,
   with the Windows key as Cmd and left Alt as Option.

It needs Windows 11 on x64, and its shortcuts pause in windows that run as
administrator. The downloads aren't code-signed yet, so Windows may warn about
them. [Set up Rekey](mac-keyboard-on-windows.md#set-up-rekey) has the steps.

## Sharing a keyboard over the network

[Deskflow](https://github.com/deskflow/deskflow) shares one keyboard between a
Mac and a PC in software, with no KVM switch. Windows then sees your key presses
as another program's input, which Rekey leaves alone by default. Install Rekey
on the PC that receives the keys, and turn on **Remap keys from other apps** in
its settings. Keys from every other program are then remapped too, including
macros.

[keychron-keymap]:
  https://github.com/qmk/qmk_firmware/blob/master/keyboards/keychron/q1v2/ansi/keymaps/default/keymap.c
[qmk-os]: https://docs.qmk.fm/features/os_detection
[aten]: https://www.manualslib.com/manual/1345414/Aten-Cs1922m.html?page=36
[apple-keys]: https://support.apple.com/en-us/102221
[trendnet]:
  https://downloads.trendnet.com/TK-423K_v1_2/manuals/TK-403KR_TK-423K_General_Quick_Reference_Guide.pdf
[level1]:
  https://forum.level1techs.com/t/official-l1techs-products-hotkey-lists/204530
