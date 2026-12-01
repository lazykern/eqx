use std::ffi::c_void;
use std::ptr::{NonNull, null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::time::{Duration, Instant};

use objc2_core_audio::*;

use crate::{addr, check, get_prop};

const CAN_SYSTEM_SLEEP: u32 = 0xe000_0270;
const SYSTEM_WILL_SLEEP: u32 = 0xe000_0280;
const SYSTEM_HAS_POWERED_ON: u32 = 0xe000_0300;

pub const SLEEP_ACK_TIMEOUT: Duration = Duration::from_secs(1);
pub const WAKE_SETTLE: Duration = Duration::from_millis(1500);
pub const WAKE_ATTEMPTS: u32 = 3;

pub fn wake_retry_delay(failed: u32) -> Duration {
    Duration::from_secs(2u64 << failed.saturating_sub(1).min(4))
}

/// Drop it once the engine is stopped; the power thread then lets the system sleep.
pub struct SleepAck(Option<SyncSender<()>>);

impl Drop for SleepAck {
    fn drop(&mut self) {
        if let Some(tx) = self.0.take() {
            let _ = tx.try_send(());
        }
    }
}

pub enum PowerEvent {
    WillSleep(SleepAck),
    Woke,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Awake,
    Asleep,
    Settling { at: Instant, attempt: u32 },
    Starting { attempt: u32 },
}

/// What the daemon may do around sleep. Asleep and settling hold off every rebuild (HAL events,
/// the fallback poll, the watchdog); after the settle delay one wake start runs, during which the
/// usual in-flight build rules apply, and a failed start is retried with backoff up to
/// `WAKE_ATTEMPTS` times before the ordinary retry takes over.
#[derive(Debug)]
pub struct WakeGate {
    phase: Phase,
}

impl Default for WakeGate {
    fn default() -> Self {
        Self { phase: Phase::Awake }
    }
}

impl WakeGate {
    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn sleep(&mut self) {
        self.phase = Phase::Asleep;
    }

    pub fn wake(&mut self, now: Instant) {
        self.phase = Phase::Settling { at: now + WAKE_SETTLE, attempt: 0 };
    }

    pub fn holds_rebuilds(&self) -> bool {
        matches!(self.phase, Phase::Asleep | Phase::Settling { .. })
    }

    pub fn deadline(&self) -> Option<Instant> {
        match self.phase {
            Phase::Settling { at, .. } => Some(at),
            _ => None,
        }
    }

    pub fn take_due(&mut self, now: Instant) -> bool {
        match self.phase {
            Phase::Settling { at, attempt } if now >= at => {
                self.phase = Phase::Starting { attempt };
                true
            }
            _ => false,
        }
    }

    pub fn nothing_to_start(&mut self) {
        if matches!(self.phase, Phase::Starting { .. }) {
            self.phase = Phase::Awake;
        }
    }

    pub fn finished(&mut self, now: Instant, ok: bool) {
        let Phase::Starting { attempt } = self.phase else { return };
        let failed = attempt + 1;
        self.phase = if ok || failed >= WAKE_ATTEMPTS { Phase::Awake } else { Phase::Settling { at: now + wake_retry_delay(failed), attempt: failed } };
    }
}

type IONotificationPortRef = *mut c_void;
type IOServiceInterestCallback = unsafe extern "C-unwind" fn(refcon: *mut c_void, service: u32, message_type: u32, message_argument: *mut c_void);

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C-unwind" {
    fn IORegisterForSystemPower(refcon: *mut c_void, the_port_ref: *mut IONotificationPortRef, callback: IOServiceInterestCallback, notifier: *mut u32) -> u32;
    fn IOAllowPowerChange(kernel_port: u32, notification_id: isize) -> i32;
    fn IONotificationPortGetRunLoopSource(notify: IONotificationPortRef) -> *mut c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C-unwind" {
    static kCFRunLoopDefaultMode: *const c_void;
    fn CFRunLoopGetCurrent() -> *mut c_void;
    fn CFRunLoopAddSource(rl: *mut c_void, source: *mut c_void, mode: *const c_void);
    fn CFRunLoopRun();
}

