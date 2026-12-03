//! The roguelike dungeon's runs: the entry, its mirrored team, level settles and the next level.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::roguelike_card::{
    RoguelikeValues, TeamValue, entered_level, notify_entered_level, team_value_changed,
};
use open_shen_feature_activity::roguelike_cell::{
    CellStateEvent, change_cell_state, constructed_cells, enter_notify, heal_spring,
    settle_challenge, switch_avatar,
};
use open_shen_feature_activity::roguelike_gadget::{
    RoguelikeRoomsChanged, RoomGadget, RoomOperator, room_gadgets,
};
use open_shen_feature_activity::roguelike_run::{
    EnterRoguelikeNextLevel, InRoguelikeLevel, LevelEnd, RoguelikeRun, SNAPSHOT, avatar_died,
    monster_died, next_level_start, rune_left, settle_level, start_stage, trigger_rune,
};
use open_shen_feature_activity::{ActivityDungeon, DungeonStart};
use open_shen_lua::ScriptEvent;
use open_shen_player_core::avatar::mirror;
use open_shen_player_core::team::specified::{set_entry_team, set_scene_team};
use open_shen_player_quest::{QuestTrigger, trigger};
use open_shen_proto::game::dungeon_settle_notify::Detail;
use open_shen_proto::game::{
    GadgetBornType, RogueSwitchAvatarReq, RogueSwitchAvatarRsp,
    RoguelikeSelectAvatarAndEnterDungeonReq, TriggerRoguelikeRuneReq, TriggerRoguelikeRuneRsp,
};
use open_shen_resources::{RogueGadgetDir, RogueGadgetType};
use open_shen_types::{GadgetId, GroupId, Guid, LifeState, PointId, Retcode, SceneId, Uid};
use open_shen_world_ability::TeamServerGlobalValueChanged;
use open_shen_world_ability::values::{add_server_global_value, set_server_global_value};
use open_shen_world_combat::{AvatarDied, HealAmount, HpReason, Life, ReviveHp, heal, revive};
use open_shen_world_dungeon::enter::{QuitReason, quit};
use open_shen_world_dungeon::{
    DungeonOutcome, DungeonPhase, DungeonScene, DungeonSettled, enter_from,
};
use open_shen_world_gadget::roguelike::RoguelikeOperator;
use open_shen_world_gadget::state::{gadget_state, set_state};
use open_shen_world_gadget::{
    GadgetSpawn, Interactable, MonsterDied, SceneReviseLevel, spawn_gadget,
};
use open_shen_world_group::api::find_group;
use open_shen_world_group::challenge::ChallengeSettle;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise_now};
use open_shen_world_group::group::Group;
use open_shen_world_scene::enter::{Entering, ScenePresence};
use open_shen_world_scene::events::{EnteredScene, LeftScene};
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::scene::scene_entity;
use open_shen_world_scene::team::entities::TeamEntity;
use open_shen_world_scene::world::{WorldMode, WorldState};
use tracing::{debug, warn};

use super::dungeon::{attach_start, enter_activity_dungeon};

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.resource_mut::<InfoHooks>().joining.push(on_joining);
    });
    r.on_notify(roguelike_select_avatar_and_enter_dungeon);
    r.on_request(trigger_roguelike_rune);
    r.on_request(rogue_switch_avatar);
    r.on_event(on_left_scene);
    r.on_event(on_entered_level);
    r.on_event(on_team_value_changed);
    r.on_event(on_rooms_changed);
    r.on_event(on_monster_died);
    r.on_event(on_avatar_died);
    // A logout despawns the player before its `LeftScene` drains, so the copies go here first.
    r.on_player(PlayerPhase::Leaving, leave);
    r.on_intent(enter_next_level);
}

/// Official `PostEnterRogueDungeonEvent`, on every entry of a run's level, a re-entry included.
pub(super) fn register_quest(r: &mut Registrar) {
    r.init_world(|world, _| {
        world
            .resource_mut::<InfoHooks>()
            .joining
            .push(raise_enter_trigger);
    });
}

