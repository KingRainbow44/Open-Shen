use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rsa::hazmat::rsa_decrypt_and_check;
use rsa::pkcs1::{DecodeRsaPrivateKey, DecodeRsaPublicKey};
use rsa::pkcs8::DecodePrivateKey;
use rsa::pkcs8::spki::DecodePublicKey;
use rsa::sha2::Sha256;
use rsa::traits::PublicKeyParts;
use rsa::{BoxedUint, PrivateKey, PublicKey};

use crate::error::CryptoError;
use crate::mt64::{ClientSeed, ServerSeed, SessionSeed};

const PKCS1_OVERHEAD: usize = 11;
/// The first index the PKCS#1 v1.5 separator may sit at: two header bytes, eight of padding.
const MIN_PADDING_END: usize = 10;
/// The limit on the decoded `client_rand_key`.
const MAX_RAND_KEY_LEN: usize = 512;
/// The patched client stores the server key in a fixed 2048-bit slot.
const SERVER_KEY_BITS: usize = 2048;
const SERVER_KEY_EXPONENT: [u8; 3] = [0x01, 0x00, 0x01];
const PEM_PREFIX: &[u8] = b"-----BEGIN";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyId(pub u32);

/// One server private key for every key id, one client public key per key id.
pub struct RsaKeys {
    server: PrivateKey,
    clients: BTreeMap<KeyId, PublicKey>,
}

/// Base64 (standard alphabet) region payload and its signature.
pub struct SealedRegion {
    pub content: String,
    pub sign: String,
}

pub struct SeedExchange {
    pub session: SessionSeed,
    pub server_rand_key: String,
    pub sign: String,
}

/// How `exchange_seed` reads `client_rand_key`.
///
/// `Strict` refuses keys the original gate accepts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SeedRules {
    #[default]
    Official,
    Strict, // exactly one block, and a seed under 8 bytes is `SeedTooShort`
}

/// The sdk's key pair for login passwords, separate from the region keys.
pub struct PasswordKey(PrivateKey);

// Built once per key file at startup and consumed at once, so the size gap costs nothing.
#[allow(clippy::large_enum_variant)]
enum KeyFile {
    Private(PrivateKey),
    Public(PublicKey),
}

impl RsaKeys {
    /// `<dir>/server.{pem,der}` and `<dir>/client/<key id>.{pem,der}`.
    pub fn load(dir: &Path) -> Result<Self, CryptoError> {
        let server_path = match (dir.join("server.pem"), dir.join("server.der")) {
            (pem, der) if pem.is_file() && der.is_file() => {
                return Err(CryptoError::DuplicateServerKey(dir.to_owned()));
            }
            (pem, _) if pem.is_file() => pem,
            (_, der) if der.is_file() => der,
            _ => return Err(CryptoError::MissingServerKey(dir.to_owned())),
        };

        let server = read_private(&server_path)?;
        let bits = server.n().bit_width() as usize;
        if bits != SERVER_KEY_BITS || *server.e_bytes() != SERVER_KEY_EXPONENT {
            return Err(CryptoError::ServerKeyShape { bits });
        }

        let clients = load_clients(&dir.join("client"))?;

        Ok(Self { server, clients })
    }

    /// Skips `load`'s RSA-2048 check.
    ///
    /// `sign_server` panics on a key too small for SHA-256.
    pub fn from_parts(server: PrivateKey, clients: BTreeMap<KeyId, PublicKey>) -> Self {
        Self { server, clients }
    }

