//! With world-play and feature-activity, the fungus fighter training gallery and its runtime.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::dungeon_context::opening_of_type;
use open_shen_feature_activity::fungus_training::{
    self, FungusSpawn, RoundEnd, RoundOutcome, RoundSettled,
};
use open_shen_lua::{MonsterScript, ScriptEvent};
use open_shen_proto::game::{
    FungusFighterTrainingGallerySettleNotify, FungusFighterTrainingInfoNotify, GalleryStopReason,
    SceneGalleryFungusFighterTrainingInfo, SceneGalleryInfo, scene_gallery_info,
};
use open_shen_resources::{NewActivityType, key_hash};
use open_shen_types::{ConfigId, DungeonId, EntityId, GroupId, Retcode, Uid, Vec3};
use open_shen_world_ability::{dynamic_value, set_server_global_value};
use open_shen_world_combat::{FightProps, set_hp_ratio};
use open_shen_world_dungeon::def::DungeonKind;
use open_shen_world_dungeon::{DungeonOutcome, DungeonPhase, DungeonScene, FailReason, settle};
use open_shen_world_gadget::MonsterDied;
use open_shen_world_group::api::{find_group, member};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::{Group, MemberKind};
use open_shen_world_group::spawn::{
    RemoveMode, SpawnSource, remove_member, spawn_member_with_values,
};
use open_shen_world_play::gallery::{find, scene_s, stop};
use open_shen_world_play::{
    Gallery, GalleryId, GalleryKind, GalleryKindDef, GallerySettled, ScoreUpdate, StopReason,
    register_gallery_kind,
};
use open_shen_world_scene::enter::{ScenePresence, TransferDest, TransferReason, begin_transfer};
use open_shen_world_scene::events::{LeftScene, SceneEnterDone};
use open_shen_world_scene::ids::{EntityIndex, InScene};
use open_shen_world_scene::team::entities::team_entity;
use tracing::debug;

use crate::console::args::ArgReader;

const TRAINING: &str = "DUNGEON_FUNGUS_FIGHTER_TRAINING";

pub(crate) const TRAINING_USAGE: &str = "fungustrain select <fungus_id,...> [<backup_id,...>] \
     | fungustrain backup <fungus_id> | fungustrain clear <dungeon_id>";

const DEF: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::FungusFightingTraining,
    init: |world, gallery| {
        world.entity_mut(gallery).insert(TrainingGallery::default());
        Ok(())
    },
    can_start: None,
    on_start: Some(|world, gallery| {
        world.entity_mut(gallery).insert(TrainingGallery::default());
    }),
    on_stop: None,
    on_player_enter: None,
    fill_info: Some(fill_info),
    settle_detail: None,
    update_score: Some(update_score),
    on_avatar_died: None,
};

/// Official `FungusFighterTrainingGallery`'s fields, as the info and the notify carry them.
#[derive(Component, Clone, Debug, Default, PartialEq)]
struct TrainingGallery(SceneGalleryFungusFighterTrainingInfo);

#[derive(Debug, PartialEq, Eq)]
enum TrainingAction {
    Select { fight: Vec<u32>, backup: Vec<u32> },
    Backup(u32),
    Clear(DungeonId),
}

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| register_gallery_kind(world, DEF));
    r.on_event(on_scene_enter_done);
    r.on_event(on_left_scene);
    r.on_event(on_monster_died);
    r.on_event(on_gallery_settled);
    r.on_event(send_final_settle);
}

/// Queued behind `DungeonSettled`, so `DungeonSettleNotify` goes first as in official `settle`.
#[derive(Debug)]
struct FinalSettle {
    uid: Uid,
    notify: FungusFighterTrainingGallerySettleNotify,
}

impl Event for FinalSettle {}

fn send_final_settle(world: &mut World, settled: &FinalSettle) {
    send(
        world,
        Recipient::Player(settled.uid),
        settled.notify.clone(),
    );
}

