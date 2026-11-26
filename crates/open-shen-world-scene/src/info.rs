use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_proto::Packet;
use open_shen_proto::game::{
    AvatarChangeCostumeNotify, AvatarChangeTraceEffectNotify, AvatarEnterSceneInfo,
    EntityAuthorityInfo, MPLevelEntityInfo, MotionInfo, ProtEntityType, SceneEntityInfo,
    ScenePlayerLocationNotify, SceneTeamAvatar, TeamEnterSceneInfo, scene_entity_info,
};
use open_shen_types::{DungeonId, LifeState, SceneId};

use crate::entity::{BornPos, EntityKind, Motion, Transform};
use crate::ids::InScene;
use crate::peer::Peer;
use crate::team::OnField;
use crate::team::notify::scene_team_update;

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
    /// Run on each avatar right after it gains `InScene`, as official `addAvatarAndWeaponEntity`.
    pub avatar_entered: Vec<fn(&mut World, Entity)>,
    /// Asked for each field avatar on a full entry; sent after `PlayerGameTimeNotify`.
    pub entry_avatar_rows: Vec<fn(&World, Entity) -> Option<Packet>>,
    /// Run on each avatar right before it loses `InScene`, as official `delAvatarAndWeaponEntity`.
    pub avatar_left: Vec<fn(&mut World, Entity)>,
    /// Run on a leaving player after its avatars disappear, while they still hold the field.
    pub player_leaving: Vec<fn(&mut World, Entity)>,
    /// Run on each non-avatar before its disappear goes out, as official `onBeforeLeaveScene`.
    pub leaving: Vec<fn(&mut World, Entity)>,
    /// Asked for each leaving entity: what leaves in the same disappear, as `onBeforeLeaveScene`.
    pub leaving_with: Vec<fn(&World, Entity) -> Vec<Entity>>,
    /// Run by `despawn_scene` while the scene and its members still exist.
    pub despawning: Vec<fn(&mut World, Entity)>,
    /// Asked by `begin_transfer` for the destination scene; one false refuses with `FAIL`.
    pub may_enter: Vec<fn(&World, Entity, SceneId) -> bool>,
    /// Run on the player at `SceneInitFinishReq` before its field avatars are placed.
    pub joining: Vec<fn(&mut World, Entity, SceneId)>,
    /// Run on the player at `SceneInitFinishReq` after its field avatars are placed.
    pub joined: Vec<fn(&mut World, Entity)>,
    /// Asked for the dungeon of the destination scene of a `PlayerEnterSceneNotify`.
    pub dungeon_id: Vec<fn(&World, Entity) -> Option<DungeonId>>,
    /// Official `Entity::isMovable`, asked by a non-avatar force sync; one false refuses it.
    pub movable: Vec<fn(&World, Entity) -> bool>,
    /// Run on each scene's `ScenePlayerLocationNotify` after its players are listed.
    pub scene_locations: Vec<fn(&World, Entity, &mut ScenePlayerLocationNotify)>,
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
        entity_authority_info: Some(EntityAuthorityInfo {
            born_pos: world.get::<BornPos>(entity).map(|born| to_vector(born.0)),
            ..EntityAuthorityInfo::default()
        }),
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
        info.entity = Some(scene_entity_info::Entity::Avatar(avatar));
    }
    for hook in &world.resource::<InfoHooks>().entity {
        hook(world, entity, &mut info);
    }
    info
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

pub(crate) fn run_leaving_hooks(world: &mut World, entity: Entity) {
    let hooks = world.resource::<InfoHooks>().leaving.clone();
    for hook in hooks {
        hook(world, entity);
    }
}

/// On every avatar: the costume and trace effect the scene was last told about.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShownLook {
    pub costume_id: u32,
    pub trace_effect_id: u32,
}

/// React schedule, on `Changed<AvatarSceneInfo>`; official notifies off-field avatars too.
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

        // Newer than 3.4, so it follows official `notifyCostumeChange`.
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

/// On every avatar whose resonance list was seen: the ids the scene was last told about.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ShownResonances(Vec<u32>);

/// React schedule; resends the scene team, as 7.2 trims official `TeamResonanceChangeNotify`.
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

#[cfg(test)]
mod tests {
    use open_shen_types::{EntityCategory, Uid, Vec3};

    use super::*;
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
        assert!(world.get::<crate::scene::SceneRoot>(entity).is_some());
        world.resource_mut::<Order>().0.push("spawned");
    }

    fn count_members(world: &mut World, scene: Entity) {
        assert!(world.get::<crate::scene::SceneRoot>(scene).is_some());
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
        let weapon_id = harness
            .world
            .get::<crate::team::OnField>(avatar)
            .unwrap()
            .weapon_id;
        harness
            .world
            .get_mut::<AvatarSceneInfo>(avatar)
            .unwrap()
            .0
            .weapon = Some(SceneWeaponInfo {
            guid: 5,
            ..SceneWeaponInfo::default()
        });

        let info = build_entity_info(&harness.world, avatar);

        let Some(scene_entity_info::Entity::Avatar(shown)) = info.entity else {
            panic!("no avatar info");
        };
        assert_eq!(shown.weapon.unwrap().entity_id, weapon_id.raw());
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
            Motion {
                last_scene_time_ms: 77,
                ..Motion::default()
            },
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
            Some(&ShownLook {
                costume_id: 203,
                trace_effect_id: 0
            })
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
            Some(&ShownLook {
                costume_id: 203,
                trace_effect_id: 801
            })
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
