//! `COMBAT_MULTICOND_CONFIG_COMMON`: stage counts a level ability reports, combined per watcher.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::WatcherEventStageNotify;

use tracing::debug;

use crate::api::{Step, apply};
use crate::state::{Vars, WatcherConfig, Watchers};
use crate::table::{TriggerMode, handler, id_set};

/// `["LevelAbility_X:Watcher_Y", "1,2,3", "1", ""]`: the stage set, then a `LogicType` code.
const STAGES_SLOT: usize = 1;
const LOGIC_SLOT: usize = 2;

/// Official `LogicType` codes.
const LOGIC_AND: u32 = 1;
const LOGIC_OR: u32 = 2;

/// Official `CombatMulticondConfigCommonWatcher::tryUpdateProgressImpl`; `None` drops the report.
pub(crate) fn stage_step(
    config: &WatcherConfig,
    vars: &Vars,
    stage: u32,
    add_progress: u32,
) -> Option<Step> {
    let stages = id_set(config, STAGES_SLOT);
    if !stages.contains(&stage) {
        debug!("stage {stage} is not one of the watcher's {stages:?}");
        return None;
    }
    let count = |key: u32| {
        vars.get(&key)
            .map_or(0, |&value| u32::try_from(value).unwrap_or(0))
    };
    let value = count(stage).saturating_add(add_progress);
    let key_value = i32::try_from(value).unwrap_or(i32::MAX);

    let logic = config.params[LOGIC_SLOT].trim().parse::<u32>().ok();
    let combine: fn(u32, u32) -> u32 = match logic {
        Some(LOGIC_AND) => u32::min,
        Some(LOGIC_OR) => u32::max,
        _ => {
            debug!("invalid logic type {logic:?} on a stage watcher");
            return Some(Step::Var {
                key: stage,
                value: key_value,
                then: None,
            });
        }
    };
    let stage_count = |key: u32| if key == stage { value } else { count(key) };
    let progress = stages
        .iter()
        .fold(value, |progress, &key| combine(progress, stage_count(key)));

    Some(Step::Var {
        key: stage,
        value: key_value,
        then: Some(progress),
    })
}

/// Official `onWatcherEventStageNotify`: the watcher of that id, if it is a stage watcher.
pub(crate) fn on_event_stage_notify(
    world: &mut World,
    ctx: &HandlerCtx,
    notify: WatcherEventStageNotify,
) {
    let Some(watchers) = world.get::<Watchers>(ctx.player) else {
        return;
    };
    let mut steps = Vec::new();
    for (id, state) in &watchers.active {
        let kind = state.config.trigger.known().and_then(handler);
        let staged = kind.is_some_and(|entry| matches!(entry.mode, TriggerMode::Stage));
        if id.id != notify.watcher_id || !staged {
            continue;
        }
        let step = stage_step(
            &state.config,
            &state.vars,
            notify.stage,
            notify.add_progress,
        );
        steps.extend(step.map(|step| (*id, step)));
    }

    if steps.is_empty() {
        debug!(
            "no stage watcher {} took stage {}",
            notify.watcher_id, notify.stage
        );
    }
    for (id, step) in steps {
        apply(world, ctx.player, id, step);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::WatcherTriggerType;

    use super::*;
    use crate::state::{WatcherId, WatcherKind};
    use crate::testing::{Harness, config};

    const STAGED: WatcherId = WatcherId::new(WatcherKind::Achievement, 82133);

    fn staged(logic: &str) -> WatcherConfig {
        config(
            WatcherTriggerType::CombatMulticondConfigCommon,
            ["LevelAbility_Test:Watcher_Test", "1,2,3", logic, "", ""],
            1,
        )
    }

    fn vars(counts: &[(u32, i32)]) -> Vars {
        counts.iter().copied().collect()
    }

    #[test]
    fn and_logic_progress_is_the_lowest_stage_count() {
        let all = stage_step(&staged("1"), &vars(&[(1, 1), (2, 1)]), 3, 1);
        let missing = stage_step(&staged("1"), &vars(&[(1, 1)]), 3, 1);

        let all_then = Step::Var {
            key: 3,
            value: 1,
            then: Some(1),
        };
        let missing_then = Step::Var {
            key: 3,
            value: 1,
            then: Some(0),
        };
        assert_eq!(all, Some(all_then));
        assert_eq!(missing, Some(missing_then));
    }

    #[test]
    fn or_logic_progress_is_the_highest_stage_count() {
        let step = stage_step(&staged("2"), &vars(&[(1, 4)]), 2, 2);

        let then = Step::Var {
            key: 2,
            value: 2,
            then: Some(4),
        };
        assert_eq!(step, Some(then));
    }

    #[test]
    fn a_stage_outside_the_set_is_dropped() {
        assert_eq!(stage_step(&staged("1"), &Vars::new(), 4, 1), None);
    }

    #[test]
    fn an_unknown_logic_keeps_the_count_but_not_the_progress() {
        let step = stage_step(&staged("7"), &vars(&[(1, 2)]), 1, 1);

        let kept = Step::Var {
            key: 1,
            value: 3,
            then: None,
        };
        assert_eq!(step, Some(kept));
    }

    fn report(harness: &mut Harness, watcher_id: u32, stage: u32) {
        let notify = WatcherEventStageNotify {
            watcher_id,
            stage,
            add_progress: 1,
            ..Default::default()
        };
        let ctx = harness.ctx();
        harness.run(|world, _| on_event_stage_notify(world, &ctx, notify));
    }

    #[test]
    fn every_stage_reported_finishes_an_and_watcher() {
        let mut harness = Harness::new();
        harness.add(STAGED, &staged("1"));

        report(&mut harness, STAGED.id, 1);
        report(&mut harness, STAGED.id, 2);
        assert_eq!(harness.progress(STAGED).unwrap().cur, 0);

        report(&mut harness, STAGED.id, 3);
        assert_eq!(harness.progress(STAGED).unwrap().cur, 1);
    }

    #[test]
    fn a_stage_report_leaves_other_kinds_alone() {
        let mut harness = Harness::new();
        let tutorial = config(WatcherTriggerType::NewMonster, ["", "", "", "", ""], 1);
        harness.add(STAGED, &tutorial);

        report(&mut harness, STAGED.id, 1);

        assert_eq!(harness.progress(STAGED).unwrap().cur, 0);
    }
}
