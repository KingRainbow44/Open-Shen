//! The Theater's acts: 29804 into the act's dungeon with its team, 23111 or 29278 out, settle info.

use open_shen_ecs::prelude::*;
use open_shen_feature_role_combat::{
    ActOutcome, CastSource, ReactionKind, act_dungeon, act_team, act_under_way, arrive_in_act,
    begin_act, clear_finished_run, count_reaction, has_run, leave_act, on_act_settled, season_over,
    surrender,
};
use open_shen_player_core::avatar::mirror::{self, SnapshotKind};
use open_shen_player_core::avatar::trial::{self, DelNotify, GrantMode, TrialAvatar, TrialGrant};
use open_shen_player_core::avatar::{self, TrialId};
use open_shen_player_core::team::specified::{set_entry_team, set_scene_team};
use open_shen_proto::game::dungeon_settle_notify::Detail;
use open_shen_proto::game::{
    RoleCombatBackToRestReq, RoleCombatCheckEndReq, RoleCombatContinueFightReq,
    RoleCombatQuitStageReq, RoleCombatQuitStageRsp, RoleCombatStartFightReq,
    RoleCombatStartFightRsp, RoleCombatSurrenderReq,
};
use open_shen_types::{DungeonId, Guid, Retcode, SceneId};
use open_shen_world_combat::{ElementReactionTriggered, ReactionType};
use open_shen_world_dungeon::{
    DungeonOutcome, DungeonPhase, DungeonScene, DungeonSettled, EnterPlan, QuitReason,
    RestartReason, dungeon_of, enter, enter_from, quit, restart, settle,
};
use open_shen_world_scene::events::LeftScene;
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::scene::scene_entity;
use tracing::{debug, warn};

use super::role_combat_stage::stage_act;

const ROLE_COMBAT_DUNGEON: &str = "DUNGEON_ROLE_COMBAT";
const LOUNGE_DUNGEON: &str = "DUNGEON_ROLE_COMBAT_REST";
const GRANT: TrialGrant = TrialGrant::RoleCombat;
/// Open Shen's own tag: the 7.2 snapshot type of a Theater mirror is not recovered nor sent.
const MIRROR_KIND: SnapshotKind = SnapshotKind(u32::MAX);

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.resource_mut::<InfoHooks>().joining.push(on_joining);
    });
    r.on_request(start_fight);
    r.on_request(quit_stage);
    r.on_notify(back_to_rest);
    r.on_notify(surrender_run);
    r.on_notify(check_end);
    r.on_notify(continue_fight);
    r.on_event(on_left_scene);
    r.on_event(on_reaction);
    // A logout's `LeftScene` is queued behind the save, so the act's mirrors go here first.
    r.on_player(PlayerPhase::Leaving, recall);
    super::role_combat_stage::register(r);
}

/// 29804: the act's dungeon from feature-role-combat, entered at its born point from here.
fn start_fight(
    world: &mut World,
    ctx: &HandlerCtx,
    _req: RoleCombatStartFightReq,
) -> RoleCombatStartFightRsp {
    let entered = act_dungeon(world, ctx.player).and_then(|dungeon_id| {
        enter_act(world, ctx.player, dungeon_id)?;
        Ok(dungeon_id)
    });
    match entered {
        Ok(dungeon_id) => begin_act(world, ctx.player, dungeon_id),
        Err(retcode) => debug!("{} cannot start an act: {retcode:?}", ctx.uid),
    }

    RoleCombatStartFightRsp {
        retcode: entered.map_or_else(|retcode| retcode.0, |_| Retcode::SUCC.0),
        ..RoleCombatStartFightRsp::default()
    }
}

/// From the lounge every quit of the act re-enters it; elsewhere it returns where the player stood.
fn enter_act(world: &mut World, player: Entity, dungeon_id: DungeonId) -> Result<(), Retcode> {
    let entered = if stands_in(world, player, LOUNGE_DUNGEON) {
        enter_from(world, player, dungeon_id)
    } else {
        let plan = EnterPlan {
            dungeon_id,
            entry_point: None,
            arrival: None,
            players: vec![player],
        };
        enter(world, plan)
    };

    entered.map(|_| ()).map_err(|error| error.retcode())
}

/// 23111: the 7.2 client sends no dungeon quit after 21673, so the act is left from here.
fn quit_stage(
    world: &mut World,
    ctx: &HandlerCtx,
    _req: RoleCombatQuitStageReq,
) -> RoleCombatQuitStageRsp {
    leave_dungeon(world, ctx, ROLE_COMBAT_DUNGEON);

    RoleCombatQuitStageRsp {
        retcode: Retcode::SUCC.0,
        ..RoleCombatQuitStageRsp::default()
    }
}

/// 29278, no reply: the way out of an act, and of the lounge at a season end to its entrance.
fn back_to_rest(world: &mut World, ctx: &HandlerCtx, _req: RoleCombatBackToRestReq) {
    if !stands_in(world, ctx.player, LOUNGE_DUNGEON) {
        leave_dungeon(world, ctx, ROLE_COMBAT_DUNGEON);
        return;
    }

    // The act end page's button and countdown both send 29278, so a late one lands here.
    if season_over(world, ctx.player) {
        leave_dungeon(world, ctx, LOUNGE_DUNGEON);
    } else {
        debug!("{} stays in the lounge: its season still runs", ctx.uid);
    }
}

/// 8423: 20120 from `surrender`, its summary shown on the level load into the lounge that follows.
fn surrender_run(world: &mut World, ctx: &HandlerCtx, _req: RoleCombatSurrenderReq) {
    end_run(world, ctx);
}

/// 20463, the act end page's check end: its lock waits on 20120, so it ends the run as 8423 does.
fn check_end(world: &mut World, ctx: &HandlerCtx, _req: RoleCombatCheckEndReq) {
    end_run(world, ctx);
}

fn end_run(world: &mut World, ctx: &HandlerCtx) {
    if surrender(world, ctx.player) {
        enter_lounge(world, ctx);
    }
}

/// 25643, no reply: in the run's current act it restarts it, elsewhere it heads into the lounge.
fn continue_fight(world: &mut World, ctx: &HandlerCtx, _req: RoleCombatContinueFightReq) {
    if !has_run(world, ctx.player) {
        debug!("{} has no Theater run to continue", ctx.uid);
        return;
    }

    let standing = dungeon_of(world, ctx.player)
        .and_then(|scene| dungeon_of_type(world, scene, ROLE_COMBAT_DUNGEON));
    let act = act_dungeon(world, ctx.player)
        .ok()
        .filter(|act| standing == Some(*act));

    match act {
        Some(dungeon_id) => restart_act(world, ctx, dungeon_id),
        None => enter_lounge(world, ctx),
    }
}

/// The fight is entered again, so it starts on the restart's arrival with its targets recounted.
fn restart_act(world: &mut World, ctx: &HandlerCtx, dungeon_id: DungeonId) {
    match restart(world, ctx.player, RestartReason::Reenter) {
        Ok(_) => begin_act(world, ctx.player, dungeon_id),
        Err(error) => debug!("{} cannot restart act {dungeon_id}: {error}", ctx.uid),
    }
}

/// The lounge restarts in place; from another dungeon its way out stays the first entrance's.
fn enter_lounge(world: &mut World, ctx: &HandlerCtx) {
    let Some(lounge) = lounge_dungeon(world) else {
        warn!(
            "the pack has no {LOUNGE_DUNGEON} dungeon to move {} into",
            ctx.uid
        );
        return;
    };

    let entered = if stands_in(world, ctx.player, LOUNGE_DUNGEON) {
        restart(world, ctx.player, RestartReason::Reenter)
    } else if dungeon_of(world, ctx.player).is_some() {
        enter_from(world, ctx.player, lounge).map(|scene| keep_way_out(world, scene))
    } else {
        let plan = EnterPlan {
            dungeon_id: lounge,
            entry_point: None,
            arrival: None,
            players: vec![ctx.player],
        };
        enter(world, plan)
    };

    if let Err(error) = entered {
        debug!("{} stays out of the lounge: {error}", ctx.uid);
    }
}

/// `enter_from` sends the lounge's quits back to the dungeon left; the lounge's own way out wins.
fn keep_way_out(world: &mut World, scene: Entity) -> Entity {
    if let Some(mut instance) = world.get_mut::<DungeonScene>(scene) {
        instance.quit_to = None;
    }
    scene
}

