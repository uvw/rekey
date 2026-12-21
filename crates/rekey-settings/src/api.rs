//! Answers the page's requests: the page's four files and a small JSON API.
//!
//! `WebView2` hands the host a request's URI, method, and headers but not its body, so every
//! API call carries its arguments in the query string. Calls that change something are POSTs
//! and answer with the new state, so the page always draws what's on disk.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use rekey_core::ipc::DaemonFlags;
use rekey_core::launcher::{self, PowerToys};
use rekey_core::{CmdSpace, Config, Exclusions, Groups, Hotkey, Mods};

use crate::autostart::Status as Autostart;
use crate::i18n::{self, Catalog, Text};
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
    PausedForExclusion,
    NotRunning,
}

impl Daemon {
    fn name(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Paused => "paused",
            Self::PausedForExclusion => "excluded",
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

/// The updater, as the General section shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Update {
    /// `checking` or `installing` while a `rekey.exe update` this window started runs, or
    /// `checking` while one started elsewhere, such as the daily check, runs.
    pub busy: Option<&'static str>,
    /// A release newer than this copy.
    pub available: Option<String>,
    /// This copy came from the ZIP, so it can only link to the release page.
    pub portable: bool,
    /// This copy runs from its Microsoft Store package, which the Store updates, so the page
    /// shows no update settings.
    pub store: bool,
    /// The package manager that installed this copy and updates it, so the page shows its
    /// command instead of Install.
    pub manager: Option<rekey_update::Manager>,
    /// When a check last reached GitHub, in Unix seconds.
    pub last_check: Option<u64>,
    /// Why the last check or install failed, in English.
    pub error: Option<String>,
    /// A stable name for the failure, such as `network` or `signature`, for the page to
    /// translate.
    pub error_kind: Option<String>,
}

/// What the API needs from Windows and the daemon.
pub trait System {
    fn daemon(&self) -> Daemon;
    /// How the daemon runs, or the default when it isn't running.
    fn daemon_flags(&self) -> DaemonFlags;
    fn set_paused(&self, paused: bool) -> Result<(), Text>;
    fn start_daemon(&self) -> Result<(), Text>;
    fn autostart(&self) -> Autostart;
    fn set_autostart(&self, on: bool) -> Result<(), Text>;
    fn open_file(&self, path: &Path) -> Result<(), Text>;
    /// Opens a web page in the default browser.
    fn open_url(&self, url: &str) -> Result<(), Text>;
    fn accent(&self) -> Option<Accent>;
    fn conflicts(&self) -> Vec<Conflict>;
    /// The `PowerToys` settings files that decide what Automatic opens.
    fn powertoys(&self) -> PowerToys;
    /// Opens the system's Open dialog for a program, without waiting for it. `labels` are
    /// its title and its two file type names.
    fn browse(&self, labels: [String; 3]) -> Result<(), Text>;
    /// Whether the dialog is open, and the path the user chose since the last call.
    fn picked(&self) -> (bool, Option<String>);
    fn update(&self) -> Update;
    /// Starts `rekey.exe update check`, or `install` for the release on offer. The state
    /// reports the outcome.
    fn start_update(&self, install: bool) -> Result<(), Text>;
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
    Set {
        key: String,
        on: bool,
    },
    AddExcluded(String),
    RemoveExcluded(String),
    Autostart(bool),
    Browse,
    Pause(bool),
    OpenConfig,
    OpenLink(String),
    Start,
    Strings,
    Language(String),
    /// The Cmd+Space setting, and the custom shortcut when the request has one.
    Launcher(CmdSpace, Option<Hotkey>),
    CheckUpdate,
    InstallUpdate,
}

#[derive(Debug, PartialEq, Eq)]
enum Error {
    NotFound,
    Method,
    BadRequest(String),
    Conflict(String),
    /// A sentence the page shows in its language, with the response's status.
    Said(u16, Text),
}

impl From<EditError> for Error {
    fn from(error: EditError) -> Self {
        match error {
            EditError::Invalid(message) => Self::Conflict(message),
            EditError::Rejected(text) => Self::Said(400, text),
            EditError::Io(message) => {
                Self::Said(500, Text::new("error.saveFailed").with("error", message))
            }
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
                let mut response = Response::new(200, "text/html; charset=utf-8", self.page());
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
            Route::AddExcluded(name) => {
                store::edit(&self.config, |config| add_excluded(config, &name))?;
            }
            Route::RemoveExcluded(name) => store::edit(&self.config, |config| {
                remove_excluded(config, &name);
                Ok(())
            })?,
            Route::Autostart(on) => self
                .system
                .set_autostart(on)
                .map_err(|t| Error::Said(500, t))?,
            Route::Browse => {
                let catalog = self.catalog();
                let labels = ["apps.dialogTitle", "apps.dialogPrograms", "apps.dialogAll"]
                    .map(|key| catalog.t(key));
                self.system
                    .browse(labels)
                    .map_err(|t| Error::Said(409, t))?;
            }
            Route::Pause(on) => self
                .system
                .set_paused(on)
                .map_err(|t| Error::Said(500, t))?,
            Route::OpenConfig => {
                store::create(&self.config).map_err(|e| {
                    Error::Said(500, Text::new("error.openConfig").with("error", e))
                })?;
                self.system
                    .open_file(&self.config)
                    .map_err(|t| Error::Said(500, t))?;
            }
            Route::OpenLink(id) => {
                let url =
                    link(&id).ok_or_else(|| Error::BadRequest(format!("There's no link {id}.")))?;
                self.system
                    .open_url(&url)
                    .map_err(|t| Error::Said(500, t))?;
            }
            Route::Start => self
                .system
                .start_daemon()
                .map_err(|t| Error::Said(500, t))?,
            Route::Launcher(cmd_space, custom) => store::edit(&self.config, |config| {
                config.launcher.cmd_space = cmd_space;
                if custom.is_some() {
                    config.launcher.custom = custom;
                }
                Ok(())
            })?,
            Route::CheckUpdate => self
                .system
                .start_update(false)
                .map_err(|t| Error::Said(409, t))?,
            Route::InstallUpdate => {
                if self.system.update().manager.is_some() {
                    return Err(Error::Said(409, Text::new("updates.error.managed")));
                }
                self.system
                    .start_update(true)
                    .map_err(|t| Error::Said(409, t))?;
            }
            Route::Strings => return Ok(Response::json(200, self.strings())),
            Route::Language(value) => {
                if value != "system" && !i18n::languages().iter().any(|(code, _)| *code == value) {
                    return Err(Error::BadRequest(format!("There's no language {value}.")));
                }
                store::edit(&self.config, |config| {
                    config.ui.language.clone_from(&value);
                    Ok(())
                })?;
            }
        }
        Ok(Response::json(200, self.state()))
    }

