//! Differential tests: segment streams from `ys-kcp` must reach `KcpServer` and back.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{self, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::rc::Rc;
use std::time::{Duration, Instant};

use kcp::Kcp;
use open_shen_kcp::{
    CONNECT_DATA, Conv, Handshake, HeaderForm, KcpConfig, KcpEvent, KcpServer, Token,
};
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};

const CLIENT: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)), 5000);
const MTU: usize = 1200;

#[derive(Clone, Default)]
struct Wire(Rc<RefCell<Vec<Vec<u8>>>>);

impl Wire {
    fn take(&self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.0.borrow_mut())
    }
}

impl Write for Wire {
    fn write(&mut self, datagram: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().push(datagram.to_vec());
        Ok(datagram.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct Link {
    server: KcpServer,
    epoch: Instant,
    conv: Conv,
    client: Kcp<Wire>,
    wire: Wire,
}

impl Link {
    fn new(form: HeaderForm) -> Self {
        Self::with_config(form, KcpConfig::default())
    }

    fn with_config(form: HeaderForm, config: KcpConfig) -> Self {
        let epoch = Instant::now();
        let rng = StdRng::seed_from_u64(11);
        let mut server = KcpServer::new(config, epoch, rng);
        let connect = Handshake::Connect {
            token: 0,
            data: CONNECT_DATA,
        };
        server.handle_datagram(epoch, CLIENT, &connect.encode());
        let establish = server.poll_transmit().expect("an establish").payload;
        let Some(Handshake::Establish { conv, token, .. }) =
            Handshake::decode(establish.as_slice().try_into().unwrap())
        else {
            panic!("not an establish");
        };
        while server.poll_event().is_some() {}

        let wire = Wire::default();
        let client = ys_client(conv, token, form, wire.clone());
        Self {
            server,
            epoch,
            conv,
            client,
            wire,
        }
    }

    fn at(&self, ms: u32) -> Instant {
        self.epoch + Duration::from_millis(ms.into())
    }

    fn deliver(&mut self, ms: u32, datagrams: &[Vec<u8>]) {
        for datagram in datagrams {
            self.server.handle_datagram(self.at(ms), CLIENT, datagram);
        }
    }

    fn server_output(&mut self) -> Vec<Vec<u8>> {
        std::iter::from_fn(|| self.server.poll_transmit())
            .map(|transmit| transmit.payload)
            .collect()
    }

    fn server_messages(&mut self) -> Vec<Vec<u8>> {
        let mut messages = Vec::new();
        while let Some(event) = self.server.poll_event() {
            match event {
                KcpEvent::Message { conv, message } if conv == self.conv => messages.push(message),
                other => panic!("unexpected {other:?}"),
            }
        }
        messages
    }

    fn client_messages(&mut self) -> Vec<Vec<u8>> {
        let mut buffer = vec![0; 300_000];
        let mut messages = Vec::new();
        while let Ok(len) = self.client.recv(&mut buffer) {
            messages.push(buffer[..len].to_vec());
        }
        messages
    }
}

fn ys_client(conv: Conv, token: Token, form: HeaderForm, wire: Wire) -> Kcp<Wire> {
    let mut client = Kcp::new(conv.get(), token.get(), wire);
    let header_len = match form {
        HeaderForm::Plain => 28,
        HeaderForm::Checked => 32,
    };
    client.set_header_len(header_len);
    client.set_mtu(MTU).unwrap();
    client.set_nodelay(true, 10, 2, true);
    client.set_wndsize(256, 256);
    client.update(0).unwrap();
    client
}

fn message(seed: usize, len: usize) -> Vec<u8> {
    (0..len).map(|index| (seed * 31 + index) as u8).collect()
}

#[test]
fn ys_kcp_checked_output_is_accepted_and_reassembled() {
    let mut link = Link::new(HeaderForm::Checked);
    let messages = [message(1, 3000), message(2, 5)];
    for message in &messages {
        link.client.send(message).unwrap();
    }
    link.client.flush().unwrap();
    let datagrams = link.wire.take();
    link.deliver(10, &datagrams);
    assert_eq!(link.server_messages(), messages);
    assert_eq!(
        link.server.stats(link.conv).unwrap().form,
        Some(HeaderForm::Checked)
    );
    assert!(
        link.server
            .rejections()
            .iter()
            .all(|&(_, count)| count == 0)
    );
}

#[test]
fn ys_kcp_plain_full_segments_pass_the_push_cap() {
    let config = KcpConfig {
        cap_push_length: true,
        ..KcpConfig::default()
    };
    let mut link = Link::with_config(HeaderForm::Plain, config);
    let messages = [message(5, 3000)];
    link.client.send(&messages[0]).unwrap();
    link.client.flush().unwrap();
    let datagrams = link.wire.take();
    link.deliver(10, &datagrams);
    assert_eq!(link.server_messages(), messages);
    assert!(
        link.server
            .rejections()
            .iter()
            .all(|&(_, count)| count == 0)
    );
}

#[test]
fn our_checked_output_is_accepted_by_ys_kcp() {
    let mut link = Link::new(HeaderForm::Checked);
    link.client.send(b"hello").unwrap();
    link.client.flush().unwrap();
    let datagrams = link.wire.take();
    link.deliver(10, &datagrams);

    let reply = message(3, 4000);
    link.server.send(link.conv, &reply).unwrap();
    link.server.flush(link.conv).unwrap();
    for datagram in link.server_output() {
        link.client.input(&datagram).unwrap();
    }
    assert_eq!(link.client_messages(), [reply]);
    assert_eq!(link.client.wait_snd(), 0);
}

#[test]
fn our_plain_output_is_accepted_by_ys_kcp() {
    let mut link = Link::new(HeaderForm::Plain);
    link.client.send(b"hello").unwrap();
    link.client.flush().unwrap();
    let datagrams = link.wire.take();
    link.deliver(10, &datagrams);
    assert_eq!(
        link.server.stats(link.conv).unwrap().form,
        Some(HeaderForm::Plain)
    );

    let reply = message(4, 4000);
    link.server.send(link.conv, &reply).unwrap();
    link.server.flush(link.conv).unwrap();
    for datagram in link.server_output() {
        link.client.input(&datagram).unwrap();
    }
    assert_eq!(link.client_messages(), [reply]);
}

/// Datagrams in flight, each delivered at its tick unless the link dropped it.
struct Lossy {
    rng: StdRng,
    in_flight: VecDeque<(u32, Vec<u8>)>,
}

impl Lossy {
    fn carry(&mut self, now_ms: u32, datagrams: Vec<Vec<u8>>) {
        for datagram in datagrams {
            if self.rng.random_bool(0.2) {
                continue;
            }
            let arrival = now_ms + self.rng.random_range(0..4) * 10;
            self.in_flight.push_back((arrival, datagram));
        }
    }

    fn arrived(&mut self, now_ms: u32) -> Vec<Vec<u8>> {
        let (due, later) = self.in_flight.drain(..).partition(|(at, _)| *at <= now_ms);
        self.in_flight = later;
        due.into_iter().map(|(_, datagram)| datagram).collect()
    }
}

// Plain only: `ys-kcp` writes its acks without the check word in the 32-byte form.
#[test]
fn lossy_link_between_the_two_delivers_every_message_in_order() {
    let mut link = Link::new(HeaderForm::Plain);
    let mut rng = StdRng::seed_from_u64(5);
    let up: Vec<_> = (0..40)
        .map(|seed| message(seed, rng.random_range(1..5000)))
        .collect();
    let down: Vec<_> = (0..40)
        .map(|seed| message(seed + 100, rng.random_range(1..5000)))
        .collect();
    for message in &up {
        link.client.send(message).unwrap();
    }
    // The client speaks first, so the server knows the form before it sends.
    link.client.flush().unwrap();
    let first = link.wire.take();
    link.deliver(0, &first[..1]);
    for message in &down {
        link.server.send(link.conv, message).unwrap();
    }

    let mut to_server = Lossy {
        rng: StdRng::seed_from_u64(6),
        in_flight: VecDeque::new(),
    };
    let mut to_client = Lossy {
        rng: StdRng::seed_from_u64(7),
        in_flight: VecDeque::new(),
    };
    let (mut got_up, mut got_down) = (Vec::new(), Vec::new());
    for now_ms in (10..20_000).step_by(10) {
        link.client.update(now_ms).unwrap();
        to_server.carry(now_ms, link.wire.take());
        link.server.update(link.at(now_ms));
        let datagrams = link.server_output();
        to_client.carry(now_ms, datagrams);

        let arrived = to_server.arrived(now_ms);
        link.deliver(now_ms, &arrived);
        for datagram in to_client.arrived(now_ms) {
            link.client.input(&datagram).unwrap();
        }
        let datagrams = link.server_output();
        to_client.carry(now_ms, datagrams);
        got_up.extend(link.server_messages());
        got_down.extend(link.client_messages());
        if got_up.len() == up.len() && got_down.len() == down.len() {
            break;
        }
    }
    assert_eq!(got_up, up);
    assert_eq!(got_down, down);
}
