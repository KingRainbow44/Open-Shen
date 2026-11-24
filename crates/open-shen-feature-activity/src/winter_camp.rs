//! Official `WinterCampActivity`, reduced to its explore and battle stages and the snow drifts.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_proto::game::ActionReasonType;
use open_shen_resources::formula::drop;
use open_shen_resources::{
    NewActivityType, WinterCampBattleRow, WinterCampExploreRow, WinterCampTables,
};
use open_shen_types::{DropId, GroupId};
use tracing::warn;

use crate::dungeon_context::opening_of_type;
use crate::group_bundle;
use crate::ids::ActivityId;
use crate::kind::ActivityKind;
use crate::proto::{WinterCampBattleBin, WinterCampDetailBin, WinterCampExploreBin};
use crate::record::{read_detail, write_detail};
use crate::vintage::day_index;

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start,
    on_settle: close_content,
    on_login: start_due_stages,
    on_daily_refresh: start_due_stages,
    ..ActivityKind::base(NewActivityType::WinterCamp)
};

#[derive(Debug, PartialEq, Eq)]
pub enum SnowDriftRefusal {
    ContentClosed,
    NoExploreStage,
    /// Not the explore stage's group.
    OtherGroup,
    Taken,
    AllTaken,
    NoDropGroup,
}

/// Official `findOpenningActivity<WinterCampActivity>`.
pub fn opening_winter_camp(world: &World, player: Entity) -> Option<ActivityId> {
    opening_of_type(world, player, NewActivityType::WinterCamp).map(|(activity, _)| activity)
}

/// Official `getExploreGroupLinkBundleId`: 0 once finished or before the first stage.
pub fn explore_bundle(world: &World, player: Entity, activity: ActivityId) -> u32 {
    let detail = read_detail::<WinterCampDetailBin>(world, player, activity).unwrap_or_default();
    let explore = detail.explore.unwrap_or_default();
    if explore.is_finished {
        return 0;
    }
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().winter_camp.explores.get(explore.id);

    row.map_or(0, |row| row.group_link_id)
}

/// Official `getBattleGroupLinkBundleId`, as the explore one.
pub fn battle_bundle(world: &World, player: Entity, activity: ActivityId) -> u32 {
    let detail = read_detail::<WinterCampDetailBin>(world, player, activity).unwrap_or_default();
    let battle = detail.battle.unwrap_or_default();
    if battle.is_finished {
        return 0;
    }
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().winter_camp.battles.get(battle.id);

    row.map_or(0, |row| row.group_link_id)
}

/// Official `onSnowDriftInteract`: the drop granted, if any; `drift_count` is the group's gadgets.
pub fn snow_drift(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    group: GroupId,
    config_id: u32,
    drift_count: u32,
) -> Result<Option<u32>, SnowDriftRefusal> {
    let mut detail =
        read_detail::<WinterCampDetailBin>(world, player, activity).unwrap_or_default();
    if detail.is_content_closed {
        return Err(SnowDriftRefusal::ContentClosed);
    }
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().winter_camp;
    let mut explore = detail.explore.clone().unwrap_or_default();
    let row = tables.explores.get(explore.id);
    let row = row.ok_or(SnowDriftRefusal::NoExploreStage)?;
    if row.group_id != group {
        return Err(SnowDriftRefusal::OtherGroup);
    }
    if explore.drop_records.contains_key(&config_id) {
        return Err(SnowDriftRefusal::Taken);
    }
    let taken = u32::try_from(explore.drop_records.len()).unwrap_or(u32::MAX);
    if taken >= drift_count {
        return Err(SnowDriftRefusal::AllTaken);
    }
    let drop_group = row.drop_groups.get(explore.drop_group_index as usize);
    let drop_group = drop_group.ok_or(SnowDriftRefusal::NoDropGroup)?;

    let roll = world.resource_mut::<WorldRng>().below(drift_count - taken);
    let drop_id = pick_drop(&drop_group.drop_id, &explore, roll);
    explore.drop_records.insert(config_id, drop_id.unwrap_or(0));
    let finished = explore.drop_records.len() >= drift_count as usize;
    explore.is_finished = finished;
    detail.explore = Some(explore);
    let started = finished
        .then(|| start_next_explore(world, player, activity, &mut detail))
        .flatten();
    write_detail(world, player, activity, &detail);
    register_bundles(world, player, activity, [started]);

    if let Some(drop_id) = drop_id {
        grant_drop(world, player, drop_id);
    }
    Ok(drop_id)
}

