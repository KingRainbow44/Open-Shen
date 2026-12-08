//! The instable spray dungeon: its entry, avatar copies, rounds and gallery.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::ActivityDungeon;
use open_shen_feature_activity::activities::instable_spray::{
    InstableSprayBuffTime, InstableSprayLevel, InstableSprayRun, RoundEnd, entry_notify,
    finish_round, start_instable_spray, start_level, team_groups,
};
use open_shen_feature_activity::dungeon_context::opening_of_type;
use open_shen_player_core::avatar::TrialId;
use open_shen_player_core::avatar::mirror::{self, SnapshotKind};
use open_shen_player_core::avatar::trial::{self, DelNotify, GrantMode, TrialGrant};
use open_shen_player_core::team::specified::{set_entry_team, set_scene_team};
use open_shen_proto::game::{
    InstableSprayEnterDungeonReq, InstableSprayGalleryInfoNotify, SceneGalleryInfo,
    SceneGalleryInstableSprayBuffInfo, SceneGalleryInstableSprayInfo, scene_gallery_info,
};
use open_shen_resources::NewActivityType;
use open_shen_types::{Guid, PointId, Retcode, SceneId, Uid};
use open_shen_world_ability::{
    GroupTarget as AbilityTarget, attach_ability_groups, detach_ability_groups,
};
use open_shen_world_dungeon::{DungeonOutcome, DungeonScene, dungeon_of};
use open_shen_world_play::gallery::kinds::instable_spray::InstableSprayBuffs;
use open_shen_world_play::gallery::{mark_info, recipients};
use open_shen_world_play::{
    Gallery, GalleryKind, GalleryKindDef, ScoreUpdate, StopReason, register_gallery_kind,
};
use open_shen_world_scene::events::{LeftScene, SceneInitFinished};
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::scene::scene_entity;
use open_shen_world_scene::world::WorldState;
use tracing::{debug, warn};

use super::arena_challenge::in_own_single_world;
use crate::seam::dungeon::enter_activity_dungeon;

const GRANT: TrialGrant = TrialGrant::InstableSpray;
const KIND: SnapshotKind = SnapshotKind::INSTABLE_SPRAY;

const DEF: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::InstableSpray,
    init: |_, _| Ok(()),
    can_start: None,
    on_start: Some(on_gallery_start),
    on_stop: Some(on_gallery_stop),
    on_player_enter: None,
    fill_info: Some(fill_info),
    settle_detail: None,
    update_score: Some(update_score),
    on_avatar_died: None,
};

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        register_gallery_kind(world, DEF);
        world.resource_mut::<InfoHooks>().joining.push(on_joining);
    });

    r.on_notify(instable_spray_enter_dungeon);
    r.on_event(on_scene_init_finished);
    r.on_event(on_left_scene);
    r.on_player(PlayerPhase::Leaving, leave);
}

/// The level's buff groups on the player's team, for their removal.
#[derive(Component)]
struct TeamGroups(Vec<String>);

/// Never answered: no version maps `InstableSprayEnterDungeonRsp`, so a refusal is only logged.
fn instable_spray_enter_dungeon(
    world: &mut World,
    ctx: &HandlerCtx,
    req: InstableSprayEnterDungeonReq,
) {
    if let Err(retcode) = enter(world, ctx, &req) {
        debug!(
            "{} cannot enter the instable spray dungeon: {retcode:?}",
            ctx.uid
        );
    }
}

/// Checks the opening activity first, then the world and the dungeon, and enters.
fn enter(
    world: &mut World,
    ctx: &HandlerCtx,
    req: &InstableSprayEnterDungeonReq,
) -> Result<(), Retcode> {
    if opening_of_type(world, ctx.player, NewActivityType::InstableSpray).is_none() {
        return Err(Retcode::ACTIVITY_CLOSE);
    }

    let mode = world.resource::<WorldState>().mode;
    in_own_single_world(*world.resource::<WorldOwner>(), mode, ctx.uid)?;
    if dungeon_of(world, ctx.player).is_some() {
        return Err(Retcode::FAIL);
    }

    let start = start_instable_spray(world, ctx.player, req)?;

    enter_activity_dungeon(world, ctx.player, start, PointId(0)).map(|_| ())
}

