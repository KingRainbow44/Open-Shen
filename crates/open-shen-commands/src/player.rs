//! The `Player` argument: `@s`, `@<uid>`, `@a`, `@w`, a uid or an online nickname.

use std::fmt::{self, Display};
use std::str::FromStr;

use open_shen_types::Uid;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use crate::error::ErrorKind;
use crate::reader::Word;

/// Who sent the line: a player in chat or GM talk, or an operator at the console or with a token.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Caller {
    Player(Uid),
    #[default]
    Operator,
}

impl Caller {
    pub fn uid(self) -> Option<Uid> {
        match self {
            Self::Player(uid) => Some(uid),
            Self::Operator => None,
        }
    }
}

/// A target as parsed; a nickname is already its uid, `@a` and `@w` expand later.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerSpec {
    /// `@s`
    Caller,
    Uid(Uid),
    /// `@a`, every player online in the region.
    All,
    /// `@w`, every player in one world.
    World,
}

impl PlayerSpec {
    /// Needs the multi-player grant on top of the command's own.
    pub fn is_many(self) -> bool {
        matches!(self, Self::All | Self::World)
    }
}

impl Display for PlayerSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Caller => f.write_str("@s"),
            Self::Uid(uid) => write!(f, "@{uid}"),
            Self::All => f.write_str("@a"),
            Self::World => f.write_str("@w"),
        }
    }
}

/// `@s`, `@<uid>`, `@a` or `@w` in any case; a bare uid or a nickname needs `Players`.
impl FromStr for PlayerSpec {
    type Err = ErrorKind;

    fn from_str(text: &str) -> Result<Self, ErrorKind> {
        let bad = || ErrorKind::BadSelector { got: text.into() };
        let selector = text.strip_prefix('@').ok_or_else(bad)?;

        match selector.to_ascii_lowercase().as_str() {
            "s" => Ok(Self::Caller),
            "a" => Ok(Self::All),
            "w" => Ok(Self::World),
            digits if is_decimal(digits) => uid(digits).map(Self::Uid),
            _ => Err(bad()),
        }
    }
}

impl Serialize for PlayerSpec {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for PlayerSpec {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;

        text.parse().map_err(de::Error::custom)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnlinePlayer {
    pub uid: Uid,
    pub nickname: Box<str>,
}

impl OnlinePlayer {
    /// Whether the nickname, quoted into a player slot, names this player alone in `online`.
    ///
    /// `named` says whether a bare word there reads as a named parameter.
    pub fn reads_back(&self, online: &[OnlinePlayer], named: impl Fn(&str) -> bool) -> bool {
        let nickname = &self.nickname;
        let misread = is_decimal(nickname) || nickname.starts_with('@') || named(nickname);

        let lowered = nickname.to_lowercase();
        let listed: Vec<Uid> = online
            .iter()
            .filter(|other| other.nickname.to_lowercase() == lowered)
            .map(|other| other.uid)
            .collect();

        !misread && listed == [self.uid]
    }
}

/// The online players a frontend knows of; the dispatcher implements it over node's table.
pub trait Players {
    /// Online players whose nickname starts with `prefix` in any case; `""` lists all of them.
    fn online(&self, prefix: &str) -> Vec<OnlinePlayer>;

