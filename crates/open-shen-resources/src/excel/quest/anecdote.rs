use std::time::Duration;

use open_shen_types::{MainQuestId, NpcId, RewardId};
use serde::Deserialize;

use crate::table::Row;

/// `AnecdoteExcelConfigData`: an anecdote the 7.2 client draws once it is sent a state.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct AnecdoteRow {
    #[serde(alias = "EPKOBMEGGPJ")]
    pub id: u32,
    #[serde(alias = "KGJDBEKMDEE")]
    pub area_id: u32,
    #[serde(alias = "BKKEKBHNMAM", alias = "AJDBMCBGJKA")]
    pub group_id: u32,
    /// `QuestPlaceConfigData` places, not quests: a started step holding one blocks the anecdote.
    #[serde(alias = "FPGHOMOHHKF")]
    pub places: Vec<u32>,
    /// Whom the client lists it under, and whom a wish names.
    #[serde(alias = "PGAPDBFFKAA")]
    pub lead_npc: NpcId,
    #[serde(alias = "GFNPFMJFEGA")]
    pub npcs: Vec<NpcId>,
    /// Anecdotes that can't be open beside it.
    #[serde(alias = "JIOELEABOCH", alias = "LPDDEKNAIDA")]
    pub excluded: Vec<u32>,
    /// The anecdote told before this one, 0 for none.
    #[serde(
        alias = "COFJMMANOEA",
        alias = "FEONHPFBAKO",
        alias = "FFGJCDDBIDO",
        alias = "KLBMDGKIPGN"
    )]
    pub follows: u32,
    /// Its story stands, but no talk belongs to it.
    #[serde(alias = "HFABDGALPNB", alias = "KBPAKNNNMAN")]
    pub is_disabled: bool,
}

impl AnecdoteRow {
    /// Can't the two be open at once?
    ///
    /// When one opens, the client ends a told one still standing by the same rule.
    pub fn conflicts_with(&self, other: &Self) -> bool {
        self.group_id == other.group_id
            || self.lead_npc == other.lead_npc
            || self.excluded.contains(&other.id)
            || other.excluded.contains(&self.id)
            || self.places.iter().any(|place| other.places.contains(place))
    }
}

impl Row for AnecdoteRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

/// `AnecdoteAreaExcelConfigData`: an area the anecdote reply can list unlocked.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AnecdoteAreaRow {
    pub area_id: u32,
}

impl Row for AnecdoteAreaRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.area_id
    }
}

/// `AnecdoteConstExcelConfigData`: a named constant, its value a string.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct AnecdoteConstRow {
    #[serde(rename = "type")]
    pub name: String,
    pub param: String,
}

const GUIDE_PARENT_QUEST: &str = "ANECDOTE_GUIDE_PARENT_QUEST_ID";
const WISH_COOLDOWN_HOURS: &str = "ANECDOTE_WISH_CD";
const REWARD_TARGET: &str = "ANECDOTE_REWARD_TARGET_COUNT";
const REWARD: &str = "ANECDOTE_REWARD_ID";
const HOUR: Duration = Duration::from_secs(3600);

/// What wishes and the anecdote stamps' reward run on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AnecdoteRules {
    pub wish_cooldown: Duration,
    /// Stamps per reward, one from each anecdote's first finish.
    pub reward_target: u32,
    pub reward: RewardId,
}

/// `None` when a row is absent or not a number.
pub(crate) fn anecdote_rules(rows: &[AnecdoteConstRow]) -> Option<AnecdoteRules> {
    Some(AnecdoteRules {
        wish_cooldown: HOUR * constant(rows, WISH_COOLDOWN_HOURS)?,
        reward_target: constant(rows, REWARD_TARGET)?,
        reward: RewardId(constant(rows, REWARD)?),
    })
}

fn constant(rows: &[AnecdoteConstRow], name: &str) -> Option<u32> {
    let row = rows.iter().find(|row| row.name == name)?;
    row.param.parse().ok()
}

