//! `DllMain` and the init sequence, where nothing runs under the loader lock.

mod dns;
mod fetch;
mod hooks;
mod http;
mod il2cpp;
mod log;
mod memprotect;
mod security;
mod winhttp;

use std::ffi::c_void;
use std::path::Path;
use std::ptr::null_mut;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;
use std::{env, fs, iter, panic, thread};

use tracing::{error, info, warn};
use windows_sys::Win32::Foundation::{
    CloseHandle, HINSTANCE, INVALID_HANDLE_VALUE, LPARAM, LRESULT, TRUE, WPARAM,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use windows_sys::Win32::System::Threading::{
    ExitProcess, GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId, OpenThread,
    SuspendThread, THREAD_SUSPEND_RESUME, TerminateProcess,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, HCBT_ACTIVATE, MB_ICONERROR, MB_OK, MessageBoxW, SetWindowsHookExW, WH_CBT,
};
use windows_sys::core::BOOL;

use crate::config::PatchConfig;
use crate::keys::{PatchKeys, embedded, fingerprint};

use self::hooks::InstallError;

/// Set once in `init` before any hook exists. The hooks read it.
static KEYS: OnceLock<PatchKeys> = OnceLock::new();

/// Set by the CBT hook as the failure box activates. The watchdog stands down on it.
static BOX_SHOWN: AtomicBool = AtomicBool::new(false);
/// The watchdog's thread id once it runs, 0 before.
static WATCHDOG: AtomicU32 = AtomicU32::new(0);

/// A suspended thread holding the heap or loader lock can stop the box from ever appearing.
const BOX_GRACE: Duration = Duration::from_secs(5);
const WATCHDOG_START: Duration = Duration::from_secs(1);
const POLL: Duration = Duration::from_millis(50);
const SUSPEND_PASSES: usize = 8;
/// Room for every thread id, so the list does not grow once threads are suspended.
const THREAD_ID_CAPACITY: usize = 1024;

// The `Astrolabe.dll` forwarders from `build.rs`, as `#pragma comment(linker)` emits them.
core::arch::global_asm!(include_str!(concat!(
    env!("OUT_DIR"),
    "/astrolabe_forwarders.s"
)));

/// The client calls this as it loads the DLL in place of its own `Astrolabe.dll`.
///
/// # Safety
/// Called by the Windows loader only.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(_module: HINSTANCE, reason: u32, _: *mut c_void) -> BOOL {
    if reason != DLL_PROCESS_ATTACH {
        return TRUE;
    }
    // FALSE fails the game's `Astrolabe.dll` load; without the thread it runs unpatched.
    let _ = thread::Builder::new()
        .name("open-shen-patch".into())
        .spawn(run);

    TRUE
}

/// A panic in `init` would end only this thread and leave the game running unpatched.
fn run() {
    panic::set_hook(Box::new(|info| error!("{info}")));
    let game_dir = env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .unwrap_or_default();

    if panic::catch_unwind(|| init(&game_dir)).is_err() {
        exit_with_message("The patch failed to start.", &log::path(&game_dir));
    }
}

fn init(game_dir: &Path) {
    let config_text = fs::read_to_string(game_dir.join("config.toml")).ok();
    let (mut config, config_error) = PatchConfig::load(config_text.as_deref());
    let args: Vec<String> = env::args_os()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let args_error = config.apply_args(&args).err();

    let log_path = log::init(game_dir, config.console);
    let origin = config.origin();

    info!(
        "open-shen-client {} patching onto {}",
        env!("CARGO_PKG_VERSION"),
        origin.url()
    );
    if let Some(e) = config_error {
        error!("{e}; using the defaults");
    }
    if let Some(e) = args_error {
        error!("command line: {e}; ignoring the rest of the overrides");
    }

    let keys = match fetch::fetch(&config) {
        Ok(keys) => keys,
        Err(e) if config.require_fetched_keys => {
            error!("{e}; `require_fetched_keys` is on, so the client stops");
            exit_with_message(
                &format!("The server's keys could not be fetched.\n\n{e}"),
                &log_path,
            );
        }
        Err(e) => {
            warn!("{e}; using the embedded keys");
            embedded()
        }
    };

    info!(
        "keys: {:?}, server key {}",
        keys.source,
        fingerprint(&keys.server)
    );

    // Ignored: `init` runs once per process, so the cell is always empty here.
    let _ = KEYS.set(keys);

    memprotect::restore();

    match hooks::install(&config) {
        Ok(count) => info!("patched: {count} hooks"),
        Err(failures) => fail(&failures, &log_path),
    }
}

/// Nothing is hooked yet when this runs: the transaction is the last step of `install`.
fn fail(failures: &[InstallError], log_path: &Path) -> ! {
    for failure in failures {
        let cause = std::error::Error::source(failure)
            .and_then(std::error::Error::source)
            .map(|os| format!(" ({os})"))
            .unwrap_or_default();
        error!("{failure}{cause}: this client build is not supported by the patch");
    }

    let listed: Vec<String> = failures.iter().map(ToString::to_string).collect();
    let message = format!(
        "This client build is not supported by the patch.\n\n{}",
        listed.join("\n")
    );
    exit_with_message(&message, log_path)
}

