//! Server key swap, signature check and SDK key swap.

use std::arch::naked_asm;
use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use detour::{RawDetour, static_detour};
use tracing::{debug, warn};

use super::KEYS;
use super::hooks::InstallError;
use super::il2cpp::{new_managed_string, warn_string_failure};
use crate::keys::SERVER_KEY_BLOB_LEN;
use crate::sites::{SIGN_CHECK_OK, ServerKeySite};

/// The client's `30 82` SEQUENCE header, then the blob: the built-in server key's length.
const SERVER_KEY_DER_LEN: u64 = SERVER_KEY_BLOB_LEN as u64 + 2;
const DER_HEADER_LEN: usize = 2;

pub(super) type SignCheckFn =
    unsafe extern "C" fn(*const u8, i32, *const u8, i32, *const u8, i32) -> u32;
pub(super) type SdkRsaEncryptFn =
    unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void) -> *mut c_void;

static_detour! {
    pub(super) static SignCheck:
        unsafe extern "C" fn(*const u8, i32, *const u8, i32, *const u8, i32) -> u32;
    pub(super) static SdkRsaEncrypt:
        unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void) -> *mut c_void;
}

/// Every GPR and the flags at the site.
///
/// Xmm0 to xmm5 are saved in the stub's frame, not exposed.
#[repr(C)]
pub(super) struct Registers {
    pub gpr: [u64; 16],
    pub rflags: u64,
}

/// The site's trampoline, set before the commit. Atomic, as the stub jumps through it bare.
static SERVER_KEY_TRAMPOLINE: AtomicUsize = AtomicUsize::new(0);
/// The resolved candidate's site, set before the commit, naming the registers to read.
static SERVER_KEY_SITE: OnceLock<ServerKeySite> = OnceLock::new();

/// Saves GPRs, flags and xmm0-5, calls `on_server_key` on an aligned stack, then resumes.
#[unsafe(naked)]
unsafe extern "C" fn server_key_stub() {
    naked_asm!(
        "pushfq",
        "push r15",
        "push r14",
        "push r13",
        "push r12",
        "push r11",
        "push r10",
        "push r9",
        "push r8",
        "push rdi",
        "push rsi",
        "push rbp",
        "push rsp",
        // `push rsp` stores rsp from before itself, 12 slots below the site's.
        "add qword ptr [rsp], 0x60",
        "push rbx",
        "push rdx",
        "push rcx",
        "push rax",
        "mov rbx, rsp",
        "sub rsp, 0x60",
        "movdqu [rsp], xmm0",
        "movdqu [rsp + 0x10], xmm1",
        "movdqu [rsp + 0x20], xmm2",
        "movdqu [rsp + 0x30], xmm3",
        "movdqu [rsp + 0x40], xmm4",
        "movdqu [rsp + 0x50], xmm5",
        "and rsp, -16",
        "sub rsp, 0x20",
        "mov rcx, rbx",
        "cld",
        "call {on_server_key}",
        "lea rsp, [rbx - 0x60]",
        "movdqu xmm0, [rsp]",
        "movdqu xmm1, [rsp + 0x10]",
        "movdqu xmm2, [rsp + 0x20]",
        "movdqu xmm3, [rsp + 0x30]",
        "movdqu xmm4, [rsp + 0x40]",
        "movdqu xmm5, [rsp + 0x50]",
        "mov rsp, rbx",
        "pop rax",
        "pop rcx",
        "pop rdx",
        "pop rbx",
        "add rsp, 8",
        "pop rbp",
        "pop rsi",
        "pop rdi",
        "pop r8",
        "pop r9",
        "pop r10",
        "pop r11",
        "pop r12",
        "pop r13",
        "pop r14",
        "pop r15",
        "popfq",
        "jmp qword ptr [rip + {trampoline}]",
        on_server_key = sym on_server_key,
        trampoline = sym SERVER_KEY_TRAMPOLINE,
    )
}

/// Runs on the game thread loading the key, after the client checked its own key's signature.
extern "C" fn on_server_key(registers: &mut Registers) {
    let Some(site) = SERVER_KEY_SITE.get() else {
        warn!("ServerKeyLoad: no site recorded, server key left alone");
        return;
    };

    if registers.gpr[site.len.index()] != SERVER_KEY_DER_LEN {
        return;
    }
    let Some(keys) = KEYS.get() else {
        return;
    };

    let body = registers.gpr[site.buffer.index()] as *mut u8;
    // SAFETY: the client allocated `SERVER_KEY_DER_LEN` bytes there, header first.
    unsafe {
        std::ptr::copy_nonoverlapping(
            keys.server.as_bytes().as_ptr(),
            body.add(DER_HEADER_LEN),
            SERVER_KEY_BLOB_LEN,
        )
    };
    debug!("ServerKeyLoad: server key swapped");
}

/// Leaked: the hooks live as long as the process, and dropping a `RawDetour` disables it.
///
/// # Safety
/// `address` must be the `ServerKeyLoad` site `scan` resolved for the candidate holding `site`.
pub(super) unsafe fn server_key_detour(
    address: usize,
    site: ServerKeySite,
) -> Result<&'static RawDetour, InstallError> {
    // SAFETY: the stub restores every register it touches and resumes in the trampoline.
    let detour = unsafe { RawDetour::new(address as *const (), server_key_stub as *const ()) }
        .map_err(InstallError::hook(address))?;
    SERVER_KEY_TRAMPOLINE.store(detour.trampoline() as usize, Ordering::Release);
    SERVER_KEY_SITE
        .set(site)
        .expect("install runs once, so the site is set once");

    Ok(Box::leak(Box::new(detour)))
}

/// Builds the `SignCheck` and `SdkRsaEncrypt` detours.
///
/// `hooks` enables them in its transaction.
///
/// # Safety
/// The targets must be the resolved `SignCheck` and `SdkRsaEncrypt` sites.
pub(super) unsafe fn initialize(
    sign_check: SignCheckFn,
    sdk_rsa_encrypt: SdkRsaEncryptFn,
) -> Result<(), InstallError> {
    let sign_check_detour = |_, _, _, _, _, _| {
        debug!("SignCheck: reported valid");
        SIGN_CHECK_OK
    };
    // SAFETY: the caller passes the `SignCheck` site, whose signature the alias spells out.
    unsafe { SignCheck.initialize(sign_check, sign_check_detour) }
        .map_err(InstallError::hook(sign_check as usize))?;

    let sdk_rsa_encrypt_detour = |public_key, content, method| {
        let Some(keys) = KEYS.get().filter(|keys| keys.use_sdk_rsa) else {
            // SAFETY: the caller's arguments, unchanged.
            return unsafe { SdkRsaEncrypt.call(public_key, content, method) };
        };
        let Some(key) = new_managed_string(&keys.sdk_xml) else {
            warn_string_failure("SdkRsaEncrypt");
            // SAFETY: the caller's arguments, unchanged.
            return unsafe { SdkRsaEncrypt.call(public_key, content, method) };
        };
        // SAFETY: the caller's arguments, with the key swapped for a managed string.
        unsafe { SdkRsaEncrypt.call(key, content, method) }
    };
    // SAFETY: the caller passes the `SdkRsaEncrypt` site, whose signature the alias spells out.
    unsafe { SdkRsaEncrypt.initialize(sdk_rsa_encrypt, sdk_rsa_encrypt_detour) }
        .map_err(InstallError::hook(sdk_rsa_encrypt as usize))?;

    Ok(())
}
