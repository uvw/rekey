//! The release GitHub reports as latest, and the files Rekey needs from it.

use std::fs;
use std::io::Read as _;
use std::path::Path;

use serde::Deserialize;

use crate::{Error, Version};

/// Where Rekey looks for releases. The download and page prefixes bound every URL taken from
/// GitHub's answer, so a tampered answer can't point Rekey at another host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub latest_url: String,
    pub download_prefix: String,
    pub page_prefix: String,
}

/// The variable that names the installer tests' fake GitHub, `http://127.0.0.1:<port>`.
#[cfg(feature = "install-test")]
pub const TEST_ORIGIN_VAR: &str = "REKEY_INSTALL_TEST_ORIGIN";

impl Source {
    pub fn github() -> Self {
        Self {
            latest_url: "https://api.github.com/repos/uvw/rekey/releases/latest".to_owned(),
            download_prefix: "https://github.com/uvw/rekey/releases/download/".to_owned(),
            page_prefix: "https://github.com/uvw/rekey/releases/".to_owned(),
        }
    }

    /// Where this build looks for releases: GitHub.
    #[cfg(not(feature = "install-test"))]
    pub fn release() -> Self {
        Self::github()
    }

    /// Where this build looks for releases: the installer tests' fake GitHub, with GitHub's
    /// paths and the API under `/repos`. Without a valid [`TEST_ORIGIN_VAR`], a port nothing
    /// listens on, so a test copy never asks GitHub.
    #[cfg(feature = "install-test")]
    pub fn release() -> Self {
        let origin = std::env::var(TEST_ORIGIN_VAR)
            .ok()
            .filter(|origin| {
                origin
                    .strip_prefix("http://127.0.0.1:")
                    .is_some_and(|port| port.parse::<u16>().is_ok())
            })
            .unwrap_or_else(|| "http://127.0.0.1:9".to_owned());
        Self {
            latest_url: format!("{origin}/repos/uvw/rekey/releases/latest"),
            download_prefix: format!("{origin}/uvw/rekey/releases/download/"),
            page_prefix: format!("{origin}/uvw/rekey/releases/"),
        }
    }
}

/// How this copy of Rekey was installed, which decides the file an update needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Install {
    /// The NSIS setup program.
    Setup,
    Msi,
    /// The ZIP, or a build: Rekey only links to the release page.
    Portable,
    /// A Microsoft Store package, which the Store updates.
    Store,
    /// The ZIP, installed by a package manager that also updates it. Rekey checks and
    /// notifies, but never downloads or runs an installer.
    Managed(Manager),
}

/// A package manager that installs and updates the portable ZIP.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Manager {
    Chocolatey,
    Scoop,
}

/// The file beside `rekey.exe` that names the package manager which installed it.
pub const MANAGED_MARKER: &str = "rekey.managed";

impl Manager {
    pub fn name(self) -> &'static str {
        match self {
            Self::Chocolatey => "chocolatey",
            Self::Scoop => "scoop",
        }
    }

    /// The command that updates this copy.
    pub fn update_command(self) -> &'static str {
        match self {
            Self::Chocolatey => "choco upgrade rekey",
            Self::Scoop => "scoop update rekey",
        }
    }

    /// Whether the user quits Rekey before the update command. Scoop skips an app whose
    /// processes run; Chocolatey's package quits Rekey and starts it again.
    pub fn quit_first(self) -> bool {
        self == Self::Scoop
    }

    /// Reads [`MANAGED_MARKER`]'s content: `chocolatey` or `scoop`, around any whitespace.
    pub fn from_marker(content: &str) -> Option<Self> {
        match content.trim_start_matches('\u{feff}').trim() {
            "chocolatey" => Some(Self::Chocolatey),
            "scoop" => Some(Self::Scoop),
            _ => None,
        }
    }

    /// The manager [`MANAGED_MARKER`] in `exe_dir` names, if the file is there and names one.
    pub fn detect(exe_dir: &Path) -> Option<Self> {
        let mut content = String::new();
        fs::File::open(exe_dir.join(MANAGED_MARKER))
            .and_then(|file| file.take(64).read_to_string(&mut content))
            .ok()?;
        Self::from_marker(&content)
    }
}

