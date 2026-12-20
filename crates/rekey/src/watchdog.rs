//! Notices when Windows drops the keyboard hook. Raw input reaches the daemon window for every
//! key whether or not the hook still runs; when keys keep arriving there and the hook has
//! seen none, the hook is gone. Nothing is injected to test it.

#![allow(unsafe_code)]

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::{
    RAWINPUTDEVICE, RIDEV_DEVNOTIFY, RIDEV_INPUTSINK, RegisterRawInputDevices,
};

/// The timer that checks the hook after a raw key it didn't see.
pub const TIMER: usize = 2;
/// How long the hook gets to see a key raw input saw.
pub const CHECK_DELAY_MS: u32 = 2000;
/// The hook sees a key before raw input does, so a hook this far behind is suspect.
const STALE_MS: u64 = 500;
/// Registering raw input reports every keyboard already connected as just added.
const DEVICE_GRACE_MS: u64 = 3000;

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
    fn devices_listed_at_registration_are_not_news() {
        let dog = Watchdog::new(5_000);
        assert!(!dog.device_changed(5_100));
        assert!(dog.device_changed(8_000));
    }
}
