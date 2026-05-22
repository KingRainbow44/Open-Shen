//! The fishing record and catch talents, official `PlayerFishingComp`; the catch is the pool's.

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::{self, AvatarDepots, ProudSkillId};
use open_shen_proto::game::PlayerFishingDataNotify;
use open_shen_resources::ProudSkillRow;
use open_shen_types::{ItemCount, ItemId};
use tracing::warn;

use crate::{CityId, send_to};

const EXTRA_OUTPUT: &str = "PROUD_EFFECT_FISHING_EXTRA_OUTPUT";

/// Official `LifeEffectFishingExtraOutput`, from params city ids, chance per 10000, count.
struct ExtraOutput {
    cities: Vec<u32>,
    chance_per_10000: u32,
    count: u32,
}

/// The rod the client preselects next time.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FishingRecord {
    pub last_rod: ItemId,
}

/// Official `setLastFishRod`, called by the seam's `FishCastRodReq`; notifies only on a change.
pub fn set_last_rod(world: &mut World, player: Entity, rod: ItemId) {
    let mut entity = world.entity_mut(player);
    let mut record = entity.entry::<FishingRecord>().or_default().into_mut();
    if record.last_rod == rod {
        return;
    }
    record.last_rod = rod;

    notify_all(world, player);
}

/// Official `notifyAllData`.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let record = world
        .get::<FishingRecord>(player)
        .copied()
        .unwrap_or_default();
    let notify = PlayerFishingDataNotify {
        last_fish_rod_id: record.last_rod.0,
        ..PlayerFishingDataNotify::default()
    };
    send_to(world, player, notify);
}

/// Official `modifyRewardItemByTalent`; `pool_city` is the pool row's `cityId`, 0 for none.
pub fn modify_reward_by_talent(
    world: &mut World,
    player: Entity,
    pool_city: CityId,
    rewards: &mut [ItemCount],
) -> Vec<ItemCount> {
    if pool_city.0 == 0 {
        return Vec::new();
    }
    let Some(extra) = best_extra_count(world, player, pool_city) else {
        return Vec::new();
    };

    let mut talent = Vec::new();
    for line in rewards.iter_mut() {
        line.count = line.count.saturating_add(extra);
        talent.push(ItemCount {
            item: line.item,
            count: extra,
        });
    }

    talent
}

/// Every matching talent of every formal avatar rolls; the largest count that hits wins.
fn best_extra_count(world: &mut World, player: Entity, city: CityId) -> Option<u32> {
    let data = world.resource::<GameData>().0.clone();
    let rows = &data.avatar().proud_skills;
    let mut best: Option<u32> = None;
    for skill in proud_skills(world, player) {
        let Some(extra) = rows.get(skill.0).and_then(extra_output) else {
            continue;
        };
        if !extra.cities.contains(&city.0) {
            continue;
        }
        let rng = world.resource_mut::<WorldRng>().into_inner();
        if rng.chance(extra.chance_per_10000, 10_000)
            && best.is_none_or(|count| extra.count > count)
        {
            best = Some(extra.count);
        }
    }

    best
}

/// Official `getProudSkills` of each formal avatar, in avatar id order.
fn proud_skills(world: &World, player: Entity) -> Vec<ProudSkillId> {
    let mut skills = Vec::new();
    for avatar_id in avatar::ids(world, player) {
        let state = avatar::by_id(world, player, avatar_id)
            .and_then(|avatar| world.get::<AvatarDepots>(avatar))
            .and_then(AvatarDepots::current_state);
        if let Some(state) = state {
            skills.extend(state.inherent_proud.iter().copied());
        }
    }

    skills
}

/// `None` for other effects; a malformed row logs and is skipped, as official load does.
fn extra_output(row: &ProudSkillRow) -> Option<ExtraOutput> {
    if row.life_effect_type != EXTRA_OUTPUT {
        return None;
    }
    let parsed = match &row.life_effect_params[..] {
        [cities, chance, count, ..] => parse_extra_output(cities, chance, count),
        _ => None,
    };
    if parsed.is_none() {
        warn!(
            "proud skill {} has malformed {EXTRA_OUTPUT} params {:?}; skipped",
            row.proud_skill_id, row.life_effect_params
        );
    }

    parsed
}

