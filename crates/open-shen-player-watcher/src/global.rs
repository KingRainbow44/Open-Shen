//! Global watchers: this crate's own rows, live while their predicates hold.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::cond::{self, CondKey, CondKind};
use open_shen_proto::game::{
    CataLogFinishedGlobalWatcherAllDataNotify, CataLogGlobalWatcherFinishedData,
    CataLogNewFinishedGlobalWatcherNotify,
};
use open_shen_resources::{GlobalWatcherRow, ResourcePack, WatcherPredicate, WatcherPredicateType};
use open_shen_types::QuestId;

use crate::api::{insert, take};
use crate::client::announce;
use crate::push_tips;
use crate::state::{WatcherConfig, WatcherId, WatcherKind, Watchers};

/// Official `onLogin` global pass, first in the burst: drop rows that stopped holding.
pub(crate) fn login_pass(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    for row in data.watcher().globals.iter() {
        let id = WatcherId::new(WatcherKind::Global, row.id);
        let live = is_live(world, player, id);
        let keep =
            !row.is_disuse && !is_finished(world, player, row.id) && holds(world, player, row);
        if live && !keep {
            disable(world, player, id);
        } else if !live && keep {
            enable(world, player, row);
        }
    }
}

/// Official `onFinishQuest`: rows naming the quest in a predicate, with no check of the others.
pub(crate) fn on_quest_finished(world: &mut World, player: Entity, quest: QuestId) {
    let data = world.resource::<GameData>().0.clone();
    let mut enabled = Vec::new();
    for row in data.watcher().globals.iter() {
        let names_quest = row.predicate_configs.iter().any(|predicate| {
            predicate.kind == WatcherPredicateType::QuestFinish && trimmed(predicate) == [quest.0]
        });
        if !names_quest || row.is_disuse || is_finished(world, player, row.id) {
            continue;
        }
        if !is_live(world, player, WatcherId::new(WatcherKind::Global, row.id))
            && enable(world, player, row)
        {
            enabled.push(row.id);
        }
    }
    announce(world, player, &enabled);
}

/// Official `finishGlobalWatcher`: retire it for good, then start the push tips it names.
pub(crate) fn finish(world: &mut World, player: Entity, id: u32) {
    if is_finished(world, player, id) {
        return;
    }
    let key = WatcherId::new(WatcherKind::Global, id);
    take(world, player, key);
    if let Some(mut watchers) = world.get_mut::<Watchers>(player) {
        watchers.dormant.remove(&key);
        watchers.finished_global.insert(id);
    }
    announce(world, player, &[id]);
    notify_catalog_finished(world, player, id);

    let data = world.resource::<GameData>().0.clone();
    let tips: Vec<u32> = data
        .watcher()
        .push_tips
        .iter()
        .filter(|tip| tip.watcher_id == id)
        .map(|tip| tip.push_tips_id)
        .collect();
    if !tips.is_empty() {
        push_tips::start(world, player, &tips);
    }
}

/// Official `notifyAllData`'s catalog half: each catalog type syncing watchers, its finished ones.
pub(crate) fn catalog_all_data(
    world: &World,
    player: Entity,
) -> CataLogFinishedGlobalWatcherAllDataNotify {
    let data = world.resource::<GameData>().0.clone();
    let mut list = Vec::new();
    for (catalog_type, watchers) in catalog_watchers(&data) {
        let finished = watchers
            .into_iter()
            .filter(|id| is_finished(world, player, *id))
            .collect();
        list.push(finished_data(catalog_type, finished));
    }

    CataLogFinishedGlobalWatcherAllDataNotify {
        finished_global_watcher_data_list: list,
        ..CataLogFinishedGlobalWatcherAllDataNotify::default()
    }
}

/// Official `onWatcherProgressUpdate`: a finished global watcher some catalog syncs.
fn notify_catalog_finished(world: &mut World, player: Entity, id: u32) {
    let data = world.resource::<GameData>().0.clone();
    let mut catalogs = catalog_watchers(&data).into_iter();
    let Some((catalog_type, _)) = catalogs.find(|(_, watchers)| watchers.contains(&id)) else {
        return;
    };
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let notify = CataLogNewFinishedGlobalWatcherNotify {
        new_finished_global_watcher_data_list: vec![finished_data(catalog_type, vec![id])],
        ..CataLogNewFinishedGlobalWatcherNotify::default()
    };
    send(world, Recipient::Player(uid), notify);
}

