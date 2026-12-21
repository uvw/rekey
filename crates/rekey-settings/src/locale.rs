//! Windows' display languages, for the `system` language setting.

#![allow(unsafe_code)]

use std::ptr::null_mut;

use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};

/// The user's display languages, most preferred first, as tags such as `de-DE`.
pub fn preferred_languages() -> Vec<String> {
    let (mut count, mut size) = (0u32, 0u32);
    // SAFETY: a null buffer asks for the size only, and both counters outlive the call.
    if unsafe {
        GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &raw mut count, null_mut(), &raw mut size)
    } == 0
    {
        return Vec::new();
    }
    let mut buffer = vec![0u16; size as usize];
    // SAFETY: `buffer` holds `size` units, the size the first call reported.
    if unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &raw mut count,
            buffer.as_mut_ptr(),
            &raw mut size,
        )
    } == 0
    {
        return Vec::new();
    }
    // The list is NUL-separated and ends with two NULs.
    buffer
        .split(|&unit| unit == 0)
        .filter(|tag| !tag.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}
