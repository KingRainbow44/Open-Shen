use std::fmt;
use std::io;
use std::net::SocketAddr;
#[cfg(unix)]
use std::path::{Path, PathBuf};
use std::str::FromStr;

use rustls::pki_types::ServerName;
use tokio::io::{AsyncRead, AsyncWrite, DuplexStream};
use tokio::net::{TcpListener, TcpStream};
#[cfg(unix)]
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::mpsc;
use tokio_rustls::{TlsAcceptor, TlsConnector};
#[cfg(unix)]
use tracing::{debug, warn};

#[cfg(unix)]
use crate::hub::server::SOCKET_MODE;
use crate::identity::{Region, ServerId};
use crate::in_process::{InProcessBus, TunnelSlot};
use crate::tunnel::TunnelError;
use crate::tunnel::tls::{self, CERT_NAME, TunnelIdentity};

const DUPLEX_BUFFER: usize = 256 * 1024;
const MEMORY_BACKLOG: usize = 16;

/// Any of the streams a tunnel runs over, boxed so one handshake serves them all.
pub(crate) trait Stream: AsyncRead + AsyncWrite + Unpin + Send + 'static {}

impl<S: AsyncRead + AsyncWrite + Unpin + Send + 'static> Stream for S {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TunnelEndpoint {
    Tcp(SocketAddr),
    /// `tcp:<host>:<port>`, resolved at every dial; advertise only, never bound.
    TcpHost {
        host: String,
        port: u16,
    },
    #[cfg(unix)]
    Unix(PathBuf),
    /// Key in `InProcessBus::tunnels`; written `mem:<region>/<game id>`.
    Memory {
        region: Region,
        game: ServerId,
    },
}

impl FromStr for TunnelEndpoint {
    type Err = TunnelError;

    fn from_str(text: &str) -> Result<Self, TunnelError> {
        let bad = || TunnelError::BadEndpoint(text.to_owned());
        let (scheme, rest) = text.split_once(':').ok_or_else(bad)?;
        match scheme {
            "tcp" => match rest.parse() {
                Ok(address) => Ok(Self::Tcp(address)),
                Err(_) => host_endpoint(rest).ok_or_else(bad),
            },
            #[cfg(unix)]
            "unix" if !rest.is_empty() => Ok(Self::Unix(PathBuf::from(rest))),
            "mem" => {
                let (region, game) = rest.split_once('/').ok_or_else(bad)?;
                let region = Region::new(region).map_err(|_| bad())?;
                let game = game.parse().ok().and_then(ServerId::new).ok_or_else(bad)?;
                Ok(Self::Memory { region, game })
            }
            _ => Err(bad()),
        }
    }
}

impl fmt::Display for TunnelEndpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tcp(address) => write!(f, "tcp:{address}"),
            Self::TcpHost { host, port } => write!(f, "tcp:{host}:{port}"),
            #[cfg(unix)]
            Self::Unix(path) => write!(f, "unix:{}", path.display()),
            Self::Memory { region, game } => write!(f, "mem:{}/{}", region.as_str(), game.get()),
        }
    }
}

/// `<host>:<port>`; a numeric last label is a mistyped IP, refused rather than looked up.
fn host_endpoint(text: &str) -> Option<TunnelEndpoint> {
    let (host, port) = text.rsplit_once(':')?;
    if port.is_empty() || !port.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let port = port.parse().ok()?;
    let label_ok = |label: &str| {
        let allowed = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_';
        !label.is_empty() && label.bytes().all(allowed)
    };
    let last = host.rsplit('.').next()?;
    if !host.split('.').all(label_ok) || last.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(TunnelEndpoint::TcpHost {
        host: host.to_owned(),
        port,
    })
}

impl TunnelEndpoint {
    /// Both run TLS and carry the pin.
    pub(crate) fn is_tcp(&self) -> bool {
        matches!(self, Self::Tcp(_) | Self::TcpHost { .. })
    }

    pub(crate) fn tcp_port(&self) -> Option<u16> {
        match self {
            Self::Tcp(address) => Some(address.port()),
            Self::TcpHost { port, .. } => Some(*port),
            _ => None,
        }
    }

