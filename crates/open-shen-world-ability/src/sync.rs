use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AbilityAppliedAbility, AbilityAppliedModifier, AbilityChangeNotify, AbilityControlBlock,
    AbilityEmbryo, AbilityInvocationsNotify, AbilityInvokeEntry, AbilityInvokeEntryHead,
    AbilityMetaAddAbility, AbilityMetaModifierChange, AbilityMetaReInitOverrideMap,
    AbilityScalarValueEntry, AbilityString, AbilitySyncStateInfo, AnimatorParameterValueInfoPair,
    AvatarEnterSceneInfo, ClientAbilityChangeNotify, ForwardType, MPLevelEntityInfo,
    ModifierDurability, SceneEntityInfo, SceneTeamAvatar, TeamEnterSceneInfo,
    ability_invoke_entry::AbilityData, ability_scalar_value_entry, ability_string,
    scene_entity_info,
};
use open_shen_resources::AbilityKey;
use open_shen_types::{EntityId, Uid, UnixMillis};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::events::TransferFinished;
use open_shen_world_scene::ids::{InScene, SCENE_ENTITY_ID, entity_by_id};
use open_shen_world_scene::scene::SceneRoot;
use open_shen_world_scene::team::OnField;
use open_shen_world_scene::team::entities::TeamEntity;

use crate::exec::mixins::recover_infos;
use crate::instance::{Abilities, AbilityInstance, DEFAULT_OVERRIDE, InitState};
use crate::invoke::MAX_INVOKES;
use crate::modifier::{AbilityConfig, AppliedModifier, ModifierScope, Modifiers};
use crate::values::{GlobalValues, KeyNames, ServerGlobalValues, scalar_entries};

/// Client-set pose parameters by `name_id`, kept for late joiners.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct PoseParameters(pub BTreeMap<i32, AnimatorParameterValueInfoPair>);

/// The server's embryo list, never the live instances.
pub fn ability_control_block(world: &World, entity: Entity) -> AbilityControlBlock {
    let ability_embryo_list = world
        .get::<Abilities>(entity)
        .map(|abilities| {
            abilities
                .embryos()
                .iter()
                .map(|embryo| AbilityEmbryo {
                    ability_id: embryo.id.0,
                    ability_name_hash: embryo.name.0,
                    ability_override_name_hash: embryo.override_name.0.0,
                    ..AbilityEmbryo::default()
                })
                .collect()
        })
        .unwrap_or_default();
    AbilityControlBlock {
        ability_embryo_list,
        ..AbilityControlBlock::default()
    }
}

/// Under the switch, the server's entries and then the client's others.
fn synced_overrides(instance: &AbilityInstance, server_first: bool) -> Vec<(AbilityKey, f32)> {
    if !server_first {
        return instance.overrides.iter().collect();
    }
    let server = &instance.server_overrides;
    let client = instance
        .overrides
        .iter()
        .filter(|(key, _)| server.get(*key).is_none());

    server.iter().chain(client).collect()
}

/// The mirror for late joiners and new authorities.
///
/// Empty for an entity without abilities.
pub fn ability_sync_state(world: &World, entity: Entity) -> AbilitySyncStateInfo {
    let mut info = AbilitySyncStateInfo::default();
    if let Some(abilities) = world.get::<Abilities>(entity) {
        info.is_inited = abilities.init == InitState::Finished;
        let listed =
            world.get::<Avatar>(entity).is_some() || world.get::<TeamEntity>(entity).is_some();
        let server_first = world
            .get_resource::<AbilityConfig>()
            .is_some_and(|config| config.use_server_override_map);
        info.applied_abilities = abilities
            .iter()
            .map(|instance| (instance, synced_overrides(instance, server_first)))
            .filter(|(_, overrides)| listed || !overrides.is_empty())
            .map(|(instance, overrides)| AbilityAppliedAbility {
                ability_name: Some(hash_string(instance.config.hash.0)),
                ability_override: override_string(instance.override_name),
                override_map: scalar_entries(overrides.into_iter()),
                instanced_ability_id: instance.id.0,
                ..AbilityAppliedAbility::default()
            })
            .collect();
    }

    if let Some(modifiers) = world.get::<Modifiers>(entity) {
        let now = world.resource::<WallClock>().now();
        info.applied_modifiers = modifiers
            .iter()
            .map(|modifier| applied_modifier(world, entity, modifier, now))
            .collect();
    }

    if let Some(values) = world.get::<GlobalValues>(entity) {
        info.dynamic_value_map = scalar_entries(sorted(values.iter()));
    }

    if let Some(values) = world.get::<ServerGlobalValues>(entity) {
        info.sgv_dynamic_value_map = scalar_entries(sorted(values.iter()));
    }

    info.mixin_recover_infos = recover_infos(world, entity);

    info
}

/// Sends the entity's ability control block to its owner.
///
/// A team entity has no viewers, so only the owner hears it.
pub fn send_ability_change(world: &mut World, entity: Entity) {
    let Some(owner) = owner_uid(world, entity) else {
        return;
    };
    let notify = AbilityChangeNotify {
        entity_id: entity_id(world, entity),
        ability_control_block: Some(ability_control_block(world, entity)),
        ..AbilityChangeNotify::default()
    };
    send(world, Recipient::Player(owner), notify);
}

fn owner_uid(world: &World, entity: Entity) -> Option<Uid> {
    match world.get::<TeamEntity>(entity) {
        Some(team) => Some(team.owner),
        None => owner_of(world, entity).map(|(_, uid)| uid),
    }
}