    fn language_setting(&self) -> String {
        language_setting(&self.config)
    }

    fn catalog(&self) -> Catalog {
        Catalog::new(&self.language_setting())
    }

    /// The page in the UI language's direction and with its title, so neither changes after
    /// the strings load.
    fn page(&self) -> String {
        let catalog = self.catalog();
        let code = catalog.code();
        let dir = if i18n::right_to_left(code) {
            "rtl"
        } else {
            "ltr"
        };
        PAGE.replacen(
            "<html lang=\"en\">",
            &format!("<html lang=\"{code}\" dir=\"{dir}\">"),
            1,
        )
        .replacen(
            "<title>Rekey settings</title>",
            &format!("<title>{}</title>", escape_html(&catalog.t("page.title"))),
            1,
        )
    }

    /// The page's strings: the UI language, its direction, the setting, every language's own
    /// name, and every string, with English under the language's own.
    fn strings(&self) -> String {
        let catalog = self.catalog();
        let code = catalog.code();
        let mut out = String::from("{");
        field(&mut out, "code", &string(code));
        field(
            &mut out,
            "dir",
            &string(if i18n::right_to_left(code) {
                "rtl"
            } else {
                "ltr"
            }),
        );
        field(&mut out, "reviewed", &i18n::reviewed(code).to_string());
        field(&mut out, "setting", &string(&self.language_setting()));
        let languages: Vec<String> = i18n::languages()
            .into_iter()
            .map(|(code, name)| format!("{{\"code\":{},\"name\":{}}}", string(code), string(&name)))
            .collect();
        field(&mut out, "languages", &format!("[{}]", languages.join(",")));
        let mut messages = String::from("{");
        for (key, text) in catalog.messages() {
            field(&mut messages, &key, &string(&text));
        }
        messages.push('}');
        field(&mut out, "messages", &messages);
        out.push('}');
        out
    }

