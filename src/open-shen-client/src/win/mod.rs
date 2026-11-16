//! `DllMain` and the init sequence; nothing here runs under the loader lock.

mod dns;
mod fetch;
mod hooks;
mod log;
mod memprotect;
mod winhttp;

use std::ffi::c_void;
use std::path::Path;
use std::{env, fs, thread};

use tracing::{error, info};
use windows_sys::Win32::Foundation::{HINSTANCE, TRUE};
use windows_sys::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use windows_sys::Win32::System::Threading::ExitProcess;
use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
use windows_sys::core::BOOL;

use crate::config::PatchConfig;
use crate::keys::fingerprint;

use self::hooks::InstallError;

/// The client calls this as it loads the DLL in place of its own `Astrolabe.dll`.
///
/// # Safety
/// Called by the Windows loader only.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(_module: HINSTANCE, reason: u32, _: *mut c_void) -> BOOL {
    if reason != DLL_PROCESS_ATTACH {
        return TRUE;
    }
    // Failing the load beats letting an unpatched client reach an official server.
    BOOL::from(
        thread::Builder::new()
            .name("open-shen-patch".into())
            .spawn(init)
            .is_ok(),
    )
}

fn init() {
    let game_dir = env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    let config_text = fs::read_to_string(game_dir.join("config.toml")).ok();
    let (mut config, config_error) = PatchConfig::load(config_text.as_deref());
    let args: Vec<String> = env::args_os()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let args_error = config.apply_args(&args).err();

    let log_path = log::init(&game_dir, config.console);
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

    let keys = fetch::fetch(&config);
    info!(
        "keys: {:?}, server key {}",
        keys.source,
        fingerprint(&keys.server)
    );

    memprotect::restore();

    match hooks::install(&config) {
        Ok(count) => info!("patched: {count} hooks"),
        Err(failures) => fail(&failures, &log_path),
    }
}

/// Nothing is hooked yet when this runs: the transaction is the last step of `install`.
fn fail(failures: &[InstallError], log_path: &Path) -> ! {
    for failure in failures {
        error!("{failure}: this client build is not supported by the patch");
    }
    let listed: Vec<String> = failures.iter().map(ToString::to_string).collect();
    let text = format!(
        "This client build is not supported by the patch.\n\n{}\n\nLog: {}",
        listed.join("\n"),
        log_path.display()
    );
    let text = wide(&text);
    let caption = wide("Open Shen");
    // SAFETY: both strings are NUL-terminated UTF-16 that outlive the call.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            caption.as_ptr(),
            MB_OK | MB_ICONERROR,
        )
    };
    // SAFETY: ends the process; no hook is installed, so the game's state needs no undoing.
    unsafe { ExitProcess(1) }
}

/// NUL-terminated UTF-16 for the `W` APIs.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
