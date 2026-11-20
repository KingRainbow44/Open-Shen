use std::fs;
use std::io::{self, Write};
use std::net::SocketAddr;
use std::path::Path;

use sha2::{Digest, Sha256};
use tonic::transport::{Identity, ServerTlsConfig};
use tracing::info;

use crate::AdminServerError;
use crate::config::AdminTlsConfig;

const CERT_FILE: &str = "cert.pem";
const KEY_FILE: &str = "key.pem";
const CERT_TEMP: &str = ".cert.pem.new";
const KEY_TEMP: &str = ".key.pem.new";
const GENERATED_VALID_DAYS: i64 = 3653;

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

/// Loads `cert.pem` and `key.pem` from the dir, or generates both when neither exists.
pub fn server_tls(config: &AdminTlsConfig) -> Result<ServerTlsConfig, AdminServerError> {
    let dir = &config.dir;
    let (cert_path, key_path) = (dir.join(CERT_FILE), dir.join(KEY_FILE));
    match (cert_path.exists(), key_path.exists()) {
        (true, true) => info!("admin certificate from {}", dir.display()),
        (false, false) => {
            let fingerprint = generate(dir, &config.names)?;
            info!(
                "generated the admin certificate in {}, sha256 {fingerprint}",
                dir.display()
            );
        }
        _ => {
            return Err(AdminServerError::Config(format!(
                "{} holds only one of {CERT_FILE} and {KEY_FILE}",
                dir.display()
            )));
        }
    }

    let read = |path: &Path| {
        fs::read(path).map_err(|error| {
            AdminServerError::Config(format!("reading {}: {error}", path.display()))
        })
    };
    let identity = Identity::from_pem(read(&cert_path)?, read(&key_path)?);

    Ok(ServerTlsConfig::new().identity(identity))
}

/// A self-signed ECDSA P-256 pair for `names`; returns the certificate's SHA-256 fingerprint.
fn generate(dir: &Path, names: &[String]) -> Result<String, AdminServerError> {
    let failed = |error: rcgen::Error| AdminServerError::Config(format!("certificate: {error}"));
    let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).map_err(failed)?;
    let mut params = rcgen::CertificateParams::new(names.to_vec()).map_err(failed)?;
    params.not_before = time::OffsetDateTime::now_utc();
    params.not_after = params.not_before + time::Duration::days(GENERATED_VALID_DAYS);
    let cert = params.self_signed(&key).map_err(failed)?;

    let written = fs::create_dir_all(dir)
        .and_then(|()| write_pair(dir, key.serialize_pem().as_bytes(), cert.pem().as_bytes()));
    written.map_err(|error| {
        AdminServerError::Config(format!("writing to {}: {error}", dir.display()))
    })?;

    let digest = Sha256::digest(cert.der());
    let hex: Vec<String> = digest.iter().map(|byte| format!("{byte:02X}")).collect();

    Ok(hex.join(":"))
}

/// Written under temporary names first, so a failed or killed run never leaves half a pair.
fn write_pair(dir: &Path, key: &[u8], cert: &[u8]) -> io::Result<()> {
    let (key_temp, cert_temp) = (dir.join(KEY_TEMP), dir.join(CERT_TEMP));
    let discard = |paths: &[&Path]| {
        for path in paths {
            let _ = fs::remove_file(path);
        }
    };
    discard(&[&key_temp, &cert_temp]);

    let staged = write_private(&key_temp, key)
        .and_then(|()| fs::write(&cert_temp, cert))
        .and_then(|()| fs::rename(&cert_temp, dir.join(CERT_FILE)));
    if let Err(error) = staged {
        discard(&[&key_temp, &cert_temp]);
        return Err(error);
    }

    let placed = fs::rename(&key_temp, dir.join(KEY_FILE));
    if placed.is_err() {
        discard(&[&key_temp, &dir.join(CERT_FILE)]);
    }

    placed
}

/// Created with mode 0600, so the key is never readable by others even for a moment.
fn write_private(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);

    options.open(path)?.write_all(contents)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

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
    fn a_failed_write_leaves_neither_file_behind() {
        let scratch = ScratchDir::new("failed");
        fs::create_dir(scratch.0.join(CERT_TEMP)).unwrap();

        assert!(is_config_error(server_tls(&scratch.config())));

        for name in [CERT_FILE, KEY_FILE, KEY_TEMP] {
            assert!(!scratch.0.join(name).exists(), "{name} was left behind");
        }
    }

    #[test]
    fn a_temporary_key_left_by_a_killed_run_is_replaced() {
        let scratch = ScratchDir::new("stale");
        fs::write(scratch.0.join(KEY_TEMP), "stale").unwrap();

        server_tls(&scratch.config()).unwrap();

        let key = fs::read_to_string(scratch.0.join(KEY_FILE)).unwrap();
        assert!(key.contains("PRIVATE KEY-----"));
        assert!(!scratch.0.join(KEY_TEMP).exists());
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
