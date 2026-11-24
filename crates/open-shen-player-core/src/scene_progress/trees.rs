//! Open-world tree hitting, official `PlayerSceneComp::hitTree`: which hits drop wood.

use std::collections::BTreeSet;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_types::{UnixMillis, Vec3};

const DROP_PARAM: &str = "CONST_VALUE_HIT_TREE_DROP_PARAM";
const DROP_PROB: &str = "CONST_VALUE_HIT_TREE_DROP_PROB";

/// Runtime only, as official keeps `hit_tree_pos_vec_` and `last_hit_tree_drop_ms_` unsaved.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct HitTrees {
    pub last_drop: UnixMillis,
    pub trees: Vec<HitTree>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitTree {
    pub pos: Vec3,
    pub tree_type: u32,
    pub last_hit: UnixMillis,
    pub drops: u32,
}

/// Saved: official `obtained_wood_type_set_`, the tree types that ever dropped wood.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct ObtainedWoodTypes(pub BTreeSet<u32>);

/// `CONST_VALUE_HIT_TREE_DROP_PARAM` slots 0 and 1, and `CONST_VALUE_HIT_TREE_DROP_PROB`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HitTreeRules {
    /// How many trees are remembered before the least recently hit one is forgotten.
    pub capacity: usize,
    pub cooldown: Duration,
    /// Percent chance by the tree's drops so far; the last one holds after.
    pub chances: Vec<u32>,
}

