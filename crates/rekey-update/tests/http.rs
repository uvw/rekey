//! The check and the download against a local fake of GitHub. The real repository is private
//! until the first public release, so its API answers 404.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use rekey_update::{
    Client, Error, Install, Manager, Outcome, Source, Version, check, download, packaged_version,
    sha256_hex,
};

const DATA: &[u8] = b"rekey test installer\n";
const TEST_KEY: &str = include_str!("fixtures/test.pub");
const SETUP_SIG: &str = include_str!("fixtures/setup.minisig");
const MSI_SIG: &str = include_str!("fixtures/msi.minisig");
const SETUP: &str = "Rekey_0.2.0_x64-setup.exe";
const MSI: &str = "Rekey_0.2.0_x64.msi";
const RUNNING: &str = "0.1.0";

type Routes = Arc<Mutex<HashMap<String, (u16, Vec<u8>)>>>;

/// A fake GitHub on 127.0.0.1 that answers each path from `routes`, and 404 otherwise.
struct Fake {
    base: String,
    routes: Routes,
}

impl Fake {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let routes: Routes = Arc::default();
        let shared = Arc::clone(&routes);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                serve(&stream, &shared);
            }
        });
        Self { base, routes }
    }

    fn set(&self, path: &str, status: u16, body: impl Into<Vec<u8>>) {
        self.routes
            .lock()
            .unwrap()
            .insert(path.to_owned(), (status, body.into()));
    }

    fn source(&self) -> Source {
        Source {
            latest_url: format!("{}/repos/uvw/rekey/releases/latest", self.base),
            download_prefix: format!("{}/uvw/rekey/releases/download/", self.base),
            page_prefix: format!("{}/uvw/rekey/releases/", self.base),
        }
    }

    /// Publishes v0.2.0 with both installers, their signatures, and `checksums.txt`.
    fn publish(&self) {
        let download = "/uvw/rekey/releases/download/v0.2.0";
        let names = [
            SETUP,
            MSI,
            &format!("{SETUP}.minisig"),
            &format!("{MSI}.minisig"),
            "checksums.txt",
        ];
        let assets: Vec<String> = names
            .iter()
            .map(|name| {
                format!(
                    r#"{{"name":"{name}","size":21,"browser_download_url":"{}{download}/{name}"}}"#,
                    self.base
                )
            })
            .collect();
        let json = format!(
            r#"{{"tag_name":"v0.2.0","html_url":"{}/uvw/rekey/releases/tag/v0.2.0","draft":false,"prerelease":false,"assets":[{}]}}"#,
            self.base,
            assets.join(",")
        );
        self.set("/repos/uvw/rekey/releases/latest", 200, json);
        self.set(&format!("{download}/{SETUP}"), 200, DATA);
        self.set(&format!("{download}/{MSI}"), 200, DATA);
        self.set(&format!("{download}/{SETUP}.minisig"), 200, SETUP_SIG);
        self.set(&format!("{download}/{MSI}.minisig"), 200, MSI_SIG);
        let hash = sha256_hex(DATA);
        self.set(
            &format!("{download}/checksums.txt"),
            200,
            format!("{hash}  {SETUP}\n{hash}  {MSI}\n"),
        );
    }
}

