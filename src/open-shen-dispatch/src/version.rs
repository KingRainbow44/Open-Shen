const MAX_LEN: usize = 32;

/// The `version` query parameter, `OSRELWin7.2.0`: letters, then major.minor.patch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientVersion {
    pub text: String,
    pub prefix: String,
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl ClientVersion {
    pub fn parse(text: &str) -> Option<Self> {
        if text.len() > MAX_LEN {
            return None;
        }

        let digits = text.find(|c: char| !c.is_ascii_alphabetic())?;
        let (prefix, numbers) = text.split_at(digits);
        let [major, minor, patch] = numbers.split('.').collect::<Vec<_>>()[..] else {
            return None;
        };

        if prefix.is_empty() {
            return None;
        }

        Some(Self {
            text: text.to_owned(),
            prefix: prefix.to_owned(),
            major: number(major)?,
            minor: number(minor)?,
            patch: number(patch)?,
        })
    }

    pub fn major_minor(&self) -> String {
        format!("{}.{}", self.major, self.minor)
    }

    /// The CN client prefixes, `CNRELAndroid` and `CNRELWin`, among them.
    pub fn is_cn(&self) -> bool {
        self.prefix.starts_with("CN")
    }
}

/// `7.2`, exactly as `major_minor` prints it, since `accept_versions` is matched as text.
pub(crate) fn is_major_minor(text: &str) -> bool {
    let Some((major, minor)) = text.split_once('.') else {
        return false;
    };
    matches!(
        (number(major), number(minor)),
        (Some(major), Some(minor)) if format!("{major}.{minor}") == text
    )
}

/// Digits only: `u32::from_str` alone would take a leading `+`.
fn number(text: &str) -> Option<u32> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_version_parses_prefix_and_three_numbers() {
        let version = ClientVersion::parse("OSRELWin7.2.0").unwrap();
        assert_eq!(
            version,
            ClientVersion {
                text: "OSRELWin7.2.0".into(),
                prefix: "OSRELWin".into(),
                major: 7,
                minor: 2,
                patch: 0,
            }
        );
        assert_eq!(version.major_minor(), "7.2");
        let android = ClientVersion::parse("CNRELAndroid9.9.51").unwrap();
        assert_eq!(
            (android.prefix.as_str(), android.patch),
            ("CNRELAndroid", 51)
        );
        assert!(android.is_cn());
        assert!(!version.is_cn());
    }

    #[test]
    fn client_version_rejects_missing_numbers_and_overlong_text() {
        for bad in [
            "",
            "OSRELWin",
            "OSRELWin7.2",
            "OSRELWin7.2.",
            "OSRELWin7..0",
            "7.2.0",
            "OSRELWin7.2.0.1",
            "OSRELWin7.2.0a",
            "OSREL Win7.2.0",
            "OSRELWin+7.2.0",
            "OSRELWin99999999999.2.0",
        ] {
            assert_eq!(ClientVersion::parse(bad), None, "{bad}");
        }
        let long = format!("{}7.2.0", "A".repeat(MAX_LEN - 4));
        assert_eq!(ClientVersion::parse(&long), None);
        let fits = format!("{}7.2.0", "A".repeat(MAX_LEN - 5));
        assert!(ClientVersion::parse(&fits).is_some());
    }

    #[test]
    fn accept_versions_are_two_numbers() {
        assert!(is_major_minor("7.2"));
        assert!(is_major_minor("10.0"));
        for bad in ["7", "7.", ".2", "7.2.0", "v7.2", "", "07.2", "7.02"] {
            assert!(!is_major_minor(bad), "{bad}");
        }
    }
}