/// The `roll`th drop id of the group not yet given, ascending; none past their end.
fn pick_drop(drop_ids: &[u32], explore: &WinterCampExploreBin, roll: u32) -> Option<u32> {
    let mut unused: Vec<u32> = drop_ids
        .iter()
        .copied()
        .filter(|drop_id| !explore.drop_records.values().any(|given| given == drop_id))
        .collect();
    unused.sort_unstable();
    unused.dedup();

    unused.get(roll as usize).copied()
}

/// One roll of `drop_id`, past stack limits discarded, as official `addItemBatchWithStackLimit`.
fn grant_drop(world: &mut World, player: Entity, drop_id: u32) {
    let data = world.resource::<GameData>().0.clone();
    let level = basic::level(world, player);
    let mut rng = world.resource_mut::<WorldRng>();
    let rolled = drop::roll(&data, DropId(drop_id), 1, level, &mut |bound| {
        rng.below(bound)
    });
    let items = match rolled {
        Ok(items) => items,
        Err(error) => {
            warn!("snow drift drop {drop_id} not rolled: {error}");
            return;
        }
    };

    let reason = ActionReason::new(ActionReasonType::SNOW_DRIFTS);
    item::grant_with_stack_limit(world, player, &items, reason);
}

fn on_start(world: &mut World, player: Entity, activity: ActivityId) {
    let drop_gen_index = world.resource_mut::<WorldRng>().next_u32();
    let mut detail = WinterCampDetailBin {
        drop_gen_index,
        ..WinterCampDetailBin::default()
    };
    let explore = start_next_explore(world, player, activity, &mut detail);
    let battle = start_next_battle(world, player, activity, &mut detail);

    write_detail(world, player, activity, &detail);
    register_bundles(world, player, activity, [explore, battle]);
}

/// Official `onDailyRefresh`'s `tryStartNextExplore` and `tryStartNextBattle`; login runs them too.
fn start_due_stages(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(mut detail) = read_detail::<WinterCampDetailBin>(world, player, activity) else {
        return;
    };
    let explore = start_next_explore(world, player, activity, &mut detail);
    let battle = start_next_battle(world, player, activity, &mut detail);

    write_detail(world, player, activity, &detail);
    register_bundles(world, player, activity, [explore, battle]);
}

/// Official `registerGroupBundle` after each started stage; a stage with no bundle registers none.
fn register_bundles<const N: usize>(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    started: [Option<u32>; N],
) {
    for bundle in started.into_iter().flatten().filter(|&bundle| bundle != 0) {
        group_bundle::register(world, player, activity, bundle);
    }
}

fn close_content(world: &mut World, player: Entity, activity: ActivityId) {
    let Some(mut detail) = read_detail::<WinterCampDetailBin>(world, player, activity) else {
        return;
    };
    detail.is_content_closed = true;

    write_detail(world, player, activity, &detail);
}

/// Official `tryStartNextExplore`, answering its bundle; a stage with no drop group never starts.
fn start_next_explore(
    world: &World,
    player: Entity,
    activity: ActivityId,
    detail: &mut WinterCampDetailBin,
) -> Option<u32> {
    let current = detail.explore.clone().unwrap_or_default();
    if detail.is_content_closed || !stage_done(current.id, current.is_finished) {
        return None;
    }
    let data = world.resource::<GameData>().0.clone();
    let next = next_explore(&data.activity().winter_camp, current.id)?;
    let (next_id, open_day, drop_groups) = (next.id, next.open_day, next.drop_groups.len());
    if day_index(world, player, activity) < open_day || drop_groups == 0 {
        return None;
    }

    let drop_groups = u32::try_from(drop_groups).unwrap_or(u32::MAX);
    detail.explore = Some(WinterCampExploreBin {
        id: next_id,
        drop_group_index: detail.drop_gen_index % drop_groups,
        ..WinterCampExploreBin::default()
    });
    Some(next.group_link_id)
}

/// Official `tryStartNextBattle`, answering the started stage's bundle.
fn start_next_battle(
    world: &World,
    player: Entity,
    activity: ActivityId,
    detail: &mut WinterCampDetailBin,
) -> Option<u32> {
    let current = detail.battle.clone().unwrap_or_default();
    if detail.is_content_closed || !stage_done(current.id, current.is_finished) {
        return None;
    }
    let data = world.resource::<GameData>().0.clone();
    let next = next_battle(&data.activity().winter_camp, current.id)?;
    if day_index(world, player, activity) < next.open_day {
        return None;
    }

    detail.battle = Some(WinterCampBattleBin {
        id: next.id,
        ..WinterCampBattleBin::default()
    });
    Some(next.group_link_id)
}

