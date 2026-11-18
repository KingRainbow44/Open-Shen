//! Skill levels and inherent proud skills per skill depot.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_resources::AvatarTables;
use open_shen_types::{SkillDepotId, SkillId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProudSkillId(pub u32);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DepotState {
    pub skill_levels: BTreeMap<SkillId, u32>,
    pub inherent_proud: BTreeSet<ProudSkillId>,
}

/// Official `checkOpenSkillDepot` and `checkActiveProudSkill`: adds what is missing, keeps the rest.
pub(super) fn open_depot(
    tables: &AvatarTables,
    depot: SkillDepotId,
    promote_level: u32,
    state: &mut DepotState,
) {
    let Some(row) = tables.skill_depots.get(depot) else {
        return;
    };
    let skills = std::iter::once(row.energy_skill).chain(row.skills.iter().copied());
    for skill in skills.filter(|skill| skill.0 != 0) {
        let levelled = tables
            .skills
            .get(skill)
            .is_some_and(|row| row.proud_skill_group_id != 0);
        if levelled {
            state.skill_levels.entry(skill).or_insert(1);
        }
    }
    for open in &row.inherent_proud_skill_opens {
        if promote_level < open.need_avatar_promote_level {
            continue;
        }
        if let Some(proud) = first_level(tables, open.proud_skill_group_id) {
            state.inherent_proud.insert(proud);
        }
    }
}

/// Official `findProudSkillId(group, 1)`.
fn first_level(tables: &AvatarTables, group: u32) -> Option<ProudSkillId> {
    tables
        .proud_skills
        .iter()
        .find(|row| row.proud_skill_group_id == group && row.level == 1)
        .map(|row| ProudSkillId(row.proud_skill_id))
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        AvatarSkillDepotRow, AvatarSkillRow, InherentProudSkillOpen, ProudSkillRow, Table,
    };

    use super::*;

    fn skill(id: u32, proud_skill_group_id: u32) -> AvatarSkillRow {
        AvatarSkillRow {
            id: SkillId(id),
            proud_skill_group_id,
            ..AvatarSkillRow::default()
        }
    }

    fn proud(proud_skill_id: u32, proud_skill_group_id: u32, level: u32) -> ProudSkillRow {
        ProudSkillRow {
            proud_skill_id,
            proud_skill_group_id,
            level,
            ..ProudSkillRow::default()
        }
    }

    fn open(proud_skill_group_id: u32, need_avatar_promote_level: u32) -> InherentProudSkillOpen {
        InherentProudSkillOpen {
            proud_skill_group_id,
            need_avatar_promote_level,
        }
    }

    fn ids(ids: &[u32]) -> Vec<SkillId> {
        ids.iter().copied().map(SkillId).collect()
    }

    /// 7.2's depots 501 (the elementless traveler) and 201 (Kamisato Ayaka), cut to what is read.
    fn tables() -> AvatarTables {
        let traveler = AvatarSkillDepotRow {
            id: SkillDepotId(501),
            skills: ids(&[100_540, 0, 0, 0]),
            sub_skills: ids(&[10035, 10101, 10001, 10102, 5_005_010]),
            ..AvatarSkillDepotRow::default()
        };
        let ayaka = AvatarSkillDepotRow {
            id: SkillDepotId(201),
            skills: ids(&[10024, 10018, 10013, 0]),
            sub_skills: ids(&[10020, 10021, 10052, 10053, 10111, 10001, 5_002_010]),
            energy_skill: SkillId(10019),
            inherent_proud_skill_opens: vec![open(221, 1), open(222, 4), open(223, 0)],
            ..AvatarSkillDepotRow::default()
        };
        let skills = vec![
            skill(100_540, 730),
            skill(10035, 0),
            skill(10101, 0),
            skill(10001, 0),
            skill(10102, 0),
            skill(5_005_010, 0),
            skill(10024, 231),
            skill(10018, 232),
            skill(10013, 233),
            skill(10019, 239),
            skill(10020, 0),
            skill(10021, 0),
        ];
        let prouds = vec![
            proud(22101, 221, 1),
            proud(22102, 221, 2),
            proud(22201, 222, 1),
            proud(22301, 223, 1),
        ];
        AvatarTables {
            skill_depots: Table::from_rows("depots", vec![traveler, ayaka]).unwrap(),
            skills: Table::from_rows("skills", skills).unwrap(),
            proud_skills: Table::from_rows("proud", prouds).unwrap(),
            ..AvatarTables::default()
        }
    }

    fn levels(state: &DepotState) -> Vec<(u32, u32)> {
        state
            .skill_levels
            .iter()
            .map(|(skill, level)| (skill.0, *level))
            .collect()
    }

    #[test]
    fn the_born_traveler_depot_opens_only_its_normal_attack() {
        let mut state = DepotState::default();
        open_depot(&tables(), SkillDepotId(501), 0, &mut state);
        assert_eq!(levels(&state), [(100_540, 1)]);
        assert!(state.inherent_proud.is_empty());
    }

    #[test]
    fn ayaka_s_depot_opens_four_skills_and_her_promote_zero_passive() {
        let mut state = DepotState::default();
        open_depot(&tables(), SkillDepotId(201), 0, &mut state);
        assert_eq!(
            levels(&state),
            [(10013, 1), (10018, 1), (10019, 1), (10024, 1)]
        );
        let prouds: Vec<_> = state.inherent_proud.iter().map(|id| id.0).collect();
        assert_eq!(prouds, [22301]);
    }

    #[test]
    fn opening_again_keeps_raised_levels_and_adds_reached_passives() {
        let mut state = DepotState::default();
        open_depot(&tables(), SkillDepotId(201), 0, &mut state);
        state.skill_levels.insert(SkillId(10024), 6);
        open_depot(&tables(), SkillDepotId(201), 1, &mut state);
        assert_eq!(state.skill_levels[&SkillId(10024)], 6);
        let prouds: Vec<_> = state.inherent_proud.iter().map(|id| id.0).collect();
        assert_eq!(prouds, [22101, 22301]);
    }

    #[test]
    fn an_unknown_depot_opens_nothing() {
        let mut state = DepotState::default();
        open_depot(&tables(), SkillDepotId(9), 6, &mut state);
        assert_eq!(state, DepotState::default());
    }
}
