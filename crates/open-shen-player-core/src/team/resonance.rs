//! Elemental resonance of the field avatars, every player's in co-op as official's scene team.

use std::collections::{BTreeMap, HashMap};

use open_shen_ecs::prelude::*;
use open_shen_resources::{
    AvatarTables, ResourcePack, Table, TalentMixin, TeamResonanceCond, TeamResonanceRow,
};
use open_shen_types::{AbilityHash, ElementType};

use super::facts::FieldAvatars;
use crate::avatar::{AvatarCore, AvatarDepots};

/// Official counts nothing below four elemental avatars on the field.
const MIN_COUNTED_AVATARS: u32 = 4;

/// One field avatar as official `refreshTeamResonances` reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldMember {
    pub element: ElementType,
    pub promote_level: u32,
}

/// Official `getSatisfiedTeamResonances`, by group id: one row per group that holds.
pub fn active_resonances(rows: &Table<TeamResonanceRow>, field: &[FieldMember]) -> Vec<u32> {
    let mut counts: HashMap<ElementType, u32> = HashMap::new();
    for member in field
        .iter()
        .filter(|member| member.element != ElementType::None)
    {
        *counts.entry(member.element).or_default() += 1;
    }
    if counts.values().sum::<u32>() < MIN_COUNTED_AVATARS {
        return Vec::new();
    }
    let total_promote: u32 = field.iter().map(|member| member.promote_level).sum();

    let mut best: BTreeMap<u32, &TeamResonanceRow> = BTreeMap::new();
    for row in rows.iter() {
        if !holds(row, &counts) || row.min_total_promote_level > total_promote {
            continue;
        }
        let group = best.entry(row.team_resonance_group_id).or_insert(row);
        if row.min_total_promote_level > group.min_total_promote_level {
            *group = row;
        }
    }

    best.values().map(|row| row.team_resonance_id).collect()
}

/// Every listed count met, and no element twice for `TEAM_RESONANCE_COND_ALL_DIFFERENT`.
fn holds(row: &TeamResonanceRow, counts: &HashMap<ElementType, u32>) -> bool {
    let count = |element| counts.get(&element).copied().unwrap_or(0);
    let met = row
        .min_counts()
        .into_iter()
        .all(|(element, least)| count(element) >= least);
    let distinct = counts.values().all(|count| *count <= 1);

    met && (row.cond != TeamResonanceCond::AllDifferent || distinct)
}

/// React schedule, `Phase::Player`, when `FieldAvatars` changes.
pub(crate) fn rebuild(world: &mut World) {
    let field = world
        .get_resource::<FieldAvatars>()
        .map(|field| field.0.clone())
        .unwrap_or_default();
    let data = world.resource::<GameData>().0.clone();
    let members: Vec<FieldMember> = field
        .iter()
        .filter_map(|avatar| member(world, data.avatar(), *avatar))
        .collect();
    let active = active_resonances(&data.scene().team_resonances, &members);
    let (talents, abilities) = grants(&data, &active);

    let benched: Vec<Entity> = world
        .query::<(Entity, &GrantedTalents)>()
        .iter(world)
        .filter(|(avatar, talents)| !field.contains(avatar) && has_resonance(talents))
        .map(|(avatar, _)| avatar)
        .collect();
    for avatar in benched {
        write(world, avatar, Vec::new(), Vec::new());
    }
    for avatar in field {
        write(world, avatar, talents.clone(), abilities.clone());
    }
}

/// Official `Avatar::getElemType`: the current depot's energy skill element.
fn member(world: &World, tables: &AvatarTables, avatar: Entity) -> Option<FieldMember> {
    let depot = world.get::<AvatarDepots>(avatar)?.current;
    let promote_level = world.get::<AvatarCore>(avatar)?.promote_level;
    let element = tables
        .skill_depots
        .get(depot)
        .and_then(|row| tables.skills.get(row.energy_skill))
        .map_or(ElementType::None, |skill| skill.cost_elem_type);

    Some(FieldMember {
        element,
        promote_level,
    })
}

