//! rekey's updater: asks GitHub for the latest release, compares it with the running version,
//! and downloads the installer this copy needs, checked against `checksums.txt` and the
//! release key's signature before anything runs it.
//!
//! Everything here blocks. rekey runs it in a short-lived `rekey.exe update` process, never
//! in the daemon.

#[cfg(all(feature = "install-test", not(debug_assertions)))]
compile_error!("the install-test feature is for the installer tests' debug builds only");

mod feed;
mod http;
mod lock;
mod release;
pub mod state;
mod verify;
mod version;

use std::fs::{self, File, OpenOptions};
use std::io::{Read as _, Write as _};
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub use feed::{
    CHOCOLATEY_FEED, SCOOP_MANIFEST, offered_version, packaged_version, parse_chocolatey,
    parse_scoop,
};
pub use http::Client;
#[cfg(feature = "install-test")]
pub use release::TEST_ORIGIN_VAR;
pub use release::{
    Asset, CHECKSUMS, Install, MANAGED_MARKER, Manager, Release, SIGNATURE_SUFFIX, Source, parse,
};
pub use verify::{RELEASE_KEYS, check_sha256, check_signature, listed_sha256, sha256_hex};
pub use version::Version;

/// The largest installer rekey downloads. A release's installers are a few MB.
const MAX_INSTALLER: u64 = 128 * 1024 * 1024;
const MAX_TEXT: u64 = 64 * 1024;
const MAX_RELEASE_JSON: u64 = 1024 * 1024;
/// `FILE_SHARE_READ`: other programs may read a verified installer but not change or delete it.
const SHARE_READ: u32 = 1;
/// How long a download waits for another process to finish emptying its folder.
const CLEANUP_WAIT: Duration = Duration::from_secs(10);

/// The `rekey.exe update` helper's exit code when another helper already runs.
pub const EXIT_BUSY: i32 = 3;

/// The named mutex an `rekey.exe update` helper of `instance` holds while it runs, so two
/// never download at once and the settings window can tell a check is running.
pub fn helper_mutex(instance: &str) -> String {
    format!("Local\\rekey.update.{instance}")
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("couldn't reach GitHub: {0}")]
    Network(String),
    #[error("no release is published yet")]
    NoRelease,
    #[error("GitHub answered with status {0}")]
    Status(u16),
    #[error("GitHub's release information isn't valid: {0}")]
    Invalid(String),
    #[error("the release has no {0}")]
    MissingAsset(String),
    #[error("the download doesn't match checksums.txt")]
    Checksum,
    #[error("the download's signature isn't valid: {0}")]
    Signature(String),
    #[error("couldn't save or start the download: {0}")]
    Io(String),
    #[error(
        "this copy wasn't installed, so it can't update itself; download the new version from the release page"
    )]
    Portable,
    #[error("the Microsoft Store updates this copy")]
    Store,
    #[error("{} updates this copy; run `{}`", .0.name(), .0.update_command())]
    Managed(Manager),
    #[error("the updater doesn't run as administrator")]
    Elevated,
}

impl Error {
    /// A stable name for the error, which the settings page turns into a translated message.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Network(_) => "network",
            Self::NoRelease => "no-release",
            Self::Status(_) => "status",
            Self::Invalid(_) => "invalid",
            Self::MissingAsset(_) => "missing-asset",
            Self::Checksum => "checksum",
            Self::Signature(_) => "signature",
            Self::Io(_) => "io",
            Self::Portable => "portable",
            Self::Store => "store",
            Self::Managed(_) => "managed",
            Self::Elevated => "elevated",
        }
    }
}

/// What a check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    UpToDate,
    Available(Release),
}

/// Asks `source` for the latest release and compares it with `running`.
///
/// # Errors
/// [`Error::NoRelease`] when GitHub has no published release, which is also its answer while
/// the repository is private, and the errors of [`Client::get`] and [`parse`].
pub fn check(client: &Client, source: &Source, running: Version) -> Result<Outcome, Error> {
    let body = match client.get(
        &source.latest_url,
        "application/vnd.github+json",
        MAX_RELEASE_JSON,
    ) {
        Err(Error::Status(404)) => return Err(Error::NoRelease),
        other => other?,
    };
    let text = String::from_utf8(body).map_err(|_| Error::Invalid("not UTF-8".to_owned()))?;
    let release = parse(&text, source)?;
    Ok(if release.version > running {
        Outcome::Available(release)
    } else {
        Outcome::UpToDate
    })
}