/// Official `updatePlayerScore`: each named field, a buff's start the scene time, then the notify.
fn update_score(world: &mut World, gallery: Entity, update: &ScoreUpdate) -> Result<(), Retcode> {
    let held = world.get::<Gallery>(gallery).ok_or(Retcode::FAIL)?;
    let (scene, players) = (held.scene, held.players.clone());
    let now_s = scene_s(world, scene);
    let mut training = world
        .get_mut::<TrainingGallery>(gallery)
        .ok_or(Retcode::FAIL)?;
    apply_score(&mut training.0, update, now_s);
    let info = training.0.clone();

    let notify = FungusFighterTrainingInfoNotify {
        killed_monster_count: info.killed_monster_count,
        buff_last_time: info.buff_last_time,
        buff_start_time: info.buff_start_time,
        max_monster_count: info.max_monster_count,
        rest_skill_count: info.rest_skill_count,
        max_skill_count: info.max_skill_count,
        buff_id: info.buff_id,
        ..FungusFighterTrainingInfoNotify::default()
    };
    send(world, Recipient::Players(players), notify);
    Ok(())
}

/// A missing key keeps its field, as official's no-exception table reads do.
fn apply_score(info: &mut SceneGalleryFungusFighterTrainingInfo, update: &ScoreUpdate, now_s: u32) {
    let read = |key| {
        update
            .numbers
            .get(key)
            .and_then(|&value| u32::try_from(value).ok())
    };
    if let Some(killed) = read("killed_monster_count") {
        info.killed_monster_count = killed;
    }
    if let Some(last) = read("buff_last_time") {
        info.buff_last_time = last;
        if last == 0 {
            info.buff_start_time = 0;
            info.buff_id = 0;
        } else {
            info.buff_id = read("buff_id").unwrap_or(info.buff_id);
            info.buff_start_time = now_s;
        }
    }
    let counts = [
        ("max_monster_count", &mut info.max_monster_count),
        ("rest_skill_count", &mut info.rest_skill_count),
        ("max_skill_count", &mut info.max_skill_count),
    ];
    for (key, field) in counts {
        if let Some(value) = read(key) {
            *field = value;
        }
    }
}

fn fill_info(world: &World, gallery: Entity, info: &mut SceneGalleryInfo) {
    let Some(training) = world.get::<TrainingGallery>(gallery) else {
        return;
    };
    let training = training.0.clone();
    info.info = Some(scene_gallery_info::Info::FungusFighterTrainingInfo(
        training,
    ));
}

/// The player's training dungeon: its scene and id, `None` in any other scene.
fn training_scene(world: &World, player: Entity) -> Option<(Entity, DungeonId)> {
    let scene = world.get::<ScenePresence>(player)?.scene;
    let instance = world.get::<DungeonScene>(scene)?;
    let is_training = instance.def.kind == DungeonKind::Other(TRAINING.into());

    is_training.then_some((scene, instance.def.id))
}

fn player_of(world: &World, uid: Uid) -> Option<Entity> {
    world.resource::<PlayerIndex>().get(uid)
}

/// Official `onPostEnterSceneEvent`: a started run's skill count goes on the team entity.
fn on_scene_enter_done(world: &mut World, event: &SceneEnterDone) {
    let Some(player) = player_of(world, event.uid) else {
        return;
    };
    let Some((scene, dungeon_id)) = training_scene(world, player) else {
        return;
    };
    let Some(skill) = fungus_training::training_entered(world, player, scene, dungeon_id) else {
        return;
    };

    let team = team_entity(world, event.uid, scene);
    let set = team
        .is_some_and(|team| set_server_global_value(world, team, &skill.key, skill.count as f32));
    if !set {
        debug!(
            "fungus training {dungeon_id}: skill count not set on {}",
            event.uid
        );
    }
}

fn on_left_scene(world: &mut World, event: &LeftScene) {
    if let Some(player) = player_of(world, event.uid) {
        fungus_training::training_left(world, player);
    }
}

