//! Admin grants of a weapon at a chosen level, ascension and refinement.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::Retcode;
use open_shen_resources::ResourcePack;
use open_shen_types::{ItemCount, ItemId};

use super::ActionReason;
use super::equipment::EquipInit;
use super::grant::{GrantReport, add_equipment, announce_obtained, check_grant};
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

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActionReasonType;
    use open_shen_resources::{Area, ResourcesConfig};

    use super::*;
    use crate::basic::testing::{AQUILA_FAVONIA, DULL_BLADE, Harness, NOW, ORE};
    use crate::event::PlayerEventKind;
    use crate::item::{BagLimits, Limit, Weapon};

    const REASON: ActionReasonType = ActionReasonType::GM;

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
    fn the_wiki_s_exact_grants_pass_on_a_real_pack() {
        let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
            return;
        };

        let config = ResourcesConfig { path: pack.into() };
        let data = ResourcePack::load(&config, &Area::ALL).unwrap();
        let mut harness = Harness::restored_on(data, &SaveEnvelope::default(), NOW, true);
        let polar_star = WeaponGrant {
            item: ItemId(15507),
            level: 90,
            rank: 5,
            ..aquila()
        };
        let report = weapon(&mut harness, polar_star).unwrap();
        assert_eq!(report.obtained.len(), 1);
        let ninety_one = weapon(&mut harness, WeaponGrant { level: 91, ..polar_star });
        assert_eq!(ninety_one, Err(WeaponGrantError::Level(90)));
    }
}
