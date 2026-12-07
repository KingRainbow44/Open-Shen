/// A layout over this many bytes is refused with `FAIL`.
pub(super) const MAX_LAYOUT: usize = 256 * 1024;

/// Ten decimal digits, the client's share code shape.
///
/// The number is the record key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ShareCode(pub(super) u32);

impl ShareCode {
    /// Exactly ten ASCII digits whose number fits a `u32`.
    pub(super) fn parse(text: &str) -> Option<Self> {
        if text.len() != 10 || !text.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }

        text.parse().ok().map(Self)
    }

    /// Zero padded to ten digits.
    pub(super) fn to_text(self) -> String {
        format!("{:010}", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn share_codes_are_ten_digits_and_parse_back_to_their_key() {
        let texts = [
            (0, "0000000000"),
            (42, "0000000042"),
            (1_234_567_890, "1234567890"),
            (u32::MAX, "4294967295"),
        ];
        for (key, text) in texts {
            assert_eq!(ShareCode(key).to_text(), text);
            assert_eq!(ShareCode::parse(text), Some(ShareCode(key)));
        }
    }

    #[test]
    fn a_share_code_that_is_not_ten_digits_does_not_parse() {
        let refused = [
            "",
            "42",
            "000000042",
            "00000000042",
            "4294967296",
            "9999999999",
            "+000000042",
            "-000000042",
            " 000000042",
            "000000042 ",
            "00000000x2",
            "000000004\u{0662}",
        ];
        for text in refused {
            assert_eq!(ShareCode::parse(text), None, "{text:?}");
        }
    }
}