fn raise_enter_trigger(world: &mut World, player: Entity, scene_id: SceneId) {
    let scene = scene_entity(world, scene_id);
    let context = scene.and_then(|scene| world.get::<ActivityDungeon>(scene));
    if let Some(ActivityDungeon::Roguelike(run)) = context {
        let stage_id = run.stage_id;
        trigger(world, player, QuestTrigger::EnterRogueDungeon { stage_id });
    }
}

/// The 7.2 client sends 9347 but has no reply command, so a refusal only logs.
fn roguelike_select_avatar_and_enter_dungeon(
    world: &mut World,
    ctx: &HandlerCtx,
    req: RoguelikeSelectAvatarAndEnterDungeonReq,
) {
    let onstage: Vec<Guid> = req
        .onstage_avatar_guid_list
        .iter()
        .copied()
        .map(Guid)
        .collect();
    let backstage: Vec<Guid> = req
        .backstage_avatar_guid_list
        .iter()
        .copied()
        .map(Guid)
        .collect();
    let entered = in_own_single_world(world, ctx.uid)
        .and_then(|()| start_stage(world, ctx.player, req.stage_id, &onstage, &backstage))
        .and_then(|start| enter_activity_dungeon(world, ctx.player, start, PointId(0)));
    if let Err(retcode) = entered {
        debug!(
            "{} cannot start roguelike stage {}: {retcode:?}",
            ctx.uid, req.stage_id
        );
    }
}

/// Official `isInMyPlayerWorld`, false in a home world, then `checkMpStatus`.
fn in_own_single_world(world: &World, uid: Uid) -> Result<(), Retcode> {
    let owner = world.resource::<WorldOwner>();
    if owner.uid != uid || owner.kind == WorldKind::Home {
        return Err(Retcode::NOT_IN_SELF_SCENE);
    }
    if world.resource::<WorldState>().mode == WorldMode::Multi {
        return Err(Retcode::MP_IN_MP_MODE);
    }

    Ok(())
}

/// Official `triggerRoguelikeRune` needs the player in the run's dungeon; the reply always echoes.
fn trigger_roguelike_rune(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TriggerRoguelikeRuneReq,
) -> TriggerRoguelikeRuneRsp {
    let triggered = match current_run(world, ctx.player) {
        Some(_) => trigger_rune(world, ctx.player, req.rune_id).map(|_| ()),
        None => Err(Retcode::FAIL),
    };
    if let Err(retcode) = triggered {
        debug!(
            "{} cannot trigger roguelike rune {}: {retcode:?}",
            ctx.uid, req.rune_id
        );
    }

    TriggerRoguelikeRuneRsp {
        retcode: triggered.err().unwrap_or(Retcode::SUCC).0,
        rune_id: req.rune_id,
        available_count: rune_left(world, ctx.player, req.rune_id),
        ..TriggerRoguelikeRuneRsp::default()
    }
}

/// Official `switchAvatar`; the reply echoes the request's room and lists.
fn rogue_switch_avatar(
    world: &mut World,
    ctx: &HandlerCtx,
    req: RogueSwitchAvatarReq,
) -> RogueSwitchAvatarRsp {
    let onstage: Vec<Guid> = req
        .onstage_avatar_guid_list
        .iter()
        .copied()
        .map(Guid)
        .collect();
    let cur = Guid(req.cur_avatar_guid);
    let switched = switch_avatar(
        world,
        ctx.player,
        req.dungeon_id,
        req.cell_id,
        &onstage,
        cur,
    );
    let mut rsp = RogueSwitchAvatarRsp {
        retcode: Retcode::SUCC.0,
        ..RogueSwitchAvatarRsp::default()
    };
    match switched {
        Ok(backstage) => {
            rsp.cell_id = req.cell_id;
            rsp.dungeon_id = req.dungeon_id;
            rsp.cur_avatar_guid = req.cur_avatar_guid;
            rsp.onstage_avatar_guid_list = req.onstage_avatar_guid_list;
            rsp.backstage_avatar_guid_list = backstage.into_iter().map(|guid| guid.0).collect();
        }
        Err(retcode) => {
            debug!("{} cannot switch the roguelike team: {retcode:?}", ctx.uid);
            rsp.retcode = retcode.0;
        }
    }

    rsp
}