    fn state(&self) -> String {
        let loaded = store::load(&self.config);
        let config = loaded.as_ref().cloned().unwrap_or_default();
        let mut out = String::from("{");
        field(&mut out, "version", &string(env!("CARGO_PKG_VERSION")));
        field(&mut out, "daemon", &string(self.system.daemon().name()));
        let flags = self.system.daemon_flags();
        field(&mut out, "tracing", &flags.tracing.to_string());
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
        let apps: Vec<String> = config.exclusions.apps.iter().map(|p| string(p)).collect();
        field(&mut out, "excludedApps", &format!("[{}]", apps.join(",")));
        field(&mut out, "update", &update_json(&self.system.update()));
        field(
            &mut out,
            "launcher",
            &launcher_json(config.launcher, &self.system.powertoys()),
        );
        out.push('}');
        out
    }
}

fn update_json(update: &Update) -> String {
    let optional = |text: Option<&str>| text.map_or_else(|| "null".to_owned(), string);
    format!(
        "{{\"busy\":{},\"available\":{},\"portable\":{},\"store\":{},\"manager\":{},\"lastCheck\":{},\"error\":{},\"errorKind\":{}}}",
        optional(update.busy),
        optional(update.available.as_deref()),
        update.portable,
        update.store,
        update.manager.map_or_else(
            || "null".to_owned(),
            |manager| format!(
                "{{\"name\":{},\"command\":{},\"quitFirst\":{}}}",
                string(manager.name()),
                string(manager.update_command()),
                manager.quit_first()
            )
        ),
        update
            .last_check
            .map_or_else(|| "null".to_owned(), |time| time.to_string()),
        optional(update.error.as_deref()),
        optional(update.error_kind.as_deref()),
    )
}

/// The Cmd+Space setting, its custom shortcut, and what Cmd+Space opens with them.
fn launcher_json(setting: rekey_core::Launcher, powertoys: &PowerToys) -> String {
    let (chord, source) = launcher::resolve(&setting, powertoys);
    let sends = Hotkey {
        win: chord.mods.contains(Mods::WIN),
        ctrl: chord.mods.contains(Mods::CTRL),
        alt: chord.mods.contains(Mods::ALT),
        shift: chord.mods.contains(Mods::SHIFT),
        code: chord.vk,
    };
    let name = match setting.cmd_space {
        CmdSpace::Auto => "auto",
        CmdSpace::Search => "search",
        CmdSpace::PowerToys => "powertoys",
        CmdSpace::Custom => "custom",
    };
    format!(
        "{{\"setting\":{},\"custom\":{},\"source\":{},\"chord\":{}}}",
        string(name),
        setting
            .custom
            .map_or_else(|| "null".to_owned(), hotkey_json),
        string(source.name()),
        hotkey_json(sends),
    )
}

fn hotkey_json(hotkey: Hotkey) -> String {
    format!(
        "{{\"win\":{},\"ctrl\":{},\"alt\":{},\"shift\":{},\"code\":{}}}",
        hotkey.win, hotkey.ctrl, hotkey.alt, hotkey.shift, hotkey.code
    )
}

/// The only pages the settings window opens, by id. The page asks by id, so a request can't
/// make the window open an address of its choosing.
const LINKS: &[(&str, &str)] = &[
    ("birman", "https://ilyabirman.net/typography-layout/"),
    ("site", "https://uvw.github.io/rekey/"),
    (
        "translations",
        "https://github.com/uvw/rekey/issues/new?title=Translation%20correction",
    ),
];

/// The address for a link id: one from `LINKS`, or `release`, the release page of this
/// build's version. A development build's version has no release, so GitHub shows a 404.
fn link(id: &str) -> Option<String> {
    if id == "release" {
        return Some(format!(
            "https://github.com/uvw/rekey/releases/tag/v{}",
            env!("CARGO_PKG_VERSION")
        ));
    }
    LINKS
        .iter()
        .find(|(key, _)| *key == id)
        .map(|(_, url)| (*url).to_owned())
}

/// A sentence for the page as `{"code", "params"}`.
fn text_json(text: &Text) -> String {
    let mut params = String::from("{");
    for (name, value) in &text.params {
        field(&mut params, name, &string(value));
    }
    params.push('}');
    format!("{{\"code\":{},\"params\":{params}}}", string(text.key))
}

fn error_response(error: &Error) -> Response {
    if let Error::Said(status, text) = error {
        let body = format!(
            "{{\"error\":{},{}",
            string(&text.english()),
            &text_json(text)[1..]
        );
        return Response::json(*status, body);
    }
    let (status, message) = match error {
        Error::NotFound => (404, "Not found."),
        Error::Method => (405, "Wrong method."),
        Error::BadRequest(message) => (400, message.as_str()),
        Error::Conflict(message) => (409, message.as_str()),
        Error::Said(..) => unreachable!("answered above"),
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
        "/api/exclusions/add" => Route::AddExcluded(param(&query, "name")?.to_owned()),
        "/api/exclusions/remove" => Route::RemoveExcluded(param(&query, "name")?.to_owned()),
        "/api/autostart" => Route::Autostart(flag(&query, "on")?),
        "/api/browse" => Route::Browse,
        "/api/pause" => Route::Pause(flag(&query, "on")?),
        "/api/open-config" => Route::OpenConfig,
        "/api/open-link" => Route::OpenLink(param(&query, "id")?.to_owned()),
        "/api/start" => Route::Start,
        "/api/i18n" => Route::Strings,
        "/api/language" => Route::Language(param(&query, "value")?.to_owned()),
        "/api/launcher" => launcher_route(&query)?,
        "/api/update/check" => Route::CheckUpdate,
        "/api/update/install" => Route::InstallUpdate,
        _ => return Err(Error::NotFound),
    };
    let reads = matches!(
        route,
        Route::Page | Route::Style | Route::Script | Route::Icon | Route::State | Route::Strings
    );
    let expected = if reads { "GET" } else { "POST" };
    if method.eq_ignore_ascii_case(expected) {
        Ok(route)
    } else {
        Err(Error::Method)
    }
}

fn launcher_route(query: &[(String, String)]) -> Result<Route, Error> {
    let cmd_space = match param(query, "value")? {
        "auto" => CmdSpace::Auto,
        "search" => CmdSpace::Search,
        "powertoys" => CmdSpace::PowerToys,
        "custom" => CmdSpace::Custom,
        other => return Err(Error::BadRequest(format!("There's no launcher {other}."))),
    };
    // A shortcut still being picked has no key yet, so only the code's range is checked here.
    let custom = if query.iter().any(|(key, _)| key == "code") {
        let code = param(query, "code")?
            .parse::<u16>()
            .ok()
            .filter(|code| *code <= 254)
            .ok_or_else(|| {
                Error::BadRequest("code must be a key code from 0 to 254.".to_owned())
            })?;
        Some(Hotkey {
            win: flag(query, "win")?,
            ctrl: flag(query, "ctrl")?,
            alt: flag(query, "alt")?,
            shift: flag(query, "shift")?,
            code,
        })
    } else {
        None
    };
    Ok(Route::Launcher(cmd_space, custom))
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

/// The UI language the config asks for, `system` or a code.
pub(crate) fn language_setting(config: &Path) -> String {
    store::load(config).map_or_else(|_| "system".to_owned(), |config| config.ui.language)
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Every on/off setting in the config, keyed as the page names them.
fn flags_of(config: &Config) -> [(&'static str, bool); 15] {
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
    let Exclusions {
        enabled,
        game_libraries,
        full_screen,
        ..
    } = config.exclusions;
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
        ("exclusions_enabled", enabled),
        ("game_libraries", game_libraries),
        ("full_screen", full_screen),
        ("remap_other_programs", config.input.remap_other_programs),
        ("diagnostics", config.logging.diagnostics),
        ("updates_enabled", config.updates.enabled),
    ]
}

fn set_flag(config: &mut Config, key: &str, on: bool) -> Result<(), Text> {
    let (groups, exclusions) = (&mut config.groups, &mut config.exclusions);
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
        "exclusions_enabled" => &mut exclusions.enabled,
        "game_libraries" => &mut exclusions.game_libraries,
        "full_screen" => &mut exclusions.full_screen,
        "remap_other_programs" => &mut config.input.remap_other_programs,
        "diagnostics" => &mut config.logging.diagnostics,
        "updates_enabled" => &mut config.updates.enabled,
        _ => return Err(Text::new("error.unknownSetting").with("key", key)),
    };
    *slot = on;
    Ok(())
}

/// Checks an entry for "Excluded apps": a file name, a full path, or a folder, kept
/// as typed. A bare name without an extension gets `.exe`.
fn program_name(input: &str) -> Result<String, Text> {
    let entry = input.trim().trim_matches('"').trim();
    if entry.is_empty() {
        return Err(Text::new("apps.typeName"));
    }
    // Control and direction-override characters could make the list show a different name
    // from the one stored, so the message doesn't repeat the entry.
    if entry.chars().any(|c| c.is_control() || is_bidi_control(c)) {
        return Err(Text::new("apps.invalidHidden"));
    }
    if entry.len() > 1024 {
        return Err(Text::new("apps.tooLong"));
    }
    if !entry.contains(['\\', '/']) {
        if !valid_component(entry) {
            return Err(Text::new("apps.invalidName").with("name", entry));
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
        return Err(Text::new("apps.fullPath"));
    }
    let rest = if drive { &entry[3..] } else { &entry[2..] };
    if !rest
        .split(['\\', '/'])
        .filter(|part| !part.is_empty())
        .all(valid_component)
    {
        return Err(Text::new("apps.invalidPath").with("name", entry));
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

fn add_excluded(config: &mut Config, input: &str) -> Result<(), Text> {
    let name = program_name(input)?;
    let apps = &mut config.exclusions.apps;
    if apps.iter().any(|p| same_entry(p, &name)) {
        return Err(Text::new("apps.duplicate").with("name", name));
    }
    apps.push(name);
    Ok(())
}

fn remove_excluded(config: &mut Config, name: &str) {
    config.exclusions.apps.retain(|p| !same_entry(p, name));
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
        urls: RefCell<Vec<String>>,
        started: Cell<u32>,
        conflicts: RefCell<Vec<Conflict>>,
        picked: RefCell<Option<String>>,
        update: RefCell<Update>,
        powertoys: RefCell<PowerToys>,
    }

    impl System for &Fake {
        fn daemon(&self) -> Daemon {
            self.daemon.get().unwrap_or(Daemon::NotRunning)
        }
        fn daemon_flags(&self) -> DaemonFlags {
            DaemonFlags {
                tracing: self.daemon.get() == Some(Daemon::Running),
            }
        }
        fn set_paused(&self, paused: bool) -> Result<(), Text> {
            match self.daemon.get() {
                None | Some(Daemon::NotRunning) => Err(Text::new("error.notRunning")),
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
        fn start_daemon(&self) -> Result<(), Text> {
            self.started.set(self.started.get() + 1);
            Ok(())
        }
        fn autostart(&self) -> Autostart {
            self.autostart.borrow().clone().unwrap_or(Autostart::Off)
        }
        fn set_autostart(&self, on: bool) -> Result<(), Text> {
            let status = if on { Autostart::On } else { Autostart::Off };
            *self.autostart.borrow_mut() = Some(status);
            Ok(())
        }
        fn open_file(&self, path: &Path) -> Result<(), Text> {
            self.opened.borrow_mut().push(path.to_owned());
            Ok(())
        }
        fn open_url(&self, url: &str) -> Result<(), Text> {
            self.urls.borrow_mut().push(url.to_owned());
            Ok(())
        }
        fn conflicts(&self) -> Vec<Conflict> {
            self.conflicts.borrow().clone()
        }
        fn powertoys(&self) -> PowerToys {
            self.powertoys.borrow().clone()
        }
        fn browse(&self, _labels: [String; 3]) -> Result<(), Text> {
            *self.picked.borrow_mut() = Some(r"D:\Games\cs2.exe".to_owned());
            Ok(())
        }
        fn picked(&self) -> (bool, Option<String>) {
            (false, self.picked.borrow_mut().take())
        }
        fn update(&self) -> Update {
            self.update.borrow().clone()
        }
        fn start_update(&self, install: bool) -> Result<(), Text> {
            let mut update = self.update.borrow_mut();
            if update.busy.is_some() {
                return Err(Text::new("updates.busy"));
            }
            if install && update.available.is_none() {
                return Err(Text::new("updates.busy"));
            }
            update.busy = Some(if install { "installing" } else { "checking" });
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
            route("POST", &url("/api/exclusions/add?name=Rocket+League.exe")),
            Ok(Route::AddExcluded("Rocket League.exe".into()))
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
            route("POST", &url("/api/exclusions/add?name=%E2%28")),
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
    fn excluded_entries_are_checked_and_kept_as_typed() {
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
            Text::new("apps.invalidHidden")
        );
    }

    #[test]
    fn excluded_apps_are_added_once_and_removed_without_case() {
        let mut config = Config::default();
        add_excluded(&mut config, "cs2.exe").unwrap();
        assert!(add_excluded(&mut config, "CS2.EXE").is_err());
        add_excluded(&mut config, "dota2").unwrap();
        add_excluded(&mut config, r"D:\Games\").unwrap();
        assert!(add_excluded(&mut config, "d:/games/").is_err());
        assert_eq!(
            config.exclusions.apps,
            ["cs2.exe", "dota2.exe", r"D:\Games\"]
        );
        remove_excluded(&mut config, "Cs2.exe");
        remove_excluded(&mut config, "d:/GAMES/");
        assert_eq!(config.exclusions.apps, ["dota2.exe"]);
    }

    #[test]
    fn writes_change_the_file_and_answer_with_state() {
        let path = scratch("writes");
        let fake = Fake::default();
        let api = Api::new(&fake, path.clone());

        let response = api.handle("POST", &url("/api/set?key=full_screen&on=true"));
        assert_eq!(response.status, 200, "{}", response.body);
        assert!(response.body.contains("\"full_screen\":true"));
        assert!(store::load(&path).unwrap().exclusions.full_screen);

        let response = api.handle("POST", &url("/api/exclusions/add?name=cs2.exe"));
        assert!(response.body.contains("\"excludedApps\":[\"cs2.exe\"]"));
        let response = api.handle("POST", &url("/api/exclusions/add?name=cs2.exe"));
        assert_eq!(response.status, 400);
        assert_eq!(
            response.body,
            r#"{"error":"cs2.exe is already on the list.","code":"apps.duplicate","params":{"name":"cs2.exe"}}"#
        );
        api.handle("POST", &url("/api/exclusions/remove?name=cs2.exe"));
        assert_eq!(
            store::load(&path).unwrap().exclusions.apps,
            Vec::<String>::new()
        );
    }

    #[test]
    fn the_language_setting_changes_the_page_and_its_strings() {
        let path = scratch("language");
        let fake = Fake::default();
        let api = Api::new(&fake, path.clone());

        assert_eq!(
            api.handle("POST", &url("/api/language?value=xx")).status,
            400
        );
        let response = api.handle("POST", &url("/api/language?value=ar"));
        assert_eq!(response.status, 200, "{}", response.body);
        assert_eq!(store::load(&path).unwrap().ui.language, "ar");

        let page = api.handle("GET", &url("/")).body;
        assert!(page.contains(r#"<html lang="ar" dir="rtl">"#), "{page}");
        assert!(page.contains("<title>إعدادات Rekey</title>"), "{page}");
        let strings = api.handle("GET", &url("/api/i18n")).body;
        assert!(strings.starts_with(r#"{"code":"ar","dir":"rtl","reviewed":false,"setting":"ar""#));

        api.handle("POST", &url("/api/language?value=system"));
        assert_eq!(store::load(&path).unwrap().ui.language, "system");
    }

    #[test]
    fn state_reports_the_daemon_and_autostart() {
        let path = scratch("state");
        let fake = Fake::default();
        let api = Api::new(&fake, path);

        let body = api.handle("GET", &url("/api/state")).body;
        assert!(body.contains("\"daemon\":\"off\",\"tracing\":false,"));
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
    fn other_programs_pass_through_until_switched_on() {
        let path = scratch("other-programs");
        let fake = Fake::default();
        let api = Api::new(&fake, path.clone());
        let body = api.handle("GET", &url("/api/state")).body;
        assert!(body.contains(r#""remap_other_programs":false"#), "{body}");
        let body = api
            .handle("POST", &url("/api/set?key=remap_other_programs&on=true"))
            .body;
        assert!(body.contains(r#""remap_other_programs":true"#), "{body}");
        assert!(store::load(&path).unwrap().input.remap_other_programs);
    }

    #[test]
    fn updates_report_their_state_and_start_the_helper() {
        let path = scratch("update");
        let fake = Fake::default();
        let api = Api::new(&fake, path.clone());
        let body = api.handle("GET", &url("/api/state")).body;
        assert!(body.contains(
            r#""update":{"busy":null,"available":null,"portable":false,"store":false,"manager":null,"lastCheck":null,"error":null,"errorKind":null}"#
        ));
        assert!(body.contains(r#""updates_enabled":true"#));
        assert_eq!(api.handle("POST", &url("/api/update/install")).status, 409);
        let body = api.handle("POST", &url("/api/update/check")).body;
        assert!(body.contains(r#""busy":"checking""#));
        assert_eq!(api.handle("POST", &url("/api/update/check")).status, 409);
        assert_eq!(api.handle("GET", &url("/api/update/check")).status, 405);

        *fake.update.borrow_mut() = Update {
            busy: None,
            available: Some("0.2.0".into()),
            portable: true,
            store: false,
            manager: None,
            last_check: Some(1_797_000_000),
            error: Some("couldn't reach \"GitHub\"".into()),
            error_kind: Some("network".into()),
        };
        let body = api.handle("POST", &url("/api/update/install")).body;
        assert!(body.contains(
            r#""update":{"busy":"installing","available":"0.2.0","portable":true,"store":false,"manager":null,"lastCheck":1797000000,"error":"couldn't reach \"GitHub\"","errorKind":"network"}"#
        ), "{body}");

        *fake.update.borrow_mut() = Update {
            available: Some("0.2.0".into()),
            manager: Some(rekey_update::Manager::Scoop),
            ..Update::default()
        };
        let body = api.handle("GET", &url("/api/state")).body;
        assert!(
            body.contains(
                r#""manager":{"name":"scoop","command":"scoop update rekey","quitFirst":true}"#
            ),
            "{body}"
        );
        assert_eq!(
            api.handle("POST", &url("/api/update/install")).status,
            409,
            "a package manager updates this copy"
        );
        assert_eq!(fake.update.borrow().busy, None);

        let body = api
            .handle("POST", &url("/api/set?key=updates_enabled&on=false"))
            .body;
        assert!(body.contains(r#""updates_enabled":false"#));
        assert!(!store::load(&path).unwrap().updates.enabled);
    }

    #[test]
    fn the_launcher_setting_is_saved_and_reports_what_cmd_space_opens() {
        let path = scratch("launcher");
        let fake = Fake::default();
        let api = Api::new(&fake, path.clone());
        let win_s = r#""chord":{"win":true,"ctrl":false,"alt":false,"shift":false,"code":83}"#;
        let body = api.handle("GET", &url("/api/state")).body;
        assert!(body.contains(&format!(
            r#""launcher":{{"setting":"auto","custom":null,"source":"search",{win_s}}}"#
        )));

        *fake.powertoys.borrow_mut() = PowerToys {
            general: Some(r#"{"enabled":{"CmdPal":true}}"#.into()),
            command_palette: Some(
                r#"{"Hotkey":{"win":true,"ctrl":false,"alt":false,"shift":false,"code":32}}"#
                    .into(),
            ),
            run: None,
            running: rekey_core::launcher::Running {
                powertoys: true,
                command_palette: true,
            },
        };
        let body = api.handle("GET", &url("/api/state")).body;
        assert!(body.contains(r#""source":"cmdpal","chord":{"win":true,"ctrl":false,"alt":false,"shift":false,"code":32}"#));

        let body = api
            .handle(
                "POST",
                &url("/api/launcher?value=custom&win=false&ctrl=true&alt=true&shift=false&code=75"),
            )
            .body;
        assert!(body.contains(r#""setting":"custom","custom":{"win":false,"ctrl":true,"alt":true,"shift":false,"code":75},"source":"custom""#), "{body}");
        let saved = store::load(&path).unwrap().launcher;
        assert_eq!(saved.cmd_space, CmdSpace::Custom);

        // Another choice keeps the custom shortcut for later.
        api.handle("POST", &url("/api/launcher?value=search"));
        let saved = store::load(&path).unwrap().launcher;
        assert_eq!(saved.cmd_space, CmdSpace::Search);
        assert_eq!(saved.custom.map(|hotkey| hotkey.code), Some(75));

        // An unfinished shortcut is kept, and Cmd+Space opens Search until it has a key.
        let body = api
            .handle(
                "POST",
                &url("/api/launcher?value=custom&win=true&ctrl=false&alt=false&shift=false&code=0"),
            )
            .body;
        assert!(
            body.contains(&format!(r#""source":"search",{win_s}"#)),
            "{body}"
        );

        for bad in [
            "value=spotlight",
            "value=custom&code=300&win=true&ctrl=false&alt=false&shift=false",
            "value=custom&code=75",
        ] {
            let response = api.handle("POST", &url(&format!("/api/launcher?{bad}")));
            assert_eq!(response.status, 400, "{bad}");
        }
        assert_eq!(
            api.handle("GET", &url("/api/launcher?value=auto")).status,
            405
        );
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
    fn links_open_only_from_the_allowlist() {
        let fake = Fake::default();
        let api = Api::new(&fake, scratch("links"));
        assert_eq!(
            api.handle("POST", &url("/api/open-link?id=birman")).status,
            200
        );
        assert_eq!(
            *fake.urls.borrow(),
            ["https://ilyabirman.net/typography-layout/"]
        );
        for bad in [
            "evil",
            "https%3A%2F%2Fexample.com",
            "",
            "BIRMAN",
            "Release",
            "release%2F..",
        ] {
            let response = api.handle("POST", &url(&format!("/api/open-link?id={bad}")));
            assert_eq!(response.status, 400, "{bad}");
        }
        assert_eq!(api.handle("POST", &url("/api/open-link")).status, 400);
        assert_eq!(
            api.handle("GET", &url("/api/open-link?id=birman")).status,
            405
        );
        assert_eq!(fake.urls.borrow().len(), 1);
    }

    #[test]
    fn the_site_and_release_links_open_their_pages() {
        let fake = Fake::default();
        let api = Api::new(&fake, scratch("site-links"));
        for id in ["site", "release"] {
            let response = api.handle("POST", &url(&format!("/api/open-link?id={id}")));
            assert_eq!(response.status, 200, "{id}");
        }
        let release = format!(
            "https://github.com/uvw/rekey/releases/tag/v{}",
            env!("CARGO_PKG_VERSION")
        );
        assert_eq!(
            *fake.urls.borrow(),
            ["https://uvw.github.io/rekey/", release.as_str()]
        );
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
