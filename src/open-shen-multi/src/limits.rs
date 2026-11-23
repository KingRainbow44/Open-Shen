//! The pack's caps multi reads (const, dungeon and match rows), with `[multi.social]` overrides.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::Duration;

use open_shen_resources::{ConstValues, DungeonTables, MatchRow};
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
    /// Banner row ids, filled by `read_limits` from the gacha area; others' entries are refused.
    pub(crate) banners: BTreeSet<u32>,
}

/// Official `MatchUnitBase`'s cap, kept when `initMaxPlayers` finds no row.
const DEFAULT_MAX_PLAYERS: u8 = 4;

/// The match pools' sizes, each official `initMaxPlayers` read from the pack.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MatchSizes {
    chess: HashSet<DungeonId>,
    mp_plays: HashMap<u32, u8>,
    generals: HashMap<u32, GeneralTeam>,
}

/// Official `GeneralMatchTeam`: formed from `min_players` up to `max_players`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GeneralTeam {
    pub(crate) min_players: u8,
    pub(crate) max_players: u8,
    pub(crate) confirm: Duration,
}

impl MatchSizes {
    pub(crate) fn read(tables: &DungeonTables) -> Self {
        let chess = tables
            .dungeons
            .iter()
            .filter(|row| row.dungeon_type == "DUNGEON_CHESS")
            .map(|row| row.id)
            .collect();
        let mp_plays = tables
            .mp_play_matches
            .iter()
            .map(|row| (row.id, players(row.max_players)))
            .collect();
        let generals = tables
            .matches
            .iter()
            .map(|row| (row.id, GeneralTeam::read(row)))
            .collect();

        Self {
            chess,
            mp_plays,
            generals,
        }
    }

    /// Official `DungeonMatchUnit::initMaxPlayers`: 2 for a `DUNGEON_CHESS` dungeon, else 4.
    pub(crate) fn dungeon(&self, dungeon: DungeonId) -> u8 {
        if self.chess.contains(&dungeon) {
            2
        } else {
            DEFAULT_MAX_PLAYERS
        }
    }

    /// Official `MpPlayMatchUnit::initMaxPlayers`, 4 without a row.
    pub(crate) fn mp_play(&self, id: u32) -> u8 {
        let cap = self.mp_plays.get(&id).copied();
        cap.unwrap_or(DEFAULT_MAX_PLAYERS)
    }

    /// `None` without a `MatchExcelConfigData` row, where official fails the team.
    pub(crate) fn general(&self, id: u32) -> Option<GeneralTeam> {
        self.generals.get(&id).copied()
    }
}

impl GeneralTeam {
    fn read(row: &MatchRow) -> Self {
        let max_players = players(row.max_player_num);
        Self {
            min_players: players(row.min_player_num).max(1).min(max_players),
            max_players,
            confirm: Duration::from_secs(u64::from(row.confirm_secs)),
        }
    }
}

fn players(count: u32) -> u8 {
    u8::try_from(count).unwrap_or(u8::MAX)
}

impl Limits {
    /// A cap set in `[multi.social]` is not read from the pack, so its row may be missing.
    pub(crate) fn read(
        values: &ConstValues,
        matches: &DungeonTables,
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
            match_sizes: MatchSizes::read(matches),
            banners: BTreeSet::new(),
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
    use open_shen_resources::{
        Area, ConstValueRow, DungeonRow, MpPlayMatchRow, ResourcePack, ResourcesConfig, Table,
    };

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
        let limits = Limits::read(
            &official(),
            &DungeonTables::default(),
            &SocialConfig::default(),
        )
        .unwrap();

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
        let limits = Limits::read(&official(), &DungeonTables::default(), &social)
            .unwrap()
            .social;

        assert_eq!((limits.max_friends, limits.max_asks), (60, 5));
        assert_eq!(limits.max_blacklist, usize::MAX);
        assert!(limits.friend_caps_at_ask);
        let counted = SocialConfig {
            max_blacklist: Some(BlacklistCap::Count(7)),
            ..SocialConfig::default()
        };
        let limits = Limits::read(&official(), &DungeonTables::default(), &counted)
            .unwrap()
            .social;
        assert_eq!(limits.max_blacklist, 7);
    }