/// Official `DungeonScene::onMonsterDie` for a fungus dungeon; the last fungus stops the gallery.
fn on_monster_died(world: &mut World, event: &MonsterDied) {
    let Some(instance) = world.get::<DungeonScene>(event.scene) else {
        return;
    };
    if instance.def.kind != DungeonKind::Other(TRAINING.into()) {
        return;
    }
    let Some(player) = player_of(world, instance.creator) else {
        return;
    };
    let Some(gallery_id) = fungus_training::fungus_died(world, player, event.entity_id) else {
        return;
    };

    if let Some(gallery) = find(world, event.scene, GalleryId(gallery_id)) {
        stop(world, gallery, StopReason::FungusAllDie, false);
    }
}

/// Official `onFungusFighterTrainingGallerySettleEvent`, read off the scene for the runtime.
fn on_gallery_settled(world: &mut World, event: &GallerySettled) {
    let Some(player) = player_of(world, event.uid) else {
        return;
    };
    let Some((scene, dungeon_id)) = training_scene(world, player) else {
        return;
    };
    let end = round_end(world, player, scene, dungeon_id, event);
    let settled = fungus_training::training_gallery_settled(world, player, scene, dungeon_id, &end);
    let Some(settled) = settled else {
        return;
    };

    apply_round(world, event.uid, scene, settled);
}

fn round_end(
    world: &World,
    player: Entity,
    scene: Entity,
    dungeon_id: DungeonId,
    event: &GallerySettled,
) -> RoundEnd {
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().fungus;
    let row = tables.training_dungeons.get(dungeon_id);
    let instance = world.get::<DungeonScene>(scene);
    let dungeon_settled = instance.is_some_and(|instance| {
        !matches!(
            instance.phase,
            DungeonPhase::Created | DungeonPhase::Running
        )
    });
    let alive = fungus_training::alive_fungus(world, player);
    let hp_percentages = alive
        .into_iter()
        .filter_map(|id| Some((id, hp_percentage(world, scene, id)?)))
        .collect::<BTreeMap<_, _>>();
    let gadget_life_percentage = row
        .and_then(|row| defended_life(world, scene, row.gallery_id, row.defend_config_id))
        .unwrap_or(0);

    RoundEnd {
        gallery_id: event.gallery_id.0,
        used_time: u32::try_from(event.result.duration.as_secs()).unwrap_or(u32::MAX),
        reason: GalleryStopReason(event.result.reason.code() as i32),
        dungeon_settled,
        skill_count: skill_count(world, player, scene),
        gadget_life_percentage,
        hp_percentages,
    }
}

/// Official `getSkillCount`: the team's value under the base row's key, truncated.
fn skill_count(world: &World, player: Entity, scene: Entity) -> Option<u32> {
    let uid = world.get::<PlayerUid>(player)?.0;
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().fungus;
    let (activity, _) = opening_of_type(world, player, NewActivityType::FungusFighter)?;
    let base = tables.bases.get(activity.0)?;
    let team = team_entity(world, uid, scene)?;
    let value = dynamic_value(world, team, key_hash(&base.skill_name))?;

    Some(value as u32)
}

/// Official `saveShapshot`'s read: hp over max in percent, nothing for a dead or hp-less one.
fn hp_percentage(world: &World, scene: Entity, id: EntityId) -> Option<f32> {
    let entity = world.resource::<EntityIndex>().get(scene, id)?;
    let props = world.get::<FightProps>(entity)?;
    let (max, cur) = (props.max_hp(), props.cur_hp());
    if max <= f32::EPSILON || cur <= f32::EPSILON {
        return None;
    }

    Some((cur / max * 100.0).min(100.0))
}

