pub mod group;
pub mod lent;
pub mod team;

pub(crate) mod area;
pub(crate) mod zone;

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_resources::{
    AbilityKey, ConfigEntity, EntityAbility, LevelEntity, MonsterAffixRow, ResourcePack,
    TalentMixin, key_hash,
};
use open_shen_types::{AbilityHash, GadgetId, Guid, MonsterId};
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::scene::level_config::LevelConfigs;
use tracing::{debug, warn};

use crate::exec::actions::top_owner;
use crate::exec::mixins::attach_ability;
use crate::exec::predicates::{FeatureTags, GadgetEntityType};
use crate::grant::group::avatar_group_wanted;
use crate::grant::lent::lent_wanted;
use crate::instance::ids::InstancedAbilityId;
use crate::instance::{Abilities, DEFAULT_OVERRIDE, Embryo, InitState, Origin, remove_ability};
use crate::modifier::state::TalentParams;
use crate::sync::send_ability_change;
use crate::values::{OverrideMap, insert_start_values};

/// One wanted embryo.
///
/// Embryo ids are positional, so the order of a wanted list matters.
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
        Self { name: AbilityHash::of(name), override_name, origin }
    }
}

/// Hashes already warned about, so a missing config warns once per world.
#[derive(Resource, Default)]
pub(crate) struct MissingConfigs(HashSet<AbilityHash>);

pub(crate) fn config_wanted(config: &ConfigEntity, origin: Origin) -> Vec<Wanted> {
    entries_wanted(&config.abilities, origin)
}

pub(crate) fn entries_wanted<'a>(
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

/// Keeps the first of each ability under one override.
pub(crate) fn drop_repeats(wanted: &mut Vec<Wanted>) {
    let mut seen = HashSet::new();
    wanted.retain(|want| seen.insert((want.name, want.override_name)));
}

/// In embryo order: config, its scene's level `avatarAbilities`, defaults, grants, groups, loans.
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

    if let Some(in_scene) = world.get::<InScene>(avatar) {
        for level in scene_levels(world, &data, in_scene.scene) {
            wanted.extend(entries_wanted(&level.avatar_abilities, Origin::Default));
        }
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

    if let Some((player, _)) = owner_of(world, avatar)
        && let Some(id) = world.get::<Avatar>(avatar).map(|avatar| avatar.avatar_id)
    {
        wanted.extend(avatar_group_wanted(world, player, id));
        let lent = lent_wanted(world, player, id, &wanted);
        wanted.extend(lent);
    }

    wanted
}

/// The scene's level entity configs in the order added.
pub(crate) fn scene_levels<'a>(
    world: &World,
    data: &'a ResourcePack,
    scene: Entity,
) -> Vec<&'a LevelEntity> {
    let Some(configs) = world.get::<LevelConfigs>(scene) else {
        return Vec::new();
    };
    let levels = &data.ability().level_entities;

    configs
        .0
        .iter()
        .filter_map(|name| levels.get(name))
        .collect()
}

/// Diffs the entity's embryo list against `wanted` and reports whether it changed.
///
/// New instances take the talent specials into their server map.
pub(crate) fn reconcile(world: &mut World, entity: Entity, wanted: &[Wanted]) -> bool {
    let current: Vec<Embryo> = world
        .get::<Abilities>(entity)
        .map(|abilities| abilities.embryos().to_vec())
        .unwrap_or_default();
    let mut kept = vec![false; current.len()];
    let mut missing = Vec::new();
    for want in wanted {
        let held = current.iter().enumerate().position(|(index, embryo)| {
            !kept[index] && embryo.name == want.name && embryo.override_name == want.override_name
        });
        match held {
            Some(index) => kept[index] = true,
            None => missing.push(*want),
        }
    }

    let mut changed = false;
    for (embryo, kept) in current.iter().zip(&kept) {
        if !kept {
            let mut abilities = world
                .get_mut::<Abilities>(entity)
                .expect("held the embryo above");
            abilities.drop_embryo(embryo.id);
            let live = abilities.get(embryo.id);
            // The client may have removed it and put its own ability at the id.
            if live.is_some_and(|instance| instance.config.hash == embryo.name) {
                remove_ability(world, entity, embryo.id);
            }

            changed = true;
        }
    }

    let data = world.resource::<GameData>().0.clone();
    world.entity_mut(entity).entry::<Abilities>().or_default();
    let mut added = Vec::new();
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
        added.push(abilities.insert(None, config.clone(), want.override_name, want.origin));
    }

    seed_talent_specials(world, entity, &added);
    for id in &added {
        attach_ability(world, entity, *id);
    }

    changed || !added.is_empty()
}

/// Rebuilds an avatar's embryos on a new avatar or a grant change.
pub(crate) fn sync_granted_abilities(
    world: &mut World,
    avatars: &mut QueryState<GrantQuery, GrantFilter>,
) {
    let mut changed: Vec<(Option<Guid>, Entity, bool, bool)> = avatars
        .iter(world)
        .map(|(avatar, guid, abilities, talents)| {
            let talents_changed = talents.is_some_and(|talents| talents.is_changed());
            (
                guid.map(|guid| guid.0),
                avatar,
                abilities.is_some(),
                talents_changed,
            )
        })
        .collect();
    // On-field and benched avatars sit in different archetypes, whose order shifts.
    changed.sort_unstable_by_key(|&(guid, avatar, ..)| (guid, avatar));
    for (_, avatar, existed, talents_changed) in changed {
        let refreshed = refresh_grants(world, avatar, talents_changed);
        if existed && refreshed {
            tell_if_loaded(world, avatar);
        }
    }
}

/// Set by `sync_field_grants` on an avatar whose grants changed, until the team update is out.
#[derive(Component)]
struct UntoldGrants {
    field_slot: usize,
}

/// Each avatar's grants on a team change, told after the update.
pub fn sync_field_grants(world: &mut World, avatars: &[Entity]) {
    for (field_slot, &avatar) in avatars.iter().enumerate() {
        if refresh_grants(world, avatar, true) {
            world.entity_mut(avatar).insert(UntoldGrants { field_slot });
        }
    }
}

