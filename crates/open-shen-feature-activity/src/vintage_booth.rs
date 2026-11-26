//! Official `VintageActivity`'s booth: its opening, the collected decorations and their watcher.

use open_shen_ecs::prelude::*;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::VintageBoothUsedItemData;
use open_shen_resources::{NewActivityType, WatcherTriggerType};
use tracing::debug;

use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::proto::VintageDetailBin;
use crate::record::{read_detail, write_detail};

/// Official `execAction`'s `OPEN_VINTAGE_OPEN_BOOTH`: the booth opens, the info goes out.
pub(crate) fn open_booth(world: &mut World, player: Entity, activity: ActivityId) {
    let mut detail = read_detail::<VintageDetailBin>(world, player, activity).unwrap_or_default();
    detail.booth_open = true;
    write_detail(world, player, activity, &detail);

    send_info(world, player, activity);
}

/// Official `VintageBoothUsedItemData::toClient`; no decoration is stored, so no gadget.
pub(crate) fn booth_data(detail: &VintageDetailBin) -> VintageBoothUsedItemData {
    VintageBoothUsedItemData {
        is_open: detail.booth_open,
        ..VintageBoothUsedItemData::default()
    }
}

/// Official `VintageActivity::onObtainItemEvent`: booth furniture got while open adds up.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::ItemsObtained { items, .. } = &event.kind else {
        return;
    };
    let player = event.player;
    let Some((activity, schedule)) = opening_of_type(world, player, NewActivityType::Vintage)
    else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(booth) = data.activity().vintage_decos.get(schedule.0) else {
        debug!("vintage schedule {schedule:?} has no booth row, nothing collected");
        return;
    };

    let mut detail = read_detail::<VintageDetailBin>(world, player, activity).unwrap_or_default();
    let mut totals = Vec::new();
    for item in items {
        if item.count == 0 || !booth.furniture_ids.contains(&item.item_id) {
            continue;
        }
        detail.collected_item_num = detail.collected_item_num.saturating_add(item.count);
        totals.push(detail.collected_item_num);
    }
    if totals.is_empty() {
        return;
    }

    write_detail(world, player, activity, &detail);
    // One report per item, as official raises one event per obtained item.
    let kind = WatcherTriggerType::VintageCollectDecorationNum;
    for total in totals {
        watcher::report_with(world, player, kind, &total, collect_step);
    }
}

/// Official `VintageCollectDecorationNumWatcher`: `param[0]` the least collected count.
fn collect_step(config: &WatcherConfig, collected: &u32) -> Option<Step> {
    let least = config.param(0)?;
    (*collected >= least).then_some(Step::Add(1))
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::event::emit_player;
    use open_shen_player_core::item::ObtainedItem;
    use open_shen_player_watcher::{WatcherId, WatcherKind};
    use open_shen_proto::game::activity_info::Detail;
    use open_shen_proto::game::{ActionReasonType, ActivityInfo, ActivityInfoNotify};
    use open_shen_types::ItemId;

    use super::*;
    use crate::info::activity_info;
    use crate::proto::VintageDetailBin;
    use crate::record::read_detail;
    use crate::testing::*;

    fn obtain(harness: &mut Harness, item_id: ItemId, count: u32) {
        let item = ObtainedItem {
            item_id,
            count,
            guid: None,
            new: false,
            by_overflow_transform: false,
        };
        let kind = PlayerEventKind::ItemsObtained {
            items: vec![item],
            reason: ActionReasonType::GM,
        };

        emit_player(&mut harness.world, harness.player, kind);
        harness.settle();
    }

    fn collected(harness: &Harness) -> u32 {
        let detail =
            read_detail::<VintageDetailBin>(&harness.world, harness.player, ActivityId(VINTAGE));
        detail.map_or(0, |detail| detail.collected_item_num)
    }

    fn watcher_cur(harness: &Harness) -> u32 {
        let id = WatcherId::new(WatcherKind::Activity, VINTAGE_DECO_WATCHER);
        let progress = watcher::progress(&harness.world, harness.player, id);
        progress.map_or(0, |progress| progress.cur)
    }

    #[test]
    fn booth_furniture_obtained_while_open_adds_up_and_moves_the_watcher() {
        let mut harness = Harness::open(VINTAGE);
        let [first, second] = BOOTH_FURNITURE;

        obtain(&mut harness, first, 2);
        assert_eq!((collected(&harness), watcher_cur(&harness)), (2, 0));
        obtain(&mut harness, second, 1);

        assert_eq!((collected(&harness), watcher_cur(&harness)), (3, 1));
    }

    #[test]
    fn other_items_and_a_closed_vintage_add_nothing() {
        let mut harness = Harness::open(VINTAGE);
        obtain(&mut harness, GEM, 5);
        obtain(&mut harness, BOOTH_FURNITURE[0], 0);
        assert_eq!(collected(&harness), 0);

        let mut closed = Harness::new();
        obtain(&mut closed, BOOTH_FURNITURE[0], 3);

        assert_eq!((collected(&closed), watcher_cur(&closed)), (0, 0));
    }

    fn booth(info: Option<ActivityInfo>) -> Option<VintageBoothUsedItemData> {
        let Some(Detail::VintageInfo(detail)) = info?.detail else {
            return None;
        };

        detail.booth_data
    }

    #[test]
    fn the_open_booth_exec_opens_the_booth_and_resends_the_info() {
        let mut harness = Harness::open(VINTAGE);
        harness.sent();

        open_booth(&mut harness.world, harness.player, ActivityId(VINTAGE));

        let infos = harness.sent_of::<ActivityInfoNotify>();
        let sent: Vec<_> = infos
            .into_iter()
            .map(|notify| booth(notify.activity_info))
            .collect();
        let open = VintageBoothUsedItemData {
            is_open: true,
            ..VintageBoothUsedItemData::default()
        };
        assert_eq!(sent, [Some(open.clone())]);
        let info = activity_info(&harness.world, harness.player, ActivityId(VINTAGE));
        assert_eq!(booth(info), Some(open));
    }

    #[test]
    fn a_booth_never_opened_shows_closed_in_the_detail() {
        let harness = Harness::open(VINTAGE);

        let info = activity_info(&harness.world, harness.player, ActivityId(VINTAGE));

        assert_eq!(booth(info), Some(VintageBoothUsedItemData::default()));
    }
}