/// Official `onRogueHealAvatarsReq`, which waits on a 7.2 command id for `RogueHealAvatarsReq`.
#[expect(dead_code, reason = "no 7.2 command id reaches it")]
fn heal_spring_room(
    world: &mut World,
    player: Entity,
    uid: Uid,
    dungeon_id: u32,
    cell_id: u32,
) -> Result<(), Retcode> {
    let spring = heal_spring(world, player, dungeon_id, cell_id)?;
    for copy in spring.copies {
        let Some(avatar) = mirror::by_guid(world, player, copy) else {
            continue;
        };
        let dead = world
            .get::<Life>(avatar)
            .is_some_and(|life| life.state == LifeState::Dead);
        let reason = HpReason::AddRoguelikeSpring;
        if dead {
            if let Err(error) = revive(world, avatar, ReviveHp::Ratio(spring.ratio), reason) {
                debug!("roguelike spring did not revive {copy:?}: {error}");
            }
        } else {
            heal(world, avatar, HealAmount::MaxHpRatio(spring.ratio), reason);
        }
    }

    if let Some(scene) = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene)
    {
        raise_cell_state_change(world, scene, uid, spring.state);
    }
    change_cell_state(world, player, spring.state, None)
}

/// Official `EVENT_ROGUE_CELL_STATE_CHANGE`, raised before the room's state applies.
fn raise_cell_state_change(world: &mut World, scene: Entity, uid: Uid, event: CellStateEvent) {
    let Some(group) = find_group(world, scene, GroupId(event.group_id)) else {
        return debug!("roguelike room group {} is not loaded", event.group_id);
    };
    let evt = ScriptEvent {
        param1: event.state.into(),
        param2: event.pool.into(),
        uid: Some(uid),
        ..ScriptEvent::default()
    };
    let kind = EventType::RogueCellStateChange;
    raise_now(world, GroupEvent::new(kind, GroupTarget::Group(group), evt));
}

/// Official `onPostEnterSceneEvent`: each room's group hears its kind, then the level is sent.
fn on_entered_level(world: &mut World, event: &EnteredScene) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let Some(scene) = scene_entity(world, event.scene_id) else {
        return;
    };
    if !matches!(
        world.get::<ActivityDungeon>(scene),
        Some(ActivityDungeon::Roguelike(_))
    ) {
        return;
    }
    spawn_room_gadgets(world, player, event.uid, scene);
    for cell in constructed_cells(world, player) {
        let Some(group) = find_group(world, scene, GroupId(cell.group_id)) else {
            debug!("roguelike room group {} is not loaded", cell.group_id);
            continue;
        };
        let evt = ScriptEvent {
            param1: cell.cell_id.into(),
            param2: cell.cell_type.into(),
            uid: Some(event.uid),
            ..ScriptEvent::default()
        };
        let kind = EventType::RogueCellConstruct;
        raise_now(world, GroupEvent::new(kind, GroupTarget::Group(group), evt));
    }

    let revise_level = world
        .get::<SceneReviseLevel>(scene)
        .map_or(0, |level| level.0);
    if let Some(notify) = enter_notify(world, player, revise_level) {
        send(world, Recipient::Player(event.uid), notify);
    }
    let values = entered_level(world, player);
    set_run_values(world, scene, event.uid, &values);
    notify_entered_level(world, player);
}

/// The room and side a level's door or operator stands for.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct RoomGadgetOf {
    uid: Uid,
    cell_id: u32,
    kind: RogueGadgetType,
    dir: Option<RogueGadgetDir>,
}

impl RoomGadgetOf {
    fn of(uid: Uid, gadget: &RoomGadget) -> Self {
        Self {
            uid,
            cell_id: gadget.cell_id,
            kind: gadget.kind,
            dir: gadget.dir,
        }
    }
}

