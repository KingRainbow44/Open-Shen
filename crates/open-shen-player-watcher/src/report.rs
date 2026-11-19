//! Which trigger types the pack's global watchers use and whether this build moves them.

use std::collections::BTreeMap;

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

/// One line per trigger type, in type order; names this build cannot parse come last.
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
        let gacha = lines
            .iter()
            .find(|line| line.trigger == TypeName::Known(WatcherTriggerType::GachaNum))
            .unwrap();
        assert_eq!(gacha.provenance, None);
    }
}
