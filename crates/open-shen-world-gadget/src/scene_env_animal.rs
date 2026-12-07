//! Official `SceneEnvAnimalComp`: butterflies, crabs and the like spawned around each avatar.

use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{GadgetBornType, MonsterBornType};
use open_shen_resources::{
    AnimalEntity, ConstValues, EnvAnimalWeight, MonsterTables, ResourcePack, ZONE_ANIMAL,
};
use open_shen_types::{GadgetId, MonsterId, SceneId, Uid, Vec2, Vec3};
use open_shen_world_scene::area::CurrentArea;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::{Transform, despawn_entities};
use open_shen_world_scene::events::WeatherChanged;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::SceneRoot;
use open_shen_world_scene::team::current_avatar;
use open_shen_world_scene::time::{MINUTES_PER_DAY, game_minutes};
use open_shen_world_scene::weather::{
    self, ClimateType, ForcedClimates, PlayerWeather, WeatherCells,
};
use open_shen_world_scene::world::WorldState;
use tracing::{debug, warn};

use crate::SpawnError;
use crate::ability::MEET;
use crate::client::in_bounds;
use crate::env_animal::{ESCAPE, EnvAnimal, FIREWORM, far_away_due};
use crate::env_zones::with_scene_zones;
use crate::gadget::{
    DIE, Gadget, GadgetSpawn, Interactable, MISS, notify_dead, record_left, spawn_gadget_as,
};
use crate::monster::{Monster, MonsterSpawn, leaving_with, spawn_monster_as};

const REFRESH: &str = "CONST_VALUE_ENV_ANIMAL_REFRESH";
const GROUP: &str = "CONST_VALUE_ENV_ANIMAL_GROUP";

#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpawnRules {
    pub interval_s: u32,
    pub min_radius_m: u32,
    pub max_radius_m: u32,
    /// `REFRESH` slot 2, the monsters' far-away time.
    pub far_after_s: u32,
    pub max_in_scene: u32,
    pub group_distance_m: u32,
    pub group_max: u32,
}

impl SpawnRules {
    /// `REFRESH`: interval, max radius, far-away time, min radius, cap; `GROUP`: distance, cap.
    pub fn from_const_values(values: &ConstValues) -> Option<Self> {
        let refresh = |slot| values.u32_at(REFRESH, slot);
        let group = |slot| values.u32_at(GROUP, slot);
        let rules = Self {
            interval_s: refresh(0)?,
            max_radius_m: refresh(1)?,
            far_after_s: refresh(2)?,
            min_radius_m: refresh(3)?,
            max_in_scene: refresh(4)?,
            group_distance_m: group(0)?,
            group_max: group(1)?,
        };
        // Official `checkEnvAnimalConfig` refuses these at load, plus a fireworm escape row unchecked here.
        let valid = rules.interval_s > 4
            && rules.far_after_s != 0
            && rules.max_radius_m > rules.min_radius_m
            && rules.max_in_scene <= 200;
        valid.then_some(rules)
    }
}

/// Reads the rules and starts the pass; a pack without them spawns no env animals.
pub(crate) fn start(world: &mut World) {
    let data = world.resource::<GameData>().0.clone();
    let Some(rules) = SpawnRules::from_const_values(&data.item().const_values) else {
        debug!("no readable {REFRESH} and {GROUP}, so no scene env animals spawn");
        return;
    };
    world.insert_resource(rules);
    let every = Duration::from_secs(u64::from(rules.interval_s));
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: every,
        repeat: Repeat::Every(every),
        owner: world.resource::<WorldState>().root,
        callback: refresh,
        payload: 0,
    };
    if let Err(error) = schedule(world, spec) {
        warn!("scene env animal pass not scheduled, none spawn: {error}");
    }
}

/// Official `refreshEnvAnimal` over every big world scene with someone in it.
fn refresh(world: &mut World, _: Fired) {
    let Some(rules) = world.get_resource::<SpawnRules>().copied() else {
        return;
    };
    let mut roots = world.query::<(Entity, &SceneRoot)>();
    let mut scenes: Vec<(SceneId, Entity)> = roots
        .iter(world)
        .filter(|(_, root)| root.kind == SceneKind::BigWorld)
        .map(|(scene, root)| (root.id, scene))
        .collect();
    // Each scene draws from the one world RNG, so the draws follow this order.
    scenes.sort_unstable();
    for (_, scene) in scenes {
        refresh_scene(world, &rules, scene);
    }
}

