use std::ffi::c_void;
use std::ptr::{NonNull, null, null_mut};
use std::sync::Arc;

use eqx_dsp::{AuParamValue, BlockProcessor};
use objc2::rc::Retained;
use objc2_audio_toolbox::*;
use objc2_core_audio_types::{AudioBuffer, AudioBufferList, AudioStreamBasicDescription, AudioTimeStamp};
use objc2_foundation::NSString;

const MAX_FRAMES: usize = 4096;
const FORMAT_LPCM: u32 = 0x6C70_636D;
const FLAGS_FLOAT_PACKED_NONINTERLEAVED: u32 = 0x1 | 0x8 | 0x20;

pub fn fourcc(s: &str) -> u32 {
    let b = s.as_bytes();
    if b.len() != 4 {
        return 0;
    }
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

pub fn fourcc_str(v: u32) -> String {
    String::from_utf8_lossy(&v.to_be_bytes()).to_string()
}

#[derive(Clone, Debug)]
pub struct AuInfo {
    pub name: String,
    pub subtype: String,
    pub manufacturer: String,
}

pub fn list_effect_units() -> Vec<AuInfo> {
    let mut out = Vec::new();
    unsafe {
        let want = AudioComponentDescription { componentType: kAudioUnitType_Effect, componentSubType: 0, componentManufacturer: 0, componentFlags: 0, componentFlagsMask: 0 };
        let mut comp: AudioComponent = null_mut();
        loop {
            comp = AudioComponentFindNext(comp, NonNull::from(&want));
            if comp.is_null() {
                break;
            }
            let mut d = want;
            if AudioComponentGetDescription(comp, NonNull::from(&mut d)) != 0 {
                continue;
            }
            let mut name_ref: *const objc2_core_foundation::CFString = null();
            let name = if AudioComponentCopyName(comp, NonNull::from(&mut name_ref)) == 0 {
                Retained::from_raw(name_ref as *mut NSString).map(|n| n.to_string()).unwrap_or_default()
            } else {
                String::new()
            };
            out.push(AuInfo { name, subtype: fourcc_str(d.componentSubType), manufacturer: fourcc_str(d.componentManufacturer) });
        }
    }
    out
}

struct AuInner {
    unit: AudioUnit,
}

unsafe impl Send for AuInner {}
unsafe impl Sync for AuInner {}

impl Drop for AuInner {
    fn drop(&mut self) {
        unsafe {
            AudioUnitUninitialize(self.unit);
            AudioComponentInstanceDispose(self.unit);
        }
    }
}

#[derive(Clone)]
pub struct AuHandle(Arc<AuInner>);

impl AuHandle {
    pub fn set_param(&self, id: u32, value: f32) {
        unsafe {
            AudioUnitSetParameter(self.0.unit, id, kAudioUnitScope_Global, 0, value, 0);
        }
    }

    pub fn parameters(&self) -> Vec<AuParamValue> {
        let unit = self.0.unit;
        unsafe {
            let mut size = 0u32;
            if AudioUnitGetPropertyInfo(unit, kAudioUnitProperty_ParameterList, kAudioUnitScope_Global, 0, &mut size, null_mut()) != 0 || size == 0 {
                return Vec::new();
            }
            let mut ids = vec![0u32; size as usize / 4];
            let mut sz = size;
            if AudioUnitGetProperty(unit, kAudioUnitProperty_ParameterList, kAudioUnitScope_Global, 0, NonNull::new(ids.as_mut_ptr().cast::<c_void>()).unwrap(), NonNull::from(&mut sz)) != 0 {
                return Vec::new();
            }
            ids.truncate(sz as usize / 4);
            ids.into_iter()
                .filter_map(|id| {
                    let mut info: AudioUnitParameterInfo = std::mem::zeroed();
                    let mut isz = std::mem::size_of::<AudioUnitParameterInfo>() as u32;
                    if AudioUnitGetProperty(unit, kAudioUnitProperty_ParameterInfo, kAudioUnitScope_Global, id, NonNull::from(&mut info).cast(), NonNull::from(&mut isz)) != 0 {
                        return None;
                    }
                    if !(info.minValue.is_finite() && info.maxValue.is_finite()) || info.minValue >= info.maxValue {
                        return None;
                    }
                    let name: String = info.name.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
                    let mut v: f32 = info.defaultValue;
                    AudioUnitGetParameter(unit, id, kAudioUnitScope_Global, 0, NonNull::from(&mut v));
                    Some(AuParamValue { id, name: if name.is_empty() { format!("param {id}") } else { name }, min: info.minValue as f64, max: info.maxValue as f64, value: v as f64 })
                })
                .collect()
        }
    }
}

#[repr(C)]
struct Abl2 {
    n: u32,
    bufs: [AudioBuffer; 2],
}

struct InputFeed {
    l: *const f32,
    r: *const f32,
    frames: u32,
}

pub struct AuProcessor {
    inner: Arc<AuInner>,
    feed: Box<InputFeed>,
    in_l: Vec<f32>,
    in_r: Vec<f32>,
    out_l: Vec<f32>,
    out_r: Vec<f32>,
    sample_time: f64,
    dry: DryDelay,
}

struct DryDelay {
    ring: Vec<f32>,
    pos: usize,
    latency: usize,
}

impl DryDelay {
    fn new(latency: usize) -> Self {
        Self { ring: vec![0.0; (latency + MAX_FRAMES).next_power_of_two() * 2], pos: 0, latency }
    }

    fn push(&mut self, buf: &[f32]) {
        let mask = self.ring.len() / 2 - 1;
        for f in buf.as_chunks::<2>().0 {
            self.ring[2 * self.pos] = f[0];
            self.ring[2 * self.pos + 1] = f[1];
            self.pos = (self.pos + 1) & mask;
        }
    }

    fn aligned(&self, buf: &mut [f32]) {
        let cap = self.ring.len() / 2;
        let n = buf.len() / 2;
        if self.latency == 0 || n + self.latency > cap {
            return;
        }
        let start = self.pos + 2 * cap - n - self.latency;
        for (i, f) in buf.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let k = (start + i) & (cap - 1);
            f[0] = self.ring[2 * k];
            f[1] = self.ring[2 * k + 1];
        }
    }
}

