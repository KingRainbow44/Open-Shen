//! Death and revive: the die animation end, the revive button, the entry invincibility.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::scene_progress::is_point_unlocked;
use open_shen_player_core::team::replace_current;
use open_shen_player_quest::{QuestTrigger, take_rewind_move};
use open_shen_proto::game::{
    AvatarDieAnimationEndReq, AvatarDieAnimationEndRsp, PlayerDieType, WorldPlayerDieNotify,
    WorldPlayerReviveReq, WorldPlayerReviveRsp, world_player_die_notify,
};
use open_shen_types::{LifeState, Retcode, Uid};
use open_shen_world_combat::{
    AfterDie, KillHooks, LastDeath, Life, ReviveHooks, after_die_animation, start_die_invincible,
    take_all_died_entry, team_death,
};
use open_shen_world_dungeon::{DungeonDeath, Killer, on_all_dead, revive_by_slip};
use open_shen_world_gadget::Gadget;
use open_shen_world_gadget::monster::{Monster, MonsterKind};
use open_shen_world_scene::enter::{
    ScenePresence, TransferDest, TransferReason, begin_transfer, revive_destination,
};
use open_shen_world_scene::events::TransferFinished;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::team::current_avatar;
use open_shen_world_scene::world::{WorldMode, WorldState};
use tracing::debug;

use crate::seam::scene::owner_or;

/// Neither 3.4's server nor the 7.2 client holds it, so the wait is a guess.
const MP_REVIVE_WAIT: Duration = Duration::from_secs(5);

/// On a player downed in a co-op world, whose 7.2 down screen need not send a revive request.
#[derive(Component, Clone, Copy, Debug)]
struct PendingMpRevive(TimerId);

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.insert_resource(ReviveHooks { set_current: Some(field_on_entry) });
        if let Some(mut hooks) = world.get_resource_mut::<KillHooks>() {
            hooks.monster_is_boss = Some(is_boss);
        }
    });
    r.on_request(avatar_die_animation_end);
    r.on_request(world_player_revive);
    r.on_event(transfer_finished);
}

/// Revives in place, switches to a living avatar, or finds the whole team dead.
fn avatar_die_animation_end(
    world: &mut World,
    ctx: &HandlerCtx,
    req: AvatarDieAnimationEndReq,
) -> AvatarDieAnimationEndRsp {
    let mut rsp = AvatarDieAnimationEndRsp {
        die_guid: req.die_guid,
        skill_id: req.skill_id,
        ..AvatarDieAnimationEndRsp::default()
    };
    let player = ctx.player;
    rsp.retcode = match after_die_animation(world, player) {
        Ok(AfterDie::RevivedInPlace) => Retcode::SUCC.0,
        Ok(AfterDie::OthersAlive(next)) => match replace_current(world, player, next) {
            Ok(()) => Retcode::SUCC.0,
            Err(retcode) => retcode.0,
        },
        Ok(AfterDie::AllDead) => all_dead(world, player, ctx.uid).0,
        Err(retcode) => retcode.0,
    };

    rsp
}

/// Outside a dungeon, revives the team if it may, else sends `WorldPlayerDieNotify`.
fn all_dead(world: &mut World, player: Entity, uid: Uid) -> Retcode {
    let kind = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.kind);
    if kind == Some(SceneKind::Dungeon) {
        return dungeon_all_dead(world, player, uid);
    }

    crate::seam::quest::raise(world, player, QuestTrigger::TeamDead);
    if team_death(world, player).revivable_after_all_dead {
        return match reborn_team(world, player) {
            Ok(()) => Retcode::SUCC,
            Err(retcode) => retcode,
        };
    }

    let last = world.get::<LastDeath>(player).copied().unwrap_or_default();
    let entity = last
        .murderer
        .and_then(|murderer| killer(world, murderer))
        .map(|killer| match killer {
            Killer::Monster(id) => world_player_die_notify::Entity::MonsterId(id.0),
            Killer::Gadget(id) => world_player_die_notify::Entity::GadgetId(id.0),
        });

    let notify = WorldPlayerDieNotify {
        die_type: PlayerDieType(last.die_type.code() as i32),
        entity,
        ..WorldPlayerDieNotify::default()
    };

    send(world, Recipient::Player(uid), notify);
    if in_multiplayer(world) {
        schedule_mp_revive(world, player);
    }

    Retcode::SUCC
}

/// The murderer's config id, which both die prompts name.
///
/// Any other killer goes unnamed.
fn killer(world: &World, murderer: Entity) -> Option<Killer> {
    if let Some(monster) = world.get::<Monster>(murderer) {
        return Some(Killer::Monster(monster.monster_id));
    }

    let gadget = world.get::<Gadget>(murderer)?;

    Some(Killer::Gadget(gadget.gadget_id))
}