fn run_of(world: &World, scene: Entity) -> Option<InstableSprayRun> {
    match world.get::<ActivityDungeon>(scene)? {
        ActivityDungeon::InstableSpray(run) => Some(run.clone()),
        _ => None,
    }
}

fn put_run(world: &mut World, scene: Entity, run: InstableSprayRun) {
    world
        .entity_mut(scene)
        .insert(ActivityDungeon::InstableSpray(run));
}

/// Makes each avatar copy once, then fields the copies as the entry team.
fn on_joining(world: &mut World, player: Entity, scene_id: SceneId) {
    let Some(scene) = scene_entity(world, scene_id) else {
        return;
    };

    let Some(mut run) = run_of(world, scene) else {
        return;
    };

    if run.in_dungeon_guids().is_empty() && !make_copies(world, player, &mut run) {
        warn!("the instable spray keeps the player's team: its copies were not made");
        recall(world, player);
        return;
    }

    let copies = run.in_dungeon_guids();
    put_run(world, scene, run);
    set_entry_team(world, player, &copies);
}

/// A trial of reason 10, or a snapshot of the formal avatar.
fn make_copies(world: &mut World, player: Entity, run: &mut InstableSprayRun) -> bool {
    for member in &mut run.avatars {
        let made = match member.is_trial {
            true => u32::try_from(member.avatar_id).ok().and_then(|trial_id| {
                trial::grant(world, player, TrialId(trial_id), GRANT, GrantMode::Force).ok()?
            }),
            false => mirror::snapshot(world, player, Guid(member.avatar_id), KIND).ok(),
        };
        let Some(guid) = made else {
            return false;
        };
        member.in_dungeon_guid = guid;
    }

    true
}

/// Sends the round's level notify once the scene is ready.
fn on_scene_init_finished(world: &mut World, event: &SceneInitFinished) {
    let Some(scene) = scene_entity(world, event.scene_id) else {
        return;
    };

    let Some(run) = run_of(world, scene) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let Some(notify) = entry_notify(&data, &run) else {
        return debug!(
            "instable spray stage {} has no level for round {}",
            run.stage_id, run.round
        );
    };

    send(world, Recipient::Player(event.uid), notify);
}

/// Takes the copies and buff groups off a player who left the dungeon.
fn on_left_scene(world: &mut World, event: &LeftScene) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        leave(world, player);
    }
}

/// Also a `Leaving` hook: a logout despawns the player before `LeftScene` drains.
fn leave(world: &mut World, player: Entity) {
    drop_team_groups(world, player);
    recall(world, player);
}

/// Removes the copies and brings the player's own team back.
fn recall(world: &mut World, player: Entity) {
    let trials = trial::remove_by_grant(world, player, GRANT, DelNotify::Send);
    let mirrors = mirror::remove_kind(world, player, KIND);
    if trials > 0 || mirrors > 0 {
        set_scene_team(world, player, &[]);
    }
}

fn drop_team_groups(world: &mut World, player: Entity) {
    let Some(TeamGroups(groups)) = world.entity_mut(player).take::<TeamGroups>() else {
        return;
    };

    let names = groups.iter().map(String::as_str);
    detach_ability_groups(world, player, AbilityTarget::Team, names);
}

fn creator(world: &World, scene: Entity) -> Option<Entity> {
    let uid: Uid = world.get::<DungeonScene>(scene)?.creator;
    world.resource::<PlayerIndex>().get(uid)
}

/// Caches the round's level and puts its buff groups on the team.
fn on_gallery_start(world: &mut World, gallery: Entity) {
    let Some(scene) = world.get::<Gallery>(gallery).map(|held| held.scene) else {
        return;
    };

    let Some(run) = run_of(world, scene) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let Some(level) = start_level(&data, &run) else {
        return warn!(
            "instable spray stage {} round {} has no level to cache",
            run.stage_id, run.round
        );
    };

    let groups = team_groups(&data, level.level_id);
    world.entity_mut(gallery).insert(level);
    let Some(player) = creator(world, scene) else {
        return;
    };

    drop_team_groups(world, player);
    attach_ability_groups(
        world,
        player,
        AbilityTarget::Team,
        groups.iter().map(String::as_str),
    );
    world.entity_mut(player).insert(TeamGroups(groups));
}

