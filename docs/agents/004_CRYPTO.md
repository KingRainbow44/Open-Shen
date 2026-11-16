# Human - Crypto

"The goal is to build Open Shen like how Starlight was beginning to be built. Each part is a
component that contributes to the 'wholes' in `src`. The layout is: `src` contains the 'server
binaries' while `crates` contains the underlying code."

"Auto-create switch, admin create, and registration page. Auto-create & admin create are useful.
Registration for production deployments."

"Multi-region by design"

"7.2: add V72 first"

"Key files under `resources/`, no linking"

- Ec2b per gate or per region: "An ec2b blob is per-region. Because there are many gates per
  region, the ec2b should be derived from the region's ID (the one internally used by the client,
  not the display name), or stored centrally in a region-central store (like dbgate, since that is
  one-per-region)."

---

# Agent - Crypto

## Scope

Builds `crates/open-shen-crypto`: the 4096-byte XOR pad and its application, MT19937-64 and the
session pad, Ec2b blobs (the region key derived from the region's internal name, and the client's
pad derivation), RSA key loading by key id, the region payload encryption and signature, the
server signature on the gate ticket, the login seed exchange, the RSA decryption of sdk passwords,
and Argon2id password hashing. All functions are synchronous and pure
apart from key file reads and the OS random source.

Left to other plans: where each primitive is called and what goes on the wire around it
(025_DISPATCH for region payloads and `client_secret_key`, 026_GATE_SESSION for the pad switch,
027_GATE_ROUTING for the seed exchange inside `GetPlayerTokenRsp`, 023_SDK_ACCOUNTS for passwords);
the config section naming the key directory (022_SERVER_FACADE).

## Depends on

- No workspace crate. 001 allows `open-shen-types`; nothing here needs it (agent).
- External, versions and APIs read from the crate sources on 2026-11-16:
  - `rsa = { version = "0.10.0", features = ["pkcs1v15"] }` (default features kept: `std`,
    `encoding`, `getrandom`); this crate adds `hazmat`. 0.10 renamed the key types to
    `rsa::PrivateKey` and `rsa::PublicKey`; the methods used are `PublicKey::pkcs1v15_encrypt`,
    `PrivateKey::pkcs1v15_decrypt`, `PrivateKey::pkcs1v15_sign::<Sha256>`,
    `PublicKey::pkcs1v15_verify::<Sha256>`, `PrivateKey::to_public_key`, and
    `rsa::traits::PublicKeyParts::{size, n_bits_precision}` on both key types. Raw RSA for
    `decrypt_explicit` is `rsa::hazmat::rsa_decrypt_and_check` (its tests encrypt with
    `rsa::hazmat::rsa_encrypt`) over the re-exported `rsa::BoxedUint`, built with
    `BoxedUint::from_be_slice(bytes, key.n_bits_precision())` and read back with
    `BoxedUint::to_be_bytes`, which is limb-sized and can run longer than the modulus. Decoding goes
    through the re-exported `rsa::pkcs8::DecodePrivateKey`, `rsa::pkcs8::spki::DecodePublicKey`,
    `rsa::pkcs1::{DecodeRsaPrivateKey, DecodeRsaPublicKey}`; `rsa::sha2::Sha256` is re-exported.
  - `argon2 = "0.6.0"` (default features): `Argon2::default()` is Argon2id v19 with
    `m = 19456 KiB, t = 2, p = 1`, `PasswordHasher::hash_password(&[u8])` generates the salt,
    `password_hash::phc::PasswordHash::new`, `PasswordVerifier::verify_password`.
  - `base64 = "0.23"`, `rand = "0.10.4"` (`rand::rng()`, `RngExt::random`), `thiserror`,
    `tracing`.

## Design

### Module layout

```
crates/open-shen-crypto/
  Cargo.toml
  STARLIGHT-LICENSE        MIT notice for the ported Ec2b tables
  src/lib.rs               re-exports only
  src/pad.rs               XorPad, PAD_LEN
  src/mt64.rs              Mt19937_64, ClientSeed, ServerSeed, SessionSeed, session_pad
  src/ec2b/mod.rs          Ec2b, Ec2bError, generate, parse, derive_pad
  src/ec2b/aes.rs          the client's inverted AES round function
  src/ec2b/tables.rs       KEY_XORPAD, AES_XORPAD (ported), standard AES inverse tables
  src/rsa.rs               KeyId, RsaKeys, SealedRegion, SeedExchange, SeedRules, PasswordKey
  src/password.rs          hash_password, verify_password
  src/error.rs             CryptoError
  tests/vectors.rs         golden vectors below
  tests/keys/              RSA keys generated for these tests only
```

### XOR pad

