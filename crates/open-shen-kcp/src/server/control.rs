use std::collections::VecDeque;
use std::time::Duration;

use crate::config::{DEAD_LINK, FAST_RESEND, INTERVAL_MS, KcpConfig};
use crate::error::{KcpError, Rejection};
use crate::frame::segment::{self, Command, Decoded, HeaderForm, SegmentHeader};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LinkState {
    Alive,
    Dead, // while a `snd_buf` segment has `DEAD_LINK` transmits
}

const RTO_MIN_MS: u32 = 20;
const RTO_DEFAULT_MS: u32 = 200;
const RTO_MAX_MS: u32 = 60_000;
const PROBE_INIT_MS: u32 = 7000;
const PROBE_LIMIT_MS: u32 = 120_000;
/// `mss` leaves room for the check word even before the session's form is known.
const MAX_HEADER_LEN: usize = HeaderForm::Checked.header_len();
/// `frg` is a u8 counting the fragments still to come.
const FRG_LIMIT: usize = u8::MAX as usize + 1;

/// One session's KCP state: Starlight's `Kcp` in message mode with `nodelay` and no cwnd.
pub struct Control {
    conv: u32,
    token: u32,
    form: Option<HeaderForm>,
    mtu: usize,
    cap_push_length: bool,
    mss: usize,
    max_fragments: usize,
    snd_una: u32,
    snd_nxt: u32,
    rcv_nxt: u32,
    rx_rttval: u32,
    rx_srtt: u32,
    rx_rto: u32,
    snd_wnd: u16,
    rcv_wnd: u16,
    rmt_wnd: u16,
    probe: Probe,
    current: u32,
    ts_flush: u32,
    updated: bool,
    ts_probe: u32,
    probe_wait: u32,
    snd_queue: VecDeque<Segment>,
    snd_buf: VecDeque<Segment>,
    rcv_queue: VecDeque<Segment>,
    /// Unlike `ikcp.c`, only `rcv_queue` up to its last `frg` 0 counts against the window.
    rcv_whole: usize,
    rcv_buf: VecDeque<Segment>,
    /// (sn, ts) to acknowledge on the next flush.
    acks: Vec<(u32, u32)>,
    /// The datagram being assembled, at most `mtu` bytes.
    out: Vec<u8>,
    check_code_mismatches: u64,
    outside_window: u64,
    push_too_long: u64,
    retransmits: u64,
}

#[derive(Clone, Copy, Debug, Default)]
struct Probe {
    ask_send: bool,
    ask_tell: bool,
}

struct Segment {
    frg: u8,
    ts: u32,
    sn: u32,
    resend_ts: u32,
    rto: u32,
    fast_ack: u32,
    xmit: u32,
    data: Vec<u8>,
}

impl Control {
    pub fn new(conv: u32, token: u32, config: &KcpConfig) -> Self {
        let mss = config.mtu.saturating_sub(MAX_HEADER_LEN).max(1);
        let max_fragments = usize::from(config.receive_window.saturating_sub(1)).min(FRG_LIMIT);

        Self {
            conv,
            token,
            form: None,
            mtu: config.mtu,
            cap_push_length: config.cap_push_length,
            mss,
            max_fragments,
            snd_una: 0,
            snd_nxt: 0,
            rcv_nxt: 0,
            rx_rttval: 0,
            rx_srtt: 0,
            rx_rto: RTO_DEFAULT_MS,
            snd_wnd: config.send_window,
            rcv_wnd: config.receive_window,
            rmt_wnd: config.receive_window,
            probe: Probe::default(),
            current: 0,
            ts_flush: INTERVAL_MS,
            updated: false,
            ts_probe: 0,
            probe_wait: 0,
            snd_queue: VecDeque::new(),
            snd_buf: VecDeque::new(),
            rcv_queue: VecDeque::new(),
            rcv_whole: 0,
            rcv_buf: VecDeque::new(),
            acks: Vec::new(),
            out: Vec::new(),
            check_code_mismatches: 0,
            outside_window: 0,
            push_too_long: 0,
            retransmits: 0,
        }
    }

    /// Validates the whole datagram before applying any of it, so a rejection changes nothing.
    pub fn input(&mut self, datagram: &[u8]) -> Result<(), Rejection> {
        let form = match self.form {
            Some(form) => form,
            None => segment::detect_form(datagram).ok_or(Rejection::FormUndecided)?,
        };

        self.validate(datagram, form)?;
        self.form = Some(form);

        let mut max_ack = None;
        let mut rest = datagram;
        while rest.len() >= form.header_len() {
            let (decoded, tail) = segment::decode(rest, form).expect("datagram validated above");
            self.apply(decoded, form, &mut max_ack);
            rest = tail;
        }

        if let Some(sn) = max_ack {
            self.parse_fast_ack(sn);
        }

        Ok(())
    }

