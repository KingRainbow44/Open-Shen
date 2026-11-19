use std::collections::HashSet;

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_resources::{AbilityKey, ConfigEntity, key_hash};
use open_shen_types::AbilityHash;
use open_shen_world_scene::ids::InScene;
use tracing::warn;

use crate::instance::{Abilities, DEFAULT_OVERRIDE, InitState, Origin, remove_ability};
use crate::sync::send_ability_change;

/// One wanted embryo; embryo ids are positional, so the order of a wanted list matters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Wanted {
    pub name: AbilityHash,
    pub override_name: AbilityKey,
    pub origin: Origin,
}

impl Wanted {
    pub(crate) fn named(name: &str, override_name: &str, origin: Origin) -> Self {
        let override_name = if override_name.is_empty() {
            DEFAULT_OVERRIDE
        } else {
            key_hash(override_name)
        };
        Self {
            name: AbilityHash::of(name),
            override_name,
            origin,
        }
    }
}

/// Hashes already warned about, so a missing config warns once per world.
#[derive(Resource, Default)]
pub(crate) struct MissingConfigs(HashSet<AbilityHash>);

pub(crate) fn config_wanted(config: &ConfigEntity, origin: Origin) -> Vec<Wanted> {
    config
        .abilities
        .iter()
        .filter(|ability| !ability.ability_name.is_empty())
        .map(|ability| Wanted::named(&ability.ability_name, &ability.ability_override, origin))
        .collect()
}

pub(crate) fn default_wanted<'a>(names: impl IntoIterator<Item = &'a String>) -> Vec<Wanted> {
    names
        .into_iter()
        .filter(|name| !name.is_empty())
        .map(|name| Wanted::named(name, "", Origin::Default))
        .collect()
}

/// Avatar embryo order: config, `defaultAvatarAbilities`, then grants in source order.
pub(crate) fn avatar_wanted(world: &World, avatar: Entity) -> Vec<Wanted> {
    let data = world.resource::<GameData>().0.clone();
    let mut wanted = Vec::new();
    if let Some(config) = world
        .get::<Avatar>(avatar)
        .and_then(|avatar| data.avatar().avatars.get(avatar.avatar_id))
        .and_then(|row| data.path_hashes().path(row.combat_config_hash))
        .and_then(|path| data.ability().entities.get(path))
    {
        wanted.extend(config_wanted(config, Origin::Config));
    }
    wanted.extend(default_wanted(
        &data.ability().defaults.default_avatar_abilities,
    ));
    if let Some(granted) = world.get::<GrantedAbilities>(avatar) {
        wanted.extend(granted.all().map(|name| Wanted {
            name,
            override_name: DEFAULT_OVERRIDE,
            origin: Origin::Granted,
        }));
    }
    wanted
}

/// Diffs the entity's embryo instances against `wanted`, returning whether any changed.
pub(crate) fn reconcile(world: &mut World, entity: Entity, wanted: &[Wanted]) -> bool {
    let current: Vec<(crate::ids::InstancedAbilityId, AbilityHash, AbilityKey)> = world
        .get::<Abilities>(entity)
        .map(|abilities| {
            abilities
                .iter()
                .filter(|instance| instance.origin.is_embryo())
                .map(|instance| (instance.id, instance.config.hash, instance.override_name))
                .collect()
        })
        .unwrap_or_default();
    let mut kept = vec![false; current.len()];
    let mut missing = Vec::new();
    for want in wanted {
        let held = current
            .iter()
            .enumerate()
            .position(|(index, (_, name, over))| {
                !kept[index] && *name == want.name && *over == want.override_name
            });
        match held {
            Some(index) => kept[index] = true,
            None => missing.push(*want),
        }
    }

    let mut changed = false;
    for ((id, _, _), kept) in current.iter().zip(&kept) {
        if !kept {
            changed |= remove_ability(world, entity, *id);
        }
    }

    let data = world.resource::<GameData>().0.clone();
    world.entity_mut(entity).entry::<Abilities>().or_default();
    for want in missing {
        let Some(config) = data.ability().configs.by_hash(want.name) else {
            if world.resource_mut::<MissingConfigs>().0.insert(want.name) {
                warn!(
                    "no ability config with hash {}, left out of {entity}",
                    want.name
                );
            }
            continue;
        };
        let mut abilities = world.get_mut::<Abilities>(entity).expect("inserted above");
        abilities.insert(None, config.clone(), want.override_name, want.origin);
        changed = true;
    }
    changed
}

