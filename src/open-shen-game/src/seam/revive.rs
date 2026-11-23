//! Death and revive: the die animation end, the revive button, the entry invincibility.

use open_shen_ecs::prelude::*;
use open_shen_player_core::scene_progress::is_point_unlocked;
use open_shen_player_core::team::replace_current;
use open_shen_player_quest::QuestTrigger;
use open_shen_proto::game::{
    AvatarDieAnimationEndReq, AvatarDieAnimationEndRsp, PlayerDieType, WorldPlayerDieNotify,
    WorldPlayerReviveReq, WorldPlayerReviveRsp, world_player_die_notify,
};
use open_shen_types::{Retcode, Uid};
use open_shen_world_combat::{
    AfterDie, KillHooks, LastDeath, ReviveHooks, after_die_animation, start_die_invincible,
    take_all_died_entry, team_death,
};
use open_shen_world_dungeon::{DungeonDeath, on_all_dead, revive_by_slip};
use open_shen_world_gadget::Gadget;
use open_shen_world_gadget::monster::{Monster, MonsterKind};
use open_shen_world_scene::enter::{
    ScenePresence, TransferReason, begin_transfer, revive_destination,
};
use open_shen_world_scene::events::TransferFinished;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::kind::SceneKind;
use tracing::debug;

use super::scene::owner_or;

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.insert_resource(ReviveHooks {
            set_current: Some(field_on_entry),
        });
        if let Some(mut hooks) = world.get_resource_mut::<KillHooks>() {
            hooks.monster_is_boss = Some(is_boss);
        }
    });
    r.on_request(avatar_die_animation_end);
    r.on_request(world_player_revive);
    r.on_event(transfer_finished);
}

/// Official `PlayerAvatarComp::procAfterAvatarDie`, the switch without `reborn_pos`.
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

/// Outside a dungeon: revive the team if it may, else official `notifyAllAvatarDie`.
fn all_dead(world: &mut World, player: Entity, uid: Uid) -> Retcode {
    let kind = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.kind);
    if kind == Some(SceneKind::Dungeon) {
        return dungeon_all_dead(world, player, uid);
    }
    super::quest::raise(world, player, QuestTrigger::TeamDead);
    if team_death(world, player).revivable_after_all_dead {
        return match reborn_team(world, player) {
            Ok(()) => Retcode::SUCC,
            Err(retcode) => retcode,
        };
    }

    let last = world.get::<LastDeath>(player).copied().unwrap_or_default();
    let entity = last.murderer.and_then(|murderer| {
        if let Some(monster) = world.get::<Monster>(murderer) {
            return Some(world_player_die_notify::Entity::MonsterId(
                monster.monster_id.0,
            ));
        }
        let gadget = world.get::<Gadget>(murderer)?;
        Some(world_player_die_notify::Entity::GadgetId(
            gadget.gadget_id.0,
        ))
    });
    let notify = WorldPlayerDieNotify {
        die_type: PlayerDieType(last.die_type.code() as i32),
        entity,
        ..WorldPlayerDieNotify::default()
    };
    send(world, Recipient::Player(uid), notify);
    Retcode::SUCC
}

/// A team with HP left slips back; else the dungeon's prompt replaces `WorldPlayerDieNotify`.
fn dungeon_all_dead(world: &mut World, player: Entity, uid: Uid) -> Retcode {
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
    };
    on_all_dead(world, scene, uid, death);
    Retcode::SUCC
}

fn world_player_revive(
    world: &mut World,
    ctx: &HandlerCtx,
    _: WorldPlayerReviveReq,
) -> WorldPlayerReviveRsp {
    let retcode = match reborn_team(world, ctx.player) {
        Ok(()) => Retcode::SUCC,
        Err(retcode) => retcode,
    };
    WorldPlayerReviveRsp {
        retcode: retcode.0,
        ..WorldPlayerReviveRsp::default()
    }
}

/// Official `rebornTeam`, at the nearest point the world owner unlocked in this scene.
fn reborn_team(world: &mut World, player: Entity) -> Result<(), Retcode> {
    let death = team_death(world, player);
    let owner = owner_or(world, player);
    let scene = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene_id);
    let unlocked = |point| scene.is_some_and(|scene| is_point_unlocked(world, owner, scene, point));

    let dest = revive_destination(world, player, death, &unlocked)?;
    begin_transfer(world, player, dest, TransferReason::Revival)?;

    Ok(())
}

/// World-combat's `ReviveHooks::set_current`: the entry revive's living avatar takes the field.
fn field_on_entry(world: &mut World, player: Entity, avatar: Entity) {
    if let Err(retcode) = replace_current(world, player, avatar) {
        debug!("{player} could not field {avatar} on entry: {retcode:?}");
    }
}

/// World-combat's `KillHooks::monster_is_boss`, for the drown request.
fn is_boss(world: &World, monster: Entity) -> bool {
    world
        .get::<Monster>(monster)
        .is_some_and(|monster| monster.kind == MonsterKind::Boss)
}

/// Official `postEnterScene`'s `dieInvincible` after an entry that found the team all dead.
fn transfer_finished(world: &mut World, event: &TransferFinished) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    if take_all_died_entry(world, player) {
        start_die_invincible(world, player);
    }
}
