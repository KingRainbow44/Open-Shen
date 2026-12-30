//! The avatar's `Base`, `Equip` and `Talent` sources, and the fight prop totals of `AvatarInfo`.

pub(super) mod extra;

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_resources::{
    AddProp, AvatarTables, ExclusiveRuleType, ProudSkillRow, ReliquarySetRow, ResourcePack,
    SpecialEnergyType, Table, TalentMixin, avatar_base_props, weapon_base_props,
};
use open_shen_types::{AbilityHash, AvatarId, ElementType, FightProp, SkillDepotId, SkillId};
use tracing::warn;

use super::{AvatarCore, AvatarDepots, DepotState, skill};
use crate::basic::LoginPlatform;
use crate::item::{Reliquary, Weapon};

/// A 0 turns into 1 because `AvatarRow` does not read `chargeEfficiency`.
const CHARGE_EFFICIENCY: f32 = 1.0;
/// `avatar_base_props` already adds the promote row's values for these.
const BASES: [FightProp; 3] = [
    FightProp::BaseHp,
    FightProp::BaseAttack,
    FightProp::BaseDefense,
];

/// Level and promote props: curved bases, crit, recharge, promote adds.
pub fn base_props(
    tables: &AvatarTables,
    avatar_id: AvatarId,
    level: u32,
    promote_level: u32,
) -> Option<PropMap> {
    let row = tables.avatars.get(avatar_id)?;
    let base = avatar_base_props(tables, avatar_id, level, promote_level)?;
    let mut props = vec![
        (FightProp::BaseHp, base.hp),
        (FightProp::BaseAttack, base.attack),
        (FightProp::BaseDefense, base.defense),
        (FightProp::Critical, row.critical),
        (FightProp::CriticalHurt, row.critical_hurt),
        (FightProp::ChargeEfficiency, CHARGE_EFFICIENCY),
    ];
    let promote = tables
        .promotes
        .get(row.avatar_promote_id)
        .iter()
        .find(|promote| promote.promote_level == promote_level)?;
    for add in &promote.add_props {
        if BASES.contains(&add.prop_type) || add.value == 0.0 {
            continue;
        }
        match props.iter_mut().find(|(prop, _)| *prop == add.prop_type) {
            Some((_, value)) => *value += add.value,
            None => props.push((add.prop_type, add.value)),
        }
    }

    Some(PropMap(props))
}

/// The energy skill's `costElemVal` under its element's max prop.
pub fn max_energy(tables: &AvatarTables, depot: SkillDepotId) -> Option<(FightProp, f32)> {
    let energy_skill = tables.skill_depots.get(depot)?.energy_skill;
    let skill = tables.skills.get(energy_skill)?;

    Some((max_energy_prop(skill.cost_elem_type)?, skill.cost_elem_val))
}

/// Gauge size and burst cost of a special energy skill (Mavuika, Skirk).
pub fn special_energy(tables: &AvatarTables, depot: SkillDepotId) -> Option<[(FightProp, f32); 2]> {
    let energy_skill = tables.skill_depots.get(depot)?.energy_skill;
    let skill = tables.skills.get(energy_skill)?;
    if skill.special_energy_cost_type == SpecialEnergyType::None {
        return None;
    }

    Some([
        (FightProp::MaxSpecialEnergy, skill.special_energy_cost_max),
        (
            FightProp::StartSpecialEnergy,
            skill.special_energy_cost_start,
        ),
    ])
}

fn max_energy_prop(element: ElementType) -> Option<FightProp> {
    match element {
        ElementType::Fire => Some(FightProp::MaxFireEnergy),
        ElementType::Electric => Some(FightProp::MaxElecEnergy),
        ElementType::Water => Some(FightProp::MaxWaterEnergy),
        ElementType::Grass => Some(FightProp::MaxGrassEnergy),
        ElementType::Wind => Some(FightProp::MaxWindEnergy),
        ElementType::Ice => Some(FightProp::MaxIceEnergy),
        ElementType::Rock => Some(FightProp::MaxRockEnergy),
        _ => None,
    }
}

/// The fight prop map with HP full.
pub fn fight_prop_map(sources: &PropSources) -> BTreeMap<u32, f32> {
    let mut map = BTreeMap::new();
    let mut ability = BTreeMap::new();
    for (source, props) in sources.iter() {
        let sums = if source == PropSource::Ability {
            &mut ability
        } else {
            &mut map
        };
        for (prop, value) in &props.0 {
            *sums.entry(prop.code()).or_insert(0.0) += value;
        }
    }

    let get = |prop: FightProp| map.get(&prop.code()).copied().unwrap_or(0.0);
    let percent = |prop: FightProp| (1.0 + get(prop)).max(0.0);
    let with_ability = |prop: FightProp| get(prop) + ability.get(&prop.code()).unwrap_or(&0.0);
    let with_ability_percent = |prop: FightProp| (1.0 + with_ability(prop)).max(0.0);
    let max_hp = (with_ability(FightProp::BaseHp) * with_ability_percent(FightProp::HpPercent)
        + with_ability(FightProp::Hp))
        * with_ability_percent(FightProp::HpMpPercent);
    let attack = (get(FightProp::BaseAttack) * percent(FightProp::AttackPercent)
        + get(FightProp::Attack))
        * percent(FightProp::AttackMpPercent);
    let defense =
        get(FightProp::BaseDefense) * percent(FightProp::DefensePercent) + get(FightProp::Defense);

    // Max energy keeps the ability layer too (codes 70 to 76).
    let max_energy = FightProp::MaxFireEnergy.code()..=FightProp::MaxRockEnergy.code();
    for (code, value) in ability.iter().filter(|(code, _)| max_energy.contains(code)) {
        *map.entry(*code).or_insert(0.0) += value;
    }

    map.insert(FightProp::MaxHp.code(), max_hp);
    map.insert(FightProp::CurHp.code(), max_hp);
    map.insert(FightProp::CurAttack.code(), attack);
    map.insert(FightProp::CurDefense.code(), defense);

    map
}

/// `PropSources` is not saved, so this also runs on `Spawned`.
pub(crate) fn rebuild_base(world: &mut World, avatar: Entity) {
    let (Some(avatar_id), Some(core)) = (
        world.get::<Avatar>(avatar).map(|avatar| avatar.avatar_id),
        world.get::<AvatarCore>(avatar).copied(),
    ) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let Some(mut props) = base_props(data.avatar(), avatar_id, core.level, core.promote_level)
    else {
        warn!(
            "avatar {} has no base props at level {} promote {}",
            avatar_id.0, core.level, core.promote_level
        );
        return;
    };

    let depot = world
        .get::<AvatarDepots>(avatar)
        .map(|depots| depots.current);
    if let Some(energy) = depot.and_then(|depot| max_energy(data.avatar(), depot)) {
        props.0.push(energy);
    }

    if let Some(special) = depot.and_then(|depot| special_energy(data.avatar(), depot)) {
        props.0.extend(special);
    }

    let mut entity = world.entity_mut(avatar);
    let mut sources = entity.entry::<PropSources>().or_default().into_mut();
    PropSources::set(&mut sources, PropSource::Base, props);
}

