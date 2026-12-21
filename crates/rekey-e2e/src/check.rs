//! Turning what the hook saw into events, and judging a case's result.

use crate::notation::{Event, Input, Origin};
use rekey_core::keys;

/// The `dwExtraInfo` on the events the harness injects as typing. The harness tells rekey to
/// treat it as physical input.
pub const HARNESS_TAG: usize = 0xE2E0_0001;
/// The `dwExtraInfo` on the key taps that win the foreground. The harness's hook lets them
/// through unrecorded.
pub const FOCUS_TAG: usize = 0xE2E0_0002;
/// The `dwExtraInfo` on the events the harness injects as another program, such as a
/// Stream Deck. Rekey passes them through, and the harness's hook swallows them.
pub const PROGRAM_TAG: usize = 0xE2E0_0003;
/// The `dwExtraInfo` on rekey's own events.
pub const REKEY_MARKER: usize = rekey_core::engine::MARKER;

/// The daemon's log lines the harness waits for.
pub const HOOK_INSTALLED: &str = "hook installed";
pub const CONFIG_RELOADED: &str = "config reloaded";
const COMMAND_PREFIX: &str = "command: ";

/// Commands that `REKEY_DRY_COMMANDS=1` logs instead of carrying out.
const DRY_COMMANDS: [&str; 4] = ["Lock", "Minimize", "NextAppWindow", "SwitchLanguage"];

/// One event as the hook saw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Raw {
    pub input: Input,
    pub down: bool,
    pub scan: u32,
    pub extra: usize,
    /// The event's time stamp in milliseconds.
    pub time: u32,
    /// When the harness's hook received it, in microseconds on the harness's clock.
    pub at: u64,
}

/// One injected step's timing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StepTiming {
    /// When the harness injected it, in microseconds on the harness's clock.
    pub sent_at: u64,
    /// How many records the hooks held just before.
    pub first_record: usize,
    /// How many events the engine says reach Windows for it.
    pub events: usize,
}

/// The slowest step, as its index and the microseconds from injection to its first event.
/// Steps the engine swallows without output aren't timed, and a timed step whose event never
/// came counts as `u64::MAX`.
pub fn slowest(timings: &[StepTiming], arrivals: &[u64]) -> Option<(usize, u64)> {
    timings
        .iter()
        .enumerate()
        .filter(|(_, timing)| timing.events > 0)
        .map(|(index, timing)| {
            let delay = arrivals
                .get(timing.first_record)
                .map_or(u64::MAX, |at| at.saturating_sub(timing.sent_at));
            (index, delay)
        })
        .max_by_key(|(_, delay)| *delay)
}

/// The event a hook record stands for, or `None` for the left Ctrl press Windows makes up for
/// right Alt on layouts with `AltGr`, which depends on the active layout rather than on rekey.
pub fn classify(raw: Raw) -> Option<Event> {
    if raw.input == Input::Key(keys::LCONTROL) && raw.scan == u32::from(keys::ALTGR_FAKE_CTRL_SCAN)
    {
        return None;
    }
    let origin = match raw.extra {
        HARNESS_TAG => Origin::Passed,
        PROGRAM_TAG => Origin::Program,
        REKEY_MARKER => Origin::Sent,
        _ => Origin::Other,
    };
    Some(Event {
        input: raw.input,
        down: raw.down,
        origin,
    })
}

/// Inputs still down at the end of a stream, which Windows would treat as stuck.
pub fn left_down(events: &[Event]) -> Vec<Input> {
    let mut down: Vec<Input> = Vec::new();
    for event in events {
        down.retain(|input| *input != event.input);
        if event.down {
            down.push(event.input);
        }
    }
    down
}

/// The index of the first event where two streams part, if they do.
pub fn first_difference(expected: &[Event], actual: &[Event]) -> Option<usize> {
    let shared = expected
        .iter()
        .zip(actual)
        .position(|(want, got)| want != got);
    match shared {
        Some(index) => Some(index),
        None if expected.len() == actual.len() => None,
        None => Some(expected.len().min(actual.len())),
    }
}

/// The dry-run commands named in a stretch of the daemon's log, in order.
pub fn commands_in(log: &str) -> Vec<String> {
    log.lines()
        .filter_map(|line| line.split_once(COMMAND_PREFIX))
        .map(|(_, rest)| rest.split_whitespace().next().unwrap_or_default())
        .filter(|name| DRY_COMMANDS.contains(name))
        .map(str::to_owned)
        .collect()
}

/// What's wrong with a case's result. Empty means it passed.
pub fn judge(
    expected: &[Event],
    actual: &[Event],
    want_commands: &[String],
    got_commands: &[String],
) -> Vec<String> {
    let mut problems = Vec::new();
    if actual.iter().any(|event| event.origin == Origin::Other) {
        problems.push("input from outside the harness arrived: was someone typing?".to_owned());
    }
    if let Some(index) = first_difference(expected, actual) {
        problems.push(format!("the stream differs from event {}", index + 1));
    }
    let stuck = left_down(actual);
    if !stuck.is_empty() {
        let names: Vec<String> = stuck.iter().map(ToString::to_string).collect();
        problems.push(format!("left down: {}", names.join(" ")));
    }
    if want_commands != got_commands {
        problems.push(format!(
            "commands: expected [{}], got [{}]",
            want_commands.join(", "),
            got_commands.join(", ")
        ));
    }
    problems
}

