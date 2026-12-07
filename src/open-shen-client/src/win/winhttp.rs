//! WinHTTP connections to a redirected domain go to the configured origin instead.

use std::collections::HashSet;
use std::ffi::c_void;
use std::sync::{LazyLock, Mutex, PoisonError};

use detour::static_detour;
use tracing::debug;
use windows_sys::core::{BOOL, PCWSTR};

use super::hooks::InstallError;
use super::wide;
use crate::config::PatchConfig;
use crate::redirect::{SecureFlag, WINHTTP_FLAG_SECURE, host_is_redirected, secure_flag};

pub(super) type ConnectFn = unsafe extern "system" fn(*mut c_void, PCWSTR, u16, u32) -> *mut c_void;
pub(super) type OpenRequestFn = unsafe extern "system" fn(
    *mut c_void,
    PCWSTR,
    PCWSTR,
    PCWSTR,
    PCWSTR,
    *const PCWSTR,
    u32,
) -> *mut c_void;
pub(super) type CloseHandleFn = unsafe extern "system" fn(*mut c_void) -> BOOL;

static_detour! {
    pub(super) static Connect: unsafe extern "system" fn(*mut c_void, PCWSTR, u16, u32) -> *mut c_void;
    pub(super) static CloseHandle: unsafe extern "system" fn(*mut c_void) -> BOOL;
}

// WinHttpOpenRequest takes seven arguments, and the generated `call` adds `self`.
#[allow(clippy::too_many_arguments)]
mod open_request {
    use std::ffi::c_void;

    use detour::static_detour;
    use windows_sys::core::PCWSTR;

    static_detour! {
        pub(in crate::win) static OpenRequest: unsafe extern "system" fn(
            *mut c_void, PCWSTR, PCWSTR, PCWSTR, PCWSTR, *const PCWSTR, u32
        ) -> *mut c_void;
    }
}

pub(super) use open_request::OpenRequest;

/// Connection handles `Connect` sent to the origin, as addresses.
static REDIRECTED: LazyLock<Mutex<HashSet<usize>>> = LazyLock::new(Mutex::default);

/// Builds the three detours.
///
/// `hooks` enables them with the others in one transaction.
///
/// # Safety
/// The targets must be `winhttp!WinHttpConnect`, `WinHttpOpenRequest` and `WinHttpCloseHandle`.
pub(super) unsafe fn initialize(
    config: &PatchConfig,
    connect: ConnectFn,
    open_request: OpenRequestFn,
    close_handle: CloseHandleFn,
) -> Result<(), InstallError> {
    let domains = config.redirected_domains.clone();
    let address = wide(&config.address);
    let port = config.port;
    let origin = config.origin().url();

    let connect_detour = move |session, server_name: PCWSTR, server_port, reserved| {
        let Some(host) = read_wide(server_name).filter(|host| host_is_redirected(host, &domains))
        else {
            // SAFETY: the caller's arguments, unchanged.
            return unsafe { Connect.call(session, server_name, server_port, reserved) };
        };

        // SAFETY: the caller's session, with our NUL-terminated address and port.
        let connection = unsafe { Connect.call(session, address.as_ptr(), port, reserved) };
        if !connection.is_null() {
            debug!("WinHttpConnect {host}:{server_port} redirected to {origin}");
            redirected().insert(connection as usize);
        }

        connection
    };

    let strip = secure_flag(config.origin().scheme) == SecureFlag::Strip;
    let open_request_detour =
        move |connection: *mut c_void, verb, object, version, referrer, accept, flags: u32| {
            let flags = if strip
                && flags & WINHTTP_FLAG_SECURE != 0
                && redirected().contains(&(connection as usize))
            {
                debug!("WinHttpOpenRequest on a redirected connection: secure flag stripped");
                flags & !WINHTTP_FLAG_SECURE
            } else {
                flags
            };
            // SAFETY: the caller's arguments, with at most the secure flag cleared.
            unsafe { OpenRequest.call(connection, verb, object, version, referrer, accept, flags) }
        };

    let close_handle_detour = |handle: *mut c_void| {
        redirected().remove(&(handle as usize));
        // SAFETY: the caller's handle, unchanged.
        unsafe { CloseHandle.call(handle) }
    };

    // SAFETY: the caller passes `WinHttpConnect`.
    unsafe { Connect.initialize(connect, connect_detour) }
        .map_err(InstallError::hook(connect as usize))?;
    // SAFETY: the caller passes `WinHttpOpenRequest`.
    unsafe { OpenRequest.initialize(open_request, open_request_detour) }
        .map_err(InstallError::hook(open_request as usize))?;
    // SAFETY: the caller passes `WinHttpCloseHandle`.
    unsafe { CloseHandle.initialize(close_handle, close_handle_detour) }
        .map_err(InstallError::hook(close_handle as usize))?;

    Ok(())
}

/// A poisoned set is still a valid set of handles.
fn redirected() -> std::sync::MutexGuard<'static, HashSet<usize>> {
    REDIRECTED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A host name runs a few hundred units at most. Longer is not one.
const MAX_SERVER_NAME_UNITS: usize = 1024;

fn read_wide(text: PCWSTR) -> Option<String> {
    if text.is_null() {
        return None;
    }

    let mut len = 0;
    // SAFETY: WinHTTP's server name is NUL-terminated; the scan stops at the cap.
    while len < MAX_SERVER_NAME_UNITS && unsafe { *text.add(len) } != 0 {
        len += 1;
    }
    if len == MAX_SERVER_NAME_UNITS {
        return None;
    }

    // SAFETY: the `len` units before the terminator were just read.
    let units = unsafe { std::slice::from_raw_parts(text, len) };

    String::from_utf16(units).ok()
}
