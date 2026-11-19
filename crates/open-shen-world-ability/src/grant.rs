use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_resources::{AbilityKey, ConfigEntity, EntityAbility, ResourcePack, key_hash};
use open_shen_types::{AbilityHash, GadgetId, MonsterId};
use open_shen_world_scene::ids::InScene;
use tracing::{debug, warn};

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
    entries_wanted(&config.abilities, origin)
}

fn entries_wanted<'a>(
    entries: impl IntoIterator<Item = &'a EntityAbility>,
    origin: Origin,
) -> Vec<Wanted> {
    entries
        .into_iter()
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

/// What a monster's embryos depend on beyond its excel row; `affixes` sorted, as official.
pub struct MonsterEmbryos<'a> {
    pub monster_id: MonsterId,
    pub affixes: &'a [u32],
    pub is_elite: bool,
    pub is_light_config: bool,
}

/// Official `getAllCommonAbility` for a monster; none while the pack hides the non-humanoid list.
pub fn init_monster_abilities(world: &mut World, monster: Entity, embryos: &MonsterEmbryos) {
    let data = world.resource::<GameData>().0.clone();
    let Some(non_humanoid) = non_humanoid_list(&data) else {
        return;
    };
    let mut affixes = Vec::with_capacity(embryos.affixes.len());
    for id in embryos.affixes {
        let Some(affix) = data.monster().affixes.get(*id) else {
            warn!("{monster}: monster affix {id} is not in the pack, no abilities");
            return;
        };
        affixes.push(affix);
    }
    let defaults = &data.ability().defaults;
    let affix_names = |pre_add: bool| {
        affixes
            .iter()
            .filter(move |affix| affix.pre_add == pre_add)
            .flat_map(|affix| &affix.ability_name)
    };

    let mut wanted = default_wanted(affix_names(true));
    wanted.extend(default_wanted(non_humanoid));
    if let Some(config) = data
        .monster()
        .monsters
        .get(embryos.monster_id)
        .and_then(|row| data.path_hashes().path(row.combat_config_hash))
        .and_then(|path| data.ability().entities.get(path))
    {
        let kept = config
            .abilities
            .iter()
            .filter(|ability| !(embryos.is_light_config && ability.light_weight_remove));
        wanted.extend(entries_wanted(kept, Origin::Config));
    }
    if embryos.is_elite {
        wanted.extend(default_wanted([&defaults.monster_elite_ability_name]));
    }
    wanted.extend(default_wanted(affix_names(false)));

    reconcile(world, monster, &wanted);
}

/// Official `Gadget::initAbility`; a moving gadget waits on the non-humanoid list as a monster.
pub fn init_gadget_abilities(world: &mut World, gadget: Entity, gadget_id: GadgetId) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.gadget().gadgets.get(gadget_id) else {
        return;
    };
    let Some(config) = data.ability().gadgets.get(&row.json_name) else {
        return;
    };
    let mut wanted = Vec::new();
    let kind = config.movement.kind.as_str();
    // 7.2 hides some move class names; a hidden one may be non-humanoid and shift every id.
    if row.has_move && !kind.is_empty() && !kind.starts_with("Config") {
        debug!("gadget {gadget_id}: move type {kind} is obfuscated, no abilities");
        return;
    }
    if row.has_move && NON_HUMANOID_MOVES.contains(&kind) {
        let Some(non_humanoid) = non_humanoid_list(&data) else {
            return;
        };
        wanted.extend(default_wanted(non_humanoid));
    }
    wanted.extend(config_wanted(config, Origin::Config));

    reconcile(world, gadget, &wanted);
}

/// The moves official `Gadget::initAbility` counts as non-humanoid, matched by exact type.
const NON_HUMANOID_MOVES: [&str; 4] = [
    "ConfigSimpleMove",
    "ConfigRigidbodyMove",
    "ConfigAnimatorMove",
    "ConfigMixinDriveMove",
];

/// Embryo ids are positional, so a missing list would shift every id after it.
fn non_humanoid_list(data: &ResourcePack) -> Option<&Vec<String>> {
    static UNNAMED: AtomicBool = AtomicBool::new(false);
    let list = data.ability().defaults.non_humanoid_move_abilities.as_ref();
    if list.is_none() && !UNNAMED.swap(true, Ordering::Relaxed) {
        debug!("nonHumanoidMoveAbilities unnamed, no monster or moving gadget abilities");
    }
    list
}

