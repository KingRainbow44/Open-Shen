use open_shen_crypto::XorPad;

use crate::config::LimitsConfig;
use crate::session::frame::{Frame, FrameError};

/// Outbound moves to the session pad at the switch, inbound on the first frame under it.
pub(crate) struct Cipher {
    region: XorPad,
    session: Option<XorPad>,
    inbound: InboundKey,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InboundKey {
    Region,
    Staged,
    Session,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "routing picks the key of each send")
)]
pub(crate) enum OutboundKey {
    Region,
    Current,
}

impl Cipher {
    pub fn new(region: XorPad) -> Self {
        Self {
            region,
            session: None,
            inbound: InboundKey::Region,
        }
    }

    pub fn inbound(&self) -> InboundKey {
        self.inbound
    }

    /// Decrypts in place and parses; while staged, only a frame the region pad fails moves keys.
    pub fn open<'a>(
        &mut self,
        message: &'a mut [u8],
        limits: &LimitsConfig,
    ) -> Result<Frame<'a>, FrameError> {
        let pad = match (self.inbound, &self.session) {
            (InboundKey::Staged, Some(session))
                if !parses_under(&self.region, message, limits)
                    && parses_under(session, message, limits) =>
            {
                self.inbound = InboundKey::Session;
                session
            }
            (InboundKey::Session, Some(session)) => session,
            _ => &self.region,
        };
        pad.apply(message);
        Frame::parse(message, limits)
    }

    #[cfg_attr(not(test), expect(dead_code, reason = "only `Outbound` seals frames"))]
    pub fn seal(&self, frame: &mut [u8], key: OutboundKey) {
        match (key, &self.session) {
            (OutboundKey::Current, Some(session)) => session.apply(frame),
            _ => self.region.apply(frame),
        }
    }

    /// Outbound `Current` moves now, inbound keeps the region pad until a frame opens under it.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "routing's token step switches through `Outbound`")
    )]
    pub fn switch_to_session(&mut self, pad: XorPad) {
        if self.session.is_some() {
            return;
        }
        self.session = Some(pad);
        self.inbound = InboundKey::Staged;
    }
}

/// A full parse, not the head magic: two pads share their first two bytes once in 65 536 seeds.
fn parses_under(pad: &XorPad, message: &mut [u8], limits: &LimitsConfig) -> bool {
    pad.apply(message);
    let parses = Frame::parse(message, limits).is_ok();
    pad.apply(message);
    parses
}

#[cfg(test)]
mod tests {
    use open_shen_proto::CmdId;

    use super::*;
    use crate::session::frame::write_frame;

    fn pad(seed: u8) -> XorPad {
        XorPad::from_bytes(std::array::from_fn(|index| {
            (index as u8).wrapping_mul(31) ^ seed
        }))
    }

    fn plain_frame() -> Vec<u8> {
        let mut out = Vec::new();
        write_frame(CmdId(26605), &[], &[0x08, 0x01], &mut out);
        out
    }

    fn sealed_with(pad: &XorPad) -> Vec<u8> {
        let mut frame = plain_frame();
        pad.apply(&mut frame);
        frame
    }

    fn opens(cipher: &mut Cipher, mut message: Vec<u8>) -> bool {
        cipher.open(&mut message, &LimitsConfig::default()).is_ok()
    }

    fn outbound(cipher: &Cipher) -> Vec<u8> {
        let mut frame = plain_frame();
        cipher.seal(&mut frame, OutboundKey::Current);
        frame
    }

    #[test]
    fn frames_before_the_switch_use_the_region_pad() {
        let region = pad(1);
        let mut cipher = Cipher::new(region.clone());
        assert!(opens(&mut cipher, sealed_with(&region)));
        assert!(!opens(&mut cipher, sealed_with(&pad(2))));
        assert_eq!(outbound(&cipher), sealed_with(&region));
        let mut frame = plain_frame();
        cipher.seal(&mut frame, OutboundKey::Region);
        assert_eq!(frame, sealed_with(&region));
    }

    #[test]
    fn outbound_moves_to_the_session_pad_at_the_switch() {
        let region = pad(1);
        let session = pad(2);
        let mut cipher = Cipher::new(region.clone());
        cipher.switch_to_session(session.clone());
        assert_eq!(cipher.inbound(), InboundKey::Staged);
        assert_eq!(outbound(&cipher), sealed_with(&session));
        assert!(opens(&mut cipher, sealed_with(&region)));
        assert_eq!(outbound(&cipher), sealed_with(&session));
        let mut frame = plain_frame();
        cipher.seal(&mut frame, OutboundKey::Region);
        assert_eq!(frame, sealed_with(&region));
    }

