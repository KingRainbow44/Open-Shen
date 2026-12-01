//! Official `VintageActivity`'s booth: its opening, the collected decorations and their watcher.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item;
use open_shen_player_watcher::{self as watcher, Step, WatcherConfig};
use open_shen_proto::game::VintageBoothUsedItemData;
use open_shen_resources::{NewActivityType, WatcherTriggerType};
use open_shen_types::{GroupId, ItemId, Retcode};
use tracing::debug;

use crate::dungeon_context::opening_of_type;
use crate::ids::{ActivityId, ActivityScheduleId};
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

/// What official's request has checked and counted before the activity's own checks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BoothDecoration {
    pub group_id: GroupId,
    pub gadget_config_id: u32,
    /// Official `checkCustomTreeInfo`'s used item counts.
    pub used_items: BTreeMap<ItemId, u32>,
    pub node_count: u32,
}

/// Official `onVintageDecorateBoothReq`'s first checks: the activity opening, content open.
pub fn check_content_open(world: &World, player: Entity) -> Result<(), Retcode> {
    opened_content(world, player).map(|_| ())
}

/// Official's schedule deco row, with the gadget's group in its `editGroupIdList`.
pub fn check_edit_group(world: &World, player: Entity, group_id: GroupId) -> Result<(), Retcode> {
    let (_, schedule) = opened_content(world, player)?;
    let data = &world.resource::<GameData>().0;
    let booth = data.activity().vintage_decos.get(schedule.0);
    let editable = booth.is_some_and(|row| row.edit_group_id_list.contains(&group_id));

    editable.then_some(()).ok_or(Retcode::FAIL)
}

fn opened_content(
    world: &World,
    player: Entity,
) -> Result<(ActivityId, ActivityScheduleId), Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::Vintage);
    let (activity, schedule) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let detail = read_detail::<VintageDetailBin>(world, player, activity).unwrap_or_default();
    if detail.is_content_closed {
        return Err(Retcode::FAIL);
    }

    Ok((activity, schedule))
}

/// Official `onVintageDecorateBoothReq` after its scene, entity and tree checks.
pub fn decorate_booth(
    world: &mut World,
    player: Entity,
    decoration: &BoothDecoration,
) -> Result<(), Retcode> {
    let (activity, _) = opened_content(world, player)?;
    check_edit_group(world, player, decoration.group_id)?;
    let mut detail = read_detail::<VintageDetailBin>(world, player, activity).unwrap_or_default();

    let held = |(&item_id, &count): (&ItemId, &u32)| item::count(world, player, item_id) >= count;
    if !decoration.used_items.iter().all(held) {
        return Err(Retcode::ITEM_COUNT_NOT_ENOUGH);
    }
    if !detail.booth_open {
        return Err(Retcode::FAIL);
    }

    detail.booth_gadget_id = decoration.gadget_config_id;
    write_detail(world, player, activity, &detail);
    send_info(world, player, activity);

    let kind = WatcherTriggerType::VintageDecorationComplete;
    watcher::report_with(world, player, kind, &decoration.node_count, decoration_step);
    Ok(())
}