fn parse_extra_output(cities: &str, chance: &str, count: &str) -> Option<ExtraOutput> {
    let cities = cities
        .split(',')
        .map(|city| city.trim().parse().ok())
        .collect::<Option<Vec<u32>>>()?;

    Some(ExtraOutput {
        cities,
        chance_per_10000: chance.trim().parse().ok()?,
        count: count.trim().parse().ok()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    const ROD: ItemId = ItemId(150001);
    const FISH: ItemId = ItemId(9002);

    fn catch() -> Vec<ItemCount> {
        let line = |item, count| ItemCount { item, count };
        vec![line(FISH, 1), line(GEM, 2)]
    }

    fn notify(rod: ItemId) -> PlayerFishingDataNotify {
        PlayerFishingDataNotify {
            last_fish_rod_id: rod.0,
            ..PlayerFishingDataNotify::default()
        }
    }

    #[test]
    fn a_new_rod_is_kept_and_sent() {
        let mut harness = Harness::new();
        let player = harness.player;

        set_last_rod(&mut harness.world, player, ROD);

        let record = harness.world.get::<FishingRecord>(player).copied();
        assert_eq!(record.map(|record| record.last_rod), Some(ROD));
        assert_eq!(harness.sent_of::<PlayerFishingDataNotify>(), [notify(ROD)]);
    }

    #[test]
    fn the_same_rod_again_sends_nothing() {
        let mut harness = Harness::new();
        let player = harness.player;
        set_last_rod(&mut harness.world, player, ROD);
        harness.sent();

        set_last_rod(&mut harness.world, player, ROD);

        assert!(harness.sent_of::<PlayerFishingDataNotify>().is_empty());
    }

    #[test]
    fn the_data_notify_carries_rod_0_before_any_cast() {
        let mut harness = Harness::new();
        let player = harness.player;

        notify_all(&mut harness.world, player);

        assert_eq!(
            harness.sent_of::<PlayerFishingDataNotify>(),
            [notify(ItemId(0))]
        );
    }

    #[test]
    fn a_talent_for_the_pool_city_adds_its_count_to_every_line() {
        let mut harness = Harness::new();
        harness.obtain_fisher(&[FISH_TALENT]);
        let mut rewards = catch();

        let talent = modify_reward_by_talent(
            &mut harness.world,
            harness.player,
            CityId(CITY),
            &mut rewards,
        );

        let counts: Vec<u32> = rewards.iter().map(|line| line.count).collect();
        assert_eq!(counts, [2, 3]);
        let expected = [FISH, GEM].map(|item| ItemCount { item, count: 1 });
        assert_eq!(talent, expected);
    }

    #[test]
    fn the_largest_rolled_count_wins_and_only_in_its_cities() {
        let mut harness = Harness::new();
        harness.obtain_fisher(&[FISH_TALENT, FISH_TALENT_TWO, FISH_TALENT_NEVER]);
        let player = harness.player;
        let mut in_city = catch();
        let mut elsewhere = catch();
        let mut no_city = catch();

        let talent =
            modify_reward_by_talent(&mut harness.world, player, CityId(CITY), &mut in_city);
        let other = CityId(CITY + 1);
        let none = modify_reward_by_talent(&mut harness.world, player, other, &mut elsewhere);
        let zero = modify_reward_by_talent(&mut harness.world, player, CityId(0), &mut no_city);

        assert_eq!(talent.iter().map(|line| line.count).max(), Some(2));
        assert_eq!(in_city[0].count, 3);
        assert!(none.is_empty() && zero.is_empty());
        assert_eq!((elsewhere, no_city), (catch(), catch()));
    }
}