fn refresh_scene(world: &mut World, rules: &SpawnRules, scene: Entity) {
    if world
        .get::<SceneEnvAnimals>(scene)
        .is_some_and(|held| held.disabled)
    {
        return;
    }

    let players = players_in(world, scene);
    if players.is_empty() {
        return;
    }
    let avatars: Vec<Vec3> = players.iter().map(|(_, pos)| *pos).collect();
    let now_s = world.resource::<WallClock>().now().as_secs();
    let max_radius = rules.max_radius_m as f32;
    let tracked = world
        .get::<SceneEnvAnimals>(scene)
        .map(|held| held.animals.clone())
        .unwrap_or_default();

    let mut animals = Vec::with_capacity(tracked.len());
    let mut positions = Vec::with_capacity(tracked.len());
    for mut animal in tracked {
        let Some(pos) = world.get::<Transform>(animal.entity).map(|at| at.pos) else {
            continue;
        };
        if world.get::<Monster>(animal.entity).is_some() {
            let far = !avatars
                .iter()
                .any(|avatar| avatar.distance(pos) < max_radius);
            if far_away_due(&mut animal.far_away_since_s, now_s, far, rules.far_after_s) {
                notify_dead(world, animal.entity);
                let leaving = leaving_with(world, animal.entity);
                despawn_entities(world, &leaving, DIE);
                continue;
            }
        }
        animals.push(animal);
        positions.push(pos);
    }
    match world.get_mut::<SceneEnvAnimals>(scene) {
        Some(mut held) => held.animals = animals,
        None => {
            let held = SceneEnvAnimals {
                animals,
                ..SceneEnvAnimals::default()
            };
            world.entity_mut(scene).insert(held);
        }
    }
    if positions.len() > rules.max_in_scene as usize {
        debug!(
            "{scene} holds {} env animals, over the cap",
            positions.len()
        );
        return;
    }

    let groups = group_avatars(&avatars, rules.group_distance_m as f32);
    let counts = count_by_group(&positions, &groups, &avatars, max_radius);
    for (group, count) in groups.iter().zip(counts) {
        if count >= rules.group_max {
            continue;
        }
        let pick = world.resource_mut::<WorldRng>().below(group.len() as u32) as usize;
        let (player, at) = players[group[pick]];
        spawn_near(world, rules, scene, player, at);
    }
}

/// Every player in `scene` with a current avatar, by uid, and that avatar's position.
fn players_in(world: &mut World, scene: Entity) -> Vec<(Entity, Vec3)> {
    let mut presences = world.query::<(Entity, &ScenePresence, &PlayerUid)>();
    let mut players: Vec<(Uid, Entity)> = presences
        .iter(world)
        .filter(|(_, presence, _)| presence.scene == scene)
        .map(|(player, _, uid)| (uid.0, player))
        .collect();
    players.sort();
    players
        .into_iter()
        .filter_map(|(_, player)| {
            let avatar = current_avatar(world, player)?;
            Some((player, world.get::<Transform>(avatar)?.pos))
        })
        .collect()
}

/// Spawns one env animal on a random ring around `at`, if the zone there has room.
fn spawn_near(world: &mut World, rules: &SpawnRules, scene: Entity, player: Entity, at: Vec3) {
    let Some((scene_id, owner)) = world
        .get::<SceneRoot>(scene)
        .map(|root| (root.id, root.owner))
    else {
        return;
    };

    let pos = roll_ring_point(world, rules, at);
    if !in_bounds(world, scene_id, pos) {
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    let Some((index, zone)) = animal_zone(world, &data, player, scene_id, pos) else {
        return;
    };

    let slot = ZoneSlot {
        scene,
        scene_id,
        index,
    };
    if !admit_to_zone(world, slot, zone) {
        return;
    }

    let Some(animal) = draw(world, &data, owner, &zone.env_type) else {
        return;
    };

    match spawn_drawn(world, scene, animal, pos) {
        Ok(entity) => record_spawn(world, slot, animal, entity),
        Err(error) => debug!("env animal {animal:?} in zone {index} of scene {scene_id}: {error}"),
    }
}

#[derive(Clone, Copy)]
struct ZoneSlot {
    scene: Entity,
    scene_id: SceneId,
    index: usize,
}

fn roll_ring_point(world: &mut World, rules: &SpawnRules, at: Vec3) -> Vec3 {
    let mut rng = world.resource_mut::<WorldRng>();
    let radius_m = rng.range(rules.min_radius_m..=rules.max_radius_m);
    let unit = (rng.next_u32() >> 8) as f32 / (1u32 << 24) as f32;
    ring_point(at, radius_m, unit * 360.0)
}

fn animal_zone<'a>(
    world: &World,
    data: &'a ResourcePack,
    player: Entity,
    scene_id: SceneId,
    pos: Vec3,
) -> Option<(usize, &'a open_shen_resources::EnvironmentZone)> {
    let area = world
        .get::<CurrentArea>(player)
        .map_or(0, |area| area.level1.0);
    let zones = data.scene().environment_zones.get(&scene_id)?;
    let index = zones.position(area, pos, ZONE_ANIMAL)?;

    Some((index, &zones.zones[index]))
}

fn admit_to_zone(
    world: &mut World,
    slot: ZoneSlot,
    zone: &open_shen_resources::EnvironmentZone,
) -> bool {
    let ZoneSlot { scene, scene_id, index } = slot;

    let now_s = world.resource::<WallClock>().now().as_secs();
    let admitted = with_scene_zones(world, scene, |counts| {
        let count = counts.entry(index).or_default();
        let admitted = count.admit(now_s, zone.refresh_time_s, zone.animal_max_num);
        (admitted, *count)
    });

    let Some((admitted, count)) = admitted else {
        return false;
    };

    debug!(
        "env animal zone {index} of scene {scene_id} holds {} of {} since {}s, admitted {admitted}",
        count.animals, zone.animal_max_num, count.last_refresh_s
    );

    admitted
}

/// An empty draw spawns nothing but still counts against the zone's cap.
fn spawn_drawn(
    world: &mut World,
    scene: Entity,
    animal: Option<(AnimalEntity, u32)>,
    pos: Vec3,
) -> Result<Option<Entity>, SpawnError> {
    match animal {
        Some(animal) => spawn_animal(world, scene, animal, pos),
        None => Ok(None),
    }
}