    #[test]
    fn a_missing_or_zero_slot_refuses_unless_config_sets_that_cap() {
        let mail_only = values(&[(MAIL_MAX_NUM, &["1000"])]);
        let missing = Limits::read(
            &mail_only,
            &DungeonTables::default(),
            &SocialConfig::default(),
        );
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
        assert!(Limits::read(&mail_only, &DungeonTables::default(), &social).is_ok());

        let zero = values(&[(MAIL_MAX_NUM, &["0"]), (SOCIAL_CONFIG, &["1", "1", "1"])]);
        let refused = Limits::read(&zero, &DungeonTables::default(), &SocialConfig::default());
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
        let rows = vec![row(5101, "DUNGEON_CHESS"), row(5102, "DUNGEON_FIGHT")];
        let tables = DungeonTables {
            dungeons: Table::from_rows("dungeons", rows).unwrap(),
            ..DungeonTables::default()
        };
        let players = MatchSizes::read(&tables);

        assert_eq!(players.dungeon(DungeonId(5101)), 2);
        assert_eq!(players.dungeon(DungeonId(5102)), 4);
        assert_eq!(players.dungeon(DungeonId(9999)), 4);
    }

    fn match_tables(generals: Vec<MatchRow>, mp_plays: Vec<MpPlayMatchRow>) -> DungeonTables {
        DungeonTables {
            matches: Table::from_rows("matches", generals).unwrap(),
            mp_play_matches: Table::from_rows("mp plays", mp_plays).unwrap(),
            ..DungeonTables::default()
        }
    }

    #[test]
    fn match_rows_size_the_mp_play_and_general_pools_and_only_a_general_needs_its_row() {
        let general = MatchRow {
            id: 103801,
            min_player_num: 2,
            max_player_num: 4,
            confirm_secs: 10,
            ..MatchRow::default()
        };
        let mp_play = MpPlayMatchRow {
            id: 1,
            min_players: 2,
            max_players: 3,
        };
        let sizes = MatchSizes::read(&match_tables(vec![general], vec![mp_play]));

        assert_eq!((sizes.mp_play(1), sizes.mp_play(2)), (3, 4));
        let team = GeneralTeam {
            min_players: 2,
            max_players: 4,
            confirm: Duration::from_secs(10),
        };
        assert_eq!(sizes.general(103801), Some(team));
        assert_eq!(sizes.general(103802), None);
    }

    #[test]
    fn a_general_min_below_one_forms_at_one_and_above_the_max_forms_at_the_max() {
        let row = |id, min_player_num| MatchRow {
            id,
            min_player_num,
            max_player_num: 4,
            confirm_secs: 10,
            ..MatchRow::default()
        };
        let sizes = MatchSizes::read(&match_tables(vec![row(1, 0), row(2, 9)], Vec::new()));

        let min = |id| sizes.general(id).map(|team| team.min_players);
        assert_eq!((min(1), min(2)), (Some(1), Some(4)));
    }

    #[test]
    fn a_general_row_without_a_confirm_time_confirms_at_once_as_official() {
        let general = MatchRow {
            id: 7,
            max_player_num: 2,
            ..MatchRow::default()
        };
        let sizes = MatchSizes::read(&match_tables(vec![general], Vec::new()));

        let confirm = sizes.general(7).map(|team| team.confirm);
        assert_eq!(confirm, Some(Duration::ZERO));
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
        let tables = data.dungeon();
        let dungeons = &tables.dungeons;

        let limits = Limits::read(values, tables, &SocialConfig::default()).unwrap();
        assert_eq!(limits.mail, MailCaps { normal: 1000 });
        let social = limits.social;
        let caps = (social.max_friends, social.max_asks, social.max_blacklist);
        assert_eq!(caps, (200, 50, 50));
        let chess = dungeons
            .iter()
            .find(|row| row.dungeon_type == "DUNGEON_CHESS");
        assert_eq!(limits.match_sizes.dungeon(chess.unwrap().id), 2);
        assert_eq!(limits.match_sizes.mp_play(1), 4);
        let general = GeneralTeam {
            min_players: 2,
            max_players: 4,
            confirm: Duration::from_secs(10),
        };
        assert_eq!(limits.match_sizes.general(103801), Some(general));
        let swapped = tables
            .matches
            .iter()
            .filter(|row| row.min_player_num > row.max_player_num);
        assert_eq!(swapped.count(), 0);
        let chat_max = values.u32_at("CONST_VALUE_MP_CHAT_PARAM", 1);
        assert_eq!(chat_max, Some(80));
        assert_eq!(open_shen_common::CHAT_TEXT_MAX_CHARS, 80);
    }
}