/// Official `getCurGadgetLifePercentage`: the defended gadget in the gallery's control group.
fn defended_life(world: &World, scene: Entity, gallery_id: u32, config: ConfigId) -> Option<u32> {
    let data = world.resource::<GameData>().0.clone();
    let control = data.dungeon().galleries.get(gallery_id)?.control_group_id;
    let group = find_group(world, scene, control)?;
    let gadget = member(world, group, MemberKind::Gadget, config)?;
    let props = world.get::<FightProps>(gadget)?;
    let max = props.max_hp();
    if max < f32::EPSILON {
        return None;
    }

    Some((props.cur_hp() * 100.0 / max) as u32)
}

/// The seam's half of a round settle: the dungeon's settle or the transfer, then the removals.
fn apply_round(world: &mut World, uid: Uid, scene: Entity, settled: RoundSettled) {
    match settled.outcome {
        RoundOutcome::Unsettled => {}
        RoundOutcome::Won(notify) => {
            settle(world, scene, DungeonOutcome::Success);
            emit(world, FinalSettle { uid, notify });
        }
        RoundOutcome::Lost => settle(world, scene, DungeonOutcome::Fail(FailReason::Script)),
        RoundOutcome::NextRound { group, point } => {
            if let Some(player) = player_of(world, uid) {
                transfer_to_point(world, player, scene, group, point);
            }
        }
    }
    for id in settled.removed {
        if let Some(entity) = world.resource::<EntityIndex>().get(scene, id) {
            remove_member(world, entity, RemoveMode::Silent);
        }
    }
}

/// Official `transferPlayerToSpecifiedPos`; a row with no point stays put, the runtime resent.
fn transfer_to_point(world: &mut World, player: Entity, scene: Entity, group: GroupId, point: u32) {
    let Some((pos, rot)) = group_point(world, scene, group, point) else {
        debug!("fungus training: no point {point} in group {group}, no transfer");
        return;
    };
    let Some(scene_id) = world.get::<ScenePresence>(player).map(|held| held.scene_id) else {
        return;
    };

    let dest = TransferDest::Pos {
        scene_id,
        pos,
        rot: Some(rot),
    };
    if let Err(retcode) = begin_transfer(world, player, dest, TransferReason::FungusFighter) {
        debug!("fungus training transfer to point {point} refused: {retcode:?}");
    }
}

fn group_point(world: &World, scene: Entity, group: GroupId, point: u32) -> Option<(Vec3, Vec3)> {
    let group = find_group(world, scene, group)?;
    let script = &world.get::<Group>(group)?.script;
    let mut points = script.points.iter();
    let point = points.find(|held| held.config_id == ConfigId(point))?;

    Some((point.pos, point.rot))
}

/// Official `createMonster` from `createFungusMonsters`: the script monster on the group point.
fn spawn_fungus(world: &mut World, scene: Entity, spawn: &FungusSpawn) -> Option<EntityId> {
    let (pos, rot) = group_point(world, scene, spawn.group, spawn.point)?;
    let group = find_group(world, scene, spawn.group)?;
    let script = world.get::<Group>(group)?.script.clone();
    let mut monsters = script.monsters.iter();
    let monster = monsters.find(|held| held.config_id == spawn.config_id)?;
    let monster = MonsterScript {
        pos,
        rot,
        ..monster.clone()
    };
    let level = monster.level;
    let source = SpawnSource::Monster(&monster);
    let entity = spawn_member_with_values(world, group, level, source, &BTreeMap::new()).ok()?;

    set_hp_ratio(world, entity, spawn.hp_percentage / 100.0);
    world.get::<InScene>(entity).map(|held| held.id)
}

