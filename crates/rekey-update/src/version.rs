//! Release versions: `MAJOR.MINOR.PATCH`, the only form rekey's release tags take, and the
//! package versions Chocolatey builds on them.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl Version {
    /// Parses `1.2.3` or the tag `v1.2.3`. Anything else, pre-releases included, is `None`,
    /// so a tag rekey doesn't publish never counts as newer.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.strip_prefix('v').unwrap_or(text);
        let (version, fix) = Self::parse_parts(text)?;
        fix.is_none().then_some(version)
    }

    /// Parses a Chocolatey package's version: `1.2.3`, or `1.2.3.20261220` for a package fix,
    /// which repackages the same release. Either way the result is the release's version.
    pub fn parse_package(text: &str) -> Option<Self> {
        Self::parse_parts(text).map(|(version, _)| version)
    }

    /// Parses `MAJOR.MINOR.PATCH` and an optional fourth number.
    fn parse_parts(text: &str) -> Option<(Self, Option<u64>)> {
        let mut parts = text.split('.').map(|part| {
            let digits = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
            let no_leading_zero = part == "0" || !part.starts_with('0');
            (digits && no_leading_zero)
                .then(|| part.parse().ok())
                .flatten()
        });
        let version = Self {
            major: parts.next()??,
            minor: parts.next()??,
            patch: parts.next()??,
        };
        let fix = match parts.next() {
            None => None,
            Some(fix) => Some(fix?),
        };
        parts.next().is_none().then_some((version, fix))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn parses_versions_and_tags() {
        assert_eq!(
            v("v0.2.0"),
            Version {
                major: 0,
                minor: 2,
                patch: 0
            }
        );
        assert_eq!(v("10.20.30").to_string(), "10.20.30");
        for bad in [
            "",
            "v",
            "1.2",
            "1.2.3.4",
            "1.2.3-beta.1",
            "1.2.3+build",
            "01.2.3",
            "1..3",
            " 1.2.3",
            "V1.2.3",
            "1.2.x",
            "99999999999999999999.0.0",
        ] {
            assert_eq!(Version::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_chocolatey_package_fix_is_its_app_version() {
        let package = |text| Version::parse_package(text);
        assert_eq!(package("1.2.0.20261220"), Some(v("1.2.0")));
        assert_eq!(package("1.2.0"), Some(v("1.2.0")));
        for bad in [
            "1.2.0.",
            "1.2.0.x",
            "1.2.0.1.2",
            "1.2.0.01",
            "1.2",
            "1.2.0-beta",
        ] {
            assert_eq!(package(bad), None, "{bad:?}");
        }
        assert_eq!(
            Version::parse("1.2.0.20261220"),
            None,
            "a release tag has three parts"
        );
    }

    #[test]
    fn compares_by_number_not_text() {
        assert!(v("0.10.0") > v("0.9.9"));
        assert!(v("1.0.0") > v("0.99.99"));
        assert!(v("0.1.10") > v("0.1.9"));
        assert_eq!(v("v0.2.0"), v("0.2.0"));
        assert!(v("0.2.0") <= v("0.2.0"));
    }
}
