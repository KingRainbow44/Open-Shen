//! The monster entity: `spawn_monster`, its weapons, the group builder and `SceneMonsterInfo`.

pub mod alert;
pub mod death;
pub(crate) mod env_animal;
pub mod hate;
pub mod hp_drop;
pub(crate) mod level;
pub mod route;
pub mod summon;
pub(crate) mod watcher;

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_lua::{MonsterScript, ScriptEvent};
use open_shen_proto::game::{
    MonsterBornType, MonsterForceAlertNotify, SceneEntityInfo, SceneMonsterInfo, SceneWeaponInfo,
    scene_entity_info,
};
use open_shen_resources::{MonsterDescribeRow, MonsterRow, MonsterTables, ResourcePack};
use open_shen_types::{
    DropId, EntityCategory, GadgetId, ItemLimitType, LifeState, MonsterId, Uid, Vec3,
};
use open_shen_world_ability::{
    Abilities, MonsterEmbryos, ability_sync_state, init_monster_abilities,
};
use open_shen_world_combat::{AttackTarget, Life, init_monster_props};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::{FromGroup, Group, GroupViewers};
use open_shen_world_group::spawn::SpawnSpec as MemberSpec;
use open_shen_world_group::spawn::{RemoveMode, SpawnError as GroupSpawnError, SpawnSource};
use open_shen_world_scene::aoi::{Visibility, VisionLevel};
use open_shen_world_scene::authority::{Authority, AuthorityRule};
use open_shen_world_scene::entity::{
    BornPos, SpawnId, SpawnSpec, Transform, VisionContext, despawn_entities, spawn_entities,
};
use open_shen_world_scene::ids::{InScene, sort_by_entity_id};
use tracing::warn;

use crate::client::sight_visibility;
use crate::error::SpawnError;
use crate::gadget::death::Dying;
use crate::gadget::{
    BORN, MISS, REFRESH, insert_authority_prefs, insert_config_tags, vision_level,
};
use crate::loot::guest_ban::GuestBanDrop;
use crate::loot::item_limit::{in_dungeon, monster_limit};
use crate::monster::hp_drop::DroppedHpPercent;
use crate::persist::SavedMonsters;
use crate::weapon::init_weapon;

pub use summon::{SummonSlots, Summoned};

macro_rules! monster_kinds {
    ($($variant:ident = $code:literal => $name:literal,)*) => {
        /// The excel `type`, coded as 3.4's `MonsterType`.
        ///
        /// A newer name reads as `Unknown`.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum MonsterKind {
            $($variant,)*
            Unknown,
        }

        impl MonsterKind {
            pub fn from_name(name: &str) -> Self {
                match name {
                    $($name => Self::$variant,)*
                    _ => Self::Unknown,
                }
            }

            /// The wire code, where 0 is `MONSTER_NONE`.
            pub const fn code(self) -> u32 {
                match self {
                    $(Self::$variant => $code,)*
                    Self::Unknown => 0,
                }
            }
        }
    };
}

monster_kinds! {
    Ordinary = 1 => "MONSTER_ORDINARY",
    Boss = 2 => "MONSTER_BOSS",
    EnvAnimal = 3 => "MONSTER_ENV_ANIMAL",
    LittleMonster = 4 => "MONSTER_LITTLE_MONSTER",
    Fish = 5 => "MONSTER_FISH",
    Partner = 6 => "MONSTER_PARTNER",
}

#[derive(Component, Clone, Debug)]
pub struct Monster {
    pub monster_id: MonsterId,
    pub kind: MonsterKind,
    pub born: MonsterBornType,
    /// A group member's script level is lifted by the world level.
    ///
    /// Other spawns keep theirs.
    pub level: u32,
    pub pose_id: u32,
    pub init_pose_id: u32,
    pub affixes: Vec<u32>,
    pub is_elite: bool,
    pub title_id: u32,
    pub special_name_id: u32,
    pub ai_config_id: u32,
    /// The script's nonzero `drop_id`.
    pub drop: Option<DropId>,
    /// The script's `drop_tag`, read only without `drop`.
    pub drop_tag: Option<String>,
    /// Resolved at spawn: the script drop counts under it.
    pub drop_limit: ItemLimitType,
    pub weapons: Vec<Entity>,
}

/// The script's `kill_score`, handed to `MonsterDied` for energy charge seals.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct KillScore(pub u32);

/// The script's nonzero `climate_area_id`, an activity drop subject of its death.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ClimateArea(pub u32);

/// The script's `ban_excel_drop`: no kill drop, no HP drops.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BanExcelDrop;

/// The script's `isLightConfig`, sent as `is_light`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LightConfig;

/// The script's nonzero `mark_flag`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MarkFlag(pub u32);

/// The bounty's client-walked level route, sent as `SceneMonsterInfo.level_route_id`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LevelRoute(pub u32);

/// On each weapon entity of a monster.
///
/// The weapon rides in its `SceneMonsterInfo`, never alone.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonsterWeapon {
    pub gadget_id: GadgetId,
    pub monster: Entity,
}

/// `script` is the group entry for group monsters.
///
/// `entity` an entity to spawn onto.
pub struct MonsterSpawn<'a> {
    pub entity: Option<Entity>,
    pub scene: Entity,
    pub monster_id: MonsterId,
    pub pos: Vec3,
    pub rot: Vec3,
    pub level: u32,
    pub born: MonsterBornType,
    pub script: Option<&'a MonsterScript>,
    /// GM `-X` or `Summon` affixes, joining the script's.
    pub affixes: &'a [u32],
    /// A `Summon`'s elite flag.
    ///
    /// A script's own flag also makes it elite.
    pub is_elite: bool,
}