fn record_spawn(
    world: &mut World,
    slot: ZoneSlot,
    animal: Option<(AnimalEntity, u32)>,
    entity: Option<Entity>,
) {
    let ZoneSlot { scene, scene_id, index } = slot;

    let counted = with_scene_zones(world, scene, |counts| {
        let count = counts.entry(index).or_default();
        count.animals += 1;
        count.animals
    });

    debug!("env animal zone {index} of scene {scene_id} drew {animal:?}, now holds {counted:?}");

    if let Some(entity) = entity {
        track(world, scene, entity);
    }
    if let (Some(gadget), Some((AnimalEntity::Gadget, _))) = (entity, animal) {
        world.entity_mut(gadget).insert(EnvAnimalZone(index));
    }
}

/// Official `createAnimal`'s entity, level 1 with no script, appearing with `VISION_MEET`.
fn spawn_animal(
    world: &mut World,
    scene: Entity,
    (kind, id): (AnimalEntity, u32),
    pos: Vec3,
) -> Result<Option<Entity>, SpawnError> {
    match kind {
        AnimalEntity::Gadget => {
            let spawn = GadgetSpawn {
                entity: None,
                scene,
                gadget_id: GadgetId(id),
                pos,
                rot: Vec3::ZERO,
                born: GadgetBornType::NONE,
                state: 0,
                interact: Interactable::Enabled,
                owner: None,
                script: None,
                level: 1,
            };
            spawn_gadget_as(world, spawn, MEET).map(Some)
        }
        AnimalEntity::Monster => {
            let spawn = MonsterSpawn {
                entity: None,
                scene,
                monster_id: MonsterId(id),
                pos,
                rot: Vec3::ZERO,
                level: 1,
                born: MonsterBornType::DEFAULT,
                script: None,
                affixes: &[],
                is_elite: false,
            };
            spawn_monster_as(world, spawn, MEET, None).map(Some)
        }
        AnimalEntity::Unknown => Ok(None),
    }
}

/// Joins official `env_animal_map_`, so the pass, the clear and a weather change see it.
fn track(world: &mut World, scene: Entity, entity: Entity) {
    let tracked = Tracked {
        entity,
        far_away_since_s: 0,
    };
    match world.get_mut::<SceneEnvAnimals>(scene) {
        Some(mut held) => held.animals.push(tracked),
        None => {
            let held = SceneEnvAnimals {
                animals: vec![tracked],
                ..SceneEnvAnimals::default()
            };
            world.entity_mut(scene).insert(held);
        }
    }
}

/// Official `fireWormEscapeBlink`: a fresh fireworm at `pos`, met, carrying the blink count.
pub(crate) fn fireworm_blink(world: &mut World, scene: Entity, pos: Vec3, blinks: u32) {
    let spawn = GadgetSpawn {
        entity: None,
        scene,
        gadget_id: FIREWORM,
        pos,
        rot: Vec3::ZERO,
        born: GadgetBornType::NONE,
        state: 0,
        interact: Interactable::Enabled,
        owner: None,
        script: None,
        level: 1,
    };
    let fireworm = match spawn_gadget_as(world, spawn, MEET) {
        Ok(fireworm) => fireworm,
        Err(error) => {
            debug!("fireworm blink {blinks} in {scene}: {error}");
            return;
        }
    };

    if let Some(mut animal) = world.get_mut::<EnvAnimal>(fireworm) {
        animal.blinks = blinks;
    }
    track(world, scene, fireworm);
}

/// World-scene's forecast refresh moved a big world area's climate.
pub(crate) fn on_weather_changed(world: &mut World, event: &WeatherChanged) {
    on_weather_change(world, event.scene);
}

/// Official `onWeatherChange`: each tracked gadget the climate at its spot now excludes escapes.
pub fn on_weather_change(world: &mut World, scene: Entity) {
    let Some(scene_id) = world.get::<SceneRoot>(scene).map(|root| root.id) else {
        return;
    };
    escape_excluded(world, scene, |world, pos| {
        climate_here(world, scene_id, pos)
    });
}

/// Official `findWeatherByPosition` in the scene's Normal cell; off the mesh is no climate.
fn climate_here(world: &World, scene: SceneId, pos: Vec3) -> ClimateType {
    let cell_of = world
        .get_resource::<WeatherCells>()
        .and_then(|cells| cells.0);
    let Some(cell) = cell_of.and_then(|cell_of| cell_of(world, scene, Vec2::new(pos.x, pos.z)))
    else {
        return ClimateType::NONE;
    };

    let tables = world.resource::<GameData>().0.scene();
    let areas = weather::scene_weather_areas(world, scene);
    let forced = world.get_resource::<ForcedClimates>();

    weather::climate_at(tables, scene, pos, cell, &areas, forced)
}

fn escape_excluded(
    world: &mut World,
    scene: Entity,
    climate_at: impl Fn(&World, Vec3) -> ClimateType,
) {
    let Some(held) = world.get::<SceneEnvAnimals>(scene) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let tables = data.monster();

    let mut escaping = Vec::new();
    for animal in &held.animals {
        let (Some(gadget), Some(transform)) = (
            world.get::<Gadget>(animal.entity),
            world.get::<Transform>(animal.entity),
        ) else {
            continue;
        };
        let (id, climate) = (gadget.gadget_id.0, climate_at(world, transform.pos));
        if weather_excludes(tables, AnimalEntity::Gadget, id, climate) {
            escaping.push(animal.entity);
        }
    }

    for gadget in escaping {
        record_left(world, gadget);
        despawn_entities(world, &[gadget], ESCAPE);
    }
}