impl HitTreeRules {
    /// `None` without both const rows, as official logs and stops.
    pub fn of(world: &World) -> Option<Self> {
        let data = world.resource::<GameData>().0.clone();
        let consts = &data.item().const_values;
        let capacity = consts.u32_at(DROP_PARAM, 0)?;
        let cooldown_ms = consts.u32_at(DROP_PARAM, 1)?;
        let chances: Vec<u32> = (0..)
            .map_while(|slot| consts.u32_at(DROP_PROB, slot))
            .collect();
        if chances.is_empty() {
            return None;
        }

        Some(Self {
            capacity: capacity as usize,
            cooldown: Duration::from_millis(cooldown_ms.into()),
            chances,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitOutcome {
    /// Inside the cooldown since the last drop, or a known spot hit as another tree type.
    Ignored,
    Missed,
    Dropped,
}

/// Official `hitTree` past the scene and type checks; `roll` is official's `rand(1, 100)`.
pub fn hit(
    trees: &mut HitTrees,
    rules: &HitTreeRules,
    tree_type: u32,
    pos: Vec3,
    now: UnixMillis,
    roll: u32,
) -> HitOutcome {
    let cooldown_ms = rules.cooldown.as_millis() as u64;
    if now < trees.last_drop || now.0 - trees.last_drop.0 < cooldown_ms {
        return HitOutcome::Ignored;
    }
    let Some(index) = slot(trees, rules, tree_type, pos) else {
        return HitOutcome::Ignored;
    };

    let tree = &mut trees.trees[index];
    tree.last_hit = now;
    let chance = rules.chances.get(tree.drops as usize);
    let chance = chance.or(rules.chances.last()).copied().unwrap_or(0);
    if roll > chance {
        return HitOutcome::Missed;
    }

    tree.drops += 1;
    trees.last_drop = now;
    HitOutcome::Dropped
}

/// The remembered tree at `pos`, else a new one, else the least recently hit one reset.
fn slot(trees: &mut HitTrees, rules: &HitTreeRules, tree_type: u32, pos: Vec3) -> Option<usize> {
    if let Some(index) = trees.trees.iter().position(|tree| same_spot(tree.pos, pos)) {
        return (trees.trees[index].tree_type == tree_type).then_some(index);
    }

    let fresh = HitTree {
        pos,
        tree_type,
        last_hit: UnixMillis(0),
        drops: 0,
    };
    if trees.trees.len() < rules.capacity {
        trees.trees.push(fresh);
        return Some(trees.trees.len() - 1);
    }
    let oldest = trees
        .trees
        .iter()
        .enumerate()
        .min_by_key(|(_, tree)| tree.last_hit)
        .map(|(index, _)| index)?;
    trees.trees[oldest] = fresh;
    Some(oldest)
}

/// Official `Vector3::operator==`: each axis within `f32::EPSILON`.
fn same_spot(left: Vec3, right: Vec3) -> bool {
    let near = |a: f32, b: f32| (a - b).abs() < f32::EPSILON;
    near(left.x, right.x) && near(left.y, right.y) && near(left.z, right.z)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BIRCH: u32 = 1;
    const MAPLE: u32 = 2;
    const NOW: UnixMillis = UnixMillis(1_000_000);

    fn rules() -> HitTreeRules {
        HitTreeRules {
            capacity: 2,
            cooldown: Duration::from_millis(500),
            chances: vec![100, 50, 0],
        }
    }

    fn at(x: f32) -> Vec3 {
        Vec3::new(x, 0.0, 0.0)
    }

    fn later(ms: u64) -> UnixMillis {
        UnixMillis(NOW.0 + ms)
    }

    #[test]
    fn a_new_tree_is_remembered_and_its_first_hit_drops() {
        let mut trees = HitTrees::default();

        let outcome = hit(&mut trees, &rules(), BIRCH, at(1.0), NOW, 100);

        assert_eq!(outcome, HitOutcome::Dropped);
        assert_eq!(trees.last_drop, NOW);
        let tree = HitTree {
            pos: at(1.0),
            tree_type: BIRCH,
            last_hit: NOW,
            drops: 1,
        };
        assert_eq!(trees.trees, [tree]);
    }

    #[test]
    fn a_hit_inside_the_cooldown_since_the_last_drop_is_ignored() {
        let mut trees = HitTrees::default();
        hit(&mut trees, &rules(), BIRCH, at(1.0), NOW, 1);
        let before = trees.clone();

        let outcome = hit(&mut trees, &rules(), MAPLE, at(2.0), later(499), 1);

        assert_eq!(outcome, HitOutcome::Ignored);
        assert_eq!(trees, before);
        let after = hit(&mut trees, &rules(), MAPLE, at(2.0), later(500), 1);
        assert_eq!(after, HitOutcome::Dropped);
    }

    #[test]
    fn the_chance_follows_the_trees_drops_and_holds_at_the_last() {
        let mut trees = HitTrees::default();
        let mut hit_at = |ms, roll| hit(&mut trees, &rules(), BIRCH, at(1.0), later(ms), roll);

        assert_eq!(hit_at(0, 100), HitOutcome::Dropped);
        assert_eq!(hit_at(1_000, 51), HitOutcome::Missed);
        assert_eq!(hit_at(2_000, 50), HitOutcome::Dropped);
        assert_eq!(hit_at(3_000, 1), HitOutcome::Missed);
        assert_eq!(hit_at(4_000, 1), HitOutcome::Missed);
        assert_eq!(trees.trees[0].drops, 2);
        assert_eq!(trees.trees[0].last_hit, later(4_000));
        assert_eq!(trees.last_drop, later(2_000));
    }

    #[test]
    fn a_known_spot_hit_as_another_type_is_ignored() {
        let mut trees = HitTrees::default();
        hit(&mut trees, &rules(), BIRCH, at(1.0), NOW, 100);
        let before = trees.clone();

        let outcome = hit(&mut trees, &rules(), MAPLE, at(1.0), later(1_000), 1);

        assert_eq!(outcome, HitOutcome::Ignored);
        assert_eq!(trees, before);
    }

    #[test]
    fn a_full_memory_forgets_the_least_recently_hit_tree() {
        let mut trees = HitTrees::default();
        hit(&mut trees, &rules(), BIRCH, at(1.0), NOW, 100);
        hit(&mut trees, &rules(), BIRCH, at(2.0), later(1_000), 100);
        hit(&mut trees, &rules(), BIRCH, at(1.0), later(2_000), 1);

        let outcome = hit(&mut trees, &rules(), MAPLE, at(3.0), later(3_000), 100);

        assert_eq!(outcome, HitOutcome::Dropped);
        let spots: Vec<(f32, u32, u32)> = trees
            .trees
            .iter()
            .map(|tree| (tree.pos.x, tree.tree_type, tree.drops))
            .collect();
        assert_eq!(spots, [(1.0, BIRCH, 2), (3.0, MAPLE, 1)]);
    }

    #[test]
    fn a_spot_matches_within_a_float_epsilon() {
        let mut trees = HitTrees::default();
        hit(&mut trees, &rules(), BIRCH, at(1.0), NOW, 100);

        hit(
            &mut trees,
            &rules(),
            BIRCH,
            at(1.0 + f32::EPSILON / 2.0),
            later(1_000),
            1,
        );

        assert_eq!(trees.trees.len(), 1);
        assert_eq!(trees.trees[0].last_hit, later(1_000));
    }
}
