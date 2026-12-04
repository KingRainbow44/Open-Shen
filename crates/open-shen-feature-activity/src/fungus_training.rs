//! Official `FungusFighterRuntimeMgr`: a training dungeon's picks, backup, rounds and snapshots.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    FungusFighterMonsterDetail, FungusFighterRuntimeDataNotify,
    FungusFighterTrainingGallerySettleNotify, FungusTrainingProgressDetail, GalleryStopReason,
};
use open_shen_resources::{FungusTrainingDungeonRow, FungusTrainingType};
use open_shen_types::{ConfigId, DungeonId, EntityId, GroupId, Retcode};

use crate::dungeon_context::ActivityDungeon;
use crate::fungus_fighter::{
    FungusFighterDungeon, TrainingRun, opening, opening_content, read, send_info, settle_training,
    write,
};
use crate::ids::ActivityId;
use crate::proto::{FungusFighterMonsterBin, FungusTrainingSnapshotBin};
use crate::send_to;

const FULL_HP: f32 = 100.0;

/// Official `is_running_` and the round state: only a running runtime is on the player.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct TrainingRuntime {
    /// Official `cur_runtime_data_`.
    data: FungusTrainingSnapshotBin,
    has_selected: bool,
    has_used_backup: bool,
    /// Official `alive_fungus_map_`: each spawned fungus's entity to its fungus id.
    alive: BTreeMap<EntityId, u32>,
}

/// One fungus to spawn: its row's config in the dungeon's fungus group, on a group point.
#[derive(Clone, Debug, PartialEq)]
pub struct FungusSpawn {
    pub fungus_id: u32,
    pub group: GroupId,
    pub config_id: ConfigId,
    pub point: u32,
    pub hp_percentage: f32,
}

/// Spawns one fungus in the player's dungeon, `None` when the group or point is missing.
pub type Spawner<'a> = dyn FnMut(&mut World, &FungusSpawn) -> Option<EntityId> + 'a;

/// The team server global value a started run sets, official `setServerGlobalValue`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillCount {
    pub key: String,
    pub count: u32,
}