struct PowerCtx {
    root: AtomicU32,
    send: Box<dyn Fn(PowerEvent) + Send + Sync>,
}

unsafe extern "C-unwind" fn on_power(refcon: *mut c_void, _service: u32, message: u32, arg: *mut c_void) {
    let ctx = unsafe { &*(refcon as *const PowerCtx) };
    let root = ctx.root.load(Ordering::Acquire);
    match message {
        CAN_SYSTEM_SLEEP => unsafe {
            IOAllowPowerChange(root, arg as isize);
        },
        SYSTEM_WILL_SLEEP => {
            let (tx, rx) = mpsc::sync_channel(1);
            (ctx.send)(PowerEvent::WillSleep(SleepAck(Some(tx))));
            let _ = rx.recv_timeout(SLEEP_ACK_TIMEOUT);
            unsafe { IOAllowPowerChange(root, arg as isize) };
        }
        SYSTEM_HAS_POWERED_ON => (ctx.send)(PowerEvent::Woke),
        _ => {}
    }
}

/// Registers for system sleep and wake on a thread of its own that runs a CFRunLoop for the
/// IOKit notification port; the daemon has no AppKit run loop. Lives for the whole process.
pub fn watch_power(send: impl Fn(PowerEvent) + Send + Sync + 'static) -> Result<(), String> {
    let (ready_tx, ready_rx) = mpsc::channel();
    let send: Box<dyn Fn(PowerEvent) + Send + Sync> = Box::new(send);
    std::thread::Builder::new()
        .name("eqx-power".into())
        .spawn(move || {
            let ctx: &'static PowerCtx = Box::leak(Box::new(PowerCtx { root: AtomicU32::new(0), send }));
            let mut port: IONotificationPortRef = null_mut();
            let mut notifier = 0u32;
            let root = unsafe { IORegisterForSystemPower(ctx as *const PowerCtx as *mut c_void, &mut port, on_power, &mut notifier) };
            if root == 0 || port.is_null() {
                let _ = ready_tx.send(Err("IORegisterForSystemPower failed".to_string()));
                return;
            }
            ctx.root.store(root, Ordering::Release);
            unsafe { CFRunLoopAddSource(CFRunLoopGetCurrent(), IONotificationPortGetRunLoopSource(port), kCFRunLoopDefaultMode) };
            let _ = ready_tx.send(Ok(()));
            unsafe { CFRunLoopRun() };
        })
        .map_err(|e| e.to_string())?;
    ready_rx.recv().map_err(|e| e.to_string())?
}

/// coreaudiod holds a PreventUserIdleSystemSleep assertion for every process with running audio
/// IO. eqx's aggregate runs all the time, so without this the Mac never idle-sleeps; the apps
/// that actually play keep their own assertion.
pub fn allow_idle_sleep() -> Result<(), String> {
    let on: u32 = 1;
    let a = addr(kAudioHardwarePropertySleepingIsAllowed);
    check("allow idle sleep", unsafe { AudioObjectSetPropertyData(kAudioObjectSystemObject as u32, NonNull::from(&a), 0, null(), 4, NonNull::from(&on).cast()) })
}