/// The parent quest whose finish opens anecdotes.
///
/// `None` when the row is absent or not a number.
pub(crate) fn guide_parent_quest(rows: &[AnecdoteConstRow]) -> Option<MainQuestId> {
    constant(rows, GUIDE_PARENT_QUEST).map(MainQuestId)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_anecdote_reads_its_scrambled_id_area_and_places() {
        let row = r#"{"ALMEKBFJDIM": [510680101], "ECDIFCLEPAI": 3, "EPKOBMEGGPJ": 106801,
            "FPGHOMOHHKF": [30040784, 307, 300404, 300406], "GFNPFMJFEGA": [1521, 9878],
            "KGJDBEKMDEE": 1, "PGAPDBFFKAA": 1521}"#;

        let row: AnecdoteRow = serde_json::from_str(row).unwrap();

        assert_eq!((row.key(), row.area_id), (106801, 1));
        assert_eq!(row.places, [30040784, 307, 300404, 300406]);
        assert_eq!(row.lead_npc, NpcId(1521));
        assert_eq!(row.npcs, [NpcId(1521), NpcId(9878)]);
    }

    #[test]
    fn the_rows_of_7_2_and_7_3_both_name_the_anecdotes_they_depend_on() {
        let v72 = r#"{"BKKEKBHNMAM": 1001, "EPKOBMEGGPJ": 100103, "HFABDGALPNB": true,
            "JIOELEABOCH": [101501, 101502], "COFJMMANOEA": 100102}"#;
        let v73 = r#"{"AJDBMCBGJKA": 1001, "EPKOBMEGGPJ": 100103, "KBPAKNNNMAN": true,
            "LPDDEKNAIDA": [101501, 101502], "FFGJCDDBIDO": 100102}"#;

        for row in [v72, v73] {
            let row: AnecdoteRow = serde_json::from_str(row).unwrap();

            assert_eq!((row.group_id, row.is_disabled), (1001, true));
            assert_eq!(row.excluded, [101_501, 101_502]);
            assert_eq!(row.follows, 100_102);
        }
    }

    #[test]
    fn the_wish_and_reward_rules_read_their_constants_and_need_them_all() {
        let rows = r#"[{"param": "48", "type": "ANECDOTE_WISH_CD"},
            {"param": "10", "type": "ANECDOTE_REWARD_TARGET_COUNT"},
            {"param": "245990", "type": "ANECDOTE_REWARD_ID"}]"#;
        let rows: Vec<AnecdoteConstRow> = serde_json::from_str(rows).unwrap();

        let expected = AnecdoteRules {
            wish_cooldown: Duration::from_secs(48 * 3600),
            reward_target: 10,
            reward: RewardId(245_990),
        };
        assert_eq!(anecdote_rules(&rows), Some(expected));
        assert_eq!(anecdote_rules(&rows[..2]), None);
    }

    #[test]
    fn the_guide_parent_quest_reads_its_constant_and_skips_a_missing_or_bad_one() {
        let rows = r#"[{"param": "48", "type": "ANECDOTE_WISH_CD"},
            {"param": "72738", "type": "ANECDOTE_GUIDE_PARENT_QUEST_ID"}]"#;
        let rows: Vec<AnecdoteConstRow> = serde_json::from_str(rows).unwrap();
        let bad = [AnecdoteConstRow { name: GUIDE_PARENT_QUEST.into(), param: "x".into() }];

        assert_eq!(guide_parent_quest(&rows), Some(MainQuestId(72738)));
        assert_eq!(guide_parent_quest(&rows[..1]), None);
        assert_eq!(guide_parent_quest(&bad), None);
    }

    #[test]
    fn an_anecdote_area_reads_its_area_id() {
        let row = r#"{"areaId": 2, "areaNameTextMapHash": 3422404573}"#;

        let row: AnecdoteAreaRow = serde_json::from_str(row).unwrap();

        assert_eq!(row.key(), 2);
    }
}
