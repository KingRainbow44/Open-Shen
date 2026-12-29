use serde::Deserialize;

use crate::table::Row;

pub(crate) const DECK_AI_OVERLAY: &str = "Server/Gcg/DeckAi.json";
pub(crate) const CARD_AI_OVERLAY: &str = "Server/Gcg/CardAi.json";
pub(crate) const RULE_AI_OVERLAY: &str = "Server/Gcg/RuleAi.json";
pub(crate) const SKILL_AI_OVERLAY: &str = "Server/Gcg/SkillAi.json";
pub(crate) const CHARACTER_AI_OVERLAY: &str = "Server/Gcg/CharacterAi.json";
pub(crate) const PVE_RULE_OVERLAY: &str = "Server/Gcg/PveRule.json";

/// 3.4's `GCGDeckExcelConfig` AI columns.
///
/// `protect_priority[i]` belongs to `characterList[i]`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GcgDeckAiRow {
    pub deck_id: u32,
    /// A `Server/Gcg/Ai/<name>.xml` file stem.
    pub behavior_tree: String,
    #[serde(default)]
    pub protect_priority: Vec<u32>,
}

impl Row for GcgDeckAiRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.deck_id
    }
}

/// 3.4's `GCGCardExcelConfig` AI columns.
///
/// 0 and empty mean unset.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct GcgCardAiRow {
    pub card_id: u32,
    pub ai_priority_fix: i32,
    pub min_dice: u32,
    pub max_dice: u32,
    pub blocking_card_ids: Vec<u32>,
    /// `GCGTagType` values.
    pub target_exclude_tags: Vec<u32>,
}

impl Row for GcgCardAiRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.card_id
    }
}

/// 3.4's `GCGRuleExcelConfig` `ai_*_think_time` lists: `[min, max]` whole seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GcgRuleAiRow {
    pub rule_id: u32,
    pub reroll_think_secs: [u32; 2],
    pub onstage_think_secs: [u32; 2],
    /// The redraw think time.
    pub swap_think_secs: [u32; 2],
    pub first_action_think_secs: [u32; 2],
    pub later_action_think_secs: [u32; 2],
    /// The PvE intention seat's flat delay. 0 is unset.
    #[serde(default)]
    pub monster_think_ms: u32,
}

impl Row for GcgRuleAiRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.rule_id
    }
}

/// 3.4's `GCGSkillExcelConfig` AI columns.
///
/// 0 and empty mean unset.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct GcgSkillAiRow {
    pub skill_id: u32,
    /// Held back by `blocking_card_count` of these in play.
    pub blocking_card_ids: Vec<u32>,
    pub blocking_card_count: u32,
    /// Held back while its side has this many summons.
    pub blocking_summon_count: u32,
    /// A use the trees' skill limit skips.
    pub not_in_skill_limit: bool,
}

impl Row for GcgSkillAiRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.skill_id
    }
}

/// How many skills a monster character may plan for one round.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GcgCharacterAiRow {
    pub character_id: u32,
    /// 0 is no limit.
    pub max_intentions: u32,
}

impl Row for GcgCharacterAiRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.character_id
    }
}

/// Virtual dice of one kind: `first` in round 1, then `growth` more a round, `growthMax` in all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GcgDiceCurve {
    pub first: u32,
    pub growth: u32,
    pub growth_max: u32,
}

/// What a monster deck of a `PVE` game plans its rounds with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GcgPveRuleRow {
    pub deck_id: u32,
    pub element_dice: GcgDiceCurve,
    pub any_dice: GcgDiceCurve,
    /// A skill's priority per unaligned die it costs.
    pub unaligned_priority: i32,
    pub energy_priority: i32,
}