/// `InfoHooks::team_updated`: told before the update, the 7.2 client adds a resonance at 0.
pub(crate) fn tell_field_grants(world: &mut World) {
    let mut untold: Vec<(usize, Entity)> = world
        .query::<(Entity, &UntoldGrants)>()
        .iter(world)
        .map(|(avatar, untold)| (untold.field_slot, avatar))
        .collect();
    // Bevy walks a fresh query's archetypes in hash map order; a new component reshuffles it.
    untold.sort_unstable_by_key(|&(field_slot, _)| field_slot);

    for (_, avatar) in untold {
        world.entity_mut(avatar).remove::<UntoldGrants>();
        tell_if_loaded(world, avatar);
    }
}

/// The embryos, and the talent effects on `talents`.
///
/// Whether either actually changed.
fn refresh_grants(world: &mut World, avatar: Entity, talents: bool) -> bool {
    insert_avatar_inputs(world, avatar);
    let wanted = avatar_wanted(world, avatar);
    let embryos = reconcile(world, avatar, &wanted);
    let talents = talents && refresh_talents(world, avatar);

    embryos || talents
}

fn tell_if_loaded(world: &mut World, avatar: Entity) {
    let initialized = world
        .get::<Abilities>(avatar)
        .is_some_and(|abilities| abilities.init == InitState::Finished);
    let in_scene = world.get::<InScene>(avatar).is_some();
    if initialized && in_scene {
        send_ability_change(world, avatar);
    }
}

/// What predicates in the `Added` hooks read, so it must land before the embryos attach.
pub(crate) fn insert_avatar_inputs(world: &mut World, avatar: Entity) {
    if world.get::<FeatureTags>(avatar).is_none() {
        insert_avatar_feature_tags(world, avatar);
    }

    if world.get::<TalentParams>(avatar).is_none() {
        let params = talent_params(world, avatar);
        world.entity_mut(avatar).insert(params);
    }
}

/// The excel row's `featureTagGroupID` tags.
fn insert_avatar_feature_tags(world: &mut World, avatar: Entity) {
    let Some(id) = world.get::<Avatar>(avatar).map(|avatar| avatar.avatar_id) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let group = data
        .avatar()
        .avatars
        .get(id)
        .map_or(0, |row| row.feature_tag_group_id);
    let tags = data
        .ability()
        .feature_tags
        .tags(group)
        .iter()
        .copied()
        .collect();
    world.entity_mut(avatar).insert(FeatureTags(tags));
}

/// The monster row whose config anim events are read from.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MonsterConfigId(pub MonsterId);

/// What a monster's embryos depend on beyond its excel row, `affixes` sorted.
pub struct MonsterEmbryos<'a> {
    pub monster_id: MonsterId,
    pub affixes: &'a [u32],
    pub is_elite: bool,
    pub is_light_config: bool,
}

/// The common abilities of a monster.
///
/// None while the pack hides the non-humanoid list.
pub fn init_monster_abilities(world: &mut World, monster: Entity, embryos: &MonsterEmbryos) {
    let data = world.resource::<GameData>().0.clone();
    tag_monster(world, monster, &data, embryos.monster_id);
    let config = data
        .monster()
        .monsters
        .get(embryos.monster_id)
        .and_then(|row| data.path_hashes().path(row.combat_config_hash))
        .and_then(|path| data.ability().entities.get(path));
    if let Some(config) = config {
        insert_start_values(
            world,
            monster,
            &config.global_value.init_server_global_values,
        );
    }

    let Some(non_humanoid) = non_humanoid_list(&data) else {
        return;
    };

    let Some(affixes) = pack_affixes(&data, monster, embryos.affixes) else {
        return;
    };

    let defaults = &data.ability().defaults;
    let affix_names = |pre_add: bool| {
        affixes
            .iter()
            .filter(move |affix| affix.pre_add == pre_add)
            .flat_map(|affix| &affix.ability_name)
    };

    let mut wanted = default_wanted(affix_names(true));
    wanted.extend(default_wanted(non_humanoid));
    if let Some(config) = config {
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

    // The 7.2 client builds a repeat once and spends no id on it; 3.4 numbers it.
    drop_repeats(&mut wanted);

    reconcile(world, monster, &wanted);
}

/// Gives a monster its feature tags and its config id.
fn tag_monster(world: &mut World, monster: Entity, data: &ResourcePack, monster_id: MonsterId) {
    let group = data
        .monster()
        .monsters
        .get(monster_id)
        .map_or(0, |row| row.feature_tag_group_id);
    let tags = data
        .ability()
        .feature_tags
        .tags(group)
        .iter()
        .copied()
        .collect();
    world
        .entity_mut(monster)
        .insert((FeatureTags(tags), MonsterConfigId(monster_id)));
}

/// The pack rows of the affix ids, `None` when one is missing.
fn pack_affixes<'a>(
    data: &'a ResourcePack,
    monster: Entity,
    ids: &[u32],
) -> Option<Vec<&'a MonsterAffixRow>> {
    let mut affixes = Vec::with_capacity(ids.len());
    for id in ids {
        let Some(affix) = data.monster().affixes.get(*id) else {
            warn!("{monster}: monster affix {id} is not in the pack, no abilities");
            return None;
        };
        affixes.push(affix);
    }

    Some(affixes)
}

/// A moving gadget waits on the non-humanoid list as a monster does.
pub fn init_gadget_abilities(world: &mut World, gadget: Entity, gadget_id: GadgetId) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.gadget().gadgets.get(gadget_id) else {
        return;
    };

    if !row.gadget_type.is_empty() {
        let kind = GadgetEntityType(row.gadget_type.clone());
        world.entity_mut(gadget).insert(kind);
    }

    let Some(config) = data.ability().gadgets.get(&row.json_name) else {
        return;
    };

    insert_start_values(
        world,
        gadget,
        &config.global_value.init_server_global_values,
    );

    let mut wanted = Vec::new();
    let kind = config.movement.kind.as_str();
    // The client hides some move class names; a hidden one may be non-humanoid and shift every id.
    let is_hidden = !kind.is_empty() && !kind.starts_with("Config");
    if row.has_move && is_hidden && !HIDDEN_HUMANOID_MOVES.contains(&kind) {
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

/// Its gadget's config `abilities`, nothing else.
pub fn init_play_team_abilities(world: &mut World, entity: Entity, gadget_id: GadgetId) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.gadget().gadgets.get(gadget_id) else {
        return;
    };

    let Some(config) = data.ability().gadgets.get(&row.json_name) else {
        return;
    };

    reconcile(world, entity, &config_wanted(config, Origin::Config));
}

