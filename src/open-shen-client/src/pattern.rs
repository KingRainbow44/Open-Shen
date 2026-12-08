//! Byte signatures with wildcards.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pattern {
    bytes: Vec<u8>,
    mask: Vec<bool>, // true: the byte must match
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PatternError {
    #[error("empty pattern")]
    Empty,
    #[error("pattern starts with a wildcard")]
    LeadingWildcard,
    #[error("`{0}` is not a hex byte or a wildcard")]
    Token(String),
}

impl Pattern {
    /// Hex bytes and `?`/`??` wildcards.
    ///
    /// A leading wildcard is refused (first byte filters).
    pub fn parse(text: &str) -> Result<Self, PatternError> {
        let mut bytes = Vec::new();
        let mut mask = Vec::new();
        for token in text.split_whitespace() {
            let byte = match token {
                "?" | "??" => None,
                hex if hex.len() == 2 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()) => {
                    Some(u8::from_str_radix(hex, 16).expect("two hex digits are a byte"))
                }
                _ => return Err(PatternError::Token(token.into())),
            };
            bytes.push(byte.unwrap_or(0));
            mask.push(byte.is_some());
        }

        match mask.first() {
            None => Err(PatternError::Empty),
            Some(false) => Err(PatternError::LeadingWildcard),
            Some(true) => Ok(Self { bytes, mask }),
        }
    }

    /// Every start, overlaps included.
    pub fn find_all(&self, haystack: &[u8]) -> Vec<usize> {
        let mut starts = Vec::new();
        for (start, window) in haystack.windows(self.bytes.len()).enumerate() {
            if self.matches(window) {
                starts.push(start);
            }
        }
        starts
    }

    /// False when the pattern would run past the haystack's end.
    pub fn matches_at(&self, haystack: &[u8], at: usize) -> bool {
        haystack
            .get(at..at + self.bytes.len())
            .is_some_and(|window| self.matches(window))
    }

    fn matches(&self, window: &[u8]) -> bool {
        let mut expected = self.bytes.iter().zip(&self.mask);
        window
            .iter()
            .zip(&mut expected)
            .all(|(byte, (want, &fixed))| !fixed || byte == want)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pattern_parses_hex_bytes_and_both_wildcard_spellings() {
        let pattern = Pattern::parse("48 8b ? ?? C3").unwrap();
        assert_eq!(pattern.bytes, [0x48, 0x8b, 0, 0, 0xc3]);
        assert_eq!(pattern.mask, [true, true, false, false, true]);
        assert_eq!(Pattern::parse("48 8"), Err(PatternError::Token("8".into())));
        assert_eq!(
            Pattern::parse("48 zz"),
            Err(PatternError::Token("zz".into()))
        );
        assert_eq!(
            Pattern::parse("48 +1"),
            Err(PatternError::Token("+1".into()))
        );
        assert_eq!(
            Pattern::parse("48 ???"),
            Err(PatternError::Token("???".into()))
        );
    }

    #[test]
    fn pattern_rejects_an_empty_or_leading_wildcard_pattern() {
        assert_eq!(Pattern::parse(""), Err(PatternError::Empty));
        assert_eq!(Pattern::parse("   "), Err(PatternError::Empty));
        assert_eq!(Pattern::parse("?? 48"), Err(PatternError::LeadingWildcard));
        assert_eq!(Pattern::parse("? 48"), Err(PatternError::LeadingWildcard));
    }

    #[test]
    fn wildcards_match_any_byte() {
        let pattern = Pattern::parse("e8 ?? ?? ?? ?? 90").unwrap();
        let haystack = [
            0xe8, 1, 2, 3, 4, 0x90, 0xe8, 0xff, 0xfe, 0xfd, 0xfc, 0x90, 0xe8, 0, 0,
        ];
        assert_eq!(pattern.find_all(&haystack), [0, 6]);
    }

    #[test]
    fn find_all_reports_every_overlapping_match() {
        let pattern = Pattern::parse("aa aa").unwrap();
        assert_eq!(pattern.find_all(&[0xaa, 0xaa, 0xaa, 0x00, 0xaa]), [0, 1]);
    }

    #[test]
    fn a_pattern_longer_than_the_haystack_finds_nothing() {
        let pattern = Pattern::parse("01 02 03").unwrap();
        assert!(pattern.find_all(&[0x01, 0x02]).is_empty());
        assert!(pattern.find_all(&[]).is_empty());
    }

    #[test]
    fn matches_at_is_false_past_the_haystack_end() {
        let pattern = Pattern::parse("90 ? c3").unwrap();
        let haystack = [0xcc, 0x90, 0x00, 0xc3, 0x90];
        assert!(pattern.matches_at(&haystack, 1));
        assert!(!pattern.matches_at(&haystack, 0));
        assert!(!pattern.matches_at(&haystack, 4));
        assert!(!pattern.matches_at(&haystack, 9));
    }
}