/// Official `buildCellEntities`' doors and operators; a re-entry keeps the ones already there.
fn spawn_room_gadgets(world: &mut World, player: Entity, uid: Uid, scene: Entity) {
    if !placed_room_gadgets(world, scene, uid).is_empty() {
        return;
    }
    // Official passes the revise level plus one as the gadgets' level.
    let level = world
        .get::<SceneReviseLevel>(scene)
        .map_or(0, |level| level.0)
        + 1;

    for gadget in room_gadgets(world, player) {
        let entity = world.spawn(RoomGadgetOf::of(uid, &gadget)).id();
        if let Some(room) = gadget.operator {
            world.entity_mut(entity).insert(operator(room));
        }
        let spawn = GadgetSpawn {
            entity: Some(entity),
            scene,
            gadget_id: GadgetId(gadget.gadget_id),
            pos: gadget.pos,
            rot: gadget.rot,
            born: GadgetBornType::NONE,
            state: gadget.state,
            interact: Interactable::Enabled,
            owner: None,
            script: None,
            level,
        };
        if let Err(error) = spawn_gadget(world, spawn) {
            debug!(
                "roguelike room {} gadget not spawned: {error}",
                gadget.cell_id
            );
            world.despawn(entity);
        }
    }
}

/// Official `afterChangeCellState`, `banSpring` and `recoverSpring` on the placed gadgets.
fn on_rooms_changed(world: &mut World, event: &RoguelikeRoomsChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let Some(scene) = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene)
    else {
        return;
    };
    let wanted = room_gadgets(world, player);

    for (entity, of) in placed_room_gadgets(world, scene, event.uid) {
        let gadget = wanted
            .iter()
            .find(|gadget| RoomGadgetOf::of(event.uid, gadget) == of);
        let Some(gadget) = gadget else {
            continue;
        };
        if let Some(room) = gadget.operator {
            world.entity_mut(entity).insert(operator(room));
        }
        if gadget_state(world, entity) == Some(gadget.state) {
            continue;
        }
        if let Err(error) = set_state(world, entity, gadget.state) {
            debug!(
                "roguelike room {} gadget kept its state: {error}",
                of.cell_id
            );
        }
    }
}

fn placed_room_gadgets(world: &World, scene: Entity, uid: Uid) -> Vec<(Entity, RoomGadgetOf)> {
    let Some(mut placed) = world.try_query::<(Entity, &RoomGadgetOf, &InScene)>() else {
        return Vec::new();
    };
    let placed = placed.iter(world);
    let ours = placed.filter(|(_, of, held)| of.uid == uid && held.scene == scene);
    ours.map(|(entity, of, _)| (entity, *of)).collect()
}

fn operator(room: RoomOperator) -> RoguelikeOperator {
    RoguelikeOperator {
        cell_config_id: room.cell_config_id,
        cell_id: room.cell_id,
        cell_type: room.cell_type,
        cell_state: room.cell_state,
    }
}

/// Official `onTeamServerGlobalValueChangeEvent`, which keeps a run's dynamic values live.
fn on_team_value_changed(world: &mut World, event: &TeamServerGlobalValueChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    team_value_changed(world, player, &event.key, event.value);
}

/// Official `DungeonScene::onMonsterDie`: a death before the level settles counts for its players.
fn on_monster_died(world: &mut World, event: &MonsterDied) {
    let Some(ActivityDungeon::Roguelike(run)) = world.get::<ActivityDungeon>(event.scene) else {
        return;
    };
    let stage_id = run.stage_id;
    let Some(instance) = world.get::<DungeonScene>(event.scene) else {
        return;
    };
    if !matches!(
        instance.phase,
        DungeonPhase::Created | DungeonPhase::Running
    ) {
        return;
    }

    for uid in instance.players.clone() {
        if let Some(player) = world.resource::<PlayerIndex>().get(uid) {
            monster_died(world, player, stage_id);
        }
    }
}

/// Official `onAvatarDieEvent` for an onstage copy; the level's team holds only the run's copies.
fn on_avatar_died(world: &mut World, event: &AvatarDied) {
    let Some(ActivityDungeon::Roguelike(run)) = world.get::<ActivityDungeon>(event.scene) else {
        return;
    };
    let stage_id = run.stage_id;
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    avatar_died(world, player, stage_id);
}

