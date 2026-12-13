use std::collections::HashSet;
use std::future::Future;
use std::io;
use std::net::{SocketAddr, ToSocketAddrs};
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use bytes::Bytes;
use open_shen_bootstrap::SandboxConfig;
use tokio::io::AsyncWrite;
use wasmtime_wasi::cli::{IsTerminal, StdoutStream};
use wasmtime_wasi::p2::{OutputStream, Pollable, StreamResult};
use wasmtime_wasi::sockets::SocketAddrUse;
use wasmtime_wasi::{FsPerms, HostWallClock, WasiCtx, WasiCtxBuilder, async_trait};
use wasmtime_wasi_http::{RequestOptions, WasiBody, WasiHttpHooks, default_hooks};

use crate::instance::Clock;
use crate::plugin::log::PluginLog;
use crate::wit::host::LogLevel;
use crate::wit::types::{Mount, SandboxGrants};

const ANY_ADDRESS: &str = "*";
const HTTP_PORT: u16 = 80;
const HTTPS_PORT: u16 = 443;
/// Bytes a guest may write to stdout or stderr per write call.
const PIPE_PERMIT: usize = 4096;

/// The operator's `[plugins.<id>.sandbox]`, with the network allowlist resolved once at load.
#[derive(Debug)]
pub(crate) struct Sandbox {
    config: SandboxConfig,
    network: Network,
    /// The network entries as written, which `wasi:http` requests match by `host:port`.
    http_hosts: Arc<HashSet<String>>,
}

#[derive(Clone, Debug)]
enum Network {
    Closed,
    Any,
    Listed(Arc<HashSet<SocketAddr>>),
}

#[derive(Debug, thiserror::Error)]
pub enum SandboxError {
    #[error("network entry {entry:?}: {source}")]
    Resolve {
        entry: String,
        #[source]
        source: io::Error,
    },
    #[error("filesystem entry {path:?}: {detail}")]
    Preopen { path: PathBuf, detail: String },
}

/// Which instances get the operator's filesystem and network: their calls wait on tokio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HostIo {
    Allowed,
    Refused,
}

impl Sandbox {
    pub(crate) fn resolve(config: &SandboxConfig) -> Result<Self, SandboxError> {
        let network = if config.network.is_empty() {
            Network::Closed
        } else if config.network.iter().any(|entry| entry == ANY_ADDRESS) {
            Network::Any
        } else {
            Network::Listed(Arc::new(resolve_all(&config.network)?))
        };

        let http_hosts = config
            .network
            .iter()
            .map(|entry| entry.to_ascii_lowercase())
            .collect();

        Ok(Self {
            config: config.clone(),
            network,
            http_hosts: Arc::new(http_hosts),
        })
    }

    /// Where the instance's `wasi:http` requests may go: nowhere for a world or worker.
    pub(crate) fn outgoing_http(&self, io: HostIo) -> OutgoingHttp {
        match (&self.network, io) {
            (_, HostIo::Refused) | (Network::Closed, _) => OutgoingHttp::Closed,
            (Network::Any, HostIo::Allowed) => OutgoingHttp::Any,
            (Network::Listed(_), HostIo::Allowed) => {
                OutgoingHttp::Listed(Arc::clone(&self.http_hosts))
            }
        }
    }

    /// No preopens, sockets or environment beyond what the operator opened.
    pub(crate) fn wasi(
        &self,
        log: &Arc<PluginLog>,
        clock: &Clock,
        io: HostIo,
    ) -> Result<WasiCtx, SandboxError> {
        let mut builder = WasiCtxBuilder::new();
        builder
            .stdout(LogPipe { log: log.clone(), level: LogLevel::Info })
            .stderr(LogPipe { log: log.clone(), level: LogLevel::Warn })
            .wall_clock(RoleClock(clock.clone()))
            .allow_tcp(false)
            .allow_udp(false)
            .allow_ip_name_lookup(false);

        let vars: Vec<(String, String)> = self
            .config
            .env
            .iter()
            .filter_map(|name| Some((name.clone(), std::env::var(name).ok()?)))
            .collect();
        builder.envs(&vars);

        if io == HostIo::Allowed {
            self.preopen(&mut builder)?;
            self.open_network(&mut builder);
        }

        Ok(builder.build())
    }

    fn preopen(&self, builder: &mut WasiCtxBuilder) -> Result<(), SandboxError> {
        for mount in &self.config.filesystem {
            let perms = if mount.write {
                FsPerms::ReadWrite
            } else {
                FsPerms::ReadOnly
            };
            builder
                .preopened_dir(&mount.path, &mount.mount, perms)
                .map_err(|error| SandboxError::Preopen {
                    path: mount.path.clone(),
                    detail: format!("{error:#}"),
                })?;
        }

        Ok(())
    }

    pub(crate) fn grants(&self) -> SandboxGrants {
        let filesystem = self
            .config
            .filesystem
            .iter()
            .map(|mount| Mount { path: mount.mount.clone(), writable: mount.write })
            .collect();

        SandboxGrants {
            filesystem,
            network: self.config.network.clone(),
            env: self.config.env.clone(),
        }
    }