fn applied_modifier(
    world: &World,
    owner: Entity,
    modifier: &AppliedModifier,
    now: UnixMillis,
) -> AbilityAppliedModifier {
    let exist_ms = now.0.saturating_sub(modifier.applied_at.0);
    AbilityAppliedModifier {
        modifier_local_id: i32::try_from(modifier.config_index).unwrap_or(i32::MAX),
        parent_ability_entity_id: parent_entity_id(world, owner, modifier.parent_entity),
        parent_ability_name: Some(hash_string(modifier.parent_name.0)),
        parent_ability_override: override_string(modifier.parent_override),
        instanced_ability_id: modifier.parent_ability.0,
        instanced_modifier_id: modifier.id.0,
        exist_duration: exist_ms as f32 / 1000.0,
        attached_instanced_modifier: modifier.attached.clone(),
        apply_entity_id: modifier.apply_entity_id,
        is_attached_parent_ability: modifier.is_attached_parent_ability,
        modifier_durability: modifier.durability.map(|durability| ModifierDurability {
            reduce_ratio: durability.reduce_ratio,
            remaining_durability: durability.remaining,
            ..ModifierDurability::default()
        }),
        sbuff_uid: modifier.server_buff_uid,
        is_serverbuff_modifier: modifier.scope.into(),
        ..AbilityAppliedModifier::default()
    }
}

/// 0 for the owner's own ability, all ones for a gone caster.
fn parent_entity_id(world: &World, owner: Entity, parent: Option<Entity>) -> u32 {
    match parent {
        None => 0,
        Some(parent) if parent == owner => 0,
        Some(parent) if world.get_entity(parent).is_err() => u32::MAX,
        Some(parent) => entity_id(world, parent),
    }
}

fn sorted(
    values: impl Iterator<Item = (AbilityKey, f32)>,
) -> impl Iterator<Item = (AbilityKey, f32)> {
    let mut values: Vec<_> = values.collect();
    values.sort_by_key(|(key, _)| key.0.0);

    values.into_iter()
}

fn hash_string(hash: u32) -> AbilityString {
    AbilityString {
        r#type: Some(ability_string::Type::Hash(hash)),
        ..AbilityString::default()
    }
}

/// `"Default"` is left out.
///
/// The 7.2 client never writes an empty string.
fn override_string(key: AbilityKey) -> Option<AbilityString> {
    (key != DEFAULT_OVERRIDE).then(|| hash_string(key.0.0))
}

fn entity_id(world: &World, entity: Entity) -> u32 {
    if world.get::<SceneRoot>(entity).is_some() {
        return SCENE_ENTITY_ID.raw();
    }
    world
        .get::<InScene>(entity)
        .map_or(0, |in_scene| in_scene.id.raw())
}

/// The 7.2 client builds a peer's avatar from its embryos only when its state is not inited.
fn shared_sync_state(world: &World, entity: Entity) -> AbilitySyncStateInfo {
    let mut info = ability_sync_state(world, entity);
    if world.get::<Avatar>(entity).is_some() {
        info.is_inited = false;
    }

    info
}

pub(crate) fn entity_info(world: &World, entity: Entity, info: &mut SceneEntityInfo) {
    let authority = info.entity_authority_info.get_or_insert_default();
    authority.ability_info = Some(shared_sync_state(world, entity));
    if let Some(poses) = world.get::<PoseParameters>(entity) {
        authority.pose_para_list = poses.0.values().cloned().collect();
    }

    if let Some(scene_entity_info::Entity::Avatar(avatar)) = info.entity.as_mut()
        && let Some(weapon) = avatar.weapon.as_mut()
    {
        weapon.ability_info = Some(weapon_sync_state(world, entity));
        for gun in &mut avatar.tps_weapon_list {
            gun.ability_info = Some(gun_sync_state(world, entity, gun.entity_id));
        }
    }
}

/// The weapon gadget's sync state.
///
/// Empty until the weapon has spawned.
fn weapon_sync_state(world: &World, avatar: Entity) -> AbilitySyncStateInfo {
    let field = world.get::<OnField>(avatar);
    field.map_or_else(AbilitySyncStateInfo::default, |field| {
        held_sync_state(world, avatar, field.weapon_id.raw())
    })
}

/// A gun's sync state, empty while its holder's death has its modifiers off.
///
/// The client gives a gun none if we send it as inited, and it then never loads or fires.
fn gun_sync_state(world: &World, avatar: Entity, entity_id: u32) -> AbilitySyncStateInfo {
    let state = held_sync_state(world, avatar, entity_id);
    if state.applied_modifiers.is_empty() {
        return AbilitySyncStateInfo::default();
    }

    state
}

/// `weapon_sync_state` of any weapon entity in the avatar's scene.
fn held_sync_state(world: &World, avatar: Entity, entity_id: u32) -> AbilitySyncStateInfo {
    let in_scene = world.get::<InScene>(avatar);
    let weapon = in_scene
        .and_then(|in_scene| entity_by_id(world, in_scene.scene, EntityId::from_raw(entity_id)));

    weapon
        .map(|weapon| ability_sync_state(world, weapon))
        .unwrap_or_default()
}

pub(crate) fn avatar_enter(world: &World, avatar: Entity, info: &mut AvatarEnterSceneInfo) {
    info.avatar_ability_info = Some(ability_sync_state(world, avatar));
    info.weapon_ability_info = Some(weapon_sync_state(world, avatar));
}

pub(crate) fn team_avatar(world: &World, avatar: Entity, info: &mut SceneTeamAvatar) {
    info.ability_control_block = Some(ability_control_block(world, avatar));
    info.avatar_ability_info = Some(shared_sync_state(world, avatar));
    info.weapon_ability_info = Some(weapon_sync_state(world, avatar));
}

pub(crate) fn mp_level_enter(world: &World, level: Entity, info: &mut MPLevelEntityInfo) {
    info.ability_info = Some(ability_sync_state(world, level));
}

pub(crate) fn team_enter(world: &World, team: Entity, info: &mut TeamEnterSceneInfo) {
    info.ability_control_block = Some(ability_control_block(world, team));
    info.team_ability_info = Some(ability_sync_state(world, team));
}