impl Install {
    pub fn name(self) -> &'static str {
        match self {
            Self::Setup => "setup",
            Self::Msi => "msi",
            Self::Portable => "portable",
            Self::Store => "store",
            Self::Managed(manager) => manager.name(),
        }
    }

    /// The installer file in a release, or `None` for a copy that doesn't install one.
    pub fn asset_name(self, version: Version) -> Option<String> {
        match self {
            Self::Setup => Some(format!("Rekey_{version}_x64-setup.exe")),
            Self::Msi => Some(format!("Rekey_{version}_x64.msi")),
            Self::Portable | Self::Store | Self::Managed(_) => None,
        }
    }
}

/// The file listing every asset's SHA-256.
pub const CHECKSUMS: &str = "checksums.txt";
/// The detached minisign signature beside each installer.
pub const SIGNATURE_SUFFIX: &str = ".minisig";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// The release's page on GitHub.
    pub page: String,
    pub assets: Vec<Asset>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

impl Release {
    pub fn asset(&self, name: &str) -> Option<&Asset> {
        self.assets.iter().find(|asset| asset.name == name)
    }
}

#[derive(Deserialize)]
struct RawRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<RawAsset>,
}

#[derive(Deserialize)]
struct RawAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

/// Reads GitHub's answer for the latest release.
///
/// # Errors
/// [`Error::Invalid`] when the JSON doesn't parse, the release is a draft or pre-release, the
/// tag isn't `vMAJOR.MINOR.PATCH`, or a URL leaves `source`'s prefixes.
pub fn parse(json: &str, source: &Source) -> Result<Release, Error> {
    let raw: RawRelease =
        serde_json::from_str(json).map_err(|error| Error::Invalid(error.to_string()))?;
    if raw.draft || raw.prerelease {
        return Err(Error::Invalid(
            "the latest release is a draft or pre-release".to_owned(),
        ));
    }
    let version = Version::parse(&raw.tag_name)
        .ok_or_else(|| Error::Invalid(format!("unexpected tag {}", raw.tag_name)))?;
    if !raw.html_url.starts_with(&source.page_prefix) {
        return Err(Error::Invalid("the release page is elsewhere".to_owned()));
    }
    let tag_folder = format!("{}{}/", source.download_prefix, raw.tag_name);
    let assets = raw
        .assets
        .into_iter()
        .map(|asset| {
            let plain = !asset.name.is_empty()
                && asset
                    .name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
            if plain && asset.browser_download_url == format!("{tag_folder}{}", asset.name) {
                Ok(Asset {
                    name: asset.name,
                    url: asset.browser_download_url,
                    size: asset.size,
                })
            } else {
                Err(Error::Invalid(format!("unexpected asset {}", asset.name)))
            }
        })
        .collect::<Result<_, _>>()?;
    Ok(Release {
        version,
        page: raw.html_url,
        assets,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LATEST: &str = r#"{
        "tag_name": "v0.2.0",
        "html_url": "https://github.com/uvw/rekey/releases/tag/v0.2.0",
        "draft": false,
        "prerelease": false,
        "body": "notes",
        "assets": [
            {"name": "checksums.txt", "size": 300,
             "browser_download_url": "https://github.com/uvw/rekey/releases/download/v0.2.0/checksums.txt"},
            {"name": "Rekey_0.2.0_x64-setup.exe", "size": 2000000,
             "browser_download_url": "https://github.com/uvw/rekey/releases/download/v0.2.0/Rekey_0.2.0_x64-setup.exe"},
            {"name": "Rekey_0.2.0_x64.spdx.json", "size": 54000,
             "browser_download_url": "https://github.com/uvw/rekey/releases/download/v0.2.0/Rekey_0.2.0_x64.spdx.json"}
        ]
    }"#;

    #[test]
    fn reads_the_latest_release() {
        let release = parse(LATEST, &Source::github()).unwrap();
        assert_eq!(release.version, Version::parse("0.2.0").unwrap());
        assert_eq!(
            release.page,
            "https://github.com/uvw/rekey/releases/tag/v0.2.0"
        );
        assert_eq!(release.assets.len(), 3);
        assert_eq!(
            release.asset("Rekey_0.2.0_x64-setup.exe").unwrap().size,
            2_000_000
        );
        assert!(release.asset("Rekey_0.2.0_x64.msi").is_none());
    }

    #[test]
    fn refuses_drafts_odd_tags_and_foreign_urls() {
        let source = Source::github();
        for (from, to) in [
            (r#""draft": false"#, r#""draft": true"#),
            (r#""prerelease": false"#, r#""prerelease": true"#),
            (r#""tag_name": "v0.2.0""#, r#""tag_name": "v0.2.0-rc.1""#),
            (
                "https://github.com/uvw/rekey/releases/tag/",
                "https://evil.example/uvw/rekey/releases/tag/",
            ),
            (
                "https://github.com/uvw/rekey/releases/download/v0.2.0/Rekey_0.2.0_x64-setup.exe",
                "https://evil.example/Rekey_0.2.0_x64-setup.exe",
            ),
            (
                "https://github.com/uvw/rekey/releases/download/v0.2.0/checksums.txt",
                "https://github.com/uvw/rekey/releases/download/v0.1.0/checksums.txt",
            ),
            (
                r#""name": "checksums.txt""#,
                r#""name": "..\\checksums.txt""#,
            ),
        ] {
            let json = LATEST.replace(from, to);
            assert_ne!(json, LATEST, "{from} isn't in the sample");
            assert!(
                matches!(parse(&json, &source), Err(Error::Invalid(_))),
                "{to}"
            );
        }
        assert!(matches!(parse("{}", &source), Err(Error::Invalid(_))));
        assert!(matches!(parse("<html>", &source), Err(Error::Invalid(_))));
    }

    #[test]
    fn each_install_wants_its_own_file() {
        let version = Version::parse("1.2.3").unwrap();
        assert_eq!(
            Install::Setup.asset_name(version).unwrap(),
            "Rekey_1.2.3_x64-setup.exe"
        );
        assert_eq!(
            Install::Msi.asset_name(version).unwrap(),
            "Rekey_1.2.3_x64.msi"
        );
        assert_eq!(Install::Portable.asset_name(version), None);
        assert_eq!(Install::Store.asset_name(version), None);
        assert_eq!(
            Install::Managed(Manager::Chocolatey).asset_name(version),
            None
        );
    }

    #[test]
    fn the_marker_names_the_manager() {
        assert_eq!(
            Manager::from_marker("chocolatey"),
            Some(Manager::Chocolatey)
        );
        assert_eq!(Manager::from_marker("scoop\r\n"), Some(Manager::Scoop));
        assert_eq!(
            Manager::from_marker("\u{feff} chocolatey \n"),
            Some(Manager::Chocolatey)
        );
        for unknown in ["", "winget", "Scoop", "chocolatey scoop", "scoopx"] {
            assert_eq!(Manager::from_marker(unknown), None, "{unknown:?}");
        }
        assert_eq!(Install::Managed(Manager::Scoop).name(), "scoop");
        assert_eq!(Manager::Chocolatey.update_command(), "choco upgrade rekey");
    }

    #[test]
    fn detects_the_marker_beside_the_exe() {
        let dir = std::env::temp_dir().join(format!("rekey-managed-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(Manager::detect(&dir), None, "no marker");
        fs::write(dir.join(MANAGED_MARKER), "scoop").unwrap();
        assert_eq!(Manager::detect(&dir), Some(Manager::Scoop));
        fs::write(dir.join(MANAGED_MARKER), "apt").unwrap();
        assert_eq!(Manager::detect(&dir), None, "unknown content");
        fs::write(dir.join(MANAGED_MARKER), "x".repeat(1000)).unwrap();
        assert_eq!(Manager::detect(&dir), None, "oversized");
        fs::remove_dir_all(&dir).unwrap();
    }
}
