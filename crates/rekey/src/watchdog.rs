//! Notices when Windows drops the keyboard hook. Raw input reaches the daemon window for every
//! key whether or not the hook still runs; when keys keep arriving there and the hook has
//! seen none, the hook is gone. Nothing is injected to test it. Raw input also tracks which
//! modifiers the keyboards hold, for catching up after an elevated window.

#![allow(unsafe_code)]

use rekey_core::ModKeys;
use std::sync::atomic::{AtomicU16, Ordering};
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT,
    RIDEV_DEVNOTIFY, RIDEV_INPUTSINK, RIM_TYPEKEYBOARD, RegisterRawInputDevices,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{RI_KEY_BREAK, RI_KEY_E0, RI_KEY_E1};

/// The timer that checks the hook after a raw key it didn't see.
pub const TIMER: usize = 2;
/// How long the hook gets to see a key raw input saw.
pub const CHECK_DELAY_MS: u32 = 2000;
/// The hook sees a key before raw input does, so a hook this far behind is suspect.
const STALE_MS: u64 = 500;
/// Registering raw input reports every keyboard already connected as just added.
const DEVICE_GRACE_MS: u64 = 3000;

/// The modifiers and Caps Lock the keyboards hold, as raw input reports them: [`ModKeys`] bits,
/// and [`CAPS`] for Caps Lock. Raw input reaches the daemon for keys typed into an elevated
/// window too, where the hook sees nothing.
static PHYSICAL: AtomicU16 = AtomicU16::new(0);
const CAPS: u16 = 1 << 8;

/// The modifiers the keyboards hold, and whether they hold Caps Lock.
pub fn physical() -> (ModKeys, bool) {
    let bits = PHYSICAL.load(Ordering::Relaxed);
    #[allow(clippy::cast_possible_truncation)]
    (ModKeys::from_bits(bits as u8), bits & CAPS != 0)
}

/// Forgets the held keys, for when keys may have come up where raw input didn't see them,
/// such as on the secure desktop.
pub fn forget_physical() {
    PHYSICAL.store(0, Ordering::Relaxed);
}

/// The [`PHYSICAL`] bit for a raw key: its scan code and its `RI_KEY_*` flags.
fn physical_bit(make: u16, flags: u32) -> Option<u16> {
    if flags & RI_KEY_E1 != 0 {
        return None;
    }
    // Keyboards wrap some keys in fake Shifts that carry the E0 prefix, so those don't count.
    let key = match (make, flags & RI_KEY_E0 != 0) {
        (0x2A, false) => ModKeys::LSHIFT,
        (0x36, false) => ModKeys::RSHIFT,
        (0x1D, false) => ModKeys::LCTRL,
        (0x1D, true) => ModKeys::RCTRL,
        (0x38, false) => ModKeys::LALT,
        (0x38, true) => ModKeys::RALT,
        (0x5B, true) => ModKeys::LWIN,
        (0x5C, true) => ModKeys::RWIN,
        (0x3A, false) => return Some(CAPS),
        _ => return None,
    };
    Some(u16::from(key.bits()))
}

/// Records a raw keyboard event from `WM_INPUT`. Injected keys, Rekey's own included, come
/// with no device, so only keys from a keyboard count.
pub fn note_raw(lparam: LPARAM) {
    // SAFETY: RAWINPUT is plain data, and all zeros is a valid value.
    let mut raw: RAWINPUT = unsafe { std::mem::zeroed() };
    let mut size = u32::try_from(size_of::<RAWINPUT>()).unwrap_or(0);
    // SAFETY: the buffer and its size describe `raw`, and the handle is this message's.
    let read = unsafe {
        GetRawInputData(
            lparam as HRAWINPUT,
            RID_INPUT,
            (&raw mut raw).cast(),
            &raw mut size,
            u32::try_from(size_of::<RAWINPUTHEADER>()).unwrap_or(0),
        )
    };
    if read == u32::MAX || raw.header.dwType != RIM_TYPEKEYBOARD || raw.header.hDevice.is_null() {
        return;
    }
    // SAFETY: the header says the union holds keyboard data.
    let keyboard = unsafe { raw.data.keyboard };
    let flags = u32::from(keyboard.Flags);
    let Some(bit) = physical_bit(keyboard.MakeCode, flags) else {
        return;
    };
    if flags & RI_KEY_BREAK == 0 {
        PHYSICAL.fetch_or(bit, Ordering::Relaxed);
    } else {
        PHYSICAL.fetch_and(!bit, Ordering::Relaxed);
    }
}