    /// Name lookups stay off for a list: wasmtime has no per-name hook, so the host resolves them.
    fn open_network(&self, builder: &mut WasiCtxBuilder) {
        if matches!(self.network, Network::Closed) {
            return;
        }

        let network = self.network.clone();
        builder
            .allow_tcp(true)
            .allow_udp(true)
            .allow_ip_name_lookup(matches!(self.network, Network::Any))
            .socket_addr_check(move |addr, use_| {
                let permitted = network.permits(addr, use_);
                Box::pin(async move { permitted })
            });
    }
}

fn resolve_all(entries: &[String]) -> Result<HashSet<SocketAddr>, SandboxError> {
    let mut allowed = HashSet::new();
    for entry in entries {
        let addrs = entry
            .to_socket_addrs()
            .map_err(|source| SandboxError::Resolve { entry: entry.clone(), source })?;
        allowed.extend(addrs);
    }

    Ok(allowed)
}

impl Network {
    /// Implicit binds use the wildcard address on an ephemeral port, and nothing listens.
    fn permits(&self, addr: SocketAddr, use_: SocketAddrUse) -> bool {
        match use_ {
            SocketAddrUse::TcpBind | SocketAddrUse::UdpBind => {
                addr.ip().is_unspecified() && addr.port() == 0
            }
            SocketAddrUse::TcpConnect | SocketAddrUse::UdpSend | SocketAddrUse::UdpReceive => {
                match self {
                    Self::Closed => false,
                    Self::Any => true,
                    Self::Listed(allowed) => allowed.contains(&addr),
                }
            }
            SocketAddrUse::TcpListen | SocketAddrUse::TcpAccept => false,
        }
    }
}

/// The `wasi:http` hooks of one instance.
pub(crate) enum OutgoingHttp {
    Closed,
    Any,
    Listed(Arc<HashSet<String>>),
}

impl OutgoingHttp {
    fn allows(&self, uri: &http::Uri) -> bool {
        match self {
            Self::Closed => false,
            Self::Any => true,
            Self::Listed(hosts) => {
                authority(uri).is_some_and(|authority| hosts.contains(&authority))
            }
        }
    }
}

type Sent = Box<
    dyn Future<
            Output = wasmtime_wasi_http::Result<(
                http::Response<WasiBody>,
                Box<dyn Future<Output = wasmtime_wasi_http::Result<()>> + Send>,
            )>,
        > + Send,
>;

impl WasiHttpHooks for OutgoingHttp {
    fn send_request(
        &mut self,
        request: http::Request<WasiBody>,
        options: Option<RequestOptions>,
        fut: Box<dyn Future<Output = wasmtime_wasi_http::Result<()>> + Send>,
    ) -> Sent {
        if self.allows(request.uri()) {
            return default_hooks().send_request(request, options, fut);
        }

        Box::new(async { Err(wasmtime_wasi_http::Error::HttpRequestDenied) })
    }
}

/// `host:port` as the request will connect, the port taken from the scheme when not written.
fn authority(uri: &http::Uri) -> Option<String> {
    let host = uri.host()?.to_ascii_lowercase();
    let port = match (uri.port_u16(), uri.scheme_str()) {
        (Some(port), _) => port,
        (None, Some("http")) => HTTP_PORT,
        (None, Some("https") | None) => HTTPS_PORT,
        (None, Some(_)) => return None,
    };

    Some(format!("{host}:{port}"))
}

/// `wasi:clocks/wall-clock` from the role's clock, so it agrees with `host.now-ms`.
struct RoleClock(Clock);

impl HostWallClock for RoleClock {
    fn resolution(&self) -> Duration {
        Duration::from_millis(1)
    }

    fn now(&self) -> Duration {
        Duration::from_millis((self.0)())
    }
}

/// A guest's stdout or stderr, written into its plugin log.
#[derive(Clone)]
struct LogPipe {
    log: Arc<PluginLog>,
    level: LogLevel,
}

impl LogPipe {
    fn write_lines(&self, bytes: &[u8]) {
        let text = String::from_utf8_lossy(bytes);
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            self.log.line(self.level, line);
        }
    }
}

impl IsTerminal for LogPipe {
    fn is_terminal(&self) -> bool {
        false
    }
}

impl StdoutStream for LogPipe {
    fn p2_stream(&self) -> Box<dyn OutputStream> {
        Box::new(self.clone())
    }

    fn async_stream(&self) -> Box<dyn AsyncWrite + Send + Sync> {
        Box::new(self.clone())
    }
}

#[async_trait]
impl Pollable for LogPipe {
    async fn ready(&mut self) {}
}

impl OutputStream for LogPipe {
    fn write(&mut self, bytes: Bytes) -> StreamResult<()> {
        self.write_lines(&bytes);
        Ok(())
    }

    fn flush(&mut self) -> StreamResult<()> {
        Ok(())
    }

    fn check_write(&mut self) -> StreamResult<usize> {
        Ok(PIPE_PERMIT)
    }
}

