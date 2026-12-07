//! Talk begin conds read over quest vars, quest global vars and gender alone.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_resources::{LogicType, QuestCondType, TalkCond, TalkExecType, TalkRow};
use open_shen_types::MainQuestId;

/// Past this many var states the pair is left unsettled.
const MAX_STATES: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Var {
    Quest { main: MainQuestId, index: i64 },
    Global(i64),
    Male,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Test {
    Equal,
    NotEqual,
    Greater,
    Less,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct VarCond {
    var: Var,
    test: Test,
    value: i64,
}

/// A talk's begin conds.
///
/// `None` is a cond on anything but a var, taken as met.
pub(super) struct BeginConds {
    comb: LogicType,
    conds: Vec<Option<VarCond>>,
}

impl BeginConds {
    pub(super) fn of(talk: &TalkRow) -> Self {
        let conds = talk.begin_cond.iter();
        Self {
            comb: talk.begin_cond_comb,
            conds: conds.map(|cond| var_cond(talk, cond)).collect(),
        }
    }

    /// No var state lets both talks begin.
    ///
    /// Every comb is monotone, so other conds count as met.
    pub(super) fn never_together(&self, other: &Self) -> bool {
        let mut values: BTreeMap<Var, BTreeSet<i64>> = BTreeMap::new();
        for cond in self.conds.iter().chain(&other.conds).flatten() {
            let near = cond.value.saturating_sub(1)..=cond.value.saturating_add(1);
            values.entry(cond.var).or_default().extend(near);
        }

        if values.is_empty() {
            return false;
        }

        let states = values.values().try_fold(1_usize, |count, set| {
            count
                .checked_mul(set.len())
                .filter(|&count| count <= MAX_STATES)
        });

        let Some(states) = states else {
            return false;
        };

        let vars: Vec<(Var, Vec<i64>)> = values
            .into_iter()
            .map(|(var, set)| (var, set.into_iter().collect()))
            .collect();

        !(0..states).any(|index| {
            let state = nth_state(&vars, index);
            self.begins_under(&state) && other.begins_under(&state)
        })
    }

    /// `var` at `value` meets every cond this talk has on it.
    ///
    /// `None` (an add) meets any.
    pub(super) fn needs(&self, var: Var, value: Option<i64>) -> bool {
        let on_var: Vec<&VarCond> = self
            .conds
            .iter()
            .flatten()
            .filter(|cond| cond.var == var)
            .collect();
        let meets = |value| on_var.iter().all(|cond| cond.test.holds(value, cond.value));

        !on_var.is_empty() && value.is_none_or(meets)
    }

    fn begins_under(&self, state: &BTreeMap<Var, i64>) -> bool {
        let held: Vec<bool> = self
            .conds
            .iter()
            .map(|cond| cond.is_none_or(|cond| cond.test.holds(state[&cond.var], cond.value)))
            .collect();
        self.comb.eval(&held)
    }
}

impl Test {
    fn holds(self, var: i64, value: i64) -> bool {
        match self {
            Self::Equal => var == value,
            Self::NotEqual => var != value,
            Self::Greater => var > value,
            Self::Less => var < value,
        }
    }
}

/// The `index`th state of `vars`, counting through each var's values like the digits of a number.
fn nth_state(vars: &[(Var, Vec<i64>)], mut index: usize) -> BTreeMap<Var, i64> {
    let mut state = BTreeMap::new();
    for (var, values) in vars {
        state.insert(*var, values[index % values.len()]);
        index /= values.len();
    }

    state
}

/// `["index", "value", "main"]` for a quest var, the talk's own main when the last is blank.
fn var_cond(talk: &TalkRow, cond: &TalkCond) -> Option<VarCond> {
    let kind = cond.kind.known()?;
    let test = match kind {
        QuestCondType::QuestVarEqual
        | QuestCondType::QuestGlobalVarEqual
        | QuestCondType::PlayerChooseMale => Test::Equal,
        QuestCondType::QuestVarNotEqual | QuestCondType::QuestGlobalVarNotEqual => Test::NotEqual,
        QuestCondType::QuestVarGreater | QuestCondType::QuestGlobalVarGreater => Test::Greater,
        QuestCondType::QuestVarLess | QuestCondType::QuestGlobalVarLess => Test::Less,
        _ => return None,
    };

    let global = matches!(
        kind,
        QuestCondType::QuestGlobalVarEqual
            | QuestCondType::QuestGlobalVarNotEqual
            | QuestCondType::QuestGlobalVarGreater
            | QuestCondType::QuestGlobalVarLess
    );
    let (var, value) = match kind {
        QuestCondType::PlayerChooseMale => (Var::Male, cond.number(0)?),
        _ if global => (Var::Global(cond.number(0)?), cond.number(1)?),
        _ => (
            quest_var(talk, cond.number(0)?, cond.number(2)),
            cond.number(1)?,
        ),
    };

    Some(VarCond { var, test, value })
}

fn quest_var(talk: &TalkRow, index: i64, main: Option<i64>) -> Var {
    let main = main
        .and_then(|main| u32::try_from(main).ok())
        .map_or(talk.quest_id, MainQuestId);
    Var::Quest { main, index }
}

/// Ordered pairs of `talks` where the first's finish execs write a var as the second needs it.
pub(super) fn feeding_pairs(talks: &[&TalkRow], conds: &[BeginConds]) -> usize {
    let mut pairs = 0;
    for (first, talk) in talks.iter().enumerate() {
        let written = writes(talk);
        for (second, needed) in conds.iter().enumerate() {
            let fed = written.iter().any(|&(var, value)| needed.needs(var, value));
            if first != second && fed {
                pairs += 1;
            }
        }
    }

    pairs
}

/// The vars `talk`'s finish execs write, with the value a set writes.
fn writes(talk: &TalkRow) -> Vec<(Var, Option<i64>)> {
    let mut written = Vec::new();
    for exec in &talk.finish_exec {
        let Some(kind) = exec.kind.known() else {
            continue;
        };

        let number = |index: usize| exec.params.get(index)?.parse::<i64>().ok();
        let Some(key) = number(0) else {
            continue;
        };

        let var = match kind {
            TalkExecType::SetQuestVar | TalkExecType::IncQuestVar | TalkExecType::DecQuestVar => {
                quest_var(talk, key, number(2))
            }
            TalkExecType::SetQuestGlobalVar
            | TalkExecType::IncQuestGlobalVar
            | TalkExecType::DecQuestGlobalVar => Var::Global(key),
            _ => continue,
        };

        let set = matches!(
            kind,
            TalkExecType::SetQuestVar | TalkExecType::SetQuestGlobalVar
        );
        written.push((var, if set { number(1) } else { None }));
    }

    written
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{TalkExec, TypeName};
    use open_shen_types::TalkId;

    use super::*;

    const MAIN: MainQuestId = MainQuestId(901);

    fn cond(kind: QuestCondType, params: &[&str]) -> TalkCond {
        TalkCond {
            kind: TypeName::Known(kind),
            params: params.iter().map(|&param| param.into()).collect(),
        }
    }

    fn global(id: &str, value: &str) -> TalkCond {
        cond(QuestCondType::QuestGlobalVarEqual, &[id, value])
    }

    fn live() -> TalkCond {
        cond(QuestCondType::StateEqual, &["90102", "2"])
    }

    fn talk(comb: LogicType, begin_cond: Vec<TalkCond>) -> TalkRow {
        TalkRow {
            id: TalkId(90111),
            quest_id: MAIN,
            begin_cond,
            begin_cond_comb: comb,
            ..TalkRow::default()
        }
    }

    fn conds(comb: LogicType, begin_cond: Vec<TalkCond>) -> BeginConds {
        BeginConds::of(&talk(comb, begin_cond))
    }

    #[test]
    fn talks_on_two_values_of_one_quest_var_never_begin_together() {
        let first = cond(QuestCondType::QuestVarEqual, &["0", "0"]);
        let second = cond(QuestCondType::QuestVarEqual, &["0", "1", "901"]);

        let first = conds(LogicType::And, vec![live(), first]);
        let second = conds(LogicType::None, vec![live(), second]);

        assert!(first.never_together(&second));
    }

    #[test]
    fn an_etc_or_talk_on_any_var_at_0_never_begins_with_one_on_every_var_at_1() {
        let any_at_0 = vec![live(), global("1", "0"), global("2", "0"), global("3", "0")];
        let all_at_1 = vec![live(), global("2", "1"), global("1", "1"), global("3", "1")];

        let any_at_0 = conds(LogicType::AAndEtcOr, any_at_0);
        let all_at_1 = conds(LogicType::None, all_at_1);

        assert!(any_at_0.never_together(&all_at_1));
    }

    #[test]
    fn talks_whose_or_conds_share_a_value_can_begin_together() {
        let either = vec![global("1", "0"), global("2", "0")];
        let second_at_0 = vec![global("1", "1"), global("2", "0")];

        let either = conds(LogicType::Or, either);
        let second_at_0 = conds(LogicType::None, second_at_0);

        assert!(!either.never_together(&second_at_0));
    }

    #[test]
    fn a_greater_and_a_less_with_room_between_can_begin_together() {
        let above = conds(
            LogicType::None,
            vec![cond(QuestCondType::QuestGlobalVarGreater, &["1", "1"])],
        );
        let below = conds(
            LogicType::None,
            vec![cond(QuestCondType::QuestGlobalVarLess, &["1", "3"])],
        );
        assert!(!above.never_together(&below));
    }

    #[test]
    fn the_two_genders_never_begin_together() {
        let male = conds(
            LogicType::None,
            vec![cond(QuestCondType::PlayerChooseMale, &["1"])],
        );
        let female = conds(
            LogicType::None,
            vec![cond(QuestCondType::PlayerChooseMale, &["0"])],
        );
        assert!(male.never_together(&female));
    }

    #[test]
    fn a_talk_with_no_var_cond_begins_with_any_other() {
        let anytime = conds(LogicType::None, vec![live()]);
        let at_1 = conds(LogicType::None, vec![global("1", "1")]);
        assert!(!anytime.never_together(&at_1));
    }

    #[test]
    fn a_set_meets_the_value_it_writes_and_an_add_meets_any() {
        let at_1 = conds(LogicType::None, vec![global("7", "1")]);

        assert!(at_1.needs(Var::Global(7), Some(1)));
        assert!(!at_1.needs(Var::Global(7), Some(2)));
        assert!(at_1.needs(Var::Global(7), None));
        assert!(!at_1.needs(Var::Global(8), Some(1)));
    }

    #[test]
    fn finish_execs_write_their_var_and_a_set_its_value() {
        let exec = |kind, params: &[&str]| TalkExec {
            kind: TypeName::Known(kind),
            params: params.iter().map(|&param| param.into()).collect(),
        };

        let talk = TalkRow {
            finish_exec: vec![
                exec(TalkExecType::SetQuestVar, &["0", "1"]),
                exec(TalkExecType::IncQuestGlobalVar, &["7", "2"]),
                exec(TalkExecType::SaveTalkId, &["93111"]),
            ],
            ..talk(LogicType::None, Vec::new())
        };

        let quest_var = Var::Quest { main: MAIN, index: 0 };
        assert_eq!(
            writes(&talk),
            [(quest_var, Some(1)), (Var::Global(7), None)]
        );
    }
}
