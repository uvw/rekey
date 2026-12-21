//! The log file: start, stop, config reloads, and errors. One previous file is kept.
//!
//! Lines go to a logger thread, so no caller, the hook callback included, waits on the disk.
//! The daemon, the settings window, and the updater write separate files.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, SyncSender, channel, sync_channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

const LIMIT: u64 = 1024 * 1024;

#[derive(Debug)]
pub struct Log {
    path: PathBuf,
    file: Option<File>,
    size: u64,
    limit: u64,
}

impl Log {
    pub fn open(path: PathBuf, limit: u64) -> Self {
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .ok();
        let size = fs::metadata(&path).map_or(0, |meta| meta.len());
        Self {
            path,
            file,
            size,
            limit,
        }
    }

    /// Moves the file to `.1`. When a reader holds the file without sharing delete access,
    /// the rename fails, so the file is copied to `.1` and emptied instead. When that fails
    /// too, logging stops rather than letting the file grow.
    fn rotate(&mut self) {
        self.file = None;
        self.size = 0;
        let previous = previous_file(&self.path);
        let _ = fs::remove_file(&previous);
        if fs::rename(&self.path, &previous).is_err() {
            let _ = fs::copy(&self.path, &previous);
            if OpenOptions::new()
                .write(true)
                .truncate(true)
                .open(&self.path)
                .is_err()
            {
                return;
            }
        }
        self.file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .ok();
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

enum Message {
    Line(String),
    Flush(SyncSender<()>),
}

struct Logger {
    log: Arc<Mutex<Log>>,
    lines: Sender<Message>,
}

static LOGGER: OnceLock<Logger> = OnceLock::new();

/// Starts the logger thread writing to `path`.
pub fn init(path: PathBuf) {
    let log = Arc::new(Mutex::new(Log::open(path, LIMIT)));
    let (lines, inbox) = channel::<Message>();
    let writer = Arc::clone(&log);
    let started = std::thread::Builder::new()
        .name("log".into())
        .spawn(move || {
            for message in inbox {
                match message {
                    Message::Line(line) => {
                        if let Ok(mut log) = writer.lock() {
                            log.write_line(&line);
                        }
                    }
                    Message::Flush(done) => {
                        let _ = done.send(());
                    }
                }
            }
        });
    if started.is_ok() {
        let _ = LOGGER.set(Logger { log, lines });
    }
}

fn stamped(args: std::fmt::Arguments) -> String {
    format!("{} {args}", crate::win::local_time())
}

pub fn write(args: std::fmt::Arguments) {
    if let Some(logger) = LOGGER.get() {
        let _ = logger.lines.send(Message::Line(stamped(args)));
    }
}

/// Writes a line straight to the file, for a crash, when the logger thread may never run
/// again. Gives up after a short wait if another thread holds the file.
pub fn write_now(args: std::fmt::Arguments) {
    let Some(logger) = LOGGER.get() else { return };
    let line = stamped(args);
    for _ in 0..50 {
        if let Ok(mut log) = logger.log.try_lock() {
            log.write_line(&line);
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Waits until every line written so far is on disk.
pub fn flush() {
    let Some(logger) = LOGGER.get() else { return };
    let (done, wait) = sync_channel(1);
    if logger.lines.send(Message::Flush(done)).is_ok() {
        let _ = wait.recv_timeout(Duration::from_secs(2));
    }
}

/// Writes a formatted line to the log.
macro_rules! log {
    ($($arg:tt)*) => { $crate::log::write(format_args!($($arg)*)) };
}
pub(crate) use log;

/// Logs an I/O error with what Rekey was doing.
pub fn error(doing: &str, error: &io::Error) {
    write(format_args!("error: {doing}: {error}"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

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
    fn stays_bounded_when_a_reader_blocks_the_rename() {
        const FILE_SHARE_READ: u32 = 1;
        const FILE_SHARE_WRITE: u32 = 2;
        let path = scratch("reader");
        let mut log = Log::open(path.clone(), 100);
        log.write_line("start");
        let reader = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .open(&path)
            .unwrap();
        for i in 0..40 {
            log.write_line(&format!("line {i:02} with some padding"));
        }
        let size = fs::metadata(&path).unwrap().len();
        assert!(size <= 100, "the log grew to {size} bytes");
        let previous = fs::read_to_string(previous_file(&path)).unwrap();
        assert!(previous.contains("line 3"), "{previous}");
        drop(reader);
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
