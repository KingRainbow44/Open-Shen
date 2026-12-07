const MIN_USERNAME: usize = 3;
const MAX_USERNAME: usize = 64;
const MAX_EMAIL: usize = 254;

/// 3 to 64 bytes of `[a-z0-9_.@+-]` after lowercasing.
///
/// An email address is a valid username.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Username(String);

/// Contains exactly one `@` with text on both sides, at most 254 bytes, lowercased.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Email(String);

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum NameError {
    #[error("{0} bytes, expected 3 to 64")]
    Length(usize),
    #[error("character {0:?} is not allowed")]
    Character(char),
    #[error("not an email address")]
    NotEmail,
}

impl Username {
    pub fn parse(raw: &str) -> Result<Self, NameError> {
        let name = raw.to_lowercase();
        if !(MIN_USERNAME..=MAX_USERNAME).contains(&name.len()) {
            return Err(NameError::Length(name.len()));
        }

        if let Some(bad) = name.chars().find(|&c| !is_username_char(c)) {
            return Err(NameError::Character(bad));
        }

        Ok(Self(name))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Email {
    pub fn parse(raw: &str) -> Result<Self, NameError> {
        let email = raw.to_lowercase();
        let shaped = match email.split_once('@') {
            Some((local, domain)) => {
                !local.is_empty() && !domain.is_empty() && !domain.contains('@')
            }
            None => false,
        };

        if !shaped || email.len() > MAX_EMAIL {
            return Err(NameError::NotEmail);
        }

        Ok(Self(email))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn is_username_char(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || "_.@+-".contains(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usernames_are_lowercased_and_limited_to_the_allowed_characters() {
        assert_eq!(
            Username::parse("Traveler_01").unwrap().as_str(),
            "traveler_01"
        );
        assert_eq!(Username::parse("a.b+c-d").unwrap().as_str(), "a.b+c-d");
        assert_eq!(Username::parse("ab"), Err(NameError::Length(2)));
        assert_eq!(Username::parse(&"a".repeat(65)), Err(NameError::Length(65)));
        assert!(Username::parse(&"a".repeat(64)).is_ok());
        assert_eq!(Username::parse("bad name"), Err(NameError::Character(' ')));
        assert_eq!(Username::parse("名字abc"), Err(NameError::Character('名')));
    }

    #[test]
    fn an_email_address_is_a_valid_username() {
        let name = Username::parse("Lumine@Teyvat.com").unwrap();
        assert_eq!(name.as_str(), "lumine@teyvat.com");
    }

    #[test]
    fn email_needs_exactly_one_at_with_text_on_both_sides() {
        assert_eq!(
            Email::parse("Paimon@Teyvat.com").unwrap().as_str(),
            "paimon@teyvat.com"
        );
        assert!(Email::parse("a@b").is_ok());
        for bad in ["paimon", "@teyvat.com", "paimon@", "a@b@c", ""] {
            assert_eq!(Email::parse(bad), Err(NameError::NotEmail), "{bad}");
        }
        let long = format!("{}@b", "a".repeat(253));
        assert_eq!(Email::parse(&long), Err(NameError::NotEmail));
        assert!(Email::parse(&format!("{}@b", "a".repeat(252))).is_ok());
    }
}
