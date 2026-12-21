//! The client takes the Windows proxy setting, as Internet Options writes it. The test points
//! this process's `HKEY_CURRENT_USER` at a scratch key, so the user's own setting is never
//! read or changed.

#![allow(unsafe_code)]

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::ptr::{null, null_mut};

use rekey_update::Client;
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_ALL_ACCESS, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegOverridePredefKey, RegSetValueExW,
};

const SETTINGS: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn create(parent: HKEY, path: &str) -> HKEY {
    let path = wide(path);
    let mut key: HKEY = null_mut();
    // SAFETY: the path is NUL-terminated and `key` outlives the call.
    let status = unsafe {
        RegCreateKeyExW(
            parent,
            path.as_ptr(),
            0,
            null(),
            REG_OPTION_NON_VOLATILE,
            KEY_ALL_ACCESS,
            null(),
            &raw mut key,
            null_mut(),
        )
    };
    assert_eq!(status, ERROR_SUCCESS);
    key
}

fn set(key: HKEY, name: &str, kind: u32, data: &[u8]) {
    let name = wide(name);
    // SAFETY: the name is NUL-terminated and the length matches `data`.
    let status = unsafe {
        RegSetValueExW(
            key,
            name.as_ptr(),
            0,
            kind,
            data.as_ptr(),
            u32::try_from(data.len()).unwrap(),
        )
    };
    assert_eq!(status, ERROR_SUCCESS);
}

/// `HKEY_CURRENT_USER` redirected to a scratch key until dropped, which deletes the key.
struct ScratchUser {
    path: String,
    key: HKEY,
}

impl ScratchUser {
    fn new() -> Self {
        let path = format!(r"Software\rekey-proxy-test-{}", std::process::id());
        let key = create(HKEY_CURRENT_USER, &path);
        // SAFETY: `key` is open; the override lasts until it's undone in `drop`.
        assert_eq!(
            unsafe { RegOverridePredefKey(HKEY_CURRENT_USER, key) },
            ERROR_SUCCESS
        );
        Self { path, key }
    }
}

impl Drop for ScratchUser {
    fn drop(&mut self) {
        let path = wide(&self.path);
        // SAFETY: `self.key` is the open key `new` created, and `path` is NUL-terminated.
        unsafe {
            RegOverridePredefKey(HKEY_CURRENT_USER, null_mut());
            RegCloseKey(self.key);
            RegDeleteTreeW(HKEY_CURRENT_USER, path.as_ptr());
        }
    }
}

#[test]
fn requests_go_through_the_windows_proxy() {
    let variables = [
        "ALL_PROXY",
        "all_proxy",
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
    ];
    if variables
        .iter()
        .any(|name| std::env::var_os(name).is_some())
    {
        eprintln!("skipped: a proxy variable is set, and it wins over the Windows setting");
        return;
    }
    let proxy = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = proxy.local_addr().unwrap().to_string();
    // ureq tunnels through the proxy with CONNECT, then sends the request inside the tunnel.
    let seen = std::thread::spawn(move || {
        let (stream, _) = proxy.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut writer = stream;
        let connect = read_head(&mut reader);
        writer
            .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
            .unwrap();
        let request = read_head(&mut reader);
        writer
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
            .unwrap();
        (connect, request)
    });

    let user = ScratchUser::new();
    let settings = create(HKEY_CURRENT_USER, SETTINGS);
    set(settings, "ProxyEnable", REG_DWORD, &1u32.to_le_bytes());
    let server: Vec<u8> = wide(&address)
        .iter()
        .flat_map(|unit| unit.to_le_bytes())
        .collect();
    set(settings, "ProxyServer", REG_SZ, &server);
    // SAFETY: the key came from RegCreateKeyExW.
    unsafe { RegCloseKey(settings) };
    let client = Client::insecure_for_tests("0.0.0");
    drop(user);

    let body = client.get("http://rekey.invalid/", "*/*", 100).unwrap();
    assert_eq!(body, b"ok");
    let (connect, request) = seen.join().unwrap();
    assert!(
        connect.starts_with("CONNECT rekey.invalid:80 "),
        "{connect:?}"
    );
    assert!(request.starts_with("GET / "), "{request:?}");
}

/// Reads a request's head and returns its first line.
fn read_head(reader: &mut impl BufRead) -> String {
    let mut first = String::new();
    reader.read_line(&mut first).unwrap();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
            return first;
        }
    }
}
