//! The Aster mid camps: difficulty pick, seal battles and camp positions.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::activities::aster::{
    AsterMidCampsChanged, holds_schedule, is_mid_open, mid_battle_ended, mid_camps,
    mid_reward_destroyed, select_mid_difficulty,
};
use open_shen_lua::ScriptEvent;
use open_shen_proto::game::{
    AsterMidCampInfo, AsterMidCampInfoNotify, SelectAsterMidDifficultyReq,
    SelectAsterMidDifficultyRsp, Vector,
};
use open_shen_types::{EntityCategory, EntityId, GroupId, Retcode, Uid};
use open_shen_world_gadget::loot::reward::GeneralRewardDestroyed;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise_now};
use open_shen_world_group::group::FromGroup;
use open_shen_world_group::scripts::SceneScripts;
use open_shen_world_play::{SealBattleEnded, SealKind};
use open_shen_world_scene::ids::EntityIndex;
use open_shen_world_scene::scene::scene_entity;
use open_shen_world_scene::world::WorldState;
use tracing::debug;

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.on_request(select_difficulty);
    r.on_event(on_seal_battle_ended);
    r.on_event(on_reward_destroyed);
    r.on_event(on_camps_changed);
}

/// Picks a mid camp difficulty for the gadget's group.
///
/// The 7.2 client has no command id for the request.
fn select_difficulty(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SelectAsterMidDifficultyReq,
) -> SelectAsterMidDifficultyRsp {
    let picked = select(world, ctx, &req);
    if let Err(retcode) = picked {
        debug!(
            "{} cannot pick aster difficulty {}: {retcode:?}",
            ctx.uid, req.difficulty_id
        );
    }

    SelectAsterMidDifficultyRsp {
        schedule_id: req.schedule_id,
        gadget_entity_id: req.gadget_entity_id,
        difficulty_id: req.difficulty_id,
        retcode: picked.err().unwrap_or(Retcode::SUCC).0,
        ..SelectAsterMidDifficultyRsp::default()
    }
}

/// Stores the pick, then tells the gadget's group about it with the monster level.
fn select(
    world: &mut World,
    ctx: &HandlerCtx,
    req: &SelectAsterMidDifficultyReq,
) -> Result<(), Retcode> {
    let owner = *world.resource::<WorldOwner>();
    if owner.uid != ctx.uid || owner.kind == WorldKind::Home {
        return Err(Retcode::NOT_IN_SELF_SCENE);
    }

    if !holds_schedule(world, ctx.player, req.schedule_id) {
        return Err(Retcode::NOT_FOUND_CONFIG);
    }

    if !is_mid_open(world, ctx.player) {
        return Err(Retcode::FAIL);
    }

    let (id, from) = gadget_group(world, req.gadget_entity_id)?;
    let monster_level = select_mid_difficulty(world, ctx.player, from.group_id, req.difficulty_id)?;
    let evt = ScriptEvent {
        param1: from.config_id.0.into(),
        param2: req.difficulty_id.into(),
        param3: monster_level.into(),
        source_eid: Some(id),
        uid: Some(ctx.uid),
        ..ScriptEvent::default()
    };

    let target = GroupTarget::Group(from.group);
    raise_now(
        world,
        GroupEvent::new(EventType::SelectDifficulty, target, evt),
    );

    Ok(())
}

/// The gadget with `raw_id` in the main scene, and the group it came from.
fn gadget_group(world: &World, raw_id: u32) -> Result<(EntityId, FromGroup), Retcode> {
    let main = world.resource::<WorldState>().main_scene;
    let scene = main
        .and_then(|id| scene_entity(world, id))
        .ok_or(Retcode::FAIL)?;

    let id = EntityId::from_raw(raw_id);
    let gadget = world.resource::<EntityIndex>().get(scene, id);
    let from = gadget
        .and_then(|gadget| world.get::<FromGroup>(gadget))
        .copied();

    Ok((id, picked_group(id, gadget.is_some(), from)?))
}

