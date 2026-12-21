//! Keeps Cmd+Space pointed at the launcher `[launcher]` picks, following `PowerToys` as its
//! settings change and as its launchers start and stop.
//!
//! A process snapshot costs about 8 ms of CPU on a busy machine, so Rekey takes one only to
//! find a launcher that started. A launcher found running is watched through its process
//! handle, and its end reaches the daemon at once as [`WM_LAUNCHER_EXITED`].

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rekey_core::Launcher;
use rekey_core::launcher::{self, CmdSpace, Hotkey, PowerToys, Running, Source};
use rekey_core::rules::Chord;
use windows_sys::Win32::Foundation::{
    CloseHandle, HANDLE, HWND, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows_sys::Win32::System::Threading::{
    INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, RegisterWaitForSingleObject, UnregisterWaitEx,
    WT_EXECUTEONLYONCE, WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use crate::log::log;

/// Posted to the daemon window when a launcher process it watches ends.
pub const WM_LAUNCHER_EXITED: u32 = WM_APP + 22;

/// How long a launcher that started may go unnoticed. Cmd+Space opens Search until then.
const DISCOVER_MS: u64 = 30_000;

/// A launcher process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    PowerToys,
    CommandPalette,
}

impl Kind {
    fn of(name: &str) -> Option<Self> {
        if name.eq_ignore_ascii_case(Running::POWERTOYS_EXE) {
            Some(Self::PowerToys)
        } else if name.eq_ignore_ascii_case(Running::COMMAND_PALETTE_EXE) {
            Some(Self::CommandPalette)
        } else {
            None
        }
    }

    fn mark(self, running: &mut Running) {
        match self {
            Self::PowerToys => running.powertoys = true,
            Self::CommandPalette => running.command_palette = true,
        }
    }
}

/// Where the watch learns which launchers run.
pub trait Processes {
    /// Watches one process. Dropping it stops the watch and closes the handle.
    type Exit;
    /// The ID and kind of each launcher process, from a process snapshot.
    fn launchers(&mut self) -> Vec<(u32, Kind)>;
    /// Starts watching a process for its end, or `None` when it can't be opened.
    fn watch(&mut self, pid: u32) -> Option<Self::Exit>;
    fn ended(&self, exit: &Self::Exit) -> bool;
}

/// The launcher processes known to run, and when to look for more.
#[derive(Debug)]
struct Tracker<E> {
    watched: Vec<(u32, Kind, E)>,
    /// Launchers a snapshot found but couldn't open, so only a snapshot sees them end.
    blind: Running,
    /// When the last snapshot ran, or `None` to take one now.
    last: Option<u64>,
}

impl<E> Default for Tracker<E> {
    fn default() -> Self {
        Self {
            watched: Vec::new(),
            blind: Running::default(),
            last: None,
        }
    }
}

impl<E> Tracker<E> {
    fn watched(&self) -> Running {
        let mut running = Running::default();
        for (_, kind, _) in &self.watched {
            kind.mark(&mut running);
        }
        running
    }

    fn running(&self) -> Running {
        let watched = self.watched();
        Running {
            powertoys: watched.powertoys || self.blind.powertoys,
            command_palette: watched.command_palette || self.blind.command_palette,
        }
    }

    /// Whether to take a snapshot at `now`. A running Command Palette wins over `PowerToys`
    /// Run, so once it's watched nothing a snapshot finds can change Cmd+Space. A launcher
    /// that can't be watched is looked for on every tick, as the only way to see it end.
    fn due(&self, now: u64) -> bool {
        let watched = self.watched();
        if self.blind.command_palette || (self.blind.powertoys && !watched.command_palette) {
            return true;
        }
        if watched.command_palette {
            return false;
        }
        self.last
            .is_none_or(|last| now.saturating_sub(last) >= DISCOVER_MS)
    }

    /// Which launchers run at `now`. `wanted` is false when the setting ignores launchers,
    /// which stops every watch.
    fn update<P: Processes<Exit = E>>(
        &mut self,
        now: u64,
        wanted: bool,
        processes: &mut P,
    ) -> Running {
        if !wanted {
            *self = Self::default();
            return Running::default();
        }
        let before = self.watched.len();
        self.watched.retain(|(_, _, exit)| !processes.ended(exit));
        if self.watched.len() != before {
            // Another launcher may have started while this one ran.
            self.last = None;
        }
        if self.due(now) {
            self.last = Some(now);
            self.blind = Running::default();
            for (pid, kind) in processes.launchers() {
                if self.watched.iter().any(|(watched, ..)| *watched == pid) {
                    continue;
                }
                match processes.watch(pid) {
                    // A process that ended while another program holds a handle to it may
                    // still be listed.
                    Some(exit) if processes.ended(&exit) => {}
                    Some(exit) => self.watched.push((pid, kind, exit)),
                    None => kind.mark(&mut self.blind),
                }
            }
        }
        self.running()
    }
}

/// Follows the setting, the `PowerToys` files, and the launcher processes.
pub struct Watch<P: Processes = System> {
    processes: P,
    tracker: Tracker<P::Exit>,
    launcher: Option<Launcher>,
    /// The `PowerToys` files' modified times when they were last read.
    stamps: Vec<Option<SystemTime>>,
    running: Running,
    current: Option<(Chord, Source)>,
    refused: Option<(Source, Hotkey)>,
}

impl<P: Processes> std::fmt::Debug for Watch<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Watch")
            .field("launcher", &self.launcher)
            .field("running", &self.running)
            .field("current", &self.current)
            .finish_non_exhaustive()
    }
}

