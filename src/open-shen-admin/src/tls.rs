use std::fs;
use std::io::{self, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use rustls_pki_types::pem::PemObject;
use rustls_pki_types::{CertificateDer, ServerName};
use sha2::{Digest, Sha256};
use tonic::transport::{Identity, ServerTlsConfig};
use tracing::{info, warn};

use crate::AdminServerError;
use crate::config::AdminTlsConfig;

const CERT_FILE: &str = "cert.pem";
const KEY_FILE: &str = "key.pem";
const GENERATED_VALID_DAYS: i64 = 3653;
const STALE_STAGING: std::time::Duration = std::time::Duration::from_secs(60);

/// Bearer tokens never cross a network in clear: only a loopback listen may go without TLS.
pub fn check_listen(
    listen: SocketAddr,
    tls: Option<&AdminTlsConfig>,
) -> Result<(), AdminServerError> {
    if tls.is_some() || listen.ip().is_loopback() {
        return Ok(());
    }

    Err(AdminServerError::Config(format!(
        "admin.listen {listen} is not a loopback address, so [admin.tls] is required"
    )))
}

/// Loads `cert.pem` and `key.pem` from the dir, generating both when neither exists.
pub fn server_tls(config: &AdminTlsConfig) -> Result<ServerTlsConfig, AdminServerError> {
    let dir = &config.dir;
    let (cert_path, key_path) = (dir.join(CERT_FILE), dir.join(KEY_FILE));

    let mut generated = None;
    if !cert_path.exists() && !key_path.exists() {
        generated = generate(dir, &config.names)?;
    }

    if cert_path.exists() && !key_path.exists() {
        finish_pair(dir, &cert_path, &key_path).map_err(|error| {
            AdminServerError::Config(format!("finishing the pair in {}: {error}", dir.display()))
        })?;
    }

    if !cert_path.exists() || !key_path.exists() {
        return Err(AdminServerError::Config(format!(
            "{} holds only one of {CERT_FILE} and {KEY_FILE}",
            dir.display()
        )));
    }

    sweep_stale_staging(dir);

    match generated {
        Some(fingerprint) => info!(
            "generated the admin certificate in {}, sha256 {fingerprint}",
            dir.display()
        ),
        None => info!("admin certificate from {}", dir.display()),
    }

    let read = |path: &Path| {
        fs::read(path).map_err(|error| {
            AdminServerError::Config(format!("reading {}: {error}", path.display()))
        })
    };
    let cert_pem = read(&cert_path)?;
    let missing = uncovered_names(&cert_pem, &config.names);
    if !missing.is_empty() {
        warn!(
            "the admin certificate in {} is not valid for {}; regenerate it or add the names",
            dir.display(),
            missing.join(", ")
        );
    }
    let identity = Identity::from_pem(cert_pem, read(&key_path)?);

    Ok(ServerTlsConfig::new().identity(identity))
}

/// Writes a self-signed P-256 certificate and key for `names` into `dir`.
///
/// Returns the certificate's SHA-256 fingerprint as colon-separated hex.
/// `None` when another process wrote the pair first.
fn generate(dir: &Path, names: &[String]) -> Result<Option<String>, AdminServerError> {
    let failed = |error: rcgen::Error| AdminServerError::Config(format!("certificate: {error}"));

    let mut params = rcgen::CertificateParams::new(names.to_vec()).map_err(failed)?;
    params.not_before = time::OffsetDateTime::now_utc();
    params.not_after = params.not_before + time::Duration::days(GENERATED_VALID_DAYS);

    let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).map_err(failed)?;
    let cert = params.self_signed(&key).map_err(failed)?;

    let written = fs::create_dir_all(dir)
        .and_then(|()| write_pair(dir, key.serialize_pem().as_bytes(), cert.pem().as_bytes()));
    match written {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Ok(None),
        Err(error) => {
            return Err(AdminServerError::Config(format!(
                "writing to {}: {error}",
                dir.display()
            )));
        }
    }

    let digest = Sha256::digest(cert.der());
    let hex: Vec<String> = digest.iter().map(|byte| format!("{byte:02X}")).collect();

    Ok(Some(hex.join(":")))
}