/// What the unlocked talents and inherent proud skills give the `Talent` sources.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TalentSources {
    pub props: PropMap,
    pub abilities: Vec<AbilityHash>,
    pub talents: Vec<GrantedTalent>,
}

/// One base talent: an unlocked talent or an inherent proud skill.
struct TalentRow<'a> {
    open_config: &'a str,
    params: &'a [f32],
    add_props: &'a [AddProp],
    /// The proud skill id when it is a team talent.
    team_id: Option<u32>,
}

/// Talents, inherent proud skills, then each skill's level proud skill.
fn talent_rows<'a>(
    tables: &'a AvatarTables,
    depot_id: SkillDepotId,
    depot: &DepotState,
    team: &[GrantedTalent],
) -> Vec<TalentRow<'a>> {
    let mut rows = Vec::new();
    for talent in depot
        .talents
        .iter()
        .filter_map(|id| tables.talents.get(id.0))
    {
        rows.push(TalentRow {
            open_config: &talent.open_config,
            params: &talent.param_list,
            add_props: &talent.add_props,
            team_id: None,
        });
    }

    for proud in depot
        .inherent_proud
        .iter()
        .filter_map(|id| tables.proud_skills.get(id.0))
    {
        rows.push(proud_row(proud));
    }

    let extras = tables
        .skill_depots
        .get(depot_id)
        .map(|row| super::extra_levels(row, tables, &skill::extra_configs(tables, depot, team)))
        .unwrap_or_default();
    for (&skill, &level) in &depot.skill_levels {
        if let Some(proud) = skill_proud_skill(tables, skill, level, &extras) {
            rows.push(proud_row(proud));
        }
    }

    rows
}

fn proud_row(proud: &ProudSkillRow) -> TalentRow<'_> {
    TalentRow {
        open_config: &proud.open_config,
        params: &proud.param_list,
        add_props: &proud.add_props,
        team_id: proud.is_team_talent().then_some(proud.proud_skill_id),
    }
}

/// Adds the skill talent at `level` plus the group's extra levels.
fn skill_proud_skill<'a>(
    tables: &'a AvatarTables,
    skill: SkillId,
    level: u32,
    extras: &BTreeMap<u32, u32>,
) -> Option<&'a ProudSkillRow> {
    let group = tables.skills.get(skill)?.proud_skill_group_id;
    if group == 0 {
        return None;
    }

    let level = level + extras.get(&group).copied().unwrap_or(0);

    tables
        .proud_skills
        .iter()
        .find(|row| row.proud_skill_group_id == group && row.level == level)
}

/// The props and target abilities over every talent, in order.
pub fn talent_sources(
    tables: &AvatarTables,
    depot_id: SkillDepotId,
    depot: &DepotState,
    team: &[GrantedTalent],
) -> TalentSources {
    let mut sources = TalentSources::default();
    for row in talent_rows(tables, depot_id, depot, team) {
        for prop in row.add_props {
            add(&mut sources.props, prop.prop_type, prop.value);
        }

        if row.open_config.is_empty() {
            continue;
        }

        for mixin in tables.open_configs.get(row.open_config) {
            if let TalentMixin::AddAbility { ability_name } = mixin {
                sources.abilities.push(AbilityHash::of(ability_name));
            }
        }

        sources.talents.push(GrantedTalent {
            open_config: row.open_config.to_owned(),
            params: row.params.to_vec(),
        });
    }

    sources
}

/// Each own talent narrowed to team talents, with its proud skill id.
pub(crate) fn team_talents(
    tables: &AvatarTables,
    depot_id: SkillDepotId,
    depot: &DepotState,
    team: &[GrantedTalent],
) -> Vec<(u32, GrantedTalent)> {
    let mut talents = Vec::new();
    for row in talent_rows(tables, depot_id, depot, team) {
        let Some(id) = row.team_id.filter(|_| !row.open_config.is_empty()) else {
            continue;
        };
        let talent = GrantedTalent {
            open_config: row.open_config.to_owned(),
            params: row.params.to_vec(),
        };
        talents.push((id, talent));
    }

    talents
}

/// `ModifySkillPoint` deltas of the same talents and proud skills, by skill.
pub fn charge_deltas(
    tables: &AvatarTables,
    depot_id: SkillDepotId,
    depot: &DepotState,
    team: &[GrantedTalent],
) -> BTreeMap<SkillId, i32> {
    let mut deltas = BTreeMap::new();
    for row in talent_rows(tables, depot_id, depot, team) {
        for mixin in tables.open_configs.get(row.open_config) {
            if let TalentMixin::ModifySkillPoint { skill_id, point_delta } = mixin {
                *deltas.entry(*skill_id).or_default() += point_delta;
            }
        }
    }

    deltas
}

/// The team talents other field avatars lend this one.
pub(crate) fn team_granted(world: &World, avatar: Entity) -> Vec<GrantedTalent> {
    let Some(granted) = world.get::<GrantedTalents>(avatar) else {
        return Vec::new();
    };
    granted
        .iter()
        .filter(|(source, _)| *source == AbilitySource::TeamTalent)
        .map(|(_, talent)| talent.clone())
        .collect()
}

/// Writes `PropSources`, `GrantedAbilities` and `GrantedTalents` under `Talent`.
pub(crate) fn rebuild_talent(world: &mut World, avatar: Entity) {
    let Some(depots) = world.get::<AvatarDepots>(avatar) else {
        return;
    };

    let Some(depot) = depots.current_state() else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let team = team_granted(world, avatar);
    let sources = talent_sources(data.avatar(), depots.current, depot, &team);

    let mut entity = world.entity_mut(avatar);
    let mut props = entity.entry::<PropSources>().or_default().into_mut();
    PropSources::set(&mut props, PropSource::Talent, sources.props);
    let mut abilities = entity.entry::<GrantedAbilities>().or_default().into_mut();
    GrantedAbilities::set(&mut abilities, AbilitySource::Talent, sources.abilities);
    let mut talents = entity.entry::<GrantedTalents>().or_default().into_mut();
    GrantedTalents::set(&mut talents, AbilitySource::Talent, sources.talents);
}

