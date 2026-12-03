use serde::Deserialize;

use crate::table::Row;

pub(crate) const DECK_AI_OVERLAY: &str = "Server/Gcg/DeckAi.json";
pub(crate) const CARD_AI_OVERLAY: &str = "Server/Gcg/CardAi.json";
pub(crate) const RULE_AI_OVERLAY: &str = "Server/Gcg/RuleAi.json";
pub(crate) const SKILL_AI_OVERLAY: &str = "Server/Gcg/SkillAi.json";

/// 3.4's `GCGDeckExcelConfig` AI columns; `protect_priority[i]` belongs to `characterList[i]`.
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

/// 3.4's `GCGCardExcelConfig` AI columns and shown token; 0 and empty mean unset.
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
    /// Official `token_to_show`, a `GCGTokenType` value the summon target sort reads.
    pub token_to_show: u32,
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
    /// The redraw: official `ai_redraw_think_time`.
    pub swap_think_secs: [u32; 2],
    pub first_action_think_secs: [u32; 2],
    pub later_action_think_secs: [u32; 2],
    /// Official `monster_think_time_ms`, the PvE intention seat's flat delay; 0 is unset.
    #[serde(default)]
    pub monster_think_ms: u32,
}

impl Row for GcgRuleAiRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.rule_id
    }
}

/// 3.4's `GCGSkillExcelConfig` AI columns; 0 and empty mean unset.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct GcgSkillAiRow {
    pub skill_id: u32,
    /// Official `block_ai_card_list`, held back by `blocking_card_count` of these in play.
    pub blocking_card_ids: Vec<u32>,
    pub blocking_card_count: u32,
    /// Official `block_ai_summon_num`: held back while its side has this many summons.
    pub blocking_summon_count: u32,
    /// Official `is_not_add_ai_direct_use_skill_num`: a use the trees' skill limit skips.
    pub not_in_skill_limit: bool,
}

impl Row for GcgSkillAiRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.skill_id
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
        assert_eq!(row.token_to_show, 0);
    }

    #[test]
    fn a_card_ai_row_reads_its_shown_token() {
        let row: GcgCardAiRow =
            serde_json::from_str(r#"{"cardId": 115, "tokenToShow": 8}"#).unwrap();

        assert_eq!(row.token_to_show, 8);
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
    fn an_ai_row_with_an_unknown_key_is_refused() {
        let parsed = serde_json::from_str::<GcgCardAiRow>(r#"{"cardId": 1, "aiPriority": 2}"#);

        assert!(parsed.is_err());
    }
}
