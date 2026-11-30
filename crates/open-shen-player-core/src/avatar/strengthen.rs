//! Official `Avatar::getStrengthenPoint` and the team sums a failed dungeon's advice shows.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::StrengthenPointData;
use open_shen_resources::{ResourcePack, StrengthenPointType};
use open_shen_types::DungeonId;

use super::{AvatarCore, AvatarDepots};

/// Official reads every talent point row at rank 0.
const TALENT_RANK: u32 = 0;

/// Official `Avatar::getStrengthenPoint`; a missing row, weapon or artifact counts 0.
pub fn strengthen_point(world: &World, avatar: Entity, point_type: StrengthenPointType) -> u32 {
    let data = &world.resource::<GameData>().0;
    let Some(tables) = data.try_dungeon() else {
        return 0;
    };
    let point = |rank: u32, level: u32| tables.strengthen_point(point_type, rank, level);
    let equipment = world.get::<Equipment>(avatar).copied().unwrap_or_default();

    match point_type {
        StrengthenPointType::None => 0,
        StrengthenPointType::Avatar => {
            let Some(row) = world
                .get::<Avatar>(avatar)
                .and_then(|held| data.avatar().avatars.get(held.avatar_id))
            else {
                return 0;
            };
            let level = world.get::<AvatarCore>(avatar).map_or(0, |core| core.level);
            point(row.quality_type.code(), level)
        }
        StrengthenPointType::Weapon => equipment
            .weapon
            .and_then(|weapon| gear(world, data, weapon, Gear::Weapon))
            .map_or(0, |(rank, level)| point(rank, level)),
        StrengthenPointType::Reliquary => {
            let relics = equipment.relics.into_iter().flatten();
            let ranked = relics.filter_map(|relic| gear(world, data, relic, Gear::Reliquary));
            ranked
                .map(|(rank, level)| point(rank, level))
                .fold(0, u32::saturating_add)
        }
        StrengthenPointType::Talent => {
            let depots = world.get::<AvatarDepots>(avatar);
            let state = depots.and_then(AvatarDepots::current_state);
            let levels = state
                .into_iter()
                .flat_map(|state| state.skill_levels.values());
            levels
                .map(|level| point(TALENT_RANK, *level))
                .fold(0, u32::saturating_add)
        }
    }
}

/// Official `getDungeonStrengthenPointData` over a chosen team; empty without a base row.
pub fn strengthen_point_data(
    world: &World,
    dungeon_id: DungeonId,
    avatars: &[Entity],
) -> BTreeMap<u32, StrengthenPointData> {
    let data = &world.resource::<GameData>().0;
    let Some(base) = data
        .try_dungeon()
        .and_then(|tables| tables.strengthen_bases.get(dungeon_id))
    else {
        return BTreeMap::new();
    };

    let mut map = BTreeMap::new();
    for score in &base.base_scores {
        let point_type = score.strengthen_point_type;
        if point_type == StrengthenPointType::None {
            continue;
        }

        let team = avatars
            .iter()
            .map(|avatar| strengthen_point(world, *avatar, point_type))
            .fold(0, u32::saturating_add);
        let point = StrengthenPointData {
            base_point: score.base_score,
            cur_point: team,
            ..StrengthenPointData::default()
        };
        map.insert(point_type.code(), point);
    }

    map
}

#[derive(Clone, Copy)]
enum Gear {
    Weapon,
    Reliquary,
}