/// Official `getCatalogType2GlobalWatcherSetMap`; a type syncing nothing, or type 0, is left out.
fn catalog_watchers(data: &ResourcePack) -> BTreeMap<u32, BTreeSet<u32>> {
    let mut by_type: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    for row in data.watcher().catalogs.iter() {
        let Some(catalog_type) = row.kind.code().filter(|code| *code != 0) else {
            continue;
        };
        let watchers = by_type.entry(catalog_type).or_default();
        watchers.extend(&row.sync_watcher_list);
    }
    by_type.retain(|_, watchers| !watchers.is_empty());

    by_type
}

fn finished_data(catalog_type: u32, watchers: Vec<u32>) -> CataLogGlobalWatcherFinishedData {
    CataLogGlobalWatcherFinishedData {
        catalog_type,
        finished_global_watcher_list: watchers,
        ..CataLogGlobalWatcherFinishedData::default()
    }
}

fn enable(world: &mut World, player: Entity, row: &GlobalWatcherRow) -> bool {
    let id = WatcherId::new(WatcherKind::Global, row.id);
    let config = WatcherConfig::new(&row.trigger_config, row.progress);
    insert(world, player, id, &config)
}

/// Official `internalDisableGlobalWatcher` keeps the progress for a later enable.
fn disable(world: &mut World, player: Entity, id: WatcherId) {
    let Some(saved) = take(world, player, id) else {
        return;
    };
    if let Some(mut watchers) = world.get_mut::<Watchers>(player) {
        watchers.dormant.insert(id, saved);
    }
}

/// Official `checkGlobalWatcherPredicateConfig`: every predicate holds.
fn holds(world: &World, player: Entity, row: &GlobalWatcherRow) -> bool {
    row.predicate_configs
        .iter()
        .filter(|predicate| predicate.kind != WatcherPredicateType::None)
        .all(|predicate| predicate_holds(world, player, predicate))
}

/// The current avatar and the card game level have no source yet, so those rows stay off.
fn predicate_holds(world: &World, player: Entity, predicate: &WatcherPredicate) -> bool {
    match (predicate.kind, trimmed(predicate)) {
        (WatcherPredicateType::QuestFinish, &[quest]) => {
            let key = CondKey {
                kind: CondKind::QuestFinished,
                params: [quest, 0],
            };
            cond::eval(world, player, key)
        }
        _ => false,
    }
}

/// Official load strips trailing zeros: `[35101, 0]` is one param.
fn trimmed(predicate: &WatcherPredicate) -> &[u32] {
    let len = predicate
        .params
        .iter()
        .rposition(|&param| param != 0)
        .map_or(0, |last| last + 1);
    &predicate.params[..len]
}

fn is_live(world: &World, player: Entity, id: WatcherId) -> bool {
    world
        .get::<Watchers>(player)
        .is_some_and(|watchers| watchers.active.contains_key(&id))
}

