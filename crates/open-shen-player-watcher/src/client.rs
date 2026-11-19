//! What the client sees of watchers and what it reports back.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{WatcherAllDataNotify, WatcherChangeNotify, WatcherEventNotify};
use tracing::debug;

use crate::api::{Step, apply, is_announced};
use crate::state::{WatcherId, Watchers};
use crate::table::{TriggerMode, handler};

/// Official `onWatcherEventNotify`, trusted as the 3.4 server trusted it; server watchers ignore it.
pub(crate) fn on_event_notify(world: &mut World, ctx: &HandlerCtx, notify: WatcherEventNotify) {
    let ids = client_watchers(world, ctx.player, notify.watcher_id);
    if ids.is_empty() {
        debug!(
            "watcher {} does not exist or is a server trigger",
            notify.watcher_id
        );
        return;
    }
    for id in ids {
        apply(world, ctx.player, id, Step::Add(notify.add_progress));
    }
}

fn client_watchers(world: &World, player: Entity, raw: u32) -> Vec<WatcherId> {
    let Some(watchers) = world.get::<Watchers>(player) else {
        return Vec::new();
    };
    let mut ids = Vec::new();
    for (id, state) in &watchers.active {
        let client = state
            .config
            .trigger
            .known()
            .and_then(handler)
            .is_some_and(|entry| matches!(entry.mode, TriggerMode::Client));
        if id.id == raw && client {
            ids.push(*id);
        }
    }
    ids
}

pub(crate) fn announce_added(world: &mut World, player: Entity, id: WatcherId) {
    announce(world, player, &[id.id]);
}

pub(crate) fn announce_removed(world: &mut World, player: Entity, id: WatcherId) {
    announce(world, player, &[id.id]);
}

/// Official `notifyWatcherChange`: an id still live under any kind is new, else removed.
pub(crate) fn announce(world: &mut World, player: Entity, raw: &[u32]) {
    if raw.is_empty() || !is_announced(world, player) {
        return;
    }
    let live = live_ids(world, player);
    let mut notify = WatcherChangeNotify::default();
    for &id in raw {
        if live.contains(&id) {
            notify.new_watcher_list.push(id);
        } else {
            notify.removed_watcher_list.push(id);
        }
    }
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    send(world, Recipient::Player(uid), notify);
}

/// Official `notifyAllData` lists every live watcher, server ones too.
pub(crate) fn all_data(world: &World, player: Entity) -> WatcherAllDataNotify {
    WatcherAllDataNotify {
        watcher_list: live_ids(world, player).into_iter().collect(),
        ..Default::default()
    }
}

fn live_ids(world: &World, player: Entity) -> BTreeSet<u32> {
    world
        .get::<Watchers>(player)
        .map(|watchers| watchers.active.keys().map(|id| id.id).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::WatcherChangeNotify;
    use open_shen_resources::WatcherTriggerType;

    use super::*;
    use crate::state::WatcherKind;
    use crate::testing::{Harness, config};

    const TUTORIAL: WatcherId = WatcherId::new(WatcherKind::Achievement, 1);
    const SERVER: WatcherId = WatcherId::new(WatcherKind::Activity, 1);

    fn tutorial() -> crate::WatcherConfig {
        config(
            WatcherTriggerType::NewMonster,
            ["21010101", "", "", "", ""],
            1,
        )
    }

    fn report(harness: &mut Harness, raw: u32, add_progress: u32) {
        let notify = WatcherEventNotify {
            watcher_id: raw,
            add_progress,
            ..Default::default()
        };
        let ctx = harness.ctx();
        harness.run(|world, _| on_event_notify(world, &ctx, notify));
    }

    #[test]
    fn a_server_watcher_ignores_client_progress() {
        let mut harness = Harness::new();
        let server = config(
            WatcherTriggerType::ObtainMaterialNum,
            ["900001", "", "", "", ""],
            5,
        );
        harness.add(SERVER, &server);

        report(&mut harness, SERVER.id, 3);

        assert_eq!(harness.progress(SERVER).unwrap().cur, 0);
    }

    #[test]
    fn a_client_report_steps_the_client_watcher_whatever_its_kind() {
        let mut harness = Harness::new();
        harness.add(TUTORIAL, &tutorial());

        report(&mut harness, TUTORIAL.id, 1);

        assert_eq!(harness.progress(TUTORIAL).unwrap().cur, 1);
    }

    #[test]
    fn changes_wait_for_the_login_burst_then_are_sent() {
        let mut harness = Harness::new();
        harness.add(TUTORIAL, &tutorial());
        assert!(harness.sent().is_empty());

        harness.login();
        harness.sent();
        let other = WatcherId::new(WatcherKind::Achievement, 2);
        harness.add(other, &tutorial());

        let change: WatcherChangeNotify = harness.only_sent();
        assert_eq!(change.new_watcher_list, [2]);
    }

    #[test]
    fn the_login_burst_lists_every_live_watcher_once() {
        let mut harness = Harness::new();
        harness.add(TUTORIAL, &tutorial());
        harness.add(
            SERVER,
            &config(
                WatcherTriggerType::ObtainMaterialNum,
                ["900001", "", "", "", ""],
                5,
            ),
        );

        harness.login();

        let all: Vec<WatcherAllDataNotify> = crate::testing::of(&harness.sent());
        let ones = all[0].watcher_list.iter().filter(|&&id| id == 1).count();
        assert_eq!(ones, 1);
    }
}
