use std::io;
use std::path::PathBuf;

use crate::ec2b::Ec2bError;
use crate::rsa::KeyId;

#[derive(Debug, thiserror::Error)]
pub enum CryptoError {
    #[error("ec2b: {0}")]
    Ec2b(#[from] Ec2bError),
    #[error("reading {path}: {source}")]
    KeyIo {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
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
    #[error(
        "server key must be RSA-2048 with e = 65537, the size the 7.x client stores; \
         got {bits} bits"
    )]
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
