//! A live run: start a scratch rekey behind the recording hooks, play each case, and judge it.

use crate::cases::{Phase, Resolved};
use crate::check::{self, CONFIG_RELOADED, HOOK_INSTALLED};
use crate::instance::{Instance, write_config};
use crate::notation::{Event, Input, Step};
use crate::win::{self, Harness};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

/// How long a case waits for the events and commands it expects.
const SETTLE: Duration = Duration::from_millis(500);
/// How long a case keeps listening after the last expected event, to catch extra ones.
const GRACE: Duration = Duration::from_millis(80);

#[derive(Debug)]
pub struct Outcome {
    pub name: &'static str,
    pub expected: Vec<Event>,
    pub actual: Vec<Event>,
    pub problems: Vec<String>,
}

#[derive(Debug)]
pub enum Stop {
    /// The run couldn't go on, such as when the test window lost focus.
    Failed(String),
    /// The person at the keyboard pressed Esc.
    Asked,
}

/// Everything a run sets up, torn down in the safe order: keys up, rekey stopped, then hooks.
#[derive(Debug)]
struct Session {
    held: Vec<Input>,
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
            return Err(Stop::Failed(
                "couldn't bring the test window to the front".to_owned(),
            ));
        }
    }
    // rekey classifies the window in focus when focus changes, on its own thread.
    thread::sleep(Duration::from_millis(150));
    Ok(())
}

/// Plays the cases against a scratch rekey and returns each one's outcome, in order.
pub fn run(
    exe: &Path,
    dir: &Path,
    cases: &[Resolved],
    trace: bool,
) -> (Vec<Outcome>, Option<Stop>) {
    let mut outcomes = Vec::new();
    let stop = play(exe, dir, cases, trace, &mut outcomes).err();
    (outcomes, stop)
}

fn play(
    exe: &Path,
    dir: &Path,
    cases: &[Resolved],
    trace: bool,
    outcomes: &mut Vec<Outcome>,
) -> Result<(), Stop> {
    let failed = Stop::Failed;
    let Some(first) = cases.first() else {
        return Ok(());
    };
    let mut phase = first.phase;
    write_config(dir, &phase.config()).map_err(failed)?;
    win::handle_console_stop();
    let mut session = Session {
        held: Vec::new(),
        instance: None,
        harness: Some(Harness::start().map_err(failed)?),
    };
    if !win::bring_to_front(session.harness().window()) {
        return Err(Stop::Failed(
            "couldn't bring the test window to the front, so the run would test another app"
                .to_owned(),
        ));
    }
    session.instance = Some(Instance::start(exe, dir, trace).map_err(failed)?);
    session
        .instance()
        .wait_for_line(0, HOOK_INSTALLED, Duration::from_secs(10))
        .map_err(failed)?;
    refocus(&session)?;
    for case in cases {
        if case.phase != phase {
            switch_phase(&mut session, dir, case.phase)?;
            phase = case.phase;
        }
        outcomes.push(play_case(&mut session, case)?);
    }
    Ok(())
}

fn switch_phase(session: &mut Session, dir: &Path, phase: Phase) -> Result<(), Stop> {
    let offset = session.instance().log_len();
    write_config(dir, &phase.config()).map_err(Stop::Failed)?;
    session
        .instance()
        .wait_for_line(offset, CONFIG_RELOADED, Duration::from_secs(6))
        .map_err(Stop::Failed)?;
    refocus(session)
}

fn play_case(session: &mut Session, case: &Resolved) -> Result<Outcome, Stop> {
    if win::foreground() != session.harness().window() {
        return Err(Stop::Failed(format!(
            "the test window lost focus before case {}",
            case.name
        )));
    }
    if !session.instance().running() {
        return Err(Stop::Failed(format!(
            "rekey exited before case {}",
            case.name
        )));
    }
    let offset = session.instance().log_len();
    win::clear_records();
    for step in &case.steps {
        if win::stop_requested() {
            return Err(Stop::Asked);
        }
        session.press(*step).map_err(Stop::Failed)?;
        settle_quiet();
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
    let actual = recorded();
    session.release_all();
    let problems = check::judge(&case.expect, &actual, &case.commands, &commands);
    Ok(Outcome {
        name: case.name,
        expected: case.expect.clone(),
        actual,
        problems,
    })
}
