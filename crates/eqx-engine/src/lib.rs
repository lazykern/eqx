use std::ffi::{CStr, c_void};
use std::ptr::{NonNull, null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use eqx_dsp::{BlockProcessor, Chain, EqSettings};

pub mod au;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_core_audio::*;
use objc2_core_audio_types::{AudioBufferList, AudioTimeStamp};
use objc2_core_foundation::CFDictionary;
use objc2_foundation::{NSArray, NSCopying, NSDictionary, NSMutableDictionary, NSNumber, NSString, NSUUID};

pub const MAX_APPS: usize = 8;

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
}

impl AudioProcess {
    pub fn key(&self) -> String {
        if self.bundle_id.is_empty() { format!("pid:{}", self.pid) } else { self.bundle_id.clone() }
    }
}

#[derive(Default)]
pub struct Meters {
    in_sumsq: AtomicU64,
    out_sumsq: AtomicU64,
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
    pub samples: u64,
    pub callbacks: u64,
    pub unsupported: u64,
    pub tap_sumsq: [f64; MAX_APPS + 1],
    pub input_buffers: u64,
}

impl Meters {
    pub fn snapshot(&self) -> MeterSnapshot {
        MeterSnapshot {
            in_sumsq: f64::from_bits(self.in_sumsq.load(Ordering::Relaxed)),
            out_sumsq: f64::from_bits(self.out_sumsq.load(Ordering::Relaxed)),
            samples: self.samples.load(Ordering::Relaxed),
            callbacks: self.callbacks.load(Ordering::Relaxed),
            unsupported: self.unsupported.load(Ordering::Relaxed),
            tap_sumsq: std::array::from_fn(|i| f64::from_bits(self.tap_sumsq[i].load(Ordering::Relaxed))),
            input_buffers: self.input_buffers.load(Ordering::Relaxed),
        }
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
}

struct Rt {
    chain: Chain,
    rx: rtrb::Consumer<Box<EqSettings>>,
    ret: rtrb::Producer<Box<EqSettings>>,
    proc_rx: rtrb::Consumer<(usize, Option<Box<dyn BlockProcessor>>)>,
    proc_ret: rtrb::Producer<Option<Box<dyn BlockProcessor>>>,
    meters: Arc<Meters>,
    spec: rtrb::Producer<f32>,
    gains: Arc<AppGains>,
    ntaps: usize,
    tap_acc: [f64; MAX_APPS + 1],
    in_sumsq: f64,
    out_sumsq: f64,
    scratch: Vec<f32>,
}

pub struct Engine {
    tap_ids: Vec<u32>,
    gains: Arc<AppGains>,
    pub app_slots: usize,
    agg_id: u32,
    proc_id: AudioDeviceIOProcID,
    rt: *mut Rt,
    tx: rtrb::Producer<Box<EqSettings>>,
    reclaim: rtrb::Consumer<Box<EqSettings>>,
    proc_tx: rtrb::Producer<(usize, Option<Box<dyn BlockProcessor>>)>,
    proc_reclaim: rtrb::Consumer<Option<Box<dyn BlockProcessor>>>,
    meters: Arc<Meters>,
    spec_rx: rtrb::Consumer<f32>,
    pub output_uid: String,
    pub sample_rate: f64,
}

unsafe impl Send for Engine {}

fn check(what: &str, status: i32) -> Result<(), String> {
    if status == 0 { Ok(()) } else { Err(format!("{what} failed: OSStatus {status}")) }
}

fn addr(selector: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    }
}