fn is_finished(world: &World, player: Entity, id: u32) -> bool {
    world
        .get::<Watchers>(player)
        .is_some_and(|watchers| watchers.finished_global.contains(&id))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{PushTipsChangeNotify, WatcherChangeNotify};

    use super::*;

    use crate::input::WatcherEvent;
    use crate::push_tips::{PushTips, PushTipsState};
    use crate::state::{WatcherId, WatcherKind};
    use crate::testing::{
        AVATAR_GLOBAL, GATE_QUEST, GATED_GLOBAL, Harness, ITEM, LOOSE_GLOBAL, TIP,
    };

    fn global(id: u32) -> WatcherId {
        WatcherId::new(WatcherKind::Global, id)
    }

    #[test]
    fn a_global_watcher_is_enabled_when_its_quest_predicate_holds() {
        let mut harness = Harness::new();
        harness.login();
        assert!(harness.progress(global(GATED_GLOBAL)).is_none());
        harness.sent();

        harness.finish_quest(GATE_QUEST);
        harness.feed(WatcherEvent::QuestFinished {
            quest_id: GATE_QUEST,
        });

        assert!(harness.progress(global(GATED_GLOBAL)).is_some());
        let change: WatcherChangeNotify = harness.only_sent();
        assert_eq!(change.new_watcher_list, [GATED_GLOBAL]);
    }

    #[test]
    fn a_row_with_no_predicate_is_live_from_login() {
        let mut harness = Harness::new();

        harness.login();

        assert!(harness.progress(global(LOOSE_GLOBAL)).is_some());
    }

    #[test]
    fn finishing_a_global_watcher_starts_its_push_tips() {
        let mut harness = Harness::new();
        harness.login();
        harness.sent();

        harness.obtain(ITEM, 2);

        assert!(harness.progress(global(LOOSE_GLOBAL)).is_none());
        let tips = harness.world.get::<PushTips>(harness.player).unwrap();
        assert_eq!(tips.state(TIP), PushTipsState::Start);
        let sent = harness.sent();
        let removed: Vec<WatcherChangeNotify> = crate::testing::of(&sent);
        assert_eq!(removed[0].removed_watcher_list, [LOOSE_GLOBAL]);
        let started: Vec<PushTipsChangeNotify> = crate::testing::of(&sent);
        assert_eq!(started[0].push_tips_list[0].push_tips_id, TIP);
    }

    #[test]
    fn a_dormant_global_watcher_at_its_target_retires_on_login() {
        let mut harness = Harness::new();
        harness.set_dormant(global(LOOSE_GLOBAL), 2);

        harness.login();

        assert!(harness.progress(global(LOOSE_GLOBAL)).is_none());
        let tips = harness.world.get::<PushTips>(harness.player).unwrap();
        assert_eq!(tips.state(TIP), PushTipsState::Start);
    }

    #[test]
    fn the_burst_lists_each_catalogs_finished_global_watchers() {
        let mut harness = Harness::new();
        harness.login();
        harness.obtain(ITEM, 2);
        harness.sent();

        harness.login();

        let sent = harness.sent();
        let all: Vec<CataLogFinishedGlobalWatcherAllDataNotify> = crate::testing::of(&sent);
        let deshret = CataLogGlobalWatcherFinishedData {
            catalog_type: 2,
            finished_global_watcher_list: vec![LOOSE_GLOBAL],
            ..CataLogGlobalWatcherFinishedData::default()
        };
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].finished_global_watcher_data_list, [deshret]);
    }

    #[test]
    fn finishing_a_catalogs_global_watcher_tells_the_client() {
        let mut harness = Harness::new();
        harness.login();
        harness.sent();

        harness.obtain(ITEM, 2);

        let sent = harness.sent();
        let new: Vec<CataLogNewFinishedGlobalWatcherNotify> = crate::testing::of(&sent);
        let data = &new[0].new_finished_global_watcher_data_list;
        assert_eq!(new.len(), 1);
        assert_eq!((data[0].catalog_type, data.len()), (2, 1));
        assert_eq!(data[0].finished_global_watcher_list, [LOOSE_GLOBAL]);
    }

    #[test]
    fn a_finished_global_watcher_is_never_added_again() {
        let mut harness = Harness::new();
        harness.login();
        harness.obtain(ITEM, 2);

        harness.login();

        assert!(harness.progress(global(LOOSE_GLOBAL)).is_none());
    }

    #[test]
    fn an_unknown_predicate_keeps_the_row_off() {
        let mut harness = Harness::new();

        harness.login();

        assert!(harness.progress(global(AVATAR_GLOBAL)).is_none());
    }

    #[test]
    fn a_disabled_global_watcher_keeps_its_progress() {
        let mut harness = Harness::new();
        harness.finish_quest(GATE_QUEST);
        harness.login();
        harness.obtain(ITEM, 1);
        harness.unfinish_quest(GATE_QUEST);

        harness.login();
        assert!(harness.progress(global(GATED_GLOBAL)).is_none());
        harness.finish_quest(GATE_QUEST);
        harness.login();

        assert_eq!(harness.progress(global(GATED_GLOBAL)).unwrap().cur, 1);
    }
}
