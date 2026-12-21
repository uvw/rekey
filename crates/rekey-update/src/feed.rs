//! The version a package manager offers: the newest one Chocolatey's community repository
//! approved and lists, or the one in Scoop's Extras bucket. A managed copy offers an update
//! only once its package manager has it, so the command it shows installs that version.

use crate::{Client, Error, Install, Manager, Version};

/// Chocolatey's latest listed `rekey`. The feed shows only versions `choco upgrade` installs,
/// and [`parse_chocolatey`] checks each one's status again.
pub const CHOCOLATEY_FEED: &str = "https://community.chocolatey.org/api/v2/Packages()?$filter=Id%20eq%20'rekey'%20and%20IsLatestVersion&$select=Version,PackageStatus,Published";
/// The statuses of a version `choco upgrade` installs. A moderator can exempt a package from
/// review; its versions are then `Exempted` and carry `IsApproved` false. A version still in
/// moderation, or rejected, has another status and isn't in the public feed.
const INSTALLABLE: [&str; 2] = ["Approved", "Exempted"];
/// The manifest Scoop's Extras bucket installs `rekey` from.
pub const SCOOP_MANIFEST: &str =
    "https://raw.githubusercontent.com/ScoopInstaller/Extras/master/bucket/rekey.json";
const MAX_FEED: u64 = 64 * 1024;

impl Manager {
    /// Where this package manager's version of `rekey` is read.
    pub fn feed_url(self) -> &'static str {
        match self {
            Self::Chocolatey => CHOCOLATEY_FEED,
            Self::Scoop => SCOOP_MANIFEST,
        }
    }
}

/// The version `install` should offer when GitHub's latest release is `latest`, or `None`
/// for none. A managed copy asks `lookup` what its package manager has, and offers the
/// older of that and `latest`, when it's newer than `running`. Any other copy offers `latest`
/// and never calls `lookup`.
///
/// # Errors
/// What `lookup` returned, for the log. Nothing is offered then.
pub fn offered_version(
    install: Install,
    latest: Version,
    running: Version,
    lookup: impl FnOnce(Manager) -> Result<Option<Version>, String>,
) -> Result<Option<Version>, String> {
    let Install::Managed(manager) = install else {
        return Ok(Some(latest));
    };
    Ok(lookup(manager)?
        .map(|packaged| packaged.min(latest))
        .filter(|&version| version > running))
}

/// Asks `url`, `manager`'s feed, for the version it offers. `Ok(None)` when it has none, a
/// 404 included, which is the answer until the package exists.
///
/// # Errors
/// A message for the log when the server can't be reached, answers another error, or sends
/// something that isn't its feed.
pub fn packaged_version(
    client: &Client,
    manager: Manager,
    url: &str,
) -> Result<Option<Version>, String> {
    let accept = match manager {
        Manager::Chocolatey => "application/atom+xml",
        Manager::Scoop => "application/json",
    };
    let body = match client.get(url, accept, MAX_FEED) {
        Ok(body) => body,
        Err(Error::Status(404)) => return Ok(None),
        Err(Error::Status(code)) => return Err(format!("{url} answered with status {code}")),
        Err(Error::Network(error)) => return Err(format!("couldn't reach {url}: {error}")),
        Err(error) => return Err(error.to_string()),
    };
    let text = String::from_utf8(body).map_err(|_| format!("{url} sent something not UTF-8"))?;
    match manager {
        Manager::Chocolatey => parse_chocolatey(&text),
        Manager::Scoop => parse_scoop(&text),
    }
}

