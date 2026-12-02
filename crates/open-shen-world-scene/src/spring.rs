//! Official `PlayerWorldScene`'s spring: the pool the Statues of The Seven heal from.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_resources::ConstValues;
use open_shen_types::SceneId;

use crate::world::{owned_world, owned_world_mut};

const RECOVER_TIME: &str = "CONST_VALUE_SPRING_RECOVER_TIME";
const RECOVER_PARAM: &str = "CONST_VALUE_SPRING_RECOVER_PARAM";
const AUTO_RECOVER_DELAY: &str = "CONST_VALUE_SPRING_AUTO_RECOVER_DELAY";

/// Official's float compare slack in `useSpring` and `changeCurHp`.
const EPSILON: f32 = 0.000_000_119_209_29;

/// The scene's pool; official `SceneBin.cur_spring_volume` and `last_spring_recover_time_ms`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpringPool {
    pub cur: f32,
    /// 0 until the scene first runs, official `PlayerWorldScene::init`.
    pub last_recover_ms: u64,
}

/// The spring consts; slots read in the order official's config check lists them.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct SpringRules {
    pub full_recover: Duration,
    pub recover_interval: Duration,
    pub hp_per_volume: f32,
    /// A manual use's heal, in percent of max HP.
    pub recover_hp_percent: f32,
    pub auto_recover_delay: Duration,
}

impl Default for SpringRules {
    fn default() -> Self {
        Self {
            full_recover: Duration::from_secs(1500),
            recover_interval: Duration::from_secs(15),
            hp_per_volume: 1.0,
            recover_hp_percent: 10.0,
            auto_recover_delay: Duration::from_secs(2),
        }
    }
}

impl SpringRules {
    /// `None` when a row is missing; the defaults are the 7.2 values.
    pub fn from_consts(consts: &ConstValues) -> Option<Self> {
        let number = |name: &str, slot: usize| consts.get(name)?.get(slot)?.parse::<f32>().ok();
        let seconds = |name: &str, slot: usize| number(name, slot).map(Duration::from_secs_f32);
        Some(Self {
            full_recover: seconds(RECOVER_TIME, 0)?,
            recover_interval: seconds(RECOVER_TIME, 1)?,
            hp_per_volume: number(RECOVER_PARAM, 0)?,
            recover_hp_percent: number(RECOVER_PARAM, 1)?,
            auto_recover_delay: seconds(AUTO_RECOVER_DELAY, 0)?,
        })
    }
}

/// How `useSpring` is asked: a statue's request, or the auto use up to the owner's percent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpringUse {
    Manual,
    Auto { percent: u32 },
}

/// What one `useSpring` takes from the pool and gives the avatar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringHeal {
    pub volume: f32,
    pub hp: f32,
}

/// Official `Avatar::useSpring`'s amounts; `None` heals nothing and leaves the pool alone.
pub fn spring_heal(
    pool: f32,
    cur_hp: f32,
    max_hp: f32,
    rules: &SpringRules,
    how: SpringUse,
) -> Option<SpringHeal> {
    if pool <= 0.0 {
        return None;
    }

    let wanted = match how {
        SpringUse::Auto { percent } => {
            let target = percent as f32 * max_hp;
            if cur_hp * 100.0 >= target {
                return None;
            }
            target / 100.0 - cur_hp
        }
        SpringUse::Manual => max_hp * rules.recover_hp_percent / 100.0,
    };
    let hp = wanted.min(max_hp - cur_hp);
    if hp < EPSILON || rules.hp_per_volume < EPSILON {
        return None;
    }

    let volume = (hp / rules.hp_per_volume).min(pool);
    Some(SpringHeal {
        volume,
        hp: volume * rules.hp_per_volume + EPSILON,
    })
}

/// Official `changeCurSpringVolume`: kept within 0 and `max`; false for a zero delta.
pub fn change_pool(pool: &mut SpringPool, delta: f32, max: f32) -> bool {
    if delta == 0.0 {
        return false;
    }

    pool.cur = (pool.cur + delta).max(0.0).min(max);
    true
}

/// Official `PlayerWorldScene::onTimer`'s refill, whole intervals only; true when `cur` moved.
pub fn recover(pool: &mut SpringPool, max: f32, now_ms: u64, rules: &SpringRules) -> bool {
    let interval = rules.recover_interval.as_millis() as u64;
    if interval == 0 || now_ms < pool.last_recover_ms + interval {
        return false;
    }
    if max <= 0.0 || pool.cur >= max {
        pool.last_recover_ms = now_ms;
        return false;
    }
    let full = rules.full_recover.as_secs_f32();
    if full <= 0.0 {
        return false;
    }

    let step = max * rules.recover_interval.as_secs_f32() / full;
    let count = (now_ms - pool.last_recover_ms) / interval;
    pool.last_recover_ms += count * interval;

    change_pool(pool, count as f32 * step, max)
}

/// The pool of one of the owner's scenes; the default while the owner is away.
pub fn spring_pool(world: &World, scene: SceneId) -> SpringPool {
    owned_world(world)
        .and_then(|owned| owned.scenes.get(&scene))
        .map_or_else(SpringPool::default, |owned| owned.spring)
}

/// Runs `edit` on the scene's saved pool; false while the owner is away.
pub fn edit_spring_pool(
    world: &mut World,
    scene: SceneId,
    edit: impl FnOnce(&mut SpringPool) -> bool,
) -> bool {
    let Some(mut owned) = owned_world_mut(world) else {
        return false;
    };
    let pool = &mut owned
        .bypass_change_detection()
        .scenes
        .entry(scene)
        .or_default()
        .spring;
    let before = *pool;

    let moved = edit(pool);
    if *pool != before {
        owned.set_changed();
    }

    moved
}