/// Official `randomAnimalIdAndType` at the scene owner's hour and climate; `None` without a row.
fn draw(
    world: &mut World,
    data: &ResourcePack,
    owner: Uid,
    env_type: &str,
) -> Option<Option<(AnimalEntity, u32)>> {
    let row = data
        .monster()
        .env_animal_weights
        .iter()
        .find(|row| row.env_type == env_type)?;
    let minute = game_minutes(world) % u64::from(MINUTES_PER_DAY);
    let hour = u32::try_from(minute / 60).expect("an hour of the day fits u32");
    let climate = world
        .resource::<PlayerIndex>()
        .get(owner)
        .and_then(|player| world.get::<PlayerWeather>(player))
        .map_or(ClimateType::NONE, |weather| weather.climate);
    let excluded = |row: &EnvAnimalWeight| {
        weather_excludes(data.monster(), row.entity_type, row.animal_id, climate)
    };
    let picks = candidates(&row.weights, hour, excluded);
    Some(
        world
            .resource_mut::<WorldRng>()
            .pick_weighted(&picks)
            .copied(),
    )
}

/// Official `SwitchSceneEnvAnimal`: 2 enables the spawner, 1 stops it, 0 also clears it.
pub fn switch_scene_env_animals(world: &mut World, scene: Entity, kind: u32) {
    enable_scene_env_animals(world, scene, kind == 2);
    if kind == 0 {
        clear_scene_env_animals(world, scene);
    }
}

/// Official `setIsEnableRefreshEnvAnimal`: a disabled scene skips its whole pass.
fn enable_scene_env_animals(world: &mut World, scene: Entity, enabled: bool) {
    match world.get_mut::<SceneEnvAnimals>(scene) {
        Some(mut held) => held.disabled = !enabled,
        None => {
            let held = SceneEnvAnimals {
                disabled: !enabled,
                ..SceneEnvAnimals::default()
            };
            world.entity_mut(scene).insert(held);
        }
    }
}

/// Official `clearEnvAnimals`: every tracked animal leaves with `VISION_MISS`; zone counts stay.
fn clear_scene_env_animals(world: &mut World, scene: Entity) {
    let Some(mut held) = world.get_mut::<SceneEnvAnimals>(scene) else {
        return;
    };
    let tracked = std::mem::take(&mut held.animals);

    let mut leaving = Vec::new();
    for animal in tracked {
        if world.get_entity(animal.entity).is_err() {
            continue;
        }
        if world.get::<Monster>(animal.entity).is_some() {
            leaving.extend(leaving_with(world, animal.entity));
        } else {
            leaving.push(animal.entity);
        }
    }
    despawn_entities(world, &leaving, MISS);
}

/// On the scene root: official `env_animal_map_`; runtime only, the zone counts are the owner's.
#[derive(Component, Default, Debug)]
pub struct SceneEnvAnimals {
    animals: Vec<Tracked>,
    disabled: bool,
}

/// On a scene-spawned gadget: the file index of the zone it took a slot of.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct EnvAnimalZone(usize);

/// A timed-out gadget's slot back to its zone in `scene`; nothing for a group gadget.
pub(crate) fn release_zone(world: &mut World, gadget: Entity, scene: Entity) {
    let Some(EnvAnimalZone(index)) = world.get::<EnvAnimalZone>(gadget).copied() else {
        return;
    };
    with_scene_zones(world, scene, |counts| release(counts, index));
}

#[derive(Clone, Copy, Debug)]
struct Tracked {
    entity: Entity,
    far_away_since_s: u64,
}

/// Unix seconds, 0 for never refreshed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ZoneCount {
    pub(crate) last_refresh_s: u64,
    pub(crate) animals: u32,
}

impl ZoneCount {
    /// Official `randomAnimal`'s zone check; the caller counts what it then draws.
    fn admit(&mut self, now_s: u64, refresh_time_s: u32, max: u32) -> bool {
        let due = refresh_time_s != 0 && now_s > self.last_refresh_s + u64::from(refresh_time_s);
        if self.last_refresh_s == 0 || due {
            *self = Self {
                last_refresh_s: now_s,
                animals: 0,
            };
        }
        max == 0 || self.animals < max
    }
}

/// Official `onEnvAnimalTimeout`, which a gadget skips at index 0, its unset zone index.
fn release(zones: &mut BTreeMap<usize, ZoneCount>, index: usize) {
    if index == 0 {
        return;
    }
    if let Some(count) = zones.get_mut(&index) {
        count.animals = count.animals.saturating_sub(1);
    }
}

/// Indices into `avatars`, grouped as official `refreshEnvAnimal`'s player lambda.
fn group_avatars(avatars: &[Vec3], distance_m: f32) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (index, avatar) in avatars.iter().enumerate() {
        let near = groups.iter_mut().find(|group| {
            group
                .iter()
                .any(|&other| avatars[other].distance(*avatar) < distance_m)
        });
        match near {
            Some(group) => group.push(index),
            None => groups.push(vec![index]),
        }
    }
    groups
}

/// Per group, animals strictly within `radius_m` of its avatars; one counts for every such group.
fn count_by_group(
    animals: &[Vec3],
    groups: &[Vec<usize>],
    avatars: &[Vec3],
    radius_m: f32,
) -> Vec<u32> {
    groups
        .iter()
        .map(|group| {
            let near = |animal: &&Vec3| {
                group
                    .iter()
                    .any(|&avatar| avatars[avatar].distance(**animal) < radius_m)
            };
            animals.iter().filter(near).count() as u32
        })
        .collect()
}

