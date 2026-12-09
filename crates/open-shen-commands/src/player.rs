//! The `Player` argument: `@s`, `@<uid>`, `@a`, `@w`, a uid or an online nickname.

use std::fmt::{self, Display};

use open_shen_types::Uid;

use crate::error::{ErrorKind, Failure};
use crate::reader::Word;

/// Who sent the line: a player in chat or GM talk, or an operator at the console or with a token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Caller {
    Player(Uid),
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

    /// The uids this target names, `@w` in the world of `host` or else the caller's.
    pub fn expand(
        self,
        caller: Caller,
        host: Option<Uid>,
        players: &dyn Players,
    ) -> Result<Vec<Uid>, Failure> {
        match self {
            Self::Caller => caller
                .uid()
                .map(|uid| vec![uid])
                .ok_or_else(|| Failure::invalid(ErrorKind::SelfNeedsPlayer.to_string())),
            Self::Uid(uid) => Ok(vec![uid]),
            Self::All => match players.online("") {
                online if online.is_empty() => Err(Failure::not_found("No player is online.")),
                online => Ok(online.into_iter().map(|player| player.uid).collect()),
            },
            Self::World => {
                let Some(host) = host.or(caller.uid()) else {
                    return Err(Failure::invalid(
                        "@w needs a player whose world it means. Remember one with target first.",
                    ));
                };

                players.world_of(host).ok_or_else(|| {
                    Failure::not_found(format!("Player {host} is offline, so @w has no world."))
                })
            }
        }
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnlinePlayer {
    pub uid: Uid,
    pub nickname: Box<str>,
}

/// The online players a frontend knows of; the dispatcher implements it over node's table.
pub trait Players {
    /// Online players whose nickname starts with `prefix` in any case; `""` lists all of them.
    fn online(&self, prefix: &str) -> Vec<OnlinePlayer>;

    /// Everyone in the world `host` is in, or `None` when `host` is offline.
    fn world_of(&self, host: Uid) -> Option<Vec<Uid>>;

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

    if let Some(selector) = text.strip_prefix('@') {
        return selector_spec(selector, text, caller);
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

fn selector_spec(selector: &str, text: &str, caller: Caller) -> Result<PlayerSpec, ErrorKind> {
    match selector.to_ascii_lowercase().as_str() {
        "s" if caller == Caller::Operator => Err(ErrorKind::SelfNeedsPlayer),
        "s" => Ok(PlayerSpec::Caller),
        "a" => Ok(PlayerSpec::All),
        "w" => Ok(PlayerSpec::World),
        digits if is_decimal(digits) => uid(digits).map(PlayerSpec::Uid),
        _ => Err(ErrorKind::BadSelector { got: text.into() }),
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

fn uid(digits: &str) -> Result<Uid, ErrorKind> {
    digits
        .parse()
        .map(Uid)
        .map_err(|_| ErrorKind::BadUid { got: digits.into() })
}

pub(crate) fn is_decimal(word: &str) -> bool {
    !word.is_empty() && word.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reader::read;
    use crate::testing::{LUMINE, ME, Online};

    struct Nobody;

    impl Players for Nobody {
        fn online(&self, _: &str) -> Vec<OnlinePlayer> {
            Vec::new()
        }

        fn world_of(&self, _: Uid) -> Option<Vec<Uid>> {
            None
        }

        fn known(&self, _: Uid) -> bool {
            false
        }
    }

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
    fn an_unknown_selector_or_an_oversized_uid_is_refused() {
        assert_eq!(
            spec("@p", Caller::Operator),
            Err(ErrorKind::BadSelector { got: "@p".into() })
        );
        assert_eq!(
            spec("@99999999999", Caller::Operator),
            Err(ErrorKind::BadUid { got: "99999999999".into() })
        );
    }

    #[test]
    fn selectors_expand_through_the_online_players() {
        let me = Caller::Player(ME);

        assert_eq!(PlayerSpec::Caller.expand(me, None, &Online), Ok(vec![ME]));
        assert_eq!(PlayerSpec::All.expand(me, None, &Online).unwrap().len(), 3);
        assert_eq!(
            PlayerSpec::World.expand(me, None, &Online),
            Ok(vec![ME, LUMINE])
        );
        assert_eq!(
            PlayerSpec::World.expand(Caller::Operator, Some(LUMINE), &Online),
            Ok(vec![ME, LUMINE])
        );
    }

    #[test]
    fn selectors_with_nobody_to_expand_to_are_refused() {
        let empty = PlayerSpec::All
            .expand(Caller::Operator, None, &Nobody)
            .unwrap_err();
        let no_host = PlayerSpec::World
            .expand(Caller::Operator, None, &Online)
            .unwrap_err();
        let offline = PlayerSpec::World.expand(Caller::Operator, Some(Uid(9)), &Online);

        assert_eq!(empty.text.to_plain(), "No player is online.");
        assert_eq!(no_host.kind, crate::FailureKind::Invalid);
        assert!(offline.is_err());
        assert!(
            PlayerSpec::Caller
                .expand(Caller::Operator, None, &Online)
                .is_err()
        );
    }
}