    pub fn key_ids(&self) -> impl Iterator<Item = KeyId> + '_ {
        self.clients.keys().copied()
    }

    pub fn has_key(&self, key: KeyId) -> bool {
        self.clients.contains_key(&key)
    }

    /// query_cur_region: encrypt to the client's key, sign the plaintext with the server key.
    pub fn seal_region(&self, key: KeyId, content: &[u8]) -> Result<SealedRegion, CryptoError> {
        let ciphertext = encrypt_chunked(self.client(key)?, content)?;
        Ok(SealedRegion {
            content: STANDARD.encode(ciphertext),
            sign: STANDARD.encode(self.sign_server(content)),
        })
    }

    /// GetPlayerToken: decrypt the client seed, encrypt and sign the server seed.
    pub fn exchange_seed(
        &self,
        key: KeyId,
        client_rand_key: &str,
        server: ServerSeed,
        rules: SeedRules,
    ) -> Result<SeedExchange, CryptoError> {
        let public = self.client(key)?;
        let ciphertext = STANDARD.decode(client_rand_key)?;
        if ciphertext.len() > MAX_RAND_KEY_LEN {
            return Err(CryptoError::RandKeyTooLong(ciphertext.len()));
        }

        let client = decrypt_client_seed(&self.server, &ciphertext, rules)?;

        let wire = server.0.to_be_bytes();

        Ok(SeedExchange {
            session: SessionSeed::combine(client, server),
            server_rand_key: STANDARD.encode(public.pkcs1v15_encrypt(&wire)?),
            sign: STANDARD.encode(self.sign_server(&wire)),
        })
    }

    /// The 7.2 region config: chunked PKCS#1 v1.5 to the server key's own public half, unsigned.
    pub fn encrypt_to_server(&self, content: &[u8]) -> Result<Vec<u8>, CryptoError> {
        encrypt_chunked(&self.server_public(), content)
    }

    pub fn server_public(&self) -> PublicKey {
        self.server.to_public_key()
    }

    /// SHA256withRSA with the server key, as `seal_region` signs.
    pub fn sign_server(&self, data: &[u8]) -> Vec<u8> {
        self.server
            .pkcs1v15_sign::<Sha256>(data)
            .expect("the server key is large enough for a SHA-256 signature")
    }

    fn client(&self, key: KeyId) -> Result<&PublicKey, CryptoError> {
        self.clients.get(&key).ok_or(CryptoError::UnknownKeyId(key))
    }
}

/// Checks a `sign_server` signature.
///
/// Any failure is `false`.
pub fn verify_server(key: &PublicKey, data: &[u8], sig: &[u8]) -> bool {
    key.pkcs1v15_verify::<Sha256>(data, sig).is_ok()
}

impl PasswordKey {
    /// Any key size: the client takes this key as XML, not in the fixed server key slot.
    pub fn load(path: &Path) -> Result<Self, CryptoError> {
        read_private(path).map(Self)
    }

    /// Base64 PKCS#1 v1.5 ciphertext to the UTF-8 password.
    pub fn decrypt(&self, ciphertext: &str) -> Result<String, CryptoError> {
        // rsa 0.10 rejects bad padding implicitly: a wrong-key password may decrypt to junk.
        let plain = self.0.pkcs1v15_decrypt(&STANDARD.decode(ciphertext)?)?;
        String::from_utf8(plain).map_err(|_| CryptoError::PasswordUtf8)
    }

    /// The half the patched client encrypts with.
    pub fn public(&self) -> PublicKey {
        self.0.to_public_key()
    }
}

/// Every block is decrypted into a zeroed buffer and 8 bytes are read from its start.
fn decrypt_client_seed(
    key: &PrivateKey,
    ciphertext: &[u8],
    rules: SeedRules,
) -> Result<ClientSeed, CryptoError> {
    let whole_blocks = match rules {
        SeedRules::Official => {
            !ciphertext.is_empty() && ciphertext.len().is_multiple_of(key.size())
        }
        SeedRules::Strict => ciphertext.len() == key.size(),
    };

    if !whole_blocks {
        return Err(rsa::Error::Decryption.into());
    }

    let mut blocks = ciphertext.chunks_exact(key.size());
    let first = decrypt_explicit(key, blocks.next().expect("ciphertext is not empty"))?;
    for block in blocks {
        decrypt_explicit(key, block)?;
    }

    let mut seed = [0; 8];
    if rules == SeedRules::Strict && first.len() < seed.len() {
        return Err(CryptoError::SeedTooShort(first.len()));
    }

    let len = first.len().min(seed.len());
    seed[..len].copy_from_slice(&first[..len]);

    Ok(ClientSeed(u64::from_be_bytes(seed)))
}