/// A verified installer on disk. The file stays open, readable by others but locked against
/// changes and deletion, until this is dropped, so what runs is what was checked.
#[derive(Debug)]
pub struct Download {
    pub path: PathBuf,
    lock: File,
}

impl Download {
    /// The open, locked file, for a process that keeps the lock past this one.
    pub fn lock(&self) -> &File {
        &self.lock
    }
}

/// Downloads the installer `install` needs from `release` into `dir`, and returns it once
/// its SHA-256 matches `checksums.txt` and one of `public_keys` signed it. Nothing is written
/// before both checks pass.
///
/// # Errors
/// [`Error::Portable`] for a portable copy, [`Error::Store`] and [`Error::Managed`] for a copy
/// something else updates, [`Error::MissingAsset`] for a release without the
/// installer, its signature, or `checksums.txt`; [`Error::Checksum`] and [`Error::Signature`] when a check
/// fails; [`Error::Io`] when the file can't be written; and the errors of [`Client::get`].
pub fn download(
    client: &Client,
    release: &Release,
    install: Install,
    dir: &Path,
    public_keys: &[&str],
) -> Result<Download, Error> {
    match install {
        Install::Store => return Err(Error::Store),
        Install::Managed(manager) => return Err(Error::Managed(manager)),
        Install::Setup | Install::Msi | Install::Portable => {}
    }
    let name = install.asset_name(release.version).ok_or(Error::Portable)?;
    let asset = |name: &str| {
        release
            .asset(name)
            .ok_or_else(|| Error::MissingAsset(name.to_owned()))
    };
    let installer = asset(&name)?;
    let signature = asset(&format!("{name}{SIGNATURE_SUFFIX}"))?;
    let checksums = asset(CHECKSUMS)?;

    let text = |asset: &Asset| {
        let bytes = client.get(&asset.url, "application/octet-stream", MAX_TEXT)?;
        String::from_utf8(bytes).map_err(|_| Error::Invalid(format!("{} isn't text", asset.name)))
    };
    let checksums = text(checksums)?;
    let signature = text(signature)?;
    let bytes = client.get(&installer.url, "application/octet-stream", MAX_INSTALLER)?;
    check_sha256(&bytes, &checksums, &name)?;
    check_signature(&bytes, &signature, public_keys, &name)?;
    save_locked(&dir.join(&name), &bytes)
}

/// Writes `bytes` with no sharing, then reopens the file read-only and shared for reading
/// only, and checks it still holds `bytes`. Reopening read-only lets the installer open the
/// file while the lock keeps anything from swapping it.
///
/// The folder's [`lock::Lock`] covers the whole save, so [`clean_downloads`] in another
/// process can't remove the folder before the file is created, or delete the file between
/// the write and the reopen, when no handle holds it.
fn save_locked(path: &Path, bytes: &[u8]) -> Result<Download, Error> {
    let io = |error: std::io::Error| Error::Io(error.to_string());
    let dir = path.parent().unwrap_or(Path::new("."));
    let _saving = lock::Lock::acquire(dir, CLEANUP_WAIT).ok_or_else(|| {
        Error::Io(format!(
            "another rekey kept {} busy for {} seconds",
            dir.display(),
            CLEANUP_WAIT.as_secs()
        ))
    })?;
    fs::create_dir_all(dir).map_err(io)?;
    let _ = fs::remove_file(path);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(path)
        .map_err(io)?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(io)?;
    drop(file);
    let mut lock = OpenOptions::new()
        .read(true)
        .share_mode(SHARE_READ)
        .open(path)
        .map_err(io)?;
    let mut written = Vec::with_capacity(bytes.len());
    lock.read_to_end(&mut written).map_err(io)?;
    if written != bytes {
        return Err(Error::Io(format!(
            "{} changed after it was saved",
            path.display()
        )));
    }
    Ok(Download {
        path: path.to_owned(),
        lock,
    })
}