#[cfg(test)]
mod tests {
    use open_shen_resources::ConstValueRow;

    use super::*;
    use crate::plugin::BIG_WORLD_MAIN_SCENE;
    use crate::testing;
    use crate::world::OwnedWorld;

    fn rules() -> SpringRules {
        SpringRules::default()
    }

    #[test]
    fn the_pool_is_kept_in_the_owners_saved_world() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();

        let moved = edit_spring_pool(&mut harness.world, BIG_WORLD_MAIN_SCENE, |pool| {
            change_pool(pool, 100.0, 500.0)
        });

        assert!(moved);
        assert_eq!(spring_pool(&harness.world, BIG_WORLD_MAIN_SCENE).cur, 100.0);
        let owned = harness.world.get::<OwnedWorld>(owner).unwrap();
        assert_eq!(owned.scenes[&BIG_WORLD_MAIN_SCENE].spring.cur, 100.0);
    }

    #[test]
    fn only_a_moved_pool_or_clock_marks_the_save_changed() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let saved_at = |harness: &testing::Harness| {
            let owned = harness.world.entity(owner).get_ref::<OwnedWorld>().unwrap();
            owned.last_changed()
        };
        harness.world.increment_change_tick();
        let before = saved_at(&harness);

        let zero = edit_spring_pool(&mut harness.world, BIG_WORLD_MAIN_SCENE, |pool| {
            change_pool(pool, 0.0, 500.0)
        });
        let untouched = saved_at(&harness);
        edit_spring_pool(&mut harness.world, BIG_WORLD_MAIN_SCENE, |pool| {
            pool.last_recover_ms = 15_000;
            false
        });

        assert!(!zero);
        assert_eq!(untouched, before);
        assert_ne!(saved_at(&harness), before);
    }

    #[test]
    fn spring_rules_read_the_7_2_consts() {
        let row = |name: &str, values: &[&str]| ConstValueRow {
            name: name.to_owned(),
            value: values.iter().map(|value| (*value).to_owned()).collect(),
        };
        let rows = vec![
            row(RECOVER_TIME, &["1500", "15"]),
            row(RECOVER_PARAM, &["1", "10", "0.3", "0.1"]),
            row(AUTO_RECOVER_DELAY, &["2"]),
        ];
        let consts = ConstValues::from_rows("consts", rows).unwrap();

        assert_eq!(SpringRules::from_consts(&consts), Some(rules()));
        let empty = ConstValues::from_rows("consts", Vec::new()).unwrap();
        assert_eq!(SpringRules::from_consts(&empty), None);
    }

    #[test]
    fn an_auto_use_heals_up_to_the_percent_and_pays_one_volume_per_hp() {
        let heal = spring_heal(
            5000.0,
            200.0,
            1000.0,
            &rules(),
            SpringUse::Auto { percent: 50 },
        );

        let heal = heal.unwrap();
        assert!((heal.volume - 300.0).abs() < 0.001);
        assert!((heal.hp - 300.0).abs() < 0.001);
    }

    #[test]
    fn an_auto_use_at_or_above_the_percent_heals_nothing() {
        let auto = SpringUse::Auto { percent: 50 };

        assert_eq!(spring_heal(5000.0, 500.0, 1000.0, &rules(), auto), None);
        assert_eq!(spring_heal(5000.0, 900.0, 1000.0, &rules(), auto), None);
    }

    #[test]
    fn a_manual_use_heals_its_percent_of_max_hp_capped_at_the_missing_hp() {
        let heal = |cur| spring_heal(5000.0, cur, 1000.0, &rules(), SpringUse::Manual);

        assert!((heal(500.0).unwrap().volume - 100.0).abs() < 0.001);
        assert!((heal(950.0).unwrap().volume - 50.0).abs() < 0.001);
        assert_eq!(heal(1000.0), None);
    }

    #[test]
    fn a_low_pool_pays_what_it_holds_and_an_empty_one_nothing() {
        let auto = SpringUse::Auto { percent: 100 };

        let heal = spring_heal(40.0, 200.0, 1000.0, &rules(), auto).unwrap();
        assert!((heal.volume - 40.0).abs() < 0.001);
        assert!((heal.hp - 40.0).abs() < 0.001);
        assert_eq!(spring_heal(0.0, 200.0, 1000.0, &rules(), auto), None);
    }

    #[test]
    fn the_pool_stays_within_zero_and_its_max() {
        let mut pool = SpringPool {
            cur: 100.0,
            last_recover_ms: 0,
        };

        assert!(change_pool(&mut pool, 900.0, 500.0));
        assert_eq!(pool.cur, 500.0);
        assert!(change_pool(&mut pool, -800.0, 500.0));
        assert_eq!(pool.cur, 0.0);
        assert!(!change_pool(&mut pool, 0.0, 500.0));
    }

    #[test]
    fn the_pool_refills_whole_intervals_at_its_max_over_the_full_time() {
        let mut pool = SpringPool {
            cur: 0.0,
            last_recover_ms: 1_000,
        };

        assert!(!recover(&mut pool, 1500.0, 15_999, &rules()));
        assert!(recover(&mut pool, 1500.0, 40_000, &rules()));
        assert!((pool.cur - 30.0).abs() < 0.001);
        assert_eq!(pool.last_recover_ms, 31_000);
    }

    #[test]
    fn a_full_or_empty_capped_pool_only_moves_its_clock() {
        let mut full = SpringPool {
            cur: 1500.0,
            last_recover_ms: 0,
        };
        let mut none = SpringPool::default();

        assert!(!recover(&mut full, 1500.0, 20_000, &rules()));
        assert_eq!(full.last_recover_ms, 20_000);
        assert!(!recover(&mut none, 0.0, 20_000, &rules()));
        assert_eq!(none.last_recover_ms, 20_000);
    }
}