unsafe impl Send for AuProcessor {}

unsafe extern "C-unwind" fn render_input(
    ref_con: NonNull<c_void>,
    _flags: NonNull<AudioUnitRenderActionFlags>,
    _ts: NonNull<AudioTimeStamp>,
    _bus: u32,
    frames: u32,
    io: *mut AudioBufferList,
) -> i32 {
    let feed = unsafe { &*(ref_con.as_ptr() as *const InputFeed) };
    if io.is_null() || frames > feed.frames {
        return -1;
    }
    let list = unsafe { &mut *io };
    let n = (list.mNumberBuffers as usize).min(2);
    for i in 0..n {
        let b = unsafe { &mut *list.mBuffers.as_mut_ptr().add(i) };
        let src = if i == 0 { feed.l } else { feed.r };
        let bytes = frames as usize * 4;
        if !b.mData.is_null() && b.mDataByteSize as usize >= bytes {
            unsafe { std::ptr::copy_nonoverlapping(src as *const u8, b.mData as *mut u8, bytes) };
        } else {
            b.mData = src as *mut c_void;
        }
        b.mDataByteSize = bytes as u32;
    }
    0
}

pub fn create_au(subtype: &str, manufacturer: &str, sample_rate: f64) -> Result<(AuHandle, Box<dyn BlockProcessor>), String> {
    unsafe {
        let desc = AudioComponentDescription { componentType: kAudioUnitType_Effect, componentSubType: fourcc(subtype), componentManufacturer: fourcc(manufacturer), componentFlags: 0, componentFlagsMask: 0 };
        let comp = AudioComponentFindNext(null_mut(), NonNull::from(&desc));
        if comp.is_null() {
            return Err(format!("no effect AudioUnit {subtype}/{manufacturer}"));
        }
        let mut unit: AudioUnit = null_mut();
        let st = AudioComponentInstanceNew(comp, NonNull::from(&mut unit));
        if st != 0 || unit.is_null() {
            return Err(format!("AudioComponentInstanceNew failed: {st}"));
        }
        let inner = Arc::new(AuInner { unit });
        let fmt = AudioStreamBasicDescription {
            mSampleRate: sample_rate,
            mFormatID: FORMAT_LPCM,
            mFormatFlags: FLAGS_FLOAT_PACKED_NONINTERLEAVED,
            mBytesPerPacket: 4,
            mFramesPerPacket: 1,
            mBytesPerFrame: 4,
            mChannelsPerFrame: 2,
            mBitsPerChannel: 32,
            mReserved: 0,
        };
        for scope in [kAudioUnitScope_Input, kAudioUnitScope_Output] {
            let st = AudioUnitSetProperty(unit, kAudioUnitProperty_StreamFormat, scope, 0, &fmt as *const _ as *const c_void, std::mem::size_of::<AudioStreamBasicDescription>() as u32);
            if st != 0 {
                return Err(format!("AudioUnit rejected stereo float format (scope {scope}): {st}"));
            }
        }
        let max = MAX_FRAMES as u32;
        let st = AudioUnitSetProperty(unit, kAudioUnitProperty_MaximumFramesPerSlice, kAudioUnitScope_Global, 0, &max as *const u32 as *const c_void, 4);
        if st != 0 {
            return Err(format!("AudioUnit rejected {MAX_FRAMES} frames per slice: {st}"));
        }

        let mut feed = Box::new(InputFeed { l: null(), r: null(), frames: 0 });
        let cb = AURenderCallbackStruct { inputProc: Some(render_input), inputProcRefCon: feed.as_mut() as *mut InputFeed as *mut c_void };
        let st = AudioUnitSetProperty(unit, kAudioUnitProperty_SetRenderCallback, kAudioUnitScope_Input, 0, &cb as *const _ as *const c_void, std::mem::size_of::<AURenderCallbackStruct>() as u32);
        if st != 0 {
            return Err(format!("set render callback failed: {st}"));
        }
        let st = AudioUnitInitialize(unit);
        if st != 0 {
            return Err(format!("AudioUnitInitialize failed: {st}"));
        }
        let mut secs = 0.0f64;
        let mut size = std::mem::size_of::<f64>() as u32;
        let st = AudioUnitGetProperty(unit, kAudioUnitProperty_Latency, kAudioUnitScope_Global, 0, NonNull::from(&mut secs).cast(), NonNull::from(&mut size));
        let latency = if st == 0 && secs.is_finite() && secs > 0.0 { ((secs * sample_rate).round() as usize).min(sample_rate as usize) } else { 0 };
        let proc = AuProcessor {
            inner: inner.clone(),
            feed,
            in_l: vec![0.0; MAX_FRAMES],
            in_r: vec![0.0; MAX_FRAMES],
            out_l: vec![0.0; MAX_FRAMES],
            out_r: vec![0.0; MAX_FRAMES],
            sample_time: 0.0,
            dry: DryDelay::new(latency),
        };
        Ok((AuHandle(inner), Box::new(proc)))
    }
}

