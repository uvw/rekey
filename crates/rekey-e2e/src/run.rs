//! A live run: start a scratch rekey behind the recording hooks, play each case, and judge it.

use crate::cases::{Phase, Resolved};
use crate::check::{self, CONFIG_RELOADED, HOOK_INSTALLED, StepTiming};
use crate::instance::{Instance, write_config};
use crate::lang::LangHotkey;
use crate::notation::{Event, Input, Step};
use crate::png;
use crate::replay;
use crate::win::{self, Harness};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

/// How long a case waits for the events and commands it expects.
const SETTLE: Duration = Duration::from_millis(500);
/// The longest a step may take to come out of rekey.
const LATENCY_LIMIT: Duration = Duration::from_millis(50);
/// How long a step waits for the events the engine says it produces.
const STEP_WAIT: Duration = Duration::from_millis(300);
/// How many times a case is played when other windows keep taking focus.
const FOCUS_TRIES: u32 = 3;
/// How long a case keeps listening after the last expected event, to catch extra ones.
const GRACE: Duration = Duration::from_millis(80);

#[derive(Debug)]
pub struct Outcome {
    pub name: &'static str,
    pub expected: Vec<Event>,
    pub actual: Vec<Event>,
    pub problems: Vec<String>,
    /// What the hooks recorded, for `--trace`.
    pub raw: Vec<check::Raw>,
    /// The slowest step's delay from injection to its first event, in microseconds.
    pub slowest: Option<u64>,
}

#[derive(Debug)]
pub enum Stop {
    /// The run couldn't go on, such as when rekey exited.
    Failed(String),
    /// Another window took focus. The case is played again.
    FocusLost(String),
    /// The person at the keyboard pressed Esc.
    Asked,
}

/// Everything a run sets up, torn down in the safe order: keys up, rekey stopped, then hooks.
#[derive(Debug)]
struct Session {
    lang: LangHotkey,
    held: Vec<Input>,
    /// Modifiers Windows saw held after the last case, so each leak is reported once.
    leaked: Vec<u16>,
    cursor: Option<(i32, i32)>,
    instance: Option<Instance>,
    harness: Option<Harness>,
}

impl Session {
    fn press(&mut self, step: Step) -> Result<(), String> {
        win::inject(step)?;
        self.held.retain(|input| *input != step.input);
        if step.down {
            self.held.push(step.input);
        }
        Ok(())
    }

    fn release_all(&mut self) {
        for input in std::mem::take(&mut self.held).into_iter().rev() {
            let _ = win::inject(Step { input, down: false });
        }
        settle_quiet();
    }

    fn harness(&self) -> &Harness {
        self.harness
            .as_ref()
            .expect("the harness lives as long as the session")
    }

    fn instance(&mut self) -> &mut Instance {
        self.instance
            .as_mut()
            .expect("rekey runs as long as the session")
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.release_all();
        self.instance.take();
        self.harness.take();
        let leaked = win::held_in_windows();
        if !leaked.is_empty() {
            eprintln!("released keys that got past the hooks: {}", names(&leaked));
            win::release_in_windows(&leaked);
        }
        if let Some(cursor) = self.cursor {
            win::move_cursor(cursor);
        }
    }
}

/// Waits until no event has arrived for a short while, so the next step lands after rekey has
/// finished with the last one.
fn settle_quiet() {
    let start = Instant::now();
    let mut count = win::record_count();
    let mut changed = start;
    while start.elapsed() < Duration::from_millis(250) {
        thread::sleep(Duration::from_millis(5));
        let now = win::record_count();
        if now != count {
            count = now;
            changed = Instant::now();
        } else if changed.elapsed() >= Duration::from_millis(20) {
            break;
        }
    }
}

fn names(vks: &[u16]) -> String {
    let names: Vec<String> = vks.iter().map(|vk| Input::Key(*vk).to_string()).collect();
    names.join(" ")
}

fn recorded() -> Vec<Event> {
    win::records()
        .into_iter()
        .filter_map(check::classify)
        .collect()
}

pub fn scratch_dir() -> PathBuf {
    std::env::temp_dir().join(format!("rekey-e2e-{}", std::process::id()))
}

