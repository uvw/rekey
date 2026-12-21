//! A live run: start a scratch Rekey behind the recording hooks, play each case, and judge it.

use crate::cases::{Phase, Resolved};
use crate::check::{self, CONFIG_RELOADED, HOOK_INSTALLED, StepTiming};
use crate::instance::{Instance, write_config};
use crate::lang::LangHotkey;
use crate::notation::{Event, Input, Step};
use crate::png;
use crate::replay;
use crate::win::{self, Harness};
use rekey_core::ipc::DaemonState;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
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

#[derive(Debug, Default)]
pub struct Outcome {
    pub name: &'static str,
    pub expected: Vec<Event>,
    pub actual: Vec<Event>,
    pub problems: Vec<String>,
    /// What the hooks recorded, for `--trace` and the report.
    pub raw: Vec<check::Raw>,
    /// The slowest step's delay from injection to its first event, in microseconds.
    pub slowest: Option<u64>,
    pub steps: Vec<Step>,
    pub timings: Vec<StepTiming>,
    /// What Rekey logged during the case, with Rekey's own time stamps.
    pub log: String,
    /// How many times the case was played, since another window taking focus replays it.
    pub tries: u32,
    /// Which pass over the cases this was, from 1, when `--repeat` runs them more than once.
    pub round: Option<u32>,
}

impl Outcome {
    /// The case's name, with its round when the run repeats.
    pub fn label(&self) -> String {
        match self.round {
            Some(round) => format!("{} #{round}", self.name),
            None => self.name.to_owned(),
        }
    }
}

#[derive(Debug)]
pub enum Stop {
    /// The run couldn't go on, such as when Rekey exited.
    Failed(String),
    /// Another window took focus. The case is played again.
    FocusLost(String),
    /// The person at the keyboard pressed Esc.
    Asked,
}

/// Everything a run sets up, torn down in the safe order: keys up, Rekey stopped, then hooks.
#[derive(Debug)]
struct Session {
    /// Resumes the paused copies if [`Session`]'s drop hasn't. That drop resumes them once Rekey
    /// and the hooks are gone.
    _others: PausedOthers,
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
            let _ = win::inject(Step {
                input,
                down: false,
                program: false,
            });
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
        PausedOthers::resume_all();
        win::mark_cleaned();
    }
}

/// How long the user's paused copy gets to answer a resume in an emergency.
const EMERGENCY_RESUME: Duration = Duration::from_secs(1);
/// How long a closed console, a sign-out, or a shutdown waits for the run's own cleanup.
const OWN_CLEANUP: Duration = Duration::from_millis(1500);
/// How long an emergency waits for the scratch Rekey to quit.
const SCRATCH_QUIT: Duration = Duration::from_secs(1);

/// The cleanup for a closed console, a sign-out, or a shutdown. Windows ends the process
/// 5 seconds after a console close, so every paused copy, the user's Rekey included, resumes
/// first and at once. The run's own cleanup then gets a moment before [`stop_and_release`]
/// does the rest: about 3.5 seconds at worst, however many copies the run paused.
///
/// Nothing here writes to the console, which may be going away: a failed write would panic
/// and abort the cleanup.
fn end_of_process_cleanup() {
    end_in_order(
        || PausedOthers::resume_quietly(EMERGENCY_RESUME),
        win::wait_cleaned,
        stop_and_release,
    );
}

/// Calls `resume`, then waits with `cleaned` for the run's own cleanup, and calls `rest`
/// when it doesn't come.
fn end_in_order(
    resume: impl FnOnce(),
    cleaned: impl FnOnce(Duration) -> bool,
    rest: impl FnOnce(),
) {
    resume();
    if !cleaned(OWN_CLEANUP) {
        rest();
    }
}

/// The cleanup for a panic in a build that aborts, before [`Session`] drops. Resumes the
/// copies the run paused, then [`stop_and_release`].
fn emergency_cleanup() {
    PausedOthers::resume_quietly(EMERGENCY_RESUME);
    stop_and_release();
}

/// Lets every key through, stops the scratch Rekey so it releases what it pressed, and
/// releases whatever is still down.
fn stop_and_release() {
    win::open_hooks();
    let own = rekey_core::ipc::daemon_class(crate::instance::INSTANCE);
    if win::close_window(&own) {
        let start = Instant::now();
        while win::window_exists(&own) && start.elapsed() < SCRATCH_QUIT {
            thread::sleep(Duration::from_millis(25));
        }
    }
    let leaked = win::held_in_windows();
    if !leaked.is_empty() {
        win::release_in_windows(&leaked);
    }
    win::mark_cleaned();
}