/// Official `setTeamSGV` and `setAvatarSGV` of the run's cards and curses on the level's entry.
fn set_run_values(world: &mut World, scene: Entity, uid: Uid, values: &RoguelikeValues) {
    if let Some(team) = team_entity(world, scene, uid) {
        for (key, value) in &values.team {
            match *value {
                TeamValue::Set(value) => set_server_global_value(world, team, key, value),
                TeamValue::Add(delta) => add_server_global_value(world, team, key, delta).is_some(),
            };
        }
    }
    for (guid, key, value) in &values.avatars {
        let Some(avatar) = world.resource::<GuidIndex>().get(*guid) else {
            continue;
        };
        set_server_global_value(world, avatar, key, *value);
    }
}

fn team_entity(world: &World, scene: Entity, uid: Uid) -> Option<Entity> {
    let mut teams = world.try_query::<(Entity, &TeamEntity, &InScene)>()?;
    let mut teams = teams.iter(world);
    let team = teams.find(|(_, team, held)| team.owner == uid && held.scene == scene);
    team.map(|(team, _, _)| team)
}

/// Official `onChallengeSettle`: a room's won challenge pays the run's coins.
pub(super) fn room_challenge_settled(world: &mut World, settle: &ChallengeSettle, player: Entity) {
    if !settle.success {
        return;
    }
    let Some(group) = world.get::<Group>(settle.group) else {
        return;
    };
    let group_id = group.key.group.0;
    settle_challenge(world, player, group_id);
}

fn current_run(world: &World, player: Entity) -> Option<RoguelikeRun> {
    let scene = world.get::<ScenePresence>(player)?.scene;
    match world.get::<ActivityDungeon>(scene) {
        Some(ActivityDungeon::Roguelike(run)) => Some(run.clone()),
        _ => None,
    }
}

/// Registered after player-core's `specified::enter_scene`, which drops the scene team.
fn on_joining(world: &mut World, player: Entity, scene_id: SceneId) {
    let scene = scene_entity(world, scene_id);
    let context = scene.and_then(|scene| world.get::<ActivityDungeon>(scene));
    if let Some(ActivityDungeon::Roguelike(run)) = context.cloned() {
        lend(world, player, &run);
        world.entity_mut(player).insert(InRoguelikeLevel);
    }
}

/// Official `enterInitDungeonLevel`'s `addMirrorAvatars`, onstage then backstage; onstage fields.
fn lend(world: &mut World, player: Entity, run: &RoguelikeRun) {
    let mut onstage = Vec::with_capacity(run.onstage.len());
    for &source in run.onstage.iter().chain(&run.backstage) {
        let made = mirror::mirror_of(world, player, source, SNAPSHOT)
            .or_else(|| mirror::snapshot(world, player, source, SNAPSHOT).ok());
        let Some(guid) = made else {
            warn!("the roguelike level keeps the player's team: {source:?} was not mirrored");
            recall(world, player);
            return;
        };
        if run.onstage.contains(&source) {
            onstage.push(guid);
        }
    }

    set_entry_team(world, player, &onstage);
}

/// Official `clearWhenLeaveScene`: the copies carry their HP into the next level, else go.
fn on_left_scene(world: &mut World, event: &LeftScene) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    if !in_or_into_level(world, player) {
        leave(world, player);
    }
}

/// In a run's level or on the way into one, as between two levels.
fn in_or_into_level(world: &World, player: Entity) -> bool {
    let here = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene);
    let heading = world
        .get::<Entering>(player)
        .and_then(|entering| scene_entity(world, entering.dest.scene_id));
    let is_level = |scene| {
        let context = world.get::<ActivityDungeon>(scene);
        matches!(context, Some(ActivityDungeon::Roguelike(_)))
    };
    here.into_iter().chain(heading).any(is_level)
}

fn leave(world: &mut World, player: Entity) {
    world.entity_mut(player).remove::<InRoguelikeLevel>();
    recall(world, player);
}

fn recall(world: &mut World, player: Entity) {
    if mirror::remove_kind(world, player, SNAPSHOT) > 0 {
        set_scene_team(world, player, &[]);
    }
}