fn lounge_dungeon(world: &World) -> Option<DungeonId> {
    let data = &world.resource::<GameData>().0;
    data.dungeon()
        .dungeons
        .iter()
        .find(|row| row.dungeon_type == LOUNGE_DUNGEON)
        .map(|row| row.id)
}

fn leave_dungeon(world: &mut World, ctx: &HandlerCtx, dungeon_type: &str) {
    if stands_in(world, ctx.player, dungeon_type)
        && let Err(error) = quit(world, ctx.player, QuitReason::Client)
    {
        debug!("{} stays in its {dungeon_type} dungeon: {error}", ctx.uid);
    }
}

fn stands_in(world: &World, player: Entity, dungeon_type: &str) -> bool {
    dungeon_of(world, player).is_some_and(|scene| is_of_type(world, scene, dungeon_type))
}

fn is_of_type(world: &World, scene: Entity, dungeon_type: &str) -> bool {
    dungeon_of_type(world, scene, dungeon_type).is_some()
}

fn dungeon_of_type(world: &World, scene: Entity, dungeon_type: &str) -> Option<DungeonId> {
    let id = world.get::<DungeonScene>(scene)?.def.id;
    let data = &world.resource::<GameData>().0;
    let row = data.dungeon().dungeons.get(id)?;
    (row.dungeon_type == dungeon_type).then_some(id)
}

/// Registered after player-core's `specified::enter_scene`, which drops the scene team.
fn on_joining(world: &mut World, player: Entity, scene_id: SceneId) {
    let Some(scene) = scene_entity(world, scene_id) else {
        return;
    };
    if let Some(dungeon_id) = dungeon_of_type(world, scene, ROLE_COMBAT_DUNGEON) {
        arrive_in_act(world, player, dungeon_id);
        field_team(world, player);
        stage_act(world, player, scene);
    } else if is_of_type(world, scene, LOUNGE_DUNGEON) {
        clear_finished_run(world, player);
    }
}

/// The act team as mirrors and lent guests; one that cannot be fielded keeps the player's team.
fn field_team(world: &mut World, player: Entity) {
    let team = act_team(world, player);
    if team.is_empty() {
        return;
    }

    let mut guids = Vec::with_capacity(team.len());
    for slot in team {
        let Some(guid) = field_one(world, player, slot) else {
            warn!("the act keeps the player's team: {slot:?} could not be fielded");
            recall(world, player);
            return;
        };
        guids.push(guid);
    }

    set_entry_team(world, player, &guids);
}

/// An own avatar plays as its `FORMAL_MIRROR`, kept over a rejoin as the mist trial keeps its.
fn field_one(world: &mut World, player: Entity, slot: CastSource) -> Option<Guid> {
    match slot {
        CastSource::Own(avatar_id) => {
            let avatar = avatar::by_id(world, player, avatar_id)?;
            let source = world.get::<ObjectGuid>(avatar)?.0;
            mirror::mirror_of(world, player, source, MIRROR_KIND)
                .or_else(|| mirror::snapshot(world, player, source, MIRROR_KIND).ok())
        }
        CastSource::Trial(trial_id) => lend(world, player, TrialId(trial_id.0)),
    }
}

/// A guest already lent for this act is reused.
fn lend(world: &mut World, player: Entity, trial_id: TrialId) -> Option<Guid> {
    let lent = TrialAvatar {
        trial_id,
        grant: GRANT,
    };
    let held = trial::trial_avatars(world, player)
        .into_iter()
        .find(|(_, avatar)| world.get::<TrialAvatar>(*avatar) == Some(&lent));
    if let Some((guid, _)) = held {
        return Some(guid);
    }

    trial::grant(world, player, trial_id, GRANT, GrantMode::Force).ok()?
}

fn on_left_scene(world: &mut World, event: &LeftScene) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        leave_act(world, player);
        recall(world, player);
    }
}

/// The act's mirrors and guests go, and the player's own team comes back.
fn recall(world: &mut World, player: Entity) {
    let trials = trial::remove_by_grant(world, player, GRANT, DelNotify::Send);
    let mirrors = mirror::remove_kind(world, player, MIRROR_KIND);
    if trials > 0 || mirrors > 0 {
        set_scene_team(world, player, &[]);
    }
}

/// The client's own reaction report, as official challenges count it; a no-op outside an act.
fn on_reaction(world: &mut World, event: &ElementReactionTriggered) {
    let Some(uid) = event.source_uid.filter(|_| event.by_avatar) else {
        return;
    };
    let Some(kind) = theater_kind(event.reaction) else {
        return;
    };

    if let Some(player) = world.resource::<PlayerIndex>().get(uid) {
        count_reaction(world, player, kind);
    }
}

/// The 7.2 text map's names for the target codes; the Moon and Star reactions count for none.
fn theater_kind(reaction: ReactionType) -> Option<ReactionKind> {
    Some(match reaction {
        ReactionType::SWIRL_FIRE
        | ReactionType::SWIRL_WATER
        | ReactionType::SWIRL_ELECTRIC
        | ReactionType::SWIRL_ICE => ReactionKind::Swirl,
        ReactionType::CRYSTALLIZE_FIRE
        | ReactionType::CRYSTALLIZE_WATER
        | ReactionType::CRYSTALLIZE_ELECTRIC
        | ReactionType::CRYSTALLIZE_ICE => ReactionKind::Crystallize,
        ReactionType::EXPLODE => ReactionKind::Overloaded,
        ReactionType::STREAM => ReactionKind::Vaporize,
        ReactionType::MELT => ReactionKind::Melt,
        ReactionType::BURNING => ReactionKind::Burning,
        ReactionType::SHOCK => ReactionKind::ElectroCharged,
        ReactionType::SUPERCONDUCTOR => ReactionKind::Superconduct,
        ReactionType::OVERDOSE | ReactionType::OVERDOSE_ELECTRIC | ReactionType::OVERDOSE_GRASS => {
            ReactionKind::Catalyze
        }
        ReactionType::FREEZE => ReactionKind::Frozen,
        ReactionType::OVERGROW
        | ReactionType::OVERGROW_MUSHROOM_FIRE
        | ReactionType::OVERGROW_MUSHROOM_ELECTRIC => ReactionKind::Bloom,
        _ => return None,
    })
}

/// The console's `rolecombat win`: the act the player stands in settles won, as its pass would.
pub(crate) fn win_act_by_gm(world: &mut World, player: Entity) -> Result<DungeonId, String> {
    let scene = dungeon_of(world, player).ok_or("the player is in no dungeon")?;
    if !is_of_type(world, scene, ROLE_COMBAT_DUNGEON) {
        return Err("the player is in no Imaginarium Theater act".to_owned());
    }
    if !act_under_way(world, player) {
        return Err(
            "no act entered through the Theater is under way, so a win pays nothing".into(),
        );
    }
    let instance = world
        .get::<DungeonScene>(scene)
        .ok_or("the player is in no dungeon")?;
    if !matches!(
        instance.phase,
        DungeonPhase::Created | DungeonPhase::Running
    ) {
        return Err(format!(
            "act dungeon {} has settled already",
            instance.def.id
        ));
    }

    let dungeon_id = instance.def.id;
    settle(world, scene, DungeonOutcome::Success);

    Ok(dungeon_id)
}

