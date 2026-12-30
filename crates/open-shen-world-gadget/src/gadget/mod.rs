//! The gadget entity: core components, `spawn_gadget`, the group builder and `SceneGadgetInfo`.

pub mod consts;
pub mod death;
pub(crate) mod paint;
pub mod state;

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_lua::{GadgetScript, ScriptEvent};
use open_shen_proto::game::{
    DeshretObeliskGadgetInfo, EchoShellInfo, GadgetBornType, GatherGadgetInfo,
    LifeStateChangeNotify, OfferingInfo, SceneEntityInfo, SceneGadgetInfo, StatueGadgetInfo,
    VisionType, WorktopInfo, scene_entity_info, scene_gadget_info,
};
use open_shen_resources::{ChestDropFixRow, ConfigCommon, GadgetRow, ResourcePack};
use open_shen_types::{DropId, EntityCategory, EntityId, GadgetId, LifeState, Uid, Vec3};
use open_shen_world_ability::exec::EntityTags;
use open_shen_world_ability::init_gadget_abilities;
use open_shen_world_combat::{HpOutcome, HpReason, Life, gadget_combat, init_gadget_props, kill};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::FromGroup;
use open_shen_world_group::group::origin::inherit_origin_owner;
use open_shen_world_group::load::GroupLoadConfig;
use open_shen_world_group::member;
use open_shen_world_group::records::{DeathKind, on_member_died, record_deleted};
use open_shen_world_group::spawn::SpawnSpec as MemberSpec;
use open_shen_world_group::spawn::{RemoveMode, SpawnError as GroupSpawnError};
use open_shen_world_scene::aoi::{Visibility, VisionLevel, viewers_of};
use open_shen_world_scene::authority::{Authority, AuthorityPrefs, AuthorityRule};
use open_shen_world_scene::entity::{
    SpawnId, SpawnSpec, Transform, VisionContext, despawn_entities, spawn_entities,
};
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::scene::SceneRoot;

use crate::ability::kill_companions;
use crate::chest::blossom::{
    BlossomChest, chest_gadget, start as start_blossom_chest, take_pending,
};
use crate::chest::boss::{self, BossChest};
use crate::chest::{Chest, FallbackKind, opened_start};
use crate::client::ClientGadget;
use crate::custom_gadget::CustomGadgetTree;
use crate::env_animal;
use crate::error::SpawnError;
use crate::fish_pool::SavedFishPool;
use crate::gadget::consts::{GadgetState, GadgetType};
use crate::gadget::death::DieDrop;
use crate::gather::{Gather, created_gadget_id, gather_row_for, start_save_refresh};
use crate::gear::Gear;
use crate::interact::deshret_obelisk::DeshretObelisk;
use crate::interact::echo_shell::EchoShell;
use crate::interact::projector::Screen;
use crate::interact::ui::UiInteract;
use crate::interact::view::View;
use crate::interact::worktop::Worktop;
use crate::loot::guest_ban::GuestBanDrop;
use crate::loot::item_limit::{SpawnedBy, gadget_limit, in_dungeon};
use crate::loot::reward::GeneralReward;
use crate::loot::trifle::Trifle;
use crate::monster::level::group_spawn_level;
use crate::persist::{GadgetPart, SavedGadgets};
use crate::platform::route::Pose;
use crate::platform::{
    Platform, PlatformPart, last_point, platform_info, restore as restore_platform,
};
use crate::play::MpPlayRewardPoint;
use crate::roguelike::RoguelikeOperator;
use crate::snezhnaya_train::ride::shown_state;
use crate::spawn::amber_wind;
use crate::vehicle::{Vehicle, start_phlogiston};

#[derive(Component, Clone, Debug)]
pub struct Gadget {
    pub gadget_id: GadgetId,
    pub kind: GadgetType,
    pub born: GadgetBornType,
    pub owner: Option<Entity>,
    pub mark_flag: u32,
    pub interact_id: Option<u32>,
}

/// The gadget's owner, for kill attribution.
pub(crate) fn owner(world: &World, gadget: Entity) -> Option<Entity> {
    world.get::<Gadget>(gadget)?.owner
}

/// The gadget's type code, for kill attribution.
pub(crate) fn gadget_type(world: &World, gadget: Entity) -> Option<u32> {
    Some(world.get::<Gadget>(gadget)?.kind.code())
}

/// Anything but a gadget of an immovable type.
pub(crate) fn movable(world: &World, entity: Entity) -> bool {
    world
        .get::<Gadget>(entity)
        .is_none_or(|gadget| !GadgetType::IMMOVABLE.contains(&gadget.kind))
}

/// The gadget id behind a Lua call's entity.
pub(crate) fn lua_gadget_id(world: &World, gadget: Entity) -> Option<GadgetId> {
    Some(world.get::<Gadget>(gadget)?.gadget_id)
}

/// A script entry's `draft_id`: the 7.2 board starts nothing without it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DraftBoard(pub u32);

/// The 7.2 client redraws an open offering panel only through this gadget.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offering(pub u32);

/// Using it raises quest content `INTERACT_GADGET`, then it dies.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuestGadget;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct GadgetStateComp(pub u32);

/// In unix seconds: the spawn, the last change or a reset.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StateBeginTime(pub u32);

/// From the script's `talk_state` and `SetGadgetTalkByConfigId`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TalkState(pub u32);

/// On the statue gadget: who claimed it.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct StatueClaims(pub BTreeSet<Uid>);

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interactable {
    Enabled,
    Disabled,
}

impl Interactable {
    pub const fn from_enabled(enabled: bool) -> Self {
        if enabled {
            Self::Enabled
        } else {
            Self::Disabled
        }
    }

    pub const fn is_enabled(self) -> bool {
        matches!(self, Self::Enabled)
    }
}

/// `script` is the group entry for group gadgets.
///
/// `entity` an entity to spawn onto.
pub struct GadgetSpawn<'a> {
    pub entity: Option<Entity>,
    pub scene: Entity,
    pub gadget_id: GadgetId,
    pub pos: Vec3,
    pub rot: Vec3,
    pub born: GadgetBornType,
    pub state: u32,
    pub interact: Interactable,
    pub owner: Option<Entity>,
    pub script: Option<&'a GadgetScript>,
    /// Scales the gadget's prop row.
    pub level: u32,
}

pub(crate) const BORN: VisionContext = VisionContext { kind: VisionType::BORN, param: 0 };

pub(crate) const MISS: VisionContext = VisionContext { kind: VisionType::MISS, param: 0 };

pub(crate) const REFRESH: VisionContext = VisionContext { kind: VisionType::REFRESH, param: 0 };

pub(crate) const DIE: VisionContext = VisionContext { kind: VisionType::DIE, param: 0 };

pub(crate) const PICKUP: VisionContext = VisionContext { kind: VisionType::PICKUP, param: 0 };

/// Marks the gadget dead, then sends `VISION_DIE`.
///
/// Notifies even with no `Life`.
pub(crate) fn leave_dead(world: &mut World, gadget: Entity) {
    leave_dead_as(world, gadget, DIE);
}

/// Like `leave_dead` with another disappear, as env animals leave with `VISION_PICKUP`.
pub fn leave_dead_as(world: &mut World, gadget: Entity, vision: VisionContext) {
    if world.get::<InScene>(gadget).is_none() {
        return;
    }

    notify_dead(world, gadget);
    if vision == DIE {
        kill_companions(world, gadget);
    }

    despawn_entities(world, &[gadget], vision);
}

