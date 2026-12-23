//! The client's side of sdk, dispatch and gate, as much of it as a replay needs.

use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use open_shen_crypto::{Ec2b, XorPad};
use open_shen_kcp::{CONNECT_DATA, Control, HANDSHAKE_LEN, Handshake, KcpConfig, KcpError};
use open_shen_proto::game::{PacketHead, QueryCurrRegionHttpRsp};
use open_shen_proto::{CmdId, DESCRIPTORS, Message, Version};
use open_shen_protobuf::Reader;
use open_shen_protobuf::reflect::{DynamicMessage, merge_dynamic};
use open_shen_types::CloseReason;
use serde_json::{Value as Json, json};
use tokio::net::UdpSocket;
use tokio::time::{Duration, Instant, timeout, timeout_at};

use crate::codec::{Chunks, CodecError, Frame, parse_frame, write_frame};

const DEVICE_ID: &str = "open-shen-robot";
/// Per connect attempt: a lost connect or establish datagram is resent, as the client does.
const HANDSHAKE_WAIT: Duration = Duration::from_secs(2);
const CONNECT_ATTEMPTS: u32 = 3;
const KCP_TICK: Duration = Duration::from_millis(10);
const RECV_BUFFER: usize = 2048;

#[derive(Debug, thiserror::Error)]
pub(crate) enum ClientError {
    #[error("http: {0}")]
    Http(#[from] reqwest::Error),
    #[error("{step} refused: {answer}")]
    Refused { step: &'static str, answer: String },
    #[error("HTTP {status}: {body}")]
    Status { status: u16, body: String },
    #[error("cur region: {0}")]
    Region(String),
    #[error("socket: {0}")]
    Io(#[from] io::Error),
    #[error("gate sent no establish")]
    NoEstablish,
    #[error("kcp: {0:?}")]
    Kcp(KcpError),
    #[error("gate closed the session: {0}")]
    Closed(String),
    #[error("{0}")]
    Codec(#[from] CodecError),
}

/// The version text the client of this codec sends to dispatch and in its login.
pub(crate) const fn client_version(version: Version) -> &'static str {
    match version {
        Version::V72 => "OSRELWin7.2.0",
        Version::V73 => "OSRELWin7.3.0",
    }
}

/// The sdk account id as text and the combo token the gate checks.
pub(crate) struct Login {
    pub account_id: String,
    pub combo_token: String,
}

/// Password login, then the combo login, as the client's sdk does them.
pub(crate) async fn sdk_login(
    http: &reqwest::Client,
    base: &str,
    account: &str,
    password: &str,
) -> Result<Login, ClientError> {
    let shield = json!({ "account": account, "password": password, "is_crypto": false });
    let data = post(
        http,
        &format!("{base}/hk4e_global/mdk/shield/api/login"),
        &shield,
    )
    .await?;

    let field = |name: &str| {
        data["account"][name]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    };
    let (account_id, token) = (field("uid"), field("token"));

    let inner = json!({ "uid": account_id, "token": token, "guest": false }).to_string();
    let combo = json!({ "app_id": 4, "channel_id": 1, "data": inner, "device": DEVICE_ID });
    let url = format!("{base}/hk4e_global/combo/granter/login/v2/login");
    let data = post(http, &url, &combo).await?;
    let combo_token = data["combo_token"].as_str().unwrap_or_default().to_owned();

    Ok(Login { account_id, combo_token })
}

/// Longest slice of an error body kept in `ClientError::Status`.
const BODY_SNIPPET: usize = 100;

/// A 429, 403 or 5xx from a limiter or proxy is no JSON, so the status comes before the decode.
async fn ok_status(response: reqwest::Response) -> Result<reqwest::Response, ClientError> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }

    let body = response.text().await.unwrap_or_default();
    let body: String = body.trim().chars().take(BODY_SNIPPET).collect();
    Err(ClientError::Status { status: status.as_u16(), body })
}

async fn post(http: &reqwest::Client, url: &str, body: &Json) -> Result<Json, ClientError> {
    let response = http
        .post(url)
        .header("x-rpc-device_id", DEVICE_ID)
        .header("content-type", "application/json")
        .body(body.to_string())
        .send()
        .await?;
    let answer: Json = ok_status(response).await?.json().await?;
    if answer["retcode"].as_i64() != Some(0) {
        return Err(ClientError::Refused { step: "sdk", answer: answer.to_string() });
    }

    Ok(answer["data"].clone())
}

/// What the cur region answer gives a client: where the gate is, its pad and its ticket.
pub(crate) struct Region {
    pub gate: SocketAddr,
    pub pad: XorPad,
    pub ticket: String,
}

/// Asked without a `key_id`, so dispatch answers in plain base64.
pub(crate) async fn query_region(
    http: &reqwest::Client,
    base: &str,
    region: &str,
    version: Version,
) -> Result<Region, ClientError> {
    let client = client_version(version);
    let url = format!("{base}/query_cur_region/{region}?version={client}");
    let response = http.get(url).send().await?;
    let answer: Json = ok_status(response).await?.json().await?;
    let content = answer["content"].as_str().unwrap_or_default();
    let bytes = STANDARD
        .decode(content)
        .map_err(|error| ClientError::Region(format!("content: {error}")))?;

    let rsp = decode_cur_region(&bytes, version)?;
    if rsp.retcode != 0 {
        return Err(ClientError::Region(format!(
            "retcode {}: {}",
            rsp.retcode, rsp.msg
        )));
    }

    let info = rsp.region_info.unwrap_or_default();
    let gate = format!("{}:{}", info.gateserver_ip, info.gateserver_port)
        .parse()
        .map_err(|error| ClientError::Region(format!("gate address: {error}")))?;
    let ec2b = Ec2b::parse(&rsp.client_secret_key)
        .map_err(|error| ClientError::Region(format!("client_secret_key: {error}")))?;

    Ok(Region {
        gate,
        pad: ec2b.derive_pad(),
        ticket: rsp.connect_gate_ticket,
    })
}

/// Dispatch writes it in the asking version's numbering.
///
/// The base and version sets list messages alike.
fn decode_cur_region(
    bytes: &[u8],
    version: Version,
) -> Result<QueryCurrRegionHttpRsp, ClientError> {
    let (_, index) = QueryCurrRegionHttpRsp::descriptor();
    debug_assert_eq!(
        DESCRIPTORS.messages[index as usize].name,
        "QueryCurrRegionHttpRsp"
    );
    let numbering = match version {
        Version::V72 => open_shen_proto_v72::numbering(&open_shen_proto_v72::DESCRIPTORS),
        Version::V73 => open_shen_proto_v73::numbering(&open_shen_proto_v73::DESCRIPTORS),
    };
    let mut dynamic = DynamicMessage::default();

    merge_dynamic(&numbering, index, &mut dynamic, &mut Reader::new(bytes))
        .map_err(|error| ClientError::Region(format!("decode: {error}")))?;

    Ok(QueryCurrRegionHttpRsp::from_dynamic(dynamic))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wait {
    Deadline,
    FirstFrames,
}

/// One KCP session to the gate.
///
/// Frames go out under the region pad until the switch.
pub(crate) struct GateSession {
    socket: UdpSocket,
    gate: SocketAddr,
    kcp: Control,
    outbox: Vec<Vec<u8>>,
    conv: u32,
    token: u32,
    started: Instant,
    region: XorPad,
    session: Option<XorPad>,
    chunks: Chunks,
    next_seq: u32,
    tick: Duration,
    /// The reason of the gate's disconnect, once one arrived.
    closed: Option<u32>,
    /// Connects sent again before the gate's establish arrived.
    pub retries: u32,
}

impl GateSession {
    pub async fn connect(gate: SocketAddr, region: XorPad) -> Result<Self, ClientError> {
        let any = match gate {
            SocketAddr::V4(_) => SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
            SocketAddr::V6(_) => SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0)),
        };
        let socket = UdpSocket::bind(any).await?;
        let connect = Handshake::Connect { token: 0, data: CONNECT_DATA }.encode();
        let mut buffer = [0; RECV_BUFFER];
        let mut retries = 0;
        let (conv, token) = loop {
            socket.send_to(&connect, gate).await?;
            if let Ok(received) = timeout(HANDSHAKE_WAIT, socket.recv_from(&mut buffer)).await {
                let frame: &[u8; HANDSHAKE_LEN] = buffer[..received?.0]
                    .try_into()
                    .map_err(|_| ClientError::NoEstablish)?;
                let Some(Handshake::Establish { conv, token, .. }) = Handshake::decode(frame)
                else {
                    return Err(ClientError::NoEstablish);
                };
                break (conv, token);
            }

            retries += 1;
            if retries == CONNECT_ATTEMPTS {
                return Err(ClientError::NoEstablish);
            }
        };

        // The server's own control: other KCP libraries ack with a 28-byte header the gate rejects.
        let kcp = Control::new(conv.get(), token.get(), &KcpConfig::default());

        Ok(Self {
            socket,
            gate,
            kcp,
            outbox: Vec::new(),
            conv: conv.get(),
            token: token.get(),
            started: Instant::now(),
            region,
            session: None,
            chunks: Chunks::default(),
            next_seq: 1,
            tick: KCP_TICK,
            closed: None,
            retries,
        })
    }