fn serve(stream: &TcpStream, routes: &Routes) {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let path = line.split(' ').nth(1).unwrap_or_default().to_owned();
    loop {
        let mut header = String::new();
        match reader.read_line(&mut header) {
            Ok(0) | Err(_) => break,
            Ok(_) if header == "\r\n" => break,
            Ok(_) => {}
        }
    }
    let (status, body) = routes
        .lock()
        .unwrap()
        .get(&path)
        .cloned()
        .unwrap_or((404, b"{\"message\":\"Not Found\"}".to_vec()));
    let mut stream = stream;
    let _ = write!(
        stream,
        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(&body);
}

fn client() -> Client {
    Client::insecure_for_tests(RUNNING)
}

fn running() -> Version {
    Version::parse(RUNNING).unwrap()
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join("rekey-update-tests")
        .join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn available(fake: &Fake) -> rekey_update::Release {
    match check(&client(), &fake.source(), running()).unwrap() {
        Outcome::Available(release) => release,
        Outcome::UpToDate => panic!("expected an update"),
    }
}

#[test]
fn finds_a_newer_release() {
    let fake = Fake::start();
    fake.publish();
    let release = available(&fake);
    assert_eq!(release.version.to_string(), "0.2.0");
    assert_eq!(release.assets.len(), 5);
}

#[test]
fn the_same_or_an_older_release_is_no_update() {
    let fake = Fake::start();
    fake.publish();
    for version in ["0.2.0", "0.3.0"] {
        let outcome = check(&client(), &fake.source(), Version::parse(version).unwrap());
        assert_eq!(outcome.unwrap(), Outcome::UpToDate, "running {version}");
    }
}

#[test]
fn no_published_release_is_its_own_answer() {
    let fake = Fake::start();
    let error = check(&client(), &fake.source(), running()).unwrap_err();
    assert!(matches!(error, Error::NoRelease), "{error}");
    fake.set("/repos/uvw/rekey/releases/latest", 503, "busy");
    let error = check(&client(), &fake.source(), running()).unwrap_err();
    assert!(matches!(error, Error::Status(503)), "{error}");
    fake.set("/repos/uvw/rekey/releases/latest", 200, "<html>");
    let error = check(&client(), &fake.source(), running()).unwrap_err();
    assert!(matches!(error, Error::Invalid(_)), "{error}");
}

#[test]
fn an_unreachable_server_is_a_network_error() {
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let source = Source {
        latest_url: format!("http://127.0.0.1:{port}/repos/uvw/rekey/releases/latest"),
        ..Source::github()
    };
    let error = check(&client(), &source, running()).unwrap_err();
    assert!(matches!(error, Error::Network(_)), "{error}");
}

#[test]
fn the_real_client_refuses_plain_http() {
    let fake = Fake::start();
    fake.publish();
    let error = check(&Client::new(RUNNING), &fake.source(), running()).unwrap_err();
    assert!(matches!(error, Error::Network(_)), "{error}");
}

#[test]
fn downloads_and_verifies_each_installer() {
    let fake = Fake::start();
    fake.publish();
    let release = available(&fake);
    let dir = scratch("download");
    for (install, name) in [(Install::Setup, SETUP), (Install::Msi, MSI)] {
        let download = download(&client(), &release, install, &dir, &[TEST_KEY]).unwrap();
        assert_eq!(download.path, dir.join(name));
        assert_eq!(std::fs::read(&download.path).unwrap(), DATA);
    }
    let error = download(&client(), &release, Install::Portable, &dir, &[TEST_KEY]).unwrap_err();
    assert!(matches!(error, Error::Portable), "{error}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_tampered_installer_is_never_saved() {
    let fake = Fake::start();
    fake.publish();
    let release = available(&fake);
    let download_path = format!("/uvw/rekey/releases/download/v0.2.0/{SETUP}");
    let dir = scratch("tampered");

    fake.set(&download_path, 200, "evil installer\n");
    let error = download(&client(), &release, Install::Setup, &dir, &[TEST_KEY]).unwrap_err();
    assert!(matches!(error, Error::Checksum), "{error}");

    // The attacker also rewrote checksums.txt, so only the signature stands in the way.
    fake.set(
        "/uvw/rekey/releases/download/v0.2.0/checksums.txt",
        200,
        format!("{}  {SETUP}\n", sha256_hex(b"evil installer\n")),
    );
    let error = download(&client(), &release, Install::Setup, &dir, &[TEST_KEY]).unwrap_err();
    assert!(matches!(error, Error::Signature(_)), "{error}");
    assert!(!dir.join(SETUP).exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_signature_for_another_file_or_key_fails() {
    let fake = Fake::start();
    fake.publish();
    let release = available(&fake);
    let dir = scratch("wrong-signature");
    fake.set(
        &format!("/uvw/rekey/releases/download/v0.2.0/{SETUP}.minisig"),
        200,
        MSI_SIG,
    );
    let error = download(&client(), &release, Install::Setup, &dir, &[TEST_KEY]).unwrap_err();
    assert!(matches!(error, Error::Signature(_)), "{error}");
    let error = download(
        &client(),
        &release,
        Install::Msi,
        &dir,
        rekey_update::RELEASE_KEYS,
    )
    .unwrap_err();
    assert!(matches!(error, Error::Signature(_)), "{error}");
    assert!(!dir.exists() || std::fs::read_dir(&dir).unwrap().next().is_none());
}

#[test]
fn a_missing_signature_stops_the_download() {
    let fake = Fake::start();
    fake.publish();
    let mut release = available(&fake);
    release
        .assets
        .retain(|asset| !asset.name.ends_with(".minisig"));
    let error = download(
        &client(),
        &release,
        Install::Setup,
        &scratch("unsigned"),
        &[TEST_KEY],
    )
    .unwrap_err();
    assert!(matches!(error, Error::MissingAsset(ref name) if name.ends_with(".minisig")));
}

/// A package manager's feed goes through the same client as GitHub: a 404 means it has no
/// package yet, and any other failure is a message for the log, never a version.
#[test]
fn reads_a_package_managers_version_and_treats_failures_as_none() {
    let fake = Fake::start();
    let url = |path: &str| format!("{}{path}", fake.base);
    fake.set(
        "/choco",
        200,
        include_str!("fixtures/chocolatey-approved.xml"),
    );
    fake.set("/scoop", 200, include_str!("fixtures/scoop-manifest.json"));
    fake.set("/down", 503, "busy");
    fake.set("/html", 200, "<html>Sign in</html>");
    let client = client();
    let found = |manager, path| packaged_version(&client, manager, &url(path));
    assert_eq!(
        found(Manager::Chocolatey, "/choco"),
        Ok(Version::parse("1.8.2"))
    );
    assert_eq!(found(Manager::Scoop, "/scoop"), Ok(Version::parse("2.8.0")));
    assert_eq!(found(Manager::Scoop, "/missing"), Ok(None));
    assert_eq!(found(Manager::Chocolatey, "/missing"), Ok(None));
    assert!(found(Manager::Chocolatey, "/down").is_err());
    assert!(found(Manager::Chocolatey, "/html").is_err());
    assert!(found(Manager::Scoop, "/html").is_err());
    assert!(
        packaged_version(&client, Manager::Scoop, "http://127.0.0.1:9/rekey.json").is_err(),
        "nothing listens on port 9"
    );
}