/// No gadget answers 504, a gadget outside any group answers -1.
fn picked_group(id: EntityId, found: bool, from: Option<FromGroup>) -> Result<FromGroup, Retcode> {
    if !found || id.category() != Some(EntityCategory::Gadget) {
        return Err(Retcode::ENTITY_NOT_EXIST);
    }

    from.ok_or(Retcode::FAIL)
}

fn on_seal_battle_ended(world: &mut World, event: &SealBattleEnded) {
    let owner = world.resource::<WorldOwner>().uid;
    let Some(uid) = battle_ender(event, owner) else {
        return;
    };

    if let Some(player) = world.resource::<PlayerIndex>().get(uid) {
        mid_battle_ended(world, player, event.group_id);
    }
}

/// Applies the destroyed reward to the scene owner's camps, before the group's Lua hears of it.
fn on_reward_destroyed(world: &mut World, event: &GeneralRewardDestroyed) {
    let owner = world.resource::<WorldOwner>().uid;
    let Some(player) = world.resource::<PlayerIndex>().get(owner) else {
        return;
    };

    if mid_reward_destroyed(world, player, event.group_id) {
        broadcast_camps(world, player);
    }
}

/// Only an energy charge seal ends a battle, credited to the scene's owner.
fn battle_ender(event: &SealBattleEnded, owner: Uid) -> Option<Uid> {
    (event.kind == SealKind::EnergyCharge).then_some(owner)
}

fn on_camps_changed(world: &mut World, event: &AsterMidCampsChanged) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        broadcast_camps(world, player);
    }
}

/// Sends each open camp at its group's position to the world.
fn broadcast_camps(world: &mut World, player: Entity) {
    let camps = mid_camps(world, player);
    let scripts = world.resource::<SceneScripts>();
    let pos = |group: GroupId| {
        let mut scenes = scripts.0.values();
        scenes.find_map(|scene| scene.entries.get(&group).map(|(_, entry)| entry.pos))
    };

    // The list ends at the first camp whose group no scene script lists.
    let listed = camps.iter().map_while(|&(camp_id, group)| {
        let at = pos(group)?;
        Some(AsterMidCampInfo {
            camp_id,
            pos: Some(Vector { x: at.x, y: at.y, z: at.z, ..Vector::default() }),
            ..AsterMidCampInfo::default()
        })
    });

    let notify = AsterMidCampInfoNotify {
        camp_list: listed.collect(),
        ..AsterMidCampInfoNotify::default()
    };

    send(world, Recipient::World { except: None }, notify);
}

#[cfg(test)]
mod tests {
    use open_shen_types::{ConfigId, SceneId};
    use open_shen_world_group::group::MemberKind;

    use super::*;

    const OWNER: Uid = Uid(10001);
    const GUEST: Uid = Uid(10002);

    #[test]
    fn a_pick_names_a_gadget_of_a_group_else_504_or_fail() {
        let gadget = EntityId::new(EntityCategory::Gadget, 7).unwrap();
        let monster = EntityId::new(EntityCategory::Monster, 7).unwrap();
        let from = FromGroup {
            group: Entity::PLACEHOLDER,
            group_id: GroupId(302_001_020),
            config_id: ConfigId(1),
            kind: MemberKind::Gadget,
        };

        assert_eq!(picked_group(gadget, true, Some(from)), Ok(from));
        assert_eq!(picked_group(gadget, true, None), Err(Retcode::FAIL));
        let missing = Err(Retcode::ENTITY_NOT_EXIST);
        assert_eq!(picked_group(gadget, false, None), missing);
        assert_eq!(picked_group(monster, true, Some(from)), missing);
    }

    #[test]
    fn only_an_energy_charge_seal_ends_a_battle_and_on_the_scene_owner() {
        let ended = |kind| SealBattleEnded {
            uid: GUEST,
            kind,
            scene_id: SceneId(3),
            group_id: GroupId(302_001_058),
            config_id: ConfigId(1),
            win: true,
        };

        assert_eq!(
            battle_ender(&ended(SealKind::EnergyCharge), OWNER),
            Some(OWNER)
        );
        assert_eq!(battle_ender(&ended(SealKind::KillMonster), OWNER), None);
        assert_eq!(battle_ender(&ended(SealKind::KeepAlive), OWNER), None);
    }
}
