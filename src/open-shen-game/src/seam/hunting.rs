//! Bounty glue: the ability group, the final group's event, guests, scene changes and groups.

use std::collections::HashMap;

use open_shen_ecs::prelude::*;
use open_shen_feature_exploration::events::{
    AbilityChange, HuntingAbilityGroup, NatlanBountyMonster, NotifyHuntingFinal,
};
use open_shen_feature_exploration::{hunting, natlan_bounty};
use open_shen_lua::ScriptEvent;
use open_shen_proto::game::{MonsterBornType, VisionType};
use open_shen_types::{MonsterId, Uid, Vec3};
use open_shen_world_ability::{
    GroupTarget as AbilityTarget, attach_ability_groups, detach_ability_groups,
};
use open_shen_world_gadget::MonsterDied;
use open_shen_world_gadget::monster::{MonsterSpawn, spawn_monster};
use open_shen_world_group::api::{find_group, notify_lua};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupMonstersCleared, GroupTarget, GroupsReplaced};
use open_shen_world_scene::entity::{VisionContext, despawn_entities};
use open_shen_world_scene::events::{EnteredScene, LeftScene};
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::scene::scene_entity;
use open_shen_world_scene::world::WorldState;
use tracing::{debug, warn};

use super::exploration::show_level;
use crate::coop::PlayerJoinedWorld;

pub(super) fn register(r: &mut Registrar) {
    r.on_intent(hunting_ability_group);
    r.on_intent(notify_hunting_final);
    r.on_intent(natlan_bounty_monster);
    r.on_event(natlan_bounty_died);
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

/// Official `onLeaveSceneEvent`: any scene left ends the leaver's chase and Natlan fight.
fn left_scene(world: &mut World, event: &LeftScene) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    hunting::on_left_scene(world, player);
    natlan_bounty::on_left_scene(world, player);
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

/// Each owner's Natlan bounty monster while its fight runs.
#[derive(Resource, Default)]
struct NatlanBountySpawns(HashMap<Uid, (Entity, InScene)>);

fn natlan_bounty_monster(world: &mut World, intent: NatlanBountyMonster) {
    match intent {
        NatlanBountyMonster::Spawn {
            uid,
            monster_id,
            level,
            world_level,
            affixes,
            pos,
        } => {
            let level = show_level(world, level, world_level);
            spawn_natlan_bounty(world, uid, monster_id, level, &affixes, pos);
        }
        NatlanBountyMonster::Remove { uid } => remove_natlan_bounty(world, uid),
    }
}

/// No group holds it: the 7.2 region groups have no script to place it, so `level` is final.
fn spawn_natlan_bounty(
    world: &mut World,
    uid: Uid,
    monster_id: MonsterId,
    level: u32,
    affixes: &[u32],
    pos: Vec3,
) {
    let scene = world
        .get_resource::<WorldState>()
        .and_then(|state| state.main_scene)
        .and_then(|scene_id| scene_entity(world, scene_id));
    let Some(scene) = scene else {
        debug!("natlan bounty monster for {uid:?}: no main scene, not spawned");
        return;
    };
    let spawn = MonsterSpawn {
        entity: None,
        scene,
        monster_id,
        pos,
        rot: Vec3::ZERO,
        level,
        born: MonsterBornType::DEFAULT,
        script: None,
        affixes,
        is_elite: false,
    };

    let monster = match spawn_monster(world, spawn) {
        Ok(monster) => monster,
        Err(error) => {
            warn!("natlan bounty monster {monster_id:?} for {uid:?} not spawned: {error}");
            return;
        }
    };
    let Some(in_scene) = world.get::<InScene>(monster).copied() else {
        return;
    };
    let mut spawns = world.get_resource_or_insert_with(NatlanBountySpawns::default);
    spawns.0.insert(uid, (monster, in_scene));
}

fn remove_natlan_bounty(world: &mut World, uid: Uid) {
    let spawned = world
        .get_resource_mut::<NatlanBountySpawns>()
        .and_then(|mut spawns| spawns.0.remove(&uid));
    let Some((monster, _)) = spawned else {
        return;
    };
    let miss = VisionContext {
        kind: VisionType::MISS,
        param: 0,
    };

    despawn_entities(world, &[monster], miss);
}

fn natlan_bounty_died(world: &mut World, event: &MonsterDied) {
    let killed = world
        .get_resource::<NatlanBountySpawns>()
        .and_then(|spawns| {
            let mut owners = spawns.0.iter();
            owners
                .find(|(_, (_, at))| at.scene == event.scene && at.id == event.entity_id)
                .map(|(uid, _)| *uid)
        });
    let Some(uid) = killed else {
        return;
    };
    if let Some(mut spawns) = world.get_resource_mut::<NatlanBountySpawns>() {
        spawns.0.remove(&uid);
    }

    let Some(owner) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    natlan_bounty::on_monster_killed(world, owner);
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_resources::{
        AvatarCurveRow, ConstValueRow, ConstValues, ItemTables, MonsterTables, ResourcePack,
        SceneTables, Table, WorldLevelRow,
    };

    use super::*;

    const TOP_CURVE_LEVEL: u32 = 100;

    /// World level 8 at monster level 90, the -15, 15, 60 formula, curves up to `TOP_CURVE_LEVEL`.
    fn world() -> World {
        let mut pack = ResourcePack::for_tests("7.2.0");
        let world_level = WorldLevelRow {
            level: 8,
            monster_level: 90,
        };
        pack.set_scene(SceneTables {
            world_levels: Table::from_rows("levels", vec![world_level]).unwrap(),
            ..SceneTables::default()
        });
        let formula = ConstValueRow {
            name: "CONST_VALUE_WORLD_LEVEL_FORMULA".to_owned(),
            value: ["-15", "15", "60"].map(str::to_owned).to_vec(),
        };
        pack.set_item(ItemTables {
            const_values: ConstValues::from_rows("consts", vec![formula]).unwrap(),
            ..ItemTables::default()
        });
        let curve = |level| AvatarCurveRow {
            level,
            curve_infos: Vec::new(),
        };
        pack.set_monster(MonsterTables {
            curves: Table::from_rows("curves", vec![curve(1), curve(TOP_CURVE_LEVEL)]).unwrap(),
            ..MonsterTables::default()
        });

        let mut world = World::new();
        world.insert_resource(GameData(Arc::new(pack)));
        world
    }

    #[test]
    fn the_bounty_level_is_lifted_at_the_world_level_and_capped_at_the_top_curve() {
        let world = world();

        assert_eq!(show_level(&world, 18, 0), 18);
        assert_eq!(show_level(&world, 1, 8), 75);
        assert_eq!(show_level(&world, 60, 8), TOP_CURVE_LEVEL);
    }
}
