//! A Theater act's monsters, wave by wave from its act row, and its win after the last wave.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_feature_role_combat::{ActWaves, NextWave, act_under_way, act_waves};
use open_shen_lua::MonsterScript;
use open_shen_proto::game::MonsterBornType;
use open_shen_resources::RoleCombatActMonster;
use open_shen_types::{ConfigId, GroupId};
use open_shen_world_dungeon::{DungeonOutcome, DungeonPhase, DungeonScene, DungeonSettled, settle};
use open_shen_world_gadget::MonsterDied;
use open_shen_world_group::find_or_load_group;
use open_shen_world_group::group::{FromGroup, Group, GroupLife, GroupMembers, MemberKind};
use open_shen_world_group::load::GroupLoadHooks;
use open_shen_world_group::spawn::{
    RemoveMode, SpawnSource, remove_member, spawn_member_with_values,
};
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::info::InfoHooks;
use tracing::warn;

/// Scene entity of an act fought from its row's waves: its groups' own monsters never stay.
#[derive(Component, Debug)]
pub(super) struct ActStage {
    pub(super) player: Entity,
    /// Counts the waves that fought, so a monster of an earlier one is told apart.
    pub(super) wave: u32,
    pub(super) waves: ActWaves,
}

/// On a monster a wave spawned, with that wave's count.
#[derive(Component, Clone, Copy, Debug)]
pub(super) struct WaveMonster(pub(super) u32);

/// Queued behind the `MonsterDied` of a death, so only a monster gone without one counts.
#[derive(Clone, Copy, Debug)]
struct WaveMonsterLeft {
    scene: Entity,
    wave: u32,
    group_id: GroupId,
    config_id: ConfigId,
}

impl Event for WaveMonsterLeft {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gone {
    Died,
    Left,
}

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world
            .resource_mut::<GroupLoadHooks>()
            .created
            .push(on_group_created);
        world.resource_mut::<InfoHooks>().leaving.push(on_leaving);
    });

    r.on_event(on_monster_died);
    r.on_event(on_wave_monster_left);
    r.on_event(on_settled);
}

/// On arriving with the fight under way.
///
/// A rejoin keeps the act's stage until a reset.
pub(super) fn stage_act(world: &mut World, player: Entity, scene: Entity) {
    let rejoin = !reset_unarrived(world, scene)
        && world
            .get::<ActStage>(scene)
            .is_some_and(|stage| stage.player == player);
    if rejoin {
        return;
    }

    world.entity_mut(scene).remove::<ActStage>();

    let Some(waves) = act_waves(world, player) else {
        return;
    };

    let mut stage = ActStage { player, wave: 0, waves };
    if fight_next_wave(world, scene, &mut stage) == NextWave::AllCleared {
        warn!("no Theater act wave spawned anything, so the act stays unstaged");
        return;
    }

    world.entity_mut(scene).insert(stage);
    clear_scene_monsters(world, scene);
}

/// True from a reset until its arrival ends, so over its group reloads and joining hooks.
fn reset_unarrived(world: &World, scene: Entity) -> bool {
    world
        .get::<DungeonScene>(scene)
        .is_some_and(|instance| instance.reset_ban)
}

fn fight_next_wave(world: &mut World, scene: Entity, stage: &mut ActStage) -> NextWave {
    let wave = stage.wave + 1;
    let next = stage
        .waves
        .next_wave(|monster| spawn(world, scene, monster, wave));
    if next == NextWave::Fighting {
        stage.wave = wave;
    }

    next
}

/// A group loading while the act is staged: a reload gets back the wave's monsters it held.
fn on_group_created(world: &mut World, group: Entity) {
    let Some(held) = world.get::<Group>(group) else {
        return;
    };

    let (scene, group_id) = (held.key.scene, held.key.group);
    if reset_unarrived(world, scene) {
        return;
    }

    let Some(stage) = world.get::<ActStage>(scene) else {
        return;
    };

    let (wave, again) = (stage.wave, stage.waves.alive_in(group_id));
    clear_monsters(world, group);
    for monster in &again {
        spawn_in(world, group, monster, wave);
    }
}

