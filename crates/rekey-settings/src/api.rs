//! Answers the page's requests: the page's three files and a small JSON API.
//!
//! `WebView2` hands the host a request's URI, method, and headers but not its body, so every
//! API call carries its arguments in the query string. Calls that change something are POSTs
//! and answer with the new state, so the page always draws what's on disk.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use rekey_core::ipc::DaemonFlags;
use rekey_core::{Config, Games, Groups};

use crate::autostart::Status as Autostart;
use crate::store::{self, EditError};

pub const ORIGIN: &str = "https://rekey.invalid";

const PAGE: &str = include_str!("page/page.html");
const STYLE: &str = include_str!("page/page.css");
const SCRIPT: &str = include_str!("page/page.js");
const ICON: &str = include_str!("../../../assets/icon/icon.svg");

const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; \
                   img-src 'self' data:; base-uri 'none'; form-action 'none'; \
                   frame-ancestors 'none'";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Daemon {
    Running,
    Paused,
    PausedForGame,
    NotRunning,
}

impl Daemon {
    fn name(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Paused => "paused",
            Self::PausedForGame => "game",
            Self::NotRunning => "off",
        }
    }
}

/// The system accent for each theme, as `0xRRGGBB`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Accent {
    pub light: u32,
    pub dark: u32,
}

/// Another keyboard tool that remaps the same keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Conflict {
    PowerToys,
    /// The file name of the process that runs the script.
    AutoHotkey(String),
}

/// The "Run as administrator" switch: whether the task exists, whether a change waits for
/// the UAC prompt, and why the last change failed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Admin {
    pub on: bool,
    pub pending: bool,
    pub error: Option<String>,
}

/// What the API needs from Windows and the daemon.
pub trait System {
    fn daemon(&self) -> Daemon;
    /// How the daemon runs, or the default when it isn't running.
    fn daemon_flags(&self) -> DaemonFlags;
    fn set_paused(&self, paused: bool) -> Result<(), String>;
    fn start_daemon(&self) -> Result<(), String>;
    fn autostart(&self) -> Autostart;
    fn set_autostart(&self, on: bool) -> Result<(), String>;
    fn open_file(&self, path: &Path) -> Result<(), String>;
    fn accent(&self) -> Option<Accent>;
    fn conflicts(&self) -> Vec<Conflict>;
    fn admin(&self) -> Admin;
    /// Opens the system's Open dialog for a program, without waiting for it.
    fn browse(&self) -> Result<(), String>;
    /// Whether the dialog is open, and the path the user chose since the last call.
    fn picked(&self) -> (bool, Option<String>);
    /// Starts changing the switch. The state reports the outcome.
    fn set_admin(&self, on: bool) -> Result<(), String>;
}

#[derive(Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: String,
    pub headers: Vec<(&'static str, &'static str)>,
}

impl Response {
    fn new(status: u16, content_type: &'static str, body: String) -> Self {
        Self {
            status,
            content_type,
            body,
            headers: vec![
                ("Cache-Control", "no-store"),
                ("X-Content-Type-Options", "nosniff"),
            ],
        }
    }

    fn json(status: u16, body: String) -> Self {
        Self::new(status, "application/json; charset=utf-8", body)
    }