    /// Slower than the default, so thousands of sessions in one process don't spin.
    pub fn set_tick(&mut self, tick: Duration) {
        self.tick = tick;
    }

    pub fn switch_to_session(&mut self, pad: XorPad) {
        self.session = Some(pad);
    }

    pub async fn send(&mut self, cmd_id: CmdId, body: &[u8]) -> Result<(), ClientError> {
        let head = PacketHead {
            client_sequence_id: self.next_seq,
            sent_ms: unix_millis(),
            ..PacketHead::default()
        };
        self.next_seq += 1;

        let mut frame = write_frame(cmd_id, &head, body);
        self.session
            .as_ref()
            .unwrap_or(&self.region)
            .apply(&mut frame);

        self.kcp.send(&frame).map_err(ClientError::Kcp)?;
        let outbox = &mut self.outbox;
        self.kcp
            .flush(&mut |datagram| outbox.push(datagram.to_vec()));

        self.push().await
    }

    /// Reads and acks until `until`, returning every whole frame the gate sent meanwhile.
    pub async fn poll(&mut self, until: Instant) -> Result<Vec<Frame>, ClientError> {
        self.poll_for(until, Wait::Deadline).await
    }

    /// Reads and acks until the first frames arrive or `until`, so replies are timed on arrival.
    pub async fn poll_some(&mut self, until: Instant) -> Result<Vec<Frame>, ClientError> {
        self.poll_for(until, Wait::FirstFrames).await
    }

