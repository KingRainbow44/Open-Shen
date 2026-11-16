//! Resolves every patch point, then enables every hook in one transaction.

use std::ffi::CStr;
use std::mem::transmute;

use detour::{Threads, Transaction};
use tracing::{info, warn};
use windows_sys::Win32::Foundation::FARPROC;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};

use super::{dns, wide, winhttp};
use crate::config::PatchConfig;
use crate::pe::{PeError, PeHeaders};
use crate::scan::{Resolution, ScanReport, SectionView};
use crate::sites::{Need, Section, Site};

/// The DOS, PE and section headers all sit in the image's first page.
const HEADER_PAGE_LEN: usize = 0x1000;

#[derive(Debug, thiserror::Error)]
pub(super) enum InstallError {
    #[error("{site:?}: {resolution:?}")]
    Site { site: Site, resolution: Resolution },
    #[error("export {0} not found")]
    Export(&'static str),
    #[error("detour at {addr:#x}: {source}")]
    Hook {
        addr: usize,
        #[source]
        source: detour::Error,
    },
    #[error("hook transaction: {0}")]
    Commit(#[source] detour::Error),
    #[error("pe headers: {0}")]
    Pe(#[from] PeError),
}

type RawExport = unsafe extern "system" fn() -> isize;

struct Exports {
    getaddrinfo: dns::GetAddrInfoFn,
    connect: winhttp::ConnectFn,
    open_request: winhttp::OpenRequestFn,
    close_handle: winhttp::CloseHandleFn,
}

/// Every failure is collected before anything is hooked, so the failure path names them all.
pub(super) fn install(config: &PatchConfig) -> Result<usize, Vec<InstallError>> {
    let mut failures = match scan_client() {
        Ok(report) => report_failures(&report),
        Err(e) => vec![InstallError::Pe(e)],
    };
    match find_exports(&mut failures) {
        Some(exports) if failures.is_empty() => enable(config, &exports).map_err(|e| vec![e]),
        _ => Err(failures),
    }
}

fn scan_client() -> Result<ScanReport, PeError> {
    // SAFETY: a null name is the process executable, mapped for the life of the process.
    let base = unsafe { GetModuleHandleW(std::ptr::null()) }
        .cast::<u8>()
        .cast_const();
    // SAFETY: the first page of a mapped image is readable.
    let header_page = unsafe { std::slice::from_raw_parts(base, HEADER_PAGE_LEN) };
    let headers = PeHeaders::parse(header_page)?;
    let view = |section: Section| -> Result<SectionView<'static>, PeError> {
        let header = headers.find(section)?;
        // SAFETY: the loader mapped `mapped_len` bytes of the section at its RVA.
        let bytes = unsafe {
            std::slice::from_raw_parts(
                base.add(header.virtual_address as usize),
                header.mapped_len(),
            )
        };
        Ok(SectionView {
            bytes,
            rva: header.virtual_address,
        })
    };
    Ok(ScanReport::scan(
        &view(Section::Text)?,
        &view(Section::Il2cpp)?,
    ))
}

fn report_failures(report: &ScanReport) -> Vec<InstallError> {
    for site in &report.sites {
        let signature = site.signature;
        match (&site.resolution, signature.need) {
            (Resolution::Found { rva, candidate }, _) => {
                info!("{:?}: {rva:#x} (candidate {candidate})", signature.site);
            }
            (resolution, Need::Optional) => {
                warn!(
                    "{:?}: {resolution:?}; optional, left unhooked",
                    signature.site
                );
            }
            (_, Need::Required) => {}
        }
    }
    report
        .failed_required()
        .map(|site| InstallError::Site {
            site: site.signature.site,
            resolution: site.resolution.clone(),
        })
        .collect()
}

fn find_exports(failures: &mut Vec<InstallError>) -> Option<Exports> {
    let mut export = |module: &str, name: &'static CStr| -> FARPROC {
        let module = wide(module);
        // SAFETY: the name is NUL-terminated; a loaded module stays loaded.
        let handle = unsafe { LoadLibraryW(module.as_ptr()) };
        // SAFETY: `handle` is null or loaded, and `name` is NUL-terminated.
        let address = (!handle.is_null())
            .then(|| unsafe { GetProcAddress(handle, name.as_ptr().cast()) })
            .flatten();
        if address.is_none() {
            failures.push(InstallError::Export(name.to_str().unwrap_or("?")));
        }
        address
    };
    let getaddrinfo = export("ws2_32.dll", c"getaddrinfo");
    let connect = export("winhttp.dll", c"WinHttpConnect");
    let open_request = export("winhttp.dll", c"WinHttpOpenRequest");
    let close_handle = export("winhttp.dll", c"WinHttpCloseHandle");
    let (getaddrinfo, connect, open_request, close_handle) =
        (getaddrinfo?, connect?, open_request?, close_handle?);
    // SAFETY: the address is `getaddrinfo`, whose signature the alias spells out.
    let getaddrinfo = unsafe { transmute::<RawExport, dns::GetAddrInfoFn>(getaddrinfo) };
    // SAFETY: the address is `WinHttpConnect`, whose signature the alias spells out.
    let connect = unsafe { transmute::<RawExport, winhttp::ConnectFn>(connect) };
    // SAFETY: the address is `WinHttpOpenRequest`, whose signature the alias spells out.
    let open_request = unsafe { transmute::<RawExport, winhttp::OpenRequestFn>(open_request) };
    // SAFETY: the address is `WinHttpCloseHandle`, whose signature the alias spells out.
    let close_handle = unsafe { transmute::<RawExport, winhttp::CloseHandleFn>(close_handle) };
    Some(Exports {
        getaddrinfo,
        connect,
        open_request,
        close_handle,
    })
}

fn enable(config: &PatchConfig, exports: &Exports) -> Result<usize, InstallError> {
    // SAFETY: the target is the `getaddrinfo` export `find_exports` looked up by name.
    unsafe { dns::initialize(exports.getaddrinfo) }
        .map_err(InstallError::hook(exports.getaddrinfo as usize))?;
    // SAFETY: the targets are the WinHTTP exports `find_exports` looked up by name.
    unsafe {
        winhttp::initialize(
            config,
            exports.connect,
            exports.open_request,
            exports.close_handle,
        )
    }?;
    let mut transaction = Transaction::new();
    transaction
        .enable(&dns::GetAddrInfo)
        .enable(&winhttp::Connect)
        .enable(&winhttp::OpenRequest)
        .enable(&winhttp::CloseHandle);
    // SAFETY: every other thread is suspended while the patches are written.
    unsafe { transaction.commit(Threads::All) }.map_err(InstallError::Commit)?;
    Ok(HOOK_COUNT)
}

impl InstallError {
    pub(super) fn hook(addr: usize) -> impl FnOnce(detour::Error) -> Self {
        move |source| Self::Hook { addr, source }
    }
}

const HOOK_COUNT: usize = 4;
