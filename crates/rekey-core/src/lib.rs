//! rekey's key engine and config. Pure Rust with no Windows calls, so it tests anywhere.

pub mod config;
pub mod ipc;
pub mod keys;
pub mod mods;
pub mod rules;

pub use config::{Config, ConfigError, Games, Groups, is_game_path};
pub use mods::{ModKeys, Mods};
pub use rules::{App, Chord, Command, Held, Target};
