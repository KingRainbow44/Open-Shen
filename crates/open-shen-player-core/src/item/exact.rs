//! Admin grants of a weapon or artifact with chosen levels and stats.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::Retcode;
use open_shen_resources::ResourcePack;
use open_shen_types::{ItemCount, ItemId};

use super::ActionReason;
use super::equipment::{EquipInit, ItemError, Reliquary, place_reliquary};
use super::grant::{GrantReport, ObtainedItem, add_equipment, announce_obtained, check_grant};
use super::notify::queue_change;
use super::relic::{affix_depot, main_depot, rolls_append};
use super::weapon::awaken::max_refinement;

#[derive(Clone, Copy, Debug)]
pub struct WeaponGrant {
    pub item: ItemId,
    pub count: u32,
    pub level: u32,
    /// The lowest ascension that allows the level when `None`.
    pub ascension: Option<u32>,
    /// As shown, from 1.
    pub rank: u32,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum WeaponGrantError {
    #[error("item {0} is not a weapon")]
    NotWeapon(ItemId),
    #[error("the level must be in 1..={0}")]
    Level(u32),
    #[error("ascension {ascension} does not go with level {level}")]
    Ascension { ascension: u32, level: u32 },
    #[error("the refinement rank must be in 1..={0}")]
    Rank(u32),
    #[error("the bag refused it: {0:?}")]
    Refused(Retcode),
}

impl WeaponGrant {
    fn init(&self, pack: &ResourcePack) -> Result<EquipInit, WeaponGrantError> {
        let weapons = pack.weapon();
        let row = weapons
            .weapons
            .get(self.item)
            .ok_or(WeaponGrantError::NotWeapon(self.item))?;
        let top_rank = max_refinement(pack, row) + 1;
        if !(1..=top_rank).contains(&self.rank) {
            return Err(WeaponGrantError::Rank(top_rank));
        }

        let stages = weapons.promotes.get(row.weapon_promote_id);
        let lowest = stages
            .iter()
            .filter(|stage| (1..=stage.unlock_max_level).contains(&self.level))
            .min_by_key(|stage| stage.promote_level);
        let Some(lowest) = lowest else {
            let caps = stages.iter().map(|stage| stage.unlock_max_level);
            return Err(WeaponGrantError::Level(caps.max().unwrap_or(0)));
        };

        let promote_level = self.ascension.unwrap_or(lowest.promote_level);
        // At a cap both sides of the ascension are real: 20/20 and 20/40.
        let ascended = self.level == lowest.unlock_max_level
            && promote_level == lowest.promote_level + 1
            && stages
                .iter()
                .any(|stage| stage.promote_level == promote_level);
        if promote_level != lowest.promote_level && !ascended {
            return Err(WeaponGrantError::Ascension {
                ascension: promote_level,
                level: self.level,
            });
        }

        Ok(EquipInit::Weapon {
            level: self.level,
            promote_level,
            refinement: self.rank - 1,
        })
    }
}

/// `check_grant` for the whole count first, so a refused grant adds nothing.
pub fn grant_weapon(
    world: &mut World,
    player: Entity,
    grant: WeaponGrant,
    reason: ActionReason,
) -> Result<GrantReport, WeaponGrantError> {
    let WeaponGrant { item, count, .. } = grant;
    let init = grant.init(&world.resource::<GameData>().0)?;
    check_grant(world, player, &[ItemCount { item, count }], reason)
        .map_err(WeaponGrantError::Refused)?;

    let mut report = GrantReport::default();
    add_equipment(world, player, item, count, init, &mut report);
    announce_obtained(world, player, reason, &mut report);

    Ok(report)
}

#[derive(Clone, Debug)]
pub(crate) struct ArtifactGrant {
    pub item: ItemId,
    /// As shown, from +0.
    pub level: u32,
    pub main_stat: u32,
    /// One affix id for each roll, in roll order, upgrades included.
    pub sub_stats: Vec<u32>,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum ArtifactGrantError {
    #[error("item {0} is not an artifact")]
    NotArtifact(ItemId),
    #[error("the level must be in 0..={0}")]
    Level(u32),
    #[error("main stat {0} is not one the artifact rolls")]
    MainStat(u32),
    #[error("the level takes {wanted} sub stat rolls, not {got}")]
    RollCount { wanted: usize, got: usize },
    /// `roll` counts from 1.
    #[error("sub stat {sub_stat} cannot come up as roll {roll}")]
    SubStat { sub_stat: u32, roll: usize },
    #[error("the bag refused it: {0:?}")]
    Refused(Retcode),
    #[error(transparent)]
    Item(#[from] ItemError),
}

impl ArtifactGrant {
    /// The artifact, only when creating and levelling it could roll these stats.
    fn reliquary(self, pack: &ResourcePack) -> Result<Reliquary, ArtifactGrantError> {
        let Self { item, level, main_stat, sub_stats } = self;
        let row = pack
            .item()
            .reliquaries
            .get(item)
            .ok_or(ArtifactGrantError::NotArtifact(item))?;
        if level >= row.max_level {
            return Err(ArtifactGrantError::Level(row.max_level.saturating_sub(1)));
        }

        let level = level + 1;
        let main = main_depot(pack, row.main_prop_depot_id)
            .into_iter()
            .find(|main| main.id == main_stat && main.weight > 0)
            .ok_or(ArtifactGrantError::MainStat(main_stat))?;
        let upgrades = row.add_prop_levels.iter().filter(|at| **at <= level);
        let wanted = row.append_prop_num as usize + upgrades.count();
        if sub_stats.len() != wanted {
            return Err(ArtifactGrantError::RollCount { wanted, got: sub_stats.len() });
        }

        let depot = affix_depot(pack, row.append_prop_depot_id);
        for (index, &sub_stat) in sub_stats.iter().enumerate() {
            if !rolls_append(&depot, main.prop_type, &sub_stats[..index], sub_stat) {
                return Err(ArtifactGrantError::SubStat { sub_stat, roll: index + 1 });
            }
        }

        Ok(Reliquary {
            item_id: item,
            level,
            exp: 0,
            main_prop: main_stat,
            append_props: sub_stats,
        })
    }
}

/// Leaves the player's main stat guarantee as it was, since nothing is rolled.
pub(crate) fn grant_artifact(
    world: &mut World,
    player: Entity,
    grant: ArtifactGrant,
    reason: ActionReason,
) -> Result<(), ArtifactGrantError> {
    let item = grant.item;
    let relic = grant.reliquary(&world.resource::<GameData>().0)?;
    check_grant(world, player, &[ItemCount { item, count: 1 }], reason)
        .map_err(ArtifactGrantError::Refused)?;

    let entity = place_reliquary(world, player, relic)?;
    queue_change(world, player, entity);

    let mut report = GrantReport::default();
    report
        .obtained
        .push(ObtainedItem::equipment(world, item, entity));
    announce_obtained(world, player, reason, &mut report);

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActionReasonType;
    use open_shen_resources::{Area, ResourcesConfig};
    use open_shen_types::Guid;

    use super::*;
    use crate::basic::testing::{AQUILA_FAVONIA, DULL_BLADE, Harness, NOW, ORE, RELIC, UID};
    use crate::event::PlayerEventKind;
    use crate::item::{BagLimits, Limit, Weapon};

    const REASON: ActionReasonType = ActionReasonType::GM;
    /// Rolls HP% on `RELIC`.
    const HP_PERCENT: u32 = 90001;
    /// On `UNWEIGHTED_RELIC`'s depot.
    const OTHER_DEPOT_HP: u32 = 90011;
    const SUB_HP: u32 = 901021;
    const SUB_HP_PERCENT: u32 = 901031;
    const SUB_ATTACK: u32 = 901051;

    fn aquila() -> WeaponGrant {
        WeaponGrant {
            item: AQUILA_FAVONIA,
            count: 1,
            level: 1,
            ascension: None,
            rank: 1,
        }
    }

    fn weapons(harness: &mut Harness) -> Vec<Weapon> {
        let mut weapons = harness.world.query::<&Weapon>();
        weapons.iter(&harness.world).copied().collect()
    }

    fn weapon(harness: &mut Harness, grant: WeaponGrant) -> Result<GrantReport, WeaponGrantError> {
        grant_weapon(&mut harness.world, harness.player, grant, REASON.into())
    }

    /// Two initial sub stats at +0.
    fn relic() -> ArtifactGrant {
        ArtifactGrant {
            item: RELIC,
            level: 0,
            main_stat: HP_PERCENT,
            sub_stats: vec![SUB_ATTACK, SUB_HP],
        }
    }

    fn relics(harness: &mut Harness) -> Vec<Reliquary> {
        let mut relics = harness.world.query::<&Reliquary>();
        relics.iter(&harness.world).cloned().collect()
    }

    fn artifact(harness: &mut Harness, grant: ArtifactGrant) -> Result<(), ArtifactGrantError> {
        grant_artifact(&mut harness.world, harness.player, grant, REASON.into())
    }

    #[test]
    fn a_weapon_level_takes_its_lowest_ascension_and_at_a_cap_the_next_one_too() {
        let mut harness = Harness::spawned();
        let grants = [
            WeaponGrant { level: 20, ..aquila() },
            WeaponGrant { level: 20, ascension: Some(1), ..aquila() },
            WeaponGrant { level: 21, ..aquila() },
        ];

        for grant in grants {
            weapon(&mut harness, grant).unwrap();
        }

        let mut levels: Vec<_> = weapons(&mut harness)
            .iter()
            .map(|weapon| (weapon.level, weapon.promote_level))
            .collect();
        levels.sort_unstable();
        assert_eq!(levels, [(20, 0), (20, 1), (21, 1)]);
    }

    #[test]
    fn each_granted_weapon_is_its_own_at_the_asked_refinement() {
        let mut harness = Harness::spawned();
        let grant = WeaponGrant { count: 2, rank: 5, ..aquila() };

        let report = weapon(&mut harness, grant).unwrap();
        harness.settle();

        let [first, second] = report.obtained.as_slice() else {
            panic!("two weapons, not {:?}", report.obtained);
        };
        assert_ne!(first.guid, second.guid);
        assert_eq!((first.new, second.new), (true, false));
        assert!(
            weapons(&mut harness)
                .iter()
                .all(|weapon| weapon.refinement == 4)
        );
        let obtained = harness
            .events()
            .iter()
            .filter(|event| matches!(event, PlayerEventKind::ItemsObtained { .. }))
            .count();
        assert_eq!(obtained, 1);
    }

    #[test]
    fn a_weapon_the_game_could_not_make_is_refused() {
        use WeaponGrantError::{Ascension, Level, NotWeapon, Rank};

        let mut harness = Harness::spawned();
        let cases = [
            (WeaponGrant { item: ORE, ..aquila() }, NotWeapon(ORE)),
            (WeaponGrant { level: 0, ..aquila() }, Level(40)),
            (WeaponGrant { level: 41, ..aquila() }, Level(40)),
            (
                WeaponGrant { level: 19, ascension: Some(1), ..aquila() },
                Ascension { ascension: 1, level: 19 },
            ),
            (
                WeaponGrant { level: 21, ascension: Some(0), ..aquila() },
                Ascension { ascension: 0, level: 21 },
            ),
            (
                WeaponGrant { level: 40, ascension: Some(2), ..aquila() },
                Ascension { ascension: 2, level: 40 },
            ),
            (WeaponGrant { rank: 0, ..aquila() }, Rank(5)),
            (WeaponGrant { rank: 6, ..aquila() }, Rank(5)),
            (
                WeaponGrant { item: DULL_BLADE, rank: 2, ..aquila() },
                Rank(1),
            ),
        ];

        for (grant, error) in cases {
            assert_eq!(weapon(&mut harness, grant), Err(error), "{grant:?}");
        }
        assert!(weapons(&mut harness).is_empty());
    }

    #[test]
    fn weapons_past_the_bag_limit_are_refused_whole() {
        let mut harness = Harness::spawned();
        harness.world.insert_resource(BagLimits {
            weapons: Limit { soft: 1, hard: 2 },
            ..BagLimits::default()
        });

        let refused = weapon(&mut harness, WeaponGrant { count: 2, ..aquila() });

        let full = WeaponGrantError::Refused(Retcode::ITEM_EXCEED_LIMIT);
        assert_eq!(refused, Err(full));
        assert!(weapons(&mut harness).is_empty());
    }

    #[test]
    fn an_artifact_keeps_the_asked_stats_in_roll_order() {
        let mut harness = Harness::spawned();
        let grant = ArtifactGrant { level: 3, ..relic() };

        artifact(&mut harness, grant).unwrap();

        let wanted = Reliquary {
            item_id: RELIC,
            level: 4,
            exp: 0,
            main_prop: HP_PERCENT,
            append_props: vec![SUB_ATTACK, SUB_HP],
        };
        assert_eq!(relics(&mut harness), [wanted]);
    }

    #[test]
    fn an_artifact_the_game_could_not_roll_is_refused_before_it_takes_a_guid() {
        let mut harness = Harness::spawned();
        let refused = [
            ArtifactGrant { item: ORE, ..relic() },
            ArtifactGrant { level: 21, ..relic() },
            ArtifactGrant { level: u32::MAX, ..relic() },
            ArtifactGrant { main_stat: 1, ..relic() },
            ArtifactGrant { main_stat: OTHER_DEPOT_HP, ..relic() },
            // +4 has rolled a third sub stat.
            ArtifactGrant { level: 4, ..relic() },
            ArtifactGrant { sub_stats: vec![SUB_HP], ..relic() },
            ArtifactGrant { sub_stats: vec![SUB_HP, SUB_HP], ..relic() },
            // The main stat never comes up as a sub stat.
            ArtifactGrant { sub_stats: vec![SUB_HP, SUB_HP_PERCENT], ..relic() },
            ArtifactGrant { sub_stats: vec![SUB_HP, 1], ..relic() },
        ];

        for grant in refused {
            let shown = format!("{grant:?}");
            assert!(artifact(&mut harness, grant).is_err(), "{shown}");
        }

        assert!(relics(&mut harness).is_empty());
        let report = weapon(&mut harness, aquila()).unwrap();
        assert_eq!(report.obtained[0].guid, Some(Guid::new(UID, 1)));
    }

    #[test]
    fn the_wiki_s_exact_grants_pass_on_a_real_pack() {
        let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
            return;
        };

        let config = ResourcesConfig { path: pack.into() };
        let data = ResourcePack::load(&config, &Area::ALL).unwrap();
        let mut harness = Harness::restored_on(data, &SaveEnvelope::default(), NOW, true);
        let before = relics(&mut harness).len();
        let polar_star = WeaponGrant {
            item: ItemId(15507),
            level: 90,
            rank: 5,
            ..aquila()
        };
        let triumphus = ArtifactGrant {
            item: ItemId(75534),
            level: 20,
            main_stat: 13007,
            sub_stats: vec![
                501_224, 501_064, 501_244, 501_234, 501_224, 501_224, 501_224, 501_224, 501_224,
            ],
        };

        let report = weapon(&mut harness, polar_star).unwrap();
        assert_eq!(report.obtained.len(), 1);
        let ninety_one = weapon(&mut harness, WeaponGrant { level: 91, ..polar_star });
        assert_eq!(ninety_one, Err(WeaponGrantError::Level(90)));
        artifact(&mut harness, triumphus).unwrap();
        assert_eq!(relics(&mut harness).len(), before + 1);
    }

    #[test]
    fn an_artifact_past_the_bag_limit_is_refused() {
        let mut harness = Harness::spawned();
        harness.world.insert_resource(BagLimits {
            relics: Limit { soft: 1, hard: 2 },
            ..BagLimits::default()
        });
        artifact(&mut harness, relic()).unwrap();

        let refused = artifact(&mut harness, relic());

        assert!(matches!(refused, Err(ArtifactGrantError::Refused(_))));
        assert_eq!(relics(&mut harness).len(), 1);
    }
}