    pub fn recv(&mut self) -> Option<Vec<u8>> {
        let first = self.rcv_queue.front()?;
        if self.rcv_queue.len() <= usize::from(first.frg) {
            return None;
        }

        let recover = self.rcv_whole >= usize::from(self.rcv_wnd);

        let mut message = Vec::new();
        let mut popped = 0;
        while let Some(segment) = self.rcv_queue.pop_front() {
            popped += 1;
            if message.is_empty() {
                message = segment.data;
            } else {
                message.extend_from_slice(&segment.data);
            }

            if segment.frg == 0 {
                break;
            }
        }

        self.rcv_whole = self.rcv_whole.saturating_sub(popped);
        self.move_buf();
        if recover && self.rcv_whole < usize::from(self.rcv_wnd) {
            self.probe.ask_tell = true;
        }

        Some(message)
    }

    pub fn send(&mut self, message: &[u8]) -> Result<(), KcpError> {
        if message.is_empty() {
            return Err(KcpError::EmptyMessage);
        }

        let max = self.max_fragments.saturating_mul(self.mss);
        if message.len() > max {
            return Err(KcpError::MessageTooLarge { len: message.len(), max });
        }

        let count = message.len().div_ceil(self.mss);
        for (index, chunk) in message.chunks(self.mss).enumerate() {
            let frg = u8::try_from(count - index - 1).expect("fragments capped at FRG_LIMIT");
            self.snd_queue.push_back(Segment::new(frg, chunk.to_vec()));
        }

        Ok(())
    }

    pub fn update(&mut self, now_ms: u32, out: &mut impl FnMut(&[u8])) {
        self.current = now_ms;
        if !self.updated {
            self.updated = true;
            self.ts_flush = now_ms;
        }

        let mut slap = diff(now_ms, self.ts_flush);
        if !(-10_000..10_000).contains(&slap) {
            self.ts_flush = now_ms;
            slap = 0;
        }

        if slap >= 0 {
            self.ts_flush = self.ts_flush.wrapping_add(INTERVAL_MS);
            if diff(now_ms, self.ts_flush) >= 0 {
                self.ts_flush = now_ms.wrapping_add(INTERVAL_MS);
            }
            self.flush(out);
        }
    }

    /// A no-op before the first `update`, as in `ikcp_flush`: `current` is not the clock yet.
    pub fn flush(&mut self, out: &mut impl FnMut(&[u8])) {
        if !self.updated {
            return;
        }

        let form = self.form.unwrap_or(HeaderForm::Checked);
        let overhead = form.header_len();
        let mut header = SegmentHeader {
            conv: self.conv,
            token: self.token,
            cmd: Command::Ack,
            frg: 0,
            wnd: self.wnd_unused(),
            ts: 0,
            sn: 0,
            una: self.rcv_nxt,
        };

        for (sn, ts) in self.acks.drain(..) {
            make_room(&mut self.out, overhead, self.mtu, out);
            (header.sn, header.ts) = (sn, ts);
            header.encode(form, &[], &mut self.out);
        }

        (header.sn, header.ts) = (0, 0);
        self.probe_wnd_size();

        for (wanted, cmd) in [
            (self.probe.ask_send, Command::WindowAsk),
            (self.probe.ask_tell, Command::WindowTell),
        ] {
            if wanted {
                make_room(&mut self.out, overhead, self.mtu, out);
                header.cmd = cmd;
                header.encode(form, &[], &mut self.out);
            }
        }

        self.probe = Probe::default();

        self.fill_window();
        self.push_due(&mut header, form, out);

        if !self.out.is_empty() {
            out(&self.out);
            self.out.clear();
        }
    }

    /// Encodes every segment that is new or due for a resend, updating its timers.
    fn push_due(
        &mut self,
        header: &mut SegmentHeader,
        form: HeaderForm,
        out: &mut impl FnMut(&[u8]),
    ) {
        let overhead = form.header_len();
        header.cmd = Command::Push;
        for segment in &mut self.snd_buf {
            if segment.xmit == 0 {
                segment.rto = self.rx_rto;
                segment.resend_ts = self.current.wrapping_add(segment.rto);
            } else if diff(self.current, segment.resend_ts) >= 0 {
                segment.rto += self.rx_rto / 2;
                segment.resend_ts = self.current.wrapping_add(segment.rto);
            } else if segment.fast_ack >= FAST_RESEND {
                segment.fast_ack = 0;
                segment.resend_ts = self.current.wrapping_add(segment.rto);
            } else {
                continue;
            }

            if segment.xmit > 0 {
                self.retransmits += 1;
            }
            segment.xmit += 1;
            segment.ts = self.current;
            (header.frg, header.ts, header.sn) = (segment.frg, segment.ts, segment.sn);
            make_room(&mut self.out, overhead + segment.data.len(), self.mtu, out);
            header.encode(form, &segment.data, &mut self.out);
        }
    }