impl BlockProcessor for AuProcessor {
    fn process(&mut self, buf: &mut [f32]) {
        self.dry.push(buf);
        let total = buf.len() / 2;
        let mut done = 0;
        while done < total {
            let n = (total - done).min(MAX_FRAMES);
            for i in 0..n {
                self.in_l[i] = buf[2 * (done + i)];
                self.in_r[i] = buf[2 * (done + i) + 1];
            }
            self.feed.l = self.in_l.as_ptr();
            self.feed.r = self.in_r.as_ptr();
            self.feed.frames = n as u32;
            let mut abl = Abl2 {
                n: 2,
                bufs: [
                    AudioBuffer { mNumberChannels: 1, mDataByteSize: (n * 4) as u32, mData: self.out_l.as_mut_ptr() as *mut c_void },
                    AudioBuffer { mNumberChannels: 1, mDataByteSize: (n * 4) as u32, mData: self.out_r.as_mut_ptr() as *mut c_void },
                ],
            };
            let ts = AudioTimeStamp { mSampleTime: self.sample_time, mFlags: objc2_core_audio_types::AudioTimeStampFlags(1), ..unsafe { std::mem::zeroed() } };
            let mut flags = AudioUnitRenderActionFlags(0);
            let st = unsafe { AudioUnitRender(self.inner.unit, &mut flags as *mut AudioUnitRenderActionFlags, NonNull::from(&ts), 0, n as u32, NonNull::new_unchecked(&mut abl as *mut Abl2 as *mut AudioBufferList)) };
            self.sample_time += n as f64;
            if st == 0 {
                let (pl, pr) = (abl.bufs[0].mData as *const f32, abl.bufs[1].mData as *const f32);
                if !pl.is_null() && !pr.is_null() {
                    for i in 0..n {
                        let (a, b) = unsafe { (*pl.add(i), *pr.add(i)) };
                        buf[2 * (done + i)] = if a.is_finite() { a } else { 0.0 };
                        buf[2 * (done + i) + 1] = if b.is_finite() { b } else { 0.0 };
                    }
                }
            }
            done += n;
        }
    }