/// Takes the groups off.
///
/// A success or time up ends the round.
fn on_gallery_stop(world: &mut World, gallery: Entity, reason: StopReason) {
    let Some(scene) = world.get::<Gallery>(gallery).map(|held| held.scene) else {
        return;
    };

    if let Some(player) = creator(world, scene) {
        drop_team_groups(world, player);
    }

    if !matches!(reason, StopReason::LuaSuccess | StopReason::TimeUp) {
        return;
    }

    let Some(mut run) = run_of(world, scene) else {
        return;
    };

    let score = world
        .get::<InstableSprayLevel>(gallery)
        .map_or(0, |level| level.score);
    let data = world.resource::<GameData>().0.clone();
    let end = finish_round(&data, &mut run, score);
    put_run(world, scene, run);

    match end {
        Some(RoundEnd::Settle) => {
            open_shen_world_dungeon::settle(world, scene, DungeonOutcome::Success)
        }
        Some(RoundEnd::Next(notify)) => {
            for uid in recipients(world, gallery) {
                send(world, Recipient::Player(uid), notify.clone());
            }
        }
        None => debug!("instable spray round ended on a stage with no row"),
    }
}

/// Adds a kill's score, then updates a rolled buff's time.
fn update_score(world: &mut World, gallery: Entity, update: &ScoreUpdate) -> Result<(), Retcode> {
    let held = world.get::<Gallery>(gallery).ok_or(Retcode::FAIL)?;
    let (gallery_id, scene) = (held.id, held.scene);
    let number = |key: &str| {
        update
            .numbers
            .get(key)
            .and_then(|value| u32::try_from(*value).ok())
    };

    if let Some(monster_id) = number("monster_id") {
        add_kill_score(world, gallery, gallery_id.0, monster_id)?;
    }

    let (Some(buff_id), Some(time_s)) = (number("buff_id"), number("buff_max_time")) else {
        return Ok(());
    };

    update_rolled_buff(world, gallery, scene, buff_id, time_s);

    Ok(())
}

fn add_kill_score(
    world: &mut World,
    gallery: Entity,
    gallery_id: u32,
    monster_id: u32,
) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let param = data.dungeon().galleries.get(gallery_id);
    let param = param.map(|row| row.param.clone()).unwrap_or_default();
    let mut level = world
        .get_mut::<InstableSprayLevel>(gallery)
        .ok_or(Retcode::FAIL)?;
    let score = level.add_kill(&param, monster_id).ok_or(Retcode::FAIL)?;

    let notify =
        InstableSprayGalleryInfoNotify { score, ..InstableSprayGalleryInfoNotify::default() };
    for uid in recipients(world, gallery) {
        send(world, Recipient::Player(uid), notify.clone());
    }

    Ok(())
}

fn update_rolled_buff(
    world: &mut World,
    gallery: Entity,
    scene: Entity,
    buff_id: u32,
    time_s: u32,
) {
    let rolled = world
        .get::<InstableSprayBuffs>(gallery)
        .cloned()
        .unwrap_or_default();
    let now_ms = world
        .get::<PausableClock>(scene)
        .map_or(0, PausableClock::now_ms);
    if let Some(mut level) = world.get_mut::<InstableSprayLevel>(gallery) {
        level.update_buff(&rolled.0, buff_id, time_s, now_ms);
    }

    mark_info(world, gallery);
}

/// Fills the shown score and each level buff's times.
fn fill_info(world: &World, gallery: Entity, info: &mut SceneGalleryInfo) {
    let Some(level) = world.get::<InstableSprayLevel>(gallery) else {
        return;
    };

    let buff = |buff: &InstableSprayBuffTime| SceneGalleryInstableSprayBuffInfo {
        buff_id: buff.buff_id,
        buff_end_time: buff.end_ms,
        buff_max_time: buff.max_ms,
        ..SceneGalleryInstableSprayBuffInfo::default()
    };

    let instable_spray = SceneGalleryInstableSprayInfo {
        score: level.shown_score(),
        buff_info_list: level.buffs.iter().map(buff).collect(),
        ..SceneGalleryInstableSprayInfo::default()
    };

    info.info = Some(scene_gallery_info::Info::InstableSprayInfo(instable_spray));
}
