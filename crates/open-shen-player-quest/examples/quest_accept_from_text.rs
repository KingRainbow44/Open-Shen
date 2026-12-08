//! Calibrates the text rules on the 3.4 mains, then writes rows for rowless steps.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt::Write as _;
use std::fs;

use open_shen_player_quest::analysis::shape::accept_text::{
    Calibration, InferredRow, MainKind, Method, Rule, TextFacts, calibrate, infer, main_kind,
    render_row,
};
use open_shen_player_quest::analysis::shape::{render_text, shape};
use open_shen_resources::formula::accept_cycle::cycles;
use open_shen_resources::{Area, PackDir, QuestTables, ResourcePack, ResourcesConfig};
use open_shen_types::MainQuestId;

const USAGE: &str =
    "usage: quest_accept_from_text <pack directory or zip> <facts.json> [rows.json]";

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let (Some(pack), Some(facts)) = (args.next(), args.next()) else {
        return Err(USAGE.into());
    };

    let out = args.next();

    let pack = PackDir::open(&ResourcesConfig { path: pack.into() })?;
    let data = ResourcePack::load_from(&pack, &[Area::Quest])?;
    let tables = data.quest();
    let facts: TextFacts = serde_json::from_slice(&fs::read(facts)?)?;

    let mut report = String::new();
    render_pack(tables, &mut report);

    let calibration = calibrate(tables, &facts);
    render_calibration(&calibration, &mut report);

    let text_only = infer(tables, &facts, Method::TextOnly, &calibration);
    let rows = infer(tables, &facts, Method::TextAndWiki, &calibration);
    let _ = writeln!(
        report,
        "{} rows from the client's text alone",
        text_only.len()
    );
    render_rows(tables, &rows, &mut report);
    print!("{report}");

    if let Some(out) = out {
        let lines: Vec<String> = rows.iter().map(render_row).collect();
        fs::write(out, lines.join(",\n") + "\n")?;
    }

    Ok(())
}

/// The pack's accept cycles and shape summary, to compare a pack built with the rows against.
fn render_pack(tables: &QuestTables, out: &mut String) {
    let mut summary = String::new();
    render_text(&shape(tables), &mut summary);
    let first = summary.lines().next().unwrap_or_default();

    let found = cycles(tables);
    let mains: BTreeSet<u32> = found
        .iter()
        .flatten()
        .filter_map(|event| tables.subs.get(event.quest()).map(|sub| sub.main.0))
        .collect();

    let _ = writeln!(out, "pack: {} accept cycles, {first}", found.len());
    let _ = writeln!(out, "mains in a cycle: {mains:?}");
}

fn render_calibration(calibration: &Calibration, out: &mut String) {
    let _ = writeln!(
        out,
        "calibration: rule, kind, source, exact, wrong, skipped, trusted"
    );
    for (&(rule, kind, source), tally) in &calibration.cells {
        let _ = writeln!(
            out,
            "  {rule:?} {kind:?} {source:?}: {} {} {} {}",
            tally.exact,
            tally.wrong,
            tally.skipped,
            if tally.trusted() { "yes" } else { "no" }
        );
    }
}

/// Rows by rule, kind and source, then the mains whose every step now has a row.
fn render_rows(tables: &QuestTables, rows: &[InferredRow], out: &mut String) {
    let mut counts: BTreeMap<(Rule, MainKind, String), usize> = BTreeMap::new();
    for row in rows {
        let key = (
            row.rule,
            main_kind(tables, row.main),
            format!("{:?}", row.source),
        );
        *counts.entry(key).or_default() += 1;
    }

    let _ = writeln!(out, "{} rows", rows.len());
    for ((rule, kind, source), count) in counts {
        let _ = writeln!(out, "  {rule:?} {kind:?} {source}: {count}");
    }

    let filled: BTreeSet<_> = rows.iter().map(|row| row.quest).collect();
    let mut startable: BTreeMap<MainKind, Vec<MainQuestId>> = BTreeMap::new();
    let touched: BTreeSet<MainQuestId> = rows.iter().map(|row| row.main).collect();
    for main in touched {
        let complete = tables.subs_of(main).iter().all(|quest| {
            filled.contains(quest)
                || tables
                    .subs
                    .get(*quest)
                    .is_some_and(|sub| sub.accept.is_some())
        });
        if complete {
            startable
                .entry(main_kind(tables, main))
                .or_default()
                .push(main);
        }
    }

    for (kind, mains) in startable {
        let ids: Vec<String> = mains.iter().map(|main| main.0.to_string()).collect();
        let _ = writeln!(
            out,
            "every step with a row, {kind:?}, {}: {}",
            mains.len(),
            ids.join(" ")
        );
    }
}