fn in_multiplayer(world: &World) -> bool {
    world
        .get_resource::<WorldState>()
        .is_some_and(|state| state.mode == WorldMode::Multi)
}

fn schedule_mp_revive(world: &mut World, player: Entity) {
    cancel_mp_revive(world, player);
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: MP_REVIVE_WAIT,
        repeat: Repeat::Once,
        owner: player,
        callback: mp_revive,
        payload: 0,
    };

    match schedule(world, spec) {
        Ok(timer) => {
            world.entity_mut(player).insert(PendingMpRevive(timer));
        }
        Err(error) => debug!("{player} could not wait for its co-op revive: {error}"),
    }
}

fn cancel_mp_revive(world: &mut World, player: Entity) {
    let Some(PendingMpRevive(timer)) = world.entity_mut(player).take::<PendingMpRevive>() else {
        return;
    };
    cancel(world, timer);
}

/// Revives the team after the co-op wait, unless the current avatar already stood up.
fn mp_revive(world: &mut World, fired: Fired) {
    let player = fired.owner;
    world.entity_mut(player).remove::<PendingMpRevive>();
    let standing = current_avatar(world, player).is_some_and(|avatar| {
        world
            .get::<Life>(avatar)
            .is_some_and(|life| life.state == LifeState::Alive)
    });

    if standing {
        return;
    }

    if let Err(retcode) = reborn_team(world, player) {
        debug!("{player}'s co-op revive failed: {retcode:?}");
    }
}

/// A team with HP left slips back.
///
/// Otherwise the dungeon's prompt replaces `WorldPlayerDieNotify`.
fn dungeon_all_dead(world: &mut World, player: Entity, uid: Uid) -> Retcode {
    #[cfg(all(feature = "world-play", feature = "feature-activity"))]
    if crate::seam::activity::ley_line::team_fell(world, player) {
        return Retcode::SUCC;
    }

    #[cfg(feature = "feature-role-combat")]
    if crate::seam::role_combat::team_fell(world, player) {
        return Retcode::SUCC;
    }

    let last = world.get::<LastDeath>(player).copied().unwrap_or_default();
    if team_death(world, player).revivable_after_all_dead {
        return match revive_by_slip(world, player, last.die_type) {
            Ok(()) => Retcode::SUCC,
            Err(error) => error.retcode(),
        };
    }

    let Some(scene) = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene)
    else {
        return Retcode::SUCC;
    };

    let murderer = last
        .murderer
        .and_then(|murderer| world.get::<InScene>(murderer))
        .map(|in_scene| in_scene.id);
    let death = DungeonDeath {
        die_type: last.die_type,
        murderer,
        killer: last.murderer.and_then(|murderer| killer(world, murderer)),
    };

    on_all_dead(world, scene, uid, death);

    Retcode::SUCC
}

fn world_player_revive(
    world: &mut World,
    ctx: &HandlerCtx,
    _: WorldPlayerReviveReq,
) -> WorldPlayerReviveRsp {
    cancel_mp_revive(world, ctx.player);
    let retcode = match reborn_team(world, ctx.player) {
        Ok(()) => Retcode::SUCC,
        Err(retcode) => retcode,
    };

    WorldPlayerReviveRsp {
        retcode: retcode.0,
        ..WorldPlayerReviveRsp::default()
    }
}

/// Revives the team at a held rewind move of this scene, else the nearest unlocked point.
fn reborn_team(world: &mut World, player: Entity) -> Result<(), Retcode> {
    let dest = match rewind_reborn(world, player) {
        Some(dest) => dest,
        None => revive_point(world, player)?,
    };
    #[cfg(feature = "feature-exploration")]
    crate::seam::exploration::death_zone_on_reborn_team(world, player);
    begin_transfer(world, player, dest, TransferReason::Revival)?;

    Ok(())
}

/// Clears the held move even when its scene is another.
fn rewind_reborn(world: &mut World, player: Entity) -> Option<TransferDest> {
    let scene_id = world.get::<ScenePresence>(player)?.scene_id;
    let rewind = take_rewind_move(world, player)?;
    if rewind.scene_id != scene_id {
        let held = rewind.scene_id;
        debug!("{player} revives in scene {scene_id}, its rewind move to {held} dropped");
        return None;
    }

    Some(TransferDest::Pos { scene_id, pos: rewind.pos, rot: Some(rewind.rot) })
}

