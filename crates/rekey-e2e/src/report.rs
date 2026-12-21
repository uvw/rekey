//! The run's full report, written beside rekey's log so a failed run can be read afterwards.
//! A failed case gets its injected steps and every event the hooks recorded, on one clock.

use crate::check::{self, Raw, StepTiming};
use crate::notation::{Step, show};
use crate::run::{Outcome, Stop};
use std::fmt::Write;

/// Microseconds as milliseconds with one decimal.
fn ms(micros: u64) -> String {
    format!("{}.{} ms", micros / 1000, micros % 1000 / 100)
}

fn step_text(step: Step) -> String {
    let sign = if step.down { '+' } else { '-' };
    let program = if step.program { "o" } else { "" };
    format!("{program}{sign}{}", step.input)
}

fn record_text(record: Raw, start: u64) -> String {
    let event = check::classify(record).map_or_else(|| "(ignored)".to_owned(), |e| e.to_string());
    format!(
        "{:>10}  {event:<12} scan {:#x} extra {:#x} time {}",
        ms(record.at.saturating_sub(start)),
        record.scan,
        record.extra,
        record.time
    )
}

/// Each step with the events that arrived before the next one, timed from the first step.
fn timeline(out: &mut String, steps: &[Step], timings: &[StepTiming], raw: &[Raw]) {
    let start = timings
        .first()
        .map(|timing| timing.sent_at)
        .or_else(|| raw.first().map(|record| record.at))
        .unwrap_or(0);
    let mut shown = 0;
    for (index, (step, timing)) in steps.iter().zip(timings).enumerate() {
        let end = timings
            .get(index + 1)
            .map_or(raw.len(), |next| next.first_record)
            .min(raw.len());
        let first = raw
            .get(timing.first_record)
            .filter(|_| timing.first_record < end)
            .map_or_else(
                || "none".to_owned(),
                |record| ms(record.at.saturating_sub(timing.sent_at)),
            );
        let _ = writeln!(
            out,
            "    step {} {}: sent at {}, engine expects {} events, first came after {first}",
            index + 1,
            step_text(*step),
            ms(timing.sent_at.saturating_sub(start)),
            timing.events
        );
        for record in raw.get(timing.first_record..end).unwrap_or_default() {
            let _ = writeln!(out, "      {}", record_text(*record, start));
        }
        shown = end;
    }
    for record in raw.get(shown..).unwrap_or_default() {
        let _ = writeln!(out, "      {}", record_text(*record, start));
    }
}

fn case(out: &mut String, outcome: &Outcome) {
    let failed = !outcome.problems.is_empty();
    let _ = write!(
        out,
        "{}  {}",
        if failed { "fail" } else { "pass" },
        outcome.label()
    );
    match outcome.slowest {
        Some(u64::MAX) => out.push_str("  slowest step: no output"),
        Some(delay) => {
            let _ = write!(out, "  slowest step {}", ms(delay));
        }
        None => {}
    }
    if outcome.tries > 1 {
        let _ = write!(out, "  played {} times", outcome.tries);
    }
    out.push('\n');
    if !failed {
        return;
    }
    for problem in &outcome.problems {
        let _ = writeln!(out, "  - {problem}");
    }
    let _ = writeln!(out, "  expected  {}", show(&outcome.expected));
    let _ = writeln!(out, "  actual    {}", show(&outcome.actual));
    if !outcome.steps.is_empty() || !outcome.raw.is_empty() {
        out.push_str("  timeline:\n");
        timeline(out, &outcome.steps, &outcome.timings, &outcome.raw);
    }
    if !outcome.log.trim().is_empty() {
        out.push_str("  rekey's log during the case:\n");
        for line in outcome.log.lines() {
            let _ = writeln!(out, "    {line}");
        }
    }
}

/// The cases that failed, in run order, with their rounds when the run repeats.
pub fn failed(outcomes: &[Outcome]) -> Vec<String> {
    outcomes
        .iter()
        .filter(|outcome| !outcome.problems.is_empty())
        .map(Outcome::label)
        .collect()
}

