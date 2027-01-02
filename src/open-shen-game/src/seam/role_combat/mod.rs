//! The Theater's acts: entering an act's dungeon with its team, leaving it, and the settle info.

mod blessing;
mod echo;
mod stage;

use open_shen_ecs::prelude::*;
use open_shen_feature_role_combat::{
    ActOutcome, ActReport, CastSource, ReactionKind, act_dungeon, act_team, act_under_way,
    arrive_in_act, begin_act, clear_finished_run, count_reaction, has_run, leave_act, lend_guests,
    on_act_settled, season_over, surrender,
};
use open_shen_player_core::avatar::mirror::{self, SnapshotKind};
use open_shen_player_core::avatar::trial::{self, DelNotify, GrantMode, TrialAvatar, TrialGrant};
use open_shen_player_core::avatar::{self, TrialId};
use open_shen_player_core::scene_progress::{
    PointVisibility, is_point_unlocked, scene_points, set_points_hidden,
};
use open_shen_player_core::team::specified::{set_entry_team, set_scene_team};
use open_shen_player_quest::api::parent_state;
use open_shen_player_quest::state::ParentQuestState;
use open_shen_proto::game::dungeon_settle_notify::Detail;
use open_shen_proto::game::{
    RoleCombatBackToRestReq, RoleCombatCheckEndReq, RoleCombatContinueFightReq,
    RoleCombatQuitStageReq, RoleCombatQuitStageRsp, RoleCombatStartFightReq,
    RoleCombatStartFightRsp, RoleCombatSurrenderReq,
};
use open_shen_resources::ScenePoint;
use open_shen_types::{DungeonId, Guid, MainQuestId, PointId, Retcode, SceneId};
use open_shen_world_combat::{ElementReactionTriggered, ReactionType};
use open_shen_world_dungeon::{
    DungeonOutcome, DungeonPhase, DungeonScene, DungeonSettled, EnterPlan, QuitReason,
    RestartReason, dungeon_of, enter, enter_from, quit, restart, settle,
};
use open_shen_world_scene::events::LeftScene;
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::scene::scene_entity;
use tracing::{debug, warn};

use super::dungeon::entry::world_main_scene;
pub(in crate::seam) use stage::team_fell;
use stage::{ActStage, stage_act};

const ROLE_COMBAT_DUNGEON: &str = "DUNGEON_ROLE_COMBAT";
const LOUNGE_DUNGEON: &str = "DUNGEON_ROLE_COMBAT_REST";
/// The entrance's scene and point, then the lounge's own.
const THEATER_POINT: &str = "CONST_VALUE_ROLE_COMBAT_POINT";
/// The rank and the main quest that open the Theater.
const OPEN_LIMIT: &str = "CONST_VALUE_ROLE_COMBAT_OPEN_LIMIT";
/// `dungeonEntryType` of the Theater's marker.
const ENTRY_TYPE: &str = "RoleCombat";
const GRANT: TrialGrant = TrialGrant::RoleCombat;
const NOT_IN_AN_ACT: &str =
    "The player is in no Imaginarium Theater act. Enter one from the Theater lounge first.";
/// Open Shen's own tag.
///
/// A Theater mirror's real snapshot type is unknown and never sent.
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
    r.on_player(PlayerPhase::Login, show_marker);
    blessing::register(r);
    echo::register(r);
    stage::register(r);
}

/// Shows the Theater on the map again, without its marker the button there is dead.
fn show_marker(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let opening = data.item().const_values.u32_at(OPEN_LIMIT, 1);
    let state = opening.and_then(|main| parent_state(world, player, MainQuestId(main)));
    if state != Some(ParentQuestState::Finished) {
        return;
    }

    let scene = world_main_scene(world);
    let (Some(points), Some(seen)) = (
        data.scene().points.get(&scene),
        scene_points(world, player, scene),
    ) else {
        return;
    };

    let is_marker = |point: &ScenePoint| point.dungeon_entry_type == ENTRY_TYPE;
    let hidden: Vec<PointId> = points
        .points
        .iter()
        .filter(|(id, point)| is_marker(point) && seen.hidden.contains(id))
        .map(|(id, _)| *id)
        .collect();
    if !hidden.is_empty() {
        set_points_hidden(world, player, scene, &hidden, PointVisibility::Shown);
    }
}

/// Enters the act's dungeon, which feature-role-combat names, at its born point.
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

/// Enters the act's dungeon.
///
/// From the lounge every quit of the act re-enters it.
///
/// Elsewhere it returns where the player stood.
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

/// Leaves the act's dungeon, since the 7.2 client sends no dungeon quit of its own after it.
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

