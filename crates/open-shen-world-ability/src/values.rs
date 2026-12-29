use std::collections::{BTreeMap, HashSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::ability_invoke_entry::AbilityData;
use open_shen_proto::game::server_update_global_value_notify::UpdateType;
use open_shen_proto::game::{
    AbilityInvokeEntry, AbilityScalarType, AbilityScalarValueEntry, AbilityString,
    ServerGlobalValueChangeNotify, ServerUpdateGlobalValueNotify, ability_scalar_value_entry,
    ability_string,
};
use open_shen_resources::{AbilityKey, REACTION_DAMAGE_SUFFIX, key_hash};
use open_shen_types::{AbilityHash, Uid};
use open_shen_world_scene::ids::{InScene, SCENE_ENTITY_ID};
use open_shen_world_scene::scene::SceneRoot;
use open_shen_world_scene::team::entities::TeamEntity;
use tracing::debug;

use crate::error::AbilityError;
use crate::modifier::AbilitySwitches;

/// The client never writes these.
const SERVER_GLOBAL_PREFIX: &str = "SGV_";

/// Override keys under the names clients sent them.
///
/// A client told to use ability hashes sends most without one.
#[derive(Resource, Default)]
pub(crate) struct KeyNames(BTreeMap<AbilityKey, String>);

impl KeyNames {
    pub(crate) fn get(&self, key: AbilityKey) -> Option<&str> {
        self.0.get(&key).map(String::as_str)
    }

    pub(crate) fn remember(&mut self, key: AbilityKey, name: Option<&str>) {
        if let Some(name) = name {
            self.0.entry(key).or_insert_with(|| name.to_owned());
        }
    }
}

/// Per instance: what the client and talents set over the config's specials.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OverrideMap(BTreeMap<AbilityKey, f32>);

impl OverrideMap {
    pub fn get(&self, key: AbilityKey) -> Option<f32> {
        self.0.get(&key).copied()
    }

    pub fn set(&mut self, key: AbilityKey, value: f32) {
        self.0.insert(key, value);
    }

    pub fn remove(&mut self, key: AbilityKey) -> Option<f32> {
        self.0.remove(&key)
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (AbilityKey, f32)> + '_ {
        self.0.iter().map(|(key, value)| (*key, *value))
    }
}

/// Per entity, client-reported.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct GlobalValues(BTreeMap<AbilityKey, f32>);

impl GlobalValues {
    pub fn get(&self, key: AbilityKey) -> Option<f32> {
        self.0.get(&key).copied()
    }

    pub fn iter(&self) -> impl Iterator<Item = (AbilityKey, f32)> + '_ {
        self.0.iter().map(|(key, value)| (*key, *value))
    }
}

/// Per entity, `SGV_*`, server-owned.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct ServerGlobalValues(BTreeMap<AbilityKey, f32>);

impl ServerGlobalValues {
    /// Takes only `SGV_` names.
    pub fn of_names(values: impl IntoIterator<Item = (String, f32)>) -> Self {
        let values = values.into_iter();
        let server = values.filter(|(name, _)| name.starts_with(SERVER_GLOBAL_PREFIX));

        Self(
            server
                .map(|(name, value)| (key_hash(&name), value))
                .collect(),
        )
    }

    pub fn get(&self, key: AbilityKey) -> Option<f32> {
        self.0.get(&key).copied()
    }

    pub fn iter(&self) -> impl Iterator<Item = (AbilityKey, f32)> + '_ {
        self.0.iter().map(|(key, value)| (*key, *value))
    }
}

/// Read only under `use_server_dynamic_value`, never synced.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct ServerDynamicValues(BTreeMap<AbilityKey, f32>);

impl ServerDynamicValues {
    pub fn get(&self, key: AbilityKey) -> Option<f32> {
        self.0.get(&key).copied()
    }
}

