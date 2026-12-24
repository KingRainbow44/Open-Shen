//! The `quest-report` validation report: which main quests the gate blocks, and why.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use open_shen_commands::{Text, text};
use open_shen_resources::{QuestExecType, ResourcePack};
use open_shen_types::MainQuestId;

use crate::exec::QuestExecFailures;
use crate::gate::handler::{Handlers, Provenance};
use crate::gate::{
    BlockReason, BlockReasonKind, HandlerKind, Startability, each_type, exhibitions_of, gaps_with,
    startability_with,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuestReport {
    pub pack_version: String,
    /// Every row of `MainQuestExcelConfigData`.
    pub mains: u32,
    pub startable: u32,
    pub blocked: Vec<(MainQuestId, Vec<BlockReason>)>,
    /// Main quests blocked by each kind, a main counted once per kind.
    pub by_reason: BTreeMap<BlockReasonKind, u32>,
    /// Startable mains the server still lacks something for, with all of it.
    pub incomplete: Vec<(MainQuestId, Vec<BlockReason>)>,
    /// Startable mains that run at least one recovered handler, with those handlers.
    pub recovered: Vec<(MainQuestId, Vec<HandlerKind>)>,
    /// Live reports only: the process's failed execs since it started.
    pub failed_execs: Option<BTreeMap<(MainQuestId, QuestExecType), u64>>,
}

/// The gate over every main quest of the pack, against this build's handlers and `plugins`.
pub fn report(pack: &ResourcePack, plugins: &[&str]) -> QuestReport {
    report_with(pack, plugins, &Handlers::BUILT)
}

pub(crate) fn report_with(
    pack: &ResourcePack,
    plugins: &[&str],
    handlers: &Handlers,
) -> QuestReport {
    let (tables, exhibitions) = (pack.quest(), exhibitions_of(pack));
    let mut report = QuestReport {
        pack_version: pack.client_version().to_owned(),
        mains: 0,
        startable: 0,
        blocked: Vec::new(),
        by_reason: BTreeMap::new(),
        incomplete: Vec::new(),
        recovered: Vec::new(),
        failed_execs: None,
    };

    for main in tables.mains.iter() {
        report.mains += 1;
        match startability_with(tables, exhibitions, main.id, plugins, handlers) {
            Startability::Startable => {
                report.startable += 1;
                let gaps = gaps_with(tables, exhibitions, main.id, plugins, handlers);
                if !gaps.is_empty() {
                    report.incomplete.push((main.id, gaps));
                }

                let recovered = recovered_kinds(pack, main.id, handlers);

                if !recovered.is_empty() {
                    report.recovered.push((main.id, recovered));
                }
            }
            Startability::Blocked(reasons) => {
                let kinds: BTreeSet<BlockReasonKind> =
                    reasons.iter().map(BlockReason::kind).collect();
                for kind in kinds {
                    *report.by_reason.entry(kind).or_default() += 1;
                }
                report.blocked.push((main.id, reasons));
            }
        }
    }

    report
}

/// `report` plus the failed execs `failures` has counted in this process.
pub fn report_live(
    pack: &ResourcePack,
    plugins: &[&str],
    failures: &QuestExecFailures,
) -> QuestReport {
    QuestReport {
        failed_execs: Some(failures.snapshot()),
        ..report(pack, plugins)
    }
}

fn recovered_kinds(
    pack: &ResourcePack,
    main: MainQuestId,
    handlers: &Handlers,
) -> Vec<HandlerKind> {
    let tables = pack.quest();
    let mut kinds = BTreeSet::new();
    for row in tables
        .subs_of(main)
        .iter()
        .filter_map(|&id| tables.subs.get(id))
    {
        each_type(row, |found| {
            if let Ok(kind) = found
                && handlers.provenance(kind) == Some(Provenance::Recovered)
            {
                kinds.insert(kind);
            }
        });
    }

    let talks = tables.talk.talks_of(main).iter();
    for talk in talks.filter_map(|&id| tables.talk.talks.get(id)) {
        for exec in &talk.finish_exec {
            let Some(kind) = exec.kind.known().map(HandlerKind::TalkExec) else {
                continue;
            };
            if handlers.provenance(kind) == Some(Provenance::Recovered) {
                kinds.insert(kind);
            }
        }
    }

    kinds.into_iter().collect()
}

/// A summary line, the count per reason kind, then a line per blocked, gapped and recovered main.
pub fn render_text(report: &QuestReport, out: &mut String) {
    for line in render_lines(report) {
        let _ = writeln!(out, "{line}");
    }
}

/// `render_text`'s lines, with the counts and main quest ids as values.
pub fn render_lines(report: &QuestReport) -> Vec<Text> {
    let QuestReport { mains, startable, .. } = report;
    let mut lines = vec![text!(
        "pack {version}: {mains:value} main quests, {startable:value} startable, \
         {incomplete:value} of them with gaps, {blocked:value} blocked, \
         {recovered:value} recovered",
        version = &report.pack_version,
        mains,
        startable,
        incomplete = report.incomplete.len(),
        blocked = report.blocked.len(),
        recovered = report.recovered.len()
    )];
    for (kind, count) in &report.by_reason {
        lines.push(text!(
            "  {kind}: {count:value}",
            kind = format!("{kind:?}"),
            count
        ));
    }

    for (main, reasons) in &report.blocked {
        let reasons: Vec<String> = reasons.iter().map(describe).collect();
        lines.push(text!(
            "main {main:value}: {reasons}",
            main,
            reasons = reasons.join(", ")
        ));
    }

    for (main, gaps) in &report.incomplete {
        let gaps: Vec<String> = gaps.iter().map(describe).collect();
        lines.push(text!(
            "main {main:value} starts with gaps: {gaps}",
            main,
            gaps = gaps.join(", ")
        ));
    }

    for (main, kinds) in &report.recovered {
        let kinds = format!("{kinds:?}");
        lines.push(text!(
            "main {main:value} runs recovered {kinds}",
            main,
            kinds
        ));
    }

    for ((main, kind), count) in report.failed_execs.iter().flatten() {
        let exec = kind.excel_name();
        lines.push(text!(
            "main {main:value}: exec {exec} failed {count:value} times",
            main,
            exec,
            count
        ));
    }

    lines
}

/// The report as one JSON object.
///
/// Reasons and handler kinds as `describe` and `Debug` text.
pub fn render_json(report: &QuestReport) -> String {
    let by_reason: serde_json::Map<String, serde_json::Value> = report
        .by_reason
        .iter()
        .map(|(kind, &count)| (format!("{kind:?}"), count.into()))
        .collect();
    let listed = |(main, reasons): &(MainQuestId, Vec<BlockReason>)| {
        let reasons: Vec<String> = reasons.iter().map(describe).collect();
        serde_json::json!({ "main": main.0, "reasons": reasons })
    };
    let blocked: Vec<serde_json::Value> = report.blocked.iter().map(listed).collect();
    let incomplete: Vec<serde_json::Value> = report.incomplete.iter().map(listed).collect();
    let recovered: Vec<serde_json::Value> = report
        .recovered
        .iter()
        .map(|(main, kinds)| {
            let kinds: Vec<String> = kinds.iter().map(|kind| format!("{kind:?}")).collect();
            serde_json::json!({ "main": main.0, "handlers": kinds })
        })
        .collect();

    let mut json = serde_json::json!({
        "pack_version": report.pack_version,
        "mains": report.mains,
        "startable": report.startable,
        "by_reason": by_reason,
        "blocked": blocked,
        "incomplete": incomplete,
        "recovered": recovered,
    });

    if let Some(failed) = &report.failed_execs {
        let failed: Vec<serde_json::Value> = failed
            .iter()
            .map(|((main, kind), count)| {
                serde_json::json!({ "main": main.0, "exec": kind.excel_name(), "count": count })
            })
            .collect();
        json["failed_execs"] = failed.into();
    }

    json.to_string()
}

/// One main's startability: `{"main": 351, "startable": false, "reasons": ["NoSubQuests"]}`.
pub fn render_main_json(main: MainQuestId, startability: &Startability) -> String {
    let reasons: Vec<String> = match startability {
        Startability::Startable => Vec::new(),
        Startability::Blocked(reasons) => reasons.iter().map(describe).collect(),
    };

    serde_json::json!({
        "main": main.0,
        "startable": reasons.is_empty(),
        "reasons": reasons,
    })
    .to_string()
}

pub fn describe(reason: &BlockReason) -> String {
    match reason {
        BlockReason::NoSubQuests => "NoSubQuests".to_owned(),
        BlockReason::NoAcceptData(quest) => format!("NoAcceptData({quest})"),
        BlockReason::NoFinishData(quest) => format!("NoFinishData({quest})"),
        BlockReason::NoExhibitionData(id) => format!("NoExhibitionData({id})"),
        BlockReason::UnknownTypeName(raw) => format!("UnknownTypeName({raw})"),
        BlockReason::Unsupported(kind) => format!("Unsupported({kind:?})"),
        BlockReason::NeedsPlugin { kind, plugin } => format!("NeedsPlugin({kind:?}, {plugin})"),
        BlockReason::HoldsPlayer { step, hold } => format!("HoldsPlayer({step}, {hold:?})"),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        AcceptData, MainQuestRow, OverlaySource, QuestCond, QuestCondType, QuestContent,
        QuestContentType, QuestTables, SubQuestRow, Table, TalkExec, TalkExecType, TalkRow,
        TalkTables, TypeName,
    };
    use open_shen_types::{QuestId, TalkId};

    use super::*;
    use crate::cond::{CondCx, CondHandler};
    use crate::content::ContentHandler;
    use crate::gate::handler::Needs;

    fn holds(_: &CondCx, _: &QuestCond) -> bool {
        true
    }

    static CONDS: &[CondHandler] = &[CondHandler {
        kind: QuestCondType::ActivityOpen,
        needs: Needs::Core,
        provenance: Provenance::Recovered,
        eval: holds,
    }];

    static CONTENTS: &[ContentHandler] = &[ContentHandler {
        kind: QuestContentType::FinishPlot,
        needs: Needs::Core,
        provenance: Provenance::Official,
        update: |_, _, _| None,
        refresh: None,
    }];

    const HANDLERS: Handlers = Handlers { conds: CONDS, contents: CONTENTS, execs: &[] };

    fn cond(kind: QuestCondType) -> QuestCond {
        QuestCond {
            kind: TypeName::Known(kind),
            ..QuestCond::default()
        }
    }

    fn sub(id: u32, main: u32, conds: Vec<QuestCond>) -> SubQuestRow {
        SubQuestRow {
            id: QuestId(id),
            main: MainQuestId(main),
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

    /// 1 plain, 2 recovered twice, 3 unsupported twice plus no accept data, 4 has no sub quests.
    fn pack() -> ResourcePack {
        let mains = (1..=4)
            .map(|id| MainQuestRow { id: MainQuestId(id), ..MainQuestRow::default() })
            .collect();
        let mut bare = sub(302, 3, vec![]);
        bare.accept = None;
        let subs = vec![
            sub(101, 1, vec![]),
            sub(201, 2, vec![cond(QuestCondType::ActivityOpen)]),
            sub(301, 3, vec![cond(QuestCondType::StateEqual)]),
            bare,
            sub(303, 3, vec![cond(QuestCondType::PlayerLevelEqualGreater)]),
        ];
        let mut tables = QuestTables::new(
            Table::from_rows("mains", mains).unwrap(),
            Table::from_rows("subs", subs).unwrap(),
            Table::default(),
            Table::default(),
        );
        let open_state = TalkRow {
            id: TalkId(201),
            quest_id: MainQuestId(2),
            finish_exec: vec![TalkExec {
                kind: TypeName::Known(TalkExecType::ChangeOpenstate),
                params: vec!["6328".into(), "1".into()],
            }],
            ..TalkRow::default()
        };

        tables.talk = TalkTables::new(Table::from_rows("talks", vec![open_state]).unwrap());
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_quest(tables);

        pack
    }

    #[test]
    fn report_counts_each_blocked_main_once_per_reason() {
        let report = report_with(&pack(), &[], &HANDLERS);

        assert_eq!((report.mains, report.startable), (4, 2));
        let blocked: Vec<MainQuestId> = report.blocked.iter().map(|(main, _)| *main).collect();
        assert_eq!(blocked, [MainQuestId(3), MainQuestId(4)]);
        assert_eq!(
            report.by_reason,
            BTreeMap::from([
                (BlockReasonKind::NoSubQuests, 1),
                (BlockReasonKind::NoAcceptData, 1),
                (BlockReasonKind::Unsupported, 1),
            ])
        );
    }

    #[test]
    fn recovered_lists_startable_mains_using_recovered_handlers() {
        let report = report_with(&pack(), &[], &HANDLERS);

        assert_eq!(
            report.recovered,
            [(
                MainQuestId(2),
                vec![
                    HandlerKind::Cond(QuestCondType::ActivityOpen),
                    HandlerKind::TalkExec(TalkExecType::ChangeOpenstate),
                ]
            )]
        );
    }

    #[test]
    fn a_live_report_carries_the_failed_exec_counts() {
        let failures = QuestExecFailures::default();
        failures.record(MainQuestId(1), QuestExecType::SetQuestVar);
        failures.record(MainQuestId(1), QuestExecType::SetQuestVar);
        let mut text = String::new();

        let live = report_live(&pack(), &[], &failures);
        render_text(&live, &mut text);
        let json: serde_json::Value = serde_json::from_str(&render_json(&live)).unwrap();
        let offline: serde_json::Value =
            serde_json::from_str(&render_json(&report(&pack(), &[]))).unwrap();

        let counted = BTreeMap::from([((MainQuestId(1), QuestExecType::SetQuestVar), 2)]);
        assert_eq!(live.failed_execs, Some(counted));
        assert!(
            text.contains("main 1: exec QUEST_EXEC_SET_QUEST_VAR failed 2 times"),
            "{text}"
        );
        assert_eq!(
            json["failed_execs"],
            serde_json::json!([{ "main": 1, "exec": "QUEST_EXEC_SET_QUEST_VAR", "count": 2 }])
        );
        assert!(offline.get("failed_execs").is_none());
    }

    #[test]
    fn json_report_round_trips_its_counts() {
        let report = report_with(&pack(), &[], &HANDLERS);

        let json: serde_json::Value = serde_json::from_str(&render_json(&report)).unwrap();

        assert_eq!(json["pack_version"], "7.2.0");
        assert_eq!(
            (json["mains"].as_u64(), json["startable"].as_u64()),
            (Some(4), Some(2))
        );
        assert_eq!(json["by_reason"]["Unsupported"], 1);
        assert_eq!(json["blocked"][0]["main"], 3);
        assert_eq!(json["blocked"][0]["reasons"].as_array().unwrap().len(), 3);
        assert_eq!(json["recovered"][0]["main"], 2);
    }

    #[test]
    fn one_main_s_json_says_whether_it_starts_and_why_not() {
        let blocked = Startability::Blocked(vec![BlockReason::NoSubQuests]);

        let blocked = render_main_json(MainQuestId(4), &blocked);
        let startable = render_main_json(MainQuestId(1), &Startability::Startable);

        let parse = |text: &str| serde_json::from_str::<serde_json::Value>(text).unwrap();
        assert_eq!(
            parse(&blocked),
            serde_json::json!({ "main": 4, "startable": false, "reasons": ["NoSubQuests"] })
        );
        assert_eq!(
            parse(&startable),
            serde_json::json!({ "main": 1, "startable": true, "reasons": [] })
        );
    }

    #[test]
    fn the_text_report_names_each_blocked_main_and_its_reasons() {
        let report = report_with(&pack(), &[], &HANDLERS);
        let mut text = String::new();

        render_text(&report, &mut text);

        assert!(
            text.contains("4 main quests, 2 startable, 0 of them with gaps, 2 blocked"),
            "{text}"
        );
        assert!(text.contains("main 3: NoAcceptData(302)"), "{text}");
        assert!(text.contains("main 4: NoSubQuests"), "{text}");
    }

    #[test]
    fn the_text_lines_style_the_counts_and_main_ids_as_values() {
        let report = report_with(&pack(), &[], &HANDLERS);

        let lines = render_lines(&report);

        let summary = text!(
            "pack 7.2.0: {mains:value} main quests, {startable:value} startable, \
             {incomplete:value} of them with gaps, {blocked:value} blocked, \
             {recovered:value} recovered",
            mains = 4,
            startable = 2,
            incomplete = 0,
            blocked = 2,
            recovered = 1
        );
        assert_eq!(lines[0], summary);
        let main = text!("main {main:value}: NoSubQuests", main = 4);
        assert!(lines.contains(&main), "{lines:?}");
    }
}