/// The newest version in a feed from Chocolatey's community repository that is
/// approved or exempted, and listed. An unlisted package shows as published in 1900. A
/// package fix, such as `1.2.0.20261220`, counts as the release it packages, `1.2.0`: it
/// doesn't change `rekey.exe`, so it's never newer than that release.
///
/// # Errors
/// When the text isn't an Atom feed.
pub fn parse_chocolatey(xml: &str) -> Result<Option<Version>, String> {
    if !xml.contains("<feed") || !xml.contains("</feed>") {
        return Err("Chocolatey's answer isn't a package feed".to_owned());
    }
    Ok(xml
        .split("<entry>")
        .skip(1)
        .filter_map(|entry| {
            let entry = entry.split("</entry>").next().unwrap_or_default();
            let installable =
                field(entry, "PackageStatus").is_some_and(|status| INSTALLABLE.contains(&status));
            let listed = field(entry, "Published").is_some_and(|date| !date.starts_with("1900-"));
            (installable && listed)
                .then(|| field(entry, "Version").and_then(Version::parse_package))
                .flatten()
        })
        .max())
}

/// The text of `<d:NAME ...>text</d:NAME>` in `entry`.
fn field<'a>(entry: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<d:{name}");
    let start = entry.find(&open)? + open.len();
    let rest = &entry[start..];
    if !rest.starts_with(['>', ' ']) {
        return None;
    }
    let rest = &rest[rest.find('>')? + 1..];
    Some(rest[..rest.find(&format!("</d:{name}>"))?].trim())
}

