use std::collections::BTreeMap;

use open_shen_types::{MainQuestId, TalkId};
use serde::{Deserialize, Deserializer};

use crate::excel::quest::{LogicType, Typed, drop_padding};
use crate::excel::quest_type::{QuestCondType, TypeName, TypeNamed};
use crate::table::{Row, Table};

/// `TalkExcelConfigData`: only what the server reads.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TalkRow {
    pub id: TalkId,
    /// A main quest id.
    ///
    /// 0 for talks no quest owns.
    pub quest_id: MainQuestId,
    /// Config id, then group id, of the gadget `TALK_EXEC_SET_GADGET_STATE` expects to talk to.
    pub extra_load_mark_id: Vec<u32>,
    #[serde(deserialize_with = "drop_padding")]
    pub begin_cond: Vec<TalkCond>,
    pub begin_cond_comb: LogicType,
    #[serde(deserialize_with = "drop_padding")]
    pub finish_exec: Vec<TalkExec>,
    /// Talks the dialog can run on into once this one ends, a dialog choice picking among several.
    pub next_talks: Vec<TalkId>,
}

/// A client-side begin cond: `{"type": "QUEST_COND_STATE_EQUAL", "param": ["101404", "2", ""]}`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct TalkCond {
    #[serde(rename = "type")]
    pub kind: TypeName<QuestCondType>,
    /// Trailing blanks dropped.
    ///
    /// A blank between two values keeps its slot.
    #[serde(rename = "param", deserialize_with = "trailing_blanks_dropped")]
    pub params: Vec<Box<str>>,
}

impl TalkCond {
    /// The param at `index` as a number.
    ///
    /// `None` when blank, missing or a list like `"1,2"`.
    pub fn number(&self, index: usize) -> Option<i64> {
        self.params.get(index)?.parse().ok()
    }
}

impl Typed for TalkCond {
    fn is_padding(&self) -> bool {
        self.kind.is_blank()
    }
}

fn trailing_blanks_dropped<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<Box<str>>, D::Error> {
    let mut params = Vec::<Box<str>>::deserialize(deserializer)?;
    while params.last().is_some_and(|param| param.is_empty()) {
        params.pop();
    }

    Ok(params)
}

/// `{"type": "TALK_EXEC_SET_QUEST_VAR", "param": ["1", "0", "998"]}`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct TalkExec {
    #[serde(rename = "type")]
    pub kind: TypeName<TalkExecType>,
    #[serde(rename = "param")]
    pub params: Vec<Box<str>>,
}

impl Typed for TalkExec {
    fn is_padding(&self) -> bool {
        self.kind.is_blank()
    }
}

impl Row for TalkRow {
    type Key = TalkId;
    fn key(&self) -> TalkId {
        self.id
    }
}

macro_rules! talk_exec_type {
    ($($variant:ident => $excel:literal,)*) => {
        /// 3.4's `TALK_EXEC_*` names, then the ones 7.2 data adds.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum TalkExecType {
            $($variant,)*
        }

        impl TalkExecType {
            pub const fn excel_name(self) -> &'static str {
                match self {
                    $(Self::$variant => $excel,)*
                }
            }
        }

        impl TypeNamed for TalkExecType {
            fn from_excel_name(name: &str) -> Option<Self> {
                match name {
                    $($excel => Some(Self::$variant),)*
                    _ => None,
                }
            }
        }
    };
}

talk_exec_type! {
    None => "TALK_EXEC_NONE",
    SetGadgetState => "TALK_EXEC_SET_GADGET_STATE",
    SetGameTime => "TALK_EXEC_SET_GAME_TIME",
    NotifyGroupLua => "TALK_EXEC_NOTIFY_GROUP_LUA",
    SetDailyTaskVar => "TALK_EXEC_SET_DAILY_TASK_VAR",
    IncDailyTaskVar => "TALK_EXEC_INC_DAILY_TASK_VAR",
    DecDailyTaskVar => "TALK_EXEC_DEC_DAILY_TASK_VAR",
    SetQuestVar => "TALK_EXEC_SET_QUEST_VAR",
    IncQuestVar => "TALK_EXEC_INC_QUEST_VAR",
    DecQuestVar => "TALK_EXEC_DEC_QUEST_VAR",
    SetQuestGlobalVar => "TALK_EXEC_SET_QUEST_GLOBAL_VAR",
    IncQuestGlobalVar => "TALK_EXEC_INC_QUEST_GLOBAL_VAR",
    DecQuestGlobalVar => "TALK_EXEC_DEC_QUEST_GLOBAL_VAR",
    TransSceneDummyPoint => "TALK_EXEC_TRANS_SCENE_DUMMY_POINT",
    SaveTalkId => "TALK_EXEC_SAVE_TALK_ID",
    Transfer => "TALK_EXEC_TRANSFER",
    NotifyGroupLuaTalkFinish => "TALK_EXEC_NOTIFY_GROUP_LUA_TALK_FINISH",
    FinishAnecdote => "TALK_EXEC_FINISH_ANECDOTE",
    UnlockEventsItem => "TALK_EXEC_UNLOCK_EVENTS_ITEM",
    ChangeOpenstate => "TALK_EXEC_CHANGE_OPENSTATE",
    ChangeWeaponMode => "TALK_EXEC_CHANGE_WEAPON_MODE",
}

/// The talk table, the talks each main quest owns and the talks leading into each, ascending.
#[derive(Debug, Default)]
pub struct TalkTables {
    pub talks: Table<TalkRow>,
    by_main: BTreeMap<MainQuestId, Vec<TalkId>>,
    led_from: BTreeMap<TalkId, Vec<TalkId>>,
}

