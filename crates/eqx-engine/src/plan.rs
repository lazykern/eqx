use std::time::{Duration, Instant};

use crate::is_virtual_loopback;
use crate::watch::HalEvent;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HalEvents {
    pub output: bool,
    pub processes: bool,
    pub device: bool,
}

impl HalEvents {
    pub const ALL: HalEvents = HalEvents { output: true, processes: true, device: true };

    pub fn any(&self) -> bool {
        self.output || self.processes || self.device
    }

    pub fn add(&mut self, ev: HalEvent) {
        match ev {
            HalEvent::DefaultOutput => self.output = true,
            HalEvent::Processes => self.processes = true,
            HalEvent::Device => self.device = true,
        }
    }

    pub fn merge(&mut self, other: HalEvents) {
        self.output |= other.output;
        self.processes |= other.processes;
        self.device |= other.device;
    }
}

pub const DEVICE_QUIET: Duration = Duration::from_millis(100);
pub const PROCESS_QUIET: Duration = Duration::from_millis(1000);
pub const MAX_WAIT: Duration = Duration::from_millis(2000);

/// Collects bursts of HAL notifications. Output and device changes settle after 100 ms of
/// quiet; process-list churn (browser helpers come and go in bursts) after 1 s.
#[derive(Default)]
pub struct Debouncer {
    pending: HalEvents,
    first: Option<Instant>,
    last: Option<Instant>,
}

impl Debouncer {
    pub fn note(&mut self, now: Instant, ev: HalEvent) {
        self.pending.add(ev);
        self.first.get_or_insert(now);
        self.last = Some(now);
    }

    pub fn deadline(&self) -> Option<Instant> {
        let (first, last) = (self.first?, self.last?);
        let quiet = if self.pending.output || self.pending.device { DEVICE_QUIET } else { PROCESS_QUIET };
        Some((last + quiet).min(first + MAX_WAIT))
    }