/// The `version` of a Scoop manifest.
///
/// # Errors
/// When the text isn't a JSON object with a `MAJOR.MINOR.PATCH` version.
pub fn parse_scoop(json: &str) -> Result<Option<Version>, String> {
    let manifest: serde_json::Value = serde_json::from_str(json)
        .map_err(|error| format!("Scoop's manifest isn't JSON: {error}"))?;
    let version = manifest
        .get("version")
        .and_then(serde_json::Value::as_str)
        .ok_or("Scoop's manifest has no version")?;
    Version::parse(version).map(Some).ok_or_else(|| {
        format!("Scoop's manifest has version {version}, which Rekey doesn't publish")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    /// Recorded from Chocolatey with the same query for `jq`, whose latest is 1.8.2.
    const APPROVED: &str = include_str!("../tests/fixtures/chocolatey-approved.xml");
    /// Recorded with the same query for `0ad`, whose package is exempt from review.
    const EXEMPTED: &str = include_str!("../tests/fixtures/chocolatey-exempted.xml");
    /// Recorded for `rekey` before its first package.
    const NONE: &str = include_str!("../tests/fixtures/chocolatey-none.xml");
    /// Recorded from Scoop's Extras bucket: keepassxc.json, at 2.8.0.
    const SCOOP: &str = include_str!("../tests/fixtures/scoop-manifest.json");

    #[test]
    fn reads_chocolateys_approved_version() {
        assert_eq!(parse_chocolatey(APPROVED), Ok(Some(v("1.8.2"))));
        assert_eq!(parse_chocolatey(NONE), Ok(None));
    }

    #[test]
    fn reads_chocolateys_exempted_version() {
        assert_eq!(parse_chocolatey(EXEMPTED), Ok(Some(v("0.28.0"))));
    }

    #[test]
    fn a_pending_rejected_or_unlisted_version_doesnt_count() {
        for status in [
            "Submitted",
            "Pending",
            "Ready",
            "Waiting",
            "Responded",
            "Updated",
            "Rejected",
            "Unknown",
        ] {
            let other = APPROVED.replace(
                ">Approved</d:PackageStatus>",
                &format!(">{status}</d:PackageStatus>"),
            );
            assert_ne!(other, APPROVED);
            assert_eq!(parse_chocolatey(&other), Ok(None), "{status}");
        }
        let unlisted = APPROVED.replace(">2026-10-09T20:34:29.323<", ">1900-01-01T00:00:00<");
        assert_ne!(unlisted, APPROVED);
        assert_eq!(parse_chocolatey(&unlisted), Ok(None));
    }

    #[test]
    fn takes_the_newest_of_several_approved_versions() {
        let entry =
            &APPROVED[APPROVED.find("<entry>").unwrap()..APPROVED.find("</entry>").unwrap() + 8];
        let older = entry.replace(">1.8.2</d:Version>", ">1.7.10</d:Version>");
        let feed = APPROVED.replace(entry, &format!("{older}{entry}{older}"));
        assert_eq!(parse_chocolatey(&feed), Ok(Some(v("1.8.2"))));
    }

    #[test]
    fn a_chocolatey_package_fix_counts_as_its_app_version() {
        let fixed = APPROVED.replace(">1.8.2</d:Version>", ">1.8.2.20261220</d:Version>");
        assert_ne!(fixed, APPROVED);
        assert_eq!(parse_chocolatey(&fixed), Ok(Some(v("1.8.2"))));
    }

    /// A package fix repackages the same `rekey.exe`, so it's offered only to a copy older
    /// than its app version.
    #[test]
    fn a_package_fix_is_offered_only_when_its_app_version_is_newer() {
        let choco = Install::Managed(Manager::Chocolatey);
        let latest = v("1.2.0");
        let fixed = || {
            let feed = APPROVED.replace(">1.8.2</d:Version>", ">1.2.0.20261220</d:Version>");
            parse_chocolatey(&feed)
        };
        assert_eq!(
            offered_version(choco, latest, v("1.2.0"), |_| fixed()),
            Ok(None)
        );
        assert_eq!(
            offered_version(choco, latest, v("1.1.0"), |_| fixed()),
            Ok(Some(latest))
        );
    }

    #[test]
    fn garbage_from_chocolatey_is_an_error() {
        for garbage in ["", "{}", "<html>Service unavailable</html>", "<feed"] {
            assert!(parse_chocolatey(garbage).is_err(), "{garbage:?}");
        }
    }

    #[test]
    fn reads_scoops_version() {
        assert_eq!(parse_scoop(SCOOP), Ok(Some(v("2.8.0"))));
        for garbage in [
            "",
            "404: Not Found",
            "[]",
            r#"{"version":2}"#,
            r#"{"version":"1.4.1.1032"}"#,
        ] {
            assert!(parse_scoop(garbage).is_err(), "{garbage:?}");
        }
    }

    #[test]
    fn only_a_managed_copy_asks_its_package_manager() {
        let latest = v("1.2.0");
        let running = v("1.0.0");
        for install in [
            Install::Setup,
            Install::Msi,
            Install::Portable,
            Install::Store,
        ] {
            let offered = offered_version(install, latest, running, |_| {
                panic!("{install:?} asked a package manager")
            });
            assert_eq!(offered, Ok(Some(latest)));
        }
        let mut asked = None;
        let offered = offered_version(Install::Managed(Manager::Scoop), latest, running, |m| {
            asked = Some(m);
            Ok(Some(latest))
        });
        assert_eq!((offered, asked), (Ok(Some(latest)), Some(Manager::Scoop)));
    }

    #[test]
    fn a_managed_copy_offers_only_what_its_package_manager_has() {
        let latest = v("1.2.0");
        let running = v("1.0.0");
        let choco = Install::Managed(Manager::Chocolatey);
        let offer = |packaged: Result<Option<Version>, String>| {
            offered_version(choco, latest, running, |_| packaged)
        };
        assert_eq!(offer(Ok(None)), Ok(None), "not packaged yet");
        assert_eq!(offer(Ok(Some(running))), Ok(None), "still in moderation");
        assert_eq!(
            offer(Ok(Some(v("1.1.0")))),
            Ok(Some(v("1.1.0"))),
            "an approved step up"
        );
        assert_eq!(offer(Ok(Some(latest))), Ok(Some(latest)));
        assert_eq!(
            offer(Ok(Some(v("1.3.0")))),
            Ok(Some(latest)),
            "never past GitHub's"
        );
        assert_eq!(offer(Err("down".to_owned())), Err("down".to_owned()));
    }
}
