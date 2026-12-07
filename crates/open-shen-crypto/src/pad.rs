use std::fmt;
use std::sync::Arc;

pub const PAD_LEN: usize = 4096;

/// Byte i of a message is XORed with pad[i % 4096].
///
/// The offset restarts at 0 for every message.
#[derive(Clone)]
pub struct XorPad(Arc<[u8; PAD_LEN]>);

impl XorPad {
    pub fn from_bytes(bytes: [u8; PAD_LEN]) -> Self {
        Self(Arc::new(bytes))
    }

    pub fn as_bytes(&self) -> &[u8; PAD_LEN] {
        &self.0
    }

    pub fn apply(&self, data: &mut [u8]) {
        for (byte, key) in data.iter_mut().zip(self.0.iter().cycle()) {
            *byte ^= key;
        }
    }
}

impl fmt::Debug for XorPad {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("XorPad(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counting_pad() -> XorPad {
        XorPad::from_bytes(std::array::from_fn(|i| (i * 7 + 3) as u8))
    }

    #[test]
    fn applying_a_pad_twice_restores_the_message() {
        let pad = counting_pad();
        let message: Vec<u8> = (0..100u8).collect();
        let mut data = message.clone();
        pad.apply(&mut data);
        assert_ne!(data, message);
        pad.apply(&mut data);
        assert_eq!(data, message);
    }

    #[test]
    fn pad_offset_restarts_at_zero_for_each_message() {
        let pad = counting_pad();
        let mut first = [0u8; 10];
        let mut second = [0u8; 10];
        pad.apply(&mut first);
        pad.apply(&mut second);
        assert_eq!(first, second);
        assert_eq!(first[..], pad.as_bytes()[..10]);
    }

    #[test]
    fn messages_longer_than_the_pad_wrap_around() {
        let pad = counting_pad();
        let mut data = vec![0u8; PAD_LEN + 5];
        pad.apply(&mut data);
        assert_eq!(data[PAD_LEN..], pad.as_bytes()[..5]);
    }

    #[test]
    fn debug_output_does_not_contain_key_bytes() {
        let pad = XorPad::from_bytes([0xAB; PAD_LEN]);
        let debug = format!("{pad:?}");
        assert_eq!(debug, "XorPad(..)");
    }
}
