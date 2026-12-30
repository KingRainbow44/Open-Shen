pub mod ids;

use std::collections::BTreeMap;
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_resources::{AbilityKey, ConfigAbility};
use open_shen_types::AbilityHash;
use tracing::debug;

use crate::error::AbilityError;
use crate::exec::mixins::{attach_ability, detach_ability};
use crate::grant::seed_talent_specials;
use crate::instance::ids::InstancedAbilityId;
use crate::modifier::{Modifiers, remove_modifier};
use crate::values::OverrideMap;

/// The override name an empty `abilityOverride` and an empty `AbilityString` stand for.
pub const DEFAULT_OVERRIDE: AbilityKey = AbilityKey(AbilityHash::of("Default"));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The entity config's own `abilities` list.
    Config,
    /// A `ConfigGlobalCombat` default list, a level entity config list, or monster affixes.
    Default,
    /// The entity's `GrantedAbilities`, or a script's loan (`grant/lent.rs`).
    Granted,
    /// A target ability of an ability group the owning player holds (`grant/group.rs`).
    Group,
    /// A team ability zone the owning player stands in (`grant/zone.rs`).
    Zone,
    /// A level bank with stuff in it (`level_bank.rs`).
    Bank,
    /// `ABILITY_META_ADD_NEW_ABILITY`. Never an embryo.
    Client,
}

impl Origin {
    pub const fn is_embryo(self) -> bool {
        !matches!(self, Self::Client)
    }
}

#[derive(Clone, Debug)]
pub struct AbilityInstance {
    pub id: InstancedAbilityId,
    pub config: Arc<ConfigAbility>,
    pub override_name: AbilityKey,
    pub overrides: OverrideMap,
    /// `SetOverrideMapValue` writes here, never the client's map.
    pub server_overrides: OverrideMap,
    pub origin: Origin,
    /// `ABILITY_META_SPECIAL_FLOAT_ARGUMENT` while `is_on`.
    pub special_argument: Option<f32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InitState {
    #[default]
    Pending,
    /// The authority's `ClientAbilityInitFinishNotify` arrived.
    Finished,
}

/// An entry of the server's own list behind the control block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Embryo {
    pub id: InstancedAbilityId,
    pub name: AbilityHash,
    pub override_name: AbilityKey,
}

#[derive(Component, Clone, Debug, Default)]
pub struct Abilities {
    instances: BTreeMap<InstancedAbilityId, AbilityInstance>,
    /// Client add and remove never touch this, so a client edit can't shrink the control block.
    embryos: Vec<Embryo>,
    next_id: u32,
    pub init: InitState,
    /// The 7.2 client added an ability in a payload its protocol lacks.
    pub(crate) unseen_adds: bool,
}

impl Abilities {
    pub fn get(&self, id: InstancedAbilityId) -> Option<&AbilityInstance> {
        self.instances.get(&id)
    }

    pub fn get_mut(&mut self, id: InstancedAbilityId) -> Option<&mut AbilityInstance> {
        self.instances.get_mut(&id)
    }

    /// In instance id order.
    pub fn iter(&self) -> impl Iterator<Item = &AbilityInstance> {
        self.instances.values()
    }

    /// In instance id order, whether or not the client still holds each one.
    pub(crate) fn embryos(&self) -> &[Embryo] {
        &self.embryos
    }

    pub(crate) fn embryo(&self, id: InstancedAbilityId) -> Option<&Embryo> {
        self.embryos.iter().find(|embryo| embryo.id == id)
    }

    pub(crate) fn drop_embryo(&mut self, id: InstancedAbilityId) {
        self.embryos.retain(|embryo| embryo.id != id);
    }

    pub fn find_by_hash(&self, name: AbilityHash) -> Option<InstancedAbilityId> {
        self.instances
            .values()
            .find(|instance| instance.config.hash == name)
            .map(|instance| instance.id)
    }

    /// `None` takes the next free id.
    ///
    /// A taken id is replaced.
    pub(crate) fn insert(
        &mut self,
        id: Option<InstancedAbilityId>,
        config: Arc<ConfigAbility>,
        override_name: AbilityKey,
        origin: Origin,
    ) -> InstancedAbilityId {
        let next = self.next_id.max(1);
        let id = id.unwrap_or(InstancedAbilityId(next));
        self.next_id = next.max(id.0.saturating_add(1));
        if origin.is_embryo() {
            self.embryos
                .push(Embryo { id, name: config.hash, override_name });
        }

        let instance = AbilityInstance {
            id,
            config,
            override_name,
            overrides: OverrideMap::default(),
            server_overrides: OverrideMap::default(),
            origin,
            special_argument: None,
        };

        if let Some(replaced) = self.instances.insert(id, instance) {
            debug!("ability {id:?} ({}) replaced", replaced.config.name);
        }

        id
    }

    fn remove(&mut self, id: InstancedAbilityId) -> Option<AbilityInstance> {
        self.instances.remove(&id)
    }
}

/// Adds under the next free id, inserting `Abilities` if the entity has none.
pub fn add_ability(
    world: &mut World,
    entity: Entity,
    name: AbilityHash,
    override_name: AbilityKey,
    origin: Origin,
) -> Result<InstancedAbilityId, AbilityError> {
    let data = world.resource::<GameData>().0.clone();
    let config = data
        .ability()
        .configs
        .by_hash(name)
        .ok_or(AbilityError::UnknownAbility(name))?
        .clone();
    let mut holder = world.entity_mut(entity);
    let mut abilities = holder.entry::<Abilities>().or_default().into_mut();
    let id = abilities.insert(None, config, override_name, origin);
    seed_talent_specials(world, entity, &[id]);
    attach_ability(world, entity, id);

    Ok(id)
}