fn refocus(session: &Session) -> Result<(), Stop> {
    let harness = session.harness();
    for window in [harness.other_window(), harness.window()] {
        if !win::bring_to_front(window) {
            return Err(Stop::Failed(format!(
                "couldn't take focus back from {}",
                win::foreground_program()
            )));
        }
    }
    // rekey classifies the window in focus when focus changes, on its own thread.
    thread::sleep(Duration::from_millis(150));
    Ok(())
}

/// Plays the cases against a scratch rekey and returns each one's outcome, in order.
/// What a live run does.
#[derive(Debug)]
pub struct Plan<'a> {
    pub exe: &'a Path,
    pub dir: &'a Path,
    pub cases: &'a [Resolved],
    pub lang: LangHotkey,
    pub trace: bool,
    /// Where to save a screenshot of the settings window, when the run opens it.
    pub settings_shot: Option<PathBuf>,
    /// Whether to let rekey's language switch reach Windows and check the language changes.
    pub language_switch: bool,
}

/// The name the settings window step reports under.
pub const SETTINGS_STEP: &str = "settings-window";
pub const LANGUAGE_STEP: &str = "language-changes";
/// How long a language switch may take to show in the test window's thread.
const LANGUAGE_WAIT: Duration = Duration::from_secs(1);

pub fn run(plan: &Plan) -> (Vec<Outcome>, Option<Stop>) {
    let mut outcomes = Vec::new();
    let stop = play(plan, &mut outcomes).err();
    (outcomes, stop)
}

fn play(plan: &Plan, outcomes: &mut Vec<Outcome>) -> Result<(), Stop> {
    let Plan {
        exe,
        dir,
        cases,
        lang,
        trace,
        ..
    } = *plan;
    let failed = Stop::Failed;
    let mut phase = cases.first().map_or(Phase::Defaults, |case| case.phase);
    write_config(dir, &phase.config()).map_err(failed)?;
    win::handle_console_stop();
    let stuck = win::held_in_windows();
    if !stuck.is_empty() {
        eprintln!(
            "released keys Windows saw held before the run: {}",
            names(&stuck)
        );
        win::release_in_windows(&stuck);
    }
    let mut session = Session {
        lang,
        held: Vec::new(),
        leaked: Vec::new(),
        cursor: None,
        instance: None,
        harness: Some(Harness::start().map_err(failed)?),
    };
    if !win::bring_to_front(session.harness().window()) {
        return Err(Stop::Failed(format!(
            "couldn't take focus from {}, so the run would test another app",
            win::foreground_program()
        )));
    }
    session.cursor = win::park_cursor(session.harness().window());
    session.instance = Some(Instance::start(exe, dir, trace).map_err(failed)?);
    session
        .instance()
        .wait_for_line(0, HOOK_INSTALLED, Duration::from_secs(10))
        .map_err(failed)?;
    if phase == Phase::Paused {
        session.instance().set_paused(true).map_err(failed)?;
    }
    refocus(&session)?;
    for case in cases {
        if case.phase != phase {
            switch_phase(&mut session, dir, phase, case.phase)?;
            phase = case.phase;
        }
        let mut tries = 1;
        loop {
            match play_case(&mut session, case) {
                Ok(outcome) => {
                    outcomes.push(outcome);
                    break;
                }
                Err(Stop::FocusLost(reason)) if tries < FOCUS_TRIES => {
                    println!("      {reason}; playing it again");
                    session.release_all();
                    tries += 1;
                    refocus(&session)?;
                }
                Err(stop) => return Err(stop),
            }
        }
    }
    if plan.language_switch {
        outcomes.push(check_language_switch(&mut session)?);
    }
    if let Some(shot) = &plan.settings_shot {
        outcomes.push(check_settings(&mut session, exe, dir, shot));
    }
    Ok(())
}

/// Turns the pass-through of rekey's keys off again, however the check ends.
struct PassSent;

impl Drop for PassSent {
    fn drop(&mut self) {
        win::pass_sent_keys(false);
    }
}

