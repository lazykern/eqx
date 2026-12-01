use std::ffi::c_void;
use std::ptr::{NonNull, null};
use std::sync::mpsc::Sender;

use objc2_core_audio::*;
use objc2_foundation::NSString;

use crate::{addr, check, get_prop};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HalEvent {
    DefaultOutput,
    Processes,
    Device,
}

const SYSTEM_SELECTORS: [u32; 3] = [kAudioHardwarePropertyDefaultOutputDevice, kAudioHardwarePropertyDevices, kAudioHardwarePropertyProcessObjectList];
const DEVICE_SELECTORS: [u32; 2] = [kAudioDevicePropertyNominalSampleRate, kAudioDevicePropertyDeviceIsAlive];

pub fn event_for_selector(selector: u32) -> Option<HalEvent> {
    match selector {
        s if s == kAudioHardwarePropertyDefaultOutputDevice || s == kAudioHardwarePropertyDevices => Some(HalEvent::DefaultOutput),
        s if s == kAudioHardwarePropertyProcessObjectList => Some(HalEvent::Processes),
        s if s == kAudioDevicePropertyNominalSampleRate || s == kAudioDevicePropertyDeviceIsAlive => Some(HalEvent::Device),
        _ => None,
    }
}

unsafe extern "C-unwind" fn listener(_obj: u32, n: u32, addrs: NonNull<AudioObjectPropertyAddress>, client: *mut c_void) -> i32 {
    let tx = unsafe { &*(client as *const Sender<HalEvent>) };
    let addrs = unsafe { std::slice::from_raw_parts(addrs.as_ptr(), n as usize) };
    for a in addrs {
        if let Some(ev) = event_for_selector(a.mSelector) {
            let _ = tx.send(ev);
        }
    }
    0
}

/// Forwards HAL property changes into a channel. The sender is leaked on purpose: a callback
/// may still be running on the HAL notification thread after its listener is removed.
pub struct HalWatcher {
    ctx: *mut c_void,
    device: Option<u32>,
}

impl HalWatcher {
    pub fn new(tx: Sender<HalEvent>) -> Result<Self, String> {
        let sys = kAudioObjectSystemObject as u32;
        unsafe {
            let a = addr(kAudioHardwarePropertyRunLoop);
            let run_loop: *const c_void = null();
            AudioObjectSetPropertyData(sys, NonNull::from(&a), 0, null(), std::mem::size_of::<*const c_void>() as u32, NonNull::from(&run_loop).cast());
        }
        let ctx = Box::into_raw(Box::new(tx)) as *mut c_void;
        let w = Self { ctx, device: None };
        for sel in SYSTEM_SELECTORS {
            unsafe { check("add system listener", AudioObjectAddPropertyListener(sys, NonNull::from(&addr(sel)), Some(listener), w.ctx))? };
        }
        Ok(w)
    }

    pub fn watch_device(&mut self, device: Option<u32>) {
        if self.device == device {
            return;
        }
        if let Some(old) = self.device.take() {
            for sel in DEVICE_SELECTORS {
                unsafe { AudioObjectRemovePropertyListener(old, NonNull::from(&addr(sel)), Some(listener), self.ctx) };
            }
        }
        if let Some(dev) = device {
            for sel in DEVICE_SELECTORS {
                unsafe { AudioObjectAddPropertyListener(dev, NonNull::from(&addr(sel)), Some(listener), self.ctx) };
            }
            self.device = Some(dev);
        }
    }
}

impl Drop for HalWatcher {
    fn drop(&mut self) {
        self.watch_device(None);
        let sys = kAudioObjectSystemObject as u32;
        for sel in SYSTEM_SELECTORS {
            unsafe { AudioObjectRemovePropertyListener(sys, NonNull::from(&addr(sel)), Some(listener), self.ctx) };
        }
    }
}

pub fn device_for_uid(uid: &str) -> Option<u32> {
    let s = NSString::from_str(uid);
    let sref: *const NSString = &*s;
    let a = addr(kAudioHardwarePropertyTranslateUIDToDevice);
    let mut dev: u32 = 0;
    let mut size = 4u32;
    let st = unsafe {
        AudioObjectGetPropertyData(
            kAudioObjectSystemObject as u32,
            NonNull::from(&a),
            std::mem::size_of::<*const NSString>() as u32,
            &sref as *const *const NSString as *const c_void,
            NonNull::from(&mut size),
            NonNull::from(&mut dev).cast(),
        )
    };
    (st == 0 && dev != kAudioObjectUnknown).then_some(dev)
}

pub fn nominal_sample_rate(dev: u32) -> Option<f64> {
    unsafe { get_prop::<f64>(dev, kAudioDevicePropertyNominalSampleRate) }.ok().filter(|r| *r > 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selectors_map_to_events() {
        assert_eq!(event_for_selector(kAudioHardwarePropertyDefaultOutputDevice), Some(HalEvent::DefaultOutput));
        assert_eq!(event_for_selector(kAudioHardwarePropertyProcessObjectList), Some(HalEvent::Processes));
        assert_eq!(event_for_selector(kAudioDevicePropertyNominalSampleRate), Some(HalEvent::Device));
        assert_eq!(event_for_selector(kAudioDevicePropertyDeviceIsAlive), Some(HalEvent::Device));
        assert_eq!(event_for_selector(kAudioDevicePropertyVolumeScalar), None);
    }

    #[test]
    fn listeners_register_on_this_os() {
        let mut w = HalWatcher::new(std::sync::mpsc::channel().0).unwrap();
        w.watch_device(crate::default_output_device().ok());
        w.watch_device(None);
    }

    #[test]
    fn unknown_uid_has_no_device() {
        assert_eq!(device_for_uid("eqx-no-such-device"), None);
    }
}