```rust
pub const PAD_LEN: usize = 4096;

/// Byte i of a message is XORed with pad[i % 4096]; the offset restarts at 0 for every message.
#[derive(Clone)]
pub struct XorPad(Arc<[u8; PAD_LEN]>);

impl XorPad {
    pub fn from_bytes(bytes: [u8; PAD_LEN]) -> Self;
    pub fn as_bytes(&self) -> &[u8; PAD_LEN];
    pub fn apply(&self, data: &mut [u8]);     // in place; applying twice restores the input
}

impl fmt::Debug for XorPad { /* "XorPad(..)": key material never reaches a log */ }
```

"Message" is one KCP message, i.e. one packet frame (Starlight `Source/Starlight.Gate/Crypto/
CryptoHelper.cs`, Grasscutter `Crypto.xor`, and the official `PlayerSession::encryptPacketData`
all restart at 0). `Arc` because every session on a gate shares the region pad.

### MT19937-64 and the session pad

```rust
/// std::mt19937_64; must match the C++ engine bit for bit.
pub struct Mt19937_64 { state: [u64; 312], index: usize }

impl Mt19937_64 {
    pub fn new(seed: u64) -> Self;     // state[i] = 6364136223846793005 * (s ^ s >> 62) + i
    pub fn next_u64(&mut self) -> u64;
}

#[derive(Clone, Copy, PartialEq, Eq)] pub struct ClientSeed(pub u64);
#[derive(Clone, Copy, PartialEq, Eq)] pub struct ServerSeed(pub u64);
#[derive(Clone, Copy, PartialEq, Eq)] pub struct SessionSeed(pub u64);

impl ServerSeed {
    pub fn random() -> Self;           // rand::rng(), the OS-seeded CSPRNG
}

impl SessionSeed {
    pub const fn combine(client: ClientSeed, server: ServerSeed) -> Self; // client ^ server
    pub const fn plain(server: ServerSeed) -> Self;                       // no RSA exchange
}

pub fn session_pad(seed: SessionSeed) -> XorPad;
```

None of the seed types implement `Debug` or `Display` (agent): a seed is the key.

`session_pad` is the official `LoginHandler::genSecretKeyWithSeed`:

1. `mt = Mt19937_64::new(seed)`.
2. `mt = Mt19937_64::new(mt.next_u64())`, then discard one `mt.next_u64()`.
3. 512 times: `pad[8i..8i + 8] = mt.next_u64().to_be_bytes()`.

The official server seeds its own pad with `client ^ server`, and sends the client only
`server`; Grasscutter and AstaPS send `client ^ server` and seed with `server`. The client computes
`its seed ^ received value` either way, so both agree with it. Open Shen follows the official form
(agent): `SessionSeed::combine` for the pad, `ServerSeed` on the wire.

### Ec2b (region key)

The client receives an Ec2b blob in `client_secret_key` (`QueryRegionListHttpRsp` and the region
info, 025) and derives the pad it uses for every frame before the session pad. Any well-formed
blob works; the blob is public, sent to every client that asks.

```
offset  size   field
0       4      "Ec2b"
4       4      key length, u32 LE, 16
8       16     key
24      4      data length, u32 LE, 2048
28      2048   data
total 2076
```

```rust
pub const EC2B_LEN: usize = 2076;

#[derive(Clone)]
pub struct Ec2b(Box<[u8; EC2B_LEN]>);

impl Ec2b {
    pub fn parse(bytes: &[u8]) -> Result<Self, Ec2bError>;
    /// Deterministic: the same seed gives the same blob on every server and every start.
    pub fn generate(seed: &[u8]) -> Self;
    /// The region's key: `generate` over the region's internal name, as the client receives it.
    pub fn for_region(name: &str) -> Self;
    /// `generate` over 32 bytes from the OS random source; the region list secret only (025).
    pub fn random() -> Self;
    pub fn as_bytes(&self) -> &[u8; EC2B_LEN];
    pub fn derive_pad(&self) -> XorPad;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Ec2bError {
    #[error("ec2b blob is {0} bytes, not 2076")]
    Length(usize),
    #[error("ec2b blob does not start with Ec2b")]
    Magic,
    #[error("ec2b key length field is {0}, not 16")]
    KeyLength(u32),
    #[error("ec2b data length field is {0}, not 2048")]
    DataLength(u32),
}
```

`generate(seed)` (agent): the 2064 bytes of key plus data are the concatenation of
`SHA-256("open-shen-ec2b" || u32_le(counter) || seed)` for `counter = 0, 1, ...`, truncated;
key = the first 16, data = the rest, written into the layout above. This is Starlight's
`Ec2bKeyGen.Create` with Open Shen's own domain string. `sha2` comes in through `rsa::sha2`.

A region has one Ec2b, and every server computes it on its own (human):
`Ec2b::for_region(name)`, where `name` is the region's internal name, the one the client receives
as `RegionSimpleInfo.name` (`dev` in `[dispatch.regions.dev]`, the same name as a gate's
`[server] region`), never its display `title`. Every gate of the region and every dispatch
instance derive the same blob, so dispatch's `query_cur_region` hands out `for_region(name)` (025)
and the chosen gate decrypts the first
packet with the same pad (026). No blob is configured, stored, or carried in a heartbeat, and a
restart never changes the key. The blob is public either way: the client receives it in clear.