fn local_app_data() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

impl<P: Processes> Watch<P> {
    pub fn new(processes: P) -> Self {
        Self {
            processes,
            tracker: Tracker::default(),
            launcher: None,
            stamps: Vec::new(),
            running: Running::default(),
            current: None,
            refused: None,
        }
    }

    /// The chord Cmd+Space should send, when it changed since the last call. `now` is a
    /// millisecond tick count. Rereads the `PowerToys` files only when the setting, a file's
    /// modified time, or the running launchers changed. Runs on the daemon thread, and takes
    /// a process snapshot only while looking for a launcher that started.
    pub fn poll(&mut self, setting: Launcher, now: u64) -> Option<Chord> {
        let local = local_app_data().unwrap_or_default();
        self.poll_in(setting, &local, now)
    }

    fn poll_in(&mut self, setting: Launcher, local: &Path, now: u64) -> Option<Chord> {
        let stamps: Vec<Option<SystemTime>> = PowerToys::paths(local)
            .iter()
            .map(|path| {
                std::fs::metadata(path)
                    .and_then(|meta| meta.modified())
                    .ok()
            })
            .collect();
        let wanted = matches!(setting.cmd_space, CmdSpace::Auto | CmdSpace::PowerToys);
        let running = self.tracker.update(now, wanted, &mut self.processes);
        if self.launcher == Some(setting) && self.stamps == stamps && self.running == running {
            return None;
        }
        self.launcher = Some(setting);
        self.stamps = stamps;
        self.running = running;
        let mut powertoys = PowerToys::read(local);
        powertoys.running = running;
        let resolved = launcher::resolve_in_full(&setting, &powertoys);
        if resolved.refused != self.refused {
            self.refused = resolved.refused;
            if let Some((source, hotkey)) = resolved.refused {
                log!(
                    "Cmd+Space won't send {}'s shortcut {}, which opens a click, the Game Bar, \
                     full screen, or Start; it opens search instead",
                    source.name(),
                    describe(hotkey)
                );
            }
        }
        let resolved = (resolved.chord, resolved.source);
        if self.current == Some(resolved) {
            return None;
        }
        self.current = Some(resolved);
        log!("Cmd+Space opens {}", resolved.1.name());
        Some(resolved.0)
    }
}

/// The machine's processes. A watched process that ends posts [`WM_LAUNCHER_EXITED`] to the
/// window.
#[derive(Debug)]
pub struct System {
    hwnd: HWND,
}

