//! Official `operatePlayerAbilityGroup`: a challenge row's team ability groups while it runs.

use open_shen_ecs::prelude::*;
use open_shen_types::Uid;
use open_shen_world_ability::{
    GroupTarget, attach_ability_groups, detach_ability_groups, with_group_source,
};

use crate::challenge::{Challenge, group_id};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Change {
    Grant,
    Take,
}

/// The row's `teamAbilityGroupList` on, or off, each of `uids` the challenge is shown to; a
/// grant marks `group` as the abilities' source, as official `markAbilityGroupSource`.
pub(super) fn change(
    world: &mut World,
    group: Entity,
    challenge: &Challenge,
    uids: &[Uid],
    change: Change,
) {
    if challenge.team_ability_groups.is_empty() {
        return;
    }
    let source = group_id(world, group);

    for uid in uids.iter().filter(|uid| challenge.shown_to(**uid)) {
        let Some(player) = world.resource::<PlayerIndex>().get(*uid) else {
            continue;
        };
        let names = challenge.team_ability_groups.iter().map(String::as_str);
        match (change, source) {
            (Change::Grant, Some(source)) => with_group_source(world, player, source, |world| {
                attach_ability_groups(world, player, GroupTarget::Team, names)
            }),
            (Change::Grant, None) => attach_ability_groups(world, player, GroupTarget::Team, names),
            (Change::Take, _) => detach_ability_groups(world, player, GroupTarget::Team, names),
        };
    }
}
