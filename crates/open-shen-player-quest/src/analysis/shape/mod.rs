//! The accept rows' shape: where they contradict the client data.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use open_shen_resources::{
    LogicType, OverlaySource, QuestCond, QuestCondType, QuestContent, QuestContentType,
    QuestExecType, QuestShowType, QuestTables, SubQuestRow, TalkRow,
};
use open_shen_types::{MainQuestId, QuestId, TalkId};

use crate::state::QuestState;

pub mod accept_text;
mod begin;

use begin::{BeginConds, feeding_pairs};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ShapeKind {
    LateCounter,
    TalkGate,
    ParallelTalk,
    StateDeadlock,
    StateNeverHolds,
    FailAtAccept,
    BranchTalk,
    UnreachableFinishParent,
    LateWatcher,
    LostFail,
    SerializedSubIdSet,
    HiddenWorldStep,
    FailPastRowless,
    FailOnCoAccepted,
    DialogBranchAnd,
    VarBranchAnd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strength {
    /// Client data settles it offline.
    Derived,
    /// Picks a server-only data target or backs a rule, but never settles a row alone.
    Hint,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ShapeFinding {
    pub main: MainQuestId,
    pub quest: QuestId,
    pub kind: ShapeKind,
    /// The step the rules co-accept `quest` with.
    pub anchor: Option<QuestId>,
    /// `quest` can never finish and a `finishParent` step waits on it.
    pub blocking: bool,
}

impl ShapeKind {
    pub const ALL: [Self; 16] = [
        Self::LateCounter,
        Self::TalkGate,
        Self::ParallelTalk,
        Self::StateDeadlock,
        Self::StateNeverHolds,
        Self::FailAtAccept,
        Self::BranchTalk,
        Self::UnreachableFinishParent,
        Self::LateWatcher,
        Self::LostFail,
        Self::SerializedSubIdSet,
        Self::HiddenWorldStep,
        Self::FailPastRowless,
        Self::FailOnCoAccepted,
        Self::DialogBranchAnd,
        Self::VarBranchAnd,
    ];

    pub fn strength(self) -> Strength {
        match self {
            Self::ParallelTalk
            | Self::LateWatcher
            | Self::LostFail
            | Self::SerializedSubIdSet
            | Self::HiddenWorldStep => Strength::Hint,
            _ => Strength::Derived,
        }
    }
}

/// Steps finished before `quest` is accepted, followed within its main.
///
/// `None` without a row.
pub fn finished_before(tables: &QuestTables, quest: QuestId) -> Option<BTreeSet<QuestId>> {
    let main = tables.subs.get(quest)?.main;
    Before::new(tables, main).of(quest)
}

/// Every finding over every main, sorted by main, then step.
pub fn shape(tables: &QuestTables) -> Vec<ShapeFinding> {
    let mut found = Vec::new();
    for main in tables.mains.iter() {
        found.extend(MainShape::new(tables, main.id).findings());
    }

    found.sort();
    found.dedup();

    found
}

/// A count line, then `main 1014 step 101407: TalkGate (Derived, blocking), anchor 101404`.
pub fn render_text(findings: &[ShapeFinding], out: &mut String) {
    let mains: BTreeSet<MainQuestId> = findings.iter().map(|finding| finding.main).collect();
    let derived = findings
        .iter()
        .filter(|finding| finding.kind.strength() == Strength::Derived)
        .count();
    let blocking = findings.iter().filter(|finding| finding.blocking).count();
    let _ = writeln!(
        out,
        "{} findings in {} main quests, {derived} derived, {blocking} blocking",
        findings.len(),
        mains.len()
    );

    for finding in findings {
        let ShapeFinding { main, quest, kind, .. } = finding;
        let blocking = if finding.blocking { ", blocking" } else { "" };
        let _ = write!(
            out,
            "main {main} step {quest}: {kind:?} ({:?}{blocking})",
            kind.strength()
        );
        if let Some(anchor) = finding.anchor {
            let _ = write!(out, ", anchor {anchor}");
        }

        out.push('\n');
    }
}

/// `[{"main": 1014, "quest": 101407, "kind": "TalkGate", "strength": "Derived", ...}]`.
pub fn render_json(findings: &[ShapeFinding]) -> String {
    let rows: Vec<serde_json::Value> = findings
        .iter()
        .map(|finding| {
            serde_json::json!({
                "main": finding.main.0,
                "quest": finding.quest.0,
                "kind": format!("{:?}", finding.kind),
                "strength": format!("{:?}", finding.kind.strength()),
                "anchor": finding.anchor.map(|anchor| anchor.0),
                "blocking": finding.blocking,
            })
        })
        .collect();

    serde_json::Value::from(rows).to_string()
}

/// `finished_before` memoized over one main.
///
/// A cycle stops where it closes.
struct Before<'a> {
    tables: &'a QuestTables,
    main: MainQuestId,
    done: BTreeMap<QuestId, BTreeSet<QuestId>>,
    visiting: BTreeSet<QuestId>,
}

impl<'a> Before<'a> {
    fn new(tables: &'a QuestTables, main: MainQuestId) -> Self {
        Self {
            tables,
            main,
            done: BTreeMap::new(),
            visiting: BTreeSet::new(),
        }
    }

    fn of(&mut self, quest: QuestId) -> Option<BTreeSet<QuestId>> {
        let accept = self.tables.subs.get(quest)?.accept.as_ref()?;
        if let Some(done) = self.done.get(&quest) {
            return Some(done.clone());
        }

        if !self.visiting.insert(quest) {
            return Some(BTreeSet::new());
        }

        let sets = accept.conds.iter().map(|cond| self.cond(cond)).collect();
        let before = combine(accept.cond_comb, sets);
        self.visiting.remove(&quest);
        self.done.insert(quest, before.clone());

        Some(before)
    }

    fn cond(&mut self, cond: &QuestCond) -> BTreeSet<QuestId> {
        let Some(step) = finished_step(cond) else {
            return BTreeSet::new();
        };

        let mut set = BTreeSet::from([step]);
        let in_main = self
            .tables
            .subs
            .get(step)
            .is_some_and(|row| row.main == self.main);
        if in_main && let Some(before) = self.of(step) {
            set.extend(before);
        }

        set
    }
}

/// `QUEST_COND_STATE_EQUAL [x, 3]`: the step it needs finished.
fn finished_step(cond: &QuestCond) -> Option<QuestId> {
    let [quest, state, ..] = cond.params[..] else {
        return None;
    };

    let finished = i64::from(QuestState::Finished.code());
    if cond.kind.known() != Some(QuestCondType::StateEqual) || state != finished {
        return None;
    }

    u32::try_from(quest).ok().map(QuestId)
}

/// What every way of meeting `comb` needs: `LogicType::eval` with `&&` as union, `||` as overlap.
fn combine(comb: LogicType, sets: Vec<BTreeSet<QuestId>>) -> BTreeSet<QuestId> {
    let len = sets.len();
    match comb {
        LogicType::Or => common(&sets),
        LogicType::AAndEtcOr if len > 1 => &sets[0] | &common(&sets[1..]),
        LogicType::AAndBAndEtcOr if len > 2 => &union(&sets[..2]) | &common(&sets[2..]),
        LogicType::AOrEtcAnd if len > 1 => &sets[0] & &union(&sets[1..]),
        LogicType::AOrBOrEtcAnd if len > 2 => &common(&sets[..2]) & &union(&sets[2..]),
        LogicType::AOrBOrEtcAnd => common(&sets),
        LogicType::AAndBOrEtcAnd if len > 2 => &union(&sets[..2]) & &union(&sets[2..]),
        _ => union(&sets),
    }
}

fn union(sets: &[BTreeSet<QuestId>]) -> BTreeSet<QuestId> {
    sets.iter().flatten().copied().collect()
}

fn common(sets: &[BTreeSet<QuestId>]) -> BTreeSet<QuestId> {
    let Some((first, rest)) = sets.split_first() else {
        return BTreeSet::new();
    };

    let mut common = first.clone();
    for set in rest {
        common.retain(|quest| set.contains(quest));
    }

    common
}

/// Which contents of a step's list are met.
///
/// The rest are taken as met.
enum Met {
    AllBut(usize),
    Only(usize),
}

/// Nobody can finish this step, so the rows park whatever must never start behind it.
const NEVER_FINISHED: QuestId = QuestId(99902);

/// One main's steps in data order, with what each needs finished first.
struct MainShape<'a> {
    tables: &'a QuestTables,
    main: MainQuestId,
    steps: &'a [QuestId],
    before: BTreeMap<QuestId, BTreeSet<QuestId>>,
}