/// The moves a gadget counts as non-humanoid, matched by exact type.
const NON_HUMANOID_MOVES: [&str; 4] = [
    "ConfigSimpleMove",
    "ConfigRigidbodyMove",
    "ConfigAnimatorMove",
    "ConfigMixinDriveMove",
];

/// Hidden move classes whose gadgets' ability ids the client sends start at their own config.
const HIDDEN_HUMANOID_MOVES: [&str; 3] = [SAURIAN_MOVE, "JNMNAOMLNBG", "OGIPABMABBA"];

/// The move of every saurian vehicle, the class with a `bodyType`.
pub(crate) const SAURIAN_MOVE: &str = "HILDPHACBGG";

/// Embryo ids are positional, so a missing list would shift every id after it.
fn non_humanoid_list(data: &ResourcePack) -> Option<&Vec<String>> {
    static UNNAMED: AtomicBool = AtomicBool::new(false);
    let list = data.ability().defaults.non_humanoid_move_abilities.as_ref();
    if list.is_none() && !UNNAMED.swap(true, Ordering::Relaxed) {
        debug!("nonHumanoidMoveAbilities unnamed, no monster or moving gadget abilities");
    }

    list
}

/// Summed `ModifyAbility` entries for one ability special.
#[derive(Clone, Copy, Debug, Default)]
struct SpecialChange {
    delta: f32,
    ratio: f32,
}

/// The ability specials and the `UnlockTalentParam`s of every granted talent.
#[derive(Default)]
struct TalentEffects {
    specials: BTreeMap<(AbilityHash, AbilityKey), SpecialChange>,
    params: TalentParams,
}

fn talent_effects(data: &ResourcePack, granted: &GrantedTalents) -> TalentEffects {
    let mut effects = TalentEffects::default();
    for (_, talent) in granted.iter() {
        for mixin in data.avatar().open_configs.get(&talent.open_config) {
            match mixin {
                TalentMixin::ModifyAbility {
                    ability_name,
                    condition: None,
                    param_special,
                    param_delta,
                    param_ratio,
                } => {
                    let special = (AbilityHash::of(ability_name), key_hash(param_special));
                    let change = effects.specials.entry(special).or_default();
                    change.delta += param_delta.resolve(&talent.params);
                    change.ratio += param_ratio.resolve(&talent.params);
                }
                TalentMixin::UnlockTalentParam { ability_name, talent_param } => {
                    let param = (AbilityHash::of(ability_name), key_hash(talent_param));
                    effects.params.0.insert(param);
                }
                _ => {}
            }
        }
    }

    effects
}

/// The top owner's talent change, then the excel value.
pub(crate) fn seed_talent_specials(world: &mut World, entity: Entity, ids: &[InstancedAbilityId]) {
    let data = world.resource::<GameData>().0.clone();
    let top = top_owner(world, entity).unwrap_or(entity);
    let specials = world
        .get::<GrantedTalents>(top)
        .map(|granted| talent_effects(&data, granted).specials)
        .unwrap_or_default();
    let overrides = &data.ability().special_overrides;

    let Some(mut abilities) = world.get_mut::<Abilities>(entity) else {
        return;
    };

    for id in ids {
        let Some(instance) = abilities.get_mut(*id) else {
            continue;
        };

        let config = instance.config.clone();
        for (key, value) in &config.specials {
            let change = specials.get(&(config.hash, *key));
            let added = overrides.get(config.hash, *key);
            if change.is_none() && added.is_none() {
                continue;
            }

            let changed = change.map_or(*value, |change| {
                (1.0 + change.ratio) * (value + change.delta)
            });

            instance
                .server_overrides
                .set(*key, changed + added.unwrap_or(0.0));
        }
    }
}

fn talent_params(world: &World, avatar: Entity) -> TalentParams {
    let data = world.resource::<GameData>().0.clone();
    world
        .get::<GrantedTalents>(avatar)
        .map(|granted| talent_effects(&data, granted).params)
        .unwrap_or_default()
}

/// New `TalentParams` and every held instance's server overrides.
///
/// Whether either moved.
fn refresh_talents(world: &mut World, avatar: Entity) -> bool {
    let params = talent_params(world, avatar);
    let params_changed = world.get::<TalentParams>(avatar) != Some(&params);
    world.entity_mut(avatar).insert(params);

    let before = server_overrides(world, avatar);
    let ids: Vec<InstancedAbilityId> = world
        .get::<Abilities>(avatar)
        .map(|abilities| abilities.iter().map(|instance| instance.id).collect())
        .unwrap_or_default();
    // Every instance is built anew on scene entry, so a removed talent leaves nothing.
    if world.get::<InScene>(avatar).is_none()
        && let Some(mut abilities) = world.get_mut::<Abilities>(avatar)
    {
        for id in &ids {
            if let Some(instance) = abilities.get_mut(*id) {
                instance.server_overrides.clear();
            }
        }
    }

    seed_talent_specials(world, avatar, &ids);

    params_changed || server_overrides(world, avatar) != before
}

