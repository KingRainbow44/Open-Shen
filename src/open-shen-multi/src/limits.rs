//! The pack's caps multi reads (const, dungeon and match rows), with `[multi.social]` overrides.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::Duration;

use open_shen_common::proto::CalendarEntryBin;
use open_shen_resources::{ConstValues, DungeonRow, DungeonTables, MatchNewRuleRow, MatchRow};
use open_shen_types::DungeonId;

use crate::config::{BlacklistCap, SocialConfig};
use crate::mail::MailCaps;
use crate::matching::NewPlayerRule;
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

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Limits {
    pub(crate) mail: MailCaps,
    pub(crate) social: SocialLimits,
    pub(crate) match_sizes: MatchSizes,
    /// Banner row ids, filled by `read_limits` from the gacha area; others' entries are refused.
    pub(crate) banners: BTreeSet<u32>,
    /// The `Server/ActivitySchedule` entries, filled by `read_limits` from the activity area.
    pub(crate) pack_calendar: Vec<CalendarEntryBin>,
}

/// Official `MatchUnitBase`'s cap, kept when `initMaxPlayers` finds no row.
const DEFAULT_MAX_PLAYERS: u8 = 4;

/// The match pools' sizes, each official `initMaxPlayers` read from the pack.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MatchSizes {
    chess: HashSet<DungeonId>,
    mp_plays: HashMap<u32, u8>,
    generals: HashMap<u32, GeneralTeam>,
    new_rules: HashMap<DungeonId, NewPlayerRule>,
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
        let new_rules = tables
            .dungeons
            .iter()
            .filter_map(|row| Some((row.id, new_rule(row, &tables.match_new_rules)?)))
            .collect();

        Self {
            chess,
            mp_plays,
            generals,
            new_rules,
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

    /// The dungeon pool's own placement rule, official `rewriteMatchNewRuleConfig`.
    pub(crate) fn new_player(&self, dungeon: DungeonId) -> Option<NewPlayerRule> {
        self.new_rules.get(&dungeon).copied()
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

/// An enabled sub type row the dungeon's `limitLevel` reaches; `DUNGEON_SUB_NONE` has none.
fn new_rule(dungeon: &DungeonRow, rules: &[MatchNewRuleRow]) -> Option<NewPlayerRule> {
    if dungeon.sub_type.is_empty() || dungeon.sub_type == "DUNGEON_SUB_NONE" {
        return None;
    }

    let rule = rules
        .iter()
        .find(|rule| rule.dungeon_sub_type == dungeon.sub_type)?;
    let applies = rule.is_enable && dungeon.limit_level >= rule.min_level;
    applies.then(|| NewPlayerRule {
        level_boundary: rule.player_level_boundary,
        time_boundary: Duration::from_secs(u64::from(rule.time_boundary_secs)),
    })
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
            pack_calendar: Vec::new(),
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
        Area, ConstValueRow, MpPlayMatchRow, ResourcePack, ResourcesConfig, Table,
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

    fn new_rule_tables() -> DungeonTables {
        let dungeon = |id, sub_type: &str, limit_level| DungeonRow {
            id: DungeonId(id),
            sub_type: sub_type.to_owned(),
            limit_level,
            ..DungeonRow::default()
        };
        let rule = |sub_type: &str, is_enable, min_level| MatchNewRuleRow {
            dungeon_sub_type: sub_type.to_owned(),
            is_enable,
            min_level,
            player_level_boundary: 55,
            time_boundary_secs: 5,
        };
        let dungeons = vec![
            dungeon(1, "DUNGEON_SUB_BOSS", 50),
            dungeon(2, "DUNGEON_SUB_BOSS", 49),
            dungeon(3, "DUNGEON_SUB_TALENT", 60),
            dungeon(4, "DUNGEON_SUB_RELIQUARY", 60),
            dungeon(5, "DUNGEON_SUB_NONE", 60),
        ];
        DungeonTables {
            dungeons: Table::from_rows("dungeons", dungeons).unwrap(),
            match_new_rules: vec![
                rule("DUNGEON_SUB_BOSS", true, 50),
                rule("DUNGEON_SUB_TALENT", false, 45),
                rule("DUNGEON_SUB_NONE", true, 0),
            ],
            ..DungeonTables::default()
        }
    }

    #[test]
    fn an_enabled_sub_type_rule_applies_from_its_min_level_as_official() {
        let sizes = MatchSizes::read(&new_rule_tables());

        let rule = NewPlayerRule {
            level_boundary: 55,
            time_boundary: Duration::from_secs(5),
        };
        assert_eq!(sizes.new_player(DungeonId(1)), Some(rule));
        assert_eq!(sizes.new_player(DungeonId(2)), None);
    }

    #[test]
    fn a_disabled_missing_or_none_sub_type_rule_leaves_the_dungeon_on_world_level() {
        let sizes = MatchSizes::read(&new_rule_tables());

        assert_eq!(sizes.new_player(DungeonId(3)), None);
        assert_eq!(sizes.new_player(DungeonId(4)), None);
        assert_eq!(sizes.new_player(DungeonId(5)), None);
        assert_eq!(sizes.new_player(DungeonId(9)), None);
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
            ..MpPlayMatchRow::default()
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
        let boss = dungeons
            .iter()
            .find(|row| row.sub_type == "DUNGEON_SUB_BOSS" && row.limit_level >= 50);
        let boss_rule = NewPlayerRule {
            level_boundary: 55,
            time_boundary: Duration::from_secs(5),
        };
        assert_eq!(
            limits.match_sizes.new_player(boss.unwrap().id),
            Some(boss_rule)
        );
        let chat_max = values.u32_at("CONST_VALUE_MP_CHAT_PARAM", 1);
        assert_eq!(chat_max, Some(80));
        assert_eq!(open_shen_common::CHAT_TEXT_MAX_CHARS, 80);
    }
}
