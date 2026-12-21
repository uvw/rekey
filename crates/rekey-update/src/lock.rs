//! A lock on a download folder, so emptying it never deletes an installer another process is
//! saving there. Every instance's helper downloads into `%TEMP%\rekey-update`, and the default
//! daemon empties it.

#![allow(unsafe_code)]

use std::path::Path;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows_sys::Win32::System::Threading::CreateMutexW;

/// Held while it lives: a named mutex that only the process creating it counts as holding.
/// Another thread or process that opens it sees `ERROR_ALREADY_EXISTS` and lets go, and it
/// goes away with its holder, even one that crashed.
#[derive(Debug)]
pub struct Lock(HANDLE);

impl Lock {
    /// Takes the lock on `dir` if nobody holds it.
    pub fn try_acquire(dir: &Path) -> Option<Self> {
        let name: Vec<u16> = name(dir).encode_utf16().chain([0]).collect();
        // SAFETY: the name is null-terminated and outlives the call.
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if handle.is_null() {
            return None;
        }
        let lock = Self(handle);
        // SAFETY: reads this thread's last error, which CreateMutexW just set.
        (unsafe { GetLastError() } != ERROR_ALREADY_EXISTS).then_some(lock)
    }

    /// Takes the lock on `dir`, waiting up to `timeout` for its holder to let go.
    pub fn acquire(dir: &Path, timeout: Duration) -> Option<Self> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(lock) = Self::try_acquire(dir) {
                return Some(lock);
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateMutexW and is closed only here.
        unsafe { CloseHandle(self.0) };
    }
}

/// The mutex's name for `dir`: a hash, since a mutex name can't hold `\` after its
/// namespace, and Windows paths ignore case.
fn name(dir: &Path) -> String {
    let hash = crate::sha256_hex(dir.to_string_lossy().to_lowercase().as_bytes());
    format!("Local\\rekey.downloads.{}", &hash[..16])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_holder_at_a_time() {
        let dir = Path::new(r"C:\rekey-lock-test\one-holder");
        let held = Lock::try_acquire(dir).unwrap();
        let other = std::thread::spawn(move || Lock::try_acquire(dir).is_some());
        assert!(!other.join().unwrap(), "another thread can't take it");
        assert!(Lock::try_acquire(dir).is_none(), "nor can this one again");
        assert!(Lock::try_acquire(Path::new(r"C:\rekey-lock-test\other")).is_some());
        drop(held);
        assert!(Lock::try_acquire(dir).is_some(), "free once dropped");
    }

    #[test]
    fn names_ignore_case_and_fit_a_mutex() {
        let upper = name(Path::new(r"C:\Users\A\AppData\Local\Temp\rekey-update"));
        let lower = name(Path::new(r"c:\users\a\appdata\local\temp\rekey-update"));
        assert_eq!(upper, lower);
        assert_eq!(upper.matches('\\').count(), 1);
    }
}
