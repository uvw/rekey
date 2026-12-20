//! rekey's settings window: one HTML page in `WebView2`, served from memory.

mod api;
pub mod autostart;
mod desktop;
mod host;
mod registry;
mod store;

/// Opens the settings window and returns when it closes. When the window is already open,
/// brings it to the front and returns at once.
///
/// # Errors
///
/// When `WebView2` or the window can't start, with a message to show the user.
pub fn run() -> Result<(), String> {
    host::run()
}

/// `text` as a NUL-terminated UTF-16 string.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
