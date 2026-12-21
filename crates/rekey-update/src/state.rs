//! `update.json`, the updater's record: when it last checked, what it found, and what went
//! wrong. The `rekey.exe update` helper writes it, the daemon settles a pending install in it,
//! and the settings window reads it.

use std::fs;
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::Version;

/// The least time between two automatic checks.
pub const CHECK_EVERY_SECS: u64 = 24 * 60 * 60;
/// How long an installer has to finish before an old version still running counts as a
/// failed install.
pub const INSTALL_GRACE_SECS: u64 = 10 * 60;
/// The error kind for an installer that started but didn't leave the new version running.
pub const INSTALL_FAILED: &str = "install-failed";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct State {
    /// When a check last reached GitHub, in Unix seconds.
    pub last_check: Option<u64>,
    /// The newest release that check found, when it was newer than the copy that checked.
    pub available: Option<Available>,
    /// Why the last check or install failed, in English, for the log and as detail.
    pub error: Option<String>,
    /// The failure's [`crate::Error::kind`], which the settings page translates.
    pub error_kind: Option<String>,
    /// How the copy that checked was installed: `setup`, `msi`, `portable`, `store`,
    /// `chocolatey`, or `scoop`.
    pub install: Option<String>,
    /// An installer the helper started and nobody has seen finish yet.
    pub pending_install: Option<PendingInstall>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingInstall {
    pub version: String,
    /// When the helper started the installer, in Unix seconds.
    pub started: u64,
}

/// What [`State::settle_install`] concluded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Settled {
    /// No install was pending, or it may still be running.
    Nothing,
    Installed,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Available {
    pub version: String,
    pub page: String,
}

impl State {
    /// The release to offer `running`, if the record names a newer one. After an update the
    /// record still names the version now running, which isn't offered again.
    pub fn newer_than(&self, running: Version) -> Option<(Version, &str)> {
        let available = self.available.as_ref()?;
        let version = Version::parse(&available.version)?;
        (version > running).then_some((version, available.page.as_str()))
    }

    /// Settles a pending install. `running` at or past its version means it worked. Still
    /// older after [`INSTALL_GRACE_SECS`], or at all when `fresh_start` says Rekey just
    /// started, means the installer stopped. The record then gets an error, so the update
    /// doesn't fail silently.
    pub fn settle_install(&mut self, running: Version, now: u64, fresh_start: bool) -> Settled {
        let Some(pending) = &self.pending_install else {
            return Settled::Nothing;
        };
        let Some(version) = Version::parse(&pending.version) else {
            self.pending_install = None;
            return Settled::Nothing;
        };
        if running >= version {
            self.pending_install = None;
            return Settled::Installed;
        }
        let waited = now.saturating_sub(pending.started);
        if !fresh_start && waited < INSTALL_GRACE_SECS && now >= pending.started {
            return Settled::Nothing;
        }
        self.error = Some(format!(
            "the installer for rekey {version} didn't finish; rekey {running} is still installed"
        ));
        self.error_kind = Some(INSTALL_FAILED.to_owned());
        self.pending_install = None;
        Settled::Failed
    }
}

/// `%LOCALAPPDATA%\rekey\update.json`, or the same file in `REKEY_DATA_DIR`.
pub fn path() -> PathBuf {
    rekey_core::ipc::local_dir().join("update.json")
}

/// The largest record read. A real one is a few hundred bytes.
const MAX_FILE: u64 = 64 * 1024;

/// Reads the record. A missing, unreadable, or oversized file is an empty record, so a
/// hostile file can't make the daemon allocate without bound.
pub fn load(path: &Path) -> State {
    let mut bytes = Vec::new();
    let read =
        fs::File::open(path).and_then(|file| file.take(MAX_FILE + 1).read_to_end(&mut bytes));
    if read.is_err() || bytes.len() as u64 > MAX_FILE {
        return State::default();
    }
    serde_json::from_slice(&bytes).unwrap_or_default()
}

/// Writes through a temporary file, so a reader never sees half a record.
///
/// # Errors
/// Any error creating the folder or writing the file.
pub fn save(path: &Path, state: &State) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_vec_pretty(state).map_err(io::Error::other)?;
    let temp = path.with_extension("json.tmp");
    let result = fs::File::create(&temp)
        .and_then(|mut file| {
            file.write_all(&json)?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Whether an automatic check is due at `now`. A clock set back past the last check makes
/// one due, so a wrong date can't stop checks for good.
pub fn check_due(last: Option<u64>, now: u64) -> bool {
    last.is_none_or(|last| now < last || now - last >= CHECK_EVERY_SECS)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_797_000_000;
    const HOUR: u64 = 60 * 60;

    #[test]
    fn a_check_is_due_once_a_day() {
        assert!(check_due(None, NOW));
        assert!(!check_due(Some(NOW - HOUR), NOW));
        assert!(!check_due(Some(NOW - 23 * HOUR), NOW));
        assert!(check_due(Some(NOW - 24 * HOUR), NOW));
        assert!(check_due(Some(NOW + HOUR), NOW), "the clock went back");
    }

    #[test]
    fn offers_only_a_newer_release() {
        let state = State {
            available: Some(Available {
                version: "0.2.0".into(),
                page: "https://github.com/uvw/rekey/releases/tag/v0.2.0".into(),
            }),
            ..State::default()
        };
        let v = |text| Version::parse(text).unwrap();
        assert_eq!(state.newer_than(v("0.1.0")).unwrap().0, v("0.2.0"));
        assert_eq!(state.newer_than(v("0.2.0")), None);
        assert_eq!(state.newer_than(v("0.3.0")), None);
        assert_eq!(State::default().newer_than(v("0.1.0")), None);
    }

    fn pending(version: &str, started: u64) -> State {
        State {
            pending_install: Some(PendingInstall {
                version: version.into(),
                started,
            }),
            ..State::default()
        }
    }

    #[test]
    fn a_finished_install_clears_itself() {
        let v = |text| Version::parse(text).unwrap();
        let mut state = pending("0.2.0", NOW - 60);
        assert_eq!(
            state.settle_install(v("0.2.0"), NOW, true),
            Settled::Installed
        );
        assert_eq!(state, State::default());
        let mut state = pending("0.2.0", NOW - 60);
        assert_eq!(
            state.settle_install(v("0.3.0"), NOW, false),
            Settled::Installed
        );
        assert_eq!(
            State::default().settle_install(v("0.1.0"), NOW, true),
            Settled::Nothing
        );
    }

    #[test]
    fn an_installer_that_stopped_becomes_an_error() {
        let v = |text| Version::parse(text).unwrap();
        let mut state = pending("0.2.0", NOW - 60);
        assert_eq!(
            state.settle_install(v("0.1.0"), NOW, false),
            Settled::Nothing,
            "it may still be running"
        );
        assert!(state.pending_install.is_some());
        assert_eq!(state.settle_install(v("0.1.0"), NOW, true), Settled::Failed);
        assert_eq!(state.error_kind.as_deref(), Some(INSTALL_FAILED));
        assert!(state.error.unwrap().contains("0.2.0"));
        assert_eq!(state.pending_install, None);

        let mut late = pending("0.2.0", NOW - INSTALL_GRACE_SECS);
        assert_eq!(late.settle_install(v("0.1.0"), NOW, false), Settled::Failed);
        let mut future = pending("0.2.0", NOW + HOUR);
        assert_eq!(
            future.settle_install(v("0.1.0"), NOW, false),
            Settled::Failed,
            "the clock went back"
        );
        let mut garbage = pending("soon", NOW);
        assert_eq!(
            garbage.settle_install(v("0.1.0"), NOW, true),
            Settled::Nothing
        );
        assert_eq!(garbage.pending_install, None);
    }

    #[test]
    fn round_trips_and_survives_a_bad_file() {
        let dir = std::env::temp_dir().join(format!("rekey-update-state-{}", std::process::id()));
        let path = dir.join("update.json");
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(load(&path), State::default());
        let state = State {
            last_check: Some(NOW),
            available: None,
            error: Some("couldn't reach GitHub".into()),
            error_kind: Some("network".into()),
            install: Some("portable".into()),
            pending_install: Some(PendingInstall {
                version: "0.2.0".into(),
                started: NOW,
            }),
        };
        save(&path, &state).unwrap();
        assert_eq!(load(&path), state);
        assert!(fs::read_to_string(&path).unwrap().contains("\"lastCheck\""));
        fs::write(&path, "{not json").unwrap();
        assert_eq!(load(&path), State::default());
        let mut huge = serde_json::to_string(&state).unwrap();
        huge.insert_str(1, &format!("\"pad\":\"{}\",", "x".repeat(70 * 1024)));
        fs::write(&path, &huge).unwrap();
        assert_eq!(load(&path), State::default(), "oversized");
        let fits = format!("{{\"pad\":\"{}\",\"lastCheck\":{NOW}}}", "x".repeat(1000));
        fs::write(&path, fits).unwrap();
        assert_eq!(
            load(&path).last_check,
            Some(NOW),
            "unknown keys are ignored"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
