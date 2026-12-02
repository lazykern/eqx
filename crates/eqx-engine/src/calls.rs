use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use crate::AudioProcess;

pub const CALL_START: Duration = Duration::from_secs(1);
pub const CALL_END: Duration = Duration::from_secs(3);

/// Apps that record and play at the same time. Helpers are grouped by app key, so a browser
/// whose audio service records while a tab helper plays still counts as one app in a call.
pub fn in_call_keys(procs: &[AudioProcess], own_pid: i32) -> BTreeSet<String> {
    let mut input = BTreeSet::new();
    let mut output = BTreeSet::new();
    for p in procs.iter().filter(|p| p.pid != own_pid) {
        if p.running_input {
            input.insert(p.key());
        }
        if p.running_output {
            output.insert(p.key());
        }
    }
    input.intersection(&output).cloned().collect()
}

struct Track {
    since: Instant,
    last: Instant,
    active: bool,
}

/// An app enters a call after recording and playing for `CALL_START` and leaves it after
/// `CALL_END` without, so a short mic blip never rebuilds the engine. An app whose processes
/// are all gone leaves at once.
#[derive(Default)]
pub struct CallTracker {
    apps: BTreeMap<String, Track>,
}

impl CallTracker {
    pub fn update(&mut self, now: Instant, in_call: &BTreeSet<String>, present: &BTreeSet<String>) -> bool {
        let before = self.active();
        for k in in_call {
            let t = self.apps.entry(k.clone()).or_insert(Track { since: now, last: now, active: false });
            t.last = now;
            if !t.active && now.duration_since(t.since) >= CALL_START {
                t.active = true;
            }
        }
        self.apps.retain(|k, t| in_call.contains(k) || (t.active && present.contains(k) && now.duration_since(t.last) < CALL_END));
        self.active() != before
    }

    /// Marks currently in-call apps as active right away (used at startup or when call bypass is
    /// enabled), skipping `CALL_START` so an ongoing call is bypassed from the first audio buffer.
    pub fn seed(&mut self, now: Instant, in_call: &BTreeSet<String>) -> bool {
        let before = self.active();
        for k in in_call {
            self.apps
                .entry(k.clone())
                .and_modify(|t| {
                    t.last = now;
                    t.active = true;
                })
                .or_insert(Track { since: now, last: now, active: true });
        }
        self.active() != before
    }

    pub fn clear(&mut self) -> bool {
        let had = !self.active().is_empty();
        self.apps.clear();
        had
    }

    pub fn active(&self) -> BTreeSet<String> {
        self.apps.iter().filter(|(_, t)| t.active).map(|(k, _)| k.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: i32, bundle: &str, input: bool, output: bool) -> AudioProcess {
        AudioProcess { object_id: pid as u32 + 100, pid, bundle_id: bundle.into(), running_output: output, running_input: input }
    }

    fn set(keys: &[&str]) -> BTreeSet<String> {
        keys.iter().map(|k| k.to_string()).collect()
    }

    fn at(t0: Instant, ms: u64) -> Instant {
        t0 + Duration::from_millis(ms)
    }

    #[test]
    fn a_call_needs_input_and_output_from_the_same_app() {
        let procs = vec![
            p(1, "us.zoom.xos", true, true),
            p(2, "com.google.Chrome.helper", true, false),
            p(3, "com.google.Chrome.helper.renderer", false, true),
            p(4, "com.apple.corespeechd", true, false),
            p(5, "com.spotify.client", false, true),
            p(6, "com.self", true, true),
        ];
        assert_eq!(in_call_keys(&procs, 6), set(&["com.google.Chrome", "us.zoom.xos"]));
    }

    #[test]
    fn calls_start_after_one_second_and_blips_never_count() {
        let t0 = Instant::now();
        let mut c = CallTracker::default();
        let zoom = set(&["zoom"]);
        assert!(!c.update(t0, &zoom, &zoom));
        assert!(!c.update(at(t0, 500), &zoom, &zoom));
        assert!(c.active().is_empty());
        assert!(c.update(at(t0, 1000), &zoom, &zoom));
        assert_eq!(c.active(), zoom);

        let mut c = CallTracker::default();
        c.update(t0, &zoom, &zoom);
        c.update(at(t0, 500), &set(&[]), &zoom);
        assert!(!c.update(at(t0, 1000), &zoom, &zoom), "a gap restarts the start timer");
        assert!(c.update(at(t0, 2000), &zoom, &zoom));
    }

    #[test]
    fn calls_end_after_three_quiet_seconds_or_when_the_app_exits() {
        let t0 = Instant::now();
        let zoom = set(&["zoom"]);
        let none = set(&[]);
        let mut c = CallTracker::default();
        c.update(t0, &zoom, &zoom);
        c.update(at(t0, 1000), &zoom, &zoom);
        assert!(!c.update(at(t0, 2000), &none, &zoom));
        assert!(!c.update(at(t0, 3500), &none, &zoom));
        assert!(!c.update(at(t0, 3800), &zoom, &zoom), "the mic coming back keeps the call");
        assert!(!c.update(at(t0, 6700), &none, &zoom));
        assert!(c.update(at(t0, 6800), &none, &zoom));
        assert!(c.active().is_empty());

        let mut c = CallTracker::default();
        c.update(t0, &zoom, &zoom);
        c.update(at(t0, 1000), &zoom, &zoom);
        assert!(c.update(at(t0, 1500), &none, &none), "an exited app leaves at once");
        assert!(!c.update(at(t0, 1600), &zoom, &zoom), "coming back waits a full second again");
        assert!(c.update(at(t0, 2600), &zoom, &zoom));
    }

    #[test]
    fn clear_reports_only_a_real_change() {
        let t0 = Instant::now();
        let zoom = set(&["zoom"]);
        let mut c = CallTracker::default();
        c.update(t0, &zoom, &zoom);
        assert!(!c.clear(), "a pending call was never active");
        c.update(t0, &zoom, &zoom);
        c.update(at(t0, 1000), &zoom, &zoom);
        assert!(c.clear());
        assert!(c.active().is_empty());
    }

    #[test]
    fn seed_marks_in_call_apps_active_immediately() {
        let t0 = Instant::now();
        let zoom = set(&["zoom"]);
        let none = set(&[]);
        let mut c = CallTracker::default();
        assert!(c.seed(t0, &zoom));
        assert_eq!(c.active(), zoom);
        assert!(!c.seed(t0, &zoom), "seeding the same active set again is a no-op");
        assert!(!c.update(at(t0, 2000), &none, &zoom), "still respects CALL_END after seeding");
        assert!(c.update(at(t0, 3000), &none, &zoom));
        assert!(c.active().is_empty());
    }
}