    fn aligned_dry(&self, buf: &mut [f32]) {
        self.dry.aligned(buf);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f64 = 48_000.0;

    fn tone(freq: f64, frames: usize, offset: usize) -> Vec<f32> {
        (0..frames)
            .flat_map(|i| {
                let s = (0.3 * (2.0 * std::f64::consts::PI * freq * (i + offset) as f64 / SR).sin()) as f32;
                [s, s]
            })
            .collect()
    }

    fn rms_db(v: &[f32]) -> f64 {
        let s: f64 = v.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / v.len() as f64;
        10.0 * s.max(1e-20).log10()
    }

    fn run(proc: &mut dyn BlockProcessor, freq: f64, block: usize) -> f64 {
        let mut out = Vec::new();
        let total = 24_000;
        let mut off = 0;
        while off < total {
            let n = block.min(total - off);
            let mut b = tone(freq, n, off);
            proc.process(&mut b);
            out.extend(b);
            off += n;
        }
        let ref_db = rms_db(&tone(freq, 12_000, 0));
        rms_db(&out[out.len() / 2..]) - ref_db
    }

    fn param_id(h: &AuHandle, needle: &str) -> u32 {
        h.parameters().iter().find(|p| p.name.to_lowercase().contains(needle)).unwrap_or_else(|| panic!("no param {needle}: {:?}", h.parameters().iter().map(|p| p.name.clone()).collect::<Vec<_>>())).id
    }

    #[test]
    fn lists_apple_effects() {
        let units = list_effect_units();
        assert!(units.iter().any(|u| u.subtype == "lpas" && u.manufacturer == "appl"), "{} units", units.len());
        assert!(units.iter().any(|u| u.name.contains("AUDynamicsProcessor")));
        assert_eq!(fourcc("lpas"), 0x6C70_6173);
        assert_eq!(fourcc_str(fourcc("appl")), "appl");
        assert_eq!(fourcc("toolong"), 0);
    }

    #[test]
    fn lowpass_au_filters_and_parameters_are_live() {
        let (h, mut p) = create_au("lpas", "appl", SR).unwrap();
        let params = h.parameters();
        assert!(!params.is_empty());
        let cutoff = param_id(&h, "cutoff");
        h.set_param(cutoff, 500.0);
        let low = run(p.as_mut(), 100.0, 512);
        let high = run(p.as_mut(), 3000.0, 512);
        assert!(low > -1.5, "100 Hz passes: {low}");
        assert!(high < -20.0, "3 kHz removed: {high}");
        h.set_param(cutoff, 12000.0);
        let high_open = run(p.as_mut(), 3000.0, 512);
        assert!(high_open > -1.5, "3 kHz passes once cutoff raised: {high_open}");
    }

    #[test]
    fn handles_odd_and_oversized_blocks_without_artifacts() {
        let (h, mut p) = create_au("lpas", "appl", SR).unwrap();
        h.set_param(param_id(&h, "cutoff"), 20000.0);
        for block in [1usize, 37, 4096, 5000, 9000] {
            let g = run(p.as_mut(), 440.0, block);
            assert!(g > -1.0 && g < 1.0, "block {block}: {g} dB");
        }
    }

    #[test]
    fn unknown_unit_is_an_error_and_dynamics_unit_works() {
        assert!(create_au("zzzz", "zzzz", SR).is_err());
        let (h, mut p) = create_au("dcmp", "appl", SR).unwrap();
        assert!(h.parameters().iter().any(|q| q.name.to_lowercase().contains("threshold")));
        let g = run(p.as_mut(), 1000.0, 512);
        assert!(g.is_finite());
    }

    #[test]
    fn dry_delay_lags_the_input_by_the_latency() {
        let mut d = DryDelay::new(3);
        let input: Vec<f32> = (1..=8).flat_map(|i| [i as f32, -(i as f32)]).collect();
        d.push(&input);
        let mut b = input.clone();
        d.aligned(&mut b);
        let l: Vec<f32> = b.iter().step_by(2).copied().collect();
        let r: Vec<f32> = b.iter().skip(1).step_by(2).copied().collect();
        assert_eq!(l, [0.0, 0.0, 0.0, 1.0, 2.0, 3.0, 4.0, 5.0]);
        assert_eq!(r, [0.0, 0.0, 0.0, -1.0, -2.0, -3.0, -4.0, -5.0]);
        d.push(&input);
        d.aligned(&mut b);
        assert_eq!(b.iter().step_by(2).copied().collect::<Vec<f32>>(), [6.0, 7.0, 8.0, 1.0, 2.0, 3.0, 4.0, 5.0]);
    }
}