pub fn idle_sleep_allowed() -> Option<bool> {
    unsafe { get_prop::<u32>(kAudioObjectSystemObject as u32, kAudioHardwarePropertySleepingIsAllowed) }.ok().map(|v| v != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(t0: Instant, ms: u64) -> Instant {
        t0 + Duration::from_millis(ms)
    }

    #[test]
    fn message_codes_match_iokit() {
        let msg = |x: u32| ((0x38u32 & 0x3f) << 26) | x;
        assert_eq!(CAN_SYSTEM_SLEEP, msg(0x270));
        assert_eq!(SYSTEM_WILL_SLEEP, msg(0x280));
        assert_eq!(SYSTEM_HAS_POWERED_ON, msg(0x300));
    }

    #[test]
    fn sleep_holds_rebuilds_until_settled_after_wake() {
        let t0 = Instant::now();
        let mut g = WakeGate::default();
        assert!(!g.holds_rebuilds());
        g.sleep();
        assert!(g.holds_rebuilds());
        assert!(!g.take_due(s(t0, 60_000)), "nothing starts while asleep");
        g.wake(t0);
        assert_eq!(g.deadline(), Some(t0 + WAKE_SETTLE));
        assert!(!g.take_due(s(t0, 1000)));
        assert!(g.holds_rebuilds());
        assert!(g.take_due(s(t0, 1500)));
        assert_eq!(g.phase(), Phase::Starting { attempt: 0 });
        assert!(!g.take_due(s(t0, 1600)), "a start is due once");
        assert!(!g.holds_rebuilds(), "the wake build is in flight; later events wait for it as usual");
        g.finished(s(t0, 1700), true);
        assert_eq!(g.phase(), Phase::Awake);
        assert!(!g.holds_rebuilds());
    }

    #[test]
    fn failed_wake_starts_retry_with_backoff_then_hand_over() {
        let t0 = Instant::now();
        let mut g = WakeGate::default();
        g.wake(t0);
        assert!(g.take_due(s(t0, 1500)));
        g.finished(s(t0, 2000), false);
        assert_eq!(g.phase(), Phase::Settling { at: s(t0, 4000), attempt: 1 });
        assert!(!g.take_due(s(t0, 3999)));
        assert!(g.take_due(s(t0, 4000)));
        g.finished(s(t0, 4000), false);
        assert_eq!(g.phase(), Phase::Settling { at: s(t0, 8000), attempt: 2 });
        assert!(g.take_due(s(t0, 8000)));
        g.finished(s(t0, 8000), false);
        assert_eq!(g.phase(), Phase::Awake, "after three failed starts the normal retry takes over");
    }

    #[test]
    fn sleep_during_settle_or_start_cancels_the_wake_start() {
        let t0 = Instant::now();
        let mut g = WakeGate::default();
        g.wake(t0);
        g.sleep();
        assert!(!g.take_due(s(t0, 5000)));
        g.wake(s(t0, 5000));
        assert!(g.take_due(s(t0, 6500)));
        g.sleep();
        g.finished(s(t0, 6600), true);
        assert_eq!(g.phase(), Phase::Asleep, "a late build result does not wake the gate");
    }

    #[test]
    fn results_outside_a_wake_start_are_ignored() {
        let t0 = Instant::now();
        let mut g = WakeGate::default();
        g.finished(t0, false);
        assert_eq!(g.phase(), Phase::Awake);
        g.nothing_to_start();
        assert_eq!(g.phase(), Phase::Awake);
        g.wake(t0);
        g.nothing_to_start();
        assert!(matches!(g.phase(), Phase::Settling { .. }));
        assert!(g.take_due(s(t0, 1500)));
        g.nothing_to_start();
        assert_eq!(g.phase(), Phase::Awake);
    }

    #[test]
    fn wake_again_while_settling_restarts_the_delay() {
        let t0 = Instant::now();
        let mut g = WakeGate::default();
        g.wake(t0);
        g.wake(s(t0, 1000));
        assert!(!g.take_due(s(t0, 1500)));
        assert!(g.take_due(s(t0, 2500)));
    }

    #[test]
    fn retry_delay_doubles() {
        assert_eq!(wake_retry_delay(1), Duration::from_secs(2));
        assert_eq!(wake_retry_delay(2), Duration::from_secs(4));
        assert_eq!(wake_retry_delay(3), Duration::from_secs(8));
    }

    #[test]
    fn a_dropped_ack_releases_the_waiter() {
        let (tx, rx) = mpsc::sync_channel(1);
        drop(PowerEvent::WillSleep(SleepAck(Some(tx))));
        assert!(rx.recv_timeout(Duration::from_millis(10)).is_ok());
    }

    #[test]
    fn idle_sleep_can_be_allowed_for_this_process() {
        allow_idle_sleep().unwrap();
        assert_eq!(idle_sleep_allowed(), Some(true));
    }
}