fn clear_scene_monsters(world: &mut World, scene: Entity) {
    let loaded: Vec<Entity> = world
        .query::<(Entity, &Group)>()
        .iter(world)
        .filter(|(_, group)| group.key.scene == scene)
        .map(|(entity, _)| entity)
        .collect();

    for group in loaded {
        clear_monsters(world, group);
    }
}

/// The group's own monsters.
///
/// Those a wave spawned stay.
fn clear_monsters(world: &mut World, group: Entity) {
    let monsters: Vec<Entity> = world
        .get::<GroupMembers>(group)
        .map(|members| {
            members
                .of_kind(MemberKind::Monster)
                .map(|(_, member)| member)
                .filter(|member| world.get::<WaveMonster>(*member).is_none())
                .collect()
        })
        .unwrap_or_default();

    for monster in monsters {
        remove_member(world, monster, RemoveMode::Silent);
    }
}

fn spawn(world: &mut World, scene: Entity, monster: &RoleCombatActMonster, wave: u32) -> bool {
    let Some(group) = find_or_load_group(world, scene, monster.group_id) else {
        warn!("the Theater act scene has no group {}", monster.group_id);
        return false;
    };

    spawn_in(world, group, monster, wave)
}

/// The group's own entry for the spot, with the row's monster, level and affixes.
fn spawn_in(world: &mut World, group: Entity, monster: &RoleCombatActMonster, wave: u32) -> bool {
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
        Ok(spawned) => {
            world.entity_mut(spawned).insert(WaveMonster(wave));
            true
        }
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

/// A wave monster's group unloading keeps it in the wave, for the reload to bring it back.
fn on_leaving(world: &mut World, entity: Entity) {
    let (Some(&WaveMonster(wave)), Some(from), Some(in_scene)) = (
        world.get::<WaveMonster>(entity),
        world.get::<FromGroup>(entity),
        world.get::<InScene>(entity),
    ) else {
        return;
    };

    let unloading = world
        .get::<Group>(from.group)
        .is_some_and(|group| group.life == GroupLife::Unloading);
    if unloading {
        return;
    }

    let left = WaveMonsterLeft {
        scene: in_scene.scene,
        wave,
        group_id: from.group_id,
        config_id: from.config_id,
    };
    emit(world, left);
}

fn on_monster_died(world: &mut World, event: &MonsterDied) {
    let Some(mut stage) = world.get_mut::<ActStage>(event.scene) else {
        return;
    };
    if stage.waves.gone(event.group_id, event.config_id) {
        after_wave(world, event.scene, Gone::Died);
    }
}

fn on_wave_monster_left(world: &mut World, event: &WaveMonsterLeft) {
    let Some(mut stage) = world.get_mut::<ActStage>(event.scene) else {
        return;
    };
    if stage.wave == event.wave && stage.waves.gone(event.group_id, event.config_id) {
        after_wave(world, event.scene, Gone::Left);
    }
}

/// Only a death can win the act.
///
/// A last wave that left without one leaves it unsettled.
fn after_wave(world: &mut World, scene: Entity, last: Gone) {
    let Some(mut stage) = world.entity_mut(scene).take::<ActStage>() else {
        return;
    };
    if fight_next_wave(world, scene, &mut stage) == NextWave::Fighting {
        world.entity_mut(scene).insert(stage);
        clear_scene_monsters(world, scene);
        return;
    }

    match last {
        Gone::Died => win(world, scene, stage.player),
        Gone::Left => warn!("the Theater act's last wave left without dying, so it is not won"),
    }
}

/// As `rolecombat win`: only a fight still under way in a dungeon not settled yet.
fn win(world: &mut World, scene: Entity, player: Entity) {
    let running = world.get::<DungeonScene>(scene).is_some_and(|instance| {
        matches!(
            instance.phase,
            DungeonPhase::Created | DungeonPhase::Running
        )
    });
    if running && act_under_way(world, player) {
        settle(world, scene, DungeonOutcome::Success);
    }
}

fn on_settled(world: &mut World, event: &DungeonSettled) {
    if let Ok(mut scene) = world.get_entity_mut(event.scene) {
        scene.remove::<ActStage>();
    }
}
