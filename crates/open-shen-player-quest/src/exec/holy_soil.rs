//! The post-3.4 holy soil execs, built on assumed readings over `ExecState::holy_soil`.

use open_shen_resources::QuestExec;

use super::{ExecCx, ExecError, ExecParams};
use crate::exec::state::exec_state;
use crate::tables;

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
    set_map_region(cx, exec, true)
}

pub(super) fn disable_holy_soil_map_region(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    set_map_region(cx, exec, false)
}

/// A region's row says whether it starts enabled.
///
/// Only a state differing from that is kept.
fn set_map_region(cx: &mut ExecCx, exec: &QuestExec, enabled: bool) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let region = params.u32(0)?;
    let data = tables(cx.world);
    let Some(row) = data.quest().holy_soil_regions.get(region) else {
        return Err(params.bad(0, "a holy soil map region"));
    };

    let mut state = exec_state(cx.world, cx.player);
    if enabled == row.enabled_by_default {
        state.holy_soil.regions.remove(&region);
    } else {
        state.holy_soil.regions.insert(region, enabled);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::exec::state::{ExecState, HolySoil};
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
    fn a_map_region_keeps_only_a_state_its_row_does_not_start_with() {
        let mut harness = Harness::new();
        let enable = enable_holy_soil_map_region;
        let disable = disable_holy_soil_map_region;

        run_exec(&mut harness, QUEST, MAIN, enable, &["1003"]).unwrap();
        run_exec(&mut harness, QUEST, MAIN, disable, &["1002"]).unwrap();
        run_exec(&mut harness, QUEST, MAIN, disable, &["1003"]).unwrap();
        run_exec(&mut harness, QUEST, MAIN, enable, &["1001"]).unwrap();
        let unknown = run_exec(&mut harness, QUEST, MAIN, enable, &["1004"]);
        let missing = run_exec(&mut harness, QUEST, MAIN, enable, &[]);

        assert_eq!(holy_soil(&harness).regions, BTreeMap::from([(1002, false)]));
        assert!(matches!(unknown, Err(ExecError::BadParam { index: 0, .. })));
        assert!(matches!(missing, Err(ExecError::MissingParam { index: 0 })));
    }
}