    /// Moves queued segments into the send buffer while the window has room.
    fn fill_window(&mut self) {
        let window = u32::from(self.snd_wnd.min(self.rmt_wnd));
        while diff(self.snd_nxt, self.snd_una.wrapping_add(window)) < 0 {
            let Some(mut segment) = self.snd_queue.pop_front() else {
                break;
            };

            segment.sn = self.snd_nxt;
            segment.rto = self.rx_rto;
            self.snd_nxt = self.snd_nxt.wrapping_add(1);
            self.snd_buf.push_back(segment);
        }
    }

    pub fn wait_snd(&self) -> usize {
        self.snd_buf.len() + self.snd_queue.len()
    }

    pub fn srtt(&self) -> Duration {
        Duration::from_millis(self.rx_srtt.into())
    }

    pub(crate) fn state(&self) -> LinkState {
        if self.snd_buf.iter().any(|segment| segment.xmit >= DEAD_LINK) {
            LinkState::Dead
        } else {
            LinkState::Alive
        }
    }

    pub fn form(&self) -> Option<HeaderForm> {
        self.form
    }

    pub fn take_check_code_mismatches(&mut self) -> u64 {
        std::mem::take(&mut self.check_code_mismatches)
    }

    pub fn take_outside_window(&mut self) -> u64 {
        std::mem::take(&mut self.outside_window)
    }

    pub fn take_push_too_long(&mut self) -> u64 {
        std::mem::take(&mut self.push_too_long)
    }

    /// Segments sent again after their rto or a fast resend, since the last take.
    pub fn take_retransmits(&mut self) -> u64 {
        std::mem::take(&mut self.retransmits)
    }

    fn validate(&self, datagram: &[u8], form: HeaderForm) -> Result<(), Rejection> {
        let mut rest = datagram;
        loop {
            let (decoded, tail) = segment::decode(rest, form)?;
            let header = decoded.header;
            if header.conv != self.conv {
                return Err(Rejection::UnknownConv);
            }

            if header.token != self.token {
                return Err(Rejection::TokenMismatch);
            }

            rest = tail;

            // A tail shorter than a header is ignored, as Starlight and `ikcp_input` do.
            if rest.len() < form.header_len() {
                return Ok(());
            }
        }
    }

    fn apply(&mut self, decoded: Decoded<'_>, form: HeaderForm, max_ack: &mut Option<u32>) {
        let Decoded { header, check, data } = decoded;
        self.rmt_wnd = header.wnd;
        self.parse_una(header.una);
        match header.cmd {
            Command::Ack => {
                let rtt = diff(self.current, header.ts);
                if rtt >= 0 {
                    self.update_ack(rtt.unsigned_abs());
                }

                self.parse_ack(header.sn);
                self.shrink_buf();

                match *max_ack {
                    Some(max) if diff(header.sn, max) <= 0 => {}
                    _ => *max_ack = Some(header.sn),
                }
            }
            Command::Push => {
                // The client's mss, not ours: a `Plain` client fills `mtu - 28` bytes.
                let client_mss = self.mtu.saturating_sub(form.header_len());
                if self.cap_push_length && data.len() > client_mss {
                    self.push_too_long += 1;
                    return;
                }

                let window_end = self.rcv_nxt.wrapping_add(self.rcv_wnd.into());
                if diff(header.sn, window_end) >= 0 {
                    self.outside_window += 1;
                    return;
                }

                // The 7.2 client skips a zero word and checks only pushes inside the window.
                if check != 0 && check != segment::check_code(data) {
                    self.check_code_mismatches += 1;
                    return;
                }

                self.acks.push((header.sn, header.ts));
                if diff(header.sn, self.rcv_nxt) >= 0 {
                    self.parse_data(header.sn, header.frg, data);
                }
            }
            Command::WindowAsk => self.probe.ask_tell = true,
            Command::WindowTell => {}
        }
    }

    fn parse_una(&mut self, una: u32) {
        while self
            .snd_buf
            .front()
            .is_some_and(|segment| diff(una, segment.sn) > 0)
        {
            self.snd_buf.pop_front();
        }
        self.shrink_buf();
    }

    fn shrink_buf(&mut self) {
        self.snd_una = self
            .snd_buf
            .front()
            .map_or(self.snd_nxt, |segment| segment.sn);
    }

    fn in_flight(&self, sn: u32) -> bool {
        diff(sn, self.snd_una) >= 0 && diff(sn, self.snd_nxt) < 0
    }

    fn parse_ack(&mut self, sn: u32) {
        if !self.in_flight(sn) {
            return;
        }

        if let Some(index) = self
            .snd_buf
            .iter()
            .position(|segment| diff(segment.sn, sn) >= 0)
            && self.snd_buf[index].sn == sn
        {
            self.snd_buf.remove(index);
        }
    }

    fn parse_fast_ack(&mut self, sn: u32) {
        if !self.in_flight(sn) {
            return;
        }

        for segment in &mut self.snd_buf {
            if diff(sn, segment.sn) <= 0 {
                break;
            }
            segment.fast_ack += 1;
        }
    }

