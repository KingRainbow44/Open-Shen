//! This crate's events reported to player-watcher; a kind without a leaf there is dropped.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::prop;
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_watcher::table::{Cx, RefreshFn, id_set};
use open_shen_player_watcher::{
    Step, WatcherConfig, report_with, report_with_cx, set_leaf_refresh,
};
use open_shen_resources::WatcherTriggerType;

use crate::events::{
    BlossomProgressFinished, CityLevelChanged, HuntingOutcome, HuntingSettled,
    OfferingLevelChanged, ReputationRequestFinished, RoutineFinished,
};
use crate::{CityId, city, explore, offering, reputation};

/// The refreshable leaves: a city, offering or reputation level reached earlier counts on add.
pub(crate) fn install_refreshes(world: &mut World) {
    set_leaf_refresh(world, WatcherTriggerType::CityLevelUp, city_level_up_now);
    set_leaf_refresh(world, WatcherTriggerType::OfferingLevel, offering_level_now);
    set_leaf_refresh(
        world,
        WatcherTriggerType::CityReputationLevel,
        city_reputation_level_now,
    );
    for (kind, now) in EXPLORE_PERCENT_KINDS {
        set_leaf_refresh(world, kind, now);
    }
}

/// Recovered kinds on assumed readings (061), each re-read in full on every points add.
const EXPLORE_PERCENT_KINDS: [(WatcherTriggerType, RefreshFn); 3] = [
    (
        WatcherTriggerType::Level1AreaExplorePercent,
        level1_area_explore_percent_now,
    ),
    (
        WatcherTriggerType::MultiSceneLevel1AreaExplorePercent,
        multi_scene_level1_area_explore_percent_now,
    ),
    (
        WatcherTriggerType::MultiAreaExplorePercent,
        multi_area_explore_percent_now,
    ),
];

pub(crate) fn on_explore_points_added(world: &mut World, player: Entity) {
    for (kind, now) in EXPLORE_PERCENT_KINDS {
        report_with_cx(world, player, kind, &now, |cx, config, now| now(cx, config));
    }
}

/// Params `[areas]`, the progress the percent: the listed areas pooled, as the goal's "total".
fn multi_area_explore_percent_now(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    let percent = explore::pooled_areas_percent(cx.world, cx.player, &id_set(config, 0));
    Some(Step::Max(percent))
}

/// Params `[scene, areas, percent]`; `scene` is unread, as area ids are unique across scenes.
fn level1_area_explore_percent_now(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    any_area_reaches(cx, &id_set(config, 1), config.param(2)?)
}

/// Params `[areas, percent]`.
fn multi_scene_level1_area_explore_percent_now(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    any_area_reaches(cx, &id_set(config, 0), config.param(1)?)
}

/// The goal texts read "A, B or C": one listed area alone at the percent finishes it.
fn any_area_reaches(cx: &Cx, areas: &[u32], percent: u32) -> Option<Step> {
    let reaches = |area: &u32| {
        let own = std::slice::from_ref(area);
        explore::pooled_areas_percent(cx.world, cx.player, own) >= percent
    };
    areas.iter().any(reaches).then_some(Step::Max(1))
}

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

    let kind = WatcherTriggerType::FinishSpecifedTypeBlossomClimateMeter;
    let finish = meter_at_finish(world, player, event);
    report_with(world, player, kind, &finish, finish_blossom_climate_meter);

    let kind = WatcherTriggerType::FinishBlossomGroupVariableGt;
    report_with(world, player, kind, event, finish_blossom_group_variable);
}

/// The player's climate meter when a blossom finished, as the seam mirrors it into 054's props.
struct MeterAtFinish {
    refresh_type: u32,
    climate_type: u32,
    meter_hundredths: i64,
}

fn meter_at_finish(
    world: &World,
    player: Entity,
    event: &BlossomProgressFinished,
) -> MeterAtFinish {
    let climate_type = prop(world, player, PlayerProp::CurClimateType);
    MeterAtFinish {
        refresh_type: event.refresh_type,
        climate_type: u32::try_from(climate_type).unwrap_or(0),
        meter_hundredths: prop(world, player, PlayerProp::CurClimateMeter),
    }
}