/// Official `onDungeonSettle`, for the run's creator.
pub(super) fn settle_detail(world: &mut World, settled: &DungeonSettled) -> Option<Detail> {
    let Some(ActivityDungeon::Roguelike(run)) = world.get::<ActivityDungeon>(settled.scene) else {
        return None;
    };
    let run = run.clone();
    let player = world
        .resource::<PlayerIndex>()
        .get(settled.result.creator)?;
    let end = match settled.result.outcome {
        DungeonOutcome::Success => LevelEnd::Won,
        DungeonOutcome::Fail(_) => LevelEnd::Lost,
        DungeonOutcome::Cancel => LevelEnd::Left,
    };

    let info = settle_level(world, player, &run, end)?;
    Some(Detail::RoguelikeDungeonSettleInfo(info))
}

/// Official `enterNextLevelByScript`: the next level's dungeon, or out once the stage is passed.
fn enter_next_level(world: &mut World, intent: EnterRoguelikeNextLevel) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };
    let start = match next_level_start(world, player) {
        Ok(Some(start)) => start,
        Ok(None) => {
            if let Err(error) = quit(world, player, QuitReason::Client) {
                warn!(
                    "{} cannot leave the passed roguelike stage: {error}",
                    intent.uid
                );
            }
            return;
        }
        Err(retcode) => {
            return warn!("{} has no next roguelike level: {retcode:?}", intent.uid);
        }
    };

    if let Err(retcode) = enter_level(world, player, start) {
        warn!(
            "{} cannot enter the next roguelike level: {retcode:?}",
            intent.uid
        );
    }
}