/// The requests the 7.2 client has no command id for, as their handlers run them.
pub(crate) fn console(
    world: &mut World,
    player: Entity,
    args: &[String],
) -> Result<Vec<String>, String> {
    let refused = |retcode: Retcode| format!("refused: {retcode:?}");
    match console_arg(args)? {
        TrainingAction::Select { fight, backup } => {
            select(world, player, &fight, &backup).map_err(refused)?;
            Ok(vec![format!("picked {fight:?} with backups {backup:?}")])
        }
        TrainingAction::Backup(fungus_id) => {
            use_backup(world, player, fungus_id).map_err(refused)?;
            Ok(vec![format!("sent in backup {fungus_id}")])
        }
        TrainingAction::Clear(dungeon_id) => {
            fungus_training::clear_snapshot(world, player, dungeon_id).map_err(refused)?;
            Ok(vec![format!("cleared dungeon {dungeon_id}'s snapshot")])
        }
    }
}

fn console_arg(args: &[String]) -> Result<TrainingAction, String> {
    let usage = || format!("usage: {TRAINING_USAGE}");
    let ids = |arg: &str| {
        arg.split(',')
            .map(|id| id.trim().parse::<u32>().map_err(|_| usage()))
            .collect::<Result<Vec<_>, _>>()
    };
    let number = |arg: &String, what| {
        let mut reader = ArgReader::new(std::slice::from_ref(arg));
        reader.u32(what).map_err(|error| error.to_string())
    };

    match args {
        [action, fight] if action.eq_ignore_ascii_case("select") => Ok(TrainingAction::Select {
            fight: ids(fight)?,
            backup: Vec::new(),
        }),
        [action, fight, backup] if action.eq_ignore_ascii_case("select") => {
            Ok(TrainingAction::Select {
                fight: ids(fight)?,
                backup: ids(backup)?,
            })
        }
        [action, fungus] if action.eq_ignore_ascii_case("backup") => {
            Ok(TrainingAction::Backup(number(fungus, "fungus_id")?))
        }
        [action, dungeon] if action.eq_ignore_ascii_case("clear") => Ok(TrainingAction::Clear(
            DungeonId(number(dungeon, "dungeon_id")?),
        )),
        _ => Err(usage()),
    }
}

/// Official `FungusFighterTrainingSelectFungusReq`, then `EVENT_TRAINING_FUNGUS_SELECT_DONE`.
fn select(world: &mut World, player: Entity, fight: &[u32], backup: &[u32]) -> Result<(), Retcode> {
    let (scene, dungeon_id) = training_scene(world, player).ok_or(Retcode::FAIL)?;
    let group = control_group(world, scene, dungeon_id).ok_or(Retcode::FAIL)?;
    let mut spawn = |world: &mut World, wanted: &FungusSpawn| spawn_fungus(world, scene, wanted);
    let picked =
        fungus_training::select_fungus(world, player, dungeon_id, fight, backup, &mut spawn)?;
    if picked.is_none() {
        return Ok(());
    }

    let event = GroupEvent::new(
        EventType::TrainingFungusSelectDone,
        GroupTarget::Group(group),
        ScriptEvent::default(),
    );
    raise(world, event);
    Ok(())
}

/// The training gallery's control group, looked up first so a missing one spawns no fungus.
fn control_group(world: &World, scene: Entity, dungeon_id: DungeonId) -> Option<Entity> {
    let data = world.resource::<GameData>().0.clone();
    let row = data.activity().fungus.training_dungeons.get(dungeon_id)?;
    let gallery = data.dungeon().galleries.get(row.gallery_id)?;

    find_group(world, scene, gallery.control_group_id)
}

