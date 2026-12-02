use std::ffi::{CStr, c_void};
use std::ptr::{NonNull, null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use eqx_dsp::{BlockProcessor, Chain, ChainUpdate, EqSettings, UpdateBuilder};

pub mod au;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_app_kit::NSRunningApplication;
use objc2_core_audio::*;
use objc2_core_audio_types::{AudioBuffer, AudioBufferList, AudioTimeStamp};
use objc2_core_foundation::CFDictionary;
use objc2_foundation::{NSArray, NSCopying, NSDictionary, NSMutableDictionary, NSNumber, NSString, NSUUID};

mod calls;
mod perm;
mod plan;
mod power;
mod watch;

pub use calls::{CALL_END, CALL_START, CallTracker, in_call_keys};
pub use perm::{Permission, capture_permission};
pub use plan::{Debouncer, HalEvents, LiveEngine, Rebuild, bypass_stale, layout_stale, plan_rebuild};
pub use power::{Phase, PowerEvent, SleepAck, WAKE_ATTEMPTS, WAKE_SETTLE, WakeGate, allow_idle_sleep, idle_sleep_allowed, watch_power};
pub use watch::{HalEvent, HalWatcher, device_for_uid, nominal_sample_rate};

pub const MAX_APPS: usize = 8;

pub const FADE_IN_SECS: f64 = 0.03;
pub const FADE_OUT_SECS: f64 = 0.015;
const FADE_OUT_TIMEOUT: Duration = Duration::from_millis(100);
const QUIET_CALLBACKS: u32 = 2;

pub struct Fade {
    len: u32,
    pos: u32,
}

impl Fade {
    pub fn new(len_frames: u32) -> Self {
        Self { len: len_frames.max(1), pos: 0 }
    }

    pub fn apply(&mut self, open: bool, stereo: &mut [f32]) {
        if !open {
            stereo.fill(0.0);
            self.pos = 0;
            return;
        }
        if self.pos >= self.len {
            return;
        }
        for pair in stereo.as_chunks_mut::<2>().0.iter_mut() {
            if self.pos >= self.len {
                break;
            }
            let g = self.pos as f32 / self.len as f32;
            pair[0] *= g;
            pair[1] *= g;
            self.pos += 1;
        }
    }
}

pub struct FadeOut {
    gain: f32,
    step: f32,
}

impl FadeOut {
    pub fn new(len_frames: u32) -> Self {
        Self { gain: 1.0, step: 1.0 / len_frames.max(1) as f32 }
    }

    /// Ramps to silence once `closing` is set; true when the ramp has reached zero.
    pub fn apply(&mut self, closing: bool, stereo: &mut [f32]) -> bool {
        if !closing {
            return false;
        }
        for pair in stereo.as_chunks_mut::<2>().0.iter_mut() {
            pair[0] *= self.gain;
            pair[1] *= self.gain;
            self.gain = (self.gain - self.step).max(0.0);
        }
        self.gain == 0.0
    }
}

/// One output channel: a base pointer and the interleave stride of its buffer.
#[derive(Clone, Copy)]
struct OutChan {
    ptr: *mut f32,
    stride: usize,
}

impl OutChan {
    fn of(b: &AudioBuffer) -> Option<(OutChan, usize)> {
        let ch = b.mNumberChannels as usize;
        if b.mData.is_null() || ch == 0 {
            return None;
        }
        Some((OutChan { ptr: b.mData.cast(), stride: ch }, b.mDataByteSize as usize / 4 / ch))
    }

    #[inline]
    unsafe fn write(self, frame: usize, v: f32) {
        unsafe { *self.ptr.add(frame * self.stride) = v };
    }
}

/// Where L and R go: the first two channels of an interleaved buffer, the first channel of
/// two separate buffers, or a single mono channel (`r` is `None`, gets the downmix).
struct OutLayout {
    l: OutChan,
    r: Option<OutChan>,
    frames: usize,
}

impl OutLayout {
    fn new(bufs: &[AudioBuffer]) -> Option<OutLayout> {
        let first = bufs.first()?;
        let (l, frames) = OutChan::of(first)?;
        if l.stride >= 2 {
            let r = OutChan { ptr: unsafe { l.ptr.add(1) }, stride: l.stride };
            return Some(OutLayout { l, r: Some(r), frames });
        }
        match bufs.get(1).and_then(OutChan::of) {
            Some((r, rf)) => Some(OutLayout { l, r: Some(r), frames: frames.min(rf) }),
            None => Some(OutLayout { l, r: None, frames }),
        }
    }

    /// # Safety
    /// The buffers behind this layout must hold at least `stereo.len() / 2` frames.
    #[inline]
    unsafe fn write(&self, frame: usize, l: f32, r: f32) {
        unsafe {
            match self.r {
                Some(rc) => {
                    self.l.write(frame, l);
                    rc.write(frame, r);
                }
                None => self.l.write(frame, (l + r) * 0.5),
            }
        }
    }
}

fn zero_buffers(bufs: &[AudioBuffer]) {
    for b in bufs {
        if !b.mData.is_null() {
            unsafe { std::slice::from_raw_parts_mut(b.mData as *mut f32, b.mDataByteSize as usize / 4) }.fill(0.0);
        }
    }
}

pub struct AppGains {
    slots: [AtomicU32; MAX_APPS + 1],
}

impl AppGains {
    fn new() -> Self {
        Self { slots: std::array::from_fn(|_| AtomicU32::new(1.0f32.to_bits())) }
    }
    pub fn set(&self, slot: usize, gain: f32) {
        if let Some(a) = self.slots.get(slot) {
            a.store(gain.clamp(0.0, 4.0).to_bits(), Ordering::Relaxed);
        }
    }
    fn get(&self, slot: usize) -> f32 {
        f32::from_bits(self.slots[slot].load(Ordering::Relaxed))
    }
}

#[derive(Clone, Debug)]
pub struct AudioProcess {
    pub object_id: u32,
    pub pid: i32,
    pub bundle_id: String,
    pub running_output: bool,
    pub running_input: bool,
}

pub fn canonical_app_key(bundle_id: &str, pid: i32) -> String {
    if bundle_id.is_empty() {
        return format!("pid:{pid}");
    }
    let lower = bundle_id.to_ascii_lowercase();
    if lower.starts_with("com.google.chrome.helper") {
        return "com.google.Chrome".into();
    }
    if lower.starts_with("com.brave.browser.helper") {
        return "com.brave.Browser".into();
    }
    if lower.starts_with("com.microsoft.edgemac.helper") {
        return "com.microsoft.edgemac".into();
    }
    if lower.starts_with("company.thebrowser.browser.helper") {
        return "company.thebrowser.Browser".into();
    }
    if lower.starts_with("org.mozilla.plugincontainer") || lower.starts_with("org.mozilla.firefoxdeveloperedition.plugin") {
        return "org.mozilla.firefox".into();
    }
    if lower.starts_with("com.apple.webkit.") {
        return "com.apple.Safari".into();
    }
    bundle_id.to_string()
}

#[repr(C)]
struct ProcBsdShortInfo {
    pid: u32,
    ppid: u32,
    pgid: u32,
    status: u32,
    comm: [u8; 16],
    flags: u32,
    uid: u32,
    gid: u32,
    ruid: u32,
    rgid: u32,
    svuid: u32,
    svgid: u32,
    rfu: u32,
}

unsafe extern "C" {
    fn proc_pidinfo(pid: i32, flavor: i32, arg: u64, buffer: *mut c_void, size: i32) -> i32;
}

fn parent_pid(pid: i32) -> Option<i32> {
    const PROC_PIDT_SHORTBSDINFO: i32 = 13;
    let mut info = std::mem::MaybeUninit::<ProcBsdShortInfo>::zeroed();
    let size = std::mem::size_of::<ProcBsdShortInfo>() as i32;
    let n = unsafe { proc_pidinfo(pid, PROC_PIDT_SHORTBSDINFO, 0, info.as_mut_ptr().cast(), size) };
    if n != size {
        return None;
    }
    let ppid = unsafe { info.assume_init() }.ppid as i32;
    (ppid > 1 && ppid != pid).then_some(ppid)
}

fn running_app_name(pid: i32) -> Option<String> {
    let app = NSRunningApplication::runningApplicationWithProcessIdentifier(pid)?;
    let name = app.localizedName()?.to_string();
    let generic = name.is_empty() || name.eq_ignore_ascii_case("helper") || name.to_ascii_lowercase().ends_with(" helper") || name.contains("Helper (");
    (!generic).then_some(name)
}

fn name_from_bundle_id(bundle_id: &str) -> Option<String> {
    const GENERIC: [&str; 8] = ["helper", "client", "agent", "renderer", "gpu", "plugin", "xpc", "service"];
    let parts: Vec<&str> = bundle_id.split('.').filter(|p| !p.is_empty()).collect();
    let skip_prefix = if parts.len() > 2 { 2 } else { 0 };
    let word = parts.iter().skip(skip_prefix).find(|p| !GENERIC.contains(&p.to_ascii_lowercase().as_str())).or(parts.get(1)).or(parts.first())?;
    let mut c = word.chars();
    Some(c.next()?.to_uppercase().chain(c).collect())
}

pub fn friendly_app_name(pid: i32, bundle_id: &str) -> String {
    let mut p = pid;
    for _ in 0..4 {
        if p <= 0 {
            break;
        }
        if let Some(name) = running_app_name(p) {
            return name;
        }
        match parent_pid(p) {
            Some(pp) => p = pp,
            None => break,
        }
    }
    let key = canonical_app_key(bundle_id, pid);
    if key.starts_with("pid:") {
        return format!("Process {pid}");
    }
    name_from_bundle_id(&key).unwrap_or(key)
}

impl AudioProcess {
    pub fn key(&self) -> String {
        canonical_app_key(&self.bundle_id, self.pid)
    }
}

#[derive(Default)]
pub struct Meters {
    in_sumsq: AtomicU64,
    out_sumsq: AtomicU64,
    in_l_sumsq: AtomicU64,
    in_r_sumsq: AtomicU64,
    out_l_sumsq: AtomicU64,
    out_r_sumsq: AtomicU64,
    in_l_peak: AtomicU32,
    in_r_peak: AtomicU32,
    out_l_peak: AtomicU32,
    out_r_peak: AtomicU32,
    limiter_gr_db: AtomicU32,
    samples: AtomicU64,
    callbacks: AtomicU64,
    unsupported: AtomicU64,
    tap_sumsq: [AtomicU64; MAX_APPS + 1],
    input_buffers: AtomicU64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MeterSnapshot {
    pub in_sumsq: f64,
    pub out_sumsq: f64,
    pub in_l_sumsq: f64,
    pub in_r_sumsq: f64,
    pub out_l_sumsq: f64,
    pub out_r_sumsq: f64,
    pub samples: u64,
    pub callbacks: u64,
    pub unsupported: u64,
    pub tap_sumsq: [f64; MAX_APPS + 1],
    pub input_buffers: u64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct StereoMeter {
    pub in_l_rms: f64,
    pub in_r_rms: f64,
    pub out_l_rms: f64,
    pub out_r_rms: f64,
}

fn atomic_max_f32(slot: &AtomicU32, val: f32) {
    let mut cur = slot.load(Ordering::Relaxed);
    loop {
        let cur_f = f32::from_bits(cur);
        if val <= cur_f {
            break;
        }
        match slot.compare_exchange_weak(cur, val.to_bits(), Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => break,
            Err(next) => cur = next,
        }
    }
}

fn atomic_min_f32(slot: &AtomicU32, val: f32) {
    let mut cur = slot.load(Ordering::Relaxed);
    loop {
        let cur_f = f32::from_bits(cur);
        if val >= cur_f {
            break;
        }
        match slot.compare_exchange_weak(cur, val.to_bits(), Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => break,
            Err(next) => cur = next,
        }
    }
}

impl Meters {
    pub fn snapshot(&self) -> MeterSnapshot {
        MeterSnapshot {
            in_sumsq: f64::from_bits(self.in_sumsq.load(Ordering::Relaxed)),
            out_sumsq: f64::from_bits(self.out_sumsq.load(Ordering::Relaxed)),
            in_l_sumsq: f64::from_bits(self.in_l_sumsq.load(Ordering::Relaxed)),
            in_r_sumsq: f64::from_bits(self.in_r_sumsq.load(Ordering::Relaxed)),
            out_l_sumsq: f64::from_bits(self.out_l_sumsq.load(Ordering::Relaxed)),
            out_r_sumsq: f64::from_bits(self.out_r_sumsq.load(Ordering::Relaxed)),
            samples: self.samples.load(Ordering::Relaxed),
            callbacks: self.callbacks.load(Ordering::Relaxed),
            unsupported: self.unsupported.load(Ordering::Relaxed),
            tap_sumsq: std::array::from_fn(|i| f64::from_bits(self.tap_sumsq[i].load(Ordering::Relaxed))),
            input_buffers: self.input_buffers.load(Ordering::Relaxed),
        }
    }

    pub fn take_peaks_and_gr(&self) -> ([f32; 4], f32) {
        let peaks = [
            f32::from_bits(self.in_l_peak.swap(0, Ordering::Relaxed)),
            f32::from_bits(self.in_r_peak.swap(0, Ordering::Relaxed)),
            f32::from_bits(self.out_l_peak.swap(0, Ordering::Relaxed)),
            f32::from_bits(self.out_r_peak.swap(0, Ordering::Relaxed)),
        ];
        let gr = f32::from_bits(self.limiter_gr_db.swap(0.0f32.to_bits(), Ordering::Relaxed));
        (peaks, gr)
    }
}

impl MeterSnapshot {
    pub fn window_since(&self, earlier: &MeterSnapshot) -> Option<(f64, f64)> {
        let n = self.samples.checked_sub(earlier.samples)? as f64;
        if n < 1.0 {
            return None;
        }
        let rms_in = ((self.in_sumsq - earlier.in_sumsq) / n).sqrt();
        let rms_out = ((self.out_sumsq - earlier.out_sumsq) / n).sqrt();
        Some((rms_in, rms_out))
    }

    pub fn window_stereo_since(&self, earlier: &MeterSnapshot) -> Option<StereoMeter> {
        let samples = self.samples.checked_sub(earlier.samples)?;
        let frames = (samples / 2) as f64;
        if frames < 1.0 {
            return None;
        }
        Some(StereoMeter {
            in_l_rms: ((self.in_l_sumsq - earlier.in_l_sumsq) / frames).max(0.0).sqrt(),
            in_r_rms: ((self.in_r_sumsq - earlier.in_r_sumsq) / frames).max(0.0).sqrt(),
            out_l_rms: ((self.out_l_sumsq - earlier.out_l_sumsq) / frames).max(0.0).sqrt(),
            out_r_rms: ((self.out_r_sumsq - earlier.out_r_sumsq) / frames).max(0.0).sqrt(),
        })
    }
}

struct Rt {
    chain: Chain,
    rx: rtrb::Consumer<Box<ChainUpdate>>,
    ret: rtrb::Producer<Box<ChainUpdate>>,
    proc_rx: rtrb::Consumer<(usize, Option<Box<dyn BlockProcessor>>)>,
    proc_ret: rtrb::Producer<Option<Box<dyn BlockProcessor>>>,
    meters: Arc<Meters>,
    spec: rtrb::Producer<f32>,
    spec_pre: rtrb::Producer<f32>,
    lufs: rtrb::Producer<f32>,
    spectrum_enabled: Arc<AtomicBool>,
    spectrum_pre_enabled: Arc<AtomicBool>,
    lufs_enabled: Arc<AtomicBool>,
    master_gain_target: Arc<AtomicU32>,
    master_gain_cur: f32,
    master_gain_coeff: f32,
    gains: Arc<AppGains>,
    open: Arc<AtomicBool>,
    fade: Fade,
    closing: Arc<AtomicBool>,
    quiet: Arc<AtomicU32>,
    fade_out: FadeOut,
    ntaps: usize,
    tap_acc: [f64; MAX_APPS + 1],
    in_sumsq: f64,
    out_sumsq: f64,
    in_l_sumsq: f64,
    in_r_sumsq: f64,
    out_l_sumsq: f64,
    out_r_sumsq: f64,
    scratch: Vec<f32>,
}

pub struct Engine {
    tap_ids: Vec<u32>,
    gains: Arc<AppGains>,
    pub app_slots: usize,
    agg_id: u32,
    proc_id: AudioDeviceIOProcID,
    rt: *mut Rt,
    tx: rtrb::Producer<Box<ChainUpdate>>,
    reclaim: rtrb::Consumer<Box<ChainUpdate>>,
    builder: UpdateBuilder,
    proc_tx: rtrb::Producer<(usize, Option<Box<dyn BlockProcessor>>)>,
    proc_reclaim: rtrb::Consumer<Option<Box<dyn BlockProcessor>>>,
    meters: Arc<Meters>,
    spec_rx: rtrb::Consumer<f32>,
    spec_pre_rx: rtrb::Consumer<f32>,
    lufs_rx: rtrb::Consumer<f32>,
    spectrum_enabled: Arc<AtomicBool>,
    spectrum_pre_enabled: Arc<AtomicBool>,
    lufs_enabled: Arc<AtomicBool>,
    master_gain_target: Arc<AtomicU32>,
    open: Arc<AtomicBool>,
    closing: Arc<AtomicBool>,
    quiet: Arc<AtomicU32>,
    pub output_uid: String,
    pub output_device: Option<u32>,
    pub device_rate: Option<f64>,
    pub sample_rate: f64,
}

unsafe impl Send for Engine {}

pub(crate) fn check(what: &str, status: i32) -> Result<(), String> {
    if status == 0 { Ok(()) } else { Err(format!("{what} failed: OSStatus {status}")) }
}

pub(crate) fn addr(selector: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    }
}

pub(crate) unsafe fn get_prop<T: Default>(obj: u32, selector: u32) -> Result<T, String> {
    let a = addr(selector);
    let mut v = T::default();
    let mut size = std::mem::size_of::<T>() as u32;
    check("get property", unsafe {
        AudioObjectGetPropertyData(obj, NonNull::from(&a), 0, null(), NonNull::from(&mut size), NonNull::from(&mut v).cast())
    })?;
    Ok(v)
}

pub fn default_output_device() -> Result<u32, String> {
    unsafe { get_prop::<u32>(kAudioObjectSystemObject as u32, kAudioHardwarePropertyDefaultOutputDevice) }
}

pub fn device_has_volume(dev: u32) -> bool {
    for elem in [kAudioObjectPropertyElementMain, 1u32] {
        let a = AudioObjectPropertyAddress {
            mSelector: kAudioDevicePropertyVolumeScalar,
            mScope: kAudioObjectPropertyScopeOutput,
            mElement: elem,
        };
        if unsafe { AudioObjectHasProperty(dev, NonNull::from(&a)) } {
            return true;
        }
    }
    false
}

pub fn device_uid(dev: u32) -> Result<String, String> {
    unsafe {
        let a = addr(kAudioDevicePropertyDeviceUID);
        let mut s: *const NSString = null();
        let mut size = std::mem::size_of::<*const NSString>() as u32;
        check("device uid", AudioObjectGetPropertyData(dev, NonNull::from(&a), 0, null(), NonNull::from(&mut size), NonNull::from(&mut s).cast()))?;
        let r: Retained<NSString> = Retained::from_raw(s as *mut NSString).ok_or("null device uid")?;
        Ok(r.to_string())
    }
}

pub fn default_output_uid() -> Result<String, String> {
    device_uid(default_output_device()?)
}

#[derive(Clone, Debug)]
pub struct OutputDevice {
    pub id: u32,
    pub uid: String,
    pub name: String,
    pub is_default: bool,
}

fn device_name(dev: u32) -> String {
    unsafe {
        let a = addr(kAudioObjectPropertyName);
        let mut s: *const NSString = null();
        let mut size = std::mem::size_of::<*const NSString>() as u32;
        if AudioObjectGetPropertyData(dev, NonNull::from(&a), 0, null(), NonNull::from(&mut size), NonNull::from(&mut s).cast()) != 0 {
            return String::new();
        }
        Retained::from_raw(s as *mut NSString).map(|r| r.to_string()).unwrap_or_default()
    }
}

pub fn is_own_device(name: &str) -> bool {
    name.starts_with("eqx-aggregate")
}

pub fn list_output_devices() -> Vec<OutputDevice> {
    unsafe {
        let a = addr(kAudioHardwarePropertyDevices);
        let sys = kAudioObjectSystemObject as u32;
        let mut size = 0u32;
        if AudioObjectGetPropertyDataSize(sys, NonNull::from(&a), 0, null(), NonNull::from(&mut size)) != 0 || size == 0 {
            return Vec::new();
        }
        let mut ids = vec![0u32; size as usize / 4];
        if AudioObjectGetPropertyData(sys, NonNull::from(&a), 0, null(), NonNull::from(&mut size), NonNull::new(ids.as_mut_ptr().cast()).unwrap()) != 0 {
            return Vec::new();
        }
        ids.truncate(size as usize / 4);
        let default = default_output_device().unwrap_or(0);
        ids.into_iter()
            .filter_map(|id| {
                let sa = AudioObjectPropertyAddress { mSelector: kAudioDevicePropertyStreams, mScope: kAudioObjectPropertyScopeOutput, mElement: kAudioObjectPropertyElementMain };
                let mut ssz = 0u32;
                if AudioObjectGetPropertyDataSize(id, NonNull::from(&sa), 0, null(), NonNull::from(&mut ssz)) != 0 || ssz == 0 {
                    return None;
                }
                let name = device_name(id);
                if is_own_device(&name) {
                    return None;
                }
                Some(OutputDevice { id, uid: device_uid(id).ok()?, name, is_default: id == default })
            })
            .collect()
    }
}

pub fn set_default_output(uid: &str) -> Result<(), String> {
    let dev = list_output_devices().into_iter().find(|d| d.uid == uid).ok_or_else(|| format!("no output device {uid}"))?;
    if is_virtual_loopback(&dev.uid) {
        return Err("refusing to select a virtual loopback device (feedback risk)".into());
    }
    unsafe {
        for sel in [kAudioHardwarePropertyDefaultOutputDevice, kAudioHardwarePropertyDefaultSystemOutputDevice] {
            let a = addr(sel);
            check("set default output", AudioObjectSetPropertyData(kAudioObjectSystemObject as u32, NonNull::from(&a), 0, null(), 4, NonNull::from(&dev.id).cast()))?;
        }
    }
    Ok(())
}

pub fn is_virtual_loopback(uid: &str) -> bool {
    let u = uid.to_lowercase();
    u.contains("eqm") || u.contains("blackhole") || u.contains("soundflower") || u.contains("loopback")
}

pub fn list_audio_processes() -> Vec<AudioProcess> {
    unsafe {
        let a = addr(kAudioHardwarePropertyProcessObjectList);
        let sys = kAudioObjectSystemObject as u32;
        let mut size = 0u32;
        if AudioObjectGetPropertyDataSize(sys, NonNull::from(&a), 0, null(), NonNull::from(&mut size)) != 0 || size == 0 {
            return Vec::new();
        }
        let mut ids = vec![0u32; size as usize / 4];
        if AudioObjectGetPropertyData(sys, NonNull::from(&a), 0, null(), NonNull::from(&mut size), NonNull::new(ids.as_mut_ptr().cast()).unwrap()) != 0 {
            return Vec::new();
        }
        ids.truncate(size as usize / 4);
        ids.into_iter()
            .filter_map(|id| {
                let pid = get_prop::<i32>(id, kAudioProcessPropertyPID).ok()?;
                let running = get_prop::<u32>(id, kAudioProcessPropertyIsRunningOutput).unwrap_or(0) != 0;
                let running_input = get_prop::<u32>(id, kAudioProcessPropertyIsRunningInput).unwrap_or(0) != 0;
                let ba = addr(kAudioProcessPropertyBundleID);
                let mut s: *const NSString = null();
                let mut sz = std::mem::size_of::<*const NSString>() as u32;
                let bundle_id = if AudioObjectGetPropertyData(id, NonNull::from(&ba), 0, null(), NonNull::from(&mut sz), NonNull::from(&mut s).cast()) == 0 {
                    Retained::from_raw(s as *mut NSString).map(|r| r.to_string()).unwrap_or_default()
                } else {
                    String::new()
                };
                Some(AudioProcess { object_id: id, pid, bundle_id, running_output: running, running_input })
            })
            .collect()
    }
}

fn own_process_object() -> Result<u32, String> {
    unsafe {
        let a = addr(kAudioHardwarePropertyTranslatePIDToProcessObject);
        let pid = std::process::id() as i32;
        let mut obj: u32 = 0;
        let mut size = 4u32;
        check(
            "translate pid",
            AudioObjectGetPropertyData(
                kAudioObjectSystemObject as u32,
                NonNull::from(&a),
                4,
                &pid as *const i32 as *const c_void,
                NonNull::from(&mut size),
                NonNull::from(&mut obj).cast(),
            ),
        )?;
        Ok(obj)
    }
}

fn key(k: &'static CStr) -> &'static ProtocolObject<dyn NSCopying> {
    let s: &'static NSString = Box::leak(Box::new(NSString::from_str(k.to_str().unwrap())));
    ProtocolObject::from_ref(s)
}

unsafe extern "C-unwind" fn io_proc(
    _dev: u32,
    _now: NonNull<AudioTimeStamp>,
    input: NonNull<AudioBufferList>,
    _in_time: NonNull<AudioTimeStamp>,
    output: NonNull<AudioBufferList>,
    _out_time: NonNull<AudioTimeStamp>,
    client: *mut c_void,
) -> i32 {
    let rt = unsafe { &mut *(client as *mut Rt) };
    while let Ok((slot, p)) = rt.proc_rx.pop() {
        let old = rt.chain.install_processor(slot, p);
        let _ = rt.proc_ret.push(old);
    }
    let mut latest = None;
    while let Ok(u) = rt.rx.pop() {
        if let Some(skipped) = latest.replace(u) {
            let _ = rt.ret.push(skipped);
        }
    }
    if let Some(mut u) = latest {
        rt.chain.apply_update(&mut u);
        let _ = rt.ret.push(u);
    }
    let inp = unsafe { input.as_ref() };
    let out = unsafe { output.as_ref() };
    let out_bufs = unsafe { std::slice::from_raw_parts(out.mBuffers.as_ptr(), out.mNumberBuffers as usize) };
    zero_buffers(out_bufs);
    let Some(layout) = OutLayout::new(out_bufs) else {
        return 0;
    };
    let ntaps = rt.ntaps;
    if (inp.mNumberBuffers as usize) < ntaps {
        rt.meters.unsupported.fetch_add(1, Ordering::Relaxed);
        return 0;
    }
    rt.meters.input_buffers.store(inp.mNumberBuffers as u64, Ordering::Relaxed);
    let first = inp.mNumberBuffers as usize - ntaps;
    let mut frames = layout.frames;
    for t in 0..ntaps {
        let ib = unsafe { &*inp.mBuffers.as_ptr().add(first + t) };
        if ib.mData.is_null() || ib.mNumberChannels == 0 {
            rt.meters.unsupported.fetch_add(1, Ordering::Relaxed);
            return 0;
        }
        frames = frames.min(ib.mDataByteSize as usize / 4 / ib.mNumberChannels as usize);
    }
    let len = frames * 2;
    if rt.scratch.len() < len {
        rt.meters.unsupported.fetch_add(1, Ordering::Relaxed);
        return 0;
    }
    let dst = &mut rt.scratch[..len];
    dst.fill(0.0);
    for t in 0..ntaps {
        let ib = unsafe { &*inp.mBuffers.as_ptr().add(first + t) };
        let ch = ib.mNumberChannels as usize;
        let src = unsafe { std::slice::from_raw_parts(ib.mData as *const f32, frames * ch) };
        let g = rt.gains.get(t);
        let mut tsq = 0f64;
        for (k, d) in dst.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let (l, r) = if ch == 1 { (src[k], src[k]) } else { (src[k * ch], src[k * ch + 1]) };
            if l.is_finite() {
                tsq += (l as f64) * (l as f64);
                d[0] += l * g;
            }
            if r.is_finite() {
                tsq += (r as f64) * (r as f64);
                d[1] += r * g;
            }
        }
        rt.tap_acc[t] += tsq;
        rt.meters.tap_sumsq[t].store(rt.tap_acc[t].to_bits(), Ordering::Relaxed);
    }
    let spec_pre_on = rt.spectrum_pre_enabled.load(Ordering::Relaxed);
    let mut sin_l = 0f64;
    let mut sin_r = 0f64;
    let mut in_lp = 0f32;
    let mut in_rp = 0f32;
    for pair in dst.as_chunks::<2>().0.iter() {
        let l = pair[0];
        let r = pair[1];
        if spec_pre_on {
            let _ = rt.spec_pre.push((l + r) * 0.5);
        }
        sin_l += (l as f64) * (l as f64);
        sin_r += (r as f64) * (r as f64);
        in_lp = in_lp.max(l.abs());
        in_rp = in_rp.max(r.abs());
    }
    rt.chain.process_interleaved(dst);
    rt.fade.apply(rt.open.load(Ordering::Acquire), dst);
    if rt.fade_out.apply(rt.closing.load(Ordering::Acquire), dst) {
        rt.quiet.fetch_add(1, Ordering::Release);
    }
    let gr_db = rt.chain.take_limiter_gr_db();
    let target_master = f32::from_bits(rt.master_gain_target.load(Ordering::Relaxed));
    if (rt.master_gain_cur - target_master).abs() > 1e-6 || (target_master - 1.0).abs() > 1e-6 {
        let coeff = rt.master_gain_coeff;
        for pair in dst.as_chunks_mut::<2>().0.iter_mut() {
            rt.master_gain_cur += (target_master - rt.master_gain_cur) * coeff;
            pair[0] *= rt.master_gain_cur;
            pair[1] *= rt.master_gain_cur;
        }
    } else {
        rt.master_gain_cur = target_master;
    }
    let spec_on = rt.spectrum_enabled.load(Ordering::Relaxed);
    let lufs_on = rt.lufs_enabled.load(Ordering::Relaxed);
    let mut sout_l = 0f64;
    let mut sout_r = 0f64;
    let mut out_lp = 0f32;
    let mut out_rp = 0f32;
    for (f, pair) in dst.as_chunks::<2>().0.iter().enumerate() {
        let l = pair[0];
        let r = pair[1];
        unsafe { layout.write(f, l, r) };
        if spec_on {
            let _ = rt.spec.push((l + r) * 0.5);
        }
        if lufs_on {
            let _ = rt.lufs.push(l);
            let _ = rt.lufs.push(r);
        }
        sout_l += (l as f64) * (l as f64);
        sout_r += (r as f64) * (r as f64);
        out_lp = out_lp.max(l.abs());
        out_rp = out_rp.max(r.abs());
    }
    let sout = sout_l + sout_r;
    rt.in_sumsq += sin_l + sin_r;
    rt.out_sumsq += sout;
    rt.in_l_sumsq += sin_l;
    rt.in_r_sumsq += sin_r;
    rt.out_l_sumsq += sout_l;
    rt.out_r_sumsq += sout_r;
    rt.meters.in_sumsq.store(rt.in_sumsq.to_bits(), Ordering::Relaxed);
    rt.meters.out_sumsq.store(rt.out_sumsq.to_bits(), Ordering::Relaxed);
    rt.meters.in_l_sumsq.store(rt.in_l_sumsq.to_bits(), Ordering::Relaxed);
    rt.meters.in_r_sumsq.store(rt.in_r_sumsq.to_bits(), Ordering::Relaxed);
    rt.meters.out_l_sumsq.store(rt.out_l_sumsq.to_bits(), Ordering::Relaxed);
    rt.meters.out_r_sumsq.store(rt.out_r_sumsq.to_bits(), Ordering::Relaxed);
    atomic_max_f32(&rt.meters.in_l_peak, in_lp);
    atomic_max_f32(&rt.meters.in_r_peak, in_rp);
    atomic_max_f32(&rt.meters.out_l_peak, out_lp);
    atomic_max_f32(&rt.meters.out_r_peak, out_rp);
    if gr_db < 0.0 {
        atomic_min_f32(&rt.meters.limiter_gr_db, gr_db);
    }
    rt.meters.samples.fetch_add(len as u64, Ordering::Relaxed);
    rt.meters.callbacks.fetch_add(1, Ordering::Relaxed);
    0
}

impl Engine {
    pub fn start(output_uid: Option<String>, settings: &EqSettings, apps: &[Vec<u32>]) -> Result<Engine, String> {
        Self::start_with(output_uid, &|_| settings.clone(), apps, &[], true)
    }

    /// Starts fully (taps muting their sources, IO running) but outputs silence until
    /// `activate`, so a replacement can be built while the previous engine still plays.
    /// Processes in `bypass` are left out of every tap and play straight to the device.
    /// `settings` is called with the device sample rate once it is known.
    pub fn start_gated(output_uid: Option<String>, settings: &dyn Fn(f64) -> EqSettings, apps: &[Vec<u32>], bypass: &[u32]) -> Result<Engine, String> {
        Self::start_with(output_uid, settings, apps, bypass, false)
    }

    pub fn activate(&self) {
        self.open.store(true, Ordering::Release);
    }

    fn start_with(output_uid: Option<String>, settings: &dyn Fn(f64) -> EqSettings, apps: &[Vec<u32>], bypass: &[u32], open: bool) -> Result<Engine, String> {
        let apps = &apps[..apps.len().min(MAX_APPS)];
        let output_uid = match output_uid {
            Some(u) => u,
            None => default_output_uid()?,
        };
        if is_virtual_loopback(&output_uid) {
            return Err(format!("output {output_uid} is a virtual loopback device; select real hardware (feedback risk)"));
        }
        let output_device = device_for_uid(&output_uid);
        unsafe {
            let me = own_process_object()?;
            let mut excluded_ids: Vec<Retained<NSNumber>> = vec![NSNumber::new_u32(me)];
            for procs in apps {
                excluded_ids.extend(procs.iter().map(|p| NSNumber::new_u32(*p)));
            }
            excluded_ids.extend(bypass.iter().map(|p| NSNumber::new_u32(*p)));
            let excluded = NSArray::from_retained_slice(&excluded_ids);
            let mut descs: Vec<Retained<CATapDescription>> = vec![CATapDescription::initStereoGlobalTapButExcludeProcesses(CATapDescription::alloc(), &excluded)];
            for procs in apps {
                let inc: Vec<Retained<NSNumber>> = procs.iter().map(|p| NSNumber::new_u32(*p)).collect();
                descs.push(CATapDescription::initStereoMixdownOfProcesses(CATapDescription::alloc(), &NSArray::from_retained_slice(&inc)));
            }
            let mut tap_ids: Vec<u32> = Vec::new();
            let mut tap_entries: Vec<Retained<AnyObject>> = Vec::new();
            let destroy_taps = |ids: &[u32]| {
                for id in ids {
                    AudioHardwareDestroyProcessTap(*id);
                }
            };
            for (i, desc) in descs.iter().enumerate() {
                desc.setName(&NSString::from_str(&format!("eqx-{i}")));
                desc.setDeviceUID(Some(&NSString::from_str(&output_uid)));
                desc.setPrivate(true);
                desc.setMuteBehavior(CATapMuteBehavior::Muted);
                let uuid = desc.UUID().UUIDString().to_string();
                let mut id: u32 = 0;
                if let Err(e) = check("create tap", AudioHardwareCreateProcessTap(Some(desc), &mut id)) {
                    destroy_taps(&tap_ids);
                    return Err(e);
                }
                tap_ids.push(id);
                let entry = NSMutableDictionary::<NSString, AnyObject>::new();
                entry.setObject_forKey(&*NSString::from_str(&uuid), key(kAudioSubTapUIDKey));
                // Tap and aggregate main subdevice share `output_uid`'s clock; drift compensation adds unnecessary SRC/buffering that can stutter.
                entry.setObject_forKey(&*NSNumber::new_i32(0), key(kAudioSubTapDriftCompensationKey));
                tap_entries.push(Retained::into_super(Retained::into_super(entry)).into());
            }

            let sub = NSMutableDictionary::<NSString, AnyObject>::new();
            sub.setObject_forKey(&*NSString::from_str(&output_uid), key(kAudioSubDeviceUIDKey));

            let agg = NSMutableDictionary::<NSString, AnyObject>::new();
            let agg_uid = NSUUID::new().UUIDString().to_string();
            agg.setObject_forKey(&*NSString::from_str("eqx-aggregate"), key(kAudioAggregateDeviceNameKey));
            agg.setObject_forKey(&*NSString::from_str(&agg_uid), key(kAudioAggregateDeviceUIDKey));
            agg.setObject_forKey(&*NSString::from_str(&output_uid), key(kAudioAggregateDeviceMainSubDeviceKey));
            agg.setObject_forKey(&*NSNumber::new_i32(1), key(kAudioAggregateDeviceIsPrivateKey));
            agg.setObject_forKey(&*NSNumber::new_i32(0), key(kAudioAggregateDeviceIsStackedKey));
            agg.setObject_forKey(&*NSNumber::new_i32(1), key(kAudioAggregateDeviceTapAutoStartKey));
            agg.setObject_forKey(&*NSArray::from_retained_slice(&[sub.into_super()]), key(kAudioAggregateDeviceSubDeviceListKey));
            agg.setObject_forKey(&*NSArray::from_retained_slice(&tap_entries), key(kAudioAggregateDeviceTapListKey));

            let dict: &NSDictionary<NSString, AnyObject> = &agg;
            let cf: &CFDictionary = &*(dict as *const _ as *const CFDictionary);
            let mut agg_id: u32 = 0;
            if let Err(e) = check("create aggregate", AudioHardwareCreateAggregateDevice(cf, NonNull::from(&mut agg_id))) {
                destroy_taps(&tap_ids);
                return Err(e);
            }

            let sample_rate = get_prop::<f64>(agg_id, kAudioDevicePropertyNominalSampleRate).unwrap_or(48_000.0);
            let device_rate = output_device.and_then(nominal_sample_rate);
            let mut chain = Chain::new(sample_rate);
            chain.apply(&settings(sample_rate));

            let (tx, rx) = rtrb::RingBuffer::<Box<ChainUpdate>>::new(64);
            let (ret, reclaim) = rtrb::RingBuffer::<Box<ChainUpdate>>::new(128);
            let (proc_tx, proc_rx) = rtrb::RingBuffer::<(usize, Option<Box<dyn BlockProcessor>>)>::new(16);
            let (proc_ret, proc_reclaim) = rtrb::RingBuffer::<Option<Box<dyn BlockProcessor>>>::new(16);
            let meters = Arc::new(Meters::default());
            let gains = Arc::new(AppGains::new());
            let (spec, spec_rx) = rtrb::RingBuffer::<f32>::new(1 << 15);
            let (spec_pre, spec_pre_rx) = rtrb::RingBuffer::<f32>::new(1 << 15);
            let (lufs, lufs_rx) = rtrb::RingBuffer::<f32>::new(1 << 16);
            let spectrum_enabled = Arc::new(AtomicBool::new(false));
            let spectrum_pre_enabled = Arc::new(AtomicBool::new(false));
            let lufs_enabled = Arc::new(AtomicBool::new(false));
            let master_gain_target = Arc::new(AtomicU32::new(1.0f32.to_bits()));
            let master_gain_coeff = (1.0 - (-1.0 / (sample_rate * 0.015)).exp()) as f32;
            let open = Arc::new(AtomicBool::new(open));
            let closing = Arc::new(AtomicBool::new(false));
            let quiet = Arc::new(AtomicU32::new(0));
            let rt = Box::into_raw(Box::new(Rt {
                chain,
                rx,
                ret,
                proc_rx,
                proc_ret,
                meters: meters.clone(),
                spec,
                spec_pre,
                lufs,
                spectrum_enabled: spectrum_enabled.clone(),
                spectrum_pre_enabled: spectrum_pre_enabled.clone(),
                lufs_enabled: lufs_enabled.clone(),
                master_gain_target: master_gain_target.clone(),
                master_gain_cur: 1.0,
                master_gain_coeff,
                gains: gains.clone(),
                open: open.clone(),
                fade: Fade::new((sample_rate * FADE_IN_SECS) as u32),
                closing: closing.clone(),
                quiet: quiet.clone(),
                fade_out: FadeOut::new((sample_rate * FADE_OUT_SECS) as u32),
                ntaps: tap_ids.len(),
                tap_acc: [0.0; MAX_APPS + 1],
                in_sumsq: 0.0,
                out_sumsq: 0.0,
                in_l_sumsq: 0.0,
                in_r_sumsq: 0.0,
                out_l_sumsq: 0.0,
                out_r_sumsq: 0.0,
                scratch: vec![0.0; 1 << 16],
            }));

            let mut proc_id: AudioDeviceIOProcID = None;
            let fail = |agg_id, tap_ids: &[u32], rt: *mut Rt, e: String| {
                AudioHardwareDestroyAggregateDevice(agg_id);
                destroy_taps(tap_ids);
                drop(Box::from_raw(rt));
                e
            };
            if let Err(e) = check("create ioproc", AudioDeviceCreateIOProcID(agg_id, Some(io_proc), rt as *mut c_void, NonNull::from(&mut proc_id))) {
                return Err(fail(agg_id, &tap_ids, rt, e));
            }
            if let Err(e) = check("start", AudioDeviceStart(agg_id, proc_id)) {
                AudioDeviceDestroyIOProcID(agg_id, proc_id);
                return Err(fail(agg_id, &tap_ids, rt, e));
            }
            Ok(Engine {
                tap_ids,
                gains,
                app_slots: apps.len(),
                agg_id,
                proc_id,
                rt,
                tx,
                reclaim,
                builder: UpdateBuilder::new(sample_rate),
                proc_tx,
                proc_reclaim,
                meters,
                spec_rx,
                spec_pre_rx,
                lufs_rx,
                spectrum_enabled,
                spectrum_pre_enabled,
                lufs_enabled,
                master_gain_target,
                open,
                closing,
                quiet,
                output_uid,
                output_device,
                device_rate,
                sample_rate,
            })
        }
    }

    pub fn install_processor(&mut self, slot: usize, p: Option<Box<dyn BlockProcessor>>) -> Result<(), String> {
        while self.proc_reclaim.pop().is_ok() {}
        self.proc_tx.push((slot, p)).map_err(|_| "processor queue full".to_string())
    }

    pub fn set_settings(&mut self, s: EqSettings) -> Result<(), String> {
        while let Ok(u) = self.reclaim.pop() {
            self.builder.recycle(u);
        }
        let u = self.builder.build(s);
        self.tx.push(u).map_err(|rtrb::PushError::Full(u)| {
            self.builder.recycle(u);
            "settings queue full".to_string()
        })
    }

    /// Ramps the output to silence and waits a couple of callbacks for it to reach the device.
    fn fade_out(&self) {
        if !self.open.load(Ordering::Acquire) {
            return;
        }
        self.closing.store(true, Ordering::Release);
        let deadline = Instant::now() + FADE_OUT_TIMEOUT;
        while self.quiet.load(Ordering::Acquire) < QUIET_CALLBACKS && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    pub fn set_slot_gain(&self, slot: usize, gain: f32) {
        self.gains.set(slot, gain);
    }

    pub fn set_app_gain(&self, app_index: usize, gain: f32) {
        if app_index < self.app_slots {
            self.gains.set(app_index + 1, gain);
        }
    }

    pub fn drain_spectrum_samples(&mut self, out: &mut Vec<f32>) {
        out.clear();
        while let Ok(v) = self.spec_rx.pop() {
            out.push(v);
        }
    }

    pub fn drain_spectrum_pre_samples(&mut self, out: &mut Vec<f32>) {
        out.clear();
        while let Ok(v) = self.spec_pre_rx.pop() {
            out.push(v);
        }
    }

    pub fn drain_lufs_samples(&mut self, out: &mut Vec<f32>) {
        out.clear();
        while let Ok(v) = self.lufs_rx.pop() {
            out.push(v);
        }
    }

    pub fn set_spectrum_enabled(&self, on: bool) {
        self.spectrum_enabled.store(on, Ordering::Relaxed);
    }

    pub fn set_spectrum_pre_enabled(&self, on: bool) {
        self.spectrum_pre_enabled.store(on, Ordering::Relaxed);
    }

    pub fn set_lufs_enabled(&self, on: bool) {
        self.lufs_enabled.store(on, Ordering::Relaxed);
    }

    pub fn set_master_gain(&self, gain: f32) {
        self.master_gain_target.store(gain.clamp(0.0, 2.0).to_bits(), Ordering::Relaxed);
    }

    pub fn take_peaks_and_gr(&self) -> ([f32; 4], f32) {
        self.meters.take_peaks_and_gr()
    }

    pub fn meters(&self) -> MeterSnapshot {
        self.meters.snapshot()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.fade_out();
        unsafe {
            AudioDeviceStop(self.agg_id, self.proc_id);
            AudioDeviceDestroyIOProcID(self.agg_id, self.proc_id);
            AudioHardwareDestroyAggregateDevice(self.agg_id);
            for id in &self.tap_ids {
                AudioHardwareDestroyProcessTap(*id);
            }
            drop(Box::from_raw(self.rt));
        }
        let _ = null_mut::<u8>();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_aggregate_is_hidden_and_loopbacks_are_flagged() {
        assert!(is_own_device("eqx-aggregate"));
        assert!(!is_own_device("MacBook Pro Speakers"));
        assert!(is_virtual_loopback("EQMOutputCapture"));
        assert!(is_virtual_loopback("BlackHole2ch_UID"));
        assert!(!is_virtual_loopback("BuiltInSpeakerDevice"));
        assert!(list_output_devices().iter().all(|d| !is_own_device(&d.name)));
        assert!(set_default_output("no-such-device").is_err());
    }

    #[test]
    fn fade_holds_silence_while_gated_then_ramps_linearly() {
        let mut f = Fade::new(4);
        let mut buf = [1.0f32; 6];
        f.apply(false, &mut buf);
        assert_eq!(buf, [0.0; 6]);
        let mut buf = [1.0f32; 6];
        f.apply(true, &mut buf);
        assert_eq!(buf, [0.0, 0.0, 0.25, 0.25, 0.5, 0.5]);
        let mut buf = [-1.0f32; 6];
        f.apply(true, &mut buf);
        assert_eq!(buf, [-0.75, -0.75, -1.0, -1.0, -1.0, -1.0]);
        let mut buf = [0.5f32; 4];
        f.apply(true, &mut buf);
        assert_eq!(buf, [0.5; 4]);
        f.apply(false, &mut buf);
        let mut buf = [1.0f32; 2];
        f.apply(true, &mut buf);
        assert_eq!(buf, [0.0, 0.0], "closing the gate restarts the ramp");
    }

    #[test]
    fn fade_out_ramps_to_silence_only_when_closing() {
        let mut f = FadeOut::new(2);
        let mut buf = [1.0f32; 4];
        assert!(!f.apply(false, &mut buf));
        assert_eq!(buf, [1.0; 4]);
        assert!(f.apply(true, &mut buf));
        assert_eq!(buf, [1.0, 1.0, 0.5, 0.5]);
        let mut buf = [1.0f32; 4];
        assert!(f.apply(true, &mut buf));
        assert_eq!(buf, [0.0; 4]);
    }

    fn buffer(data: &mut [f32], channels: u32) -> AudioBuffer {
        AudioBuffer { mNumberChannels: channels, mDataByteSize: (data.len() * 4) as u32, mData: data.as_mut_ptr().cast() }
    }

    fn write_all(bufs: &[AudioBuffer], frames: &[(f32, f32)]) -> usize {
        zero_buffers(bufs);
        let layout = OutLayout::new(bufs).unwrap();
        for (i, &(l, r)) in frames.iter().enumerate().take(layout.frames) {
            unsafe { layout.write(i, l, r) };
        }
        layout.frames
    }

    #[test]
    fn output_layouts_get_left_and_right_or_a_downmix() {
        let frames = [(1.0, 0.5), (-1.0, 0.25)];
        let mut quad = [9.0f32; 8];
        assert_eq!(write_all(&[buffer(&mut quad, 4)], &frames), 2);
        assert_eq!(quad, [1.0, 0.5, 0.0, 0.0, -1.0, 0.25, 0.0, 0.0]);
        let (mut l, mut r) = ([9.0f32; 2], [9.0f32; 3]);
        assert_eq!(write_all(&[buffer(&mut l, 1), buffer(&mut r, 1)], &frames), 2);
        assert_eq!((l, r), ([1.0, -1.0], [0.5, 0.25, 0.0]));
        let mut mono = [9.0f32; 2];
        assert_eq!(write_all(&[buffer(&mut mono, 1)], &frames), 2);
        assert_eq!(mono, [0.75, -0.375]);
        assert!(OutLayout::new(&[buffer(&mut [], 0)]).is_none());
        assert!(OutLayout::new(&[]).is_none());
    }

    #[test]
    fn fade_length_is_tens_of_milliseconds() {
        for rate in [44_100.0, 48_000.0, 96_000.0] {
            let frames = (rate * FADE_IN_SECS) as u32;
            let ms = frames as f64 / rate * 1000.0;
            assert!((20.0..=50.0).contains(&ms), "{rate}: {ms}");
        }
    }

    #[test]
    fn meter_window_math() {
        let a = MeterSnapshot { in_sumsq: 1.0, out_sumsq: 4.0, samples: 10, callbacks: 1, ..Default::default() };
        let b = MeterSnapshot { in_sumsq: 1.0 + 8.0, out_sumsq: 4.0 + 32.0, samples: 18, callbacks: 2, ..Default::default() };
        let (i, o) = b.window_since(&a).unwrap();
        assert!((i - 1.0).abs() < 1e-12 && (o - 2.0).abs() < 1e-12);
        assert!(a.window_since(&b).is_none());
        assert!(a.window_since(&a).is_none());
    }

    #[test]
    fn app_gains_clamp_and_default_to_unity() {
        let g = AppGains::new();
        assert_eq!(g.get(0), 1.0);
        g.set(1, 9.0);
        assert_eq!(g.get(1), 4.0);
        g.set(1, -3.0);
        assert_eq!(g.get(1), 0.0);
        g.set(999, 1.0);
    }

    #[test]
    fn engine_refuses_virtual_loopback_output() {
        let r = Engine::start(Some("EQMOutputCapture".into()), &EqSettings::default(), &[]);
        assert!(r.err().unwrap().contains("virtual loopback"));
    }

    #[test]
    fn canonical_app_keys_group_browser_helpers_and_friendly_names_fallback() {
        assert_eq!(canonical_app_key("com.google.Chrome.helper.renderer", 12), "com.google.Chrome");
        assert_eq!(canonical_app_key("org.mozilla.plugincontainer", 12), "org.mozilla.firefox");
        assert_eq!(canonical_app_key("com.apple.WebKit.GPU", 12), "com.apple.Safari");
        assert_eq!(canonical_app_key("company.thebrowser.Browser.helper", 12), "company.thebrowser.Browser");
        assert_eq!(canonical_app_key("", 42), "pid:42");
        assert_eq!(friendly_app_name(-1, "com.spotify.client"), "Spotify");
        assert_eq!(friendly_app_name(-1, "com.stablyai.orca.helper"), "Orca");
        assert!(parent_pid(std::process::id() as i32).is_some());
        assert_eq!(friendly_app_name(999999, ""), "Process 999999");
    }

    #[test]
    fn stereo_meter_window_computes_per_channel_rms() {
        let a = MeterSnapshot { in_l_sumsq: 0.0, in_r_sumsq: 0.0, out_l_sumsq: 0.0, out_r_sumsq: 0.0, samples: 0, ..Default::default() };
        let b = MeterSnapshot { in_l_sumsq: 4.0, in_r_sumsq: 16.0, out_l_sumsq: 1.0, out_r_sumsq: 9.0, samples: 8, ..Default::default() };
        let st = b.window_stereo_since(&a).unwrap();
        assert!((st.in_l_rms - 1.0).abs() < 1e-12);
        assert!((st.in_r_rms - 2.0).abs() < 1e-12);
        assert!((st.out_l_rms - 0.5).abs() < 1e-12);
        assert!((st.out_r_rms - 1.5).abs() < 1e-12);
    }
}