`derive_pad`, the client's algorithm, ported from Starlight `Libraries/Starlight.Ec2b/
Ec2bHelper.cs`:

1. `key = blob[8..24]`, `data = blob[28..2076]`.
2. Round keys: a 176-byte buffer of zeros; for `round` in 0..=10 and `i` in 0..16,
   `round_keys[16 round + i] ^= XOR over j in 0..16 of
   (AES_XORPAD[1][256 round + 16 i + j] ^ AES_XORPAD[0][256 round + 16 i + j])`.
3. `key = inverted_aes(key, round_keys)` (below), then `key[i] ^= KEY_XORPAD[i]`.
4. `acc = 0xFFFF_FFFF_FFFF_FFFF`; XOR in every little-endian u64 of `data` (256 words).
5. `seed = k1 ^ 0xCEAC_3B5A_8678_37AC ^ acc ^ k0`, where `k0`, `k1` are the key's two LE u64s.
6. `mt = Mt19937_64::new(seed)`; `pad[8i..8i + 8] = mt.next_u64().to_le_bytes()` for 512 words.

The region pad is little-endian (step 6) and the session pad big-endian; mixing them up is the
first thing to check when a vector fails.

`inverted_aes` is Starlight's `AesMhy.EncryptMhy`: AddRoundKey(0), then nine rounds of inverse
SubBytes, inverse ShiftRows, inverse MixColumns, AddRoundKey(r), then a final inverse SubBytes,
inverse ShiftRows, AddRoundKey(10). The inverse S-box, inverse ShiftRows order and the
GF(2^8) multiplications by 9, 11, 13 and 14 are standard AES (FIPS-197) and are written from the
standard, not copied (agent). `KEY_XORPAD` (16 bytes) and `AES_XORPAD` (2 x 2816 bytes) are client
constants with no other source; they are ported from Starlight `Magic.cs`, which is MIT, and the
crate carries Starlight's notice in `STARLIGHT-LICENSE`.

### RSA keys

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyId(pub u32);

pub struct RsaKeys {
    server: rsa::PrivateKey,
    clients: BTreeMap<KeyId, rsa::PublicKey>,
}

impl RsaKeys {
    pub fn load(dir: &Path) -> Result<Self, CryptoError>;
    pub fn from_parts(server: rsa::PrivateKey, clients: BTreeMap<KeyId, rsa::PublicKey>) -> Self;
    pub fn key_ids(&self) -> impl Iterator<Item = KeyId> + '_;
    pub fn has_key(&self, key: KeyId) -> bool;

    /// query_cur_region: encrypt to the client's key, sign the plaintext with the server key.
    pub fn seal_region(&self, key: KeyId, content: &[u8]) -> Result<SealedRegion, CryptoError>;

    /// GetPlayerToken: decrypt the client seed, encrypt and sign the server seed.
    pub fn exchange_seed(
        &self,
        key: KeyId,
        client_rand_key: &str,
        server: ServerSeed,
        rules: SeedRules,
    ) -> Result<SeedExchange, CryptoError>;

    /// 7.2 region config (025): chunked PKCS#1 v1.5 to the server key's own public half, unsigned.
    pub fn encrypt_to_server(&self, content: &[u8]) -> Result<Vec<u8>, CryptoError>;

    /// Public half of the server key, for sdk's key config endpoint (024).
    pub fn server_public(&self) -> rsa::PublicKey;

    /// SHA256withRSA with the server key, as `seal_region` signs; for the gate ticket (025).
    pub fn sign_server(&self, data: &[u8]) -> Vec<u8>;
}

/// Checks a `sign_server` signature; the gate passes `server_public()` (026).
pub fn verify_server(key: &rsa::PublicKey, data: &[u8], sig: &[u8]) -> bool;

pub struct SealedRegion { pub content: String, pub sign: String }        // base64, standard

pub struct SeedExchange { pub session: SessionSeed, pub server_rand_key: String, pub sign: String }

/// Official by default; `Strict` is 001 principle 3's off-by-default switch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SeedRules {
    #[default]
    Official,
    Strict, // exactly one block, and a seed under 8 bytes is `SeedTooShort`
}
```

One server private key for every key id, per key id one client public key (agent). The official
config held a pair per key id; the community key set uses one server key, and nothing needs more.

`seal_region(key, content)`, as hk4e-sources `encryptRegionInfo`, Grasscutter
`encryptAndSignRegionData` and Starlight `DispatchRsaCrypto`:

1. `public = clients[key]`, else `UnknownKeyId`; `server_key` is the loaded server key.
2. Split `content` into chunks of `public.size() - 11` bytes (PKCS#1 v1.5 overhead), encrypt each
   with `pkcs1v15_encrypt`, concatenate, base64 into `content`.
3. `sign = base64(sign_server(content))` over the plaintext.

`sign_server(data)` is `server_key.pkcs1v15_sign::<Sha256>(data)`. It cannot fail for the key
`load` accepts (RSA-2048 is far above SHA-256's minimum), so it returns the bytes and states that
invariant in its `expect`. `verify_server` is `key.pkcs1v15_verify::<Sha256>(data, sig).is_ok()`:
a bad signature is a `false`, never an error, because the caller only branches on it (025 signs
the gate ticket, 026 checks it and falls back to the cmd id on `false`).

`encrypt_to_server(content)` is step 2 of `seal_region` with `public = server_key.to_public_key()`
and no base64 or signature; the caller frames the bytes. It is what AstaPS sends 7.2 clients for
the region config (025).

`exchange_seed(key, client_rand_key, server, rules)`, as the official
`LoginHandler::genSecretSeed` and `RsaUtils::privateDecryp` (human: official rules by default):

1. `public = clients[key]`, else `UnknownKeyId`; `server_key` is the loaded server key.
2. Base64-decode `client_rand_key`; more than 512 decoded bytes is `RandKeyTooLong` (the
   official limit, `0x200`).
3. An empty ciphertext, or one that is not a whole number of `server_key.size()`-byte blocks, is
   `Rsa(rsa::Error::Decryption)`. Every block goes through `decrypt_explicit`; any block that
   fails fails the exchange.
4. The client seed is the first 8 bytes of the first block's plaintext, big-endian, zero-filled
   on the right when that plaintext is shorter. The official gate decrypts into a zeroed buffer of
   `size - 11` bytes per block and reads 8 bytes from its start, so its `> 7` length check always
   passes.
5. `wire = server.0.to_be_bytes()`; `server_rand_key = base64(public.pkcs1v15_encrypt(wire))`;
   `sign = base64(server_key.pkcs1v15_sign::<Sha256>(wire))`.
6. `session = SessionSeed::combine(client, server)`.

With a 2048-bit key the 512-byte limit allows two blocks at most. `SeedRules::Strict` keeps the
two rules stricter than the official gate behind 001 principle 3's switch (human): a ciphertext
that is not exactly one block is `Rsa(rsa::Error::Decryption)` in step 3, and a first-block
plaintext under 8 bytes is `SeedTooShort` in step 4 instead of zero-filled. The gate reads it from
`[gate] strict_seed_exchange` (026, default `false`) and passes it in 027 step 4. Grasscutter and
AstaPS decrypt `client_rand_key` as one block and read 8 bytes, so a client they log in passes
under either rule set.

When `key_id` is 0 or unknown the gate takes the official fallback (human): `SessionSeed::plain`,
the seed sent in `GetPlayerTokenRsp.secret_key_seed`, and 027 logs the login at `warn!`.

`decrypt_explicit` is PKCS#1 v1.5 decryption that reports bad padding (human: "Detect bad padding
and answer -1, as official"). `rsa` 0.10's `pkcs1v15_decrypt` uses implicit rejection: a
ciphertext with bad padding, such as a `client_rand_key` encrypted to another key, returns `Ok`
with synthetic plaintext. So the seed exchange checks the padding itself:

1. A block that is not `server_key.size()` bytes is `Rsa(rsa::Error::Decryption)`.
2. `m = rsa::hazmat::rsa_decrypt_and_check(server_key, .., c)`, blinded with `rand::rng()`, then
   `EM` = `m` as `server_key.size()` big-endian bytes.
3. `EM = 0x00 || 0x02 || PS || 0x00 || M` with `PS` at least 8 nonzero bytes, else
   `Rsa(rsa::Error::Decryption)`; the plaintext is `M`.

Any `CryptoError` from `exchange_seed` is the official -1 (027 step 4). `PasswordKey::decrypt`
keeps `pkcs1v15_decrypt`: a password encrypted to another key decrypts to junk, which then fails
the UTF-8 check or the password hash.

Neither decryption is constant time. `PasswordKey::decrypt` uses the `rsa` crate's PKCS#1 v1.5
decryption (the Marvin timing attack); `decrypt_explicit` blinds the raw RSA but scans the padding
with early exits, and its distinct error is an explicit padding oracle, the stated cost of the
explicit check the human chose. Non-constant-time RSA is accepted (human): with the
community keys the server and password keys are public already. A deployment on private keys
revisits both with a constant-time decryption.

sdk password decryption (the client encrypts the login password with a separate key pair):

```rust
pub struct PasswordKey(rsa::PrivateKey);

impl PasswordKey {
    pub fn load(path: &Path) -> Result<Self, CryptoError>;
    /// Base64 PKCS#1 v1.5 ciphertext to the UTF-8 password.
    pub fn decrypt(&self, ciphertext: &str) -> Result<String, CryptoError>;
    /// The half the patched client encrypts with, for sdk's key config endpoint (024).
    pub fn public(&self) -> rsa::PublicKey;
}
```

### Key files

The community key set is committed under `resources/keys/` in the layout below (human: "Key files
under `resources/`, no linking"). `crypto.keys_dir` (022 loads it) defaults to `resources/keys` and
an operator overrides it with a directory of private keys in the same layout. Loading stays file
based through `RsaKeys::load(dir)`: no server depends on `open-shen-client`, which embeds the same
files as its fallback (077).

```
<keys_dir>/
  server.pem | server.der        required by dispatch and gate: PKCS#8 or PKCS#1 private key
  client/<key id>.pem | .der     one per key id: SPKI or PKCS#1 public key, or a private key
                                 whose public half is used
  password.pem | password.der    required by sdk only (PasswordKey)
```

Format detection: a file whose first bytes are `-----BEGIN` is PEM and is tried as PKCS#8 then
PKCS#1 by its label; anything else is DER, tried as PKCS#8 private, SPKI public, PKCS#1 private,
PKCS#1 public in that order. A `client/` file name that is not `<decimal u32>.<pem|der>` is
`KeyName`, an error at startup rather than a silently missing key (agent). Two files for one key
id are `DuplicateKeyId`; `server.pem` beside `server.der` is `DuplicateServerKey` (agent). A
server key whose modulus is not 2048 bits or whose public exponent is not 65537 is
`ServerKeyShape`: the patched client stores the server key in a fixed 2048-bit slot
(Starlight-Patch overwrites a 268-byte key body), so a larger key loads here and breaks every
client. The password key keeps any size; the client takes it as XML.

The official RSA private keys do not exist outside the official servers, so every deployment needs
a patched 7.2 client that trusts its keys (077). The committed files come, byte-identical, from:

| Source | `resources/keys/` |
|---|---|
| Grasscutter `src/main/resources/keys/SigningKey.der` | `server.der` |
| Grasscutter `src/main/resources/keys/game_keys/<id>_Pub.der` (ids 2 to 5) | `client/<id>.der` |
| AstaPS `src/main/resources/keys/private_key.der` | `password.der` |

The patch's SDK key is the public half of AstaPS's `private_key.der`, not of Grasscutter's
`auth_private-key.der` (a different key); with the wrong file sdk cannot decrypt the password a
patched client sends (023). Its SHA-256 is
`9529cd2006ed7b4cfef4599ad7dc81942dbfaf3f478b85156afa94d03c01a446`.

Grasscutter's `dispatchSeed.bin` and `dispatchKey.bin` are an Ec2b blob and its pad; Open Shen
derives its own blob per region instead (`for_region`), and the client accepts any blob.

### Passwords

```rust
/// PHC string, $argon2id$v=19$m=19456,t=2,p=1$..., salt from the OS random source.
pub fn hash_password(password: &str) -> Result<String, CryptoError>;

/// Ok(false) for a wrong password; Err only for a stored hash that does not parse.
pub fn verify_password(password: &str, phc: &str) -> Result<bool, CryptoError>;
```

Parameters are `argon2`'s defaults, which are the OWASP minimum and the values Starlight's
`Argon2Crypto` used (agent). A stored hash carries its own parameters, so raising them later only
affects new hashes. Each call takes tens of milliseconds; sdk runs them in `spawn_blocking`
(023). The PHC string format replaces Starlight's custom `argon2id$hash$salt` form.

### Errors

```rust
#[derive(Debug, thiserror::Error)]
pub enum CryptoError {
    #[error("ec2b: {0}")]
    Ec2b(#[from] Ec2bError),
    #[error("reading {path}: {source}")]
    KeyIo { path: PathBuf, #[source] source: io::Error },
    #[error("{path} is not an RSA key in a supported encoding")]
    KeyFormat { path: PathBuf },
    #[error("{0} is not named <key id>.pem or <key id>.der")]
    KeyName(PathBuf),
    #[error("key id {0:?} has more than one file")]
    DuplicateKeyId(KeyId),
    #[error("no server key in {0}")]
    MissingServerKey(PathBuf),
    #[error("{0} holds both server.pem and server.der")]
    DuplicateServerKey(PathBuf),
    #[error("server key must be RSA-2048 with e = 65537, the size the 7.x client stores; got {bits} bits")]
    ServerKeyShape { bits: usize },
    #[error("no client key for key id {0:?}")]
    UnknownKeyId(KeyId),
    #[error("base64: {0}")]
    Base64(#[from] base64::DecodeError),
    #[error("client rand key decodes to {0} bytes, over 512")]
    RandKeyTooLong(usize),
    #[error("decrypted client seed is {0} bytes, under 8")]
    SeedTooShort(usize),
    #[error("rsa: {0}")]
    Rsa(#[from] rsa::Error),
    #[error("password hash: {0}")]
    PasswordHash(String),
    #[error("decrypted password is not UTF-8")]
    PasswordUtf8,
}
```

`PasswordHash` holds the `password_hash::Error` display text because that type's API moved
between releases (agent; revisit with `#[from]` once the pinned version's error type is checked).

## Persistence

None here. sdk stores the PHC strings (014's `password_hash` column).

## Events and intents

None.

## Packets

None handled. The values produced here travel in `GetPlayerTokenReq.client_rand_key`,
`GetPlayerTokenRsp.server_rand_key`, `.sign`, `.secret_key_seed` (027) and the dispatch HTTP
bodies (025).

## Data

None.

## Tests

Golden vectors, all computed on 2026-11-16 by running Starlight's own `Ec2bHelper` and
`Mt19937_64` (a scratch .NET program over the unmodified Starlight sources), and cross-checked
against Grasscutter's shipped key files where noted:

- `Mt19937_64::new(5489)`, 10 000th output: `9981545732273789042` (the C++ standard's check).
- `session_pad(SessionSeed(0))`: first 16 bytes `00d553eb7a1b830f3c9b3239e4b40977`, SHA-256
  `4e9e927e41b4a46e746dd83cbead2819be86f3c841a62581d41d538479e3a51e`.
- `session_pad(SessionSeed(0x0123456789ABCDEF))`: first 16 `d88d9e32f92a4309381f36b62916185c`,
  SHA-256 `178eb674152c801822ff41fe7f2b734f4c03050bc62383fe52a3d2e52e5dfb98`.
- `session_pad(SessionSeed(11468049314633205968))`: first 16 `a15408f45fbdffdf97418e1dd75830a9`,
  SHA-256 `6469a0786dcf191e4f7794aaf839c4f20e8c9b98574f4fd1b4d2b128a987296a`; equals
  Grasscutter's `secretKey.bin`, the pad of its `ENCRYPT_SEED`.
- `Ec2b::generate(b"dev")`: blob SHA-256
  `27e1469cc34c82b98c3b786c6c4cfa3a4d4b348677d28e135aa9ac4f6406ef48`, key
  `7b43ab11ca299656853bab3cd005156b`.
- `Ec2b::generate(b"dev").derive_pad()`: first 16 `c0cda6ba295e09648ea0440a59fabd7f`, SHA-256
  `d0179060fb26f0b9a4503710e19b6eb3352ef7a2fd370cf15de0e40f62d70854`.
- Grasscutter's `dispatchSeed.bin` through Starlight's derive: SHA-256
  `20f0d259406a01c02c55bfdc57f69c90c1257222d721a141ccbe55ccfaa77eb0`, equal to Grasscutter's
  `dispatchKey.bin`. This proves the ported derive is the client's; it is not a committed test,
  since the file is not ours.

Unit tests:

- `pad.rs`: `applying_a_pad_twice_restores_the_message`,
  `pad_offset_restarts_at_zero_for_each_message`, `messages_longer_than_the_pad_wrap_around`,
  `debug_output_does_not_contain_key_bytes`.
- `mt64.rs`: `mt19937_64_matches_the_cpp_standard_check_value`,
  `session_pad_matches_the_golden_vectors`, `session_pad_is_big_endian`,
  `session_seed_combines_client_and_server_by_xor`.
- `ec2b`: `generate_is_deterministic_for_a_seed`, `generate_matches_the_golden_blob`,
  `for_region_is_generate_over_the_region_name` (`for_region("dev")` equals the golden blob),
  `generated_blob_parses`, `derive_pad_matches_the_golden_vector`, `parse_rejects_a_short_blob`,
  `parse_rejects_a_bad_magic`, `parse_rejects_wrong_length_fields`,
  `inverted_aes_tables_match_fips_197` (inverse S-box and GF multiplications against values
  computed from the field definition).
- `rsa.rs` (keys in `tests/keys/`, one 2048-bit server key and client keys 2 and 3):
  `seal_region_chunks_to_the_key_size_minus_eleven`,
  `sealed_region_decrypts_with_the_client_private_key`,
  `region_signature_verifies_with_the_server_public_key`,
  `exchange_recovers_the_client_seed_and_combines_it`,
  `server_rand_key_decrypts_to_the_big_endian_server_seed`,
  `exchange_signature_covers_the_server_seed_bytes`, `exchange_with_an_unknown_key_id_fails`,
  `exchange_rejects_a_rand_key_over_512_bytes`,
  `official_rules_zero_fill_a_seed_under_8_bytes`, `strict_rules_reject_a_seed_under_8_bytes`,
  `official_rules_read_the_seed_from_the_first_of_two_blocks` (a first block under 8 bytes is
  zero-filled, not topped up from the second),
  `official_rules_reject_a_rand_key_that_is_not_whole_blocks` (257, 300 and 511 bytes),
  `official_rules_check_the_padding_of_every_block`, `strict_rules_reject_a_two_block_rand_key`,
  `exchange_rejects_an_empty_rand_key` (both rule sets),
  `exchange_rejects_a_rand_key_encrypted_to_another_key`,
  `exchange_rejects_a_rand_key_shorter_than_the_server_key` (a ciphertext with a leading zero byte
  decrypts in full and fails with that byte stripped),
  `exchange_checks_the_pkcs1_padding_explicitly` (hand-built `EM`s through raw RSA: the minimum
  8-byte `PS` decrypts; a nonzero first byte, block type 1, no separator and a 7-byte `PS` fail),
  `load_reads_pem_and_der_in_pkcs1_and_pkcs8`, `load_rejects_a_client_file_without_a_key_id`,
  `load_rejects_two_files_for_one_key_id`, `load_rejects_both_server_pem_and_der`,
  `load_without_a_server_key_fails`,
  `load_rejects_a_server_key_that_is_not_rsa_2048`,
  `password_key_decrypts_a_client_encrypted_password`,
  `encrypt_to_server_decrypts_with_the_server_private_key`,
  `sign_server_verifies_with_the_server_public_key`,
  `verify_server_rejects_an_altered_message`, `verify_server_rejects_another_keys_signature`,
  `server_public_is_the_public_half_of_the_server_key`,
  `committed_password_key_is_the_astaps_key` (SHA-256 of `resources/keys/password.der` above).
- `password.rs`: `hash_produces_an_argon2id_phc_string_with_default_parameters`,
  `verify_accepts_the_right_password`, `verify_rejects_a_wrong_password`,
  `verify_reports_a_malformed_hash_as_an_error`, `two_hashes_of_one_password_differ_by_salt`.

In-game checks, recorded on `crates/open-shen-crypto/src/INDEX.md` under `rsa.rs`, `ec2b/mod.rs`
and `mt64.rs` (they run once 025, 026 and 027 exist):

- [ ] **In-game:** with the default `keys_dir` and the patched 7.2 client (077, M0), start the
  client against dispatch; the region list loads and the login screen offers the region (the
  client accepted the Ec2b blob and the signed region payload).
- [ ] **In-game:** log in fresh; the gate log shows the first frame after `GetPlayerTokenRsp`
  decoding under the session pad, and the avatar spawns.
- [ ] **In-game:** with `[gate] strict_seed_exchange = true`, log in fresh; the login gets past
  `GetPlayerTokenRsp` and the avatar spawns (this checks whether the 7.2 client sends one
  block and an 8-byte seed).
- [ ] **In-game:** with two gates in one region, log in until each gate has been chosen once;
  both logins get past `GetPlayerTokenReq` (every server derived the same region Ec2b).
- [ ] **In-game:** register an account through the sdk page, log out, log in with the same
  password; the login succeeds, and a wrong password is refused with the client's error prompt.

## References

- Starlight: `Libraries/Starlight.Ec2b/Ec2bHelper.cs` (derive), `Ec2bKeyGen.cs` (blob layout and
  seeded generation), `AesMhy.cs` (`EncryptMhy`), `Magic.cs` (tables), `Mt19937_64.cs`;
  `Libraries/Starlight.Crypto/DispatchRsaCrypto.cs` (chunked encrypt, SHA-256 signature),
  `RsaKeyLoader.cs` (PEM and DER detection), `RsaCrypto.cs` (password decrypt),
  `Argon2Crypto.cs` (parameters); `Source/Starlight.Gate/Crypto/CryptoHelper.cs` (XOR).
- Starlight (kitkat-multiverse): `Libraries/Starlight.Crypto.Client/ClientCrypto.cs` (generates
  only 2048-bit keys).
- Starlight-Patch: `src/patches/encryption.rs` (`KEY_SIZE`, the fixed server key slot).
- hk4e-sources (under `data/jenkins/jenkins_hk4e/workspace/hk4e_3.4_dev/`):
  `gateserver/src/service/login_handler.cpp` (`genSecretSeed`: 512-byte limit, big-endian seeds,
  `client ^ server`, plain fallback; `genSecretKeyWithSeed`: the pad),
  `gateserver/src/network/player_session.cpp` (`encryptPacketData`, `encryptFirstPacketData`),
  `dispatch/src` (`encryptRegionInfo`, per key id RSA config).
- Grasscutter: `src/main/java/emu/grasscutter/utils/Crypto.java` (`generateEncryptKeyAndSeed`,
  `encryptAndSignRegionData`, key file loading), `src/main/java/emu/grasscutter/server/packet/
  recv/HandlerGetPlayerTokenReq.java` (seed exchange), `src/main/resources/keys/` (community keys).
- AstaPS: `src/main/java/emu/grasscutter/utils/Crypto.java` (`generateKeyFromSeed`),
  `src/main/java/emu/grasscutter/server/packet/recv/HandlerGetPlayerTokenReq.java`,
  `src/main/java/emu/grasscutter/utils/algorithms/MersenneTwister64.java`.

## Tasks

- [x] Create `crates/open-shen-crypto` with `Cargo.toml`, `src/lib.rs`, `STARLIGHT-LICENSE` and an
  `INDEX.md` in one change; add the workspace dependencies in sorted position.
- [x] `pad.rs`: tests, then `XorPad`.
- [x] `mt64.rs`: the standard check value and the three pad vectors as failing tests, then the
  engine and `session_pad`.
- [x] `ec2b/tables.rs`: port `KEY_XORPAD` and `AES_XORPAD` from Starlight; write the inverse AES
  tables from FIPS-197 with their test.
- [x] `ec2b/aes.rs` and `ec2b/mod.rs`: golden tests first (`generate`, `for_region`,
  `derive_pad`), then the code.
- [x] Generate the test keys into `tests/keys/` with `openssl` (2048-bit, PKCS#8 and PKCS#1
  copies), note the command in the crate's `INDEX.md`.
- [x] `rsa.rs`: `load` tests, then loading; `sign_server` and `verify_server` tests, then both;
  `seal_region`, `exchange_seed` and `encrypt_to_server` tests, then all three; `PasswordKey`; the
  public-half accessors.
- [x] Commit the community key set under `resources/keys/` from the sources above, with the
  password key pin test.
- [x] `password.rs`, tests first.
- [x] Record the in-game checks in `INDEX.md`; run the full gate.
- [x] `exchange_seed`: explicit padding check through `decrypt_explicit`, tests first.
- [x] `exchange_seed`: the official block and seed rules by default, the strict ones behind
  `SeedRules::Strict`, tests first; describe `strict_seed_exchange` in 026 and 027.

## Open questions

None.

## Progress

- [11-16-2026] (05:55:40) All tasks built; the gate passes. `tracing` was left out of the crate
  because nothing here logs. With both `server.pem` and `server.der` present, `load` takes the PEM.
  The golden vectors live in `tests/vectors.rs`; `committed_key_set_loads_with_key_ids_2_to_5`
  also loads `resources/keys/` as a whole.
- [11-16-2026] (06:06:35) Review fixes: a 512-byte `client_rand_key` test pins the limit from the
  accepted side, the two decrypt calls carry the implicit-rejection trap, and the test key
  commands in the crate `INDEX.md` now reproduce every file. The implicit rejection itself is an
  open question above; nothing was changed in how decryption fails.
- [11-16-2026] (06:16:54) Cross-branch review: `load` now refuses `server.pem` beside `server.der`
  with `DuplicateServerKey` instead of taking the PEM. The 027 mismatch over implicit rejection
  is added to the open question; decryption is unchanged.
- [11-16-2026] (12:35:53) The implicit rejection question is answered: `exchange_seed` now checks
  the PKCS#1 v1.5 padding through `decrypt_explicit` (raw RSA behind `rsa`'s `hazmat` feature,
  enabled in this crate's `Cargo.toml` only) and fails with `Rsa(Decryption)`. 027 step 4 already
  matched and is unchanged. `PasswordKey::decrypt` still uses implicit rejection.
- [11-16-2026] (12:42:27) Review fixes: a test pins the one-block length rule; the dependency
  note lists the raw RSA and `BoxedUint` calls; the timing paragraph covers `decrypt_explicit`.
  The official decrypt takes several blocks and never fails a short seed; that difference is
  written into the design and asked as an open question, with the code unchanged.
- [11-16-2026] (13:17:47) Cross-branch review: the one-block and 8-byte rules are live by default
  where 001 principle 3 wants stricter-than-official checks behind an off-by-default switch. The
  official decrypt was reread and matches the design text; the switch is added to the open
  question as the recommended answer, with the code unchanged until it is decided.
- [11-16-2026] (13:43:07) The seed rules question is answered (human): `exchange_seed` takes
  `SeedRules`, `Official` by default (any whole number of blocks, every block's padding checked,
  the seed zero-filled from the first block), `Strict` for one block and an 8-byte seed. 026
  carries `[gate] strict_seed_exchange` and 027 step 4 passes it; the gate passes.
- [11-16-2026] (13:49:42) Review fixes: tests now pin the whole-block rule (257, 300 and 511
  bytes fail) and the zero-filled short first block of two; `seed_rules_default_to_official` is
  dropped (it passed against the stub); the strict in-game check no longer states the 7.2
  client's block count as fact. The gate passes.
- [11-16-2026] (14:36:15) Cross-branch review: the official decrypt and seed limits were rechecked
  and match. Turning `SeedRules` into a `bool` like `KcpConfig`'s switches is rejected: the
  config side already matches (026's `strict_seed_exchange` is a `bool` beside `pin_peer_address`),
  `RsaKeys` has no config to carry it, and `rust.md` puts enums over boolean arguments. No code
  change.