impl TalkTables {
    pub fn new(talks: Table<TalkRow>) -> Self {
        let mut by_main: BTreeMap<MainQuestId, Vec<TalkId>> = BTreeMap::new();
        for talk in talks.iter().filter(|talk| talk.quest_id.0 != 0) {
            by_main.entry(talk.quest_id).or_default().push(talk.id);
        }

        for list in by_main.values_mut() {
            list.sort_unstable();
        }

        let mut led_from: BTreeMap<TalkId, Vec<TalkId>> = BTreeMap::new();
        for talk in talks.iter() {
            for &next in &talk.next_talks {
                led_from.entry(next).or_default().push(talk.id);
            }
        }

        for list in led_from.values_mut() {
            list.sort_unstable();
        }

        Self { talks, by_main, led_from }
    }

    pub fn talks_of(&self, main: MainQuestId) -> &[TalkId] {
        self.by_main.get(&main).map_or(&[], Vec::as_slice)
    }

    /// The talks whose `next_talks` name `talk`.
    pub fn led_from(&self, talk: TalkId) -> &[TalkId] {
        self.led_from.get(&talk).map_or(&[], Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_talk_row_keeps_its_typed_execs_and_drops_the_padding() {
        let json = r#"{"id": 99812, "questId": 998, "npcId": [1587], "beginCond": [{}],
            "extraLoadMarkId": [249014, 133107249], "nextTalks": [99813, 99814],
            "finishExec": [
                {"type": "TALK_EXEC_SET_QUEST_VAR", "param": ["1", "0", "998"]},
                {"param": ["", "", ""]},
                {"type": "TALK_EXEC_FROM_A_LATER_CLIENT", "param": ["7"]}
            ]}"#;

        let row: TalkRow = serde_json::from_str(json).unwrap();

        assert_eq!((row.id, row.quest_id), (TalkId(99812), MainQuestId(998)));
        assert_eq!(row.extra_load_mark_id, [249014, 133107249]);
        assert_eq!(row.next_talks, [TalkId(99813), TalkId(99814)]);
        assert_eq!(row.finish_exec.len(), 2);
        assert_eq!(
            row.finish_exec[0],
            TalkExec {
                kind: TypeName::Known(TalkExecType::SetQuestVar),
                params: vec!["1".into(), "0".into(), "998".into()],
            }
        );
        assert_eq!(
            row.finish_exec[1].kind,
            TypeName::Unknown("TALK_EXEC_FROM_A_LATER_CLIENT".into())
        );
    }

    #[test]
    fn talk_begin_conds_drop_blank_padding() {
        let json = r#"{"id": 101404, "beginCondComb": "LOGIC_OR", "beginCond": [
                {"type": "QUEST_COND_STATE_EQUAL", "param": ["101404", "2", ""]},
                {"param": ["", "", ""]},
                {"type": "QUEST_COND_ITEM_GIVING_ACTIVED", "param": ["7", "", "3", ""]}
            ]}"#;

        let row: TalkRow = serde_json::from_str(json).unwrap();

        assert_eq!(row.begin_cond_comb, LogicType::Or);

        let [state, giving] = &row.begin_cond[..] else {
            panic!("two conds: {:?}", row.begin_cond);
        };

        assert_eq!(state.kind, TypeName::Known(QuestCondType::StateEqual));
        assert_eq!(state.params, [Box::from("101404"), Box::from("2")]);
        assert_eq!(
            giving.params,
            [Box::from("7"), Box::from(""), Box::from("3")]
        );
        assert_eq!((state.number(0), state.number(2)), (Some(101404), None));
    }

    #[test]
    fn every_talk_exec_name_parses_back_to_its_variant() {
        let all = [
            TalkExecType::SaveTalkId,
            TalkExecType::NotifyGroupLuaTalkFinish,
            TalkExecType::ChangeWeaponMode,
        ];

        for kind in all {
            assert_eq!(TalkExecType::from_excel_name(kind.excel_name()), Some(kind));
        }
    }

    #[test]
    fn talks_of_lists_a_main_s_talks_and_skips_unowned_ones() {
        let talk = |id, quest_id| TalkRow {
            id: TalkId(id),
            quest_id: MainQuestId(quest_id),
            ..TalkRow::default()
        };

        let talks = vec![talk(99813, 998), talk(99812, 998), talk(1, 0)];

        let tables = TalkTables::new(Table::from_rows("talks", talks).unwrap());

        assert_eq!(
            tables.talks_of(MainQuestId(998)),
            [TalkId(99812), TalkId(99813)]
        );
        assert!(tables.talks_of(MainQuestId(0)).is_empty());
    }

    #[test]
    fn led_from_lists_every_talk_whose_next_talks_name_it() {
        let talk = |id, next_talks: &[u32]| TalkRow {
            id: TalkId(id),
            next_talks: next_talks.iter().copied().map(TalkId).collect(),
            ..TalkRow::default()
        };

        let talks = vec![
            talk(401204, &[401226]),
            talk(401203, &[401225, 401226]),
            talk(401225, &[]),
        ];

        let tables = TalkTables::new(Table::from_rows("talks", talks).unwrap());

        let parents = [TalkId(401203), TalkId(401204)];
        assert_eq!(tables.led_from(TalkId(401226)), parents);
        assert_eq!(tables.led_from(TalkId(401225)), [TalkId(401203)]);
        assert!(tables.led_from(TalkId(401203)).is_empty());
    }
}