/// Tells the entity's viewers it's dead, unless losing its HP already did.
///
/// The client keeps a gadget, collider and all, that leaves with `VISION_DIE` alone.
pub(crate) fn notify_dead(world: &mut World, entity: Entity) {
    let Some(in_scene) = world.get::<InScene>(entity).copied() else {
        return;
    };

    let already_dead = world
        .get::<Life>(entity)
        .is_some_and(|life| life.state != LifeState::Alive);
    if already_dead {
        return;
    }

    let viewers = viewers_of(world, entity);
    if !viewers.is_empty() {
        let notify = LifeStateChangeNotify {
            entity_id: in_scene.id.raw(),
            life_state: LifeState::Dead.code(),
            ..LifeStateChangeNotify::default()
        };
        send(world, Recipient::Players(viewers), notify);
    }
}

pub fn spawn_gadget(world: &mut World, spawn: GadgetSpawn) -> Result<Entity, SpawnError> {
    spawn_gadget_as(world, spawn, BORN)
}

/// `spawn_gadget` appearing with `appear` rather than `VISION_BORN`.
pub(crate) fn spawn_gadget_as(
    world: &mut World,
    spawn: GadgetSpawn,
    appear: VisionContext,
) -> Result<Entity, SpawnError> {
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .gadget()
        .gadgets
        .get(spawn.gadget_id)
        .ok_or(SpawnError::UnknownGadget(spawn.gadget_id))?;
    let kind = GadgetType::from_name(&row.gadget_type);
    let level = spawn_vision_level(world, &data, row, &spawn)?;
    let (entity, saved_at) = create_gadget(world, row, kind, &spawn);

    init_gadget_abilities(world, entity, spawn.gadget_id);
    insert_init_tags(world, entity, spawn.gadget_id);

    enter_scene(world, entity, &spawn, saved_at, level, appear)
}

/// Refuses a script gadget with no combat curve, then picks the vision level.
fn spawn_vision_level(
    world: &World,
    data: &ResourcePack,
    row: &GadgetRow,
    spawn: &GadgetSpawn,
) -> Result<VisionLevel, SpawnError> {
    // Drops and client gadgets still spawn bare.
    let refused =
        spawn.script.is_some() && gadget_combat(data.gadget(), row, spawn.level).is_none();
    if refused {
        return Err(SpawnError::NoGadgetCurve(spawn.gadget_id, spawn.level));
    }

    // The script's gadget, not the gather swap.
    let level = match spawn.script {
        Some(script) => script
            .vision_level
            .and_then(VisionLevel::from_code)
            .unwrap_or_else(|| {
                data.gadget()
                    .gadgets
                    .get(script.gadget_id)
                    .map_or(VisionLevel::Normal, |row| {
                        vision_level(world, &row.vision_level)
                    })
            }),
        None => vision_level(world, &row.vision_level),
    };

    Ok(level)
}

/// Creates the gadget entity with its state, kind and drop components.
///
/// Answers the entity and the pose a saved platform resumes at.
fn create_gadget(
    world: &mut World,
    row: &GadgetRow,
    kind: GadgetType,
    spawn: &GadgetSpawn,
) -> (Entity, Option<Pose>) {
    let gadget = Gadget {
        gadget_id: spawn.gadget_id,
        kind,
        born: spawn.born,
        owner: spawn.owner,
        mark_flag: spawn
            .script
            .and_then(|script| script.mark_flag)
            .unwrap_or(0),
        interact_id: spawn.script.and_then(|script| script.interact_id),
    };

    let entity = match spawn.entity {
        Some(entity) => entity,
        None => world.spawn_empty().id(),
    };

    let begin = StateBeginTime(now_s(world));
    world
        .entity_mut(entity)
        .insert((gadget, GadgetStateComp(spawn.state), begin, spawn.interact));
    if let Some(owner) = spawn.owner {
        inherit_origin_owner(world, entity, owner);
    }

    if let Some(draft_id) = spawn.script.and_then(|script| script.draft_id) {
        world.entity_mut(entity).insert(DraftBoard(draft_id));
    }

    if world.get::<TalkState>(entity).is_none() {
        let talk = spawn.script.map_or(0, |script| script.talk_state);
        world.entity_mut(entity).insert(TalkState(talk));
    }

    let saved_at = insert_platform(world, entity, spawn.scene, kind, spawn.script);
    insert_kind(
        world,
        entity,
        spawn.scene,
        kind,
        spawn.gadget_id,
        spawn.script,
    );
    let crucible = spawn
        .script
        .and_then(|script| script.crucible_config.as_ref());
    crate::play::attach(world, entity, crucible);
    init_gadget_props(world, entity, row, spawn.level, spawn.owner);
    let drop = spawn.script.and_then(|script| script.drop_id);
    if let (Some(script), Some(drop)) = (
        spawn.script,
        drop.filter(|drop| *drop != 0 && kind != GadgetType::Chest),
    ) {
        let die_drop = die_drop(world, spawn.scene, script, DropId(drop));
        world.entity_mut(entity).insert(die_drop);
    }

    let ban = spawn.script.map(|script| script.guest_ban_drop);
    if let Some(ban) = ban.filter(|ban| *ban != 0) {
        world.entity_mut(entity).insert(GuestBanDrop(ban));
    }

    (entity, saved_at)
}

/// Spawns the gadget into the scene, undoing a fresh entity on failure.
fn enter_scene(
    world: &mut World,
    entity: Entity,
    spawn: &GadgetSpawn,
    saved_at: Option<Pose>,
    level: VisionLevel,
    appear: VisionContext,
) -> Result<Entity, SpawnError> {
    let spec = SpawnSpec {
        scene: spawn.scene,
        category: EntityCategory::Gadget,
        transform: Transform {
            pos: saved_at.map_or(spawn.pos, |at| at.pos),
            rot: saved_at.map_or(spawn.rot, |at| at.rot),
        },
        visibility: Visibility::Range(level),
        authority: AuthorityRule::Viewer,
        id: SpawnId::Allocate,
    };

    match spawn_entities(world, vec![(Some(entity), spec)], appear) {
        Ok(spawned) => Ok(spawned[0]),
        Err(error) => {
            if spawn.entity.is_none() {
                world.despawn(entity);
            }

            Err(error.into())
        }
    }
}

/// Changes the tag without a notify, and sets the authority flags.
pub(crate) fn insert_init_tags(world: &mut World, entity: Entity, gadget_id: GadgetId) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.gadget().gadgets.get(gadget_id) else {
        return;
    };

    if let Some(config) = data.ability().gadgets.get(&row.json_name) {
        insert_config_tags(world, entity, &config.entity_tags.init_tags);
        insert_authority_prefs(world, entity, &config.common);
    }
}

/// None set inserts no component.
pub(crate) fn insert_authority_prefs(world: &mut World, entity: Entity, common: &ConfigCommon) {
    let prefs = AuthorityPrefs {
        to_scene_owner: common.is_force_refresh_authotiry_to_host,
        closest: common.is_refresh_auth_when_auth_out_sight,
    };
    if prefs != AuthorityPrefs::default() {
        world.entity_mut(entity).insert(prefs);
    }
}