/// Peers' overrides and live modifiers as their clients sent them.
///
/// A not-inited sync has neither.
pub(crate) fn on_transfer_finished(world: &mut World, finished: &TransferFinished) {
    let Some(player) = world.resource::<PlayerIndex>().get(finished.uid) else {
        return;
    };

    let Some(scene) = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene)
    else {
        return;
    };

    let (team_abilities, state) = peer_state(world, scene, finished.uid);
    for change in team_abilities {
        send(world, Recipient::Player(finished.uid), change);
    }

    for invokes in state.chunks(MAX_INVOKES) {
        let notify = AbilityInvocationsNotify {
            invokes: invokes.to_vec(),
            ..AbilityInvocationsNotify::default()
        };
        send(world, Recipient::Player(finished.uid), notify);
    }
}

/// A team entity's abilities as its owner's init adds, then every override map, then the modifiers.
fn peer_state(
    world: &mut World,
    scene: Entity,
    joiner: Uid,
) -> (Vec<ClientAbilityChangeNotify>, Vec<AbilityInvokeEntry>) {
    let mut holders: Vec<(u32, Entity)> = world
        .query::<(Entity, &InScene)>()
        .iter(world)
        .filter(|(_, in_scene)| in_scene.scene == scene)
        .map(|(entity, in_scene)| (in_scene.id.raw(), entity))
        .collect();
    holders.sort_unstable();
    holders.retain(|(_, holder)| {
        let shared =
            world.get::<Avatar>(*holder).is_some() || world.get::<TeamEntity>(*holder).is_some();
        shared && owner_uid(world, *holder).is_some_and(|owner| owner != joiner)
    });

    let names = world.resource::<KeyNames>();
    let mut team_abilities = Vec::new();
    let mut state = Vec::new();
    for (id, holder) in &holders {
        let instances = world
            .get::<Abilities>(*holder)
            .into_iter()
            .flat_map(Abilities::iter);
        if world.get::<TeamEntity>(*holder).is_none() {
            state.extend(instances.filter_map(|instance| override_reinit(names, *id, instance)));
            continue;
        }

        let invokes: Vec<AbilityInvokeEntry> = instances
            .map(|instance| ability_add(names, *id, instance))
            .collect();
        if !invokes.is_empty() {
            team_abilities.push(ClientAbilityChangeNotify {
                entity_id: *id,
                invokes,
                ..ClientAbilityChangeNotify::default()
            });
        }
    }

    for (id, holder) in holders {
        let modifiers = world
            .get::<Modifiers>(holder)
            .into_iter()
            .flat_map(Modifiers::iter);
        state.extend(modifiers.filter_map(|modifier| modifier_add(world, id, holder, modifier)));
    }

    (team_abilities, state)
}

/// The owner's client adds its team abilities by name.
fn ability_add(names: &KeyNames, holder_id: u32, instance: &AbilityInstance) -> AbilityInvokeEntry {
    let ability_override = match instance.override_name {
        DEFAULT_OVERRIDE => named_string("Default"),
        key => key_string(names, key),
    };
    let ability = AbilityAppliedAbility {
        ability_name: Some(named_string(&instance.config.name)),
        ability_override: Some(ability_override),
        override_map: named_overrides(names, instance),
        instanced_ability_id: instance.id.0,
        ..AbilityAppliedAbility::default()
    };

    AbilityInvokeEntry {
        entity_id: holder_id,
        head: Some(AbilityInvokeEntryHead::default()),
        ability_data: AbilityData::AbilityMetaAddNewAbility(AbilityMetaAddAbility {
            ability: Some(ability),
            ..AbilityMetaAddAbility::default()
        }),
        forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
        ..AbilityInvokeEntry::default()
    }
}

fn named_string(name: &str) -> AbilityString {
    AbilityString {
        r#type: Some(ability_string::Type::Str(name.to_owned())),
        ..AbilityString::default()
    }
}

/// By its name, else by its hash, which a client told to use ability hashes reads too.
fn key_string(names: &KeyNames, key: AbilityKey) -> AbilityString {
    names
        .get(key)
        .map_or_else(|| hash_string(key.0.0), named_string)
}

/// The client's own map.
fn named_overrides(names: &KeyNames, instance: &AbilityInstance) -> Vec<AbilityScalarValueEntry> {
    instance
        .overrides
        .iter()
        .map(|(key, value)| AbilityScalarValueEntry {
            key: Some(key_string(names, key)),
            value: Some(ability_scalar_value_entry::Value::FloatValue(value)),
            ..AbilityScalarValueEntry::default()
        })
        .collect()
}

fn override_reinit(
    names: &KeyNames,
    holder_id: u32,
    instance: &AbilityInstance,
) -> Option<AbilityInvokeEntry> {
    let override_map = named_overrides(names, instance);
    if override_map.is_empty() {
        return None;
    }

    Some(AbilityInvokeEntry {
        entity_id: holder_id,
        head: Some(AbilityInvokeEntryHead {
            instanced_ability_id: instance.id.0,
            ..AbilityInvokeEntryHead::default()
        }),
        ability_data: AbilityData::AbilityMetaReinitOverridemap(AbilityMetaReInitOverrideMap {
            override_map,
            ..AbilityMetaReInitOverrideMap::default()
        }),
        forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
        ..AbilityInvokeEntry::default()
    })
}

