//! This crate's events reported to player-watcher; a kind without a leaf there is dropped.

use open_shen_ecs::prelude::*;
use open_shen_player_watcher::{Step, WatcherConfig, report_with};
use open_shen_resources::WatcherTriggerType;

use crate::events::{
    BlossomProgressFinished, CityLevelChanged, OfferingLevelChanged, RoutineFinished,
};

pub(crate) fn on_city_level_changed(world: &mut World, event: &CityLevelChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let kind = WatcherTriggerType::CityLevelUp;
    report_with(world, player, kind, event, city_level_up);
}

pub(crate) fn on_offering_level_changed(world: &mut World, event: &OfferingLevelChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let kind = WatcherTriggerType::OfferingLevel;
    report_with(world, player, kind, event, offering_level);
}

pub(crate) fn on_blossom_progress_finished(world: &mut World, event: &BlossomProgressFinished) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let kind = WatcherTriggerType::FinishBlossomProgress;
    report_with(world, player, kind, event, finish_blossom_progress);

    let kind = WatcherTriggerType::FinishSpecifedTypeBlossomNum;
    report_with(world, player, kind, event, finish_blossom_type);
}

pub(crate) fn on_routine_finished(world: &mut World, event: &RoutineFinished) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let kind = WatcherTriggerType::FinishRoutine;
    report_with(world, player, kind, event, finish_routine);
}

/// Official `CityLevelUpWatcher`: city, then the level this step crossed.
fn city_level_up(config: &WatcherConfig, event: &CityLevelChanged) -> Option<Step> {
    let crossed = config.param(0) == Some(event.city_id.0) && config.param(1) == Some(event.level);
    crossed.then_some(Step::Add(1))
}

/// Official `OfferingLevelWatcher`: offering, then the level reached or passed.
fn offering_level(config: &WatcherConfig, event: &OfferingLevelChanged) -> Option<Step> {
    let reached =
        config.param(0) == Some(event.offering_id) && event.level >= config.param(1).unwrap_or(0);
    reached.then_some(Step::Add(1))
}

/// Official `FinishRoutineWatcher`: the routine type.
fn finish_routine(config: &WatcherConfig, event: &RoutineFinished) -> Option<Step> {
    (config.param(0) == Some(event.routine_type)).then_some(Step::Add(1))
}

/// Official `FinishBlossomProgressWatcher`: refresh ids as `"1;2;3"`, none for any.
fn finish_blossom_progress(
    config: &WatcherConfig,
    event: &BlossomProgressFinished,
) -> Option<Step> {
    let mut ids = config.params[0]
        .split(';')
        .filter_map(|id| id.trim().parse().ok())
        .peekable();
    let listed = ids.peek().is_none() || ids.any(|id: u32| id == event.refresh_id);
    listed.then_some(Step::Add(1))
}

/// Official `FinishSpecifiedTypeBlossomWatcher`: a refresh type code.
fn finish_blossom_type(config: &WatcherConfig, event: &BlossomProgressFinished) -> Option<Step> {
    (config.param(0) == Some(event.refresh_type)).then_some(Step::Add(1))
}

#[cfg(test)]
mod tests {
    use open_shen_resources::TypeName;
    use open_shen_types::Uid;

    use super::*;
    use crate::CityId;

    const UID: Uid = Uid(1);

    fn config(kind: WatcherTriggerType, params: [&str; 2]) -> WatcherConfig {
        WatcherConfig {
            trigger: TypeName::Known(kind),
            params: [params[0], params[1], "", "", ""].map(Box::from),
            progress: 1,
        }
    }

    fn city(level: u32) -> CityLevelChanged {
        CityLevelChanged {
            uid: UID,
            city_id: CityId(2),
            level,
        }
    }

    fn offering(offering_id: u32, level: u32) -> OfferingLevelChanged {
        OfferingLevelChanged {
            uid: UID,
            offering_id,
            level,
        }
    }

    fn blossom(refresh_id: u32, refresh_type: u32) -> BlossomProgressFinished {
        BlossomProgressFinished {
            uid: UID,
            refresh_id,
            refresh_type,
        }
    }

    #[test]
    fn a_city_watcher_steps_only_on_the_level_it_names() {
        let watcher = config(WatcherTriggerType::CityLevelUp, ["2", "3"]);

        assert_eq!(city_level_up(&watcher, &city(3)), Some(Step::Add(1)));
        assert_eq!(city_level_up(&watcher, &city(2)), None);
        assert_eq!(city_level_up(&watcher, &city(4)), None);
        let other = config(WatcherTriggerType::CityLevelUp, ["1", "3"]);
        assert_eq!(city_level_up(&other, &city(3)), None);
    }

    #[test]
    fn an_offering_watcher_steps_on_its_level_or_any_above() {
        let watcher = config(WatcherTriggerType::OfferingLevel, ["4", "8"]);

        assert_eq!(
            offering_level(&watcher, &offering(4, 8)),
            Some(Step::Add(1))
        );
        assert_eq!(
            offering_level(&watcher, &offering(4, 9)),
            Some(Step::Add(1))
        );
        assert_eq!(offering_level(&watcher, &offering(4, 7)), None);
        assert_eq!(offering_level(&watcher, &offering(1, 8)), None);
    }

    #[test]
    fn a_blossom_progress_watcher_reads_its_refresh_ids_or_takes_any() {
        let listed = config(WatcherTriggerType::FinishBlossomProgress, ["1;2;20", ""]);
        let any = config(WatcherTriggerType::FinishBlossomProgress, ["", ""]);

        assert_eq!(
            finish_blossom_progress(&listed, &blossom(20, 1)),
            Some(Step::Add(1))
        );
        assert_eq!(finish_blossom_progress(&listed, &blossom(3, 1)), None);
        assert_eq!(
            finish_blossom_progress(&any, &blossom(3, 1)),
            Some(Step::Add(1))
        );
    }

    #[test]
    fn a_blossom_type_watcher_steps_only_on_its_refresh_type() {
        let watcher = config(WatcherTriggerType::FinishSpecifedTypeBlossomNum, ["6", ""]);

        assert_eq!(
            finish_blossom_type(&watcher, &blossom(1, 6)),
            Some(Step::Add(1))
        );
        assert_eq!(finish_blossom_type(&watcher, &blossom(1, 7)), None);
    }
}