/// Official `randomAnimalIdAndType`'s candidates with their weights.
fn candidates(
    weights: &[EnvAnimalWeight],
    hour: u32,
    excluded: impl Fn(&EnvAnimalWeight) -> bool,
) -> Vec<((AnimalEntity, u32), u32)> {
    weights
        .iter()
        .filter(|row| row.weight != 0 && !excluded(row))
        .filter(|row| {
            row.alive_hours.is_empty()
                || row
                    .alive_hours
                    .iter()
                    .any(|(&from, &to)| (from..to).contains(&hour))
        })
        .map(|row| ((row.entity_type, row.animal_id), row.weight))
        .collect()
}

/// `angle` in radians, height kept; official's spawn passes a degree-ranged angle unconverted.
pub(crate) fn ring_point(center: Vec3, radius_m: u32, angle: f32) -> Vec3 {
    let radius = radius_m as f32;
    Vec3::new(
        center.x + radius * angle.cos(),
        center.y,
        center.z + radius * angle.sin(),
    )
}

/// Official `checkEnvAnimalWeather`'s refusal: the monster or gather row of `id` excludes it.
fn weather_excludes(
    tables: &MonsterTables,
    entity: AnimalEntity,
    id: u32,
    climate: ClimateType,
) -> bool {
    let monster = tables.monsters.get(MonsterId(id));
    let gather = tables.env_animal_gathers.get((entity, id));
    monster.is_some_and(|row| excludes(&row.exclude_weathers, climate))
        || gather.is_some_and(|row| excludes(&row.exclude_weathers, climate))
}