/// The depot group's targets, in order.
pub fn depot_abilities(tables: &AvatarTables, depot: SkillDepotId) -> Vec<AbilityHash> {
    let Some(name) = tables
        .skill_depots
        .get(depot)
        .map(|row| row.skill_depot_ability_group.as_str())
        .filter(|name| !name.is_empty())
    else {
        return Vec::new();
    };
    let Some(group) = tables.ability_groups.get(name) else {
        warn!(
            "depot {} names ability group {name}, which the pack lacks",
            depot.0
        );
        return Vec::new();
    };

    group
        .target_abilities
        .iter()
        .map(|ability| AbilityHash::of(&ability.ability_name))
        .collect()
}

/// `GrantedAbilities` is not saved: call it on obtain, on `Spawned` and on every depot change.
pub(crate) fn rebuild_depot(world: &mut World, avatar: Entity) {
    let Some(depot) = world
        .get::<AvatarDepots>(avatar)
        .map(|depots| depots.current)
    else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let abilities = depot_abilities(data.avatar(), depot);

    let mut entity = world.entity_mut(avatar);
    let mut granted = entity.entry::<GrantedAbilities>().or_default().into_mut();
    GrantedAbilities::set(&mut granted, AbilitySource::SkillDepot, abilities);
}

/// Weapon, artifact and active set bonus props.
pub fn equip_props(
    pack: &ResourcePack,
    weapon: Option<&Weapon>,
    relics: &[&Reliquary],
    platform: LoginPlatform,
) -> PropMap {
    let mut props = PropMap::default();
    if let Some(weapon) = weapon {
        add_weapon(pack, weapon, platform, &mut props);
    }

    for relic in relics {
        add_relic(pack, relic, &mut props);
    }

    for affix in active_set_affixes(&set_counts(pack, relics), &pack.item().reliquary_sets) {
        add_affix(pack, affix, &mut props);
    }

    props
}

/// Pieces worn of each set.
///
/// Set id 0 is no set.
fn set_counts(pack: &ResourcePack, relics: &[&Reliquary]) -> Vec<(u32, u32)> {
    let mut sets: Vec<(u32, u32)> = Vec::new();
    for relic in relics {
        let Some(row) = pack.item().reliquaries.get(relic.item_id) else {
            continue;
        };
        match sets.iter_mut().find(|(set_id, _)| *set_id == row.set_id) {
            Some((_, count)) => *count += 1,
            None if row.set_id != 0 => sets.push((row.set_id, 1)),
            None => {}
        }
    }

    sets
}

/// Weapon affixes, then set bonuses, each by id.
fn equip_affix_grants(
    pack: &ResourcePack,
    weapon: Option<&Weapon>,
    relics: &[&Reliquary],
    platform: LoginPlatform,
) -> (Vec<GrantedTalent>, Vec<AbilityHash>) {
    let mut weapon_ids =
        weapon.map_or_else(Vec::new, |weapon| weapon_affixes(pack, weapon, platform));
    weapon_ids.sort_unstable();
    let mut set_ids = active_set_affixes(&set_counts(pack, relics), &pack.item().reliquary_sets);
    set_ids.sort_unstable();

    affix_grants(pack, weapon_ids.into_iter().chain(set_ids))
}

/// The affix rows of the shooter's guns and their accessories, in the order it carries them.
fn gun_affixes(world: &World, avatar: Entity) -> Vec<u32> {
    let guns = super::shooter::guns(world, avatar).into_iter();
    let summaries = guns.filter_map(|gun| world.get::<EquipSummary>(gun));
    let rows = &world.resource::<GameData>().0.item().equip_affixes;
    // Most accessories' row ids end in 1 at level 0, so the id can't be put together.
    let row_id = |(affix, level): &(u32, u32)| {
        let mut rows = rows.iter();
        let row = rows.find(|row| row.id == *affix && row.level == *level)?;
        Some(row.affix_id)
    };

    summaries
        .flat_map(|summary| &summary.affixes)
        .filter_map(row_id)
        .collect()
}

/// What the affixes' open configs give, in the order of `affix_ids`.
fn affix_grants(
    pack: &ResourcePack,
    affix_ids: impl IntoIterator<Item = u32>,
) -> (Vec<GrantedTalent>, Vec<AbilityHash>) {
    let open_configs = &pack.avatar().open_configs;
    let mut talents = Vec::new();
    let mut abilities = Vec::new();
    for row in affix_ids
        .into_iter()
        .filter_map(|id| pack.item().equip_affixes.get(id))
        .filter(|row| !row.open_config.is_empty())
    {
        for mixin in open_configs.get(&row.open_config) {
            if let TalentMixin::AddAbility { ability_name } = mixin {
                abilities.push(AbilityHash::of(ability_name));
            }
        }
        talents.push(GrantedTalent {
            open_config: row.open_config.clone(),
            params: row.param_list.clone(),
        });
    }

    (talents, abilities)
}

/// Bonus `i` of a set, affix `equipAffixId * 10 + i`, is active from `setNeedNum[i]` pieces.
pub fn active_set_affixes(sets: &[(u32, u32)], set_rows: &Table<ReliquarySetRow>) -> Vec<u32> {
    let mut active = Vec::new();
    for (set_id, count) in sets {
        let Some(row) = set_rows.get(*set_id) else {
            continue;
        };

        for (bonus, need) in (0..).zip(&row.set_need_num) {
            if *need > 0 && count >= need {
                active.push(row.equip_affix_id * 10 + bonus);
            }
        }
    }

    active
}

fn add(props: &mut PropMap, prop: FightProp, value: f32) {
    match props.0.iter_mut().find(|(held, _)| *held == prop) {
        Some((_, held)) => *held += value,
        None => props.0.push((prop, value)),
    }
}

fn add_weapon(pack: &ResourcePack, weapon: &Weapon, platform: LoginPlatform, props: &mut PropMap) {
    let base = weapon_base_props(
        pack.weapon(),
        weapon.item_id,
        weapon.level,
        weapon.promote_level,
    );
    for (prop, value) in base.unwrap_or_default() {
        add(props, prop, value);
    }
    for affix in weapon_affixes(pack, weapon, platform) {
        add_affix(pack, affix, props);
    }
}

/// `skillAffix * 10 + refinement`, none on a barred platform.
fn weapon_affixes(pack: &ResourcePack, weapon: &Weapon, platform: LoginPlatform) -> Vec<u32> {
    let rule = ExclusiveRuleType::WeaponAffix;
    let usable = pack
        .avatar()
        .exclusive_object_can_use(rule, weapon.item_id.0, platform.0);
    if !usable {
        return Vec::new();
    }

    let Some(row) = pack.weapon().weapons.get(weapon.item_id) else {
        return Vec::new();
    };

    row.skill_affix
        .iter()
        .filter(|affix| **affix != 0)
        .map(|affix| affix * 10 + weapon.refinement)
        .collect()
}

