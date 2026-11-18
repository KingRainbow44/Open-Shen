use std::collections::BTreeSet;

use crate::ids::SceneTagId;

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