/// No notify, the client never sees this map.
pub fn set_server_dynamic_value(world: &mut World, entity: Entity, key: AbilityKey, value: f32) {
    let mut entity = world.entity_mut(entity);
    let mut values = entity
        .entry::<ServerDynamicValues>()
        .or_default()
        .into_mut();
    values.0.insert(key, value);
}

/// Under the switch an unset reaction damage key reads 0.
pub(crate) fn read_dynamic_float(world: &World, entity: Entity, key: &str) -> f32 {
    let hash = key_hash(key);
    let client = dynamic_value(world, entity, hash).unwrap_or(0.0);
    let switched = world
        .get_resource::<AbilitySwitches>()
        .is_some_and(|switches| switches.use_server_dynamic_value);
    if !switched {
        return client;
    }

    let server = world
        .get::<ServerDynamicValues>(entity)
        .and_then(|values| values.get(hash));
    match server {
        Some(value) => value,
        None if key.ends_with(REACTION_DAMAGE_SUFFIX) => 0.0,
        None => client,
    }
}

/// An add to a team's held `SGV_` key.
#[derive(Clone, Debug, PartialEq)]
pub struct TeamServerGlobalValueChanged {
    pub uid: Uid,
    pub key: String,
    pub value: f32,
}

impl Event for TeamServerGlobalValueChanged {}

/// A new key takes `delta`, a held one floors at 0.
pub fn add_server_global_value(
    world: &mut World,
    entity: Entity,
    key: &str,
    delta: f32,
) -> Option<f32> {
    let held = dynamic_value(world, entity, key_hash(key));
    let value = held.map_or(delta, |held| (held + delta).clamp(0.0, f32::MAX));
    if !set_server_global_value(world, entity, key, value) {
        return None;
    }

    // Raised only for a held key; a new key never reaches the range add.
    let team = world.get::<TeamEntity>(entity).map(|team| team.owner);
    if let Some(uid) = team.filter(|_| held.is_some()) {
        let key = key.to_owned();
        emit(world, TeamServerGlobalValueChanged { uid, key, value });
    }

    Some(value)
}

/// What a `ServerUpdateGlobalValueNotify` asks the client to do with its value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GlobalValueUpdate {
    Add(f32),
    Set(f32),
}

/// A `ServerUpdateGlobalValueNotify` went out for `entity`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlobalValueUpdated {
    pub entity: Entity,
    pub key: AbilityKey,
    pub update: GlobalValueUpdate,
}

impl Event for GlobalValueUpdated {}

/// The client applies it and the server keeps nothing.
///
/// False for an entity outside a scene.
pub fn send_global_value_update(
    world: &mut World,
    entity: Entity,
    to: Recipient,
    key: AbilityKey,
    update: GlobalValueUpdate,
) -> bool {
    let Some((_, entity_id)) = scene_and_id(world, entity) else {
        return false;
    };

    let (update_type, delta, value) = match update {
        GlobalValueUpdate::Add(delta) => (UpdateType::ADD, delta, 0.0),
        GlobalValueUpdate::Set(value) => (UpdateType::SET, 0.0, value),
    };

    let notify = ServerUpdateGlobalValueNotify {
        key_hash: key.0.0,
        entity_id,
        update_type,
        delta,
        value,
        ..ServerUpdateGlobalValueNotify::default()
    };

    send(world, to, notify);
    emit(world, GlobalValueUpdated { entity, key, update });

    true
}

/// A client key: its hash, and its text when sent as a string.
pub(crate) fn key_of(
    key: Option<&AbilityString>,
) -> Result<(AbilityKey, Option<&str>), AbilityError> {
    match key.and_then(|key| key.r#type.as_ref()) {
        Some(ability_string::Type::Str(text)) => Ok((key_hash(text), Some(text.as_str()))),
        Some(ability_string::Type::Hash(hash)) => Ok((AbilityKey(AbilityHash(*hash)), None)),
        None => Err(AbilityError::EmptyKey),
    }
}