    #[test]
    fn a_second_switch_before_the_move_keeps_the_first_pad() {
        let session = pad(2);
        let mut cipher = Cipher::new(pad(1));
        cipher.switch_to_session(session.clone());
        cipher.switch_to_session(pad(3));
        assert_eq!(outbound(&cipher), sealed_with(&session));
        assert!(opens(&mut cipher, sealed_with(&session)));
        assert_eq!(cipher.inbound(), InboundKey::Session);
    }

    #[test]
    fn inbound_tries_the_staged_pad_when_the_region_pad_fails() {
        let session = pad(2);
        let mut cipher = Cipher::new(pad(1));
        cipher.switch_to_session(session.clone());
        let mut message = sealed_with(&session);
        let frame = cipher.open(&mut message, &LimitsConfig::default()).unwrap();
        assert_eq!(frame.cmd_id, CmdId(26605));
        assert_eq!(frame.body, [0x08, 0x01]);
    }

    #[test]
    fn the_first_session_frame_moves_inbound_to_the_session_pad() {
        let session = pad(2);
        let mut cipher = Cipher::new(pad(1));
        cipher.switch_to_session(session.clone());
        assert!(opens(&mut cipher, sealed_with(&session)));
        assert_eq!(cipher.inbound(), InboundKey::Session);
        assert_eq!(outbound(&cipher), sealed_with(&session));
    }

    #[test]
    fn the_region_pad_is_never_tried_after_the_move() {
        let region = pad(1);
        let session = pad(2);
        let mut cipher = Cipher::new(region.clone());
        cipher.switch_to_session(session.clone());
        assert!(opens(&mut cipher, sealed_with(&session)));
        assert!(!opens(&mut cipher, sealed_with(&region)));
        assert!(opens(&mut cipher, sealed_with(&session)));
        let mut frame = plain_frame();
        cipher.seal(&mut frame, OutboundKey::Region);
        assert_eq!(frame, sealed_with(&region));
    }

    #[test]
    fn frame_that_opens_under_neither_key_is_a_frame_error() {
        let mut cipher = Cipher::new(pad(1));
        cipher.switch_to_session(pad(2));
        let mut message = sealed_with(&pad(3));
        let result = cipher.open(&mut message, &LimitsConfig::default());
        assert!(matches!(result, Err(FrameError::HeadMagic(_))));
        assert_eq!(cipher.inbound(), InboundKey::Staged);
    }

    #[test]
    fn a_session_frame_whose_magic_also_reads_under_the_region_pad_still_opens() {
        let region = pad(1);
        let mut bytes = *pad(2).as_bytes();
        bytes[..2].copy_from_slice(&region.as_bytes()[..2]);
        let session = XorPad::from_bytes(bytes);
        let mut cipher = Cipher::new(region);
        cipher.switch_to_session(session.clone());
        assert!(opens(&mut cipher, sealed_with(&session)));
        assert_eq!(cipher.inbound(), InboundKey::Session);
    }

    #[test]
    fn a_malformed_frame_under_the_staged_pad_does_not_move_the_keys() {
        let region = pad(1);
        let session = pad(2);
        let mut cipher = Cipher::new(region.clone());
        cipher.switch_to_session(session.clone());
        let mut broken = plain_frame();
        let tail = broken.len() - 1;
        broken[tail] ^= 0xff;
        session.apply(&mut broken);
        assert!(!opens(&mut cipher, broken));
        assert_eq!(cipher.inbound(), InboundKey::Staged);
        assert!(opens(&mut cipher, sealed_with(&region)));
    }

    #[test]
    fn a_second_switch_after_the_move_changes_nothing() {
        let session = pad(2);
        let mut cipher = Cipher::new(pad(1));
        cipher.switch_to_session(session.clone());
        assert!(opens(&mut cipher, sealed_with(&session)));
        cipher.switch_to_session(pad(3));
        assert_eq!(cipher.inbound(), InboundKey::Session);
        assert!(opens(&mut cipher, sealed_with(&session)));
        assert_eq!(outbound(&cipher), sealed_with(&session));
    }

    #[test]
    fn a_message_shorter_than_the_magic_is_too_short() {
        let mut cipher = Cipher::new(pad(1));
        cipher.switch_to_session(pad(2));
        let mut message = vec![0x45];
        let result = cipher.open(&mut message, &LimitsConfig::default());
        assert_eq!(result, Err(FrameError::TooShort(1)));
    }
}
