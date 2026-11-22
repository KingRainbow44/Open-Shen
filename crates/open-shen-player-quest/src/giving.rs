//! Quest item givings after official `PlayerGivingComp`: records, the offer check, the request.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{Cost, check_cost, pay};
use open_shen_proto::game::{self as wire, ActionReasonType};
use open_shen_resources::{
    GivingGroupRow, GivingMethod, GivingRow, GivingType, QuestCond, QuestCondType, QuestContent,
    QuestExec, Table,
};
use open_shen_types::{ItemCount, ItemId, Retcode};
use tracing::debug;

use crate::cond::CondCx;
use crate::content::{ContentCx, ContentEvent, Step, first_is};
use crate::event::ItemGivingFinished;
use crate::exec::{ExecCx, ExecError, ExecParams};
use crate::notify::{audience, uid};
use crate::reads::WorldReads;
use crate::tables;
use crate::trigger::{accept_by_cond, update};

/// Giving id to its record, quest and gadget givings alike.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Givings(pub(crate) BTreeMap<u32, GivingRecord>);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct GivingRecord {
    pub finished: bool,
    /// The group a `VAGUE_GROUP` offer matched, else 0.
    pub last_group: u32,
    /// Set by `activate_gadget`, official `is_gadget_giving`.
    pub gadget: Option<GadgetGiving>,
}

/// The group gadget whose script activated the giving.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GadgetGiving {
    pub group_id: u32,
    pub config_id: u32,
}

/// Official `activeItemGiving`: an unknown row or a finished one-off refuses, else it restarts.
pub fn activate(world: &mut World, player: Entity, giving: u32) -> Result<(), Retcode> {
    let data = tables(world);
    let row = data
        .quest()
        .giving
        .givings
        .get(giving)
        .ok_or(Retcode::FAIL)?;
    let mut givings = world.get_mut::<Givings>(player).ok_or(Retcode::FAIL)?;
    let record = givings.0.entry(giving).or_default();
    if record.finished && !row.is_repeatable {
        return Err(Retcode::FAIL);
    }
    record.finished = false;
    let record = *record;

    tell(world, player, giving, record, false);
    accept_by_cond(world, player, QuestCondType::ItemGivingActived, None);
    Ok(())
}

/// Official `activeGadgetItemGiving`: as `activate`, but marks the gadget and accepts no quest.
pub fn activate_gadget(
    world: &mut World,
    player: Entity,
    giving: u32,
    group_id: u32,
    config_id: u32,
) -> Result<(), Retcode> {
    let data = tables(world);
    let row = data
        .quest()
        .giving
        .givings
        .get(giving)
        .ok_or(Retcode::FAIL)?;
    let mut givings = world.get_mut::<Givings>(player).ok_or(Retcode::FAIL)?;
    let record = givings.0.entry(giving).or_default();
    if record.finished && !row.is_repeatable {
        return Err(Retcode::FAIL);
    }
    record.finished = false;
    record.gadget = Some(GadgetGiving {
        group_id,
        config_id,
    });
    let record = *record;

    tell(world, player, giving, record, false);
    Ok(())
}

/// Official `deactiveItemGiving`.
pub fn deactivate(world: &mut World, player: Entity, giving: u32) {
    let mut givings = world.get_mut::<Givings>(player);
    let Some(record) = givings
        .as_mut()
        .and_then(|givings| givings.0.remove(&giving))
    else {
        return;
    };
    let told = GivingRecord {
        finished: false,
        ..record
    };

    tell(world, player, giving, told, true);
}