/// Off the settled level and into the next; its quits lead out, not back to the level left.
fn enter_level(world: &mut World, player: Entity, start: DungeonStart) -> Result<Entity, Retcode> {
    let scene = enter_from(world, player, start.dungeon_id).map_err(|error| error.retcode())?;
    if let Some(mut instance) = world.get_mut::<DungeonScene>(scene) {
        instance.quit_to = None;
    }

    attach_start(world, player, scene, start);
    Ok(scene)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_ecs::signal;
    use open_shen_player_core::avatar::mirror::MirrorAvatar;
    use open_shen_proto::Command;
    use open_shen_proto::game::{
        EnterSceneDoneReq, EnterSceneDoneRsp, EnterSceneReadyReq, EnterSceneReadyRsp,
        PostEnterSceneReq, PostEnterSceneRsp, SceneInitFinishReq, SceneInitFinishRsp,
    };
    use open_shen_resources::{
        DungeonRow, DungeonTables, ResourcePack, SceneRow, SceneTables, Table,
    };
    use open_shen_types::{ClientSeq, DungeonId, SceneType, UnixMillis};
    use open_shen_world_dungeon::{ReturnPoint, dungeon_of, settle};
    use open_shen_world_gadget::SceneReviseLevel;
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::location::PlayerLocation;
    use open_shen_world_scene::scene::{SceneLayouts, get_or_spawn_scene_of_kind};

    use super::*;
    use crate::runtime::testing::{LEVEL, first_team, fixture_pack, scene_three_preset};

    const OWNER: Uid = Uid(1);
    /// 2026-11-18 03:00 UTC.
    const NOW: UnixMillis = UnixMillis(1_794_970_800_000);
    const LEVEL_ONE: DungeonId = DungeonId(3017);
    const LEVEL_TWO: DungeonId = DungeonId(3020);
    const LEVEL_ONE_SCENE: SceneId = SceneId(47_001);
    const LEVEL_TWO_SCENE: SceneId = SceneId(47_004);
    const REVISE_LEVEL: u32 = 70;

    struct Fixture {
        registry: Arc<Registry>,
        world: World,
        player: Entity,
        hero: Guid,
    }

    fn pack() -> ResourcePack {
        let mut pack = fixture_pack();
        let dungeon = |id, scene_id| DungeonRow {
            id,
            scene_id,
            dungeon_type: "DUNGEON_ROGUELIKE".to_owned(),
            ..DungeonRow::default()
        };
        let dungeons = vec![
            dungeon(LEVEL_ONE, LEVEL_ONE_SCENE),
            dungeon(LEVEL_TWO, LEVEL_TWO_SCENE),
        ];
        pack.set_dungeon(DungeonTables {
            dungeons: Table::from_rows("dungeons", dungeons).unwrap(),
            ..DungeonTables::default()
        });

        let scene = |id, scene_type| SceneRow {
            id,
            scene_type,
            ..SceneRow::default()
        };
        let scenes = vec![
            scene(SceneId(3), SceneType::World),
            scene(LEVEL_ONE_SCENE, SceneType::Dungeon),
            scene(LEVEL_TWO_SCENE, SceneType::Dungeon),
        ];
        pack.set_scene(SceneTables {
            scenes: Table::from_rows("scenes", scenes).unwrap(),
            ..SceneTables::default()
        });
        pack
    }

    /// The owner with the hero standing in scene 3.
    fn fixture() -> Fixture {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(open_shen_world_dungeon::PLUGIN);
        registrar.add(open_shen_feature_activity::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(pack()),
            now: NOW,
        };
        let preset = scene_three_preset("");
        let mut world = registry
            .new_world(&init, &|world| preset.insert(world))
            .world;
        let mut layouts = (*world.resource::<SceneLayouts>().0).clone();
        layouts.insert(LEVEL_ONE_SCENE, layouts[&SceneId(3)]);
        layouts.insert(LEVEL_TWO_SCENE, layouts[&SceneId(3)]);
        world.insert_resource(SceneLayouts(Arc::new(layouts)));

        let player = restore(&registry, &mut world, &SaveEnvelope::default());
        let hero = first_team(&mut world, player);
        let scene =
            get_or_spawn_scene_of_kind(&mut world, SceneId(3), SceneKind::BigWorld).unwrap();
        let presence = ScenePresence {
            scene,
            scene_id: SceneId(3),
            kind: SceneKind::BigWorld,
        };
        world
            .entity_mut(player)
            .insert((presence, PlayerLocation::default()));

        Fixture {
            registry,
            world,
            player,
            hero,
        }
    }

    fn restore(registry: &Registry, world: &mut World, envelope: &SaveEnvelope) -> Entity {
        registry
            .restore_player(world, OWNER, envelope, WorldRole::Owner)
            .unwrap()
    }

    fn start(dungeon_id: DungeonId, level: u32, hero: Guid) -> DungeonStart {
        let run = RoguelikeRun {
            stage_id: 1,
            level,
            weight_id: level,
            dungeon_id,
            onstage: vec![hero],
            backstage: Vec::new(),
        };
        DungeonStart {
            dungeon_id,
            context: ActivityDungeon::Roguelike(run),
            revise_level: Some(REVISE_LEVEL),
        }
    }

    /// Level 1 entered from scene 3 and arrived in.
    fn in_level_one() -> Fixture {
        let mut fixture = fixture();
        let start = start(LEVEL_ONE, 1, fixture.hero);
        enter_activity_dungeon(&mut fixture.world, fixture.player, start, PointId(0)).unwrap();
        transfer(&mut fixture);
        fixture
    }

    fn copies(world: &World, player: Entity) -> Vec<Guid> {
        mirror::mirrors(world, player)
            .into_iter()
            .filter(|(_, avatar)| {
                world
                    .get::<MirrorAvatar>(*avatar)
                    .is_some_and(|copy| copy.kind == SNAPSHOT)
            })
            .map(|(guid, _)| guid)
            .collect()
    }

    fn standing_in(fixture: &Fixture) -> Option<SceneId> {
        let presence = fixture.world.get::<ScenePresence>(fixture.player);
        presence.map(|presence| presence.scene_id)
    }

    fn settle_signals(fixture: &mut Fixture) {
        let mut react = fixture.registry.build_react();
        let routes = fixture.registry.routes();
        signal::settle(
            &mut fixture.world,
            routes,
            &mut react,
            SettleLimits::default(),
        );
    }

    fn request<Q: Command, P: Command>(fixture: &mut Fixture, req: Q) -> P {
        let ctx = HandlerCtx {
            uid: OWNER,
            player: fixture.player,
            client_seq: ClientSeq(2),
            sent_ms: None,
        };
        let registry = fixture.registry.clone();
        let Some(Handler::Request(handler)) = registry.handler(Q::KIND) else {
            panic!("no request handler for {:?}", Q::KIND);
        };

        let packet = handler(&mut fixture.world, &ctx, req.into());

        P::try_from(packet).unwrap_or_else(|_| panic!("the response is not the one asked for"))
    }

    /// The running transfer's four steps, answered as the client does.
    fn transfer(fixture: &mut Fixture) {
        settle_signals(fixture);
        let entering = fixture.world.get::<Entering>(fixture.player).unwrap();
        let token = entering.token.0;

        let ready: EnterSceneReadyRsp = request(
            fixture,
            EnterSceneReadyReq {
                enter_scene_token: token,
                ..EnterSceneReadyReq::default()
            },
        );
        settle_signals(fixture);
        let init: SceneInitFinishRsp = request(
            fixture,
            SceneInitFinishReq {
                enter_scene_token: token,
                ..SceneInitFinishReq::default()
            },
        );
        settle_signals(fixture);
        let done: EnterSceneDoneRsp = request(
            fixture,
            EnterSceneDoneReq {
                enter_scene_token: token,
                ..EnterSceneDoneReq::default()
            },
        );
        settle_signals(fixture);
        let post: PostEnterSceneRsp = request(
            fixture,
            PostEnterSceneReq {
                enter_scene_token: token,
                ..PostEnterSceneReq::default()
            },
        );
        settle_signals(fixture);

        let retcodes = [ready.retcode, init.retcode, done.retcode, post.retcode];
        assert_eq!(retcodes, [0; 4]);
    }

    #[test]
    fn a_won_level_hands_over_to_the_next_from_inside_it_with_the_same_copies() {
        let mut fixture = in_level_one();
        let player = fixture.player;
        let fielded = copies(&fixture.world, player);
        let level_one = dungeon_of(&fixture.world, player).unwrap();
        settle(&mut fixture.world, level_one, DungeonOutcome::Success);
        settle_signals(&mut fixture);

        let start = start(LEVEL_TWO, 2, fixture.hero);
        let scene = enter_level(&mut fixture.world, player, start).unwrap();
        transfer(&mut fixture);

        assert_eq!(standing_in(&fixture), Some(LEVEL_TWO_SCENE));
        let instance = fixture.world.get::<DungeonScene>(scene).unwrap();
        assert_eq!((instance.def.id, instance.quit_to), (LEVEL_TWO, None));
        let context = fixture.world.get::<ActivityDungeon>(scene);
        assert!(matches!(context, Some(ActivityDungeon::Roguelike(run)) if run.level == 2));
        let level = fixture.world.get::<SceneReviseLevel>(scene);
        assert_eq!(level, Some(&SceneReviseLevel(REVISE_LEVEL)));
        let back = fixture.world.get::<ReturnPoint>(player);
        assert_eq!(back.map(|back| back.scene_id), Some(SceneId(3)));
        assert_eq!(fielded.len(), 1);
        assert_eq!(copies(&fixture.world, player), fielded);
        assert!(fixture.world.get::<InRoguelikeLevel>(player).is_some());
    }

    #[test]
    fn leaving_the_run_by_its_way_out_takes_back_the_copies() {
        let mut fixture = in_level_one();
        let player = fixture.player;
        let fielded = copies(&fixture.world, player).len();

        quit(&mut fixture.world, player, QuitReason::Client).unwrap();
        transfer(&mut fixture);

        assert_eq!(fielded, 1);
        assert_eq!(standing_in(&fixture), Some(SceneId(3)));
        assert!(copies(&fixture.world, player).is_empty());
        assert!(fixture.world.get::<InRoguelikeLevel>(player).is_none());
    }

    #[test]
    fn a_logout_inside_a_level_saves_no_copies() {
        let mut fixture = in_level_one();
        let fielded = copies(&fixture.world, fixture.player).len();

        let saved = fixture
            .registry
            .extract_player(&mut fixture.world, OWNER)
            .unwrap();
        let registry = fixture.registry.clone();
        let player = restore(&registry, &mut fixture.world, &saved);

        assert_eq!(fielded, 1);
        assert!(copies(&fixture.world, player).is_empty());
    }
}