/// A sorted set of the excel, script and GM affixes.
///
/// 0 is padding.
pub fn affix_list(excel: &[u32], extra: &[u32]) -> Vec<u32> {
    let set: BTreeSet<u32> = excel.iter().chain(extra).copied().collect();
    set.into_iter().filter(|affix| *affix != 0).collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct MonsterNames {
    pub title_id: u32,
    pub special_name_id: u32,
}

/// Picks the group names: describe title, random lab name.
///
/// Nonzero script values win.
pub(crate) fn group_names(
    tables: &MonsterTables,
    monster_id: MonsterId,
    script: &MonsterScript,
    pick: impl FnOnce(u32) -> u32,
) -> Result<MonsterNames, SpawnError> {
    let (title_id, special_name_id) = match name_describe(tables, monster_id) {
        Some(row) => (row.title_id, lab_name(tables, row, pick)?),
        None => (0, 0),
    };
    let scripted = |id: Option<u32>| id.filter(|id| *id != 0);

    Ok(MonsterNames {
        title_id: scripted(script.title_id).unwrap_or(title_id),
        special_name_id: scripted(script.special_name_id).unwrap_or(special_name_id),
    })
}

/// Names a monster by digit rule.
///
/// The 7.2 `describeId` column covers the few group monsters the rule misses.
fn name_describe(tables: &MonsterTables, monster_id: MonsterId) -> Option<&MonsterDescribeRow> {
    let by_type = tables.type_describe(monster_id);
    by_type.or_else(|| {
        let row = tables.monsters.get(monster_id)?;
        tables.describes.get(row.describe_id)
    })
}

/// Fails on a lab with no names, before any script name can win.
fn lab_name(
    tables: &MonsterTables,
    describe: &MonsterDescribeRow,
    pick: impl FnOnce(u32) -> u32,
) -> Result<u32, SpawnError> {
    let lab = tables.special_names.get(describe.special_name_lab_id);
    if lab.is_empty() {
        return Err(SpawnError::EmptySpecialNameLab {
            describe: describe.id,
            lab: describe.special_name_lab_id,
        });
    }

    Ok(lab[pick(lab.len() as u32) as usize].special_name_id)
}

/// Spawns the monster and one weapon per non-zero `equips` entry, all or nothing.
pub fn spawn_monster(world: &mut World, spawn: MonsterSpawn) -> Result<Entity, SpawnError> {
    spawn_monster_as(world, spawn, BORN, None)
}

/// `spawn_monster` with its appear's vision and the owner whose sight group it joins, if any.
pub(crate) fn spawn_monster_as(
    world: &mut World,
    spawn: MonsterSpawn,
    vision: VisionContext,
    sight_owner: Option<Entity>,
) -> Result<Entity, SpawnError> {
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .monster()
        .monsters
        .get(spawn.monster_id)
        .ok_or(SpawnError::UnknownMonster(spawn.monster_id))?;
    let equips = equipped_weapons(&data, row)?;
    let resolved = resolve_spawn(world, &data, row, &spawn)?;
    let (monster, weapons) = create_monster(world, &data, row, &spawn, &resolved, &equips);

    init_monster(world, monster, row, &spawn, &resolved, &equips, &weapons);

    enter_scene(
        world,
        monster,
        &weapons,
        &spawn,
        resolved.level,
        vision,
        sight_owner,
    )
}

/// The weapon gadgets the row equips.
///
/// One the pack cannot find fails the whole monster.
fn equipped_weapons(data: &ResourcePack, row: &MonsterRow) -> Result<Vec<GadgetId>, SpawnError> {
    let equips: Vec<GadgetId> = row.equips.iter().copied().filter(|id| id.0 != 0).collect();
    if let Some(missing) = equips
        .iter()
        .find(|id| data.gadget().gadgets.get(**id).is_none())
    {
        return Err(SpawnError::UnknownGadget(*missing));
    }

    Ok(equips)
}

/// What a spawn resolves from its row, script and the world before anything is created.
struct Resolved {
    level: VisionLevel,
    pose_id: u32,
    affixes: Vec<u32>,
    is_elite: bool,
    names: MonsterNames,
}

/// Resolves the vision level, pose, affixes, elite flag and names.
fn resolve_spawn(
    world: &mut World,
    data: &ResourcePack,
    row: &MonsterRow,
    spawn: &MonsterSpawn,
) -> Result<Resolved, SpawnError> {
    let script = spawn.script;
    let level = script
        .and_then(|script| script.vision_level)
        .and_then(VisionLevel::from_code)
        .unwrap_or_else(|| vision_level(world, &row.vision_level));
    let pose_id = script.and_then(|script| script.pose_id).unwrap_or(0);
    let script_affix = script.map_or(&[][..], |script| script.affix.as_slice());
    let affixes = affix_list(&row.affix, &[script_affix, spawn.affixes].concat());
    let is_elite = spawn.is_elite || script.is_some_and(|script| script.is_elite);
    let names = match script {
        Some(script) => {
            let pick = |len| world.resource_mut::<WorldRng>().below(len);
            group_names(data.monster(), spawn.monster_id, script, pick)?
        }
        None => MonsterNames::default(),
    };

    Ok(Resolved { level, pose_id, affixes, is_elite, names })
}

/// Creates the monster and its weapons, with the components a spawn carries.
fn create_monster(
    world: &mut World,
    data: &ResourcePack,
    row: &MonsterRow,
    spawn: &MonsterSpawn,
    resolved: &Resolved,
    equips: &[GadgetId],
) -> (Entity, Vec<Entity>) {
    let script = spawn.script;
    let monster = match spawn.entity {
        Some(entity) => entity,
        None => world.spawn_empty().id(),
    };

    let weapons: Vec<Entity> = equips
        .iter()
        .map(|gadget_id| {
            let weapon = MonsterWeapon { gadget_id: *gadget_id, monster };
            world.spawn(weapon).id()
        })
        .collect();
    let drop = script
        .and_then(|script| script.drop_id)
        .filter(|id| *id != 0)
        .map(DropId);
    let drop_tag = script.and_then(|script| script.drop_tag.clone());
    let drop_limit = monster_limit(
        script.map(|script| script.is_oneoff),
        drop,
        drop_tag.as_deref(),
        &data.monster().drop_tag_limits,
        in_dungeon(world, spawn.scene),
    );
    let state = Monster {
        monster_id: spawn.monster_id,
        kind: MonsterKind::from_name(&row.monster_type),
        born: spawn.born,
        level: spawn.level,
        pose_id: resolved.pose_id,
        init_pose_id: resolved.pose_id,
        affixes: resolved.affixes.clone(),
        is_elite: resolved.is_elite,
        title_id: resolved.names.title_id,
        special_name_id: resolved.names.special_name_id,
        ai_config_id: script.and_then(|script| script.ai_config_id).unwrap_or(0),
        drop,
        drop_tag,
        drop_limit,
        weapons: weapons.clone(),
    };

    let slots = summon_slots(data, row);
    let kill_score = KillScore(script.map_or(0, |script| script.kill_score));
    world
        .entity_mut(monster)
        .insert((state, BornPos(spawn.pos), slots, kill_score));
    insert_script_markers(world, monster, script);

    (monster, weapons)
}

/// Initialises the props, abilities, weapons and tags.
fn init_monster(
    world: &mut World,
    monster: Entity,
    row: &MonsterRow,
    spawn: &MonsterSpawn,
    resolved: &Resolved,
    equips: &[GadgetId],
    weapons: &[Entity],
) {
    let mp = level::mp_scale(world);
    if let Err(error) = init_monster_props(world, monster, row, spawn.level, mp) {
        warn!("monster {} spawns without HP: {error}", spawn.monster_id.0);
    }

    let embryos = MonsterEmbryos {
        monster_id: spawn.monster_id,
        affixes: &resolved.affixes,
        is_elite: resolved.is_elite,
        is_light_config: spawn.script.is_some_and(|script| script.is_light_config),
    };

    init_monster_abilities(world, monster, &embryos);
    for (weapon, gadget_id) in weapons.iter().zip(equips) {
        init_weapon(world, *weapon, *gadget_id, monster);
    }

    insert_init_tags(world, monster, row);
}

/// Spawns the monster and its weapons into the scene, rolling back on failure.
fn enter_scene(
    world: &mut World,
    monster: Entity,
    weapons: &[Entity],
    spawn: &MonsterSpawn,
    level: VisionLevel,
    vision: VisionContext,
    sight_owner: Option<Entity>,
) -> Result<Entity, SpawnError> {
    let transform = Transform { pos: spawn.pos, rot: spawn.rot };
    let spec = |category, visibility| SpawnSpec {
        scene: spawn.scene,
        category,
        transform,
        visibility,
        authority: AuthorityRule::Viewer,
        id: SpawnId::Allocate,
    };

    let mut specs = vec![(
        Some(monster),
        spec(
            EntityCategory::Monster,
            sight_visibility(world, sight_owner, level),
        ),
    )];
    let weapon_spec = SpawnSpec {
        authority: AuthorityRule::Follow(monster),
        ..spec(EntityCategory::Weapon, Visibility::Hidden)
    };

    for weapon in weapons {
        specs.push((Some(*weapon), weapon_spec));
    }

    match spawn_entities(world, specs, vision) {
        Ok(spawned) => Ok(spawned[0]),
        Err(error) => {
            undo_spawn(world, monster, weapons, spawn.entity.is_some());

            Err(error.into())
        }
    }
}

/// Inserts the marker components a script row asks for.
///
/// All stay off when its field is zero or false.
fn insert_script_markers(world: &mut World, monster: Entity, script: Option<&MonsterScript>) {
    let ban = script.map(|script| script.guest_ban_drop);
    if let Some(ban) = ban.filter(|ban| *ban != 0) {
        world.entity_mut(monster).insert(GuestBanDrop(ban));
    }

    if script.is_some_and(|script| script.ban_excel_drop) {
        world.entity_mut(monster).insert(BanExcelDrop);
    }

    let climate_area = script.map_or(0, |script| script.climate_area_id);
    if climate_area != 0 {
        world.entity_mut(monster).insert(ClimateArea(climate_area));
    }

    if script.is_some_and(|script| script.is_light_config) {
        world.entity_mut(monster).insert(LightConfig);
    }

    let mark_flag = script.map_or(0, |script| script.mark_flag);
    if mark_flag != 0 {
        world.entity_mut(monster).insert(MarkFlag(mark_flag));
    }
}

/// Rolls a failed spawn back.
///
/// A monster entity handed in by the caller is kept, stripped.
fn undo_spawn(world: &mut World, monster: Entity, weapons: &[Entity], caller_owned: bool) {
    for weapon in weapons {
        world.despawn(*weapon);
    }

    if caller_owned {
        world
            .entity_mut(monster)
            .remove::<(Monster, BornPos, Abilities, SummonSlots)>();
    } else {
        world.despawn(monster);
    }
}

/// The summon slots from the monster's config.
fn summon_slots(data: &ResourcePack, row: &MonsterRow) -> SummonSlots {
    let config = data
        .path_hashes()
        .path(row.combat_config_hash)
        .and_then(|path| data.ability().entities.get(path));
    config.map_or_else(SummonSlots::default, |config| {
        SummonSlots::from_tags(&config.combat.summon.summon_tags)
    })
}

/// Changes the tag without a notify, and sets the authority flags.
fn insert_init_tags(world: &mut World, monster: Entity, row: &MonsterRow) {
    let data = world.resource::<GameData>().0.clone();
    let config = data
        .path_hashes()
        .path(row.combat_config_hash)
        .and_then(|path| data.ability().entities.get(path));
    if let Some(config) = config {
        insert_config_tags(world, monster, &config.entity_tags.init_tags);
        insert_authority_prefs(world, monster, &config.common);
    }
}

/// `MemberBuilders::spawn` for a monster entry.
///
/// Raises `ANY_MONSTER_LIVE`.
pub(crate) fn build_member(
    world: &mut World,
    spec: &MemberSpec,
    script: &MonsterScript,
) -> Result<Entity, GroupSpawnError> {
    // Set by the `ScriptLib` creates and tides, never by a suite.
    let (from_script, born, level_route_id) = match spec.source {
        SpawnSource::ScriptMonster { born, level_route_id, .. } => (true, born, level_route_id),
        SpawnSource::TideMonster { .. } => (true, MonsterBornType::NONE, 0),
        _ => (false, MonsterBornType::NONE, 0),
    };

    let born = if born == MonsterBornType::NONE {
        MonsterBornType::DEFAULT
    } else {
        born
    };

    let spawn = MonsterSpawn {
        entity: Some(spec.entity),
        scene: spec.scene,
        monster_id: script.monster_id,
        pos: script.pos,
        rot: script.rot,
        level: level::monster_spawn_level(world, spec.group, spec.level),
        born,
        script: Some(script),
        affixes: &[],
        is_elite: false,
    };

    let monster = spawn_monster(world, spawn)?;
    let saved = world
        .get_mut::<SavedMonsters>(spec.group)
        .and_then(|mut saved| saved.0.remove(&spec.config_id));
    if let Some(dropped) = saved {
        world.entity_mut(monster).insert(DroppedHpPercent(dropped));
    }

    if level_route_id != 0 {
        world.entity_mut(monster).insert(LevelRoute(level_route_id));
    }

    let kind = world
        .get::<Monster>(monster)
        .map_or(0, |state| state.kind.code());
    let evt = ScriptEvent {
        param1: spec.config_id.0.into(),
        param2: i64::from(from_script),
        param4: kind.into(),
        source_eid: world.get::<InScene>(monster).map(|in_scene| in_scene.id),
        ..ScriptEvent::default()
    };

    let target = GroupTarget::Group(spec.group);
    raise(
        world,
        GroupEvent::new(EventType::AnyMonsterLive, target, evt),
    );

    Ok(monster)
}

/// `MemberBuilders::remove`: `Kill` and `KillIfAlive` run the death pipeline.
pub(crate) fn remove_member(world: &mut World, monster: Entity, mode: RemoveMode) {
    match mode {
        RemoveMode::Silent => {
            let leaving = leaving_with(world, monster);
            despawn_entities(world, &leaving, MISS);
        }
        RemoveMode::Refresh => {
            let leaving = leaving_with(world, monster);
            despawn_entities(world, &leaving, REFRESH);
        }
        RemoveMode::Kill | RemoveMode::KillIfAlive => death::kill_monster(world, monster, None),
    }
}

/// Sends `MonsterForceAlertNotify` to its group's viewers.
pub fn force_alert(world: &mut World, monster: Entity) {
    let (Some(in_scene), Some(from)) = (
        world.get::<InScene>(monster),
        world.get::<FromGroup>(monster),
    ) else {
        return;
    };

    let viewers: Vec<Uid> = world
        .get::<GroupViewers>(from.group)
        .map(|viewers| viewers.uids().collect())
        .unwrap_or_default();
    let notify = MonsterForceAlertNotify {
        monster_entity_id: in_scene.id.raw(),
        ..MonsterForceAlertNotify::default()
    };

    if !viewers.is_empty() {
        send(world, Recipient::Players(viewers), notify);
    }
}

/// The monster, its weapons, its living summons alive by it.
pub(crate) fn leaving_with(world: &World, monster: Entity) -> Vec<Entity> {
    let mut entities = vec![monster];
    if let Some(state) = world.get::<Monster>(monster) {
        // A dead weapon leaves through its own death, which runs first.
        let alive = |weapon: &&Entity| {
            world.get::<Dying>(**weapon).is_none()
                && world
                    .get::<Life>(**weapon)
                    .is_none_or(|life| life.state == LifeState::Alive)
        };
        entities.extend(state.weapons.iter().filter(alive));
    }

    for summon in summons_alive_by(world, monster) {
        entities.extend(leaving_with(world, summon));
    }

    entities
}

/// The monsters `summoner` summoned with `alive_by_owner` that are not dead.
pub(crate) fn summons_alive_by(world: &World, summoner: Entity) -> Vec<Entity> {
    let Some(mut summons) = world.try_query::<(Entity, &Summoned)>() else {
        return Vec::new();
    };

    let living = |summon: Entity| {
        world
            .get::<Life>(summon)
            .is_none_or(|life| life.state == LifeState::Alive)
    };

    let mut alive: Vec<Entity> = summons
        .iter(world)
        .filter(|(summon, link)| {
            link.summoner == summoner && link.alive_by_owner && living(*summon)
        })
        .map(|(summon, _)| summon)
        .collect();
    sort_by_entity_id(world, &mut alive);

    alive
}

/// Runs after the gadget's own info: the monster member of appear notifies.
pub(crate) fn scene_monster_info(world: &World, entity: Entity, info: &mut SceneEntityInfo) {
    let Some(monster) = world.get::<Monster>(entity) else {
        return;
    };

    let from = world.get::<FromGroup>(entity);
    let block_id = from
        .and_then(|from| world.get::<Group>(from.group))
        .map_or(0, |group| group.block.0);
    let weapon_list = monster
        .weapons
        .iter()
        .filter_map(|weapon| {
            let in_scene = world.get::<InScene>(*weapon)?;
            let gadget = world.get::<MonsterWeapon>(*weapon)?;

            Some(SceneWeaponInfo {
                entity_id: in_scene.id.raw(),
                gadget_id: gadget.gadget_id.0,
                ability_info: Some(ability_sync_state(world, *weapon)),
                ..SceneWeaponInfo::default()
            })
        })
        .collect();
    let route = world
        .get::<route::MonsterRoute>(entity)
        .map(|held| held.route.clone());
    let monster_info = SceneMonsterInfo {
        monster_id: monster.monster_id.0,
        group_id: from.map_or(0, |from| from.group_id.0),
        config_id: from.map_or(0, |from| from.config_id.0),
        weapon_list,
        authority_peer_id: world.get::<Authority>(entity).map_or(0, |peer| peer.0.0),
        affix_list: monster.affixes.clone(),
        is_elite: monster.is_elite,
        pose_id: monster.pose_id,
        born_type: monster.born,
        block_id,
        title_id: monster.title_id,
        special_name_id: monster.special_name_id,
        ai_config_id: monster.ai_config_id,
        init_pose_id: monster.init_pose_id,
        monster_route: route.clone(),
        level_route_id: world.get::<LevelRoute>(entity).map_or(0, |route| route.0),
        is_light: world.get::<LightConfig>(entity).is_some(),
        mark_flag: world.get::<MarkFlag>(entity).map_or(0, |flag| flag.0),
        attack_target_id: world
            .get::<AttackTarget>(entity)
            .map_or(0, |target| target.0.raw()),
        ..SceneMonsterInfo::default()
    };

    info.entity = Some(scene_entity_info::Entity::Monster(monster_info));
    // The 7.2 client reads the route here, its `SceneMonsterInfo` has no field for it.
    if let Some(authority) = info.entity_authority_info.as_mut() {
        authority.ai_info.get_or_insert_default().monster_route = route;
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_proto::game::{
        EntityTagChangeNotify, SceneEntityAppearNotify, SceneEntityDisappearNotify, VisionType,
    };
    use open_shen_resources::{
        MonsterRow, MonsterSpecialNameRow, MultiTable, Table as ResourceTable,
    };
    use open_shen_types::{AbilityHash, ConfigId, EntityId, GroupId};
    use open_shen_world_ability::InitState;
    use open_shen_world_group::spawn::spawn_member;
    use open_shen_world_group::suite::{ChestRecords, set_suite};

    use super::*;
    use crate::testing::{
        HILI, Harness, MONSTER_WEAPON, OWNER, SLIME, WEAPON_ABILITY, WEAPON_HILI,
        tagged_monster_pack, weapon_ability_pack,
    };

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn group(monster: &str) -> String {
        format!(
            "monsters = {{ {monster} }}\n\
             triggers = {{ {{ config_id = 11, name = \"live\", \
               event = EventType.EVENT_ANY_MONSTER_LIVE, source = \"\", \
               action = \"action_live\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, triggers = {{ \"live\" }}, rand_weight = 100 }} }}\n\
             function action_live(context, evt) \
               Record(context, \"live \" .. evt.param1 .. \" \" .. evt.param4) end\n"
        )
    }

    fn info(world: &World, monster: Entity) -> SceneMonsterInfo {
        let mut info = SceneEntityInfo::default();
        scene_monster_info(world, monster, &mut info);
        let Some(scene_entity_info::Entity::Monster(monster)) = info.entity else {
            panic!("no monster member");
        };

        monster
    }

    fn name_tables() -> MonsterTables {
        let describe = |id, title_id, special_name_lab_id| MonsterDescribeRow {
            id,
            title_id,
            special_name_lab_id,
        };

        let name =
            |special_name_id| MonsterSpecialNameRow { special_name_id, special_name_lab_id: 1201 };
        let monster = |id, describe_id| MonsterRow {
            id: MonsterId(id),
            describe_id,
            ..MonsterRow::default()
        };

        let describes = vec![
            describe(201, 1201, 1201),
            describe(10101, 3001, 4040),
            describe(60501, 8003, 1201),
        ];
        let monsters = vec![monster(20020101, 60501), monster(26050501, 60501)];

        MonsterTables {
            monsters: ResourceTable::from_rows("monsters", monsters).unwrap(),
            describes: ResourceTable::from_rows("describes", describes).unwrap(),
            special_names: MultiTable::from_rows("names", vec![name(2120101), name(2120102)]),
            ..MonsterTables::default()
        }
    }

    fn script(title_id: Option<u32>, special_name_id: Option<u32>) -> MonsterScript {
        MonsterScript {
            config_id: ConfigId(1),
            monster_id: MonsterId(20020101),
            pos: Vec3::ZERO,
            rot: Vec3::ZERO,
            level: 1,
            area_id: None,
            room: 0,
            drop_id: None,
            drop_tag: None,
            pose_id: None,
            affix: Vec::new(),
            is_oneoff: false,
            persistent: false,
            disable_wander: false,
            is_elite: false,
            is_light_config: false,
            title_id,
            special_name_id,
            ai_config_id: None,
            vision_level: None,
            tag: 0,
            kill_score: 0,
            guest_ban_drop: 0,
            ban_excel_drop: false,
            climate_area_id: 0,
            server_global_values: BTreeMap::new(),
            mark_flag: 0,
        }
    }

    #[test]
    fn a_group_monster_takes_its_type_title_and_a_name_of_its_lab() {
        let tables = name_tables();
        let mut asked = None;
        let pick = |len| {
            asked = Some(len);
            1
        };

        let names = group_names(&tables, MonsterId(20020101), &script(None, None), pick).unwrap();

        assert_eq!(asked, Some(2));
        let expected = MonsterNames { title_id: 1201, special_name_id: 2120102 };
        assert_eq!(names, expected);
    }

    #[test]
    fn nonzero_script_names_win_over_the_describe_row() {
        let tables = name_tables();
        let set = script(Some(3), Some(4));
        let names = group_names(&tables, MonsterId(20020101), &set, |_| 1).unwrap();
        assert_eq!((names.title_id, names.special_name_id), (3, 4));

        let zeros = script(Some(0), Some(0));
        let names = group_names(&tables, MonsterId(20020101), &zeros, |_| 0).unwrap();
        assert_eq!((names.title_id, names.special_name_id), (1201, 2120101));
    }

    #[test]
    fn a_monster_the_digit_rule_misses_falls_back_to_its_describe_id_column() {
        let tables = name_tables();

        let unnamed = script(None, None);
        let fallback = group_names(&tables, MonsterId(26050501), &unnamed, |_| 0).unwrap();
        let official = group_names(&tables, MonsterId(20020101), &unnamed, |_| 0).unwrap();

        assert_eq!(
            (fallback.title_id, fallback.special_name_id),
            (8003, 2120101)
        );
        assert_eq!(official.title_id, 1201);
    }

    #[test]
    fn a_monster_without_any_describe_keeps_zero() {
        let tables = name_tables();
        let unnamed = group_names(&tables, MonsterId(20030101), &script(None, None), |_| 0);
        assert_eq!(unnamed.unwrap(), MonsterNames::default());
    }

    #[test]
    fn an_empty_special_name_lab_refuses_the_spawn_whatever_the_script_names() {
        let tables = name_tables();
        let refused = |names: Result<MonsterNames, SpawnError>| {
            matches!(
                names,
                Err(SpawnError::EmptySpecialNameLab { describe: 10101, lab: 4040 })
            )
        };

        let (bare, named) = (script(None, None), script(Some(3), Some(4)));
        let bare = group_names(&tables, MonsterId(21010101), &bare, |_| 0);
        let named = group_names(&tables, MonsterId(21010101), &named, |_| 0);

        assert!(refused(bare));
        assert!(refused(named));
    }

    #[test]
    fn affixes_merge_into_a_sorted_set_without_padding() {
        assert_eq!(
            affix_list(&[9009, 0], &[5152, 9009, 1001]),
            [1001, 5152, 9009]
        );
        assert!(affix_list(&[0, 0], &[]).is_empty());
    }

    #[test]
    fn monster_kinds_take_the_official_codes() {
        assert_eq!(MonsterKind::from_name("MONSTER_ORDINARY").code(), 1);
        assert_eq!(MonsterKind::from_name("MONSTER_PARTNER").code(), 6);
        assert_eq!(
            MonsterKind::from_name("MONSTER_NEWER"),
            MonsterKind::Unknown
        );
        assert_eq!(MonsterKind::Unknown.code(), 0);
    }

    #[test]
    fn a_group_monster_spawns_with_its_script_pose_and_affixes() {
        let source = group(&format!(
            "{{ config_id = 1, monster_id = {HILI}, pos = {{ x = 150, y = 0, z = 150 }}, \
               level = 12, pose_id = 9003, affix = {{ 1001 }}, is_elite = true, title_id = 3, \
               special_name_id = 4, ai_config_id = 21001001 }}"
        ));

        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let monster = harness.monster(group, 1).expect("spawned by the builder");
        let state = harness.world.get::<Monster>(monster).unwrap();

        assert_eq!(
            (state.monster_id, state.kind),
            (HILI, MonsterKind::Ordinary)
        );
        assert_eq!(
            (state.level, state.pose_id, state.init_pose_id),
            (12, 9003, 9003)
        );
        assert_eq!(state.affixes, [1001, 9009]);
        assert!(state.is_elite);
        assert_eq!((state.title_id, state.special_name_id), (3, 4));

        let sent = info(&harness.world, monster);
        assert_eq!((sent.ai_config_id, sent.level_route_id), (21001001, 0));
        assert_eq!(state.born, MonsterBornType::DEFAULT);
        assert!(state.weapons.is_empty());
        assert_eq!(
            harness.world.get::<Visibility>(monster),
            Some(&Visibility::Range(VisionLevel::Remote))
        );
        assert_eq!(harness.world.get::<BornPos>(monster), Some(&BornPos(AT)));
    }

    #[test]
    fn only_a_light_config_monster_appears_light() {
        let source = group(&format!(
            "{{ config_id = 1, monster_id = {HILI}, pos = {{ x = 150, y = 0, z = 150 }}, \
               level = 1, is_light_config = true }}, \
             {{ config_id = 2, monster_id = {HILI}, pos = {{ x = 150, y = 0, z = 152 }}, \
               level = 1 }}"
        ))
        .replace("monsters = { 1 }", "monsters = { 1, 2 }");
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);

        let light = harness.monster(group, 1).unwrap();
        let plain = harness.monster(group, 2).unwrap();

        assert!(info(&harness.world, light).is_light);
        assert!(!info(&harness.world, plain).is_light);
    }

    #[test]
    fn a_group_monster_appears_with_its_script_mark_flag() {
        let source = group(&format!(
            "{{ config_id = 1, monster_id = {HILI}, pos = {{ x = 150, y = 0, z = 150 }}, \
               level = 1, mark_flag = 16 }}"
        ));
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);

        let monster = harness.monster(group, 1).unwrap();

        assert_eq!(info(&harness.world, monster).mark_flag, 16);
    }

    #[test]
    fn a_monster_appears_with_the_attack_target_its_client_last_set() {
        let source = group(&format!(
            "{{ config_id = 1, monster_id = {HILI}, pos = {{ x = 150, y = 0, z = 150 }}, \
               level = 1 }}"
        ));
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let monster = harness.monster(group, 1).unwrap();
        assert_eq!(info(&harness.world, monster).attack_target_id, 0);

        let target = EntityId::from_raw(16_777_300);
        harness
            .world
            .entity_mut(monster)
            .insert(AttackTarget(target));

        assert_eq!(info(&harness.world, monster).attack_target_id, target.raw());
    }

    #[test]
    fn a_group_monster_appears_with_its_config_initial_tags_and_no_tag_notify() {
        let source = group(&format!(
            "{{ config_id = 1, monster_id = {HILI}, pos = {{ x = 150, y = 0, z = 150 }}, \
               level = 1 }}"
        ));
        let data = tagged_monster_pack(&["Monster_Hili", "Burnable"]);
        let mut harness = Harness::with_data(&[(7, AT, source.as_str())], data);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.load(scene, 7);
        let monster = harness.monster(group, 1).expect("spawned by the builder");
        let id = harness.entity_id(monster).raw();

        let appeared = harness.sent::<SceneEntityAppearNotify>();
        let info = appeared
            .iter()
            .flat_map(|(_, notify)| &notify.entity_list)
            .find(|info| info.entity_id == id)
            .expect("the monster appears to the player beside it");

        assert_eq!(info.tag_list, ["Burnable", "Monster_Hili"]);
        assert_eq!(harness.sent::<EntityTagChangeNotify>(), []);
    }

    #[test]
    fn a_script_vision_level_wins_over_the_row() {
        let source = group(&format!(
            "{{ config_id = 1, monster_id = {HILI}, pos = {{ x = 150, y = 0, z = 150 }}, \
               level = 1, vision_level = 3 }}"
        ));
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let monster = harness.monster(group, 1).unwrap();
        assert_eq!(
            harness.world.get::<Visibility>(monster),
            Some(&Visibility::Range(VisionLevel::Super))
        );
    }

    #[test]
    fn a_spawned_group_monster_raises_any_monster_live() {
        let source = group(&format!(
            "{{ config_id = 1, monster_id = {SLIME}, pos = {{ x = 150, y = 0, z = 150 }}, \
               level = 1 }}"
        ));
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.load(scene, 7);
        assert_eq!(harness.log(), ["7 live 1 1"]);
    }

    #[test]
    fn a_script_spawn_raises_any_monster_live_from_script_and_keeps_its_route() {
        let monster = |config_id: u32| {
            format!(
                "{{ config_id = {config_id}, monster_id = {SLIME}, \
                   pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }}"
            )
        };

        let source = format!(
            "monsters = {{ {}, {}, {} }}\n\
             triggers = {{ {{ config_id = 11, name = \"live\", \
               event = EventType.EVENT_ANY_MONSTER_LIVE, source = \"\", \
               action = \"action_live\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, triggers = {{ \"live\" }}, \
               rand_weight = 100 }} }}\n\
             function action_live(context, evt) \
               Record(context, \"live \" .. evt.param1 .. \" \" .. evt.param2) end\n",
            monster(1),
            monster(2),
            monster(3),
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        assert_eq!(harness.log(), ["7 live 1 0"]);
        let script = harness.world.get::<Group>(group).unwrap().script.clone();
        let spawn = |harness: &mut Harness, source: SpawnSource| {
            spawn_member(&mut harness.world, scene, group, GroupId(7), 1, 0, source).unwrap();
            harness.settle();
        };

        let born = MonsterBornType::RANDOM;
        spawn(
            &mut harness,
            SpawnSource::ScriptMonster {
                script: &script.monsters[1],
                born,
                level_route_id: 321300027,
            },
        );
        let tide = SpawnSource::TideMonster { script: &script.monsters[2], tide: 1 };
        spawn(&mut harness, tide);

        assert_eq!(harness.log(), ["7 live 2 1", "7 live 3 1"]);
        let created = harness.monster(group, 2).unwrap();
        assert_eq!(harness.world.get::<Monster>(created).unwrap().born, born);
        assert_eq!(info(&harness.world, created).level_route_id, 321300027);
        let tide = harness.monster(group, 3).unwrap();
        let default = MonsterBornType::DEFAULT;
        assert_eq!(harness.world.get::<Monster>(tide).unwrap().born, default);
    }

    #[test]
    fn an_unknown_monster_id_fails_to_spawn() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let before = harness.world.entities().len();
        let spawn = MonsterSpawn {
            entity: None,
            scene,
            monster_id: MonsterId(1),
            pos: AT,
            rot: Vec3::ZERO,
            level: 1,
            born: MonsterBornType::DEFAULT,
            script: None,
            affixes: &[],
            is_elite: false,
        };

        let error = spawn_monster(&mut harness.world, spawn).unwrap_err();
        assert!(matches!(error, SpawnError::UnknownMonster(MonsterId(1))));
        assert_eq!(harness.world.entities().len(), before);
    }

    #[test]
    fn scene_monster_info_lists_weapon_entity_ids() {
        let source = group(&format!(
            "{{ config_id = 1, monster_id = {WEAPON_HILI}, pos = {{ x = 150, y = 0, z = 150 }}, \
               level = 1 }}"
        ));

        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let monster = harness.monster(group, 1).unwrap();

        let weapons = harness
            .world
            .get::<Monster>(monster)
            .unwrap()
            .weapons
            .clone();

        assert_eq!(weapons.len(), 1);
        let weapon_id = harness.entity_id(weapons[0]);
        assert_eq!(weapon_id.category(), Some(EntityCategory::Weapon));
        assert_eq!(
            harness.world.get::<Visibility>(weapons[0]),
            Some(&Visibility::Hidden)
        );

        let info = info(&harness.world, monster);
        assert_eq!(info.weapon_list.len(), 1);
        assert_eq!(info.weapon_list[0].entity_id, weapon_id.raw());
        assert_eq!(info.weapon_list[0].gadget_id, MONSTER_WEAPON.0);
        assert_eq!(
            (
                info.monster_id,
                info.group_id,
                info.config_id,
                info.block_id
            ),
            (WEAPON_HILI.0, 7, 1, 1)
        );
        assert_ne!(info.authority_peer_id, 0, "the entering player holds it");

        harness.tick();
        let id = harness.entity_id(monster).raw();
        let appeared: Vec<SceneEntityInfo> = harness
            .sent::<SceneEntityAppearNotify>()
            .into_iter()
            .flat_map(|(_, notify)| notify.entity_list)
            .filter(|entity| entity.entity_id == id)
            .collect();

        assert_eq!(appeared.len(), 1, "one appear for the monster");
        let ai = appeared[0]
            .entity_authority_info
            .as_ref()
            .and_then(|authority| authority.ai_info.as_ref())
            .expect("monsters carry their AI info");
        assert!(ai.is_ai_open);

        let none_for_weapon = harness
            .sent::<SceneEntityAppearNotify>()
            .into_iter()
            .flat_map(|(_, notify)| notify.entity_list)
            .all(|entity| entity.entity_id != weapon_id.raw());
        assert!(none_for_weapon);
        assert_eq!(
            harness
                .world
                .get::<FromGroup>(monster)
                .map(|from| from.config_id),
            Some(ConfigId(1))
        );
    }

    fn ability_weapon_monster() -> (Harness, Entity) {
        let source = group(&format!(
            "{{ config_id = 1, monster_id = {WEAPON_HILI}, pos = {{ x = 150, y = 0, z = 150 }}, \
               level = 1 }}"
        ));
        let pack = weapon_ability_pack(&["MonEquip_Club"]);
        let mut harness = Harness::with_data(&[(7, AT, source.as_str())], pack);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let monster = harness.monster(group, 1).unwrap();
        let weapon = harness.world.get::<Monster>(monster).unwrap().weapons[0];

        (harness, weapon)
    }

    #[test]
    fn a_spawned_monster_weapon_holds_its_gadget_config_abilities() {
        let (harness, weapon) = ability_weapon_monster();
        let abilities = harness.world.get::<Abilities>(weapon).unwrap();
        let names: Vec<AbilityHash> = abilities
            .iter()
            .map(|instance| instance.config.hash)
            .collect();
        assert_eq!(names, [AbilityHash::of(WEAPON_ABILITY)]);
    }

    #[test]
    fn scene_monster_info_carries_each_weapons_ability_state() {
        let (mut harness, weapon) = ability_weapon_monster();
        harness.world.get_mut::<Abilities>(weapon).unwrap().init = InitState::Finished;
        let monster = harness.world.get::<MonsterWeapon>(weapon).unwrap().monster;

        let info = info(&harness.world, monster);

        let expected = ability_sync_state(&harness.world, weapon);
        assert!(expected.is_inited);
        assert_eq!(info.weapon_list[0].ability_info, Some(expected));
    }

    #[test]
    fn a_silent_removal_takes_the_weapons_and_raises_no_die() {
        let source = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {WEAPON_HILI}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             triggers = {{ {{ config_id = 11, name = \"died\", \
               event = EventType.EVENT_ANY_MONSTER_DIE, source = \"\", \
               action = \"action_died\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, triggers = {{ \"died\" }}, rand_weight = 100 }} }}\n\
             function action_died(context, evt) Record(context, \"died\") end\n"
        );

        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let monster = harness.monster(group, 1).unwrap();
        let weapon = harness.world.get::<Monster>(monster).unwrap().weapons[0];

        open_shen_world_group::spawn::remove_member(
            &mut harness.world,
            monster,
            RemoveMode::Silent,
        );
        harness.settle();

        assert!(harness.world.get_entity(monster).is_err());
        assert!(harness.world.get_entity(weapon).is_err());
        assert!(harness.log().is_empty());
    }

    #[test]
    fn a_suite_refresh_takes_the_monster_away_with_refresh() {
        let source = group(&format!(
            "{{ config_id = 1, monster_id = {HILI}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }}"
        ));
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        let monster = harness.monster(group, 1).unwrap();
        let monster_id = harness.entity_id(monster);
        harness.sent::<SceneEntityDisappearNotify>();

        set_suite(&mut harness.world, group, 1, ChestRecords::Keep).unwrap();
        harness.settle();

        let gone = harness.sent::<SceneEntityDisappearNotify>();
        let [(_, notify)] = &gone[..] else {
            panic!("one disappear: {gone:?}");
        };

        assert_eq!(notify.entity_list, [monster_id.raw()]);
        assert_eq!(notify.disappear_type, VisionType::REFRESH);
    }

    #[test]
    fn summons_living_by_their_owner_leave_the_scene_with_it() {
        let source = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {HILI}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }}, \
               {{ config_id = 2, monster_id = {HILI}, pos = {{ x = 150, y = 0, z = 155 }}, \
               level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1, 2 }}, rand_weight = 100 }} }}\n"
        );
        for (alive_by_owner, stays) in [(true, false), (false, true)] {
            let mut harness = Harness::new(&[(7, AT, source.as_str())]);
            let scene = harness.big_world();
            let group = harness.load(scene, 7);
            let (summoner, summon) = (
                harness.monster(group, 1).unwrap(),
                harness.monster(group, 2).unwrap(),
            );
            let link = Summoned {
                summoner,
                alive_by_owner,
                tag: 0,
                master: EntityId::from_raw(0),
                born_slot_index: 0,
            };

            harness.world.entity_mut(summon).insert(link);

            open_shen_world_group::spawn::remove_member(
                &mut harness.world,
                summoner,
                RemoveMode::Silent,
            );
            harness.settle();

            assert_eq!(harness.world.get_entity(summon).is_ok(), stays);
        }
    }
}