    fn update_ack(&mut self, rtt: u32) {
        let rtt = u64::from(rtt);
        let (mut srtt, mut rttval) = (u64::from(self.rx_srtt), u64::from(self.rx_rttval));
        if srtt == 0 {
            (srtt, rttval) = (rtt, rtt / 2);
        } else {
            rttval = (3 * rttval + rtt.abs_diff(srtt)) / 4;
            srtt = ((7 * srtt + rtt) / 8).max(1);
        }

        let rto = srtt + u64::from(INTERVAL_MS).max(4 * rttval);
        let narrow = |value: u64| u32::try_from(value).expect("bounded by an i32 round trip");
        self.rx_srtt = narrow(srtt);
        self.rx_rttval = narrow(rttval);
        self.rx_rto = narrow(rto.clamp(RTO_MIN_MS.into(), RTO_MAX_MS.into()));
    }

    fn parse_data(&mut self, sn: u32, frg: u8, data: &[u8]) {
        let mut index = self.rcv_buf.len();
        while index > 0 {
            let existing = self.rcv_buf[index - 1].sn;
            if existing == sn {
                return;
            }

            if diff(sn, existing) > 0 {
                break;
            }

            index -= 1;
        }

        let mut segment = Segment::new(frg, data.to_vec());
        segment.sn = sn;
        self.rcv_buf.insert(index, segment);
        self.move_buf();
    }

    /// An honest message has at most `FRG_LIMIT` fragments, so a longer unfinished tail waits.
    fn move_buf(&mut self) {
        while self.rcv_whole < usize::from(self.rcv_wnd)
            && self.rcv_queue.len() < self.rcv_whole + FRG_LIMIT
            && self
                .rcv_buf
                .front()
                .is_some_and(|segment| segment.sn == self.rcv_nxt)
        {
            let segment = self.rcv_buf.pop_front().expect("front checked above");
            let last = segment.frg == 0;
            self.rcv_queue.push_back(segment);
            self.rcv_nxt = self.rcv_nxt.wrapping_add(1);
            if last {
                self.rcv_whole = self.rcv_queue.len();
            }
        }
    }

    fn wnd_unused(&self) -> u16 {
        let queued = u16::try_from(self.rcv_whole).unwrap_or(u16::MAX);
        self.rcv_wnd.saturating_sub(queued)
    }

    fn probe_wnd_size(&mut self) {
        if self.rmt_wnd != 0 {
            (self.ts_probe, self.probe_wait) = (0, 0);
            return;
        }

        if self.probe_wait == 0 {
            self.probe_wait = PROBE_INIT_MS;
            self.ts_probe = self.current.wrapping_add(self.probe_wait);
        } else if diff(self.current, self.ts_probe) >= 0 {
            self.probe_wait = self.probe_wait.max(PROBE_INIT_MS);
            self.probe_wait = (self.probe_wait + self.probe_wait / 2).min(PROBE_LIMIT_MS);
            self.ts_probe = self.current.wrapping_add(self.probe_wait);
            self.probe.ask_send = true;
        }
    }
}

impl Segment {
    fn new(frg: u8, data: Vec<u8>) -> Self {
        Self {
            frg,
            ts: 0,
            sn: 0,
            resend_ts: 0,
            rto: 0,
            fast_ack: 0,
            xmit: 0,
            data,
        }
    }
}

/// Sends the datagram being built when `need` more bytes would push it past the MTU.
fn make_room(buffer: &mut Vec<u8>, need: usize, mtu: usize, out: &mut impl FnMut(&[u8])) {
    if !buffer.is_empty() && buffer.len() + need > mtu {
        out(buffer);
        buffer.clear();
    }
}