/// Each row's open config as a talent, and the abilities its `AddAbility` mixins name.
fn grants(data: &ResourcePack, active: &[u32]) -> (Vec<GrantedTalent>, Vec<AbilityHash>) {
    let open_configs = &data.avatar().open_configs;
    let mut talents = Vec::new();
    let mut abilities = Vec::new();
    for row in active
        .iter()
        .filter_map(|id| data.scene().team_resonances.get(*id))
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

fn has_resonance(talents: &GrantedTalents) -> bool {
    talents
        .iter()
        .any(|(source, _)| source == AbilitySource::TeamResonance)
}

fn write(
    world: &mut World,
    avatar: Entity,
    talents: Vec<GrantedTalent>,
    abilities: Vec<AbilityHash>,
) {
    let mut entity = world.entity_mut(avatar);
    let mut granted = entity.entry::<GrantedTalents>().or_default().into_mut();
    GrantedTalents::set(&mut granted, AbilitySource::TeamResonance, talents);
    let mut granted = entity.entry::<GrantedAbilities>().or_default().into_mut();
    GrantedAbilities::set(&mut granted, AbilitySource::TeamResonance, abilities);
}

#[cfg(test)]
mod tests {
    use open_shen_types::SkillDepotId;

    use super::*;
    use crate::basic::testing::Harness;
    use crate::scene_progress::tests::WIND_RESONANCE_CONFIG;

    const FIRE: u32 = 10101;
    const FIRE_STRONG: u32 = 10102;
    const WATER: u32 = 10201;
    const ALL_DIFFERENT: u32 = 10801;

    fn row(id: u32, group: u32, counts: &[(ElementType, u32)]) -> TeamResonanceRow {
        let mut row = TeamResonanceRow {
            team_resonance_id: id,
            team_resonance_group_id: group,
            level: 1,
            ..TeamResonanceRow::default()
        };
        for (element, count) in counts {
            match element {
                ElementType::Fire => row.fire_avatar_count = *count,
                ElementType::Water => row.water_avatar_count = *count,
                _ => unreachable!("only fire and water rows here"),
            }
        }
        row
    }

    fn rows() -> Table<TeamResonanceRow> {
        let strong_fire = TeamResonanceRow {
            min_total_promote_level: 10,
            ..row(FIRE_STRONG, 101, &[(ElementType::Fire, 2)])
        };
        let all_different = TeamResonanceRow {
            cond: TeamResonanceCond::AllDifferent,
            ..row(ALL_DIFFERENT, 108, &[])
        };
        let rows = vec![
            row(FIRE, 101, &[(ElementType::Fire, 2)]),
            strong_fire,
            row(WATER, 102, &[(ElementType::Water, 2)]),
            all_different,
        ];
        Table::from_rows("resonances", rows).unwrap()
    }

    fn field(elements: &[ElementType]) -> Vec<FieldMember> {
        elements
            .iter()
            .map(|element| FieldMember {
                element: *element,
                promote_level: 0,
            })
            .collect()
    }

    #[test]
    fn two_pyro_avatars_activate_the_fire_resonance() {
        use ElementType::{Fire, Ice, Rock};

        let active = active_resonances(&rows(), &field(&[Fire, Fire, Ice, Rock]));

        assert_eq!(active, [FIRE]);
    }

    #[test]
    fn four_different_elements_activate_protective_canopy() {
        use ElementType::{Fire, Ice, Rock, Water};

        let active = active_resonances(&rows(), &field(&[Fire, Water, Ice, Rock]));

        assert_eq!(active, [ALL_DIFFERENT]);
    }

    #[test]
    fn three_avatars_activate_nothing() {
        use ElementType::{Fire, None, Water};

        let three = active_resonances(&rows(), &field(&[Fire, Fire, Water]));
        let elementless = active_resonances(&rows(), &field(&[Fire, Fire, Water, None]));

        assert!(three.is_empty());
        assert!(elementless.is_empty());
    }

    #[test]
    fn one_resonance_per_group_is_active() {
        use ElementType::{Fire, Water};
        let mut members = field(&[Fire, Fire, Water, Water]);
        members[0].promote_level = 6;

        let weak = active_resonances(&rows(), &members);
        members[1].promote_level = 4;
        let strong = active_resonances(&rows(), &members);

        assert_eq!(weak, [FIRE, WATER]);
        assert_eq!(strong, [FIRE_STRONG, WATER]);
    }

    fn wind_avatar(harness: &mut Harness) -> Entity {
        let core = AvatarCore {
            level: 1,
            exp: 0,
            promote_level: 0,
            born: crate::basic::testing::NOW,
        };
        let depots = AvatarDepots {
            current: SkillDepotId(9003),
            depots: Default::default(),
        };
        let avatar = Avatar {
            avatar_id: crate::basic::testing::OTHER_AVATAR,
        };
        harness.world.spawn((avatar, core, depots)).id()
    }

    fn resonance_talents(world: &World, avatar: Entity) -> Vec<GrantedTalent> {
        world
            .get::<GrantedTalents>(avatar)
            .map(|talents| {
                talents
                    .iter()
                    .filter(|(source, _)| *source == AbilitySource::TeamResonance)
                    .map(|(_, talent)| talent.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn rebuild_grants_the_resonance_talent_to_field_avatars_only() {
        let mut harness = Harness::spawned();
        let field: Vec<Entity> = (0..4).map(|_| wind_avatar(&mut harness)).collect();
        let bench = wind_avatar(&mut harness);
        harness.world.insert_resource(FieldAvatars(field.clone()));
        rebuild(&mut harness.world);
        harness
            .world
            .insert_resource(FieldAvatars(field[..3].to_vec()));

        let granted = resonance_talents(&harness.world, field[3]);
        rebuild(&mut harness.world);

        let wind = GrantedTalent {
            open_config: WIND_RESONANCE_CONFIG.to_owned(),
            params: vec![-0.15, 0.1],
        };
        assert_eq!(granted, [wind]);
        assert!(resonance_talents(&harness.world, field[0]).is_empty());
        assert!(resonance_talents(&harness.world, field[3]).is_empty());
        assert!(resonance_talents(&harness.world, bench).is_empty());
    }
}
