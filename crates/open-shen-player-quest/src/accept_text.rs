//! Accept rows for rowless steps from what quest text says, trusted only where official agrees.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_resources::{
    AcceptData, LogicType, MainQuestType, QuestCondType, QuestShowType, QuestTables, SubQuestRow,
};
use open_shen_types::{MainQuestId, QuestId};
use serde::Deserialize;

use crate::state::QuestState;

/// Share of official 3.4's rows, in percent, a rule must match for a main kind to write rows.
pub const TRUSTED_PERCENT: u32 = 85;
/// Fewer calibration cases than this settle nothing.
pub const MIN_CALIBRATION_CASES: u32 = 20;

/// `{"calibrationMains": [301], "mains": [{"main": 4013, "wiki": {"after": [4012]}}]}`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TextFacts {
    /// Mains official 3.4 holds with their 7.2 step set, so their rows are official's.
    pub calibration_mains: Vec<MainQuestId>,
    pub mains: Vec<MainFacts>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MainFacts {
    pub main: MainQuestId,
    /// The mains whose `suggestTrackMainQuestList` names this one, siblings left out.
    #[serde(default)]
    pub client: Option<Requirement>,
    /// The wiki quest infobox's `requirement`.
    #[serde(default)]
    pub wiki: Option<Requirement>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct Requirement {
    /// Mains finished before this one starts.
    pub after: Vec<MainQuestId>,
    pub after_steps: Vec<StepRequirement>,
    pub adventure_rank: Option<u32>,
    /// The statement names something no accept cond here holds, so it settles nothing.
    pub incomplete: bool,
}

/// "Complete step 6 of X": the 6th shown step of `main` by order.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StepRequirement {
    pub main: MainQuestId,
    pub step: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Method {
    /// The client's tables and text only.
    TextOnly,
    /// A complete wiki requirement over the client's; an incomplete one settles nothing.
    TextAndWiki,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rule {
    /// A main's first step waits on the mains and rank its text names.
    Entrance,
    /// A shown step right after a shown step waits on that step finished.
    NextShownStep,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MainKind {
    Archon,
    Story,
    /// A story main of a co-op hangout, told apart by its `series`.
    Hangout,
    Event,
    World,
    Commission,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Skip {
    NoFacts,
    Incomplete,
    /// A main the pack lacks, or the step's own.
    UnknownMain(MainQuestId),
    /// No single `finishParent` step, so which step ends the main is a guess.
    NoSingleEnding(MainQuestId),
    UnknownStep(StepRequirement),
    NotAfterShownStep,
}

/// One accept cond, trailing zero params dropped: `[x, 3, 0]` and `[x, 3]` compare equal.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Cond {
    pub kind: QuestCondType,
    pub params: Vec<i64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub exact: u32,
    pub wrong: u32,
    pub skipped: u32,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Calibration {
    pub cells: BTreeMap<(Rule, MainKind, FactSource), Tally>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FactSource {
    Client,
    Wiki,
    /// The main's own step order.
    Order,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InferredRow {
    pub quest: QuestId,
    pub main: MainQuestId,
    pub rule: Rule,
    pub source: FactSource,
    pub conds: Vec<Cond>,
}

impl Tally {
    pub fn trusted(self) -> bool {
        let judged = self.exact + self.wrong;
        judged >= MIN_CALIBRATION_CASES && self.exact * 100 >= TRUSTED_PERCENT * judged
    }
}

impl Calibration {
    pub fn trusted(&self, rule: Rule, kind: MainKind, source: FactSource) -> bool {
        self.cells
            .get(&(rule, kind, source))
            .is_some_and(|tally| tally.trusted())
    }

    fn count(&mut self, rule: Rule, kind: MainKind, source: FactSource, outcome: Outcome) {
        let tally = self.cells.entry((rule, kind, source)).or_default();
        match outcome {
            Outcome::Exact => tally.exact += 1,
            Outcome::Wrong => tally.wrong += 1,
            Outcome::Skipped => tally.skipped += 1,
        }
    }
}

enum Outcome {
    Exact,
    Wrong,
    Skipped,
}

pub fn main_kind(tables: &QuestTables, main: MainQuestId) -> MainKind {
    let Some(row) = tables.mains.get(main) else {
        return MainKind::Other;
    };
    let hangout = |series| {
        tables
            .coop
            .mains
            .iter()
            .any(|coop| coop.main_quest_series == series)
    };

    match row.kind {
        MainQuestType::Archon => MainKind::Archon,
        MainQuestType::Legend if hangout(row.series) => MainKind::Hangout,
        MainQuestType::Legend => MainKind::Story,
        MainQuestType::Event => MainKind::Event,
        MainQuestType::World => MainKind::World,
        MainQuestType::Impression => MainKind::Commission,
        _ => MainKind::Other,
    }
}

/// The conds a main's first step gets from its facts, and which source gave them.
pub fn entrance_conds(
    tables: &QuestTables,
    facts: &MainFacts,
    method: Method,
) -> Result<(Vec<Cond>, FactSource), Skip> {
    let (requirement, source) = chosen(facts, method).ok_or(Skip::NoFacts)?;
    let conds = requirement_conds(tables, facts.main, requirement)?;

    Ok((conds, source))
}

/// The requirement `method` reads: a wiki one over the client's under `TextAndWiki`.
fn chosen(facts: &MainFacts, method: Method) -> Option<(&Requirement, FactSource)> {
    match (method, &facts.wiki, &facts.client) {
        (Method::TextAndWiki, Some(wiki), _) => Some((wiki, FactSource::Wiki)),
        (_, _, Some(client)) => Some((client, FactSource::Client)),
        _ => None,
    }
}

fn requirement_conds(
    tables: &QuestTables,
    own: MainQuestId,
    requirement: &Requirement,
) -> Result<Vec<Cond>, Skip> {
    if requirement.incomplete {
        return Err(Skip::Incomplete);
    }

    let mut conds = Vec::new();
    for &main in &requirement.after {
        conds.push(finished(single_ending(tables, own, main)?));
    }
    for &named in &requirement.after_steps {
        conds.push(finished(nth_shown_step(tables, named)?));
    }
    if let Some(level) = requirement.adventure_rank {
        conds.push(Cond {
            kind: QuestCondType::PlayerLevelEqualGreater,
            params: vec![level.into()],
        });
    }

    if conds.is_empty() {
        Err(Skip::NoFacts)
    } else {
        Ok(conds)
    }
}

fn single_ending(
    tables: &QuestTables,
    own: MainQuestId,
    main: MainQuestId,
) -> Result<QuestId, Skip> {
    if main == own || tables.mains.get(main).is_none() {
        return Err(Skip::UnknownMain(main));
    }

    let mut endings = steps_in_order(tables, main)
        .into_iter()
        .filter(|sub| sub.finish_parent);
    match (endings.next(), endings.next()) {
        (Some(ending), None) => Ok(ending.id),
        _ => Err(Skip::NoSingleEnding(main)),
    }
}

fn nth_shown_step(tables: &QuestTables, named: StepRequirement) -> Result<QuestId, Skip> {
    let index = usize::try_from(named.step).unwrap_or(0);
    let shown: Vec<QuestId> = steps_in_order(tables, named.main)
        .into_iter()
        .filter(|sub| sub.show_type == QuestShowType::Show)
        .map(|sub| sub.id)
        .collect();

    index
        .checked_sub(1)
        .and_then(|at| shown.get(at).copied())
        .ok_or(Skip::UnknownStep(named))
}

/// `[previous, 3]` for a shown step whose previous step by order is shown too.
pub fn next_shown_step_conds(tables: &QuestTables, quest: QuestId) -> Result<Vec<Cond>, Skip> {
    let Some(sub) = tables.subs.get(quest) else {
        return Err(Skip::NotAfterShownStep);
    };
    let steps = steps_in_order(tables, sub.main);
    let at = steps.iter().position(|step| step.id == quest);

    let previous = at.and_then(|at| at.checked_sub(1)).map(|at| steps[at]);
    match previous {
        Some(previous)
            if sub.show_type == QuestShowType::Show
                && previous.show_type == QuestShowType::Show =>
        {
            Ok(vec![finished(previous.id)])
        }
        _ => Err(Skip::NotAfterShownStep),
    }
}

/// Each rule and source against the rows of the calibration mains, by main kind.
pub fn calibrate(tables: &QuestTables, facts: &TextFacts) -> Calibration {
    let by_main = by_main(facts);
    let mut calibration = Calibration::default();

    for &main in &facts.calibration_mains {
        let kind = main_kind(tables, main);
        let steps = steps_in_order(tables, main);
        let Some((first, rest)) = steps.split_first() else {
            continue;
        };

        let main_facts = by_main.get(&main);
        let sources = main_facts.map_or_else(Vec::new, |facts| sources(facts));
        for (requirement, source) in sources {
            let predicted = requirement_conds(tables, main, requirement);
            calibration.count(Rule::Entrance, kind, source, judge(predicted, first));
        }

        for step in rest {
            if let Ok(conds) = next_shown_step_conds(tables, step.id) {
                let outcome = judge(Ok(conds), step);
                calibration.count(Rule::NextShownStep, kind, FactSource::Order, outcome);
            }
        }
    }

    calibration
}

fn sources(facts: &MainFacts) -> Vec<(&Requirement, FactSource)> {
    let wiki = facts.wiki.as_ref().map(|wiki| (wiki, FactSource::Wiki));
    let client = facts
        .client
        .as_ref()
        .map(|client| (client, FactSource::Client));

    wiki.into_iter().chain(client).collect()
}

fn judge(predicted: Result<Vec<Cond>, Skip>, row: &SubQuestRow) -> Outcome {
    let (Ok(conds), Some(accept)) = (predicted, &row.accept) else {
        return Outcome::Skipped;
    };

    if row_conds(accept) == Some(conds.into_iter().collect()) {
        Outcome::Exact
    } else {
        Outcome::Wrong
    }
}

/// The row's conds as a set, `None` when its comb makes them alternatives.
fn row_conds(accept: &AcceptData) -> Option<BTreeSet<Cond>> {
    let all_required = matches!(accept.cond_comb, LogicType::None | LogicType::And);
    if !all_required && accept.conds.len() > 1 {
        return None;
    }

    accept
        .conds
        .iter()
        .map(|cond| {
            let mut params = cond.params.clone();
            while params.last() == Some(&0) {
                params.pop();
            }
            cond.kind.known().map(|kind| Cond { kind, params })
        })
        .collect()
}

/// Rows for steps with no accept row, from the rules `calibration` trusts for their main's kind.
pub fn infer(
    tables: &QuestTables,
    facts: &TextFacts,
    method: Method,
    calibration: &Calibration,
) -> Vec<InferredRow> {
    let by_main = by_main(facts);
    let mut rows = Vec::new();

    for main in tables.mains.iter() {
        let kind = main_kind(tables, main.id);
        let steps = steps_in_order(tables, main.id);
        for (at, step) in steps.iter().enumerate() {
            if step.accept.is_some() {
                continue;
            }

            let row = if at == 0 {
                by_main
                    .get(&main.id)
                    .and_then(|facts| entrance_row(tables, facts, method, calibration, kind))
            } else {
                next_shown_step_conds(tables, step.id)
                    .ok()
                    .map(|conds| (Rule::NextShownStep, FactSource::Order, conds))
            };
            let Some((rule, source, conds)) = row else {
                continue;
            };
            if calibration.trusted(rule, kind, source) {
                rows.push(InferredRow {
                    quest: step.id,
                    main: main.id,
                    rule,
                    source,
                    conds,
                });
            }
        }
    }

    rows
}

fn by_main(facts: &TextFacts) -> BTreeMap<MainQuestId, &MainFacts> {
    facts.mains.iter().map(|main| (main.main, main)).collect()
}

/// A trusted complete wiki requirement, else the client's unless the wiki says it is incomplete.
fn entrance_row(
    tables: &QuestTables,
    facts: &MainFacts,
    method: Method,
    calibration: &Calibration,
    kind: MainKind,
) -> Option<(Rule, FactSource, Vec<Cond>)> {
    let trusted = |source| calibration.trusted(Rule::Entrance, kind, source);
    let wiki = facts
        .wiki
        .as_ref()
        .filter(|_| method == Method::TextAndWiki);
    if let Some(wiki) = wiki {
        if wiki.incomplete {
            return None;
        }
        if trusted(FactSource::Wiki) {
            let conds = requirement_conds(tables, facts.main, wiki).ok()?;
            return Some((Rule::Entrance, FactSource::Wiki, conds));
        }
    }

    let client = facts
        .client
        .as_ref()
        .filter(|_| trusted(FactSource::Client))?;
    let conds = requirement_conds(tables, facts.main, client).ok()?;

    Some((Rule::Entrance, FactSource::Client, conds))
}

/// `{"subId": 401201, "acceptCond": [{"param":[400501,3],...}], "source": "Inferred"}`.
pub fn render_row(row: &InferredRow) -> String {
    let conds: Vec<String> = row
        .conds
        .iter()
        .map(|cond| {
            let params: Vec<String> = cond.params.iter().map(i64::to_string).collect();
            format!(
                r#"{{"param":[{}],"param_str":"","type":"{}"}}"#,
                params.join(","),
                cond.kind.excel_name()
            )
        })
        .collect();

    format!(
        r#"{{"subId": {}, "acceptCond": [{}], "source": "Inferred"}}"#,
        row.quest.0,
        conds.join(",")
    )
}

fn finished(quest: QuestId) -> Cond {
    Cond {
        kind: QuestCondType::StateEqual,
        params: vec![quest.0.into(), QuestState::Finished.code().into()],
    }
}

/// A main's steps by `order`, then id.
fn steps_in_order(tables: &QuestTables, main: MainQuestId) -> Vec<&SubQuestRow> {
    let mut steps: Vec<&SubQuestRow> = tables
        .subs_of(main)
        .iter()
        .filter_map(|quest| tables.subs.get(*quest))
        .collect();
    steps.sort_by_key(|sub| (sub.order, sub.id));

    steps
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        CoopTables, MainCoopRow, MainQuestRow, OverlaySource, QuestCond, Table, TypeName,
    };

    use super::*;

    const LEVEL: QuestCondType = QuestCondType::PlayerLevelEqualGreater;
    const STATE: QuestCondType = QuestCondType::StateEqual;

    fn finished(quest: u32) -> Cond {
        Cond {
            kind: STATE,
            params: vec![quest.into(), QuestState::Finished.code().into()],
        }
    }

    fn rank(level: u32) -> Cond {
        Cond {
            kind: LEVEL,
            params: vec![level.into()],
        }
    }

    fn row_cond(cond: &Cond) -> QuestCond {
        QuestCond {
            kind: TypeName::Known(cond.kind),
            params: cond.params.clone(),
            ..QuestCond::default()
        }
    }

    /// A step of main `id / 100`, its order the last two digits, shown unless `hidden`.
    fn step(id: u32, accept: Option<&[Cond]>) -> SubQuestRow {
        SubQuestRow {
            id: QuestId(id),
            main: MainQuestId(id / 100),
            order: id % 100,
            accept: accept.map(|conds| AcceptData {
                cond_comb: LogicType::None,
                conds: conds.iter().map(row_cond).collect(),
                begin_exec: Vec::new(),
                source: OverlaySource::Official,
            }),
            ..SubQuestRow::default()
        }
    }

    fn hidden(row: SubQuestRow) -> SubQuestRow {
        SubQuestRow {
            show_type: QuestShowType::Hidden,
            ..row
        }
    }

    fn ending(row: SubQuestRow) -> SubQuestRow {
        SubQuestRow {
            finish_parent: true,
            ..row
        }
    }

    fn main_row(id: u32, kind: MainQuestType) -> MainQuestRow {
        MainQuestRow {
            id: MainQuestId(id),
            kind,
            series: id,
            ..MainQuestRow::default()
        }
    }

    fn tables(mains: Vec<MainQuestRow>, subs: Vec<SubQuestRow>) -> QuestTables {
        QuestTables::new(
            Table::from_rows("mains", mains).unwrap(),
            Table::from_rows("subs", subs).unwrap(),
            Table::default(),
            Table::default(),
        )
    }

    fn after(mains: &[u32]) -> Requirement {
        Requirement {
            after: mains.iter().copied().map(MainQuestId).collect(),
            ..Requirement::default()
        }
    }

    fn facts(main: u32, client: Option<Requirement>, wiki: Option<Requirement>) -> MainFacts {
        MainFacts {
            main: MainQuestId(main),
            client,
            wiki,
        }
    }

    /// Archon 101 ends on 10102, 102 on 10202 or 10203; 103 has no rows yet.
    fn chain() -> QuestTables {
        let mains = [101, 102, 103]
            .map(|id| main_row(id, MainQuestType::Archon))
            .to_vec();
        let subs = vec![
            step(10101, Some(&[])),
            ending(step(10102, Some(&[finished(10101)]))),
            step(10201, Some(&[finished(10102)])),
            ending(step(10202, Some(&[finished(10201)]))),
            ending(step(10203, Some(&[finished(10201)]))),
            step(10301, None),
            step(10302, None),
            hidden(step(10303, None)),
            step(10304, None),
        ];
        tables(mains, subs)
    }

    #[test]
    fn an_entrance_waits_on_each_named_main_s_single_ending() {
        let found = entrance_conds(
            &chain(),
            &facts(103, Some(after(&[101])), None),
            Method::TextOnly,
        );

        assert_eq!(found, Ok((vec![finished(10102)], FactSource::Client)));
    }

    #[test]
    fn an_entrance_also_waits_on_the_named_adventure_rank() {
        let wiki = Requirement {
            adventure_rank: Some(35),
            ..after(&[101])
        };

        let found = entrance_conds(&chain(), &facts(103, None, Some(wiki)), Method::TextAndWiki);

        assert_eq!(
            found,
            Ok((vec![finished(10102), rank(35)], FactSource::Wiki))
        );
    }

    #[test]
    fn a_named_main_with_two_endings_settles_nothing() {
        let found = entrance_conds(
            &chain(),
            &facts(103, Some(after(&[102])), None),
            Method::TextOnly,
        );

        assert_eq!(found, Err(Skip::NoSingleEnding(MainQuestId(102))));
    }

    #[test]
    fn a_named_main_the_pack_lacks_or_the_main_itself_settles_nothing() {
        let tables = chain();

        let missing = entrance_conds(
            &tables,
            &facts(103, Some(after(&[999])), None),
            Method::TextOnly,
        );
        let itself = entrance_conds(
            &tables,
            &facts(103, Some(after(&[103])), None),
            Method::TextOnly,
        );

        assert_eq!(missing, Err(Skip::UnknownMain(MainQuestId(999))));
        assert_eq!(itself, Err(Skip::UnknownMain(MainQuestId(103))));
    }

    #[test]
    fn text_and_wiki_takes_a_complete_wiki_requirement_over_the_client_link() {
        let main = facts(103, Some(after(&[102])), Some(after(&[101])));

        let found = entrance_conds(&chain(), &main, Method::TextAndWiki);

        assert_eq!(found, Ok((vec![finished(10102)], FactSource::Wiki)));
    }

    #[test]
    fn an_incomplete_wiki_requirement_settles_nothing_even_with_a_client_link() {
        let wiki = Requirement {
            incomplete: true,
            ..Requirement::default()
        };
        let main = facts(103, Some(after(&[101])), Some(wiki));

        let with_wiki = entrance_conds(&chain(), &main, Method::TextAndWiki);
        let text_only = entrance_conds(&chain(), &main, Method::TextOnly);

        assert_eq!(with_wiki, Err(Skip::Incomplete));
        assert_eq!(text_only, Ok((vec![finished(10102)], FactSource::Client)));
    }

    #[test]
    fn no_facts_settle_nothing() {
        let found = entrance_conds(&chain(), &facts(103, None, None), Method::TextAndWiki);

        assert_eq!(found, Err(Skip::NoFacts));
    }

    #[test]
    fn a_named_step_counts_the_shown_steps_of_its_main() {
        let step_of = |step| Requirement {
            after_steps: vec![StepRequirement {
                main: MainQuestId(103),
                step,
            }],
            ..Requirement::default()
        };
        let tables = chain();

        let third = entrance_conds(
            &tables,
            &facts(101, None, Some(step_of(3))),
            Method::TextAndWiki,
        );
        let fourth = entrance_conds(
            &tables,
            &facts(101, None, Some(step_of(4))),
            Method::TextAndWiki,
        );

        assert_eq!(third, Ok((vec![finished(10304)], FactSource::Wiki)));
        assert_eq!(
            fourth,
            Err(Skip::UnknownStep(StepRequirement {
                main: MainQuestId(103),
                step: 4
            }))
        );
    }

    #[test]
    fn a_shown_step_after_a_shown_step_waits_on_it_and_no_other_does() {
        let tables = chain();

        let shown = next_shown_step_conds(&tables, QuestId(10302));
        let first = next_shown_step_conds(&tables, QuestId(10301));
        let hidden = next_shown_step_conds(&tables, QuestId(10303));
        let after_hidden = next_shown_step_conds(&tables, QuestId(10304));

        assert_eq!(shown, Ok(vec![finished(10301)]));
        assert_eq!(first, Err(Skip::NotAfterShownStep));
        assert_eq!(hidden, Err(Skip::NotAfterShownStep));
        assert_eq!(after_hidden, Err(Skip::NotAfterShownStep));
    }

    #[test]
    fn hangout_mains_are_told_from_story_mains_by_their_coop_series() {
        let mut tables = tables(
            vec![
                main_row(190, MainQuestType::Legend),
                main_row(191, MainQuestType::Legend),
                main_row(201, MainQuestType::Impression),
            ],
            Vec::new(),
        );
        let coop = MainCoopRow {
            id: 190,
            main_quest_series: 190,
        };
        tables.coop = CoopTables {
            mains: Table::from_rows("coop", vec![coop]).unwrap(),
            ..CoopTables::default()
        };

        assert_eq!(main_kind(&tables, MainQuestId(190)), MainKind::Hangout);
        assert_eq!(main_kind(&tables, MainQuestId(191)), MainKind::Story);
        assert_eq!(main_kind(&tables, MainQuestId(201)), MainKind::Commission);
    }

    #[test]
    fn calibration_counts_each_source_apart_and_a_match_only_on_the_official_conds() {
        let mains = (301..=304)
            .map(|id| main_row(id, MainQuestType::Archon))
            .collect();
        let subs = vec![
            ending(step(30101, Some(&[]))),
            step(30201, Some(&[finished(30101)])),
            ending(step(30202, Some(&[finished(30201)]))),
            step(30301, Some(&[finished(30202), rank(30)])),
            step(30401, Some(&[finished(30202)])),
        ];
        let tables = tables(mains, subs);
        let text = TextFacts {
            calibration_mains: [301, 302, 303, 304].map(MainQuestId).to_vec(),
            mains: vec![
                facts(302, Some(after(&[301])), Some(after(&[301]))),
                facts(303, None, Some(after(&[302]))),
                facts(304, Some(after(&[303])), None),
            ],
        };

        let calibration = calibrate(&tables, &text);

        let tally = |exact, wrong, skipped| Tally {
            exact,
            wrong,
            skipped,
        };
        let cell = |rule, source| calibration.cells[&(rule, MainKind::Archon, source)];
        assert_eq!(cell(Rule::Entrance, FactSource::Client), tally(1, 0, 1));
        assert_eq!(cell(Rule::Entrance, FactSource::Wiki), tally(1, 1, 0));
        assert_eq!(cell(Rule::NextShownStep, FactSource::Order), tally(1, 0, 0));
        assert_eq!(calibration.cells.len(), 3);
    }

    #[test]
    fn a_rule_is_trusted_from_85_percent_over_20_cases() {
        let tally = |exact, wrong| Tally {
            exact,
            wrong,
            skipped: 0,
        };

        assert!(tally(17, 3).trusted());
        assert!(!tally(16, 4).trusted());
        assert!(!tally(19, 0).trusted());
    }

    #[test]
    fn infer_writes_rows_only_for_rowless_steps_of_trusted_rules_kinds_and_sources() {
        let tables = chain();
        let text = TextFacts {
            calibration_mains: Vec::new(),
            mains: vec![facts(103, Some(after(&[101])), None)],
        };
        let trusted = Tally {
            exact: 20,
            wrong: 0,
            skipped: 0,
        };
        let calibration = |cells: &[(Rule, MainKind, FactSource)]| Calibration {
            cells: cells.iter().map(|&cell| (cell, trusted)).collect(),
        };
        let client = (Rule::Entrance, MainKind::Archon, FactSource::Client);
        let wiki = (Rule::Entrance, MainKind::Archon, FactSource::Wiki);
        let next = (Rule::NextShownStep, MainKind::Archon, FactSource::Order);
        let next_world = (Rule::NextShownStep, MainKind::World, FactSource::Order);

        let wiki_only = infer(&tables, &text, Method::TextOnly, &calibration(&[wiki]));
        let first = infer(&tables, &text, Method::TextOnly, &calibration(&[client]));
        let all = infer(
            &tables,
            &text,
            Method::TextOnly,
            &calibration(&[client, next, next_world]),
        );

        let entrance = InferredRow {
            quest: QuestId(10301),
            main: MainQuestId(103),
            rule: Rule::Entrance,
            source: FactSource::Client,
            conds: vec![finished(10102)],
        };
        let next = InferredRow {
            quest: QuestId(10302),
            main: MainQuestId(103),
            rule: Rule::NextShownStep,
            source: FactSource::Order,
            conds: vec![finished(10301)],
        };
        assert!(wiki_only.is_empty());
        assert_eq!(first, vec![entrance.clone()]);
        assert_eq!(all, vec![entrance, next]);
    }

    #[test]
    fn text_and_wiki_falls_back_to_the_client_only_past_a_complete_untrusted_wiki() {
        let tables = chain();
        let incomplete = Requirement {
            incomplete: true,
            ..Requirement::default()
        };
        let text = |wiki| TextFacts {
            calibration_mains: Vec::new(),
            mains: vec![facts(103, Some(after(&[101])), Some(wiki))],
        };
        let trusted = Tally {
            exact: 20,
            wrong: 0,
            skipped: 0,
        };
        let client_only = Calibration {
            cells: BTreeMap::from([(
                (Rule::Entrance, MainKind::Archon, FactSource::Client),
                trusted,
            )]),
        };
        let quests = |rows: Vec<InferredRow>| {
            rows.iter()
                .map(|row| (row.quest, row.source))
                .collect::<Vec<_>>()
        };

        let past_complete = infer(
            &tables,
            &text(after(&[102])),
            Method::TextAndWiki,
            &client_only,
        );
        let past_incomplete = infer(
            &tables,
            &text(incomplete),
            Method::TextAndWiki,
            &client_only,
        );

        assert_eq!(
            quests(past_complete),
            [(QuestId(10301), FactSource::Client)]
        );
        assert!(past_incomplete.is_empty());
    }

    #[test]
    fn rows_render_as_overlay_lines_with_two_param_state_conds() {
        let row = InferredRow {
            quest: QuestId(10301),
            main: MainQuestId(103),
            rule: Rule::Entrance,
            source: FactSource::Wiki,
            conds: vec![finished(10102), rank(35)],
        };

        assert_eq!(
            render_row(&row),
            r#"{"subId": 10301, "acceptCond": [{"param":[10102,3],"param_str":"","type":"QUEST_COND_STATE_EQUAL"},{"param":[35],"param_str":"","type":"QUEST_COND_PLAYER_LEVEL_EQUAL_GREATER"}], "source": "Inferred"}"#
        );
    }
}