/// The creator's act settle, when the dungeon is a Theater one and a run is going.
pub(super) fn settle_detail(world: &mut World, settled: &DungeonSettled) -> Option<Detail> {
    let data = world.resource::<GameData>().0.clone();
    let row = data.dungeon().dungeons.get(settled.dungeon_id)?;
    if row.dungeon_type != ROLE_COMBAT_DUNGEON {
        return None;
    }
    let player = world
        .resource::<PlayerIndex>()
        .get(settled.result.creator)?;

    let outcome = match settled.result.outcome {
        DungeonOutcome::Success => ActOutcome::Success,
        DungeonOutcome::Fail(_) => ActOutcome::Fail,
        DungeonOutcome::Cancel => ActOutcome::Cancel,
    };
    let use_time = u32::try_from(settled.result.use_time.as_secs()).unwrap_or(u32::MAX);
    let info = on_act_settled(world, player, outcome, use_time)?;

    Some(Detail::RoleCombatSettleInfo(info))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use open_shen_ecs::signal;
    use open_shen_feature_role_combat::act_waves;
    use open_shen_player_core::basic::props::{PlayerProp, prop};
    use open_shen_player_core::item;
    use open_shen_player_core::team::specified::is_specified;
    use open_shen_proto::Command;
    use open_shen_proto::game::role_combat_avatar_pick::Detail as PickDetail;
    use open_shen_proto::game::{
        ActionReasonType, EnterSceneDoneReq, EnterSceneDoneRsp, EnterSceneReadyReq,
        EnterSceneReadyRsp, PostEnterSceneReq, PostEnterSceneRsp, RoleCombatAvatarPick,
        RoleCombatDataNotify, RoleCombatScheduleDetailNotify, RoleCombatSelectAvatarReq,
        RoleCombatSetFightTeamReq, RoleCombatSetFightTeamRsp, RoleCombatState,
        RoleCombatSurrenderRsp, SceneInitFinishReq, SceneInitFinishRsp, VisionType,
    };
    use open_shen_resources::{
        DungeonRow, DungeonTables, LocalTime, MultiTable, ResourcePack, RoleCombatActEntry,
        RoleCombatActMonster, RoleCombatActRow, RoleCombatActWave, RoleCombatAvatarConfigRow,
        RoleCombatExtraLevelTargetRow, RoleCombatLevelRow, RoleCombatScheduleRow, RoleCombatTables,
        SceneRow, SceneTables, Table,
    };
    use open_shen_types::{
        AvatarId, ClientSeq, ConfigId, DungeonId, EntityCategory, GroupId, ItemCount, ItemId,
        MonsterId, SceneId, SceneType, Uid, UnixMillis,
    };
    use open_shen_world_dungeon::{FailReason, ReturnPoint, SettleResult};
    use open_shen_world_group::group::{FromGroup, MemberKind};
    use open_shen_world_scene::aoi::{Visibility, VisionLevel};
    use open_shen_world_scene::authority::AuthorityRule;
    use open_shen_world_scene::enter::{Entering, ScenePresence};
    use open_shen_world_scene::entity::{
        SpawnId, SpawnSpec, Transform, VisionContext, despawn_entities, spawn_entities,
    };
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::location::PlayerLocation;
    use open_shen_world_scene::scene::{SceneLayouts, get_or_spawn_scene_of_kind, scene_entity};

    use super::super::role_combat_stage::{ActStage, WaveMonster};
    use super::*;
    use crate::runtime::testing::{LEVEL, first_team, fixture_pack, scene_three_preset};

    const OWNER: Uid = Uid(1);
    const OTHER: Uid = Uid(2);
    /// 2026-11-18 03:00 UTC, inside the fixture season.
    const NOW: UnixMillis = UnixMillis(1_794_970_800_000);
    const DIFFICULTY: u32 = 127;
    /// The minimal pack's hero, which `first_team` obtains.
    const HERO: AvatarId = AvatarId(10_000_901);
    const SCHEDULE: u32 = 31;
    const ACT: DungeonId = DungeonId(149);
    const SECOND_ACT: DungeonId = DungeonId(150);
    /// The minimal pack's only trial row, lending `HERO`.
    const GUEST: TrialId = TrialId(1);
    /// The minimal pack's dungeon scene, which the act dungeon borrows.
    const ACT_SCENE: SceneId = SceneId(1001);
    const LOUNGE_SCENE: SceneId = SceneId(48_000);
    const REST: DungeonId = DungeonId(156);
    const TOWER: DungeonId = DungeonId(3100);
    const TRIAL: DungeonId = DungeonId(2181);
    const PLAIN: DungeonId = DungeonId(2);
    /// A Swirl target of count 2 that the first act's one entry does not name.
    const SWIRL_TARGET: u32 = 1;
    const SWIRL_ROW_COIN: u32 = 20;

    struct Fixture {
        registry: Arc<Registry>,
        world: World,
        player: Entity,
    }

    fn pack(acts: Vec<RoleCombatActRow>) -> ResourcePack {
        let mut pack = fixture_pack();
        let schedule = RoleCombatScheduleRow {
            schedule_id: SCHEDULE,
            begin_time: LocalTime::parse("2026-11-01 04:00:00").unwrap(),
            end_time: LocalTime::parse("2026-12-01 03:59:59").unwrap(),
            difficulty_ids: vec![DIFFICULTY],
            avatar_config_id: 1,
        };
        let config = RoleCombatAvatarConfigRow {
            avatar_config_id: 1,
            trial_ids: vec![GUEST.0],
        };
        pack.set_role_combat(RoleCombatTables {
            schedules: Table::from_rows("schedules", vec![schedule]).unwrap(),
            avatar_configs: Table::from_rows("avatar configs", vec![config]).unwrap(),
            levels: Table::from_rows("levels", vec![swirl_level()]).unwrap(),
            targets: Table::from_rows("targets", vec![swirl_target()]).unwrap(),
            acts: MultiTable::from_rows("acts", acts),
            act_rolls: Table::default(),
        });

        let dungeon = |id, scene_id, dungeon_type: &str| DungeonRow {
            id,
            scene_id,
            dungeon_type: dungeon_type.to_owned(),
            ..DungeonRow::default()
        };
        let dungeons = vec![
            dungeon(ACT, ACT_SCENE, "DUNGEON_ROLE_COMBAT"),
            dungeon(SECOND_ACT, LOUNGE_SCENE, "DUNGEON_ROLE_COMBAT"),
            dungeon(REST, LOUNGE_SCENE, "DUNGEON_ROLE_COMBAT_REST"),
            dungeon(TOWER, ACT_SCENE, "DUNGEON_TOWER"),
            dungeon(TRIAL, ACT_SCENE, "DUNGEON_ACTIVITY"),
            dungeon(PLAIN, LOUNGE_SCENE, "DUNGEON_FIGHT"),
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
            scene(ACT_SCENE, SceneType::Dungeon),
            scene(LOUNGE_SCENE, SceneType::Dungeon),
        ];
        pack.set_scene(SceneTables {
            scenes: Table::from_rows("scenes", scenes).unwrap(),
            ..SceneTables::default()
        });
        pack
    }

    /// Level 901, the first act's, whose one target is `SWIRL_TARGET`.
    fn swirl_level() -> RoleCombatLevelRow {
        RoleCombatLevelRow {
            id: 901,
            second_target_ids: vec![SWIRL_TARGET],
            ..RoleCombatLevelRow::default()
        }
    }

    fn swirl_target() -> RoleCombatExtraLevelTargetRow {
        RoleCombatExtraLevelTargetRow {
            id: SWIRL_TARGET,
            kind: "TRIGGER_ELEMENT_REACTION".to_owned(),
            params: vec!["{1}".to_owned(), "2".to_owned()],
            coin: SWIRL_ROW_COIN,
        }
    }

    /// The owner with the hero in scene 3, before any cast pick; `acts` is the act table.
    fn fixture_with(acts: Vec<RoleCombatActRow>) -> Fixture {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(open_shen_world_dungeon::PLUGIN);
        registrar.add(open_shen_feature_role_combat::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(pack(acts)),
            now: NOW,
        };
        let preset = scene_three_preset("");
        let mut world = registry
            .new_world(&init, &|world| preset.insert(world))
            .world;
        let mut layouts = (*world.resource::<SceneLayouts>().0).clone();
        layouts.insert(ACT_SCENE, layouts[&SceneId(3)]);
        layouts.insert(LOUNGE_SCENE, layouts[&SceneId(3)]);
        world.insert_resource(SceneLayouts(Arc::new(layouts)));
        let player = registry
            .restore_player(
                &mut world,
                OWNER,
                &SaveEnvelope::default(),
                WorldRole::Owner,
            )
            .unwrap();
        first_team(&mut world, player);
        stand_in_scene_three(&mut world, player);

        Fixture {
            registry,
            world,
            player,
        }
    }

    fn fixture() -> Fixture {
        fixture_with(Vec::new())
    }

    fn stand_in_scene_three(world: &mut World, player: Entity) {
        let scene = get_or_spawn_scene_of_kind(world, SceneId(3), SceneKind::BigWorld).unwrap();
        let presence = ScenePresence {
            scene,
            scene_id: SceneId(3),
            kind: SceneKind::BigWorld,
        };
        world
            .entity_mut(player)
            .insert((presence, PlayerLocation::default()));
    }

    fn started() -> Fixture {
        started_with(Vec::new())
    }

    /// Starts a run of the hero through the registered 5537 handler.
    fn started_with(acts: Vec<RoleCombatActRow>) -> Fixture {
        started_picking(acts, PickDetail::AvatarId(HERO.0))
    }

    fn started_picking(acts: Vec<RoleCombatActRow>, pick: PickDetail) -> Fixture {
        let mut fixture = fixture_with(acts);
        let pick = RoleCombatAvatarPick {
            detail: Some(pick),
            ..RoleCombatAvatarPick::default()
        };
        let req = RoleCombatSelectAvatarReq {
            pick_list: vec![pick],
            difficulty_id: DIFFICULTY,
            ..RoleCombatSelectAvatarReq::default()
        };
        let ctx = HandlerCtx {
            uid: OWNER,
            player: fixture.player,
            client_seq: ClientSeq(1),
            sent_ms: None,
        };

        let registry = fixture.registry.clone();
        let Some(Handler::Request(handler)) = registry.handler(RoleCombatSelectAvatarReq::KIND)
        else {
            panic!("no request handler for the cast pick");
        };
        handler(&mut fixture.world, &ctx, req.into());

        fixture
    }

    fn settle(
        fixture: &mut Fixture,
        dungeon_id: DungeonId,
        outcome: DungeonOutcome,
    ) -> Option<Detail> {
        let settled = DungeonSettled {
            scene: fixture.world.spawn_empty().id(),
            dungeon_id,
            result: SettleResult {
                outcome,
                use_time: Duration::from_secs(95),
                close_at: NOW,
                creator: OWNER,
                fail_conds: Vec::new(),
            },
            players: Vec::new(),
        };

        settle_detail(&mut fixture.world, &settled)
    }

    /// A run whose act 29804 has entered, with the player arrived in it.
    fn fighting() -> Fixture {
        let mut fixture = started();
        begin_act(&mut fixture.world, fixture.player, ACT);
        arrive_in_act(&mut fixture.world, fixture.player, ACT);
        fixture
    }

    #[test]
    fn a_won_act_in_a_theater_dungeon_attaches_the_settle_info() {
        let mut fixture = fighting();

        let detail = settle(&mut fixture, ACT, DungeonOutcome::Success);

        let Some(Detail::RoleCombatSettleInfo(info)) = detail else {
            panic!("no Theater settle info: {detail:?}");
        };
        assert_eq!((info.difficulty_id, info.use_time), (DIFFICULTY, 95));
    }

    #[test]
    fn a_lost_or_cancelled_act_attaches_nothing() {
        let mut fixture = fighting();

        let lost = settle(&mut fixture, ACT, DungeonOutcome::Fail(FailReason::AllDead));
        let quit = settle(&mut fixture, ACT, DungeonOutcome::Cancel);

        assert_eq!(lost, None);
        assert_eq!(quit, None);
    }

    #[test]
    fn the_rest_tower_trial_and_plain_dungeons_get_no_theater_info_during_a_run() {
        let mut fixture = started();

        for dungeon_id in [REST, TOWER, TRIAL, PLAIN] {
            let detail = settle(&mut fixture, dungeon_id, DungeonOutcome::Success);

            assert_eq!(detail, None, "{dungeon_id:?}");
        }
    }

    #[test]
    fn a_won_act_outside_a_run_attaches_nothing() {
        let mut fixture = fixture();

        assert_eq!(settle(&mut fixture, ACT, DungeonOutcome::Success), None);
    }

    fn act(schedule_id: u32, dungeon_id: Option<DungeonId>) -> RoleCombatActRow {
        RoleCombatActRow {
            schedule_id,
            difficulty_id: DIFFICULTY,
            act_index: 1,
            level_id: 901,
            scene_id: SceneId(48_001),
            dungeon_id,
            ..RoleCombatActRow::default()
        }
    }

    /// Runs the registered handler of `req`, as the client sent it, and decodes its answer.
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

    /// Runs the registered handler of the notify `msg`, as the client sent it.
    fn notify<M: Command>(fixture: &mut Fixture, msg: M) {
        let ctx = HandlerCtx {
            uid: OWNER,
            player: fixture.player,
            client_seq: ClientSeq(2),
            sent_ms: None,
        };
        let registry = fixture.registry.clone();
        let Some(Handler::Notify(handler)) = registry.handler(M::KIND) else {
            panic!("no notify handler for {:?}", M::KIND);
        };

        handler(&mut fixture.world, &ctx, msg.into());
    }

    fn heading(fixture: &Fixture) -> Option<DungeonId> {
        fixture
            .world
            .get::<Entering>(fixture.player)
            .and_then(|entering| entering.dest.dungeon)
    }

    /// 29804 through the registry: its retcode and the dungeon the player is heading to.
    fn start_fight_in(fixture: &mut Fixture) -> (i32, Option<DungeonId>) {
        let rsp: RoleCombatStartFightRsp = request(fixture, RoleCombatStartFightReq::default());

        (rsp.retcode, heading(fixture))
    }

    /// Enters `dungeon_id` from scene 3 and arrives in it.
    fn stand_in(fixture: &mut Fixture, dungeon_id: DungeonId) -> Entity {
        let plan = EnterPlan {
            dungeon_id,
            entry_point: None,
            arrival: None,
            players: vec![fixture.player],
        };
        let scene = enter(&mut fixture.world, plan).unwrap();

        arrive(fixture);
        scene
    }

    /// Ends the transfer under way by hand, leaving the player in its scene as an arrival does.
    fn arrive(fixture: &mut Fixture) {
        let entering = fixture
            .world
            .get::<Entering>(fixture.player)
            .copied()
            .unwrap();
        let scene_id = entering.dest.scene_id;
        let scene = scene_entity(&fixture.world, scene_id).unwrap();
        let presence = ScenePresence {
            scene,
            scene_id,
            kind: SceneKind::Dungeon,
        };

        let mut player = fixture.world.entity_mut(fixture.player);
        player.remove::<Entering>();
        player.insert(presence);
    }

    #[test]
    fn starting_a_fight_enters_the_dungeon_of_the_run_s_act() {
        let mut fixture = started_with(vec![act(SCHEDULE, None), act(SCHEDULE, Some(ACT))]);

        let started = start_fight_in(&mut fixture);

        assert_eq!(started, (Retcode::SUCC.0, Some(ACT)));
    }

    #[test]
    fn starting_a_fight_without_an_act_row_or_a_run_is_refused() {
        let mut no_row = started();
        let mut no_run = fixture_with(vec![act(SCHEDULE, Some(ACT))]);

        for fixture in [&mut no_row, &mut no_run] {
            let started = start_fight_in(fixture);

            assert_eq!(started, (Retcode::FAIL.0, None));
        }
    }

    #[test]
    fn starting_a_fight_with_only_another_season_s_act_is_refused() {
        let mut fixture = started_with(vec![act(SCHEDULE - 1, Some(ACT))]);

        assert_eq!(start_fight_in(&mut fixture), (Retcode::FAIL.0, None));
    }

    #[test]
    fn a_fight_started_in_the_lounge_leaves_it_and_every_quit_comes_back() {
        let mut fixture = started_with(vec![act(SCHEDULE, Some(ACT))]);
        let lounge = stand_in(&mut fixture, REST);
        let back = fixture.world.get::<ReturnPoint>(fixture.player).copied();

        let started = start_fight_in(&mut fixture);

        assert_eq!(started, (Retcode::SUCC.0, Some(ACT)));
        let instance = fixture.world.get::<DungeonScene>(lounge).unwrap();
        assert!(instance.players.is_empty());
        assert_eq!(
            fixture.world.get::<ReturnPoint>(fixture.player).copied(),
            back
        );

        arrive(&mut fixture);
        let rsp: RoleCombatQuitStageRsp = request(&mut fixture, RoleCombatQuitStageReq::default());

        assert_eq!(
            (rsp.retcode, heading(&fixture)),
            (Retcode::SUCC.0, Some(REST))
        );
        assert_eq!(
            fixture.world.get::<ReturnPoint>(fixture.player).copied(),
            back
        );
    }

    #[test]
    fn a_fight_started_in_another_dungeon_passes_on_its_refusal() {
        let mut fixture = started_with(vec![act(SCHEDULE, Some(ACT))]);
        stand_in(&mut fixture, PLAIN);

        let started = start_fight_in(&mut fixture);

        assert_eq!(started, (Retcode::DUNGEON_ENTER_FAIL.0, None));
    }

    #[test]
    fn a_stage_quit_outside_an_act_succeeds_and_moves_nothing() {
        let mut fixture = started();
        stand_in(&mut fixture, PLAIN);

        let rsp: RoleCombatQuitStageRsp = request(&mut fixture, RoleCombatQuitStageReq::default());

        assert_eq!((rsp.retcode, heading(&fixture)), (Retcode::SUCC.0, None));
    }

    const ACT_COIN: i64 = 120;

    /// The first act pays `ACT_COIN` on an entry keyed by no target of its level.
    fn both_acts() -> Vec<RoleCombatActRow> {
        let first = RoleCombatActRow {
            entries: vec![RoleCombatActEntry { key: 3, coin: 120 }],
            ..act(SCHEDULE, Some(ACT))
        };
        let second = RoleCombatActRow {
            act_index: 2,
            level_id: 902,
            ..act(SCHEDULE, Some(SECOND_ACT))
        };
        vec![first, second]
    }

    #[test]
    fn each_theater_kind_takes_the_reactions_its_name_covers() {
        let kinds = [
            (ReactionType::SWIRL_FIRE, ReactionKind::Swirl),
            (ReactionType::SWIRL_WATER, ReactionKind::Swirl),
            (ReactionType::SWIRL_ELECTRIC, ReactionKind::Swirl),
            (ReactionType::SWIRL_ICE, ReactionKind::Swirl),
            (ReactionType::CRYSTALLIZE_FIRE, ReactionKind::Crystallize),
            (ReactionType::CRYSTALLIZE_WATER, ReactionKind::Crystallize),
            (
                ReactionType::CRYSTALLIZE_ELECTRIC,
                ReactionKind::Crystallize,
            ),
            (ReactionType::CRYSTALLIZE_ICE, ReactionKind::Crystallize),
            (ReactionType::EXPLODE, ReactionKind::Overloaded),
            (ReactionType::STREAM, ReactionKind::Vaporize),
            (ReactionType::MELT, ReactionKind::Melt),
            (ReactionType::BURNING, ReactionKind::Burning),
            (ReactionType::SHOCK, ReactionKind::ElectroCharged),
            (ReactionType::SUPERCONDUCTOR, ReactionKind::Superconduct),
            (ReactionType::OVERDOSE, ReactionKind::Catalyze),
            (ReactionType::OVERDOSE_ELECTRIC, ReactionKind::Catalyze),
            (ReactionType::OVERDOSE_GRASS, ReactionKind::Catalyze),
            (ReactionType::FREEZE, ReactionKind::Frozen),
            (ReactionType::OVERGROW, ReactionKind::Bloom),
            (ReactionType::OVERGROW_MUSHROOM_FIRE, ReactionKind::Bloom),
            (
                ReactionType::OVERGROW_MUSHROOM_ELECTRIC,
                ReactionKind::Bloom,
            ),
        ];
        let none = [
            ReactionType(0),
            ReactionType::BURNED,
            ReactionType::FROZEN_BROKEN,
            ReactionType::MOON_SHOCK,
            ReactionType::MOON_OVERGROW,
            ReactionType::MOON_CRYSTALLIZE_WATER,
            ReactionType::STAR_SUPERCONDUCTOR_ICE,
            ReactionType::STAR_SWIRL_WIND,
        ];

        for (reaction, kind) in kinds {
            assert_eq!(theater_kind(reaction), Some(kind), "{reaction:?}");
        }
        for reaction in none {
            assert_eq!(theater_kind(reaction), None, "{reaction:?}");
        }
    }

    fn react(fixture: &mut Fixture, reaction: ReactionType, by: Option<Uid>, by_avatar: bool) {
        let triggered = ElementReactionTriggered {
            target: fixture.world.spawn_empty().id(),
            source: fixture.world.spawn_empty().id(),
            reaction,
            source_uid: by,
            by_avatar,
        };
        emit(&mut fixture.world, triggered);
    }

    /// The Swirl target after `reactions` and a won act 1, with `OTHER` beside the owner.
    fn swirl_target_after(reactions: &[(ReactionType, Option<Uid>, bool)]) -> (u32, u32, bool) {
        let mut fixture = started_with(both_acts());
        let other = SaveEnvelope::default();
        fixture
            .registry
            .restore_player(&mut fixture.world, OTHER, &other, WorldRole::Guest)
            .unwrap();
        begin_act(&mut fixture.world, fixture.player, ACT);
        arrive_in_act(&mut fixture.world, fixture.player, ACT);
        for &(reaction, by, by_avatar) in reactions {
            react(&mut fixture, reaction, by, by_avatar);
        }
        settle_signals(&mut fixture);

        let detail = settle(&mut fixture, ACT, DungeonOutcome::Success);
        let Some(Detail::RoleCombatSettleInfo(info)) = detail else {
            panic!("no Theater settle info: {detail:?}");
        };
        let [target] = info.target_list.as_slice() else {
            panic!("not one target: {:?}", info.target_list);
        };
        (target.target_id, target.coin, target.is_finish)
    }

    #[test]
    fn the_player_s_avatar_reactions_in_the_act_finish_its_reaction_target() {
        let mine = Some(OWNER);

        let target = swirl_target_after(&[
            (ReactionType::SWIRL_FIRE, mine, true),
            (ReactionType::SWIRL_ICE, mine, true),
        ]);

        assert_eq!(target, (SWIRL_TARGET, SWIRL_ROW_COIN, true));
    }

    #[test]
    fn reactions_of_another_kind_player_or_no_avatar_leave_the_target_unfinished() {
        let (mine, theirs) = (Some(OWNER), Some(OTHER));

        let target = swirl_target_after(&[
            (ReactionType::SWIRL_FIRE, mine, true),
            (ReactionType::MELT, mine, true),
            (ReactionType::SWIRL_FIRE, theirs, true),
            (ReactionType::SWIRL_FIRE, mine, false),
            (ReactionType::SWIRL_FIRE, None, true),
        ]);

        assert_eq!(target, (SWIRL_TARGET, SWIRL_ROW_COIN, false));
    }

    #[test]
    fn a_started_fight_s_win_moves_the_run_to_the_next_act() {
        let mut fixture = started_with(both_acts());
        start_fight_in(&mut fixture);
        arrive_in_act(&mut fixture.world, fixture.player, ACT);

        let won = settle(&mut fixture, ACT, DungeonOutcome::Success);

        assert!(won.is_some());
        let next = act_dungeon(&fixture.world, fixture.player);
        assert_eq!(next, Ok(SECOND_ACT));
    }

    fn set_team(fixture: &mut Fixture, team: &[AvatarId]) {
        let req = RoleCombatSetFightTeamReq {
            avatar_id_list: team.iter().map(|avatar| avatar.0).collect(),
            ..RoleCombatSetFightTeamReq::default()
        };
        let rsp: RoleCombatSetFightTeamRsp = request(fixture, req);
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
    }

    fn act_mirrors(fixture: &Fixture) -> usize {
        let world = &fixture.world;
        mirror::mirrors(world, fixture.player)
            .into_iter()
            .filter(|(_, avatar)| {
                world
                    .get::<mirror::MirrorAvatar>(*avatar)
                    .is_some_and(|mirror| mirror.kind == MIRROR_KIND)
            })
            .count()
    }

    fn lent_guests(fixture: &Fixture) -> usize {
        let world = &fixture.world;
        trial::trial_avatars(world, fixture.player)
            .into_iter()
            .filter(|(_, avatar)| {
                world
                    .get::<TrialAvatar>(*avatar)
                    .is_some_and(|trial| trial.grant == GRANT)
            })
            .count()
    }

    #[test]
    fn the_act_team_fields_as_mirrors_and_the_player_s_team_comes_back_on_leaving() {
        let mut fixture = fighting();
        let player = fixture.player;
        set_team(&mut fixture, &[HERO]);
        let own = fixture.world.get::<ActiveTeam>(player).unwrap().clone();

        field_team(&mut fixture.world, player);
        let (mirrors, specified) = (act_mirrors(&fixture), is_specified(&fixture.world, player));
        recall(&mut fixture.world, player);

        assert_eq!((mirrors, specified), (1, true));
        assert_eq!(act_mirrors(&fixture), 0);
        assert!(!is_specified(&fixture.world, player));
        assert_eq!(fixture.world.get::<ActiveTeam>(player), Some(&own));
    }

    #[test]
    fn a_guest_of_the_act_team_is_lent_as_its_trial_until_the_act_is_left() {
        let mut fixture = started_picking(Vec::new(), PickDetail::TrialConfigId(GUEST.0));
        let player = fixture.player;
        set_team(&mut fixture, &[HERO]);

        field_team(&mut fixture.world, player);
        let lent = lent_guests(&fixture);
        recall(&mut fixture.world, player);

        assert_eq!(lent, 1);
        assert_eq!(lent_guests(&fixture), 0);
    }

    #[test]
    fn without_an_act_team_the_player_s_own_team_fights() {
        let mut fixture = fighting();
        let player = fixture.player;

        field_team(&mut fixture.world, player);

        assert!(!is_specified(&fixture.world, player));
        assert_eq!(act_mirrors(&fixture), 0);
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

    /// The running transfer's four steps, answered as the client does.
    fn transfer(fixture: &mut Fixture) {
        settle_signals(fixture);
        let token = fixture
            .world
            .get::<Entering>(fixture.player)
            .unwrap()
            .token
            .0;
        let ready = EnterSceneReadyReq {
            enter_scene_token: token,
            ..EnterSceneReadyReq::default()
        };
        let init = SceneInitFinishReq {
            enter_scene_token: token,
            ..SceneInitFinishReq::default()
        };
        let done = EnterSceneDoneReq {
            enter_scene_token: token,
            ..EnterSceneDoneReq::default()
        };
        let post = PostEnterSceneReq {
            enter_scene_token: token,
            ..PostEnterSceneReq::default()
        };

        let ready: EnterSceneReadyRsp = request(fixture, ready);
        settle_signals(fixture);
        let init: SceneInitFinishRsp = request(fixture, init);
        settle_signals(fixture);
        let done: EnterSceneDoneRsp = request(fixture, done);
        settle_signals(fixture);
        let post: PostEnterSceneRsp = request(fixture, post);
        settle_signals(fixture);

        let retcodes = [ready.retcode, init.retcode, done.retcode, post.retcode];
        assert_eq!(retcodes, [0; 4]);
    }

    /// A run of the hero with its act team set, standing in the lounge it entered.
    fn in_the_lounge() -> Fixture {
        let mut fixture = started_with(both_acts());
        set_team(&mut fixture, &[HERO]);
        let plan = EnterPlan {
            dungeon_id: REST,
            entry_point: None,
            arrival: None,
            players: vec![fixture.player],
        };
        enter(&mut fixture.world, plan).unwrap();
        transfer(&mut fixture);
        fixture
    }

    fn act_mirror_guids(fixture: &Fixture) -> Vec<Guid> {
        let world = &fixture.world;
        mirror::mirrors(world, fixture.player)
            .into_iter()
            .filter(|(_, avatar)| {
                world
                    .get::<mirror::MirrorAvatar>(*avatar)
                    .is_some_and(|mirror| mirror.kind == MIRROR_KIND)
            })
            .map(|(guid, _)| guid)
            .collect()
    }

    #[test]
    fn a_transfer_from_the_lounge_fields_the_act_team_and_the_way_back_recalls_it() {
        let mut fixture = in_the_lounge();
        let player = fixture.player;
        let own = fixture.world.get::<ActiveTeam>(player).unwrap().clone();

        start_fight_in(&mut fixture);
        let entering = act_under_way(&fixture.world, player);
        transfer(&mut fixture);
        let fielded = (act_mirrors(&fixture), is_specified(&fixture.world, player));
        let under_way = act_under_way(&fixture.world, player);
        let _: RoleCombatQuitStageRsp = request(&mut fixture, RoleCombatQuitStageReq::default());
        transfer(&mut fixture);

        assert_eq!((entering, under_way), (false, true));
        assert_eq!(fielded, (1, true));
        assert_eq!(heading(&fixture), None);
        assert_eq!(
            fixture
                .world
                .get::<ScenePresence>(player)
                .map(|at| at.scene_id),
            Some(LOUNGE_SCENE)
        );
        assert_eq!(act_mirrors(&fixture), 0);
        assert!(!is_specified(&fixture.world, player));
        assert_eq!(fixture.world.get::<ActiveTeam>(player), Some(&own));
        assert!(!act_under_way(&fixture.world, player));
    }

    #[test]
    fn a_restart_after_a_lost_act_keeps_its_mirrors_and_a_won_retry_pays_once() {
        let mut fixture = in_the_lounge();
        let player = fixture.player;
        grant_pose_coins(&mut fixture);
        start_fight_in(&mut fixture);
        transfer(&mut fixture);
        let fielded = act_mirror_guids(&fixture);
        let scene = dungeon_of(&fixture.world, player).unwrap();
        open_shen_world_dungeon::settle(
            &mut fixture.world,
            scene,
            DungeonOutcome::Fail(FailReason::AllDead),
        );
        settle_signals(&mut fixture);

        restart(&mut fixture.world, player, RestartReason::Reenter).unwrap();
        transfer(&mut fixture);
        let rejoined = act_mirror_guids(&fixture);
        let won = win_act_by_gm(&mut fixture.world, player);
        settle_signals(&mut fixture);

        assert_eq!(fielded.len(), 1);
        assert_eq!(rejoined, fielded);
        assert_eq!(won, Ok(ACT));
        assert_eq!(last_run_coin(&mut fixture), Some(ACT_COIN));
        assert_eq!(
            prop(&fixture.world, player, PlayerProp::RoleCombatCoin),
            i64::from(POSE_COINS)
        );
        assert_eq!(act_dungeon(&fixture.world, player), Ok(SECOND_ACT));
    }

    #[test]
    fn back_to_rest_after_a_won_act_heads_back_into_the_lounge() {
        let mut fixture = in_the_lounge();
        let player = fixture.player;
        start_fight_in(&mut fixture);
        transfer(&mut fixture);
        let won = win_act_by_gm(&mut fixture.world, player);
        settle_signals(&mut fixture);
        let settled = heading(&fixture);

        notify(&mut fixture, RoleCombatBackToRestReq::default());

        assert_eq!(won, Ok(ACT));
        assert_eq!(settled, None);
        assert_eq!(heading(&fixture), Some(REST));
        assert_eq!(act_dungeon(&fixture.world, player), Ok(SECOND_ACT));
    }

    #[test]
    fn coming_back_into_the_lounge_after_the_last_act_clears_the_finished_run() {
        let mut fixture = started_with(vec![act(SCHEDULE, Some(ACT))]);
        let player = fixture.player;
        set_team(&mut fixture, &[HERO]);
        let plan = EnterPlan {
            dungeon_id: REST,
            entry_point: None,
            arrival: None,
            players: vec![player],
        };
        enter(&mut fixture.world, plan).unwrap();
        transfer(&mut fixture);
        start_fight_in(&mut fixture);
        transfer(&mut fixture);
        win_act_by_gm(&mut fixture.world, player).unwrap();
        settle_signals(&mut fixture);
        let finished = has_run(&fixture.world, player);

        notify(&mut fixture, RoleCombatBackToRestReq::default());
        transfer(&mut fixture);

        assert!(finished);
        assert!(!has_run(&fixture.world, player));
    }

    const POSE_COINS: u32 = 3;

    /// Item 206 is prop 10053; the run's own coin must never move it.
    fn grant_pose_coins(fixture: &mut Fixture) {
        let poses = [ItemCount {
            item: ItemId(206),
            count: POSE_COINS,
        }];
        item::grant(
            &mut fixture.world,
            fixture.player,
            &poses,
            ActionReasonType::GM.into(),
        );
    }

    fn last_run_coin(fixture: &mut Fixture) -> Option<i64> {
        let sent = fixture.world.resource_mut::<Outbox>().take();
        sent.into_iter()
            .filter_map(|outbound| RoleCombatDataNotify::try_from(outbound.packet).ok())
            .map(|notify| i64::from(notify.data.unwrap_or_default().coin))
            .next_back()
    }

    /// The run states of each 312 and a `None` for each 163, in send order.
    fn theater_sends(fixture: &mut Fixture) -> Vec<Option<RoleCombatState>> {
        let sent = fixture.world.resource_mut::<Outbox>().take();
        let mut theater = Vec::new();
        for outbound in sent {
            let packet = outbound.packet;
            if packet.kind() == RoleCombatScheduleDetailNotify::KIND {
                theater.push(None);
            } else if let Ok(notify) = RoleCombatDataNotify::try_from(packet) {
                theater.push(Some(notify.data.unwrap_or_default().state));
            }
        }

        theater
    }

    #[test]
    fn leaving_the_last_won_act_then_the_lounge_entry_sends_all_finish_then_none_then_163() {
        let mut fixture = started_with(vec![act(SCHEDULE, Some(ACT))]);
        let player = fixture.player;
        set_team(&mut fixture, &[HERO]);
        let plan = EnterPlan {
            dungeon_id: REST,
            entry_point: None,
            arrival: None,
            players: vec![player],
        };
        enter(&mut fixture.world, plan).unwrap();
        transfer(&mut fixture);
        start_fight_in(&mut fixture);
        transfer(&mut fixture);
        win_act_by_gm(&mut fixture.world, player).unwrap();
        settle_signals(&mut fixture);
        theater_sends(&mut fixture);

        notify(&mut fixture, RoleCombatBackToRestReq::default());
        transfer(&mut fixture);

        let expected = [
            Some(RoleCombatState::ALL_FINISH),
            Some(RoleCombatState::NONE),
            None,
        ];
        assert_eq!(theater_sends(&mut fixture), expected);
    }

    /// 2026-12-15 12:00 UTC, after the fixture season.
    const SEASON_OVER: UnixMillis = UnixMillis(1_797_336_000_000);

    fn set_now(fixture: &mut Fixture, now: UnixMillis) {
        fixture.world.resource_mut::<WallClock>().set(now);
    }

    fn destination(fixture: &Fixture) -> Option<(SceneId, Option<DungeonId>)> {
        fixture
            .world
            .get::<Entering>(fixture.player)
            .map(|entering| (entering.dest.scene_id, entering.dest.dungeon))
    }

    /// The run outlives the lounge's settle: its act team is still there once the quit lands.
    fn assert_run_kept(fixture: &mut Fixture) {
        transfer(fixture);

        let team = act_team(&fixture.world, fixture.player);
        assert_eq!(team, vec![CastSource::Own(HERO)]);
    }

    #[test]
    fn back_to_rest_in_the_lounge_mid_season_moves_nothing() {
        let mut fixture = in_the_lounge();

        notify(&mut fixture, RoleCombatBackToRestReq::default());

        assert_eq!(destination(&fixture), None);
        assert!(stands_in(&fixture.world, fixture.player, LOUNGE_DUNGEON));
    }

    #[test]
    fn back_to_rest_in_the_lounge_after_the_season_ends_quits_it_to_where_it_was_entered_from() {
        let mut fixture = in_the_lounge();
        set_now(&mut fixture, SEASON_OVER);

        notify(&mut fixture, RoleCombatBackToRestReq::default());

        assert_eq!(destination(&fixture), Some((SceneId(3), None)));
        assert_run_kept(&mut fixture);
    }

    #[test]
    fn back_to_rest_in_the_lounge_after_an_act_and_the_season_s_end_quits_to_the_entrance() {
        let mut fixture = in_the_lounge();
        start_fight_in(&mut fixture);
        transfer(&mut fixture);
        let _: RoleCombatQuitStageRsp = request(&mut fixture, RoleCombatQuitStageReq::default());
        transfer(&mut fixture);
        set_now(&mut fixture, SEASON_OVER);

        notify(&mut fixture, RoleCombatBackToRestReq::default());

        assert_eq!(destination(&fixture), Some((SceneId(3), None)));
        assert_run_kept(&mut fixture);
    }

    #[test]
    fn back_to_rest_outside_an_act_moves_nothing() {
        let mut fixture = started();
        stand_in(&mut fixture, PLAIN);

        notify(&mut fixture, RoleCombatBackToRestReq::default());

        assert_eq!(heading(&fixture), None);
    }

    #[test]
    fn a_logout_inside_an_act_saves_none_of_its_mirrors() {
        let mut fixture = in_the_lounge();
        start_fight_in(&mut fixture);
        transfer(&mut fixture);
        assert_eq!(act_mirrors(&fixture), 1);

        let envelope = fixture
            .registry
            .extract_player(&mut fixture.world, OWNER)
            .unwrap();
        let restored = fixture
            .registry
            .restore_player(&mut fixture.world, OWNER, &envelope, WorldRole::Owner)
            .unwrap();
        fixture.player = restored;

        assert_eq!(act_mirrors(&fixture), 0);
        assert!(avatar::by_id(&fixture.world, restored, HERO).is_some());
    }

    #[test]
    fn the_console_win_pays_the_act_and_moves_the_run_on_once() {
        let mut fixture = in_the_lounge();
        let player = fixture.player;
        grant_pose_coins(&mut fixture);
        let outside = win_act_by_gm(&mut fixture.world, player);
        start_fight_in(&mut fixture);
        transfer(&mut fixture);

        let won = win_act_by_gm(&mut fixture.world, player);
        settle_signals(&mut fixture);
        let again = win_act_by_gm(&mut fixture.world, player);

        assert!(outside.is_err());
        assert_eq!(won, Ok(ACT));
        assert!(again.is_err());
        assert_eq!(last_run_coin(&mut fixture), Some(ACT_COIN));
        assert_eq!(
            prop(&fixture.world, player, PlayerProp::RoleCombatCoin),
            i64::from(POSE_COINS)
        );
        assert_eq!(act_dungeon(&fixture.world, player), Ok(SECOND_ACT));
    }

    #[test]
    fn the_console_win_refuses_a_theater_dungeon_29804_did_not_enter() {
        let mut fixture = started_with(both_acts());
        stand_in(&mut fixture, ACT);

        let won = win_act_by_gm(&mut fixture.world, fixture.player);

        assert!(won.is_err());
        let scene = dungeon_of(&fixture.world, fixture.player).unwrap();
        let instance = fixture.world.get::<DungeonScene>(scene).unwrap();
        assert!(!matches!(instance.phase, DungeonPhase::Settled(_)));
    }

    fn lounge_quit_to(fixture: &Fixture) -> Option<DungeonId> {
        let scene = scene_entity(&fixture.world, LOUNGE_SCENE).unwrap();
        fixture.world.get::<DungeonScene>(scene).unwrap().quit_to
    }

    #[test]
    fn surrendering_in_the_lounge_drops_the_run_and_enters_the_lounge_again() {
        let mut fixture = in_the_lounge();

        notify(&mut fixture, RoleCombatSurrenderReq::default());

        assert_eq!(destination(&fixture), Some((LOUNGE_SCENE, Some(REST))));
        assert!(act_team(&fixture.world, fixture.player).is_empty());
        assert_eq!(
            act_dungeon(&fixture.world, fixture.player),
            Err(Retcode::FAIL)
        );
    }

    #[test]
    fn surrendering_inside_an_act_heads_into_the_lounge_with_its_way_out_kept() {
        let mut fixture = in_the_lounge();
        let player = fixture.player;
        let back = fixture.world.get::<ReturnPoint>(player).copied();
        start_fight_in(&mut fixture);
        transfer(&mut fixture);
        let fielded = act_mirrors(&fixture);

        notify(&mut fixture, RoleCombatSurrenderReq::default());
        let heading_to = destination(&fixture);
        transfer(&mut fixture);

        assert_eq!(fielded, 1);
        assert_eq!(heading_to, Some((LOUNGE_SCENE, Some(REST))));
        assert_eq!(lounge_quit_to(&fixture), None);
        assert_eq!(fixture.world.get::<ReturnPoint>(player).copied(), back);
        assert!(stands_in(&fixture.world, player, LOUNGE_DUNGEON));
        assert_eq!(act_mirrors(&fixture), 0);
        assert_eq!(act_dungeon(&fixture.world, player), Err(Retcode::FAIL));
    }

    #[test]
    fn surrendering_from_the_big_world_enters_the_lounge() {
        let mut fixture = started_with(both_acts());

        notify(&mut fixture, RoleCombatSurrenderReq::default());

        assert_eq!(destination(&fixture), Some((LOUNGE_SCENE, Some(REST))));
    }

    #[test]
    fn surrendering_without_a_run_moves_nothing() {
        let mut fixture = fixture();

        notify(&mut fixture, RoleCombatSurrenderReq::default());

        assert_eq!(destination(&fixture), None);
    }

    fn surrender_retcodes(fixture: &mut Fixture) -> Vec<i32> {
        let sent = fixture.world.resource_mut::<Outbox>().take();
        sent.into_iter()
            .filter_map(|outbound| RoleCombatSurrenderRsp::try_from(outbound.packet).ok())
            .map(|rsp| rsp.retcode)
            .collect()
    }

    #[test]
    fn checking_the_end_inside_an_act_answers_20120_and_heads_into_the_lounge_without_the_run() {
        let mut fixture = in_the_lounge();
        start_fight_in(&mut fixture);
        transfer(&mut fixture);
        surrender_retcodes(&mut fixture);

        notify(&mut fixture, RoleCombatCheckEndReq::default());

        assert_eq!(surrender_retcodes(&mut fixture), [Retcode::SUCC.0]);
        assert_eq!(destination(&fixture), Some((LOUNGE_SCENE, Some(REST))));
        assert_eq!(
            act_dungeon(&fixture.world, fixture.player),
            Err(Retcode::FAIL)
        );
    }

    #[test]
    fn checking_the_end_without_a_run_answers_20120_with_fail_and_moves_nothing() {
        let mut fixture = fixture();

        notify(&mut fixture, RoleCombatCheckEndReq::default());

        assert_eq!(surrender_retcodes(&mut fixture), [Retcode::FAIL.0]);
        assert_eq!(destination(&fixture), None);
    }

    #[test]
    fn continue_combat_without_a_run_moves_nothing() {
        let mut fixture = fixture();

        notify(&mut fixture, RoleCombatContinueFightReq::default());

        assert_eq!(destination(&fixture), None);
    }

    #[test]
    fn continue_combat_in_the_lounge_enters_it_again_and_keeps_the_run() {
        let mut fixture = in_the_lounge();

        notify(&mut fixture, RoleCombatContinueFightReq::default());

        assert_eq!(destination(&fixture), Some((LOUNGE_SCENE, Some(REST))));
        assert_run_kept(&mut fixture);
    }

    #[test]
    fn continue_combat_from_the_big_world_enters_the_lounge() {
        let mut fixture = started_with(both_acts());

        notify(&mut fixture, RoleCombatContinueFightReq::default());

        assert_eq!(destination(&fixture), Some((LOUNGE_SCENE, Some(REST))));
    }

    #[test]
    fn continue_combat_in_the_run_s_act_restarts_it_and_the_fight_starts_again_on_arrival() {
        let mut fixture = in_the_lounge();
        let player = fixture.player;
        start_fight_in(&mut fixture);
        transfer(&mut fixture);

        notify(&mut fixture, RoleCombatContinueFightReq::default());
        let restarting = act_under_way(&fixture.world, player);
        let heading_to = destination(&fixture);
        transfer(&mut fixture);

        assert_eq!(heading_to, Some((ACT_SCENE, Some(ACT))));
        assert!(!restarting);
        assert!(act_under_way(&fixture.world, player));
        assert_eq!(act_dungeon(&fixture.world, player), Ok(ACT));
    }

    #[test]
    fn continue_combat_in_a_won_act_heads_into_the_lounge_with_its_way_out_kept() {
        let mut fixture = in_the_lounge();
        let player = fixture.player;
        let back = fixture.world.get::<ReturnPoint>(player).copied();
        start_fight_in(&mut fixture);
        transfer(&mut fixture);
        win_act_by_gm(&mut fixture.world, player).unwrap();
        settle_signals(&mut fixture);

        notify(&mut fixture, RoleCombatContinueFightReq::default());

        assert_eq!(destination(&fixture), Some((LOUNGE_SCENE, Some(REST))));
        assert_eq!(lounge_quit_to(&fixture), None);
        assert_eq!(fixture.world.get::<ReturnPoint>(player).copied(), back);
        assert_eq!(act_dungeon(&fixture.world, player), Ok(SECOND_ACT));
    }

    const WAVE_GROUP: GroupId = GroupId(248_001_001);
    const WAVE_CONFIG: ConfigId = ConfigId(1001);

    /// Act 1 with one wave of a monster from a group the act scene lacks.
    fn act_with_a_wave() -> RoleCombatActRow {
        let monster = RoleCombatActMonster {
            group_id: WAVE_GROUP,
            config_id: WAVE_CONFIG,
            monster_id: MonsterId(26_250_201),
            level: 85,
            affix_ids: Vec::new(),
        };
        let wave = RoleCombatActWave {
            wave: 1,
            monsters: vec![monster],
        };

        RoleCombatActRow {
            waves: vec![wave],
            ..act(SCHEDULE, Some(ACT))
        }
    }

    /// A run arrived in act 1 from scene 3, and the act scene.
    fn in_an_act_with_a_wave() -> (Fixture, Entity) {
        let mut fixture = started_with(vec![act_with_a_wave()]);
        start_fight_in(&mut fixture);
        transfer(&mut fixture);

        let scene = dungeon_of(&fixture.world, fixture.player).unwrap();
        (fixture, scene)
    }

    /// The stage of act 1 fighting its first wave, which the fixture's scene cannot spawn.
    fn stage_by_hand(fixture: &mut Fixture, scene: Entity) {
        let mut waves = act_waves(&fixture.world, fixture.player).unwrap();
        waves.next_wave(|_| true);

        let stage = ActStage {
            player: fixture.player,
            wave: 1,
            waves,
        };
        fixture.world.entity_mut(scene).insert(stage);
    }

    fn stage_wave(fixture: &Fixture, scene: Entity) -> Option<u32> {
        fixture.world.get::<ActStage>(scene).map(|stage| stage.wave)
    }

    fn phase(fixture: &Fixture, scene: Entity) -> DungeonPhase {
        fixture.world.get::<DungeonScene>(scene).unwrap().phase
    }

    /// The first wave's monster standing in the act scene, as the stage spawns it.
    fn wave_monster(fixture: &mut Fixture, scene: Entity) -> Entity {
        let spec = SpawnSpec {
            scene,
            category: EntityCategory::Monster,
            transform: Transform::default(),
            visibility: Visibility::Range(VisionLevel::Normal),
            authority: AuthorityRule::Host,
            id: SpawnId::Allocate,
        };
        let meet = VisionContext {
            kind: VisionType::MEET,
            param: 0,
        };
        let monster = spawn_entities(&mut fixture.world, vec![(None, spec)], meet).unwrap()[0];

        let from = FromGroup {
            group: fixture.world.spawn_empty().id(),
            group_id: WAVE_GROUP,
            config_id: WAVE_CONFIG,
            kind: MemberKind::Monster,
        };
        fixture
            .world
            .entity_mut(monster)
            .insert((from, WaveMonster(1)));
        monster
    }

    #[test]
    fn an_act_whose_waves_spawn_nothing_stays_unstaged_and_unsettled() {
        let (fixture, scene) = in_an_act_with_a_wave();

        assert_eq!(stage_wave(&fixture, scene), None);
        assert_eq!(phase(&fixture, scene), DungeonPhase::Running);
        assert!(act_under_way(&fixture.world, fixture.player));
    }

    #[test]
    fn rejoining_the_act_keeps_its_stage_and_a_restart_drops_it() {
        let (mut fixture, scene) = in_an_act_with_a_wave();
        stage_by_hand(&mut fixture, scene);

        on_joining(&mut fixture.world, fixture.player, ACT_SCENE);
        let rejoined = stage_wave(&fixture, scene);
        notify(&mut fixture, RoleCombatContinueFightReq::default());
        transfer(&mut fixture);

        assert_eq!(rejoined, Some(1));
        assert_eq!(stage_wave(&fixture, scene), None);
        assert!(act_under_way(&fixture.world, fixture.player));
    }

    #[test]
    fn a_wave_monster_gone_without_dying_clears_its_wave_but_never_wins_the_act() {
        let (mut fixture, scene) = in_an_act_with_a_wave();
        stage_by_hand(&mut fixture, scene);
        let monster = wave_monster(&mut fixture, scene);
        let miss = VisionContext {
            kind: VisionType::MISS,
            param: 0,
        };

        despawn_entities(&mut fixture.world, &[monster], miss);
        settle_signals(&mut fixture);

        assert_eq!(stage_wave(&fixture, scene), None);
        assert_eq!(phase(&fixture, scene), DungeonPhase::Running);
        assert_eq!(act_dungeon(&fixture.world, fixture.player), Ok(ACT));
    }

    #[test]
    fn a_settled_act_drops_its_stage() {
        let (mut fixture, scene) = in_an_act_with_a_wave();
        stage_by_hand(&mut fixture, scene);

        win_act_by_gm(&mut fixture.world, fixture.player).unwrap();
        settle_signals(&mut fixture);

        assert_eq!(stage_wave(&fixture, scene), None);
    }
}