/// Presses `CapsLock` with rekey's output let through to Windows, and waits for the test
/// window's input language to change. Returns the language afterwards.
fn switch_language(session: &mut Session) -> Result<usize, Stop> {
    let before = session.harness().layout();
    {
        let _pass = PassSent;
        win::pass_sent_keys(true);
        for down in [true, false] {
            session
                .press(Step {
                    input: Input::Key(rekey_core::keys::CAPITAL),
                    down,
                })
                .map_err(Stop::Failed)?;
            settle_quiet();
        }
    }
    let start = Instant::now();
    while session.harness().layout() == before && start.elapsed() < LANGUAGE_WAIT {
        thread::sleep(Duration::from_millis(20));
    }
    Ok(session.harness().layout())
}

/// Checks that `CapsLock` really changes the input language, then switches back to where the
/// person had it, since the change applies to their whole session.
fn check_language_switch(session: &mut Session) -> Result<Outcome, Stop> {
    let mut problems = Vec::new();
    if win::foreground() != session.harness().window() {
        refocus(session)?;
    }
    win::clear_records();
    let before = session.harness().layout();
    let after = switch_language(session)?;
    if after == before {
        problems.push(format!(
            "the input language stayed {before:#x} after CapsLock"
        ));
    }
    let mut now = after;
    for _ in 0..win::layout_count() {
        if now == before {
            break;
        }
        now = switch_language(session)?;
    }
    if now != before {
        problems.push(format!(
            "couldn't switch the input language back to {before:#x}; it's {now:#x}"
        ));
    }
    let raw = win::records();
    let actual = raw.iter().copied().filter_map(check::classify).collect();
    Ok(Outcome {
        name: LANGUAGE_STEP,
        expected: Vec::new(),
        actual,
        problems,
        raw,
        slowest: None,
    })
}