/// Official `OpenBlossomChestEvent`, by the chest row's refresh type code.
pub(crate) fn report_open_blossom_chest(world: &mut World, player: Entity, refresh_type: u32) {
    let kind = WatcherTriggerType::OpenBlossomChest;
    report_with(world, player, kind, &refresh_type, open_blossom_chest);
}

pub(crate) fn on_reputation_request_finished(world: &mut World, event: &ReputationRequestFinished) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let kind = WatcherTriggerType::CityReputationFinishRequest;
    report_with(world, player, kind, event, finish_request);
}

pub(crate) fn on_routine_finished(world: &mut World, event: &RoutineFinished) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let kind = WatcherTriggerType::FinishRoutine;
    report_with(world, player, kind, event, finish_routine);
}

/// Official `CityReputationLevelup`, raised once per level a gain passes.
pub(crate) fn report_city_reputation_level(
    world: &mut World,
    player: Entity,
    city: CityId,
    level: u32,
) {
    let kind = WatcherTriggerType::CityReputationLevel;
    report_with(world, player, kind, &(city, level), city_reputation_level);
}

/// Official `HuntingFinishWatcher` and `HuntingFailWatcher`: one a bounty, no params.
pub(crate) fn on_hunting_settled(world: &mut World, event: &HuntingSettled) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let kind = match event.outcome {
        HuntingOutcome::Finished => WatcherTriggerType::HuntingFinishNum,
        HuntingOutcome::Failed => WatcherTriggerType::HuntingFailNum,
    };
    report_with(world, player, kind, event, |_, _| Some(Step::Add(1)));
}

/// Official `CityLevelUpWatcher`: city, then the level this step crossed.
fn city_level_up(config: &WatcherConfig, event: &CityLevelChanged) -> Option<Step> {
    let crossed = config.param(0) == Some(event.city_id.0) && config.param(1) == Some(event.level);
    crossed.then_some(Step::Add(1))
}

/// Official `CityLevelUpWatcher::refreshProgressImpl`; a city with no record adds nothing.
fn city_level_up_now(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    if cx.cur != 0 {
        return None;
    }
    let level = city::level(cx.world, cx.player, CityId(config.param(0)?))?;
    (level >= config.param(1)?).then_some(Step::Add(1))
}

/// Official `CityReputationLevelWatcher`: city, then the level reached or passed.
fn city_reputation_level(config: &WatcherConfig, &(city, level): &(CityId, u32)) -> Option<Step> {
    let reached = config.param(0) == Some(city.0) && level >= config.param(1).unwrap_or(0);
    reached.then_some(Step::Add(1))
}

/// Official `CityReputationLevelWatcher` refresh; a city with no record adds nothing.
fn city_reputation_level_now(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    if cx.cur != 0 {
        return None;
    }
    let level = reputation::level(cx.world, cx.player, CityId(config.param(0)?))?;
    (level >= config.param(1).unwrap_or(0)).then_some(Step::Add(1))
}

