use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_proto::Packet;
use open_shen_proto::game::{
    AnimatorParameterValueInfoPair, AvatarChangeCostumeNotify, AvatarChangeTraceEffectNotify,
    AvatarEnterSceneInfo, EntityAuthorityInfo, EntityClientData, EntityClientExtraInfo,
    EntityRendererChangedInfo, InterpolateMoveInfo, MPLevelEntityInfo, MotionInfo, MotionState,
    PlayerEnterSceneNotify, ProtEntityType, SceneEntityAiInfo, SceneEntityInfo,
    ScenePlayerLocationNotify, SceneTeamAvatar, TeamEnterSceneInfo, Vector3Int, scene_entity_info,
    scene_gadget_info,
};
use open_shen_types::{DungeonId, Guid, LifeState, SceneId, Vec3};

use crate::entity::{BornPos, EntityKind, Motion, Transform};
use crate::ids::InScene;
use crate::peer::Peer;
use crate::team::notify::scene_team_update;
use crate::team::{GunIds, OnField};

pub type EntityInfoFn = fn(&World, Entity, &mut SceneEntityInfo);

/// Free functions crates above this one register in their `init_world`, run in that order.
#[derive(Resource, Default)]
pub struct InfoHooks {
    pub entity: Vec<EntityInfoFn>,
    pub avatar_enter: Vec<fn(&World, Entity, &mut AvatarEnterSceneInfo)>,
    pub team_avatar: Vec<fn(&World, Entity, &mut SceneTeamAvatar)>,
    pub team_enter: Vec<fn(&World, Entity, &mut TeamEnterSceneInfo)>,
    pub mp_level_enter: Vec<fn(&World, Entity, &mut MPLevelEntityInfo)>,
    /// Run on a copy of the list right after a server-owned entity spawns.
    pub spawned: Vec<fn(&mut World, Entity, ServerEntity)>,
    /// Run on each avatar right after it gains `InScene`.
    pub avatar_entered: Vec<fn(&mut World, Entity)>,
    /// Asked for each field avatar on a full entry. Sent after `PlayerGameTimeNotify`.
    pub entry_avatar_rows: Vec<fn(&World, Entity) -> Option<Packet>>,
    /// Run on each avatar right before it loses `InScene`.
    pub avatar_left: Vec<fn(&mut World, Entity)>,
    /// Run on an avatar hidden while it stays in the scene.
    pub avatar_hidden: Vec<fn(&mut World, Entity)>,
    /// Run on a leaving player after its avatars disappear, while they still hold the field.
    pub player_leaving: Vec<fn(&mut World, Entity)>,
    /// Run on each non-avatar before its disappear goes out.
    pub leaving: Vec<fn(&mut World, Entity)>,
    /// Asked for each leaving entity: what leaves in the same disappear, as `onBeforeLeaveScene`.
    pub leaving_with: Vec<fn(&World, Entity) -> Vec<Entity>>,
    /// Run by `despawn_scene` while the scene and its members still exist.
    pub despawning: Vec<fn(&mut World, Entity)>,
    /// Asked by `begin_transfer` for the destination scene. One false refuses with `FAIL`.
    pub may_enter: Vec<fn(&World, Entity, SceneId) -> bool>,
    /// Run on the player at `SceneInitFinishReq` before its field avatars are placed.
    pub joining: Vec<fn(&mut World, Entity, SceneId)>,
    /// Run on the player at `SceneInitFinishReq` after its field avatars are placed.
    pub joined: Vec<fn(&mut World, Entity)>,
    /// Asked for the dungeon of the destination scene of a `PlayerEnterSceneNotify`.
    pub dungeon_id: Vec<fn(&World, Entity) -> Option<DungeonId>>,
    /// Run on each `PlayerEnterSceneNotify` with its destination scene before it goes out.
    pub enter_notify: Vec<fn(&World, Entity, &mut PlayerEnterSceneNotify)>,
    /// Asked by a non-avatar force sync. One false refuses it.
    pub movable: Vec<fn(&World, Entity) -> bool>,
    /// One true drops the current avatar's own move.
    pub dead: Vec<fn(&World, Entity) -> bool>,
    /// Run on each scene's `ScenePlayerLocationNotify` after its players are listed.
    pub scene_locations: Vec<fn(&World, Entity, &mut ScenePlayerLocationNotify)>,
    /// Run before a team change's `SceneTeamUpdateNotify` is built.
    pub team_changed: Vec<fn(&mut World)>,
    /// Run right after that update is queued, or after the entry burst that may carry it.
    pub team_updated: Vec<fn(&mut World)>,
    /// Run on a scene whose level entity configs changed after its spawn.
    pub level_configs_changed: Vec<fn(&mut World, Entity)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerEntity {
    Scene,
    Team,
    MpLevel,
}

/// A hook reading a component the entity lacks writes nothing.
pub fn build_entity_info(world: &World, entity: Entity) -> SceneEntityInfo {
    let transform = world.get::<Transform>(entity).copied().unwrap_or_default();
    let motion = world.get::<Motion>(entity).copied().unwrap_or_default();
    let mut info = SceneEntityInfo {
        motion_info: Some(MotionInfo {
            pos: Some(to_vector(transform.pos)),
            rot: Some(to_vector(transform.rot)),
            speed: Some(to_vector(motion.speed)),
            state: motion.state,
            ..MotionInfo::default()
        }),
        life_state: LifeState::Alive.code(),
        last_move_scene_time_ms: motion.last_scene_time_ms,
        last_move_reliable_seq: motion.last_reliable_seq,
        // This one pair goes out even with no parameter.
        animator_para_list: vec![AnimatorParameterValueInfoPair::default()],
        entity_client_data: Some(EntityClientData::default()),
        entity_authority_info: Some(authority_info(world, entity)),
        ..SceneEntityInfo::default()
    };

    if let Some(kind) = world.get::<EntityKind>(entity) {
        info.entity_type = ProtEntityType(i32::from(kind.0.code()));
    }

    if let Some(in_scene) = world.get::<InScene>(entity) {
        info.entity_id = in_scene.id.raw();
    }

    if let Some(avatar) = world.get::<AvatarSceneInfo>(entity) {
        let mut avatar = avatar.0.clone();
        let owner = owner_of(world, entity).map(|(player, _)| player);
        if let Some(peer) = owner.and_then(|player| world.get::<Peer>(player)) {
            avatar.peer_id = peer.0.0;
        }

        if let (Some(weapon), Some(field)) = (avatar.weapon.as_mut(), world.get::<OnField>(entity))
        {
            weapon.entity_id = field.weapon_id.raw();
        }

        let ids = world.get::<GunIds>(entity);
        for gun in &mut avatar.tps_weapon_list {
            if let Some(id) = ids.and_then(|ids| ids.0.get(&Guid(gun.guid))) {
                gun.entity_id = id.raw();
            }
        }

        info.entity = Some(scene_entity_info::Entity::Avatar(avatar));
    }

    for hook in &world.resource::<InfoHooks>().entity {
        hook(world, entity, &mut info);
    }

    if info.entity_id != 0 && carries_int_motion(&info) {
        info.interpolate_move_info = Some(int_motion(info.entity_id, transform, motion.state));
    }

    info
}

/// Every entity's AI is open at its born pos, the anchor at 0.
fn authority_info(world: &World, entity: Entity) -> EntityAuthorityInfo {
    let born = world
        .get::<BornPos>(entity)
        .map_or(Vec3::ZERO, |born| born.0);
    let ai_info = SceneEntityAiInfo {
        is_ai_open: true,
        born_pos: Some(to_vector(born)),
        ..SceneEntityAiInfo::default()
    };
    let client_extra_info = EntityClientExtraInfo {
        skill_anchor_position: Some(to_vector(Vec3::ZERO)),
        ..EntityClientExtraInfo::default()
    };

    EntityAuthorityInfo {
        renderer_changed_info: Some(EntityRendererChangedInfo::default()),
        ai_info: Some(ai_info),
        born_pos: Some(to_vector(born)),
        client_extra_info: Some(client_extra_info),
        ..EntityAuthorityInfo::default()
    }
}

/// The gadget appears that fill `interpolate_move_info`.
///
/// Other gadgets go without.
fn carries_int_motion(info: &SceneEntityInfo) -> bool {
    use scene_entity_info::Entity;
    use scene_gadget_info::Content;

    match &info.entity {
        Some(Entity::Avatar(_) | Entity::Monster(_) | Entity::Npc(_)) => true,
        Some(Entity::Gadget(gadget)) => matches!(
            gadget.content,
            Some(Content::VehicleInfo(_) | Content::TrifleItem(_))
        ),
        None => false,
    }
}

fn int_motion(entity_id: u32, transform: Transform, state: MotionState) -> InterpolateMoveInfo {
    InterpolateMoveInfo {
        entity_id,
        pos: Some(to_thousandths(transform.pos)),
        rot: Some(to_thousandths(transform.rot)),
        state,
        ..InterpolateMoveInfo::default()
    }
}

fn to_thousandths(v: Vec3) -> Vector3Int {
    let thousandths = |value: f32| (value * 1000.0).round() as i32;
    Vector3Int {
        x: thousandths(v.x),
        y: thousandths(v.y),
        z: thousandths(v.z),
        ..Vector3Int::default()
    }
}

pub(crate) fn run_spawned_hooks(world: &mut World, entity: Entity, kind: ServerEntity) {
    let hooks = world.resource::<InfoHooks>().spawned.clone();
    for hook in hooks {
        hook(world, entity, kind);
    }
}

pub(crate) fn run_avatar_entered_hooks(world: &mut World, avatar: Entity) {
    let hooks = world.resource::<InfoHooks>().avatar_entered.clone();
    for hook in hooks {
        hook(world, avatar);
    }
}

pub(crate) fn run_avatar_left_hooks(world: &mut World, avatar: Entity) {
    let hooks = world.resource::<InfoHooks>().avatar_left.clone();
    for hook in hooks {
        hook(world, avatar);
    }
}

pub(crate) fn run_avatar_hidden_hooks(world: &mut World, avatar: Entity) {
    let hooks = world.resource::<InfoHooks>().avatar_hidden.clone();
    for hook in hooks {
        hook(world, avatar);
    }
}

pub(crate) fn run_leaving_hooks(world: &mut World, entity: Entity) {
    let hooks = world.resource::<InfoHooks>().leaving.clone();
    for hook in hooks {
        // A hook running Lua can take the entity out in a nested despawn.
        if world.get::<InScene>(entity).is_none() {
            return;
        }
        hook(world, entity);
    }
}

/// On every avatar: the costume and trace effect the scene was last told about.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShownLook {
    pub costume_id: u32,
    pub trace_effect_id: u32,
}