/// PKCS#1 v1.5 that fails on bad padding, which `rsa` 0.10's own decrypt does not.
fn decrypt_explicit(key: &PrivateKey, ciphertext: &[u8]) -> Result<Vec<u8>, rsa::Error> {
    let len = key.size();
    if ciphertext.len() != len {
        return Err(rsa::Error::Decryption);
    }

    let cipher_int = BoxedUint::from_be_slice(ciphertext, key.n_bits_precision())
        .map_err(|_| rsa::Error::Decryption)?;
    let plain = rsa_decrypt_and_check(key, Some(&mut rand::rng()), &cipher_int)?.to_be_bytes();
    // `to_be_bytes` is limb-sized, so it can run longer than the modulus.
    let em = &plain[plain.len() - len..];

    // EM = 0x00 || 0x02 || PS (8+ nonzero bytes) || 0x00 || M
    let separator = em.iter().skip(2).position(|&byte| byte == 0).map(|i| i + 2);
    match separator {
        Some(separator) if em[..2] == [0, 2] && separator >= MIN_PADDING_END => {
            Ok(em[separator + 1..].to_vec())
        }
        _ => Err(rsa::Error::Decryption),
    }
}

fn encrypt_chunked(public: &PublicKey, content: &[u8]) -> Result<Vec<u8>, CryptoError> {
    let mut ciphertext = Vec::new();
    for chunk in content.chunks(public.size() - PKCS1_OVERHEAD) {
        ciphertext.extend(public.pkcs1v15_encrypt(chunk)?);
    }

    Ok(ciphertext)
}

/// Every `client/` file must be `<decimal u32>.pem` or `.der`, so a typo fails at startup.
fn load_clients(dir: &Path) -> Result<BTreeMap<KeyId, PublicKey>, CryptoError> {
    let io_error = |source| CryptoError::KeyIo { path: dir.to_owned(), source };
    let mut clients = BTreeMap::new();
    for entry in fs::read_dir(dir).map_err(io_error)? {
        let path = entry.map_err(io_error)?.path();
        let key = client_key_id(&path).ok_or_else(|| CryptoError::KeyName(path.clone()))?;
        if clients.insert(key, read_public(&path)?).is_some() {
            return Err(CryptoError::DuplicateKeyId(key));
        }
    }

    Ok(clients)
}

fn client_key_id(path: &Path) -> Option<KeyId> {
    if !path.is_file() || !matches!(path.extension()?.to_str()?, "pem" | "der") {
        return None;
    }

    let stem = path.file_stem()?.to_str()?;
    if !stem.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }

    stem.parse().ok().map(KeyId)
}

fn read_private(path: &Path) -> Result<PrivateKey, CryptoError> {
    match read_key(path)? {
        KeyFile::Private(key) => Ok(key),
        KeyFile::Public(_) => Err(CryptoError::KeyFormat { path: path.to_owned() }),
    }
}

/// A private key in a public key's place counts as its public half.
fn read_public(path: &Path) -> Result<PublicKey, CryptoError> {
    Ok(match read_key(path)? {
        KeyFile::Private(key) => key.to_public_key(),
        KeyFile::Public(key) => key,
    })
}

fn read_key(path: &Path) -> Result<KeyFile, CryptoError> {
    let bytes =
        fs::read(path).map_err(|source| CryptoError::KeyIo { path: path.to_owned(), source })?;
    let key = if bytes.starts_with(PEM_PREFIX) {
        std::str::from_utf8(&bytes).ok().and_then(parse_pem)
    } else {
        parse_der(&bytes)
    };

    key.ok_or_else(|| CryptoError::KeyFormat { path: path.to_owned() })
}

fn parse_pem(pem: &str) -> Option<KeyFile> {
    PrivateKey::from_pkcs8_pem(pem)
        .ok()
        .map(KeyFile::Private)
        .or_else(|| {
            PublicKey::from_public_key_pem(pem)
                .ok()
                .map(KeyFile::Public)
        })
        .or_else(|| PrivateKey::from_pkcs1_pem(pem).ok().map(KeyFile::Private))
        .or_else(|| PublicKey::from_pkcs1_pem(pem).ok().map(KeyFile::Public))
}

