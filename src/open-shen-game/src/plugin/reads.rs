//! The `game` imports, answered from the world of the running call through a scoped pointer.

use std::cell::Cell;
use std::ptr::NonNull;

use open_shen_ecs::prelude::{
    ActiveTeam, Entity, ObjectGuid, PlayerIndex, PlayerLevel, World, WorldLevel,
};
use open_shen_player_core::basic::profile::Profile;
use open_shen_player_quest::state::QuestState;
use open_shen_plugin_host::wit::events::{
    EntityKind as WitEntityKind, QuestState as WitQuestState,
};
use open_shen_plugin_host::wit::game::{EntityInfo, PlayerInfo};
use open_shen_plugin_host::wit::host::TimerRepeat;
use open_shen_plugin_host::wit::types::{HostError, Vec3 as WitVec3};
use open_shen_plugin_host::{GameImports, install_game_imports};
use open_shen_types::{EntityCategory, EntityId, ItemId, QuestId, Uid, Vec3};
use open_shen_world_gadget::{Gadget, Monster};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::{ConfigRef, EntityKind, PlayerOwned, Transform};
use open_shen_world_scene::ids::{InScene, entity_by_id};
use open_shen_world_scene::movement::location::PlayerLocation;
use open_shen_world_scene::scene::SceneRoot;

use super::{op, packet, script, storage, world};

/// What `entities-near` answers at most.
const NEAR_CAP: usize = 256;
/// Longer system messages, and refusal reasons, are cut here.
pub(super) const MESSAGE_CHARS: usize = 1000;

const IMPORTS: GameImports = GameImports {
    player,
    players_in_world,
    entity,
    entities_near,
    count_item,
    quest_state_of,
    run_op: op::run_op,
    send_system_message,
    set_timer,
    cancel_timer,
    player_data: storage::player_data,
    set_player_data: storage::set_player_data,
    script_call: script::call,
    send_to_client: packet::send_to_client,
    inject_from_client: packet::inject_from_client,
};

#[derive(Clone, Copy)]
struct Scope {
    world: NonNull<World>,
    plugin: usize,
}

thread_local! {
    static SCOPE: Cell<Option<Scope>> = const { Cell::new(None) };
}

/// Puts the scope back on drop, a panicking call included.
struct Restore(Option<Scope>);

impl Drop for Restore {
    fn drop(&mut self) {
        SCOPE.set(self.0);
    }
}

pub(super) fn install() {
    install_game_imports(IMPORTS);
}

/// Runs `run` with `world` readable by the imports of `plugin`'s call, and no longer.
pub(super) fn scoped<R>(world: &mut World, plugin: usize, run: impl FnOnce() -> R) -> R {
    let scope = Scope { world: NonNull::from(world), plugin };
    let _restore = Restore(SCOPE.replace(Some(scope)));

    run()
}

pub(super) fn with_world<R>(
    read: impl FnOnce(&mut World, usize) -> Result<R, HostError>,
) -> Result<R, HostError> {
    let scope = SCOPE.take().ok_or(HostError::WrongInstance)?;
    let _restore = Restore(Some(scope));
    // SAFETY: `scoped` leaves the only `&mut` unused until `run` returns, and we took the scope.
    let world = unsafe { &mut *scope.world.as_ptr() };

    read(world, scope.plugin)
}

pub(super) fn player_of(world: &World, uid: u32) -> Result<Entity, HostError> {
    world
        .resource::<PlayerIndex>()
        .get(Uid(uid))
        .ok_or(HostError::NotFound)
}

fn wit_vec(pos: Vec3) -> WitVec3 {
    WitVec3 { x: pos.x, y: pos.y, z: pos.z }
}

fn player(uid: u32) -> Result<Option<PlayerInfo>, HostError> {
    with_world(|world, _| {
        let Some(player) = world.resource::<PlayerIndex>().get(Uid(uid)) else {
            return Ok(None);
        };

        Ok(Some(player_info(world, player, uid)))
    })
}

pub(super) fn player_info(world: &World, player: Entity, uid: u32) -> PlayerInfo {
    let nickname = world
        .get::<Profile>(player)
        .map(|profile| profile.nickname.clone());
    let scene_id = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene_id.0);
    let pos = world
        .get::<PlayerLocation>(player)
        .map(|location| location.pos);
    let avatar = world
        .get::<ActiveTeam>(player)
        .and_then(|team| world.get::<ObjectGuid>(team.current));

    PlayerInfo {
        uid,
        nickname: nickname.unwrap_or_default(),
        level: world.get::<PlayerLevel>(player).map_or(0, |level| level.0),
        world_level: world.get::<WorldLevel>(player).map_or(0, |level| level.0),
        scene_id: scene_id.unwrap_or_default(),
        pos: wit_vec(pos.unwrap_or_default()),
        avatar_guid: avatar.map_or(0, |guid| guid.0.0),
    }
}

fn players_in_world() -> Result<Vec<u32>, HostError> {
    with_world(|world, _| {
        let index = world.resource::<PlayerIndex>();

        Ok(index.iter().map(|(uid, _)| uid.0).collect())
    })
}

fn entity(entity_id: u32) -> Result<Option<EntityInfo>, HostError> {
    with_world(|world, _| {
        let id = EntityId::from_raw(entity_id);
        let mut scenes = world.query::<(Entity, &SceneRoot)>();
        let scenes: Vec<Entity> = scenes.iter(world).map(|(scene, _)| scene).collect();
        let found = scenes
            .into_iter()
            .find_map(|scene| entity_by_id(world, scene, id));

        Ok(found.and_then(|entity| entity_info(world, entity)))
    })
}