/// Resends an avatar's look when its `AvatarSceneInfo` changes, off-field avatars too.
pub(crate) fn sync_avatar_look(world: &mut World, avatars: &mut QueryState<LookQuery, LookFilter>) {
    let changed: Vec<(Entity, ShownLook, Option<ShownLook>)> = avatars
        .iter(world)
        .map(|(avatar, info, shown)| {
            let look = ShownLook {
                costume_id: info.0.costume_id,
                trace_effect_id: info.0.trace_effect_id,
            };
            (avatar, look, shown.copied())
        })
        .collect();
    for (avatar, look, shown) in changed {
        if shown == Some(look) {
            continue;
        }

        world.entity_mut(avatar).insert(look);
        let Some(shown) = shown else {
            continue;
        };

        if shown.costume_id != look.costume_id {
            let notify = AvatarChangeCostumeNotify {
                entity_info: Some(build_entity_info(world, avatar)),
                ..AvatarChangeCostumeNotify::default()
            };
            send(world, Recipient::World { except: None }, notify);
        }

        // Newer than 3.4, so it is sent with the costume change.
        if shown.trace_effect_id != look.trace_effect_id {
            let notify = AvatarChangeTraceEffectNotify {
                entity_info: Some(build_entity_info(world, avatar)),
                ..AvatarChangeTraceEffectNotify::default()
            };
            send(world, Recipient::World { except: None }, notify);
        }
    }
}

