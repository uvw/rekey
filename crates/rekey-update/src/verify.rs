//! Checks a download against the release's `checksums.txt` and its minisign signature.

use std::fmt::Write as _;

use minisign_verify::{PublicKey, Signature};
use sha2::{Digest, Sha256};

use crate::Error;

/// The update keys this build trusts. The release workflow signs each installer with one
/// whose private half lives outside the repository. Rotating adds the new key here a release
/// ahead of signing with it; dropping a leaked key removes it.
#[cfg(not(feature = "install-test"))]
pub const RELEASE_KEYS: &[&str] = &[include_str!("../rekey-update.pub")];
/// The installer tests' throwaway key, in place of the release key.
#[cfg(feature = "install-test")]
pub const RELEASE_KEYS: &[&str] = &[include_str!(env!("REKEY_INSTALL_TEST_KEY"))];

/// The SHA-256 that `checksums.txt` lists for `name`, as lowercase hex. The file is
/// `sha256sum` output: a hash, a space, a text or binary marker, and the name.
pub fn listed_sha256<'a>(checksums: &'a str, name: &str) -> Option<&'a str> {
    checksums.lines().find_map(|line| {
        let (hash, rest) = line.trim_end_matches('\r').split_once(' ')?;
        let listed = rest.strip_prefix(['*', ' ']).unwrap_or(rest);
        let valid = hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit());
        (valid && listed == name).then_some(hash)
    })
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

/// Checks `bytes` against the hash `checksums.txt` lists for `name`.
///
/// # Errors
/// [`Error::Checksum`] when the file doesn't list `name` or the hash differs.
pub fn check_sha256(bytes: &[u8], checksums: &str, name: &str) -> Result<(), Error> {
    let listed = listed_sha256(checksums, name).ok_or(Error::Checksum)?;
    if listed.eq_ignore_ascii_case(&sha256_hex(bytes)) {
        Ok(())
    } else {
        Err(Error::Checksum)
    }
}

/// Checks that one of `public_keys` signed `bytes` with `signature`, made for the file `name`.
/// The trusted comment must be `name`, or hold a tab-separated `file:<name>` field as
/// `minisign` and `tauri signer` write by default. The name carries the version, so an older
/// signed installer can't pass as a newer one.
///
/// # Errors
/// [`Error::Signature`] when the key or signature doesn't decode, the signature doesn't
/// match, or it was made for another file.
pub fn check_signature(
    bytes: &[u8],
    signature: &str,
    public_keys: &[&str],
    name: &str,
) -> Result<(), Error> {
    let bad = |error: minisign_verify::Error| Error::Signature(error.to_string());
    let signature = Signature::decode(signature.trim()).map_err(bad)?;
    let mut last = Error::Signature("no update key is trusted".to_owned());
    let verified = public_keys.iter().any(|key| {
        match PublicKey::decode(key.trim()).and_then(|key| key.verify(bytes, &signature, false)) {
            Ok(()) => true,
            Err(error) => {
                last = bad(error);
                false
            }
        }
    });
    if !verified {
        return Err(last);
    }
    if signed_for(signature.trusted_comment(), name) {
        Ok(())
    } else {
        Err(Error::Signature(format!(
            "it was made for {}",
            signature.trusted_comment()
        )))
    }
}

