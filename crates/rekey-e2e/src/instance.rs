//! The scratch Rekey the harness tests: its data folder, config, log, and process.

use crate::win::Job;
use rekey_core::{Config, ipc};
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

pub const INSTANCE: &str = "e2e";
const DRY_COMMANDS_VAR: &str = "REKEY_DRY_COMMANDS";

pub fn write_config(dir: &Path, config: &Config) -> Result<(), String> {
    let path = dir.join("config.toml");
    let temp = dir.join("config.toml.tmp");
    fs::write(&temp, config.to_toml())
        .and_then(|()| fs::rename(&temp, &path))
        .map_err(|error| format!("couldn't write {}: {error}", path.display()))
}

#[derive(Debug)]
pub struct Instance {
    child: Child,
    /// Kills Rekey if the harness dies without cleaning up.
    job: Job,
    log: PathBuf,
}

impl Instance {
    pub fn start(exe: &Path, dir: &Path, trace: bool) -> Result<Self, String> {
        let job = Job::new()?;
        let mut command = Command::new(exe);
        if trace {
            command.env(ipc::TRACE_VAR, "1");
        } else {
            command.env_remove(ipc::TRACE_VAR);
        }
        let child = command
            .env(ipc::INSTANCE_VAR, INSTANCE)
            .env(ipc::DATA_DIR_VAR, dir)
            .env(DRY_COMMANDS_VAR, "1")
            .env(
                ipc::TYPED_TAG_VAR,
                format!("{:#x}", crate::check::HARNESS_TAG),
            )
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("couldn't start {}: {error}", exe.display()))?;
        let mut instance = Self {
            child,
            job,
            log: dir.join("rekey.log"),
        };
        if let Err(error) = instance.job.assign(&instance.child) {
            instance.stop();
            return Err(error);
        }
        Ok(instance)
    }

    pub fn log_len(&self) -> u64 {
        fs::metadata(&self.log).map_or(0, |meta| meta.len())
    }

    /// The log from byte `offset` on.
    pub fn log_since(&self, offset: u64) -> String {
        let mut text = Vec::new();
        if let Ok(mut file) = fs::File::open(&self.log)
            && file.seek(SeekFrom::Start(offset)).is_ok()
        {
            let _ = file.read_to_end(&mut text);
        }
        String::from_utf8_lossy(&text).into_owned()
    }

    /// Waits for a log line containing `needle` written after `offset`.
    pub fn wait_for_line(
        &mut self,
        offset: u64,
        needle: &str,
        timeout: Duration,
    ) -> Result<(), String> {
        let start = Instant::now();
        loop {
            if self.log_since(offset).contains(needle) {
                return Ok(());
            }
            if let Ok(Some(status)) = self.child.try_wait() {
                return Err(format!("rekey exited ({status}) before logging `{needle}`"));
            }
            if start.elapsed() > timeout {
                return Err(format!(
                    "rekey didn't log `{needle}` within {} s",
                    timeout.as_secs()
                ));
            }
            thread::sleep(Duration::from_millis(25));
        }
    }

    /// Starts `rekey.exe settings` as the same instance, in the same job.
    pub fn open_settings(&self, exe: &Path, dir: &Path) -> Result<Child, String> {
        let child = Command::new(exe)
            .arg("settings")
            .env(ipc::INSTANCE_VAR, INSTANCE)
            .env(ipc::DATA_DIR_VAR, dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("couldn't start {} settings: {error}", exe.display()))?;
        self.job.assign(&child)?;
        Ok(child)
    }

    /// Pauses or resumes Rekey the way its tray menu does, and waits for the log to say so.
    pub fn set_paused(&mut self, paused: bool) -> Result<(), String> {
        let offset = self.log_len();
        crate::win::send_registered(
            &ipc::daemon_class(INSTANCE),
            ipc::MSG_PAUSE,
            usize::from(paused),
        )?;
        let line = if paused { "paused" } else { "resumed" };
        self.wait_for_line(offset, line, Duration::from_secs(3))
    }

    pub fn running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Asks Rekey to quit, and kills it if it hasn't within two seconds.
    pub fn stop(&mut self) {
        if !self.running() {
            return;
        }
        if crate::win::close_window(&ipc::daemon_class(INSTANCE)) {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(2) {
                if !self.running() {
                    return;
                }
                thread::sleep(Duration::from_millis(25));
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        self.stop();
    }
}