    /// Reads and acks, frames dropped, until the gate has acked everything we sent or `until`.
    pub async fn wait_acked(&mut self, until: Instant) -> Result<(), ClientError> {
        while self.kcp.wait_snd() > 0 && Instant::now() < until {
            let tick = (Instant::now() + self.tick).min(until);
            match self.poll(tick).await {
                Ok(_) => {}
                // A closed gate acks nothing more, so we stop waiting.
                Err(ClientError::Closed(_)) => return Ok(()),
                Err(error) => return Err(error),
            }
        }

        Ok(())
    }

    async fn poll_for(&mut self, until: Instant, wait: Wait) -> Result<Vec<Frame>, ClientError> {
        let mut frames = Vec::new();
        let mut buffer = [0; RECV_BUFFER];

        loop {
            let tick = (Instant::now() + self.tick).min(until);
            if let Ok(received) = timeout_at(tick, self.socket.recv_from(&mut buffer)).await {
                self.input(&buffer[..received?.0]);
                // A login burst is hundreds of datagrams; take them all before the next update.
                loop {
                    match self.socket.try_recv_from(&mut buffer) {
                        Ok((len, _)) => self.input(&buffer[..len]),
                        Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                        Err(error) => return Err(error.into()),
                    }
                }

                // Acks leave now, not on the next update, or the gate resends what we already have.
                let outbox = &mut self.outbox;
                self.kcp
                    .flush(&mut |datagram| outbox.push(datagram.to_vec()));
            }

            let now_ms = u32::try_from(self.started.elapsed().as_millis()).unwrap_or(u32::MAX);
            let outbox = &mut self.outbox;
            self.kcp
                .update(now_ms, &mut |datagram| outbox.push(datagram.to_vec()));

            self.push().await?;
            self.drain(&mut frames)?;

            if let Some(code) = self.closed {
                let reason = CloseReason::from_code(code)
                    .map_or_else(|| format!("code {code}"), |reason| format!("{reason:?}"));
                return Err(ClientError::Closed(reason));
            }

            let arrived = wait == Wait::FirstFrames && !frames.is_empty();
            if arrived || Instant::now() >= until {
                return Ok(frames);
            }
        }
    }

