//! How soon an open-world boss is back, whose blossom costs its fixed original resin.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_lua::GroupScript;
use open_shen_resources::ConstValues;
use open_shen_types::UnixMillis;

use crate::group::Group;
use crate::records::GroupRecords;

/// The resin of a world boss's blossom, then a co-op blossom's seconds after its first claim.
const COUNT_DOWN: &str = "CONST_VALUE_MP_BOSS_CHEST_COUNT_DOWN_PARAM";
const RESIN_SLOT: usize = 0;
const COOP_LIFE_SLOT: usize = 1;

/// `[game.world.boss]`: the delays the client's tables don't hold.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldBossConfig {
    /// From the end of its blossom, on the spot.
    pub respawn_after: Duration,
    /// From its boss's death or its blossom's end, for a group that loads again.
    pub reload_after: Duration,
}

impl Default for WorldBossConfig {
    /// The 4.8 patch notes give the reload 10 s. The wiki measured roughly 5 s on the spot.
    fn default() -> Self {
        Self {
            respawn_after: Duration::from_secs(5),
            reload_after: Duration::from_secs(10),
        }
    }
}

/// Which groups hold a world boss.
///
/// A pack without the const row has none, so each group keeps its own refresh policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldBossRules {
    resin: u32,
    pub coop_life: Duration,
}

impl WorldBossRules {
    pub fn from_consts(consts: &ConstValues) -> Option<Self> {
        let coop_life = consts.u32_at(COUNT_DOWN, COOP_LIFE_SLOT)?;

        Some(Self {
            resin: consts.u32_at(COUNT_DOWN, RESIN_SLOT)?,
            coop_life: Duration::from_secs(coop_life.into()),
        })
    }

    pub fn covers_resin(&self, resin: u32) -> bool {
        self.resin == resin
    }

    pub fn covers(&self, script: &GroupScript) -> bool {
        script
            .gadgets
            .iter()
            .filter_map(|gadget| gadget.boss_chest)
            .any(|chest| self.covers_resin(chest.resin))
    }
}

/// Counts the reload interval of a world boss's group from `at`, which may be yet to come.
pub fn count_reload_from(world: &mut World, group: Entity, at: UnixMillis) {
    let is_world_boss = world
        .get::<Group>(group)
        .is_some_and(|held| reload_interval(world, &held.script).is_some());
    if !is_world_boss {
        return;
    }

    if let Some(mut records) = world.get_mut::<GroupRecords>(group) {
        records.last_refresh = at;
    }
}

/// The reload interval of a world boss's group. `None` for any other group.
pub fn reload_interval(world: &World, script: &GroupScript) -> Option<Duration> {
    let data = &world.resource::<GameData>().0;
    let rules = WorldBossRules::from_consts(&data.item().const_values)?;
    let config = world
        .get_resource::<WorldBossConfig>()
        .copied()
        .unwrap_or_default();

    rules.covers(script).then_some(config.reload_after)
}