    /// Gate side; `pin` is the certificate fingerprint a `tcp:` endpoint must present.
    pub(crate) async fn dial(
        &self,
        bus: Option<&InProcessBus>,
        pin: Option<[u8; 32]>,
    ) -> Result<Box<dyn Stream>, TunnelError> {
        let dial_error = |source| TunnelError::Dial {
            endpoint: self.to_string(),
            source,
        };
        match self {
            Self::Tcp(address) => {
                let pin = pin.ok_or(TunnelError::BadPin)?;
                let tcp = TcpStream::connect(address).await.map_err(dial_error)?;
                tls_dial(tcp, pin).await
            }
            Self::TcpHost { host, port } => {
                let pin = pin.ok_or(TunnelError::BadPin)?;
                let address = (host.as_str(), *port);
                let tcp = TcpStream::connect(address).await.map_err(dial_error)?;
                tls_dial(tcp, pin).await
            }
            #[cfg(unix)]
            Self::Unix(path) => {
                let stream = UnixStream::connect(path).await.map_err(dial_error)?;
                Ok(Box::new(stream))
            }
            Self::Memory { region, game } => {
                let bus = bus.ok_or_else(|| TunnelError::BadEndpoint(self.to_string()))?;
                let refused = || dial_error(io::ErrorKind::ConnectionRefused.into());
                let listener = bus.tunnel(&(region.clone(), *game)).ok_or_else(refused)?;
                let (local, remote) = tokio::io::duplex(DUPLEX_BUFFER);
                listener.send(remote).await.map_err(|_| refused())?;
                Ok(Box::new(local))
            }
        }
    }

    /// Game side; `identity` serves the TLS of a `tcp:` endpoint.
    pub(crate) async fn bind(
        &self,
        bus: Option<&InProcessBus>,
        identity: &TunnelIdentity,
    ) -> Result<Bound, TunnelError> {
        match self {
            Self::Tcp(address) => Ok(Bound::Tcp {
                listener: TcpListener::bind(address).await?,
                acceptor: TlsAcceptor::from(identity.server_config()),
            }),
            Self::TcpHost { .. } => Err(TunnelError::BadEndpoint(self.to_string())),
            #[cfg(unix)]
            Self::Unix(path) => Ok(Bound::Unix(UnixSocket::bind(path).await?)),
            Self::Memory { region, game } => {
                let bus = bus.ok_or_else(|| TunnelError::BadEndpoint(self.to_string()))?;
                let (sender, streams) = mpsc::channel(MEMORY_BACKLOG);
                let slot = bus.register_tunnel((region.clone(), *game), sender);
                let slot = slot.ok_or_else(|| io::Error::from(io::ErrorKind::AddrInUse))?;
                Ok(Bound::Memory {
                    streams,
                    _slot: slot,
                })
            }
        }
    }
}

async fn tls_dial(tcp: TcpStream, pin: [u8; 32]) -> Result<Box<dyn Stream>, TunnelError> {
    tcp.set_nodelay(true)?;
    let name = ServerName::try_from(CERT_NAME).expect("CERT_NAME is a DNS name");
    let connector = TlsConnector::from(tls::client_config(pin));
    let stream = connector.connect(name, tcp).await.map_err(tls_error)?;
    Ok(Box::new(stream))
}

fn tls_error(error: io::Error) -> TunnelError {
    let tls = error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<rustls::Error>());
    match tls {
        Some(tls) => TunnelError::Tls(tls.clone()),
        None => TunnelError::Io(error),
    }
}

pub(crate) enum Bound {
    Tcp {
        listener: TcpListener,
        acceptor: TlsAcceptor,
    },
    #[cfg(unix)]
    Unix(UnixSocket),
    Memory {
        streams: mpsc::Receiver<DuplexStream>,
        _slot: TunnelSlot,
    },
}

/// Removes its socket file on drop, so a restarted game can bind the same path.
#[cfg(unix)]
pub(crate) struct UnixSocket {
    listener: UnixListener,
    path: PathBuf,
}

