use std::ffi::{CStr, c_char, c_void};
use std::sync::OnceLock;

use objc2_foundation::NSString;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Granted,
    Denied,
    NotDetermined,
    Unavailable,
}

unsafe extern "C" {
    fn dlopen(path: *const c_char, mode: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

type Preflight = unsafe extern "C" fn(service: *const c_void, options: *const c_void) -> i32;

const TCC: &CStr = c"/System/Library/PrivateFrameworks/TCC.framework/Versions/A/TCC";
const RTLD_NOW: i32 = 2;

fn preflight_fn() -> Option<Preflight> {
    static F: OnceLock<Option<usize>> = OnceLock::new();
    let addr = F.get_or_init(|| {
        let h = unsafe { dlopen(TCC.as_ptr(), RTLD_NOW) };
        if h.is_null() {
            return None;
        }
        let f = unsafe { dlsym(h, c"TCCAccessPreflight".as_ptr()) };
        (!f.is_null()).then_some(f as usize)
    }).as_ref().copied()?;
    Some(unsafe { std::mem::transmute::<usize, Preflight>(addr) })
}

pub fn permission_from_preflight(code: i32) -> Permission {
    match code {
        0 => Permission::Granted,
        1 => Permission::Denied,
        2 => Permission::NotDetermined,
        _ => Permission::Unavailable,
    }
}

/// System Audio Recording permission of this process, via the private TCC preflight (no prompt).
/// The result codes are not documented; 0 granted, 1 denied, 2 not yet asked is what is observed.
pub fn capture_permission() -> Permission {
    let Some(f) = preflight_fn() else { return Permission::Unavailable };
    let service = NSString::from_str("kTCCServiceAudioCapture");
    let code = unsafe { f(&*service as *const NSString as *const c_void, std::ptr::null()) };
    permission_from_preflight(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preflight_codes_map_and_the_call_does_not_crash() {
        assert_eq!(permission_from_preflight(0), Permission::Granted);
        assert_eq!(permission_from_preflight(1), Permission::Denied);
        assert_eq!(permission_from_preflight(2), Permission::NotDetermined);
        assert_eq!(permission_from_preflight(-1), Permission::Unavailable);
        let _ = capture_permission();
    }
}