fn parse_der(der: &[u8]) -> Option<KeyFile> {
    PrivateKey::from_pkcs8_der(der)
        .ok()
        .map(KeyFile::Private)
        .or_else(|| {
            PublicKey::from_public_key_der(der)
                .ok()
                .map(KeyFile::Public)
        })
        .or_else(|| PrivateKey::from_pkcs1_der(der).ok().map(KeyFile::Private))
        .or_else(|| PublicKey::from_pkcs1_der(der).ok().map(KeyFile::Public))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use rsa::hazmat::rsa_encrypt;
    use rsa::sha2::Digest;

    use super::*;

    const SERVER_LEN: usize = 256;

    fn test_keys_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/keys")
    }

    fn test_key(name: &str) -> PathBuf {
        test_keys_dir().join(name)
    }

    fn test_keys() -> RsaKeys {
        RsaKeys::load(&test_keys_dir()).expect("tests/keys is a valid key directory")
    }

    fn private(name: &str) -> PrivateKey {
        read_private(&test_key(name)).expect("test key parses")
    }

    fn decrypt_chunks(key: &PrivateKey, ciphertext: &[u8]) -> Vec<u8> {
        let mut plain = Vec::new();
        for chunk in ciphertext.chunks(key.size()) {
            plain.extend(key.pkcs1v15_decrypt(chunk).expect("chunk decrypts"));
        }

        plain
    }

    /// A key directory under the OS temp dir, removed on drop.
    struct ScratchDir(PathBuf);

    impl ScratchDir {
        /// Each file is `(path in the scratch dir, path under tests/keys)`.
        fn new(name: &str, files: &[(&str, &str)]) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("open-shen-crypto-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            for (to, from) in files {
                let to = dir.join(to);
                fs::create_dir_all(to.parent().expect("scratch path has a parent"))
                    .expect("scratch dir is writable");
                fs::copy(test_key(from), to).expect("test key copies");
            }

            fs::create_dir_all(&dir).expect("scratch dir is writable");

            Self(dir)
        }
    }

    impl Drop for ScratchDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn encrypt_block(keys: &RsaKeys, plain: &[u8]) -> Vec<u8> {
        keys.server_public()
            .pkcs1v15_encrypt(plain)
            .expect("seed encrypts")
    }

    fn encrypt_seed(keys: &RsaKeys, plain: &[u8]) -> String {
        STANDARD.encode(encrypt_block(keys, plain))
    }

    #[test]
    fn seal_region_chunks_to_the_key_size_minus_eleven() {
        let keys = test_keys();
        let chunk = SERVER_LEN - 11;
        for (content_len, blocks) in [(chunk, 1), (chunk + 1, 2), (2 * chunk + 1, 3)] {
            let sealed = keys
                .seal_region(KeyId(2), &vec![7; content_len])
                .expect("seals");
            let content = STANDARD.decode(sealed.content).expect("content is base64");
            assert_eq!(content.len(), blocks * SERVER_LEN, "{content_len} bytes");
        }
    }

    #[test]
    fn sealed_region_decrypts_with_the_client_private_key() {
        let content: Vec<u8> = (0..1000u32).map(|i| i as u8).collect();
        let sealed = test_keys().seal_region(KeyId(3), &content).expect("seals");
        let ciphertext = STANDARD.decode(sealed.content).expect("content is base64");
        assert_eq!(
            decrypt_chunks(&private("client/3.der"), &ciphertext),
            content
        );
    }

    #[test]
    fn region_signature_verifies_with_the_server_public_key() {
        let keys = test_keys();
        let sealed = keys.seal_region(KeyId(2), b"region").expect("seals");
        let sign = STANDARD.decode(sealed.sign).expect("sign is base64");
        assert!(verify_server(&keys.server_public(), b"region", &sign));
    }

    #[test]
    fn exchange_recovers_the_client_seed_and_combines_it() {
        let keys = test_keys();
        let client = 0x1122_3344_5566_7788u64;
        let rand_key = encrypt_seed(&keys, &client.to_be_bytes());
        let server = ServerSeed(0xA5A5_A5A5_0000_FFFF);
        let exchange = keys
            .exchange_seed(KeyId(2), &rand_key, server, SeedRules::Official)
            .expect("exchanges");
        assert!(exchange.session == SessionSeed::combine(ClientSeed(client), server));
    }

    #[test]
    fn server_rand_key_decrypts_to_the_big_endian_server_seed() {
        let keys = test_keys();
        let rand_key = encrypt_seed(&keys, &[1; 8]);
        let server = ServerSeed(0x0102_0304_0506_0708);
        let exchange = keys
            .exchange_seed(KeyId(2), &rand_key, server, SeedRules::Official)
            .expect("exchanges");
        let ciphertext = STANDARD.decode(exchange.server_rand_key).expect("base64");
        let plain = private("client/2.pem")
            .pkcs1v15_decrypt(&ciphertext)
            .expect("decrypts");
        assert_eq!(plain, [1, 2, 3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn exchange_signature_covers_the_server_seed_bytes() {
        let keys = test_keys();
        let rand_key = encrypt_seed(&keys, &[1; 8]);
        let server = ServerSeed(42);
        let exchange = keys
            .exchange_seed(KeyId(3), &rand_key, server, SeedRules::Official)
            .expect("exchanges");
        let sign = STANDARD.decode(exchange.sign).expect("base64");
        assert!(verify_server(
            &keys.server_public(),
            &42u64.to_be_bytes(),
            &sign
        ));
    }

    #[test]
    fn exchange_with_an_unknown_key_id_fails() {
        let keys = test_keys();
        let rand_key = encrypt_seed(&keys, &[1; 8]);
        let result = keys.exchange_seed(KeyId(9), &rand_key, ServerSeed(1), SeedRules::Official);
        assert!(matches!(result, Err(CryptoError::UnknownKeyId(KeyId(9)))));
    }

    #[test]
    fn exchange_rejects_a_rand_key_over_512_bytes() {
        let rand_key = STANDARD.encode([0u8; 513]);
        let result =
            test_keys().exchange_seed(KeyId(2), &rand_key, ServerSeed(1), SeedRules::Official);
        assert!(matches!(result, Err(CryptoError::RandKeyTooLong(513))));
    }

    #[test]
    fn exchange_passes_a_512_byte_rand_key_to_decryption() {
        let rand_key = STANDARD.encode([0u8; 512]);
        let result =
            test_keys().exchange_seed(KeyId(2), &rand_key, ServerSeed(1), SeedRules::Official);
        assert!(matches!(result, Err(CryptoError::Rsa(_))));
    }

    #[test]
    fn official_rules_zero_fill_a_seed_under_8_bytes() {
        let keys = test_keys();
        let server = ServerSeed(0xFF);
        for (plain, client) in [(&[1u8, 2, 3][..], 0x0102_0300_0000_0000), (&[], 0)] {
            let rand_key = encrypt_seed(&keys, plain);
            let exchange = keys
                .exchange_seed(KeyId(2), &rand_key, server, SeedRules::Official)
                .expect("a short seed is zero-filled");
            assert!(
                exchange.session == SessionSeed::combine(ClientSeed(client), server),
                "{plain:?}"
            );
        }
    }

    #[test]
    fn strict_rules_reject_a_seed_under_8_bytes() {
        let keys = test_keys();
        let rand_key = encrypt_seed(&keys, &[1; 7]);
        let result = keys.exchange_seed(KeyId(2), &rand_key, ServerSeed(1), SeedRules::Strict);
        assert!(matches!(result, Err(CryptoError::SeedTooShort(7))));
    }

    #[test]
    fn official_rules_read_the_seed_from_the_first_of_two_blocks() {
        let keys = test_keys();
        let full = 0x1122_3344_5566_7788u64.to_be_bytes();
        for (first, client) in [
            (&full[..], 0x1122_3344_5566_7788),
            (&[1, 2, 3][..], 0x0102_0300_0000_0000),
        ] {
            let ciphertext = [encrypt_block(&keys, first), encrypt_block(&keys, &[9; 8])].concat();
            let exchange = keys
                .exchange_seed(
                    KeyId(2),
                    &STANDARD.encode(ciphertext),
                    ServerSeed(3),
                    SeedRules::Official,
                )
                .expect("two blocks exchange");
            assert!(
                exchange.session == SessionSeed::combine(ClientSeed(client), ServerSeed(3)),
                "{first:?}"
            );
        }
    }

    #[test]
    fn official_rules_reject_a_rand_key_that_is_not_whole_blocks() {
        let keys = test_keys();
        let block = encrypt_block(&keys, &[1; 8]);
        for extra in [1, 44, 255] {
            let ciphertext = [block.clone(), vec![0; extra]].concat();
            let rand_key = STANDARD.encode(ciphertext);
            let result =
                keys.exchange_seed(KeyId(2), &rand_key, ServerSeed(1), SeedRules::Official);
            assert!(
                matches!(result, Err(CryptoError::Rsa(rsa::Error::Decryption))),
                "{extra}"
            );
        }
    }

    #[test]
    fn official_rules_check_the_padding_of_every_block() {
        let keys = test_keys();
        let good = encrypt_block(&keys, &[1; 8]);
        let bad_padding = encoded_message(&[0, 1], 8, &[1; 8]);
        let bad = STANDARD
            .decode(raw_rand_key(&keys.server_public(), &bad_padding))
            .expect("own base64");
        for ciphertext in [[good.clone(), bad.clone()].concat(), [bad, good].concat()] {
            let rand_key = STANDARD.encode(ciphertext);
            let result =
                keys.exchange_seed(KeyId(2), &rand_key, ServerSeed(1), SeedRules::Official);
            assert!(matches!(
                result,
                Err(CryptoError::Rsa(rsa::Error::Decryption))
            ));
        }
    }

    #[test]
    fn strict_rules_reject_a_two_block_rand_key() {
        let keys = test_keys();
        let one = encrypt_block(&keys, &[1; 8]);
        let single = STANDARD.encode(&one);
        let result = keys.exchange_seed(KeyId(2), &single, ServerSeed(1), SeedRules::Strict);
        assert!(result.is_ok());

        let double = STANDARD.encode([one.clone(), one].concat());
        let result = keys.exchange_seed(KeyId(2), &double, ServerSeed(1), SeedRules::Strict);
        assert!(matches!(
            result,
            Err(CryptoError::Rsa(rsa::Error::Decryption))
        ));
    }

    #[test]
    fn exchange_rejects_an_empty_rand_key() {
        let keys = test_keys();
        for rules in [SeedRules::Official, SeedRules::Strict] {
            let result = keys.exchange_seed(KeyId(2), "", ServerSeed(1), rules);
            assert!(
                matches!(result, Err(CryptoError::Rsa(rsa::Error::Decryption))),
                "{rules:?}"
            );
        }
    }

    /// Raw RSA over a hand-built `EM`, so the test picks the padding.
    fn raw_rand_key(public: &PublicKey, em: &[u8]) -> String {
        let message =
            BoxedUint::from_be_slice(em, public.n_bits_precision()).expect("em fits the key");
        let raw = rsa_encrypt(public, &message)
            .expect("raw encrypt")
            .to_be_bytes();

        STANDARD.encode(&raw[raw.len() - public.size()..])
    }

    fn encoded_message(head: &[u8], padding_len: usize, message: &[u8]) -> Vec<u8> {
        let mut em = head.to_vec();
        em.extend(std::iter::repeat_n(0xAA, padding_len));
        em.push(0);
        em.extend(message);
        em.resize(SERVER_LEN, 0x55);

        em
    }

    #[test]
    fn exchange_rejects_a_rand_key_encrypted_to_another_key() {
        let keys = test_keys();
        let em = encoded_message(&[0, 2], 8, &[1; 8]);
        let rand_key = raw_rand_key(&private("client/2.pem").to_public_key(), &em);
        let result = keys.exchange_seed(KeyId(2), &rand_key, ServerSeed(1), SeedRules::Official);
        assert!(matches!(
            result,
            Err(CryptoError::Rsa(rsa::Error::Decryption))
        ));
    }

    #[test]
    fn exchange_rejects_a_rand_key_shorter_than_the_server_key() {
        let keys = test_keys();
        let public = keys.server_public();
        // Stripped of a leading zero and left-padded back, a ciphertext still decrypts.
        let ciphertext = (0u64..)
            .map(|n| {
                let em = encoded_message(&[0, 2], 8, &n.to_be_bytes());
                STANDARD
                    .decode(raw_rand_key(&public, &em))
                    .expect("own base64")
            })
            .find(|ciphertext| ciphertext[0] == 0)
            .expect("some ciphertext starts with a zero byte");
        let full = keys.exchange_seed(
            KeyId(2),
            &STANDARD.encode(&ciphertext),
            ServerSeed(1),
            SeedRules::Official,
        );
        assert!(full.is_ok());

        let short = STANDARD.encode(&ciphertext[1..]);
        let result = keys.exchange_seed(KeyId(2), &short, ServerSeed(1), SeedRules::Official);
        assert!(matches!(
            result,
            Err(CryptoError::Rsa(rsa::Error::Decryption))
        ));
    }

    #[test]
    fn exchange_checks_the_pkcs1_padding_explicitly() {
        let keys = test_keys();
        let public = keys.server_public();
        let client = 0x0102_0304_0506_0708u64;
        let message_len = SERVER_LEN - 11;
        let mut message = client.to_be_bytes().to_vec();
        message.resize(message_len, 0x55);

        let rand_key = raw_rand_key(&public, &encoded_message(&[0, 2], 8, &message));
        let exchange = keys
            .exchange_seed(KeyId(2), &rand_key, ServerSeed(9), SeedRules::Official)
            .expect("the minimum 8-byte padding decrypts");
        assert!(exchange.session == SessionSeed::combine(ClientSeed(client), ServerSeed(9)));

        let no_separator = [&[0u8, 2][..], &[0xAA; SERVER_LEN - 2]].concat();
        let bad = [
            ("nonzero first byte", encoded_message(&[1, 2], 8, &message)),
            ("block type 1", encoded_message(&[0, 1], 8, &message)),
            ("no separator", no_separator),
            ("7-byte padding", encoded_message(&[0, 2], 7, &message)),
        ];
        for (name, em) in bad {
            let result = keys.exchange_seed(
                KeyId(2),
                &raw_rand_key(&public, &em),
                ServerSeed(9),
                SeedRules::Official,
            );
            assert!(
                matches!(result, Err(CryptoError::Rsa(rsa::Error::Decryption))),
                "{name}"
            );
        }
    }

    #[test]
    fn load_reads_pem_and_der_in_pkcs1_and_pkcs8() {
        let server = private("server.pem");
        for name in ["pkcs8.pem", "pkcs8.der", "pkcs1.pem", "pkcs1.der"] {
            let path = test_key(&format!("formats/{name}"));
            assert!(read_private(&path).expect(name) == server, "{name}");
        }

        for name in [
            "spki.pem",
            "spki.der",
            "pkcs1-public.pem",
            "pkcs1-public.der",
        ] {
            let path = test_key(&format!("formats/{name}"));
            assert_eq!(
                read_public(&path).expect(name),
                server.to_public_key(),
                "{name}"
            );
        }

        let keys = test_keys();
        assert_eq!(keys.key_ids().collect::<Vec<_>>(), [KeyId(2), KeyId(3)]);
        assert!(keys.has_key(KeyId(2)) && !keys.has_key(KeyId(4)));
    }

    #[test]
    fn load_rejects_a_client_file_without_a_key_id() {
        for name in ["two.pem", "2.key", "+2.pem"] {
            let client = format!("client/{name}");
            let dir = ScratchDir::new(
                "key-name",
                &[("server.pem", "server.pem"), (&client, "client/2.pem")],
            );
            let result = RsaKeys::load(&dir.0);
            assert!(matches!(result, Err(CryptoError::KeyName(_))), "{name}");
        }
    }

    #[test]
    fn load_rejects_two_files_for_one_key_id() {
        let files = [
            ("server.pem", "server.pem"),
            ("client/2.pem", "client/2.pem"),
            ("client/2.der", "formats/spki.der"),
        ];
        let dir = ScratchDir::new("duplicate", &files);
        let result = RsaKeys::load(&dir.0);
        assert!(matches!(result, Err(CryptoError::DuplicateKeyId(KeyId(2)))));
    }

    #[test]
    fn load_rejects_both_server_pem_and_der() {
        let files = [
            ("server.pem", "server.pem"),
            ("server.der", "formats/pkcs8.der"),
            ("client/2.pem", "client/2.pem"),
        ];
        let dir = ScratchDir::new("two-servers", &files);
        let result = RsaKeys::load(&dir.0);
        assert!(matches!(result, Err(CryptoError::DuplicateServerKey(_))));
    }

    #[test]
    fn load_without_a_server_key_fails() {
        let dir = ScratchDir::new("no-server", &[("client/2.pem", "client/2.pem")]);
        let result = RsaKeys::load(&dir.0);
        assert!(matches!(result, Err(CryptoError::MissingServerKey(_))));
    }

    #[test]
    fn load_rejects_a_server_key_that_is_not_rsa_2048() {
        let cases = [
            ("server.der", "password.der", 1024),
            ("server.pem", "exponent-3.pem", 2048),
        ];
        for (server, from, expected_bits) in cases {
            let dir = ScratchDir::new("shape", &[(server, from), ("client/2.pem", "client/2.pem")]);
            let result = RsaKeys::load(&dir.0);
            let bits = match result {
                Err(CryptoError::ServerKeyShape { bits }) => bits,
                _ => panic!("{from} loaded as a server key"),
            };

            assert_eq!(bits, expected_bits, "{from}");
        }
    }

    #[test]
    fn password_key_decrypts_a_client_encrypted_password() {
        let key = PasswordKey::load(&test_key("password.der")).expect("password key loads");
        let ciphertext = key
            .public()
            .pkcs1v15_encrypt("hunter2 ünïcode".as_bytes())
            .expect("encrypts");
        let password = key.decrypt(&STANDARD.encode(ciphertext)).expect("decrypts");
        assert_eq!(password, "hunter2 ünïcode");
    }

    #[test]
    fn encrypt_to_server_decrypts_with_the_server_private_key() {
        let content = vec![9u8; 600];
        let ciphertext = test_keys().encrypt_to_server(&content).expect("encrypts");
        assert_eq!(ciphertext.len(), 3 * SERVER_LEN);
        assert_eq!(decrypt_chunks(&private("server.pem"), &ciphertext), content);
    }

    #[test]
    fn sign_server_verifies_with_the_server_public_key() {
        let keys = test_keys();
        let sig = keys.sign_server(b"ticket");
        assert!(verify_server(
            &private("server.pem").to_public_key(),
            b"ticket",
            &sig
        ));
    }

    #[test]
    fn verify_server_rejects_an_altered_message() {
        let keys = test_keys();
        let sig = keys.sign_server(b"ticket");
        assert!(!verify_server(&keys.server_public(), b"ticket!", &sig));
    }

    #[test]
    fn verify_server_rejects_another_keys_signature() {
        let other = private("client/2.pem");
        let sig = other.pkcs1v15_sign::<Sha256>(b"ticket").expect("signs");
        assert!(!verify_server(
            &test_keys().server_public(),
            b"ticket",
            &sig
        ));
    }

    #[test]
    fn server_public_is_the_public_half_of_the_server_key() {
        assert_eq!(
            test_keys().server_public(),
            private("server.pem").to_public_key()
        );
    }

    fn committed_keys_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/keys")
    }

    #[test]
    fn committed_password_key_is_the_astaps_key() {
        let der = fs::read(committed_keys_dir().join("password.der")).expect("password.der exists");
        let digest: String = Sha256::digest(der)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(
            digest,
            "9529cd2006ed7b4cfef4599ad7dc81942dbfaf3f478b85156afa94d03c01a446"
        );
        PasswordKey::load(&committed_keys_dir().join("password.der")).expect("password key loads");
    }

    #[test]
    fn committed_key_set_loads_with_key_ids_2_to_5() {
        let keys = RsaKeys::load(&committed_keys_dir()).expect("resources/keys loads");
        let ids: Vec<_> = keys.key_ids().collect();
        assert_eq!(ids, [KeyId(2), KeyId(3), KeyId(4), KeyId(5)]);
    }
}