impl Row for GcgPveRuleRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.deck_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::Table;

    #[test]
    fn deck_ai_rows_key_by_deck_id() {
        let rows: Vec<GcgDeckAiRow> = serde_json::from_str(
            r#"[{"deckId": 1, "behaviorTree": "ai_hard", "protectPriority": [2, 0, 1]},
                {"deckId": 9, "behaviorTree": "ai_easy_3", "protectPriority": []}]"#,
        )
        .unwrap();

        let table = Table::from_rows(DECK_AI_OVERLAY, rows).unwrap();

        let row = table.get(1).unwrap();
        assert_eq!(row.behavior_tree, "ai_hard");
        assert_eq!(row.protect_priority, [2, 0, 1]);
    }

    #[test]
    fn a_card_ai_row_reads_its_missing_fields_as_unset() {
        let row: GcgCardAiRow =
            serde_json::from_str(r#"{"cardId": 331102, "aiPriorityFix": 250, "minDice": 6}"#)
                .unwrap();

        assert_eq!(row.ai_priority_fix, 250);
        assert_eq!((row.min_dice, row.max_dice), (6, 0));
        assert!(row.blocking_card_ids.is_empty() && row.target_exclude_tags.is_empty());
    }

    #[test]
    fn a_rule_ai_row_holds_each_think_range() {
        let row: GcgRuleAiRow = serde_json::from_str(
            r#"{"ruleId": 2, "rerollThinkSecs": [0, 1], "onstageThinkSecs": [2, 4],
                "swapThinkSecs": [5, 7], "firstActionThinkSecs": [3, 5],
                "laterActionThinkSecs": [2, 4]}"#,
        )
        .unwrap();

        assert_eq!(row.swap_think_secs, [5, 7]);
        assert_eq!(row.later_action_think_secs, [2, 4]);
        assert_eq!(row.monster_think_ms, 0);
    }

    #[test]
    fn a_rule_ai_row_reads_the_monster_think_time() {
        let row: GcgRuleAiRow = serde_json::from_str(
            r#"{"ruleId": 2, "rerollThinkSecs": [0, 1], "onstageThinkSecs": [2, 4],
                "swapThinkSecs": [5, 7], "firstActionThinkSecs": [3, 5],
                "laterActionThinkSecs": [2, 4], "monsterThinkMs": 3000}"#,
        )
        .unwrap();

        assert_eq!(row.monster_think_ms, 3000);
    }

    #[test]
    fn a_skill_ai_row_reads_its_blocks_and_its_missing_fields_as_unset() {
        let row: GcgSkillAiRow = serde_json::from_str(
            r#"{"skillId": 22012, "blockingCardIds": [122011, 122012, 122013],
                "blockingCardCount": 3, "blockingSummonCount": 4}"#,
        )
        .unwrap();

        assert_eq!(row.blocking_card_ids, [122011, 122012, 122013]);
        assert_eq!((row.blocking_card_count, row.blocking_summon_count), (3, 4));
        assert!(!row.not_in_skill_limit);
    }

    #[test]
    fn a_pve_rule_row_keys_its_dice_curves_by_deck_id() {
        let rows: Vec<GcgPveRuleRow> = serde_json::from_str(
            r#"[{"deckId": 11001, "elementDice": {"first": 6, "growth": 1, "growthMax": 2},
                 "anyDice": {"first": 4, "growth": 0, "growthMax": 0},
                 "unalignedPriority": 1, "energyPriority": -1000}]"#,
        )
        .unwrap();

        let table = Table::from_rows(PVE_RULE_OVERLAY, rows).unwrap();

        let row = table.get(11001).unwrap();
        assert_eq!(
            row.element_dice,
            GcgDiceCurve { first: 6, growth: 1, growth_max: 2 }
        );
        assert_eq!(row.any_dice.first, 4);
        assert_eq!((row.unaligned_priority, row.energy_priority), (1, -1000));
    }

    #[test]
    fn an_ai_row_with_an_unknown_key_is_refused() {
        let parsed = serde_json::from_str::<GcgCardAiRow>(r#"{"cardId": 1, "aiPriority": 2}"#);

        assert!(parsed.is_err());
    }
}