/// What official reads off the scene when a training gallery stops.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RoundEnd {
    pub gallery_id: u32,
    pub used_time: u32,
    pub reason: GalleryStopReason,
    /// Official `getDungeonResult` is set: the dungeon already settled or was cancelled.
    pub dungeon_settled: bool,
    /// Official `getSkillCount`, the team's skill value; `None` keeps the run's.
    pub skill_count: Option<u32>,
    /// The defended gadget's hp over its max, in percent.
    pub gadget_life_percentage: u32,
    /// Each alive fungus's hp over its max, in percent; a fungus missing keeps its last.
    pub hp_percentages: BTreeMap<EntityId, f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RoundOutcome {
    /// The dungeon had settled already.
    Unsettled,
    /// The last round won: the seam settles the dungeon a success, then sends the notify.
    Won(FungusFighterTrainingGallerySettleNotify),
    /// The seam jumps the player to `point` of `group`; 0 is no transfer point.
    NextRound { group: GroupId, point: u32 },
    /// The seam settles the dungeon a failure.
    Lost,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RoundSettled {
    pub outcome: RoundOutcome,
    /// The spawned fungus the seam removes.
    pub removed: Vec<EntityId>,
}

/// Official `onPostEnterSceneEvent` in a training dungeon; `Some` when a run starts.
pub fn training_entered(
    world: &mut World,
    player: Entity,
    scene: Entity,
    dungeon_id: DungeonId,
) -> Option<SkillCount> {
    let Some(ActivityDungeon::FungusFighter(context)) = world.get::<ActivityDungeon>(scene) else {
        return None;
    };
    let context = context.clone();
    if let Some(running) = world.get::<TrainingRuntime>(player) {
        if running.data.dungeon_id == dungeon_id.0 {
            notify_runtime(world, player);
        }
        return None;
    }

    let activity = opening_content(world, player).ok()?;
    let data = world.resource::<GameData>().0.clone();
    let base = data.activity().fungus.bases.get(activity.0)?;
    let detail = read(world, player, activity).unwrap_or_default();
    let run = match detail.training_snapshots.get(&dungeon_id.0) {
        Some(snapshot) => snapshot.clone(),
        None if context.candidates.is_empty() => return None,
        None => fresh_run(dungeon_id, base.initial_skill_count, &context),
    };
    let skill = SkillCount {
        key: base.skill_name.clone(),
        count: run.skill_count,
    };
    let runtime = TrainingRuntime {
        data: run,
        ..TrainingRuntime::default()
    };
    world.entity_mut(player).insert(runtime);
    notify_runtime(world, player);

    Some(skill)
}

/// Official `FungusTrainingShapshotData::init`: every candidate alive at full hp.
fn fresh_run(
    dungeon_id: DungeonId,
    skill_count: u32,
    context: &FungusFighterDungeon,
) -> FungusTrainingSnapshotBin {
    let monsters = context
        .candidates
        .iter()
        .map(|&fungus_id| FungusFighterMonsterBin {
            fungus_id,
            cur_hp_percentage: FULL_HP,
            is_alive: true,
            ..FungusFighterMonsterBin::default()
        });

    FungusTrainingSnapshotBin {
        dungeon_id: dungeon_id.0,
        skill_count,
        cur_round: 1,
        monsters: monsters.collect(),
        rand_index: context.rand_index,
        monster_pool: context.monster_pool.clone(),
        ..FungusTrainingSnapshotBin::default()
    }
}

/// Official `onContentClosed`'s `clearAll`: the run and every snapshot go, each with its notify.
pub(crate) fn content_closed(world: &mut World, player: Entity, activity: ActivityId) {
    world.entity_mut(player).remove::<TrainingRuntime>();
    send_runtime(world, player);

    let mut detail = read(world, player, activity).unwrap_or_default();
    detail.training_snapshots.clear();
    write(world, player, activity, &detail);
    send_info(world, player, activity);
}

/// Official `onLeaveSceneEvent`: a running runtime clears and sends the empty data.
pub fn training_left(world: &mut World, player: Entity) {
    if world.entity_mut(player).take::<TrainingRuntime>().is_some() {
        notify_runtime(world, player);
    }
}

/// Official `onFungusFighterTrainingSelectFungusReq`; `Some` names the gallery the pick starts.
pub fn select_fungus(
    world: &mut World,
    player: Entity,
    dungeon_id: DungeonId,
    fight: &[u32],
    backup: &[u32],
    spawn: &mut Spawner,
) -> Result<Option<u32>, Retcode> {
    let activity = opening_content(world, player)?;
    let Some(mut runtime) = world.get::<TrainingRuntime>(player).cloned() else {
        return Ok(None);
    };
    if runtime.has_selected {
        return Ok(None);
    }
    if runtime.data.dungeon_id != dungeon_id.0 {
        return Err(Retcode::FAIL);
    }
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().fungus;
    let row = tables
        .training_dungeons
        .get(dungeon_id)
        .ok_or(Retcode::FAIL)?;
    let base = tables.bases.get(activity.0).ok_or(Retcode::FAIL)?;
    let too_many = fight.len() > base.fungus_fighter_team_num as usize
        || backup.len() > row.backup_fungus_num as usize;
    if too_many || !picks_are_alive_and_distinct(&runtime, fight, backup) {
        return Err(Retcode::FAIL);
    }

    runtime.data.chosen = fight.to_vec();
    runtime.data.backup = backup.to_vec();
    let created = create_fungus(world, &mut runtime, row, fight, spawn);
    runtime.has_selected = created.is_ok();
    world.entity_mut(player).insert(runtime);
    created?;

    notify_runtime(world, player);

    Ok(Some(row.gallery_id))
}

/// Official's checks: every pick alive in the run, none twice across both lists, one fighter.
fn picks_are_alive_and_distinct(runtime: &TrainingRuntime, fight: &[u32], backup: &[u32]) -> bool {
    let mut seen = Vec::new();
    for &fungus_id in fight.iter().chain(backup) {
        if !runtime.is_alive(fungus_id) || seen.contains(&fungus_id) {
            return false;
        }
        seen.push(fungus_id);
    }

    !fight.is_empty()
}

/// Official `createFungusMonsters`: the i-th fungus on the row's i-th point, at its run hp.
fn create_fungus(
    world: &mut World,
    runtime: &mut TrainingRuntime,
    row: &FungusTrainingDungeonRow,
    fungus_ids: &[u32],
    spawn: &mut Spawner,
) -> Result<(), Retcode> {
    if fungus_ids.len() > row.point_config_id_list.len() {
        return Err(Retcode::FAIL);
    }
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().fungus;
    for (&fungus_id, &point) in fungus_ids.iter().zip(&row.point_config_id_list) {
        let fungus = tables.fungus.get(fungus_id);
        let fungus = fungus.ok_or(Retcode::NOT_FOUND_CONFIG)?;
        let monster = runtime
            .monster(fungus_id)
            .filter(|monster| monster.is_alive);
        let monster = monster.ok_or(Retcode::FAIL)?;
        let wanted = FungusSpawn {
            fungus_id,
            group: row.fungus_group_id,
            config_id: ConfigId(fungus.config_id),
            point,
            hp_percentage: monster.cur_hp_percentage,
        };
        let entity = spawn(world, &wanted).ok_or(Retcode::FAIL)?;
        runtime.alive.insert(entity, fungus_id);
    }

    Ok(())
}

/// Official `onFungusFighterUseBackupFungusReq`.
pub fn use_backup(
    world: &mut World,
    player: Entity,
    backup: &[u32],
    spawn: &mut Spawner,
) -> Result<(), Retcode> {
    let activity = opening_content(world, player)?;
    let Some(mut runtime) = world.get::<TrainingRuntime>(player).cloned() else {
        return Ok(());
    };
    if runtime.has_used_backup || !runtime.has_selected {
        return Ok(());
    }
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().fungus;
    let dungeon_id = DungeonId(runtime.data.dungeon_id);
    let row = tables
        .training_dungeons
        .get(dungeon_id)
        .ok_or(Retcode::FAIL)?;
    tables.bases.get(activity.0).ok_or(Retcode::FAIL)?;
    let [fungus_id] = backup else {
        return Err(Retcode::FAIL);
    };

    let mut chosen = runtime.data.chosen.clone();
    let mut backups = runtime.data.backup.clone();
    let at = backups.iter().position(|id| id == fungus_id);
    let at = at.ok_or(Retcode::FAIL)?;
    if !runtime.is_alive(*fungus_id) {
        return Err(Retcode::FAIL);
    }
    let dead = chosen.iter().position(|&id| runtime.is_dead(id));
    let dead = dead.ok_or(Retcode::FAIL)?;
    std::mem::swap(&mut backups[at], &mut chosen[dead]);
    create_fungus(world, &mut runtime, row, backup, spawn)?;

    runtime.data.chosen = chosen;
    runtime.data.backup = backups;
    runtime.has_used_backup = true;
    world.entity_mut(player).insert(runtime);
    notify_runtime(world, player);

    Ok(())
}

/// Official `getCurValidBackupFungusIdList`: the backups still alive.
pub fn valid_backup_fungus(world: &World, player: Entity) -> Vec<u32> {
    let Some(runtime) = world.get::<TrainingRuntime>(player) else {
        return Vec::new();
    };
    let backups = runtime.data.backup.iter().copied();

    backups.filter(|&id| runtime.is_alive(id)).collect()
}

/// The spawned fungus still alive, official `alive_fungus_map_`'s entities.
pub fn alive_fungus(world: &World, player: Entity) -> Vec<EntityId> {
    let runtime = world.get::<TrainingRuntime>(player);
    runtime.map_or_else(Vec::new, |runtime| runtime.alive.keys().copied().collect())
}

/// Official `onFungusTrainingDungeonMonsterDie`; the last death names the gallery to stop.
pub fn fungus_died(world: &mut World, player: Entity, entity: EntityId) -> Option<u32> {
    opening_content(world, player).ok()?;
    let mut runtime = world.get_mut::<TrainingRuntime>(player)?;
    let fungus_id = *runtime.alive.get(&entity)?;
    let monster = runtime
        .data
        .monsters
        .iter_mut()
        .find(|monster| monster.fungus_id == fungus_id)?;
    monster.cur_hp_percentage = 0.0;
    monster.is_alive = false;
    runtime.alive.remove(&entity);
    let all_dead = runtime.alive.is_empty();
    let dungeon_id = DungeonId(runtime.data.dungeon_id);
    notify_runtime(world, player);
    if !all_dead {
        return None;
    }

    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().fungus.training_dungeons.get(dungeon_id)?;
    Some(row.gallery_id)
}

/// Official `onFungusFighterTrainingGallerySettleEvent`; `None` for another dungeon or gallery.
pub fn training_gallery_settled(
    world: &mut World,
    player: Entity,
    scene: Entity,
    dungeon_id: DungeonId,
    end: &RoundEnd,
) -> Option<RoundSettled> {
    let mut runtime = world.get::<TrainingRuntime>(player).cloned()?;
    if runtime.data.dungeon_id != dungeon_id.0 {
        return None;
    }
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().fungus.training_dungeons.get(dungeon_id)?;
    if row.gallery_id != end.gallery_id {
        return None;
    }

    let removed: Vec<EntityId> = runtime.alive.keys().copied().collect();
    let outcome = if end.dungeon_settled {
        RoundOutcome::Unsettled
    } else if end.reason == GalleryStopReason::LUA_INTERRUPT_SUCCESS {
        round_won(world, player, scene, &mut runtime, row, end)
    } else {
        RoundOutcome::Lost
    };
    runtime.alive.clear();
    if let Some(mut held) = world.get_mut::<TrainingRuntime>(player) {
        *held = runtime;
    }
    // Official resends from the transfer's entry; with no point there is no entry.
    if matches!(outcome, RoundOutcome::NextRound { point: 0, .. }) {
        notify_runtime(world, player);
    }

    Some(RoundSettled { outcome, removed })
}

/// A round the gallery's Lua won: the run's score at the last round, else the next round.
fn round_won(
    world: &mut World,
    player: Entity,
    scene: Entity,
    runtime: &mut TrainingRuntime,
    row: &FungusTrainingDungeonRow,
    end: &RoundEnd,
) -> RoundOutcome {
    let mut gadget_life_percentage = 0;
    match row.training_type {
        FungusTrainingType::Attack => {
            runtime.data.total_used_time =
                runtime.data.total_used_time.saturating_add(end.used_time);
        }
        FungusTrainingType::Defend => {
            runtime.data.total_used_time = end.used_time;
            gadget_life_percentage = end.gadget_life_percentage;
        }
        FungusTrainingType::Unknown => {}
    }
    if runtime.data.cur_round == row.round_count {
        return last_round_won(world, player, runtime, row, end, gadget_life_percentage);
    }

    runtime.data.cur_round += 1;
    if let Some(ActivityDungeon::FungusFighter(context)) =
        world.get_mut::<ActivityDungeon>(scene).as_deref_mut()
    {
        context.cur_round = runtime.data.cur_round;
    }
    if row.training_type == FungusTrainingType::Attack {
        save_snapshot(world, player, runtime, end);
    }
    runtime.has_selected = false;
    runtime.has_used_backup = false;

    RoundOutcome::NextRound {
        group: row.fungus_group_id,
        point: row.transfer_point_config_id,
    }
}

fn last_round_won(
    world: &mut World,
    player: Entity,
    runtime: &TrainingRuntime,
    row: &FungusTrainingDungeonRow,
    end: &RoundEnd,
    gadget_life_percentage: u32,
) -> RoundOutcome {
    let dead = runtime
        .data
        .monsters
        .iter()
        .filter(|monster| !monster.is_alive);
    let dead_fungus_num = u32::try_from(dead.count()).unwrap_or(u32::MAX);
    let run = TrainingRun {
        used_time: runtime.data.total_used_time,
        gadget_life_percentage,
        dead_fungus_num,
    };
    let (final_score, is_new_record) =
        settle_training(world, player, row.dungeon_id, run).unwrap_or_default();
    drop_snapshot(world, player, row.dungeon_id);

    let notify = FungusFighterTrainingGallerySettleNotify {
        settle_round: runtime.data.cur_round,
        is_final_settle: true,
        final_score,
        is_new_record,
        total_used_time: runtime.data.total_used_time,
        dead_fungus_num,
        gadget_life_percentage,
        reason: end.reason,
        ..FungusFighterTrainingGallerySettleNotify::default()
    };

    RoundOutcome::Won(notify)
}

/// Official `saveShapshot`: the team's skill count and each alive fungus's hp, capped at 100.
fn save_snapshot(world: &mut World, player: Entity, runtime: &mut TrainingRuntime, end: &RoundEnd) {
    let Ok(activity) = opening_content(world, player) else {
        return;
    };
    if let Some(skill_count) = end.skill_count {
        runtime.data.skill_count = skill_count;
    }
    let alive: Vec<(EntityId, u32)> = runtime
        .alive
        .iter()
        .map(|(&id, &fungus)| (id, fungus))
        .collect();
    for (entity, fungus_id) in alive {
        let Some(&hp) = end.hp_percentages.get(&entity) else {
            continue;
        };
        if let Some(monster) = runtime.monster_mut(fungus_id) {
            monster.cur_hp_percentage = hp.min(FULL_HP);
        }
    }

    let mut detail = read(world, player, activity).unwrap_or_default();
    let snapshots = &mut detail.training_snapshots;
    snapshots.insert(runtime.data.dungeon_id, runtime.data.clone());
    write(world, player, activity, &detail);

    // The info lists the held run over its snapshot, so it must not lag behind.
    if let Some(mut held) = world.get_mut::<TrainingRuntime>(player) {
        held.data = runtime.data.clone();
    }
    send_info(world, player, activity);
}

/// Official `clearDungeonSnapshot`: the info goes out only when there was one.
fn drop_snapshot(world: &mut World, player: Entity, dungeon_id: DungeonId) {
    let Ok((activity, _)) = opening(world, player) else {
        return;
    };
    let mut detail = read(world, player, activity).unwrap_or_default();
    if detail.training_snapshots.remove(&dungeon_id.0).is_none() {
        return;
    }

    write(world, player, activity, &detail);
    send_info(world, player, activity);
}

/// Official `onFungusFighterClearTrainingRuntimeDataReq`.
pub fn clear_snapshot(
    world: &mut World,
    player: Entity,
    dungeon_id: DungeonId,
) -> Result<(), Retcode> {
    opening_content(world, player)?;
    if world.get::<TrainingRuntime>(player).is_some() {
        return Err(Retcode::FAIL);
    }

    drop_snapshot(world, player, dungeon_id);
    Ok(())
}

/// Official `FungusTrainingShapshotData::toClient`, without the pool previews.
pub(crate) fn progress_detail(data: &FungusTrainingSnapshotBin) -> FungusTrainingProgressDetail {
    let monsters = data
        .monsters
        .iter()
        .map(|monster| FungusFighterMonsterDetail {
            fungus_id: monster.fungus_id,
            is_alive: monster.is_alive,
            cur_hp_percentage: monster.cur_hp_percentage,
            ..FungusFighterMonsterDetail::default()
        });

    FungusTrainingProgressDetail {
        dungeon_id: data.dungeon_id,
        cur_round: data.cur_round,
        monster_detail_list: monsters.collect(),
        chosen_monster_list: data.chosen.clone(),
        backup_monster_list: data.backup.clone(),
        total_used_time: data.total_used_time,
        ..FungusTrainingProgressDetail::default()
    }
}

/// `send_runtime`, plus the activity info: 7.2 carries the run only there.
fn notify_runtime(world: &mut World, player: Entity) {
    send_runtime(world, player);

    if let Ok((activity, _)) = opening(world, player) {
        send_info(world, player, activity);
    }
}

/// Official `notifyCurRuntimeData`.
fn send_runtime(world: &mut World, player: Entity) {
    let data = running_data(world, player).unwrap_or_default();
    let notify = FungusFighterRuntimeDataNotify {
        progress_detail: Some(progress_detail(&data)),
        ..FungusFighterRuntimeDataNotify::default()
    };
    send_to(world, player, notify);
}

pub(crate) fn running_data(world: &World, player: Entity) -> Option<FungusTrainingSnapshotBin> {
    let runtime = world.get::<TrainingRuntime>(player)?;
    Some(runtime.data.clone())
}

impl TrainingRuntime {
    fn monster(&self, fungus_id: u32) -> Option<&FungusFighterMonsterBin> {
        let mut monsters = self.data.monsters.iter();
        monsters.find(|monster| monster.fungus_id == fungus_id)
    }

    fn monster_mut(&mut self, fungus_id: u32) -> Option<&mut FungusFighterMonsterBin> {
        let mut monsters = self.data.monsters.iter_mut();
        monsters.find(|monster| monster.fungus_id == fungus_id)
    }

    /// Official `isCurAliveFungusMonster`.
    fn is_alive(&self, fungus_id: u32) -> bool {
        self.monster(fungus_id)
            .is_some_and(|monster| monster.is_alive)
    }

    /// Official `isCurDeadFungusMonster`: in the run and dead.
    fn is_dead(&self, fungus_id: u32) -> bool {
        self.monster(fungus_id)
            .is_some_and(|monster| !monster.is_alive)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_proto::game::activity_info::Detail;
    use open_shen_protobuf::Message;
    use open_shen_resources::Table;
    use open_shen_types::{EntityCategory, UnixMillis};

    use super::*;
    use crate::cond_exec::close_content;
    use crate::fungus_fighter::{capture_by_gm, cultivate_by_gm, start_training};
    use crate::proto::FungusFighterDetailBin;
    use crate::testing::{
        BEGIN, DAY_MS, FUNGUS, FUNGUS_SKILL_NAME, FUNGUS_TRAINING_GALLERY, FUNGUS_TRAINING_GROUP,
        FUNGUS_TRAINING_SCORE_WATCHER, FUNGUS_TRANSFER_POINT, Harness, LATE_TRAINING_DUNGEON,
        TRAINING_DUNGEON, activity_tables, month, test_pack,
    };

    /// Fungus 1, 5, 9 and 10 held and cultivated, the scene carrying the dungeon's context.
    fn running(harness: &mut Harness, dungeon: DungeonId) -> Entity {
        harness.apply_next(vec![month(1, FUNGUS)]);
        let player = harness.player;
        for (fungus, row) in [(1, 1), (5, 4), (9, 3), (10, 2)] {
            capture_by_gm(&mut harness.world, player, fungus).unwrap();
            cultivate_by_gm(&mut harness.world, player, row, 1).unwrap();
        }
        harness.settle();
        harness.sent();
        enter(harness, dungeon)
    }

    fn enter(harness: &mut Harness, dungeon: DungeonId) -> Entity {
        let start = start_training(&harness.world, harness.player, dungeon).unwrap();
        let scene = harness.world.spawn(start.context).id();
        training_entered(&mut harness.world, harness.player, scene, dungeon);
        scene
    }

    fn entity(index: u32) -> EntityId {
        EntityId::new(EntityCategory::Monster, index).unwrap()
    }

    /// Hands out entities 1, 2, ... and keeps each spawn it was asked for.
    fn spawner(
        spawned: &mut Vec<FungusSpawn>,
    ) -> impl FnMut(&mut World, &FungusSpawn) -> Option<EntityId> + '_ {
        move |_, spawn| {
            spawned.push(spawn.clone());
            Some(entity(spawned.len() as u32))
        }
    }

    fn select(
        harness: &mut Harness,
        fight: &[u32],
        backup: &[u32],
    ) -> Result<Option<u32>, Retcode> {
        let mut spawned = Vec::new();
        let player = harness.player;
        let world = &mut harness.world;
        select_fungus(
            world,
            player,
            TRAINING_DUNGEON,
            fight,
            backup,
            &mut spawner(&mut spawned),
        )
    }

    fn runtime(harness: &Harness) -> Option<TrainingRuntime> {
        harness
            .world
            .get::<TrainingRuntime>(harness.player)
            .cloned()
    }

    fn snapshots(harness: &Harness) -> BTreeMap<u32, FungusTrainingSnapshotBin> {
        let detail = FungusFighterDetailBin::decode(&harness.record(FUNGUS).detail[..]).unwrap();
        detail.training_snapshots
    }

    fn won(gallery_id: u32, used_time: u32) -> RoundEnd {
        RoundEnd {
            gallery_id,
            used_time,
            reason: GalleryStopReason::LUA_INTERRUPT_SUCCESS,
            ..RoundEnd::default()
        }
    }

    fn settle(harness: &mut Harness, scene: Entity, end: &RoundEnd) -> Option<RoundSettled> {
        let player = harness.player;
        let world = &mut harness.world;
        let settled = training_gallery_settled(world, player, scene, TRAINING_DUNGEON, end);
        harness.settle();
        settled
    }

    #[test]
    fn a_fresh_entry_starts_every_candidate_alive_and_answers_the_skill_count() {
        let mut harness = Harness::new();
        harness.apply_next(vec![month(1, FUNGUS)]);
        for (fungus, row) in [(1, 1), (5, 4)] {
            capture_by_gm(&mut harness.world, harness.player, fungus).unwrap();
            cultivate_by_gm(&mut harness.world, harness.player, row, 1).unwrap();
        }
        harness.sent();
        let start = start_training(&harness.world, harness.player, TRAINING_DUNGEON).unwrap();
        let scene = harness.world.spawn(start.context).id();

        let skill = training_entered(&mut harness.world, harness.player, scene, TRAINING_DUNGEON);

        let expected = SkillCount {
            key: FUNGUS_SKILL_NAME.into(),
            count: 3,
        };
        assert_eq!(skill, Some(expected));
        let data = runtime(&harness).unwrap().data;
        assert_eq!(
            (data.dungeon_id, data.cur_round, data.skill_count),
            (8101, 1, 3)
        );
        let monsters: Vec<_> = data
            .monsters
            .iter()
            .map(|monster| {
                (
                    monster.fungus_id,
                    monster.cur_hp_percentage,
                    monster.is_alive,
                )
            })
            .collect();
        assert_eq!(monsters, [(1, 100.0, true), (5, 100.0, true)]);
        let notified = harness.sent_of::<FungusFighterRuntimeDataNotify>();
        let shown = notified[0].progress_detail.as_ref().unwrap();
        assert_eq!(
            (shown.dungeon_id, shown.monster_detail_list.len()),
            (8101, 2)
        );
    }

    #[test]
    fn an_entry_restores_the_dungeons_snapshot_and_a_second_one_only_resends() {
        let mut harness = Harness::new();
        let scene = running(&mut harness, TRAINING_DUNGEON);
        select(&mut harness, &[1, 5], &[9]).unwrap();
        let mut end = won(FUNGUS_TRAINING_GALLERY, 40);
        end.skill_count = Some(5);
        settle(&mut harness, scene, &end).unwrap();
        training_left(&mut harness.world, harness.player);
        assert_eq!(runtime(&harness), None);

        let scene = enter(&mut harness, TRAINING_DUNGEON);
        harness.sent();
        let again = training_entered(&mut harness.world, harness.player, scene, TRAINING_DUNGEON);
        let other = training_entered(
            &mut harness.world,
            harness.player,
            scene,
            LATE_TRAINING_DUNGEON,
        );

        let data = runtime(&harness).unwrap().data;
        assert_eq!(
            (data.cur_round, data.skill_count, data.total_used_time),
            (2, 5, 40)
        );
        assert_eq!(
            (data.chosen.as_slice(), data.backup.as_slice()),
            (&[1, 5][..], &[9][..])
        );
        assert_eq!((again, other), (None, None));
        assert_eq!(harness.sent_of::<FungusFighterRuntimeDataNotify>().len(), 1);
    }

    #[test]
    fn select_spawns_the_fighters_on_their_points_and_names_the_gallery() {
        let mut harness = Harness::new();
        running(&mut harness, TRAINING_DUNGEON);
        harness.sent();
        let mut spawned = Vec::new();
        let player = harness.player;

        let world = &mut harness.world;
        let picked = select_fungus(
            world,
            player,
            TRAINING_DUNGEON,
            &[5, 1],
            &[9],
            &mut spawner(&mut spawned),
        );

        assert_eq!(picked, Ok(Some(FUNGUS_TRAINING_GALLERY)));
        let at: Vec<_> = spawned
            .iter()
            .map(|spawn| (spawn.fungus_id, spawn.config_id, spawn.point, spawn.group))
            .collect();
        let group = FUNGUS_TRAINING_GROUP;
        let expected = [
            (5, ConfigId(10_001_027), 2001, group),
            (1, ConfigId(10_001_023), 2002, group),
        ];
        assert_eq!(at, expected);
        assert_eq!(alive_fungus(&harness.world, player), [entity(1), entity(2)]);
        assert_eq!(valid_backup_fungus(&harness.world, player), [9]);
        let shown = harness.sent_of::<FungusFighterRuntimeDataNotify>();
        let shown = shown.last().unwrap().progress_detail.clone().unwrap();
        assert_eq!(
            (shown.chosen_monster_list, shown.backup_monster_list),
            (vec![5, 1], vec![9])
        );
    }

    #[test]
    fn select_refuses_officials_bad_picks_and_ignores_a_second_pick() {
        let mut harness = Harness::new();
        let closed = select(&mut harness, &[1], &[]);
        assert_eq!(closed, Err(Retcode::ACTIVITY_CLOSE));
        running(&mut harness, TRAINING_DUNGEON);

        assert_eq!(
            select(&mut harness, &[1, 5, 9, 10, 1], &[]),
            Err(Retcode::FAIL)
        );
        assert_eq!(select(&mut harness, &[1], &[5, 9]), Err(Retcode::FAIL));
        assert_eq!(select(&mut harness, &[1, 2], &[]), Err(Retcode::FAIL));
        assert_eq!(select(&mut harness, &[1, 5], &[5]), Err(Retcode::FAIL));
        assert_eq!(select(&mut harness, &[], &[5]), Err(Retcode::FAIL));
        let mut spawned = Vec::new();
        let player = harness.player;
        let world = &mut harness.world;
        let elsewhere = select_fungus(
            world,
            player,
            LATE_TRAINING_DUNGEON,
            &[1],
            &[],
            &mut spawner(&mut spawned),
        );
        assert_eq!(elsewhere, Err(Retcode::FAIL));

        assert_eq!(
            select(&mut harness, &[1], &[]),
            Ok(Some(FUNGUS_TRAINING_GALLERY))
        );
        assert_eq!(select(&mut harness, &[5], &[]), Ok(None));
        assert_eq!(runtime(&harness).unwrap().data.chosen, [1]);
        training_left(&mut harness.world, harness.player);
        assert_eq!(select(&mut harness, &[1], &[]), Ok(None));
    }

    #[test]
    fn a_backup_takes_the_first_dead_fighters_place_once() {
        let mut harness = Harness::new();
        running(&mut harness, TRAINING_DUNGEON);
        select(&mut harness, &[1, 5], &[9]).unwrap();
        let player = harness.player;
        let mut spawned = Vec::new();
        let none_dead = use_backup(&mut harness.world, player, &[9], &mut spawner(&mut spawned));
        assert_eq!(none_dead, Err(Retcode::FAIL));

        fungus_died(&mut harness.world, player, entity(2));
        let not_backup = use_backup(
            &mut harness.world,
            player,
            &[10],
            &mut spawner(&mut spawned),
        );
        let two = use_backup(
            &mut harness.world,
            player,
            &[9, 10],
            &mut spawner(&mut spawned),
        );
        let used = use_backup(&mut harness.world, player, &[9], &mut spawner(&mut spawned));
        let again = use_backup(&mut harness.world, player, &[9], &mut spawner(&mut spawned));

        assert_eq!((not_backup, two), (Err(Retcode::FAIL), Err(Retcode::FAIL)));
        assert_eq!((used, again), (Ok(()), Ok(())));
        let data = runtime(&harness).unwrap().data;
        assert_eq!(
            (data.chosen.as_slice(), data.backup.as_slice()),
            (&[1, 9][..], &[5][..])
        );
        assert_eq!(
            (spawned.len(), spawned[0].fungus_id, spawned[0].point),
            (1, 9, 2001)
        );
        assert_eq!(
            valid_backup_fungus(&harness.world, player),
            Vec::<u32>::new()
        );
    }

    #[test]
    fn the_last_fungus_death_names_the_gallery_to_stop() {
        let mut harness = Harness::new();
        running(&mut harness, TRAINING_DUNGEON);
        select(&mut harness, &[1, 5], &[]).unwrap();
        let player = harness.player;

        let first = fungus_died(&mut harness.world, player, entity(1));
        let stranger = fungus_died(&mut harness.world, player, entity(9));
        let last = fungus_died(&mut harness.world, player, entity(2));

        assert_eq!(
            (first, stranger, last),
            (None, None, Some(FUNGUS_TRAINING_GALLERY))
        );
        let data = runtime(&harness).unwrap().data;
        let one = data
            .monsters
            .iter()
            .find(|monster| monster.fungus_id == 1)
            .unwrap();
        assert_eq!((one.is_alive, one.cur_hp_percentage), (false, 0.0));
        assert!(alive_fungus(&harness.world, player).is_empty());
    }

    #[test]
    fn an_attack_round_won_snapshots_the_run_and_moves_to_the_next_round() {
        let mut harness = Harness::new();
        let scene = running(&mut harness, TRAINING_DUNGEON);
        select(&mut harness, &[1, 5], &[9]).unwrap();
        let mut end = won(FUNGUS_TRAINING_GALLERY, 30);
        end.skill_count = Some(2);
        end.hp_percentages = BTreeMap::from([(entity(1), 40.0), (entity(2), 120.0)]);
        harness.sent();

        let settled = settle(&mut harness, scene, &end).unwrap();

        let next = RoundOutcome::NextRound {
            group: FUNGUS_TRAINING_GROUP,
            point: FUNGUS_TRANSFER_POINT,
        };
        assert_eq!(settled.outcome, next);
        assert_eq!(settled.removed, [entity(1), entity(2)]);
        let snapshot = &snapshots(&harness)[&TRAINING_DUNGEON.0];
        assert_eq!(
            (
                snapshot.cur_round,
                snapshot.skill_count,
                snapshot.total_used_time
            ),
            (2, 2, 30)
        );
        let hp: Vec<_> = snapshot
            .monsters
            .iter()
            .map(|monster| monster.cur_hp_percentage)
            .collect();
        assert_eq!(hp, [40.0, 100.0, 100.0, 100.0]);
        let Some(ActivityDungeon::FungusFighter(context)) =
            harness.world.get::<ActivityDungeon>(scene)
        else {
            panic!("the scene lost its context");
        };
        assert_eq!(context.cur_round, 2);
        let infos = harness.sent_of::<ActivityInfoNotify>();
        let info = infos.last().and_then(|notify| notify.activity_info.clone());
        let Some(Detail::FungusFighterInfo(detail)) = info.and_then(|info| info.detail) else {
            panic!("no fungus fighter info after the snapshot");
        };
        let progress = &detail.training_dungeon_progress_detail_list;
        assert_eq!((progress.len(), progress[0].cur_round), (1, 2));
        let running = runtime(&harness).unwrap();
        assert!(!running.has_selected && running.alive.is_empty());
        assert_eq!(
            select(&mut harness, &[1, 5], &[9]),
            Ok(Some(FUNGUS_TRAINING_GALLERY))
        );
    }

    #[test]
    fn the_last_round_won_scores_the_run_and_steps_its_reach_score_watcher() {
        let mut harness = Harness::new();
        let scene = running(&mut harness, TRAINING_DUNGEON);
        for _ in 0..2 {
            select(&mut harness, &[1, 5], &[]).unwrap();
            settle(&mut harness, scene, &won(FUNGUS_TRAINING_GALLERY, 20)).unwrap();
        }
        select(&mut harness, &[1, 5], &[]).unwrap();
        fungus_died(&mut harness.world, harness.player, entity(1));
        harness.sent();

        let settled = settle(&mut harness, scene, &won(FUNGUS_TRAINING_GALLERY, 20)).unwrap();

        let RoundOutcome::Won(notify) = settled.outcome else {
            panic!("the last round did not win: {:?}", settled.outcome);
        };
        let sent = harness.sent_of::<FungusFighterTrainingGallerySettleNotify>();
        assert!(
            sent.is_empty(),
            "the notify goes out after the dungeon's settle"
        );
        assert!(notify.is_final_settle && notify.is_new_record);
        let shown = (
            notify.settle_round,
            notify.total_used_time,
            notify.dead_fungus_num,
        );
        assert_eq!(shown, (3, 60, 1));
        assert_eq!(notify.final_score, 3_600);
        assert_eq!(harness.watcher_cur(FUNGUS_TRAINING_SCORE_WATCHER), 1);
        assert!(snapshots(&harness).is_empty());
    }

    #[test]
    fn a_round_with_no_transfer_point_resends_the_runtime_and_one_with_a_point_waits() {
        let mut harness = Harness::new();
        let scene = running(&mut harness, TRAINING_DUNGEON);
        select(&mut harness, &[1, 5], &[]).unwrap();
        harness.sent();
        settle(&mut harness, scene, &won(FUNGUS_TRAINING_GALLERY, 20)).unwrap();
        let before_transfer = harness.sent_of::<FungusFighterRuntimeDataNotify>();
        without_transfer_points(&mut harness);
        select(&mut harness, &[1, 5], &[]).unwrap();
        harness.sent();

        let settled = settle(&mut harness, scene, &won(FUNGUS_TRAINING_GALLERY, 20)).unwrap();

        let next = RoundOutcome::NextRound {
            group: FUNGUS_TRAINING_GROUP,
            point: 0,
        };
        assert_eq!(settled.outcome, next);
        assert!(before_transfer.is_empty());
        let resent = harness.sent_of::<FungusFighterRuntimeDataNotify>();
        let shown = resent
            .last()
            .and_then(|notify| notify.progress_detail.clone());
        assert_eq!(shown.map(|shown| shown.cur_round), Some(3));
    }

    fn without_transfer_points(harness: &mut Harness) {
        let mut tables = activity_tables();
        let rows = tables
            .fungus
            .training_dungeons
            .iter()
            .map(|row| FungusTrainingDungeonRow {
                transfer_point_config_id: 0,
                ..row.clone()
            });
        let rows = Table::from_rows("training dungeons", rows.collect()).unwrap();
        tables.fungus.training_dungeons = rows;
        let mut pack = test_pack();
        pack.set_activity(tables);
        harness.world.insert_resource(GameData(Arc::new(pack)));
    }

    #[test]
    fn closing_the_content_clears_the_run_and_every_snapshot() {
        let mut harness = Harness::new();
        let scene = running(&mut harness, TRAINING_DUNGEON);
        select(&mut harness, &[1, 5], &[]).unwrap();
        settle(&mut harness, scene, &won(FUNGUS_TRAINING_GALLERY, 20)).unwrap();
        select(&mut harness, &[1, 5], &[]).unwrap();
        harness.sent();

        close_content(&mut harness.world, harness.player, ActivityId(FUNGUS));
        harness.settle();

        assert_eq!(runtime(&harness), None);
        assert!(snapshots(&harness).is_empty());
        let shown = harness.sent_of::<FungusFighterRuntimeDataNotify>();
        let shown: Vec<_> = shown
            .iter()
            .map(|notify| notify.progress_detail.clone().unwrap_or_default())
            .collect();
        assert_eq!(shown, [FungusTrainingProgressDetail::default()]);
        let died = fungus_died(&mut harness.world, harness.player, entity(2));
        let entered = training_entered(&mut harness.world, harness.player, scene, TRAINING_DUNGEON);
        assert_eq!((died, entered), (None, None));
        assert_eq!(runtime(&harness), None);
    }

    #[test]
    fn a_round_lost_or_after_the_dungeon_settled_only_removes_the_fungus() {
        let mut harness = Harness::new();
        let scene = running(&mut harness, TRAINING_DUNGEON);
        select(&mut harness, &[1, 5], &[]).unwrap();
        let other_gallery = settle(&mut harness, scene, &won(28_022, 20));
        let mut cancelled = won(FUNGUS_TRAINING_GALLERY, 20);
        cancelled.dungeon_settled = true;

        let unsettled = settle(&mut harness, scene, &cancelled).unwrap();
        select(&mut harness, &[1, 5], &[]).unwrap_or_default();
        let mut timed_out = won(FUNGUS_TRAINING_GALLERY, 20);
        timed_out.reason = GalleryStopReason::TIMEUP;
        let lost = settle(&mut harness, scene, &timed_out).unwrap();

        assert_eq!(other_gallery, None);
        assert_eq!(unsettled.outcome, RoundOutcome::Unsettled);
        assert_eq!(unsettled.removed, [entity(1), entity(2)]);
        assert_eq!(lost.outcome, RoundOutcome::Lost);
        assert!(snapshots(&harness).is_empty());
        assert_eq!(runtime(&harness).unwrap().data.cur_round, 1);
    }

    #[test]
    fn a_defend_round_won_keeps_the_gadget_life_and_ends_the_run() {
        let mut harness = Harness::new();
        let scene = running(&mut harness, TRAINING_DUNGEON);
        harness.world.entity_mut(scene).despawn();
        harness.advance_to(UnixMillis(BEGIN.0 + DAY_MS + 3_600_000));
        training_left(&mut harness.world, harness.player);
        let scene = enter(&mut harness, LATE_TRAINING_DUNGEON);
        let mut spawned = Vec::new();
        let player = harness.player;
        let world = &mut harness.world;
        select_fungus(
            world,
            player,
            LATE_TRAINING_DUNGEON,
            &[1],
            &[],
            &mut spawner(&mut spawned),
        )
        .unwrap();
        harness.sent();
        let mut end = won(FUNGUS_TRAINING_GALLERY, 60);
        end.gadget_life_percentage = 80;

        let world = &mut harness.world;
        let settled = training_gallery_settled(world, player, scene, LATE_TRAINING_DUNGEON, &end);
        harness.settle();

        let Some(RoundOutcome::Won(notify)) = settled.map(|settled| settled.outcome) else {
            panic!("the defend round did not win");
        };
        assert_eq!(
            (notify.gadget_life_percentage, notify.total_used_time),
            (80, 60)
        );
    }

    #[test]
    fn clear_snapshot_is_refused_while_running() {
        let mut harness = Harness::new();
        let scene = running(&mut harness, TRAINING_DUNGEON);
        select(&mut harness, &[1, 5], &[]).unwrap();
        settle(&mut harness, scene, &won(FUNGUS_TRAINING_GALLERY, 20)).unwrap();

        let refused = clear_snapshot(&mut harness.world, harness.player, TRAINING_DUNGEON);
        training_left(&mut harness.world, harness.player);
        let cleared = clear_snapshot(&mut harness.world, harness.player, TRAINING_DUNGEON);

        assert_eq!((refused, cleared), (Err(Retcode::FAIL), Ok(())));
        assert!(snapshots(&harness).is_empty());
    }

    #[test]
    fn start_training_resumes_from_the_snapshot() {
        let mut harness = Harness::new();
        let scene = running(&mut harness, TRAINING_DUNGEON);
        if let Some(ActivityDungeon::FungusFighter(context)) = harness
            .world
            .get_mut::<ActivityDungeon>(scene)
            .as_deref_mut()
        {
            context.rand_index = 4;
            context.monster_pool = vec![7, 8];
        }
        harness
            .world
            .entity_mut(harness.player)
            .remove::<TrainingRuntime>();
        training_entered(&mut harness.world, harness.player, scene, TRAINING_DUNGEON);
        select(&mut harness, &[1, 5], &[]).unwrap();
        settle(&mut harness, scene, &won(FUNGUS_TRAINING_GALLERY, 20)).unwrap();

        let start = start_training(&harness.world, harness.player, TRAINING_DUNGEON).unwrap();

        let ActivityDungeon::FungusFighter(context) = start.context else {
            panic!("not a fungus fighter context");
        };
        assert_eq!((context.cur_round, context.rand_index), (2, 4));
        assert_eq!(context.monster_pool, [7, 8]);
    }

    /// The last `ActivityInfoNotify`'s progress list as dungeon, round and chosen fungus.
    fn listed_progress(harness: &mut Harness) -> Option<Vec<(u32, u32, Vec<u32>)>> {
        let infos = harness.sent_of::<ActivityInfoNotify>();
        let info = infos.last()?.activity_info.clone()?;
        let Some(Detail::FungusFighterInfo(detail)) = info.detail else {
            return None;
        };
        let progress = detail.training_dungeon_progress_detail_list.into_iter();

        let listed =
            progress.map(|shown| (shown.dungeon_id, shown.cur_round, shown.chosen_monster_list));
        Some(listed.collect())
    }

    #[test]
    fn every_runtime_change_resends_the_activity_info_listing_the_running_run() {
        let mut harness = Harness::new();
        let scene = running(&mut harness, TRAINING_DUNGEON);
        assert_eq!(listed_progress(&mut harness), Some(vec![(8101, 1, vec![])]));

        select(&mut harness, &[1, 5], &[9]).unwrap();
        assert_eq!(
            listed_progress(&mut harness),
            Some(vec![(8101, 1, vec![1, 5])])
        );

        settle(&mut harness, scene, &won(FUNGUS_TRAINING_GALLERY, 40)).unwrap();
        harness.sent();
        training_left(&mut harness.world, harness.player);
        assert_eq!(
            listed_progress(&mut harness),
            Some(vec![(8101, 2, vec![1, 5])])
        );
    }

    #[test]
    fn the_detail_lists_each_snapshot_as_progress() {
        let data = FungusTrainingSnapshotBin {
            dungeon_id: 8101,
            cur_round: 2,
            monsters: vec![FungusFighterMonsterBin {
                fungus_id: 1,
                cur_hp_percentage: 50.0,
                is_alive: true,
                ..FungusFighterMonsterBin::default()
            }],
            chosen: vec![1],
            total_used_time: 30,
            ..FungusTrainingSnapshotBin::default()
        };

        let shown = progress_detail(&data);

        assert_eq!(
            (shown.dungeon_id, shown.cur_round, shown.total_used_time),
            (8101, 2, 30)
        );
        let monster = FungusFighterMonsterDetail {
            fungus_id: 1,
            cur_hp_percentage: 50.0,
            is_alive: true,
            ..FungusFighterMonsterDetail::default()
        };
        assert_eq!(shown.monster_detail_list, [monster]);
        assert_eq!(shown.chosen_monster_list, [1]);
    }
}