/// Opens the settings window as the scratch instance, screenshots it, and closes it.
fn check_settings(session: &mut Session, exe: &Path, dir: &Path, shot: &Path) -> Outcome {
    let mut problems = Vec::new();
    match session.instance().open_settings(exe, dir) {
        Err(error) => problems.push(error),
        Ok(mut child) => {
            let class = rekey_core::ipc::settings_class(crate::instance::INSTANCE);
            let start = Instant::now();
            let window = loop {
                if let Some(window) = win::find_visible(&class) {
                    break Some(window);
                }
                if let Ok(Some(status)) = child.try_wait() {
                    problems.push(format!("rekey.exe settings exited ({status})"));
                    break None;
                }
                if start.elapsed() > Duration::from_secs(15) {
                    problems.push("the settings window didn't appear within 15 s".to_owned());
                    break None;
                }
                thread::sleep(Duration::from_millis(100));
            };
            if let Some(window) = window {
                // WebView2 paints the page a moment after the window appears.
                thread::sleep(Duration::from_secs(2));
                win::bring_to_front(window);
                match win::capture(window) {
                    Ok((width, height, rgb)) => {
                        if png::is_flat(&rgb) {
                            problems
                                .push("the window is one flat color: the page didn't draw".into());
                        }
                        if let Err(error) = std::fs::write(shot, png::encode(width, height, &rgb)) {
                            problems.push(format!("couldn't save {}: {error}", shot.display()));
                        }
                    }
                    Err(error) => problems.push(error),
                }
                win::post_close(window);
            }
            let closing = Instant::now();
            while matches!(child.try_wait(), Ok(None)) {
                if closing.elapsed() > Duration::from_secs(5) {
                    problems.push("the settings window didn't close within 5 s".to_owned());
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                thread::sleep(Duration::from_millis(50));
            }
        }
    }
    Outcome {
        name: SETTINGS_STEP,
        expected: Vec::new(),
        actual: Vec::new(),
        problems,
        raw: Vec::new(),
        slowest: None,
    }
}

fn switch_phase(session: &mut Session, dir: &Path, from: Phase, to: Phase) -> Result<(), Stop> {
    if from.config() != to.config() {
        let offset = session.instance().log_len();
        write_config(dir, &to.config()).map_err(Stop::Failed)?;
        session
            .instance()
            .wait_for_line(offset, CONFIG_RELOADED, Duration::from_secs(6))
            .map_err(Stop::Failed)?;
    }
    if (from == Phase::Paused) != (to == Phase::Paused) {
        session
            .instance()
            .set_paused(to == Phase::Paused)
            .map_err(Stop::Failed)?;
    }
    refocus(session)
}

/// Stops the run when another window took focus: rekey would classify that window instead,
/// and Windows drops injected input while an elevated window is in front.
fn check_focus(session: &Session, case: &Resolved) -> Result<(), Stop> {
    if win::foreground() == session.harness().window() {
        return Ok(());
    }
    Err(Stop::FocusLost(format!(
        "{} took focus during case {}",
        win::foreground_program(),
        case.name
    )))
}

fn play_case(session: &mut Session, case: &Resolved) -> Result<Outcome, Stop> {
    check_focus(session, case)?;
    if !session.instance().running() {
        return Err(Stop::Failed(format!(
            "rekey exited before case {}",
            case.name
        )));
    }
    let offset = session.instance().log_len();
    let per_step = replay::replay(case, session.lang).per_step;
    let mut timings = Vec::new();
    win::clear_records();
    for (step, events) in case.steps.iter().zip(per_step) {
        if win::stop_requested() {
            return Err(Stop::Asked);
        }
        check_focus(session, case)?;
        let first_record = win::record_count();
        let sent_at = win::micros();
        session.press(*step).map_err(Stop::Failed)?;
        let waiting = Instant::now();
        while win::record_count() < first_record + events && waiting.elapsed() < STEP_WAIT {
            thread::sleep(Duration::from_millis(1));
        }
        settle_quiet();
        timings.push(StepTiming {
            sent_at,
            first_record,
            events,
        });
    }
    let start = Instant::now();
    while recorded().len() < case.expect.len() && start.elapsed() < SETTLE {
        thread::sleep(Duration::from_millis(5));
    }
    thread::sleep(GRACE);
    let mut commands = check::commands_in(&session.instance().log_since(offset));
    while commands.len() < case.commands.len() && start.elapsed() < SETTLE * 2 {
        thread::sleep(Duration::from_millis(20));
        commands = check::commands_in(&session.instance().log_since(offset));
    }
    let raw = win::records();
    let actual: Vec<Event> = raw.iter().copied().filter_map(check::classify).collect();
    session.release_all();
    check_focus(session, case)?;
    let mut problems = check::judge(&case.expect, &actual, &case.commands, &commands);
    if let Some((index, arrived)) = check::misplaced(&timings, &raw) {
        let step = case.steps[index];
        let sign = if step.down { '+' } else { '-' };
        problems.push(format!(
            "step {} ({sign}{}) produced {arrived} events; the engine says {}",
            index + 1,
            step.input,
            timings[index].events
        ));
    }
    let arrivals: Vec<u64> = raw.iter().map(|record| record.at).collect();
    let slowest = check::slowest(&timings, &arrivals);
    if let Some((index, delay)) = slowest
        && delay > u64::try_from(LATENCY_LIMIT.as_micros()).unwrap_or(u64::MAX)
    {
        let step = case.steps[index];
        let sign = if step.down { '+' } else { '-' };
        problems.push(if delay == u64::MAX {
            format!(
                "step {} ({sign}{}): nothing came out of rekey",
                index + 1,
                step.input
            )
        } else {
            format!(
                "step {} ({sign}{}) took {} ms to come out of rekey (limit {} ms)",
                index + 1,
                step.input,
                delay / 1000,
                LATENCY_LIMIT.as_millis()
            )
        });
    }
    let leaked = win::held_in_windows();
    let new: Vec<u16> = leaked
        .iter()
        .copied()
        .filter(|vk| !session.leaked.contains(vk))
        .collect();
    if !new.is_empty() {
        problems.push(format!(
            "Windows sees {} held: an event got past the hooks",
            names(&new)
        ));
    }
    session.leaked = leaked;
    Ok(Outcome {
        name: case.name,
        expected: case.expect.clone(),
        actual,
        problems,
        raw,
        slowest: slowest.map(|(_, delay)| delay),
    })
}
