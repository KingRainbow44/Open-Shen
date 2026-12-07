//! `ws2_32!getaddrinfo`: the client's built-in global dispatch hosts resolve to `0.0.0.0`.

use std::ffi::CStr;

use detour::static_detour;
use tracing::info;
use windows_sys::Win32::Networking::WinSock::ADDRINFOA;
use windows_sys::core::PCSTR;

use crate::redirect::is_blocked_dispatch_host;

pub(super) type GetAddrInfoFn =
    unsafe extern "system" fn(PCSTR, PCSTR, *const ADDRINFOA, *mut *mut ADDRINFOA) -> i32;

static_detour! {
    pub(super) static GetAddrInfo:
        unsafe extern "system" fn(PCSTR, PCSTR, *const ADDRINFOA, *mut *mut ADDRINFOA) -> i32;
}

/// Builds the detour.
///
/// `hooks` enables it with the others in one transaction.
///
/// # Safety
/// `target` must be `ws2_32!getaddrinfo`.
pub(super) unsafe fn initialize(target: GetAddrInfoFn) -> detour::Result<()> {
    let detour = |node: PCSTR, service, hints, result| {
        let node = if is_blocked(node) {
            c"0.0.0.0".as_ptr().cast()
        } else {
            node
        };
        // SAFETY: the caller's arguments, with `node` possibly swapped for a static C string.
        unsafe { GetAddrInfo.call(node, service, hints, result) }
    };
    // SAFETY: forwarded from the caller.
    unsafe { GetAddrInfo.initialize(target, detour) }.map(drop)
}

fn is_blocked(node: PCSTR) -> bool {
    if node.is_null() {
        return false;
    }

    // SAFETY: getaddrinfo's node name is a NUL-terminated ANSI string.
    let Ok(host) = unsafe { CStr::from_ptr(node.cast()) }.to_str() else {
        return false;
    };

    let blocked = is_blocked_dispatch_host(host);
    if blocked {
        info!("getaddrinfo: {host} blocked");
    }

    blocked
}
