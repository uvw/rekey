//! Names the daemon and the settings window share, and the folders rekey keeps files in.
//!
//! A named instance (`REKEY_INSTANCE`) gets its own window class and mutexes, so a test copy
//! of rekey never talks to the user's own. `REKEY_DATA_DIR` moves every file rekey writes.
//!
//! The installer tests' build, with the `install-test` feature, is the instance
//! `REKEY_INSTALL_TEST_INSTANCE` names at build time, one per test run, and keeps its files in
//! the folder `REKEY_INSTALL_TEST_DATA_DIR` names, even when Explorer or an MSI starts it
//! without the test's environment.

use std::path::PathBuf;

pub const INSTANCE_VAR: &str = "REKEY_INSTANCE";
pub const DATA_DIR_VAR: &str = "REKEY_DATA_DIR";
pub const TRACE_VAR: &str = "REKEY_TRACE";
/// The live check's `dwExtraInfo` tag, in hex, for keys it injects as typing.
pub const TYPED_TAG_VAR: &str = "REKEY_E2E_TYPED_TAG";

/// Registered window message the settings window sends the daemon. The reply is a
/// [`DaemonState`] as an integer.
pub const MSG_STATE: &str = "rekey.state";
/// Registered window message that sets the user's pause: `wParam` 0 resumes, 1 pauses,
/// 2 toggles.
pub const MSG_PAUSE: &str = "rekey.pause";
/// Registered window message that makes the daemon open the settings window.
pub const MSG_OPEN_SETTINGS: &str = "rekey.open-settings";
/// Registered window message the settings window sends the daemon. The reply is a
/// [`DaemonFlags`] bitfield.
pub const MSG_FLAGS: &str = "rekey.flags";

/// What the daemon is doing, as [`MSG_STATE`] reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(isize)]
pub enum DaemonState {
    Running = 1,
    Paused = 2,
    PausedForExclusion = 3,
}

impl DaemonState {
    pub fn from_reply(reply: isize) -> Option<Self> {
        [Self::Running, Self::Paused, Self::PausedForExclusion]
            .into_iter()
            .find(|state| *state as isize == reply)
    }
}

/// How the daemon is running, as [`MSG_FLAGS`] reports it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DaemonFlags {
    /// `REKEY_TRACE=1` is logging key events.
    pub tracing: bool,
}

impl DaemonFlags {
    pub const TRACING: isize = 1;

    /// Reads a reply, ignoring bits this version doesn't know.
    pub fn from_reply(reply: isize) -> Self {
        Self {
            tracing: reply & Self::TRACING != 0,
        }
    }

    pub fn to_reply(self) -> isize {
        let mut reply = 0;
        if self.tracing {
            reply |= Self::TRACING;
        }
        reply
    }
}

#[cfg(all(feature = "install-test", not(debug_assertions)))]
compile_error!("the install-test feature is for the installer tests' debug builds only");

/// The instance a copy is when `REKEY_INSTANCE` is unset.
#[cfg(not(feature = "install-test"))]
const DEFAULT_INSTANCE: &str = "default";
#[cfg(feature = "install-test")]
const DEFAULT_INSTANCE: &str = env!("REKEY_INSTALL_TEST_INSTANCE");

/// The data folder a copy uses when `REKEY_DATA_DIR` is unset, or `None` for the user's own.
#[cfg(not(feature = "install-test"))]
const DEFAULT_DATA_DIR: Option<&str> = None;
#[cfg(feature = "install-test")]
const DEFAULT_DATA_DIR: Option<&str> = Some(env!("REKEY_INSTALL_TEST_DATA_DIR"));

/// The instance name: `default`, or the value of `REKEY_INSTANCE`.
pub fn instance() -> String {
    std::env::var(INSTANCE_VAR)
        .ok()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| DEFAULT_INSTANCE.to_owned())
}

/// The daemon's hidden window class for an instance.
pub fn daemon_class(instance: &str) -> String {
    format!("rekey.daemon.{instance}")
}

/// The settings window's class for an instance.
pub fn settings_class(instance: &str) -> String {
    format!("rekey.settings.{instance}")
}

/// The single-instance mutex names for the daemon and the settings window.
pub fn daemon_mutex(instance: &str) -> String {
    format!("Local\\rekey.daemon.{instance}")
}

pub fn settings_mutex(instance: &str) -> String {
    format!("Local\\rekey.settings.{instance}")
}

fn base(var: &str) -> PathBuf {
    if let Some(dir) = std::env::var_os(DATA_DIR_VAR).filter(|dir| !dir.is_empty()) {
        return PathBuf::from(dir);
    }
    if let Some(dir) = DEFAULT_DATA_DIR {
        return PathBuf::from(dir);
    }
    std::env::var_os(var)
        .map_or_else(std::env::temp_dir, PathBuf::from)
        .join("rekey")
}

/// `%APPDATA%\rekey`, or `REKEY_DATA_DIR`.
pub fn config_dir() -> PathBuf {
    base("APPDATA")
}

pub fn config_file() -> PathBuf {
    config_dir().join("config.toml")
}

/// `%LOCALAPPDATA%\rekey`, or `REKEY_DATA_DIR`. Holds the log and the `WebView2` profile.
pub fn local_dir() -> PathBuf {
    base("LOCALAPPDATA")
}

pub fn log_file() -> PathBuf {
    local_dir().join("rekey.log")
}

pub fn webview_dir() -> PathBuf {
    local_dir().join("WebView2")
}

/// Whether `REKEY_TRACE=1` asks for key events in the log.
pub fn trace_enabled() -> bool {
    std::env::var(TRACE_VAR).is_ok_and(|value| value == "1")
}

/// The tag `REKEY_E2E_TYPED_TAG` names, if it's set to a hex number such as `0xE2E00001`.
pub fn typed_tag() -> Option<usize> {
    parse_tag(&std::env::var(TYPED_TAG_VAR).ok()?)
}

pub fn parse_tag(text: &str) -> Option<usize> {
    let text = text.trim();
    let hex = text
        .strip_prefix("0x")
        .or_else(|| text.strip_prefix("0X"))
        .unwrap_or(text);
    usize::from_str_radix(hex, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_tags_parse_as_hex() {
        assert_eq!(parse_tag("0xE2E00001"), Some(0xE2E0_0001));
        assert_eq!(parse_tag(" e2e00001 "), Some(0xE2E0_0001));
        assert_eq!(parse_tag(""), None);
        assert_eq!(parse_tag("tag"), None);
    }

    #[test]
    fn names_include_the_instance() {
        assert_eq!(daemon_class("e2e"), "rekey.daemon.e2e");
        assert_eq!(settings_mutex("default"), "Local\\rekey.settings.default");
    }

    #[test]
    fn state_replies_round_trip() {
        for state in [
            DaemonState::Running,
            DaemonState::Paused,
            DaemonState::PausedForExclusion,
        ] {
            assert_eq!(DaemonState::from_reply(state as isize), Some(state));
        }
        assert_eq!(DaemonState::from_reply(0), None);
    }

    #[test]
    fn flags_round_trip() {
        assert_eq!(DaemonFlags::from_reply(0), DaemonFlags::default());
        let tracing = DaemonFlags::from_reply(DaemonFlags::TRACING);
        assert!(tracing.tracing);
        assert_eq!(tracing.to_reply(), 1);
        assert_eq!(
            DaemonFlags::from_reply(4 | 2 | 1).to_reply(),
            1,
            "unknown bits are ignored"
        );
    }
}