type LookQuery = (Entity, &'static AvatarSceneInfo, Option<&'static ShownLook>);
type LookFilter = Changed<AvatarSceneInfo>;

/// The system set holding `sync_team_resonance`.
///
/// An embryo change must run before it or the resend goes out stale.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, SystemSet)]
pub struct ResonanceResend;

/// On every avatar whose resonance list was seen: the ids the scene was last told about.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ShownResonances(Vec<u32>);

/// Resends the scene team on a resonance change.
///
/// 7.2 trims `TeamResonanceChangeNotify`, so the team carries it.
pub(crate) fn sync_team_resonance(
    world: &mut World,
    avatars: &mut QueryState<ResonanceQuery, LookFilter>,
) {
    let changed: Vec<(Entity, Vec<u32>, bool)> = avatars
        .iter(world)
        .filter(|(_, info, shown, _)| {
            shown.map_or(&[][..], |shown| &shown.0) != info.0.team_resonance_list
        })
        .map(|(avatar, info, _, on_field)| (avatar, info.0.team_resonance_list.clone(), on_field))
        .collect();
    let mut resend = false;
    for (avatar, list, on_field) in changed {
        world.entity_mut(avatar).insert(ShownResonances(list));
        resend |= on_field;
    }

    if !resend {
        return;
    }

    let notify = scene_team_update(world);
    send(world, Recipient::World { except: None }, notify);
}