/// Adds `init_tags` to the entity's `EntityTags`.
///
/// None inserts no component.
pub(crate) fn insert_config_tags(world: &mut World, entity: Entity, init_tags: &[String]) {
    if init_tags.is_empty() {
        return;
    }

    let mut holder = world.entity_mut(entity);
    let tags = &mut holder.entry::<EntityTags>().or_default().into_mut().0;
    tags.extend(init_tags.iter().cloned());
}

/// The current time in unix seconds.
pub(crate) fn now_s(world: &World) -> u32 {
    u32::try_from(world.resource::<WallClock>().now().0 / 1000).unwrap_or(u32::MAX)
}

/// An empty name is Normal.
///
/// A name the vision table lacks takes `half_remote_level`.
pub(crate) fn vision_level(world: &World, name: &str) -> VisionLevel {
    if name.is_empty() {
        return VisionLevel::Normal;
    }

    VisionLevel::from_name(name).unwrap_or_else(|| {
        world
            .get_resource::<GroupLoadConfig>()
            .map_or(VisionLevel::Normal, |config| config.half_remote_level)
    })
}

/// A script gadget's `drop_id`, its roll under the gadget's item limit.
fn die_drop(world: &World, scene: Entity, script: &GadgetScript, drop: DropId) -> DieDrop {
    let data = &world.resource::<GameData>().0;
    let spawned_by = SpawnedBy::Script { is_oneoff: script.is_oneoff };
    let tag = script.drop_tag.as_deref();
    let dungeon = in_dungeon(world, scene);
    let chest_drops = &data.drops().chest_drops;

    DieDrop {
        drop,
        item_limit: gadget_limit(spawned_by, tag, script.level, chest_drops, dungeon),
    }
}

/// The platform goes first.
///
/// Returns where a saved or flow platform starts.
fn insert_platform(
    world: &mut World,
    entity: Entity,
    scene: Entity,
    kind: GadgetType,
    script: Option<&GadgetScript>,
) -> Option<Pose> {
    let script = script?;
    let mut platform = Platform::for_script(kind, script)?;
    let restored = world
        .entity_mut(entity)
        .take::<PlatformPart>()
        .is_some_and(|part| restore_platform(&mut platform, part));
    let saved_at = if restored || script.flow_platform.is_some() {
        last_point(world, scene, &mut platform)
    } else {
        None
    };

    world.entity_mut(entity).insert(platform);

    saved_at
}

/// Inserts the kind components: after the platform, the gather config, then the excel type.
fn insert_kind(
    world: &mut World,
    entity: Entity,
    scene: Entity,
    kind: GadgetType,
    gadget_id: GadgetId,
    script: Option<&GadgetScript>,
) {
    let data = world.resource::<GameData>().0.clone();
    let point_type = script.and_then(|script| script.point_type);
    if let Some(row) = gather_row_for(&data, gadget_id, point_type) {
        world.entity_mut(entity).insert(Gather::from_row(row));
        return;
    }

    match kind {
        GadgetType::Chest => {
            let mut chest = Chest::from_script(script, drop_fix(world, entity, scene).as_ref());
            let spawned_by = script.map_or(SpawnedBy::Other, |script| SpawnedBy::Script {
                is_oneoff: script.is_oneoff,
            });

            let (tag, level) = (chest.drop_tag.as_deref(), chest.level);
            let dungeon = in_dungeon(world, scene);
            chest.item_limit =
                gadget_limit(spawned_by, tag, level, &data.drops().chest_drops, dungeon);
            let json_name = data
                .gadget()
                .gadgets
                .get(gadget_id)
                .map_or("", |row| row.json_name.as_str());
            chest.fallback = script.and_then(|script| FallbackKind::of(script, json_name));
            world.entity_mut(entity).insert(chest);
        }
        GadgetType::Worktop | GadgetType::SealGadget | GadgetType::CoinCollectLevelGadget
            if world.get::<Worktop>(entity).is_none() =>
        {
            world.entity_mut(entity).insert(Worktop::for_script(script));
        }
        GadgetType::EnvAnimal => env_animal::gadget::attach(world, entity, gadget_id),
        // No valid offering id: the gadget still spawns, minus the `Offering` comp.
        GadgetType::OfferingGadget => {
            let offering_id = script.map_or(0, |script| script.offering_id);
            if offering_id != 0 {
                world.entity_mut(entity).insert(Offering(offering_id));
            }
        }
        GadgetType::Gear => {
            world.entity_mut(entity).insert(Gear::default());
            crate::gear::start(world, entity);
        }
        // An interact row's comp is added first and takes the slot this comp needs.
        GadgetType::QuestGadget if script.and_then(|script| script.interact_id).is_none() => {
            world.entity_mut(entity).insert(QuestGadget);
        }
        GadgetType::ViewPoint if script.and_then(|script| script.interact_id).is_none() => {
            world.entity_mut(entity).insert(View);
        }
        GadgetType::EchoShell if script.and_then(|script| script.interact_id).is_none() => {
            let voice_id = script.and_then(|script| script.arguments.first().copied());
            let shell = EchoShell { voice_id: voice_id.unwrap_or(0) };
            world.entity_mut(entity).insert(shell);
        }
        GadgetType::DeshretObeliskGadget
            if script.and_then(|script| script.interact_id).is_none() =>
        {
            let arguments = script.map(|script| script.arguments.clone());
            let obelisk = DeshretObelisk(arguments.unwrap_or_default());
            world.entity_mut(entity).insert(obelisk);
        }
        GadgetType::UIInteractGadget if script.and_then(|script| script.interact_id).is_none() => {
            world.entity_mut(entity).insert(UiInteract);
        }
        GadgetType::Vehicle => {
            let vehicle = Vehicle {
                cur_phlogiston: start_phlogiston(world, gadget_id),
                ..Vehicle::default()
            };
            world.entity_mut(entity).insert(vehicle);
        }
        GadgetType::Screen => {
            let screen = Screen::for_script(world, entity, script);
            world.entity_mut(entity).insert(screen);
        }
        GadgetType::FishPool => crate::fish_pool::attach(world, entity, script),
        GadgetType::CustomGadget => crate::custom_gadget::attach(world, entity, gadget_id),
        GadgetType::CurveMoveGadget => {
            crate::snezhnaya_train::attach(world, entity, scene, gadget_id, script)
        }
        _ => {}
    }
}

/// The `Server/ChestDropFix` row of a group chest, by its scene, group and config id.
fn drop_fix(world: &World, entity: Entity, scene: Entity) -> Option<ChestDropFixRow> {
    let from = world.get::<FromGroup>(entity)?;
    let scene = world.get::<SceneRoot>(scene)?.id;
    let data = &world.resource::<GameData>().0;

    data.drops()
        .chest_drop_fixes
        .get(scene, from.group_id, from.config_id)
        .cloned()
}

/// The state and interactability a group gadget spawns with, before its saved part.
pub(crate) fn script_start(world: &World, script: &GadgetScript) -> (u32, Interactable) {
    let state = script
        .state
        .and_then(|state| u32::try_from(state).ok())
        .unwrap_or(GadgetState::DEFAULT);
    let data = world.resource::<GameData>().0.clone();
    let gather = gather_row_for(&data, script.gadget_id, script.point_type);
    // Runs after the script flag is applied.
    let gather_disabled = gather.is_some_and(|row| row.init_disable_interact);
    let interact = Interactable::from_enabled(script.is_enable_interact && !gather_disabled);

    (state, interact)
}

