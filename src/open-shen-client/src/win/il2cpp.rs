//! Managed `System.String` reading, and allocation through the game's own `PtrToStringAnsi`.

use std::ffi::{CStr, c_void};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

use tracing::warn;

/// A `System.String`: `i32` length at +16, then UTF-16LE units at +20.
const LENGTH_OFFSET: usize = 16;
const CHARS_OFFSET: usize = 20;
/// No URL or key the hooks read comes near this. Longer is not a string we want.
const MAX_UNITS: usize = 8192;

/// `Marshal.PtrToStringAnsi(nint ptr)` as il2cpp compiles it: the trailing `MethodInfo*`.
type PtrToStringAnsiFn = unsafe extern "C" fn(*const u8, *const c_void) -> *mut c_void;

static PTR_TO_STRING_ANSI: OnceLock<usize> = OnceLock::new();
static STRING_FAILURES: AtomicU32 = AtomicU32::new(0);

/// Set once by `hooks` before any string hook is enabled.
pub(super) fn set_ptr_to_string_ansi(address: usize) {
    // Ignored: `install` runs once per process, so the cell is always empty here.
    let _ = PTR_TO_STRING_ANSI.set(address);
}

/// `None` for null, a negative length or more than `MAX_UNITS` units.
///
/// # Safety
/// `string` must be null or a live managed `System.String`.
pub(super) unsafe fn read_managed_string(string: *const c_void) -> Option<String> {
    if string.is_null() {
        return None;
    }

    let base = string.cast::<u8>();
    // SAFETY: a live `System.String` holds its length at +16.
    let length = unsafe { base.add(LENGTH_OFFSET).cast::<i32>().read_unaligned() };
    let length = usize::try_from(length)
        .ok()
        .filter(|&len| len <= MAX_UNITS)?;

    // SAFETY: the string's `length` UTF-16 units follow at +20.
    let units = unsafe { std::slice::from_raw_parts(base.add(CHARS_OFFSET).cast::<u16>(), length) };

    String::from_utf16(units).ok()
}

/// A string on the game's managed heap.
///
/// `None` before `hooks` resolved `PtrToStringAnsi`.
pub(super) fn new_managed_string(text: &CStr) -> Option<*mut c_void> {
    let address = *PTR_TO_STRING_ANSI.get()?;
    // SAFETY: `address` is the resolved `PtrToStringAnsi`, whose signature the alias spells out.
    let ptr_to_string_ansi = unsafe { std::mem::transmute::<usize, PtrToStringAnsiFn>(address) };
    // SAFETY: a NUL-terminated string; the method ignores its `MethodInfo*`, so null is fine.
    let string = unsafe { ptr_to_string_ansi(text.as_ptr().cast(), std::ptr::null()) };

    (!string.is_null()).then_some(string)
}

/// The hooks call their original unchanged after this, so one warning per power of two is enough.
pub(super) fn warn_string_failure(hook: &str) {
    let count = STRING_FAILURES.fetch_add(1, Ordering::Relaxed) + 1;
    if count == 1 || count.is_power_of_two() {
        warn!("{hook}: managed string unreadable or not allocated ({count} so far); unchanged");
    }
}