/// `excludeWeathers` names `climate`; 7.2 writes them in Chinese.
fn excludes(names: &str, climate: ClimateType) -> bool {
    names.split(',').any(|name| {
        let name = match name {
            "雨" => "CLIMATE_RAIN",
            "雷雨" => "CLIMATE_THUNDERSTORM",
            "雪" => "CLIMATE_SNOW",
            other => other,
        };
        ClimateType::from_name(name) == Some(climate)
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_proto::game::{SceneEntityAppearNotify, SceneEntityDisappearNotify, VisionType};
    use open_shen_resources::ConstValueRow;

    use super::*;
    use crate::env_zones::EnvAnimalZones;
    use crate::gadget::spawn_gadget;
    use crate::monster::spawn_monster;
    use crate::testing::{BIG_WORLD, BUTTERFLY, FIREFLY, Harness, LIZARD, OWNER, pack};

    const RAIN: ClimateType = ClimateType(3);
    const THUNDERSTORM: ClimateType = ClimateType(4);
    const SNOW: ClimateType = ClimateType(5);
    const SUNNY: ClimateType = ClimateType(1);

    fn const_values(rows: &[(&str, &[&str])]) -> ConstValues {
        let rows = rows
            .iter()
            .map(|(name, slots)| ConstValueRow {
                name: (*name).to_owned(),
                value: slots.iter().map(|slot| (*slot).to_owned()).collect(),
            })
            .collect();
        ConstValues::from_rows("ConstValueExcelConfigData.json", rows).unwrap()
    }

    #[test]
    fn the_rules_read_the_refresh_and_group_slots() {
        let values = const_values(&[
            (REFRESH, &["6", "40", "5", "4", "200", ""]),
            (GROUP, &["50", "7", "", "", "", ""]),
        ]);
        let expected = SpawnRules {
            interval_s: 6,
            min_radius_m: 4,
            max_radius_m: 40,
            far_after_s: 5,
            max_in_scene: 200,
            group_distance_m: 50,
            group_max: 7,
        };

        assert_eq!(SpawnRules::from_const_values(&values), Some(expected));
    }

    #[test]
    fn rules_missing_a_slot_or_a_row_run_no_spawner() {
        let short = const_values(&[(REFRESH, &["6", "40", "5", "5"]), (GROUP, &["50", "6"])]);
        assert_eq!(SpawnRules::from_const_values(&short), None);
        let no_group = const_values(&[(REFRESH, &["6", "40", "5", "5", "200"])]);
        assert_eq!(SpawnRules::from_const_values(&no_group), None);
        let inverted = const_values(&[
            (REFRESH, &["6", "4", "5", "5", "200"]),
            (GROUP, &["50", "6"]),
        ]);
        assert_eq!(SpawnRules::from_const_values(&inverted), None);
        let never = const_values(&[
            (REFRESH, &["0", "40", "5", "5", "200"]),
            (GROUP, &["50", "6"]),
        ]);
        assert_eq!(SpawnRules::from_const_values(&never), None);
    }

    #[test]
    fn rules_official_refuses_at_load_run_no_spawner() {
        let rules = |refresh: &[&str]| {
            let values = const_values(&[(REFRESH, refresh), (GROUP, &["50", "6"])]);
            SpawnRules::from_const_values(&values)
        };

        assert!(rules(&["5", "6", "1", "5", "200"]).is_some());
        assert_eq!(rules(&["4", "40", "5", "5", "200"]), None);
        assert_eq!(rules(&["6", "40", "0", "5", "200"]), None);
        assert_eq!(rules(&["6", "5", "5", "5", "200"]), None);
        assert_eq!(rules(&["6", "40", "5", "5", "201"]), None);
    }

    #[test]
    fn a_zone_never_refreshed_resets_and_admits_up_to_its_cap() {
        let mut zone = ZoneCount {
            last_refresh_s: 0,
            animals: 9,
        };
        assert!(zone.admit(1000, 600, 2));
        assert_eq!(zone.last_refresh_s, 1000);
        zone.animals = 2;
        assert!(!zone.admit(1600, 600, 2));
        assert!(zone.admit(1601, 600, 2));
        assert_eq!(
            zone,
            ZoneCount {
                last_refresh_s: 1601,
                animals: 0
            }
        );
    }

    #[test]
    fn a_zone_with_no_refresh_time_never_resets_and_no_cap_always_admits() {
        let mut zone = ZoneCount {
            last_refresh_s: 1000,
            animals: 3,
        };
        assert!(!zone.admit(1_000_000, 0, 3));
        assert!(zone.admit(1_000_000, 0, 0));
        assert_eq!(zone.animals, 3);
    }

    #[test]
    fn a_timed_out_animal_hands_back_one_slot_of_a_zone_past_the_first() {
        let held = |animals| ZoneCount {
            last_refresh_s: 1000,
            animals,
        };
        let mut zones = BTreeMap::from([(0, held(2)), (3, held(2)), (4, held(0))]);

        release(&mut zones, 3);
        release(&mut zones, 3);
        release(&mut zones, 3);
        release(&mut zones, 0);
        release(&mut zones, 4);
        release(&mut zones, 9);

        // Official's unset zone index is 0, so the file's first zone never gets one back.
        assert_eq!(zones[&0], held(2));
        assert_eq!(zones[&3], held(0));
        assert_eq!(zones[&4], held(0));
        assert!(!zones.contains_key(&9));
    }

    const RULES: SpawnRules = SpawnRules {
        interval_s: 6,
        min_radius_m: 5,
        max_radius_m: 40,
        far_after_s: 5,
        max_in_scene: 200,
        group_distance_m: 50,
        group_max: 6,
    };

    const ONE_IN_ZONE_3: ZoneCount = ZoneCount {
        last_refresh_s: 1,
        animals: 1,
    };

    /// A big world with the owner at 100 0 100, zone 3 holding one, and the scene tracking `animals`.
    fn tracking(harness: &mut Harness, animals: &[Entity]) -> Entity {
        let scene = harness.big_world();
        harness.enter(OWNER, scene, Vec3::new(100.0, 0.0, 100.0));
        let held = SceneEnvAnimals {
            animals: animals
                .iter()
                .map(|&entity| Tracked {
                    entity,
                    far_away_since_s: 1,
                })
                .collect(),
            ..SceneEnvAnimals::default()
        };
        harness.world.entity_mut(scene).insert(held);
        let counts = BTreeMap::from([(3, ONE_IN_ZONE_3)]);
        let zones = EnvAnimalZones(BTreeMap::from([(BIG_WORLD, counts)]));
        let owner = harness.player(OWNER);
        harness.world.entity_mut(owner).insert(zones);
        scene
    }

    fn owner_zones(harness: &Harness) -> BTreeMap<usize, ZoneCount> {
        let owner = harness.player(OWNER);
        let zones = harness.world.get::<EnvAnimalZones>(owner).unwrap();
        zones.0.get(&BIG_WORLD).cloned().unwrap_or_default()
    }

    fn gadget_at(harness: &mut Harness, scene: Entity, gadget_id: GadgetId, pos: Vec3) -> Entity {
        let spawn = GadgetSpawn {
            entity: None,
            scene,
            gadget_id,
            pos,
            rot: Vec3::ZERO,
            born: GadgetBornType::NONE,
            state: 0,
            interact: Interactable::Enabled,
            owner: None,
            script: None,
            level: 1,
        };
        spawn_gadget(&mut harness.world, spawn).unwrap()
    }

    fn lizard(harness: &mut Harness, scene: Entity) -> Entity {
        let spawn = MonsterSpawn {
            entity: None,
            scene,
            monster_id: LIZARD,
            pos: Vec3::new(900.0, 0.0, 900.0),
            rot: Vec3::ZERO,
            level: 1,
            born: MonsterBornType::DEFAULT,
            script: None,
            affixes: &[],
            is_elite: false,
        };
        spawn_monster(&mut harness.world, spawn).unwrap()
    }

    #[test]
    fn a_disabled_scene_runs_no_pass_until_enabled_again() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let animal = lizard(&mut harness, scene);
        tracking(&mut harness, &[animal]);

        enable_scene_env_animals(&mut harness.world, scene, false);
        refresh_scene(&mut harness.world, &RULES, scene);
        assert!(harness.world.get_entity(animal).is_ok());

        enable_scene_env_animals(&mut harness.world, scene, true);
        refresh_scene(&mut harness.world, &RULES, scene);
        assert!(harness.world.get_entity(animal).is_err());
    }

    #[test]
    fn switch_type_one_stops_the_pass_zero_clears_and_two_resumes() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let kept = lizard(&mut harness, scene);
        tracking(&mut harness, &[kept]);

        switch_scene_env_animals(&mut harness.world, scene, 1);
        refresh_scene(&mut harness.world, &RULES, scene);
        assert!(harness.world.get_entity(kept).is_ok());

        switch_scene_env_animals(&mut harness.world, scene, 0);
        harness.settle();
        assert!(harness.world.get_entity(kept).is_err());

        let timed_out = lizard(&mut harness, scene);
        harness
            .world
            .get_mut::<SceneEnvAnimals>(scene)
            .unwrap()
            .animals
            .push(Tracked {
                entity: timed_out,
                far_away_since_s: 1,
            });
        refresh_scene(&mut harness.world, &RULES, scene);
        assert!(harness.world.get_entity(timed_out).is_ok());

        switch_scene_env_animals(&mut harness.world, scene, 2);
        refresh_scene(&mut harness.world, &RULES, scene);
        assert!(harness.world.get_entity(timed_out).is_err());
    }

    #[test]
    fn clearing_sends_every_tracked_animal_off_with_a_miss_and_keeps_the_zone_counts() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let animal = lizard(&mut harness, scene);
        let butterfly = gadget_at(&mut harness, scene, BUTTERFLY, Vec3::new(110.0, 0.0, 100.0));
        tracking(&mut harness, &[animal, butterfly]);
        harness.sent::<SceneEntityDisappearNotify>();

        clear_scene_env_animals(&mut harness.world, scene);
        harness.settle();

        assert!(harness.world.get_entity(animal).is_err());
        assert!(harness.world.get_entity(butterfly).is_err());
        let gone = harness.sent::<SceneEntityDisappearNotify>();
        assert!(!gone.is_empty());
        assert!(
            gone.iter()
                .all(|(_, notify)| notify.disappear_type == VisionType::MISS)
        );
        let held = harness.world.get::<SceneEnvAnimals>(scene).unwrap();
        assert!(held.animals.is_empty());
        assert_eq!(owner_zones(&harness)[&3], ONE_IN_ZONE_3);
    }

    #[test]
    fn a_timed_out_gadget_hands_its_slot_back_to_the_owners_zone_count() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let butterfly = gadget_at(&mut harness, scene, BUTTERFLY, Vec3::new(110.0, 0.0, 100.0));
        tracking(&mut harness, &[butterfly]);
        harness.world.entity_mut(butterfly).insert(EnvAnimalZone(3));

        release_zone(&mut harness.world, butterfly, scene);

        assert_eq!(owner_zones(&harness)[&3].animals, 0);
    }

    #[test]
    fn a_weather_change_sends_off_each_tracked_gadget_the_climate_excludes() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let animal = lizard(&mut harness, scene);
        let butterfly = gadget_at(&mut harness, scene, BUTTERFLY, Vec3::new(110.0, 0.0, 100.0));
        let fireworm = gadget_at(&mut harness, scene, FIREFLY, Vec3::new(90.0, 0.0, 100.0));
        tracking(&mut harness, &[animal, butterfly, fireworm]);
        harness.sent::<SceneEntityDisappearNotify>();

        escape_excluded(&mut harness.world, scene, |_, _| SUNNY);
        harness.settle();
        assert!(harness.world.get_entity(butterfly).is_ok());

        escape_excluded(&mut harness.world, scene, |_, _| RAIN);
        harness.settle();

        assert!(harness.world.get_entity(butterfly).is_err());
        assert!(harness.world.get_entity(fireworm).is_ok());
        assert!(harness.world.get_entity(animal).is_ok());
        let gone = harness.sent::<SceneEntityDisappearNotify>();
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].1.disappear_type, VisionType::GATHER_ESCAPE);
        assert_eq!(owner_zones(&harness)[&3], ONE_IN_ZONE_3);
    }

    #[test]
    fn weather_excludes_reads_the_gather_and_the_monster_rows_of_the_id() {
        let pack = pack();
        let tables = pack.monster();

        assert!(weather_excludes(
            tables,
            AnimalEntity::Gadget,
            BUTTERFLY.0,
            RAIN
        ));
        assert!(weather_excludes(
            tables,
            AnimalEntity::Gadget,
            BUTTERFLY.0,
            THUNDERSTORM
        ));
        assert!(!weather_excludes(
            tables,
            AnimalEntity::Gadget,
            BUTTERFLY.0,
            SUNNY
        ));
        assert!(!weather_excludes(
            tables,
            AnimalEntity::Gadget,
            FIREFLY.0,
            RAIN
        ));
        assert!(!weather_excludes(
            tables,
            AnimalEntity::Monster,
            LIZARD.0,
            RAIN
        ));
    }

    #[test]
    fn a_blink_spawns_a_met_fireworm_carrying_the_count_and_tracked_without_a_zone() {
        let mut harness = Harness::new(&[]);
        let scene = tracking(&mut harness, &[]);
        harness.sent::<SceneEntityAppearNotify>();
        let at = Vec3::new(103.0, 0.0, 100.0);

        fireworm_blink(&mut harness.world, scene, at, 1);

        let mut gadgets = harness.world.query::<(Entity, &Gadget, &Transform)>();
        let [(blinked, pos)] = gadgets
            .iter(&harness.world)
            .filter(|(_, gadget, _)| gadget.gadget_id == FIREWORM)
            .map(|(entity, _, transform)| (entity, transform.pos))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one fireworm");
        };
        assert_eq!(pos, at);
        assert_eq!(harness.world.get::<EnvAnimal>(blinked).unwrap().blinks, 1);
        assert!(harness.world.get::<EnvAnimalZone>(blinked).is_none());
        let held = harness.world.get::<SceneEnvAnimals>(scene).unwrap();
        assert!(held.animals.iter().any(|animal| animal.entity == blinked));
        let id = harness.entity_id(blinked).raw();
        let appeared = harness.sent::<SceneEntityAppearNotify>();
        let met = appeared.iter().any(|(_, notify)| {
            notify.appear_type == VisionType::MEET
                && notify.entity_list.iter().any(|info| info.entity_id == id)
        });
        assert!(met, "{appeared:?}");
    }

    #[test]
    fn a_drawn_gadget_or_monster_appears_met() {
        let mut harness = Harness::new(&[]);
        let scene = tracking(&mut harness, &[]);
        harness.sent::<SceneEntityAppearNotify>();
        let at = Vec3::new(103.0, 0.0, 100.0);

        let butterfly = spawn_animal(
            &mut harness.world,
            scene,
            (AnimalEntity::Gadget, BUTTERFLY.0),
            at,
        );
        let lizard = spawn_animal(
            &mut harness.world,
            scene,
            (AnimalEntity::Monster, LIZARD.0),
            at,
        );

        let appeared = harness.sent::<SceneEntityAppearNotify>();
        for animal in [butterfly.unwrap().unwrap(), lizard.unwrap().unwrap()] {
            let id = harness.entity_id(animal).raw();
            let met = appeared.iter().any(|(_, notify)| {
                notify.appear_type == VisionType::MEET
                    && notify.entity_list.iter().any(|info| info.entity_id == id)
            });
            assert!(met, "{appeared:?}");
        }
    }

    #[test]
    fn avatars_join_the_first_group_with_any_member_strictly_in_range() {
        let avatars = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(100.0, 0.0, 0.0),
            Vec3::new(40.0, 0.0, 0.0),
            Vec3::new(150.0, 0.0, 0.0),
            Vec3::new(90.0, 0.0, 0.0),
        ];

        let groups = group_avatars(&avatars, 50.0);

        // 150 is exactly 50 from 100 and 90 exactly 50 from 40, so neither pair joins.
        assert_eq!(groups, [vec![0, 2], vec![1, 4], vec![3]]);
        assert!(group_avatars(&[], 50.0).is_empty());
    }

    #[test]
    fn an_animal_counts_for_every_group_holding_an_avatar_in_range() {
        let avatars = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(30.0, 0.0, 0.0),
            Vec3::new(500.0, 0.0, 0.0),
        ];
        let groups = [vec![0], vec![1], vec![2]];
        let animals = [
            Vec3::new(15.0, 0.0, 0.0),
            Vec3::new(60.0, 0.0, 0.0),
            Vec3::new(0.0, 40.0, 0.0),
            Vec3::new(300.0, 0.0, 0.0),
        ];

        let counts = count_by_group(&animals, &groups, &avatars, 40.0);

        // 15 is in range of both groups and counts for each; height counts, so 40 up is out.
        assert_eq!(counts, [1, 2, 0]);
    }

    fn weight(id: u32, entity: AnimalEntity, weight: u32, hours: &[(u32, u32)]) -> EnvAnimalWeight {
        EnvAnimalWeight {
            animal_id: id,
            entity_type: entity,
            weight,
            alive_hours: hours.iter().copied().collect::<BTreeMap<_, _>>(),
        }
    }

    #[test]
    fn candidates_keep_weighted_rows_alive_at_the_hour_and_not_excluded() {
        let rows = [
            weight(70590008, AnimalEntity::Gadget, 200, &[(0, 6), (18, 24)]),
            weight(70590006, AnimalEntity::Gadget, 400, &[]),
            weight(28010201, AnimalEntity::Monster, 100, &[]),
            weight(0, AnimalEntity::Unknown, 0, &[]),
            weight(70590007, AnimalEntity::Gadget, 0, &[(0, 24)]),
        ];
        let none = |_: &EnvAnimalWeight| false;
        let firefly = ((AnimalEntity::Gadget, 70590008), 200);
        let butterfly = ((AnimalEntity::Gadget, 70590006), 400);
        let lizard = ((AnimalEntity::Monster, 28010201), 100);

        assert_eq!(candidates(&rows, 5, none), [firefly, butterfly, lizard]);
        assert_eq!(candidates(&rows, 6, none), [butterfly, lizard]);
        assert_eq!(candidates(&rows, 18, none), [firefly, butterfly, lizard]);
        let no_monsters = |row: &EnvAnimalWeight| row.entity_type == AnimalEntity::Monster;
        assert_eq!(candidates(&rows, 12, no_monsters), [butterfly]);
        assert!(candidates(&[], 12, none).is_empty());
    }

    #[test]
    fn the_ring_point_is_the_radius_away_on_the_plane_at_the_avatars_height() {
        let center = Vec3::new(100.0, 250.0, -50.0);

        let east = ring_point(center, 10, 0.0);
        assert_eq!(east, Vec3::new(110.0, 250.0, -50.0));
        let turned = ring_point(center, 10, 90.0);
        assert_eq!(turned.y, 250.0);
        assert!((turned.xz().distance(center.xz()) - 10.0).abs() < 1e-3);
        let expected = Vec3::new(
            100.0 + 10.0 * 90f32.cos(),
            250.0,
            -50.0 + 10.0 * 90f32.sin(),
        );
        assert!(turned.distance(expected) < 1e-3, "{turned:?}");
    }

    #[test]
    fn exclude_weathers_read_the_chinese_and_climate_names() {
        let chinese = "雨,雷雨,雪";
        assert!(excludes(chinese, RAIN));
        assert!(excludes(chinese, THUNDERSTORM));
        assert!(excludes(chinese, SNOW));
        assert!(!excludes(chinese, SUNNY));
        assert!(!excludes(chinese, ClimateType::NONE));
        assert!(excludes("CLIMATE_SUNNY", SUNNY));
        assert!(!excludes("", RAIN));
        assert!(!excludes("大风", RAIN));
    }
}