/// Asks for every keyboard event, even in the background, and keyboard arrivals and removals.
pub fn register(hwnd: HWND) -> bool {
    let device = RAWINPUTDEVICE {
        usUsagePage: 0x01,
        usUsage: 0x06,
        dwFlags: RIDEV_INPUTSINK | RIDEV_DEVNOTIFY,
        hwndTarget: hwnd,
    };
    // SAFETY: one device, and the size is one RAWINPUTDEVICE's.
    unsafe {
        RegisterRawInputDevices(
            &raw const device,
            1,
            u32::try_from(size_of::<RAWINPUTDEVICE>()).unwrap_or(0),
        ) != 0
    }
}

#[derive(Debug)]
pub struct Watchdog {
    registered_at: u64,
    /// When raw input saw a key the hook hadn't, while a check is scheduled.
    waiting_since: Option<u64>,
}

impl Watchdog {
    pub fn new(now: u64) -> Self {
        Self {
            registered_at: now,
            waiting_since: None,
        }
    }

    /// Raw input saw a key at `now`. Returns whether to schedule a check.
    pub fn raw_key(&mut self, now: u64, hook_last: u64, elevated: bool) -> bool {
        if elevated || self.waiting_since.is_some() || hook_last + STALE_MS >= now {
            return false;
        }
        self.waiting_since = Some(now);
        true
    }

    /// The scheduled check. Returns whether the hook missed the key.
    pub fn check(&mut self, hook_last: u64, elevated: bool) -> bool {
        self.waiting_since
            .take()
            .is_some_and(|since| !elevated && hook_last < since)
    }

    /// A keyboard arrived or left at `now`. Returns whether that's news rather than the list
    /// registering sends.
    pub fn device_changed(&self, now: u64) -> bool {
        now >= self.registered_at + DEVICE_GRACE_MS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_live_hook_is_never_suspected() {
        let mut dog = Watchdog::new(0);
        assert!(!dog.raw_key(10_000, 9_990, false));
        assert!(!dog.check(9_990, false));
    }

    #[test]
    fn a_dead_hook_is_found_after_one_key() {
        let mut dog = Watchdog::new(0);
        assert!(dog.raw_key(10_000, 2_000, false));
        assert!(!dog.raw_key(10_100, 2_000, false), "one check at a time");
        assert!(dog.check(2_000, false));
        assert!(!dog.check(2_000, false), "the check was used up");
    }

    #[test]
    fn a_hook_that_catches_up_is_fine() {
        let mut dog = Watchdog::new(0);
        assert!(dog.raw_key(10_000, 2_000, false));
        assert!(!dog.check(10_050, false));
    }

    #[test]
    fn elevated_windows_are_ignored() {
        let mut dog = Watchdog::new(0);
        assert!(!dog.raw_key(10_000, 2_000, true));
        assert!(dog.raw_key(10_000, 2_000, false));
        assert!(!dog.check(2_000, true));
    }

    #[test]
    fn raw_scan_codes_name_the_physical_keys() {
        let bit = |key: ModKeys| Some(u16::from(key.bits()));
        assert_eq!(physical_bit(0x1D, 0), bit(ModKeys::LCTRL));
        assert_eq!(physical_bit(0x1D, RI_KEY_E0), bit(ModKeys::RCTRL));
        assert_eq!(
            physical_bit(0x38, RI_KEY_E0 | RI_KEY_BREAK),
            bit(ModKeys::RALT)
        );
        assert_eq!(physical_bit(0x5B, RI_KEY_E0), bit(ModKeys::LWIN));
        assert_eq!(physical_bit(0x3A, 0), Some(CAPS));
        assert_eq!(physical_bit(0x2A, RI_KEY_E0), None, "a fake Shift");
        assert_eq!(
            physical_bit(0x1D, RI_KEY_E1),
            None,
            "the Pause key's prefix"
        );
        assert_eq!(physical_bit(0x2E, 0), None, "C");
    }

    #[test]
    fn devices_listed_at_registration_are_not_news() {
        let dog = Watchdog::new(5_000);
        assert!(!dog.device_changed(5_100));
        assert!(dog.device_changed(8_000));
    }
}
