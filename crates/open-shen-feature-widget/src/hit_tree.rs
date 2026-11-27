//! The quick hit tree widget: official `widgetQuickHitTree`'s checks and the trees it keeps.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::HitTreeInfo;
use open_shen_resources::TREE_TYPES;
use open_shen_types::{Retcode, Vec3};

use crate::kind;
use crate::slot::WidgetSlots;
use crate::state::WidgetState;

/// The hit tree row's `hitRadius`, `hitRadiusTolerance` and `hitNumLimit`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitTreeReach {
    pub radius: f32,
    pub tolerance: f32,
    pub limit: u32,
}

/// Official `widgetQuickHitTree` before the scene: the row, its quick-use slot, its reach, armed.
pub fn check_armed(world: &World, player: Entity) -> Result<HitTreeReach, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let row = kind::hit_tree(data.widget()).ok_or(Retcode::FAIL)?;
    let slotted = world
        .get::<WidgetSlots>(player)
        .and_then(|slots| slots.quick_use);
    if slotted != Some(row.material) {
        return Err(Retcode::FAIL);
    }

    let reach = HitTreeReach {
        radius: row.hit_radius,
        tolerance: row.hit_radius_tolerance,
        limit: row.hit_num_limit,
    };
    if reach.radius <= 0.0 || reach.limit == 0 {
        return Err(Retcode::FAIL);
    }
    let state = world.get::<WidgetState>(player);
    if !state.is_some_and(|state| state.hit_tree_armed) {
        return Err(Retcode::FAIL);
    }

    Ok(reach)
}

/// Official clears the flag once the scene, the tree count and the avatar passed.
pub fn disarm(world: &mut World, player: Entity) {
    if let Some(mut state) = world.get_mut::<WidgetState>(player) {
        state.hit_tree_armed = false;
    }
}

/// Each known tree type's trees within reach of `avatar`, farthest first, as official sorts them.
pub fn pick_trees(
    reach: &HitTreeReach,
    avatar: Vec3,
    trees: &[HitTreeInfo],
) -> BTreeMap<u32, Vec<Vec3>> {
    let mut near: Vec<(f32, &HitTreeInfo)> = Vec::new();
    for tree in trees {
        let known = tree.tree_type != 0 && tree.tree_type as usize <= TREE_TYPES.len();
        let distance = avatar.distance(position(tree));
        if known && distance <= reach.radius + reach.tolerance {
            near.push((distance, tree));
        }
    }
    near.sort_by(|left, right| right.0.total_cmp(&left.0));

    let mut by_type: BTreeMap<u32, Vec<Vec3>> = BTreeMap::new();
    for (_, tree) in near {
        by_type
            .entry(tree.tree_type)
            .or_default()
            .push(position(tree));
    }

    by_type
}

fn position(tree: &HitTreeInfo) -> Vec3 {
    tree.tree_pos.as_ref().map_or(Vec3::ZERO, from_vector)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{QuickUseWidgetReq, WidgetCoolDownNotify};
    use open_shen_types::{PermissionSet, SceneId};

    use super::*;
    use crate::testing::*;
    use crate::use_plan::{UseContext, apply_use, check_quick_use};

    const REACH: HitTreeReach = HitTreeReach {
        radius: 8.0,
        tolerance: 0.5,
        limit: 20,
    };

    fn quick_use(harness: &mut Harness) {
        let permissions = PermissionSet::empty();
        let cx = UseContext {
            scene: SceneId(3),
            avatar_pos: Vec3::ZERO,
            avatar_rot: Vec3::ZERO,
            in_own_world: true,
            permissions: &permissions,
        };
        let req = QuickUseWidgetReq::default();
        let plan = check_quick_use(&harness.world, harness.player, &req, &cx).unwrap();
        apply_use(&mut harness.world, harness.player, plan);
        harness.settle();
    }

    fn tree(x: f32, tree_type: u32) -> HitTreeInfo {
        HitTreeInfo {
            tree_pos: Some(to_vector(Vec3::new(x, 0.0, 0.0))),
            tree_type,
            ..HitTreeInfo::default()
        }
    }

    #[test]
    fn a_quick_use_arms_one_tree_request_and_starts_the_group() {
        let mut harness = Harness::new();
        harness.give(HIT_TREE, 1);
        harness.slot(HIT_TREE);
        let unarmed = check_armed(&harness.world, harness.player);

        quick_use(&mut harness);

        assert_eq!(unarmed, Err(Retcode::FAIL));
        assert_eq!(check_armed(&harness.world, harness.player), Ok(REACH));
        assert_eq!(harness.sent_of::<WidgetCoolDownNotify>().len(), 1);
        disarm(&mut harness.world, harness.player);
        let disarmed = check_armed(&harness.world, harness.player);
        assert_eq!(disarmed, Err(Retcode::FAIL));
    }

    #[test]
    fn an_armed_hit_tree_out_of_quick_use_is_refused() {
        let mut harness = Harness::new();
        harness.give(HIT_TREE, 1);
        harness.slot(HIT_TREE);
        quick_use(&mut harness);

        harness.slot(TRIGGER);

        let checked = check_armed(&harness.world, harness.player);
        assert_eq!(checked, Err(Retcode::FAIL));
    }

    #[test]
    fn known_tree_types_in_reach_are_kept_by_type_farthest_first() {
        let unknown = TREE_TYPES.len() as u32 + 1;
        let trees = [
            tree(2.0, 3),
            tree(8.5, 3),
            tree(8.6, 3),
            tree(5.0, 1),
            tree(1.0, 0),
            tree(1.0, unknown),
            tree(6.0, 3),
        ];

        let picked = pick_trees(&REACH, Vec3::ZERO, &trees);

        let xs = |spots: &Vec<Vec3>| spots.iter().map(|pos| pos.x).collect::<Vec<_>>();
        let picked: Vec<(u32, Vec<f32>)> = picked
            .iter()
            .map(|(tree_type, spots)| (*tree_type, xs(spots)))
            .collect();
        assert_eq!(picked, [(1, vec![5.0]), (3, vec![8.5, 6.0, 2.0])]);
    }
}