/// Leaves an act, or the lounge to its entrance once the season is over, and is never answered.
///
/// The client sends it instead of a teleport to the Theater too, from anywhere in the open world.
fn back_to_rest(world: &mut World, ctx: &HandlerCtx, _req: RoleCombatBackToRestReq) {
    if dungeon_of(world, ctx.player).is_none() {
        if is_theater_unlocked(world, ctx.player) {
            enter_lounge(world, ctx);
        } else {
            debug!("{} has not unlocked the Theater", ctx.uid);
        }
        return;
    }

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

/// Ends the run, and its summary shows on the level load into the lounge that follows.
fn surrender_run(world: &mut World, ctx: &HandlerCtx, _req: RoleCombatSurrenderReq) {
    end_run(world, ctx);
}

/// The act end page's check end: its lock waits on the run's end, so it ends the run too.
fn check_end(world: &mut World, ctx: &HandlerCtx, _req: RoleCombatCheckEndReq) {
    end_run(world, ctx);
}

fn end_run(world: &mut World, ctx: &HandlerCtx) {
    if surrender(world, ctx.player) {
        enter_lounge(world, ctx);
    }
}

/// Restarts the run's current act, or heads into the lounge from anywhere else, never answered.
fn continue_fight(world: &mut World, ctx: &HandlerCtx, _req: RoleCombatContinueFightReq) {
    if !has_run(world, ctx.player) {
        debug!("{} has no Theater run to continue", ctx.uid);
        return;
    }

    // A won act may share its dungeon with the next, which starts from the lounge.
    let standing = dungeon_of(world, ctx.player)
        .filter(|_| act_under_way(world, ctx.player))
        .and_then(|scene| dungeon_of_type(world, scene, ROLE_COMBAT_DUNGEON));

    match standing {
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

/// The lounge restarts in place.
///
/// From another dungeon its way out stays the first entrance's.
/// Is the Theater's entrance unlocked? The client asks for the lounge without looking.
fn is_theater_unlocked(world: &World, player: Entity) -> bool {
    let consts = &world.resource::<GameData>().0.item().const_values;
    let slot = |slot| consts.u32_at(THEATER_POINT, slot);
    let (Some(scene), Some(point)) = (slot(0), slot(1)) else {
        warn!("the pack has no {THEATER_POINT}, so the Theater stays shut");
        return false;
    };

    is_point_unlocked(world, player, SceneId(scene), PointId(point))
}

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

/// `enter_from` sends the lounge's quits back to the dungeon left.
///
/// The lounge's own way out wins.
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
        lend_guests(world, player);
        arrive_in_act(world, player, dungeon_id);
        field_team(world, player);
        blessing::bless(world, player);
        stage_act(world, player, scene);
    } else if is_of_type(world, scene, LOUNGE_DUNGEON) {
        clear_finished_run(world, player);
        lend_guests(world, player);
    } else if is_of_type(world, scene, echo::ECHO_DUNGEON) {
        echo::arrive(world, player, scene);
    }
}

/// The act team as mirrors and lent guests.
///
/// One that cannot be fielded keeps the player's team.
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
        CastSource::Trial(trial_id, _) => lend(world, player, TrialId(trial_id.0), GRANT),
    }
}

/// A guest already lent for this fight is reused.
fn lend(world: &mut World, player: Entity, trial_id: TrialId, grant: TrialGrant) -> Option<Guid> {
    let lent = TrialAvatar { trial_id, grant };
    let held = trial::trial_avatars(world, player)
        .into_iter()
        .find(|(_, avatar)| world.get::<TrialAvatar>(*avatar) == Some(&lent));
    if let Some((guid, _)) = held {
        return Some(guid);
    }

    trial::grant(world, player, trial_id, grant, GrantMode::Force).ok()?
}

fn on_left_scene(world: &mut World, event: &LeftScene) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        leave_act(world, player);
        recall(world, player);
    }
}

/// The act's mirrors and guests go, and the player's own team comes back.
fn recall(world: &mut World, player: Entity) {
    blessing::lift(world, player);
    let trials = trial::remove_by_grant(world, player, GRANT, DelNotify::Send);
    let mirrors = mirror::remove_kind(world, player, MIRROR_KIND);
    if trials > 0 || mirrors > 0 {
        set_scene_team(world, player, &[]);
    }
}

/// Counts the client's own reaction report for the act's challenges, outside an act not at all.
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

/// The 7.2 text map's names for the target codes.
///
/// The Moon and Star reactions count for none.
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

/// `rolecombat win`: the act the player stands in settles won, as its pass would.
pub(crate) fn win_act_by_gm(world: &mut World, player: Entity) -> Result<DungeonId, String> {
    let scene = dungeon_of(world, player).ok_or(NOT_IN_AN_ACT)?;
    if !is_of_type(world, scene, ROLE_COMBAT_DUNGEON) {
        return Err(NOT_IN_AN_ACT.to_owned());
    }

    if !act_under_way(world, player) {
        return Err(
            "No act entered through the Theater is under way, so a win would pay nothing. Enter \
             an act from the Theater lounge first."
                .into(),
        );
    }

    let instance = world.get::<DungeonScene>(scene).ok_or(NOT_IN_AN_ACT)?;
    if !matches!(
        instance.phase,
        DungeonPhase::Created | DungeonPhase::Running
    ) {
        return Err(format!(
            "Act dungeon {} has already settled. Enter another act from the Theater lounge to \
             win it.",
            instance.def.id
        ));
    }

    let dungeon_id = instance.def.id;
    settle(world, scene, DungeonOutcome::Success);

    Ok(dungeon_id)
}