/// `MemberBuilders::spawn` for a gadget entry.
pub(crate) fn build_member(
    world: &mut World,
    spec: &MemberSpec,
    script: &GadgetScript,
) -> Result<Entity, GroupSpawnError> {
    let (mut state, mut interact) = script_start(world, script);
    let part = world
        .get_mut::<SavedGadgets>(spec.group)
        .and_then(|mut saved| saved.0.remove(&spec.config_id));
    let mut saved_chest = None;
    let mut saved_boss_chest = None;
    if let Some(part) = part {
        let restored = restore_part(world, spec, script, part);
        if !is_stuck_chest(world, script.gadget_id, state, restored.state) {
            (state, interact) = (restored.state, restored.interact);
        }
        saved_chest = restored.chest;
        saved_boss_chest = restored.boss_chest;
    }

    let (state, interact) = opened_start(world, spec.group, spec.config_id, (state, interact));
    let chest = take_pending(world, spec.group, spec.config_id).or(saved_chest);
    let gadget_id = chest
        .as_ref()
        .and_then(|chest| chest_gadget(world, chest))
        .or_else(|| amber_wind::created_gadget_id(world, spec.group, script))
        .unwrap_or_else(|| created_gadget_id(&world.resource::<GameData>().0, script));
    if let Some(chest) = chest {
        world.entity_mut(spec.entity).insert(chest);
    }

    let boss_chest = boss::prepare(world, spec.group, spec.scene, script, saved_boss_chest);
    if let Some(boss_chest) = boss_chest {
        world.entity_mut(spec.entity).insert(boss_chest);
    }

    let spawn = GadgetSpawn {
        entity: Some(spec.entity),
        scene: spec.scene,
        gadget_id,
        pos: script.pos,
        rot: script.rot,
        born: GadgetBornType::NONE,
        state,
        interact,
        owner: None,
        script: Some(script),
        level: group_spawn_level(world, spec.group, spec.level),
    };

    let gadget = spawn_gadget(world, spawn)?;
    start_member(world, spec, gadget);

    Ok(gadget)
}

/// A chest saved in an old script's start state, which nothing in today's script leads out of.
fn is_stuck_chest(world: &World, gadget_id: GadgetId, script: u32, saved: u32) -> bool {
    let played = [
        GadgetState::DEFAULT,
        GadgetState::CHEST_LOCKED,
        GadgetState::CHEST_OPENED,
        // A 'pick one' group shuts the chests nobody picked with it.
        GadgetState::CHEST_TRAP,
        GadgetState::GEAR_START,
    ];
    let row = world
        .resource::<GameData>()
        .0
        .gadget()
        .gadgets
        .get(gadget_id);
    let is_chest =
        row.is_some_and(|row| GadgetType::from_name(&row.gadget_type) == GadgetType::Chest);

    is_chest && saved != script && !played.contains(&saved)
}

/// What a saved part hands back to the spawn that takes it.
struct RestoredPart {
    state: u32,
    interact: Interactable,
    chest: Option<BlossomChest>,
    boss_chest: Option<BossChest>,
}

/// Puts a saved part's components on the member's entity, returning the rest for the spawn.
fn restore_part(
    world: &mut World,
    spec: &MemberSpec,
    script: &GadgetScript,
    part: GadgetPart,
) -> RestoredPart {
    let restored = RestoredPart {
        state: part.state,
        interact: part.interact,
        chest: part.blossom_chest,
        boss_chest: part.boss_chest,
    };
    world
        .entity_mut(spec.entity)
        .insert(TalkState(part.talk_state));
    let worktop = Worktop::for_script(Some(script));
    // The options are skipped unless the worktop is persistent.
    if let Some(options) = part.worktop
        && worktop.persistent
    {
        world
            .entity_mut(spec.entity)
            .insert(Worktop { options, ..worktop });
    }

    if let Some(platform) = part.platform {
        world.entity_mut(spec.entity).insert(platform);
    }

    if let Some(fish_pool) = part.fish_pool {
        world
            .entity_mut(spec.entity)
            .insert(SavedFishPool(fish_pool));
    }

    if let Some(tree) = part.custom_tree {
        world.entity_mut(spec.entity).insert(CustomGadgetTree(tree));
    }

    if let Some(reward) = part.general_reward {
        world.entity_mut(spec.entity).insert(reward);
    }

    if let Some(paint) = part.paint {
        world.entity_mut(spec.entity).insert(paint);
    }

    restored
}

/// Starts a spawned member's chest, reward, save refresh and arc light, raising its `GadgetCreate`.
fn start_member(world: &mut World, spec: &MemberSpec, gadget: Entity) {
    start_blossom_chest(world, gadget);
    boss::start(world, gadget);
    crate::loot::reward::start(world, gadget);
    let evt = ScriptEvent {
        param1: spec.config_id.0.into(),
        param2: lua_gadget_id(world, gadget).map_or(0, |id| id.0.into()),
        source_eid: world.get::<InScene>(gadget).map(|in_scene| in_scene.id),
        ..ScriptEvent::default()
    };

    let target = GroupTarget::Group(spec.group);
    raise(world, GroupEvent::new(EventType::GadgetCreate, target, evt));
    start_save_refresh(world, spec.group, gadget);
    crate::arc_light::open(world, gadget, spec.group_id, spec.config_id);
}

/// `MemberBuilders::remove`: a kill takes a living gadget's HP to zero.
///
/// Without HP, `KillIfAlive` is a death all the same and `Kill` only shows one.
pub(crate) fn remove_member(world: &mut World, entity: Entity, mode: RemoveMode) {
    if mode == RemoveMode::Refresh {
        despawn_entities(world, &[entity], REFRESH);
        return;
    }

    if mode == RemoveMode::Silent || world.get::<Gadget>(entity).is_none() {
        despawn_entities(world, &[entity], MISS);
        return;
    }

    if crate::is_alive(world, entity) {
        let outcome = kill(world, entity, HpReason::SubScript, None);
        // Its group already let it go, so a blocked kill must not leave it behind.
        if let HpOutcome::Killed { real_delta } = outcome {
            crate::gadget::death::die_by_script(world, entity, HpReason::SubScript, -real_delta);
            return;
        }
    } else if mode == RemoveMode::KillIfAlive {
        notify_dead(world, entity);
        kill_companions(world, entity);
        crate::gadget::death::die_by_script(world, entity, HpReason::SubScript, 0.0);
        return;
    }

    leave_dead(world, entity);
}

/// Out of its group, no event, and dead until a refresh if in the suite, as `Group::delEntity`.
pub(crate) fn record_left(world: &mut World, entity: Entity) {
    let Some(from) = world.get::<FromGroup>(entity).copied() else {
        return;
    };
    on_member_died(world, entity, from, DeathKind::Removed);
    record_deleted(world, from);
}

/// Records the death and raises `ANY_GADGET_DIE` naming `killer`.
///
/// The entity may be gone.
pub(crate) fn report_death(
    world: &mut World,
    entity: Entity,
    from: FromGroup,
    source_eid: Option<EntityId>,
    killer: Option<Uid>,
) {
    record_death(world, entity, from);
    raise_death(world, from, source_eid, killer);
}