/// Official `FungusFighterUseBackupFungusReq`.
fn use_backup(world: &mut World, player: Entity, fungus_id: u32) -> Result<(), Retcode> {
    let (scene, _) = training_scene(world, player).ok_or(Retcode::FAIL)?;
    let mut spawn = |world: &mut World, wanted: &FungusSpawn| spawn_fungus(world, scene, wanted);
    fungus_training::use_backup(world, player, &[fungus_id], &mut spawn)
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::signal;

    use super::*;

    fn update(pairs: &[(&str, i64)]) -> ScoreUpdate {
        let pairs = pairs.iter().map(|(key, value)| ((*key).to_owned(), *value));
        ScoreUpdate {
            numbers: pairs.collect(),
            ..ScoreUpdate::default()
        }
    }

    #[test]
    fn a_score_update_keeps_named_fields_and_times_a_buff_from_the_scene_clock() {
        let mut info = SceneGalleryFungusFighterTrainingInfo::default();

        apply_score(
            &mut info,
            &update(&[("killed_monster_count", 3), ("max_monster_count", 9)]),
            40,
        );
        apply_score(
            &mut info,
            &update(&[("buff_last_time", 10), ("buff_id", 2)]),
            50,
        );
        let buffed = info.clone();
        apply_score(
            &mut info,
            &update(&[("rest_skill_count", 1), ("max_skill_count", 6)]),
            60,
        );
        let kept = info.clone();
        apply_score(&mut info, &update(&[("buff_last_time", 0)]), 70);

        assert_eq!(
            (buffed.killed_monster_count, buffed.max_monster_count),
            (3, 9)
        );
        assert_eq!(
            (
                buffed.buff_last_time,
                buffed.buff_id,
                buffed.buff_start_time
            ),
            (10, 2, 50)
        );
        assert_eq!(
            (
                kept.rest_skill_count,
                kept.max_skill_count,
                kept.buff_start_time
            ),
            (1, 6, 50)
        );
        assert_eq!(
            (info.buff_last_time, info.buff_id, info.buff_start_time),
            (0, 0, 0)
        );
        assert_eq!(info.killed_monster_count, 3);
    }

    #[test]
    fn the_console_parses_each_request_and_refuses_a_bad_line() {
        let parse = |line: &str| console_arg(&crate::console::args::tokenize(line).unwrap());

        let select = TrainingAction::Select {
            fight: vec![1, 5],
            backup: vec![9],
        };
        assert_eq!(parse("select 1,5 9"), Ok(select));
        let alone = TrainingAction::Select {
            fight: vec![1],
            backup: Vec::new(),
        };
        assert_eq!(parse("SELECT 1"), Ok(alone));
        assert_eq!(parse("backup 9"), Ok(TrainingAction::Backup(9)));
        assert_eq!(
            parse("clear 8101"),
            Ok(TrainingAction::Clear(DungeonId(8101)))
        );
        let usage = Err(format!("usage: {TRAINING_USAGE}"));
        for refused in [
            "",
            "select",
            "backup",
            "select 1 2 3",
            "rename 1",
            "select 1,x",
        ] {
            assert_eq!(parse(refused), usage, "{refused}");
        }
        assert!(parse("backup x").is_err());
    }

    #[test]
    fn the_final_settle_notify_waits_until_the_dungeon_settle_is_delivered() {
        const UID: Uid = Uid(100_000_001);
        let mut registrar = Registrar::new();
        registrar.add(open_shen_world_play::PLUGIN);
        registrar.add(open_shen_feature_activity::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        let registry = registrar.finish().unwrap();
        let mut world = World::new();
        world.init_resource::<Outbox>();
        world.init_resource::<SignalQueue>();
        let scene = world.spawn_empty().id();
        let notify = FungusFighterTrainingGallerySettleNotify {
            settle_round: 3,
            is_final_settle: true,
            ..FungusFighterTrainingGallerySettleNotify::default()
        };
        let won = RoundSettled {
            outcome: RoundOutcome::Won(notify.clone()),
            removed: Vec::new(),
        };

        apply_round(&mut world, UID, scene, won);
        let before = world.resource_mut::<Outbox>().take();
        let mut react = Schedule::default();
        signal::settle(
            &mut world,
            registry.routes(),
            &mut react,
            SettleLimits::default(),
        );
        let after = world.resource_mut::<Outbox>().take();

        assert!(before.is_empty());
        let sent: Vec<_> = after
            .into_iter()
            .filter_map(|outbound| {
                FungusFighterTrainingGallerySettleNotify::try_from(outbound.packet).ok()
            })
            .collect();
        assert_eq!(sent, vec![notify]);
    }
}