/// Official `OfferingLevelWatcher::refreshProgressImpl`.
fn offering_level_now(cx: &Cx, config: &WatcherConfig) -> Option<Step> {
    if cx.cur != 0 {
        return None;
    }
    let level = offering::level(cx.world, cx.player, config.param(0)?);
    (level >= config.param(1).unwrap_or(0)).then_some(Step::Add(1))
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

/// Official `OpenBlossomChestWatcher`: refresh type codes as `"1;3"`, none for any.
fn open_blossom_chest(config: &WatcherConfig, refresh_type: &u32) -> Option<Step> {
    listed_or_any(config, *refresh_type).then_some(Step::Add(1))
}

/// Official `CityReputationFinishRequestWatcher`: city ids as `"1;2"`, none for any.
fn finish_request(config: &WatcherConfig, event: &ReputationRequestFinished) -> Option<Step> {
    listed_or_any(config, event.city_id.0).then_some(Step::Add(1))
}

/// Official's id sets in param 0: an empty set takes every id.
fn listed_or_any(config: &WatcherConfig, id: u32) -> bool {
    let listed = id_set(config, 0);
    listed.is_empty() || listed.contains(&id)
}

/// Official `FinishSpecifiedTypeBlossomWatcher`: a refresh type code.
fn finish_blossom_type(config: &WatcherConfig, event: &BlossomProgressFinished) -> Option<Step> {
    (config.param(0) == Some(event.refresh_type)).then_some(Step::Add(1))
}

/// Official `FinishSpecifiedTypeBlossomClimateMeterWatcher`: refresh type, climate type, meter.
fn finish_blossom_climate_meter(config: &WatcherConfig, finish: &MeterAtFinish) -> Option<Step> {
    if config.param(0) != Some(finish.refresh_type) {
        return None;
    }
    let filling = config.param(1).unwrap_or(0) == finish.climate_type;
    let limit = i64::from(config.param(2).unwrap_or(0)) * 100;

    (!filling || finish.meter_hundredths < limit).then_some(Step::Add(1))
}

/// Official `FinishBlossomGroupVariableGTWatcher`: refresh type, variable, least value.
fn finish_blossom_group_variable(
    config: &WatcherConfig,
    event: &BlossomProgressFinished,
) -> Option<Step> {
    if config.param(0) != Some(event.refresh_type) {
        return None;
    }
    let value = *event.group_variables.get(config.params[1].as_ref())?;
    let least: i64 = config.params[2].trim().parse().ok()?;

    (least <= value).then_some(Step::Add(1))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_player_core::basic::set_prop;
    use open_shen_player_watcher::{WatcherId, WatcherKind};
    use open_shen_resources::TypeName;
    use open_shen_types::Uid;

    use super::*;
    use crate::CityId;
    use crate::city::Cities;
    use crate::offering::Offerings;
    use crate::reputation::Reputation;
    use crate::testing::{AREA_1, AREA_2, CITY, Harness, OCULUS, OFFERING_STEP};

    const ACHIEVEMENT: WatcherId = WatcherId::new(WatcherKind::Achievement, 81001);
    const LATER: WatcherId = WatcherId::new(WatcherKind::Achievement, 81002);

    fn add(harness: &mut Harness, id: WatcherId, config: &WatcherConfig) -> u32 {
        let player = harness.player;
        open_shen_player_watcher::add(&mut harness.world, player, id, config);
        harness.settle();
        cur(harness, id)
    }

    fn cur(harness: &Harness, id: WatcherId) -> u32 {
        let progress = open_shen_player_watcher::progress(&harness.world, harness.player, id);
        progress.unwrap().cur
    }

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
            group_variables: BTreeMap::new(),
        }
    }

    #[test]
    fn a_city_watcher_added_after_its_level_counts_it_at_once() {
        let mut harness = Harness::new();
        let mut cities = harness.world.get_mut::<Cities>(harness.player).unwrap();
        cities.0.get_mut(&CityId(CITY)).unwrap().level = 3;
        let kind = WatcherTriggerType::CityLevelUp;

        assert_eq!(add(&mut harness, ACHIEVEMENT, &config(kind, ["1", "3"])), 1);
        assert_eq!(add(&mut harness, LATER, &config(kind, ["1", "4"])), 0);
    }

    #[test]
    fn a_city_level_up_moves_a_live_city_watcher() {
        let mut harness = Harness::new();
        let kind = WatcherTriggerType::CityLevelUp;
        add(&mut harness, ACHIEVEMENT, &config(kind, ["1", "2"]));
        harness.unlock_city_area();
        harness.give(OCULUS, 1);

        harness.levelup_city(1);

        assert_eq!(cur(&harness, ACHIEVEMENT), 1);
    }

    #[test]
    fn an_offering_watcher_added_after_its_level_counts_it_at_once() {
        let mut harness = Harness::new();
        let mut offerings = harness.world.entity_mut(harness.player);
        let mut offerings = offerings.entry::<Offerings>().or_default().into_mut();
        offerings.0.entry(OFFERING_STEP).or_default().level = 4;
        let kind = WatcherTriggerType::OfferingLevel;
        let step = OFFERING_STEP.to_string();

        assert_eq!(
            add(&mut harness, ACHIEVEMENT, &config(kind, [&step, "4"])),
            1
        );
        assert_eq!(add(&mut harness, LATER, &config(kind, [&step, "5"])), 0);
    }

    #[test]
    fn a_reputation_watcher_added_after_its_level_counts_it_at_once() {
        let mut harness = Harness::new();
        let mut reputation = harness.world.entity_mut(harness.player);
        let mut reputation = reputation.entry::<Reputation>().or_default().into_mut();
        reputation.0.entry(CityId(CITY)).or_default().level = 3;
        let kind = WatcherTriggerType::CityReputationLevel;
        let city = CITY.to_string();

        assert_eq!(
            add(&mut harness, ACHIEVEMENT, &config(kind, [&city, "3"])),
            1
        );
        assert_eq!(add(&mut harness, LATER, &config(kind, [&city, "4"])), 0);
    }

    #[test]
    fn a_reputation_level_up_moves_a_live_reputation_watcher() {
        let mut harness = Harness::new();
        let kind = WatcherTriggerType::CityReputationLevel;
        let city = CITY.to_string();
        add(&mut harness, ACHIEVEMENT, &config(kind, [&city, "3"]));
        add(&mut harness, LATER, &config(kind, [&city, "4"]));

        let player = harness.player;
        reputation::add_exp(&mut harness.world, player, CityId(CITY), 250);
        harness.settle();

        assert_eq!((cur(&harness, ACHIEVEMENT), cur(&harness, LATER)), (1, 0));
    }

    #[test]
    fn a_bounty_outcome_moves_only_its_own_hunting_watcher() {
        let mut harness = Harness::new();
        let finish = config(WatcherTriggerType::HuntingFinishNum, ["", ""]);
        let fail = config(WatcherTriggerType::HuntingFailNum, ["", ""]);
        add(&mut harness, ACHIEVEMENT, &finish);
        add(&mut harness, LATER, &fail);

        let failed = HuntingSettled {
            uid: harness.ctx().uid,
            outcome: HuntingOutcome::Failed,
        };
        emit(&mut harness.world, failed);
        harness.settle();

        assert_eq!((cur(&harness, ACHIEVEMENT), cur(&harness, LATER)), (0, 1));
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
    fn a_reputation_watcher_steps_on_its_city_at_or_past_its_level() {
        let watcher = config(WatcherTriggerType::CityReputationLevel, ["2", "8"]);
        let reached = |city, level| city_reputation_level(&watcher, &(CityId(city), level));

        assert_eq!(reached(2, 8), Some(Step::Add(1)));
        assert_eq!(reached(2, 9), Some(Step::Add(1)));
        assert_eq!(reached(2, 7), None);
        assert_eq!(reached(1, 8), None);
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
    fn an_open_blossom_chest_watcher_reads_its_refresh_types_or_takes_any() {
        let listed = config(WatcherTriggerType::OpenBlossomChest, ["1;3", ""]);
        let any = config(WatcherTriggerType::OpenBlossomChest, ["", ""]);

        assert_eq!(open_blossom_chest(&listed, &3), Some(Step::Add(1)));
        assert_eq!(open_blossom_chest(&listed, &2), None);
        assert_eq!(open_blossom_chest(&any, &2), Some(Step::Add(1)));
    }

    #[test]
    fn a_request_watcher_reads_its_cities_or_takes_any() {
        let request = |city| ReputationRequestFinished {
            uid: UID,
            city_id: CityId(city),
            request_id: 1001,
        };
        let listed = config(WatcherTriggerType::CityReputationFinishRequest, ["2;3", ""]);
        let any = config(WatcherTriggerType::CityReputationFinishRequest, ["", ""]);

        assert_eq!(finish_request(&listed, &request(3)), Some(Step::Add(1)));
        assert_eq!(finish_request(&listed, &request(1)), None);
        assert_eq!(finish_request(&any, &request(1)), Some(Step::Add(1)));
    }

    #[test]
    fn a_climate_meter_blossom_watcher_steps_unless_that_meter_reached_its_param() {
        let watcher = WatcherConfig {
            trigger: TypeName::Known(WatcherTriggerType::FinishSpecifedTypeBlossomClimateMeter),
            params: ["7", "1", "20", "", ""].map(Box::from),
            progress: 5,
        };
        let finish = |refresh_type, climate_type, meter_hundredths| MeterAtFinish {
            refresh_type,
            climate_type,
            meter_hundredths,
        };
        let step = |at: MeterAtFinish| finish_blossom_climate_meter(&watcher, &at);

        assert_eq!(step(finish(7, 1, 1999)), Some(Step::Add(1)));
        assert_eq!(step(finish(7, 1, 2000)), None);
        assert_eq!(step(finish(7, 2, 9000)), Some(Step::Add(1)));
        assert_eq!(step(finish(7, 0, 0)), Some(Step::Add(1)));
        assert_eq!(step(finish(6, 1, 0)), None);
    }

    #[test]
    fn a_blossom_finish_reads_the_climate_meter_from_the_props() {
        let mut harness = Harness::new();
        let watcher = WatcherConfig {
            trigger: TypeName::Known(WatcherTriggerType::FinishSpecifedTypeBlossomClimateMeter),
            params: ["7", "1", "20", "", ""].map(Box::from),
            progress: 5,
        };
        add(&mut harness, ACHIEVEMENT, &watcher);
        let (world, player) = (&mut harness.world, harness.player);
        set_prop(world, player, PlayerProp::CurClimateType, 1);
        set_prop(world, player, PlayerProp::CurClimateMeter, 2500);

        let finished = BlossomProgressFinished {
            uid: crate::testing::UID,
            ..blossom(1, 7)
        };

        on_blossom_progress_finished(&mut harness.world, &finished);
        harness.settle();
        assert_eq!(cur(&harness, ACHIEVEMENT), 0);

        set_prop(
            &mut harness.world,
            player,
            PlayerProp::CurClimateMeter,
            1000,
        );
        on_blossom_progress_finished(&mut harness.world, &finished);
        harness.settle();
        assert_eq!(cur(&harness, ACHIEVEMENT), 1);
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

    #[test]
    fn a_group_variable_watcher_needs_its_refresh_type_and_the_variable_at_least_its_value() {
        let watcher = WatcherConfig {
            trigger: TypeName::Known(WatcherTriggerType::FinishBlossomGroupVariableGt),
            params: ["10", "BombTypeB", "3", "", ""].map(Box::from),
            progress: 2,
        };
        let finished = |refresh_type, bombs: Option<i64>| BlossomProgressFinished {
            group_variables: bombs
                .map(|count| ("BombTypeB".to_owned(), count))
                .into_iter()
                .collect(),
            ..blossom(1, refresh_type)
        };

        let at = finish_blossom_group_variable(&watcher, &finished(10, Some(3)));
        assert_eq!(at, Some(Step::Add(1)));
        let above = finish_blossom_group_variable(&watcher, &finished(10, Some(4)));
        assert_eq!(above, Some(Step::Add(1)));
        assert_eq!(
            finish_blossom_group_variable(&watcher, &finished(10, Some(2))),
            None
        );
        assert_eq!(
            finish_blossom_group_variable(&watcher, &finished(6, Some(3))),
            None
        );
        assert_eq!(
            finish_blossom_group_variable(&watcher, &finished(10, None)),
            None
        );
    }

    #[test]
    fn a_finished_blossom_moves_its_group_variable_watcher() {
        let mut harness = Harness::new();
        let watcher = WatcherConfig {
            trigger: TypeName::Known(WatcherTriggerType::FinishBlossomGroupVariableGt),
            params: ["6", "remainingHeat", "3", "", ""].map(Box::from),
            progress: 5,
        };
        add(&mut harness, ACHIEVEMENT, &watcher);

        let finished = BlossomProgressFinished {
            uid: crate::testing::UID,
            group_variables: BTreeMap::from([("remainingHeat".to_owned(), 3)]),
            ..blossom(1, 6)
        };
        on_blossom_progress_finished(&mut harness.world, &finished);
        harness.settle();

        assert_eq!(cur(&harness, ACHIEVEMENT), 1);
    }

    fn explore_watcher(
        kind: WatcherTriggerType,
        params: [&str; 3],
        progress: u32,
    ) -> WatcherConfig {
        WatcherConfig {
            trigger: TypeName::Known(kind),
            params: [params[0], params[1], params[2], "", ""].map(Box::from),
            progress,
        }
    }

    fn explore(harness: &mut Harness, area_id: u32, points: u32) {
        let player = harness.player;
        crate::explore::add_points(&mut harness.world, player, area_id, points);
        harness.settle();
    }

    #[test]
    fn a_multi_area_watcher_shows_its_areas_pooled_percent() {
        let mut harness = Harness::new();
        let kind = WatcherTriggerType::MultiAreaExplorePercent;
        add(
            &mut harness,
            ACHIEVEMENT,
            &explore_watcher(kind, ["1,2", "", ""], 40),
        );

        explore(&mut harness, AREA_1, 30);
        let partial = cur(&harness, ACHIEVEMENT);
        explore(&mut harness, AREA_2, 20);
        explore(&mut harness, 7, 900);

        assert_eq!(partial, 24);
        assert_eq!(cur(&harness, ACHIEVEMENT), 40);
    }

    #[test]
    fn a_level1_area_watcher_needs_one_listed_area_at_its_percent() {
        let mut harness = Harness::new();
        let kind = WatcherTriggerType::Level1AreaExplorePercent;
        add(
            &mut harness,
            ACHIEVEMENT,
            &explore_watcher(kind, ["3", "1,2", "40"], 1),
        );

        explore(&mut harness, AREA_1, 39);
        explore(&mut harness, AREA_2, 9);
        let below = cur(&harness, ACHIEVEMENT);
        explore(&mut harness, AREA_2, 1);

        assert_eq!(below, 0);
        assert_eq!(cur(&harness, ACHIEVEMENT), 1);
    }

    #[test]
    fn a_multi_scene_level1_area_watcher_reads_its_areas_then_its_percent() {
        let mut harness = Harness::new();
        let kind = WatcherTriggerType::MultiSceneLevel1AreaExplorePercent;
        add(
            &mut harness,
            ACHIEVEMENT,
            &explore_watcher(kind, ["1,2", "40", ""], 1),
        );

        explore(&mut harness, AREA_1, 39);
        let below = cur(&harness, ACHIEVEMENT);
        explore(&mut harness, AREA_1, 1);

        assert_eq!(below, 0);
        assert_eq!(cur(&harness, ACHIEVEMENT), 1);
    }

    #[test]
    fn an_explore_percent_watcher_added_later_counts_the_points_already_earned() {
        let mut harness = Harness::new();
        explore(&mut harness, AREA_1, 50);
        let multi = WatcherTriggerType::MultiAreaExplorePercent;
        let level1 = WatcherTriggerType::Level1AreaExplorePercent;

        let pooled = add(
            &mut harness,
            ACHIEVEMENT,
            &explore_watcher(multi, ["1,2", "", ""], 60),
        );
        let reached = add(
            &mut harness,
            LATER,
            &explore_watcher(level1, ["3", "1", "50"], 1),
        );

        assert_eq!((pooled, reached), (40, 1));
    }
}