/// For a repeated run, each case's name with how often it passed and failed, in the order
/// the cases first ran.
pub fn tally(outcomes: &[Outcome]) -> Vec<(&'static str, usize, usize)> {
    let mut counts: Vec<(&'static str, usize, usize)> = Vec::new();
    for outcome in outcomes {
        let index = counts
            .iter()
            .position(|(name, _, _)| *name == outcome.name)
            .unwrap_or_else(|| {
                counts.push((outcome.name, 0, 0));
                counts.len() - 1
            });
        if outcome.problems.is_empty() {
            counts[index].1 += 1;
        } else {
            counts[index].2 += 1;
        }
    }
    counts
}

/// Every case's result, and for a failed case its problems, steps, recorded events, and the
/// lines rekey logged meanwhile.
pub fn render(outcomes: &[Outcome], stop: Option<&Stop>, total: usize, header: &str) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{header}\n");
    for outcome in outcomes {
        case(&mut out, outcome);
    }
    let failed = failed(outcomes);
    let _ = writeln!(
        out,
        "\n{} passed, {} failed, {} not run",
        outcomes.len() - failed.len(),
        failed.len(),
        total.saturating_sub(outcomes.len())
    );
    if !failed.is_empty() {
        let _ = writeln!(out, "failed: {}", failed.join(", "));
    }
    if outcomes.iter().any(|outcome| outcome.round.is_some()) {
        for (name, passed, failed) in tally(outcomes) {
            let _ = writeln!(out, "{name}: {passed} passed, {failed} failed");
        }
    }
    match stop {
        Some(Stop::Failed(reason) | Stop::FocusLost(reason)) => {
            let _ = writeln!(out, "the run stopped: {reason}");
        }
        Some(Stop::Asked) => out.push_str("the run stopped: Esc was pressed\n"),
        None => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::{HARNESS_TAG, REKEY_MARKER};
    use crate::notation::{Input, parse_events};
    use rekey_core::keys;

    fn raw(vk: u16, down: bool, extra: usize, at: u64) -> Raw {
        Raw {
            input: Input::Key(vk),
            down,
            scan: 0,
            extra,
            time: 0,
            at,
        }
    }

    #[test]
    fn a_failed_case_shows_its_steps_events_and_log() {
        let steps = vec![
            Step {
                input: Input::Key(keys::LWIN),
                down: true,
                program: false,
            },
            Step {
                input: Input::Key(keys::LWIN),
                down: false,
                program: false,
            },
        ];
        let failing = Outcome {
            name: "cmd-tap",
            expected: parse_events("p+LWin p-LWin").unwrap(),
            problems: vec!["step 1 (+LWin) took 61 ms to come out of rekey (limit 50 ms)".into()],
            raw: vec![
                raw(keys::LWIN, true, HARNESS_TAG, 1_061_000),
                raw(keys::LWIN, false, REKEY_MARKER, 1_100_500),
            ],
            slowest: Some(61_000),
            steps,
            timings: vec![
                StepTiming {
                    sent_at: 1_000_000,
                    first_record: 0,
                    events: 1,
                },
                StepTiming {
                    sent_at: 1_100_000,
                    first_record: 1,
                    events: 1,
                },
            ],
            log: "12:58:23.772 command: Minimize\n".into(),
            tries: 2,
            ..Outcome::default()
        };
        let passing = Outcome {
            name: "cmd-c",
            slowest: Some(1_200),
            tries: 1,
            ..Outcome::default()
        };
        let text = render(&[passing, failing], None, 3, "rekey-e2e");
        for want in [
            "pass  cmd-c  slowest step 1.2 ms\n",
            "fail  cmd-tap  slowest step 61.0 ms  played 2 times\n",
            "  - step 1 (+LWin) took 61 ms",
            "    step 1 +LWin: sent at 0.0 ms, engine expects 1 events, first came after 61.0 ms\n",
            "         61.0 ms  p+LWin",
            "    step 2 -LWin: sent at 100.0 ms, engine expects 1 events, first came after 0.5 ms\n",
            "        100.5 ms  s-LWin",
            "    12:58:23.772 command: Minimize\n",
            "1 passed, 1 failed, 1 not run\nfailed: cmd-tap\n",
        ] {
            assert!(text.contains(want), "missing {want:?} in\n{text}");
        }
        assert!(
            !text.contains("cmd-c\n  -"),
            "a passing case stays one line"
        );
    }

    #[test]
    fn a_repeated_run_counts_each_case() {
        let round = |name, round, failed: bool| Outcome {
            name,
            problems: if failed {
                vec!["lost".into()]
            } else {
                Vec::new()
            },
            round: Some(round),
            ..Outcome::default()
        };
        let outcomes = [
            round("cmd-click", 1, false),
            round("cmd-c", 1, false),
            round("cmd-click", 2, true),
        ];
        assert_eq!(tally(&outcomes), [("cmd-click", 1, 1), ("cmd-c", 1, 0)]);
        assert_eq!(failed(&outcomes), ["cmd-click #2"]);
        let text = render(&outcomes, None, 6, "rekey-e2e");
        for want in [
            "pass  cmd-click #1\n",
            "fail  cmd-click #2\n",
            "2 passed, 1 failed, 3 not run\nfailed: cmd-click #2\n",
            "cmd-click: 1 passed, 1 failed\ncmd-c: 1 passed, 0 failed\n",
        ] {
            assert!(text.contains(want), "missing {want:?} in\n{text}");
        }
    }
}