/// The game's threads are suspended first, so it never reaches a server unpatched meanwhile.
fn exit_with_message(message: &str, log_path: &Path) -> ! {
    let text = wide(&format!("{message}\n\nLog: {}", log_path.display()));
    let caption = wide("Open Shen");

    // SAFETY: no arguments, cannot fail.
    let this_thread = unsafe { GetCurrentThreadId() };
    // SAFETY: a hook on this thread only, and `on_cbt` lives as long as the process.
    let hook = unsafe { SetWindowsHookExW(WH_CBT, Some(on_cbt), null_mut(), this_thread) };

    // Without the hook the watchdog could not see the box and would end the process under it.
    let watchdog = if hook.is_null() {
        None
    } else {
        start_watchdog()
    };

    suspend_other_threads(iter::once(this_thread).chain(watchdog));

    // SAFETY: both strings are NUL-terminated UTF-16 that outlive the call.
    unsafe {
        MessageBoxW(
            null_mut(),
            text.as_ptr(),
            caption.as_ptr(),
            MB_OK | MB_ICONERROR,
        )
    };

    terminate()
}

extern "system" fn on_cbt(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HCBT_ACTIVATE as i32 {
        BOX_SHOWN.store(true, Ordering::Release);
    }

    // SAFETY: the arguments this hook was called with; the hook handle is ignored.
    unsafe { CallNextHookEx(null_mut(), code, wparam, lparam) }
}

/// Its thread id once it runs, so it is spared.
///
/// `None` leaves the failure path unwatched.
fn start_watchdog() -> Option<u32> {
    thread::Builder::new()
        .name("open-shen-patch-watchdog".into())
        .spawn(watchdog)
        .ok()?;
    for _ in 0..WATCHDOG_START.as_millis() / POLL.as_millis() {
        match WATCHDOG.load(Ordering::Acquire) {
            0 => thread::sleep(POLL),
            id => return Some(id),
        }
    }

    None
}

/// Runs while every other thread is suspended: atomics and `Sleep` only, no heap, no loader.
fn watchdog() {
    // SAFETY: no arguments, cannot fail.
    let id = unsafe { GetCurrentThreadId() };
    WATCHDOG.store(id, Ordering::Release);

    for _ in 0..BOX_GRACE.as_millis() / POLL.as_millis() {
        thread::sleep(POLL);
        if BOX_SHOWN.load(Ordering::Acquire) {
            return;
        }
    }

    terminate()
}

fn terminate() -> ! {
    // SAFETY: no arguments, cannot fail.
    let process = unsafe { GetCurrentProcess() };
    // Not `ExitProcess` first: its DLL detach code could wait on a lock a suspended thread holds.
    // SAFETY: ends this process; nothing on this thread needs unwinding first.
    unsafe { TerminateProcess(process, 1) };
    // SAFETY: reached only if `TerminateProcess` failed; it may hang, but never re-enters.
    unsafe { ExitProcess(1) }
}

/// Best effort: a thread that cannot be opened or suspended keeps running.
fn suspend_other_threads(spared: impl IntoIterator<Item = u32>) {
    let mut seen = Vec::with_capacity(THREAD_ID_CAPACITY);
    seen.extend(spared);

    // A thread not yet suspended can start another after the snapshot, so look again.
    for _ in 0..SUSPEND_PASSES {
        let before = seen.len();
        suspend_unseen(&mut seen);
        if seen.len() == before {
            return;
        }
    }
}

/// Suspends every thread of this process missing from `seen`, and adds it there.
fn suspend_unseen(seen: &mut Vec<u32>) {
    // SAFETY: plain snapshot request; the handle is checked before use.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return;
    }

    // SAFETY: no arguments, cannot fail.
    let process = unsafe { GetCurrentProcessId() };
    let mut entry = THREADENTRY32 {
        dwSize: size_of::<THREADENTRY32>() as u32,
        ..Default::default()
    };
    // SAFETY: `snapshot` is live and `entry.dwSize` is set.
    let mut more = unsafe { Thread32First(snapshot, &mut entry) } != 0;

    while more {
        if entry.th32OwnerProcessID == process && !seen.contains(&entry.th32ThreadID) {
            seen.push(entry.th32ThreadID);
            // SAFETY: a thread id from the snapshot; a null handle is checked.
            let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) };
            if !thread.is_null() {
                // SAFETY: `thread` is a live handle opened with suspend access.
                unsafe { SuspendThread(thread) };
                // SAFETY: `thread` is live and owned here.
                unsafe { CloseHandle(thread) };
            }
        }
        // SAFETY: `snapshot` is live and `entry` was filled by the previous call.
        more = unsafe { Thread32Next(snapshot, &mut entry) } != 0;
    }

    // SAFETY: `snapshot` is live and owned here.
    unsafe { CloseHandle(snapshot) };
}

/// NUL-terminated UTF-16 for the `W` APIs.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
