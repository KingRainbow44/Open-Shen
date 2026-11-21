//! Cached facts from the home world, so currency and companions work with the owner outside it.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{FurnitureCurModuleArrangeCountNotify, Uint32Pair};
use open_shen_types::{AvatarId, ItemId, SceneId};

use crate::unlock::HomeModuleId;
use crate::{companion, resource, watchers};

/// Official `HomeSnapshotBin`, written only by the three calls below.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct HomeSnapshot {
    pub cur_module: Option<HomeModuleId>,
    /// Every realm's comfort; the jar reads the best, as official `getMaxModuleComfortValue`.
    pub comfort: BTreeMap<HomeModuleId, u32>,
    /// 0 until 052's first `HomeLevelChanged`; read through `level`.
    pub trust_level: u32,
    /// Companions placed anywhere in the current realm.
    pub deployed: Vec<AvatarId>,
    /// The current realm's suites that may hold a companion, by scene: suite id and guid.
    pub suites: BTreeMap<SceneId, Vec<(u32, u32)>>,
    /// The current realm's placed furniture by item, as official `furniture_arrange_count_list`.
    pub furniture_counts: BTreeMap<ItemId, u32>,
}

impl HomeSnapshot {
    pub fn of(world: &World, player: Entity) -> Self {
        world.get::<Self>(player).cloned().unwrap_or_default()
    }

    /// A home starts at trust rank 1.
    pub fn level(&self) -> u32 {
        self.trust_level.max(1)
    }

    pub fn max_comfort(&self) -> u32 {
        self.comfort.values().copied().max().unwrap_or(0)
    }

    /// Official `isFurnitureSuitShowInModule` over the snapshot.
    pub fn shows_suite(&self, suite: u32) -> bool {
        self.suite_guid(suite).is_some()
    }

    /// Official `getSuiteGuidCanSummonAvatar`: the first placed copy of `suite`.
    pub fn suite_guid(&self, suite: u32) -> Option<u32> {
        let mut placed = self.suites.values().flatten();
        placed.find(|(id, _)| *id == suite).map(|&(_, guid)| guid)
    }
}

/// Plain values 032 copies out of 052's `HomeArrangementChanged`; 052's type is never named.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArrangementFacts {
    pub module: HomeModuleId,
    pub scene: SceneId,
    pub deployed: Vec<AvatarId>,
    /// Suite id and guid.
    pub suites: Vec<(u32, u32)>,
    /// Across every scene of the module.
    pub furniture_counts: BTreeMap<ItemId, u32>,
}

fn snapshot_mut(world: &mut World, player: Entity) -> Mut<'_, HomeSnapshot> {
    crate::part_mut(world, player)
}

/// Official `HomeAvatar::updateAvatarsInHome` on the saved layout; another realm drops the suites.
pub fn on_arrangement(world: &mut World, owner: Entity, facts: ArrangementFacts) {
    resource::refresh(world, owner);
    let mut snapshot = snapshot_mut(world, owner);
    if snapshot.cur_module != Some(facts.module) {
        snapshot.suites.clear();
    }
    snapshot.cur_module = Some(facts.module);
    snapshot.deployed = facts.deployed;
    snapshot.suites.insert(facts.scene, facts.suites);
    snapshot.furniture_counts = facts.furniture_counts;
    notify_arrange_counts(world, owner);
    companion::refresh_rewards(world, owner);
}

/// Official `sendFurnitureCurModuleArrangeCountNotify` from the snapshot.
pub(crate) fn notify_arrange_counts(world: &mut World, owner: Entity) {
    let counts = HomeSnapshot::of(world, owner).furniture_counts;
    let pairs = counts.into_iter().map(|(item, count)| Uint32Pair {
        key: item.0,
        value: count,
        ..Uint32Pair::default()
    });
    let notify = FurnitureCurModuleArrangeCountNotify {
        furniture_arrange_count_list: pairs.collect(),
        ..FurnitureCurModuleArrangeCountNotify::default()
    };
    crate::send_to(world, owner, notify);
}

/// Each module of 052's `HomeComfortChanged`, copied by 032.
pub fn on_comfort(world: &mut World, owner: Entity, modules: Vec<(HomeModuleId, u32)>) {
    resource::refresh(world, owner);
    snapshot_mut(world, owner).comfort.extend(modules);
    resource::refresh(world, owner);
    resource::notify(world, owner);
}

