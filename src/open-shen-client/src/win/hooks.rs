//! Resolves every patch point, then enables every hook in one transaction.

use std::ffi::CStr;
use std::mem::transmute;

use detour::{Threads, Transaction};
use tracing::{info, warn};
use windows_sys::Win32::Foundation::FARPROC;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};

use super::{dns, http, il2cpp, security, wide, winhttp};
use crate::config::PatchConfig;
use crate::pe::{PeError, PeHeaders};
use crate::scan::{Resolution, ScanReport, SectionView};
use crate::sites::{Hook, Need, Section, ServerKeySite, Site};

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

/// The client's sites as addresses.
///
/// Built only once every Required site resolved.
struct Sites<'a> {
    base: usize,
    report: &'a ScanReport,
}

/// Every failure is collected before anything is hooked, so the failure path names them all.
pub(super) fn install(config: &PatchConfig) -> Result<usize, Vec<InstallError>> {
    let (scanned, mut failures) = match scan_client() {
        Ok((base, report)) => {
            let failures = report_failures(&report);
            (Some((base, report)), failures)
        }
        Err(e) => (None, vec![InstallError::Pe(e)]),
    };

    match (find_exports(&mut failures), scanned) {
        (Some(exports), Some((base, report))) if failures.is_empty() => {
            let sites = Sites { base, report: &report };
            enable(config, &sites, &exports).map_err(|e| vec![e])
        }
        _ => Err(failures),
    }
}

fn scan_client() -> Result<(usize, ScanReport), PeError> {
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
        Ok(SectionView { bytes, rva: header.virtual_address })
    };

    let report = ScanReport::scan(&view(Section::Text)?, &view(Section::Il2cpp)?);

    Ok((base as usize, report))
}

impl Sites<'_> {
    fn address(&self, site: Site) -> Option<usize> {
        self.report
            .sites
            .iter()
            .find_map(|report| match report.resolution {
                Resolution::Found { rva, .. } if report.signature.site == site => {
                    Some(self.base + rva as usize)
                }
                _ => None,
            })
    }

    fn required(&self, site: Site) -> usize {
        self.address(site)
            .expect("install checked every Required site")
    }

    /// The site's address with the registers its own candidate names.
    fn server_key(&self) -> (usize, ServerKeySite) {
        let report = self
            .report
            .sites
            .iter()
            .find(|report| report.signature.site == Site::ServerKeyLoad)
            .expect("SIGNATURES lists ServerKeyLoad");
        let Resolution::Found { rva, candidate } = report.resolution else {
            unreachable!("install checked every Required site");
        };
        let Hook::ServerKey(site) = report.signature.candidates[candidate].hook else {
            unreachable!("a unit test keeps every ServerKeyLoad candidate inside the routine");
        };

        (self.base + rva as usize, site)
    }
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

    Some(Exports { getaddrinfo, connect, open_request, close_handle })
}

fn enable(
    config: &PatchConfig,
    sites: &Sites<'_>,
    exports: &Exports,
) -> Result<usize, InstallError> {
    il2cpp::set_ptr_to_string_ansi(sites.required(Site::PtrToStringAnsi));
    let (server_key_address, server_key_site) = sites.server_key();
    // SAFETY: the address is the `ServerKeyLoad` site `scan` resolved for that candidate.
    let server_key = unsafe { security::server_key_detour(server_key_address, server_key_site) }?;
    // SAFETY: the address is the `SignCheck` site, whose signature the alias spells out.
    let sign_check =
        unsafe { transmute::<usize, security::SignCheckFn>(sites.required(Site::SignCheck)) };
    // SAFETY: the address is the `SdkRsaEncrypt` site, whose signature the alias spells out.
    let sdk_rsa_encrypt = unsafe {
        transmute::<usize, security::SdkRsaEncryptFn>(sites.required(Site::SdkRsaEncrypt))
    };
    // SAFETY: both targets were resolved for the sites `initialize` expects.
    unsafe { security::initialize(sign_check, sdk_rsa_encrypt) }?;

    let origin = config.origin().url();
    // SAFETY: the address is the `MakeInitialUrl` site, whose signature the alias spells out.
    let make_initial_url =
        unsafe { transmute::<usize, http::MakeInitialUrlFn>(sites.required(Site::MakeInitialUrl)) };
    // SAFETY: the target is the `MakeInitialUrl` site.
    unsafe { http::initialize_make_initial_url(origin.clone(), make_initial_url) }?;

    let browser_load_url = sites.address(Site::BrowserLoadUrl);
    if let Some(address) = browser_load_url {
        // SAFETY: the address is the `BrowserLoadUrl` site, whose signature the alias spells out.
        let target = unsafe { transmute::<usize, http::BrowserLoadUrlFn>(address) };
        // SAFETY: the target is the `BrowserLoadUrl` site.
        unsafe { http::initialize_browser_load_url(origin, target) }?;
    }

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
        .enable(server_key)
        .enable(&security::SignCheck)
        .enable(&security::SdkRsaEncrypt)
        .enable(&http::MakeInitialUrl)
        .enable(&dns::GetAddrInfo)
        .enable(&winhttp::Connect)
        .enable(&winhttp::OpenRequest)
        .enable(&winhttp::CloseHandle);

    let mut count = REQUIRED_HOOK_COUNT;
    if browser_load_url.is_some() {
        transaction.enable(&http::BrowserLoadUrl);
        count += 1;
    }

    // SAFETY: every other thread is suspended while the patches are written.
    unsafe { transaction.commit(Threads::All) }.map_err(InstallError::Commit)?;

    Ok(count)
}

impl InstallError {
    pub(super) fn hook(addr: usize) -> impl FnOnce(detour::Error) -> Self {
        move |source| Self::Hook { addr, source }
    }
}

const REQUIRED_HOOK_COUNT: usize = 8;