/// `ikcp.c`'s `_itimediff`: sequence numbers and timestamps compare across the u32 wrap.
fn diff(later: u32, earlier: u32) -> i32 {
    later.wrapping_sub(earlier) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONV: u32 = 0x0102_0304;
    const TOKEN: u32 = 0x0a0b_0c0d;

    fn pair() -> (Control, Control) {
        let config = KcpConfig::default();
        let mut client = Control::new(CONV, TOKEN, &config);
        let mut server = Control::new(CONV, TOKEN, &config);
        client.update(0, &mut |_| {});
        server.update(0, &mut |_| {});

        (client, server)
    }

    fn flushed(control: &mut Control) -> Vec<Vec<u8>> {
        let mut datagrams = Vec::new();
        control.flush(&mut |datagram| datagrams.push(datagram.to_vec()));

        datagrams
    }

    fn updated(control: &mut Control, now_ms: u32) -> Vec<Vec<u8>> {
        let mut datagrams = Vec::new();
        control.update(now_ms, &mut |datagram| datagrams.push(datagram.to_vec()));

        datagrams
    }

    fn deliver(to: &mut Control, datagrams: &[Vec<u8>]) {
        for datagram in datagrams {
            to.input(datagram).unwrap();
        }
    }

    fn received(control: &mut Control) -> Vec<Vec<u8>> {
        std::iter::from_fn(|| control.recv()).collect()
    }

    fn headers(datagrams: &[Vec<u8>]) -> Vec<SegmentHeader> {
        let mut headers = Vec::new();
        for datagram in datagrams {
            let mut rest = &datagram[..];
            while !rest.is_empty() {
                let (decoded, tail) = segment::decode(rest, HeaderForm::Checked).unwrap();
                headers.push(decoded.header);
                rest = tail;
            }
        }

        headers
    }

    fn pushes(datagrams: &[Vec<u8>]) -> Vec<u32> {
        let headers = headers(datagrams).into_iter();
        headers
            .filter(|header| header.cmd == Command::Push)
            .map(|header| header.sn)
            .collect()
    }

    fn one_segment_message(fill: u8) -> Vec<u8> {
        vec![fill; KcpConfig::default().mtu - 32]
    }

    #[test]
    fn message_larger_than_mss_is_fragmented_and_reassembled() {
        let (mut client, mut server) = pair();
        let message: Vec<u8> = (0..4000u32).map(|byte| byte as u8).collect();
        client.send(&message).unwrap();
        let datagrams = flushed(&mut client);
        assert_eq!(pushes(&datagrams).len(), 4);
        deliver(&mut server, &datagrams);
        assert_eq!(received(&mut server), [message]);
    }

    #[test]
    fn out_of_order_segments_are_delivered_in_send_order() {
        let (mut client, mut server) = pair();
        let messages: Vec<_> = (1..=3).map(one_segment_message).collect();
        for message in &messages {
            client.send(message).unwrap();
        }

        let mut datagrams = flushed(&mut client);
        assert_eq!(datagrams.len(), 3);
        datagrams.reverse();
        deliver(&mut server, &datagrams);
        assert_eq!(received(&mut server), messages);
    }

    #[test]
    fn duplicate_segment_is_delivered_once() {
        let (mut client, mut server) = pair();
        client.send(b"once").unwrap();
        let datagrams = flushed(&mut client);
        deliver(&mut server, &datagrams);
        deliver(&mut server, &datagrams);
        assert_eq!(received(&mut server), [b"once".to_vec()]);
    }

    #[test]
    fn lost_segment_is_retransmitted_after_its_rto() {
        let (mut client, _) = pair();
        client.send(b"lost").unwrap();
        assert_eq!(pushes(&flushed(&mut client)), [0]);
        for now_ms in (10..200).step_by(10) {
            assert_eq!(pushes(&updated(&mut client, now_ms)), [] as [u32; 0]);
        }

        assert_eq!(pushes(&updated(&mut client, 200)), [0]);
        assert_eq!(client.take_retransmits(), 1);
        assert_eq!(client.take_retransmits(), 0);
    }

    #[test]
    fn two_duplicate_acks_trigger_a_fast_resend() {
        let (mut client, mut server) = pair();
        for fill in 0..3 {
            client.send(&one_segment_message(fill)).unwrap();
        }

        let datagrams = flushed(&mut client);
        for datagram in &datagrams[1..] {
            deliver(&mut server, std::slice::from_ref(datagram));
            deliver(&mut client, &flushed(&mut server));
        }

        assert_eq!(pushes(&updated(&mut client, 20)), [0]);
        assert_eq!(client.take_retransmits(), 1);
    }

    #[test]
    fn segment_retransmitted_twenty_times_marks_the_link_dead() {
        let (mut client, _) = pair();
        client.send(b"void").unwrap();
        let mut transmits = pushes(&flushed(&mut client)).len();
        let mut now_ms = 0;
        while client.state() == LinkState::Alive {
            assert!(transmits < 20, "alive after {transmits} transmits");
            now_ms += 10;
            transmits += pushes(&updated(&mut client, now_ms)).len();
        }

        assert_eq!(transmits, 20);
    }

    #[test]
    fn dead_state_clears_when_the_dead_segment_is_acknowledged() {
        let (mut client, mut server) = pair();
        client.send(b"late").unwrap();
        let mut last = flushed(&mut client);
        let mut now_ms = 0;
        while client.state() == LinkState::Alive {
            now_ms += 10;
            let datagrams = updated(&mut client, now_ms);
            if !pushes(&datagrams).is_empty() {
                last = datagrams;
            }
        }

        deliver(&mut server, &last);
        deliver(&mut client, &flushed(&mut server));
        assert_eq!(client.state(), LinkState::Alive);
        assert_eq!(client.wait_snd(), 0);
    }

    #[test]
    fn sequence_numbers_wrap_without_losing_order() {
        let (mut client, mut server) = pair();
        let start = u32::MAX - 1;
        (client.snd_una, client.snd_nxt, server.rcv_nxt) = (start, start, start);
        let messages: Vec<_> = (1..=4).map(one_segment_message).collect();
        for message in &messages {
            client.send(message).unwrap();
        }

        let mut datagrams = flushed(&mut client);
        assert_eq!(pushes(&datagrams), [start, u32::MAX, 0, 1]);
        datagrams.swap(1, 2);
        deliver(&mut server, &datagrams);
        assert_eq!(received(&mut server), messages);
        deliver(&mut client, &flushed(&mut server));
        assert_eq!(client.wait_snd(), 0);
    }

    #[test]
    fn message_over_the_receive_window_is_refused() {
        let (mut client, _) = pair();
        let max = 255 * (1200 - 32);
        assert_eq!(max, 297_840);
        assert_eq!(
            client.send(&vec![0; max + 1]),
            Err(KcpError::MessageTooLarge { len: max + 1, max })
        );
        assert_eq!(client.send(&[]), Err(KcpError::EmptyMessage));
        assert_eq!(client.send(&vec![0; max]), Ok(()));
        assert_eq!(client.wait_snd(), 255);
    }

    #[test]
    fn message_with_more_fragments_than_the_receive_window_is_still_delivered() {
        let config = KcpConfig { receive_window: 8, ..KcpConfig::default() };
        let mut server = Control::new(CONV, TOKEN, &config);
        let mut client = Control::new(CONV, TOKEN, &KcpConfig::default());
        server.update(0, &mut |_| {});
        client.update(0, &mut |_| {});

        // The 7.2 client's sends right after login: the third is 9 segments.
        let mss = KcpConfig::default().mtu - 32;
        let messages = [
            vec![1; 5170],
            vec![2; 19],
            vec![3; 8 * mss + 11],
            vec![4; 19],
        ];
        for message in &messages {
            client.send(message).unwrap();
        }

        let mut delivered = Vec::new();
        for now_ms in (10..5000).step_by(10) {
            deliver(&mut server, &updated(&mut client, now_ms));
            delivered.extend(received(&mut server));
            deliver(&mut client, &updated(&mut server, now_ms));
        }

        assert_eq!(delivered, messages);
        assert_eq!(client.wait_snd(), 0);
    }

    #[test]
    fn ack_of_an_unfinished_message_keeps_the_window_open() {
        let config = KcpConfig { receive_window: 8, ..KcpConfig::default() };
        let mut server = Control::new(CONV, TOKEN, &config);
        server.update(0, &mut |_| {});

        let datagram: Vec<u8> = (0..8u8)
            .flat_map(|sn| fragment(u32::from(sn), 8 - sn, b"part"))
            .collect();
        server.input(&datagram).unwrap();

        assert_eq!(server.recv(), None);
        let windows: Vec<u16> = headers(&flushed(&mut server))
            .iter()
            .map(|header| header.wnd)
            .collect();
        assert_eq!(windows, [8; 8]);
    }

    #[test]
    fn fragments_that_never_finish_a_message_stay_bounded() {
        let config = KcpConfig { receive_window: 8, ..KcpConfig::default() };
        let mut server = Control::new(CONV, TOKEN, &config);
        server.update(0, &mut |_| {});

        let datagram: Vec<u8> = (0..2000u32)
            .flat_map(|sn| fragment(sn, (sn % 5 + 1) as u8, b"x"))
            .collect();
        server.input(&datagram).unwrap();

        assert!(
            server.rcv_queue.len() <= FRG_LIMIT,
            "{}",
            server.rcv_queue.len()
        );
        assert!(server.rcv_buf.len() <= 8, "{}", server.rcv_buf.len());
        let popped = server.recv().expect("a full tail is popped as one message");
        assert_eq!(popped.len(), FRG_LIMIT);
    }

    #[test]
    fn zero_remote_window_starts_probing_after_seven_seconds() {
        let (mut client, _) = pair();
        client.rmt_wnd = 0;
        let asks = |datagrams: &[Vec<u8>]| {
            let headers = headers(datagrams).into_iter();
            headers
                .filter(|header| header.cmd == Command::WindowAsk)
                .count()
        };

        for now_ms in (10..7010).step_by(10) {
            assert_eq!(
                asks(&updated(&mut client, now_ms)),
                0,
                "probed at {now_ms} ms"
            );
        }

        assert_eq!(asks(&updated(&mut client, 7010)), 1);
    }

    #[test]
    fn window_probe_wait_grows_by_half_up_to_two_minutes() {
        let (mut client, _) = pair();
        client.rmt_wnd = 0;
        let mut waits = Vec::new();
        let mut now_ms = 0;
        while waits.len() < 9 {
            now_ms += 10;
            let headers = headers(&updated(&mut client, now_ms));
            if headers
                .iter()
                .any(|header| header.cmd == Command::WindowAsk)
            {
                waits.push(client.probe_wait);
            }
        }

        let expected = [
            10_500, 15_750, 23_625, 35_437, 53_155, 79_732, 119_598, 120_000, 120_000,
        ];
        assert_eq!(waits, expected);
    }

    #[test]
    fn rto_follows_the_ikcp_round_trip_estimator() {
        let (mut client, _) = pair();
        client.update_ack(100);
        assert_eq!(
            (client.rx_srtt, client.rx_rttval, client.rx_rto),
            (100, 50, 300)
        );
        client.update_ack(60);
        assert_eq!(
            (client.rx_srtt, client.rx_rttval, client.rx_rto),
            (95, 47, 283)
        );
    }

    #[test]
    fn rto_is_clamped_between_twenty_milliseconds_and_sixty_seconds() {
        let (mut fast, mut slow) = pair();
        fast.update_ack(1);
        assert_eq!(fast.rx_rto, 20);
        slow.update_ack(100_000);
        assert_eq!(slow.rx_rto, 60_000);
    }

    fn push(sn: u32, data: &[u8]) -> Vec<u8> {
        push_with(sn, 256, 0, data)
    }

    fn push_with(sn: u32, wnd: u16, una: u32, data: &[u8]) -> Vec<u8> {
        push_in(HeaderForm::Checked, sn, wnd, una, data)
    }

    fn push_in(form: HeaderForm, sn: u32, wnd: u16, una: u32, data: &[u8]) -> Vec<u8> {
        let header = SegmentHeader {
            conv: CONV,
            token: TOKEN,
            cmd: Command::Push,
            frg: 0,
            wnd,
            ts: 0,
            sn,
            una,
        };
        let mut datagram = Vec::new();
        header.encode(form, data, &mut datagram);

        datagram
    }

    fn fragment(sn: u32, frg: u8, data: &[u8]) -> Vec<u8> {
        let header = SegmentHeader {
            conv: CONV,
            token: TOKEN,
            cmd: Command::Push,
            frg,
            wnd: 256,
            ts: 0,
            sn,
            una: 0,
        };
        let mut datagram = Vec::new();
        header.encode(HeaderForm::Checked, data, &mut datagram);

        datagram
    }

    #[test]
    fn push_outside_the_receive_window_is_skipped_and_the_rest_of_the_datagram_applies() {
        let (_, mut server) = pair();
        let outside = push_with(257, 7, 0, b"far");
        let datagram = [push(0, b"near"), push(256, b"edge"), outside].concat();
        assert_eq!(server.input(&datagram), Ok(()));
        assert_eq!(server.acks, [(0, 0), (256, 0)]);
        assert_eq!(server.take_outside_window(), 1);
        assert_eq!(server.take_outside_window(), 0);
        assert_eq!(server.rmt_wnd, 7);
        assert_eq!(server.rcv_buf.len(), 1);
        assert_eq!(received(&mut server), [b"near".to_vec()]);
    }

    #[test]
    fn push_longer_than_the_mss_is_accepted_with_the_cap_off() {
        let config = KcpConfig { mtu: 100, ..KcpConfig::default() };
        let mut server = Control::new(CONV, TOKEN, &config);
        server.update(0, &mut |_| {});
        assert_eq!(server.input(&push(0, &[1; 101])), Ok(()));
        assert_eq!(server.rcv_nxt, 1);
    }

    /// An mss of 68.
    fn capped_at_a_one_hundred_byte_mtu() -> Control {
        let config = KcpConfig {
            mtu: 100,
            cap_push_length: true,
            ..KcpConfig::default()
        };
        let mut server = Control::new(CONV, TOKEN, &config);
        server.update(0, &mut |_| {});

        server
    }

    #[test]
    fn push_longer_than_the_mss_is_skipped_and_its_wnd_and_una_still_apply() {
        let mut server = capped_at_a_one_hundred_byte_mtu();
        server.send(b"reply").unwrap();
        flushed(&mut server);

        let oversized = push_with(1, 7, 1, &[2; 69]);
        let datagram = [push(0, &[1; 68]), push(2, b"ok"), oversized].concat();

        assert_eq!(server.input(&datagram), Ok(()));
        assert_eq!(server.acks, [(0, 0), (2, 0)]);
        assert_eq!(server.take_push_too_long(), 1);
        assert_eq!(server.take_push_too_long(), 0);
        assert_eq!(server.rmt_wnd, 7);
        assert!(server.snd_buf.is_empty());
        assert_eq!(server.rcv_buf.len(), 1);
        assert_eq!(received(&mut server), [vec![1; 68]]);
    }

    #[test]
    fn plain_client_full_push_of_mtu_less_28_passes_the_cap() {
        let mut server = capped_at_a_one_hundred_byte_mtu();
        let datagram = [
            push_in(HeaderForm::Plain, 0, 256, 0, &[1; 72]),
            push_in(HeaderForm::Plain, 1, 256, 0, &[2; 73]),
        ]
        .concat();
        assert_eq!(server.input(&datagram), Ok(()));
        assert_eq!(server.form(), Some(HeaderForm::Plain));
        assert_eq!(server.take_push_too_long(), 1);
        assert_eq!(received(&mut server), [vec![1; 72]]);
    }

    #[test]
    fn push_longer_than_the_mss_and_outside_the_window_counts_only_as_push_too_long() {
        let mut server = capped_at_a_one_hundred_byte_mtu();
        assert_eq!(server.input(&push(256, &[2; 69])), Ok(()));
        assert_eq!(server.take_push_too_long(), 1);
        assert_eq!(server.take_outside_window(), 0);
    }

    #[test]
    fn push_longer_than_the_mss_with_a_wrong_check_code_counts_only_as_push_too_long() {
        let mut server = capped_at_a_one_hundred_byte_mtu();
        let datagram = with_wrong_check(push(0, &[2; 69]));
        assert_eq!(server.input(&datagram), Ok(()));
        assert_eq!(server.take_push_too_long(), 1);
        assert_eq!(server.take_check_code_mismatches(), 0);
    }

    #[test]
    fn output_datagrams_never_exceed_the_mtu() {
        let (mut client, mut server) = pair();
        for length in [1, 31, 500, 1167, 1168, 1169, 5000, 50_000] {
            client.send(&vec![7; length]).unwrap();
        }

        let datagrams = flushed(&mut client);
        deliver(&mut server, &datagrams);
        let acks = flushed(&mut server);
        assert!(acks.len() > 1);
        for datagram in datagrams.iter().chain(&acks) {
            assert!(datagram.len() <= 1200, "{} byte datagram", datagram.len());
        }
    }

    #[test]
    fn token_mismatch_rejects_the_datagram() {
        let (mut client, _) = pair();
        let mut server = Control::new(CONV, TOKEN + 1, &KcpConfig::default());
        client.send(b"forged").unwrap();
        let datagrams = flushed(&mut client);
        assert_eq!(server.input(&datagrams[0]), Err(Rejection::TokenMismatch));
        assert_eq!(server.form(), None);
        assert_eq!(server.recv(), None);
    }

    #[test]
    fn trailing_bytes_shorter_than_a_header_are_ignored() {
        let (mut client, mut server) = pair();
        client.send(b"first").unwrap();
        deliver(&mut server, &flushed(&mut client));
        client.send(b"second").unwrap();
        let mut datagram = flushed(&mut client).remove(0);
        assert_eq!(server.input(&datagram[..31]), Err(Rejection::BadLength));
        datagram.extend_from_slice(&[0; 31]);
        deliver(&mut server, &[datagram]);
        assert_eq!(
            received(&mut server),
            [b"first".to_vec(), b"second".to_vec()]
        );
    }

    #[test]
    fn flush_before_the_first_update_sends_nothing() {
        let mut client = Control::new(CONV, TOKEN, &KcpConfig::default());
        client.send(b"early").unwrap();
        assert!(flushed(&mut client).is_empty());
        let headers = headers(&updated(&mut client, 100_000));
        assert_eq!(headers.len(), 1);
        assert_eq!((headers[0].cmd, headers[0].ts), (Command::Push, 100_000));
    }

    fn with_wrong_check(mut datagram: Vec<u8>) -> Vec<u8> {
        datagram[28] ^= 0xff;
        datagram
    }

    #[test]
    fn push_with_a_wrong_check_code_is_rejected_and_counted() {
        let (_, mut server) = pair();
        server.send(b"reply").unwrap();
        flushed(&mut server);

        let wrong = with_wrong_check(push_with(2, 9, 1, b"bad"));
        let datagram = [push(1, b"next"), wrong, push_with(0, 7, 0, b"first")].concat();

        assert_eq!(server.input(&datagram), Ok(()));
        assert_eq!(server.acks, [(1, 0), (0, 0)]);
        assert_eq!(server.take_check_code_mismatches(), 1);
        assert_eq!(server.take_check_code_mismatches(), 0);
        assert_eq!(server.rmt_wnd, 7);
        assert!(server.snd_buf.is_empty());
        assert!(server.rcv_buf.is_empty());
        assert_eq!(received(&mut server), [b"first".to_vec(), b"next".to_vec()]);
    }

    #[test]
    fn push_with_a_zero_check_word_is_accepted() {
        let (_, mut server) = pair();
        let mut datagram = push(0, b"hello");
        datagram[28..32].fill(0);
        assert_eq!(server.input(&datagram), Ok(()));
        assert_eq!(server.take_check_code_mismatches(), 0);
        assert_eq!(received(&mut server), [b"hello".to_vec()]);
    }

    #[test]
    fn push_outside_the_window_with_a_wrong_check_code_counts_only_as_outside_window() {
        let (_, mut server) = pair();
        assert_eq!(server.input(&with_wrong_check(push(256, b"far"))), Ok(()));
        assert_eq!(server.take_outside_window(), 1);
        assert_eq!(server.take_check_code_mismatches(), 0);
    }

    #[test]
    fn ack_with_a_nonzero_check_word_is_applied() {
        let (mut client, mut server) = pair();
        client.send(b"hello").unwrap();
        deliver(&mut server, &flushed(&mut client));
        let mut acks = flushed(&mut server).remove(0);
        acks[28..32].copy_from_slice(&[0xff; 4]);
        assert_eq!(client.input(&acks), Ok(()));
        assert_eq!(client.take_check_code_mismatches(), 0);
        assert_eq!(client.wait_snd(), 0);
    }
}