/// The creator's act or echo settle, when one is going in the dungeon.
pub(super) fn settle_detail(world: &mut World, settled: &DungeonSettled) -> Option<Detail> {
    let data = world.resource::<GameData>().0.clone();
    let row = data.dungeon().dungeons.get(settled.dungeon_id)?;
    if row.dungeon_type == echo::ECHO_DUNGEON {
        return echo::settle_detail(world, settled);
    }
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

    // `rolecombat win` ends an act before its challenge does.
    let result = world
        .get_entity_mut(settled.scene)
        .ok()
        .and_then(|mut scene| scene.take::<ActStage>())
        .and_then(|stage| stage.result);
    let dungeon_time = u32::try_from(settled.result.use_time.as_secs()).unwrap_or(u32::MAX);
    let report = ActReport {
        outcome,
        use_time: result.map_or(dungeon_time, |result| result.use_time),
        guard_hp: result.map_or(0, |result| result.guard_hp),
    };
    let info = on_act_settled(world, player, report)?;

    Some(Detail::RoleCombatSettleInfo(info))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;
    use std::time::Duration;

    use open_shen_ecs::signal;
    use open_shen_feature_role_combat::{ActFight, ActRule, act_fight};
    use open_shen_lua::VmLimits;
    use open_shen_player_core::basic::props::{PlayerProp, prop};
    use open_shen_player_core::item;
    use open_shen_player_core::scene_progress::{set_point_hidden, unlock_point};
    use open_shen_player_core::team::specified::is_specified;
    use open_shen_player_quest::state::{ParentQuest, QuestBook};
    use open_shen_proto::Command;
    use open_shen_proto::game::role_combat_avatar_pick::Detail as PickDetail;
    use open_shen_proto::game::{
        ActionReasonType, CharMasterStartLevelReq, CharMasterStartLevelRsp,
        CharMasterUnlockLevelReq, CharMasterUnlockLevelRsp, EnterSceneDoneReq, EnterSceneDoneRsp,
        EnterSceneReadyReq, EnterSceneReadyRsp, PostEnterSceneReq, PostEnterSceneRsp,
        RoleCombatAvatarPick, RoleCombatDataNotify, RoleCombatEventDetailReq,
        RoleCombatEventDetailRsp, RoleCombatScheduleDetailNotify, RoleCombatSelectAvatarReq,
        RoleCombatSelectCardReq, RoleCombatSelectCardRsp, RoleCombatSelectEventReq,
        RoleCombatSelectEventRsp, RoleCombatSetFightTeamReq, RoleCombatSetFightTeamRsp,
        RoleCombatState, RoleCombatSurrenderRsp, SceneInitFinishReq, SceneInitFinishRsp,
    };
    use open_shen_resources::{
        CharMasterLevelRow, CharMasterOverallRow, CharMasterTables, DungeonChallengeRow,
        DungeonRow, DungeonTables, LocalTime, ResourcePack, RoleCombatAvatarConfigRow,
        RoleCombatBuildRow, RoleCombatBuildTagRow, RoleCombatDifficultyRow,
        RoleCombatExtraLevelTargetRow, RoleCombatFightEntry, RoleCombatFightMonster,
        RoleCombatFightRuleRow, RoleCombatLevelFightRow, RoleCombatLevelRow, RoleCombatRoundRow,
        RoleCombatScheduleRow, RoleCombatTables, ScenePointKind, ScenePoints, SceneRow,
        SceneTables, Table, key_hash,
    };
    use open_shen_types::{
        AvatarId, ClientSeq, ConfigId, DungeonId, GroupId, ItemCount, ItemId, MonsterId, PointId,
        SceneId, SceneType, Uid, UnixMillis,
    };
    use open_shen_world_ability::grant::group::teams_of;
    use open_shen_world_ability::{AbilityGroups, GroupTarget, ServerGlobalValues};
    use open_shen_world_combat::{FightProps, set_hp_ratio, zero_energy};
    use open_shen_world_dungeon::{FailReason, ReturnPoint, SettleResult};
    use open_shen_world_group::challenge::{
        self, ChallengeFinished, ChallengeId, ChallengeIndex, ChallengeResult,
    };
    use open_shen_world_group::find_group;
    use open_shen_world_group::group::{FromGroup, MemberKind};
    use open_shen_world_group::load::GroupLoadConfig;
    use open_shen_world_group::scripts::MemberLevels;
    use open_shen_world_scene::enter::{Entering, ScenePresence};
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::movement::location::PlayerLocation;
    use open_shen_world_scene::scene::{SceneLayouts, get_or_spawn_scene_of_kind, scene_entity};
    use open_shen_world_scene::team::on_field;

    use super::stage::ACT_CHALLENGE;
    use super::*;
    use crate::preset::{group_scripts, vision_table};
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
    const THEATER: (SceneId, PointId) = (SceneId(1004), PointId(2));
    /// Its marker on the map of scene 3.
    const MARKER: PointId = PointId(1218);
    /// Parent of the step that shows the marker, at rank 35.
    const OPENING: MainQuestId = MainQuestId(70_045);
    const TOWER: DungeonId = DungeonId(3100);
    const TRIAL: DungeonId = DungeonId(2181);
    const PLAIN: DungeonId = DungeonId(2);
    const ECHO: DungeonId = DungeonId(10_001);
    /// The hero's stage, free to unlock, with no companion and no waves.
    const ECHO_LEVEL: u32 = 1;
    const FIGHT_POOL: u32 = 2283;
    const PREVIEW: u32 = 13;
    /// The act scene of the fixture has no such group.
    pub(super) const ACT_GROUP: GroupId = GroupId(248_001_001);
    /// The one target of each act, Swirl twice.
    const SWIRL_TARGET: u32 = 1;
    const SWIRL_ROW_COIN: u32 = 20;
    const BLESSING: u32 = 1;
    /// A group of the minimal pack, which has the level's too.
    const BLESSING_GROUP: &str = "ActivityAbility_RoleCombat_Blessing_Stream";
    const LEVEL_GROUP: &str = "ActivityAbility_RoleCombat_BlessingRestrain";
    const BLESSING_VALUE: &str = "SGV_RoleCombat_Blessing_Stream_Base";
    const LEVEL_VALUE: &str = "SGV_RoleCombat_Blessing_TotalLevel";

    const ACT_SCENE_SCRIPT: &str = "
scene_config = {
    begin_pos = { x = 0.0, z = -4096.0 },
    size = { x = 4096.0, z = 4096.0 },
    vision_anchor = { x = 0.0, z = -4096.0 }
}
blocks = { 1 }
block_rects = { { min = { x = 0.0, z = -4096.0 }, max = { x = 4096.0, z = 0.0 } } }
";
    /// Beside the scene's born position, or no player would keep the group loaded.
    const ACT_BLOCK: &str =
        "groups = { { id = 248001001, pos = { x = 2747, y = 194, z = -1719 } } }";
    const ACT_GROUP_SCRIPT: &str = "
monsters = {}
gadgets = {}
init_config = { suite = 1 }
suites = { { monsters = {}, gadgets = {}, rand_weight = 100 } }
";

    struct Fixture {
        registry: Arc<Registry>,
        world: World,
        player: Entity,
    }

    fn pack(acts: &[DungeonId]) -> ResourcePack {
        let mut pack = fixture_pack();
        let schedule = RoleCombatScheduleRow {
            schedule_id: SCHEDULE,
            begin_time: LocalTime::parse("2026-11-01 04:00:00").unwrap(),
            end_time: LocalTime::parse("2026-12-01 03:59:59").unwrap(),
            difficulty_ids: vec![DIFFICULTY],
            avatar_config_id: 1,
            reward_group: 0,
            medal_group: 0,
        };

        let config = RoleCombatAvatarConfigRow {
            avatar_config_id: 1,
            trial_ids: vec![GUEST.0],
            opening_avatar_ids: vec![HERO.0],
            special_guest_ids: Vec::new(),
        };
        pack.set_role_combat(RoleCombatTables {
            schedules: Table::from_rows("schedules", vec![schedule]).unwrap(),
            avatar_configs: Table::from_rows("avatar configs", vec![config]).unwrap(),
            difficulties: Table::from_rows("difficulties", vec![difficulty(acts)]).unwrap(),
            fight_rules: Table::from_rows("rules", per_round(acts, fight_rule)).unwrap(),
            levels: Table::from_rows("levels", per_round(acts, level)).unwrap(),
            targets: Table::from_rows("targets", vec![swirl_target()]).unwrap(),
            fights: Table::from_rows("fights", vec![one_opponent()]).unwrap(),
            rounds: Table::from_rows("rounds", per_round(acts, act_round)).unwrap(),
            echoes: echo_tables(),
            build_tags: Table::from_rows("build tags", vec![blessing_step()]).unwrap(),
            builds: Table::from_rows("builds", vec![blessing()]).unwrap(),
            ..RoleCombatTables::default()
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
            dungeon(ECHO, ACT_SCENE, "DUNGEON_CHAR_MASTER"),
        ];
        pack.set_dungeon(DungeonTables {
            challenges: Table::from_rows("challenges", vec![kill_all()]).unwrap(),
            dungeons: Table::from_rows("dungeons", dungeons).unwrap(),
            ..DungeonTables::default()
        });

        let scene = |id, scene_type| SceneRow { id, scene_type, ..SceneRow::default() };
        let scenes = vec![
            scene(SceneId(3), SceneType::World),
            scene(ACT_SCENE, SceneType::Dungeon),
            scene(LOUNGE_SCENE, SceneType::Dungeon),
        ];
        let theater = ScenePoint {
            kind: ScenePointKind::DungeonEntry,
            dungeon_ids: vec![REST],
            ..ScenePoint::default()
        };
        let marker = ScenePoint {
            kind: ScenePointKind::DungeonEntry,
            dungeon_entry_type: ENTRY_TYPE.to_owned(),
            ..ScenePoint::default()
        };
        let alone = |id, point| ScenePoints { points: [(id, point)].into() };
        pack.set_scene(SceneTables {
            scenes: Table::from_rows("scenes", scenes).unwrap(),
            points: HashMap::from([
                (THEATER.0, alone(THEATER.1, theater)),
                (SceneId(3), alone(MARKER, marker)),
            ]),
            ..SceneTables::default()
        });

        pack
    }

    fn kill_all() -> DungeonChallengeRow {
        DungeonChallengeRow {
            id: 1,
            challenge_type: "CHALLENGE_KILL_COUNT".to_owned(),
            ..DungeonChallengeRow::default()
        }
    }

    fn echo_tables() -> CharMasterTables {
        let level = CharMasterLevelRow {
            level_id: ECHO_LEVEL,
            avatar_id: HERO,
            dungeon_id: ECHO,
            phase_count: 1,
            ..CharMasterLevelRow::default()
        };
        let rules = CharMasterOverallRow { id: 1, ..CharMasterOverallRow::default() };

        CharMasterTables {
            levels: Table::from_rows("echo levels", vec![level]).unwrap(),
            overall: Table::from_rows("echo rules", vec![rules]).unwrap(),
            ..CharMasterTables::default()
        }
    }

    /// One row for each round, `acts` being the dungeon each is fought in.
    fn per_round<R>(acts: &[DungeonId], row: impl Fn(u32, DungeonId) -> R) -> Vec<R> {
        (1..)
            .zip(acts)
            .map(|(round, dungeon)| row(round, *dungeon))
            .collect()
    }

    fn difficulty(acts: &[DungeonId]) -> RoleCombatDifficultyRow {
        RoleCombatDifficultyRow {
            difficulty_id: DIFFICULTY,
            round_count: u32::try_from(acts.len()).unwrap(),
            fight_pool_id: FIGHT_POOL,
            fight_count: 1,
            event_count: 1,
            build_groups: vec![BLESSING],
            ..RoleCombatDifficultyRow::default()
        }
    }

    /// The one event beside an act, free of charge.
    fn blessing_step() -> RoleCombatBuildTagRow {
        RoleCombatBuildTagRow {
            id: 1,
            group: BLESSING,
            step: 1,
            build_ids: vec![1],
            ..RoleCombatBuildTagRow::default()
        }
    }

    fn blessing() -> RoleCombatBuildRow {
        RoleCombatBuildRow {
            id: 1,
            ability_group: BLESSING_GROUP.to_owned(),
            team_values: vec![(BLESSING_VALUE.to_owned(), 1.0)],
            ..RoleCombatBuildRow::default()
        }
    }

    /// Each round draws the one level tagged with it.
    fn fight_rule(round: u32, _: DungeonId) -> RoleCombatFightRuleRow {
        RoleCombatFightRuleRow {
            rule_id: round,
            pool_id: FIGHT_POOL,
            round,
            monster_level: 84,
            entries: vec![RoleCombatFightEntry { tag_list: vec![round], weight: 1 }],
        }
    }

    fn level(round: u32, _: DungeonId) -> RoleCombatLevelRow {
        RoleCombatLevelRow {
            id: 900 + round,
            tag: round,
            level_type: 1,
            coin: u32::try_from(ACT_COIN).unwrap(),
            preview_id: PREVIEW,
            target_ids: vec![SWIRL_TARGET],
        }
    }

    fn act_round(round: u32, dungeon_id: DungeonId) -> RoleCombatRoundRow {
        RoleCombatRoundRow {
            difficulty_id: DIFFICULTY,
            round,
            dungeon_id,
            group_id: ACT_GROUP,
            ..RoleCombatRoundRow::default()
        }
    }

    fn one_opponent() -> RoleCombatLevelFightRow {
        let monster = RoleCombatFightMonster {
            monster_id: MonsterId(26_250_201),
            ..RoleCombatFightMonster::default()
        };

        RoleCombatLevelFightRow {
            preview_id: PREVIEW,
            level_type: 1,
            waves: vec![vec![monster]],
            ..RoleCombatLevelFightRow::default()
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

    /// The owner with the hero in scene 3, before any cast pick, with `acts` as its rounds' dungeons.
    fn fixture_with(acts: &[DungeonId]) -> Fixture {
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

        Fixture { registry, world, player }
    }

    fn fixture() -> Fixture {
        fixture_with(BOTH_ACTS)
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
        started_with(BOTH_ACTS)
    }

    /// Starts a run of the hero through the registered 5537 handler.
    fn started_with(acts: &[DungeonId]) -> Fixture {
        started_picking(acts, PickDetail::AvatarId(HERO.0))
    }

    fn started_picking(acts: &[DungeonId], pick: PickDetail) -> Fixture {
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
    fn a_lost_act_attaches_the_settle_info_and_a_cancelled_one_nothing() {
        let mut fixture = fighting();

        let lost = settle(&mut fixture, ACT, DungeonOutcome::Fail(FailReason::AllDead));
        let quit = settle(&mut fixture, ACT, DungeonOutcome::Cancel);

        assert!(matches!(lost, Some(Detail::RoleCombatSettleInfo(_))));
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
        let presence = ScenePresence { scene, scene_id, kind: SceneKind::Dungeon };

        let mut player = fixture.world.entity_mut(fixture.player);
        player.remove::<Entering>();
        player.insert(presence);
    }

    fn start_echo(fixture: &mut Fixture) -> (i32, Option<DungeonId>) {
        let req = CharMasterStartLevelReq { level_id: ECHO_LEVEL, ..Default::default() };
        let rsp: CharMasterStartLevelRsp = request(fixture, req);

        (rsp.retcode, heading(fixture))
    }

    #[test]
    fn an_unlocked_echo_fields_its_character_and_only_its_win_has_an_end_page() {
        let mut fixture = fixture();
        let locked = start_echo(&mut fixture);
        let unlock = CharMasterUnlockLevelReq { level_id: ECHO_LEVEL, ..Default::default() };
        let unlocked: CharMasterUnlockLevelRsp = request(&mut fixture, unlock);

        let started = start_echo(&mut fixture);
        arrive(&mut fixture);
        on_joining(&mut fixture.world, fixture.player, ACT_SCENE);

        assert_eq!(locked, (Retcode::FAIL.0, None));
        assert_eq!(unlocked.retcode, Retcode::SUCC.0);
        assert_eq!(started, (Retcode::SUCC.0, Some(ECHO)));
        assert!(is_specified(&fixture.world, fixture.player));
        assert_eq!(settle(&mut fixture, ECHO, DungeonOutcome::Cancel), None);
        let won = settle(&mut fixture, ECHO, DungeonOutcome::Success);
        assert!(
            matches!(won, Some(Detail::CharMasterSettleInfo(_))),
            "{won:?}"
        );
    }

    #[test]
    fn starting_a_fight_enters_the_dungeon_of_the_run_s_act() {
        let mut fixture = started_with(&[ACT]);

        let started = start_fight_in(&mut fixture);

        assert_eq!(started, (Retcode::SUCC.0, Some(ACT)));
    }

    #[test]
    fn starting_a_fight_without_an_act_to_fight_or_a_run_is_refused() {
        let mut no_act = started_with(&[]);
        let mut no_run = fixture();

        assert_eq!(
            start_fight_in(&mut no_act),
            (Retcode::NOT_FOUND_CONFIG.0, None)
        );
        assert_eq!(start_fight_in(&mut no_run), (Retcode::FAIL.0, None));
    }

    #[test]
    fn a_fight_started_in_the_lounge_leaves_it_and_every_quit_comes_back() {
        let mut fixture = started_with(&[ACT]);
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
        let mut fixture = started_with(&[ACT]);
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
    const BOTH_ACTS: &[DungeonId] = &[ACT, SECOND_ACT];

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
        let mut fixture = started_with(BOTH_ACTS);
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
        let mut fixture = started_with(BOTH_ACTS);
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
        let mut fixture = started();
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
        let mut fixture = started_picking(BOTH_ACTS, PickDetail::TrialConfigId(GUEST.0));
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
        let mut fixture = started_with(BOTH_ACTS);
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

    /// Takes the queue's blessing between two acts.
    fn take_the_blessing(fixture: &mut Fixture) {
        let drawn: RoleCombatSelectEventRsp = request(fixture, RoleCombatSelectEventReq::default());
        let detail = RoleCombatEventDetailReq { index: 1, ..RoleCombatEventDetailReq::default() };
        let opened: RoleCombatEventDetailRsp = request(fixture, detail);
        let taken: RoleCombatSelectCardRsp = request(fixture, RoleCombatSelectCardReq::default());

        assert_eq!([drawn.retcode, opened.retcode, taken.retcode], [0; 3]);
    }

    fn team_groups(fixture: &Fixture) -> Vec<String> {
        let held = fixture.world.get::<AbilityGroups>(fixture.player);

        held.map_or_else(Vec::new, |held| {
            held.held(GroupTarget::Team).iter().cloned().collect()
        })
    }

    #[test]
    fn a_blessing_rides_on_the_act_s_team_entity_and_is_gone_in_the_lounge() {
        let mut fixture = in_the_lounge();
        take_the_blessing(&mut fixture);
        let shown = |fixture: &Fixture| -> Vec<Option<f32>> {
            let team = teams_of(&fixture.world, fixture.player)[0];
            let values = fixture.world.get::<ServerGlobalValues>(team);

            [BLESSING_VALUE, LEVEL_VALUE]
                .map(|key| values.and_then(|values| values.get(key_hash(key))))
                .to_vec()
        };

        start_fight_in(&mut fixture);
        transfer(&mut fixture);
        let in_act = (team_groups(&fixture), shown(&fixture));
        let _: RoleCombatQuitStageRsp = request(&mut fixture, RoleCombatQuitStageReq::default());
        transfer(&mut fixture);
        let in_lounge = (team_groups(&fixture), shown(&fixture));

        let groups = vec![LEVEL_GROUP.to_owned(), BLESSING_GROUP.to_owned()];
        assert_eq!(in_act, (groups, vec![Some(1.0), Some(1.0)]));
        assert_eq!(in_lounge, (Vec::new(), vec![None, None]));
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
        let mut fixture = started_with(&[ACT]);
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

    /// Item 206 is prop 10053, which the run's own coin must never move.
    fn grant_pose_coins(fixture: &mut Fixture) {
        let poses = [ItemCount { item: ItemId(206), count: POSE_COINS }];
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
        let mut fixture = started_with(&[ACT]);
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
    fn back_to_rest_in_the_open_world_heads_into_the_lounge_once_the_theater_is_unlocked() {
        let mut fixture = started();

        notify(&mut fixture, RoleCombatBackToRestReq::default());
        assert_eq!(heading(&fixture), None);

        let (scene, point) = THEATER;
        assert!(unlock_point(
            &mut fixture.world,
            fixture.player,
            scene,
            point
        ));
        notify(&mut fixture, RoleCombatBackToRestReq::default());
        assert_eq!(heading(&fixture), Some(REST));
    }

    #[test]
    fn a_login_shows_the_theaters_marker_again_once_the_theater_was_announced() {
        let mut fixture = fixture();
        let player = fixture.player;
        let scene = SceneId(3);
        set_point_hidden(
            &mut fixture.world,
            player,
            scene,
            MARKER,
            PointVisibility::Hidden,
        );
        let login = |fixture: &mut Fixture| {
            let registry = fixture.registry.clone();
            registry.run_player_hooks(&mut fixture.world, PlayerPhase::Login, player);
            let points = scene_points(&fixture.world, player, scene).unwrap();
            points.hidden.contains(&MARKER)
        };
        assert!(login(&mut fixture), "below rank 35 it stays hidden");

        let mut opening = ParentQuest::new(OPENING);
        opening.state = ParentQuestState::Finished;
        let book = QuestBook::with_parents([opening]);
        fixture.world.entity_mut(player).insert(book);
        assert!(!login(&mut fixture));
    }

    #[test]
    fn back_to_rest_in_another_dungeon_moves_nothing() {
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
    fn rolecombat_win_pays_the_act_and_moves_the_run_on_once() {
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
    fn rolecombat_win_refuses_a_theater_dungeon_29804_did_not_enter() {
        let mut fixture = started_with(BOTH_ACTS);
        stand_in(&mut fixture, ACT);

        let won = win_act_by_gm(&mut fixture.world, fixture.player);

        assert!(won.is_err());
        let scene = dungeon_of(&fixture.world, fixture.player).unwrap();
        let instance = fixture.world.get::<DungeonScene>(scene).unwrap();
        assert!(!matches!(instance.phase, DungeonPhase::Settled(_)));
    }

    fn lounge_quit_to(fixture: &Fixture) -> Option<DungeonId> {
        let scene = scene_entity(&fixture.world, LOUNGE_SCENE).unwrap();
        let instance = fixture.world.get::<DungeonScene>(scene).unwrap();
        instance.quit_to.map(|jump| jump.dungeon_id)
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
        let mut fixture = started_with(BOTH_ACTS);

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
    fn checking_the_end_after_the_last_win_answers_20120_and_heads_into_the_lounge() {
        let mut fixture = started_with(&[ACT]);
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
        surrender_retcodes(&mut fixture);

        notify(&mut fixture, RoleCombatCheckEndReq::default());

        assert_eq!(surrender_retcodes(&mut fixture), [Retcode::SUCC.0]);
        assert_eq!(destination(&fixture), Some((LOUNGE_SCENE, Some(REST))));
        assert!(!has_run(&fixture.world, player));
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
        let mut fixture = started_with(BOTH_ACTS);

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

    /// The first act's fight, against its one opponent.
    pub(super) fn first_fight() -> ActFight {
        let fixture = fighting();

        act_fight(&fixture.world, fixture.player).unwrap()
    }

    /// The hero arrived in act 1 from the lounge, and the act scene, which has no group to stage.
    fn in_the_act() -> (Fixture, Entity) {
        let mut fixture = in_the_lounge();
        start_fight_in(&mut fixture);
        transfer(&mut fixture);
        let scene = dungeon_of(&fixture.world, fixture.player).unwrap();

        (fixture, scene)
    }

    fn stage_by_hand(fixture: &mut Fixture, scene: Entity, rule: ActRule) {
        let fight = act_fight(&fixture.world, fixture.player).unwrap();
        let stage = ActStage {
            player: fixture.player,
            group: fixture.world.spawn_empty().id(),
            fight: ActFight { rule, ..fight },
            result: None,
        };
        fixture.world.entity_mut(scene).insert(stage);
    }

    fn finish_challenge(fixture: &mut Fixture, result: ChallengeResult) {
        let finished = ChallengeFinished {
            scene_id: ACT_SCENE,
            group_id: ACT_GROUP,
            index: ChallengeIndex(1),
            challenge_id: ChallengeId(1),
            trans_no: String::new(),
            result,
            time_cost_s: 42,
            left_time_s: 0,
            uids: vec![OWNER],
        };
        emit(&mut fixture.world, finished);
        settle_signals(fixture);
    }

    fn outcome(fixture: &Fixture, scene: Entity) -> DungeonPhase {
        fixture.world.get::<DungeonScene>(scene).unwrap().phase
    }

    #[test]
    fn an_act_scene_without_the_act_s_group_stays_unstaged_and_unsettled() {
        let (fixture, scene) = in_the_act();

        assert!(fixture.world.get::<ActStage>(scene).is_none());
        assert_eq!(outcome(&fixture, scene), DungeonPhase::Running);
        assert!(act_under_way(&fixture.world, fixture.player));
    }

    #[test]
    fn rejoining_the_act_keeps_its_stage_and_a_restart_drops_it() {
        let (mut fixture, scene) = in_the_act();
        stage_by_hand(&mut fixture, scene, ActRule::Clear);

        on_joining(&mut fixture.world, fixture.player, ACT_SCENE);
        let rejoined = fixture.world.get::<ActStage>(scene).is_some();
        notify(&mut fixture, RoleCombatContinueFightReq::default());
        transfer(&mut fixture);

        assert!(rejoined);
        assert!(fixture.world.get::<ActStage>(scene).is_none());
        assert!(act_under_way(&fixture.world, fixture.player));
    }

    #[test]
    fn a_restart_settles_nothing_as_the_old_challenge_fails() {
        for rule in [ActRule::Clear, ActRule::Timed] {
            let (mut fixture, scene) = in_the_act();
            stage_by_hand(&mut fixture, scene, rule);
            restart(&mut fixture.world, fixture.player, RestartReason::Reenter).unwrap();

            finish_challenge(&mut fixture, ChallengeResult::Fail);

            assert_eq!(outcome(&fixture, scene), DungeonPhase::Running, "{rule:?}");
            assert_eq!(act_dungeon(&fixture.world, fixture.player), Ok(ACT));
        }
    }

    /// Gives the act scene its group, without members of its own.
    fn add_act_group(world: &mut World) {
        let sources = [
            ("Scene/1001/scene1001.lua", ACT_SCENE_SCRIPT),
            ("Scene/1001/scene1001_block1.lua", ACT_BLOCK),
            ("Scene/1001/scene1001_group248001001.lua", ACT_GROUP_SCRIPT),
            ("Scene/groups_replacement.lua", "replacements = {}"),
        ]
        .map(|(path, source)| (path.to_owned(), source.as_bytes().to_vec()))
        .to_vec();
        let scripts = group_scripts(
            sources,
            &[ACT_SCENE],
            &MemberLevels::default(),
            &vision_table(None).unwrap(),
            &GroupLoadConfig::default(),
            VmLimits::default(),
        )
        .unwrap();
        world.insert_resource(scripts.inputs);
        world.insert_resource(scripts.scenes);
    }

    fn act_challenge_runs(fixture: &Fixture, scene: Entity) -> bool {
        find_group(&fixture.world, scene, ACT_GROUP)
            .is_some_and(|group| challenge::is_running(&fixture.world, group, ACT_CHALLENGE))
    }

    /// Counts the act's one opponent dead, as its group does when it falls.
    fn defeat_the_opponent(fixture: &mut Fixture, scene: Entity) {
        let fallen = FromGroup {
            group: find_group(&fixture.world, scene, ACT_GROUP).unwrap(),
            group_id: ACT_GROUP,
            config_id: ConfigId(1),
            kind: MemberKind::Monster,
        };
        challenge::on_monster_died(&mut fixture.world, fallen);
        settle_signals(fixture);
    }

    #[test]
    fn a_restarted_act_begins_its_challenge_again_and_is_won_by_it() {
        let mut fixture = in_the_lounge();
        add_act_group(&mut fixture.world);
        start_fight_in(&mut fixture);
        transfer(&mut fixture);
        let scene = dungeon_of(&fixture.world, fixture.player).unwrap();
        let first = act_challenge_runs(&fixture, scene);

        notify(&mut fixture, RoleCombatContinueFightReq::default());
        settle_signals(&mut fixture);
        let restarting = act_challenge_runs(&fixture, scene);
        transfer(&mut fixture);
        let second = act_challenge_runs(&fixture, scene);
        let phase = outcome(&fixture, scene);
        defeat_the_opponent(&mut fixture, scene);

        assert_eq!((first, restarting, second), (true, false, true));
        assert_eq!(phase, DungeonPhase::Running);
        assert_ne!(outcome(&fixture, scene), DungeonPhase::Running);
        assert_eq!(act_dungeon(&fixture.world, fixture.player), Ok(SECOND_ACT));
    }

    /// Each fielded avatar's HP ratio, and whether its energy is full.
    fn vitals(fixture: &Fixture) -> Vec<(f32, bool)> {
        on_field(&fixture.world, fixture.player)
            .into_iter()
            .filter_map(|avatar| fixture.world.get::<FightProps>(avatar))
            .map(|props| {
                let full = props.energy().is_none_or(|(_, cur, max)| cur >= max);

                (props.cur_hp() / props.max_hp(), full)
            })
            .collect()
    }

    #[test]
    fn an_act_starts_with_full_hp_and_energy_and_so_does_its_restart() {
        let mut fixture = in_the_lounge();
        add_act_group(&mut fixture.world);
        start_fight_in(&mut fixture);
        transfer(&mut fixture);
        let entered = vitals(&fixture);

        for avatar in on_field(&fixture.world, fixture.player) {
            set_hp_ratio(&mut fixture.world, avatar, 0.35);
            zero_energy(&mut fixture.world, avatar);
        }
        let spent = vitals(&fixture);
        notify(&mut fixture, RoleCombatContinueFightReq::default());
        transfer(&mut fixture);

        assert_eq!(entered, [(1.0, true)]);
        assert_ne!(spent, entered);
        assert_eq!(vitals(&fixture), entered);
    }

    #[test]
    fn a_fallen_team_loses_its_act_at_once_and_a_restart_fights_it_again() {
        for rule in [ActRule::Clear, ActRule::Timed] {
            let mut fixture = in_the_lounge();
            let in_lounge = team_fell(&mut fixture.world, fixture.player);
            add_act_group(&mut fixture.world);
            start_fight_in(&mut fixture);
            transfer(&mut fixture);
            let scene = dungeon_of(&fixture.world, fixture.player).unwrap();
            fixture.world.get_mut::<ActStage>(scene).unwrap().fight.rule = rule;

            let in_act = team_fell(&mut fixture.world, fixture.player);
            settle_signals(&mut fixture);
            let phase = outcome(&fixture, scene);
            let judging = act_challenge_runs(&fixture, scene);
            notify(&mut fixture, RoleCombatContinueFightReq::default());
            transfer(&mut fixture);

            assert_eq!((in_lounge, in_act, judging), (false, true, false));
            assert_ne!(phase, DungeonPhase::Running, "{rule:?}");
            assert_eq!(act_dungeon(&fixture.world, fixture.player), Ok(ACT));
            assert_eq!(outcome(&fixture, scene), DungeonPhase::Running, "{rule:?}");
            assert!(act_challenge_runs(&fixture, scene));
        }
    }

    #[test]
    fn a_passed_challenge_wins_the_act_and_a_failed_one_loses_it() {
        let cases = [
            (ActRule::Clear, ChallengeResult::Success, Ok(SECOND_ACT)),
            (ActRule::Clear, ChallengeResult::Fail, Ok(ACT)),
            (ActRule::Timed, ChallengeResult::Fail, Ok(SECOND_ACT)),
        ];

        for (rule, result, next) in cases {
            let (mut fixture, scene) = in_the_act();
            stage_by_hand(&mut fixture, scene, rule);

            finish_challenge(&mut fixture, result);

            assert_ne!(outcome(&fixture, scene), DungeonPhase::Running, "{rule:?}");
            assert_eq!(
                act_dungeon(&fixture.world, fixture.player),
                next,
                "{rule:?}"
            );
        }
    }
}