/// Official `onItemGivingReq`'s method check; `Ok` holds the matched group, 0 unless vague.
pub(crate) fn check_offer(
    row: &GivingRow,
    groups: &Table<GivingGroupRow>,
    offer: &BTreeMap<ItemId, u32>,
) -> Result<u32, Retcode> {
    let wrong = Err(Retcode::GIVING_ITEM_WRONG);
    let group_of = |item: &ItemId| {
        let ids = row.giving_group_ids.iter().copied();
        ids.into_iter().find(|&id| {
            let group = groups.get(id);
            group.is_some_and(|group| group.item_ids.contains(item))
        })
    };

    match row.giving_method {
        GivingMethod::Exact => {
            let mut exact = BTreeMap::new();
            for line in &row.exact_items {
                *exact.entry(line.item).or_insert(0) += line.count;
            }
            if *offer == exact { Ok(0) } else { wrong }
        }
        GivingMethod::Group => {
            if offer.keys().any(|item| group_of(item).is_none()) {
                return wrong;
            }
            let total: u64 = offer.values().map(|&count| u64::from(count)).sum();
            if total == u64::from(row.giving_group_count) {
                Ok(0)
            } else {
                wrong
            }
        }
        GivingMethod::VagueGroup => {
            let [(item, &count)] = offer.iter().collect::<Vec<_>>()[..] else {
                return wrong;
            };
            if count != row.giving_group_count {
                return wrong;
            }
            group_of(item).ok_or(Retcode::GIVING_ITEM_WRONG)
        }
        GivingMethod::None | GivingMethod::Unknown => Err(Retcode::FAIL),
    }
}

pub(crate) fn on_item_giving(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::ItemGivingReq,
) -> wire::ItemGivingRsp {
    let given = give(world, ctx.player, req.giving_id, &req.item_param_list);

    wire::ItemGivingRsp {
        retcode: given.err().unwrap_or(Retcode::SUCC).0,
        giving_id: req.giving_id,
        giving_group_id: given.unwrap_or(0),
        ..Default::default()
    }
}

fn give(
    world: &mut World,
    player: Entity,
    giving: u32,
    lines: &[wire::ItemParam],
) -> Result<u32, Retcode> {
    let mut offer = BTreeMap::new();
    for line in lines {
        if offer.insert(ItemId(line.item_id), line.count).is_some() {
            return Err(Retcode::FAIL);
        }
        if line.count == 0 {
            return Err(Retcode::ITEM_COUNT_NOT_ENOUGH);
        }
    }
    if offer.is_empty() {
        return Err(Retcode::ITEM_COUNT_NOT_ENOUGH);
    }
    let givings = world.get::<Givings>(player);
    let record = givings.and_then(|givings| givings.0.get(&giving).copied());
    let record = record.ok_or(Retcode::GIVING_NOT_ACTIVED)?;
    if record.finished {
        return Err(Retcode::GIVING_IS_FINISHED);
    }
    let data = tables(world);
    let tables = &data.quest().giving;
    let row = tables
        .givings
        .get(giving)
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    if record.gadget.is_some() && row.giving_type != GivingType::Gadget {
        return Err(Retcode::FAIL);
    }
    if (WorldReads::of(world).location)(world, player).is_none() {
        return Err(Retcode::FAIL);
    }
    let lines = offer
        .iter()
        .map(|(&item, &count)| ItemCount { item, count });
    let cost = Cost(lines.collect());
    let token = check_cost(world, player, &cost, ActionReasonType::ITEM_GIVING);
    let token = token.map_err(|_| Retcode::ITEM_COUNT_NOT_ENOUGH)?;
    let group = check_offer(row, &tables.groups, &offer)?;

    if row.is_remove_item {
        pay(world, token);
    } else if row.is_repeatable {
        return Err(Retcode::FAIL);
    }
    let record = GivingRecord {
        finished: true,
        last_group: group,
        ..record
    };
    if let Some(mut givings) = world.get_mut::<Givings>(player) {
        givings.0.insert(giving, record);
    }
    tell(world, player, giving, record, false);
    accept_by_cond(world, player, QuestCondType::ItemGivingFinished, None);
    update(world, player, ContentEvent::ItemGiving { giving });
    if let Some(uid) = uid(world, player) {
        emit(
            world,
            ItemGivingFinished {
                uid,
                giving_id: giving,
                gadget: record.gadget,
            },
        );
    }

    if row.giving_type == GivingType::Quest && row.is_repeatable && row.is_reset {
        let _ = activate(world, player, giving);
    }
    Ok(group)
}

