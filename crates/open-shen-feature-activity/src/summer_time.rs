//! Official `SummerTimeActivity`'s float signal groups; signals, races and stages are not built.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_player_quest::intent::GroupUnload;
use open_shen_resources::{ActivityTables, NewActivityType};
use open_shen_types::GroupId;

use crate::ids::ActivityId;
use crate::kind::ActivityKind;
use crate::vintage::{register, unregister};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start: register_signal_groups,
    on_settle: unregister_signal_groups,
    on_login: register_signal_groups,
    ..ActivityKind::base(NewActivityType::SummerTime)
};

/// Official loads its groups by server-only execs; every float signal's group stands in.
fn register_signal_groups(world: &mut World, player: Entity, _: ActivityId) {
    let data = world.resource::<GameData>().0.clone();
    for group in signal_groups(data.activity()) {
        register(world, player, group);
    }
}

fn unregister_signal_groups(world: &mut World, player: Entity, _: ActivityId) {
    let data = world.resource::<GameData>().0.clone();
    let groups = signal_groups(data.activity());
    unregister(world, player, groups, GroupUnload::Now);
}

/// Several signals share a group; each group once, ascending.
fn signal_groups(tables: &ActivityTables) -> Vec<GroupId> {
    let signals = tables.summer_time_float_signals.iter();
    let groups: BTreeSet<GroupId> = signals.map(|signal| signal.group_id).collect();
    groups.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    fn registered_groups(harness: &Harness) -> Vec<GroupId> {
        let registered = harness.caught().registered.iter();
        registered.map(|intent| intent.group_id).collect()
    }

    #[test]
    fn signal_groups_list_each_float_signal_group_once() {
        assert_eq!(signal_groups(&activity_tables()), SIGNAL_GROUPS);
    }

    #[test]
    fn the_signal_groups_register_while_the_activity_is_open() {
        let mut harness = Harness::open(SUMMER_TIME);
        assert_eq!(registered_groups(&harness), SIGNAL_GROUPS);

        harness.world.resource_mut::<Caught>().registered.clear();
        harness.relog();
        assert_eq!(registered_groups(&harness), SIGNAL_GROUPS);

        harness.apply_next(Vec::new());
        let unregistered = &harness.caught().unregistered;
        let groups: Vec<GroupId> = unregistered
            .iter()
            .flat_map(|intent| intent.groups.clone())
            .collect();
        assert_eq!(groups, SIGNAL_GROUPS);
    }
}
