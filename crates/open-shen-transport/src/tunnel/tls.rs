use std::sync::Arc;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, ring};
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, PeerIncompatible, SignatureScheme};
use sha2::{Digest, Sha256};

use crate::tunnel::TunnelError;

/// The only name the game's certificate carries; the gate checks the pin, never the name.
pub(crate) const CERT_NAME: &str = "open-shen-tunnel";

/// Generated once per game process; the private key never leaves memory.
pub struct TunnelIdentity {
    server_config: Arc<rustls::ServerConfig>,
    cert_sha256: [u8; 32],
}

impl TunnelIdentity {
    /// A fresh self-signed ECDSA P-256 certificate.
    pub fn generate() -> Result<Self, TunnelError> {
        let certified = rcgen::generate_simple_self_signed(vec![CERT_NAME.to_owned()])?;
        let cert = certified.cert.der().clone();
        let cert_sha256 = Sha256::digest(&cert).into();
        let key = PrivatePkcs8KeyDer::from(certified.signing_key.serialize_der());
        let server_config = rustls::ServerConfig::builder_with_provider(provider())
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .with_no_client_auth()
            .with_single_cert(vec![cert], key.into())?;
        Ok(Self {
            server_config: Arc::new(server_config),
            cert_sha256,
        })
    }

    pub fn cert_sha256(&self) -> [u8; 32] {
        self.cert_sha256
    }

    pub(crate) fn server_config(&self) -> Arc<rustls::ServerConfig> {
        self.server_config.clone()
    }
}

/// Gate side: accepts exactly the certificate whose SHA-256 `tunnel.open` returned.
#[derive(Debug)]
pub(crate) struct PinnedVerifier {
    cert_sha256: [u8; 32],
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for PinnedVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let presented: [u8; 32] = Sha256::digest(end_entity).into();
        if constant_time_eq(&presented, &self.cert_sha256) {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::InvalidCertificate(
                rustls::CertificateError::ApplicationVerificationFailure,
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(PeerIncompatible::Tls12NotOffered.into())
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let algorithms = &self.provider.signature_verification_algorithms;
        rustls::crypto::verify_tls13_signature(message, cert, dss, algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn provider() -> Arc<CryptoProvider> {
    Arc::new(ring::default_provider())
}

fn constant_time_eq(left: &[u8; 32], right: &[u8; 32]) -> bool {
    let difference = left.iter().zip(right).fold(0, |acc, (l, r)| acc | (l ^ r));
    difference == 0
}

pub(crate) fn client_config(cert_sha256: [u8; 32]) -> Arc<rustls::ClientConfig> {
    let verifier = PinnedVerifier {
        cert_sha256,
        provider: provider(),
    };
    let config = rustls::ClientConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .expect("the ring provider supports TLS 1.3")
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    Arc::new(config)
}

#[cfg(test)]
mod tests {
    use rustls::internal::msgs::codec::Codec;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio_rustls::{TlsAcceptor, TlsConnector};

    use super::*;

    /// Runs a handshake over a duplex stream and echoes one byte through it.
    async fn handshake(identity: &TunnelIdentity, pin: [u8; 32]) -> Result<(), std::io::Error> {
        let (client_io, server_io) = tokio::io::duplex(64 * 1024);
        let acceptor = TlsAcceptor::from(identity.server_config());
        let server = tokio::spawn(async move {
            let mut stream = acceptor.accept(server_io).await?;
            let mut byte = [0];
            stream.read_exact(&mut byte).await?;
            stream.write_all(&byte).await?;
            stream.flush().await
        });
        let connector = TlsConnector::from(client_config(pin));
        let name = ServerName::try_from(CERT_NAME).unwrap();
        let mut stream = connector.connect(name, client_io).await?;
        stream.write_all(&[7]).await?;
        let mut byte = [0];
        stream.read_exact(&mut byte).await?;
        assert_eq!(byte, [7]);
        server.await.unwrap()
    }

    #[tokio::test]
    async fn pinned_verifier_accepts_the_pinned_certificate() {
        let identity = TunnelIdentity::generate().unwrap();
        handshake(&identity, identity.cert_sha256()).await.unwrap();
    }

    #[tokio::test]
    async fn pinned_verifier_refuses_any_other_certificate() {
        let identity = TunnelIdentity::generate().unwrap();
        let other = TunnelIdentity::generate().unwrap();
        let error = handshake(&identity, other.cert_sha256()).await.unwrap_err();
        let tls = error
            .get_ref()
            .and_then(|inner| inner.downcast_ref::<rustls::Error>());
        assert!(
            matches!(tls, Some(rustls::Error::InvalidCertificate(_))),
            "{error}"
        );
    }

    #[test]
    fn pinned_verifier_refuses_tls12_signatures() {
        let identity = TunnelIdentity::generate().unwrap();
        let verifier = PinnedVerifier {
            cert_sha256: identity.cert_sha256(),
            provider: Arc::new(ring::default_provider()),
        };
        let scheme = u16::from(SignatureScheme::ECDSA_NISTP256_SHA256).to_be_bytes();
        let encoded = [scheme[0], scheme[1], 0, 1, 0];
        let dss = DigitallySignedStruct::read_bytes(&encoded).unwrap();
        let cert = CertificateDer::from(vec![0u8; 8]);
        assert!(
            verifier
                .verify_tls12_signature(b"msg", &cert, &dss)
                .is_err()
        );
    }

    #[test]
    fn each_identity_has_a_fresh_fingerprint() {
        let first = TunnelIdentity::generate().unwrap();
        let second = TunnelIdentity::generate().unwrap();
        assert_ne!(first.cert_sha256(), second.cert_sha256());
    }
}
