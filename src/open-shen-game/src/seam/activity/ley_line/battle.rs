//! A run's battles: the round page's start, the boss, the win, the loss and the way back.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::ActivityDungeon;
use open_shen_feature_activity::activities::ley_line::LeyLineFight;
use open_shen_feature_activity::activities::ley_line::rounds::{RoundRecord, RoundWin};
use open_shen_feature_activity::activities::ley_line::run::{
    change_teams, check_teams, commit_round, popular_avatars, round_lost, round_won, rounds,
};
use open_shen_feature_activity::activities::ley_line::{owes_claim, teams_of};
use open_shen_player_core::avatar;
use open_shen_player_core::team::specified::set_entry_team;
use open_shen_proto::game::{
    LeyLineChallengeChangeTeamReq, LeyLineChallengeChangeTeamRsp, LeyLineChallengeCommitRecordReq,
    LeyLineChallengeCommitRecordRsp, LeyLineChallengeQuitBattleReq,
    LeyLineChallengeRestartBattleReq, LeyLineChallengeStartRoundReq, VisionType,
};
use open_shen_types::{AvatarId, Guid, Retcode, SceneId};
use open_shen_world_combat::{
    HpReason, ReviveHp, all_avatars_dead, revive, set_hp_ratio, zero_energy,
};
use open_shen_world_dungeon::{DungeonError, DungeonSettled, enter_again};
use open_shen_world_gadget::monster::Monster;
use open_shen_world_gadget::{MonsterDied, SceneReviseLevel};
use open_shen_world_play::events::{GallerySettled, GalleryStarted};
use open_shen_world_play::gallery::StopReason;
use open_shen_world_scene::entity::{VisionContext, despawn_entities};
use open_shen_world_scene::events::TransferFinished;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::scene::scene_entity;
use open_shen_world_scene::team::on_field;
use tracing::{debug, warn};

use super::arena::{Prop, arena_of};
use super::context::{
    Run, Stage, fight_of, owner_of, run_of, send_bare_context, send_context, set_stage, tell_owner,
};
use super::kept::{KeptRun, take_kept};

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.resource_mut::<InfoHooks>().joining.push(on_joining);
    });

    r.on_notify(start_round);
    r.on_notify(restart_battle);
    r.on_notify(quit_battle);
    r.on_request(commit_record);
    r.on_request(change_team);
    r.on_event(on_arrived);
    r.on_event(on_gallery_started);
    r.on_event(on_gallery_settled);
    r.on_event(on_monster_died);
    r.on_event(on_dungeon_settled);
}