    /// Whether a bare number names a player; `@<uid>` skips this check.
    fn known(&self, uid: Uid) -> bool;
}

pub(crate) fn parse(
    word: &Word,
    caller: Caller,
    players: &dyn Players,
) -> Result<PlayerSpec, ErrorKind> {
    let text = word.text.as_str();
    if word.quoted {
        return nickname(text, players);
    }

    if text.starts_with('@') {
        return match text.parse()? {
            PlayerSpec::Caller if caller == Caller::Operator => Err(ErrorKind::SelfNeedsPlayer),
            spec => Ok(spec),
        };
    }

    if !is_decimal(text) {
        return nickname(text, players);
    }

    let uid = uid(text)?;
    match players.known(uid) {
        true => Ok(PlayerSpec::Uid(uid)),
        false => Err(ErrorKind::UnknownUid { uid }),
    }
}

/// The one player a position goes to; `@s` is the caller's own uid.
pub(crate) fn one(word: &Word, caller: Caller, players: &dyn Players) -> Result<Uid, ErrorKind> {
    match parse(word, caller, players)? {
        PlayerSpec::Uid(uid) => Ok(uid),
        PlayerSpec::Caller => caller.uid().ok_or(ErrorKind::SelfNeedsPlayer),
        PlayerSpec::All | PlayerSpec::World => {
            Err(ErrorKind::ManyAsPosition { got: word.text.as_str().into() })
        }
    }
}

fn nickname(name: &str, players: &dyn Players) -> Result<PlayerSpec, ErrorKind> {
    let lowered = name.to_lowercase();
    let matching: Vec<Uid> = players
        .online(name)
        .into_iter()
        .filter(|player| player.nickname.to_lowercase() == lowered)
        .map(|player| player.uid)
        .collect();

    match matching.as_slice() {
        [uid] => Ok(PlayerSpec::Uid(*uid)),
        [] => Err(ErrorKind::NoSuchPlayer { name: name.into() }),
        _ => Err(ErrorKind::AmbiguousPlayer { name: name.into(), uids: matching }),
    }
}

/// Uid 0 is never a player, so `@0` is refused like an oversized uid.
fn uid(digits: &str) -> Result<Uid, ErrorKind> {
    match digits.parse() {
        Ok(0) | Err(_) => Err(ErrorKind::BadUid { got: digits.into() }),
        Ok(uid) => Ok(Uid(uid)),
    }
}

pub(crate) fn is_decimal(word: &str) -> bool {
    !word.is_empty() && word.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reader::read;
    use crate::testing::{LUMINE, ME, Online};

    fn spec(line: &str, caller: Caller) -> Result<PlayerSpec, ErrorKind> {
        parse(&read(line).unwrap()[0], caller, &Online)
    }

    #[test]
    fn every_selector_parses_in_any_case() {
        let me = Caller::Player(ME);
        let cases = [
            ("@s", PlayerSpec::Caller),
            ("@S", PlayerSpec::Caller),
            ("@a", PlayerSpec::All),
            ("@W", PlayerSpec::World),
            ("@100000002", PlayerSpec::Uid(LUMINE)),
            ("100000002", PlayerSpec::Uid(LUMINE)),
        ];

        for (word, wanted) in cases {
            assert_eq!(spec(word, me), Ok(wanted), "{word}");
        }
    }

    #[test]
    fn an_online_nickname_resolves_to_its_uid_in_any_case() {
        assert_eq!(
            spec("lUMINE", Caller::Operator),
            Ok(PlayerSpec::Uid(LUMINE))
        );
        assert_eq!(
            spec("Lumi", Caller::Operator),
            Err(ErrorKind::NoSuchPlayer { name: "Lumi".into() })
        );
    }

    #[test]
    fn a_shared_nickname_lists_both_uids() {
        let refused = spec("PAIMON", Caller::Operator);

        assert_eq!(
            refused,
            Err(ErrorKind::AmbiguousPlayer { name: "PAIMON".into(), uids: vec![Uid(7), Uid(8)] })
        );
        assert_eq!(
            refused.unwrap_err().to_string(),
            "\"PAIMON\" names 2 online players: 7 and 8. Type the uid instead."
        );
    }

    #[test]
    fn a_bare_number_is_a_player_only_when_the_hook_knows_it() {
        assert_eq!(
            spec("202", Caller::Operator),
            Err(ErrorKind::UnknownUid { uid: Uid(202) })
        );
        assert_eq!(
            spec("@202", Caller::Operator),
            Ok(PlayerSpec::Uid(Uid(202)))
        );
        assert_eq!(
            ErrorKind::UnknownUid { uid: Uid(202) }.to_string(),
            "No known player has the uid 202. Write @202 to target it anyway."
        );
    }

    #[test]
    fn a_quoted_selector_is_a_nickname() {
        assert_eq!(
            spec(r#""@a""#, Caller::Operator),
            Err(ErrorKind::NoSuchPlayer { name: "@a".into() })
        );
    }

    #[test]
    fn at_s_needs_a_player_caller() {
        assert_eq!(
            spec("@s", Caller::Operator),
            Err(ErrorKind::SelfNeedsPlayer)
        );
    }

    #[test]
    fn a_selector_survives_json_as_it_is_written() {
        let specs = [
            PlayerSpec::Caller,
            PlayerSpec::Uid(LUMINE),
            PlayerSpec::All,
            PlayerSpec::World,
        ];

        for spec in specs {
            let json = serde_json::to_value(spec).unwrap();

            assert_eq!(json, spec.to_string());
            assert_eq!(serde_json::from_value::<PlayerSpec>(json).unwrap(), spec);
        }
    }

    #[test]
    fn json_takes_only_a_selector_as_a_target() {
        for refused in [r#""100000002""#, r#""Lumine""#, r#""@p""#, r#""@0""#] {
            let read = serde_json::from_str::<PlayerSpec>(refused);

            assert!(read.is_err(), "{refused}");
        }
    }

    #[test]
    fn an_unknown_selector_a_zero_uid_or_an_oversized_one_is_refused() {
        assert_eq!(
            spec("@p", Caller::Operator),
            Err(ErrorKind::BadSelector { got: "@p".into() })
        );
        assert_eq!(
            spec("@99999999999", Caller::Operator),
            Err(ErrorKind::BadUid { got: "99999999999".into() })
        );
        assert_eq!(
            spec("@0", Caller::Operator),
            Err(ErrorKind::BadUid { got: "0".into() })
        );
    }
}