/// The float a client scalar carries.
///
/// 7.2 drops `value_type` and leaves a zero float unsent.
pub(crate) fn float_of(entry: &AbilityScalarValueEntry) -> Option<f32> {
    match entry.value {
        Some(ability_scalar_value_entry::Value::FloatValue(value)) if value.is_finite() => {
            Some(value)
        }
        None => Some(0.0),
        _ => None,
    }
}

/// Drops an `SGV_` key and a value that is not a finite float, returning whether it landed.
pub(crate) fn set_global_value(
    world: &mut World,
    entity: Entity,
    entry: &AbilityScalarValueEntry,
) -> Result<bool, AbilityError> {
    let (key, text) = key_of(entry.key.as_ref())?;
    if is_server_key(world, key, text) {
        debug!("{entity}: client write to server global value {key:?} {text:?} ignored");
        return Ok(false);
    }

    let Some(value) = float_of(entry) else {
        debug!("{entity}: global value {key:?} without a finite float, dropped");
        return Ok(false);
    };

    let mut entity = world.entity_mut(entity);
    let mut values = entity.entry::<GlobalValues>().or_default().into_mut();
    values.0.insert(key, value);

    Ok(true)
}

/// A hash cannot show its prefix, so a nameless key is looked up in the pack's.
fn is_server_key(world: &World, key: AbilityKey, text: Option<&str>) -> bool {
    match text {
        Some(text) => text.starts_with(SERVER_GLOBAL_PREFIX),
        None => world
            .get_resource::<GameData>()
            .is_some_and(|data| data.0.ability().server_value_keys.contains(&key)),
    }
}

/// What a client tries to write to a server value, `None` for any other invoke.
///
/// `server_keys` holds the pack's server keys, as a client may send only a hash.
pub fn server_value_write(
    invoke: &AbilityInvokeEntry,
    server_keys: &HashSet<AbilityKey>,
) -> Option<(AbilityKey, f32)> {
    let AbilityData::AbilityMetaGlobalFloatValue(entry) = &invoke.ability_data else {
        return None;
    };
    let (key, text) = key_of(entry.key.as_ref()).ok()?;
    let is_server = match text {
        Some(text) => text.starts_with(SERVER_GLOBAL_PREFIX),
        None => server_keys.contains(&key),
    };

    float_of(entry)
        .filter(|_| is_server)
        .map(|value| (key, value))
}

pub(crate) fn clear_global_value(
    world: &mut World,
    entity: Entity,
    key: &AbilityString,
) -> Result<(), AbilityError> {
    let (key, _) = key_of(Some(key))?;
    if let Some(mut values) = world.get_mut::<GlobalValues>(entity) {
        values.0.remove(&key);
    }

    Ok(())
}

/// False for a key without the `SGV_` prefix.
pub fn set_server_global_value(world: &mut World, entity: Entity, key: &str, value: f32) -> bool {
    if !key.starts_with(SERVER_GLOBAL_PREFIX) {
        debug!("{entity}: server global value {key:?} is not an SGV_ key, not kept");
        return false;
    }

    let key = key_hash(key);
    // A client-set copy must not shadow this write in `dynamic_value`.
    if let Some(mut values) = world.get_mut::<GlobalValues>(entity)
        && let Some(copy) = values.0.get_mut(&key)
    {
        *copy = value;
    }

    write_server_global_value(world, entity, key, value);

    true
}

/// `SGV_` keys only, with no notify since the entity is not yet shown.
pub fn seed_server_global_values(
    world: &mut World,
    entity: Entity,
    values: &BTreeMap<String, f32>,
) {
    let mut entity = world.entity_mut(entity);
    let mut seeded = entity.entry::<ServerGlobalValues>().or_default().into_mut();
    for (key, value) in values {
        if key.starts_with(SERVER_GLOBAL_PREFIX) {
            seeded.0.insert(key_hash(key), *value);
        } else {
            debug!("server global value {key:?} is not an SGV_ key, refused");
        }
    }
}