fn server_overrides(world: &World, avatar: Entity) -> Vec<OverrideMap> {
    world
        .get::<Abilities>(avatar)
        .map(|abilities| {
            abilities
                .iter()
                .map(|instance| instance.server_overrides.clone())
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) type GrantQuery = (
    Entity,
    Option<&'static ObjectGuid>,
    Option<&'static Abilities>,
    Option<Ref<'static, GrantedTalents>>,
);
pub(crate) type GrantFilter = (
    With<Avatar>,
    Or<(
        Added<Avatar>,
        Changed<GrantedAbilities>,
        Changed<GrantedTalents>,
    )>,
);

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_proto::Packet;
    use open_shen_proto::game::{AbilityChangeNotify, AbilityControlBlock, VisionType};
    use open_shen_resources::{
        AbilityOverrideRow, AbilityTables, AvatarTables, OpenConfigTable, SpecialOverrides,
    };
    use open_shen_types::{EntityCategory, Vec3};
    use open_shen_world_combat::KillHooks;
    use open_shen_world_scene::aoi::Visibility;
    use open_shen_world_scene::authority::AuthorityRule;
    use open_shen_world_scene::entity::{
        SpawnId, SpawnSpec, Transform, VisionContext, despawn_entities, spawn_entities,
    };
    use open_shen_world_scene::info::InfoHooks;
    use open_shen_world_scene::scene::level_config::add_level_config;
    use open_shen_world_scene::team::{OnField, sync_player_team};

    use super::*;
    use crate::grant::group::{GroupTarget, attach_ability_groups};
    use crate::instance::{AbilityInstance, add_ability};
    use crate::testing::{
        self, AVATAR_CONFIG_ABILITY, DEFAULT_AVATAR_ABILITY, DRIVEN_GADGET, EXTRA_AVATAR_ABILITY,
        EXTRA_LEVEL, GRANTED, GUARDED, HIDDEN_MOVE_GADGET, Harness, LEVEL_AVATAR_ABILITY, MONSTER,
        OWNER, POST_AFFIX, PRE_AFFIX, ROLLING_GADGET, SAURIAN_GADGET, SHIELD, STILL_GADGET, SWORD,
        SeenOnAdd, watch_guarded_adds,
    };
    use crate::values::{ServerGlobalValues, seed_server_global_values};

    const LIMBO_RATIO: AbilityKey = AbilityKey(AbilityHash::of("LimboHPRatio"));

    fn open_configs(harness: &mut Harness) {
        open_configs_with(harness, testing::ability_tables());
    }

    /// `Test_Guarded` holds `LimboHPRatio` 0.25.
    ///
    /// A gives 0.25 and 0.5, B 0.5 and 0.5.
    fn open_configs_with(harness: &mut Harness, ability: AbilityTables) {
        let modify =
            |ability: &str, special: &str, delta: &str, ratio: &str| TalentMixin::ModifyAbility {
                ability_name: ability.to_owned(),
                condition: None,
                param_special: special.to_owned(),
                param_delta: delta.into(),
                param_ratio: ratio.into(),
            };

        let talent_a = vec![
            modify("Test_Guarded", "LimboHPRatio", "%1", "%2"),
            modify("Test_Guarded", "NotASpecial", "%1", "%2"),
            modify("Test_Sword", "LimboHPRatio", "%1", "%2"),
        ];
        let talent_b = vec![TalentMixin::ModifyAbility {
            ability_name: "Test_Guarded".to_owned(),
            condition: None,
            param_special: "LimboHPRatio".to_owned(),
            param_delta: 0.5.into(),
            param_ratio: "%1".into(),
        }];

        let gated = vec![TalentMixin::ModifyAbility {
            ability_name: "Test_Guarded".to_owned(),
            condition: Some("Hexenzirkel".to_owned()),
            param_special: "LimboHPRatio".to_owned(),
            param_delta: 1.0.into(),
            param_ratio: 0.0.into(),
        }];

        let unlock = vec![TalentMixin::UnlockTalentParam {
            ability_name: "Test_Guarded".to_owned(),
            talent_param: "Unlock_Test".to_owned(),
        }];

        let file = [
            ("Talent_A".to_owned(), talent_a),
            ("Talent_B".to_owned(), talent_b),
            ("Talent_Gated".to_owned(), gated),
            ("Talent_Unlock".to_owned(), unlock),
        ];

        let mut pack = testing::pack();
        pack.set_avatar(AvatarTables {
            open_configs: OpenConfigTable::from_files(vec![file.into_iter().collect()]),
            ..AvatarTables::default()
        });

        pack.set_ability(ability);
        harness.world.insert_resource(GameData(Arc::new(pack)));
    }

    fn talent(open_config: &str, params: &[f32]) -> GrantedTalent {
        GrantedTalent {
            open_config: open_config.to_owned(),
            params: params.to_vec(),
        }
    }

    fn set_talents(harness: &mut Harness, avatar: Entity, talents: Vec<GrantedTalent>) {
        let mut entity = harness.world.entity_mut(avatar);
        let mut granted = entity.entry::<GrantedTalents>().or_default().into_mut();
        GrantedTalents::set(&mut granted, AbilitySource::Talent, talents);
        harness.settle();
    }

    fn talented_avatar(
        harness: &mut Harness,
        abilities: Vec<AbilityHash>,
        talents: Vec<GrantedTalent>,
    ) -> Entity {
        open_configs(harness);
        spawn_avatar(harness, abilities, talents)
    }

    fn spawn_avatar(
        harness: &mut Harness,
        abilities: Vec<AbilityHash>,
        talents: Vec<GrantedTalent>,
    ) -> Entity {
        let avatar = harness
            .world
            .spawn((GrantedAbilities::default(), GrantedTalents::default()))
            .id();
        let mut granted = harness.world.get_mut::<GrantedAbilities>(avatar).unwrap();
        GrantedAbilities::set(&mut granted, AbilitySource::Talent, abilities);
        let mut granted = harness.world.get_mut::<GrantedTalents>(avatar).unwrap();
        GrantedTalents::set(&mut granted, AbilitySource::Talent, talents);

        harness.make_avatar(avatar, OWNER);

        avatar
    }

    fn instance(harness: &Harness, avatar: Entity, name: AbilityHash) -> &AbilityInstance {
        let abilities = harness.world.get::<Abilities>(avatar).unwrap();
        abilities
            .get(abilities.find_by_hash(name).unwrap())
            .unwrap()
    }

    #[test]
    fn a_talent_modify_ability_resolves_percent_params() {
        let mut harness = Harness::new();
        let talents = vec![talent("Talent_A", &[0.25, 0.5]), talent("Talent_B", &[0.5])];

        let avatar = talented_avatar(&mut harness, vec![GUARDED, SWORD], talents);

        let guarded = instance(&harness, avatar, GUARDED);
        assert_eq!(guarded.server_overrides.get(LIMBO_RATIO), Some(2.0));
        assert_eq!(
            guarded.server_overrides.iter().count(),
            1,
            "only config specials"
        );
        assert!(guarded.overrides.is_empty(), "the client map stays empty");
        let sword = instance(&harness, avatar, SWORD);
        assert!(sword.overrides.is_empty() && sword.server_overrides.is_empty());
    }

    /// An `AbilityOverrideExcelConfigData` row adding 0.5 to `Test_Guarded`'s `LimboHPRatio`.
    fn limbo_override() -> AbilityTables {
        let row = AbilityOverrideRow {
            ability_name: "Test_Guarded".to_owned(),
            param_name_list: vec!["LimboHPRatio".to_owned()],
            param_value_list: vec![0.5],
        };
        AbilityTables {
            special_overrides: SpecialOverrides::from_rows("test", vec![row]).unwrap(),
            ..testing::ability_tables()
        }
    }

    #[test]
    fn an_ability_override_row_adds_after_the_talent_change() {
        let mut harness = Harness::new();
        open_configs_with(&mut harness, limbo_override());
        let talents = vec![talent("Talent_A", &[0.25, 0.5])];

        let avatar = spawn_avatar(&mut harness, vec![GUARDED, SWORD], talents);

        let guarded = instance(&harness, avatar, GUARDED);
        assert_eq!(guarded.server_overrides.get(LIMBO_RATIO), Some(1.25));
        assert_eq!(guarded.server_overrides.get(key_hash("BuffRatio")), None);
        assert!(guarded.overrides.is_empty());
    }

    #[test]
    fn an_ability_override_row_seeds_an_entity_without_talents() {
        let mut harness = Harness::new();
        open_configs_with(&mut harness, limbo_override());
        let entity = harness.world.spawn_empty().id();

        reconcile(
            &mut harness.world,
            entity,
            &[Wanted::named("Test_Guarded", "Default", Origin::Config)],
        );

        let guarded = instance(&harness, entity, GUARDED);
        assert_eq!(guarded.server_overrides.get(LIMBO_RATIO), Some(0.75));
    }

    #[test]
    fn the_added_hooks_see_the_seeded_server_overrides() {
        let mut harness = Harness::new();
        let tables = watch_guarded_adds(&mut harness.world, limbo_override());
        open_configs_with(&mut harness, tables);
        let entity = harness.world.spawn_empty().id();
        let wanted = Wanted::named("Test_Guarded", "Default", Origin::Config);

        reconcile(&mut harness.world, entity, &[wanted]);
        add_ability(
            &mut harness.world,
            entity,
            GUARDED,
            DEFAULT_OVERRIDE,
            Origin::Default,
        )
        .unwrap();

        let seen = &harness.world.resource::<SeenOnAdd>().0;
        assert_eq!(seen, &[Some(0.75), Some(0.75)]);
    }

    #[derive(Component)]
    struct TestOwner(Entity);

    fn test_owner(world: &World, entity: Entity) -> Option<Entity> {
        world.get::<TestOwner>(entity).map(|owner| owner.0)
    }

    #[test]
    fn an_ability_on_an_owned_gadget_takes_its_top_owners_talent_change() {
        let mut harness = Harness::new();
        let talents = vec![talent("Talent_A", &[0.25, 0.5])];
        let avatar = talented_avatar(&mut harness, Vec::new(), talents);
        harness.world.insert_resource(KillHooks {
            gadget_owner: Some(test_owner),
            ..KillHooks::default()
        });

        let middle = harness.world.spawn(TestOwner(avatar)).id();
        let gadget = harness.world.spawn(TestOwner(middle)).id();
        let wanted = Wanted::named("Test_Guarded", "Default", Origin::Config);

        reconcile(&mut harness.world, gadget, &[wanted]);

        let guarded = instance(&harness, gadget, GUARDED);
        assert_eq!(guarded.server_overrides.get(LIMBO_RATIO), Some(0.75));
    }

    #[test]
    fn a_modify_ability_with_the_unnamed_condition_is_left_out() {
        let mut harness = Harness::new();
        let talents = vec![talent("Talent_Gated", &[])];

        let avatar = talented_avatar(&mut harness, vec![GUARDED], talents);

        let guarded = instance(&harness, avatar, GUARDED);
        assert_eq!(guarded.server_overrides.get(LIMBO_RATIO), None);
    }

    #[test]
    fn an_ability_granted_after_init_gets_only_the_server_talent_override() {
        let mut harness = Harness::new();
        let talents = vec![talent("Talent_A", &[0.25, 0.5])];
        let avatar = talented_avatar(&mut harness, vec![SWORD], talents);

        grant(
            &mut harness,
            avatar,
            AbilitySource::Talent,
            vec![SWORD, GUARDED],
        );

        let guarded = instance(&harness, avatar, GUARDED);
        assert_eq!(guarded.server_overrides.get(LIMBO_RATIO), Some(0.75));
        assert_eq!(guarded.overrides.get(LIMBO_RATIO), None);
    }

    #[test]
    fn a_talent_change_refreshes_only_the_server_overrides() {
        let mut harness = Harness::new();
        let first = talent("Talent_A", &[0.25, 0.5]);
        let avatar = talented_avatar(&mut harness, vec![GUARDED], vec![first.clone()]);

        set_talents(
            &mut harness,
            avatar,
            vec![first, talent("Talent_B", &[0.5])],
        );

        let guarded = instance(&harness, avatar, GUARDED);
        assert_eq!(guarded.server_overrides.get(LIMBO_RATIO), Some(2.0));
        assert_eq!(guarded.overrides.get(LIMBO_RATIO), None);
    }

    #[test]
    fn a_talent_removed_off_scene_rebuilds_the_server_overrides() {
        let mut harness = Harness::new();
        let first = talent("Talent_A", &[0.25, 0.5]);
        let avatar = talented_avatar(&mut harness, vec![GUARDED], vec![first]);

        set_talents(&mut harness, avatar, Vec::new());

        let guarded = instance(&harness, avatar, GUARDED);
        assert_eq!(guarded.server_overrides.get(LIMBO_RATIO), None);
    }

    #[test]
    fn a_talent_change_in_scene_only_overwrites_the_server_overrides() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        open_configs(&mut harness);
        grant(&mut harness, avatar, AbilitySource::Talent, vec![GUARDED]);
        set_talents(&mut harness, avatar, vec![talent("Talent_A", &[0.25, 0.5])]);

        let tuned = key_hash("Tuned");
        let mut abilities = harness.world.get_mut::<Abilities>(avatar).unwrap();
        let id = abilities.find_by_hash(GUARDED).unwrap();
        abilities
            .get_mut(id)
            .unwrap()
            .server_overrides
            .set(tuned, 7.0);

        set_talents(&mut harness, avatar, vec![talent("Talent_B", &[0.5])]);

        let guarded = instance(&harness, avatar, GUARDED);
        assert_eq!(guarded.server_overrides.get(LIMBO_RATIO), Some(1.125));
        assert_eq!(guarded.server_overrides.get(tuned), Some(7.0));

        set_talents(&mut harness, avatar, Vec::new());

        let guarded = instance(&harness, avatar, GUARDED);
        assert_eq!(
            guarded.server_overrides.get(LIMBO_RATIO),
            Some(1.125),
            "kept until the next scene entry"
        );
    }

    #[test]
    fn an_unlock_talent_param_lands_in_talent_params() {
        let mut harness = Harness::new();
        let avatar = talented_avatar(&mut harness, Vec::new(), vec![talent("Talent_Unlock", &[])]);
        let unlock = key_hash("Unlock_Test");

        let params = harness.world.get::<TalentParams>(avatar).unwrap();
        assert!(params.has(GUARDED, unlock));
        assert!(!params.has(SWORD, unlock));
        assert!(!params.has(GUARDED, key_hash("Unlock_Other")));

        set_talents(&mut harness, avatar, Vec::new());
        let params = harness.world.get::<TalentParams>(avatar).unwrap();
        assert!(!params.has(GUARDED, unlock));
    }

    #[test]
    fn an_avatar_spawned_before_the_grant_sync_rebuilds_with_its_tags_and_params() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = talented_avatar(&mut harness, Vec::new(), vec![talent("Talent_Unlock", &[])]);
        harness
            .world
            .entity_mut(avatar)
            .remove::<(FeatureTags, TalentParams)>();

        let spec = SpawnSpec {
            scene,
            category: EntityCategory::Avatar,
            transform: Transform::default(),
            visibility: Visibility::Hidden,
            authority: AuthorityRule::Owner(OWNER),
            id: SpawnId::Allocate,
        };

        let vision = VisionContext { kind: VisionType::MEET, param: 0 };
        spawn_entities(&mut harness.world, vec![(Some(avatar), spec)], vision).unwrap();

        assert!(harness.world.get::<FeatureTags>(avatar).is_some());
        let params = harness.world.get::<TalentParams>(avatar).unwrap();
        assert!(params.has(GUARDED, key_hash("Unlock_Test")));
    }

    #[test]
    fn a_talent_change_after_init_refreshes_the_owner() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        open_configs(&mut harness);
        harness.world.get_mut::<Abilities>(avatar).unwrap().init = InitState::Finished;
        harness.clear_sent();

        set_talents(&mut harness, avatar, vec![talent("Talent_Unlock", &[])]);

        let sent = harness.sent::<AbilityChangeNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1.entity_id, harness.entity_id(avatar));
    }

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
    fn a_monster_skips_a_repeated_entry_so_its_ids_match_the_7_2_client() {
        let mut harness = Harness::new();
        let mut tables = testing::ability_tables();
        tables.defaults.non_humanoid_move_abilities = Some(vec!["NonHumanoid_Test".to_owned()]);
        let config = tables.entities.get_mut(testing::MONSTER_CONFIG).unwrap();
        config.abilities.extend(config.abilities.clone());
        let mut pack = testing::pack();
        pack.set_ability(tables);
        harness.world.insert_resource(GameData(Arc::new(pack)));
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
        let abilities = harness.world.get::<Abilities>(entity).unwrap();
        assert_eq!(
            abilities.find_by_hash(AbilityHash::of("Elite_Test")),
            Some(InstancedAbilityId(5))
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
    fn a_monster_gets_its_excel_feature_tags_even_without_abilities() {
        let mut harness = Harness::new();
        let entity = harness.world.spawn_empty().id();

        init_monster_abilities(&mut harness.world, entity, &monster(false, false));

        let tags = harness.world.get::<FeatureTags>(entity).unwrap();
        assert_eq!(tags.0.iter().copied().collect::<Vec<_>>(), [1051]);
    }

    #[test]
    fn an_avatar_gets_its_excel_feature_tags_with_its_grants() {
        let mut harness = Harness::new();
        let scene = harness.big_world();

        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);

        let tags = harness.world.get::<FeatureTags>(avatar).unwrap();
        assert_eq!(tags.0.iter().copied().collect::<Vec<_>>(), [1051]);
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
    fn a_saurian_gets_its_config_abilities_without_the_non_humanoid_list() {
        let mut harness = Harness::new();
        name_non_humanoid_list(&mut harness);
        let entity = harness.world.spawn_empty().id();

        init_gadget_abilities(&mut harness.world, entity, SAURIAN_GADGET);

        let own = vec![AbilityHash::of("Gadget_Test_Saurian")];
        assert_eq!(embryo_names(&harness, entity), Some(own));
    }

    #[test]
    fn a_gadget_with_an_obfuscated_move_gets_no_abilities() {
        let mut harness = Harness::new();
        name_non_humanoid_list(&mut harness);
        let entity = harness.world.spawn_empty().id();

        init_gadget_abilities(&mut harness.world, entity, HIDDEN_MOVE_GADGET);

        assert_eq!(embryo_names(&harness, entity), None);
    }

    /// Gives every config the start values `SGV_Cabin` 1 and `SGV_Door` 13.
    fn name_start_values(harness: &mut Harness) {
        let mut tables = testing::ability_tables();
        let values = [("SGV_Cabin".to_owned(), 1.0), ("SGV_Door".to_owned(), 13.0)];
        let configs = tables
            .gadgets
            .values_mut()
            .chain(tables.entities.values_mut());
        for config in configs {
            config.global_value.init_server_global_values = values.clone().into();
        }

        let mut pack = testing::pack();
        pack.set_ability(tables);
        harness.world.insert_resource(GameData(Arc::new(pack)));
    }

    fn server_value(harness: &Harness, entity: Entity, name: &str) -> Option<f32> {
        let values = harness.world.get::<ServerGlobalValues>(entity)?;

        values.get(key_hash(name))
    }

    #[test]
    fn a_gadget_and_a_monster_start_with_their_configs_server_values() {
        let mut harness = Harness::new();
        name_start_values(&mut harness);
        let gadget = harness.world.spawn_empty().id();
        let creature = harness.world.spawn_empty().id();

        init_gadget_abilities(&mut harness.world, gadget, HIDDEN_MOVE_GADGET);
        init_monster_abilities(&mut harness.world, creature, &monster(false, false));

        for entity in [gadget, creature] {
            assert_eq!(server_value(&harness, entity, "SGV_Cabin"), Some(1.0));
        }
    }

    #[test]
    fn a_scripts_server_value_beats_the_configs() {
        let mut harness = Harness::new();
        name_start_values(&mut harness);
        let gadget = harness.world.spawn_empty().id();
        let script = [("SGV_Cabin".to_owned(), 3.0)].into();
        seed_server_global_values(&mut harness.world, gadget, &script);

        init_gadget_abilities(&mut harness.world, gadget, STILL_GADGET);

        assert_eq!(server_value(&harness, gadget, "SGV_Cabin"), Some(3.0));
        assert_eq!(server_value(&harness, gadget, "SGV_Door"), Some(13.0));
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
    fn a_play_team_entity_gets_its_gadget_config_alone_whatever_the_move() {
        let mut harness = Harness::new();
        name_non_humanoid_list(&mut harness);
        let (rolling, hidden, unknown) = (
            harness.world.spawn_empty().id(),
            harness.world.spawn_empty().id(),
            harness.world.spawn_empty().id(),
        );

        init_play_team_abilities(&mut harness.world, rolling, ROLLING_GADGET);
        init_play_team_abilities(&mut harness.world, hidden, HIDDEN_MOVE_GADGET);
        init_play_team_abilities(&mut harness.world, unknown, GadgetId(1));

        assert_eq!(
            embryo_names(&harness, rolling),
            Some(vec![AbilityHash::of("Gadget_Test_Rolling")])
        );
        assert_eq!(
            embryo_names(&harness, hidden),
            Some(vec![AbilityHash::of("Gadget_Test_Hidden")])
        );
        assert_eq!(embryo_names(&harness, unknown), None);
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

    fn move_to(harness: &mut Harness, avatar: Entity, scene: Entity) {
        let vision = VisionContext { kind: VisionType::MEET, param: 0 };
        despawn_entities(&mut harness.world, &[avatar], vision);
        let spec = SpawnSpec {
            scene,
            category: EntityCategory::Avatar,
            transform: Transform::default(),
            visibility: Visibility::Hidden,
            authority: AuthorityRule::Owner(OWNER),
            id: SpawnId::Allocate,
        };

        spawn_entities(&mut harness.world, vec![(Some(avatar), spec)], vision).unwrap();
        harness.settle();
    }

    #[test]
    fn an_avatar_holds_every_level_configs_avatar_abilities_in_order() {
        let mut harness = Harness::new();
        let big_world = harness.big_world();
        let dungeon = harness.level_dungeon();
        add_level_config(&mut harness.world, dungeon, EXTRA_LEVEL);
        let avatar = harness.enter(OWNER, big_world, Vec3::ZERO);

        move_to(&mut harness, avatar, dungeon);

        assert_eq!(
            names(&harness, avatar),
            [
                (1, AVATAR_CONFIG_ABILITY, Origin::Config),
                (2, LEVEL_AVATAR_ABILITY, Origin::Default),
                (3, EXTRA_AVATAR_ABILITY, Origin::Default),
                (4, DEFAULT_AVATAR_ABILITY, Origin::Default)
            ]
        );
    }

    #[test]
    fn an_avatar_holds_its_scenes_level_abilities_after_its_config() {
        let mut harness = Harness::new();
        let big_world = harness.big_world();
        let dungeon = harness.level_dungeon();
        let avatar = harness.enter(OWNER, big_world, Vec3::ZERO);
        let outside = [
            (1, AVATAR_CONFIG_ABILITY, Origin::Config),
            (2, DEFAULT_AVATAR_ABILITY, Origin::Default),
        ];
        assert_eq!(names(&harness, avatar), outside);

        move_to(&mut harness, avatar, dungeon);
        assert_eq!(
            names(&harness, avatar),
            [
                (1, AVATAR_CONFIG_ABILITY, Origin::Config),
                (2, LEVEL_AVATAR_ABILITY, Origin::Default),
                (3, DEFAULT_AVATAR_ABILITY, Origin::Default)
            ]
        );
        let block = crate::sync::ability_control_block(&harness.world, avatar);
        assert_eq!(
            block.ability_embryo_list[1].ability_name_hash, LEVEL_AVATAR_ABILITY.0,
            "the embryo list the scene team notify carries"
        );

        move_to(&mut harness, avatar, big_world);
        assert_eq!(names(&harness, avatar), outside);
    }

    #[test]
    fn a_depot_swap_keeps_the_talent_instances_and_refreshes_the_owner() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        grant(&mut harness, avatar, AbilitySource::Talent, vec![SHIELD]);
        grant(&mut harness, avatar, AbilitySource::SkillDepot, vec![SWORD]);
        harness.world.get_mut::<Abilities>(avatar).unwrap().init = InitState::Finished;

        grant(
            &mut harness,
            avatar,
            AbilitySource::SkillDepot,
            vec![GRANTED],
        );

        assert_eq!(
            names(&harness, avatar),
            [
                (1, AVATAR_CONFIG_ABILITY, Origin::Config),
                (2, DEFAULT_AVATAR_ABILITY, Origin::Default),
                (3, SHIELD, Origin::Granted),
                (5, GRANTED, Origin::Granted)
            ]
        );
        let sent = harness.sent::<AbilityChangeNotify>();
        assert_eq!(sent.len(), 1);
        let embryos = &sent[0]
            .1
            .ability_control_block
            .as_ref()
            .unwrap()
            .ability_embryo_list;
        assert_eq!(embryos.last().unwrap().ability_name_hash, GRANTED.0);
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
    fn a_removed_grant_leaves_a_client_instance_at_its_id() {
        let mut harness = Harness::new();
        let avatar = harness.avatar(OWNER);
        grant(&mut harness, avatar, AbilitySource::Talent, vec![SHIELD]);
        let id = harness
            .world
            .get::<Abilities>(avatar)
            .unwrap()
            .find_by_hash(SHIELD)
            .unwrap();
        remove_ability(&mut harness.world, avatar, id);
        let data = harness.world.resource::<GameData>().0.clone();
        let sword = data.ability().configs.by_hash(SWORD).unwrap().clone();
        let mut abilities = harness.world.get_mut::<Abilities>(avatar).unwrap();
        abilities.insert(Some(id), sword, DEFAULT_OVERRIDE, Origin::Client);

        grant(&mut harness, avatar, AbilitySource::Talent, Vec::new());

        assert!(names(&harness, avatar).contains(&(id.0, SWORD, Origin::Client)));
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
    fn a_grant_change_after_init_refreshes_the_owner() {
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
        assert_eq!(sent[0].0, Recipient::Player(OWNER));
        assert_eq!(sent[0].1.entity_id, harness.entity_id(avatar));
        let embryos = &sent[0]
            .1
            .ability_control_block
            .as_ref()
            .unwrap()
            .ability_embryo_list;
        assert_eq!(embryos.last().unwrap().ability_name_hash, GRANTED.0);
    }

    #[test]
    fn grant_changes_in_one_pass_are_told_in_guid_order() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let host = harness.enter(OWNER, scene, Vec3::ZERO);
        let guest = harness.enter(testing::GUEST, scene, Vec3::ZERO);
        let guid = |avatar| harness.world.get::<ObjectGuid>(avatar).unwrap().0;
        assert!(
            guid(host) < guid(guest) && guest < host,
            "the entity order must disagree"
        );
        for avatar in [host, guest] {
            harness.world.get_mut::<Abilities>(avatar).unwrap().init = InitState::Finished;
            let mut entity = harness.world.entity_mut(avatar);
            let mut granted = entity.entry::<GrantedAbilities>().or_default().into_mut();
            GrantedAbilities::set(&mut granted, AbilitySource::Talent, vec![GRANTED]);
        }

        harness.clear_sent();

        harness.settle();

        let told: Vec<u32> = harness
            .sent::<AbilityChangeNotify>()
            .into_iter()
            .map(|(_, notify)| notify.entity_id)
            .collect();
        assert_eq!(told, [harness.entity_id(host), harness.entity_id(guest)]);
    }

    #[test]
    fn a_resonance_resend_carries_the_embryos_granted_in_the_same_pass() {
        use open_shen_ecs::seam::AvatarSceneInfo;
        use open_shen_proto::game::{SceneAvatarInfo, SceneTeamUpdateNotify};

        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        harness.clear_sent();

        let shown = SceneAvatarInfo {
            team_resonance_list: vec![10101],
            ..SceneAvatarInfo::default()
        };

        let mut entity = harness.world.entity_mut(avatar);
        entity.insert(AvatarSceneInfo(shown));
        let mut granted = entity.entry::<GrantedAbilities>().or_default().into_mut();
        GrantedAbilities::set(&mut granted, AbilitySource::TeamResonance, vec![GRANTED]);
        harness.settle();

        let sent = harness.sent::<SceneTeamUpdateNotify>();
        let (_, notify) = sent.last().expect("the resonance change resends the team");
        let embryos = &notify.scene_team_avatar_list[0]
            .ability_control_block
            .as_ref()
            .unwrap()
            .ability_embryo_list;
        assert!(
            embryos
                .iter()
                .any(|embryo| embryo.ability_name_hash == GRANTED.0),
            "an avatar not yet initialised learns its new embryos only from this resend"
        );
    }

    /// `Talent_Unlock` and the test ability groups, so a team change can grant both.
    fn talents_and_groups(harness: &mut Harness) {
        let unlock = vec![TalentMixin::UnlockTalentParam {
            ability_name: "Test_Guarded".to_owned(),
            talent_param: "Unlock_Test".to_owned(),
        }];

        let file = [("Talent_Unlock".to_owned(), unlock)];

        let mut pack = testing::pack();
        pack.set_avatar(AvatarTables {
            ability_groups: testing::ability_groups(),
            open_configs: OpenConfigTable::from_files(vec![file.into_iter().collect()]),
            ..AvatarTables::default()
        });

        harness.world.insert_resource(GameData(Arc::new(pack)));
    }

    /// Stands in for the seam's `team_changed` hook: the field gains `GRANTED` and a talent.
    fn grant_to_field(world: &mut World) {
        let field: Vec<Entity> = world
            .query_filtered::<Entity, With<OnField>>()
            .iter(world)
            .collect();
        for avatar in &field {
            let mut entity = world.entity_mut(*avatar);
            let mut granted = entity.entry::<GrantedAbilities>().or_default().into_mut();
            GrantedAbilities::set(&mut granted, AbilitySource::TeamResonance, vec![GRANTED]);
            let mut talents = entity.entry::<GrantedTalents>().or_default().into_mut();
            let unlock = talent("Talent_Unlock", &[]);
            GrantedTalents::set(&mut talents, AbilitySource::TeamResonance, vec![unlock]);
        }

        sync_field_grants(world, &field);
    }

    /// Each team update entry and ability change in send order: kind, entity id, holds `GRANTED`.
    fn granted_sends(harness: &mut Harness) -> Vec<(&'static str, u32, bool)> {
        let holds = |block: Option<AbilityControlBlock>| {
            block.is_some_and(|block| {
                block
                    .ability_embryo_list
                    .iter()
                    .any(|embryo| embryo.ability_name_hash == GRANTED.0)
            })
        };
        let sent = harness.world.resource_mut::<Outbox>().take();

        sent.into_iter()
            .flat_map(|outbound| match outbound.packet {
                Packet::SceneTeamUpdateNotify(update) => update
                    .scene_team_avatar_list
                    .into_iter()
                    .map(|entry| ("team", entry.entity_id, holds(entry.ability_control_block)))
                    .collect(),
                Packet::AbilityChangeNotify(change) => {
                    let held = holds(change.ability_control_block);
                    vec![("change", change.entity_id, held)]
                }
                _ => Vec::new(),
            })
            .collect()
    }

    #[test]
    fn a_team_change_updates_first_carrying_every_new_embryo_then_tells_the_loaded_avatar() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let current = harness.enter(OWNER, scene, Vec3::ZERO);
        talents_and_groups(&mut harness);
        harness.world.get_mut::<Abilities>(current).unwrap().init = InitState::Finished;
        let joiner = harness.avatar(OWNER);
        let player = harness.player(OWNER);
        let team = ActiveTeam { avatars: vec![current, joiner], current };
        harness.world.entity_mut(player).insert(team);
        let mut hooks = harness.world.resource_mut::<InfoHooks>();
        hooks.team_changed.push(grant_to_field);
        harness.clear_sent();

        sync_player_team(&mut harness.world, player);
        let group = [testing::AVATAR_GROUP];
        attach_ability_groups(&mut harness.world, player, GroupTarget::Avatars, group);
        harness.settle();

        let (current, joiner) = (harness.entity_id(current), harness.entity_id(joiner));
        let expected = [
            ("team", current, true),
            ("team", joiner, true),
            ("change", current, true),
            ("change", current, true),
            ("change", joiner, true),
        ];
        assert_eq!(granted_sends(&mut harness), expected);
    }
}
