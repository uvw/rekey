//! Checks a running Rekey end to end. It starts a scratch Rekey, presses keys through it, and
//! compares what comes out with the design. Its own keyboard hook swallows everything, so no
//! app receives the keys. It takes over the keyboard for about 15 seconds; Esc stops it.

mod cases;
mod check;
mod instance;
mod lang;
mod notation;
mod png;
mod replay;
mod report;
mod run;
mod toggle;
mod win;

use cases::{CASES, Resolved};
use lang::LangHotkey;
use notation::show;
use run::{Outcome, Stop};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// This program's file name, which the excluded-app cases add to "Excluded apps".
pub const PROGRAM: &str = "rekey-e2e.exe";

const USAGE: &str = "\
usage: rekey-e2e [--list] [--case <name>] [--skip <name>]... [--inject <steps>]
                 [--repeat <n>] [--shot <file>] [--alt-shift] [--no-build] [--trace]

  --list          list the cases and exit
  --case NAME     run one case
  --skip NAME     leave a case out; repeat for more
  --repeat N      play the cases N times, up to 100, stopping at the first failure or
                  once about 25 seconds have passed; skips the settings window
  --shot FILE     where to save the settings window's screenshot, a PNG
  --alt-shift     set Windows' language hot key to left Alt+Shift for this run, check
                  Caps Lock really switches the language, then restore both
  --inject STEPS  play steps such as \"+LWin +C -C -LWin\" and show what comes out; an
                  o in front, as in \"o+Tab\", sends a step as another program would
  --no-build      use the rekey.exe already built beside this program
  --trace         print every event the hooks saw, and start rekey with REKEY_TRACE=1,
                  which logs every key event";

#[derive(Debug, Default)]
#[allow(clippy::struct_excessive_bools)]
struct Options {
    list: bool,
    case: Option<String>,
    inject: Option<String>,
    skip: Vec<String>,
    shot: Option<PathBuf>,
    alt_shift: bool,
    build: bool,
    trace: bool,
    repeat: u32,
}