/// The config's start values, under any its script already gave.
pub(crate) fn insert_start_values(
    world: &mut World,
    entity: Entity,
    values: &BTreeMap<String, f32>,
) {
    if values.is_empty() {
        return;
    }

    let mut entity = world.entity_mut(entity);
    let mut held = entity.entry::<ServerGlobalValues>().or_default().into_mut();
    for (key, value) in values {
        held.0.entry(key_hash(key)).or_insert(*value);
    }
}

/// Stores under any key and sends `ServerGlobalValueChangeNotify` to every player in the scene.
pub(crate) fn write_server_global_value(
    world: &mut World,
    entity: Entity,
    key: AbilityKey,
    value: f32,
) {
    world
        .entity_mut(entity)
        .entry::<ServerGlobalValues>()
        .or_default()
        .into_mut()
        .0
        .insert(key, value);

    let Some((scene, entity_id)) = scene_and_id(world, entity) else {
        debug!("{entity}: server global value {key:?} set outside a scene, not sent");
        return;
    };

    let notify = ServerGlobalValueChangeNotify {
        entity_id,
        key_hash: key.0.0,
        value,
        ..ServerGlobalValueChangeNotify::default()
    };

    send(world, Recipient::Scene { scene, except: None }, notify);
}

/// The entity's scene and the id clients know it by.
///
/// The scene root is `SCENE_ENTITY_ID`.
pub(crate) fn scene_and_id(world: &World, entity: Entity) -> Option<(Entity, u32)> {
    if world.get::<SceneRoot>(entity).is_some() {
        return Some((entity, SCENE_ENTITY_ID.raw()));
    }
    let in_scene = world.get::<InScene>(entity)?;

    Some((in_scene.scene, in_scene.id.raw()))
}

/// Client global values, then our `SGV_` store.
pub fn dynamic_value(world: &World, entity: Entity, key: AbilityKey) -> Option<f32> {
    let client = world.get::<GlobalValues>(entity);
    let server = world.get::<ServerGlobalValues>(entity);

    client
        .and_then(|values| values.get(key))
        .or_else(|| server.and_then(|values| values.get(key)))
}

/// Takes any key, `SGV_` ones included.
pub(crate) fn set_dynamic_value(world: &mut World, entity: Entity, key: AbilityKey, value: f32) {
    let mut entity = world.entity_mut(entity);
    let mut values = entity.entry::<GlobalValues>().or_default().into_mut();
    values.0.insert(key, value);
}