impl AsyncWrite for LogPipe {
    fn poll_write(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.write_lines(buf);
        Poll::Ready(Ok(buf.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

#[cfg(test)]
mod tests {
    use open_shen_bootstrap::MountConfig;

    use super::*;

    fn addr(text: &str) -> SocketAddr {
        text.parse().unwrap()
    }

    fn listed(entry: &str) -> Network {
        Network::Listed(Arc::new(HashSet::from([addr(entry)])))
    }

    #[test]
    fn a_listed_address_may_be_reached_and_nothing_else() {
        let allowed = listed("10.0.0.5:443");
        assert!(allowed.permits(addr("10.0.0.5:443"), SocketAddrUse::TcpConnect));
        assert!(!allowed.permits(addr("10.0.0.5:80"), SocketAddrUse::TcpConnect));
        assert!(!allowed.permits(addr("10.0.0.6:443"), SocketAddrUse::UdpSend));
    }

    fn reaches(outgoing: &OutgoingHttp, uri: &str) -> bool {
        outgoing.allows(&uri.parse().unwrap())
    }

    #[test]
    fn an_http_request_reaches_only_a_listed_host_and_port() {
        let config = SandboxConfig {
            network: vec!["127.0.0.1:443".into(), "LOCALHOST:8080".into()],
            ..SandboxConfig::default()
        };
        let sandbox = Sandbox::resolve(&config).unwrap();
        let service = sandbox.outgoing_http(HostIo::Allowed);

        assert!(reaches(&service, "https://127.0.0.1/hook"));
        assert!(reaches(&service, "http://localhost:8080/"));
        assert!(!reaches(&service, "http://127.0.0.1/"));
        assert!(!reaches(&service, "https://localhost/"));
        assert!(!reaches(
            &sandbox.outgoing_http(HostIo::Refused),
            "https://127.0.0.1/"
        ));
    }

    #[test]
    fn a_star_reaches_anything_from_a_service_instance_only() {
        let config = SandboxConfig {
            network: vec!["*".into()],
            ..SandboxConfig::default()
        };
        let sandbox = Sandbox::resolve(&config).unwrap();

        assert!(reaches(
            &sandbox.outgoing_http(HostIo::Allowed),
            "https://example.com/"
        ));
        assert!(!reaches(
            &sandbox.outgoing_http(HostIo::Refused),
            "https://example.com/"
        ));
        let closed = Sandbox::resolve(&SandboxConfig::default()).unwrap();
        assert!(!reaches(
            &closed.outgoing_http(HostIo::Allowed),
            "https://example.com/"
        ));
    }

    #[test]
    fn only_an_ephemeral_wildcard_bind_passes_and_listening_never_does() {
        let allowed = listed("10.0.0.5:443");
        assert!(allowed.permits(addr("0.0.0.0:0"), SocketAddrUse::TcpBind));
        assert!(!allowed.permits(addr("0.0.0.0:8080"), SocketAddrUse::UdpBind));
        assert!(!allowed.permits(addr("10.0.0.5:443"), SocketAddrUse::TcpListen));
    }

    #[test]
    fn a_star_connects_anywhere_but_never_listens() {
        let any = Network::Any;

        assert!(any.permits(addr("203.0.113.9:443"), SocketAddrUse::TcpConnect));
        assert!(any.permits(addr("203.0.113.9:53"), SocketAddrUse::UdpSend));
        assert!(any.permits(addr("0.0.0.0:0"), SocketAddrUse::TcpBind));
        assert!(!any.permits(addr("0.0.0.0:8080"), SocketAddrUse::TcpBind));
        assert!(!any.permits(addr("0.0.0.0:8080"), SocketAddrUse::UdpBind));
        assert!(!any.permits(addr("0.0.0.0:0"), SocketAddrUse::TcpListen));
        assert!(!any.permits(addr("203.0.113.9:443"), SocketAddrUse::TcpAccept));
    }

    #[test]
    fn the_grants_a_plugin_sees_mirror_the_operator_table() {
        let config = SandboxConfig {
            filesystem: vec![MountConfig {
                path: "data/guard".into(),
                mount: "/data".into(),
                write: true,
            }],
            network: vec!["10.0.0.5:443".into()],
            env: vec!["GUARD_KEY".into()],
        };
        let sandbox = Sandbox::resolve(&config).unwrap();
        let grants = sandbox.grants();
        assert!(matches!(
            grants.filesystem.as_slice(),
            [Mount { path, writable: true }] if path == "/data"
        ));
        assert_eq!(grants.network, ["10.0.0.5:443"]);
        assert_eq!(grants.env, ["GUARD_KEY"]);
        assert!(matches!(
            &sandbox.network,
            Network::Listed(allowed) if allowed.contains(&addr("10.0.0.5:443"))
        ));
    }

    #[test]
    fn a_star_opens_any_address() {
        let config = SandboxConfig {
            network: vec!["*".into()],
            ..SandboxConfig::default()
        };
        let sandbox = Sandbox::resolve(&config).unwrap();
        assert!(matches!(sandbox.network, Network::Any));
    }
}
