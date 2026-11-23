//! Bounty glue: the ability group, the final group's event, guests, scene changes and groups.

use open_shen_ecs::prelude::*;
use open_shen_feature_exploration::events::{
    AbilityChange, HuntingAbilityGroup, NotifyHuntingFinal,
};
use open_shen_feature_exploration::hunting;
use open_shen_lua::ScriptEvent;
use open_shen_world_ability::{
    GroupTarget as AbilityTarget, attach_ability_groups, detach_ability_groups,
};
use open_shen_world_group::api::{find_group, notify_lua};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupMonstersCleared, GroupTarget, GroupsReplaced};
use open_shen_world_scene::events::{EnteredScene, LeftScene};
use open_shen_world_scene::scene::scene_entity;
use open_shen_world_scene::world::WorldState;
use tracing::debug;

use crate::coop::PlayerJoinedWorld;

pub(super) fn register(r: &mut Registrar) {
    r.on_intent(hunting_ability_group);
    r.on_intent(notify_hunting_final);
    r.on_event(player_joined_world);
    r.on_event(group_monsters_cleared);
    r.on_event(groups_replaced);
    r.on_event(left_scene);
    r.on_event(entered_scene);
}

fn world_owner(world: &World) -> Option<Entity> {
    let owner = world.resource::<WorldOwner>().uid;
    world.resource::<PlayerIndex>().get(owner)
}

/// Official `ClearGroupMonsterEvent` on the scene's owner.
fn group_monsters_cleared(world: &mut World, event: &GroupMonstersCleared) {
    let Some(owner) = world_owner(world) else {
        return;
    };
    hunting::on_group_monsters_cleared(world, owner, event.group_id);
}

/// Official `GroupsReplaceEvent` on the scene's owner.
fn groups_replaced(world: &mut World, event: &GroupsReplaced) {
    let Some(owner) = world_owner(world) else {
        return;
    };
    hunting::on_groups_replaced(world, owner, &event.old);
}

/// Official `onLeaveSceneEvent`: any scene left ends the leaver's chase.
fn left_scene(world: &mut World, event: &LeftScene) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    hunting::on_left_scene(world, player);
}

/// Official `onPostEnterSceneEvent` repairs only for the owner entering their own main scene.
fn entered_scene(world: &mut World, event: &EnteredScene) {
    let main_scene = world
        .get_resource::<WorldState>()
        .and_then(|state| state.main_scene);
    if event.uid != event.owner_uid || main_scene != Some(event.scene_id) {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    hunting::on_entered_main_scene(world, player);
}

/// Official `addNoneFilterAbilityGroup`: every avatar of the player, not only the team.
fn hunting_ability_group(world: &mut World, intent: HuntingAbilityGroup) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        debug!("{intent:?} names no player of this world, ignored");
        return;
    };

    let names = [intent.ability_group.as_str()];
    match intent.change {
        AbilityChange::Attach => {
            attach_ability_groups(world, player, AbilityTarget::Avatars, names)
        }
        AbilityChange::Detach => {
            detach_ability_groups(world, player, AbilityTarget::Avatars, names)
        }
    };
}

/// Official `notifyHuntingFinalEvent`: the group must be loaded in its own scene.
fn notify_hunting_final(world: &mut World, intent: NotifyHuntingFinal) {
    let Some(group) = super::quest::group_scene(world, intent.group_id)
        .and_then(|scene_id| scene_entity(world, scene_id))
        .and_then(|scene| find_group(world, scene, intent.group_id))
    else {
        debug!("{intent:?} names no loaded group, ignored");
        return;
    };
    let event = ScriptEvent {
        event_type: i64::from(EventType::HuntingFinishFinal.code()),
        param1: i64::from(intent.succeeded),
        ..ScriptEvent::default()
    };

    notify_lua(world, GroupTarget::Group(group), event);
}

/// Official `onPlayerEnterWorld`; a guest's groups leave with it, so its leave needs nothing.
fn player_joined_world(world: &mut World, event: &PlayerJoinedWorld) {
    let index = world.resource::<PlayerIndex>();
    let (Some(host), Some(guest)) = (index.get(event.host), index.get(event.uid)) else {
        return;
    };
    hunting::on_guest_entered(world, host, guest);
}
