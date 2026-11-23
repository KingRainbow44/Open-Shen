//! Bounty glue: the ability group, the final group's event and a guest joining a chase.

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
use open_shen_world_group::event::GroupTarget;
use open_shen_world_scene::scene::scene_entity;
use tracing::debug;

use crate::coop::PlayerJoinedWorld;

pub(super) fn register(r: &mut Registrar) {
    r.on_intent(hunting_ability_group);
    r.on_intent(notify_hunting_final);
    r.on_event(player_joined_world);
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