fn entities_near(scene_id: u32, pos: WitVec3, radius: f32) -> Result<Vec<EntityInfo>, HostError> {
    if !radius.is_finite() || radius < 0.0 {
        return Err(HostError::InvalidArgument("radius".into()));
    }

    with_world(|world, _| {
        let center = Vec3 { x: pos.x, y: pos.y, z: pos.z };
        let mut query = world.query::<(Entity, &InScene, &Transform)>();
        let near: Vec<Entity> = query
            .iter(world)
            .filter(|(_, in_scene, _)| scene_of(world, in_scene.scene) == Some(scene_id))
            .filter(|(_, _, transform)| distance(transform.pos, center) <= radius)
            .map(|(entity, _, _)| entity)
            .take(NEAR_CAP)
            .collect();

        Ok(near
            .into_iter()
            .filter_map(|entity| entity_info(world, entity))
            .collect())
    })
}

fn distance(a: Vec3, b: Vec3) -> f32 {
    let (x, y, z) = (a.x - b.x, a.y - b.y, a.z - b.z);

    (x * x + y * y + z * z).sqrt()
}

pub(super) fn scene_of(world: &World, scene: Entity) -> Option<u32> {
    world.get::<SceneRoot>(scene).map(|root| root.id.0)
}

pub(super) fn entity_id_of(world: &World, entity: Entity) -> Option<u32> {
    world
        .get::<InScene>(entity)
        .map(|in_scene| in_scene.id.raw())
}

fn entity_info(world: &World, entity: Entity) -> Option<EntityInfo> {
    let in_scene = world.get::<InScene>(entity)?;
    let category = world.get::<EntityKind>(entity).map(|kind| kind.0);
    let config = world.get::<ConfigRef>(entity);
    let (kind, type_id) = match category {
        Some(EntityCategory::Avatar) => {
            let avatar = world.get::<open_shen_ecs::prelude::Avatar>(entity);
            (
                WitEntityKind::Avatar,
                avatar.map_or(0, |avatar| avatar.avatar_id.0),
            )
        }
        Some(EntityCategory::Monster) => {
            let monster = world.get::<Monster>(entity);
            (
                WitEntityKind::Monster,
                monster.map_or(0, |monster| monster.monster_id.0),
            )
        }
        Some(EntityCategory::Gadget) => {
            let gadget = world.get::<Gadget>(entity);
            (
                WitEntityKind::Gadget,
                gadget.map_or(0, |gadget| gadget.gadget_id.0),
            )
        }
        Some(EntityCategory::Npc) => (WitEntityKind::Npc, 0),
        _ => (WitEntityKind::Other, 0),
    };

    Some(EntityInfo {
        entity_id: in_scene.id.raw(),
        kind,
        type_id,
        scene_id: scene_of(world, in_scene.scene).unwrap_or_default(),
        pos: wit_vec(
            world
                .get::<Transform>(entity)
                .map(|transform| transform.pos)
                .unwrap_or_default(),
        ),
        group_id: config.map_or(0, |config| config.group.0),
        config_id: config.map_or(0, |config| config.config.0),
        owner: world.get::<PlayerOwned>(entity).map(|owned| owned.0.0),
    })
}

fn count_item(uid: u32, item: u32) -> Result<u32, HostError> {
    with_world(|world, _| {
        let player = player_of(world, uid)?;

        Ok(open_shen_player_core::item::count(
            world,
            player,
            ItemId(item),
        ))
    })
}

fn quest_state_of(uid: u32, quest: u32) -> Result<Option<WitQuestState>, HostError> {
    with_world(|world, _| {
        let player = player_of(world, uid)?;
        let state = open_shen_player_quest::api::state(world, player, QuestId(quest));

        Ok(wit_quest_state(state))
    })
}

pub(super) fn wit_quest_state(state: QuestState) -> Option<WitQuestState> {
    match state {
        QuestState::None => None,
        QuestState::Unstarted => Some(WitQuestState::Unstarted),
        QuestState::Unfinished => Some(WitQuestState::Unfinished),
        QuestState::Finished => Some(WitQuestState::Finished),
        QuestState::Failed => Some(WitQuestState::Failed),
    }
}

#[cfg(feature = "feature-social")]
fn send_system_message(uid: u32, text: String) -> Result<(), HostError> {
    with_world(|world, _| {
        let player = player_of(world, uid)?;
        let text: String = text.chars().take(MESSAGE_CHARS).collect();
        open_shen_feature_social::chat::contact::reply(world, player, &text);

        Ok(())
    })
}

#[cfg(not(feature = "feature-social"))]
fn send_system_message(_: u32, _: String) -> Result<(), HostError> {
    Err(HostError::Unavailable(
        "this game is built without chat, so it sends no system messages".into(),
    ))
}

fn set_timer(delay_ms: u64, repeat: TimerRepeat, tag: u64) -> Result<u64, HostError> {
    with_world(|world, plugin| world::set_timer(world, plugin, delay_ms, repeat, tag))
}

fn cancel_timer(id: u64) {
    let _ = with_world(|world, plugin| {
        world::cancel_timer(world, plugin, id);
        Ok(())
    });
}