fn signed_for(comment: &str, name: &str) -> bool {
    comment == name
        || comment
            .split('\t')
            .any(|field| field.strip_prefix("file:") == Some(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DATA: &[u8] = b"rekey test installer\n";
    const TEST_KEY: &str = include_str!("../tests/fixtures/test.pub");
    const OTHER_KEY: &str = include_str!("../tests/fixtures/other.pub");
    const SETUP_SIG: &str = include_str!("../tests/fixtures/setup.minisig");
    const MSI_SIG: &str = include_str!("../tests/fixtures/msi.minisig");
    const SETUP: &str = "Rekey_0.2.0_x64-setup.exe";

    #[test]
    fn finds_a_files_hash() {
        let hash = sha256_hex(DATA);
        let other = "0".repeat(64);
        let text = format!("{other}  checksums.txt\n{hash} *{SETUP}\r\n{other}  rekey.zip\n");
        assert_eq!(listed_sha256(&text, SETUP), Some(hash.as_str()));
        assert_eq!(listed_sha256(&text, "rekey.zip"), Some(other.as_str()));
        assert_eq!(listed_sha256(&text, "Rekey_0.2.0_x64.msi"), None);
        assert_eq!(listed_sha256("xyz  rekey.zip\n", "rekey.zip"), None);
        assert!(check_sha256(DATA, &text, SETUP).is_ok());
        assert!(check_sha256(DATA, &text.to_uppercase(), "REKEY_0.2.0_X64-SETUP.EXE").is_ok());
    }

    #[test]
    fn a_changed_or_unlisted_file_fails_the_checksum() {
        let text = format!("{}  {SETUP}\n", sha256_hex(DATA));
        assert!(matches!(
            check_sha256(b"tampered", &text, SETUP),
            Err(Error::Checksum)
        ));
        assert!(matches!(
            check_sha256(DATA, &text, "Rekey_0.2.0_x64.msi"),
            Err(Error::Checksum)
        ));
        assert!(matches!(
            check_sha256(DATA, "", SETUP),
            Err(Error::Checksum)
        ));
    }

    #[test]
    fn sha256_matches_a_known_value() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn accepts_a_good_signature() {
        assert!(check_signature(DATA, SETUP_SIG, &[TEST_KEY], SETUP).is_ok());
        assert!(check_signature(DATA, MSI_SIG, &[TEST_KEY], "Rekey_0.2.0_x64.msi").is_ok());
    }

    #[test]
    fn refuses_bad_signatures() {
        let refused = |bytes: &[u8], sig: &str, key: &str, name: &str| {
            matches!(
                check_signature(bytes, sig, &[key], name),
                Err(Error::Signature(_))
            )
        };
        assert!(
            refused(b"tampered", SETUP_SIG, TEST_KEY, SETUP),
            "changed bytes"
        );
        assert!(refused(DATA, SETUP_SIG, OTHER_KEY, SETUP), "another key");
        assert!(
            refused(DATA, SETUP_SIG, RELEASE_KEYS[0], SETUP),
            "the release key"
        );
        assert!(
            refused(DATA, MSI_SIG, TEST_KEY, SETUP),
            "signed for another file"
        );
        assert!(
            refused(DATA, SETUP_SIG, TEST_KEY, "Rekey_0.3.0_x64-setup.exe"),
            "signed for another version"
        );
        let comment = SETUP_SIG.replace(SETUP, "Rekey_0.3.0_x64-setup.exe");
        assert!(
            refused(DATA, &comment, TEST_KEY, "Rekey_0.3.0_x64-setup.exe"),
            "edited comment"
        );
        assert!(refused(DATA, "", TEST_KEY, SETUP), "no signature");
        assert!(refused(DATA, SETUP_SIG, "", SETUP), "no key");
    }

    #[test]
    fn reads_the_file_name_from_minisign_and_tauri_comments() {
        assert!(signed_for(SETUP, SETUP));
        assert!(signed_for(
            &format!("timestamp:1797000000\tfile:{SETUP}\thashed"),
            SETUP
        ));
        assert!(signed_for(
            &format!("timestamp:1797000000\tfile:{SETUP}"),
            SETUP
        ));
        assert!(!signed_for(
            "timestamp:1797000000\tfile:Rekey_0.1.0_x64-setup.exe",
            SETUP
        ));
        assert!(!signed_for(&format!("file:{SETUP}.old"), SETUP));
        assert!(!signed_for(&format!("x{SETUP}"), SETUP));
        assert!(!signed_for("", SETUP));
    }

    #[test]
    fn any_trusted_key_may_sign() {
        assert!(check_signature(DATA, SETUP_SIG, &[OTHER_KEY, TEST_KEY], SETUP).is_ok());
        assert!(check_signature(DATA, SETUP_SIG, &[TEST_KEY, OTHER_KEY], SETUP).is_ok());
        assert!(matches!(
            check_signature(DATA, SETUP_SIG, &[OTHER_KEY], SETUP),
            Err(Error::Signature(_))
        ));
        assert!(matches!(
            check_signature(DATA, SETUP_SIG, &[], SETUP),
            Err(Error::Signature(_))
        ));
    }

    #[test]
    fn the_release_key_decodes() {
        for key in RELEASE_KEYS {
            assert!(PublicKey::decode(key.trim()).is_ok());
        }
    }
}
