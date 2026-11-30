//! A Theater act's monsters, wave by wave from its act row, and its win after the last wave.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_feature_role_combat::{ActWaves, act_under_way, act_waves};
use open_shen_lua::MonsterScript;
use open_shen_proto::game::MonsterBornType;
use open_shen_resources::RoleCombatActMonster;
use open_shen_types::{ConfigId, GroupId};
use open_shen_world_dungeon::{DungeonOutcome, DungeonPhase, DungeonScene, settle};
use open_shen_world_gadget::MonsterDied;
use open_shen_world_group::find_or_load_group;
use open_shen_world_group::group::{Group, GroupMembers, MemberKind};
use open_shen_world_group::load::GroupLoadHooks;
use open_shen_world_group::spawn::{
    RemoveMode, SpawnSource, remove_member, spawn_member_with_values,
};
use tracing::warn;

/// Scene entity of an act fought from its row's waves: its groups' own monsters never stay.
#[derive(Component, Debug)]
struct ActStage {
    player: Entity,
    waves: ActWaves,
}

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world
            .resource_mut::<GroupLoadHooks>()
            .created
            .push(clear_staged_group);
    });
    r.on_event(on_monster_died);
}

/// On arriving with the fight under way; a row without waves leaves the scene's suites alone.
pub(super) fn stage_act(world: &mut World, player: Entity, scene: Entity) {
    world.entity_mut(scene).remove::<ActStage>();

    let Some(waves) = act_waves(world, player) else {
        return;
    };

    world.entity_mut(scene).insert(ActStage { player, waves });

    let loaded: Vec<Entity> = world
        .query::<(Entity, &Group)>()
        .iter(world)
        .filter(|(_, group)| group.key.scene == scene)
        .map(|(entity, _)| entity)
        .collect();
    for group in loaded {
        clear_monsters(world, group);
    }

    next_wave(world, scene);
}

/// A group loading after the stage was set, its suite monsters spawned a moment ago.
fn clear_staged_group(world: &mut World, group: Entity) {
    let staged = world
        .get::<Group>(group)
        .is_some_and(|held| world.get::<ActStage>(held.key.scene).is_some());
    if staged {
        clear_monsters(world, group);
    }
}

fn clear_monsters(world: &mut World, group: Entity) {
    let monsters: Vec<Entity> = world
        .get::<GroupMembers>(group)
        .map(|members| {
            members
                .of_kind(MemberKind::Monster)
                .map(|(_, member)| member)
                .collect()
        })
        .unwrap_or_default();
    for monster in monsters {
        remove_member(world, monster, RemoveMode::Silent);
    }
}

/// Spawns the next wave that has anything to spawn; past the last one the act is won.
fn next_wave(world: &mut World, scene: Entity) {
    loop {
        let Some(mut stage) = world.get_mut::<ActStage>(scene) else {
            return;
        };
        let Some(wave) = stage.waves.next_wave() else {
            win(world, scene);
            return;
        };

        let spawned: Vec<(GroupId, ConfigId)> = wave
            .iter()
            .filter(|monster| spawn(world, scene, monster))
            .map(|monster| (monster.group_id, monster.config_id))
            .collect();
        if spawned.is_empty() {
            warn!("a Theater act wave spawned nothing, so it counts as cleared");
            continue;
        }

        if let Some(mut stage) = world.get_mut::<ActStage>(scene) {
            stage.waves.fighting(spawned);
        }
        return;
    }
}

/// The group's own entry for the spot, with the row's monster, level and affixes.
fn spawn(world: &mut World, scene: Entity, monster: &RoleCombatActMonster) -> bool {
    let Some(group) = find_or_load_group(world, scene, monster.group_id) else {
        warn!("the Theater act scene has no group {}", monster.group_id);
        return false;
    };
    let entry = world.get::<Group>(group).and_then(|held| {
        held.script
            .monsters
            .iter()
            .find(|script| script.config_id == monster.config_id)
            .cloned()
    });
    let Some(mut script) = entry else {
        warn!(
            "group {} has no monster {} for the Theater act",
            monster.group_id, monster.config_id
        );
        return false;
    };

    script.monster_id = monster.monster_id;
    script.level = monster.level;
    script.affix.clone_from(&monster.affix_ids);
    if let Some(existing) = world
        .get::<GroupMembers>(group)
        .and_then(|members| members.get(MemberKind::Monster, monster.config_id))
    {
        remove_member(world, existing, RemoveMode::Silent);
    }

    let source = source(&script);
    match spawn_member_with_values(world, group, script.level, source, &BTreeMap::new()) {
        Ok(_) => true,
        Err(error) => {
            warn!("Theater act monster {}: {error}", monster.config_id);
            false
        }
    }
}

fn source(script: &MonsterScript) -> SpawnSource<'_> {
    SpawnSource::ScriptMonster {
        script,
        born: MonsterBornType::NONE,
        level_route_id: 0,
    }
}

fn on_monster_died(world: &mut World, event: &MonsterDied) {
    let Some(mut stage) = world.get_mut::<ActStage>(event.scene) else {
        return;
    };
    if stage.waves.died(event.group_id, event.config_id) {
        next_wave(world, event.scene);
    }
}

/// As `rolecombat win`: only a fight still under way in a dungeon not settled yet.
fn win(world: &mut World, scene: Entity) {
    let Some(stage) = world.entity_mut(scene).take::<ActStage>() else {
        return;
    };
    let running = world.get::<DungeonScene>(scene).is_some_and(|instance| {
        matches!(
            instance.phase,
            DungeonPhase::Created | DungeonPhase::Running
        )
    });
    if running && act_under_way(world, stage.player) {
        settle(world, scene, DungeonOutcome::Success);
    }
}
