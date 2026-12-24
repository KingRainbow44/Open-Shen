//! An echo phase's monsters, wave by wave, and what clearing the last one wins.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_feature_role_combat::{clear_echo_phase, echo_waves};
use open_shen_proto::game::MonsterBornType;
use open_shen_resources::CharMasterWave;
use open_shen_types::{ConfigId, GroupId};
use open_shen_world_dungeon::{DungeonOutcome, DungeonPhase, DungeonScene, DungeonSettled, settle};
use open_shen_world_gadget::MonsterDied;
use open_shen_world_group::find_or_load_group;
use open_shen_world_group::group::{Group, GroupMembers, MemberKind};
use open_shen_world_group::load::GroupLoadHooks;
use open_shen_world_group::spawn::{
    RemoveMode, SpawnSource, remove_member, spawn_member_with_values,
};
use tracing::warn;

/// Scene entity of a staged phase: no group monster but the wave's own is left standing.
#[derive(Component, Debug)]
pub(super) struct EchoStage {
    player: Entity,
    /// The waves still to come, the next one last.
    waiting: Vec<CharMasterWave>,
    alive: BTreeSet<(GroupId, ConfigId)>,
}

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        let mut hooks = world.resource_mut::<GroupLoadHooks>();
        hooks.created.push(on_group_created);
    });

    r.on_event(on_monster_died);
    r.on_event(on_settled);
}

/// On each arrival and phase change, from the phase's first wave.
///
/// A phase the pack lists no waves for keeps its groups' monsters and is never won.
pub(super) fn stage_phase(world: &mut World, player: Entity, scene: Entity) {
    world.entity_mut(scene).remove::<EchoStage>();
    let Some(mut waiting) = echo_waves(world, player) else {
        return;
    };

    waiting.reverse();
    let stage = EchoStage { player, waiting, alive: BTreeSet::new() };
    world.entity_mut(scene).insert(stage);

    clear_scene(world, scene);
    fight_next_wave(world, scene);
}

/// Spawns waves until one stands, and wins the phase past the last.
fn fight_next_wave(world: &mut World, scene: Entity) {
    while let Some(mut stage) = world.get_mut::<EchoStage>(scene) {
        let Some(wave) = stage.waiting.pop() else {
            win_phase(world, scene);
            return;
        };

        // Marked first, since a group loading for the spawn drops monsters it doesn't know.
        let members = wave.config_ids.iter();
        stage.alive = members.map(|config| (wave.group_id, *config)).collect();
        for config in &wave.config_ids {
            if !spawn(world, scene, wave.group_id, *config)
                && let Some(mut stage) = world.get_mut::<EchoStage>(scene)
            {
                stage.alive.remove(&(wave.group_id, *config));
            }
        }

        let standing = world.get::<EchoStage>(scene);
        if standing.is_some_and(|stage| !stage.alive.is_empty()) {
            return;
        }

        warn!("an echo wave of group {} spawned nothing", wave.group_id);
    }
}

fn spawn(world: &mut World, scene: Entity, group_id: GroupId, config: ConfigId) -> bool {
    let Some(group) = find_or_load_group(world, scene, group_id) else {
        warn!("the echo's scene has no group {group_id}");
        return false;
    };

    spawn_in(world, group, config)
}

fn spawn_in(world: &mut World, group: Entity, config: ConfigId) -> bool {
    let entry = world.get::<Group>(group).and_then(|held| {
        let mut monsters = held.script.monsters.iter();
        monsters.find(|script| script.config_id == config).cloned()
    });
    let Some(script) = entry else {
        warn!("an echo wave names monster {config}, which its group lacks");
        return false;
    };

    let source = SpawnSource::ScriptMonster {
        script: &script,
        born: MonsterBornType::NONE,
        level_route_id: 0,
    };
    match spawn_member_with_values(world, group, script.level, source, &BTreeMap::new()) {
        Ok(_) => true,
        Err(error) => {
            warn!("echo monster {config}: {error}");
            false
        }
    }
}

/// A group loading behind the stage keeps only the wave's own, a reload standing them up again.
fn on_group_created(world: &mut World, group: Entity) {
    let Some(key) = world.get::<Group>(group).map(|held| held.key) else {
        return;
    };
    let Some(stage) = world.get::<EchoStage>(key.scene) else {
        return;
    };

    let again: Vec<ConfigId> = stage
        .alive
        .iter()
        .filter(|(group_id, _)| *group_id == key.group)
        .map(|(_, config)| *config)
        .collect();
    clear_group(world, group);
    for config in again {
        spawn_in(world, group, config);
    }
}

fn clear_scene(world: &mut World, scene: Entity) {
    let mut groups = world.query::<(Entity, &Group)>();
    let loaded: Vec<Entity> = groups
        .iter(world)
        .filter(|(_, group)| group.key.scene == scene)
        .map(|(entity, _)| entity)
        .collect();
    for group in loaded {
        clear_group(world, group);
    }
}

fn clear_group(world: &mut World, group: Entity) {
    let Some(members) = world.get::<GroupMembers>(group) else {
        return;
    };

    let monsters: Vec<Entity> = members
        .of_kind(MemberKind::Monster)
        .map(|(_, member)| member)
        .collect();
    for monster in monsters {
        remove_member(world, monster, RemoveMode::Silent);
    }
}

fn on_monster_died(world: &mut World, event: &MonsterDied) {
    let Some(mut stage) = world.get_mut::<EchoStage>(event.scene) else {
        return;
    };

    let member = (event.group_id, event.config_id);
    if stage.alive.remove(&member) && stage.alive.is_empty() {
        fight_next_wave(world, event.scene);
    }
}

/// A phase with another behind it waits for the client's banner instead of settling.
fn win_phase(world: &mut World, scene: Entity) {
    let Some(stage) = world.entity_mut(scene).take::<EchoStage>() else {
        return;
    };
    if clear_echo_phase(world, stage.player) {
        return;
    }

    let running = world.get::<DungeonScene>(scene).is_some_and(|instance| {
        matches!(
            instance.phase,
            DungeonPhase::Created | DungeonPhase::Running
        )
    });
    if running {
        settle(world, scene, DungeonOutcome::Success);
    }
}

fn on_settled(world: &mut World, event: &DungeonSettled) {
    if let Ok(mut scene) = world.get_entity_mut(event.scene) {
        scene.remove::<EchoStage>();
    }
}