/// The worn item's row rank and level; `None` for an item the pack lacks.
fn gear(world: &World, data: &ResourcePack, item: Entity, kind: Gear) -> Option<(u32, u32)> {
    let summary = world.get::<EquipSummary>(item)?;
    let rank = match kind {
        Gear::Weapon => data.weapon().weapons.get(summary.item_id)?.rank_level,
        Gear::Reliquary => data.item().reliquaries.get(summary.item_id)?.rank_level,
    };

    Some((rank, summary.level))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_resources::{
        AvatarRow, AvatarTables, DungeonTables, ItemTables, QualityType, ReliquaryRow,
        StrengthenBasePointRow, StrengthenBaseScore, StrengthenPointRow, Table, WeaponRow,
        WeaponTables,
    };
    use open_shen_types::{AvatarId, ItemId, SkillDepotId, SkillId, UnixMillis};

    use super::*;
    use crate::avatar::DepotState;

    const AMBER: AvatarId = AvatarId(10_000_021);
    const DILUC: AvatarId = AvatarId(10_000_016);
    const DEPOT: SkillDepotId = SkillDepotId(2101);
    const BOW: ItemId = ItemId(15_301);
    const FLOWER: ItemId = ItemId(71_544);
    const DUNGEON: DungeonId = DungeonId(4200);

    fn point_row(
        point_type: StrengthenPointType,
        rank: u32,
        level: u32,
        point: u32,
    ) -> StrengthenPointRow {
        StrengthenPointRow {
            strengthen_point_type: point_type,
            rank_level: rank,
            level,
            point,
        }
    }

    fn world() -> World {
        let avatar = |id: AvatarId, quality_type: QualityType| AvatarRow {
            id,
            quality_type,
            ..AvatarRow::default()
        };
        let base_score = |strengthen_point_type, base_score| StrengthenBaseScore {
            strengthen_point_type,
            base_score,
        };
        let base = StrengthenBasePointRow {
            dungeon_id: DUNGEON,
            base_scores: vec![
                base_score(StrengthenPointType::Avatar, 9000),
                base_score(StrengthenPointType::Weapon, 8000),
                base_score(StrengthenPointType::Reliquary, 7000),
                base_score(StrengthenPointType::Talent, 6000),
            ],
        };
        let points = vec![
            point_row(StrengthenPointType::Avatar, 4, 20, 1000),
            point_row(StrengthenPointType::Avatar, 5, 80, 4000),
            point_row(StrengthenPointType::Weapon, 3, 40, 500),
            point_row(StrengthenPointType::Reliquary, 4, 9, 300),
            point_row(StrengthenPointType::Talent, 0, 1, 100),
            point_row(StrengthenPointType::Talent, 0, 6, 700),
        ];
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_avatar(AvatarTables {
            avatars: Table::from_rows(
                "avatars",
                vec![
                    avatar(AMBER, QualityType::Purple),
                    avatar(DILUC, QualityType::Orange),
                ],
            )
            .unwrap(),
            ..AvatarTables::default()
        });
        let bow = WeaponRow {
            id: BOW,
            rank_level: 3,
            ..WeaponRow::default()
        };
        pack.set_weapon(WeaponTables {
            weapons: Table::from_rows("weapons", vec![bow]).unwrap(),
            ..WeaponTables::default()
        });
        let flower = ReliquaryRow {
            id: FLOWER,
            rank_level: 4,
            ..ReliquaryRow::default()
        };
        pack.set_item(ItemTables {
            reliquaries: Table::from_rows("relics", vec![flower]).unwrap(),
            ..ItemTables::default()
        });
        pack.set_dungeon(DungeonTables {
            strengthen_bases: Table::from_rows("bases", vec![base]).unwrap(),
            strengthen_points: Table::from_rows("points", points).unwrap(),
            ..DungeonTables::default()
        });

        let mut world = World::new();
        world.insert_resource(GameData(Arc::new(pack)));
        world
    }

    fn equip(world: &mut World, item_id: ItemId, level: u32) -> Entity {
        let summary = EquipSummary {
            item_id,
            level,
            promote_level: 0,
            refinement: 0,
            affixes: Vec::new(),
        };
        world.spawn(summary).id()
    }

    fn avatar(world: &mut World, avatar_id: AvatarId, level: u32, skills: &[u32]) -> Entity {
        let core = AvatarCore {
            level,
            exp: 0,
            promote_level: 0,
            born: UnixMillis(0),
        };
        let skill_levels = skills
            .iter()
            .zip(1..)
            .map(|(level, skill)| (SkillId(skill), *level))
            .collect();
        let state = DepotState {
            skill_levels,
            ..DepotState::default()
        };
        let depots = AvatarDepots {
            current: DEPOT,
            depots: [(DEPOT, state)].into(),
        };
        world
            .spawn((Avatar { avatar_id }, core, depots, Equipment::default()))
            .id()
    }

    /// Amber at 20 with a 3-star bow at 40, two 4-star artifacts at +8 and skills 1, 1 and 6.
    fn amber(world: &mut World) -> Entity {
        let amber = avatar(world, AMBER, 20, &[1, 1, 6]);
        let equipment = Equipment {
            weapon: Some(equip(world, BOW, 40)),
            relics: [
                Some(equip(world, FLOWER, 9)),
                None,
                Some(equip(world, FLOWER, 9)),
                None,
                None,
            ],
        };
        world.entity_mut(amber).insert(equipment);
        amber
    }

    #[test]
    fn an_avatar_scores_each_type_from_its_level_gear_and_skills() {
        let mut world = world();
        let amber = amber(&mut world);

        let point = |point_type| strengthen_point(&world, amber, point_type);

        assert_eq!(point(StrengthenPointType::Avatar), 1000);
        assert_eq!(point(StrengthenPointType::Weapon), 500);
        assert_eq!(point(StrengthenPointType::Reliquary), 600);
        assert_eq!(point(StrengthenPointType::Talent), 900);
    }

    #[test]
    fn an_avatar_without_a_weapon_or_a_row_scores_zero() {
        let mut world = world();
        let diluc = avatar(&mut world, DILUC, 79, &[]);

        let point = |point_type| strengthen_point(&world, diluc, point_type);

        assert_eq!(point(StrengthenPointType::Avatar), 0);
        assert_eq!(point(StrengthenPointType::Weapon), 0);
        assert_eq!(point(StrengthenPointType::Reliquary), 0);
        assert_eq!(point(StrengthenPointType::Talent), 0);
    }

    #[test]
    fn a_team_sums_its_points_against_each_base_score() {
        let mut world = world();
        let amber = amber(&mut world);
        let diluc = avatar(&mut world, DILUC, 80, &[6]);

        let data = strengthen_point_data(&world, DUNGEON, &[amber, diluc]);

        let pairs: Vec<(u32, u32, u32)> = data
            .iter()
            .map(|(point_type, point)| (*point_type, point.base_point, point.cur_point))
            .collect();
        let expected = [
            (1, 9000, 5000),
            (2, 8000, 500),
            (3, 7000, 600),
            (4, 6000, 1600),
        ];
        assert_eq!(pairs, expected);
    }

    #[test]
    fn a_dungeon_without_a_base_row_gets_no_advice() {
        let mut world = world();
        let amber = amber(&mut world);

        let data = strengthen_point_data(&world, DungeonId(4201), &[amber]);

        assert!(data.is_empty());
    }
}
