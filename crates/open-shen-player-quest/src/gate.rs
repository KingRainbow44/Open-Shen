//! The startability gate: a main quest runs only when every type it uses has a handler.

use std::collections::BTreeSet;

use open_shen_resources::TalkExecType;
use open_shen_resources::{
    QuestCondType, QuestContent, QuestContentType, QuestExecType, QuestTables, SubQuestRow,
    TypeName,
};
use open_shen_types::{MainQuestId, QuestId};

use crate::handler::{Handlers, Needs};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HandlerKind {
    Cond(QuestCondType),
    Content(QuestContentType),
    Exec(QuestExecType),
    TalkExec(TalkExecType),
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BlockReason {
    NoSubQuests,
    /// No `Server/QuestAccept.json` row.
    NoAcceptData(QuestId),
    /// No finish content in the binout.
    NoFinishData(QuestId),
    /// A type string this build cannot parse.
    UnknownTypeName(Box<str>),
    /// Neither an official nor a recovered handler.
    Unsupported(HandlerKind),
    /// A handler whose plugin is not in this build.
    NeedsPlugin {
        kind: HandlerKind,
        plugin: &'static str,
    },
}

/// `BlockReason` without its payload, for counting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BlockReasonKind {
    NoSubQuests,
    NoAcceptData,
    NoFinishData,
    UnknownTypeName,
    Unsupported,
    NeedsPlugin,
}

impl BlockReason {
    pub fn kind(&self) -> BlockReasonKind {
        match self {
            Self::NoSubQuests => BlockReasonKind::NoSubQuests,
            Self::NoAcceptData(_) => BlockReasonKind::NoAcceptData,
            Self::NoFinishData(_) => BlockReasonKind::NoFinishData,
            Self::UnknownTypeName(_) => BlockReasonKind::UnknownTypeName,
            Self::Unsupported(_) => BlockReasonKind::Unsupported,
            Self::NeedsPlugin { .. } => BlockReasonKind::NeedsPlugin,
        }
    }
}

/// Whether a GM accept honours the startability gate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    Honour,
    Skip,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Startability {
    Startable,
    /// Each reason once, sorted.
    Blocked(Vec<BlockReason>),
}

/// Pure and cheap, a few dozen rows per main quest, so it runs on every accept with no cache.
pub fn startability(tables: &QuestTables, main: MainQuestId, plugins: &[&str]) -> Startability {
    startability_with(tables, main, plugins, &Handlers::BUILT)
}

pub(crate) fn startability_with(
    tables: &QuestTables,
    main: MainQuestId,
    plugins: &[&str],
    handlers: &Handlers,
) -> Startability {
    let subs = tables.subs_of(main);
    if subs.is_empty() {
        return Startability::Blocked(vec![BlockReason::NoSubQuests]);
    }

    let mut reasons = BTreeSet::new();
    for row in subs.iter().filter_map(|&id| tables.subs.get(id)) {
        check_row(row, plugins, handlers, &mut reasons);
    }
    let talks = tables.talk.talks_of(main).iter();
    for talk in talks.filter_map(|&id| tables.talk.talks.get(id)) {
        for exec in &talk.finish_exec {
            let found = type_of(&exec.kind, HandlerKind::TalkExec);
            reasons.extend(block(found, plugins, handlers));
        }
    }

    if reasons.is_empty() {
        Startability::Startable
    } else {
        Startability::Blocked(reasons.into_iter().collect())
    }
}

fn check_row(
    row: &SubQuestRow,
    plugins: &[&str],
    handlers: &Handlers,
    reasons: &mut BTreeSet<BlockReason>,
) {
    if row.accept.is_none() {
        reasons.insert(BlockReason::NoAcceptData(row.id));
    }
    if row.finish_cond.is_empty() {
        reasons.insert(BlockReason::NoFinishData(row.id));
    }

    each_type(row, |found| {
        if let Some(reason) = block(found, plugins, handlers) {
            reasons.insert(reason);
        }
    });
    if row
        .finish_cond
        .iter()
        .chain(&row.fail_cond)
        .any(names_a_dummy_point)
    {
        let range = HandlerKind::Content(QuestContentType::LeaveSceneRange);
        reasons.insert(BlockReason::Unsupported(range));
    }
}

/// A `LEAVE_SCENE_RANGE` centred on a named scene point, which needs a dummy point table.
fn names_a_dummy_point(content: &QuestContent) -> bool {
    let range = TypeName::Known(QuestContentType::LeaveSceneRange);
    content.kind == range && !content.param_str.trim_start().starts_with('[')
}

