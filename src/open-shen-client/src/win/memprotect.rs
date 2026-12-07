//! Undoes the protector's hook on `NtProtectVirtualMemory`, which detour needs to write code.

use std::ffi::{CStr, c_void};
use std::io;

use tracing::{debug, warn};
use windows_sys::Win32::System::Diagnostics::Debug::{FlushInstructionCache, WriteProcessMemory};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use super::wide;
use crate::syscall::{is_stub_head, protect_stub_head};

const STUB_HEAD_LEN: usize = 8;

/// A failure is logged and left for the hook transaction to report.
pub(super) fn restore() {
    if let Err(e) = rebuild_stub_head() {
        warn!("NtProtectVirtualMemory not restored: {e}");
    }
}

fn rebuild_stub_head() -> io::Result<()> {
    let ntdll_name = wide("ntdll.dll");
    // SAFETY: the name is NUL-terminated; ntdll is mapped in every process.
    let ntdll = unsafe { GetModuleHandleW(ntdll_name.as_ptr()) };

    let export = |name: &CStr| {
        // SAFETY: `ntdll` is a loaded module and `name` is NUL-terminated.
        unsafe { GetProcAddress(ntdll, name.as_ptr().cast()) }.map(|function| function as *const u8)
    };
    let missing = |name: &str| io::Error::new(io::ErrorKind::NotFound, format!("ntdll!{name}"));
    let target =
        export(c"NtProtectVirtualMemory").ok_or_else(|| missing("NtProtectVirtualMemory"))?;

    // SAFETY: an ntdll system call stub is longer than 8 readable bytes.
    let target_head = unsafe { target.cast::<[u8; STUB_HEAD_LEN]>().read() };
    if is_stub_head(target_head) {
        debug!("NtProtectVirtualMemory is not hooked: {target_head:02x?}");
        return Ok(());
    }

    // Wine numbers its system calls as Windows does, so the neighbour is the same under Proton.
    let neighbour_name = c"NtQuerySection";
    let neighbour = export(neighbour_name).ok_or_else(|| missing("NtQuerySection"))?;
    // SAFETY: as for the target, an ntdll stub has 8 readable bytes.
    let neighbour_head = unsafe { neighbour.cast::<[u8; STUB_HEAD_LEN]>().read() };
    let head = protect_stub_head(neighbour_head).ok_or_else(|| {
        let reason = format!("{neighbour_name:?} starts {neighbour_head:02x?}, not a stub");
        io::Error::new(io::ErrorKind::InvalidData, reason)
    })?;

    // SAFETY: the pseudo handle of this process needs no closing.
    let process = unsafe { GetCurrentProcess() };
    let mut written = 0;
    let target = target.cast::<c_void>();

    // SAFETY: `target` starts a stub of at least 8 bytes; WriteProcessMemory unprotects it.
    let ok = unsafe {
        WriteProcessMemory(
            process,
            target,
            head.as_ptr().cast(),
            head.len(),
            &mut written,
        )
    };
    if ok == 0 || written != head.len() {
        return Err(io::Error::last_os_error());
    }

    // SAFETY: flushing a range of this process's own code.
    unsafe { FlushInstructionCache(process, target, head.len()) };
    debug!("NtProtectVirtualMemory head {target_head:02x?} rebuilt from {neighbour_name:?}");

    Ok(())
}