impl System {
    pub fn new(hwnd: HWND) -> Self {
        Self { hwnd }
    }
}

impl Processes for System {
    type Exit = Exit;

    fn launchers(&mut self) -> Vec<(u32, Kind)> {
        rekey_settings::launcher_processes()
            .into_iter()
            .filter_map(|(pid, name)| Some((pid, Kind::of(&name)?)))
            .collect()
    }

    fn watch(&mut self, pid: u32) -> Option<Exit> {
        Exit::new(pid, self.hwnd)
    }

    fn ended(&self, exit: &Exit) -> bool {
        exit.ended()
    }
}

/// A process handle, and the thread pool's wait on it.
#[derive(Debug)]
pub struct Exit {
    process: HANDLE,
    wait: HANDLE,
}

impl Exit {
    fn new(pid: u32, hwnd: HWND) -> Option<Self> {
        // SAFETY: the process handle is closed on failure or in `drop`, after the wait that
        // uses it is gone. `hwnd` is only posted to, which fails harmlessly once the window
        // is destroyed.
        unsafe {
            let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            if process.is_null() {
                return None;
            }
            let mut wait = std::ptr::null_mut();
            if RegisterWaitForSingleObject(
                &raw mut wait,
                process,
                Some(exited),
                hwnd.cast_const(),
                INFINITE,
                WT_EXECUTEONLYONCE,
            ) == 0
            {
                CloseHandle(process);
                return None;
            }
            Some(Self { process, wait })
        }
    }

    fn ended(&self) -> bool {
        // SAFETY: a zero timeout only tests the handle, which this value owns.
        unsafe { WaitForSingleObject(self.process, 0) == WAIT_OBJECT_0 }
    }
}

/// Runs on a thread pool thread when a watched process ends.
unsafe extern "system" fn exited(hwnd: *mut c_void, _timed_out: bool) {
    // SAFETY: posting doesn't wait for the window's thread, so `UnregisterWaitEx` waiting on
    // this callback can't deadlock.
    unsafe { PostMessageW(hwnd, WM_LAUNCHER_EXITED, 0, 0) };
}

impl Drop for Exit {
    fn drop(&mut self) {
        // SAFETY: `INVALID_HANDLE_VALUE` waits for a running callback to return, so the
        // process handle outlives every use of it.
        unsafe {
            UnregisterWaitEx(self.wait, INVALID_HANDLE_VALUE);
            CloseHandle(self.process);
        }
    }
}