#[cfg(unix)]
impl UnixSocket {
    /// Takes over a stale socket file a crashed game left, never a live one or a regular file.
    async fn bind(path: &Path) -> io::Result<Self> {
        use std::os::unix::fs::{FileTypeExt, PermissionsExt};

        if path.exists() {
            match UnixStream::connect(path).await {
                Ok(_) => return Err(io::ErrorKind::AddrInUse.into()),
                Err(error) if error.kind() != io::ErrorKind::ConnectionRefused => {
                    return Err(error);
                }
                Err(_) => {}
            }
            if !std::fs::symlink_metadata(path)?.file_type().is_socket() {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            debug!("removing the stale tunnel socket {}", path.display());
            std::fs::remove_file(path)?;
        }
        let listener = UnixListener::bind(path)?;
        let socket = Self {
            listener,
            path: path.to_owned(),
        };
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(SOCKET_MODE))?;
        Ok(socket)
    }
}

#[cfg(unix)]
impl Drop for UnixSocket {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_file(&self.path) {
            warn!(
                "could not remove the tunnel socket {}: {error}",
                self.path.display()
            );
        }
    }
}

/// An accepted stream whose TLS handshake, if any, runs on the connection's own task.
pub(crate) enum Accepted {
    Tls(TcpStream, TlsAcceptor),
    Plain(Box<dyn Stream>),
}

impl Bound {
    /// What `tunnel.open` advertises when the config names nothing else: a `tcp:` port 0 resolved.
    pub(crate) fn local_endpoint(&self, listen: &TunnelEndpoint) -> io::Result<TunnelEndpoint> {
        match self {
            Self::Tcp { listener, .. } => listener.local_addr().map(TunnelEndpoint::Tcp),
            #[cfg(unix)]
            Self::Unix(_) => Ok(listen.clone()),
            Self::Memory { .. } => Ok(listen.clone()),
        }
    }

    pub(crate) async fn accept(&mut self) -> io::Result<Accepted> {
        match self {
            Self::Tcp { listener, acceptor } => {
                let (stream, _) = listener.accept().await?;
                stream.set_nodelay(true)?;
                Ok(Accepted::Tls(stream, acceptor.clone()))
            }
            #[cfg(unix)]
            Self::Unix(socket) => {
                let (stream, _) = socket.listener.accept().await?;
                Ok(Accepted::Plain(Box::new(stream)))
            }
            Self::Memory { streams, .. } => match streams.recv().await {
                Some(stream) => Ok(Accepted::Plain(Box::new(stream))),
                None => Err(io::ErrorKind::BrokenPipe.into()),
            },
        }
    }
}

