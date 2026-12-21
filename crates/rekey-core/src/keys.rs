//! Windows virtual-key codes Rekey works with. The values match `VK_*` in the Windows SDK.

pub const BACK: u16 = 0x08;
pub const TAB: u16 = 0x09;
pub const RETURN: u16 = 0x0D;
pub const SHIFT: u16 = 0x10;
pub const CONTROL: u16 = 0x11;
pub const MENU: u16 = 0x12;
pub const CAPITAL: u16 = 0x14;
pub const ESCAPE: u16 = 0x1B;
pub const SPACE: u16 = 0x20;
pub const PRIOR: u16 = 0x21;
pub const NEXT: u16 = 0x22;
pub const END: u16 = 0x23;
pub const HOME: u16 = 0x24;
pub const LEFT: u16 = 0x25;
pub const UP: u16 = 0x26;
pub const RIGHT: u16 = 0x27;
pub const DOWN: u16 = 0x28;
pub const SNAPSHOT: u16 = 0x2C;
pub const INSERT: u16 = 0x2D;
pub const DELETE: u16 = 0x2E;
pub const KEY_3: u16 = 0x33;
pub const KEY_4: u16 = 0x34;
pub const KEY_5: u16 = 0x35;
pub const LWIN: u16 = 0x5B;
pub const RWIN: u16 = 0x5C;
pub const APPS: u16 = 0x5D;
pub const DIVIDE: u16 = 0x6F;
pub const F4: u16 = 0x73;
pub const F11: u16 = 0x7A;
pub const NUMLOCK: u16 = 0x90;
pub const LSHIFT: u16 = 0xA0;
pub const RSHIFT: u16 = 0xA1;
pub const LCONTROL: u16 = 0xA2;
pub const RCONTROL: u16 = 0xA3;
pub const LMENU: u16 = 0xA4;
pub const RMENU: u16 = 0xA5;
/// `;:` on a US layout.
pub const OEM_1: u16 = 0xBA;
pub const OEM_PERIOD: u16 = 0xBE;
/// `` `~ `` on a US layout.
pub const OEM_3: u16 = 0xC0;
/// `[{` on a US layout.
pub const OEM_4: u16 = 0xDB;
/// `]}` on a US layout.
pub const OEM_6: u16 = 0xDD;
pub const OEM_8: u16 = 0xDF;
pub const OEM_102: u16 = 0xE2;
/// Unassigned in Windows. Tapped so that releasing Alt or Win doesn't count as a lone tap,
/// which would open the menu bar or the Start menu.
pub const DUMMY: u16 = 0xE8;

/// The scan code Windows gives the left Ctrl press it generates for right Alt on layouts with
/// `AltGr`. It isn't a key the user pressed.
pub const ALTGR_FAKE_CTRL_SCAN: u16 = 0x21D;

/// The virtual-key code of an uppercase ASCII letter.
pub const fn letter(c: char) -> u16 {
    c as u16
}

/// Keys that type a character: digits, letters, punctuation, and Space.
pub fn is_character_key(vk: u16) -> bool {
    matches!(vk, SPACE | 0x30..=0x39 | 0x41..=0x5A | OEM_1..=OEM_3 | OEM_4..=OEM_8 | OEM_102)
}

/// Keys whose events need the extended-key flag when injected.
pub fn is_extended(vk: u16) -> bool {
    matches!(
        vk,
        PRIOR
            | NEXT
            | END
            | HOME
            | LEFT
            | UP
            | RIGHT
            | DOWN
            | SNAPSHOT
            | INSERT
            | DELETE
            | LWIN
            | RWIN
            | APPS
            | DIVIDE
            | NUMLOCK
            | RCONTROL
            | RMENU
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn character_keys() {
        for vk in [
            SPACE,
            letter('A'),
            letter('Z'),
            0x30,
            0x39,
            OEM_1,
            OEM_3,
            OEM_4,
            OEM_8,
        ] {
            assert!(is_character_key(vk), "{vk:#x}");
        }
        for vk in [TAB, RETURN, LEFT, F4, LMENU, CAPITAL, ESCAPE, BACK] {
            assert!(!is_character_key(vk), "{vk:#x}");
        }
    }

    #[test]
    fn extended_keys() {
        assert!(is_extended(LEFT) && is_extended(RMENU) && is_extended(LWIN));
        assert!(!is_extended(letter('C')) && !is_extended(LMENU) && !is_extended(LCONTROL));
    }
}