impl<'a> MainShape<'a> {
    fn new(tables: &'a QuestTables, main: MainQuestId) -> Self {
        let steps = tables.subs_of(main);
        let mut memo = Before::new(tables, main);
        let mut before = BTreeMap::new();
        for &step in steps {
            if let Some(set) = memo.of(step) {
                before.insert(step, set);
            }
        }

        Self { tables, main, steps, before }
    }

    fn findings(&self) -> Vec<ShapeFinding> {
        let mut found = self.late_counters();
        found.extend(self.talk_gates());
        found.extend(self.parallel_talks());
        found.extend(self.state_contents());
        found.extend(self.branch_talks());
        found.extend(self.unreachable_finish_parents());
        found.extend(self.serialized_sub_id_sets());
        found.extend(self.hidden_world_steps());
        found.extend(self.fails_past_rowless());
        found.extend(self.dialog_branches());
        found.extend(self.var_branches());
        let co_accepted = self.fails_on_co_accepted(&found);
        found.extend(co_accepted);
        found.retain(|finding| !self.ordered(NEVER_FINISHED, finding.quest));

        found
    }

    fn row(&self, step: QuestId) -> Option<&'a SubQuestRow> {
        self.tables.subs.get(step)
    }

    /// The rows finish `first` before they accept `then`.
    fn ordered(&self, first: QuestId, then: QuestId) -> bool {
        self.before
            .get(&then)
            .is_some_and(|set| set.contains(&first))
    }

    /// `step` is, or comes before, one of the main's `finishParent` steps.
    fn on_finish_path(&self, step: QuestId) -> bool {
        let mut ends = self.steps.iter().copied();
        ends.any(|end| {
            let ends_parent = self.row(end).is_some_and(|row| row.finish_parent);
            ends_parent && (end == step || self.ordered(step, end))
        })
    }

    /// `step` can never finish once its finish content at `index` never holds.
    fn blocked_by(&self, row: &SubQuestRow, index: usize) -> bool {
        let finishes = holds(
            row.finish_cond_comb,
            row.finish_cond.len(),
            Met::AllBut(index),
        );
        !finishes && self.on_finish_path(row.id)
    }

    /// The fail content at `index` alone fails `row`, and the main's end waits on it.
    fn failed_by(&self, row: &SubQuestRow, index: usize) -> bool {
        let fails = holds(row.fail_cond_comb, row.fail_cond.len(), Met::Only(index));
        fails && self.on_finish_path(row.id)
    }

    fn finding(&self, quest: QuestId, kind: ShapeKind, anchor: Option<QuestId>) -> ShapeFinding {
        ShapeFinding {
            main: self.main,
            quest,
            kind,
            anchor,
            blocking: false,
        }
    }

    /// A counter accepted only after a producer of its progress has finished.
    fn late_counters(&self) -> Vec<ShapeFinding> {
        let mut found = Vec::new();
        for &consumer in self.steps {
            let Some(row) = self.row(consumer) else {
                continue;
            };

            for (index, content) in row.finish_cond.iter().enumerate() {
                if let Some(late) = self.late_counter(row, content) {
                    let blocking = late.blocking && self.blocked_by(row, index);
                    found.push(ShapeFinding { blocking, ..late });
                }
            }

            for content in &row.fail_cond {
                found.extend(self.late_counter(row, content));
            }
        }

        found
    }

    /// `blocking` here only says the count is out of reach.
    fn late_counter(&self, row: &SubQuestRow, content: &QuestContent) -> Option<ShapeFinding> {
        if content.kind.known() != Some(QuestContentType::AddQuestProgress) {
            return None;
        }

        let progress = *content.params.first()?;
        let producers = self.producers(progress, row.id);
        if !producers
            .iter()
            .any(|producer| self.ordered(producer.step, row.id))
        {
            return None;
        }

        let in_time: i64 = producers
            .iter()
            .filter(|producer| !self.ordered(producer.step, row.id))
            .map(|producer| producer.amount)
            .sum();
        let earliest = producers
            .iter()
            .map(|producer| producer.step)
            .find(|&step| !producers.iter().any(|other| self.ordered(other.step, step)));
        let mut late = self.finding(row.id, ShapeKind::LateCounter, earliest);
        late.blocking = in_time < i64::from(content.target());

        Some(late)
    }

    /// Steps of this main whose begin, finish or fail execs add to `progress`, in data order.
    fn producers(&self, progress: i64, consumer: QuestId) -> Vec<Producer> {
        let mut producers = Vec::new();
        for &step in self.steps.iter().filter(|&&step| step != consumer) {
            let Some(row) = self.row(step) else {
                continue;
            };

            let begin = row.accept.iter().flat_map(|accept| &accept.begin_exec);
            let execs = begin.chain(&row.finish_exec).chain(&row.fail_exec);

            for exec in execs {
                let adds = exec.kind.known() == Some(QuestExecType::AddQuestProgress);
                let param = |index: usize| exec.params.get(index)?.parse::<i64>().ok();

                if adds && param(0) == Some(progress) {
                    let amount = param(1).unwrap_or(1);
                    producers.push(Producer { step, amount });
                }
            }
        }

        producers
    }

    /// A step finished by a talk the client offers only at certain points in the chain.
    ///
    /// While a step the rows finish first runs, or once one they accept after it has finished.
    fn talk_gates(&self) -> Vec<ShapeFinding> {
        let mut found = Vec::new();
        for &step in self.steps {
            let Some(row) = self.row(step) else {
                continue;
            };

            for (index, content) in row.finish_cond.iter().enumerate() {
                for anchor in self.talk_gate(step, content) {
                    let mut gate = self.finding(step, ShapeKind::TalkGate, anchor);
                    gate.blocking = self.blocked_by(row, index);
                    found.push(gate);
                }
            }
        }

        found
    }

    /// The gates of one content: `Some(a)` for a step needed live, `None` for one needed finished.
    fn talk_gate(&self, step: QuestId, content: &QuestContent) -> Vec<Option<QuestId>> {
        let Some(talk) = self.talk_of(content) else {
            return Vec::new();
        };

        if talk.begin_cond_comb == LogicType::Or {
            return Vec::new();
        }

        let mut gates = Vec::new();
        for cond in &talk.begin_cond {
            let Some((needed, state)) =
                state_cond(cond.kind.known(), cond.number(0), cond.number(1))
            else {
                continue;
            };

            if needed == step {
                continue;
            }

            if state == QuestState::Unfinished && self.ordered(needed, step) {
                gates.push(Some(needed));
            }

            if state == QuestState::Finished && self.ordered(step, needed) {
                gates.push(None);
            }
        }

        gates
    }

    fn talk_of(&self, content: &QuestContent) -> Option<&'a TalkRow> {
        if content.kind.known() != Some(QuestContentType::CompleteTalk) {
            return None;
        }
        let talk = u32::try_from(*content.params.first()?).ok()?;

        self.tables.talk.talks.get(TalkId(talk))
    }

    /// D2b: steps an `LOGIC_OR` talk of this main offers on together, which the rows serialize.
    fn parallel_talks(&self) -> Vec<ShapeFinding> {
        let mut found = Vec::new();
        for &talk in self.tables.talk.talks_of(self.main) {
            let Some(row) = self.tables.talk.talks.get(talk) else {
                continue;
            };

            if row.begin_cond_comb != LogicType::Or {
                continue;
            }

            let live: BTreeSet<QuestId> = row
                .begin_cond
                .iter()
                .filter_map(|cond| state_cond(cond.kind.known(), cond.number(0), cond.number(1)))
                .filter(|&(_, state)| state == QuestState::Unfinished)
                .map(|(step, _)| step)
                .collect();
            found.extend(self.serialized(&live, ShapeKind::ParallelTalk));
        }

        found
    }

    /// Members of `group` the rows order after another member, anchored on its first by order.
    fn serialized(&self, group: &BTreeSet<QuestId>, kind: ShapeKind) -> Vec<ShapeFinding> {
        let members: Vec<QuestId> = self
            .steps
            .iter()
            .copied()
            .filter(|step| group.contains(step))
            .collect();
        let Some(&first) = members.first() else {
            return Vec::new();
        };

        members
            .iter()
            .filter(|&&member| members.iter().any(|&other| self.ordered(other, member)))
            .map(|&member| self.finding(member, kind, Some(first)))
            .collect()
    }

    /// `QUEST_CONTENT_QUEST_STATE_EQUAL` that the rows make impossible or immediate.
    fn state_contents(&self) -> Vec<ShapeFinding> {
        let mut found = Vec::new();
        for &step in self.steps {
            let Some(row) = self.row(step) else {
                continue;
            };

            for (index, content) in row.finish_cond.iter().enumerate() {
                if let Some(finding) = self.state_finish(row, content) {
                    let blocking =
                        finding.kind.strength() == Strength::Derived && self.blocked_by(row, index);
                    found.push(ShapeFinding { blocking, ..finding });
                }
            }

            for (index, content) in row.fail_cond.iter().enumerate() {
                if let Some(finding) = self.state_fail(row, content) {
                    let blocking =
                        finding.kind == ShapeKind::FailAtAccept && self.failed_by(row, index);
                    found.push(ShapeFinding { blocking, ..finding });
                }
            }
        }

        found
    }

    fn state_finish(&self, row: &SubQuestRow, content: &QuestContent) -> Option<ShapeFinding> {
        let (watched, state) = self.watched(content)?;
        let kind = match state {
            QuestState::Unfinished | QuestState::Finished if self.ordered(row.id, watched) => {
                ShapeKind::StateDeadlock
            }
            QuestState::Unfinished if self.ordered(watched, row.id) => ShapeKind::StateNeverHolds,
            QuestState::Finished if self.ordered(watched, row.id) => ShapeKind::LateWatcher,
            _ => return None,
        };

        Some(self.finding(row.id, kind, Some(watched)))
    }

    fn state_fail(&self, row: &SubQuestRow, content: &QuestContent) -> Option<ShapeFinding> {
        let (watched, state) = self.watched(content)?;
        let kind = match state {
            QuestState::Finished if self.ordered(watched, row.id) => ShapeKind::FailAtAccept,
            QuestState::Unfinished | QuestState::Finished
                if self.ordered(watched, row.id) || self.ordered(row.id, watched) =>
            {
                ShapeKind::LostFail
            }
            _ => return None,
        };

        Some(self.finding(row.id, kind, Some(watched)))
    }

    /// The step of this main a state content watches, and the state it waits for.
    fn watched(&self, content: &QuestContent) -> Option<(QuestId, QuestState)> {
        let kind = match content.kind.known()? {
            QuestContentType::QuestStateEqual => QuestCondType::StateEqual,
            _ => return None,
        };
        let (watched, state) = state_cond(
            Some(kind),
            content.params.first().copied(),
            content.params.get(1).copied(),
        )?;
        let in_main = self.row(watched).is_some_and(|row| row.main == self.main);

        in_main.then_some((watched, state))
    }

    /// A step failed by the talk that finishes a sibling the rows order it against.
    fn branch_talks(&self) -> Vec<ShapeFinding> {
        let mut found = Vec::new();
        for &step in self.steps {
            let Some(row) = self.row(step) else {
                continue;
            };

            for content in &row.fail_cond {
                if content.kind.known() != Some(QuestContentType::CompleteTalk) {
                    continue;
                }

                for &sibling in self.steps.iter().filter(|&&sibling| sibling != step) {
                    let finishes = self
                        .row(sibling)
                        .is_some_and(|sibling| sibling.finish_cond.contains(content));
                    let ordered = self.ordered(step, sibling) || self.ordered(sibling, step);

                    if finishes && ordered {
                        found.push(self.finding(step, ShapeKind::BranchTalk, Some(sibling)));
                    }
                }
            }
        }

        found
    }

    /// `finishParent` steps the rows chain, so only the first can ever end the main.
    fn unreachable_finish_parents(&self) -> Vec<ShapeFinding> {
        let ends: BTreeSet<QuestId> = self
            .steps
            .iter()
            .copied()
            .filter(|&step| self.row(step).is_some_and(|row| row.finish_parent))
            .collect();

        self.serialized(&ends, ShapeKind::UnreachableFinishParent)
    }

    /// Steps sharing a `subIdSet` that the rows serialize.
    fn serialized_sub_id_sets(&self) -> Vec<ShapeFinding> {
        let mut sets: BTreeMap<u32, BTreeSet<QuestId>> = BTreeMap::new();
        for &step in self.steps {
            if let Some(row) = self.row(step).filter(|row| row.sub_id_set != 0) {
                sets.entry(row.sub_id_set).or_default().insert(step);
            }
        }

        let groups = sets.values();

        groups
            .flat_map(|group| self.serialized(group, ShapeKind::SerializedSubIdSet))
            .collect()
    }

    /// A hidden step finished by a world event, on a chain-shaped seed row.
    fn hidden_world_steps(&self) -> Vec<ShapeFinding> {
        let mut found = Vec::new();
        for (index, &step) in self.steps.iter().enumerate() {
            let Some(row) = self.row(step) else {
                continue;
            };

            let previous = index.checked_sub(1).map(|index| self.steps[index]);
            let hidden = row.show_type == QuestShowType::Hidden;
            let by_world = row.finish_cond.iter().any(is_world_event);

            if hidden && by_world && is_chain_shaped(row, previous) {
                found.push(self.finding(step, ShapeKind::HiddenWorldStep, None));
            }
        }

        found
    }

    /// A fail on the entrance finished, which a chain through a rowless step cannot order.
    fn fails_past_rowless(&self) -> Vec<ShapeFinding> {
        let Some((&entrance, rest)) = self.steps.split_first() else {
            return Vec::new();
        };

        let mut found = Vec::new();
        for &step in rest {
            let Some(row) = self.row(step) else {
                continue;
            };

            let Some(before) = self.before.get(&step) else {
                continue;
            };

            let passes_rowless = before.iter().any(|&quest| self.is_rowless(quest));
            if before.contains(&entrance) || !passes_rowless {
                continue;
            }

            for (index, content) in row.fail_cond.iter().enumerate() {
                if self.watched(content) == Some((entrance, QuestState::Finished)) {
                    let mut fails = self.finding(step, ShapeKind::FailPastRowless, Some(entrance));
                    fails.blocking = self.failed_by(row, index);
                    found.push(fails);
                }
            }
        }

        found
    }

    /// A step of this main with no accept row.
    fn is_rowless(&self, quest: QuestId) -> bool {
        self.row(quest)
            .is_some_and(|row| row.main == self.main && row.accept.is_none())
    }

    /// D10: a fail on a step live at this one's accept, co-accepted by the rows or by a rule.
    fn fails_on_co_accepted(&self, found: &[ShapeFinding]) -> Vec<ShapeFinding> {
        let mut fails = Vec::new();
        for &step in self.steps {
            let Some(row) = self.row(step) else {
                continue;
            };

            for (index, content) in row.fail_cond.iter().enumerate() {
                let Some((watched, QuestState::Unfinished)) = self.watched(content) else {
                    continue;
                };

                if watched != step && self.co_accepted(step, watched, found) {
                    let mut fail = self.finding(step, ShapeKind::FailOnCoAccepted, Some(watched));
                    fail.blocking = self.failed_by(row, index);
                    fails.push(fail);
                }
            }
        }

        fails
    }

    /// Equal accept conds and comb, or a derived finding in `found` anchors one on the other.
    fn co_accepted(&self, step: QuestId, other: QuestId, found: &[ShapeFinding]) -> bool {
        let accept = |quest| {
            let accept = self.row(quest)?.accept.as_ref()?;
            Some((accept.cond_comb, &accept.conds))
        };

        let same_rows = accept(step).is_some() && accept(step) == accept(other);
        let by_rule = found.iter().any(|finding| {
            let derived = finding.kind.strength() == Strength::Derived;
            let anchors = |quest, anchor| finding.quest == quest && finding.anchor == Some(anchor);

            derived && (anchors(step, other) || anchors(other, step))
        });

        same_rows || by_rule
    }

    /// D11: a finish or fail list of the talks one dialog branches into, read under AND.
    fn dialog_branches(&self) -> Vec<ShapeFinding> {
        let mut found = Vec::new();
        for &step in self.steps {
            let Some(row) = self.row(step).filter(|row| row.accept.is_some()) else {
                continue;
            };

            if self.is_dialog_branch_list(row.finish_cond_comb, &row.finish_cond) {
                let mut branches = self.finding(step, ShapeKind::DialogBranchAnd, None);
                branches.blocking = self.on_finish_path(step);
                found.push(branches);
            }

            if self.is_dialog_branch_list(row.fail_cond_comb, &row.fail_cond) {
                found.push(self.finding(step, ShapeKind::DialogBranchAnd, None));
            }
        }

        found
    }

    /// No comb over two or more talks, all `next_talks` of one talk, none running on into another.
    fn is_dialog_branch_list(&self, comb: LogicType, contents: &[QuestContent]) -> bool {
        if comb != LogicType::None || contents.len() < 2 {
            return false;
        }

        let talks: Option<Vec<TalkId>> = contents
            .iter()
            .map(|content| self.talk_of(content).map(|talk| talk.id))
            .collect();
        let Some(talks) = talks else {
            return false;
        };

        let talk_tables = &self.tables.talk;
        let shares_a_parent = talk_tables.led_from(talks[0]).iter().any(|&parent| {
            let row = talk_tables.talks.get(parent);
            row.is_some_and(|row| talks.iter().all(|talk| row.next_talks.contains(talk)))
        });

        shares_a_parent && !talks.iter().any(|&talk| self.runs_on_into(talk, &talks))
    }

    /// `talk`'s dialog can go on, through `next_talks`, into another talk of `talks`.
    fn runs_on_into(&self, talk: TalkId, talks: &[TalkId]) -> bool {
        let mut seen = BTreeSet::new();
        let mut queue = vec![talk];
        while let Some(current) = queue.pop() {
            let Some(row) = self.tables.talk.talks.get(current) else {
                continue;
            };

            for &next in &row.next_talks {
                if next != talk && talks.contains(&next) {
                    return true;
                }
                if seen.insert(next) {
                    queue.push(next);
                }
            }
        }

        false
    }

    /// D12: a finish or fail list of talks no var state lets any two of begin, read under AND.
    fn var_branches(&self) -> Vec<ShapeFinding> {
        let mut found = Vec::new();
        for &step in self.steps {
            let Some(row) = self.row(step).filter(|row| row.accept.is_some()) else {
                continue;
            };

            if self.is_var_branch_list(row.finish_cond_comb, &row.finish_cond) {
                let mut branches = self.finding(step, ShapeKind::VarBranchAnd, None);
                branches.blocking = self.on_finish_path(step);
                found.push(branches);
            }

            if self.is_var_branch_list(row.fail_cond_comb, &row.fail_cond) {
                found.push(self.finding(step, ShapeKind::VarBranchAnd, None));
            }
        }

        found
    }

    /// No comb over two or more talks no two of which can begin together, one pair chained at most.
    fn is_var_branch_list(&self, comb: LogicType, contents: &[QuestContent]) -> bool {
        if comb != LogicType::None || contents.len() < 2 {
            return false;
        }

        let talks: Option<Vec<&TalkRow>> = contents
            .iter()
            .map(|content| self.talk_of(content))
            .collect();
        let Some(talks) = talks else {
            return false;
        };

        let conds: Vec<BeginConds> = talks.iter().map(|talk| BeginConds::of(talk)).collect();
        for (index, first) in conds.iter().enumerate() {
            if conds[index + 1..]
                .iter()
                .any(|second| !first.never_together(second))
            {
                return false;
            }
        }

        feeding_pairs(&talks, &conds) <= 1
    }
}