/// The add as the owner's client sends it: a parent on another entity goes by name and target.
fn modifier_add(
    world: &World,
    holder_id: u32,
    holder: Entity,
    modifier: &AppliedModifier,
) -> Option<AbilityInvokeEntry> {
    if modifier.scope != ModifierScope::Ability || modifier.is_mute_remote {
        return None;
    }

    let parent = modifier.parent_entity?;
    let foreign = (parent != holder).then_some(parent);
    let parent_ability_name = match foreign {
        Some(parent) => {
            let instance = world
                .get::<Abilities>(parent)?
                .get(modifier.parent_ability)?;
            Some(AbilityString {
                r#type: Some(ability_string::Type::Str(instance.config.name.clone())),
                ..AbilityString::default()
            })
        }
        None => None,
    };

    let local_id = i32::try_from(modifier.config_index).unwrap_or(i32::MAX);
    let head = AbilityInvokeEntryHead {
        modifier_config_local_id: local_id,
        target_id: foreign.map_or(0, |parent| entity_id(world, parent)),
        instanced_modifier_id: modifier.id.0,
        instanced_ability_id: modifier.parent_ability.0,
        ..AbilityInvokeEntryHead::default()
    };

    let change = AbilityMetaModifierChange {
        parent_ability_override: foreign.and_then(|_| override_string(modifier.parent_override)),
        parent_ability_name,
        attached_instanced_modifier: modifier.attached.clone(),
        modifier_local_id: local_id,
        apply_entity_id: modifier.apply_entity_id,
        is_attached_parent_ability: modifier.is_attached_parent_ability,
        ..AbilityMetaModifierChange::default()
    };

    Some(AbilityInvokeEntry {
        entity_id: holder_id,
        head: Some(head),
        ability_data: AbilityData::AbilityMetaModifierChange(change),
        forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
        ..AbilityInvokeEntry::default()
    })
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{SceneAvatarInfo, SceneWeaponInfo};
    use open_shen_resources::key_hash;
    use open_shen_types::{AbilityHash, SceneId, UnixMillis, Vec3};
    use open_shen_world_scene::enter::TransferReason;

    use super::*;
    use crate::instance::ids::InstancedAbilityId;
    use crate::instance::{Origin, add_ability};
    use crate::modifier::{apply_modifier, remove_modifier};
    use crate::testing::{self, Harness, OWNER, SHIELD, SWORD};
    use crate::values::{KeyNames, set_global_value};

    #[test]
    fn control_block_is_in_instance_order() {
        let mut harness = Harness::new();
        let entity = harness.world.spawn_empty().id();
        let elite = key_hash("Elite");
        add_ability(
            &mut harness.world,
            entity,
            SWORD,
            DEFAULT_OVERRIDE,
            Origin::Config,
        )
        .unwrap();
        add_ability(&mut harness.world, entity, SHIELD, elite, Origin::Default).unwrap();
        add_ability(
            &mut harness.world,
            entity,
            SWORD,
            DEFAULT_OVERRIDE,
            Origin::Client,
        )
        .unwrap();

        let block = ability_control_block(&harness.world, entity);

        let embryos: Vec<_> = block
            .ability_embryo_list
            .iter()
            .map(|embryo| {
                (
                    embryo.ability_id,
                    embryo.ability_name_hash,
                    embryo.ability_override_name_hash,
                )
            })
            .collect();
        assert_eq!(
            embryos,
            [
                (1, SWORD.0, AbilityHash::of("Default").0),
                (2, SHIELD.0, elite.0.0)
            ]
        );
    }

    #[test]
    fn sync_state_recovers_ability_then_server_buff_then_ability_modifier_mixins() {
        use open_shen_proto::game::ability_mixin_recover_info::Source;
        use open_shen_resources::MixinKind;

        use crate::exec::mixins::{MixinSlot, MixinSource, MixinState, set_state};
        use crate::instance::ids::InstancedModifierId;
        use crate::modifier::ModifierScope;

        let mut harness = Harness::new();
        let entity = harness.world.spawn_empty().id();
        let modifier = MixinSlot {
            source: MixinSource::Modifier((ModifierScope::Ability, InstancedModifierId(4))),
            local_id: 7,
        };

        let ability = MixinSlot {
            source: MixinSource::Ability(InstancedAbilityId(2)),
            local_id: 3,
        };

        let world = &mut harness.world;
        set_state(
            world,
            entity,
            modifier,
            MixinKind::ShieldBar,
            MixinState::PlayerNum(2),
        );
        set_state(
            world,
            entity,
            ability,
            MixinKind::AvatarCombat,
            MixinState::InCombat(true),
        );
        let held = MixinSlot { local_id: 5, ..ability };
        set_state(
            world,
            entity,
            held,
            MixinKind::GlobalSubShield,
            MixinState::Held,
        );
        let buff = MixinSlot {
            source: MixinSource::Modifier((ModifierScope::ServerBuff, InstancedModifierId(9))),
            local_id: 1,
        };

        set_state(
            world,
            entity,
            buff,
            MixinKind::ElementShield,
            MixinState::PlayerNum(1),
        );

        let infos = ability_sync_state(world, entity).mixin_recover_infos;

        let got: Vec<_> = infos
            .into_iter()
            .map(|info| (info.source, info.local_id, info.data_list))
            .collect();
        assert_eq!(
            got,
            [
                (Some(Source::InstancedAbilityId(2)), 3, vec![1]),
                (Some(Source::InstancedModifierId(9)), 1, vec![1]),
                (Some(Source::InstancedModifierId(4)), 7, vec![2]),
            ]
        );
    }

    #[test]
    fn entity_info_replays_pose_parameters_in_name_id_order() {
        let mut harness = Harness::new();
        let pair = |name_id| AnimatorParameterValueInfoPair {
            name_id,
            ..AnimatorParameterValueInfoPair::default()
        };

        let poses = PoseParameters(BTreeMap::from([(9, pair(9)), (-2, pair(-2))]));
        let entity = harness.world.spawn(poses).id();

        let mut info = SceneEntityInfo::default();
        entity_info(&harness.world, entity, &mut info);

        let authority = info.entity_authority_info.unwrap();
        let names: Vec<i32> = authority
            .pose_para_list
            .iter()
            .map(|pose| pose.name_id)
            .collect();
        assert_eq!(names, [-2, 9]);
    }

    #[test]
    fn the_default_override_name_is_left_out() {
        assert_eq!(override_string(DEFAULT_OVERRIDE), None);
        assert_eq!(
            override_string(key_hash("Elite")),
            Some(hash_string(key_hash("Elite").0.0))
        );
    }

    #[test]
    fn sync_state_lists_every_applied_modifier() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        let start = harness.world.resource::<WallClock>().now();
        let modifier = AppliedModifier {
            apply_entity_id: 77,
            server_buff_uid: 5,
            applied_at: UnixMillis(start.0 - 1500),
            ..testing::modifier(avatar, InstancedAbilityId(1), 3)
        };

        apply_modifier(&mut harness.world, avatar, modifier).unwrap();
        apply_modifier(
            &mut harness.world,
            avatar,
            testing::modifier(avatar, InstancedAbilityId(1), 4),
        )
        .unwrap();

        let info = ability_sync_state(&harness.world, avatar);

        assert_eq!(info.applied_modifiers.len(), 2);
        let first = &info.applied_modifiers[0];
        assert_eq!(first.instanced_modifier_id, 3);
        assert_eq!(first.parent_ability_entity_id, 0);
        assert_eq!(first.parent_ability_name, Some(hash_string(SWORD.0)));
        assert_eq!(first.parent_ability_override, None);
        assert_eq!(first.apply_entity_id, 77);
        assert_eq!(first.sbuff_uid, 5);
        assert_eq!(first.exist_duration, 1.5);
        assert_eq!(info.applied_modifiers[1].instanced_modifier_id, 4);
    }

    #[test]
    fn a_modifier_parented_by_the_scene_syncs_the_scene_entity_id() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        let modifier = testing::modifier(scene, InstancedAbilityId(1), 3);
        apply_modifier(&mut harness.world, avatar, modifier).unwrap();

        let info = ability_sync_state(&harness.world, avatar);

        assert_eq!(
            info.applied_modifiers[0].parent_ability_entity_id,
            SCENE_ENTITY_ID.raw()
        );
    }

    #[test]
    fn a_team_modifier_from_an_avatar_ability_syncs_the_avatar_entity_id() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        let team = harness.team_entity(OWNER, scene);
        let modifier = testing::modifier(avatar, InstancedAbilityId(7), 6);
        apply_modifier(&mut harness.world, team, modifier).unwrap();

        let info = ability_sync_state(&harness.world, team);

        assert_eq!(
            info.applied_modifiers[0].parent_ability_entity_id,
            harness.entity_id(avatar)
        );
    }

    #[test]
    fn a_modifier_whose_caster_is_gone_syncs_all_ones() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        let monster = harness.monster(scene, OWNER);
        let modifier = testing::modifier(monster, InstancedAbilityId(1), 3);
        apply_modifier(&mut harness.world, avatar, modifier).unwrap();
        harness.world.despawn(monster);

        let info = ability_sync_state(&harness.world, avatar);

        assert_eq!(info.applied_modifiers[0].parent_ability_entity_id, u32::MAX);
    }

    #[test]
    fn sync_state_is_inited_only_after_client_init() {
        let mut harness = Harness::new();
        let entity = harness.world.spawn_empty().id();
        add_ability(
            &mut harness.world,
            entity,
            SWORD,
            DEFAULT_OVERRIDE,
            Origin::Config,
        )
        .unwrap();
        assert!(!ability_sync_state(&harness.world, entity).is_inited);

        harness.world.get_mut::<Abilities>(entity).unwrap().init = InitState::Finished;

        assert!(ability_sync_state(&harness.world, entity).is_inited);
    }

    #[test]
    fn applied_abilities_skip_a_monster_without_overrides() {
        let mut harness = Harness::new();
        let monster = harness.world.spawn_empty().id();
        let avatar = harness.avatar(OWNER);
        let plain = add_ability(
            &mut harness.world,
            monster,
            SWORD,
            DEFAULT_OVERRIDE,
            Origin::Config,
        )
        .unwrap();
        let tuned = add_ability(
            &mut harness.world,
            monster,
            SHIELD,
            DEFAULT_OVERRIDE,
            Origin::Config,
        )
        .unwrap();
        let mut abilities = harness.world.get_mut::<Abilities>(monster).unwrap();
        abilities
            .get_mut(tuned)
            .unwrap()
            .overrides
            .set(key_hash("Range"), 2.0);

        let monster_info = ability_sync_state(&harness.world, monster);
        let avatar_info = ability_sync_state(&harness.world, avatar);

        let ids: Vec<_> = monster_info
            .applied_abilities
            .iter()
            .map(|applied| applied.instanced_ability_id)
            .collect();
        assert_eq!(ids, [tuned.0]);
        assert_ne!(plain, tuned);
        let override_map = &monster_info.applied_abilities[0].override_map;
        assert_eq!(override_map.len(), 1);
        assert_eq!(
            override_map[0].value,
            Some(ability_scalar_value_entry::Value::FloatValue(2.0))
        );
        let avatar_count = harness
            .world
            .get::<Abilities>(avatar)
            .unwrap()
            .iter()
            .count();
        assert_eq!(avatar_info.applied_abilities.len(), avatar_count);
    }

    #[test]
    fn server_overrides_sync_over_the_client_ones_only_under_the_switch() {
        let mut harness = Harness::new();
        let monster = harness.world.spawn_empty().id();
        let id = add_ability(
            &mut harness.world,
            monster,
            SWORD,
            DEFAULT_OVERRIDE,
            Origin::Config,
        )
        .unwrap();
        let mut abilities = harness.world.get_mut::<Abilities>(monster).unwrap();
        let instance = abilities.get_mut(id).unwrap();
        instance.overrides.set(key_hash("Range"), 2.0);
        instance.overrides.set(key_hash("Speed"), 3.0);
        instance.server_overrides.set(key_hash("Range"), 5.0);
        let synced = |world: &World| -> Vec<f32> {
            let info = ability_sync_state(world, monster);
            info.applied_abilities[0]
                .override_map
                .iter()
                .filter_map(|entry| match entry.value {
                    Some(ability_scalar_value_entry::Value::FloatValue(value)) => Some(value),
                    _ => None,
                })
                .collect()
        };

        let off = synced(&harness.world);
        harness
            .world
            .resource_mut::<AbilityConfig>()
            .use_server_override_map = true;
        let mut on = synced(&harness.world);
        on.sort_by(f32::total_cmp);

        assert_eq!(off.len(), 2);
        assert!(!off.contains(&5.0));
        assert_eq!(on, [3.0, 5.0]);
    }

    #[test]
    fn dynamic_values_are_sorted_by_key_hash() {
        let mut harness = Harness::new();
        let entity = harness.world.spawn_empty().id();
        let mut keys = ["Alpha", "Beta", "Gamma", "Delta"].map(key_hash);
        for key in keys {
            let entry = AbilityScalarValueEntry {
                key: Some(hash_string(key.0.0)),
                value: Some(ability_scalar_value_entry::Value::FloatValue(1.0)),
                ..AbilityScalarValueEntry::default()
            };
            set_global_value(&mut harness.world, entity, &entry).unwrap();
        }

        let info = ability_sync_state(&harness.world, entity);

        keys.sort_by_key(|key| key.0.0);
        let sent: Vec<_> = info
            .dynamic_value_map
            .iter()
            .map(|entry| entry.key.clone().unwrap())
            .collect();
        let expected: Vec<_> = keys.iter().map(|key| hash_string(key.0.0)).collect();
        assert_eq!(sent, expected);
    }

    #[test]
    fn an_avatar_appears_not_inited_with_its_sync_state() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        harness.world.get_mut::<Abilities>(avatar).unwrap().init = InitState::Finished;

        let info = open_shen_world_scene::info::build_entity_info(&harness.world, avatar);

        let ability_info = info.entity_authority_info.unwrap().ability_info.unwrap();
        assert!(!ability_info.is_inited);
        assert!(!ability_info.applied_abilities.is_empty());
    }

    #[test]
    fn only_an_avatar_is_synced_to_peers_as_not_inited() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        let gadget = harness.world.spawn_empty().id();
        add_ability(
            &mut harness.world,
            gadget,
            SWORD,
            DEFAULT_OVERRIDE,
            Origin::Config,
        )
        .unwrap();
        for entity in [avatar, gadget] {
            harness.world.get_mut::<Abilities>(entity).unwrap().init = InitState::Finished;
        }

        let mut team = SceneTeamAvatar::default();
        team_avatar(&harness.world, avatar, &mut team);
        let mut appear = SceneEntityInfo::default();
        entity_info(&harness.world, gadget, &mut appear);

        let team_state = team.avatar_ability_info.unwrap();
        assert!(!team_state.is_inited);
        assert!(!team_state.applied_abilities.is_empty());
        assert!(team.ability_control_block.is_some());
        let gadget_state = appear.entity_authority_info.unwrap().ability_info.unwrap();
        assert!(gadget_state.is_inited);
    }

    #[test]
    fn both_enter_infos_carry_the_weapon_entitys_sync_state() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        let weapon = harness.field_weapon(avatar, OWNER);
        add_ability(
            &mut harness.world,
            weapon,
            SWORD,
            DEFAULT_OVERRIDE,
            Origin::Config,
        )
        .unwrap();
        harness.world.get_mut::<Abilities>(weapon).unwrap().init = InitState::Finished;

        let mut enter = AvatarEnterSceneInfo::default();
        avatar_enter(&harness.world, avatar, &mut enter);
        let mut team = SceneTeamAvatar::default();
        team_avatar(&harness.world, avatar, &mut team);

        let expected = ability_sync_state(&harness.world, weapon);
        assert!(expected.is_inited);
        assert_eq!(enter.weapon_ability_info.as_ref(), Some(&expected));
        assert_eq!(team.weapon_ability_info, Some(expected));
    }

    #[test]
    fn an_avatars_appear_carries_its_weapon_entitys_sync_state() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        let weapon = harness.field_weapon(avatar, OWNER);
        add_ability(
            &mut harness.world,
            weapon,
            SWORD,
            DEFAULT_OVERRIDE,
            Origin::Config,
        )
        .unwrap();
        harness.world.get_mut::<Abilities>(weapon).unwrap().init = InitState::Finished;
        let shown = SceneAvatarInfo {
            weapon: Some(SceneWeaponInfo::default()),
            ..SceneAvatarInfo::default()
        };

        harness
            .world
            .entity_mut(avatar)
            .insert(AvatarSceneInfo(shown));

        let info = open_shen_world_scene::info::build_entity_info(&harness.world, avatar);

        let Some(scene_entity_info::Entity::Avatar(shown)) = info.entity else {
            panic!("the avatar appears as no avatar");
        };

        let expected = ability_sync_state(&harness.world, weapon);
        assert!(expected.is_inited);
        assert_eq!(shown.weapon.unwrap().ability_info, Some(expected));
    }

    /// A shooter whose gun its client has set up, and that gun.
    fn shooter() -> (Harness, Entity, Entity) {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        let gun = harness.field_weapon(avatar, OWNER);
        let held = SceneWeaponInfo {
            entity_id: harness.entity_id(gun),
            ..SceneWeaponInfo::default()
        };
        let shown = SceneAvatarInfo {
            weapon: Some(SceneWeaponInfo::default()),
            tps_weapon_list: vec![held],
            ..SceneAvatarInfo::default()
        };

        let world = &mut harness.world;
        world.entity_mut(avatar).insert(AvatarSceneInfo(shown));
        add_ability(world, gun, SWORD, DEFAULT_OVERRIDE, Origin::Config).unwrap();
        world.get_mut::<Abilities>(gun).unwrap().init = InitState::Finished;
        let shots = testing::modifier(gun, InstancedAbilityId(1), 4);
        apply_modifier(world, gun, shots).unwrap();

        (harness, avatar, gun)
    }

    fn gun_state(harness: &Harness, avatar: Entity) -> AbilitySyncStateInfo {
        let info = open_shen_world_scene::info::build_entity_info(&harness.world, avatar);
        let Some(scene_entity_info::Entity::Avatar(shown)) = info.entity else {
            panic!("the avatar appears as no avatar");
        };

        shown.tps_weapon_list[0].ability_info.clone().unwrap()
    }

    /// The client takes a gun's modifiers off as its holder dies.
    fn holder_dies(harness: &mut Harness, gun: Entity) {
        let modifiers = harness.world.get::<Modifiers>(gun).unwrap();
        let held: Vec<_> = modifiers.iter().map(AppliedModifier::key).collect();
        for key in held {
            remove_modifier(&mut harness.world, gun, key);
        }
    }

    #[test]
    fn a_gun_in_use_is_sent_with_its_state() {
        let (harness, avatar, gun) = shooter();

        let state = gun_state(&harness, avatar);

        assert!(state.is_inited);
        assert_eq!(state, ability_sync_state(&harness.world, gun));
    }

    #[test]
    fn after_a_fall_the_gun_is_sent_as_new() {
        let (mut harness, avatar, gun) = shooter();

        holder_dies(&mut harness, gun);

        let new = AbilitySyncStateInfo::default();
        assert_eq!(gun_state(&harness, avatar), new);
    }

    #[test]
    fn after_a_revive_the_gun_is_sent_as_new_though_the_client_set_it_up_on_the_way() {
        use open_shen_proto::game::{ClientAbilityInitFinishNotify, EnterType, VisionType};
        use open_shen_world_scene::enter::{
            self, Destination, EnterState, EnterToken, Entering, SameScene,
        };
        use open_shen_world_scene::entity::VisionContext;
        use open_shen_world_scene::kind::SceneKind;

        use crate::invoke::init::on_init_finish;

        let (mut harness, avatar, gun) = shooter();
        holder_dies(&mut harness, gun);
        let player = owner_of(&harness.world, avatar).unwrap().0;
        let entering = Entering {
            token: EnterToken(1000),
            state: EnterState::Notified,
            dest: Destination {
                scene_id: SceneId(3),
                kind: SceneKind::BigWorld,
                pos: Vec3::ZERO,
                rot: Vec3::ZERO,
                dungeon: None,
            },
            reason: TransferReason::Revival,
            enter_type: EnterType::ENTER_GOTO,
            origin: enter::Origin::InWorld {
                scene_id: SceneId(3),
                pos: Vec3::ZERO,
                same_scene: SameScene::Yes,
            },
            vision: VisionContext { kind: VisionType::MEET, param: 0 },
        };
        harness.world.entity_mut(player).insert(entering);

        let finished = ClientAbilityInitFinishNotify {
            entity_id: harness.entity_id(gun),
            ..ClientAbilityInitFinishNotify::default()
        };
        let ctx = harness.ctx(OWNER);
        on_init_finish(&mut harness.world, &ctx, finished);

        let new = AbilitySyncStateInfo::default();
        assert_eq!(gun_state(&harness, avatar), new);
    }

    #[test]
    fn an_avatar_whose_weapon_has_not_spawned_sends_an_empty_weapon_block() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);

        let mut enter = AvatarEnterSceneInfo::default();
        avatar_enter(&harness.world, avatar, &mut enter);

        assert_eq!(
            enter.weapon_ability_info,
            Some(AbilitySyncStateInfo::default())
        );
    }

    #[test]
    fn a_fresh_weapon_without_overrides_enters_with_an_empty_weapon_block() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        let weapon = harness.field_weapon(avatar, OWNER);
        add_ability(
            &mut harness.world,
            weapon,
            SWORD,
            DEFAULT_OVERRIDE,
            Origin::Config,
        )
        .unwrap();

        let mut enter = AvatarEnterSceneInfo::default();
        avatar_enter(&harness.world, avatar, &mut enter);
        let mut team = SceneTeamAvatar::default();
        team_avatar(&harness.world, avatar, &mut team);

        let avatar_state = enter.avatar_ability_info.unwrap();
        assert!(!avatar_state.is_inited);
        assert!(!avatar_state.applied_abilities.is_empty());
        let empty = Some(AbilitySyncStateInfo::default());
        assert_eq!(enter.weapon_ability_info, empty);
        assert_eq!(team.weapon_ability_info, empty);
    }

    fn finished(uid: Uid) -> TransferFinished {
        TransferFinished {
            uid,
            scene_id: SceneId(3),
            reason: TransferReason::Login,
        }
    }

    struct Peers {
        harness: Harness,
        host_id: u32,
        team_id: u32,
        team_ability: InstancedAbilityId,
        guest_id: u32,
    }

    /// The host's avatar and team entity carry modifiers and a named override.
    ///
    /// The guest's one.
    fn peers_with_live_state() -> Peers {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let host = harness.enter(OWNER, scene, Vec3::ZERO);
        let guest = harness.enter(testing::GUEST, scene, Vec3::ZERO);
        let team = harness.team_entity(OWNER, scene);
        let (host_id, team_id) = (harness.entity_id(host), harness.entity_id(team));
        let guest_id = harness.entity_id(guest);
        let world = &mut harness.world;
        let own = AppliedModifier {
            config_index: 2,
            ..testing::modifier(host, InstancedAbilityId(1), 3)
        };

        let muted = AppliedModifier {
            is_mute_remote: true,
            ..testing::modifier(host, InstancedAbilityId(1), 4)
        };

        let buff = AppliedModifier {
            scope: ModifierScope::ServerBuff,
            ..testing::modifier(host, InstancedAbilityId(1), 5)
        };

        let shield = AppliedModifier {
            apply_entity_id: host_id,
            is_attached_parent_ability: true,
            config_index: 1,
            ..testing::modifier(host, InstancedAbilityId(1), 6)
        };

        for (holder, modifier) in [(host, own), (host, muted), (host, buff), (team, shield)] {
            apply_modifier(world, holder, modifier).unwrap();
        }

        let guests = testing::modifier(guest, InstancedAbilityId(1), 7);
        apply_modifier(world, guest, guests).unwrap();
        let mut abilities = world.get_mut::<Abilities>(host).unwrap();
        let overrides = &mut abilities.get_mut(InstancedAbilityId(1)).unwrap().overrides;
        overrides.set(key_hash("ShieldTime"), 20.0);
        overrides.set(key_hash("Unnamed"), 1.0);
        let team_ability =
            add_ability(world, team, SWORD, DEFAULT_OVERRIDE, Origin::Client).unwrap();
        let mut abilities = world.get_mut::<Abilities>(team).unwrap();
        let team_overrides = &mut abilities.get_mut(team_ability).unwrap().overrides;
        team_overrides.set(key_hash("BuffDuration"), 20.0);
        let mut names = world.resource_mut::<KeyNames>();
        names.remember(key_hash("BuffDuration"), Some("BuffDuration"));
        names.remember(key_hash("ShieldTime"), Some("ShieldTime"));
        names.remember(key_hash("Unnamed"), None);
        harness.clear_sent();

        Peers { harness, host_id, team_id, team_ability, guest_id }
    }

    /// The named override by its name and the other by its hash, sorted by hash.
    fn host_overrides() -> Vec<AbilityScalarValueEntry> {
        let entry = |key: AbilityString, value| AbilityScalarValueEntry {
            key: Some(key),
            value: Some(ability_scalar_value_entry::Value::FloatValue(value)),
            ..AbilityScalarValueEntry::default()
        };
        let (shield, unnamed) = (key_hash("ShieldTime"), key_hash("Unnamed"));
        let mut overrides = [
            (shield, entry(named_string("ShieldTime"), 20.0)),
            (unnamed, entry(hash_string(unnamed.0.0), 1.0)),
        ];
        overrides.sort_by_key(|(key, _)| *key);

        overrides.map(|(_, entry)| entry).to_vec()
    }

    /// What the guest is owed of the host: its overrides, then the shared adds.
    fn host_state(peers: &Peers) -> Vec<AbilityInvokeEntry> {
        use open_shen_proto::game::{
            AbilityInvokeEntryHead, AbilityMetaModifierChange, AbilityMetaReInitOverrideMap,
            ForwardType, ability_invoke_entry::AbilityData,
        };

        let entry = |entity_id, head: AbilityInvokeEntryHead, ability_data| AbilityInvokeEntry {
            entity_id,
            head: Some(head),
            ability_data,
            forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
            ..AbilityInvokeEntry::default()
        };

        let reinit = entry(
            peers.host_id,
            AbilityInvokeEntryHead {
                instanced_ability_id: 1,
                ..AbilityInvokeEntryHead::default()
            },
            AbilityData::AbilityMetaReinitOverridemap(AbilityMetaReInitOverrideMap {
                override_map: host_overrides(),
                ..AbilityMetaReInitOverrideMap::default()
            }),
        );
        let own_add = entry(
            peers.host_id,
            AbilityInvokeEntryHead {
                modifier_config_local_id: 2,
                instanced_modifier_id: 3,
                instanced_ability_id: 1,
                ..AbilityInvokeEntryHead::default()
            },
            AbilityData::AbilityMetaModifierChange(AbilityMetaModifierChange {
                modifier_local_id: 2,
                ..AbilityMetaModifierChange::default()
            }),
        );
        let shield_add = entry(
            peers.team_id,
            AbilityInvokeEntryHead {
                modifier_config_local_id: 1,
                target_id: peers.host_id,
                instanced_modifier_id: 6,
                instanced_ability_id: 1,
                ..AbilityInvokeEntryHead::default()
            },
            AbilityData::AbilityMetaModifierChange(AbilityMetaModifierChange {
                parent_ability_name: Some(AbilityString {
                    r#type: Some(ability_string::Type::Str("Avatar_Test_Config".to_owned())),
                    ..AbilityString::default()
                }),
                modifier_local_id: 1,
                apply_entity_id: peers.host_id,
                is_attached_parent_ability: true,
                ..AbilityMetaModifierChange::default()
            }),
        );

        vec![reinit, own_add, shield_add]
    }

    #[test]
    fn a_joiner_gets_each_peer_team_entitys_abilities_as_the_owners_adds_first() {
        use open_shen_proto::game::{
            AbilityAppliedAbility, AbilityMetaAddAbility, ClientAbilityChangeNotify, ForwardType,
            ability_invoke_entry::AbilityData,
        };

        let mut peers = peers_with_live_state();
        let named = |name: &str| AbilityString {
            r#type: Some(ability_string::Type::Str(name.to_owned())),
            ..AbilityString::default()
        };

        let overrides = vec![AbilityScalarValueEntry {
            key: Some(named("BuffDuration")),
            value: Some(ability_scalar_value_entry::Value::FloatValue(20.0)),
            ..AbilityScalarValueEntry::default()
        }];

        let add = AbilityInvokeEntry {
            entity_id: peers.team_id,
            head: Some(AbilityInvokeEntryHead::default()),
            ability_data: AbilityData::AbilityMetaAddNewAbility(AbilityMetaAddAbility {
                ability: Some(AbilityAppliedAbility {
                    ability_name: Some(named("Test_Sword")),
                    ability_override: Some(named("Default")),
                    override_map: overrides,
                    instanced_ability_id: peers.team_ability.0,
                    ..AbilityAppliedAbility::default()
                }),
                ..AbilityMetaAddAbility::default()
            }),
            forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
            ..AbilityInvokeEntry::default()
        };

        on_transfer_finished(&mut peers.harness.world, &finished(testing::GUEST));

        let sent = peers.harness.world.resource_mut::<Outbox>().take();
        let first = sent.into_iter().next().unwrap();
        assert_eq!(first.to, Recipient::Player(testing::GUEST));
        let change = ClientAbilityChangeNotify::try_from(first.packet)
            .unwrap_or_else(|packet| panic!("the team abilities go first, got {packet:?}"));
        assert_eq!(change.entity_id, peers.team_id);
        assert!(change.invokes.contains(&add), "{:?}", change.invokes);
    }

    #[test]
    fn a_joiner_gets_each_peers_named_overrides_then_live_modifiers_as_their_adds() {
        let mut peers = peers_with_live_state();
        let expected = host_state(&peers);

        on_transfer_finished(&mut peers.harness.world, &finished(testing::GUEST));

        let sent = peers.harness.sent::<AbilityInvocationsNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Player(testing::GUEST));
        assert_eq!(sent[0].1.invokes, expected);

        on_transfer_finished(&mut peers.harness.world, &finished(OWNER));
        let sent = peers.harness.sent::<AbilityInvocationsNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Player(OWNER));
        let ids: Vec<_> = sent[0]
            .1
            .invokes
            .iter()
            .map(|entry| entry.entity_id)
            .collect();
        assert_eq!(ids, [peers.guest_id]);
    }
}