/// React schedule: rebuilds an avatar's embryos on a new avatar or a grant change.
pub(crate) fn sync_granted_abilities(
    world: &mut World,
    avatars: &mut QueryState<GrantQuery, GrantFilter>,
) {
    let changed: Vec<(Entity, bool)> = avatars
        .iter(world)
        .map(|(avatar, abilities)| (avatar, abilities.is_some()))
        .collect();
    for (avatar, existed) in changed {
        let wanted = avatar_wanted(world, avatar);
        let refreshed = reconcile(world, avatar, &wanted);
        let initialized = world
            .get::<Abilities>(avatar)
            .is_some_and(|abilities| abilities.init == InitState::Finished);
        if existed && refreshed && initialized && world.get::<InScene>(avatar).is_some() {
            send_ability_change(world, avatar);
        }
    }
}

pub(crate) type GrantQuery = (Entity, Option<&'static Abilities>);
pub(crate) type GrantFilter = (With<Avatar>, Or<(Added<Avatar>, Changed<GrantedAbilities>)>);

#[cfg(test)]
mod tests {
    use open_shen_proto::game::AbilityChangeNotify;
    use open_shen_types::Vec3;

    use super::*;
    use crate::testing::{
        AVATAR_CONFIG_ABILITY, DEFAULT_AVATAR_ABILITY, GRANTED, Harness, OWNER, SHIELD,
    };

    fn names(harness: &Harness, entity: Entity) -> Vec<(u32, AbilityHash, Origin)> {
        harness
            .world
            .get::<Abilities>(entity)
            .unwrap()
            .iter()
            .map(|instance| (instance.id.0, instance.config.hash, instance.origin))
            .collect()
    }

    fn grant(
        harness: &mut Harness,
        avatar: Entity,
        source: AbilitySource,
        names: Vec<AbilityHash>,
    ) {
        let mut entity = harness.world.entity_mut(avatar);
        let mut granted = entity.entry::<GrantedAbilities>().or_default().into_mut();
        GrantedAbilities::set(&mut granted, source, names);
        harness.settle();
    }

    #[test]
    fn avatar_embryo_order_matches_the_documented_sources() {
        let mut harness = Harness::new();
        let avatar = harness.world.spawn(GrantedAbilities::default()).id();
        let mut held = harness.world.get_mut::<GrantedAbilities>(avatar).unwrap();
        GrantedAbilities::set(&mut held, AbilitySource::Talent, vec![SHIELD]);
        GrantedAbilities::set(&mut held, AbilitySource::SkillDepot, vec![GRANTED]);

        harness.make_avatar(avatar, OWNER);

        assert_eq!(
            names(&harness, avatar),
            [
                (1, AVATAR_CONFIG_ABILITY, Origin::Config),
                (2, DEFAULT_AVATAR_ABILITY, Origin::Default),
                (3, GRANTED, Origin::Granted),
                (4, SHIELD, Origin::Granted)
            ]
        );
    }

    #[test]
    fn a_removed_grant_removes_its_instance() {
        let mut harness = Harness::new();
        let avatar = harness.avatar(OWNER);
        grant(
            &mut harness,
            avatar,
            AbilitySource::Talent,
            vec![SHIELD, GRANTED],
        );

        grant(&mut harness, avatar, AbilitySource::Talent, vec![GRANTED]);

        let held: Vec<_> = names(&harness, avatar)
            .into_iter()
            .map(|(_, name, _)| name)
            .collect();
        assert_eq!(
            held,
            [AVATAR_CONFIG_ABILITY, DEFAULT_AVATAR_ABILITY, GRANTED]
        );
    }

    #[test]
    fn an_unknown_ability_hash_is_skipped_with_a_warning() {
        let mut harness = Harness::new();
        let avatar = harness.avatar(OWNER);
        let unknown = AbilityHash::of("NotInThePack");

        grant(
            &mut harness,
            avatar,
            AbilitySource::Talent,
            vec![unknown, SHIELD],
        );

        let held: Vec<_> = names(&harness, avatar)
            .into_iter()
            .map(|(_, name, _)| name)
            .collect();
        assert_eq!(
            held,
            [AVATAR_CONFIG_ABILITY, DEFAULT_AVATAR_ABILITY, SHIELD]
        );
        assert!(
            harness
                .world
                .resource::<MissingConfigs>()
                .0
                .contains(&unknown)
        );
    }

    #[test]
    fn a_grant_change_after_init_refreshes_the_viewers() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        grant(&mut harness, avatar, AbilitySource::Talent, vec![SHIELD]);
        assert!(
            harness.sent::<AbilityChangeNotify>().is_empty(),
            "not yet initialized"
        );
        harness.world.get_mut::<Abilities>(avatar).unwrap().init = InitState::Finished;

        grant(&mut harness, avatar, AbilitySource::Talent, vec![GRANTED]);

        let sent = harness.sent::<AbilityChangeNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Players(vec![OWNER]));
        assert_eq!(sent[0].1.entity_id, harness.entity_id(avatar));
        let embryos = &sent[0]
            .1
            .ability_control_block
            .as_ref()
            .unwrap()
            .ability_embryo_list;
        assert_eq!(embryos.last().unwrap().ability_name_hash, GRANTED.0);
    }
}