/// Each type the row's accept conds, contents and execs name; `Err` holds an unparsed name.
pub(crate) fn each_type<'r>(
    row: &'r SubQuestRow,
    mut visit: impl FnMut(Result<HandlerKind, &'r str>),
) {
    let accept = row.accept.as_ref();
    for cond in accept.map_or(&[][..], |accept| &accept.conds) {
        visit(type_of(&cond.kind, HandlerKind::Cond));
    }
    for content in row.finish_cond.iter().chain(&row.fail_cond) {
        visit(type_of(&content.kind, HandlerKind::Content));
    }
    let begin = accept.map_or(&[][..], |accept| &accept.begin_exec);
    for exec in begin.iter().chain(&row.finish_exec).chain(&row.fail_exec) {
        visit(type_of(&exec.kind, HandlerKind::Exec));
    }
}

fn type_of<T: Copy>(name: &TypeName<T>, wrap: fn(T) -> HandlerKind) -> Result<HandlerKind, &str> {
    match name {
        TypeName::Known(kind) => Ok(wrap(*kind)),
        TypeName::Unknown(raw) => Err(raw),
    }
}

fn block(
    found: Result<HandlerKind, &str>,
    plugins: &[&str],
    handlers: &Handlers,
) -> Option<BlockReason> {
    let kind = match found {
        Ok(kind) => kind,
        Err(raw) => return Some(BlockReason::UnknownTypeName(raw.into())),
    };
    match handlers.needs(kind) {
        None => Some(BlockReason::Unsupported(kind)),
        Some(Needs::Plugin(plugin)) if !plugins.contains(&plugin) => {
            Some(BlockReason::NeedsPlugin { kind, plugin })
        }
        Some(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        AcceptData, OverlaySource, QuestCond, QuestContent, QuestExec, Table,
    };

    use super::*;
    use crate::cond::{CondCx, CondHandler};
    use crate::content::ContentHandler;
    use crate::handler::Provenance;

    const MAIN: MainQuestId = MainQuestId(351);

    fn accepted(id: u32, conds: Vec<QuestCond>) -> SubQuestRow {
        SubQuestRow {
            id: QuestId(id),
            main: MAIN,
            accept: Some(AcceptData {
                cond_comb: Default::default(),
                conds,
                begin_exec: Vec::new(),
                source: OverlaySource::FanSeed,
            }),
            finish_cond: vec![QuestContent {
                kind: TypeName::Known(QuestContentType::FinishPlot),
                ..QuestContent::default()
            }],
            ..SubQuestRow::default()
        }
    }

    fn tables(subs: Vec<SubQuestRow>) -> QuestTables {
        QuestTables::new(
            Table::default(),
            Table::from_rows("subs", subs).unwrap(),
            Table::default(),
            Table::default(),
        )
    }

    fn plot(_: &CondCx, _: &QuestCond) -> bool {
        true
    }

    static TEST_CONDS: &[CondHandler] = &[CondHandler {
        kind: QuestCondType::ActivityOpen,
        needs: Needs::Plugin("feature-activity"),
        provenance: Provenance::Recovered,
        eval: plot,
    }];

    static TEST_CONTENTS: &[ContentHandler] = &[ContentHandler {
        kind: QuestContentType::FinishPlot,
        needs: Needs::Core,
        provenance: Provenance::Official,
        update: |_, _, _| None,
        refresh: None,
    }];

    /// Plot contents are core, activity conds need a leaf, nothing else has a handler.
    const TEST_HANDLERS: Handlers = Handlers {
        conds: TEST_CONDS,
        contents: TEST_CONTENTS,
        execs: &[],
    };

    fn blocked_with(tables: &QuestTables, plugins: &[&str]) -> Vec<BlockReason> {
        match startability_with(tables, MAIN, plugins, &TEST_HANDLERS) {
            Startability::Blocked(reasons) => reasons,
            Startability::Startable => Vec::new(),
        }
    }

    fn blocked(tables: &QuestTables) -> Vec<BlockReason> {
        blocked_with(tables, &[])
    }

    #[test]
    fn a_main_quest_without_sub_quests_is_blocked() {
        assert_eq!(blocked(&tables(vec![])), [BlockReason::NoSubQuests]);
    }

    #[test]
    fn a_main_quest_with_a_sub_quest_lacking_accept_data_is_blocked() {
        let mut bare = accepted(35101, vec![]);
        bare.accept = None;
        bare.finish_cond.clear();

        let reasons = blocked(&tables(vec![accepted(35100, vec![]), bare]));

        assert!(reasons.contains(&BlockReason::NoAcceptData(QuestId(35101))));
        assert!(reasons.contains(&BlockReason::NoFinishData(QuestId(35101))));
        assert!(!reasons.contains(&BlockReason::NoAcceptData(QuestId(35100))));
    }

    #[test]
    fn an_unknown_type_name_blocks_and_is_named_in_the_reason() {
        let mut sub = accepted(35100, vec![]);
        sub.finish_exec.push(QuestExec {
            kind: TypeName::Unknown("QUEST_EXEC_FROM_A_LATER_CLIENT".into()),
            params: Vec::new(),
        });

        let reasons = blocked(&tables(vec![sub]));

        assert!(reasons.contains(&BlockReason::UnknownTypeName(
            "QUEST_EXEC_FROM_A_LATER_CLIENT".into()
        )));
    }

    #[test]
    fn a_leave_scene_range_on_a_named_point_blocks_as_unsupported() {
        let range = |param_str: &str| QuestContent {
            kind: TypeName::Known(QuestContentType::LeaveSceneRange),
            params: vec![3, 420],
            param_str: param_str.into(),
            ..QuestContent::default()
        };
        let mut named = accepted(35100, vec![]);
        named.fail_cond.push(range("Q10101BookRoute2"));
        let mut placed = accepted(35100, vec![]);
        placed
            .fail_cond
            .push(range("[3_14832:2449.336,194.600,-2011.861]"));
        placed.finish_cond.push(range(
            "[3_13678:2384.473,204.613,-1142.478,0.000,106.232,0.000]",
        ));
        let handlers = Handlers {
            contents: crate::content::CONTENTS,
            ..TEST_HANDLERS
        };

        let unsupported =
            BlockReason::Unsupported(HandlerKind::Content(QuestContentType::LeaveSceneRange));
        assert_eq!(
            startability_with(&tables(vec![named]), MAIN, &[], &handlers),
            Startability::Blocked(vec![unsupported])
        );
        assert_eq!(
            startability_with(&tables(vec![placed]), MAIN, &[], &handlers),
            Startability::Startable
        );
    }

    #[test]
    fn a_main_quest_whose_types_all_have_handlers_is_startable() {
        let tables = tables(vec![accepted(35100, vec![])]);

        assert_eq!(
            startability_with(&tables, MAIN, &[], &TEST_HANDLERS),
            Startability::Startable
        );
    }

    #[test]
    fn a_leaf_cond_blocks_only_when_its_plugin_is_absent() {
        let activity = QuestCond {
            kind: TypeName::Known(QuestCondType::ActivityOpen),
            ..QuestCond::default()
        };
        let tables = tables(vec![accepted(35100, vec![activity])]);

        assert_eq!(
            blocked(&tables),
            [BlockReason::NeedsPlugin {
                kind: HandlerKind::Cond(QuestCondType::ActivityOpen),
                plugin: "feature-activity",
            }]
        );
        assert!(blocked_with(&tables, &["player-quest", "feature-activity"]).is_empty());
    }

    #[test]
    fn a_post_3_4_type_with_a_recovered_handler_does_not_block() {
        let recovered = QuestCond {
            kind: TypeName::Known(QuestCondType::ActivityOpen),
            ..QuestCond::default()
        };
        let tables = tables(vec![accepted(35100, vec![recovered])]);

        let plugins = ["feature-activity"];
        assert_eq!(
            startability_with(&tables, MAIN, &plugins, &TEST_HANDLERS),
            Startability::Startable
        );
        assert_eq!(TEST_CONDS[0].provenance, Provenance::Recovered);
    }

    #[test]
    fn a_type_without_a_handler_blocks_once_however_often_it_is_used() {
        let state = QuestCond {
            kind: TypeName::Known(QuestCondType::StateEqual),
            ..QuestCond::default()
        };
        let subs = vec![
            accepted(35100, vec![state.clone(), state.clone()]),
            accepted(35101, vec![state]),
        ];

        let reasons = blocked(&tables(subs));

        let unsupported = BlockReason::Unsupported(HandlerKind::Cond(QuestCondType::StateEqual));
        assert_eq!(
            reasons
                .iter()
                .filter(|reason| **reason == unsupported)
                .count(),
            1
        );
    }
}