/// Runs [`emergency_cleanup`] on a panic. With `panic = "abort"`, as in the release profile,
/// the panic hook still runs but nothing drops. An unwinding panic drops the session instead.
fn cleanup_on_abort() {
    if cfg!(panic = "abort") {
        let report = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            report(info);
            emergency_cleanup();
        }));
    }
}

/// Other running copies of Rekey, such as the user's own, paused for the run. A copy whose hook
/// goes in after the harness's, as when it reinstalls a dropped hook, sees the harness's keys
/// first and remaps them. A paused copy passes keys through unchanged.
///
/// The paused copies' window classes live in [`PAUSED`], so a console close or a panic can
/// resume them from another thread. Each stays there until a resume to it has been answered
/// or has timed out.
#[derive(Debug, Default)]
struct PausedOthers;

static PAUSED: Mutex<Vec<String>> = Mutex::new(Vec::new());

impl PausedOthers {
    fn pause() -> Self {
        let own = rekey_core::ipc::daemon_class(crate::instance::INSTANCE);
        for class in win::daemon_classes() {
            if class == own {
                continue;
            }
            let name = instance_name(&class);
            let state = win::send_registered(&class, rekey_core::ipc::MSG_STATE, 0)
                .ok()
                .and_then(DaemonState::from_reply);
            if !matches!(
                state,
                Some(DaemonState::Running | DaemonState::PausedForExclusion)
            ) {
                continue;
            }
            match win::send_registered(&class, rekey_core::ipc::MSG_PAUSE, 1) {
                Ok(_) => {
                    println!(
                        "paused the Rekey running as instance `{name}` for the run; it resumes \
                         when the run ends, or resume it from its tray menu"
                    );
                    PAUSED
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push(class);
                }
                Err(error) => eprintln!("couldn't pause the Rekey instance `{name}`: {error}"),
            }
        }
        Self
    }

    /// Resumes every paused copy and says how each went.
    fn resume_all() {
        for (class, result) in resume_listed(&PAUSED, Duration::from_secs(2)) {
            let name = instance_name(&class);
            match result {
                Ok(_) => println!("resumed the Rekey instance `{name}`"),
                Err(error) => eprintln!(
                    "couldn't resume the Rekey instance `{name}`: {error}; resume it from its \
                     tray menu"
                ),
            }
        }
    }

    /// Resumes every paused copy without a word, giving each `timeout` to answer.
    fn resume_quietly(timeout: Duration) {
        let _ = resume_listed(&PAUSED, timeout);
    }
}

/// Resumes every copy in `paused` at once, giving each `timeout` to answer, and returns how
/// each went. A copy leaves the list only once its resume is over. A console close while the
/// main thread still waits on a copy resumes it too and waits for its answer. Resuming a copy
/// twice does nothing.
fn resume_listed(
    paused: &Mutex<Vec<String>>,
    timeout: Duration,
) -> Vec<(String, Result<isize, String>)> {
    let classes = paused
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let results: Vec<Result<isize, String>> = thread::scope(|scope| {
        let sends: Vec<_> = classes
            .iter()
            .map(|class| {
                scope.spawn(move || {
                    win::send_registered_within(class, rekey_core::ipc::MSG_PAUSE, 0, timeout)
                })
            })
            .collect();
        sends
            .into_iter()
            .map(|send| {
                send.join()
                    .unwrap_or_else(|_| Err("the resume panicked".to_owned()))
            })
            .collect()
    });
    paused
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .retain(|class| !classes.contains(class));
    classes.into_iter().zip(results).collect()
}

impl Drop for PausedOthers {
    fn drop(&mut self) {
        Self::resume_all();
    }
}

fn instance_name(class: &str) -> &str {
    class
        .strip_prefix(&rekey_core::ipc::daemon_class(""))
        .unwrap_or(class)
}

/// Waits until no event has arrived for a short while, so the next step lands after Rekey has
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
    // Rekey classifies the window in focus when focus changes, on its own thread.
    thread::sleep(Duration::from_millis(150));
    Ok(())
}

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
    /// Whether to let Rekey's language switch reach Windows and check the language changes.
    pub language_switch: bool,
    /// How many times to play the cases. With more than one, the run ends at the first
    /// failure, and after [`ROUNDS_BUDGET`].
    pub rounds: u32,
}

/// The name the settings window step reports under.
pub const SETTINGS_STEP: &str = "settings-window";
pub const LANGUAGE_STEP: &str = "language-changes";
/// A repeated run starts no more cases after this long, so it stays within the half minute
/// the person at the keyboard set aside. The first round always runs in full.
pub const ROUNDS_BUDGET: Duration = Duration::from_secs(25);
/// How long a language switch may take to show in the test window's thread.
const LANGUAGE_WAIT: Duration = Duration::from_secs(1);