/// A shortcut for the log, such as `Win+0x47`.
fn describe(hotkey: Hotkey) -> String {
    let mut text = String::new();
    for (on, name) in [
        (hotkey.win, "Win+"),
        (hotkey.ctrl, "Ctrl+"),
        (hotkey.alt, "Alt+"),
        (hotkey.shift, "Shift+"),
    ] {
        if on {
            text.push_str(name);
        }
    }
    format!("{text}{:#04x}", hotkey.code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rekey_core::rules::chord;
    use rekey_core::{Mods, keys};
    use std::cell::RefCell;
    use std::rc::Rc;

    /// Processes the tests start and stop, with a count of snapshots and open handles.
    #[derive(Debug, Default)]
    struct Machine {
        launchers: Vec<(u32, Kind)>,
        /// Processes that refuse to be opened.
        sealed: Vec<u32>,
        snapshots: usize,
        open: usize,
    }

    #[derive(Clone, Debug, Default)]
    struct Fake(Rc<RefCell<Machine>>);

    impl Fake {
        fn start(&self, pid: u32, kind: Kind) {
            self.0.borrow_mut().launchers.push((pid, kind));
        }

        fn stop(&self, pid: u32) {
            self.0.borrow_mut().launchers.retain(|(id, _)| *id != pid);
        }

        fn snapshots(&self) -> usize {
            self.0.borrow().snapshots
        }

        fn open(&self) -> usize {
            self.0.borrow().open
        }
    }

    struct FakeExit {
        pid: u32,
        machine: Fake,
    }

    impl Drop for FakeExit {
        fn drop(&mut self) {
            self.machine.0.borrow_mut().open -= 1;
        }
    }

    impl Processes for Fake {
        type Exit = FakeExit;

        fn launchers(&mut self) -> Vec<(u32, Kind)> {
            let mut machine = self.0.borrow_mut();
            machine.snapshots += 1;
            machine.launchers.clone()
        }

        fn watch(&mut self, pid: u32) -> Option<FakeExit> {
            let mut machine = self.0.borrow_mut();
            if machine.sealed.contains(&pid) {
                return None;
            }
            machine.open += 1;
            Some(FakeExit {
                pid,
                machine: self.clone(),
            })
        }

        fn ended(&self, exit: &FakeExit) -> bool {
            !self
                .0
                .borrow()
                .launchers
                .iter()
                .any(|(id, _)| *id == exit.pid)
        }
    }

    /// Processes the test must never look at.
    struct Untouched;

    impl Processes for Untouched {
        type Exit = ();

        fn launchers(&mut self) -> Vec<(u32, Kind)> {
            unreachable!("took a snapshot")
        }

        fn watch(&mut self, _: u32) -> Option<()> {
            unreachable!("opened a process")
        }

        fn ended(&self, (): &()) -> bool {
            unreachable!("checked a process")
        }
    }

    const POWERTOYS: u32 = 10;
    const PALETTE: u32 = 20;
    const AUTO: Launcher = Launcher {
        cmd_space: CmdSpace::Auto,
        custom: None,
    };
    const SEARCH: Launcher = Launcher {
        cmd_space: CmdSpace::Search,
        custom: None,
    };

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("rekey-launcher-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// `PowerToys` files with Command Palette on Win+Space and `PowerToys` Run on.
    fn powertoys_files(name: &str) -> PathBuf {
        let local = scratch(name);
        let [general, palette, _] = PowerToys::paths(&local);
        write(
            &general,
            r#"{"enabled":{"CmdPal":true,"PowerToys Run":true}}"#,
        );
        write(&palette, r#"{"Hotkey":{"win":true,"code":32}}"#);
        local
    }

    fn win_space() -> Chord {
        chord(Mods::WIN, keys::SPACE)
    }

    fn alt_space() -> Chord {
        chord(Mods::ALT, keys::SPACE)
    }

    #[test]
    fn cmd_space_follows_the_files_and_the_running_launchers() {
        let local = powertoys_files("follow");
        let machine = Fake::default();
        machine.start(PALETTE, Kind::CommandPalette);
        let mut watch = Watch::new(machine.clone());
        assert_eq!(watch.poll_in(AUTO, &local, 0), Some(win_space()));
        assert_eq!(watch.poll_in(AUTO, &local, 2_000), None, "nothing changed");
        machine.stop(PALETTE);
        assert_eq!(
            watch.poll_in(AUTO, &local, 3_000),
            Some(launcher::SEARCH),
            "Command Palette quit"
        );
        machine.start(PALETTE + 1, Kind::CommandPalette);
        assert_eq!(watch.poll_in(AUTO, &local, 33_000), Some(win_space()));
        let [_, palette, _] = PowerToys::paths(&local);
        write(&palette, r#"{"Hotkey":{"win":true,"code":71}}"#);
        // The watch rereads a file only when its modified time changes, and a rewrite
        // within one clock tick of the first write can keep it.
        std::fs::File::options()
            .write(true)
            .open(&palette)
            .unwrap()
            .set_modified(SystemTime::now() + std::time::Duration::from_secs(1))
            .unwrap();
        assert_eq!(
            watch.poll_in(AUTO, &local, 35_000),
            Some(launcher::SEARCH),
            "Win+G is refused"
        );
        assert_eq!(
            watch.refused.map(|(source, _)| source),
            Some(Source::CommandPalette)
        );
        let _ = std::fs::remove_dir_all(&local);
    }

    #[test]
    fn search_and_custom_never_look_at_processes() {
        let local = scratch("search");
        let mut watch = Watch::new(Untouched);
        assert_eq!(watch.poll_in(SEARCH, &local, 0), Some(launcher::SEARCH));
        let custom = Launcher {
            cmd_space: CmdSpace::Custom,
            custom: None,
        };
        assert_eq!(watch.poll_in(custom, &local, 2_000), None);
    }

    #[test]
    fn snapshots_look_for_a_launcher_only_every_30_seconds() {
        let local = powertoys_files("discover");
        let machine = Fake::default();
        let mut watch = Watch::new(machine.clone());
        assert_eq!(watch.poll_in(AUTO, &local, 0), Some(launcher::SEARCH));
        assert_eq!(machine.snapshots(), 1, "the first tick looks");
        for now in (2_000..30_000).step_by(2_000) {
            assert_eq!(watch.poll_in(AUTO, &local, now), None);
        }
        assert_eq!(
            machine.snapshots(),
            1,
            "nothing to look for until 30 s pass"
        );
        machine.start(POWERTOYS, Kind::PowerToys);
        assert_eq!(
            watch.poll_in(AUTO, &local, 30_000),
            Some(alt_space()),
            "PowerToys Run found"
        );
        assert_eq!(machine.snapshots(), 2);
        machine.start(PALETTE, Kind::CommandPalette);
        assert_eq!(watch.poll_in(AUTO, &local, 58_000), None, "not found yet");
        assert_eq!(
            watch.poll_in(AUTO, &local, 60_000),
            Some(win_space()),
            "Command Palette found"
        );
        assert_eq!(machine.snapshots(), 3);
        for now in (62_000..600_000).step_by(2_000) {
            assert_eq!(watch.poll_in(AUTO, &local, now), None);
        }
        assert_eq!(
            machine.snapshots(),
            3,
            "no snapshot while Command Palette is watched"
        );
        assert_eq!(machine.open(), 2);
        let _ = std::fs::remove_dir_all(&local);
    }

    #[test]
    fn a_launcher_that_quits_loses_cmd_space_at_once() {
        let local = powertoys_files("quit");
        let machine = Fake::default();
        machine.start(POWERTOYS, Kind::PowerToys);
        machine.start(PALETTE, Kind::CommandPalette);
        let mut watch = Watch::new(machine.clone());
        assert_eq!(watch.poll_in(AUTO, &local, 0), Some(win_space()));
        assert_eq!(machine.open(), 2);
        // The exit message polls right away, well before the next 30 s look.
        machine.stop(PALETTE);
        assert_eq!(watch.poll_in(AUTO, &local, 100), Some(alt_space()));
        assert_eq!(machine.open(), 1, "the ended process's handle is closed");
        assert_eq!(
            machine.snapshots(),
            2,
            "an exit looks again for a launcher that started meanwhile"
        );
        machine.stop(POWERTOYS);
        assert_eq!(watch.poll_in(AUTO, &local, 200), Some(launcher::SEARCH));
        assert_eq!(machine.open(), 0);
        let _ = std::fs::remove_dir_all(&local);
    }

    #[test]
    fn handles_close_when_the_setting_changes_or_the_watch_ends() {
        let local = powertoys_files("setting");
        let machine = Fake::default();
        machine.start(PALETTE, Kind::CommandPalette);
        let mut watch = Watch::new(machine.clone());
        assert_eq!(watch.poll_in(AUTO, &local, 0), Some(win_space()));
        assert_eq!(machine.open(), 1);
        assert_eq!(watch.poll_in(SEARCH, &local, 2_000), Some(launcher::SEARCH));
        assert_eq!(machine.open(), 0, "search closes every handle");
        assert_eq!(watch.poll_in(SEARCH, &local, 40_000), None);
        assert_eq!(machine.snapshots(), 1, "search never looks");
        let powertoys = Launcher {
            cmd_space: CmdSpace::PowerToys,
            custom: None,
        };
        assert_eq!(watch.poll_in(powertoys, &local, 42_000), Some(win_space()));
        assert_eq!(machine.snapshots(), 2, "switching back looks at once");
        assert_eq!(machine.open(), 1);
        drop(watch);
        assert_eq!(machine.open(), 0, "quitting closes every handle");
        let _ = std::fs::remove_dir_all(&local);
    }

    #[test]
    fn a_launcher_that_cant_be_opened_is_looked_for_every_tick() {
        let local = powertoys_files("sealed");
        let machine = Fake::default();
        machine.start(PALETTE, Kind::CommandPalette);
        machine.0.borrow_mut().sealed.push(PALETTE);
        let mut watch = Watch::new(machine.clone());
        assert_eq!(watch.poll_in(AUTO, &local, 0), Some(win_space()));
        assert_eq!(watch.poll_in(AUTO, &local, 2_000), None);
        assert_eq!(machine.snapshots(), 2);
        machine.stop(PALETTE);
        assert_eq!(watch.poll_in(AUTO, &local, 4_000), Some(launcher::SEARCH));
        assert_eq!(machine.open(), 0);
        let _ = std::fs::remove_dir_all(&local);
    }

    #[test]
    fn a_process_listed_after_it_ended_doesnt_count() {
        /// Listed by the snapshot, gone by the time it's checked.
        struct Lingering;
        impl Processes for Lingering {
            type Exit = ();
            fn launchers(&mut self) -> Vec<(u32, Kind)> {
                vec![(PALETTE, Kind::CommandPalette)]
            }
            fn watch(&mut self, _: u32) -> Option<()> {
                Some(())
            }
            fn ended(&self, (): &()) -> bool {
                true
            }
        }
        let mut tracker = Tracker::default();
        assert_eq!(tracker.update(0, true, &mut Lingering), Running::default());
        assert_eq!(tracker.watched.len(), 0);
    }

    #[test]
    fn shortcuts_read_plainly_in_the_log() {
        let hotkey = Hotkey {
            win: true,
            alt: true,
            code: 0x47,
            ..Hotkey::default()
        };
        assert_eq!(describe(hotkey), "Win+Alt+0x47");
    }

    mod real {
        use super::super::*;
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        use std::time::{Duration, Instant};
        use windows_sys::Win32::Foundation::FILETIME;
        use windows_sys::Win32::System::Threading::{
            CREATE_NO_WINDOW, GetCurrentProcess, GetCurrentThread, GetProcessHandleCount,
            GetThreadTimes,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, HWND_MESSAGE, MSG, PM_REMOVE, PeekMessageW,
        };

        /// A message-only window owned by the test's thread.
        fn window() -> HWND {
            let class = crate::win::wide("STATIC");
            // SAFETY: STATIC is a system class, and the name outlives the call.
            let hwnd = unsafe {
                CreateWindowExW(
                    0,
                    class.as_ptr(),
                    std::ptr::null(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                )
            };
            assert!(!hwnd.is_null());
            hwnd
        }

        fn handles() -> u32 {
            let mut count = 0;
            // SAFETY: the pseudo handle needs no closing, and `count` outlives the call.
            unsafe { GetProcessHandleCount(GetCurrentProcess(), &raw mut count) };
            count
        }

        /// Waits up to 5 s for the exit message.
        fn exit_message(hwnd: HWND) -> bool {
            let start = Instant::now();
            // SAFETY: MSG is plain data, and all zeros is a valid value.
            let mut msg: MSG = unsafe { std::mem::zeroed() };
            while start.elapsed() < Duration::from_secs(5) {
                // SAFETY: the window belongs to this thread.
                let got = unsafe {
                    PeekMessageW(
                        &raw mut msg,
                        hwnd,
                        WM_LAUNCHER_EXITED,
                        WM_LAUNCHER_EXITED,
                        PM_REMOVE,
                    )
                };
                if got != 0 {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            false
        }

        /// Starts a process that ends at once, watches it, and checks its end arrives.
        fn round(system: &mut System, hwnd: HWND) {
            // Without a console of its own, so no terminal window opens for it.
            let mut child = Command::new("cmd")
                .args(["/c", "exit"])
                .creation_flags(CREATE_NO_WINDOW)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let exit = system.watch(child.id()).expect("opened the process");
            child.wait().unwrap();
            assert!(exit_message(hwnd), "the exit was posted");
            assert!(system.ended(&exit));
            drop(exit);
        }

        #[test]
        fn watching_processes_leaks_no_handles() {
            const ROUNDS: u32 = 100;
            let hwnd = window();
            let mut system = System::new(hwnd);
            // The thread pool starts its threads on the first rounds.
            for _ in 0..2 {
                round(&mut system, hwnd);
            }
            let before = handles();
            for _ in 0..ROUNDS {
                round(&mut system, hwnd);
            }
            let after = handles();
            // Other tests run in this process meanwhile and open their own handles, so the
            // check allows some drift, which reached 22 handles on a CI runner. A leak adds at
            // least one handle a round, so 100 rounds put it well past the drift.
            assert!(
                after < before + ROUNDS / 2,
                "{before} handles before, {after} after {ROUNDS} rounds"
            );
            // SAFETY: the window belongs to this thread.
            unsafe { DestroyWindow(hwnd) };
        }

        /// This thread's CPU time in milliseconds.
        fn cpu_ms() -> f64 {
            let mut times = [FILETIME::default(); 4];
            let [created, exited, kernel, user] = &mut times;
            // SAFETY: the pseudo handle needs no closing, and the times outlive the call.
            unsafe { GetThreadTimes(GetCurrentThread(), created, exited, kernel, user) };
            let ticks = |time: &FILETIME| {
                (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
            };
            #[allow(clippy::cast_precision_loss)]
            let ms = (ticks(&times[2]) + ticks(&times[3])) as f64 / 10_000.0;
            ms
        }

        /// Wall and CPU milliseconds per call of `tick`.
        fn cost(calls: u32, mut tick: impl FnMut(u32)) -> (f64, f64) {
            let (start, cpu) = (Instant::now(), cpu_ms());
            for call in 0..calls {
                tick(call);
            }
            let wall = start.elapsed().as_secs_f64() * 1000.0;
            (wall / f64::from(calls), (cpu_ms() - cpu) / f64::from(calls))
        }

        /// Times a config tick's launcher work the old way, a snapshot every tick, against
        /// the watch. Run with `cargo test -p rekey --release -- --ignored --nocapture
        /// tick_cost`.
        #[test]
        #[ignore = "a measurement, not a check"]
        fn tick_cost() {
            const CALLS: u32 = 300;
            let local = local_app_data().unwrap_or_default();
            let (old_wall, old_cpu) = cost(CALLS, |_| {
                for path in PowerToys::paths(&local) {
                    let _ = std::fs::metadata(path).and_then(|meta| meta.modified());
                }
                std::hint::black_box(rekey_settings::launcher_processes());
            });
            let hwnd = window();
            let mut watch = Watch::new(System::new(hwnd));
            watch.poll_in(Launcher::default(), &local, 0);
            let running = watch.running;
            let (new_wall, new_cpu) = cost(CALLS, |call| {
                watch.poll_in(Launcher::default(), &local, u64::from(call + 1) * 2_000);
            });
            let snapshots = watch.tracker.last != Some(0);
            println!("launchers running: {running:?}; snapshots after the first: {snapshots}");
            println!("old tick: {old_wall:.3} ms wall, {old_cpu:.3} ms CPU");
            println!("new tick: {new_wall:.3} ms wall, {new_cpu:.3} ms CPU");
            // Without Command Palette, one tick in 15 also takes the snapshot.
            println!(
                "new tick looking for a launcher: {:.3} ms CPU on average",
                new_cpu + old_cpu / 15.0
            );
            drop(watch);
            // SAFETY: the window belongs to this thread.
            unsafe { DestroyWindow(hwnd) };
        }
    }
}