struct Producer {
    step: QuestId,
    amount: i64,
}

/// `comb` over `count` contents with `met` and the rest as `Met` says.
fn holds(comb: LogicType, count: usize, met: Met) -> bool {
    let flags: Vec<bool> = (0..count)
        .map(|index| match met {
            Met::AllBut(skipped) => index != skipped,
            Met::Only(only) => index == only,
        })
        .collect();

    comb.eval(&flags)
}

/// A `STATE_EQUAL` on a step live or finished: the step and the state.
fn state_cond(
    kind: Option<QuestCondType>,
    quest: Option<i64>,
    state: Option<i64>,
) -> Option<(QuestId, QuestState)> {
    if kind != Some(QuestCondType::StateEqual) {
        return None;
    }

    let quest = QuestId(u32::try_from(quest?).ok()?);
    let state = QuestState::from_code(u32::try_from(state?).ok()?)?;

    matches!(state, QuestState::Unfinished | QuestState::Finished).then_some((quest, state))
}

fn is_world_event(content: &QuestContent) -> bool {
    const WORLD_EVENTS: [QuestContentType; 8] = [
        QuestContentType::LuaNotify,
        QuestContentType::GadgetStateChange,
        QuestContentType::TriggerFire,
        QuestContentType::EnterRoom,
        QuestContentType::LeaveScene,
        QuestContentType::LeaveSceneRange,
        QuestContentType::ClearGroupMonster,
        QuestContentType::InteractGadget,
    ];
    content
        .kind
        .known()
        .is_some_and(|kind| WORLD_EVENTS.contains(&kind))
}

