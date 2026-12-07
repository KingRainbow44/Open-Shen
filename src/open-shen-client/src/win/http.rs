//! `WebRequestUtils.MakeInitialUrl` and `Browser.LoadURL` rewritten onto the origin.

use std::ffi::{CString, c_void};

use detour::static_detour;
use tracing::debug;

use super::hooks::InstallError;
use super::il2cpp::{new_managed_string, read_managed_string, warn_string_failure};
use crate::redirect::{Rewrite, rewrite_url};

pub(super) type MakeInitialUrlFn =
    unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void) -> *mut c_void;
pub(super) type BrowserLoadUrlFn =
    unsafe extern "C" fn(*mut c_void, *mut c_void, u8, *const c_void);

static_detour! {
    pub(super) static MakeInitialUrl:
        unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void) -> *mut c_void;
    pub(super) static BrowserLoadUrl: unsafe extern "C" fn(*mut c_void, *mut c_void, u8, *const c_void);
}

/// Builds `MakeInitialUrl`'s detour.
///
/// `hooks` enables it in its transaction.
///
/// # Safety
/// `target` must be the resolved `MakeInitialUrl` site.
pub(super) unsafe fn initialize_make_initial_url(
    origin: String,
    target: MakeInitialUrlFn,
) -> Result<(), InstallError> {
    let detour = move |url: *mut c_void, local_url, method| {
        let url = rewritten(&origin, url, "MakeInitialUrl").unwrap_or(url);
        // SAFETY: the caller's arguments, with the URL possibly swapped for a managed string.
        unsafe { MakeInitialUrl.call(url, local_url, method) }
    };
    // SAFETY: the caller passes `MakeInitialUrl`, whose signature the alias spells out.
    unsafe { MakeInitialUrl.initialize(target, detour) }
        .map_err(InstallError::hook(target as usize))?;

    Ok(())
}

/// Builds `Browser.LoadURL`'s detour.
///
/// `hooks` enables it only when the site was found.
///
/// # Safety
/// `target` must be the resolved `BrowserLoadUrl` site.
pub(super) unsafe fn initialize_browser_load_url(
    origin: String,
    target: BrowserLoadUrlFn,
) -> Result<(), InstallError> {
    let detour = move |browser, url: *mut c_void, force, method| {
        let url = rewritten(&origin, url, "BrowserLoadUrl").unwrap_or(url);
        // SAFETY: the caller's arguments, with the URL possibly swapped for a managed string.
        unsafe { BrowserLoadUrl.call(browser, url, force, method) }
    };
    // SAFETY: the caller passes `Browser.LoadURL`, whose signature the alias spells out.
    unsafe { BrowserLoadUrl.initialize(target, detour) }
        .map_err(InstallError::hook(target as usize))?;

    Ok(())
}

/// The new managed URL, or `None` to pass the caller's own.
fn rewritten(origin: &str, url: *mut c_void, hook: &str) -> Option<*mut c_void> {
    // SAFETY: the hooked methods take a managed `System.String` URL, possibly null.
    let Some(text) = (unsafe { read_managed_string(url) }) else {
        if !url.is_null() {
            warn_string_failure(hook);
        }
        return None;
    };

    let Rewrite::Replace(new_url) = rewrite_url(origin, &text) else {
        return None;
    };

    let Some(managed) = CString::new(new_url.as_str())
        .ok()
        .and_then(|new_url| new_managed_string(&new_url))
    else {
        warn_string_failure(hook);
        return None;
    };

    // The query carries tokens, so only scheme, host and path reach the log.
    debug!(
        "{hook}: {} -> {}",
        without_query(&text),
        without_query(&new_url)
    );

    Some(managed)
}

fn without_query(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or(url)
}
