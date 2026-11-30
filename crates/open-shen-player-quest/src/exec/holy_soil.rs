//! The post-3.4 holy soil execs, built on assumed readings over `ExecState::holy_soil`.

use open_shen_resources::QuestExec;

use super::{ExecCx, ExecError, ExecParams};
use crate::exec_state::exec_state;

pub(super) fn begin_holy_soil(cx: &mut ExecCx, _: &QuestExec) -> Result<(), ExecError> {
    exec_state(cx.world, cx.player).holy_soil.running = true;
    Ok(())
}

pub(super) fn finish_holy_soil(cx: &mut ExecCx, _: &QuestExec) -> Result<(), ExecError> {
    exec_state(cx.world, cx.player).holy_soil.running = false;
    Ok(())
}

/// `["1003"]`, a `HolySoilMapRegionExcelConfigData` region.
pub(super) fn enable_holy_soil_map_region(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    let region = ExecParams::of(exec).u32(0)?;

    exec_state(cx.world, cx.player)
        .holy_soil
        .regions
        .insert(region);
    Ok(())
}

pub(super) fn disable_holy_soil_map_region(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    let region = ExecParams::of(exec).u32(0)?;

    exec_state(cx.world, cx.player)
        .holy_soil
        .regions
        .remove(&region);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::exec_state::{ExecState, HolySoil};
    use crate::testing::{Harness, MAIN, QUEST, run_exec};

    fn holy_soil(harness: &Harness) -> HolySoil {
        harness
            .world
            .get::<ExecState>(harness.player)
            .map(|state| state.holy_soil.clone())
            .unwrap_or_default()
    }

    #[test]
    fn the_holy_soil_run_switches_on_at_its_begin_and_off_at_its_finish() {
        let mut harness = Harness::new();

        run_exec(&mut harness, QUEST, MAIN, begin_holy_soil, &[]).unwrap();
        let begun = holy_soil(&harness).running;
        run_exec(&mut harness, QUEST, MAIN, finish_holy_soil, &[]).unwrap();

        assert!(begun);
        assert!(!holy_soil(&harness).running);
    }

    #[test]
    fn map_regions_are_enabled_and_disabled_one_by_one() {
        let mut harness = Harness::new();
        let enable = enable_holy_soil_map_region;
        let disable = disable_holy_soil_map_region;

        run_exec(&mut harness, QUEST, MAIN, enable, &["1003"]).unwrap();
        run_exec(&mut harness, QUEST, MAIN, enable, &["1002"]).unwrap();
        run_exec(&mut harness, QUEST, MAIN, disable, &["1003"]).unwrap();
        run_exec(&mut harness, QUEST, MAIN, disable, &["1004"]).unwrap();
        let missing = run_exec(&mut harness, QUEST, MAIN, enable, &[]);

        assert_eq!(holy_soil(&harness).regions, BTreeSet::from([1002]));
        assert!(matches!(missing, Err(ExecError::MissingParam { index: 0 })));
    }
}