unsafe fn get_prop<T: Default>(obj: u32, selector: u32) -> Result<T, String> {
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
                let ba = addr(kAudioProcessPropertyBundleID);
                let mut s: *const NSString = null();
                let mut sz = std::mem::size_of::<*const NSString>() as u32;
                let bundle_id = if AudioObjectGetPropertyData(id, NonNull::from(&ba), 0, null(), NonNull::from(&mut sz), NonNull::from(&mut s).cast()) == 0 {
                    Retained::from_raw(s as *mut NSString).map(|r| r.to_string()).unwrap_or_default()
                } else {
                    String::new()
                };
                Some(AudioProcess { object_id: id, pid, bundle_id, running_output: running })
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
    while let Ok(s) = rt.rx.pop() {
        rt.chain.apply(&s);
        let _ = rt.ret.push(s);
    }
    let inp = unsafe { input.as_ref() };
    let out = unsafe { output.as_ref() };
    if out.mNumberBuffers == 0 {
        return 0;
    }
    let ob = unsafe { &*out.mBuffers.as_ptr() };
    if ob.mData.is_null() {
        return 0;
    }
    let out_ch = ob.mNumberChannels as usize;
    let out_len = ob.mDataByteSize as usize / 4;
    let dst_all = unsafe { std::slice::from_raw_parts_mut(ob.mData as *mut f32, out_len) };
    dst_all.fill(0.0);
    let ntaps = rt.ntaps;
    if (inp.mNumberBuffers as usize) < ntaps || out_ch < 2 {
        rt.meters.unsupported.fetch_add(1, Ordering::Relaxed);
        return 0;
    }
    rt.meters.input_buffers.store(inp.mNumberBuffers as u64, Ordering::Relaxed);
    let first = inp.mNumberBuffers as usize - ntaps;
    let mut frames = out_len / out_ch;
    for t in 0..ntaps {
        let ib = unsafe { &*inp.mBuffers.as_ptr().add(first + t) };
        if ib.mData.is_null() || ib.mNumberChannels != 2 {
            rt.meters.unsupported.fetch_add(1, Ordering::Relaxed);
            return 0;
        }
        frames = frames.min(ib.mDataByteSize as usize / 8);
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
        let src = unsafe { std::slice::from_raw_parts(ib.mData as *const f32, len) };
        let g = rt.gains.get(t);
        let mut tsq = 0f64;
        for v in src.iter() {
            tsq += (*v as f64) * (*v as f64);
        }
        rt.tap_acc[t] += tsq;
        rt.meters.tap_sumsq[t].store(rt.tap_acc[t].to_bits(), Ordering::Relaxed);
        for (d, s) in dst.iter_mut().zip(src) {
            if s.is_finite() {
                *d += *s * g;
            }
        }
    }
    let mut sin = 0f64;
    for d in dst.iter() {
        sin += (*d as f64) * (*d as f64);
    }
    rt.chain.process_interleaved(dst);
    let mut sout = 0f64;
    for (f, pair) in dst.as_chunks::<2>().0.iter().enumerate() {
        let base = f * out_ch;
        dst_all[base] = pair[0];
        dst_all[base + 1] = pair[1];
        let _ = rt.spec.push((pair[0] + pair[1]) * 0.5);
        sout += (pair[0] as f64) * (pair[0] as f64) + (pair[1] as f64) * (pair[1] as f64);
    }
    rt.in_sumsq += sin;
    rt.out_sumsq += sout;
    rt.meters.in_sumsq.store(rt.in_sumsq.to_bits(), Ordering::Relaxed);
    rt.meters.out_sumsq.store(rt.out_sumsq.to_bits(), Ordering::Relaxed);
    rt.meters.samples.fetch_add(len as u64, Ordering::Relaxed);
    rt.meters.callbacks.fetch_add(1, Ordering::Relaxed);
    0
}

impl Engine {
    pub fn start(output_uid: Option<String>, settings: &EqSettings, apps: &[Vec<u32>]) -> Result<Engine, String> {
        let apps = &apps[..apps.len().min(MAX_APPS)];
        let output_uid = match output_uid {
            Some(u) => u,
            None => default_output_uid()?,
        };
        if is_virtual_loopback(&output_uid) {
            return Err(format!("output {output_uid} is a virtual loopback device; select real hardware (feedback risk)"));
        }
        unsafe {
            let me = own_process_object()?;
            let mut excluded_ids: Vec<Retained<NSNumber>> = vec![NSNumber::new_u32(me)];
            for procs in apps {
                excluded_ids.extend(procs.iter().map(|p| NSNumber::new_u32(*p)));
            }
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
                entry.setObject_forKey(&*NSNumber::new_i32(1), key(kAudioSubTapDriftCompensationKey));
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
            let mut chain = Chain::new(sample_rate);
            chain.apply(settings);

            let (tx, rx) = rtrb::RingBuffer::<Box<EqSettings>>::new(64);
            let (ret, reclaim) = rtrb::RingBuffer::<Box<EqSettings>>::new(64);
            let (proc_tx, proc_rx) = rtrb::RingBuffer::<(usize, Option<Box<dyn BlockProcessor>>)>::new(16);
            let (proc_ret, proc_reclaim) = rtrb::RingBuffer::<Option<Box<dyn BlockProcessor>>>::new(16);
            let meters = Arc::new(Meters::default());
            let gains = Arc::new(AppGains::new());
            let (spec, spec_rx) = rtrb::RingBuffer::<f32>::new(1 << 15);
            let rt = Box::into_raw(Box::new(Rt {
                chain,
                rx,
                ret,
                proc_rx,
                proc_ret,
                meters: meters.clone(),
                spec,
                gains: gains.clone(),
                ntaps: tap_ids.len(),
                tap_acc: [0.0; MAX_APPS + 1],
                in_sumsq: 0.0,
                out_sumsq: 0.0,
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
            Ok(Engine { tap_ids, gains, app_slots: apps.len(), agg_id, proc_id, rt, tx, reclaim, proc_tx, proc_reclaim, meters, spec_rx, output_uid, sample_rate })
        }
    }

    pub fn install_processor(&mut self, slot: usize, p: Option<Box<dyn BlockProcessor>>) -> Result<(), String> {
        while self.proc_reclaim.pop().is_ok() {}
        self.proc_tx.push((slot, p)).map_err(|_| "processor queue full".to_string())
    }

    pub fn sample_rate(&self) -> f64 {
        self.sample_rate
    }

    pub fn set_settings(&mut self, s: EqSettings) -> Result<(), String> {
        while self.reclaim.pop().is_ok() {}
        self.tx.push(Box::new(s)).map_err(|_| "settings queue full".to_string())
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

    pub fn meters(&self) -> MeterSnapshot {
        self.meters.snapshot()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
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
}
