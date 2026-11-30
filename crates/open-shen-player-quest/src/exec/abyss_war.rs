//! The post-3.4 Abyss war execs, built on assumed readings over `ExecState::abyss_war`.

use open_shen_ecs::prelude::*;
use open_shen_resources::QuestExec;

use super::{ExecCx, ExecError, ExecParams};
use crate::exec_state::{AbyssWar, exec_state};

/// `["114,126,127", "1"]`: each listed level takes the state.
pub(super) fn set_abyss_war_level_state(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let levels = params.list(0, &[','])?;
    let state = params.u32(1)?;

    let mut held = exec_state(cx.world, cx.player);
    for level in levels {
        held.abyss_war.levels.insert(level, state);
    }
    Ok(())
}

/// `["20238002", "4"]`: a limit region, then its state.
pub(super) fn set_abyss_war_limit_region_state(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let (region, state) = (params.u32(0)?, params.u32(1)?);

    exec_state(cx.world, cx.player)
        .abyss_war
        .regions
        .insert(region, state);
    Ok(())
}

/// `["1002", "100,130"]` adds a draw between both ends; `["1002", "1", "150,150", "-300,-200"]`
/// draws from the first range when its flag is 1, else from the second.
pub(super) fn add_abyss_war_account_data(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let key = params.u32(0)?;
    let range = match exec.params.len() {
        2 => 1,
        _ if params.flag(1)? => 2,
        _ => 3,
    };
    let ends = params.signed_list(range, &[','])?;
    let &[low, high] = ends.as_slice() else {
        return Err(params.bad(range, "two ends"));
    };

    let added = draw(&mut cx.world.resource_mut(), low, high);
    let mut held = exec_state(cx.world, cx.player);
    let value = held.abyss_war.account.entry(key).or_default();
    *value = value.saturating_add(added);
    Ok(())
}

pub(super) fn clear_abyss_war_data(cx: &mut ExecCx, _: &QuestExec) -> Result<(), ExecError> {
    exec_state(cx.world, cx.player).abyss_war = AbyssWar::default();
    Ok(())
}

/// Both ends included, reversed ends swapped, as official `RandomUtils::rand`.
fn draw(rng: &mut WorldRng, first: i32, second: i32) -> i64 {
    let (low, high) = (first.min(second), first.max(second));
    let span = high.abs_diff(low);
    i64::from(low) + i64::from(rng.range(0..=span))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::exec_state::ExecState;
    use crate::testing::{Harness, MAIN, QUEST, run_exec};

    fn abyss_war(harness: &Harness) -> AbyssWar {
        harness
            .world
            .get::<ExecState>(harness.player)
            .map(|state| state.abyss_war.clone())
            .unwrap_or_default()
    }

    #[test]
    fn the_level_and_region_execs_set_each_named_state() {
        let mut harness = Harness::new();
        let set_level = set_abyss_war_level_state;
        let set_region = set_abyss_war_limit_region_state;

        run_exec(&mut harness, QUEST, MAIN, set_level, &["114,126", "1"]).unwrap();
        run_exec(&mut harness, QUEST, MAIN, set_level, &["126", "4"]).unwrap();
        run_exec(&mut harness, QUEST, MAIN, set_region, &["20238002", "2"]).unwrap();
        let bad = run_exec(&mut harness, QUEST, MAIN, set_level, &["114,x", "1"]);
        let short = run_exec(&mut harness, QUEST, MAIN, set_region, &["20238002"]);

        let held = abyss_war(&harness);
        assert_eq!(held.levels, BTreeMap::from([(114, 1), (126, 4)]));
        assert_eq!(held.regions, BTreeMap::from([(20238002, 2)]));
        assert!(matches!(bad, Err(ExecError::BadParam { index: 0, .. })));
        assert!(matches!(short, Err(ExecError::MissingParam { index: 1 })));
    }

    #[test]
    fn account_data_adds_a_draw_between_the_ends_of_its_range() {
        let mut harness = Harness::new();
        let add = add_abyss_war_account_data;

        run_exec(&mut harness, QUEST, MAIN, add, &["1001", "18,18"]).unwrap();
        run_exec(&mut harness, QUEST, MAIN, add, &["1001", "-25,-25"]).unwrap();
        for _ in 0..50 {
            run_exec(&mut harness, QUEST, MAIN, add, &["1002", "1,3"]).unwrap();
        }

        let account = abyss_war(&harness).account;
        assert_eq!(account.get(&1001), Some(&-7));
        let drawn = account[&1002];
        assert!((50..=150).contains(&drawn) && drawn != 50 && drawn != 150);
    }

    #[test]
    fn a_flagged_account_add_takes_its_first_range_on_1_and_its_second_on_0() {
        let mut harness = Harness::new();
        let add = add_abyss_war_account_data;

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            add,
            &["1003", "1", "2880,2880", "-5,-5"],
        )
        .unwrap();
        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            add,
            &["1004", "0", "1,1", "-3,-3"],
        )
        .unwrap();
        let uneven = run_exec(&mut harness, QUEST, MAIN, add, &["1002", "1,2,3"]);
        let bad_flag = run_exec(&mut harness, QUEST, MAIN, add, &["1002", "2", "1,1", "0,0"]);

        let account = abyss_war(&harness).account;
        assert_eq!(account, BTreeMap::from([(1003, 2880), (1004, -3)]));
        assert!(matches!(uneven, Err(ExecError::BadParam { index: 1, .. })));
        assert!(matches!(
            bad_flag,
            Err(ExecError::BadParam { index: 1, .. })
        ));
    }

    #[test]
    fn clearing_the_abyss_war_empties_every_map() {
        let mut harness = Harness::new();
        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            set_abyss_war_level_state,
            &["1", "4"],
        )
        .unwrap();
        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            add_abyss_war_account_data,
            &["1001", "3,3"],
        )
        .unwrap();

        run_exec(&mut harness, QUEST, MAIN, clear_abyss_war_data, &[]).unwrap();

        assert_eq!(abyss_war(&harness), AbyssWar::default());
    }
}