    fn input(&mut self, datagram: &[u8]) {
        if let Ok(frame) = <&[u8; HANDSHAKE_LEN]>::try_from(datagram) {
            if let Some(Handshake::Disconnect { code, .. }) = Handshake::decode(frame) {
                self.closed = Some(code);
            }
            return;
        }

        if let Err(error) = self.kcp.input(datagram) {
            eprintln!("kcp dropped a datagram: {error:?}");
        }
    }

    fn drain(&mut self, frames: &mut Vec<Frame>) -> Result<(), ClientError> {
        while let Some(message) = self.kcp.recv() {
            let frame = self.open(message)?;
            if let Some(whole) = self.chunks.take(frame)? {
                frames.push(whole);
            }
        }

        Ok(())
    }

    /// The token response is the last frame under the region pad, so try the current one first.
    fn open(&self, message: Vec<u8>) -> Result<Frame, ClientError> {
        let pads = [self.session.as_ref(), Some(&self.region)];
        let mut last = CodecError::Frame("no pad");

        for pad in pads.into_iter().flatten() {
            let mut attempt = message.clone();
            pad.apply(&mut attempt);
            match parse_frame(&attempt) {
                Ok(frame) => return Ok(frame),
                Err(error) => last = error,
            }
        }

        Err(last.into())
    }

    async fn push(&mut self) -> Result<(), ClientError> {
        for datagram in std::mem::take(&mut self.outbox) {
            self.socket.send_to(&datagram, self.gate).await?;
        }

        Ok(())
    }

    pub async fn disconnect(&self) -> Result<(), ClientError> {
        let frame = Handshake::Disconnect {
            conv: self.conv,
            token: self.token,
            code: CloseReason::ClientClose.code(),
        };
        self.socket.send_to(&frame.encode(), self.gate).await?;

        Ok(())
    }
}

fn unix_millis() -> u64 {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    use open_shen_proto::StandaloneRef;

    use super::*;

    /// Answers one request with the given status line and body.
    fn serve_once(status: &'static str, body: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 4096]);
            let reply = format!(
                "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(reply.as_bytes()).unwrap();
        });

        base
    }

    #[test]
    fn the_version_text_of_every_client_names_its_own_codec() {
        for &version in Version::ALL {
            let text = client_version(version);
            assert_eq!(Version::from_client_version(text), Some(version));
        }
    }

    #[test]
    fn a_region_answer_decodes_in_the_numbering_of_the_client_that_asked() {
        let answer = QueryCurrRegionHttpRsp {
            connect_gate_ticket: "ticket".into(),
            ..QueryCurrRegionHttpRsp::default()
        };
        for &version in Version::ALL {
            let mut bytes = Vec::new();
            let message = StandaloneRef::QueryCurrRegionHttpRsp(&answer);
            version.encode_standalone(message, &mut bytes).unwrap();
            assert_eq!(decode_cur_region(&bytes, version).unwrap(), answer);
        }
    }

    #[tokio::test]
    async fn a_refused_region_query_reports_the_status_and_body() {
        let base = serve_once("429 Too Many Requests", "slow down");
        let error = query_region(&reqwest::Client::new(), &base, "dev", Version::V73).await;
        let error = error.err().unwrap();
        assert!(
            matches!(error, ClientError::Status { status: 429, .. }),
            "{error}"
        );
        assert_eq!(error.to_string(), "HTTP 429: slow down");
    }

    #[tokio::test]
    async fn a_refused_login_reports_the_status_and_cuts_a_long_body() {
        let body = "x".repeat(500);
        let body: &'static str = Box::leak(body.into_boxed_str());
        let base = serve_once("503 Service Unavailable", body);
        let error = sdk_login(&reqwest::Client::new(), &base, "a", "b").await;
        let text = error.err().unwrap().to_string();
        assert!(text.starts_with("HTTP 503: xxx"), "{text}");
        assert!(text.len() < 200, "{text}");
    }
}
