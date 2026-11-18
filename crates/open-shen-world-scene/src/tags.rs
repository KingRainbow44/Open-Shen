use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_types::SceneId;

use crate::ids::SceneTagId;
use crate::world::owned_world;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagOp {
    Add,
    Remove,
    Reload,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneTagOp {
    pub tag: SceneTagId,
    pub op: TagOp,
}

/// `isDefaultValid` rows with the owner's ops applied, ascending; official ignores `cond` here.
pub fn active_scene_tags(world: &World, scene_id: SceneId) -> Vec<SceneTagId> {
    let data = &world.resource::<GameData>().0;
    let defaults: Vec<SceneTagId> = data
        .scene()
        .scene_tags
        .iter()
        .filter(|row| row.scene_id == scene_id && row.is_default_valid)
        .map(|row| SceneTagId(row.id))
        .collect();
    let ops = owned_world(world)
        .and_then(|owned| owned.scenes.get(&scene_id))
        .map_or(&[][..], |scene| &scene.tag_ops[..]);
    apply_tag_ops(&defaults, ops)
}

/// Pure: `defaults` with `ops` applied in order, ascending.
pub fn apply_tag_ops(defaults: &[SceneTagId], ops: &[SceneTagOp]) -> Vec<SceneTagId> {
    let mut active: BTreeSet<SceneTagId> = defaults.iter().copied().collect();
    for op in ops {
        match op.op {
            TagOp::Add => {
                active.insert(op.tag);
            }
            TagOp::Remove => {
                active.remove(&op.tag);
            }
            TagOp::Reload if defaults.contains(&op.tag) => {
                active.insert(op.tag);
            }
            TagOp::Reload => {
                active.remove(&op.tag);
            }
        }
    }
    active.into_iter().collect()
}

/// Keeps one op per tag; `Reload` only drops the earlier one, so the default applies again.
pub fn record_tag_op(ops: &mut Vec<SceneTagOp>, op: SceneTagOp) {
    ops.retain(|earlier| earlier.tag != op.tag);
    if op.op != TagOp::Reload {
        ops.push(op);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    fn op(tag: u32, op: TagOp) -> SceneTagOp {
        SceneTagOp {
            tag: SceneTagId(tag),
            op,
        }
    }

    #[test]
    fn apply_tag_ops_applies_ops_in_order_over_defaults() {
        let defaults = [SceneTagId(7), SceneTagId(3)];
        let ops = [
            op(5, TagOp::Add),
            op(3, TagOp::Remove),
            op(9, TagOp::Add),
            op(9, TagOp::Remove),
        ];
        assert_eq!(
            apply_tag_ops(&defaults, &ops),
            [SceneTagId(5), SceneTagId(7)]
        );
    }

    #[test]
    fn active_scene_tags_are_every_default_with_the_owner_ops() {
        let mut harness = crate::testing::harness();
        harness.entered_owner();
        assert_eq!(
            active_scene_tags(&harness.world, SceneId(3)),
            [testing::DEFAULT_TAG, testing::COND_TAG]
        );

        let mut owned = crate::world::owned_world_mut(&mut harness.world).unwrap();
        let scene = owned.scenes.entry(SceneId(3)).or_default();
        scene.tag_ops.push(op(testing::OPTIONAL_TAG.0, TagOp::Add));
        scene
            .tag_ops
            .push(op(testing::DEFAULT_TAG.0, TagOp::Remove));

        assert_eq!(
            active_scene_tags(&harness.world, SceneId(3)),
            [testing::COND_TAG, testing::OPTIONAL_TAG]
        );
    }

    #[test]
    fn a_reload_op_restores_the_default() {
        let defaults = [SceneTagId(3)];
        let mut ops = Vec::new();
        record_tag_op(&mut ops, op(3, TagOp::Remove));
        record_tag_op(&mut ops, op(4, TagOp::Add));
        assert_eq!(apply_tag_ops(&defaults, &ops), [SceneTagId(4)]);

        record_tag_op(&mut ops, op(3, TagOp::Reload));
        assert_eq!(ops, [op(4, TagOp::Add)]);
        assert_eq!(
            apply_tag_ops(&defaults, &ops),
            [SceneTagId(3), SceneTagId(4)]
        );
        record_tag_op(&mut ops, op(4, TagOp::Remove));
        assert_eq!(ops, [op(4, TagOp::Remove)]);
    }
}