/// Why a battle does not start.
///
/// The client's start and restart have no reply, so it is only logged.
#[derive(Debug, thiserror::Error)]
enum StartError {
    #[error("no run of theirs here")]
    NoRun,
    #[error("a battle is under way")]
    InBattle,
    #[error("the level has no battlefield {0}")]
    NoBattlefield(u32),
    #[error("the pack has no boss for battlefield {0}")]
    NoBoss(u32),
    #[error("the team is refused: {0:?}")]
    Team(Retcode),
    #[error("the arena does not reload: {0}")]
    Reload(#[from] DungeonError),
}

/// 24444: the round page's start.
fn start_round(world: &mut World, ctx: &HandlerCtx, req: LeyLineChallengeStartRoundReq) {
    let started = check_start(world, ctx.player, &req)
        .and_then(|team| begin_battle(world, ctx.player, req.round, team));
    if let Err(error) = started {
        debug!("{} starts no battlefield {}: {error}", ctx.uid, req.round);
    }
}

fn check_start(
    world: &World,
    player: Entity,
    req: &LeyLineChallengeStartRoundReq,
) -> Result<Vec<AvatarId>, StartError> {
    let scene = run_of(world, player).ok_or(StartError::NoRun)?;
    let stage = world.get::<Run>(scene).map(|run| run.stage);
    if stage.is_some_and(Stage::in_battle) {
        return Err(StartError::InBattle);
    }

    let fight = fight_of(world, scene).ok_or(StartError::NoRun)?;
    let picked = teams_of(req.team.as_slice()).concat();
    let team = match picked.is_empty() {
        true => confirmed_team(&fight, req.round),
        false => picked,
    };
    if !team.is_empty() {
        let teams = std::slice::from_ref(&team);
        check_teams(world, player, &fight, teams).map_err(StartError::Team)?;
    }

    Ok(team)
}

/// From Menacing up the page sends no team: the confirm's or the last change's stands.
fn confirmed_team(fight: &LeyLineFight, round: u32) -> Vec<AvatarId> {
    let slot = usize::try_from(round)
        .ok()
        .and_then(|round| round.checked_sub(1));
    let team = slot.and_then(|slot| fight.teams.get(slot));

    team.cloned().unwrap_or_default()
}

/// 6596: the exit dialog's restart and the settle page's try again, with the same team.
fn restart_battle(world: &mut World, ctx: &HandlerCtx, _: LeyLineChallengeRestartBattleReq) {
    let last = run_of(world, ctx.player)
        .and_then(|scene| world.get::<Run>(scene))
        .map(|run| (run.round, run.team.clone()))
        .ok_or(StartError::NoRun);
    let started = last.and_then(|(round, team)| begin_battle(world, ctx.player, round, team));
    if let Err(error) = started {
        debug!("{} restarts no battle: {error}", ctx.uid);
    }
}

/// A new arena, whose arrival then runs the countdown.
///
/// The prepare gallery's lock stays on the client until a level load.
fn begin_battle(
    world: &mut World,
    player: Entity,
    round: u32,
    team: Vec<AvatarId>,
) -> Result<(), StartError> {
    let scene = run_of(world, player).ok_or(StartError::NoRun)?;
    let fight = fight_of(world, scene).ok_or(StartError::NoRun)?;
    if !rounds(world, player, &fight).holds(round) {
        return Err(StartError::NoBattlefield(round));
    }

    let arena = arena_of(world, scene).ok_or(StartError::NoBoss(round))?;
    if fight.boss(world, round, arena.group).is_none() {
        return Err(StartError::NoBoss(round));
    }

    let fresh = enter_again(world, player)?;
    move_run(world, scene, fresh);

    set_stage(world, fresh, Stage::Heading);
    if let Some(mut run) = world.get_mut::<Run>(fresh) {
        run.round = round;
        run.team = team;
        run.asked = None;
    }

    arena.stop_all(world, scene, StopReason::None);
    tell_owner(world, fresh);

    Ok(())
}

/// The run, its fight and the level it adds to every monster.
fn move_run(world: &mut World, from: Entity, to: Entity) {
    let held = world
        .entity_mut(from)
        .take::<(Run, ActivityDungeon, SceneReviseLevel)>();
    if let Some(held) = held {
        world.entity_mut(to).insert(held);
    }
}

/// 27135: the exit dialog's terminate, back to the arena's prepare stage.
fn quit_battle(world: &mut World, ctx: &HandlerCtx, _: LeyLineChallengeQuitBattleReq) {
    match run_of(world, ctx.player) {
        Some(scene) => lose(world, scene),
        None => debug!("{} has no Stygian Onslaught battle to quit", ctx.uid),
    }
}

/// 23344: the settle page's confirm on a win it asked about.
fn commit_record(
    world: &mut World,
    ctx: &HandlerCtx,
    _: LeyLineChallengeCommitRecordReq,
) -> LeyLineChallengeCommitRecordRsp {
    let refused = LeyLineChallengeCommitRecordRsp {
        retcode: Retcode::LEY_LINE_CHALLENGE_PARAM_ERROR.0,
        ..LeyLineChallengeCommitRecordRsp::default()
    };
    let Some(scene) = run_of(world, ctx.player) else {
        return refused;
    };

    let asked = world
        .get_mut::<Run>(scene)
        .and_then(|mut run| Some((run.round, run.asked.take()?)));
    let (Some((round, record)), Some(fight)) = (asked, fight_of(world, scene)) else {
        return refused;
    };

    let rsp = commit_round(world, ctx.player, &fight, round, record);
    show_prepare(world, scene);

    rsp
}

/// 24017: the in-run team page, every battlefield's team at once.
fn change_team(
    world: &mut World,
    ctx: &HandlerCtx,
    req: LeyLineChallengeChangeTeamReq,
) -> LeyLineChallengeChangeTeamRsp {
    let teams = teams_of(&req.team_list);
    let changed = change_run_teams(world, ctx.player, &teams, &req.reset_round_list);
    let mut rsp = LeyLineChallengeChangeTeamRsp {
        popular_avatar_list: popular_avatars(world),
        ..LeyLineChallengeChangeTeamRsp::default()
    };

    match changed {
        Ok(()) => rsp.reset_round_list = req.reset_round_list,
        Err(retcode) => rsp.retcode = retcode.0,
    }

    rsp
}

fn change_run_teams(
    world: &mut World,
    player: Entity,
    teams: &[Vec<AvatarId>],
    resets: &[u32],
) -> Result<(), Retcode> {
    let absent = Retcode::NOT_IN_LEY_LINE_CHALLENGE;
    let scene = run_of(world, player).ok_or(absent)?;
    let mut fight = fight_of(world, scene).ok_or(absent)?;
    if world
        .get::<Run>(scene)
        .is_some_and(|run| run.stage.in_battle())
    {
        return Err(Retcode::IN_LEY_LINE_CHALLENGE);
    }

    change_teams(world, player, &fight, teams, resets)?;
    fight.teams = teams.to_vec();
    world
        .entity_mut(scene)
        .insert(ActivityDungeon::LeyLine(fight));
    show_prepare(world, scene);

    Ok(())
}

/// Registered after player-core's own, which drops the scene team on every entry.
fn on_joining(world: &mut World, player: Entity, scene_id: SceneId) {
    let Some(scene) = scene_entity(world, scene_id) else {
        return;
    };
    let Some(run) = world.get::<Run>(scene) else {
        return;
    };
    if owner_of(world, scene) != Some(player) || run.team.is_empty() {
        return;
    }

    let guids: Vec<Guid> = run
        .team
        .iter()
        .filter_map(|id| avatar::by_id(world, player, *id))
        .filter_map(|avatar| world.get::<ObjectGuid>(avatar).map(|guid| guid.0))
        .collect();
    set_entry_team(world, player, &guids);
}

/// Every arrival, a relog's too, so the exit always opens.
fn on_arrived(world: &mut World, event: &TransferFinished) {
    let Some(scene) = scene_entity(world, event.scene_id) else {
        return;
    };
    let Some(run) = world.get::<Run>(scene) else {
        send_bare_context(world, scene, event.uid);
        return;
    };

    let (stage, owner) = (run.stage, run.owner);
    if owner == event.uid {
        match stage {
            Stage::Heading => cage(world, scene),
            Stage::Prepare => prepare(world, scene),
            Stage::Caged | Stage::Fighting { .. } => {}
        }
    }

    send_context(world, scene, event.uid);
}

/// The countdown: a healed team without energy, held at the born point.
fn cage(world: &mut World, scene: Entity) {
    let (Some(player), Some(fight), Some(arena)) = (
        owner_of(world, scene),
        fight_of(world, scene),
        arena_of(world, scene),
    ) else {
        return;
    };

    refresh_team(world, player);
    for avatar in on_field(world, player) {
        zero_energy(world, avatar);
    }

    arena.place(world, scene, Prop::Cage);
    set_stage(world, scene, Stage::Caged);

    let owner = world
        .get::<Run>(scene)
        .map(|run| run.owner)
        .unwrap_or_default();
    let limit_secs = fight.time_limit_secs(world);
    if let Err(error) = arena.start_battle(world, scene, owner, limit_secs) {
        warn!("no Stygian Onslaught battle for {owner}: {error}");
        lose(world, scene);
    }
}

fn refresh_team(world: &mut World, player: Entity) {
    for avatar in on_field(world, player) {
        // Refused for the living, whom the refill then heals.
        let _ = revive(world, avatar, ReviveHp::Ratio(1.0), HpReason::AddRevive);
        set_hp_ratio(world, avatar, 1.0);
    }
}

fn on_gallery_started(world: &mut World, event: &GalleryStarted) {
    let scene = event.scene;
    let caged = world
        .get::<Run>(scene)
        .is_some_and(|run| run.stage == Stage::Caged);
    let Some(arena) = arena_of(world, scene).filter(|arena| arena.battle == event.gallery_id)
    else {
        return;
    };
    if !caged {
        return;
    }

    arena.take(world, scene, Prop::Cage);
    let started_ms = scene_ms(world, scene);
    set_stage(world, scene, Stage::Fighting { started_ms });

    let round = world.get::<Run>(scene).map_or(0, |run| run.round);
    let boss = fight_of(world, scene).and_then(|fight| fight.boss(world, round, arena.group));
    let placed = boss.map(|boss| arena.place_boss(world, scene, &boss));
    if let Some(Err(error)) = placed {
        warn!("Stygian Onslaught battlefield {round} has no boss: {error}");
        lose(world, scene);
    }
}

fn scene_ms(world: &World, scene: Entity) -> u64 {
    world
        .get::<PausableClock>(scene)
        .map_or(0, PausableClock::now_ms)
}

/// Out of time, or given up from the gallery's own exit.
fn on_gallery_settled(world: &mut World, event: &GallerySettled) {
    let ours = world.get::<Run>(event.scene).is_some_and(|run| {
        matches!(run.stage, Stage::Caged | Stage::Fighting { .. }) && run.owner == event.uid
    });
    let battle = arena_of(world, event.scene).map(|arena| arena.battle);
    if ours && battle == Some(event.gallery_id) {
        lose(world, event.scene);
    }
}

fn on_monster_died(world: &mut World, event: &MonsterDied) {
    let scene = event.scene;
    let Some(Run { stage: Stage::Fighting { started_ms }, round, .. }) = world.get::<Run>(scene)
    else {
        return;
    };
    let (started_ms, round) = (*started_ms, *round);
    let (Some(arena), Some(fight)) = (arena_of(world, scene), fight_of(world, scene)) else {
        return;
    };

    let boss = fight.boss(world, round, arena.group);
    let is_boss =
        boss.is_some_and(|boss| (event.group_id, event.config_id) == (arena.group, boss.config_id));
    if is_boss {
        win(world, scene, started_ms);
    }
}

const SECOND_MS: u64 = 1_000;
const BLOSSOM_FADE: Duration = Duration::from_secs(5);

fn win(world: &mut World, scene: Entity, started_ms: u64) {
    let (Some(player), Some(fight)) = (owner_of(world, scene), fight_of(world, scene)) else {
        return;
    };
    let round = world.get::<Run>(scene).map_or(0, |run| run.round);
    let fought_ms = scene_ms(world, scene).saturating_sub(started_ms);
    let record = record(world, player, fought_ms);

    set_stage(world, scene, Stage::Prepare);
    let won = round_won(world, player, &fight, round, &record);
    if let Some(mut run) = world.get_mut::<Run>(scene) {
        run.asked = matches!(won, RoundWin::NeedsCommit { .. }).then_some(record);
    }

    leave_battle(world, scene, StopReason::LuaSuccess);
    // Republished so a friend's profile shows the new best clear.
    #[cfg(feature = "feature-social")]
    crate::multi::social::mark_changed(world, player);
}

/// At least a second: 0 would beat every later win.
fn record(world: &World, player: Entity, fought_ms: u64) -> RoundRecord {
    let mut record = RoundRecord {
        cost_time_s: u32::try_from(fought_ms / SECOND_MS)
            .unwrap_or(u32::MAX)
            .max(1),
        ..RoundRecord::default()
    };

    for entity in on_field(world, player) {
        if let Some(avatar) = world.get::<Avatar>(entity) {
            record.avatars.push(avatar.avatar_id);
        }

        let Some(worn) = world.get::<Equipment>(entity) else {
            continue;
        };
        let items = worn.relics.iter().flatten().chain(&worn.weapon);
        let guids = items.filter_map(|item| world.get::<ObjectGuid>(*item));
        record.equips.extend(guids.map(|guid| guid.0));
    }

    record
}

/// Nothing happens outside a battle.
fn lose(world: &mut World, scene: Entity) {
    let Some(run) = world.get::<Run>(scene).filter(|run| run.stage.in_battle()) else {
        return;
    };

    let round = run.round;
    set_stage(world, scene, Stage::Prepare);
    if let (Some(player), Some(fight)) = (owner_of(world, scene), fight_of(world, scene)) {
        round_lost(world, player, &fight, round);
    }

    leave_battle(world, scene, StopReason::LuaFail);
}

/// The arena back at its prepare stage, the boss and its summons gone and the team healed.
fn leave_battle(world: &mut World, scene: Entity, reason: StopReason) {
    if let Some(arena) = arena_of(world, scene) {
        arena.stop_all(world, scene, reason);
        arena.take(world, scene, Prop::Cage);
    }

    clear_monsters(world, scene);
    if let Some(player) = owner_of(world, scene) {
        refresh_team(world, player);
    }

    show_prepare(world, scene);
}

fn clear_monsters(world: &mut World, scene: Entity) {
    let monsters: Vec<Entity> = world
        .query_filtered::<(Entity, &InScene), With<Monster>>()
        .iter(world)
        .filter(|(_, place)| place.scene == scene)
        .map(|(monster, _)| monster)
        .collect();

    let miss = VisionContext { kind: VisionType::MISS, param: 0 };
    despawn_entities(world, &monsters, miss);
}

fn show_prepare(world: &mut World, scene: Entity) {
    prepare(world, scene);
    tell_owner(world, scene);
}

/// The prepare gallery and what stands in the arena between battles.
fn prepare(world: &mut World, scene: Entity) {
    let (Some(player), Some(fight), Some(arena)) = (
        owner_of(world, scene),
        fight_of(world, scene),
        arena_of(world, scene),
    ) else {
        return;
    };

    let owner = world
        .get::<Run>(scene)
        .map(|run| run.owner)
        .unwrap_or_default();
    if let Err(error) = arena.start_prepare(world, scene, owner) {
        warn!("no Stygian Onslaught prepare gallery for {owner}: {error}");
    }

    let cleared = rounds(world, player, &fight).total_s().is_some();
    let shown = [
        (Prop::Key, true),
        (Prop::Exit, cleared),
        (Prop::Blossom, owes_claim(world, player)),
    ];
    for (prop, shown) in shown {
        match shown {
            true => arena.place(world, scene, prop),
            false => arena.take(world, scene, prop),
        }
    }
}

/// The claimed blossom opens, then goes.
pub(super) fn claimed(world: &mut World, player: Entity) {
    let Some(scene) = run_of(world, player) else {
        return;
    };
    if let Some(arena) = arena_of(world, scene) {
        arena.open_blossom(world, scene);
    }

    let fade = TimerSpec {
        clock: Clock::Wall,
        delay: BLOSSOM_FADE,
        repeat: Repeat::Once,
        owner: player,
        callback: |world, fired| fade_blossom(world, fired.owner),
        payload: 0,
    };
    if let Err(error) = schedule(world, fade) {
        warn!("the claimed blossom stays: {error}");
    }
}

/// A win in the meantime has a blossom of its own.
fn fade_blossom(world: &mut World, player: Entity) {
    if owes_claim(world, player) {
        return;
    }
    let scene = run_of(world, player);
    if let Some((scene, arena)) = scene.and_then(|scene| Some((scene, arena_of(world, scene)?))) {
        arena.take(world, scene, Prop::Blossom);
    }
}

/// The whole team fell in the arena: a battle is lost, and nobody stays down between battles.
///
/// False elsewhere, where the dungeon's own prompt answers.
pub(in crate::seam) fn team_fell(world: &mut World, player: Entity) -> bool {
    let Some(scene) = run_of(world, player) else {
        return false;
    };

    if world
        .get::<Run>(scene)
        .is_some_and(|run| run.stage.in_battle())
    {
        lose(world, scene);
    }
    if all_avatars_dead(world, player) {
        refresh_team(world, player);
    }

    true
}

/// A quit, a teleport or a logout out of a battle is its loss.
///
/// Between battles nothing was under way, so nothing is sent.
fn on_dungeon_settled(world: &mut World, event: &DungeonSettled) {
    let here = world.get::<Run>(event.scene).cloned();
    let left = match (here, fight_of(world, event.scene)) {
        (Some(run), Some(fight)) => Some(KeptRun { run, fight }),
        _ => take_kept(world, event.scene),
    };
    let Some(KeptRun { run, fight }) = left.filter(|left| left.run.stage.in_battle()) else {
        return;
    };

    set_stage(world, event.scene, Stage::Prepare);
    if let Some(player) = world.resource::<PlayerIndex>().get(run.owner) {
        round_lost(world, player, &fight, run.round);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_feature_activity::activities::ley_line::{claim_paid, reliquary_claim};
    use open_shen_proto::game::{
        EnterType, LeyLineChallengeContextNotify, LeyLineChallengeSettleNotify,
        LeyLineChallengeStage, PlayerEnterSceneNotify, PlayerQuitDungeonReq, PlayerQuitDungeonRsp,
        ResinCostType,
    };
    use open_shen_types::LifeState;
    use open_shen_world_combat::{Life, all_avatar_die, kill};
    use open_shen_world_scene::enter::{Entering, leave_world};

    use super::super::testing::{Fixture, MENACING, NORMAL, OWNER};
    use super::*;

    const PREPARE: LeyLineChallengeStage = LeyLineChallengeStage::PREPARE;
    const BATTLE: LeyLineChallengeStage = LeyLineChallengeStage::BATTLE;

    /// The last context the client was sent.
    fn told(fixture: &mut Fixture) -> LeyLineChallengeContextNotify {
        fixture
            .sent::<LeyLineChallengeContextNotify>()
            .pop()
            .expect("a context went out")
    }

    fn settles(fixture: &mut Fixture) -> Vec<(bool, u32, Vec<u32>)> {
        let times = |settle: &LeyLineChallengeSettleNotify| {
            let records = settle.team_record_list.iter();
            records.map(|record| record.cost_time).collect()
        };
        fixture
            .sent::<LeyLineChallengeSettleNotify>()
            .iter()
            .map(|settle| (settle.is_succ, settle.cur_round, times(settle)))
            .collect()
    }

    fn kill_boss(fixture: &mut Fixture) {
        let boss = fixture.boss().expect("the boss is out");
        kill(&mut fixture.world, boss, HpReason::SubGm, None);
        fixture.settle();
    }

    #[test]
    fn a_confirm_opens_the_arena_with_the_key_and_a_context_the_exit_button_reads() {
        let mut fixture = Fixture::confirmed(NORMAL);

        let context = told(&mut fixture);

        assert_eq!((context.stage, context.cur_round), (PREPARE, 0));
        assert_eq!((context.owner_uid, context.difficulty), (OWNER.0, NORMAL));
        assert_eq!(context.player_list.len(), 1);
        assert_eq!(context.team_record_list.len(), 3);
        let gallery = context.gallery_info.map(|info| info.gallery_id);
        assert_eq!(gallery, Some(83_301));
        assert!(fixture.stands(Prop::Key) && !fixture.stands(Prop::Exit));
        assert_eq!(fixture.boss(), None);
    }

    #[test]
    fn a_started_battlefield_cages_the_player_then_releases_its_boss() {
        let mut fixture = Fixture::confirmed(NORMAL);

        fixture.notify(LeyLineChallengeStartRoundReq {
            round: 2,
            ..LeyLineChallengeStartRoundReq::default()
        });
        fixture.transfer();

        let context = told(&mut fixture);
        assert_eq!((context.stage, context.cur_round), (BATTLE, 2));
        assert!(fixture.stands(Prop::Cage) && !fixture.stands(Prop::Key));
        assert_eq!(fixture.boss(), None);

        fixture.advance(Duration::from_secs(5));

        assert!(!fixture.stands(Prop::Cage));
        let boss = fixture.boss().expect("the boss is out");
        assert_eq!(fixture.world.get::<Monster>(boss).unwrap().level, 40);
    }

    #[test]
    fn a_dead_boss_settles_with_the_seconds_fought_and_the_key_comes_back() {
        let mut fixture = Fixture::confirmed(NORMAL);
        fixture.fight(1);
        fixture.advance(Duration::from_secs(33));

        kill_boss(&mut fixture);

        assert_eq!(settles(&mut fixture), [(true, 1, vec![33, 0, 0])]);
        let context = told(&mut fixture);
        assert_eq!((context.stage, context.cur_round), (PREPARE, 1));
        assert!(fixture.stands(Prop::Key) && !fixture.stands(Prop::Exit));
    }

    #[test]
    fn the_last_battlefield_won_opens_the_exit() {
        let mut fixture = Fixture::confirmed(NORMAL);
        for round in 1..=3 {
            fixture.fight(round);
            kill_boss(&mut fixture);
        }

        assert!(fixture.stands(Prop::Exit));
        let last = settles(&mut fixture).pop();
        assert_eq!(last, Some((true, 3, vec![1, 1, 1])));
    }

    #[test]
    fn a_battle_past_its_limit_is_lost_once() {
        let mut fixture = Fixture::confirmed(MENACING);
        fixture.fight(1);

        fixture.advance(Duration::from_secs(119));
        assert!(settles(&mut fixture).is_empty());
        fixture.advance(Duration::from_secs(2));

        assert_eq!(settles(&mut fixture), [(false, 1, vec![0, 0, 0])]);
        assert_eq!(fixture.boss(), None);
        assert!(fixture.stands(Prop::Key));
    }

    #[test]
    fn a_fallen_team_loses_the_battle_and_stands_up_again() {
        let mut fixture = Fixture::confirmed(NORMAL);
        fixture.fight(1);
        let player = fixture.player;
        all_avatar_die(&mut fixture.world, player, HpReason::SubAbyss).unwrap();

        assert!(team_fell(&mut fixture.world, player));
        fixture.settle();

        assert_eq!(settles(&mut fixture), [(false, 1, vec![0, 0, 0])]);
        let alive = on_field(&fixture.world, player)
            .into_iter()
            .all(|avatar| fixture.world.get::<Life>(avatar).unwrap().state == LifeState::Alive);
        assert!(alive);
    }

    #[test]
    fn terminating_the_battle_loses_it_and_the_player_can_then_leave() {
        let mut fixture = Fixture::confirmed(NORMAL);
        fixture.fight(1);

        fixture.notify(LeyLineChallengeQuitBattleReq::default());
        assert_eq!(told(&mut fixture).stage, PREPARE);
        assert!(!fixture.is_entering());
        let rsp: PlayerQuitDungeonRsp = fixture.request(PlayerQuitDungeonReq {
            is_quit_immediately: true,
            ..PlayerQuitDungeonReq::default()
        });

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert!(fixture.is_entering());
        assert_eq!(settles(&mut fixture), [(false, 1, vec![0, 0, 0])]);
    }

    #[test]
    fn leaving_between_battles_settles_nothing_and_mid_battle_loses_it() {
        let quit = || PlayerQuitDungeonReq {
            is_quit_immediately: true,
            ..PlayerQuitDungeonReq::default()
        };
        let mut between = Fixture::confirmed(NORMAL);
        let _: PlayerQuitDungeonRsp = between.request(quit());
        between.transfer();

        let mut battling = Fixture::confirmed(NORMAL);
        battling.fight(2);
        let _: PlayerQuitDungeonRsp = battling.request(quit());
        battling.transfer();

        assert!(settles(&mut between).is_empty());
        assert_eq!(settles(&mut battling), [(false, 2, vec![0, 0, 0])]);
    }

    #[test]
    fn a_restart_fights_the_same_battlefield_again_without_a_loss() {
        let mut fixture = Fixture::confirmed(NORMAL);
        fixture.fight(2);
        let first = fixture.boss();

        fixture.notify(LeyLineChallengeRestartBattleReq::default());
        fixture.transfer();
        fixture.advance(Duration::from_secs(5));

        assert!(settles(&mut fixture).is_empty());
        assert!(fixture.boss().is_some());
        assert_ne!(fixture.boss(), first);
        assert_eq!(told(&mut fixture).cur_round, 2);
    }

    #[test]
    fn a_battle_enters_a_fresh_arena_since_only_a_level_load_ends_the_client_s_lock() {
        let mut fixture = Fixture::confirmed(NORMAL);
        let arena = fixture.scene();
        let confirmed = fixture.sent::<PlayerEnterSceneNotify>().pop().unwrap();
        assert!(fixture.is_locked());

        fixture.fight(1);

        let entered = fixture.sent::<PlayerEnterSceneNotify>().pop().unwrap();
        assert_eq!(entered.r#type, EnterType::ENTER_DUNGEON);
        assert_ne!(entered.scene_transaction, confirmed.scene_transaction);
        assert_ne!(fixture.scene(), arena);
        assert!(!fixture.is_locked());
        assert!(settles(&mut fixture).is_empty());
    }

    #[test]
    fn the_next_battle_keeps_the_run_its_record_and_the_open_claim() {
        let mut fixture = Fixture::confirmed(MENACING);
        let run = told(&mut fixture).transaction;
        fixture.fight(1);
        kill_boss(&mut fixture);
        let claim = |fixture: &Fixture| {
            reliquary_claim(&fixture.world, fixture.player, ResinCostType::NORMAL).err()
        };
        let before = claim(&fixture);

        fixture.fight(2);

        let context = told(&mut fixture);
        assert_eq!(context.transaction, run);
        let won: Vec<bool> = context
            .team_record_list
            .iter()
            .map(|record| record.is_finished)
            .collect();
        assert_eq!(won, [true, false, false]);
        // No domain is picked here, so an open claim lacks only that.
        assert_eq!(before, Some(Retcode::LEY_LINE_CHALLENGE_PARAM_ERROR));
        assert_eq!(claim(&fixture), before);
    }

    #[test]
    fn a_blossom_stands_while_a_win_owes_its_artifacts_and_goes_once_claimed() {
        let mut easy = Fixture::confirmed(NORMAL);
        easy.fight(1);
        kill_boss(&mut easy);
        let mut fixture = Fixture::confirmed(MENACING);
        let before = fixture.stands(Prop::Blossom);
        fixture.fight(1);
        kill_boss(&mut fixture);
        let owed = fixture.stands(Prop::Blossom);

        let player = fixture.player;
        claim_paid(&mut fixture.world, player, 20);
        claimed(&mut fixture.world, player);
        let opened = fixture.stands(Prop::Blossom);
        fixture.advance(BLOSSOM_FADE);

        assert!(!easy.stands(Prop::Blossom));
        assert_eq!((before, owed, opened), (false, true, true));
        assert!(!fixture.stands(Prop::Blossom));
    }

    #[test]
    fn a_reconnect_between_battles_takes_the_lock_off() {
        let mut fixture = Fixture::confirmed(NORMAL);
        let player = fixture.player;
        assert!(fixture.is_locked());

        leave_world(&mut fixture.world, player);
        fixture.settle();

        assert!(!fixture.is_locked());
    }

    #[test]
    fn a_battlefield_the_level_or_the_pack_lacks_starts_nothing() {
        let start = |round| LeyLineChallengeStartRoundReq {
            round,
            ..LeyLineChallengeStartRoundReq::default()
        };
        let mut bossless = Fixture::without_the_first_boss();
        bossless.confirm(NORMAL);
        let mut fixture = Fixture::confirmed(NORMAL);

        bossless.notify(start(1));
        fixture.notify(start(0));
        fixture.notify(start(4));

        assert!(!bossless.is_entering() && !fixture.is_entering());
        assert_eq!(told(&mut bossless).stage, PREPARE);
    }

    #[test]
    fn from_menacing_up_a_second_battlefield_with_the_same_team_waits_for_the_commit() {
        let mut fixture = Fixture::confirmed(MENACING);
        fixture.fight(1);
        kill_boss(&mut fixture);
        fixture.fight(2);
        kill_boss(&mut fixture);
        let asked = fixture
            .sent::<LeyLineChallengeSettleNotify>()
            .pop()
            .unwrap();
        assert_eq!(asked.reset_round_list, [1]);

        let committed: LeyLineChallengeCommitRecordRsp =
            fixture.request(LeyLineChallengeCommitRecordReq::default());
        let again: LeyLineChallengeCommitRecordRsp =
            fixture.request(LeyLineChallengeCommitRecordReq::default());

        assert_eq!((committed.retcode, committed.cur_round), (0, 2));
        assert_eq!(committed.reset_round_list, [1]);
        assert_ne!(again.retcode, 0);
    }

    #[test]
    fn an_arena_entered_without_a_run_still_gets_a_context() {
        let mut fixture = Fixture::confirmed(NORMAL);
        let scene = fixture.scene();
        fixture.world.entity_mut(scene).remove::<Run>();
        fixture.sent::<LeyLineChallengeContextNotify>();

        let scene_id = fixture
            .world
            .get::<open_shen_world_scene::scene::SceneRoot>(scene)
            .unwrap()
            .id;
        let arrived = TransferFinished {
            uid: OWNER,
            scene_id,
            reason: open_shen_world_scene::enter::TransferReason::DungeonEnter,
        };
        on_arrived(&mut fixture.world, &arrived);

        let context = told(&mut fixture);
        assert_eq!((context.stage, context.owner_uid), (PREPARE, OWNER.0));
        assert!(fixture.world.get::<Entering>(fixture.player).is_none());
    }
}