/// The nearest point the world owner unlocked in this scene.
fn revive_point(world: &World, player: Entity) -> Result<TransferDest, Retcode> {
    let death = team_death(world, player);
    let owner = owner_or(world, player);
    let scene = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene_id);
    let unlocked = |point| scene.is_some_and(|scene| is_point_unlocked(world, owner, scene, point));

    revive_destination(world, player, death, &unlocked)
}

/// World-combat's `ReviveHooks::set_current`: the entry revive's living avatar takes the field.
fn field_on_entry(world: &mut World, player: Entity, avatar: Entity) {
    if let Err(retcode) = replace_current(world, player, avatar) {
        debug!("{player} could not field {avatar} on entry: {retcode:?}");
    }
}

/// World-combat's `KillHooks::monster_is_boss`.
///
/// A monster with no excel row counts too.
fn is_boss(world: &World, monster: Entity) -> bool {
    world
        .get::<Monster>(monster)
        .is_none_or(|monster| monster.kind == MonsterKind::Boss)
}

/// Starts the die invincibility after an entry that found the team all dead.
fn transfer_finished(world: &mut World, event: &TransferFinished) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    if take_all_died_entry(world, player) {
        start_die_invincible(world, player);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_player_core::team::{TeamId, TeamPreset, Teams};
    use open_shen_player_quest::PendingRewindMove;
    use open_shen_proto::Packet;
    use open_shen_proto::game::{
        ChangeAvatarReq, ChangeMpTeamAvatarReq, EnterSceneDoneReq, EnterSceneReadyReq,
        PostEnterSceneReq, SceneInitFinishReq,
    };
    use open_shen_types::{AvatarId, Guid, SceneId, Vec3};
    use open_shen_world_combat::{HpReason, ReviveHp, ReviveRules, kill, revive};
    use open_shen_world_scene::enter::{
        Arrival, ArrivalFrom, Entering, LoginEnter, LoginEnterKind, begin_arrival,
        begin_login_enter,
    };
    use open_shen_world_scene::team::on_field;
    use open_shen_world_scene::world::set_mode;

    use super::*;
    use crate::coop::testing::{self, GUEST, HOST, NOW};
    use crate::runtime::WorldKey;
    use crate::runtime::testing::LEVEL;
    use crate::seam::facts::tests::{
        ANEMO, ELECTRO, HYDRO, PYRO, PYRO_TWO, obtained, resonance_pack, send_request,
    };

    #[test]
    fn a_monster_with_no_excel_row_is_spared_like_a_boss() {
        let mut world = World::new();
        let monster = world.spawn_empty().id();

        assert!(is_boss(&world, monster));
    }

    fn downed_guest(mode: WorldMode) -> (World, Entity) {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let guest = testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        world.resource_mut::<WorldState>().mode = mode;
        world.init_resource::<ReviveRules>();

        assert_eq!(all_dead(&mut world, guest, GUEST), Retcode::SUCC);

        (world, guest)
    }

    fn after(world: &mut World, wait: Duration) -> Option<TransferReason> {
        world
            .resource_mut::<WallClock>()
            .set(NOW.saturating_add(wait));
        fire_due(world, &mut |_| {});
        let player = world.resource::<PlayerIndex>().get(GUEST)?;

        world
            .get::<Entering>(player)
            .map(|entering| entering.reason)
    }

    #[test]
    fn a_team_downed_in_a_multiplayer_world_revives_after_the_wait() {
        let (mut world, _) = downed_guest(WorldMode::Multi);

        let early = MP_REVIVE_WAIT - Duration::from_millis(1);
        assert_eq!(after(&mut world, early), None);
        assert_eq!(
            after(&mut world, MP_REVIVE_WAIT),
            Some(TransferReason::Revival)
        );
    }

    #[test]
    fn a_team_downed_alone_waits_for_the_revive_button() {
        let (mut world, guest) = downed_guest(WorldMode::Single);

        assert!(world.get::<PendingMpRevive>(guest).is_none());
        assert_eq!(after(&mut world, MP_REVIVE_WAIT * 2), None);
    }

    #[test]
    fn a_revive_request_cancels_the_pending_revive() {
        let (mut world, guest) = downed_guest(WorldMode::Multi);

        cancel_mp_revive(&mut world, guest);

        assert!(world.get::<PendingMpRevive>(guest).is_none());
        assert_eq!(after(&mut world, MP_REVIVE_WAIT), None);
    }

    fn host_holding_a_rewind_move_to(scene_id: SceneId) -> (World, Entity, PendingRewindMove) {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        world.init_resource::<ReviveRules>();
        let rewind = PendingRewindMove {
            scene_id,
            pos: Vec3::new(12.0, 200.0, -34.0),
            rot: Vec3::new(0.0, 90.0, 0.0),
        };

        world.entity_mut(host).insert(rewind);

        (world, host, rewind)
    }

    #[test]
    fn a_revive_takes_a_held_rewind_move_in_its_scene() {
        let (mut world, host, rewind) = host_holding_a_rewind_move_to(SceneId(3));

        assert_eq!(reborn_team(&mut world, host), Ok(()));

        let dest = world.get::<Entering>(host).unwrap().dest;
        assert_eq!(
            (dest.scene_id, dest.pos, dest.rot),
            (SceneId(3), rewind.pos, rewind.rot)
        );
        assert!(world.get::<PendingRewindMove>(host).is_none());
    }

    #[test]
    fn a_revive_in_another_scene_drops_the_held_rewind_move() {
        let (mut world, host, rewind) = host_holding_a_rewind_move_to(SceneId(1001));

        assert_eq!(reborn_team(&mut world, host), Ok(()));

        let dest = world.get::<Entering>(host).unwrap().dest;
        assert_eq!(dest.scene_id, SceneId(3));
        assert_ne!(dest.pos, rewind.pos);
        assert!(world.get::<PendingRewindMove>(host).is_none());
    }

    /// `uid` restored with `ids` as its selected team, the last of them its lead.
    fn restored_with(
        world: &mut World,
        registry: &Registry,
        uid: Uid,
        ids: &[AvatarId],
    ) -> Vec<Entity> {
        let role = if uid == HOST {
            WorldRole::Owner
        } else {
            WorldRole::Guest
        };

        let player = registry
            .restore_player(world, uid, &SaveEnvelope::default(), role)
            .unwrap();
        let avatars = obtained(world, player, ids);
        let guids: Vec<Guid> = avatars
            .iter()
            .map(|avatar| world.get::<ObjectGuid>(*avatar).unwrap().0)
            .collect();
        let preset = TeamPreset {
            last_current: guids.last().copied(),
            avatars: guids,
            ..TeamPreset::default()
        };

        let teams = Teams {
            presets: [(TeamId::FIRST, preset)].into(),
            current: TeamId::FIRST,
            ..Teams::default()
        };

        world.entity_mut(player).insert(teams);

        avatars
    }

    /// The client's four steps of `uid`'s entry under way.
    fn entered(world: &mut World, registry: &Registry, uid: Uid) {
        let player = world.resource::<PlayerIndex>().get(uid).unwrap();
        let token = world.get::<Entering>(player).unwrap().token.0;
        let steps: [Packet; 4] = [
            EnterSceneReadyReq {
                enter_scene_token: token,
                ..EnterSceneReadyReq::default()
            }
            .into(),
            SceneInitFinishReq {
                enter_scene_token: token,
                ..SceneInitFinishReq::default()
            }
            .into(),
            EnterSceneDoneReq {
                enter_scene_token: token,
                ..EnterSceneDoneReq::default()
            }
            .into(),
            PostEnterSceneReq {
                enter_scene_token: token,
                ..PostEnterSceneReq::default()
            }
            .into(),
        ];
        for step in steps {
            send_request(world, registry, uid, step);
        }
    }

    /// The host entered in its multiplayer world on `ids`, then a guest arrived and entered.
    fn host_joined_by_a_guest(ids: &[AvatarId]) -> (World, Arc<Registry>, Entity, Vec<Entity>) {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(crate::coop::plugin());
        registrar.add(open_shen_world_combat::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);
        let registry = Arc::new(registrar.finish().unwrap());
        let mut world = testing::world(&registry, HOST);
        world.insert_resource(GameData(resonance_pack()));
        world.init_resource::<ReviveRules>();
        let team = restored_with(&mut world, &registry, HOST, ids);
        let host = world.resource::<PlayerIndex>().get(HOST).unwrap();
        set_mode(&mut world, WorldMode::Multi);
        let login = LoginEnter { kind: LoginEnterKind::Fresh };
        begin_login_enter(&mut world, host, login).unwrap();
        entered(&mut world, &registry, HOST);
        assert_eq!(on_field(&world, host), team);

        restored_with(&mut world, &registry, GUEST, &[ANEMO]);
        let guest = world.resource::<PlayerIndex>().get(GUEST).unwrap();
        let arrival = Arrival {
            dest: TransferDest::Born { scene_id: SceneId(3) },
            reason: TransferReason::TeamJoin,
            from: ArrivalFrom::Elsewhere,
        };

        begin_arrival(&mut world, guest, arrival).unwrap();
        entered(&mut world, &registry, GUEST);

        (world, registry, host, team)
    }

    /// L25-4: a host wiped on the share a guest's arrival cut for it is revived on that share.
    #[test]
    fn a_co_op_host_revived_after_its_share_died_fields_the_share_again() {
        let (mut world, registry, host, team) = host_joined_by_a_guest(&[PYRO, HYDRO, ELECTRO]);
        let share = [team[2], team[0]];
        assert_eq!(on_field(&world, host), share);
        let switch = ChangeAvatarReq {
            guid: world.get::<ObjectGuid>(team[0]).unwrap().0.0,
            ..ChangeAvatarReq::default()
        };

        send_request(&mut world, &registry, HOST, switch.into());
        assert_eq!(world.get::<ActiveTeam>(host).unwrap().current, team[0]);

        let alive = |world: &World, avatar: Entity| {
            world
                .get::<Life>(avatar)
                .is_some_and(|life| life.state == LifeState::Alive)
        };

        for avatar in share {
            kill(&mut world, avatar, HpReason::SubMonster, None);
            assert!(!alive(&world, avatar));
        }

        assert_eq!(all_dead(&mut world, host, HOST), Retcode::SUCC);
        world
            .resource_mut::<WallClock>()
            .set(NOW.saturating_add(MP_REVIVE_WAIT));
        fire_due(&mut world, &mut |_| {});
        assert_eq!(
            world.get::<Entering>(host).map(|entering| entering.reason),
            Some(TransferReason::Revival)
        );
        entered(&mut world, &registry, HOST);

        assert_eq!(on_field(&world, host), share);
        let current = world.get::<ActiveTeam>(host).unwrap().current;
        assert!(share.contains(&current));
        assert!(share.iter().all(|avatar| alive(&world, *avatar)));
    }

    #[test]
    fn a_co_op_wipe_whose_other_avatar_a_statue_revived_still_revives_the_team() {
        let (mut world, _, host, team) = host_joined_by_a_guest(&[PYRO, HYDRO, ELECTRO]);
        let share = on_field(&world, host);
        let current = world.get::<ActiveTeam>(host).unwrap().current;
        let other = *share.iter().find(|&&avatar| avatar != current).unwrap();
        assert_eq!(share.len(), 2);
        assert!(team.contains(&other));

        for avatar in &share {
            kill(&mut world, *avatar, HpReason::SubMonster, None);
        }

        assert_eq!(all_dead(&mut world, host, HOST), Retcode::SUCC);
        revive(&mut world, other, ReviveHp::Ratio(0.5), HpReason::AddStatue).unwrap();
        world
            .resource_mut::<WallClock>()
            .set(NOW.saturating_add(MP_REVIVE_WAIT));
        fire_due(&mut world, &mut |_| {});

        let reason = world.get::<Entering>(host).map(|entering| entering.reason);
        assert_eq!(reason, Some(TransferReason::Revival));
    }

    #[test]
    fn a_host_left_alone_on_its_picked_pair_fields_its_selected_team_again_through_a_relog() {
        let ids = [PYRO, PYRO_TWO, HYDRO, ELECTRO];
        let (mut world, registry, host, team) = host_joined_by_a_guest(&ids);
        let guid = |avatar: Entity| world.get::<ObjectGuid>(avatar).unwrap().0.0;
        let pick = ChangeMpTeamAvatarReq {
            avatar_guid_list: vec![guid(team[1]), guid(team[2])],
            cur_avatar_guid: guid(team[1]),
            ..ChangeMpTeamAvatarReq::default()
        };

        send_request(&mut world, &registry, HOST, pick.into());
        assert_eq!(on_field(&world, host), [team[1], team[2]]);

        let guest = world.resource::<PlayerIndex>().get(GUEST).unwrap();
        registry.extract_player(&mut world, GUEST).unwrap();
        if world.get_entity(guest).is_ok() {
            world.despawn(guest);
        }

        let key = WorldKey { kind: WorldKind::Big, owner: HOST };
        crate::coop::left(&mut world, key, GUEST);
        let grown = vec![team[1], team[2], team[0], team[3]];
        assert_eq!(on_field(&world, host), grown);
        assert_eq!(world.get::<ActiveTeam>(host).unwrap().avatars, grown);

        let relog = LoginEnter { kind: LoginEnterKind::Relogin };
        begin_login_enter(&mut world, host, relog).unwrap();
        entered(&mut world, &registry, HOST);
        assert_eq!(on_field(&world, host), grown);
        assert_eq!(world.get::<ActiveTeam>(host).unwrap().current, team[1]);
    }
}