    pub fn reason(&self) -> &'static str {
        match self.status {
            200 => "OK",
            400 => "Bad Request",
            404 => "Not Found",
            405 => "Method Not Allowed",
            409 => "Conflict",
            _ => "Internal Server Error",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Route {
    Page,
    Style,
    Script,
    Icon,
    State,
    Set { key: String, on: bool },
    AddGame(String),
    RemoveGame(String),
    Autostart(bool),
    Admin(bool),
    Browse,
    Pause(bool),
    OpenConfig,
    Start,
}

#[derive(Debug, PartialEq, Eq)]
enum Error {
    NotFound,
    Method,
    BadRequest(String),
    Conflict(String),
    Failed(String),
}

impl From<EditError> for Error {
    fn from(error: EditError) -> Self {
        match error {
            EditError::Invalid(message) => Self::Conflict(message),
            EditError::Rejected(message) => Self::BadRequest(message),
            EditError::Io(message) => Self::Failed(message),
        }
    }
}

pub struct Api<S> {
    system: S,
    config: PathBuf,
}

impl<S: System> Api<S> {
    pub fn new(system: S, config: PathBuf) -> Self {
        Self { system, config }
    }

    pub fn handle(&self, method: &str, uri: &str) -> Response {
        match route(method, uri).and_then(|route| self.run(route)) {
            Ok(response) => response,
            Err(error) => error_response(&error),
        }
    }

    fn run(&self, route: Route) -> Result<Response, Error> {
        match route {
            Route::Page => {
                let mut response = Response::new(200, "text/html; charset=utf-8", PAGE.into());
                response.headers.push(("Content-Security-Policy", CSP));
                return Ok(response);
            }
            Route::Style => return Ok(Response::new(200, "text/css; charset=utf-8", STYLE.into())),
            Route::Script => {
                return Ok(Response::new(
                    200,
                    "text/javascript; charset=utf-8",
                    SCRIPT.into(),
                ));
            }
            Route::Icon => return Ok(Response::new(200, "image/svg+xml", ICON.into())),
            Route::State => {}
            Route::Set { key, on } => {
                store::edit(&self.config, |config| set_flag(config, &key, on))?;
            }
            Route::AddGame(name) => store::edit(&self.config, |config| add_game(config, &name))?,
            Route::RemoveGame(name) => store::edit(&self.config, |config| {
                remove_game(config, &name);
                Ok(())
            })?,
            Route::Autostart(on) => self.system.set_autostart(on).map_err(Error::Failed)?,
            Route::Admin(on) => self.system.set_admin(on).map_err(Error::Conflict)?,
            Route::Browse => self.system.browse().map_err(Error::Conflict)?,
            Route::Pause(on) => self.system.set_paused(on).map_err(Error::Failed)?,
            Route::OpenConfig => {
                store::create(&self.config).map_err(|e| Error::Failed(e.to_string()))?;
                self.system.open_file(&self.config).map_err(Error::Failed)?;
            }
            Route::Start => self.system.start_daemon().map_err(Error::Failed)?,
        }
        Ok(Response::json(200, self.state()))
    }

    fn state(&self) -> String {
        let loaded = store::load(&self.config);
        let config = loaded.as_ref().cloned().unwrap_or_default();
        let mut out = String::from("{");
        field(&mut out, "version", &string(env!("CARGO_PKG_VERSION")));
        field(&mut out, "daemon", &string(self.system.daemon().name()));
        let flags = self.system.daemon_flags();
        field(&mut out, "tracing", &flags.tracing.to_string());
        field(&mut out, "elevated", &flags.elevated.to_string());
        let (autostart, other) = match self.system.autostart() {
            Autostart::On => ("on", None),
            Autostart::Off => ("off", None),
            Autostart::Disabled => ("disabled", None),
            Autostart::OtherCopy(path) => ("other", Some(path)),
        };
        field(&mut out, "autostart", &string(autostart));
        field(
            &mut out,
            "autostartPath",
            &other.map_or_else(|| "null".to_owned(), |p| string(&p)),
        );
        let accent = self.system.accent().map_or_else(
            || "null".to_owned(),
            |accent| {
                format!(
                    "{{\"light\":\"#{:06x}\",\"dark\":\"#{:06x}\"}}",
                    accent.light, accent.dark
                )
            },
        );
        field(&mut out, "accent", &accent);
        let conflicts: Vec<String> = self
            .system
            .conflicts()
            .into_iter()
            .map(|conflict| match conflict {
                Conflict::PowerToys => "{\"kind\":\"powertoys\"}".to_owned(),
                Conflict::AutoHotkey(program) => {
                    format!(
                        "{{\"kind\":\"autohotkey\",\"program\":{}}}",
                        string(&program)
                    )
                }
            })
            .collect();
        field(&mut out, "conflicts", &format!("[{}]", conflicts.join(",")));
        let (browsing, picked) = self.system.picked();
        field(&mut out, "browsing", &browsing.to_string());
        field(
            &mut out,
            "picked",
            &picked.map_or_else(|| "null".to_owned(), |p| string(&p)),
        );
        let admin = self.system.admin();
        let error = admin
            .error
            .map_or_else(|| "null".to_owned(), |e| string(&e));
        field(
            &mut out,
            "admin",
            &format!(
                "{{\"on\":{},\"pending\":{},\"error\":{error}}}",
                admin.on, admin.pending
            ),
        );
        field(
            &mut out,
            "configPath",
            &string(&self.config.display().to_string()),
        );
        let error = loaded
            .err()
            .map_or_else(|| "null".to_owned(), |e| string(&e));
        field(&mut out, "configError", &error);
        let mut flags = String::from("{");
        for (key, on) in flags_of(&config) {
            field(&mut flags, key, &on.to_string());
        }
        flags.push('}');
        field(&mut out, "flags", &flags);
        let games: Vec<String> = config.games.programs.iter().map(|p| string(p)).collect();
        field(&mut out, "games", &format!("[{}]", games.join(",")));
        out.push('}');
        out
    }
}

fn error_response(error: &Error) -> Response {
    let (status, message) = match error {
        Error::NotFound => (404, "Not found."),
        Error::Method => (405, "Wrong method."),
        Error::BadRequest(message) => (400, message.as_str()),
        Error::Conflict(message) => (409, message.as_str()),
        Error::Failed(message) => (500, message.as_str()),
    };
    Response::json(status, format!("{{\"error\":{}}}", string(message)))
}

fn field(out: &mut String, key: &str, value: &str) {
    if !out.ends_with('{') {
        out.push(',');
    }
    let _ = write!(out, "{}:{value}", string(key));
}

/// A JSON string literal.
fn string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn route(method: &str, uri: &str) -> Result<Route, Error> {
    let rest = uri.strip_prefix(ORIGIN).ok_or(Error::NotFound)?;
    let rest = rest.split('#').next().unwrap_or_default();
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let query = parse_query(query)?;
    let route = match path {
        "" | "/" => Route::Page,
        "/page.css" => Route::Style,
        "/page.js" => Route::Script,
        "/icon.svg" => Route::Icon,
        "/api/state" => Route::State,
        "/api/set" => Route::Set {
            key: param(&query, "key")?.to_owned(),
            on: flag(&query, "on")?,
        },
        "/api/games/add" => Route::AddGame(param(&query, "name")?.to_owned()),
        "/api/games/remove" => Route::RemoveGame(param(&query, "name")?.to_owned()),
        "/api/autostart" => Route::Autostart(flag(&query, "on")?),
        "/api/admin" => Route::Admin(flag(&query, "on")?),
        "/api/browse" => Route::Browse,
        "/api/pause" => Route::Pause(flag(&query, "on")?),
        "/api/open-config" => Route::OpenConfig,
        "/api/start" => Route::Start,
        _ => return Err(Error::NotFound),
    };
    let reads = matches!(
        route,
        Route::Page | Route::Style | Route::Script | Route::Icon | Route::State
    );
    let expected = if reads { "GET" } else { "POST" };
    if method.eq_ignore_ascii_case(expected) {
        Ok(route)
    } else {
        Err(Error::Method)
    }
}

fn parse_query(query: &str) -> Result<Vec<(String, String)>, Error> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            Ok((decode(key)?, decode(value)?))
        })
        .collect()
}

