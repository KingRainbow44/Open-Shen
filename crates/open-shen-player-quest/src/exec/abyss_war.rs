//! The post-3.4 Abyss war execs, built on assumed readings over `ExecState::abyss_war`.

use open_shen_ecs::prelude::*;
use open_shen_resources::QuestExec;
use tracing::warn;

use super::{ExecCx, ExecError, ExecParams};
use crate::content::ContentEvent;
use crate::exec_state::{AbyssWar, AbyssWarMap, exec_state, set_abyss_war_state};
use crate::trigger::update;

/// `["114,126,127", "1"]`: each listed level takes the state.
pub(super) fn set_abyss_war_level_state(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let levels = params.list(0, &[','])?;
    let state = params.u32(1)?;

    set_abyss_war_state(cx.world, cx.player, AbyssWarMap::Level, &levels, state);

    Ok(())
}

/// `["20238002", "4"]`: a limit region, then its state.
pub(super) fn set_abyss_war_limit_region_state(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let (region, state) = (params.u32(0)?, params.u32(1)?);
    set_abyss_war_state(
        cx.world,
        cx.player,
        AbyssWarMap::LimitRegion,
        &[region],
        state,
    );
    Ok(())
}

/// `["1002", "100,130"]` adds a draw between both ends and tells the client; four params: unbuilt.
pub(super) fn add_abyss_war_account_data(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let key = params.u32(0)?;
    if exec.params.len() > 2 {
        warn!(
            "account add {:?}: what picks its range is unknown, skipped",
            exec.params
        );
        return Ok(());
    }
    let ends = params.signed_list(1, &[','])?;
    let &[low, high] = ends.as_slice() else {
        return Err(params.bad(1, "two ends"));
    };

    let added = draw(&mut cx.world.resource_mut(), low, high);
    let mut held = exec_state(cx.world, cx.player);
    let value = held.abyss_war.account.entry(key).or_default();
    *value = value.saturating_add(added);

    crate::abyss_war::notify_changed(cx.world, cx.player);
    Ok(())
}

pub(super) fn clear_abyss_war_data(cx: &mut ExecCx, _: &QuestExec) -> Result<(), ExecError> {
    exec_state(cx.world, cx.player).abyss_war = AbyssWar::default();
    crate::abyss_war::notify_changed(cx.world, cx.player);
    update(cx.world, cx.player, ContentEvent::ExecState);
    Ok(())
}

/// Assumed: the values go out unchanged; what official changes at the finish is unknown.
pub(super) fn finish_abyss_war_account_performance(
    cx: &mut ExecCx,
    _: &QuestExec,
) -> Result<(), ExecError> {
    crate::abyss_war::notify_changed(cx.world, cx.player);
    Ok(())
}

