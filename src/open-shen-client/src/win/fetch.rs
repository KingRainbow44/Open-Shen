//! `GET /starlight/patchConfig` over the DLL's own WinHTTP session, before any hook exists.

use std::ffi::c_void;
use std::io;
use std::ptr::{null, null_mut};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use windows_sys::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_NO_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetTimeouts,
};

use super::wide;
use crate::config::{PatchConfig, Scheme};
use crate::keys::{KeyError, PatchKeys, parse_patch_config};

const PATCH_CONFIG_PATH: &str = "/starlight/patchConfig";
const FETCH_DEADLINE: Duration = Duration::from_secs(3);
/// Per WinHTTP phase; only bounds how long a request abandoned at the deadline lingers.
const PHASE_TIMEOUT_MS: i32 = 3000;
const HTTP_OK: u32 = 200;
/// The body is three short keys; anything past this is not 024's answer.
const MAX_BODY_LEN: usize = 64 * 1024;

#[derive(Debug, thiserror::Error)]
pub(super) enum FetchError {
    #[error("patch config: no fetch thread ({0})")]
    Thread(io::Error),
    #[error("patch config: no answer within {FETCH_DEADLINE:?}")]
    Deadline,
    #[error("patch config: no WinHTTP session ({0})")]
    Session(io::Error),
    #[error("patch config: no response over {scheme:?} ({source})")]
    NoResponse { scheme: Scheme, source: io::Error },
    #[error("patch config: unreadable response over {scheme:?} ({source})")]
    Unreadable { scheme: Scheme, source: io::Error },
    #[error("patch config: HTTP {status} over {scheme:?}")]
    Status { scheme: Scheme, status: u32 },
    #[error("{0}")]
    Keys(#[from] KeyError),
}

/// Gives up at `FETCH_DEADLINE`; the request left behind ends on its own WinHTTP timeouts.
pub(super) fn fetch(config: &PatchConfig) -> Result<PatchKeys, FetchError> {
    let (sender, receiver) = mpsc::channel();
    let config = config.clone();
    thread::Builder::new()
        .name("open-shen-patch-fetch".into())
        .spawn(move || {
            // Ignored: the receiver is gone only once the deadline has passed.
            let _ = sender.send(fetch_now(&config));
        })
        .map_err(FetchError::Thread)?;
    receiver
        .recv_timeout(FETCH_DEADLINE)
        .unwrap_or(Err(FetchError::Deadline))
}

fn fetch_now(config: &PatchConfig) -> Result<PatchKeys, FetchError> {
    let session = Handle::new(open_session())
        .ok_or_else(|| FetchError::Session(io::Error::last_os_error()))?;
    let scheme = config.origin().scheme;
    let (status, body) = request(&session, config, scheme)
        .map_err(|source| FetchError::NoResponse { scheme, source })?
        .map_err(|source| FetchError::Unreadable { scheme, source })?;
    if status != HTTP_OK {
        return Err(FetchError::Status { scheme, status });
    }
    Ok(parse_patch_config(&body)?)
}

fn open_session() -> *mut c_void {
    let agent = wide("open-shen-client");
    // SAFETY: `agent` is NUL-terminated and outlives the call; null proxy names are allowed.
    let session = unsafe {
        WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_NO_PROXY,
            null(),
            null(),
            0,
        )
    };
    if !session.is_null() {
        let timeout = PHASE_TIMEOUT_MS;
        // SAFETY: `session` is a live WinHTTP session handle.
        unsafe { WinHttpSetTimeouts(session, timeout, timeout, timeout, timeout) };
    }
    session
}

/// Outer `Err`: no HTTP response at all; inner `Err`: one arrived but could not be read.
fn request(
    session: &Handle,
    config: &PatchConfig,
    scheme: Scheme,
) -> io::Result<io::Result<(u32, Vec<u8>)>> {
    let host = wide(&config.address);
    // SAFETY: `session` is live and `host` is NUL-terminated.
    let connection = unsafe { WinHttpConnect(session.0, host.as_ptr(), config.port, 0) };
    let connection = Handle::new(connection).ok_or_else(io::Error::last_os_error)?;
    let verb = wide("GET");
    let path = wide(PATCH_CONFIG_PATH);
    let flags = if scheme == Scheme::Https {
        WINHTTP_FLAG_SECURE
    } else {
        0
    };
    // SAFETY: `connection` is live, the strings are NUL-terminated, null means the defaults.
    let request = unsafe {
        WinHttpOpenRequest(
            connection.0,
            verb.as_ptr(),
            path.as_ptr(),
            null(),
            null(),
            null(),
            flags,
        )
    };
    let request = Handle::new(request).ok_or_else(io::Error::last_os_error)?;
    // SAFETY: `request` is live; no extra headers and no body.
    let sent = unsafe { WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0) };
    // SAFETY: `request` is live and was sent.
    if sent == 0 || unsafe { WinHttpReceiveResponse(request.0, null_mut()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(status_code(&request).and_then(|status| read_body(&request).map(|body| (status, body))))
}

fn status_code(request: &Handle) -> io::Result<u32> {
    let mut status = 0u32;
    let mut len = size_of::<u32>() as u32;
    let level = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
    let buffer = (&raw mut status).cast();
    // SAFETY: `buffer` is a u32 of `len` bytes; the header name and index may be null.
    let found =
        unsafe { WinHttpQueryHeaders(request.0, level, null(), buffer, &mut len, null_mut()) };
    if found == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(status)
    }
}

fn read_body(request: &Handle) -> io::Result<Vec<u8>> {
    let mut body = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let mut read = 0u32;
        let buffer = chunk.as_mut_ptr().cast();
        // SAFETY: `buffer` holds `chunk.len()` writable bytes.
        let ok = unsafe { WinHttpReadData(request.0, buffer, chunk.len() as u32, &mut read) };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        if read == 0 || body.len() >= MAX_BODY_LEN {
            return Ok(body);
        }
        body.extend_from_slice(&chunk[..read as usize]);
    }
}

/// A WinHTTP handle, closed on drop.
struct Handle(*mut c_void);

impl Handle {
    fn new(raw: *mut c_void) -> Option<Self> {
        (!raw.is_null()).then_some(Self(raw))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is live and owned by this guard alone.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}