    pub fn take_due(&mut self, now: Instant) -> Option<HalEvents> {
        if now < self.deadline()? {
            return None;
        }
        self.first = None;
        self.last = None;
        Some(std::mem::take(&mut self.pending))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Rebuild {
    Start(String),
    Output(String),
    SampleRate(f64),
    Apps,
}

pub struct LiveEngine<'a> {
    pub uid: &'a str,
    pub device_rate: Option<f64>,
}

pub fn plan_rebuild(live: Option<LiveEngine>, default_uid: Option<&str>, device_rate: Option<f64>, layout_stale: bool) -> Option<Rebuild> {
    let default_uid = default_uid.filter(|u| !is_virtual_loopback(u));
    let Some(live) = live else {
        return default_uid.map(|u| Rebuild::Start(u.to_string()));
    };
    if let Some(u) = default_uid
        && u != live.uid
    {
        return Some(Rebuild::Output(u.to_string()));
    }
    if let (Some(now), Some(was)) = (device_rate, live.device_rate)
        && (now - was).abs() > 0.5
    {
        return Some(Rebuild::SampleRate(now));
    }
    layout_stale.then_some(Rebuild::Apps)
}

/// A running layout only needs a rebuild when some process that wants its own tap is not
/// already covered. Exited processes and apps whose volume was cleared can stay in their tap
/// (gain 1.0 there sounds the same as the global tap).
pub fn layout_stale<K: PartialEq>(active: &[(K, Vec<u32>)], want: &[(K, Vec<u32>)]) -> bool {
    want.iter().any(|(k, ids)| match active.iter().find(|(ak, _)| ak == k) {
        Some((_, have)) => ids.iter().any(|id| !have.contains(id)),
        None => true,
    })
}

/// The bypass list needs a rebuild when a process should be bypassed but is not, or when a
/// released app still has processes that must go back into the processed tap.
pub fn bypass_stale<K: PartialEq>(active: &[(K, Vec<u32>)], want: &[(K, Vec<u32>)], live_ids: &[u32]) -> bool {
    layout_stale(active, want) || active.iter().any(|(k, ids)| !want.iter().any(|(wk, _)| wk == k) && ids.iter().any(|id| live_ids.contains(id)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(t0: Instant, n: u64) -> Instant {
        t0 + Duration::from_millis(n)
    }

    #[test]
    fn device_events_fire_after_100ms_of_quiet() {
        let t0 = Instant::now();
        let mut d = Debouncer::default();
        assert_eq!(d.take_due(t0), None);
        d.note(t0, HalEvent::DefaultOutput);
        d.note(ms(t0, 40), HalEvent::Device);
        assert_eq!(d.take_due(ms(t0, 100)), None);
        assert_eq!(d.deadline(), Some(ms(t0, 140)));
        let due = d.take_due(ms(t0, 140)).unwrap();
        assert!(due.output && due.device && !due.processes);
        assert_eq!(d.take_due(ms(t0, 1000)), None);
        assert_eq!(d.deadline(), None);
    }

    #[test]
    fn process_churn_waits_longer_but_never_past_max_wait() {
        let t0 = Instant::now();
        let mut d = Debouncer::default();
        d.note(t0, HalEvent::Processes);
        assert_eq!(d.take_due(ms(t0, 500)), None);
        assert!(d.take_due(ms(t0, 1000)).unwrap().processes);
        for i in 0..30 {
            d.note(ms(t0, 2000 + i * 100), HalEvent::Processes);
        }
        assert_eq!(d.deadline(), Some(ms(t0, 4000)));
        assert!(d.take_due(ms(t0, 4000)).is_some());
    }

    #[test]
    fn an_output_change_shortens_pending_process_churn() {
        let t0 = Instant::now();
        let mut d = Debouncer::default();
        d.note(t0, HalEvent::Processes);
        d.note(ms(t0, 10), HalEvent::DefaultOutput);
        assert_eq!(d.deadline(), Some(ms(t0, 110)));
    }

    fn live(uid: &str, rate: f64) -> Option<LiveEngine<'_>> {
        Some(LiveEngine { uid, device_rate: Some(rate) })
    }

    #[test]
    fn plan_starts_when_idle_and_skips_loopbacks() {
        assert_eq!(plan_rebuild(None, Some("spk"), None, false), Some(Rebuild::Start("spk".into())));
        assert_eq!(plan_rebuild(None, Some("BlackHole2ch_UID"), None, true), None);
        assert_eq!(plan_rebuild(None, None, None, true), None);
    }

    #[test]
    fn plan_follows_the_default_output() {
        assert_eq!(plan_rebuild(live("spk", 48000.0), Some("hp"), Some(44100.0), true), Some(Rebuild::Output("hp".into())));
        assert_eq!(plan_rebuild(live("spk", 48000.0), Some("BlackHole2ch_UID"), Some(48000.0), false), None);
        assert_eq!(plan_rebuild(live("spk", 48000.0), None, Some(48000.0), false), None);
    }

    #[test]
    fn plan_rebuilds_on_a_real_rate_change_only() {
        assert_eq!(plan_rebuild(live("spk", 48000.0), Some("spk"), Some(48000.0), false), None);
        assert_eq!(plan_rebuild(live("spk", 48000.0), Some("spk"), Some(96000.0), false), Some(Rebuild::SampleRate(96000.0)));
        assert_eq!(plan_rebuild(live("spk", 48000.0), Some("spk"), None, false), None);
        assert_eq!(plan_rebuild(Some(LiveEngine { uid: "spk", device_rate: None }), Some("spk"), Some(96000.0), false), None);
    }

    #[test]
    fn plan_rebuilds_for_apps_last() {
        assert_eq!(plan_rebuild(live("spk", 48000.0), Some("spk"), Some(48000.0), true), Some(Rebuild::Apps));
        assert_eq!(plan_rebuild(live("spk", 48000.0), Some("spk"), Some(96000.0), true), Some(Rebuild::SampleRate(96000.0)));
    }

    #[test]
    fn layout_only_goes_stale_when_a_wanted_process_is_uncovered() {
        let active = vec![("chrome", vec![1, 2]), ("spotify", vec![5])];
        assert!(!layout_stale(&active, &active));
        assert!(!layout_stale(&active, &[("chrome", vec![1])]), "an exited helper needs no rebuild");
        assert!(!layout_stale(&active, &[("spotify", vec![5])]), "a cleared volume needs no rebuild");
        assert!(layout_stale(&active, &[("chrome", vec![1, 2, 3])]), "a new helper of a controlled app does");
        assert!(layout_stale(&active, &[("music", vec![9])]), "a newly controlled app does");
        assert!(!layout_stale::<&str>(&[], &[]));
    }

    #[test]
    fn bypass_goes_stale_on_new_calls_and_on_release_of_live_apps_only() {
        let zoom = vec![("zoom", vec![7])];
        assert!(!bypass_stale::<&str>(&[], &[], &[7]));
        assert!(bypass_stale(&[], &zoom, &[7]), "a new call");
        assert!(!bypass_stale(&zoom, &zoom, &[7]));
        assert!(bypass_stale(&zoom, &[("zoom", vec![7, 8])], &[7, 8]), "a new helper of the app in the call");
        assert!(bypass_stale(&zoom, &[], &[7]), "the call ended but Zoom still runs");
        assert!(!bypass_stale(&zoom, &[], &[3]), "Zoom quit, nothing to put back");
    }
}