fn add_affix(pack: &ResourcePack, affix_id: u32, props: &mut PropMap) {
    let Some(row) = pack.item().equip_affixes.get(affix_id) else {
        return;
    };
    for prop in &row.add_props {
        add(props, prop.prop_type, prop.value);
    }
}

/// The main stat is its prop type's entry in the level row of the artifact's rank.
fn add_relic(pack: &ResourcePack, relic: &Reliquary, props: &mut PropMap) {
    let item = pack.item();
    let Some(row) = item.reliquaries.get(relic.item_id) else {
        return;
    };

    let main = item.reliquary_main_props.get(relic.main_prop);
    let level = item.reliquary_levels.get((row.rank_level, relic.level));
    if let (Some(main), Some(level)) = (main, level)
        && let Some(value) = level
            .add_props
            .iter()
            .find(|prop| prop.prop_type == main.prop_type)
    {
        add(props, main.prop_type, value.value);
    }

    for append in &relic.append_props {
        if let Some(affix) = item.reliquary_affixes.get(*append) {
            add(props, affix.prop_type, affix.prop_value);
        }
    }
}

/// The worn weapon's and artifacts' `equip_props`, and their affixes' grants under `EquipAffix`.
pub(crate) fn rebuild_equip(world: &mut World, avatar: Entity) {
    let equipment = world.get::<Equipment>(avatar).copied().unwrap_or_default();
    let weapon = equipment
        .weapon
        .and_then(|weapon| world.get::<Weapon>(weapon))
        .copied();
    let relics: Vec<Reliquary> = equipment
        .relics
        .iter()
        .flatten()
        .filter_map(|relic| world.get::<Reliquary>(*relic))
        .cloned()
        .collect();
    let relics: Vec<&Reliquary> = relics.iter().collect();
    let platform = world
        .get::<ChildOf>(avatar)
        .and_then(|owner| world.get::<LoginPlatform>(owner.parent()))
        .copied()
        .unwrap_or_default();
    let data = world.resource::<GameData>().0.clone();
    let props = equip_props(&data, weapon.as_ref(), &relics, platform);
    let (mut talents, mut abilities) =
        equip_affix_grants(&data, weapon.as_ref(), &relics, platform);
    let (gun_talents, gun_abilities) = affix_grants(&data, gun_affixes(world, avatar));
    talents.extend(gun_talents);
    abilities.extend(gun_abilities);

    let mut entity = world.entity_mut(avatar);
    let mut sources = entity.entry::<PropSources>().or_default().into_mut();
    PropSources::set(&mut sources, PropSource::Equip, props);
    let mut granted = entity.entry::<GrantedAbilities>().or_default().into_mut();
    GrantedAbilities::set(&mut granted, AbilitySource::EquipAffix, abilities);
    let mut granted = entity.entry::<GrantedTalents>().or_default().into_mut();
    GrantedTalents::set(&mut granted, AbilitySource::EquipAffix, talents);
}

/// The fight prop map `avatar` would have wearing `relics` with its own weapon.
pub(crate) fn fight_props_wearing(
    world: &World,
    avatar: Entity,
    relics: &[Option<Entity>],
) -> BTreeMap<u32, f32> {
    let relics: Vec<&Reliquary> = relics
        .iter()
        .flatten()
        .filter_map(|relic| world.get::<Reliquary>(*relic))
        .collect();
    let equipment = world.get::<Equipment>(avatar).copied().unwrap_or_default();
    let weapon = equipment
        .weapon
        .and_then(|weapon| world.get::<Weapon>(weapon));
    let platform = world
        .get::<ChildOf>(avatar)
        .and_then(|owner| world.get::<LoginPlatform>(owner.parent()))
        .copied()
        .unwrap_or_default();
    let data = &world.resource::<GameData>().0;

    let sources = world.get::<PropSources>(avatar).cloned();
    let equip = equip_props(data, weapon, &relics, platform);

    fight_prop_map(&sources.unwrap_or_default().with(PropSource::Equip, equip))
}