/// Hard-linked into place, so an existing file fails with `AlreadyExists` and is never replaced.
fn write_pair(dir: &Path, key: &[u8], cert: &[u8]) -> io::Result<()> {
    let [key_temp, cert_temp] = staged(dir, cert);
    let (key_path, cert_path) = (dir.join(KEY_FILE), dir.join(CERT_FILE));

    let placed = write_private(&key_temp, key)
        .and_then(|()| write_synced(&cert_temp, cert))
        .and_then(|()| sync_dir(dir))
        .and_then(|()| fs::hard_link(&cert_temp, &cert_path))
        .and_then(|()| match fs::hard_link(&key_temp, &key_path) {
            // A loading admin may have finished this pair from our staged key first.
            Err(_) if fs::read(&key_path).is_ok_and(|placed| placed == key) => Ok(()),
            Err(error) => {
                let _ = fs::remove_file(&cert_path);
                Err(error)
            }
            Ok(()) => Ok(()),
        })
        .and_then(|()| sync_dir(dir));

    for temp in [&key_temp, &cert_temp] {
        let _ = fs::remove_file(temp);
    }

    placed
}

/// Places the staged key of a run killed between linking `cert.pem` and `key.pem`.
fn finish_pair(dir: &Path, cert_path: &Path, key_path: &Path) -> io::Result<()> {
    let [key_temp, cert_temp] = staged(dir, &fs::read(cert_path)?);
    if !key_temp.exists() {
        return Ok(());
    }

    match fs::hard_link(&key_temp, key_path) {
        // The writer may have placed it and dropped its staged copy since we looked.
        Err(error) if !key_path.exists() => return Err(error),
        _ => {}
    }

    for temp in [&key_temp, &cert_temp] {
        let _ = fs::remove_file(temp);
    }

    Ok(())
}

/// The configured names the certificate in `cert_pem` is not valid for.
fn uncovered_names(cert_pem: &[u8], names: &[String]) -> Vec<String> {
    // A pair we can't parse fails at the TLS load, with a better error.
    let Ok(der) = CertificateDer::from_pem_slice(cert_pem) else {
        return Vec::new();
    };
    let Ok(cert) = webpki::EndEntityCert::try_from(&der) else {
        return Vec::new();
    };

    names
        .iter()
        .filter(|name| {
            ServerName::try_from(name.as_str()).map_or(true, |name| {
                cert.verify_is_valid_for_subject_name(&name).is_err()
            })
        })
        .cloned()
        .collect()
}