/// Plays the cases against a scratch Rekey and returns each one's outcome, in order.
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
    win::handle_console_stop(end_of_process_cleanup);
    cleanup_on_abort();
    let stuck = win::held_in_windows();
    if !stuck.is_empty() {
        eprintln!(
            "released keys Windows saw held before the run: {}",
            names(&stuck)
        );
        win::release_in_windows(&stuck);
    }
    let others = PausedOthers::pause();
    let mut session = Session {
        _others: others,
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
    wait_for_launcher(&mut session, 0, phase)?;
    if phase == Phase::Paused {
        session.instance().set_paused(true).map_err(failed)?;
    }
    refocus(&session)?;
    let repeating = plan.rounds > 1;
    let start = Instant::now();
    'rounds: for round in 1..=plan.rounds {
        for case in cases {
            if round > 1 && start.elapsed() > ROUNDS_BUDGET {
                break 'rounds;
            }
            if case.phase != phase {
                switch_phase(&mut session, dir, phase, case.phase)?;
                phase = case.phase;
            }
            let mut outcome = play_with_retries(&mut session, case)?;
            outcome.round = repeating.then_some(round);
            let failed = !outcome.problems.is_empty();
            outcomes.push(outcome);
            if repeating && failed {
                return Ok(());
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

/// Plays a case, again when another window took focus, up to [`FOCUS_TRIES`] times.
fn play_with_retries(session: &mut Session, case: &Resolved) -> Result<Outcome, Stop> {
    let mut tries = 1;
    loop {
        match play_case(session, case) {
            Ok(mut outcome) => {
                outcome.tries = tries;
                return Ok(outcome);
            }
            Err(Stop::FocusLost(reason)) if tries < FOCUS_TRIES => {
                println!("      {reason}; playing it again");
                session.release_all();
                tries += 1;
                refocus(session)?;
            }
            Err(stop) => return Err(stop),
        }
    }
}

/// Turns the pass-through of Rekey's keys off again, however the check ends.
struct PassSent;

impl Drop for PassSent {
    fn drop(&mut self) {
        win::pass_sent_keys(false);
    }
}

/// Presses Caps Lock with Rekey's output let through to Windows, and waits for the test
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
                    program: false,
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

/// Checks that Caps Lock really changes the input language, then switches back to where the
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
            "the input language stayed {before:#x} after Caps Lock"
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
        actual,
        problems,
        raw,
        tries: 1,
        ..Outcome::default()
    })
}

/// Until `WebView2` draws the page, the window's client area is one background color. Text
/// alone brings far more colors than this, through antialiasing.
const PAGE_COLORS: usize = 16;
/// How long the page may take to draw after the window appears. A first start makes a new
/// `WebView2` profile, which takes a few seconds on a busy machine.
const PAGE_WAIT: Duration = Duration::from_secs(15);