impl Accepted {
    pub(crate) async fn finish(self) -> Result<Box<dyn Stream>, TunnelError> {
        match self {
            Self::Tls(stream, acceptor) => {
                let stream = acceptor.accept(stream).await.map_err(tls_error)?;
                Ok(Box::new(stream))
            }
            Self::Plain(stream) => Ok(stream),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints_parse_and_print_back() {
        let texts = [
            "tcp:10.0.0.5:22301",
            "tcp:[::1]:22301",
            "tcp:eu-game-1:22301",
            "tcp:game_1.region.internal:22301",
            "mem:dev/3",
        ];
        for text in texts {
            let endpoint: TunnelEndpoint = text.parse().unwrap();
            assert_eq!(endpoint.to_string(), text);
        }
        let memory = TunnelEndpoint::Memory {
            region: Region::new("dev").unwrap(),
            game: ServerId::new(3).unwrap(),
        };
        assert_eq!("mem:dev/3".parse::<TunnelEndpoint>().unwrap(), memory);
    }

    #[test]
    fn host_name_endpoints_keep_their_host_and_port() {
        let endpoint: TunnelEndpoint = "tcp:eu-game-1:22301".parse().unwrap();
        let expected = TunnelEndpoint::TcpHost {
            host: "eu-game-1".to_owned(),
            port: 22301,
        };
        assert_eq!(endpoint, expected);
        let ip: TunnelEndpoint = "tcp:127.0.0.1:22301".parse().unwrap();
        assert!(matches!(ip, TunnelEndpoint::Tcp(_)));
    }

    #[tokio::test]
    async fn a_host_name_endpoint_is_never_bound() {
        let identity = TunnelIdentity::generate().unwrap();
        let endpoint: TunnelEndpoint = "tcp:localhost:0".parse().unwrap();
        let bound = endpoint.bind(None, &identity).await;
        assert!(matches!(bound, Err(TunnelError::BadEndpoint(_))));
    }

    #[tokio::test]
    async fn a_host_name_endpoint_resolves_when_dialed() {
        let identity = TunnelIdentity::generate().unwrap();
        let listen: TunnelEndpoint = "tcp:127.0.0.1:0".parse().unwrap();
        let mut bound = listen.bind(None, &identity).await.unwrap();
        let port = bound.local_endpoint(&listen).unwrap().tcp_port().unwrap();
        let named: TunnelEndpoint = format!("tcp:localhost:{port}").parse().unwrap();
        let accept = async { bound.accept().await.unwrap().finish().await.map(drop) };
        let (dialed, accepted) =
            tokio::join!(named.dial(None, Some(identity.cert_sha256())), accept);
        dialed.unwrap();
        accepted.unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn unix_endpoints_keep_their_path() {
        let endpoint: TunnelEndpoint = "unix:/run/open-shen/game-1.sock".parse().unwrap();
        assert_eq!(
            endpoint,
            TunnelEndpoint::Unix(PathBuf::from("/run/open-shen/game-1.sock"))
        );
        assert_eq!(endpoint.to_string(), "unix:/run/open-shen/game-1.sock");
    }

    #[cfg(unix)]
    fn socket_path(name: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};

        static NEXT: AtomicU32 = AtomicU32::new(0);
        let unique = NEXT.fetch_add(1, Ordering::Relaxed);
        let process = std::process::id();
        std::env::temp_dir().join(format!("open-shen-tunnel-{process}-{name}-{unique}.sock"))
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_unix_endpoint_binds_again_after_its_listener_is_dropped() {
        let identity = TunnelIdentity::generate().unwrap();
        let path = socket_path("rebind");
        let endpoint = TunnelEndpoint::Unix(path.clone());
        drop(endpoint.bind(None, &identity).await.unwrap());
        assert!(!path.exists(), "the dropped listener left its socket file");
        drop(endpoint.bind(None, &identity).await.unwrap());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_unix_socket_file_takes_the_hub_socket_mode() {
        use std::os::unix::fs::PermissionsExt;

        let identity = TunnelIdentity::generate().unwrap();
        let path = socket_path("mode");
        let _bound = TunnelEndpoint::Unix(path.clone())
            .bind(None, &identity)
            .await
            .unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, SOCKET_MODE);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_stale_unix_socket_file_is_replaced() {
        let identity = TunnelIdentity::generate().unwrap();
        let path = socket_path("stale");
        drop(std::os::unix::net::UnixListener::bind(&path).unwrap());
        let endpoint = TunnelEndpoint::Unix(path.clone());
        let _bound = endpoint.bind(None, &identity).await.unwrap();
        UnixStream::connect(&path).await.unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_live_unix_socket_is_left_to_its_listener() {
        let identity = TunnelIdentity::generate().unwrap();
        let path = socket_path("live");
        let endpoint = TunnelEndpoint::Unix(path.clone());
        let _first = endpoint.bind(None, &identity).await.unwrap();
        let second = endpoint.bind(None, &identity).await;
        assert!(matches!(
            second,
            Err(TunnelError::Io(error)) if error.kind() == io::ErrorKind::AddrInUse
        ));
        UnixStream::connect(&path).await.unwrap();
    }

    #[test]
    fn malformed_endpoints_are_refused() {
        let texts = [
            "",
            "mem",
            "tcp:10.0.0.5",
            "tcp::22301",
            "tcp:game",
            "tcp:game:",
            "tcp:game:65536",
            "tcp:10.0.0.256:22301",
            "tcp:::1:22301",
            "tcp:game..eu:22301",
            "tcp:game.:22301",
            "tcp:ga me:22301",
            "tcp:game/1:22301",
            "udp:10.0.0.5:22301",
            "unix:",
            "mem:dev",
            "mem:dev/0",
            "mem:Dev/1",
            "mem:global/1",
        ];
        for text in texts {
            let parsed = text.parse::<TunnelEndpoint>();
            assert!(matches!(parsed, Err(TunnelError::BadEndpoint(_))), "{text}");
        }
    }
}