/// Also removes every modifier on any entity that this instance is the parent of.
pub fn remove_ability(world: &mut World, entity: Entity, id: InstancedAbilityId) -> bool {
    detach_ability(world, entity, id);
    let Some(mut abilities) = world.get_mut::<Abilities>(entity) else {
        return false;
    };

    if abilities.remove(id).is_none() {
        return false;
    }

    remove_child_modifiers(world, entity, id);

    true
}

/// Every modifier on any entity whose parent is `id` on `entity`.
pub(crate) fn remove_child_modifiers(world: &mut World, entity: Entity, id: InstancedAbilityId) {
    let mut holders = world.query::<(Entity, &Modifiers)>();
    let children: Vec<_> = holders
        .iter(world)
        .flat_map(|(holder, modifiers)| {
            modifiers
                .iter()
                .filter(|modifier| {
                    modifier.parent_entity == Some(entity) && modifier.parent_ability == id
                })
                .map(move |modifier| (holder, modifier.key()))
                .collect::<Vec<_>>()
        })
        .collect();
    for (holder, key) in children {
        remove_modifier(world, holder, key);
    }
}

pub fn find_by_hash(
    world: &World,
    entity: Entity,
    name: AbilityHash,
) -> Option<InstancedAbilityId> {
    world.get::<Abilities>(entity)?.find_by_hash(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::ids::InstancedModifierId;
    use crate::modifier::{ModifierScope, apply_modifier};
    use crate::testing::{self, Harness, SHIELD, SWORD};

    #[test]
    fn embryos_get_ids_one_to_n_in_embryo_order() {
        let mut harness = Harness::new();
        let entity = harness.world.spawn_empty().id();

        let ids: Vec<_> = [SWORD, SHIELD, SWORD]
            .into_iter()
            .map(|name| {
                add_ability(
                    &mut harness.world,
                    entity,
                    name,
                    DEFAULT_OVERRIDE,
                    Origin::Config,
                )
                .unwrap()
            })
            .collect();

        assert_eq!(ids, [1, 2, 3].map(InstancedAbilityId));
        let abilities = harness.world.get::<Abilities>(entity).unwrap();
        let names: Vec<_> = abilities
            .iter()
            .map(|instance| instance.config.hash)
            .collect();
        assert_eq!(names, [SWORD, SHIELD, SWORD]);
        assert_eq!(abilities.find_by_hash(SHIELD), Some(InstancedAbilityId(2)));
    }

    #[test]
    fn a_client_added_ability_keeps_its_id() {
        let mut abilities = Abilities::default();
        let config = testing::config(SWORD);

        let chosen = abilities.insert(
            Some(InstancedAbilityId(9)),
            config.clone(),
            DEFAULT_OVERRIDE,
            Origin::Client,
        );
        let next = abilities.insert(None, config, DEFAULT_OVERRIDE, Origin::Client);

        assert_eq!(chosen, InstancedAbilityId(9));
        assert_eq!(next, InstancedAbilityId(10));
        assert!(!abilities.get(chosen).unwrap().origin.is_embryo());
    }

    #[test]
    fn an_unknown_ability_is_refused() {
        let mut harness = Harness::new();
        let entity = harness.world.spawn_empty().id();
        let unknown = AbilityHash::of("Unknown");

        let error = add_ability(
            &mut harness.world,
            entity,
            unknown,
            DEFAULT_OVERRIDE,
            Origin::Client,
        )
        .unwrap_err();

        assert!(matches!(error, AbilityError::UnknownAbility(hash) if hash == unknown));
    }

    #[test]
    fn removing_an_ability_removes_its_modifiers() {
        let mut harness = Harness::new();
        let owner = harness.world.spawn_empty().id();
        let other = harness.world.spawn_empty().id();
        let sword = add_ability(
            &mut harness.world,
            owner,
            SWORD,
            DEFAULT_OVERRIDE,
            Origin::Config,
        )
        .unwrap();
        let shield = add_ability(
            &mut harness.world,
            owner,
            SHIELD,
            DEFAULT_OVERRIDE,
            Origin::Config,
        )
        .unwrap();
        for (target, id, parent) in [(owner, 1, sword), (other, 2, sword), (other, 3, shield)] {
            let modifier = testing::modifier(owner, parent, id);
            apply_modifier(&mut harness.world, target, modifier).unwrap();
        }

        assert!(remove_ability(&mut harness.world, owner, sword));
        assert!(!remove_ability(&mut harness.world, owner, sword));

        let left = |entity| {
            harness
                .world
                .get::<Modifiers>(entity)
                .unwrap()
                .iter()
                .map(|modifier| modifier.id)
                .collect::<Vec<_>>()
        };

        assert!(left(owner).is_empty());
        assert_eq!(left(other), [InstancedModifierId(3)]);
        let shield_modifier = harness
            .world
            .get::<Modifiers>(other)
            .unwrap()
            .get((ModifierScope::Ability, InstancedModifierId(3)));
        assert!(shield_modifier.is_some());
    }
}