/// Captures the settings window's client area once the page has drawn.
fn wait_for_page(window: usize) -> Result<(u32, u32, Vec<u8>), String> {
    win::bring_to_front(window);
    let start = Instant::now();
    loop {
        let (_, _, rgb) = win::capture(window)?;
        let colors = png::colors(&rgb, PAGE_COLORS);
        if colors >= PAGE_COLORS {
            // Let the page finish laying out before the capture that gets saved.
            thread::sleep(Duration::from_millis(300));
            return win::capture(window);
        }
        if start.elapsed() > PAGE_WAIT {
            return Err(format!(
                "the page didn't draw within {} s: the window showed {colors} color{}",
                PAGE_WAIT.as_secs(),
                if colors == 1 { "" } else { "s" }
            ));
        }
        thread::sleep(Duration::from_millis(200));
    }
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
                match wait_for_page(window) {
                    Ok((width, height, rgb)) => {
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
        problems,
        tries: 1,
        ..Outcome::default()
    }
}

/// Waits for Rekey to log the launcher `phase` sets. Rekey logs it after "config reloaded",
/// just before it hands the hook thread the new Cmd+Space chord. The refocus that follows
/// gives the hook thread time to take it.
fn wait_for_launcher(session: &mut Session, offset: u64, phase: Phase) -> Result<(), Stop> {
    let line = format!("Cmd+Space opens {}", phase.cmd_space().1);
    session
        .instance()
        .wait_for_line(offset, &line, Duration::from_secs(6))
        .map_err(Stop::Failed)
}

fn switch_phase(session: &mut Session, dir: &Path, from: Phase, to: Phase) -> Result<(), Stop> {
    if from.config() != to.config() {
        let offset = session.instance().log_len();
        write_config(dir, &to.config()).map_err(Stop::Failed)?;
        session
            .instance()
            .wait_for_line(offset, CONFIG_RELOADED, Duration::from_secs(6))
            .map_err(Stop::Failed)?;
        if from.cmd_space() != to.cmd_space() {
            wait_for_launcher(session, offset, to)?;
        }
    }
    if (from == Phase::Paused) != (to == Phase::Paused) {
        session
            .instance()
            .set_paused(to == Phase::Paused)
            .map_err(Stop::Failed)?;
    }
    refocus(session)
}

/// Stops the run when another window took focus: Rekey would classify that window instead,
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

/// The problem with the slowest step, when it took longer than [`LATENCY_LIMIT`].
fn latency_problem(case: &Resolved, slowest: Option<(usize, u64)>) -> Option<String> {
    let (index, delay) = slowest?;
    if delay <= u64::try_from(LATENCY_LIMIT.as_micros()).unwrap_or(u64::MAX) {
        return None;
    }
    let step = case.steps[index];
    let sign = if step.down { '+' } else { '-' };
    Some(if delay == u64::MAX {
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
    })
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
    problems.extend(latency_problem(case, slowest));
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
        steps: case.steps.clone(),
        timings,
        log: session.instance().log_since(offset),
        tries: 1,
        round: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn a_console_close_resumes_the_users_rekey_before_it_waits() {
        for own_cleanup in [true, false] {
            let steps = RefCell::new(Vec::new());
            end_in_order(
                || steps.borrow_mut().push("resume"),
                |_| {
                    steps.borrow_mut().push("wait");
                    own_cleanup
                },
                || steps.borrow_mut().push("rest"),
            );
            let want: &[&str] = if own_cleanup {
                &["resume", "wait"]
            } else {
                &["resume", "wait", "rest"]
            };
            assert_eq!(steps.into_inner(), want);
        }
    }

    /// A copy of Rekey made for a test: a window of a class unique to this process that answers
    /// a resume after `delay`. Returns its class and how many messages it answered.
    fn test_copy(name: &str, delay: Duration) -> (String, &'static AtomicUsize) {
        let class = format!("rekey-e2e-test-{}-{name}", std::process::id());
        let answered = win::answering_window(&class, delay);
        (class, answered)
    }

    #[test]
    fn a_console_close_resumes_a_copy_the_main_thread_is_still_resuming() {
        let (class, answered) = test_copy("busy", Duration::from_millis(300));
        let paused = Mutex::new(vec![class]);
        thread::scope(|scope| {
            let main = scope.spawn(|| resume_listed(&paused, Duration::from_secs(2)));
            thread::sleep(Duration::from_millis(50));
            let start = Instant::now();
            let close = resume_listed(&paused, Duration::from_secs(1));
            assert_eq!(close.len(), 1, "the close resumes it too");
            assert!(close[0].1.is_ok(), "{close:?}");
            assert!(
                start.elapsed() >= Duration::from_millis(200),
                "the close returns only once the copy answered"
            );
            assert!(main.join().is_ok_and(|main| main[0].1.is_ok()));
        });
        assert_eq!(answered.load(Ordering::Relaxed), 2);
        assert_eq!(paused.into_inner().unwrap(), Vec::<String>::new());
    }

    #[test]
    fn paused_copies_resume_at_once() {
        let copies: Vec<_> = (0..3)
            .map(|n| test_copy(&format!("slow{n}"), Duration::from_millis(400)))
            .collect();
        let paused = Mutex::new(copies.iter().map(|(class, _)| class.clone()).collect());
        let start = Instant::now();
        let resumed = resume_listed(&paused, EMERGENCY_RESUME);
        assert!(
            start.elapsed() < EMERGENCY_RESUME,
            "one after another they'd take 1.2 s: {:?}",
            start.elapsed()
        );
        assert!(
            resumed.iter().all(|(_, result)| result.is_ok()),
            "{resumed:?}"
        );
        for (_, answered) in copies {
            assert_eq!(answered.load(Ordering::Relaxed), 1);
        }
        assert_eq!(paused.into_inner().unwrap(), Vec::<String>::new());
    }

    #[test]
    fn a_copy_that_doesnt_answer_comes_off_the_list_after_one_try() {
        let class = format!("rekey-e2e-test-{}-gone", std::process::id());
        let paused = Mutex::new(vec![class]);
        let resumed = resume_listed(&paused, EMERGENCY_RESUME);
        assert!(resumed[0].1.is_err());
        assert_eq!(paused.into_inner().unwrap(), Vec::<String>::new());
    }

    /// The paused copies resume at once, as [`paused_copies_resume_at_once`] shows, so the
    /// worst case doesn't grow with their number.
    #[test]
    fn a_console_close_cleans_up_well_inside_its_five_seconds() {
        // The rest, releasing keys, takes milliseconds.
        let worst = EMERGENCY_RESUME + OWN_CLEANUP + SCRATCH_QUIT;
        assert!(worst <= Duration::from_millis(3500), "{worst:?}");
    }
}
