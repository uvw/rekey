//! rekey's key engine and config. Pure Rust with no Windows calls, so it tests anywhere.

pub mod config;
pub mod engine;
pub mod ipc;
pub mod keys;
pub mod launcher;
pub mod mods;
pub mod rules;

pub use config::{
    Config, ConfigError, Exclusions, Groups, Input, Logging, Ui, Updates, is_paused_app,
};
pub use engine::{
    Context, Decision, Engine, KeyEvent, LangHotkey, Mode, MouseButton, Output, Source, Sources,
};
pub use launcher::{CmdSpace, Hotkey, Launcher};
pub use mods::{ModKeys, Mods};
pub use rules::{App, Chord, Command, Held, Target};
// CI check, never merged