pub(crate) fn record_death(world: &mut World, entity: Entity, from: FromGroup) {
    // A script kill settles after its action, so a create in that action may hold the slot.
    let refilled =
        member(world, from.group, from.kind, from.config_id).is_some_and(|other| other != entity);
    let death = if refilled {
        DeathKind::Removed
    } else {
        DeathKind::Killed
    };
    on_member_died(world, entity, from, death);
}

/// Queued in the group's event order: a script kill's lands before what its action does next.
pub(crate) fn raise_death(
    world: &mut World,
    from: FromGroup,
    source_eid: Option<EntityId>,
    killer: Option<Uid>,
) {
    let evt = ScriptEvent {
        param1: from.config_id.0.into(),
        source_eid,
        uid: killer,
        ..ScriptEvent::default()
    };
    raise(
        world,
        GroupEvent::new(EventType::AnyGadgetDie, GroupTarget::Group(from.group), evt),
    );
}

/// Fills the gadget member of the entity's appear info.
pub(crate) fn scene_gadget_info(world: &World, entity: Entity, info: &mut SceneEntityInfo) {
    let Some(gadget) = world.get::<Gadget>(entity) else {
        return;
    };

    let from = world.get::<FromGroup>(entity);
    let entity_id = |other: Option<Entity>| {
        other
            .and_then(|other| world.get::<InScene>(other))
            .map_or(0, |in_scene| in_scene.id.raw())
    };

    let trifle = world.get::<Trifle>(entity);
    let content = if let Some(trifle) = trifle {
        Some(crate::loot::trifle::content(
            &world.resource::<GameData>().0,
            trifle,
        ))
    } else if let Some(gather) = world.get::<Gather>(entity) {
        Some(scene_gadget_info::Content::GatherGadget(GatherGadgetInfo {
            item_id: gather.item.0,
            is_forbid_guest: gather.forbid_guest,
            ..GatherGadgetInfo::default()
        }))
    } else if let Some(client) = world.get::<ClientGadget>(entity) {
        Some(scene_gadget_info::Content::ClientGadget(
            client.echo.info(entity_id(gadget.owner)),
        ))
    } else if let Some(reward) = world.get::<GeneralReward>(entity) {
        Some(scene_gadget_info::Content::GeneralReward(
            crate::loot::reward::info(reward),
        ))
    } else if let Some(point) = world.get::<MpPlayRewardPoint>(entity) {
        Some(scene_gadget_info::Content::MpPlayReward(point.info.clone()))
    } else if gadget.kind == GadgetType::RewardStatue {
        let opened = world
            .get::<StatueClaims>(entity)
            .map(|claims| claims.0.iter().map(|uid| uid.0).collect())
            .unwrap_or_default();
        Some(scene_gadget_info::Content::StatueGadget(StatueGadgetInfo {
            opened_statue_uid_list: opened,
            ..StatueGadgetInfo::default()
        }))
    } else if let Some(vehicle) = world.get::<Vehicle>(entity) {
        Some(scene_gadget_info::Content::VehicleInfo(
            crate::vehicle::info(world, vehicle),
        ))
    } else if let Some(tree) = world.get::<CustomGadgetTree>(entity) {
        Some(scene_gadget_info::Content::CustomGadgetTreeInfo(
            crate::custom_gadget::tree_info(tree),
        ))
    } else if let Some(shell) = world.get::<EchoShell>(entity) {
        Some(scene_gadget_info::Content::ShellInfo(EchoShellInfo {
            shell_id: shell.voice_id,
            ..EchoShellInfo::default()
        }))
    } else if let Some(obelisk) = world.get::<DeshretObelisk>(entity) {
        let info = DeshretObeliskGadgetInfo {
            argument_list: obelisk.0.clone(),
            ..DeshretObeliskGadgetInfo::default()
        };
        Some(scene_gadget_info::Content::DeshretObeliskGadgetInfo(info))
    } else if let Some(screen) = world.get::<Screen>(entity) {
        Some(scene_gadget_info::Content::ScreenInfo(screen.info()))
    } else if let Some(operator) = world.get::<RoguelikeOperator>(entity) {
        Some(scene_gadget_info::Content::RoguelikeGadgetInfo(
            operator.info(),
        ))
    } else if let Some(offering) = world.get::<Offering>(entity) {
        Some(scene_gadget_info::Content::OfferingInfo(OfferingInfo {
            offering_id: offering.0,
            ..OfferingInfo::default()
        }))
    } else {
        world.get::<Worktop>(entity).map(|worktop| {
            scene_gadget_info::Content::Worktop(WorktopInfo {
                option_list: worktop.options.iter().copied().collect(),
                is_guest_can_operate: worktop.guest_can_operate,
                ..WorktopInfo::default()
            })
        })
    };

    let gadget_info = SceneGadgetInfo {
        gadget_id: gadget.gadget_id.0,
        group_id: from.map_or(0, |from| from.group_id.0),
        config_id: from.map_or(0, |from| from.config_id.0),
        owner_entity_id: trifle
            .map_or_else(|| entity_id(gadget.owner), |trifle| trifle.source.raw()),
        born_type: world
            .get::<Gather>(entity)
            .map_or(gadget.born, |gather| gather.born),
        gadget_state: world
            .get::<GadgetStateComp>(entity)
            .map_or(0, |state| state.0),
        gadget_type: gadget.kind.code(),
        gadget_talk_state: world.get::<TalkState>(entity).map_or(0, |talk| talk.0),
        authority_peer_id: world.get::<Authority>(entity).map_or(0, |peer| peer.0.0),
        is_enable_interact: world
            .get::<Interactable>(entity)
            .is_some_and(|interact| interact.is_enabled()),
        // The view sends the gadget id here.
        interact_id: if world.get::<View>(entity).is_some() {
            gadget.gadget_id.0
        } else {
            gadget.interact_id.unwrap_or(0)
        },
        mark_flag: gadget.mark_flag,
        draft_id: world.get::<DraftBoard>(entity).map_or(0, |board| board.0),
        platform: platform_info(world, entity),
        snezhnaya_train_state: shown_state(world, entity),
        content,
        ..SceneGadgetInfo::default()
    };

    info.entity = Some(scene_entity_info::Entity::Gadget(gadget_info));
    // Bramble chests lock their prompt in an ability; only defaulted, so the hook wins.
    info.entity_authority_info
        .get_or_insert_default()
        .ability_info
        .get_or_insert_default();
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        AbilitySyncStateInfo, EntityTagChangeNotify, RoguelikeGadgetInfo, SceneEntityAppearNotify,
        scene_entity_info,
    };
    use open_shen_types::{ConfigId, GroupId, Vec3};
    use open_shen_world_ability::exec::lua::LuaCallHooks;
    use open_shen_world_combat::FightProps;
    use open_shen_world_group::records::GroupRecords;
    use open_shen_world_scene::entity::ConfigRef;

    use super::*;
    use crate::testing::WORKTOP;
    use crate::testing::{
        CHEST, CRATE, FLOWER, FLOWER_ITEM, GATHER_POINT, HALF_REMOTE, Harness, IN_AIR_POINT,
        LEVELED, NEARBY_PLANT, NEARBY_POINT, OFFERING_TREE, OWNER, PLAIN, SEARCH_POINT,
        tagged_pack,
    };

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn group(gadgets: &str) -> String {
        format!(
            "gadgets = {{ {gadgets} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        )
    }

    fn loaded(source: &str) -> (Harness, Entity, Entity) {
        let mut harness = Harness::new(&[(7, AT, source)]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let gadget = harness.gadget(group, 1).expect("spawned by the builder");

        (harness, scene, gadget)
    }

    #[test]
    fn a_group_gadget_spawns_with_its_script_state() {
        let source = group(&format!(
            "{{ config_id = 1, gadget_id = {CHEST}, pos = {{ x = 150, y = 0, z = 150 }}, \
               level = 1, state = GadgetState.ChestLocked }}"
        ));
        let (harness, _, gadget) = loaded(&source);
        let state = harness.world.get::<GadgetStateComp>(gadget).unwrap();
        assert_eq!(state.0, GadgetState::CHEST_LOCKED);
        assert_eq!(
            harness.world.get::<Interactable>(gadget),
            Some(&Interactable::Enabled)
        );
        assert!(harness.world.get::<Chest>(gadget).is_some());
    }

    #[test]
    fn a_group_gadget_appears_with_its_config_initial_tags_and_no_tag_notify() {
        let source = group(&format!(
            "{{ config_id = 1, gadget_id = {CRATE}, pos = {{ x = 150, y = 0, z = 150 }}, \
               level = 1 }}"
        ));
        let data = tagged_pack("Crate", &["Is_Fish", "CannonTarget"]);
        let mut harness = Harness::with_data(&[(7, AT, source.as_str())], data);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.load(scene, 7);
        let gadget = harness.gadget(group, 1).expect("spawned by the builder");
        let id = harness.entity_id(gadget).raw();

        let appeared = harness.sent::<SceneEntityAppearNotify>();
        let info = appeared
            .iter()
            .flat_map(|(_, notify)| &notify.entity_list)
            .find(|info| info.entity_id == id)
            .expect("the gadget appears to the player beside it");

        assert_eq!(info.tag_list, ["CannonTarget", "Is_Fish"]);
        assert_eq!(harness.sent::<EntityTagChangeNotify>(), []);
    }

    #[test]
    fn a_group_gadget_resolves_its_lua_call_group_and_gadget_id_through_the_hooks() {
        let source = group(&format!(
            "{{ config_id = 1, gadget_id = {PLAIN}, pos = {{ x = 150, y = 0, z = 150 }}, \
               level = 1 }}"
        ));
        let (harness, _, gadget) = loaded(&source);
        let hooks = *harness.world.resource::<LuaCallHooks>();

        let config = hooks.group_member.unwrap()(&harness.world, gadget);
        let gadget_id = hooks.gadget_id.unwrap()(&harness.world, gadget);

        let expected = ConfigRef { group: GroupId(7), config: ConfigId(1) };
        assert_eq!(config, Some(expected));
        assert_eq!(gadget_id, Some(PLAIN));
    }

    #[test]
    fn a_group_gadget_spawns_and_appears_with_its_script_talk_state() {
        let source = group(&format!(
            "{{ config_id = 1, gadget_id = {PLAIN}, pos = {{ x = 150, y = 0, z = 150 }}, \
               level = 1, talk_state = 6800004 }}"
        ));
        let (harness, _, gadget) = loaded(&source);
        assert_eq!(
            harness.world.get::<TalkState>(gadget),
            Some(&TalkState(6800004))
        );
        let mut info = SceneEntityInfo::default();
        scene_gadget_info(&harness.world, gadget, &mut info);
        let Some(scene_entity_info::Entity::Gadget(gadget)) = info.entity else {
            panic!("no gadget member");
        };

        assert_eq!(gadget.gadget_talk_state, 6800004);
    }

    #[test]
    fn a_gather_row_with_init_disable_interact_starts_disabled() {
        let source = group(&format!(
            "{{ config_id = 1, gadget_id = {FLOWER}, pos = {{ x = 150, y = 0, z = 150 }}, \
               level = 1, point_type = 1003 }}"
        ));
        let (harness, _, gadget) = loaded(&source);
        assert_eq!(
            harness.world.get::<Interactable>(gadget),
            Some(&Interactable::Disabled)
        );
        assert_eq!(
            harness.world.get::<Gather>(gadget).unwrap().item,
            FLOWER_ITEM
        );
    }

    #[test]
    fn a_gather_row_disable_wins_over_the_script_interact_flag() {
        let source = group(&format!(
            "{{ config_id = 1, gadget_id = {FLOWER}, pos = {{ x = 150, y = 0, z = 150 }}, \
               level = 1, point_type = 1003, is_enable_interact = true }}"
        ));
        let (harness, _, gadget) = loaded(&source);
        assert_eq!(
            harness.world.get::<Interactable>(gadget),
            Some(&Interactable::Disabled)
        );
    }

    #[test]
    fn a_gather_point_spawns_as_its_rows_gadget() {
        let source = group(&format!(
            "{{ config_id = 1, gadget_id = {GATHER_POINT}, pos = {{ x = 150, y = 0, z = 150 }}, \
               level = 1, point_type = 1001 }}"
        ));
        let (harness, _, gadget) = loaded(&source);
        let held = harness.world.get::<Gadget>(gadget).unwrap();
        assert_eq!(
            (held.gadget_id, held.kind),
            (FLOWER, GadgetType::GatherObject)
        );
        assert_eq!(
            harness.world.get::<Gather>(gadget).unwrap().item,
            FLOWER_ITEM
        );
    }

    #[test]
    fn a_point_type_without_a_row_keeps_the_scripts_gadget() {
        let source = group(&format!(
            "{{ config_id = 1, gadget_id = {GATHER_POINT}, pos = {{ x = 150, y = 0, z = 150 }}, \
               level = 1, point_type = 4242 }}"
        ));
        let (harness, _, gadget) = loaded(&source);
        let held = harness.world.get::<Gadget>(gadget).unwrap();
        assert_eq!(held.gadget_id, GATHER_POINT);
        assert!(harness.world.get::<Gather>(gadget).is_none());
    }

    #[test]
    fn a_gather_point_takes_its_scripts_vision_level_not_its_rows() {
        let spawned = |extra: &str| {
            let source = group(&format!(
                "{{ config_id = 1, gadget_id = {GATHER_POINT}, \
                   pos = {{ x = 150, y = 0, z = 150 }}, level = 1, \
                   point_type = {NEARBY_POINT}{extra} }}"
            ));
            let (harness, _, gadget) = loaded(&source);
            let held = harness.world.get::<Gadget>(gadget).unwrap().gadget_id;

            (held, harness.world.get::<Visibility>(gadget).copied())
        };

        let normal = Some(Visibility::Range(VisionLevel::Normal));
        assert_eq!(spawned(""), (NEARBY_PLANT, normal));
        let remote = Some(Visibility::Range(VisionLevel::Remote));
        assert_eq!(spawned(", vision_level = 2"), (NEARBY_PLANT, remote));
    }

    #[test]
    fn an_in_air_gather_point_appears_born_in_air() {
        let born = |point_type: u32| {
            let source = group(&format!(
                "{{ config_id = 1, gadget_id = {GATHER_POINT}, \
                   pos = {{ x = 150, y = 0, z = 150 }}, level = 1, point_type = {point_type} }}"
            ));
            let (harness, _, gadget) = loaded(&source);
            let mut info = SceneEntityInfo::default();
            scene_gadget_info(&harness.world, gadget, &mut info);
            let Some(scene_entity_info::Entity::Gadget(gadget)) = info.entity else {
                panic!("no gadget member");
            };

            gadget.born_type
        };

        assert_eq!(born(IN_AIR_POINT), GadgetBornType::IN_AIR);
        assert_eq!(born(1001), GadgetBornType::NONE);
    }

    #[test]
    fn a_draft_board_appears_with_its_scripts_draft_id() {
        let draft_id = |extra: &str| {
            let source = group(&format!(
                "{{ config_id = 1, gadget_id = {FLOWER}, \
                   pos = {{ x = 150, y = 0, z = 150 }}, level = 1{extra} }}"
            ));
            let (harness, _, gadget) = loaded(&source);
            let mut info = SceneEntityInfo::default();
            scene_gadget_info(&harness.world, gadget, &mut info);
            let Some(scene_entity_info::Entity::Gadget(gadget)) = info.entity else {
                panic!("no gadget member");
            };

            gadget.draft_id
        };

        assert_eq!(draft_id(", draft_id = 1001"), 1001);
        assert_eq!(draft_id(""), 0);
    }

    #[test]
    fn an_offering_gadget_appears_with_its_scripts_offering_id() {
        let source = group(&format!(
            "{{ config_id = 1, gadget_id = {OFFERING_TREE}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1, \
               offering_config = {{ offering_id = 1 }} }}"
        ));
        let (harness, _, gadget) = loaded(&source);
        let mut info = SceneEntityInfo::default();
        scene_gadget_info(&harness.world, gadget, &mut info);

        let Some(scene_entity_info::Entity::Gadget(gadget)) = info.entity else {
            panic!("no gadget member");
        };

        let expected = OfferingInfo { offering_id: 1, ..OfferingInfo::default() };
        assert_eq!(
            gadget.content,
            Some(scene_gadget_info::Content::OfferingInfo(expected))
        );
    }

    #[test]
    fn an_offering_gadget_without_offering_config_appears_with_no_content() {
        let source = group(&format!(
            "{{ config_id = 1, gadget_id = {OFFERING_TREE}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }}"
        ));
        let (harness, _, gadget) = loaded(&source);
        let mut info = SceneEntityInfo::default();
        scene_gadget_info(&harness.world, gadget, &mut info);

        let Some(scene_entity_info::Entity::Gadget(gadget)) = info.entity else {
            panic!("no gadget member");
        };

        assert_eq!(gadget.content, None);
    }

    #[test]
    fn a_group_gadget_appears_with_its_gadget_info() {
        let source = group(&format!(
            "{{ config_id = 1, gadget_id = {FLOWER}, pos = {{ x = 150, y = 0, z = 150 }}, \
               level = 1, point_type = 1002 }}"
        ));
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let gadget = harness.gadget(group, 1).unwrap();
        harness.tick();
        let id = harness.entity_id(gadget).raw();
        let appeared: Vec<SceneGadgetInfo> = harness
            .sent::<SceneEntityAppearNotify>()
            .into_iter()
            .flat_map(|(_, notify)| notify.entity_list)
            .filter(|entity| entity.entity_id == id)
            .filter_map(|entity| match entity.entity {
                Some(scene_entity_info::Entity::Gadget(info)) => Some(info),
                _ => None,
            })
            .collect();
        assert_eq!(appeared.len(), 1, "one appear for the flower");
        let info = &appeared[0];
        assert_eq!(
            (info.gadget_id, info.group_id, info.config_id),
            (FLOWER.0, 7, 1)
        );
        assert_eq!(info.gadget_type, GadgetType::GatherObject.code());
        assert!(info.is_enable_interact);
        let gather = GatherGadgetInfo {
            item_id: FLOWER_ITEM.0,
            is_forbid_guest: true,
            ..GatherGadgetInfo::default()
        };

        assert_eq!(
            info.content,
            Some(scene_gadget_info::Content::GatherGadget(gather))
        );
    }

    #[test]
    fn a_bramble_chest_appears_with_its_state_and_an_empty_ability_info() {
        let source = group(&format!(
            "{{ config_id = 1, gadget_id = {CHEST}, pos = {{ x = 150, y = 0, z = 150 }}, \
               level = 1, state = GadgetState.ChestBramble }}"
        ));
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let gadget = harness.gadget(group, 1).unwrap();
        harness.tick();

        let id = harness.entity_id(gadget).raw();
        let appeared: Vec<SceneEntityInfo> = harness
            .sent::<SceneEntityAppearNotify>()
            .into_iter()
            .flat_map(|(_, notify)| notify.entity_list)
            .filter(|entity| entity.entity_id == id)
            .collect();
        assert_eq!(appeared.len(), 1, "one appear for the chest");

        let authority = appeared[0].entity_authority_info.clone().unwrap();
        assert_eq!(
            authority.ability_info,
            Some(AbilitySyncStateInfo::default())
        );
        let Some(scene_entity_info::Entity::Gadget(info)) = &appeared[0].entity else {
            panic!("no gadget member");
        };

        assert_eq!(info.gadget_state, GadgetState::CHEST_BRAMBLE);
    }

    #[test]
    fn scene_gadget_info_fills_the_worktop_content() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let spawn = GadgetSpawn {
            entity: None,
            scene,
            gadget_id: WORKTOP,
            pos: AT,
            rot: Vec3::ZERO,
            born: GadgetBornType::NONE,
            state: GadgetState::DEFAULT,
            interact: Interactable::Enabled,
            owner: None,
            script: None,
            level: 1,
        };

        let worktop = spawn_gadget(&mut harness.world, spawn).unwrap();
        crate::interact::worktop::set_options(&mut harness.world, worktop, &[3, 1]).unwrap();
        let mut info = SceneEntityInfo::default();
        scene_gadget_info(&harness.world, worktop, &mut info);
        let Some(scene_entity_info::Entity::Gadget(gadget)) = info.entity else {
            panic!("no gadget member");
        };

        let expected = WorktopInfo { option_list: vec![1, 3], ..WorktopInfo::default() };
        assert_eq!(
            gadget.content,
            Some(scene_gadget_info::Content::Worktop(expected))
        );
    }

    #[test]
    fn scene_gadget_info_fills_a_roguelike_operators_room() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let spawn = GadgetSpawn {
            entity: None,
            scene,
            gadget_id: PLAIN,
            pos: AT,
            rot: Vec3::ZERO,
            born: GadgetBornType::NONE,
            state: GadgetState::DEFAULT,
            interact: Interactable::Enabled,
            owner: None,
            script: None,
            level: 1,
        };

        let operator = spawn_gadget(&mut harness.world, spawn).unwrap();
        let room = RoguelikeOperator {
            cell_config_id: 3,
            cell_id: 2,
            cell_type: 5,
            cell_state: 3,
        };

        harness.world.entity_mut(operator).insert(room);

        let mut info = SceneEntityInfo::default();
        scene_gadget_info(&harness.world, operator, &mut info);

        let Some(scene_entity_info::Entity::Gadget(gadget)) = info.entity else {
            panic!("no gadget member");
        };

        let expected = RoguelikeGadgetInfo {
            cell_config_id: 3,
            cell_type: 5,
            cell_state: 3,
            cell_id: 2,
            ..RoguelikeGadgetInfo::default()
        };

        assert_eq!(
            gadget.content,
            Some(scene_gadget_info::Content::RoguelikeGadgetInfo(expected))
        );
    }

    #[test]
    fn scene_gadget_info_lists_who_opened_a_reward_statue_and_none_before_a_claim() {
        let mut harness = Harness::new(&[]);
        let gadget = Gadget {
            gadget_id: GadgetId(70_340_012),
            kind: GadgetType::RewardStatue,
            born: GadgetBornType::NONE,
            owner: None,
            mark_flag: 0,
            interact_id: None,
        };

        let statue = harness.world.spawn(gadget).id();

        let opened = |harness: &Harness| {
            let mut info = SceneEntityInfo::default();
            scene_gadget_info(&harness.world, statue, &mut info);
            let Some(scene_entity_info::Entity::Gadget(gadget)) = info.entity else {
                panic!("no gadget member");
            };

            match gadget.content {
                Some(scene_gadget_info::Content::StatueGadget(content)) => {
                    content.opened_statue_uid_list
                }
                other => panic!("not a statue content: {other:?}"),
            }
        };

        assert_eq!(opened(&harness), Vec::<u32>::new());

        let claims = StatueClaims([Uid(20), Uid(10)].into());
        harness.world.entity_mut(statue).insert(claims);

        assert_eq!(opened(&harness), [10, 20]);
    }

    #[test]
    fn scene_gadget_info_keeps_an_ability_info_another_hook_filled() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let spawn = GadgetSpawn {
            entity: None,
            scene,
            gadget_id: CHEST,
            pos: AT,
            rot: Vec3::ZERO,
            born: GadgetBornType::NONE,
            state: GadgetState::CHEST_BRAMBLE,
            interact: Interactable::Enabled,
            owner: None,
            script: None,
            level: 1,
        };

        let chest = spawn_gadget(&mut harness.world, spawn).unwrap();
        let synced = AbilitySyncStateInfo { is_inited: true, ..AbilitySyncStateInfo::default() };
        let mut info = SceneEntityInfo::default();
        info.entity_authority_info
            .get_or_insert_default()
            .ability_info = Some(synced.clone());

        scene_gadget_info(&harness.world, chest, &mut info);

        let authority = info.entity_authority_info.unwrap();
        assert_eq!(authority.ability_info, Some(synced));
    }

    #[test]
    fn an_unknown_gadget_id_fails_to_spawn() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let before = harness.world.entities().len();
        let spawn = GadgetSpawn {
            entity: None,
            scene,
            gadget_id: GadgetId(1),
            pos: AT,
            rot: Vec3::ZERO,
            born: GadgetBornType::NONE,
            state: GadgetState::DEFAULT,
            interact: Interactable::Enabled,
            owner: None,
            script: None,
            level: 1,
        };

        let error = spawn_gadget(&mut harness.world, spawn).unwrap_err();
        assert!(matches!(error, SpawnError::UnknownGadget(GadgetId(1))));
        assert_eq!(harness.world.entities().len(), before);
    }

    #[test]
    fn a_half_remote_gadget_takes_its_own_level_over_the_configured_fallback() {
        let source = group(&format!(
            "{{ config_id = 1, gadget_id = {HALF_REMOTE}, pos = {{ x = 150, y = 0, z = 150 }}, \
               level = 1 }}"
        ));
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let config = GroupLoadConfig {
            half_remote_level: VisionLevel::Remote,
            ..GroupLoadConfig::default()
        };

        harness.world.insert_resource(config);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let gadget = harness.gadget(group, 1).unwrap();
        assert_eq!(
            harness.world.get::<Visibility>(gadget),
            Some(&Visibility::Range(VisionLevel::HalfRemote))
        );
    }

    #[test]
    fn a_chest_typed_gadget_is_no_gather_point_without_a_point_type() {
        let source = group(&format!(
            "{{ config_id = 1, gadget_id = {SEARCH_POINT}, pos = {{ x = 150, y = 0, z = 150 }}, \
               level = 1 }}"
        ));
        let (harness, _, gadget) = loaded(&source);
        assert!(harness.world.get::<Gather>(gadget).is_none());
        assert!(harness.world.get::<Chest>(gadget).is_some());
    }

    #[test]
    fn a_script_gadget_without_a_curve_at_its_level_is_refused() {
        let source = format!(
            "gadgets = {{
               {{ config_id = 1, gadget_id = {LEVELED}, pos = {{ x = 150, y = 0, z = 150 }} }},
               {{ config_id = 2, gadget_id = {LEVELED}, pos = {{ x = 152, y = 0, z = 150 }},                  level = 1 }},
             }}
             init_config = {{ suite = 1 }}
             suites = {{ {{ gadgets = {{ 1, 2 }}, rand_weight = 100 }} }}