/// Stage 0, before the first, counts as finished.
fn stage_done(id: u32, is_finished: bool) -> bool {
    id == 0 || is_finished
}

/// Official `findWinterCampNextExploreExcelConfig`: the row after `current` by priority, then id.
fn next_explore(tables: &WinterCampTables, current: u32) -> Option<&WinterCampExploreRow> {
    let mut rows: Vec<_> = tables.explores.iter().collect();
    rows.sort_by_key(|row| (row.priority, row.id));
    next_after(&rows, current, |row| row.id).copied()
}

fn next_battle(tables: &WinterCampTables, current: u32) -> Option<&WinterCampBattleRow> {
    let mut rows: Vec<_> = tables.battles.iter().collect();
    rows.sort_by_key(|row| (row.priority, row.id));
    next_after(&rows, current, |row| row.id).copied()
}

/// The first of `rows` for `current` 0, else the one after `current`.
fn next_after<R>(rows: &[R], current: u32, id: fn(&R) -> u32) -> Option<&R> {
    if current == 0 {
        return rows.first();
    }
    let at = rows.iter().position(|row| id(row) == current)?;

    rows.get(at + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    fn explore(harness: &Harness) -> WinterCampExploreBin {
        let activity = ActivityId(WINTER_CAMP);
        let detail = read_detail::<WinterCampDetailBin>(&harness.world, harness.player, activity);
        detail.unwrap().explore.unwrap_or_default()
    }

    fn drift(harness: &mut Harness, config_id: u32) -> Result<Option<u32>, SnowDriftRefusal> {
        let (player, activity) = (harness.player, ActivityId(WINTER_CAMP));
        let group = WINTER_DRIFT_GROUP;
        snow_drift(&mut harness.world, player, activity, group, config_id, 2)
    }

    #[test]
    fn the_first_stages_start_on_their_open_day() {
        let harness = Harness::open(WINTER_CAMP);
        let (player, activity) = (harness.player, ActivityId(WINTER_CAMP));

        assert_eq!(opening_winter_camp(&harness.world, player), Some(activity));
        assert_eq!(
            explore_bundle(&harness.world, player, activity),
            WINTER_EXPLORE_BUNDLES[0]
        );
        assert_eq!(
            battle_bundle(&harness.world, player, activity),
            WINTER_BATTLE_BUNDLE
        );
    }

    #[test]
    fn a_snow_drift_drop_comes_from_the_stage_group() {
        let mut harness = Harness::open(WINTER_CAMP);

        let dropped = drift(&mut harness, 1).unwrap();
        assert!(dropped.is_none_or(|drop_id| WINTER_DROPS.contains(&drop_id)));
        assert_eq!(drift(&mut harness, 1), Err(SnowDriftRefusal::Taken));
        let other = snow_drift(
            &mut harness.world,
            harness.player,
            ActivityId(WINTER_CAMP),
            GroupId(1),
            3,
            2,
        );
        assert_eq!(other, Err(SnowDriftRefusal::OtherGroup));
    }

    #[test]
    fn the_last_snow_drift_finishes_the_stage_and_starts_the_next() {
        let mut harness = Harness::open(WINTER_CAMP);
        let (player, activity) = (harness.player, ActivityId(WINTER_CAMP));

        drift(&mut harness, 1).unwrap();
        drift(&mut harness, 2).unwrap();

        let next = explore(&harness);
        assert_eq!((next.id, next.is_finished), (2, false));
        assert!(next.drop_records.is_empty());
        assert_eq!(
            explore_bundle(&harness.world, player, activity),
            WINTER_EXPLORE_BUNDLES[1]
        );
    }

    #[test]
    fn each_started_stage_registers_its_group_link_bundle() {
        let mut harness = Harness::open(WINTER_CAMP);
        let [first, second] = WINTER_EXPLORE_BUNDLES;
        assert_eq!(harness.registered_bundles(), [first, WINTER_BATTLE_BUNDLE]);

        drift(&mut harness, 1).unwrap();
        drift(&mut harness, 2).unwrap();
        harness.settle();

        let bundles = [first, WINTER_BATTLE_BUNDLE, second];
        assert_eq!(harness.registered_bundles(), bundles);
    }

    #[test]
    fn pick_drop_skips_given_drops_and_answers_none_past_them() {
        let mut explore = WinterCampExploreBin::default();
        explore.drop_records.insert(7, 30);

        assert_eq!(pick_drop(&[30, 20, 10], &explore, 0), Some(10));
        assert_eq!(pick_drop(&[30, 20, 10], &explore, 1), Some(20));
        assert_eq!(pick_drop(&[30, 20, 10], &explore, 2), None);
    }
}