/// Deletes the installers in `dir`, except one named for the `keep` version, such as an
/// install still running. Removes `dir` when it ends up empty. Does nothing while another
/// process saves a download there.
pub fn clean_downloads(dir: &Path, keep: Option<&str>) {
    let Some(_cleaning) = lock::Lock::try_acquire(dir) else {
        return;
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let kept = keep.is_some_and(|version| name.contains(&format!("_{version}_")));
        if !kept {
            let _ = fs::remove_file(entry.path());
        }
    }
    let _ = fs::remove_dir(dir);
}

/// The program and arguments that install `installer` without questions. Both installers
/// close the running rekey first, and the relaunch flags start it again when done. `system_dir` is
/// `C:\Windows\System32`, where `msiexec.exe` lives.
pub fn installer_command(
    install: Install,
    installer: &Path,
    system_dir: &Path,
) -> Option<(PathBuf, Vec<String>)> {
    let path = installer.display().to_string();
    match install {
        Install::Setup => Some((installer.to_owned(), vec!["/S".into(), "/RELAUNCH".into()])),
        Install::Msi => Some((
            system_dir.join("msiexec.exe"),
            vec![
                "/i".into(),
                path,
                "/passive".into(),
                "/norestart".into(),
                "REKEY_RELAUNCH=1".into(),
            ],
        )),
        Install::Portable | Install::Store | Install::Managed(_) => None,
    }
}

/// Whether `page` is a release page of `source`. The settings window and tray open only
/// such pages, since `update.json` is a file any program can write.
pub fn is_release_page(page: &str, source: &Source) -> bool {
    page.strip_prefix(&source.page_prefix).is_some_and(|rest| {
        !rest.contains("..")
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'/' | b'_' | b'-'))
    })
}