"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);

        assert_eq!(harness.gadget(group, 1), None);
        let leveled = harness.gadget(group, 2).unwrap();
        assert!(harness.world.get::<FightProps>(leveled).is_some());
    }

    #[test]
    fn spawning_raises_gadget_create_with_the_config_and_gadget_id() {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {PLAIN}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             triggers = {{ {{ config_id = 11, name = \"created\", \
               event = EventType.EVENT_GADGET_CREATE, source = \"\", \
               action = \"action_created\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, triggers = {{ \"created\" }}, rand_weight = 100 }} }}\n\
             function action_created(context, evt) \
               Record(context, evt.param1 .. \" \" .. evt.param2) end\n"
        );
        let (mut harness, _, _) = loaded(&source);
        assert_eq!(harness.log(), [format!("7 1 {PLAIN}")]);
    }

    #[test]
    fn a_kill_despawns_a_gadget_without_hp_and_raises_no_die() {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {PLAIN}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1, isOneoff = true }} }}\n\
             triggers = {{ {{ config_id = 11, name = \"died\", \
               event = EventType.EVENT_ANY_GADGET_DIE, source = \"\", \
               action = \"action_died\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, triggers = {{ \"died\" }}, rand_weight = 100 }} }}\n\
             function action_died(context, evt) Record(context, \"died \" .. evt.param1) end\n"
        );

        let (mut harness, _, gadget) = loaded(&source);
        let group = harness.world.get::<FromGroup>(gadget).unwrap().group;

        open_shen_world_group::spawn::remove_member(&mut harness.world, gadget, RemoveMode::Kill);
        harness.settle();

        assert!(harness.world.get_entity(gadget).is_err());
        assert_eq!(harness.gadget(group, 1), None);
        assert!(harness.log().is_empty());

        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.dead.is_empty());
        assert!(records.oneoff_dead.is_empty());
    }

    #[test]
    fn a_gadget_leaving_outside_the_current_suite_is_not_recorded() {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {PLAIN}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ rand_weight = 100 }}, {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        open_shen_world_group::suite::add_extra_suite(&mut harness.world, group, 2).unwrap();
        let gadget = harness.gadget(group, 1).unwrap();

        record_left(&mut harness.world, gadget);

        assert_eq!(harness.gadget(group, 1), None);
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.dead.is_empty());
    }
}