/// The first step that produced a different number of events than the engine says it should,
/// as its index and the count that arrived. A stream can match while its events come out at
/// the wrong step, such as full-screen F11 going out before Cmd is released.
pub fn misplaced(timings: &[StepTiming], records: &[Raw]) -> Option<(usize, usize)> {
    timings.iter().enumerate().find_map(|(index, timing)| {
        let end = timings
            .get(index + 1)
            .map_or(records.len(), |next| next.first_record);
        let arrived = records
            .get(timing.first_record..end.min(records.len()))
            .unwrap_or_default()
            .iter()
            .filter(|record| classify(**record).is_some())
            .count();
        (arrived != timing.events).then_some((index, arrived))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_differ() {
        let tags = [HARNESS_TAG, FOCUS_TAG, PROGRAM_TAG, REKEY_MARKER];
        for (i, tag) in tags.iter().enumerate() {
            assert!(!tags[i + 1..].contains(tag), "{tag:#x} is used twice");
        }
    }
    use crate::notation::parse_events;

    #[test]
    fn judging() {
        let want = parse_events("s+LCtrl s+C s-C s-LCtrl").unwrap();
        assert_eq!(judge(&want, &want, &[], &[]), Vec::<String>::new());
        let stuck = parse_events("s+LCtrl s+C s-C").unwrap();
        let problems = judge(&want, &stuck, &[], &[]);
        assert_eq!(
            problems,
            ["the stream differs from event 4", "left down: LCtrl"]
        );
        let typed = parse_events("s+LCtrl s+C s-C s-LCtrl ?+A ?-A").unwrap();
        assert_eq!(judge(&want, &typed, &[], &[]).len(), 2);
        let lock = ["Lock".to_owned()];
        assert_eq!(
            judge(&[], &[], &lock, &[]),
            ["commands: expected [Lock], got []"]
        );
    }

    fn raw(vk: u16, down: bool, scan: u32, extra: usize) -> Raw {
        Raw {
            input: Input::Key(vk),
            down,
            scan,
            extra,
            time: 0,
            at: 0,
        }
    }

    #[test]
    fn events_at_the_wrong_step() {
        let timing = |first_record, events| StepTiming {
            sent_at: 0,
            first_record,
            events,
        };
        let records = [raw(keys::F11, true, 0x57, REKEY_MARKER); 2];
        let on_release = [timing(0, 0), timing(0, 2)];
        assert_eq!(misplaced(&on_release, &records), None);
        let on_press = [timing(0, 0), timing(2, 2)];
        assert_eq!(misplaced(&on_press, &records), Some((0, 2)));
        let fake_ctrl = [raw(keys::LCONTROL, true, 0x21D, REKEY_MARKER)];
        assert_eq!(misplaced(&[timing(0, 0)], &fake_ctrl), None);
    }

    #[test]
    fn slowest_step() {
        let timing = |sent_at, first_record, events| StepTiming {
            sent_at,
            first_record,
            events,
        };
        let timings = [
            timing(1_000, 0, 0),
            timing(2_000, 0, 2),
            timing(30_000, 2, 1),
        ];
        assert_eq!(
            slowest(&timings, &[2_400, 2_500, 95_000]),
            Some((2, 65_000))
        );
        assert_eq!(slowest(&timings, &[2_400, 2_500]), Some((2, u64::MAX)));
        assert_eq!(slowest(&timings[..1], &[]), None);
    }

    #[test]
    fn origin_comes_from_the_tag() {
        let c = keys::letter('C');
        assert_eq!(
            classify(raw(c, true, 0x2E, HARNESS_TAG)).unwrap().origin,
            Origin::Passed
        );
        assert_eq!(
            classify(raw(c, true, 0x2E, REKEY_MARKER)).unwrap().origin,
            Origin::Sent
        );
        assert_eq!(
            classify(raw(c, true, 0x2E, 0)).unwrap().origin,
            Origin::Other
        );
    }

    #[test]
    fn altgr_fake_ctrl_is_dropped() {
        assert_eq!(
            classify(raw(keys::LCONTROL, true, 0x21D, REKEY_MARKER)),
            None
        );
        assert!(classify(raw(keys::LCONTROL, true, 0x1D, REKEY_MARKER)).is_some());
    }

    #[test]
    fn balance() {
        let ok = parse_events("p+LShift s+LCtrl s+T s-T p-LShift s-LCtrl").unwrap();
        assert_eq!(left_down(&ok), []);
        let stuck = parse_events("s+LCtrl s+C s-C p+LShift").unwrap();
        assert_eq!(
            left_down(&stuck),
            vec![Input::Key(keys::LCONTROL), Input::Key(keys::LSHIFT)]
        );
        let click = parse_events("s+LCtrl s+Click p-Click s-LCtrl").unwrap();
        assert_eq!(left_down(&click), []);
    }

    #[test]
    fn differences() {
        let a = parse_events("s+LCtrl s+C s-C s-LCtrl").unwrap();
        let b = parse_events("s+LCtrl s+C p-C s-LCtrl").unwrap();
        assert_eq!(first_difference(&a, &a), None);
        assert_eq!(first_difference(&a, &b), Some(2));
        assert_eq!(first_difference(&a, &a[..3]), Some(3));
        assert_eq!(first_difference(&[], &a), Some(0));
    }

    #[test]
    fn commands_from_the_log() {
        let log = "2026-12-19 10:00:00 command: Lock\r\n\
                   2026-12-19 10:00:00 config reloaded\r\n\
                   2026-12-19 10:00:01 command: MouseHook(true)\r\n\
                   2026-12-19 10:00:01 command: SwitchLanguage\r\n";
        assert_eq!(commands_in(log), ["Lock", "SwitchLanguage"]);
        assert_eq!(commands_in(""), Vec::<String>::new());
    }
}
