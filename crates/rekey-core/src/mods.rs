//! Modifier sets: the physical modifier keys held, and the modifier kinds a target needs.

use crate::keys;
use std::ops::BitOr;

/// A set of physical modifier keys, telling left from right.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModKeys(u8);

impl ModKeys {
    pub const NONE: Self = Self(0);
    pub const LCTRL: Self = Self(1);
    pub const RCTRL: Self = Self(1 << 1);
    pub const LSHIFT: Self = Self(1 << 2);
    pub const RSHIFT: Self = Self(1 << 3);
    pub const LALT: Self = Self(1 << 4);
    pub const RALT: Self = Self(1 << 5);
    pub const LWIN: Self = Self(1 << 6);
    pub const RWIN: Self = Self(1 << 7);

    pub const CTRL: Self = Self(Self::LCTRL.0 | Self::RCTRL.0);
    pub const SHIFT: Self = Self(Self::LSHIFT.0 | Self::RSHIFT.0);
    pub const WIN: Self = Self(Self::LWIN.0 | Self::RWIN.0);
    /// Keys whose lone tap opens the menu bar or the Start menu.
    pub const MENU: Self = Self(Self::LALT.0 | Self::RALT.0 | Self::WIN.0);
    pub const ANY: Self = Self(u8::MAX);

    /// Every key in the set, in the order their releases go out.
    const ALL: [(Self, u16); 8] = [
        (Self::LSHIFT, keys::LSHIFT),
        (Self::RSHIFT, keys::RSHIFT),
        (Self::LCTRL, keys::LCONTROL),
        (Self::RCTRL, keys::RCONTROL),
        (Self::LALT, keys::LMENU),
        (Self::RALT, keys::RMENU),
        (Self::LWIN, keys::LWIN),
        (Self::RWIN, keys::RWIN),
    ];

    /// The modifier key a virtual-key code names, if it names one.
    pub fn from_vk(vk: u16) -> Option<Self> {
        Self::ALL
            .iter()
            .find(|(_, code)| *code == vk)
            .map(|(key, _)| *key)
    }

    /// The set as a bitfield, for storing in an atomic.
    pub const fn bits(self) -> u8 {
        self.0
    }

    pub const fn from_bits(bits: u8) -> Self {
        Self(bits)
    }

    pub fn vk(self) -> u16 {
        Self::ALL
            .iter()
            .find(|(key, _)| *key == self)
            .map_or(0, |(_, code)| *code)
    }

    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    pub const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn insert(&mut self, other: Self) {
        self.0 |= other.0;
    }

    pub fn remove(&mut self, other: Self) {
        self.0 &= !other.0;
    }

    #[must_use]
    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// The single keys in the set.
    pub fn iter(self) -> impl Iterator<Item = Self> {
        Self::ALL
            .into_iter()
            .map(|(key, _)| key)
            .filter(move |key| self.contains(*key))
    }

    /// The modifier kinds these keys produce.
    pub fn kinds(self) -> Mods {
        let mut mods = Mods::NONE;
        for (keys, kind) in [
            (Self::CTRL, Mods::CTRL),
            (Self::SHIFT, Mods::SHIFT),
            (Self::LALT, Mods::ALT),
            (Self::RALT, Mods::ALTGR),
            (Self::WIN, Mods::WIN),
        ] {
            if self.intersects(keys) {
                mods = mods | kind;
            }
        }
        mods
    }
}

impl BitOr for ModKeys {
    type Output = Self;
    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// The modifier kinds a target chord needs Windows to see held.
///
/// Alt is left Alt and `AltGr` is right Alt, because the Birman layouts give right Alt a
/// meaning of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods(u8);

impl Mods {
    pub const NONE: Self = Self(0);
    pub const CTRL: Self = Self(1);
    pub const SHIFT: Self = Self(1 << 1);
    pub const ALT: Self = Self(1 << 2);
    pub const ALTGR: Self = Self(1 << 3);
    pub const WIN: Self = Self(1 << 4);

    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// `kind` when `on`, otherwise nothing.
    pub const fn when(on: bool, kind: Self) -> Self {
        if on { kind } else { Self::NONE }
    }

    /// The modifier keys that produce each kind, and the key pressed to add it.
    pub(crate) const KINDS: [(Self, ModKeys, ModKeys); 5] = [
        (Self::CTRL, ModKeys::CTRL, ModKeys::LCTRL),
        (Self::SHIFT, ModKeys::SHIFT, ModKeys::LSHIFT),
        (Self::ALT, ModKeys::LALT, ModKeys::LALT),
        (Self::ALTGR, ModKeys::RALT, ModKeys::RALT),
        (Self::WIN, ModKeys::WIN, ModKeys::LWIN),
    ];
}

impl BitOr for Mods {
    type Output = Self;
    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_map_to_codes_and_back() {
        for key in ModKeys::ALL.map(|(key, _)| key) {
            assert_eq!(ModKeys::from_vk(key.vk()), Some(key));
        }
        assert_eq!(ModKeys::from_vk(keys::letter('C')), None);
        assert_eq!(ModKeys::from_vk(keys::SHIFT), None);
    }

    #[test]
    fn kinds_of_keys() {
        assert_eq!(
            (ModKeys::RCTRL | ModKeys::LSHIFT).kinds(),
            Mods::CTRL | Mods::SHIFT
        );
        assert_eq!(ModKeys::RALT.kinds(), Mods::ALTGR);
        assert_eq!(ModKeys::RWIN.kinds(), Mods::WIN);
        assert_eq!(ModKeys::NONE.kinds(), Mods::NONE);
    }

    #[test]
    fn set_operations() {
        let mut set = ModKeys::LCTRL | ModKeys::RWIN;
        assert!(set.intersects(ModKeys::WIN) && !set.contains(ModKeys::WIN));
        set.remove(ModKeys::RWIN);
        assert_eq!(set.iter().collect::<Vec<_>>(), vec![ModKeys::LCTRL]);
        assert!(set.without(ModKeys::CTRL).is_empty());
    }
}
