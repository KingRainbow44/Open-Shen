//! The pack's caps multi reads (const table, dungeon rows), with `[multi.social]` overrides.

use std::collections::HashSet;

use open_shen_resources::{ConstValues, DungeonRow};
use open_shen_types::DungeonId;

use crate::config::{BlacklistCap, SocialConfig};
use crate::mail::MailCaps;
use crate::social::SocialLimits;

const MAIL_MAX_NUM: &str = "CONST_VALUE_MAIL_MAX_NUM";
/// Friends, asks and blacklist in slots 0 to 2, the 7.2 client showing slot 0 as its friend cap.
const SOCIAL_CONFIG: &str = "CONST_VALUE_SOCIAL_CONFIG";

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("{name} slot {slot} is missing or not a positive number")]
pub struct MissingConst {
    pub name: &'static str,
    pub slot: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Limits {
    pub(crate) mail: MailCaps,
    pub(crate) social: SocialLimits,
    pub(crate) match_sizes: MatchSizes,
}

/// The match pools' sizes, each official `initMaxPlayers` read from the pack.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MatchSizes {
    chess: HashSet<DungeonId>,
}

impl MatchSizes {
    pub(crate) fn read<'a>(dungeons: impl IntoIterator<Item = &'a DungeonRow>) -> Self {
        let chess = dungeons
            .into_iter()
            .filter(|row| row.dungeon_type == "DUNGEON_CHESS")
            .map(|row| row.id)
            .collect();
        Self { chess }
    }

    /// Official `DungeonMatchUnit::initMaxPlayers`: 2 for a `DUNGEON_CHESS` dungeon, else 4.
    pub(crate) fn dungeon(&self, dungeon: DungeonId) -> u8 {
        if self.chess.contains(&dungeon) { 2 } else { 4 }
    }
}

impl Limits {
    /// A cap set in `[multi.social]` is not read from the pack, so its row may be missing.
    pub(crate) fn read<'a>(
        values: &ConstValues,
        dungeons: impl IntoIterator<Item = &'a DungeonRow>,
        social: &SocialConfig,
    ) -> Result<Self, MissingConst> {
        let slot = |name, slot| slot_of(values, name, slot);
        let mail = MailCaps {
            normal: slot(MAIL_MAX_NUM, 0)?,
        };

        let max_friends = match social.max_friends {
            Some(count) => count,
            None => slot(SOCIAL_CONFIG, 0)?,
        };
        let max_asks = match social.max_asks {
            Some(count) => count,
            None => slot(SOCIAL_CONFIG, 1)?,
        };
        let max_blacklist = match social.max_blacklist {
            Some(BlacklistCap::Count(count)) => count,
            Some(BlacklistCap::Unlimited) => usize::MAX,
            None => slot(SOCIAL_CONFIG, 2)?,
        };
        let social = SocialLimits {
            max_friends,
            max_asks,
            max_blacklist,
            friend_caps_at_ask: social.friend_caps_at_ask,
        };

        Ok(Self {
            mail,
            social,
            match_sizes: MatchSizes::read(dungeons),
        })
    }
}