/// Refreshes weapon affixes, trials and mirrors too, built before the platform.
pub(super) fn refresh_weapon_affixes(world: &mut World, player: Entity) {
    let lent = super::trial::trial_avatars(world, player)
        .into_iter()
        .chain(super::mirror::mirrors(world, player))
        .map(|(_, avatar)| avatar);
    let avatars: Vec<Entity> = super::avatars(world, player)
        .into_iter()
        .chain(lent)
        .collect();

    for avatar in avatars {
        rebuild_equip(world, avatar);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActionReasonType;
    use open_shen_resources::{
        AddProp, AvatarCurveRow, AvatarPromoteRow, AvatarRow, AvatarSkillDepotRow, AvatarSkillRow,
        AvatarTalentRow, CurveInfo, MultiTable, OpenConfigTable, PropGrowCurve, Table, TalentType,
    };
    use open_shen_types::{Guid, ItemCount, ItemId, SkillId};

    use super::*;
    use crate::avatar::{AddNotify, ProudSkillId, TalentId, check_unlock_talent, unlock_talent};
    use crate::basic::props::{PlayerProp, set_prop};
    use crate::basic::testing::{
        AETHER, AETHER_DEPOT_ABILITY, AETHER_WIND_ABILITIES, AETHER_WIND_DEPOT, AQUILA_AFFIX,
        AQUILA_FAVONIA, CONSTELLATION, DULL_BLADE, GEM, Harness, NOW, OTHER_AVATAR,
        OTHER_SKILL_LEVEL_ABILITY, PASSIVE_ABILITY, PC_PLATFORM, PROMOTE_PASSIVE_ABILITY,
        PS5_PLATFORM, PSN_SWORD, RELIC, RELIC_NECKLACE, RELIC_SET, SET_BONUS_2, SET_BONUS_4,
        SKILL_LEVEL_ABILITY, TALENT_ABILITY, TALENTS,
    };

    const PC: LoginPlatform = LoginPlatform(PC_PLATFORM);

    fn value(props: &PropMap, prop: FightProp) -> f32 {
        props
            .0
            .iter()
            .find(|(found, _)| *found == prop)
            .map_or(0.0, |(_, value)| *value)
    }

    /// Kamisato Ayaka's 7.2 rows, cut to the fields the formula reads.
    fn ayaka() -> AvatarTables {
        let grow = |prop_type, grow_curve: &str| PropGrowCurve {
            prop_type,
            grow_curve: grow_curve.to_owned(),
        };

        let avatar = AvatarRow {
            id: AvatarId(10_000_002),
            hp_base: 1000.986,
            attack_base: 26.6266,
            defense_base: 61.0266,
            critical: 0.05,
            critical_hurt: 0.5,
            prop_grow_curves: vec![
                grow(FightProp::BaseHp, "GROW_CURVE_HP_S5"),
                grow(FightProp::BaseAttack, "GROW_CURVE_ATTACK_S5"),
                grow(FightProp::BaseDefense, "GROW_CURVE_HP_S5"),
            ],
            avatar_promote_id: 2,
            ..AvatarRow::default()
        };

        let add = |prop_type, value| AddProp { prop_type, value };
        let promote = AvatarPromoteRow {
            avatar_promote_id: 2,
            promote_level: 6,
            add_props: vec![
                add(FightProp::BaseHp, 4110.59),
                add(FightProp::BaseDefense, 250.614),
                add(FightProp::BaseAttack, 109.33523),
                add(FightProp::CriticalHurt, 0.384),
            ],
            ..AvatarPromoteRow::default()
        };

        let curve =
            |grow_curve: &str| CurveInfo { grow_curve: grow_curve.to_owned(), value: 8.739 };
        let level_90 = AvatarCurveRow {
            level: 90,
            curve_infos: vec![curve("GROW_CURVE_HP_S5"), curve("GROW_CURVE_ATTACK_S5")],
        };

        AvatarTables {
            avatars: Table::from_rows("avatars", vec![avatar]).unwrap(),
            curves: Table::from_rows("curves", vec![level_90]).unwrap(),
            promotes: MultiTable::from_rows("promotes", vec![promote]),
            ..AvatarTables::default()
        }
    }

    #[test]
    fn ayaka_level_90_promote_6_base_hp_is_12858() {
        let props = base_props(&ayaka(), AvatarId(10_000_002), 90, 6).unwrap();
        assert!((value(&props, FightProp::BaseHp) - 12_858.2).abs() < 0.01);
        assert!((value(&props, FightProp::CriticalHurt) - 0.884).abs() < 1e-6);
        assert_eq!(value(&props, FightProp::Critical), 0.05);
        assert_eq!(value(&props, FightProp::ChargeEfficiency), 1.0);
        assert_eq!(base_props(&ayaka(), AvatarId(10_000_002), 90, 5), None);
    }

    #[test]
    fn totals_apply_the_percent_and_flat_props_with_hp_full() {
        let mut world = World::new();
        let avatar = world.spawn(PropSources::default()).id();
        let mut sources = world.get_mut::<PropSources>(avatar).unwrap();
        let base = vec![
            (FightProp::BaseHp, 1000.0),
            (FightProp::BaseAttack, 100.0),
            (FightProp::BaseDefense, 50.0),
        ];
        PropSources::set(&mut sources, PropSource::Base, PropMap(base));
        let equip = vec![
            (FightProp::HpPercent, 0.5),
            (FightProp::Hp, 100.0),
            (FightProp::AttackPercent, 0.25),
            (FightProp::Defense, 10.0),
        ];
        PropSources::set(&mut sources, PropSource::Equip, PropMap(equip));

        let map = fight_prop_map(world.get::<PropSources>(avatar).unwrap());
        assert_eq!(map[&FightProp::MaxHp.code()], 1600.0);
        assert_eq!(map[&FightProp::CurHp.code()], 1600.0);
        assert_eq!(map[&FightProp::CurAttack.code()], 125.0);
        assert_eq!(map[&FightProp::CurDefense.code()], 60.0);
        assert_eq!(map[&FightProp::BaseHp.code()], 1000.0);
        assert_eq!(map[&FightProp::HpPercent.code()], 0.5);
    }

    #[test]
    fn ability_props_reach_only_max_hp_and_max_energy() {
        let mut world = World::new();
        let avatar = world.spawn(PropSources::default()).id();
        let mut sources = world.get_mut::<PropSources>(avatar).unwrap();
        let base = vec![
            (FightProp::BaseHp, 1000.0),
            (FightProp::BaseAttack, 100.0),
            (FightProp::Critical, 0.05),
            (FightProp::MaxWindEnergy, 60.0),
        ];
        PropSources::set(&mut sources, PropSource::Base, PropMap(base));
        let ability = vec![
            (FightProp::HpPercent, 0.5),
            (FightProp::AttackPercent, 0.5),
            (FightProp::Critical, 0.1),
            (FightProp::MaxWindEnergy, 10.0),
        ];
        PropSources::set(&mut sources, PropSource::Ability, PropMap(ability));

        let map = fight_prop_map(world.get::<PropSources>(avatar).unwrap());
        assert_eq!(map[&FightProp::MaxHp.code()], 1500.0);
        assert_eq!(map[&FightProp::CurHp.code()], 1500.0);
        assert_eq!(map[&FightProp::MaxWindEnergy.code()], 70.0);
        assert_eq!(map[&FightProp::CurAttack.code()], 100.0);
        assert_eq!(map[&FightProp::Critical.code()], 0.05);
        assert_eq!(map.get(&FightProp::AttackPercent.code()), None);
    }

    fn pack() -> std::sync::Arc<ResourcePack> {
        let harness = Harness::spawned();
        harness.world.resource::<GameData>().0.clone()
    }

    fn relic(item_id: ItemId, main_prop: u32, append_props: Vec<u32>) -> Reliquary {
        Reliquary { item_id, level: 1, exp: 0, main_prop, append_props }
    }

    #[test]
    fn weapon_affix_id_is_skill_affix_times_ten_plus_refinement() {
        let pack = pack();
        let mut aquila = Weapon {
            item_id: AQUILA_FAVONIA,
            level: 1,
            exp: 0,
            promote_level: 0,
            refinement: 0,
        };

        let props = equip_props(&pack, Some(&aquila), &[], PC);
        assert!((value(&props, FightProp::BaseAttack) - 47.537).abs() < 1e-4);
        assert_eq!(value(&props, FightProp::AttackPercent), 0.2);

        aquila.refinement = 1;
        let unrefined_row = equip_props(&pack, Some(&aquila), &[], PC);
        assert_eq!(value(&unrefined_row, FightProp::AttackPercent), 0.0);
    }

    #[test]
    fn a_playstation_weapon_keeps_its_base_stats_but_grants_its_passive_only_on_playstation() {
        let pack = pack();
        let sword = Weapon { item_id: PSN_SWORD, ..aquila(0) };

        let pc = equip_props(&pack, Some(&sword), &[], PC);
        let ps5 = equip_props(&pack, Some(&sword), &[], LoginPlatform(PS5_PLATFORM));
        let (pc_talents, pc_abilities) = equip_affix_grants(&pack, Some(&sword), &[], PC);
        let (ps5_talents, _) =
            equip_affix_grants(&pack, Some(&sword), &[], LoginPlatform(PS5_PLATFORM));

        assert!(value(&pc, FightProp::BaseAttack) > 0.0);
        assert_eq!(
            value(&pc, FightProp::BaseAttack),
            value(&ps5, FightProp::BaseAttack)
        );
        assert_eq!(value(&pc, FightProp::AttackPercent), 0.0);
        assert_eq!(value(&ps5, FightProp::AttackPercent), 0.2);
        assert!(pc_talents.is_empty() && pc_abilities.is_empty());
        assert_eq!(
            ps5_talents,
            [affix_talent(AQUILA_AFFIX, &[0.2, 1.0, 2.0, 15.0])]
        );
    }

    #[test]
    fn main_stat_value_is_the_level_row_entry_of_its_prop_type() {
        let pack = pack();
        let bracer = relic(RELIC, 90001, vec![901021, 901051, 901021]);
        let props = equip_props(&pack, None, &[&bracer], PC);
        assert_eq!(value(&props, FightProp::HpPercent), 0.07);
        assert!((value(&props, FightProp::Hp) - 2.0 * 209.13).abs() < 1e-3);
        assert!((value(&props, FightProp::Attack) - 13.62).abs() < 1e-4);
        assert_eq!(value(&props, FightProp::AttackPercent), 0.0);
    }

    #[test]
    fn a_two_piece_set_activates_only_the_first() {
        let pack = pack();
        let sets = &pack.item().reliquary_sets;
        assert_eq!(active_set_affixes(&[(RELIC_SET, 2)], sets), [2_900_010]);
        assert!(active_set_affixes(&[(RELIC_SET, 1)], sets).is_empty());
        assert!(active_set_affixes(&[(42, 4)], sets).is_empty());

        let bracer = relic(RELIC, 90001, Vec::new());
        let necklace = relic(RELIC_NECKLACE, 90002, Vec::new());
        let props = equip_props(&pack, None, &[&bracer, &necklace], PC);
        assert!((value(&props, FightProp::HpPercent) - (0.07 + 0.18)).abs() < 1e-6);
        assert_eq!(value(&props, FightProp::AttackPercent), 0.07);
        assert_eq!(value(&props, FightProp::Attack), 0.0);
    }

    #[test]
    fn a_four_piece_set_activates_both_set_affixes() {
        let pack = pack();
        let sets = &pack.item().reliquary_sets;
        let active = active_set_affixes(&[(RELIC_SET, 5)], sets);
        assert_eq!(active, [2_900_010, 2_900_011]);
    }

    fn aquila(refinement: u32) -> Weapon {
        Weapon {
            item_id: AQUILA_FAVONIA,
            level: 1,
            exp: 0,
            promote_level: 0,
            refinement,
        }
    }

    fn affix_talent(open_config: &str, params: &[f32]) -> GrantedTalent {
        GrantedTalent {
            open_config: open_config.to_owned(),
            params: params.to_vec(),
        }
    }

    #[test]
    fn equip_affixes_grant_the_weapon_affix_then_the_set_bonuses() {
        let pack = pack();
        let relics = [
            relic(RELIC, 90001, Vec::new()),
            relic(RELIC_NECKLACE, 90002, Vec::new()),
            relic(RELIC, 90001, Vec::new()),
            relic(RELIC_NECKLACE, 90002, Vec::new()),
        ];
        let relics: Vec<&Reliquary> = relics.iter().collect();

        let (talents, abilities) = equip_affix_grants(&pack, Some(&aquila(0)), &relics, PC);

        let expected = [
            affix_talent(AQUILA_AFFIX, &[0.2, 1.0, 2.0, 15.0]),
            affix_talent(SET_BONUS_2, &[0.18]),
            affix_talent(SET_BONUS_4, &[]),
        ];
        assert_eq!(talents, expected);
        let names = [AQUILA_AFFIX, SET_BONUS_2, SET_BONUS_4];
        assert_eq!(abilities, names.map(AbilityHash::of));
    }

    #[test]
    fn a_refinement_grants_its_own_affix_row_and_an_affixless_weapon_none() {
        let pack = pack();
        let (talents, abilities) = equip_affix_grants(&pack, Some(&aquila(1)), &[], PC);
        assert_eq!(
            talents,
            [affix_talent(AQUILA_AFFIX, &[0.25, 1.15, 2.3, 15.0])]
        );
        assert_eq!(abilities, [AbilityHash::of(AQUILA_AFFIX)]);

        let blade = Weapon { item_id: DULL_BLADE, ..aquila(0) };
        let (talents, abilities) = equip_affix_grants(&pack, Some(&blade), &[], PC);
        assert!(talents.is_empty() && abilities.is_empty());
    }

    #[test]
    fn one_piece_of_a_set_grants_no_bonus() {
        let pack = pack();
        let bracer = relic(RELIC, 90001, Vec::new());
        let (talents, abilities) = equip_affix_grants(&pack, None, &[&bracer], PC);
        assert!(talents.is_empty() && abilities.is_empty());
    }

    #[test]
    fn an_unchanged_rebuild_does_not_mark_prop_sources_changed() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        let notify = AddNotify::Skip;
        crate::avatar::obtain(&mut harness.world, player, OTHER_AVATAR, reason, notify);
        let avatar = crate::avatar::by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        harness.world.clear_trackers();
        rebuild_equip(&mut harness.world, avatar);
        let sources = harness
            .world
            .entity(avatar)
            .get_ref::<PropSources>()
            .unwrap();
        assert!(!sources.is_changed());
    }

    #[test]
    fn talent_sources_keep_talent_then_proud_skill_order() {
        let harness = Harness::spawned();
        let data = harness.world.resource::<GameData>().0.clone();
        let depot = DepotState {
            talents: TALENTS.into_iter().map(TalentId).collect(),
            inherent_proud: [ProudSkillId(903_101)].into(),
            ..DepotState::default()
        };

        let sources = talent_sources(data.avatar(), SkillDepotId(9003), &depot, &[]);

        assert_eq!(
            sources.props,
            PropMap(vec![(FightProp::ChargeEfficiency, 0.16)])
        );
        let abilities = [
            AbilityHash::of(TALENT_ABILITY),
            AbilityHash::of(PASSIVE_ABILITY),
        ];
        assert_eq!(sources.abilities, abilities);
        let configs: Vec<_> = sources
            .talents
            .iter()
            .map(|talent| (talent.open_config.as_str(), talent.params.clone()))
            .collect();
        assert_eq!(
            configs,
            [
                (TALENT_ABILITY, vec![0.5]),
                ("Other_Constellation_2", vec![]),
                ("Other_Constellation_3", vec![]),
                (PASSIVE_ABILITY, vec![2.0]),
            ]
        );
        let deltas = charge_deltas(data.avatar(), SkillDepotId(9003), &depot, &[]);
        assert_eq!(
            deltas.into_iter().collect::<Vec<_>>(),
            [(SkillId(90032), 1)]
        );
    }

    #[test]
    fn talent_sources_follow_the_walk_order_with_each_skill_s_level_proud_skill_last() {
        let harness = Harness::spawned();
        let data = harness.world.resource::<GameData>().0.clone();
        let skill_levels = [(90011, 1), (90021, 2), (90031, 2), (90032, 1)]
            .into_iter()
            .map(|(skill, level)| (SkillId(skill), level))
            .collect();
        let depot = DepotState {
            skill_levels,
            talents: [TalentId(TALENTS[0])].into(),
            inherent_proud: [ProudSkillId(903_101)].into(),
        };

        let sources = talent_sources(data.avatar(), SkillDepotId(9003), &depot, &[]);

        let configs: Vec<_> = sources
            .talents
            .iter()
            .map(|talent| (talent.open_config.as_str(), talent.params.clone()))
            .collect();
        assert_eq!(
            configs,
            [
                (TALENT_ABILITY, vec![0.5]),
                (PASSIVE_ABILITY, vec![2.0]),
                (OTHER_SKILL_LEVEL_ABILITY, vec![]),
                (SKILL_LEVEL_ABILITY, vec![1.5]),
            ]
        );
        let abilities = [
            TALENT_ABILITY,
            PASSIVE_ABILITY,
            OTHER_SKILL_LEVEL_ABILITY,
            SKILL_LEVEL_ABILITY,
        ]
        .map(AbilityHash::of);
        assert_eq!(sources.abilities, abilities);
    }

    #[test]
    fn a_talent_s_extra_levels_pick_the_raised_level_proud_skill() {
        let depot = AvatarSkillDepotRow {
            id: SkillDepotId(9003),
            skills: vec![SkillId(90031), SkillId(90032)],
            ..AvatarSkillDepotRow::default()
        };

        let skill = AvatarSkillRow {
            id: SkillId(90032),
            proud_skill_group_id: 9302,
            ..AvatarSkillRow::default()
        };

        let talent = AvatarTalentRow {
            talent_id: 902,
            open_config: "Other_Constellation_3".to_owned(),
            ..AvatarTalentRow::default()
        };

        let proud = |proud_skill_id, level, open_config: &str, param| ProudSkillRow {
            proud_skill_id,
            proud_skill_group_id: 9302,
            level,
            open_config: open_config.to_owned(),
            param_list: vec![param],
            ..ProudSkillRow::default()
        };

        let extra = TalentMixin::AddTalentExtraLevel {
            talent_type: TalentType::AvatarSkill,
            talent_index: 2,
            extra_level: 3,
        };

        let configs = [("Other_Constellation_3".to_owned(), vec![extra])];
        let prouds = vec![
            proud(930_201, 1, "Other_Skill_90032_Level_1", 1.0),
            proud(930_204, 4, "Other_Skill_90032_Level_4", 4.0),
        ];
        let tables = AvatarTables {
            skill_depots: Table::from_rows("depots", vec![depot]).unwrap(),
            skills: Table::from_rows("skills", vec![skill]).unwrap(),
            talents: Table::from_rows("talents", vec![talent]).unwrap(),
            proud_skills: Table::from_rows("prouds", prouds).unwrap(),
            open_configs: OpenConfigTable::from_files(vec![configs.into_iter().collect()]),
            ..AvatarTables::default()
        };

        let state = DepotState {
            skill_levels: [(SkillId(90032), 1)].into(),
            talents: [TalentId(902)].into(),
            ..DepotState::default()
        };

        let sources = talent_sources(&tables, SkillDepotId(9003), &state, &[]);

        let last = sources.talents.last().unwrap();
        assert_eq!(last.open_config, "Other_Skill_90032_Level_4");
        assert_eq!(last.params, [4.0]);
    }

    #[test]
    fn a_skill_upgrade_swaps_its_proud_skill_in_the_talent_source() {
        let (mut harness, avatar, guid) = with_other();
        fund(&mut harness, &[(GEM, 1), (ItemId(202), 200)]);
        let player = harness.player;
        assert!(!granted(&harness.world, avatar).contains(&AbilityHash::of(SKILL_LEVEL_ABILITY)));

        let skill = SkillId(90031);
        let plan = crate::avatar::check_skill_upgrade(&harness.world, player, guid, skill, 1);
        crate::avatar::upgrade_skill(&mut harness.world, plan.unwrap());

        assert!(granted(&harness.world, avatar).contains(&AbilityHash::of(SKILL_LEVEL_ABILITY)));
        let talents = harness.world.get::<GrantedTalents>(avatar).unwrap();
        let last = talents.iter().last().unwrap();
        assert_eq!(last.1.open_config, SKILL_LEVEL_ABILITY);
        assert_eq!(last.1.params, [1.5]);
    }

    fn with_other() -> (Harness, Entity, Guid) {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        crate::avatar::obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            reason,
            AddNotify::Skip,
        );
        let avatar = crate::avatar::by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        let guid = harness.world.get::<ObjectGuid>(avatar).unwrap().0;

        (harness, avatar, guid)
    }

    fn fund(harness: &mut Harness, items: &[(ItemId, u32)]) {
        let items: Vec<_> = items
            .iter()
            .map(|&(item, count)| ItemCount { item, count })
            .collect();
        let player = harness.player;
        crate::item::grant(
            &mut harness.world,
            player,
            &items,
            ActionReasonType::GM.into(),
        );
        harness.settle();
        harness.sent();
    }

    fn granted(world: &World, avatar: Entity) -> Vec<AbilityHash> {
        let abilities = world.get::<GrantedAbilities>(avatar).unwrap();
        abilities.all().collect()
    }

    fn talent_props(world: &World, avatar: Entity) -> Vec<(FightProp, f32)> {
        let sources = world.get::<PropSources>(avatar).unwrap();
        sources.get(PropSource::Talent).unwrap().0.clone()
    }

    #[test]
    fn unlocking_a_talent_rebuilds_the_talent_source() {
        let (mut harness, avatar, guid) = with_other();
        fund(&mut harness, &[(CONSTELLATION, 1)]);
        let player = harness.player;
        assert_eq!(
            granted(&harness.world, avatar),
            [AbilityHash::of(PASSIVE_ABILITY)]
        );

        let plan = check_unlock_talent(&harness.world, player, guid, TalentId(TALENTS[0]));
        unlock_talent(&mut harness.world, plan.unwrap());

        let recharge = [(FightProp::ChargeEfficiency, 0.16)];
        assert_eq!(talent_props(&harness.world, avatar), recharge);
        let abilities = [
            AbilityHash::of(TALENT_ABILITY),
            AbilityHash::of(PASSIVE_ABILITY),
        ];
        assert_eq!(granted(&harness.world, avatar), abilities);
        let talents = harness.world.get::<GrantedTalents>(avatar).unwrap();
        let first = talents.iter().next().unwrap();
        assert_eq!(first.0, AbilitySource::Talent);
        assert_eq!(first.1.open_config, TALENT_ABILITY);
        assert_eq!(first.1.params, [0.5]);
    }

    #[test]
    fn a_promotion_grants_the_ability_of_the_passive_it_opens() {
        let (mut harness, avatar, guid) = with_other();
        fund(&mut harness, &[(GEM, 1), (ItemId(202), 20000)]);
        let mut core = *harness.world.get::<AvatarCore>(avatar).unwrap();
        core.level = 20;
        harness.world.entity_mut(avatar).insert(core);
        let player = harness.player;
        set_prop(&mut harness.world, player, PlayerProp::PlayerLevel, 15);

        let plan = crate::avatar::check_promote(&harness.world, player, guid).unwrap();
        crate::avatar::promote(&mut harness.world, plan);

        let abilities = [
            AbilityHash::of(PASSIVE_ABILITY),
            AbilityHash::of(PROMOTE_PASSIVE_ABILITY),
        ];
        assert_eq!(granted(&harness.world, avatar), abilities);
    }

    #[test]
    fn a_restored_avatar_s_unlocked_talent_is_in_the_talent_source() {
        let (mut harness, avatar, _) = with_other();
        let mut depots = harness.world.get::<AvatarDepots>(avatar).unwrap().clone();
        let current = depots.current;
        let state = depots.depots.get_mut(&current).unwrap();
        state.talents.insert(TalentId(TALENTS[0]));
        harness.world.entity_mut(avatar).insert(depots);

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);

        let world = &restored.world;
        let avatar = crate::avatar::by_id(world, restored.player, OTHER_AVATAR).unwrap();
        let recharge = [(FightProp::ChargeEfficiency, 0.16)];
        assert_eq!(talent_props(world, avatar), recharge);
        let abilities = [
            AbilityHash::of(TALENT_ABILITY),
            AbilityHash::of(PASSIVE_ABILITY),
        ];
        assert_eq!(granted(world, avatar), abilities);
    }

    fn with_aether() -> (Harness, Entity) {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        crate::avatar::obtain(&mut harness.world, player, AETHER, reason, AddNotify::Skip);
        let avatar = crate::avatar::by_id(&harness.world, player, AETHER).unwrap();

        (harness, avatar)
    }

    fn hashes(names: &[&str]) -> Vec<AbilityHash> {
        names.iter().map(|name| AbilityHash::of(name)).collect()
    }

    #[test]
    fn depot_abilities_are_the_depot_group_s_targets_in_order() {
        let harness = Harness::spawned();
        let data = harness.world.resource::<GameData>().0.clone();
        let tables = data.avatar();

        let wind = depot_abilities(tables, AETHER_WIND_DEPOT);
        assert_eq!(wind, hashes(&AETHER_WIND_ABILITIES));
        let missing_group = SkillDepotId(9002);
        assert!(depot_abilities(tables, missing_group).is_empty());
        let no_group = SkillDepotId(9003);
        assert!(depot_abilities(tables, no_group).is_empty());
        assert!(depot_abilities(tables, SkillDepotId(42)).is_empty());
    }

    #[test]
    fn an_obtained_avatar_s_depot_group_is_in_the_skill_depot_source() {
        let (harness, aether) = with_aether();

        let common = hashes(&[AETHER_DEPOT_ABILITY]);
        assert_eq!(granted(&harness.world, aether), common);
    }

    #[test]
    fn a_depot_change_swaps_the_skill_depot_source() {
        let (mut harness, aether) = with_aether();
        let mut depots = harness.world.get::<AvatarDepots>(aether).unwrap().clone();
        depots.current = AETHER_WIND_DEPOT;
        harness.world.entity_mut(aether).insert(depots);

        rebuild_depot(&mut harness.world, aether);

        let wind = hashes(&AETHER_WIND_ABILITIES);
        assert_eq!(granted(&harness.world, aether), wind);
    }

    #[test]
    fn a_restored_avatar_s_depot_group_is_in_the_skill_depot_source() {
        let (mut harness, _) = with_aether();

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);

        let world = &restored.world;
        let aether = crate::avatar::by_id(world, restored.player, AETHER).unwrap();
        assert_eq!(granted(world, aether), hashes(&[AETHER_DEPOT_ABILITY]));
    }

    #[test]
    fn max_energy_is_the_energy_skill_cost_under_its_element() {
        let ayaka = AvatarSkillDepotRow {
            id: SkillDepotId(201),
            energy_skill: SkillId(10019),
            ..AvatarSkillDepotRow::default()
        };

        let traveler = AvatarSkillDepotRow {
            id: SkillDepotId(501),
            ..AvatarSkillDepotRow::default()
        };

        let burst = AvatarSkillRow {
            id: SkillId(10019),
            cost_elem_type: ElementType::Ice,
            cost_elem_val: 80.0,
            ..AvatarSkillRow::default()
        };

        let tables = AvatarTables {
            skill_depots: Table::from_rows("depots", vec![ayaka, traveler]).unwrap(),
            skills: Table::from_rows("skills", vec![burst]).unwrap(),
            ..AvatarTables::default()
        };

        let energy = max_energy(&tables, SkillDepotId(201));
        assert_eq!(energy, Some((FightProp::MaxIceEnergy, 80.0)));
        assert_eq!(max_energy(&tables, SkillDepotId(501)), None);
        assert_eq!(special_energy(&tables, SkillDepotId(201)), None);
    }

    #[test]
    fn a_special_energy_burst_gives_the_gauge_size_and_the_burst_cost() {
        let skirk = AvatarSkillDepotRow {
            id: SkillDepotId(11401),
            energy_skill: SkillId(11145),
            ..AvatarSkillDepotRow::default()
        };

        let burst = AvatarSkillRow {
            id: SkillId(11145),
            cost_elem_type: ElementType::Ice,
            special_energy_cost_type: SpecialEnergyType::Skirk,
            special_energy_cost_max: 100.0,
            special_energy_cost_start: 50.0,
            ..AvatarSkillRow::default()
        };

        let tables = AvatarTables {
            skill_depots: Table::from_rows("depots", vec![skirk]).unwrap(),
            skills: Table::from_rows("skills", vec![burst]).unwrap(),
            ..AvatarTables::default()
        };

        let special = special_energy(&tables, SkillDepotId(11401));

        let expected = [
            (FightProp::MaxSpecialEnergy, 100.0),
            (FightProp::StartSpecialEnergy, 50.0),
        ];
        assert_eq!(special, Some(expected));
    }
}