/// A float entry as sync messages carry it, keys sorted by hash.
pub(crate) fn scalar_entries(
    values: impl Iterator<Item = (AbilityKey, f32)>,
) -> Vec<AbilityScalarValueEntry> {
    values
        .map(|(key, value)| AbilityScalarValueEntry {
            key: Some(AbilityString {
                r#type: Some(ability_string::Type::Hash(key.0.0)),
                ..AbilityString::default()
            }),
            value_type: AbilityScalarType::FLOAT,
            value: Some(ability_scalar_value_entry::Value::FloatValue(value)),
            ..AbilityScalarValueEntry::default()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use open_shen_types::Vec3;

    use super::*;
    use crate::testing::{Harness, OWNER, SERVER_VALUE};

    fn entry(key: ability_string::Type, value: f32) -> AbilityScalarValueEntry {
        AbilityScalarValueEntry {
            key: Some(AbilityString { r#type: Some(key), ..AbilityString::default() }),
            value: Some(ability_scalar_value_entry::Value::FloatValue(value)),
            ..AbilityScalarValueEntry::default()
        }
    }

    fn named(name: &str, value: f32) -> AbilityScalarValueEntry {
        entry(ability_string::Type::Str(name.to_owned()), value)
    }

    #[test]
    fn a_client_write_to_an_sgv_key_is_ignored() {
        let mut world = World::new();
        let entity = world.spawn_empty().id();

        assert!(!set_global_value(&mut world, entity, &named("SGV_Shield", 1.0)).unwrap());
        assert!(set_global_value(&mut world, entity, &named("Charge", 2.0)).unwrap());

        let values = world.get::<GlobalValues>(entity).unwrap();
        assert_eq!(values.get(key_hash("SGV_Shield")), None);
        assert_eq!(values.get(key_hash("Charge")), Some(2.0));
    }

    #[test]
    fn a_client_write_to_a_hashed_sgv_key_is_ignored_and_to_another_hash_taken() {
        let mut harness = Harness::new();
        let avatar = harness.world.spawn_empty().id();
        let hashed = |name| entry(ability_string::Type::Hash(key_hash(name).0.0), 2.0);
        let world = &mut harness.world;

        assert!(!set_global_value(world, avatar, &hashed(SERVER_VALUE)).unwrap());
        assert!(set_global_value(world, avatar, &hashed("Charge")).unwrap());

        let values = world.get::<GlobalValues>(avatar).unwrap();
        assert_eq!(values.get(key_hash(SERVER_VALUE)), None);
        assert_eq!(values.get(key_hash("Charge")), Some(2.0));
    }

    #[test]
    fn a_non_finite_global_value_is_dropped() {
        let mut world = World::new();
        let entity = world.spawn_empty().id();

        for value in [f32::NAN, f32::INFINITY] {
            assert!(!set_global_value(&mut world, entity, &named("Charge", value)).unwrap());
        }

        assert!(world.get::<GlobalValues>(entity).is_none());
    }

    #[test]
    fn an_omitted_float_value_is_stored_as_zero() {
        let mut world = World::new();
        let entity = world.spawn_empty().id();
        let mut omitted = named("_ABILITY_UziExplode_Count", 1.0);
        set_global_value(&mut world, entity, &omitted).unwrap();
        omitted.value = None;

        assert!(set_global_value(&mut world, entity, &omitted).unwrap());

        let values = world.get::<GlobalValues>(entity).unwrap();
        assert_eq!(values.get(key_hash("_ABILITY_UziExplode_Count")), Some(0.0));
    }

    #[test]
    fn adding_a_server_global_value_creates_it_unclamped_then_floors_the_sum_at_zero() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        harness.clear_sent();

        let world = &mut harness.world;
        assert_eq!(
            add_server_global_value(world, avatar, "SGV_Coin", -2.0),
            Some(-2.0)
        );
        assert_eq!(
            add_server_global_value(world, avatar, "SGV_Coin", 5.0),
            Some(3.0)
        );
        assert_eq!(
            add_server_global_value(world, avatar, "SGV_Coin", -10.0),
            Some(0.0)
        );
        assert_eq!(add_server_global_value(world, avatar, "Coin", 1.0), None);

        let values = harness.world.get::<ServerGlobalValues>(avatar).unwrap();
        assert_eq!(values.get(key_hash("SGV_Coin")), Some(0.0));
        assert_eq!(values.get(key_hash("Coin")), None);
        let sent = harness.sent::<ServerGlobalValueChangeNotify>();
        let carried: Vec<f32> = sent.iter().map(|(_, notify)| notify.value).collect();
        assert_eq!(carried, [-2.0, 3.0, 0.0]);
    }

    #[test]
    fn adding_to_an_sgv_key_held_as_a_dynamic_value_sums_the_single_map() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        let key = key_hash("SGV_Coin");

        let world = &mut harness.world;
        set_dynamic_value(world, avatar, key, 4.0);
        assert_eq!(
            add_server_global_value(world, avatar, "SGV_Coin", -1.0),
            Some(3.0)
        );
        assert_eq!(dynamic_value(world, avatar, key), Some(3.0));
        assert_eq!(
            add_server_global_value(world, avatar, "SGV_Coin", 2.0),
            Some(5.0)
        );
        assert_eq!(dynamic_value(world, avatar, key), Some(5.0));
    }

    #[test]
    fn only_an_add_to_a_teams_held_key_raises_the_team_change() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        let team = harness.team_entity(OWNER, scene);

        let world = &mut harness.world;
        add_server_global_value(world, team, "SGV_Block", 2.0);
        add_server_global_value(world, team, "SGV_Block", -1.0);
        add_server_global_value(world, avatar, "SGV_Block", 3.0);
        add_server_global_value(world, avatar, "SGV_Block", -1.0);
        harness.settle();

        let changed = harness.events::<TeamServerGlobalValueChanged>();
        let expected =
            TeamServerGlobalValueChanged { uid: OWNER, key: "SGV_Block".into(), value: 1.0 };
        assert_eq!(changed, [expected]);
    }

    #[test]
    fn a_hashed_key_writes_under_its_hash() {
        let mut world = World::new();
        let entity = world.spawn_empty().id();
        let hash = key_hash("Charge").0.0;

        set_global_value(
            &mut world,
            entity,
            &entry(ability_string::Type::Hash(hash), 3.0),
        )
        .unwrap();
        clear_global_value(
            &mut world,
            entity,
            &AbilityString {
                r#type: Some(ability_string::Type::Str("Other".into())),
                ..AbilityString::default()
            },
        )
        .unwrap();

        let values = world.get::<GlobalValues>(entity).unwrap();
        assert_eq!(values.get(key_hash("Charge")), Some(3.0));
    }

    #[test]
    fn a_key_without_str_or_hash_fails() {
        let mut world = World::new();
        let entity = world.spawn_empty().id();
        let keyless = AbilityScalarValueEntry::default();

        let error = set_global_value(&mut world, entity, &keyless).unwrap_err();
        assert!(matches!(error, AbilityError::EmptyKey));
    }

    #[test]
    fn a_server_global_value_reaches_every_scene_player() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        harness.enter(OWNER, scene, Vec3::ZERO);
        let team = harness.team_entity(OWNER, scene);
        harness.clear_sent();

        assert!(set_server_global_value(
            &mut harness.world,
            team,
            "SGV_Shield",
            4.0
        ));

        let sent = harness.sent::<ServerGlobalValueChangeNotify>();
        let everyone = Recipient::Scene { scene, except: None };
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, everyone);
        assert_eq!(sent[0].1.key_hash, key_hash("SGV_Shield").0.0);
        assert_eq!(sent[0].1.value, 4.0);
        assert_eq!(sent[0].1.entity_id, harness.entity_id(team));
        let values = harness.world.get::<ServerGlobalValues>(team).unwrap();
        assert_eq!(values.get(key_hash("SGV_Shield")), Some(4.0));
    }

    #[test]
    fn a_global_value_update_carries_delta_or_value_to_one_player_and_keeps_nothing() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        harness.enter(OWNER, scene, Vec3::ZERO);
        let team = harness.team_entity(OWNER, scene);
        let outside = harness.world.spawn_empty().id();
        harness.clear_sent();
        let key = key_hash("GV_Mark");
        let to = Recipient::Player(OWNER);

        let world = &mut harness.world;
        assert!(send_global_value_update(
            world,
            team,
            to.clone(),
            key,
            GlobalValueUpdate::Add(2.0)
        ));
        assert!(send_global_value_update(
            world,
            team,
            to.clone(),
            key,
            GlobalValueUpdate::Set(5.0)
        ));
        assert!(!send_global_value_update(
            world,
            outside,
            to.clone(),
            key,
            GlobalValueUpdate::Set(1.0)
        ));

        let sent = harness.sent::<ServerUpdateGlobalValueNotify>();
        assert_eq!(sent.len(), 2);
        assert!(sent.iter().all(|(recipient, _)| *recipient == to));
        let id = harness.entity_id(team);
        let fields = |notify: &ServerUpdateGlobalValueNotify| {
            (
                notify.entity_id,
                notify.key_hash,
                notify.update_type,
                notify.delta,
                notify.value,
            )
        };

        assert_eq!(fields(&sent[0].1), (id, key.0.0, UpdateType::ADD, 2.0, 0.0));
        assert_eq!(fields(&sent[1].1), (id, key.0.0, UpdateType::SET, 0.0, 5.0));
        assert_eq!(dynamic_value(&harness.world, team, key), None);
        harness.settle();
        let raised = harness.events::<GlobalValueUpdated>();
        let expected = [GlobalValueUpdate::Add(2.0), GlobalValueUpdate::Set(5.0)]
            .map(|update| GlobalValueUpdated { entity: team, key, update });
        assert_eq!(raised, expected);
    }

    #[test]
    fn a_key_without_the_sgv_prefix_is_refused() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        harness.clear_sent();

        assert!(!set_server_global_value(
            &mut harness.world,
            avatar,
            "Shield",
            4.0
        ));

        assert!(harness.sent::<ServerGlobalValueChangeNotify>().is_empty());
        assert!(harness.world.get::<ServerGlobalValues>(avatar).is_none());
    }

    #[test]
    fn seeding_keeps_the_sgv_keys_and_sends_nothing() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        harness.clear_sent();
        let values = BTreeMap::from([("SGV_Ambush".to_owned(), 2.0), ("Shield".to_owned(), 4.0)]);

        seed_server_global_values(&mut harness.world, avatar, &values);

        assert!(harness.sent::<ServerGlobalValueChangeNotify>().is_empty());
        let values = harness.world.get::<ServerGlobalValues>(avatar).unwrap();
        assert_eq!(
            values.iter().collect::<Vec<_>>(),
            [(key_hash("SGV_Ambush"), 2.0)]
        );
    }

    #[test]
    fn an_unset_reaction_damage_value_reads_zero_only_under_the_server_switch() {
        let mut world = World::new();
        let entity = world.spawn_empty().id();
        let damage = "ElementAbility_Electric_BaseReactionDamage";
        set_dynamic_value(&mut world, entity, key_hash(damage), 40.0);
        set_dynamic_value(&mut world, entity, key_hash("_Charge"), 2.0);

        assert_eq!(read_dynamic_float(&world, entity, damage), 40.0);
        world.insert_resource(AbilitySwitches {
            use_server_dynamic_value: true,
            ..AbilitySwitches::default()
        });

        assert_eq!(read_dynamic_float(&world, entity, damage), 0.0);
        assert_eq!(read_dynamic_float(&world, entity, "_Charge"), 2.0);
        set_server_dynamic_value(&mut world, entity, key_hash(damage), 55.0);
        assert_eq!(read_dynamic_float(&world, entity, damage), 55.0);
    }

    #[test]
    fn a_server_dynamic_value_sends_nothing_and_stays_out_of_the_client_maps() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        harness.clear_sent();

        set_server_dynamic_value(&mut harness.world, avatar, key_hash("_Damage"), 9.0);

        assert!(harness.sent::<ServerGlobalValueChangeNotify>().is_empty());
        assert!(harness.sent::<ServerUpdateGlobalValueNotify>().is_empty());
        assert_eq!(
            dynamic_value(&harness.world, avatar, key_hash("_Damage")),
            None
        );
        let held = harness.world.get::<ServerDynamicValues>(avatar).unwrap();
        assert_eq!(held.get(key_hash("_Damage")), Some(9.0));
    }

    #[test]
    fn a_scene_value_names_the_scene_entity() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        harness.clear_sent();

        set_server_global_value(&mut harness.world, scene, "SGV_Weather", 1.0);

        let sent = harness.sent::<ServerGlobalValueChangeNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1.entity_id, SCENE_ENTITY_ID.raw());
    }
}
