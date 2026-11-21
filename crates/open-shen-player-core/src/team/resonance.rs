//! Elemental resonance of the field avatars, every player's in co-op as official's scene team.

use std::collections::{BTreeMap, HashMap};

use open_shen_ecs::prelude::*;
use open_shen_resources::{
    AvatarTables, ResourcePack, Table, TalentMixin, TeamResonanceCond, TeamResonanceRow,
};
use open_shen_types::{AbilityHash, ElementType};

use super::facts::FieldAvatars;
use crate::avatar::{AvatarCore, AvatarDepots, TrialAvatar, write_scene_info};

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

/// The ids `AvatarInfo` and `SceneAvatarInfo` list as `team_resonance_list`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct TeamResonances(pub Vec<u32>);

type ElementOrPromoteChanged = Or<(Changed<AvatarDepots>, Changed<AvatarCore>)>;

/// Run condition: `FieldAvatars` changed, or a field avatar's element or promote level did.
pub(crate) fn field_changed(
    field: Option<Res<FieldAvatars>>,
    avatars: Query<(), ElementOrPromoteChanged>,
) -> bool {
    field.is_some_and(|field| {
        field.is_changed() || field.0.iter().any(|avatar| avatars.contains(*avatar))
    })
}

/// React schedule, `Phase::Player`; official skips trial avatars in both count and grant.
pub(crate) fn rebuild(world: &mut World) {
    let formal: Vec<Entity> = world
        .get_resource::<FieldAvatars>()
        .map(|field| field.0.clone())
        .unwrap_or_default()
        .into_iter()
        .filter(|avatar| world.get::<TrialAvatar>(*avatar).is_none())
        .collect();
    let data = world.resource::<GameData>().0.clone();
    let members: Vec<FieldMember> = formal
        .iter()
        .filter_map(|avatar| member(world, data.avatar(), *avatar))
        .collect();
    let active = active_resonances(&data.scene().team_resonances, &members);
    let (talents, abilities) = grants(&data, &active);

    let benched: Vec<Entity> = world
        .query::<(Entity, &GrantedTalents)>()
        .iter(world)
        .filter(|(avatar, talents)| !formal.contains(avatar) && has_resonance(talents))
        .map(|(avatar, _)| avatar)
        .collect();
    for avatar in benched {
        write(world, avatar, Vec::new(), Vec::new(), &[]);
    }
    for avatar in formal {
        write(world, avatar, talents.clone(), abilities.clone(), &active);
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
    active: &[u32],
) {
    let mut entity = world.entity_mut(avatar);
    let mut granted = entity.entry::<GrantedTalents>().or_default().into_mut();
    GrantedTalents::set(&mut granted, AbilitySource::TeamResonance, talents);
    let mut granted = entity.entry::<GrantedAbilities>().or_default().into_mut();
    GrantedAbilities::set(&mut granted, AbilitySource::TeamResonance, abilities);

    let shown = entity.get::<TeamResonances>().map_or(&[][..], |ids| &ids.0);
    if shown == active {
        return;
    }
    if active.is_empty() {
        entity.remove::<TeamResonances>();
    } else {
        entity.insert(TeamResonances(active.to_vec()));
    }
    write_scene_info(world, avatar);
    // World-scene resends the list in `Phase::World`, which ran before this pass's rebuild.
    world.resource_mut::<SignalQueue>().rerun_react();
}

#[cfg(test)]
mod tests {
    use open_shen_types::{Guid, MainQuestId, QuestId, SkillDepotId};

    use super::*;
    use crate::avatar::{TrialAvatar, TrialGrant, TrialId, avatar_info};
    use crate::basic::testing::{Harness, UID};
    use crate::scene_progress::tests::WIND_RESONANCE_CONFIG;

    const FIRE: u32 = 10101;
    const FIRE_STRONG: u32 = 10102;
    const WATER: u32 = 10201;
    const ALL_DIFFERENT: u32 = 10801;
    const WIND: u32 = 10301;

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
        let count = harness
            .world
            .query::<&Avatar>()
            .iter(&harness.world)
            .count();
        let guid = ObjectGuid(Guid::new(UID, 9000 + count as u32));
        harness.world.spawn((avatar, core, depots, guid)).id()
    }

    fn trial_avatar(harness: &mut Harness) -> Entity {
        let avatar = wind_avatar(harness);
        let trial = TrialAvatar {
            trial_id: TrialId(1),
            grant: TrialGrant::Quest {
                main: MainQuestId(306),
                quest: QuestId(30602),
            },
        };
        harness.world.entity_mut(avatar).insert(trial);
        avatar
    }

    fn resonance_ids(world: &World, avatar: Entity) -> (Vec<u32>, Vec<u32>) {
        let info = avatar_info(world, avatar).unwrap().team_resonance_list;
        let scene = world
            .get::<AvatarSceneInfo>(avatar)
            .map(|scene| scene.0.team_resonance_list.clone())
            .unwrap_or_default();
        (info, scene)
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

    #[test]
    fn a_trial_avatar_is_neither_counted_nor_granted_a_resonance() {
        let mut harness = Harness::spawned();
        let formal: Vec<Entity> = (0..4).map(|_| wind_avatar(&mut harness)).collect();
        let trial = trial_avatar(&mut harness);
        let mut field = formal.clone();
        field.push(trial);
        harness.world.insert_resource(FieldAvatars(field));
        rebuild(&mut harness.world);
        let five = resonance_talents(&harness.world, formal[0]).len();
        let trial_talents = resonance_talents(&harness.world, trial);
        let trial_ids = harness.world.get::<TeamResonances>(trial).cloned();

        let three_and_a_trial = vec![formal[0], formal[1], formal[2], trial];
        harness
            .world
            .insert_resource(FieldAvatars(three_and_a_trial));
        rebuild(&mut harness.world);

        assert_eq!(five, 1);
        assert!(trial_talents.is_empty());
        assert_eq!(trial_ids, None);
        assert!(resonance_talents(&harness.world, formal[0]).is_empty());
        assert!(resonance_talents(&harness.world, trial).is_empty());
    }

    #[test]
    fn the_field_avatars_carry_the_active_resonance_ids() {
        let mut harness = Harness::spawned();
        let field: Vec<Entity> = (0..4).map(|_| wind_avatar(&mut harness)).collect();
        harness.world.insert_resource(FieldAvatars(field.clone()));
        rebuild(&mut harness.world);
        let active = resonance_ids(&harness.world, field[0]);

        harness
            .world
            .insert_resource(FieldAvatars(field[..3].to_vec()));
        rebuild(&mut harness.world);

        assert_eq!(active, (vec![WIND], vec![WIND]));
        assert_eq!(resonance_ids(&harness.world, field[0]), (vec![], vec![]));
        assert_eq!(resonance_ids(&harness.world, field[3]), (vec![], vec![]));
    }

    #[test]
    fn changing_a_field_avatars_depot_moves_the_resonance() {
        let mut harness = Harness::spawned();
        let field: Vec<Entity> = (0..4).map(|_| wind_avatar(&mut harness)).collect();
        harness.world.insert_resource(FieldAvatars(field.clone()));
        harness.settle();
        let before = resonance_talents(&harness.world, field[0]).len();

        let mut depots = harness.world.get_mut::<AvatarDepots>(field[3]).unwrap();
        depots.current = SkillDepotId(9001);
        harness.settle();

        assert_eq!(before, 1);
        assert!(resonance_talents(&harness.world, field[0]).is_empty());
    }
}
