//! Crash handling: log why the daemon died and release the modifiers rekey held down, so no
//! Ctrl or Alt stays stuck after the process is gone.

#![allow(unsafe_code)]

use crate::log;
use rekey_core::engine::MARKER;
use std::sync::atomic::{AtomicU8, Ordering};
use windows_sys::Win32::System::Diagnostics::Debug::{
    EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS, SetUnhandledExceptionFilter,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, SendInput,
};

/// The modifier keys rekey has sent down and not yet up, as `ModKeys` bits. The hook thread
/// keeps it current; a crash reads it from whatever thread is dying.
static INJECTED: AtomicU8 = AtomicU8::new(0);

/// The `ModKeys` bit for each modifier, in the order the releases go out.
const MODIFIERS: [(u8, u16); 8] = [
    (1 << 2, rekey_core::keys::LSHIFT),
    (1 << 3, rekey_core::keys::RSHIFT),
    (1, rekey_core::keys::LCONTROL),
    (1 << 1, rekey_core::keys::RCONTROL),
    (1 << 4, rekey_core::keys::LMENU),
    (1 << 5, rekey_core::keys::RMENU),
    (1 << 6, rekey_core::keys::LWIN),
    (1 << 7, rekey_core::keys::RWIN),
];

fn bit(vk: u16) -> Option<u8> {
    MODIFIERS
        .iter()
        .find(|(_, code)| *code == vk)
        .map(|(bit, _)| *bit)
}

/// Records a key rekey sent.
pub fn note(vk: u16, down: bool) {
    if let Some(bit) = bit(vk) {
        if down {
            INJECTED.fetch_or(bit, Ordering::Relaxed);
        } else {
            INJECTED.fetch_and(!bit, Ordering::Relaxed);
        }
    }
}

/// The modifier keys to release for an `INJECTED` value.
pub fn held(bits: u8) -> Vec<u16> {
    MODIFIERS
        .iter()
        .filter(|(bit, _)| bits & bit != 0)
        .map(|(_, vk)| *vk)
        .collect()
}

/// Sends a key-up for every modifier rekey left down.
fn release_all() {
    let keys = held(INJECTED.swap(0, Ordering::Relaxed));
    let inputs: Vec<INPUT> = keys
        .iter()
        .map(|vk| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: *vk,
                    wScan: 0,
                    dwFlags: KEYEVENTF_KEYUP
                        | if rekey_core::keys::is_extended(*vk) {
                            KEYEVENTF_EXTENDEDKEY
                        } else {
                            0
                        },
                    time: 0,
                    dwExtraInfo: MARKER,
                },
            },
        })
        .collect();
    if inputs.is_empty() {
        return;
    }
    // SAFETY: the pointer and count describe `inputs`, and the size is one INPUT's.
    unsafe {
        SendInput(
            u32::try_from(inputs.len()).unwrap_or(0),
            inputs.as_ptr(),
            i32::try_from(size_of::<INPUT>()).unwrap_or(0),
        );
    }
    log::write_now(format_args!("released {} modifier keys", keys.len()));
}

unsafe extern "system" fn on_exception(info: *const EXCEPTION_POINTERS) -> i32 {
    // SAFETY: Windows passes valid exception pointers to the filter.
    let (code, address) = unsafe {
        info.as_ref()
            .and_then(|info| info.ExceptionRecord.as_ref())
            .map_or((0, 0), |record| {
                (record.ExceptionCode, record.ExceptionAddress as usize)
            })
    };
    log::write_now(format_args!(
        "crash: exception {code:#010x} at {address:#x}"
    ));
    release_all();
    EXCEPTION_CONTINUE_SEARCH
}

/// Logs panics and crashes and releases held modifiers before the process ends.
pub fn install() {
    std::panic::set_hook(Box::new(|info| {
        let thread = std::thread::current();
        log::write_now(format_args!(
            "crash: panic on thread {}: {info}",
            thread.name().unwrap_or("unnamed")
        ));
        release_all();
        std::process::abort();
    }));
    // SAFETY: the filter is a plain function that lives for the whole program.
    unsafe { SetUnhandledExceptionFilter(Some(on_exception)) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use rekey_core::{ModKeys, keys};

    #[test]
    fn modifier_bits_match_mod_keys() {
        for (bit, vk) in MODIFIERS {
            assert_eq!(ModKeys::from_vk(vk).map(ModKeys::vk), Some(vk));
            assert_eq!(super::bit(vk), Some(bit));
        }
        assert_eq!(super::bit(keys::letter('C')), None);
    }

    #[test]
    fn held_lists_each_set_modifier() {
        assert_eq!(held(0), Vec::<u16>::new());
        assert_eq!(held(1 | 1 << 4), [keys::LCONTROL, keys::LMENU]);
    }
}