/// Official `VintageBoothUsedItemData::toClient`.
pub(crate) fn booth_data(detail: &VintageDetailBin) -> VintageBoothUsedItemData {
    VintageBoothUsedItemData {
        is_open: detail.booth_open,
        gadget_id: detail.booth_gadget_id,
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

/// Official `VintageDecorationCompleteWatcher`: `param[0]` the least node count.
fn decoration_step(config: &WatcherConfig, node_count: &u32) -> Option<Step> {
    let least = config.param(0)?;
    (*node_count >= least).then_some(Step::Add(1))
}

/// Official `VintageCollectDecorationNumWatcher`: `param[0]` the least collected count.
fn collect_step(config: &WatcherConfig, collected: &u32) -> Option<Step> {
    let least = config.param(0)?;
    (*collected >= least).then_some(Step::Add(1))
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::event::emit_player;
    use open_shen_player_core::item::{self, ActionReason, ObtainedItem};
    use open_shen_proto::game::activity_info::Detail;
    use open_shen_proto::game::{ActionReasonType, ActivityInfo, ActivityInfoNotify};
    use open_shen_types::{ItemCount, ItemId};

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
        harness.watcher_cur(VINTAGE_DECO_WATCHER)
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

    fn decoration(node_count: u32) -> BoothDecoration {
        BoothDecoration {
            group_id: BOOTH_GROUP,
            gadget_config_id: 149_001,
            used_items: BTreeMap::from([(MARKET_QUEST_ITEM, 2)]),
            node_count,
        }
    }

    fn decorate(harness: &mut Harness, decoration: &BoothDecoration) -> Result<(), Retcode> {
        let player = harness.player;
        let decorated = decorate_booth(&mut harness.world, player, decoration);
        harness.settle();
        decorated
    }

    fn grant_used_items(harness: &mut Harness) {
        let items = [ItemCount {
            item: MARKET_QUEST_ITEM,
            count: 2,
        }];
        let reason = ActionReason::new(ActionReasonType::GM);
        item::grant(&mut harness.world, harness.player, &items, reason);
        harness.settle();
    }

    fn opened_with_items() -> Harness {
        let mut harness = Harness::open(VINTAGE);
        open_booth(&mut harness.world, harness.player, ActivityId(VINTAGE));
        grant_used_items(&mut harness);
        harness.sent();
        harness
    }

    #[test]
    fn a_decoration_of_an_open_booth_keeps_its_gadget_and_moves_the_watcher() {
        let mut harness = opened_with_items();
        let cur = |harness: &Harness| harness.watcher_cur(VINTAGE_DECORATION_WATCHER);

        assert_eq!(decorate(&mut harness, &decoration(4)), Ok(()));
        assert_eq!(cur(&harness), 0);
        assert_eq!(decorate(&mut harness, &decoration(5)), Ok(()));

        assert_eq!(cur(&harness), 1);
        let infos = harness.sent_of::<ActivityInfoNotify>();
        let sent: Vec<_> = infos
            .into_iter()
            .map(|notify| booth(notify.activity_info).map(|booth| booth.gadget_id))
            .collect();
        assert_eq!(sent, [Some(149_001), Some(149_001)]);
        harness.relog();
        let info = activity_info(&harness.world, harness.player, ActivityId(VINTAGE));
        assert_eq!(booth(info).map(|booth| booth.gadget_id), Some(149_001));
    }

    #[test]
    fn a_decoration_is_refused_by_officials_checks_in_order() {
        let mut closed = Harness::new();
        let refused = decorate(&mut closed, &decoration(5));
        assert_eq!(refused, Err(Retcode::ACTIVITY_CLOSE));

        let mut unopened = Harness::open(VINTAGE);
        let short = Err(Retcode::ITEM_COUNT_NOT_ENOUGH);
        assert_eq!(decorate(&mut unopened, &decoration(5)), short);
        grant_used_items(&mut unopened);
        assert_eq!(decorate(&mut unopened, &decoration(5)), Err(Retcode::FAIL));

        let mut harness = opened_with_items();
        let other_group = BoothDecoration {
            group_id: GroupId(133_002_150),
            ..decoration(5)
        };
        assert_eq!(decorate(&mut harness, &other_group), Err(Retcode::FAIL));
        let too_many = BoothDecoration {
            used_items: BTreeMap::from([(MARKET_QUEST_ITEM, 3)]),
            ..decoration(5)
        };
        assert_eq!(decorate(&mut harness, &too_many), short);
        assert_eq!(harness.watcher_cur(VINTAGE_DECORATION_WATCHER), 0);
        assert_eq!(harness.sent_of::<ActivityInfoNotify>().len(), 0);
    }

    #[test]
    fn the_split_checks_refuse_a_closed_vintage_and_another_group() {
        let closed = Harness::new();
        let refused = check_content_open(&closed.world, closed.player);
        assert_eq!(refused, Err(Retcode::ACTIVITY_CLOSE));

        let harness = Harness::open(VINTAGE);
        let (world, player) = (&harness.world, harness.player);

        assert_eq!(check_content_open(world, player), Ok(()));
        assert_eq!(check_edit_group(world, player, BOOTH_GROUP), Ok(()));
        let other = check_edit_group(world, player, GroupId(133_002_150));
        assert_eq!(other, Err(Retcode::FAIL));
    }

    #[test]
    fn a_booth_never_opened_shows_closed_in_the_detail() {
        let harness = Harness::open(VINTAGE);

        let info = activity_info(&harness.world, harness.player, ActivityId(VINTAGE));

        assert_eq!(booth(info), Some(VintageBoothUsedItemData::default()));
    }
}