pub(crate) type GrantQuery = (Entity, Option<&'static Abilities>);
pub(crate) type GrantFilter = (With<Avatar>, Or<(Added<Avatar>, Changed<GrantedAbilities>)>);

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_proto::game::AbilityChangeNotify;
    use open_shen_types::Vec3;

    use super::*;
    use crate::testing::{
        self, AVATAR_CONFIG_ABILITY, DEFAULT_AVATAR_ABILITY, DRIVEN_GADGET, GRANTED,
        HIDDEN_MOVE_GADGET, Harness, MONSTER, OWNER, POST_AFFIX, PRE_AFFIX, ROLLING_GADGET, SHIELD,
        STILL_GADGET,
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

    fn embryo_names(harness: &Harness, entity: Entity) -> Option<Vec<AbilityHash>> {
        let abilities = harness.world.get::<Abilities>(entity)?;
        Some(
            abilities
                .iter()
                .map(|instance| instance.config.hash)
                .collect(),
        )
    }

    fn name_non_humanoid_list(harness: &mut Harness) {
        let mut tables = testing::ability_tables();
        tables.defaults.non_humanoid_move_abilities = Some(vec!["NonHumanoid_Test".to_owned()]);
        let mut pack = testing::pack();
        pack.set_ability(tables);
        harness.world.insert_resource(GameData(Arc::new(pack)));
    }

    fn monster(is_elite: bool, is_light_config: bool) -> MonsterEmbryos<'static> {
        MonsterEmbryos {
            monster_id: MONSTER,
            affixes: &[POST_AFFIX, PRE_AFFIX],
            is_elite,
            is_light_config,
        }
    }

    #[test]
    fn a_monster_gets_pre_affixes_the_non_humanoid_list_config_elite_then_affixes() {
        let mut harness = Harness::new();
        name_non_humanoid_list(&mut harness);
        let entity = harness.world.spawn_empty().id();

        init_monster_abilities(&mut harness.world, entity, &monster(true, false));

        let names = [
            "Affix_Pre",
            "NonHumanoid_Test",
            "Monster_Test_Light",
            "Monster_Test_Config",
            "Elite_Test",
            "Affix_Post",
        ];
        assert_eq!(
            embryo_names(&harness, entity),
            Some(names.map(AbilityHash::of).to_vec())
        );
    }

    #[test]
    fn a_light_config_monster_leaves_out_light_weight_entries() {
        let mut harness = Harness::new();
        name_non_humanoid_list(&mut harness);
        let entity = harness.world.spawn_empty().id();

        init_monster_abilities(&mut harness.world, entity, &monster(false, true));

        let names = [
            "Affix_Pre",
            "NonHumanoid_Test",
            "Monster_Test_Config",
            "Affix_Post",
        ];
        assert_eq!(
            embryo_names(&harness, entity),
            Some(names.map(AbilityHash::of).to_vec())
        );
    }

    #[test]
    fn a_monster_gets_no_abilities_while_the_non_humanoid_list_is_unnamed() {
        let mut harness = Harness::new();
        let entity = harness.world.spawn_empty().id();

        init_monster_abilities(&mut harness.world, entity, &monster(false, false));

        assert_eq!(embryo_names(&harness, entity), None);
    }

    #[test]
    fn a_moving_gadget_gets_the_non_humanoid_list_before_its_config() {
        let mut harness = Harness::new();
        name_non_humanoid_list(&mut harness);
        let entity = harness.world.spawn_empty().id();

        init_gadget_abilities(&mut harness.world, entity, ROLLING_GADGET);

        let names = ["NonHumanoid_Test", "Gadget_Test_Rolling"];
        assert_eq!(
            embryo_names(&harness, entity),
            Some(names.map(AbilityHash::of).to_vec())
        );
    }

    #[test]
    fn a_mixin_drive_gadget_gets_the_non_humanoid_list_first() {
        let mut harness = Harness::new();
        name_non_humanoid_list(&mut harness);
        let entity = harness.world.spawn_empty().id();

        init_gadget_abilities(&mut harness.world, entity, DRIVEN_GADGET);

        let names = ["NonHumanoid_Test", "Gadget_Test_Driven"];
        assert_eq!(
            embryo_names(&harness, entity),
            Some(names.map(AbilityHash::of).to_vec())
        );
    }

    #[test]
    fn a_gadget_with_an_obfuscated_move_gets_no_abilities() {
        let mut harness = Harness::new();
        name_non_humanoid_list(&mut harness);
        let entity = harness.world.spawn_empty().id();

        init_gadget_abilities(&mut harness.world, entity, HIDDEN_MOVE_GADGET);

        assert_eq!(embryo_names(&harness, entity), None);
    }

    #[test]
    fn a_still_gadget_gets_its_config_even_with_the_list_unnamed() {
        let mut harness = Harness::new();
        let (still, rolling) = (
            harness.world.spawn_empty().id(),
            harness.world.spawn_empty().id(),
        );

        init_gadget_abilities(&mut harness.world, still, STILL_GADGET);
        init_gadget_abilities(&mut harness.world, rolling, ROLLING_GADGET);

        assert_eq!(
            embryo_names(&harness, still),
            Some(vec![AbilityHash::of("Gadget_Test_Still")])
        );
        assert_eq!(embryo_names(&harness, rolling), None);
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
