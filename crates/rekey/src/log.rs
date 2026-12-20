//! The log file: start, stop, config reloads, commands, and errors. One previous file is kept.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const LIMIT: u64 = 1024 * 1024;

static LOG: OnceLock<Mutex<Log>> = OnceLock::new();

#[derive(Debug)]
pub struct Log {
    path: PathBuf,
    file: Option<File>,
    size: u64,
    limit: u64,
}

impl Log {
    pub fn open(path: PathBuf, limit: u64) -> Self {
        let mut log = Self {
            path,
            file: None,
            size: 0,
            limit,
        };
        log.reopen();
        log
    }

    fn reopen(&mut self) {
        if let Some(dir) = self.path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        self.file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .ok();
        self.size = fs::metadata(&self.path).map_or(0, |meta| meta.len());
    }

    fn rotate(&mut self) {
        self.file = None;
        let previous = previous_file(&self.path);
        let _ = fs::remove_file(&previous);
        let _ = fs::rename(&self.path, &previous);
        self.reopen();
    }

    pub fn write_line(&mut self, line: &str) {
        let len = line.len() as u64 + 2;
        if self.size > 0 && self.size + len > self.limit {
            self.rotate();
        }
        if let Some(file) = &mut self.file
            && write!(file, "{line}\r\n").is_ok()
        {
            self.size += len;
        }
    }
}

/// `rekey.log.1` beside `rekey.log`.
pub fn previous_file(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".1");
    path.with_file_name(name)
}

pub fn init(path: PathBuf) {
    let _ = LOG.set(Mutex::new(Log::open(path, LIMIT)));
}

pub fn write(args: std::fmt::Arguments) {
    let Some(log) = LOG.get() else { return };
    let line = format!("{} {args}", crate::win::local_time());
    if let Ok(mut log) = log.lock() {
        log.write_line(&line);
    }
}

/// Writes a formatted line to the log.
macro_rules! log {
    ($($arg:tt)*) => { $crate::log::write(format_args!($($arg)*)) };
}
pub(crate) use log;

/// Logs an I/O error with what rekey was doing.
pub fn error(doing: &str, error: &io::Error) {
    write(format_args!("error: {doing}: {error}"));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("rekey-log-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join("rekey.log")
    }

    #[test]
    fn creates_the_folder_and_appends() {
        let path = scratch("append");
        Log::open(path.clone(), 1000).write_line("one");
        Log::open(path.clone(), 1000).write_line("two");
        assert_eq!(fs::read_to_string(&path).unwrap(), "one\r\ntwo\r\n");
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn rotates_past_the_limit_and_keeps_one_previous_file() {
        let path = scratch("rotate");
        let mut log = Log::open(path.clone(), 20);
        for line in ["first line", "second line", "third line"] {
            log.write_line(line);
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), "third line\r\n");
        assert_eq!(
            fs::read_to_string(previous_file(&path)).unwrap(),
            "second line\r\n"
        );
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn previous_file_name() {
        assert_eq!(
            previous_file(Path::new(r"C:\x\rekey.log")),
            Path::new(r"C:\x\rekey.log.1")
        );
    }
}