const MAX_REPEAT: u32 = 100;

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Options, String> {
    let mut options = Options {
        build: true,
        repeat: 1,
        ..Options::default()
    };
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--list" => options.list = true,
            "--case" => options.case = Some(args.next().ok_or("--case needs a case name")?),
            "--shot" => options.shot = Some(args.next().ok_or("--shot needs a file path")?.into()),
            "--alt-shift" => options.alt_shift = true,
            "--skip" => options
                .skip
                .push(args.next().ok_or("--skip needs a case name")?),
            "--inject" => options.inject = Some(args.next().ok_or("--inject needs steps")?),
            "--repeat" => {
                let count = args.next().ok_or("--repeat needs a count")?;
                options.repeat = count
                    .parse()
                    .ok()
                    .filter(|count| (1..=MAX_REPEAT).contains(count))
                    .ok_or(format!("--repeat takes 1 to {MAX_REPEAT}, not `{count}`"))?;
            }
            "--no-build" => options.build = false,
            "--trace" => options.trace = true,
            "-h" | "--help" => return Err(String::new()),
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    Ok(options)
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn build_rekey() -> Result<(), String> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = Command::new(cargo);
    command
        .args(["build", "-p", "rekey"])
        .current_dir(workspace_root());
    if !cfg!(debug_assertions) {
        // A release rekey.exe honors the live check's typed tag only with this feature.
        command.args(["--release", "--features", "e2e"]);
    }
    let status = command
        .status()
        .map_err(|error| format!("couldn't run cargo: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("cargo build -p rekey failed ({status})"))
    }
}

/// Whether the run opens the settings window: on a full run, or when asked for by name.
fn opens_settings(options: &Options) -> bool {
    if options.alt_shift || options.repeat > 1 {
        return false;
    }
    let named = options.case.as_deref() == Some(run::SETTINGS_STEP);
    let skipped = options.skip.iter().any(|name| name == run::SETTINGS_STEP);
    options.inject.is_none() && (named || (options.case.is_none() && !skipped))
}

fn select(lang: LangHotkey, name: Option<&str>, skip: &[String]) -> Result<Vec<Resolved>, String> {
    let chosen: Vec<_> = CASES
        .iter()
        .filter(|case| name.is_none_or(|n| case.name == n))
        .filter(|case| !skip.iter().any(|s| s == case.name))
        .collect();
    if chosen.is_empty() {
        return Err(format!(
            "no case named `{}`; --list shows them",
            name.unwrap_or_default()
        ));
    }
    chosen.into_iter().map(|case| case.resolve(lang)).collect()
}

/// Refuses cases that could open Game Bar or the Xbox full screen experience.
fn guard(cases: &[Resolved], ad_hoc: bool, lang: LangHotkey) -> Result<(), String> {
    if ad_hoc {
        for case in cases {
            replay::check_steps(&case.steps).map_err(|why| format!("refusing to run: {why}"))?;
        }
    }
    let hint = if ad_hoc {
        ""
    } else {
        "; --skip leaves a case out"
    };
    for case in cases {
        replay::check_safe(case, lang).map_err(|why| format!("refusing to run {why}{hint}"))?;
    }
    Ok(())
}

fn report(outcomes: &[Outcome], stop: Option<&Stop>, total: usize, trace: bool) -> bool {
    let width = outcomes
        .iter()
        .map(|outcome| outcome.label().len())
        .max()
        .unwrap_or(0);
    for outcome in outcomes {
        let verdict = if outcome.problems.is_empty() {
            "pass"
        } else {
            "fail"
        };
        let slowest = match outcome.slowest {
            Some(u64::MAX) => "  slowest step: no output".to_owned(),
            Some(delay) => format!("  slowest step {}.{} ms", delay / 1000, delay % 1000 / 100),
            None => String::new(),
        };
        println!("{verdict}  {:width$}{slowest}", outcome.label());
        if trace {
            for raw in &outcome.raw {
                println!(
                    "      {:>10} {:+} {}{} scan {:#x} extra {:#x}",
                    raw.time,
                    i64::from(raw.time) - i64::from(outcome.raw[0].time),
                    if raw.down { '+' } else { '-' },
                    raw.input,
                    raw.scan,
                    raw.extra
                );
            }
        }
        if outcome.problems.is_empty() {
            continue;
        }
        println!("      expected  {}", show(&outcome.expected));
        println!("      actual    {}", show(&outcome.actual));
        for problem in &outcome.problems {
            println!("      - {problem}");
        }
    }
    let failed = outcomes
        .iter()
        .filter(|outcome| !outcome.problems.is_empty())
        .count();
    println!();
    println!(
        "{} passed, {failed} failed, {} not run",
        outcomes.len() - failed,
        total.saturating_sub(outcomes.len())
    );
    match stop {
        Some(Stop::Failed(reason) | Stop::FocusLost(reason)) => {
            eprintln!("the run stopped: {reason}");
        }
        Some(Stop::Asked) => eprintln!("the run stopped: Esc was pressed"),
        None => {}
    }
    failed == 0 && stop.is_none()
}

fn main() -> ExitCode {
    let options = match parse_args(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(error) => {
            if !error.is_empty() {
                eprintln!("{error}");
            }
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    if options.list {
        for case in CASES {
            println!("{:20} {:?}  {}", case.name, case.phase, case.inject);
        }
        return ExitCode::SUCCESS;
    }
    match live(&options) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("rekey-e2e: {error}");
            ExitCode::from(2)
        }
    }
}

fn live(options: &Options) -> Result<bool, String> {
    win::check_desktop()?;
    if win::is_elevated() {
        return Err("run this unelevated: rekey passes keys through in elevated windows".into());
    }
    if let Some(saved) = toggle::restore_leftover()? {
        println!("restored the language hot key a stopped --alt-shift run left: {saved:?}");
    }
    let alt_shift = if options.alt_shift {
        if win::layout_count() < 2 {
            return Err("--alt-shift needs at least two input languages to switch between".into());
        }
        let guard = toggle::AltShift::set()?;
        println!(
            "set the language hot key to left Alt+Shift until the run ends; it was {:?}",
            guard.saved()
        );
        Some(guard)
    } else {
        None
    };
    let lang = LangHotkey::parse(
        win::toggle_value("Language Hotkey").as_deref(),
        win::toggle_value("Hotkey").as_deref(),
    );
    let cases = match &options.inject {
        _ if options.alt_shift => select(lang, Some("capslock"), &[])?,
        Some(steps) => vec![Resolved {
            name: "inject",
            phase: cases::Phase::Defaults,
            steps: notation::parse_steps(steps)?,
            expect: Vec::new(),
            commands: Vec::new(),
        }],
        None if options.case.as_deref() == Some(run::SETTINGS_STEP) => Vec::new(),
        None => select(lang, options.case.as_deref(), &options.skip)?,
    };
    let settings_shot = opens_settings(options).then(|| {
        options
            .shot
            .clone()
            .unwrap_or_else(|| std::env::temp_dir().join("rekey-e2e-settings.png"))
    });
    guard(&cases, options.inject.is_some(), lang)?;
    if options.build {
        build_rekey()?;
    }
    let exe = std::env::current_exe()
        .map_err(|error| error.to_string())?
        .with_file_name("rekey.exe");
    if !exe.exists() {
        return Err(format!(
            "{} doesn't exist; build it with cargo build -p rekey",
            exe.display()
        ));
    }
    let dir = run::scratch_dir();
    std::fs::create_dir_all(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    let rounds = if alt_shift.is_some() {
        1
    } else {
        options.repeat
    };
    let total = cases.len() * rounds as usize
        + usize::from(settings_shot.is_some())
        + usize::from(alt_shift.is_some());
    println!("rekey-e2e: {total} checks, language hot key {lang:?}. Hands off the keyboard.");
    let plan = run::Plan {
        exe: &exe,
        dir: &dir,
        cases: &cases,
        lang,
        trace: options.trace,
        settings_shot: settings_shot.clone(),
        language_switch: alt_shift.is_some(),
        rounds,
    };
    let (outcomes, stop) = run::run(&plan);
    let passed = report(&outcomes, stop.as_ref(), total, options.trace);
    if rounds > 1 {
        for (name, passed, failed) in report::tally(&outcomes) {
            println!("{name}: {passed} passed, {failed} failed");
        }
        if passed && outcomes.len() < total {
            println!("stopped repeating after {} s", run::ROUNDS_BUDGET.as_secs());
        }
    }
    if let Some(shot) = settings_shot.filter(|shot| shot.exists()) {
        println!("settings window screenshot: {}", shot.display());
    }
    if passed {
        let _ = std::fs::remove_dir_all(&dir);
        return Ok(true);
    }
    let header = format!(
        "rekey-e2e {}: {total} checks, language hot key {lang:?}, rekey {}",
        env!("CARGO_PKG_VERSION"),
        exe.display()
    );
    write_report(&dir, &header, &outcomes, stop.as_ref(), total);
    Ok(false)
}

/// Names the failed cases and writes the full report beside Rekey's log and config.
fn write_report(dir: &Path, header: &str, outcomes: &[Outcome], stop: Option<&Stop>, total: usize) {
    let path = dir.join("report.txt");
    let text = report::render(outcomes, stop, total, header);
    let failed = report::failed(outcomes);
    if !failed.is_empty() {
        println!("failed: {}", failed.join(", "));
    }
    match std::fs::write(&path, text) {
        Ok(()) => println!("full report: {}", path.display()),
        Err(error) => eprintln!("couldn't write {}: {error}", path.display()),
    }
    println!("rekey's log and config: {}", dir.display());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Result<Options, String> {
        parse_args(list.iter().map(|arg| (*arg).to_owned()))
    }

    #[test]
    fn arguments() {
        let options = args(&["--case", "cmd-c", "--no-build"]).unwrap();
        assert_eq!(options.case.as_deref(), Some("cmd-c"));
        assert!(!options.build && !options.list);
        assert!(args(&[]).unwrap().build);
        assert!(args(&["--case"]).is_err());
        assert!(args(&["--bogus"]).is_err());
        assert_eq!(args(&[]).unwrap().repeat, 1);
        assert_eq!(args(&["--repeat", "30"]).unwrap().repeat, 30);
        for bad in ["0", "101", "many"] {
            assert!(args(&["--repeat", bad]).is_err(), "{bad}");
        }
        assert!(args(&["--repeat"]).is_err());
    }

    #[test]
    fn guarding() {
        let lang = LangHotkey::CtrlShift;
        assert_eq!(
            guard(&select(lang, None, &[]).unwrap(), false, lang),
            Ok(())
        );
        let ad_hoc = |steps| Resolved {
            name: "inject",
            phase: cases::Phase::Defaults,
            steps: notation::parse_steps(steps).unwrap(),
            expect: Vec::new(),
            commands: Vec::new(),
        };
        let error = guard(&[ad_hoc("+LWin +G -G -LWin")], true, lang).unwrap_err();
        assert!(error.contains("Game Bar"), "{error}");
        let excluded = Resolved {
            phase: cases::Phase::Excluded,
            ..ad_hoc("+LWin +F11 -F11 -LWin")
        };
        let error = guard(&[excluded], false, lang).unwrap_err();
        assert!(
            error.contains("Xbox") && error.contains("--skip"),
            "{error}"
        );
    }

    #[test]
    fn settings_window_step() {
        assert!(opens_settings(&args(&[]).unwrap()));
        assert!(opens_settings(
            &args(&["--case", "settings-window"]).unwrap()
        ));
        assert!(!opens_settings(&args(&["--case", "cmd-c"]).unwrap()));
        assert!(!opens_settings(
            &args(&["--skip", "settings-window"]).unwrap()
        ));
        assert!(!opens_settings(&args(&["--inject", "+C -C"]).unwrap()));
        assert!(!opens_settings(&args(&["--alt-shift"]).unwrap()));
        assert!(!opens_settings(&args(&["--repeat", "2"]).unwrap()));
    }

    #[test]
    fn selecting_cases() {
        let none = &[];
        assert_eq!(
            select(LangHotkey::None, None, none).unwrap().len(),
            CASES.len()
        );
        assert_eq!(
            select(LangHotkey::None, Some("cmd-q"), none).unwrap().len(),
            1
        );
        assert!(select(LangHotkey::None, Some("nope"), none).is_err());
        let skip = ["cmd-q".to_owned()];
        assert_eq!(
            select(LangHotkey::None, None, &skip).unwrap().len(),
            CASES.len() - 1
        );
    }
}