fn slot_of(values: &ConstValues, name: &'static str, slot: usize) -> Result<usize, MissingConst> {
    match values.u32_at(name, slot) {
        Some(value @ 1..) => Ok(value as usize),
        _ => Err(MissingConst { name, slot }),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{Area, ConstValueRow, ResourcePack, ResourcesConfig};

    use super::*;

    fn values(rows: &[(&str, &[&str])]) -> ConstValues {
        let rows = rows
            .iter()
            .map(|&(name, slots)| ConstValueRow {
                name: name.to_owned(),
                value: slots.iter().map(|&slot| slot.to_owned()).collect(),
            })
            .collect();
        ConstValues::from_rows("ConstValueExcelConfigData.json", rows).unwrap()
    }

    fn official() -> ConstValues {
        values(&[
            (MAIL_MAX_NUM, &["1000", "1000", "", "", "", ""]),
            (SOCIAL_CONFIG, &["200", "50", "50", "30", "50", "10"]),
        ])
    }

    #[test]
    fn the_pack_rows_give_the_mail_and_social_caps() {
        let limits = Limits::read(&official(), [], &SocialConfig::default()).unwrap();

        assert_eq!(limits.mail, MailCaps { normal: 1000 });
        let social = limits.social;
        let caps = (social.max_friends, social.max_asks, social.max_blacklist);
        assert_eq!(caps, (200, 50, 50));
        assert!(!social.friend_caps_at_ask);
    }

    #[test]
    fn config_caps_replace_the_pack_and_unlimited_lifts_the_blacklist() {
        let social = SocialConfig {
            max_friends: Some(60),
            max_asks: Some(5),
            max_blacklist: Some(BlacklistCap::Unlimited),
            friend_caps_at_ask: true,
            ..SocialConfig::default()
        };
        let limits = Limits::read(&official(), [], &social).unwrap().social;

        assert_eq!((limits.max_friends, limits.max_asks), (60, 5));
        assert_eq!(limits.max_blacklist, usize::MAX);
        assert!(limits.friend_caps_at_ask);
        let counted = SocialConfig {
            max_blacklist: Some(BlacklistCap::Count(7)),
            ..SocialConfig::default()
        };
        let limits = Limits::read(&official(), [], &counted).unwrap().social;
        assert_eq!(limits.max_blacklist, 7);
    }

    #[test]
    fn a_missing_or_zero_slot_refuses_unless_config_sets_that_cap() {
        let mail_only = values(&[(MAIL_MAX_NUM, &["1000"])]);
        let missing = Limits::read(&mail_only, [], &SocialConfig::default());
        let first = MissingConst {
            name: SOCIAL_CONFIG,
            slot: 0,
        };
        assert_eq!(missing, Err(first));

        let social = SocialConfig {
            max_friends: Some(1),
            max_asks: Some(1),
            max_blacklist: Some(BlacklistCap::Count(1)),
            ..SocialConfig::default()
        };
        assert!(Limits::read(&mail_only, [], &social).is_ok());

        let zero = values(&[(MAIL_MAX_NUM, &["0"]), (SOCIAL_CONFIG, &["1", "1", "1"])]);
        let refused = Limits::read(&zero, [], &SocialConfig::default());
        let mail = MissingConst {
            name: MAIL_MAX_NUM,
            slot: 0,
        };
        assert_eq!(refused, Err(mail));
    }

    #[test]
    fn a_chess_dungeon_matches_two_players_and_any_other_four() {
        let row = |id, kind: &str| DungeonRow {
            id: DungeonId(id),
            dungeon_type: kind.to_owned(),
            ..DungeonRow::default()
        };
        let rows = [row(5101, "DUNGEON_CHESS"), row(5102, "DUNGEON_FIGHT")];
        let players = MatchSizes::read(&rows);

        assert_eq!(players.dungeon(DungeonId(5101)), 2);
        assert_eq!(players.dungeon(DungeonId(5102)), 4);
        assert_eq!(players.dungeon(DungeonId(9999)), 4);
    }

    #[test]
    fn the_7_2_pack_gives_the_official_caps_and_chat_length() {
        let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
            return;
        };
        let config = ResourcesConfig { path: pack.into() };
        let data = ResourcePack::load(&config, &[Area::Item, Area::Dungeon]).unwrap();
        let values = &data.item().const_values;
        let dungeons = &data.dungeon().dungeons;

        let limits = Limits::read(values, dungeons.iter(), &SocialConfig::default()).unwrap();
        assert_eq!(limits.mail, MailCaps { normal: 1000 });
        let social = limits.social;
        let caps = (social.max_friends, social.max_asks, social.max_blacklist);
        assert_eq!(caps, (200, 50, 50));
        let chess = dungeons
            .iter()
            .find(|row| row.dungeon_type == "DUNGEON_CHESS");
        assert_eq!(limits.match_sizes.dungeon(chess.unwrap().id), 2);
        let chat_max = values.u32_at("CONST_VALUE_MP_CHAT_PARAM", 1);
        assert_eq!(chat_max, Some(80));
        assert_eq!(open_shen_common::CHAT_TEXT_MAX_CHARS, 80);
    }
}
