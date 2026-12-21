//! A small blocking HTTPS client. TLS goes through Windows' own Schannel and certificate
//! store, so rekey ships no TLS library and trusts what Windows trusts.
//!
//! The proxy comes from `ALL_PROXY`, `HTTPS_PROXY`, or `HTTP_PROXY`, then from the Windows
//! setting (`ProxyEnable` and `ProxyServer`). A setup script (PAC), a list with one proxy per
//! protocol, and a proxy that asks for a password don't work.

use std::time::Duration;

use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use crate::Error;

#[derive(Debug)]
pub struct Client {
    agent: ureq::Agent,
}

impl Client {
    /// A client for GitHub, which refuses plain HTTP, redirects included. The installer
    /// tests' build speaks plain HTTP to its fake GitHub on 127.0.0.1.
    pub fn new(version: &str) -> Self {
        Self::build(version, !cfg!(feature = "install-test"))
    }

    /// A client that also speaks plain HTTP, for tests against a local server.
    pub fn insecure_for_tests(version: &str) -> Self {
        Self::build(version, false)
    }

    fn build(version: &str, https_only: bool) -> Self {
        let tls = TlsConfig::builder()
            .provider(TlsProvider::NativeTls)
            .root_certs(RootCerts::PlatformVerifier)
            .build();
        let agent = ureq::Agent::config_builder()
            .https_only(https_only)
            .tls_config(tls)
            .user_agent(format!("rekey/{version}"))
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_global(Some(Duration::from_secs(300)))
            .max_redirects(5)
            .build()
            .new_agent();
        Self { agent }
    }

    /// Fetches `url`, refusing a body over `limit` bytes.
    ///
    /// # Errors
    /// [`Error::Status`] for an answer other than 200, [`Error::Network`] for anything that
    /// stops the request or the body.
    pub fn get(&self, url: &str, accept: &str, limit: u64) -> Result<Vec<u8>, Error> {
        let mut response = self
            .agent
            .get(url)
            .header("Accept", accept)
            .header("X-GitHub-Api-Version", "2022-11-28")
            .call()
            .map_err(network)?;
        response
            .body_mut()
            .with_config()
            .limit(limit)
            .read_to_vec()
            .map_err(network)
    }
}

fn network(error: ureq::Error) -> Error {
    match error {
        ureq::Error::StatusCode(code) => Error::Status(code),
        other => Error::Network(other.to_string()),
    }
}
