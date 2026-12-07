//! Which trigger types the pack's global watchers use and whether this build moves them.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use open_shen_resources::{ResourcePack, TypeName, WatcherTriggerType};

use crate::table::{Provenance, handler};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeReport {
    pub trigger: TypeName<WatcherTriggerType>,
    /// Rows not marked `isDisuse`.
    pub rows: usize,
    /// `None` when its watchers never progress.
    pub provenance: Option<Provenance>,
}

/// One line per trigger type, in type order.
///
/// Names this build cannot parse come last.
pub fn report(pack: &ResourcePack) -> Vec<TypeReport> {
    let mut rows: BTreeMap<TypeName<WatcherTriggerType>, usize> = BTreeMap::new();
    for row in pack.watcher().globals.iter().filter(|row| !row.is_disuse) {
        *rows.entry(row.trigger_config.trigger.clone()).or_default() += 1;
    }

    rows.into_iter()
        .map(|(trigger, rows)| TypeReport {
            provenance: trigger
                .known()
                .and_then(handler)
                .map(|entry| entry.provenance),
            trigger,
            rows,
        })
        .collect()
}

/// A summary line, then `TRIGGER_DO_COOK: 24 rows, unsupported` per type.
pub fn render_text(pack_version: &str, lines: &[TypeReport], out: &mut String) {
    let rows: usize = lines.iter().map(|line| line.rows).sum();
    let stuck: usize = lines
        .iter()
        .filter(|line| line.provenance.is_none())
        .map(|line| line.rows)
        .sum();
    let types = lines.len();
    let _ = writeln!(
        out,
        "pack {pack_version}: {rows} global watchers in {types} trigger types, {stuck} never progress"
    );

    for line in lines {
        let provenance = line
            .provenance
            .map_or("unsupported".to_owned(), |provenance| {
                format!("{provenance:?}")
            });
        let _ = writeln!(
            out,
            "{}: {} rows, {provenance}",
            name(&line.trigger),
            line.rows
        );
    }
}

/// `{"pack_version", "types": [{"trigger", "rows", "provenance"}]}`, provenance null when none.
pub fn render_json(pack_version: &str, lines: &[TypeReport]) -> String {
    let types: Vec<serde_json::Value> = lines
        .iter()
        .map(|line| {
            let provenance = line.provenance.map(|provenance| format!("{provenance:?}"));
            serde_json::json!({
                "trigger": name(&line.trigger),
                "rows": line.rows,
                "provenance": provenance,
            })
        })
        .collect();

    serde_json::json!({ "pack_version": pack_version, "types": types }).to_string()
}

fn name(trigger: &TypeName<WatcherTriggerType>) -> &str {
    match trigger {
        TypeName::Known(kind) => kind.excel_name(),
        TypeName::Unknown(raw) => raw,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::test_pack;

    #[test]
    fn the_report_counts_live_rows_and_marks_unsupported_types() {
        let lines = report(&test_pack());

        let obtain = lines
            .iter()
            .find(|line| line.trigger == TypeName::Known(WatcherTriggerType::ObtainMaterialNum))
            .unwrap();
        assert_eq!(obtain.provenance, Some(Provenance::Official));
        assert!(obtain.rows >= 1);
        let unsupported = lines
            .iter()
            .find(|line| {
                line.trigger
                    == TypeName::Known(
                        WatcherTriggerType::ActivityChannellerSlabFinishAllOneoffDungeon,
                    )
            })
            .unwrap();
        assert_eq!(unsupported.provenance, None);
    }

    #[test]
    fn the_text_report_counts_rows_that_never_progress() {
        let lines = report(&test_pack());
        let mut text = String::new();

        render_text("7.2.0", &lines, &mut text);

        assert!(
            text.starts_with("pack 7.2.0: 6 global watchers in 3 trigger types, 1 never progress"),
            "{text}"
        );
        assert!(
            text.contains("TRIGGER_OBTAIN_MATERIAL_NUM: 4 rows, Official"),
            "{text}"
        );
        assert!(
            text.contains(
                "TRIGGER_ACTIVITY_CHANNELLER_SLAB_FINISH_ALL_ONEOFF_DUNGEON: 1 rows, unsupported"
            ),
            "{text}"
        );
    }

    #[test]
    fn the_json_report_names_each_type_and_its_provenance() {
        let lines = report(&test_pack());

        let json: serde_json::Value = serde_json::from_str(&render_json("7.2.0", &lines)).unwrap();

        assert_eq!(json["pack_version"], "7.2.0");
        let types = json["types"].as_array().unwrap();
        assert_eq!(types.len(), 3);
        let unsupported = types
            .iter()
            .find(|line| {
                line["trigger"] == "TRIGGER_ACTIVITY_CHANNELLER_SLAB_FINISH_ALL_ONEOFF_DUNGEON"
            })
            .unwrap();
        assert_eq!(unsupported["rows"], 1);
        assert!(unsupported["provenance"].is_null());
    }
}