/// Decodes `application/x-www-form-urlencoded` text, as `URLSearchParams` writes it.
fn decode(text: &str) -> Result<String, Error> {
    let bad = || Error::BadRequest("The request isn't encoded right.".to_owned());
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' => {
                let hex = bytes.get(i + 1..i + 3).ok_or_else(bad)?;
                if !hex.iter().all(u8::is_ascii_hexdigit) {
                    return Err(bad());
                }
                let hex = std::str::from_utf8(hex).map_err(|_| bad())?;
                out.push(u8::from_str_radix(hex, 16).map_err(|_| bad())?);
                i += 2;
            }
            byte => out.push(byte),
        }
        i += 1;
    }
    String::from_utf8(out).map_err(|_| bad())
}

fn param<'a>(query: &'a [(String, String)], name: &str) -> Result<&'a str, Error> {
    query
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
        .ok_or_else(|| Error::BadRequest(format!("The request has no {name}.")))
}

fn flag(query: &[(String, String)], name: &str) -> Result<bool, Error> {
    match param(query, name)? {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(Error::BadRequest(format!("{name} must be true or false."))),
    }
}

/// Every on/off setting in the config, keyed as the page names them.
fn flags_of(config: &Config) -> [(&'static str, bool); 12] {
    let Groups {
        cmd_as_ctrl,
        text_navigation,
        apps_windows,
        system,
        win_key_chord,
        typography,
        language_switch,
        finder_keys,
        terminal_copy,
    } = config.groups;
    let Games {
        enabled,
        pause_in_game_libraries,
        pause_in_full_screen,
        ..
    } = config.games;
    [
        ("cmd_as_ctrl", cmd_as_ctrl),
        ("text_navigation", text_navigation),
        ("apps_windows", apps_windows),
        ("system", system),
        ("win_key_chord", win_key_chord),
        ("typography", typography),
        ("language_switch", language_switch),
        ("finder_keys", finder_keys),
        ("terminal_copy", terminal_copy),
        ("games_enabled", enabled),
        ("pause_in_game_libraries", pause_in_game_libraries),
        ("pause_in_full_screen", pause_in_full_screen),
    ]
}

fn set_flag(config: &mut Config, key: &str, on: bool) -> Result<(), String> {
    let (groups, games) = (&mut config.groups, &mut config.games);
    let slot = match key {
        "cmd_as_ctrl" => &mut groups.cmd_as_ctrl,
        "text_navigation" => &mut groups.text_navigation,
        "apps_windows" => &mut groups.apps_windows,
        "system" => &mut groups.system,
        "win_key_chord" => &mut groups.win_key_chord,
        "typography" => &mut groups.typography,
        "language_switch" => &mut groups.language_switch,
        "finder_keys" => &mut groups.finder_keys,
        "terminal_copy" => &mut groups.terminal_copy,
        "games_enabled" => &mut games.enabled,
        "pause_in_game_libraries" => &mut games.pause_in_game_libraries,
        "pause_in_full_screen" => &mut games.pause_in_full_screen,
        _ => return Err(format!("There's no setting called {key}.")),
    };
    *slot = on;
    Ok(())
}

/// Checks an entry for "Apps that pause Rekey": a file name, a full path, or a folder, kept
/// as typed. A bare name without an extension gets `.exe`.
fn program_name(input: &str) -> Result<String, String> {
    let entry = input.trim().trim_matches('"').trim();
    if entry.is_empty() {
        return Err("Type an app's file name, full path, or folder, such as cs2.exe.".to_owned());
    }
    // Control and direction-override characters could make the list show a different name
    // from the one stored, so the message doesn't repeat the entry.
    if entry.chars().any(|c| c.is_control() || is_bidi_control(c)) {
        return Err("That isn't a valid file name.".to_owned());
    }
    if entry.len() > 1024 {
        return Err("That path is too long.".to_owned());
    }
    if !entry.contains(['\\', '/']) {
        if !valid_component(entry) {
            return Err(format!("{entry} isn't a valid file name."));
        }
        return Ok(if entry.contains('.') {
            entry.to_owned()
        } else {
            format!("{entry}.exe")
        });
    }
    let bytes = entry.as_bytes();
    let drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    let share = entry.starts_with("\\\\") || entry.starts_with("//");
    if !drive && !share {
        return Err("Use a full path that starts with a drive, such as D:\\Games.".to_owned());
    }
    let rest = if drive { &entry[3..] } else { &entry[2..] };
    if !rest
        .split(['\\', '/'])
        .filter(|part| !part.is_empty())
        .all(valid_component)
    {
        return Err(format!("{entry} isn't a valid path."));
    }
    Ok(entry.to_owned())
}

/// One file or folder name. Windows drops trailing dots, so `cs2.exe.` never matches a
/// program.
fn valid_component(name: &str) -> bool {
    !name.chars().any(|c| "<>:\"|?*".contains(c)) && !name.ends_with('.') && name.len() <= 255
}

/// Entries compare without case and with either slash.
fn same_entry(a: &str, b: &str) -> bool {
    let normalize = |entry: &str| entry.trim().replace('/', "\\").to_lowercase();
    normalize(a) == normalize(b)
}

fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn add_game(config: &mut Config, input: &str) -> Result<(), String> {
    let name = program_name(input)?;
    let programs = &mut config.games.programs;
    if programs.iter().any(|p| same_entry(p, &name)) {
        return Err(format!("{name} is already on the list."));
    }
    programs.push(name);
    Ok(())
}

fn remove_game(config: &mut Config, name: &str) {
    config.games.programs.retain(|p| !same_entry(p, name));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[derive(Default)]
    struct Fake {
        daemon: Cell<Option<Daemon>>,
        autostart: RefCell<Option<Autostart>>,
        opened: RefCell<Vec<PathBuf>>,
        started: Cell<u32>,
        conflicts: RefCell<Vec<Conflict>>,
        admin: RefCell<Admin>,
        picked: RefCell<Option<String>>,
    }

    impl System for &Fake {
        fn daemon(&self) -> Daemon {
            self.daemon.get().unwrap_or(Daemon::NotRunning)
        }
        fn daemon_flags(&self) -> DaemonFlags {
            DaemonFlags {
                tracing: self.daemon.get() == Some(Daemon::Running),
                elevated: false,
            }
        }
        fn set_paused(&self, paused: bool) -> Result<(), String> {
            match self.daemon.get() {
                None | Some(Daemon::NotRunning) => Err("rekey isn't running.".to_owned()),
                Some(_) => {
                    let state = if paused {
                        Daemon::Paused
                    } else {
                        Daemon::Running
                    };
                    self.daemon.set(Some(state));
                    Ok(())
                }
            }
        }
        fn start_daemon(&self) -> Result<(), String> {
            self.started.set(self.started.get() + 1);
            Ok(())
        }
        fn autostart(&self) -> Autostart {
            self.autostart.borrow().clone().unwrap_or(Autostart::Off)
        }
        fn set_autostart(&self, on: bool) -> Result<(), String> {
            let status = if on { Autostart::On } else { Autostart::Off };
            *self.autostart.borrow_mut() = Some(status);
            Ok(())
        }
        fn open_file(&self, path: &Path) -> Result<(), String> {
            self.opened.borrow_mut().push(path.to_owned());
            Ok(())
        }
        fn conflicts(&self) -> Vec<Conflict> {
            self.conflicts.borrow().clone()
        }
        fn admin(&self) -> Admin {
            self.admin.borrow().clone()
        }
        fn browse(&self) -> Result<(), String> {
            *self.picked.borrow_mut() = Some(r"D:\Games\cs2.exe".to_owned());
            Ok(())
        }
        fn picked(&self) -> (bool, Option<String>) {
            (false, self.picked.borrow_mut().take())
        }
        fn set_admin(&self, on: bool) -> Result<(), String> {
            let mut admin = self.admin.borrow_mut();
            if admin.pending {
                return Err("busy".to_owned());
            }
            *admin = Admin {
                on,
                pending: true,
                error: None,
            };
            Ok(())
        }
        fn accent(&self) -> Option<Accent> {
            Some(Accent {
                light: 0x00_5f_b8,
                dark: 0x60_cd_ff,
            })
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join("rekey-settings-tests")
            .join(format!("api-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("config.toml")
    }

    fn url(path: &str) -> String {
        format!("{ORIGIN}{path}")
    }

    #[test]
    fn routes_reads_and_writes() {
        assert_eq!(route("GET", &url("/")), Ok(Route::Page));
        assert_eq!(route("GET", ORIGIN), Ok(Route::Page));
        assert_eq!(route("GET", &url("/page.js")), Ok(Route::Script));
        assert_eq!(route("GET", &url("/icon.svg")), Ok(Route::Icon));
        assert_eq!(route("GET", &url("/api/state?x=1#top")), Ok(Route::State));
        assert_eq!(
            route("POST", &url("/api/set?key=typography&on=false")),
            Ok(Route::Set {
                key: "typography".into(),
                on: false
            })
        );
        assert_eq!(
            route("POST", &url("/api/games/add?name=Rocket+League.exe")),
            Ok(Route::AddGame("Rocket League.exe".into()))
        );
        assert_eq!(
            route("POST", &url("/api/pause?on=true")),
            Ok(Route::Pause(true))
        );
        assert_eq!(route("post", &url("/api/start")), Ok(Route::Start));
    }

    #[test]
    fn rejects_wrong_requests() {
        assert_eq!(route("GET", "https://example.com/"), Err(Error::NotFound));
        assert_eq!(route("GET", &url("/api/nope")), Err(Error::NotFound));
        assert_eq!(route("GET", &url("/api/start")), Err(Error::Method));
        assert_eq!(route("POST", &url("/api/state")), Err(Error::Method));
        assert!(matches!(
            route("POST", &url("/api/pause?on=yes")),
            Err(Error::BadRequest(_))
        ));
        assert!(matches!(
            route("POST", &url("/api/set?on=true")),
            Err(Error::BadRequest(_))
        ));
        assert!(matches!(
            route("POST", &url("/api/games/add?name=%E2%28")),
            Err(Error::BadRequest(_))
        ));
    }

    #[test]
    fn decodes_queries() {
        assert_eq!(decode("a+b%20c%2Bd").unwrap(), "a b c+d");
        assert_eq!(decode("%D0%B8%D0%B3%D1%80%D0%B0.exe").unwrap(), "игра.exe");
        assert!(decode("%2").is_err());
        assert!(decode("%+1").is_err());
        assert!(decode("%zz").is_err());
    }

    #[test]
    fn every_flag_can_be_set() {
        let mut config = Config::default();
        for (key, _) in flags_of(&Config::default()) {
            set_flag(&mut config, key, false).unwrap();
        }
        assert!(flags_of(&config).iter().all(|(_, on)| !on));
        assert!(set_flag(&mut config, "programs", true).is_err());
    }

    #[test]
    fn game_entries_are_checked_and_kept_as_typed() {
        assert_eq!(program_name(" cs2.exe ").unwrap(), "cs2.exe");
        assert_eq!(program_name("eldenring").unwrap(), "eldenring.exe");
        assert_eq!(
            program_name(r#""D:\Games\Valorant\VALORANT.exe""#).unwrap(),
            r"D:\Games\Valorant\VALORANT.exe"
        );
        assert_eq!(program_name(r"D:\Games\").unwrap(), r"D:\Games\");
        assert_eq!(program_name("E:/SteamLibrary").unwrap(), "E:/SteamLibrary");
        assert_eq!(
            program_name(r"\\nas\games\x.exe").unwrap(),
            r"\\nas\games\x.exe"
        );
        for bad in [
            "  ",
            ".",
            "..",
            "a|b.exe",
            "cs2.exe.",
            r"Games\cs2.exe",
            r"D:\Games\..\x.exe",
            r"D:\Ga:mes",
            "x\u{202e}exe.gpj",
            "a\u{2066}b.exe",
            "a\u{7}.exe",
        ] {
            assert!(program_name(bad).is_err(), "{bad:?}");
        }
        assert_eq!(
            program_name("x\u{202e}exe.gpj").unwrap_err(),
            "That isn't a valid file name."
        );
    }

    #[test]
    fn games_are_added_once_and_removed_without_case() {
        let mut config = Config::default();
        add_game(&mut config, "cs2.exe").unwrap();
        assert!(add_game(&mut config, "CS2.EXE").is_err());
        add_game(&mut config, "dota2").unwrap();
        add_game(&mut config, r"D:\Games\").unwrap();
        assert!(add_game(&mut config, "d:/games/").is_err());
        assert_eq!(
            config.games.programs,
            ["cs2.exe", "dota2.exe", r"D:\Games\"]
        );
        remove_game(&mut config, "Cs2.exe");
        remove_game(&mut config, "d:/GAMES/");
        assert_eq!(config.games.programs, ["dota2.exe"]);
    }

    #[test]
    fn writes_change_the_file_and_answer_with_state() {
        let path = scratch("writes");
        let fake = Fake::default();
        let api = Api::new(&fake, path.clone());

        let response = api.handle("POST", &url("/api/set?key=pause_in_full_screen&on=true"));
        assert_eq!(response.status, 200, "{}", response.body);
        assert!(response.body.contains("\"pause_in_full_screen\":true"));
        assert!(store::load(&path).unwrap().games.pause_in_full_screen);

        let response = api.handle("POST", &url("/api/games/add?name=cs2.exe"));
        assert!(response.body.contains("\"games\":[\"cs2.exe\"]"));
        let response = api.handle("POST", &url("/api/games/add?name=cs2.exe"));
        assert_eq!(response.status, 400);
        assert_eq!(
            response.body,
            "{\"error\":\"cs2.exe is already on the list.\"}"
        );
        api.handle("POST", &url("/api/games/remove?name=cs2.exe"));
        assert_eq!(
            store::load(&path).unwrap().games.programs,
            Vec::<String>::new()
        );
    }

    #[test]
    fn state_reports_the_daemon_and_autostart() {
        let path = scratch("state");
        let fake = Fake::default();
        let api = Api::new(&fake, path);

        let body = api.handle("GET", &url("/api/state")).body;
        assert!(body.contains("\"daemon\":\"off\",\"tracing\":false,\"elevated\":false"));
        assert!(body.contains("\"autostart\":\"off\",\"autostartPath\":null"));
        assert!(body.contains("\"accent\":{\"light\":\"#005fb8\",\"dark\":\"#60cdff\"}"));
        assert!(body.contains("\"configError\":null"));
        assert!(body.contains("\"conflicts\":[]"));
        *fake.conflicts.borrow_mut() =
            vec![Conflict::PowerToys, Conflict::AutoHotkey("caps.exe".into())];
        let body = api.handle("GET", &url("/api/state")).body;
        assert!(body.contains(
            r#""conflicts":[{"kind":"powertoys"},{"kind":"autohotkey","program":"caps.exe"}]"#
        ));
        assert_eq!(api.handle("POST", &url("/api/pause?on=true")).status, 500);

        fake.daemon.set(Some(Daemon::Running));
        assert!(
            api.handle("GET", &url("/api/state"))
                .body
                .contains("\"tracing\":true")
        );
        let body = api.handle("POST", &url("/api/pause?on=true")).body;
        assert!(body.contains("\"daemon\":\"paused\""));
        let body = api.handle("POST", &url("/api/autostart?on=true")).body;
        assert!(body.contains("\"autostart\":\"on\""));
        *fake.autostart.borrow_mut() = Some(Autostart::OtherCopy(r"D:\old\rekey.exe".into()));
        let body = api.handle("GET", &url("/api/state")).body;
        assert!(body.contains(r#""autostart":"other","autostartPath":"D:\\old\\rekey.exe""#));
        api.handle("POST", &url("/api/start"));
        assert_eq!(fake.started.get(), 1);
    }

    #[test]
    fn admin_switch_reports_a_pending_change() {
        let fake = Fake::default();
        let api = Api::new(&fake, scratch("admin"));
        let body = api.handle("GET", &url("/api/state")).body;
        assert!(body.contains(r#""admin":{"on":false,"pending":false,"error":null}"#));
        let body = api.handle("POST", &url("/api/admin?on=true")).body;
        assert!(body.contains(r#""admin":{"on":true,"pending":true,"error":null}"#));
        assert_eq!(api.handle("POST", &url("/api/admin?on=false")).status, 409);
        assert_eq!(api.handle("GET", &url("/api/admin?on=true")).status, 405);
    }

    #[test]
    fn browse_reports_the_picked_path_once() {
        let fake = Fake::default();
        let api = Api::new(&fake, scratch("browse"));
        let body = api.handle("POST", &url("/api/browse")).body;
        assert!(body.contains(r#""browsing":false,"picked":"D:\\Games\\cs2.exe""#));
        let body = api.handle("GET", &url("/api/state")).body;
        assert!(body.contains(r#""picked":null"#));
    }

    #[test]
    fn invalid_config_is_reported_and_kept() {
        let path = scratch("invalid");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "[groups]\ntypography = \"yes\"\n").unwrap();
        let fake = Fake::default();
        let api = Api::new(&fake, path.clone());

        let body = api.handle("GET", &url("/api/state")).body;
        assert!(body.contains("\"configError\":\"the config file isn't valid TOML"));
        let response = api.handle("POST", &url("/api/set?key=typography&on=false"));
        assert_eq!(response.status, 409);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "[groups]\ntypography = \"yes\"\n"
        );
    }

    #[test]
    fn open_config_creates_the_file_first() {
        let path = scratch("open");
        let fake = Fake::default();
        let api = Api::new(&fake, path.clone());
        assert_eq!(api.handle("POST", &url("/api/open-config")).status, 200);
        assert!(path.exists());
        assert_eq!(*fake.opened.borrow(), [path]);
    }

    #[test]
    fn page_has_a_strict_policy() {
        let fake = Fake::default();
        let api = Api::new(&fake, scratch("page"));
        let page = api.handle("GET", &url("/"));
        assert!(page.content_type.starts_with("text/html"));
        let csp = page
            .headers
            .iter()
            .find(|(name, _)| *name == "Content-Security-Policy");
        assert!(csp.is_some_and(|(_, value)| !value.contains("unsafe")));
        assert_eq!(api.handle("GET", &url("/favicon.ico")).status, 404);
    }

    #[test]
    fn json_strings_are_escaped() {
        assert_eq!(string("a\"b\\c\nd\u{1}"), r#""a\"b\\c\nd\u0001""#);
    }
}