/// Official `HomeResource::onHomeLevelChange`, after accruing at the old caps.
pub fn on_level(world: &mut World, owner: Entity, level: u32) {
    resource::refresh(world, owner);
    let old = std::mem::replace(&mut snapshot_mut(world, owner).trust_level, level);
    resource::refresh(world, owner);
    resource::notify(world, owner);
    if level > old {
        watchers::level_reached(world, owner, level);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{FurnitureCurModuleArrangeCountNotify, HomeResourceNotify};

    use super::*;
    use crate::testing::*;

    fn facts(deployed: Vec<AvatarId>) -> ArrangementFacts {
        ArrangementFacts {
            module: HomeModuleId(FREE_MODULE),
            scene: SceneId(2001),
            deployed,
            suites: vec![(SUITE, SUITE_GUID)],
            furniture_counts: BTreeMap::from([(CHAIR, 2)]),
        }
    }

    #[test]
    fn arrangement_facts_replace_the_deployed_avatars() {
        let mut harness = Harness::new();

        on_arrangement(&mut harness.world, harness.player, facts(vec![COMPANION]));
        on_arrangement(&mut harness.world, harness.player, facts(vec![RETURNER]));

        let snapshot = HomeSnapshot::of(&harness.world, harness.player);
        assert_eq!(snapshot.deployed, [RETURNER]);
        assert!(snapshot.shows_suite(SUITE));
    }

    #[test]
    fn arrangement_facts_send_the_realms_furniture_counts() {
        let mut harness = Harness::new();

        on_arrangement(&mut harness.world, harness.player, facts(vec![]));

        let counts = HomeSnapshot::of(&harness.world, harness.player).furniture_counts;
        assert_eq!(counts, BTreeMap::from([(CHAIR, 2)]));
        let [notify] = harness
            .sent_of::<FurnitureCurModuleArrangeCountNotify>()
            .try_into()
            .unwrap();
        let pair = &notify.furniture_arrange_count_list[0];
        assert_eq!((pair.key, pair.value), (CHAIR.0, 2));
    }

    #[test]
    fn another_realm_drops_the_old_realms_suites() {
        let mut harness = Harness::new();
        on_arrangement(&mut harness.world, harness.player, facts(vec![]));

        let other = ArrangementFacts {
            module: HomeModuleId(OTHER_FREE_MODULE),
            suites: vec![],
            ..facts(vec![])
        };
        on_arrangement(&mut harness.world, harness.player, other);

        assert!(!HomeSnapshot::of(&harness.world, harness.player).shows_suite(SUITE));
    }

    #[test]
    fn a_comfort_change_accrues_at_the_old_rate_first() {
        let mut harness = Harness::new();
        harness.open(crate::OPEN_STATE);
        harness.advance_secs(2 * HOUR_SECS);

        let comfort = vec![(HomeModuleId(FREE_MODULE), 1000)];
        on_comfort(&mut harness.world, harness.player, comfort);
        harness.advance_secs(HOUR_SECS);
        resource::refresh(&mut harness.world, harness.player);

        let coin = resource::resources(&harness.world, harness.player).coin;
        assert_eq!(coin.stored, COIN_BASE + 2 * COIN_RATE[0] + COIN_RATE[1]);
    }

    #[test]
    fn the_rates_follow_the_most_comfortable_realm() {
        let mut harness = Harness::new();
        harness.open(crate::OPEN_STATE);
        on_arrangement(&mut harness.world, harness.player, facts(vec![]));
        let comfort = vec![
            (HomeModuleId(FREE_MODULE), 1000),
            (HomeModuleId(OTHER_FREE_MODULE), 0),
        ];
        on_comfort(&mut harness.world, harness.player, comfort);

        let other = ArrangementFacts {
            module: HomeModuleId(OTHER_FREE_MODULE),
            ..facts(vec![])
        };
        on_arrangement(&mut harness.world, harness.player, other);

        let (coin, _) = resource::terms(&harness.world, harness.player);
        assert_eq!(coin.rate, COIN_RATE[1]);
    }

    #[test]
    fn a_level_change_accrues_at_the_old_cap_first() {
        let mut harness = Harness::new();
        harness.open(crate::OPEN_STATE);
        harness.advance_secs(100 * HOUR_SECS);
        harness.sent();

        on_level(&mut harness.world, harness.player, 2);
        harness.advance_secs(HOUR_SECS);
        resource::refresh(&mut harness.world, harness.player);

        let coin = resource::resources(&harness.world, harness.player).coin;
        assert_eq!(coin.stored, COIN_CAP[0] + COIN_RATE[0]);
        let notifies = harness.sent_of::<HomeResourceNotify>();
        assert_eq!(
            notifies[0].home_coin.as_ref().unwrap().store_limit,
            COIN_CAP[1]
        );
    }
}