/// Assumed: both ends included, reversed ends swapped.
fn draw(rng: &mut WorldRng, first: i32, second: i32) -> i64 {
    let (low, high) = (first.min(second), first.max(second));
    let span = high.abs_diff(low);
    i64::from(low) + i64::from(rng.range(0..=span))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_proto::{Packet, game as wire};

    use super::*;
    use crate::api;
    use crate::exec_state::{ABYSS_WAR_STARTED, ExecState};
    use crate::gate::Gate;
    use crate::ops::{AcceptSource, QuestOp};
    use crate::state::QuestState;
    use crate::testing::{
        ABYSS_LEVEL_QUEST, ABYSS_REGION_QUEST, Harness, MAIN, QUEST, of, run_exec,
    };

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
    fn starting_a_level_or_region_finishes_the_step_waiting_on_it() {
        let mut harness = Harness::new();
        for quest in [ABYSS_LEVEL_QUEST, ABYSS_REGION_QUEST] {
            harness.push(QuestOp::Accept {
                quest,
                source: AcceptSource::Gm,
                gate: Gate::Skip,
            });
        }
        let (level, region) = (AbyssWarMap::Level, AbyssWarMap::LimitRegion);
        let started = ABYSS_WAR_STARTED;

        set_abyss_war_state(&mut harness.world, harness.player, level, &[10], 2);
        set_abyss_war_state(
            &mut harness.world,
            harness.player,
            region,
            &[20238010],
            started,
        );
        harness.settle();
        let waiting = [ABYSS_LEVEL_QUEST, ABYSS_REGION_QUEST]
            .map(|quest| api::state(&harness.world, harness.player, quest));
        set_abyss_war_state(&mut harness.world, harness.player, level, &[9, 10], started);
        set_abyss_war_state(
            &mut harness.world,
            harness.player,
            region,
            &[20238015],
            started,
        );
        harness.settle();

        assert_eq!(waiting, [QuestState::Unfinished; 2]);
        for quest in [ABYSS_LEVEL_QUEST, ABYSS_REGION_QUEST] {
            let now = api::state(&harness.world, harness.player, quest);
            assert_eq!(now, QuestState::Finished);
        }
        let held = abyss_war(&harness);
        assert_eq!(held.levels, BTreeMap::from([(9, 3), (10, 3)]));
        assert_eq!(held.regions, BTreeMap::from([(20238010, 3), (20238015, 3)]));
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
    fn the_four_param_account_add_is_skipped_unbuilt() {
        let mut harness = Harness::new();
        let add = add_abyss_war_account_data;

        let four = run_exec(
            &mut harness,
            QUEST,
            MAIN,
            add,
            &["1003", "1", "2880,2880", "-2880,-2880"],
        );
        let uneven = run_exec(&mut harness, QUEST, MAIN, add, &["1002", "1,2,3"]);

        assert!(four.is_ok());
        assert!(abyss_war(&harness).account.is_empty());
        assert!(matches!(uneven, Err(ExecError::BadParam { index: 1, .. })));
    }

    fn account_values(sent: &[Packet]) -> Vec<Vec<(u32, i32)>> {
        let notifies: Vec<wire::QuestAbyssWarDataNotify> = of(sent);
        let pairs = |notify: &wire::QuestAbyssWarDataNotify| {
            let entries = notify.account_info_list.iter();
            entries.map(|entry| (entry.r#type, entry.value)).collect()
        };
        notifies.iter().map(pairs).collect()
    }

    #[test]
    fn adding_account_data_tells_the_client_the_new_value() {
        let mut harness = Harness::new();
        let add = add_abyss_war_account_data;
        run_exec(&mut harness, QUEST, MAIN, add, &["1005", "1,1"]).unwrap();
        harness.sent();

        run_exec(&mut harness, QUEST, MAIN, add, &["1005", "-2,-2"]).unwrap();

        assert_eq!(account_values(&harness.sent()), [vec![(1005, -1)]]);
    }

    #[test]
    fn finishing_the_account_performance_sends_the_account_values() {
        let mut harness = Harness::new();
        let add = add_abyss_war_account_data;
        run_exec(&mut harness, QUEST, MAIN, add, &["1002", "150,150"]).unwrap();
        run_exec(&mut harness, QUEST, MAIN, add, &["1006", "2,2"]).unwrap();
        harness.sent();

        let finish = finish_abyss_war_account_performance;
        run_exec(&mut harness, QUEST, MAIN, finish, &[]).unwrap();

        let account = abyss_war(&harness).account;
        assert_eq!(account, BTreeMap::from([(1002, 150), (1006, 2)]));
        let sent = account_values(&harness.sent());
        assert_eq!(sent, [vec![(1002, 150), (1006, 2)]]);
    }

    #[test]
    fn clearing_the_abyss_war_empties_every_map_and_tells_the_client() {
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
        harness.sent();

        run_exec(&mut harness, QUEST, MAIN, clear_abyss_war_data, &[]).unwrap();

        assert_eq!(abyss_war(&harness), AbyssWar::default());
        let sent: Vec<wire::QuestAbyssWarDataNotify> = of(&harness.sent());
        assert_eq!(sent, [wire::QuestAbyssWarDataNotify::default()]);
    }
}