/// Official `notifyGivingRecord`.
fn tell(world: &mut World, player: Entity, giving: u32, record: GivingRecord, is_deactive: bool) {
    let Some(uid) = audience(world, player) else {
        return;
    };
    let notify = wire::GivingRecordChangeNotify {
        giving_record: Some(record_proto(giving, record)),
        is_deactive,
        ..Default::default()
    };

    send(world, Recipient::Player(uid), notify);
}

fn record_proto(giving: u32, record: GivingRecord) -> wire::GivingRecord {
    let gadget = record.gadget.unwrap_or(GadgetGiving {
        group_id: 0,
        config_id: 0,
    });

    wire::GivingRecord {
        giving_id: giving,
        is_finished: record.finished,
        last_group_id: record.last_group,
        is_gadget_giving: record.gadget.is_some(),
        group_id: gadget.group_id,
        config_id: gadget.config_id,
        ..Default::default()
    }
}

fn record(cx: &CondCx, cond: &QuestCond) -> Option<GivingRecord> {
    let giving = u32::try_from(*cond.params.first()?).ok()?;
    let givings = cx.world.get::<Givings>(cx.player)?;
    givings.0.get(&giving).copied()
}

pub(crate) fn item_giving_actived(cx: &CondCx, cond: &QuestCond) -> bool {
    record(cx, cond).is_some_and(|record| !record.finished)
}

/// A `group` param of 0 takes any group.
pub(crate) fn item_giving_finished(cx: &CondCx, cond: &QuestCond) -> bool {
    let [_, group, ..] = cond.params[..] else {
        return false;
    };
    let record = record(cx, cond);
    record.is_some_and(|record| {
        record.finished && (group == 0 || group == i64::from(record.last_group))
    })
}

pub(crate) fn finish_item_giving(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::ItemGiving { giving } = *event else {
        return None;
    };
    first_is(content, giving).then_some(Step::Set(1))
}

/// Official ignores what `activeItemGiving` answers; only a bad param fails the exec.
pub(crate) fn active_item_giving(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let giving = ExecParams::of(exec).u32(0)?;

    if let Err(code) = activate(cx.world, cx.player, giving) {
        debug!(
            "quest {}: giving {giving} not activated: {code:?}",
            cx.quest
        );
    }
    Ok(())
}

pub(crate) fn deactive_item_giving(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let giving = ExecParams::of(exec).u32(0)?;

    deactivate(cx.world, cx.player, giving);
    Ok(())
}