/// Whether a running copy checks for updates on its own: only the user's own copy, not a
/// named instance, a copy with its own data folder, or a debug build.
pub fn checks_on_its_own(default_instance: bool, own_data_dir: bool, debug_build: bool) -> bool {
    default_instance && !own_data_dir && !debug_build
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installers_run_quietly() {
        let system = Path::new(r"C:\Windows\System32");
        let (program, args) =
            installer_command(Install::Setup, Path::new(r"C:\T\setup.exe"), system).unwrap();
        assert_eq!(program, Path::new(r"C:\T\setup.exe"));
        assert_eq!(args, ["/S", "/RELAUNCH"]);
        let (program, args) =
            installer_command(Install::Msi, Path::new(r"C:\T\rekey.msi"), system).unwrap();
        assert_eq!(program, Path::new(r"C:\Windows\System32\msiexec.exe"));
        assert_eq!(
            args,
            [
                "/i",
                r"C:\T\rekey.msi",
                "/passive",
                "/norestart",
                "REKEY_RELAUNCH=1"
            ]
        );
        assert_eq!(
            installer_command(Install::Portable, Path::new("x"), system),
            None
        );
        assert_eq!(
            installer_command(Install::Managed(Manager::Scoop), Path::new("x"), system),
            None
        );
    }

    /// The release offers both installers, so only the install kind stops the download, and
    /// it stops before any request.
    #[test]
    fn a_managed_copy_never_downloads() {
        let version = Version::parse("9.0.0").unwrap();
        let asset = |name: String| Asset {
            url: format!("https://127.0.0.1:9/{name}"),
            name,
            size: 1,
        };
        let release = Release {
            version,
            page: "https://github.com/uvw/rekey/releases/tag/v9.0.0".to_owned(),
            assets: [
                "Rekey_9.0.0_x64-setup.exe",
                "Rekey_9.0.0_x64-setup.exe.minisig",
                CHECKSUMS,
            ]
            .map(|name| asset(name.to_owned()))
            .to_vec(),
        };
        let dir = scratch("managed");
        let client = Client::new("0.0.0");
        for manager in [Manager::Chocolatey, Manager::Scoop] {
            let result = download(
                &client,
                &release,
                Install::Managed(manager),
                &dir,
                RELEASE_KEYS,
            );
            assert!(
                matches!(result, Err(Error::Managed(m)) if m == manager),
                "{result:?}"
            );
            assert_eq!(Error::Managed(manager).kind(), "managed");
        }
        assert!(!dir.exists(), "nothing was written");
    }

    #[test]
    fn opens_only_release_pages() {
        let github = Source::github();
        assert!(is_release_page(
            "https://github.com/uvw/rekey/releases/tag/v0.2.0",
            &github
        ));
        assert!(is_release_page(
            "https://github.com/uvw/rekey/releases/latest",
            &github
        ));
        for bad in [
            "https://github.com/uvw/rekey/releases/tag/v0.2.0?x=\"",
            "https://github.com/uvw/rekey/releases/../../evil",
            "https://github.com/evil/rekey/releases/tag/v1.0.0",
            "http://github.com/uvw/rekey/releases/tag/v0.2.0",
            "file:///C:/Windows/System32/calc.exe",
        ] {
            assert!(!is_release_page(bad, &github), "{bad}");
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join("rekey-update-lib-tests")
            .join(format!("{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_saved_installer_is_locked_until_dropped() {
        let dir = scratch("locked");
        let path = dir.join("Rekey_0.2.0_x64-setup.exe");
        let download = save_locked(&path, b"installer").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"installer", "others may read it");
        assert!(fs::write(&path, b"evil").is_err(), "nobody may change it");
        assert!(fs::remove_file(&path).is_err(), "nobody may delete it");
        assert!(
            OpenOptions::new().append(true).open(&path).is_err(),
            "nobody may open it for writing"
        );
        drop(download);
        fs::remove_file(&path).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cleaning_keeps_only_the_install_in_progress() {
        let dir = scratch("clean");
        fs::create_dir_all(&dir).unwrap();
        for name in [
            "Rekey_0.2.0_x64-setup.exe",
            "Rekey_0.3.0_x64-setup.exe",
            "x.tmp",
        ] {
            fs::write(dir.join(name), b"x").unwrap();
        }
        clean_downloads(&dir, Some("0.3.0"));
        let left: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(left, ["Rekey_0.3.0_x64-setup.exe"]);
        clean_downloads(&dir, None);
        assert!(!dir.exists(), "an empty folder goes too");
        clean_downloads(&dir, None);
    }

    #[test]
    fn cleaning_waits_for_a_download_being_saved() {
        let dir = scratch("busy");
        fs::create_dir_all(&dir).unwrap();
        let installer = dir.join("Rekey_0.2.0_x64-setup.exe");
        fs::write(&installer, b"x").unwrap();
        let saving = lock::Lock::try_acquire(&dir).unwrap();
        let cleaner = dir.clone();
        std::thread::spawn(move || clean_downloads(&cleaner, None))
            .join()
            .unwrap();
        assert!(installer.exists(), "a save in progress keeps the folder");
        drop(saving);
        clean_downloads(&dir, None);
        assert!(!dir.exists());
    }

    #[test]
    fn a_save_waits_for_a_cleanup() {
        let dir = scratch("waits");
        let path = dir.join("Rekey_0.2.0_x64-setup.exe");
        let cleaning = lock::Lock::try_acquire(&dir).unwrap();
        let saver = path.clone();
        let save = std::thread::spawn(move || save_locked(&saver, b"installer").map(drop));
        std::thread::sleep(Duration::from_millis(200));
        assert!(!save.is_finished(), "the save waits");
        assert!(!dir.exists(), "and writes nothing yet");
        drop(cleaning);
        save.join().unwrap().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"installer");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_helper_mutex_names_the_instance() {
        assert_eq!(helper_mutex("default"), "Local\\rekey.update.default");
    }

    #[test]
    fn only_the_users_own_copy_checks_on_its_own() {
        assert!(checks_on_its_own(true, false, false));
        assert!(!checks_on_its_own(false, false, false));
        assert!(!checks_on_its_own(true, true, false));
        assert!(!checks_on_its_own(true, false, true));
    }
}