type ResonanceQuery = (
    Entity,
    &'static AvatarSceneInfo,
    Option<&'static ShownResonances>,
    Has<InScene>,
);

/// The `team_changed` hooks: what the next `SceneTeamUpdateNotify` carries is rebuilt first.
pub(crate) fn run_team_changed(world: &mut World) {
    for hook in world.resource::<InfoHooks>().team_changed.clone() {
        hook(world);
    }
}

/// The `team_updated` hooks: whatever must follow the team change's update.
pub(crate) fn run_team_updated(world: &mut World) {
    for hook in world.resource::<InfoHooks>().team_updated.clone() {
        hook(world);
    }
}

/// Every field avatar's list as just told, so `sync_team_resonance` sends no second update.
pub(crate) fn mark_resonances_shown(world: &mut World) {
    let mut field = world.query_filtered::<(Entity, &AvatarSceneInfo), With<OnField>>();
    let shown: Vec<(Entity, Vec<u32>)> = field
        .iter(world)
        .map(|(avatar, info)| (avatar, info.0.team_resonance_list.clone()))
        .collect();
    for (avatar, list) in shown {
        world.entity_mut(avatar).insert(ShownResonances(list));
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::{EntityCategory, Uid, Vec3};

    use super::*;
    use crate::scene::SceneRoot;
    use crate::testing;

    #[derive(Resource, Default)]
    struct Order(Vec<&'static str>);

    fn first(world: &World, _: Entity, info: &mut SceneEntityInfo) {
        info.name = format!("{}first", world.resource::<Order>().0.len());
    }

    fn second(_: &World, _: Entity, info: &mut SceneEntityInfo) {
        info.name.push_str(",second");
    }

    fn mark_scene(world: &mut World, entity: Entity, kind: ServerEntity) {
        assert_eq!(kind, ServerEntity::Scene);
        assert!(world.get::<SceneRoot>(entity).is_some());
        world.resource_mut::<Order>().0.push("spawned");
    }

    fn count_members(world: &mut World, scene: Entity) {
        assert!(world.get::<SceneRoot>(scene).is_some());
        let mut members = world.query::<&InScene>();
        let held = members
            .iter(world)
            .filter(|in_scene| in_scene.scene == scene);
        if held.count() == 1 {
            world.resource_mut::<Order>().0.push("despawning");
        }
    }

    fn costume(world: &mut World, avatar: Entity, costume_id: u32, trace_effect_id: u32) {
        let mut info = world.get_mut::<AvatarSceneInfo>(avatar).unwrap();
        info.0.costume_id = costume_id;
        info.0.trace_effect_id = trace_effect_id;
    }

    #[test]
    fn an_avatar_shows_its_weapon_under_the_id_reserved_on_the_field() {
        use open_shen_proto::game::SceneWeaponInfo;

        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let avatar = crate::team::current_avatar(&harness.world, owner).unwrap();
        let weapon_id = harness.world.get::<OnField>(avatar).unwrap().weapon_id;
        harness
            .world
            .get_mut::<AvatarSceneInfo>(avatar)
            .unwrap()
            .0
            .weapon = Some(SceneWeaponInfo { guid: 5, ..SceneWeaponInfo::default() });

        let info = build_entity_info(&harness.world, avatar);

        let Some(scene_entity_info::Entity::Avatar(shown)) = info.entity else {
            panic!("no avatar info");
        };

        assert_eq!(shown.weapon.unwrap().entity_id, weapon_id.raw());
    }

    /// The entity id of each gun the avatar's info shows.
    fn shown_guns(world: &World, avatar: Entity) -> Vec<u32> {
        let info = build_entity_info(world, avatar);
        let Some(scene_entity_info::Entity::Avatar(shown)) = info.entity else {
            panic!("no avatar info");
        };

        shown
            .tps_weapon_list
            .iter()
            .map(|gun| gun.entity_id)
            .collect()
    }

    #[test]
    fn a_shooter_s_guns_each_show_an_id_of_their_own_until_it_leaves_the_field() {
        use open_shen_proto::game::SceneWeaponInfo;
        use open_shen_types::Vec3;

        use crate::enter::membership::{reserve_gun_ids, take_off_field};
        use crate::ids::EntityIdAlloc;

        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let gun = |guid| SceneWeaponInfo { guid, ..SceneWeaponInfo::default() };
        let mut info = harness.world.get_mut::<AvatarSceneInfo>(avatar).unwrap();
        info.0.tps_weapon_list = vec![gun(5), gun(6)];
        let weapon = harness.world.get::<OnField>(avatar).unwrap().weapon_id;

        reserve_gun_ids(&mut harness.world, scene, avatar).unwrap();

        let shown = shown_guns(&harness.world, avatar);
        assert_eq!(shown.len(), 2);
        assert!(!shown.contains(&0) && !shown.contains(&weapon.raw()));
        assert_ne!(shown[0], shown[1]);

        take_off_field(&mut harness.world, avatar, scene);
        assert_eq!(shown_guns(&harness.world, avatar), [0, 0]);
        let alloc = harness.world.get::<EntityIdAlloc>(scene).unwrap();
        assert_eq!(alloc.reserved_len(), 0);
    }

    #[test]
    fn a_change_of_guns_keeps_the_id_of_the_gun_that_stays() {
        use open_shen_proto::game::SceneWeaponInfo;
        use open_shen_types::Vec3;

        use crate::enter::membership::take_off_field;
        use crate::ids::EntityIdAlloc;
        use crate::team::renew_gun_ids;

        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let world = &mut harness.world;
        let list = |world: &mut World, guids: [u64; 2]| {
            let guns = guids.map(|guid| SceneWeaponInfo { guid, ..SceneWeaponInfo::default() });
            let mut info = world.get_mut::<AvatarSceneInfo>(avatar).unwrap();
            info.0.tps_weapon_list = guns.into();
            renew_gun_ids(world, avatar).unwrap();
        };

        list(world, [5, 6]);
        let before = shown_guns(world, avatar);
        list(world, [7, 5]);
        let after = shown_guns(world, avatar);

        assert_eq!(after[1], before[0]);
        assert!(!before.contains(&after[0]) && after[0] != 0);
        take_off_field(world, avatar, scene);
        let alloc = world.get::<EntityIdAlloc>(scene).unwrap();
        assert_eq!(alloc.reserved_len(), 0);
    }

    #[test]
    fn entity_info_hooks_run_in_registration_order() {
        let mut harness = testing::harness();
        harness.world.init_resource::<Order>();
        let mut hooks = harness.world.resource_mut::<InfoHooks>();
        hooks.entity.push(first);
        hooks.entity.push(second);
        let scene = harness.big_world();
        let monster = harness.spawn_in(scene, EntityCategory::Monster, Vec3::new(1.0, 2.0, 3.0));
        harness.world.entity_mut(monster).insert((
            BornPos(Vec3::new(4.0, 5.0, 6.0)),
            Motion { last_scene_time_ms: 77, ..Motion::default() },
        ));

        let info = build_entity_info(&harness.world, monster);
        assert_eq!(info.name, "0first,second");
        assert_eq!(info.entity_type, ProtEntityType::MONSTER);
        assert_eq!(
            info.entity_id,
            harness.world.get::<InScene>(monster).unwrap().id.raw()
        );
        assert_eq!(info.life_state, 1);
        assert_eq!(info.last_move_scene_time_ms, 77);
        let pos = info.motion_info.unwrap().pos.unwrap();
        assert_eq!((pos.x, pos.y, pos.z), (1.0, 2.0, 3.0));
        let born = info.entity_authority_info.unwrap().born_pos.unwrap();
        assert_eq!((born.x, born.y, born.z), (4.0, 5.0, 6.0));
    }

    #[test]
    fn every_appear_carries_the_official_entity_base_with_its_ai_open_at_the_born_pos() {
        use open_shen_proto::game::{
            AnimatorParameterValueInfoPair, EntityClientData, EntityClientExtraInfo,
            EntityRendererChangedInfo, SceneEntityAiInfo,
        };

        let mut harness = testing::harness();
        let scene = harness.big_world();
        let npc = harness.spawn_in(scene, EntityCategory::Npc, Vec3::ZERO);
        harness
            .world
            .entity_mut(npc)
            .insert(BornPos(Vec3::new(4.0, 5.0, 6.0)));

        let info = build_entity_info(&harness.world, npc);

        let born = Some(to_vector(Vec3::new(4.0, 5.0, 6.0)));
        let authority = info.entity_authority_info.unwrap();
        assert_eq!(authority.born_pos, born);
        let ai = SceneEntityAiInfo {
            is_ai_open: true,
            born_pos: born,
            ..SceneEntityAiInfo::default()
        };

        assert_eq!(authority.ai_info, Some(ai));
        let extra = EntityClientExtraInfo {
            skill_anchor_position: Some(to_vector(Vec3::ZERO)),
            ..EntityClientExtraInfo::default()
        };

        assert_eq!(authority.client_extra_info, Some(extra));
        let renderer = EntityRendererChangedInfo::default();
        assert_eq!(authority.renderer_changed_info, Some(renderer));
        assert_eq!(info.entity_client_data, Some(EntityClientData::default()));
        let pair = AnimatorParameterValueInfoPair::default();
        assert_eq!(info.animator_para_list, [pair]);
    }

    #[test]
    fn an_avatar_appears_born_at_the_origin_with_its_ai_open() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::new(7.0, 8.0, 9.0));

        let info = build_entity_info(&harness.world, avatar);

        let authority = info.entity_authority_info.unwrap();
        let origin = Some(to_vector(Vec3::ZERO));
        assert_eq!(authority.born_pos, origin);
        let ai = authority.ai_info.unwrap();
        assert!(ai.is_ai_open);
        assert_eq!(ai.born_pos, origin);
    }

    fn as_monster(_: &World, _: Entity, info: &mut SceneEntityInfo) {
        info.entity = Some(scene_entity_info::Entity::Monster(Default::default()));
    }

    #[test]
    fn a_monster_appear_carries_its_int_motion_under_its_entity_id() {
        let mut harness = testing::harness();
        harness
            .world
            .resource_mut::<InfoHooks>()
            .entity
            .push(as_monster);
        let scene = harness.big_world();
        let monster = harness.spawn_in(scene, EntityCategory::Monster, Vec3::new(1.5, 2.0, -3.25));

        let info = build_entity_info(&harness.world, monster);
        let motion = info.interpolate_move_info.unwrap();
        assert_eq!(motion.entity_id, info.entity_id);
        let pos = motion.pos.unwrap();
        assert_eq!((pos.x, pos.y, pos.z), (1500, 2000, -3250));
    }

    #[test]
    fn int_motion_carries_position_and_rotation_in_thousandths() {
        let transform = Transform {
            pos: Vec3::new(1831.932, 234.387, -931.851),
            rot: Vec3::new(0.0, 90.0, 359.9996),
        };

        let motion = int_motion(5, transform, MotionState::STANDBY);
        let expected = InterpolateMoveInfo {
            entity_id: 5,
            pos: Some(Vector3Int {
                x: 1_831_932,
                y: 234_387,
                z: -931_851,
                ..Vector3Int::default()
            }),
            rot: Some(Vector3Int {
                x: 0,
                y: 90_000,
                z: 360_000,
                ..Vector3Int::default()
            }),
            state: MotionState::STANDBY,
            ..InterpolateMoveInfo::default()
        };

        assert_eq!(motion, expected);
    }

    #[test]
    fn avatars_monsters_npcs_vehicles_and_items_carry_the_int_motion() {
        use open_shen_proto::game::{Item, SceneGadgetInfo, VehicleInfo, WorktopInfo};
        use scene_entity_info::Entity;
        use scene_gadget_info::Content;

        let gadget = |content| {
            Some(Entity::Gadget(SceneGadgetInfo {
                content,
                ..SceneGadgetInfo::default()
            }))
        };

        let carries =
            |entity| carries_int_motion(&SceneEntityInfo { entity, ..SceneEntityInfo::default() });

        assert!(carries(Some(Entity::Avatar(Default::default()))));
        assert!(carries(Some(Entity::Monster(Default::default()))));
        assert!(carries(Some(Entity::Npc(Default::default()))));
        assert!(carries(gadget(Some(Content::VehicleInfo(
            VehicleInfo::default()
        )))));
        assert!(carries(gadget(Some(Content::TrifleItem(Item::default())))));
        assert!(!carries(gadget(Some(Content::Worktop(
            WorktopInfo::default()
        )))));
        assert!(!carries(gadget(None)));
        assert!(!carries(None));
    }

    #[test]
    fn avatar_info_carries_the_owner_peer() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.add_player(Uid(20));
        let avatar = harness.field_avatar(Uid(20), scene, Vec3::ZERO);

        let info = build_entity_info(&harness.world, avatar);
        let Some(scene_entity_info::Entity::Avatar(avatar_info)) = info.entity else {
            panic!("no avatar member");
        };

        assert_eq!(avatar_info.peer_id, 2);
        assert_eq!(info.entity_type, ProtEntityType::AVATAR);
    }

    #[test]
    fn avatar_info_carries_the_trace_effect_and_weapon_skin() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let mut info = harness.world.get_mut::<AvatarSceneInfo>(avatar).unwrap();
        info.0.trace_effect_id = 801;
        info.0.weapon_skin_id = 902;
        info.0.costume_id = 203;

        let built = build_entity_info(&harness.world, avatar);
        let Some(scene_entity_info::Entity::Avatar(avatar_info)) = built.entity else {
            panic!("no avatar member");
        };

        assert_eq!(
            (
                avatar_info.trace_effect_id,
                avatar_info.weapon_skin_id,
                avatar_info.costume_id
            ),
            (801, 902, 203)
        );
    }

    #[test]
    fn spawned_hooks_run_after_a_scene_spawns() {
        let mut harness = testing::harness();
        harness.world.init_resource::<Order>();
        harness
            .world
            .resource_mut::<InfoHooks>()
            .spawned
            .push(mark_scene);
        harness.big_world();
        assert_eq!(harness.world.resource::<Order>().0, ["spawned"]);
    }

    #[test]
    fn despawning_hooks_run_while_the_scene_members_exist() {
        let mut harness = testing::harness();
        harness.world.init_resource::<Order>();
        harness
            .world
            .resource_mut::<InfoHooks>()
            .despawning
            .push(count_members);
        let scene = harness.big_world();
        let monster = harness.spawn_in(scene, EntityCategory::Monster, Vec3::ZERO);

        crate::scene::despawn_scene(&mut harness.world, scene);
        assert_eq!(harness.world.resource::<Order>().0, ["despawning"]);
        assert!(harness.world.get_entity(monster).is_err());
    }

    #[test]
    fn a_costume_change_on_a_field_avatar_sends_one_notify() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        harness.settle();
        harness.sent::<AvatarChangeCostumeNotify>();

        costume(&mut harness.world, avatar, 203, 0);
        harness.settle();
        let sent = harness.sent::<AvatarChangeCostumeNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::World { except: None });
        let Some(scene_entity_info::Entity::Avatar(info)) =
            sent[0].1.entity_info.clone().unwrap().entity
        else {
            panic!("no avatar member");
        };

        assert_eq!(info.costume_id, 203);
        assert_eq!(
            harness.world.get::<ShownLook>(avatar),
            Some(&ShownLook { costume_id: 203, trace_effect_id: 0 })
        );
    }

    #[test]
    fn a_trace_effect_change_sends_one_trace_effect_notify_and_no_costume_notify() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        harness.settle();
        harness.sent::<AvatarChangeCostumeNotify>();
        harness.sent::<AvatarChangeTraceEffectNotify>();

        costume(&mut harness.world, avatar, 0, 801);
        harness.settle();
        assert!(harness.sent::<AvatarChangeCostumeNotify>().is_empty());
        let sent = harness.sent::<AvatarChangeTraceEffectNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::World { except: None });
        let Some(scene_entity_info::Entity::Avatar(info)) =
            sent[0].1.entity_info.clone().unwrap().entity
        else {
            panic!("no avatar member");
        };

        assert_eq!(info.trace_effect_id, 801);
    }

    #[test]
    fn a_costume_and_trace_effect_change_together_sends_each_notify_once() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        harness.settle();
        harness.sent::<AvatarChangeCostumeNotify>();
        harness.sent::<AvatarChangeTraceEffectNotify>();

        costume(&mut harness.world, avatar, 203, 801);
        harness.settle();
        assert_eq!(harness.sent::<AvatarChangeCostumeNotify>().len(), 1);
        assert_eq!(harness.sent::<AvatarChangeTraceEffectNotify>().len(), 1);
    }

    #[test]
    fn an_unrelated_avatar_info_change_sends_nothing() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        harness.settle();
        harness.sent::<AvatarChangeCostumeNotify>();

        harness
            .world
            .get_mut::<AvatarSceneInfo>(avatar)
            .unwrap()
            .0
            .wearing_flycloak_id = 140002;
        harness.settle();
        assert!(harness.sent::<AvatarChangeCostumeNotify>().is_empty());
    }

    #[test]
    fn an_off_field_costume_change_sends_one_notify_too() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        harness.settle();
        harness.world.entity_mut(avatar).remove::<InScene>();
        harness.sent::<AvatarChangeCostumeNotify>();

        costume(&mut harness.world, avatar, 203, 801);
        harness.settle();
        let sent = harness.sent::<AvatarChangeCostumeNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::World { except: None });
        let Some(scene_entity_info::Entity::Avatar(info)) =
            sent[0].1.entity_info.clone().unwrap().entity
        else {
            panic!("no avatar member");
        };

        assert_eq!(info.costume_id, 203);
        assert_eq!(
            harness.world.get::<ShownLook>(avatar),
            Some(&ShownLook { costume_id: 203, trace_effect_id: 801 })
        );
    }

    fn resonances(world: &mut World, avatar: Entity, ids: &[u32]) {
        let mut info = world.get_mut::<AvatarSceneInfo>(avatar).unwrap();
        info.0.team_resonance_list = ids.to_vec();
    }

    #[test]
    fn a_field_avatars_resonance_change_resends_the_scene_team() {
        use open_shen_proto::game::SceneTeamUpdateNotify;

        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        harness.settle();
        harness.sent::<SceneTeamUpdateNotify>();

        resonances(&mut harness.world, avatar, &[10301]);
        harness.settle();
        let sent = harness.sent::<SceneTeamUpdateNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::World { except: None });
        let shown = sent[0].1.scene_team_avatar_list[0]
            .scene_entity_info
            .clone();
        let Some(scene_entity_info::Entity::Avatar(info)) = shown.unwrap().entity else {
            panic!("no avatar member");
        };

        assert_eq!(info.team_resonance_list, [10301]);

        harness
            .world
            .get_mut::<AvatarSceneInfo>(avatar)
            .unwrap()
            .0
            .costume_id = 203;
        harness.settle();
        assert!(harness.sent::<SceneTeamUpdateNotify>().is_empty());
    }

    #[test]
    fn an_off_field_resonance_change_sends_nothing() {
        use open_shen_proto::game::SceneTeamUpdateNotify;

        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        harness.settle();
        harness.world.entity_mut(avatar).remove::<InScene>();

        resonances(&mut harness.world, avatar, &[10301]);
        harness.settle();
        assert!(harness.sent::<SceneTeamUpdateNotify>().is_empty());
    }
}