/// Official `notifyAllData`.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let Some(uid) = uid(world, player) else {
        return;
    };
    let Some(givings) = world.get::<Givings>(player) else {
        return;
    };
    let records = givings.0.iter();
    let notify = wire::GivingRecordNotify {
        giving_record_list: records
            .map(|(&id, &record)| record_proto(id, record))
            .collect(),
        ..Default::default()
    };

    send(world, Recipient::Player(uid), notify);
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::item::{ActionReason, grant};
    use open_shen_resources::TypeName;
    use open_shen_types::{MainQuestId, SceneId, Vec3};

    use super::*;
    use crate::api::state;
    use crate::cond::CONDS;
    use crate::gate::Gate;
    use crate::handler::Handlers;
    use crate::ops::{AcceptSource, QuestOp};
    use crate::state::QuestState;
    use crate::testing::{
        GIVE_EXACT, GIVE_GADGET, GIVE_KEEP, GIVE_QUEST, GIVE_RESET, Harness, MATERIAL, of,
    };

    const OTHER: ItemId = ItemId(100306);

    fn row(method: GivingMethod, groups: Vec<u32>, count: u32) -> GivingRow {
        GivingRow {
            id: 1,
            giving_method: method,
            exact_items: vec![ItemCount {
                item: MATERIAL,
                count: 2,
            }],
            giving_group_ids: groups,
            giving_group_count: count,
            ..GivingRow::default()
        }
    }

    fn groups() -> Table<GivingGroupRow> {
        let group = |id, item_ids| GivingGroupRow { id, item_ids };
        let rows = vec![group(11, vec![MATERIAL]), group(12, vec![OTHER])];
        Table::from_rows("groups", rows).unwrap()
    }

    fn offer(lines: &[(ItemId, u32)]) -> BTreeMap<ItemId, u32> {
        lines.iter().copied().collect()
    }

    fn ready(harness: &mut Harness, held: u32) {
        harness.world.insert_resource(WorldReads {
            location: |_, _| Some((SceneId(3), Vec3::default())),
            ..WorldReads::default()
        });
        let handlers = Handlers {
            conds: CONDS,
            ..*harness.world.resource::<Handlers>()
        };
        harness.world.insert_resource(handlers);
        if held > 0 {
            let items = [ItemCount {
                item: MATERIAL,
                count: held,
            }];
            let reason = ActionReason::new(ActionReasonType::GM);
            grant(&mut harness.world, harness.player, &items, reason);
        }
        harness.settle();
        harness.sent();
    }

    fn give(harness: &mut Harness, giving: u32, count: u32) -> wire::ItemGivingRsp {
        let req = wire::ItemGivingReq {
            giving_id: giving,
            item_param_list: vec![wire::ItemParam {
                item_id: MATERIAL.0,
                count,
                ..Default::default()
            }],
            ..Default::default()
        };
        let ctx = harness.ctx();
        let rsp = on_item_giving(&mut harness.world, &ctx, req);
        harness.settle();
        rsp
    }

    fn record(harness: &Harness, giving: u32) -> Option<GivingRecord> {
        let givings = harness.world.get::<Givings>(harness.player).unwrap();
        givings.0.get(&giving).copied()
    }

    #[test]
    fn exact_takes_only_the_exact_item_map() {
        let exact = row(GivingMethod::Exact, Vec::new(), 0);

        assert_eq!(
            check_offer(&exact, &groups(), &offer(&[(MATERIAL, 2)])),
            Ok(0)
        );
        let short = offer(&[(MATERIAL, 1)]);
        assert_eq!(
            check_offer(&exact, &groups(), &short),
            Err(Retcode::GIVING_ITEM_WRONG)
        );
        let extra = offer(&[(MATERIAL, 2), (OTHER, 1)]);
        assert_eq!(
            check_offer(&exact, &groups(), &extra),
            Err(Retcode::GIVING_ITEM_WRONG)
        );
    }

    #[test]
    fn group_takes_items_of_any_group_up_to_the_count() {
        let group = row(GivingMethod::Group, vec![11, 12], 3);

        let mixed = offer(&[(MATERIAL, 1), (OTHER, 2)]);
        assert_eq!(check_offer(&group, &groups(), &mixed), Ok(0));
        let short = offer(&[(MATERIAL, 2)]);
        assert_eq!(
            check_offer(&group, &groups(), &short),
            Err(Retcode::GIVING_ITEM_WRONG)
        );
        let stranger = offer(&[(ItemId(7), 3)]);
        assert_eq!(
            check_offer(&group, &groups(), &stranger),
            Err(Retcode::GIVING_ITEM_WRONG)
        );
    }

    #[test]
    fn vague_group_takes_one_line_and_answers_its_group() {
        let vague = row(GivingMethod::VagueGroup, vec![11, 12], 2);

        assert_eq!(
            check_offer(&vague, &groups(), &offer(&[(OTHER, 2)])),
            Ok(12)
        );
        let two = offer(&[(MATERIAL, 1), (OTHER, 1)]);
        assert_eq!(
            check_offer(&vague, &groups(), &two),
            Err(Retcode::GIVING_ITEM_WRONG)
        );
        let short = offer(&[(OTHER, 1)]);
        assert_eq!(
            check_offer(&vague, &groups(), &short),
            Err(Retcode::GIVING_ITEM_WRONG)
        );
        let stranger = offer(&[(ItemId(7), 2)]);
        assert_eq!(
            check_offer(&vague, &groups(), &stranger),
            Err(Retcode::GIVING_ITEM_WRONG)
        );
    }

    #[test]
    fn a_method_3_4_lacks_is_refused() {
        let fast = row(GivingMethod::Unknown, Vec::new(), 0);

        assert_eq!(
            check_offer(&fast, &groups(), &offer(&[(MATERIAL, 2)])),
            Err(Retcode::FAIL)
        );
    }

    #[test]
    fn activate_restarts_a_record_but_refuses_a_finished_one_off() {
        let mut harness = Harness::new();

        assert_eq!(
            activate(&mut harness.world, harness.player, 4242),
            Err(Retcode::FAIL)
        );
        activate(&mut harness.world, harness.player, GIVE_EXACT).unwrap();
        let notify: wire::GivingRecordChangeNotify = harness.only_sent();
        let sent = notify.giving_record.unwrap();
        assert_eq!((sent.giving_id, sent.is_finished), (GIVE_EXACT, false));
        harness
            .world
            .get_mut::<Givings>(harness.player)
            .unwrap()
            .0
            .insert(
                GIVE_EXACT,
                GivingRecord {
                    finished: true,
                    ..GivingRecord::default()
                },
            );

        let again = activate(&mut harness.world, harness.player, GIVE_EXACT);

        assert_eq!(again, Err(Retcode::FAIL));
        assert!(record(&harness, GIVE_EXACT).unwrap().finished);
    }

    #[test]
    fn a_gadget_giving_marks_its_gadget_and_refuses_a_finished_one_off() {
        let mut harness = Harness::new();
        let refused = activate_gadget(&mut harness.world, harness.player, 4242, 133, 5);
        assert_eq!(refused, Err(Retcode::FAIL));
        assert!(harness.sent().is_empty());

        activate_gadget(&mut harness.world, harness.player, GIVE_GADGET, 133, 5).unwrap();

        let notify: wire::GivingRecordChangeNotify = harness.only_sent();
        let sent = notify.giving_record.unwrap();
        let told = (sent.giving_id, sent.is_finished, sent.is_gadget_giving);
        assert_eq!(told, (GIVE_GADGET, false, true));
        assert_eq!((sent.group_id, sent.config_id), (133, 5));
        let gadget = GadgetGiving {
            group_id: 133,
            config_id: 5,
        };
        assert_eq!(record(&harness, GIVE_GADGET).unwrap().gadget, Some(gadget));
        let mut givings = harness.world.get_mut::<Givings>(harness.player).unwrap();
        givings.0.get_mut(&GIVE_GADGET).unwrap().finished = true;

        let again = activate_gadget(&mut harness.world, harness.player, GIVE_GADGET, 133, 6);

        assert_eq!(again, Err(Retcode::FAIL));
        assert_eq!(record(&harness, GIVE_GADGET).unwrap().gadget, Some(gadget));
    }

    #[test]
    fn a_gadget_record_on_a_quest_giving_is_refused_and_a_gadget_giving_keeps_its_gadget() {
        let mut harness = Harness::new();
        ready(&mut harness, 5);
        activate_gadget(&mut harness.world, harness.player, GIVE_EXACT, 133, 5).unwrap();
        activate_gadget(&mut harness.world, harness.player, GIVE_GADGET, 133, 5).unwrap();
        harness.sent();

        assert_eq!(give(&mut harness, GIVE_EXACT, 2).retcode, Retcode::FAIL.0);
        assert_eq!(give(&mut harness, GIVE_GADGET, 1).retcode, Retcode::SUCC.0);

        let finished = record(&harness, GIVE_GADGET).unwrap();
        assert!(finished.finished);
        assert!(finished.gadget.is_some());
    }

    #[test]
    fn a_finished_giving_names_its_gadget_in_the_event() {
        let mut harness = Harness::new();
        ready(&mut harness, 5);
        activate(&mut harness.world, harness.player, GIVE_EXACT).unwrap();
        activate_gadget(&mut harness.world, harness.player, GIVE_GADGET, 133, 5).unwrap();
        harness.clear_events();

        give(&mut harness, GIVE_EXACT, 2);
        give(&mut harness, GIVE_GADGET, 1);

        let gadget = GadgetGiving {
            group_id: 133,
            config_id: 5,
        };
        let finished = harness.finished_givings();
        let named: Vec<_> = finished
            .iter()
            .map(|event| (event.giving_id, event.gadget))
            .collect();
        assert_eq!(named, [(GIVE_EXACT, None), (GIVE_GADGET, Some(gadget))]);
    }

    #[test]
    fn deactivate_drops_the_record_and_says_so() {
        let mut harness = Harness::new();
        activate(&mut harness.world, harness.player, GIVE_EXACT).unwrap();
        harness.sent();

        deactivate(&mut harness.world, harness.player, GIVE_EXACT);

        let notify: wire::GivingRecordChangeNotify = harness.only_sent();
        assert!(notify.is_deactive);
        assert_eq!(record(&harness, GIVE_EXACT), None);
        deactivate(&mut harness.world, harness.player, GIVE_EXACT);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_giving_takes_the_items_and_finishes_the_quest_waiting_on_it() {
        let mut harness = Harness::new();
        ready(&mut harness, 5);
        harness.push(QuestOp::Accept {
            quest: GIVE_QUEST,
            source: AcceptSource::Gm,
            gate: Gate::Skip,
        });
        activate(&mut harness.world, harness.player, GIVE_EXACT).unwrap();
        harness.sent();

        let rsp = give(&mut harness, GIVE_EXACT, 2);

        assert_eq!((rsp.retcode, rsp.giving_id), (Retcode::SUCC.0, GIVE_EXACT));
        let count = open_shen_player_core::item::count(&harness.world, harness.player, MATERIAL);
        assert_eq!(count, 3);
        assert!(record(&harness, GIVE_EXACT).unwrap().finished);
        assert_eq!(
            state(&harness.world, harness.player, GIVE_QUEST),
            QuestState::Finished
        );
        let changes: Vec<wire::GivingRecordChangeNotify> = of(&harness.sent());
        assert_eq!(changes.len(), 1);
    }

    #[test]
    fn a_giving_refuses_in_official_order() {
        let mut harness = Harness::new();
        ready(&mut harness, 1);

        assert_eq!(
            give(&mut harness, GIVE_EXACT, 0).retcode,
            Retcode::ITEM_COUNT_NOT_ENOUGH.0
        );
        assert_eq!(
            give(&mut harness, GIVE_EXACT, 2).retcode,
            Retcode::GIVING_NOT_ACTIVED.0
        );
        activate(&mut harness.world, harness.player, GIVE_EXACT).unwrap();
        assert_eq!(
            give(&mut harness, GIVE_EXACT, 2).retcode,
            Retcode::ITEM_COUNT_NOT_ENOUGH.0
        );
        assert_eq!(
            give(&mut harness, GIVE_EXACT, 1).retcode,
            Retcode::GIVING_ITEM_WRONG.0
        );
        let mut givings = harness.world.get_mut::<Givings>(harness.player).unwrap();
        givings.0.get_mut(&GIVE_EXACT).unwrap().finished = true;
        assert_eq!(
            give(&mut harness, GIVE_EXACT, 1).retcode,
            Retcode::GIVING_IS_FINISHED.0
        );
    }

    #[test]
    fn a_repeated_item_line_is_refused() {
        let mut harness = Harness::new();
        ready(&mut harness, 5);
        activate(&mut harness.world, harness.player, GIVE_EXACT).unwrap();
        let line = wire::ItemParam {
            item_id: MATERIAL.0,
            count: 1,
            ..Default::default()
        };
        let req = wire::ItemGivingReq {
            giving_id: GIVE_EXACT,
            item_param_list: vec![line.clone(), line],
            ..Default::default()
        };

        let ctx = harness.ctx();
        let rsp = on_item_giving(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
    }

    #[test]
    fn item_lines_are_checked_one_at_a_time_in_request_order() {
        let mut harness = Harness::new();
        ready(&mut harness, 5);
        activate(&mut harness.world, harness.player, GIVE_EXACT).unwrap();
        let mut offer = |lines: &[(u32, u32)]| {
            let item_param_list = lines
                .iter()
                .map(|&(item_id, count)| wire::ItemParam {
                    item_id,
                    count,
                    ..Default::default()
                })
                .collect();
            let req = wire::ItemGivingReq {
                giving_id: GIVE_EXACT,
                item_param_list,
                ..Default::default()
            };
            let ctx = harness.ctx();
            on_item_giving(&mut harness.world, &ctx, req).retcode
        };
        let (a, b) = (MATERIAL.0, MATERIAL.0 + 1);

        assert_eq!(offer(&[(a, 0), (a, 5)]), Retcode::ITEM_COUNT_NOT_ENOUGH.0);
        assert_eq!(
            offer(&[(a, 0), (b, 1), (b, 1)]),
            Retcode::ITEM_COUNT_NOT_ENOUGH.0
        );
        assert_eq!(offer(&[(a, 1), (a, 0)]), Retcode::FAIL.0);
    }

    #[test]
    fn a_repeatable_reset_giving_starts_again_and_one_that_keeps_items_is_refused() {
        let mut harness = Harness::new();
        ready(&mut harness, 5);
        activate(&mut harness.world, harness.player, GIVE_RESET).unwrap();
        activate(&mut harness.world, harness.player, GIVE_KEEP).unwrap();

        assert_eq!(give(&mut harness, GIVE_RESET, 1).retcode, Retcode::SUCC.0);
        assert_eq!(give(&mut harness, GIVE_KEEP, 1).retcode, Retcode::FAIL.0);

        assert!(!record(&harness, GIVE_RESET).unwrap().finished);
        assert!(!record(&harness, GIVE_KEEP).unwrap().finished);
    }

    #[test]
    fn the_conds_read_the_record() {
        let mut harness = Harness::new();
        let cond = |kind, params: &[i64]| QuestCond {
            kind: TypeName::Known(kind),
            params: params.to_vec(),
            ..QuestCond::default()
        };
        let actived = cond(QuestCondType::ItemGivingActived, &[i64::from(GIVE_EXACT)]);
        let finished = |group| {
            cond(
                QuestCondType::ItemGivingFinished,
                &[i64::from(GIVE_EXACT), group],
            )
        };
        activate(&mut harness.world, harness.player, GIVE_EXACT).unwrap();
        let held = |harness: &Harness, cond: &QuestCond, eval: fn(&CondCx, &QuestCond) -> bool| {
            let cx = CondCx {
                world: &harness.world,
                player: harness.player,
                quest: GIVE_QUEST,
                main: MainQuestId(1),
            };
            eval(&cx, cond)
        };
        assert!(held(&harness, &actived, item_giving_actived));
        assert!(!held(&harness, &finished(0), item_giving_finished));

        harness
            .world
            .get_mut::<Givings>(harness.player)
            .unwrap()
            .0
            .insert(
                GIVE_EXACT,
                GivingRecord {
                    finished: true,
                    last_group: 12,
                    gadget: None,
                },
            );

        assert!(!held(&harness, &actived, item_giving_actived));
        assert!(held(&harness, &finished(0), item_giving_finished));
        assert!(held(&harness, &finished(12), item_giving_finished));
        assert!(!held(&harness, &finished(11), item_giving_finished));
    }

    #[test]
    fn the_login_burst_lists_every_record() {
        let mut harness = Harness::new();
        activate(&mut harness.world, harness.player, GIVE_EXACT).unwrap();
        activate(&mut harness.world, harness.player, GIVE_RESET).unwrap();
        harness.sent();

        notify_all(&mut harness.world, harness.player);

        let notify: wire::GivingRecordNotify = harness.only_sent();
        let ids: Vec<u32> = notify
            .giving_record_list
            .iter()
            .map(|r| r.giving_id)
            .collect();
        assert_eq!(ids, [GIVE_EXACT, GIVE_RESET]);
    }

    #[test]
    fn the_exec_refuses_only_a_bad_param() {
        let exec = |params: &[&str]| QuestExec {
            kind: TypeName::Known(open_shen_resources::QuestExecType::ActiveItemGiving),
            params: params.iter().map(|param| (*param).into()).collect(),
        };
        let mut harness = Harness::new();
        let mut cx = ExecCx {
            world: &mut harness.world,
            player: harness.player,
            uid: crate::testing::UID,
            quest: GIVE_QUEST,
            main: MainQuestId(933),
        };

        assert!(active_item_giving(&mut cx, &exec(&["4242"])).is_ok());
        assert!(active_item_giving(&mut cx, &exec(&["x"])).is_err());
        assert!(active_item_giving(&mut cx, &exec(&[])).is_err());
        assert!(deactive_item_giving(&mut cx, &exec(&["9301"])).is_ok());
    }
}
