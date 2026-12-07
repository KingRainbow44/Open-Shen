use std::path::{Path, PathBuf};
use std::{env, fs};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rsa::pkcs1::{DecodeRsaPrivateKey, EncodeRsaPublicKey};
use rsa::pkcs8::DecodePrivateKey;
use rsa::traits::PublicKeyParts;
use rsa::{PrivateKey, PublicKey};

#[path = "src/proxy.rs"]
mod proxy;

/// The client writes `30 82` itself and takes the other 268 bytes of the 270-byte PKCS#1 key.
const SERVER_KEY_DER_LEN: usize = 270;

fn main() {
    let keys_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/keys");
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    // The folder, not each file: cargo counts a missing `.pem` as changed on every build.
    println!("cargo::rerun-if-changed={}", keys_dir.display());

    let server = public_half(&keys_dir, "server");
    let der = server
        .to_pkcs1_der()
        .expect("an RSA public key encodes as PKCS#1");
    let der = der.as_bytes();
    assert_eq!(
        der.len(),
        SERVER_KEY_DER_LEN,
        "server key must be RSA-2048 with e = 65537"
    );
    fs::write(out_dir.join("server_key.bin"), &der[2..]).expect("OUT_DIR is writable");

    let password = public_half(&keys_dir, "password");
    fs::write(out_dir.join("sdk_key.xml"), sdk_key_xml(&password)).expect("OUT_DIR is writable");

    forward_astrolabe_exports(&out_dir);
}

fn forward_astrolabe_exports(out_dir: &Path) {
    println!("cargo::rerun-if-changed=src/proxy.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    // Only the MSVC linker takes `/EXPORT`; a gnu `openshen.dll` would forward nothing.
    assert_eq!(
        env::var("CARGO_CFG_TARGET_ENV").as_deref(),
        Ok("msvc"),
        "openshen.dll builds for an msvc Windows target only"
    );

    // link.exe takes a forwarder from `.drectve` but not from its command line.
    let directives: String = proxy::ASTROLABE_EXPORTS
        .iter()
        .map(|name| format!(" {}", proxy::export_arg(name)))
        .collect();
    let asm = format!(".section .drectve,\"yn\"\n.ascii \"{directives}\"\n");
    fs::write(out_dir.join("astrolabe_forwarders.s"), asm).expect("OUT_DIR is writable");
}

fn public_half(dir: &Path, stem: &str) -> PublicKey {
    let pem = dir.join(format!("{stem}.pem"));
    let der = dir.join(format!("{stem}.der"));
    let path = match (pem.is_file(), der.is_file()) {
        (true, true) => panic!("{} holds both {stem}.pem and {stem}.der", dir.display()),
        (true, false) => pem,
        (false, true) => der,
        (false, false) => panic!("no {stem}.pem or {stem}.der in {}", dir.display()),
    };

    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("reading {}: {e}", path.display()));
    let key = if bytes.starts_with(b"-----BEGIN") {
        let text = std::str::from_utf8(&bytes).expect("a PEM file is ASCII");
        PrivateKey::from_pkcs8_pem(text)
            .ok()
            .or_else(|| PrivateKey::from_pkcs1_pem(text).ok())
    } else {
        PrivateKey::from_pkcs8_der(&bytes)
            .ok()
            .or_else(|| PrivateKey::from_pkcs1_der(&bytes).ok())
    };

    key.unwrap_or_else(|| {
        panic!(
            "{} is not a PKCS#8 or PKCS#1 RSA private key",
            path.display()
        )
    })
    .to_public_key()
}

fn sdk_key_xml(key: &PublicKey) -> String {
    let exponent = STANDARD.encode(key.e_bytes());
    let modulus = STANDARD.encode(key.n_bytes());

    format!(
        "<RSAKeyValue><Exponent>{exponent}</Exponent><Modulus>{modulus}</Modulus></RSAKeyValue>"
    )
}
