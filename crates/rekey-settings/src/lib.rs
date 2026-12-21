//! rekey's settings window: one HTML page in `WebView2`, served from memory.

mod api;
pub mod autostart;
mod desktop;
mod host;
pub mod i18n;
mod locale;
mod registry;
mod store;

/// The build script, so its tests run with the crate's.
#[cfg(test)]
#[allow(dead_code)]
#[path = "../build.rs"]
mod build_script;

use std::fmt;

/// Why the settings window couldn't open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunError {
    /// The `WebView2` runtime is missing or won't start.
    WebView2Unavailable(String),
    Other(String),
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WebView2Unavailable(message) | Self::Other(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for RunError {}

/// Opens the settings window and returns when it closes. When the window is already open,
/// brings it to the front and returns at once. `welcome` shows the first-run banner.
///
/// # Errors
///
/// [`RunError::WebView2Unavailable`] when the `WebView2` environment can't be created, and
/// [`RunError::Other`] for anything else, each with a message to show the user.
pub fn run(welcome: bool) -> Result<(), RunError> {
    host::run(welcome)
}

pub use desktop::launcher_processes;

/// `text` as a NUL-terminated UTF-16 string.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