/// Deletes staged key and cert files older than `STALE_STAGING`, left by a run that died.
fn sweep_stale_staging(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let staged = name.ends_with(".new")
            && [KEY_FILE, CERT_FILE]
                .iter()
                .any(|file| name.starts_with(&format!(".{file}.")));
        let stale = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age > STALE_STAGING);

        if staged && stale {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// The key and cert temp names, unique to the cert so concurrent runs never share one.
fn staged(dir: &Path, cert: &[u8]) -> [PathBuf; 2] {
    let digest = Sha256::digest(cert);
    let run: String = digest[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();

    [KEY_FILE, CERT_FILE].map(|name| dir.join(format!(".{name}.{run}.new")))
}

/// Created with mode 0600, so the key is never readable by others even for a moment.
fn write_private(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);

    let mut file = options.open(path)?;
    file.write_all(contents)?;
    file.sync_all()
}

/// Flushed to disk before it can be linked, so a power cut never leaves an empty file placed.
fn write_synced(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut file = fs::File::create(path)?;
    file.write_all(contents)?;
    file.sync_all()
}

#[cfg(unix)]
fn sync_dir(dir: &Path) -> io::Result<()> {
    fs::File::open(dir)?.sync_all()
}

#[cfg(not(unix))]
fn sync_dir(_dir: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh directory under the system temp dir, removed on drop.
    struct ScratchDir(PathBuf);

    impl ScratchDir {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("open-shen-admin-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn config(&self) -> AdminTlsConfig {
            AdminTlsConfig {
                dir: self.0.clone(),
                names: vec!["localhost".to_owned(), "admin".to_owned()],
            }
        }
    }

    impl Drop for ScratchDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn pem_body(pem: &str) -> Vec<u8> {
        use base64::Engine;

        let body: String = pem
            .lines()
            .filter(|line| !line.starts_with("-----"))
            .collect();
        base64::engine::general_purpose::STANDARD
            .decode(body)
            .unwrap()
    }

    fn is_config_error(result: Result<impl Sized, AdminServerError>) -> bool {
        matches!(result, Err(AdminServerError::Config(_)))
    }

    #[test]
    fn a_non_loopback_listen_without_tls_fails_startup() {
        let open = "0.0.0.0:22400".parse().unwrap();
        assert!(is_config_error(check_listen(open, None)));
        let scratch = ScratchDir::new("listen");
        assert!(check_listen(open, Some(&scratch.config())).is_ok());
    }

    #[test]
    fn a_loopback_listen_may_be_plaintext() {
        for listen in ["127.0.0.1:22400", "[::1]:22400"] {
            assert!(
                check_listen(listen.parse().unwrap(), None).is_ok(),
                "{listen}"
            );
        }
    }

    #[test]
    fn an_empty_dir_gets_a_generated_pair_with_the_names() {
        let scratch = ScratchDir::new("generate");

        server_tls(&scratch.config()).unwrap();

        let cert = fs::read_to_string(scratch.0.join(CERT_FILE)).unwrap();
        let key = fs::read_to_string(scratch.0.join(KEY_FILE)).unwrap();
        assert!(cert.starts_with("-----BEGIN CERTIFICATE-----"));
        assert!(key.contains("PRIVATE KEY-----"));
        let der = pem_body(&cert);
        for name in ["localhost", "admin"] {
            let named = der
                .windows(name.len())
                .any(|bytes| bytes == name.as_bytes());
            assert!(named, "the certificate does not name {name}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_generated_key_file_is_mode_0600() {
        use std::os::unix::fs::PermissionsExt;

        let scratch = ScratchDir::new("mode");

        server_tls(&scratch.config()).unwrap();

        let mode = fs::metadata(scratch.0.join(KEY_FILE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn a_dir_with_only_one_of_the_two_files_fails_startup() {
        for present in [CERT_FILE, KEY_FILE] {
            let scratch = ScratchDir::new(&format!("only-{present}"));
            fs::write(scratch.0.join(present), "pem").unwrap();

            assert!(is_config_error(server_tls(&scratch.config())), "{present}");
        }
    }

    #[test]
    fn a_key_placed_mid_write_is_never_overwritten() {
        let scratch = ScratchDir::new("raced");
        fs::write(scratch.0.join(KEY_FILE), "theirs").unwrap();

        let written = write_pair(&scratch.0, b"key", b"cert");

        assert_eq!(written.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(scratch.0.join(KEY_FILE)).unwrap(), b"theirs");
        let left: Vec<_> = fs::read_dir(&scratch.0)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(left, [KEY_FILE]);
    }

    #[test]
    fn a_pair_placed_by_another_run_first_is_kept() {
        let scratch = ScratchDir::new("lost");
        fs::write(scratch.0.join(CERT_FILE), "theirs").unwrap();

        let generated = generate(&scratch.0, &scratch.config().names).unwrap();

        assert_eq!(generated, None);
        assert_eq!(fs::read(scratch.0.join(CERT_FILE)).unwrap(), b"theirs");
        assert!(!scratch.0.join(KEY_FILE).exists());
    }

    #[test]
    fn a_pair_half_placed_by_a_killed_run_is_finished_at_load() {
        let source = ScratchDir::new("killed-source");
        server_tls(&source.config()).unwrap();
        let cert = fs::read(source.0.join(CERT_FILE)).unwrap();
        let key = fs::read(source.0.join(KEY_FILE)).unwrap();
        let scratch = ScratchDir::new("killed");
        let [key_temp, cert_temp] = staged(&scratch.0, &cert);
        fs::write(scratch.0.join(CERT_FILE), &cert).unwrap();
        fs::write(&cert_temp, &cert).unwrap();
        fs::write(&key_temp, &key).unwrap();

        server_tls(&scratch.config()).unwrap();

        assert_eq!(fs::read(scratch.0.join(KEY_FILE)).unwrap(), key);
        assert!(!key_temp.exists() && !cert_temp.exists());
    }

    #[test]
    fn admins_racing_on_an_empty_dir_all_load_one_pair() {
        const ADMINS: usize = 8;
        const ROUNDS: usize = 40;

        for round in 0..ROUNDS {
            let scratch = ScratchDir::new(&format!("race-{round}"));
            let config = scratch.config();
            let start = std::sync::Barrier::new(ADMINS);

            std::thread::scope(|scope| {
                let admins: Vec<_> = (0..ADMINS)
                    .map(|_| {
                        scope.spawn(|| {
                            start.wait();
                            server_tls(&config).map(|_| ())
                        })
                    })
                    .collect();
                for admin in admins {
                    admin.join().unwrap().unwrap();
                }
            });

            let mut left: Vec<_> = fs::read_dir(&scratch.0)
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .collect();
            left.sort();
            assert_eq!(left, [CERT_FILE, KEY_FILE], "round {round}");
            let cert = pem_body(&fs::read_to_string(scratch.0.join(CERT_FILE)).unwrap());
            let key = fs::read_to_string(scratch.0.join(KEY_FILE)).unwrap();
            let public = rcgen::KeyPair::from_pem(&key)
                .unwrap()
                .public_key_raw()
                .to_vec();
            let paired = cert.windows(public.len()).any(|bytes| bytes == public);
            assert!(paired, "round {round}: the key does not belong to the cert");
        }
    }

    #[test]
    fn names_the_certificate_does_not_cover_are_listed() {
        let scratch = ScratchDir::new("uncovered");
        server_tls(&scratch.config()).unwrap();
        let cert = fs::read(scratch.0.join(CERT_FILE)).unwrap();
        let wanted = ["localhost", "admin", "admin-2", "admin-3"].map(str::to_owned);

        assert_eq!(uncovered_names(&cert, &wanted), ["admin-2", "admin-3"]);
        assert!(uncovered_names(&cert, &wanted[..2]).is_empty());
    }

    #[test]
    fn staged_files_older_than_a_minute_are_swept_at_load() {
        let scratch = ScratchDir::new("sweep");
        server_tls(&scratch.config()).unwrap();
        let old = scratch.0.join(".key.pem.0123456789abcdef.new");
        let fresh = scratch.0.join(".cert.pem.fedcba9876543210.new");
        let other = scratch.0.join(".keep");
        for path in [&old, &fresh, &other] {
            fs::write(path, "x").unwrap();
        }
        let aged = std::time::SystemTime::now() - 2 * STALE_STAGING;
        for path in [&old, &other] {
            fs::File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(aged)
                .unwrap();
        }

        server_tls(&scratch.config()).unwrap();

        assert!(!old.exists());
        assert!(fresh.exists() && other.exists());
    }

    #[test]
    fn an_existing_pair_is_loaded_unchanged() {
        let scratch = ScratchDir::new("existing");
        server_tls(&scratch.config()).unwrap();
        let cert = fs::read(scratch.0.join(CERT_FILE)).unwrap();
        let key = fs::read(scratch.0.join(KEY_FILE)).unwrap();

        server_tls(&scratch.config()).unwrap();

        assert_eq!(fs::read(scratch.0.join(CERT_FILE)).unwrap(), cert);
        assert_eq!(fs::read(scratch.0.join(KEY_FILE)).unwrap(), key);
    }
}