/// A seed row waiting only on the step before it by order, finished.
fn is_chain_shaped(row: &SubQuestRow, previous: Option<QuestId>) -> bool {
    let Some(accept) = &row.accept else {
        return false;
    };

    let [cond] = &accept.conds[..] else {
        return false;
    };

    accept.source == OverlaySource::FanSeed && previous.is_some() && finished_step(cond) == previous
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        AcceptData, MainQuestRow, QuestExec, Table, TalkCond, TalkExec, TalkExecType, TalkRow,
        TalkTables, TypeName,
    };

    use super::*;

    const MAIN: MainQuestId = MainQuestId(901);
    const ENTRANCE: u32 = 90101;

    /// The two shapes of each fixture: the seed's chain, or the rows the rules write.
    #[derive(Clone, Copy, Debug)]
    enum Rows {
        Chain,
        CoAccepted,
    }

    /// A seeded step of main 901 waiting on each of `after` finished.
    ///
    /// `order` is its last digits.
    fn step(id: u32, after: &[u32]) -> SubQuestRow {
        let conds = after.iter().map(|&quest| finished(quest)).collect();
        SubQuestRow {
            id: QuestId(id),
            main: MainQuestId(id / 100),
            order: id % 100,
            accept: Some(accept(LogicType::None, conds)),
            ..SubQuestRow::default()
        }
    }

    /// A row the rules rewrote, waiting on `after` instead.
    fn reshaped(row: SubQuestRow, after: &[u32]) -> SubQuestRow {
        let conds = after.iter().map(|&quest| finished(quest)).collect();
        let mut accept = accept(LogicType::None, conds);
        accept.source = OverlaySource::Inferred;

        SubQuestRow { accept: Some(accept), ..row }
    }

    fn accept(cond_comb: LogicType, conds: Vec<QuestCond>) -> AcceptData {
        AcceptData {
            cond_comb,
            conds,
            begin_exec: Vec::new(),
            source: OverlaySource::FanSeed,
        }
    }

    fn finished(quest: u32) -> QuestCond {
        QuestCond {
            kind: TypeName::Known(QuestCondType::StateEqual),
            params: vec![quest.into(), QuestState::Finished.code().into()],
            ..QuestCond::default()
        }
    }

    fn content(kind: QuestContentType, params: &[i64]) -> QuestContent {
        QuestContent {
            kind: TypeName::Known(kind),
            params: params.to_vec(),
            ..QuestContent::default()
        }
    }

    fn state_content(quest: u32, state: QuestState) -> QuestContent {
        let params = [quest.into(), state.code().into()];
        content(QuestContentType::QuestStateEqual, &params)
    }

    fn talk_content(talk: u32) -> QuestContent {
        content(QuestContentType::CompleteTalk, &[talk.into(), 0])
    }

    /// A talk of main 901 offered while each of `live` runs, under `comb`.
    fn talk(id: u32, comb: LogicType, live: &[u32]) -> TalkRow {
        let live_cond = |quest: &u32| TalkCond {
            kind: TypeName::Known(QuestCondType::StateEqual),
            params: vec![
                quest.to_string().into(),
                QuestState::Unfinished.code().to_string().into(),
            ],
        };
        TalkRow {
            id: TalkId(id),
            quest_id: MAIN,
            begin_cond: live.iter().map(live_cond).collect(),
            begin_cond_comb: comb,
            ..TalkRow::default()
        }
    }

    fn tables(subs: Vec<SubQuestRow>, talks: Vec<TalkRow>) -> QuestTables {
        let mains: BTreeSet<MainQuestId> = subs.iter().map(|sub| sub.main).collect();
        let mains = mains
            .into_iter()
            .map(|id| MainQuestRow { id, ..MainQuestRow::default() })
            .collect();
        let mut tables = QuestTables::new(
            Table::from_rows("mains", mains).unwrap(),
            Table::from_rows("subs", subs).unwrap(),
            Table::default(),
            Table::default(),
        );
        tables.talk = TalkTables::new(Table::from_rows("talks", talks).unwrap());

        tables
    }

    fn finding(quest: u32, kind: ShapeKind, anchor: Option<u32>, blocking: bool) -> ShapeFinding {
        ShapeFinding {
            main: MAIN,
            quest: QuestId(quest),
            kind,
            anchor: anchor.map(QuestId),
            blocking,
        }
    }

    fn of_kind(tables: &QuestTables, kind: ShapeKind) -> Vec<ShapeFinding> {
        let mut found = shape(tables);
        found.retain(|finding| finding.kind == kind);

        found
    }

    /// 90102 adds 1 to 90103's progress as it finishes.
    ///
    /// 90103 needs 1 and ends the main.
    fn counter_main(rows: Rows) -> QuestTables {
        let producer = SubQuestRow {
            finish_exec: vec![QuestExec {
                kind: TypeName::Known(QuestExecType::AddQuestProgress),
                params: vec!["90103".into(), "1".into()],
            }],
            ..step(90102, &[ENTRANCE])
        };
        let counter = SubQuestRow {
            finish_cond: vec![content(QuestContentType::AddQuestProgress, &[90103, 0])],
            finish_parent: true,
            ..step(90103, &[90102])
        };
        let counter = match rows {
            Rows::Chain => counter,
            Rows::CoAccepted => reshaped(counter, &[ENTRANCE]),
        };

        tables(vec![step(ENTRANCE, &[]), producer, counter], Vec::new())
    }

    /// Hidden 90103 ends the main on talk 90102, offered only while the visible 90102 runs.
    fn talk_gate_main(rows: Rows) -> QuestTables {
        let visible = SubQuestRow {
            finish_cond: vec![content(QuestContentType::FinishPlot, &[90102, 0])],
            ..step(90102, &[ENTRANCE])
        };

        let hidden = SubQuestRow {
            finish_cond: vec![talk_content(90102)],
            finish_parent: true,
            ..step(90103, &[90102])
        };

        let hidden = match rows {
            Rows::Chain => hidden,
            Rows::CoAccepted => reshaped(hidden, &[ENTRANCE]),
        };

        let talks = vec![talk(90102, LogicType::None, &[90102])];

        tables(vec![step(ENTRANCE, &[]), visible, hidden], talks)
    }

    /// Talk 90110 is offered while either 90102 or 90103 runs.
    fn parallel_talk_main(rows: Rows) -> QuestTables {
        let second = match rows {
            Rows::Chain => step(90103, &[90102]),
            Rows::CoAccepted => reshaped(step(90103, &[90102]), &[ENTRANCE]),
        };
        let talks = vec![talk(90110, LogicType::Or, &[90102, 90103])];
        let subs = vec![step(ENTRANCE, &[]), step(90102, &[ENTRANCE]), second];

        tables(subs, talks)
    }

    /// Hidden 90102 finishes once 90103 has.
    ///
    /// The chain makes 90103 wait on 90102.
    fn watcher_main(rows: Rows) -> QuestTables {
        let watcher = SubQuestRow {
            finish_cond: vec![state_content(90103, QuestState::Finished)],
            ..step(90102, &[ENTRANCE])
        };
        let watched = step(90103, &[90102]);
        let subs = match rows {
            Rows::Chain => vec![step(ENTRANCE, &[]), watcher, watched],
            Rows::CoAccepted => vec![step(ENTRANCE, &[]), watcher, reshaped(watched, &[ENTRANCE])],
        };

        tables(subs, Vec::new())
    }

    /// 90102 finishes while 90101 runs, or fails once 90101 has finished, by `content`.
    fn on_the_entrance_main(rows: Rows, content: QuestContent, fails: bool) -> QuestTables {
        let mut watcher = step(90102, &[ENTRANCE]);
        if fails {
            watcher.fail_cond = vec![content];
        } else {
            watcher.finish_cond = vec![content];
        }

        let watcher = match rows {
            Rows::Chain => watcher,
            Rows::CoAccepted => reshaped(watcher, &[]),
        };

        let end = SubQuestRow { finish_parent: true, ..step(90103, &[90102]) };

        tables(vec![step(ENTRANCE, &[]), watcher, end], Vec::new())
    }

    /// 90102 fails on the talk that finishes its sibling 90103.
    fn branch_main(rows: Rows) -> QuestTables {
        let failed = SubQuestRow {
            fail_cond: vec![talk_content(90105)],
            ..step(90102, &[ENTRANCE])
        };
        let sibling = SubQuestRow {
            finish_cond: vec![talk_content(90105)],
            ..step(90103, &[90102])
        };
        let sibling = match rows {
            Rows::Chain => sibling,
            Rows::CoAccepted => reshaped(sibling, &[ENTRANCE]),
        };

        tables(vec![step(ENTRANCE, &[]), failed, sibling], Vec::new())
    }

    /// Two `finishParent` steps, alternative endings.
    fn two_endings_main(rows: Rows) -> QuestTables {
        let first = SubQuestRow { finish_parent: true, ..step(90102, &[ENTRANCE]) };
        let second = SubQuestRow { finish_parent: true, ..step(90103, &[90102]) };
        let second = match rows {
            Rows::Chain => second,
            Rows::CoAccepted => reshaped(second, &[ENTRANCE]),
        };

        tables(vec![step(ENTRANCE, &[]), first, second], Vec::new())
    }

    /// 90102 fails once 90103 has finished.
    ///
    /// The chain accepts 90103 after 90102.
    fn lost_fail_main(rows: Rows) -> QuestTables {
        let failing = SubQuestRow {
            fail_cond: vec![state_content(90103, QuestState::Finished)],
            ..step(90102, &[ENTRANCE])
        };
        let watched = match rows {
            Rows::Chain => step(90103, &[90102]),
            Rows::CoAccepted => reshaped(step(90103, &[90102]), &[ENTRANCE]),
        };

        tables(vec![step(ENTRANCE, &[]), failing, watched], Vec::new())
    }

    /// 90102 and 90103 share `subIdSet` 1.
    fn sub_id_set_main(rows: Rows) -> QuestTables {
        let first = SubQuestRow { sub_id_set: 1, ..step(90102, &[ENTRANCE]) };
        let second = SubQuestRow { sub_id_set: 1, ..step(90103, &[90102]) };
        let second = match rows {
            Rows::Chain => second,
            Rows::CoAccepted => reshaped(second, &[ENTRANCE]),
        };

        tables(vec![step(ENTRANCE, &[]), first, second], Vec::new())
    }

    /// Hidden 90102 finishes on a group's Lua notify.
    fn hidden_world_main(rows: Rows) -> QuestTables {
        let hidden = SubQuestRow {
            show_type: QuestShowType::Hidden,
            finish_cond: vec![content(QuestContentType::LuaNotify, &[0, 0])],
            ..step(90102, &[ENTRANCE])
        };
        let hidden = match rows {
            Rows::Chain => hidden,
            Rows::CoAccepted => reshaped(hidden, &[ENTRANCE]),
        };

        tables(vec![step(ENTRANCE, &[]), hidden], Vec::new())
    }

    /// 90103 fails once the rowless entrance has finished.
    ///
    /// Its chain stops at the rowless 90102.
    fn rowless_entrance_main(rows: Rows) -> QuestTables {
        let rowless = |id| SubQuestRow { accept: None, ..step(id, &[]) };
        let failing = SubQuestRow {
            fail_cond: vec![state_content(ENTRANCE, QuestState::Finished)],
            ..step(90103, &[90102])
        };

        let failing = match rows {
            Rows::Chain => failing,
            Rows::CoAccepted => reshaped(failing, &[]),
        };

        let end = SubQuestRow { finish_parent: true, ..step(90104, &[90103]) };

        tables(
            vec![rowless(ENTRANCE), rowless(90102), failing, end],
            Vec::new(),
        )
    }

    /// 90102 ends the main on talks 90111 and 90112 under `comb`.
    fn branching_step(comb: LogicType) -> SubQuestRow {
        SubQuestRow {
            finish_cond: vec![talk_content(90111), talk_content(90112)],
            finish_cond_comb: comb,
            finish_parent: true,
            ..step(90102, &[ENTRANCE])
        }
    }

    /// Talk 90110's dialog branches into 90111 or 90112.
    ///
    /// 90111 runs on into `after_first`.
    fn dialog_branch_main(branching: SubQuestRow, after_first: &[u32]) -> QuestTables {
        let leading = |id, next_talks: &[u32]| TalkRow {
            next_talks: next_talks.iter().copied().map(TalkId).collect(),
            ..talk(id, LogicType::None, &[90102])
        };
        let talks = vec![
            leading(90110, &[90111, 90112]),
            leading(90111, after_first),
            leading(90112, &[]),
        ];

        tables(vec![step(ENTRANCE, &[]), branching], talks)
    }

    /// A talk run while 90102 is, on global var 1 at `value`, setting it to `sets` as it ends.
    fn var_branch_talk(id: u32, value: &str, sets: Option<&str>) -> TalkRow {
        let mut row = talk(id, LogicType::None, &[90102]);
        row.begin_cond.push(TalkCond {
            kind: TypeName::Known(QuestCondType::QuestGlobalVarEqual),
            params: vec!["1".into(), value.into()],
        });

        let set = |value: &str| TalkExec {
            kind: TypeName::Known(TalkExecType::SetQuestGlobalVar),
            params: vec!["1".into(), value.into()],
        };

        row.finish_exec = sets.map(set).into_iter().collect();

        row
    }

    /// Talks 90111 and 90112 on global var 1 at 0 and at 1, setting nothing.
    fn var_branch_main(branching: SubQuestRow) -> QuestTables {
        let talks = vec![
            var_branch_talk(90111, "0", None),
            var_branch_talk(90112, "1", None),
        ];
        tables(vec![step(ENTRANCE, &[]), branching], talks)
    }

    /// 90102 fails while 90103 runs.
    ///
    /// Both end the main, so the rules co-accept the two.
    fn live_fail_main(rows: Rows) -> QuestTables {
        let failing = SubQuestRow {
            finish_parent: true,
            fail_cond: vec![state_content(90103, QuestState::Unfinished)],
            ..step(90102, &[ENTRANCE])
        };
        let other = SubQuestRow { finish_parent: true, ..step(90103, &[90102]) };
        let other = match rows {
            Rows::Chain => other,
            Rows::CoAccepted => reshaped(other, &[ENTRANCE]),
        };

        tables(vec![step(ENTRANCE, &[]), failing, other], Vec::new())
    }

    #[test]
    fn finished_before_closes_over_and_rows() {
        let and_row = SubQuestRow {
            accept: Some(accept(
                LogicType::And,
                vec![finished(90102), finished(90104)],
            )),
            ..step(90103, &[])
        };

        let subs = vec![step(ENTRANCE, &[]), step(90102, &[ENTRANCE]), and_row];
        let tables = tables(
            vec![step(90104, &[])].into_iter().chain(subs).collect(),
            Vec::new(),
        );

        let before = finished_before(&tables, QuestId(90103));

        let expected = [90101, 90102, 90104].map(QuestId).into();
        assert_eq!(before, Some(expected));
    }

    #[test]
    fn finished_before_intersects_or_rows() {
        let or_row = SubQuestRow {
            accept: Some(accept(
                LogicType::Or,
                vec![finished(90102), finished(90103)],
            )),
            ..step(90104, &[])
        };
        let subs = vec![
            step(ENTRANCE, &[]),
            step(90102, &[ENTRANCE]),
            step(90103, &[ENTRANCE]),
            or_row,
        ];

        let before = finished_before(&tables(subs, Vec::new()), QuestId(90104));

        assert_eq!(before, Some([QuestId(ENTRANCE)].into()));
    }

    #[test]
    fn finished_before_survives_a_cycle() {
        let subs = vec![step(ENTRANCE, &[90102]), step(90102, &[ENTRANCE])];

        let before = finished_before(&tables(subs, Vec::new()), QuestId(ENTRANCE));

        assert_eq!(before, Some([90101, 90102].map(QuestId).into()));
    }

    #[test]
    fn finished_before_is_none_without_a_row() {
        let bare = SubQuestRow { accept: None, ..step(90102, &[]) };

        let before = finished_before(&tables(vec![bare], Vec::new()), QuestId(90102));

        assert_eq!(before, None);
    }

    #[test]
    fn a_counter_accepted_after_its_producer_is_late() {
        let found = shape(&counter_main(Rows::Chain));

        let late = finding(90103, ShapeKind::LateCounter, Some(90102), true);
        assert_eq!(found, [late]);
    }

    #[test]
    fn a_counter_accepted_with_its_producer_is_not() {
        let found = of_kind(&counter_main(Rows::CoAccepted), ShapeKind::LateCounter);

        assert_eq!(found, []);
    }

    #[test]
    fn a_co_accepted_row_clears_its_finding() {
        assert_eq!(shape(&counter_main(Rows::CoAccepted)), []);
    }

    #[test]
    fn a_talk_needing_a_finished_step_live_gates() {
        let found = of_kind(&talk_gate_main(Rows::Chain), ShapeKind::TalkGate);

        assert_eq!(
            found,
            [finding(90103, ShapeKind::TalkGate, Some(90102), true)]
        );
    }

    #[test]
    fn a_step_parked_behind_one_nobody_finishes_has_no_finding() {
        let mut tables = talk_gate_main(Rows::Chain);
        let parked = |row: SubQuestRow| match row.id.0 {
            90103 => reshaped(row, &[90102, NEVER_FINISHED.0]),
            _ => row,
        };
        let subs = tables.subs.iter().cloned().map(parked).collect();
        tables.subs = Table::from_rows("subs", subs).unwrap();

        assert_eq!(shape(&tables), []);
    }

    #[test]
    fn a_never_finishing_side_step_off_the_finish_parent_path_is_not_blocking() {
        let visible = SubQuestRow {
            finish_cond: vec![content(QuestContentType::FinishPlot, &[90102, 0])],
            ..step(90102, &[ENTRANCE])
        };

        let side = SubQuestRow {
            finish_cond: vec![talk_content(90102)],
            ..step(90103, &[90102])
        };

        let end = SubQuestRow { finish_parent: true, ..step(90104, &[90102]) };
        let talks = vec![talk(90102, LogicType::None, &[90102])];
        let tables = tables(vec![step(ENTRANCE, &[]), visible, side, end], talks);

        let found = of_kind(&tables, ShapeKind::TalkGate);

        assert_eq!(
            found,
            [finding(90103, ShapeKind::TalkGate, Some(90102), false)]
        );
    }

    #[test]
    fn an_or_talk_group_the_rows_serialize_is_parallel() {
        let found = of_kind(&parallel_talk_main(Rows::Chain), ShapeKind::ParallelTalk);

        let parallel = finding(90103, ShapeKind::ParallelTalk, Some(90102), false);
        assert_eq!(found, [parallel]);
    }

    #[test]
    fn a_watcher_its_anchor_waits_on_deadlocks() {
        let found = of_kind(&watcher_main(Rows::Chain), ShapeKind::StateDeadlock);

        let deadlock = finding(90102, ShapeKind::StateDeadlock, Some(90103), false);
        assert_eq!(found, [deadlock]);
    }

    #[test]
    fn a_finish_on_a_step_finished_before_accept_never_holds() {
        let live = state_content(ENTRANCE, QuestState::Unfinished);
        let tables = on_the_entrance_main(Rows::Chain, live, false);

        let found = of_kind(&tables, ShapeKind::StateNeverHolds);

        let never = finding(90102, ShapeKind::StateNeverHolds, Some(ENTRANCE), true);
        assert_eq!(found, [never]);
    }

    #[test]
    fn a_fail_on_a_step_finished_before_accept_fails_at_accept() {
        let done = state_content(ENTRANCE, QuestState::Finished);
        let tables = on_the_entrance_main(Rows::Chain, done, true);

        let found = of_kind(&tables, ShapeKind::FailAtAccept);

        let fails = finding(90102, ShapeKind::FailAtAccept, Some(ENTRANCE), true);
        assert_eq!(found, [fails]);
    }

    #[test]
    fn a_fail_on_a_sibling_s_finishing_talk_is_a_branch() {
        let found = of_kind(&branch_main(Rows::Chain), ShapeKind::BranchTalk);

        let branch = finding(90102, ShapeKind::BranchTalk, Some(90103), false);
        assert_eq!(found, [branch]);
    }

    #[test]
    fn a_chained_second_finish_parent_is_unreachable() {
        let found = of_kind(
            &two_endings_main(Rows::Chain),
            ShapeKind::UnreachableFinishParent,
        );

        let unreachable = finding(
            90103,
            ShapeKind::UnreachableFinishParent,
            Some(90102),
            false,
        );
        assert_eq!(found, [unreachable]);
    }

    #[test]
    fn a_finish_that_holds_at_accept_is_a_late_watcher() {
        let done = state_content(ENTRANCE, QuestState::Finished);
        let tables = on_the_entrance_main(Rows::Chain, done, false);

        let found = of_kind(&tables, ShapeKind::LateWatcher);

        let late = finding(90102, ShapeKind::LateWatcher, Some(ENTRANCE), false);
        assert_eq!(found, [late]);
    }

    #[test]
    fn a_fail_on_a_step_accepted_after_it_is_lost() {
        let found = of_kind(&lost_fail_main(Rows::Chain), ShapeKind::LostFail);

        assert_eq!(
            found,
            [finding(90102, ShapeKind::LostFail, Some(90103), false)]
        );
    }

    #[test]
    fn a_sub_id_set_the_rows_serialize_is_flagged() {
        let found = of_kind(&sub_id_set_main(Rows::Chain), ShapeKind::SerializedSubIdSet);

        let serialized = finding(90103, ShapeKind::SerializedSubIdSet, Some(90102), false);
        assert_eq!(found, [serialized]);
    }

    #[test]
    fn a_hidden_world_step_on_a_chain_row_is_flagged() {
        let found = of_kind(&hidden_world_main(Rows::Chain), ShapeKind::HiddenWorldStep);

        assert_eq!(
            found,
            [finding(90102, ShapeKind::HiddenWorldStep, None, false)]
        );
    }

    #[test]
    fn a_fail_on_the_entrance_past_a_rowless_step_fails_at_accept() {
        let found = shape(&rowless_entrance_main(Rows::Chain));

        let fails = finding(90103, ShapeKind::FailPastRowless, Some(ENTRANCE), true);
        assert_eq!(found, [fails]);
    }

    #[test]
    fn a_fail_on_a_step_the_rules_co_accept_fails_at_once() {
        let found = of_kind(&live_fail_main(Rows::Chain), ShapeKind::FailOnCoAccepted);

        let fails = finding(90102, ShapeKind::FailOnCoAccepted, Some(90103), true);
        assert_eq!(found, [fails]);
    }

    #[test]
    fn a_fail_on_a_step_the_rows_co_accept_fails_at_once() {
        let found = of_kind(
            &live_fail_main(Rows::CoAccepted),
            ShapeKind::FailOnCoAccepted,
        );

        let fails = finding(90102, ShapeKind::FailOnCoAccepted, Some(90103), true);
        assert_eq!(found, [fails]);
    }

    #[test]
    fn a_fail_on_a_live_step_nothing_co_accepts_is_not_flagged() {
        let failing = SubQuestRow {
            fail_cond: vec![state_content(90103, QuestState::Unfinished)],
            ..step(90102, &[ENTRANCE])
        };
        let subs = vec![step(ENTRANCE, &[]), failing, step(90103, &[90102])];

        let found = of_kind(&tables(subs, Vec::new()), ShapeKind::FailOnCoAccepted);

        assert_eq!(found, []);
    }

    #[test]
    fn a_finish_list_of_one_dialog_s_branches_under_and_blocks() {
        let tables = dialog_branch_main(branching_step(LogicType::None), &[]);

        let found = of_kind(&tables, ShapeKind::DialogBranchAnd);

        let branches = finding(90102, ShapeKind::DialogBranchAnd, None, true);
        assert_eq!(found, [branches]);
    }

    #[test]
    fn a_fail_list_of_one_dialog_s_branches_under_and_never_blocks() {
        let failing = SubQuestRow {
            fail_cond: vec![talk_content(90111), talk_content(90112)],
            finish_parent: true,
            ..step(90102, &[ENTRANCE])
        };

        let tables = dialog_branch_main(failing, &[]);

        let found = of_kind(&tables, ShapeKind::DialogBranchAnd);

        let branches = finding(90102, ShapeKind::DialogBranchAnd, None, false);
        assert_eq!(found, [branches]);
    }

    #[test]
    fn one_dialog_s_branches_under_or_are_not_flagged() {
        let tables = dialog_branch_main(branching_step(LogicType::Or), &[]);

        assert_eq!(of_kind(&tables, ShapeKind::DialogBranchAnd), []);
    }

    #[test]
    fn branches_where_one_talk_runs_on_into_another_are_not_flagged() {
        let tables = dialog_branch_main(branching_step(LogicType::None), &[90112]);

        assert_eq!(of_kind(&tables, ShapeKind::DialogBranchAnd), []);
    }

    #[test]
    fn a_rowless_step_s_dialog_branches_are_not_flagged() {
        let rowless = SubQuestRow { accept: None, ..branching_step(LogicType::None) };
        let tables = dialog_branch_main(rowless, &[]);

        assert_eq!(of_kind(&tables, ShapeKind::DialogBranchAnd), []);
    }

    #[test]
    fn a_finish_list_of_talks_no_var_state_begins_together_under_and_blocks() {
        let tables = var_branch_main(branching_step(LogicType::None));
        let found = of_kind(&tables, ShapeKind::VarBranchAnd);
        let branches = finding(90102, ShapeKind::VarBranchAnd, None, true);
        assert_eq!(found, [branches]);
    }

    #[test]
    fn a_fail_list_of_var_branch_talks_under_and_never_blocks() {
        let failing = SubQuestRow {
            fail_cond: vec![talk_content(90111), talk_content(90112)],
            finish_parent: true,
            ..step(90102, &[ENTRANCE])
        };

        let tables = var_branch_main(failing);

        let found = of_kind(&tables, ShapeKind::VarBranchAnd);

        let branches = finding(90102, ShapeKind::VarBranchAnd, None, false);
        assert_eq!(found, [branches]);
    }

    #[test]
    fn var_branch_talks_under_or_are_not_flagged() {
        let tables = var_branch_main(branching_step(LogicType::Or));
        assert_eq!(of_kind(&tables, ShapeKind::VarBranchAnd), []);
    }

    #[test]
    fn a_first_meeting_setting_the_var_its_repeat_needs_is_still_flagged() {
        let talks = vec![
            var_branch_talk(90111, "0", Some("1")),
            var_branch_talk(90112, "1", None),
        ];
        let rows = vec![step(ENTRANCE, &[]), branching_step(LogicType::None)];
        let tables = tables(rows, talks);

        let found = of_kind(&tables, ShapeKind::VarBranchAnd);

        assert_eq!(found, [finding(90102, ShapeKind::VarBranchAnd, None, true)]);
    }

    #[test]
    fn var_branch_talks_each_setting_the_var_the_other_needs_are_not_flagged() {
        let talks = vec![
            var_branch_talk(90111, "0", Some("1")),
            var_branch_talk(90112, "1", Some("0")),
        ];
        let rows = vec![step(ENTRANCE, &[]), branching_step(LogicType::None)];
        let tables = tables(rows, talks);
        assert_eq!(of_kind(&tables, ShapeKind::VarBranchAnd), []);
    }

    #[test]
    fn a_list_two_of_whose_talks_can_begin_together_is_not_flagged() {
        let talks = vec![
            var_branch_talk(90111, "0", None),
            var_branch_talk(90112, "1", None),
            var_branch_talk(90113, "0", None),
        ];
        let three = SubQuestRow {
            finish_cond: vec![
                talk_content(90111),
                talk_content(90112),
                talk_content(90113),
            ],
            ..branching_step(LogicType::None)
        };
        let tables = tables(vec![step(ENTRANCE, &[]), three], talks);
        assert_eq!(of_kind(&tables, ShapeKind::VarBranchAnd), []);
    }

    #[test]
    fn a_rowless_step_s_var_branch_talks_are_not_flagged() {
        let rowless = SubQuestRow { accept: None, ..branching_step(LogicType::None) };
        let tables = var_branch_main(rowless);
        assert_eq!(of_kind(&tables, ShapeKind::VarBranchAnd), []);
    }

    struct QuietCase {
        kind: ShapeKind,
        tables: QuestTables,
    }

    #[test]
    fn each_kind_s_co_accepted_fixture_is_quiet() {
        let live = state_content(ENTRANCE, QuestState::Unfinished);
        let done = state_content(ENTRANCE, QuestState::Finished);
        let fixed = Rows::CoAccepted;
        let cases = [
            QuietCase {
                kind: ShapeKind::LateCounter,
                tables: counter_main(fixed),
            },
            QuietCase {
                kind: ShapeKind::TalkGate,
                tables: talk_gate_main(fixed),
            },
            QuietCase {
                kind: ShapeKind::ParallelTalk,
                tables: parallel_talk_main(fixed),
            },
            QuietCase {
                kind: ShapeKind::StateDeadlock,
                tables: watcher_main(fixed),
            },
            QuietCase {
                kind: ShapeKind::StateNeverHolds,
                tables: on_the_entrance_main(fixed, live, false),
            },
            QuietCase {
                kind: ShapeKind::FailAtAccept,
                tables: on_the_entrance_main(fixed, done.clone(), true),
            },
            QuietCase {
                kind: ShapeKind::BranchTalk,
                tables: branch_main(fixed),
            },
            QuietCase {
                kind: ShapeKind::UnreachableFinishParent,
                tables: two_endings_main(fixed),
            },
            QuietCase {
                kind: ShapeKind::LateWatcher,
                tables: on_the_entrance_main(fixed, done, false),
            },
            QuietCase {
                kind: ShapeKind::LostFail,
                tables: lost_fail_main(fixed),
            },
            QuietCase {
                kind: ShapeKind::SerializedSubIdSet,
                tables: sub_id_set_main(fixed),
            },
            QuietCase {
                kind: ShapeKind::HiddenWorldStep,
                tables: hidden_world_main(fixed),
            },
            QuietCase {
                kind: ShapeKind::FailPastRowless,
                tables: rowless_entrance_main(fixed),
            },
        ];

        for case in cases {
            assert_eq!(of_kind(&case.tables, case.kind), [], "{:?}", case.kind);
        }
    }

    #[test]
    fn the_text_render_counts_the_findings_and_names_each_anchor() {
        let found = [
            finding(90103, ShapeKind::TalkGate, Some(90102), true),
            finding(90102, ShapeKind::HiddenWorldStep, None, false),
        ];
        let mut text = String::new();

        render_text(&found, &mut text);

        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines,
            [
                "2 findings in 1 main quests, 1 derived, 1 blocking",
                "main 901 step 90103: TalkGate (Derived, blocking), anchor 90102",
                "main 901 step 90102: HiddenWorldStep (Hint)",
            ]
        );
    }

    #[test]
    fn the_json_render_writes_a_missing_anchor_as_null() {
        let found = [finding(90102, ShapeKind::HiddenWorldStep, None, false)];

        let json: serde_json::Value = serde_json::from_str(&render_json(&found)).unwrap();

        assert_eq!(
            json,
            serde_json::json!([{"main": 901, "quest": 90102, "kind": "HiddenWorldStep",
                "strength": "Hint", "anchor": null, "blocking": false}])
        );
    }

    #[test]
    fn only_the_five_hint_kinds_are_hints() {
        let hints = [
            ShapeKind::ParallelTalk,
            ShapeKind::LateWatcher,
            ShapeKind::LostFail,
            ShapeKind::SerializedSubIdSet,
            ShapeKind::HiddenWorldStep,
        ];

        for kind in ShapeKind::ALL {
            let expected = if hints.contains(&kind) {
                Strength::Hint
            } else {
                Strength::Derived
            };
            assert_eq!(kind.strength(), expected, "{kind:?}");
        }
    }
}
