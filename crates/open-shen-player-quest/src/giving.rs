//! Quest item givings: records, the offer check, the request.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{ActionReason, Cost, check_cost, grant_with_stack_limit, pay};
use open_shen_proto::game::{self as wire, ActionReasonType};
use open_shen_resources::{
    GivingGroupRow, GivingMethod, GivingRow, GivingType, QuestCond, QuestCondType, QuestContent,
    QuestExec, Table,
};
use open_shen_types::{ItemCount, ItemId, ItemLimitType, Retcode, Uid};
use tracing::debug;

use crate::cond::CondCx;
use crate::content::{ContentCx, ContentEvent, Step, first_is};
use crate::event::{GadgetGivingChange, GadgetGivingChanged, ItemGivingFinished};
use crate::exec::{ExecCx, ExecError, ExecParams};
use crate::notify::{audience, uid};
use crate::reads::WorldReads;
use crate::tables;
use crate::trigger::{accept_by_cond, update};

/// Giving id to its record, quest and gadget givings alike.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Givings(pub(crate) BTreeMap<u32, GivingRecord>);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct GivingRecord {
    pub finished: bool,
    /// The group a `VAGUE_GROUP` offer matched, else 0.
    pub last_group: u32,
    pub gadget: Option<GadgetGiving>,
}

/// `config_id` and `material_cnt_map`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct GadgetGiving {
    pub group_id: u32,
    pub config_id: u32,
    /// What the offer handed over, returned by `TakeBackGivingItemReq`.
    pub materials: BTreeMap<ItemId, u32>,
}

/// An unknown row or a finished one-off refuses, else it restarts.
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
    let record = record.clone();

    tell(world, player, giving, &record, false);
    accept_by_cond(world, player, QuestCondType::ItemGivingActived, None);

    Ok(())
}

/// No quest accept, and untaken materials refuse a restart.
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
    if let Some(held) = givings.0.get(&giving).filter(|held| held.finished) {
        let untaken = held
            .gadget
            .as_ref()
            .is_some_and(|gadget| !gadget.materials.is_empty());
        if !row.is_repeatable || (row.is_take_back && untaken) {
            return Err(Retcode::FAIL);
        }
    }

    let record = givings.0.entry(giving).or_default();
    record.finished = false;
    record.gadget = Some(GadgetGiving { group_id, config_id, materials: BTreeMap::new() });
    let record = record.clone();

    tell(world, player, giving, &record, false);

    Ok(())
}

/// `None` without the row, for a quest row or without a record.
pub fn gadget_items(world: &World, player: Entity, giving: u32) -> Option<Vec<ItemId>> {
    let data = tables(world);
    let row = data.quest().giving.givings.get(giving)?;
    if row.giving_type != GivingType::Gadget {
        return None;
    }

    let record = world.get::<Givings>(player)?.0.get(&giving)?;
    let Some(gadget) = &record.gadget else {
        return Some(Vec::new());
    };

    Some(gadget.materials.keys().copied().collect())
}

/// Removes a giving and tells the client it is no longer active.
pub fn deactivate(world: &mut World, player: Entity, giving: u32) {
    let mut givings = world.get_mut::<Givings>(player);
    let Some(record) = givings
        .as_mut()
        .and_then(|givings| givings.0.remove(&giving))
    else {
        return;
    };

    let told = GivingRecord { finished: false, gadget: None, ..record };

    tell(world, player, giving, &told, true);
}

/// The offer's method check.
///
/// `Ok` holds the matched group, 0 unless vague.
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
    let offer = offered_items(lines)?;
    let mut record = open_record(world, player, giving)?;

    let data = tables(world);
    let tables = &data.quest().giving;
    let row = tables
        .givings
        .get(giving)
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    if record.gadget.is_some() && row.giving_type != GivingType::Gadget {
        return Err(Retcode::FAIL);
    }

    if (WorldReads::of(world).cur_scene)(world, player).is_none() {
        return Err(Retcode::FAIL);
    }

    let group = settle_offer(world, player, row, &tables.groups, &offer)?;

    record.finished = true;
    record.last_group = group;
    if let Some(gadget) = &mut record.gadget {
        for (&item, &count) in &offer {
            gadget.materials.entry(item).or_insert(count);
        }
    }

    if let Some(mut givings) = world.get_mut::<Givings>(player) {
        givings.0.insert(giving, record.clone());
    }

    announce_finished(world, player, giving, &record);

    if row.giving_type == GivingType::Quest && row.is_repeatable && row.is_reset {
        let _ = activate(world, player, giving);
    }

    Ok(group)
}

/// The player's record of an active giving, refusing one not active or already finished.
fn open_record(world: &World, player: Entity, giving: u32) -> Result<GivingRecord, Retcode> {
    let givings = world.get::<Givings>(player);
    let record = givings.and_then(|givings| givings.0.get(&giving).cloned());
    let record = record.ok_or(Retcode::GIVING_NOT_ACTIVED)?;
    if record.finished {
        return Err(Retcode::GIVING_IS_FINISHED);
    }

    Ok(record)
}

/// Checks the offer against the player's items and the row's method, then takes the items.
///
/// `Ok` holds the matched group. A repeatable giving that keeps its items is refused.
fn settle_offer(
    world: &mut World,
    player: Entity,
    row: &GivingRow,
    groups: &Table<GivingGroupRow>,
    offer: &BTreeMap<ItemId, u32>,
) -> Result<u32, Retcode> {
    let lines = offer
        .iter()
        .map(|(&item, &count)| ItemCount { item, count });
    let cost = Cost(lines.collect());
    let token = check_cost(world, player, &cost, ActionReasonType::ITEM_GIVING);
    let token = token.map_err(|_| Retcode::ITEM_COUNT_NOT_ENOUGH)?;
    let group = check_offer(row, groups, offer)?;

    if row.is_remove_item {
        pay(world, token);
    } else if row.is_repeatable {
        return Err(Retcode::FAIL);
    }

    Ok(group)
}

/// The offered items by id, refusing a repeated id, a zero count or an empty offer.
fn offered_items(lines: &[wire::ItemParam]) -> Result<BTreeMap<ItemId, u32>, Retcode> {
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

    Ok(offer)
}

/// Tells the client, then lets the quests and the world hear the giving finished.
fn announce_finished(world: &mut World, player: Entity, giving: u32, record: &GivingRecord) {
    tell(world, player, giving, record, false);
    accept_by_cond(world, player, QuestCondType::ItemGivingFinished, None);
    update(world, player, ContentEvent::ItemGiving { giving });
    if let Some(uid) = uid(world, player) {
        emit(world, ItemGivingFinished { uid, giving_id: giving });
        if let Some(gadget) = &record.gadget {
            let change = GadgetGivingChange::Finished;
            emit(world, gadget_change(uid, giving, gadget, change));
        }
    }
}

pub(crate) fn on_take_back(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::TakeBackGivingItemReq,
) -> wire::TakeBackGivingItemRsp {
    let taken = take_back(world, ctx.player, req.giving_id);

    wire::TakeBackGivingItemRsp {
        retcode: taken.err().unwrap_or(Retcode::SUCC).0,
        giving_id: req.giving_id,
        ..Default::default()
    }
}

/// Every refusal is `FAIL`, and the record stays finished.
fn take_back(world: &mut World, player: Entity, giving: u32) -> Result<(), Retcode> {
    let data = tables(world);
    let row = data
        .quest()
        .giving
        .givings
        .get(giving)
        .ok_or(Retcode::FAIL)?;
    if !row.is_take_back {
        return Err(Retcode::FAIL);
    }

    let givings = world.get::<Givings>(player);
    let record = givings.and_then(|givings| givings.0.get(&giving));
    let record = record.ok_or(Retcode::FAIL)?;
    let gadget = record.gadget.as_ref().ok_or(Retcode::FAIL)?;
    let empty = gadget.materials.is_empty();
    if row.giving_type != GivingType::Gadget || !record.finished || empty {
        return Err(Retcode::FAIL);
    }

    if (WorldReads::of(world).cur_scene)(world, player).is_none() {
        return Err(Retcode::FAIL);
    }

    let mut givings = world.get_mut::<Givings>(player).ok_or(Retcode::FAIL)?;
    let gadget = givings
        .0
        .get_mut(&giving)
        .and_then(|record| record.gadget.as_mut());
    let gadget = gadget.ok_or(Retcode::FAIL)?;
    let materials = std::mem::take(&mut gadget.materials);
    let taken = gadget.clone();
    if let Some(uid) = uid(world, player) {
        let change = GadgetGivingChange::TakenBack;
        emit(world, gadget_change(uid, giving, &taken, change));
    }

    let items: Vec<ItemCount> = materials
        .into_iter()
        .map(|(item, count)| ItemCount { item, count })
        .collect();
    let reason = ActionReason::limited(
        ActionReasonType::GIVING_TAKE_BACK,
        ItemLimitType::GIVING_TAKE_BACK,
    );
    grant_with_stack_limit(world, player, &items, reason);

    Ok(())
}

fn gadget_change(
    uid: Uid,
    giving: u32,
    gadget: &GadgetGiving,
    change: GadgetGivingChange,
) -> GadgetGivingChanged {
    GadgetGivingChanged {
        uid,
        giving_id: giving,
        group_id: gadget.group_id,
        config_id: gadget.config_id,
        change,
    }
}

fn tell(world: &mut World, player: Entity, giving: u32, record: &GivingRecord, is_deactive: bool) {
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

fn record_proto(giving: u32, record: &GivingRecord) -> wire::GivingRecord {
    let mut proto = wire::GivingRecord {
        giving_id: giving,
        is_finished: record.finished,
        last_group_id: record.last_group,
        ..Default::default()
    };

    if let Some(gadget) = &record.gadget {
        let materials = gadget
            .materials
            .iter()
            .map(|(item, &count)| (item.0, count));
        proto.is_gadget_giving = true;
        proto.group_id = gadget.group_id;
        proto.config_id = gadget.config_id;
        proto.material_count_map = materials.clone().collect();
        proto.material_cnt_map = materials.collect();
    }

    proto
}

fn record(cx: &CondCx, cond: &QuestCond) -> Option<GivingRecord> {
    let giving = u32::try_from(*cond.params.first()?).ok()?;
    let givings = cx.world.get::<Givings>(cx.player)?;

    givings.0.get(&giving).cloned()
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

/// What the activation answers is ignored.
///
/// Only a bad param fails the exec.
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

/// Sends every giving record.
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
            .map(|(&id, record)| record_proto(id, record))
            .collect(),
        ..Default::default()
    };

    send(world, Recipient::Player(uid), notify);
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::item::{ActionReason, grant};
    use open_shen_resources::{QuestExecType, TypeName};
    use open_shen_types::{MainQuestId, SceneId, Vec3};

    use super::*;
    use crate::api::state;
    use crate::cond::CONDS;
    use crate::gate::Gate;
    use crate::gate::handler::Handlers;
    use crate::ops::{AcceptSource, QuestOp};
    use crate::state::QuestState;
    use crate::testing::{
        GIVE_EXACT, GIVE_GADGET, GIVE_KEEP, GIVE_QUEST, GIVE_RESET, Harness, MATERIAL, UID, of,
    };

    const OTHER: ItemId = ItemId(100306);
    const GADGET_GROUP: u32 = 199001018;
    const GADGET_CONFIG: u32 = 18001;

    fn row(method: GivingMethod, groups: Vec<u32>, count: u32) -> GivingRow {
        GivingRow {
            id: 1,
            giving_method: method,
            exact_items: vec![ItemCount { item: MATERIAL, count: 2 }],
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
            cur_scene: |_, _| Some(SceneId(3)),
            ..WorldReads::default()
        });

        let handlers = Handlers {
            conds: CONDS,
            ..*harness.world.resource::<Handlers>()
        };

        harness.world.insert_resource(handlers);
        if held > 0 {
            let items = [ItemCount { item: MATERIAL, count: held }];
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
        givings.0.get(&giving).cloned()
    }

    fn gadget(harness: &Harness, giving: u32) -> Option<GadgetGiving> {
        record(harness, giving).and_then(|record| record.gadget)
    }

    fn set(harness: &mut Harness, giving: u32, record: GivingRecord) {
        let mut givings = harness.world.get_mut::<Givings>(harness.player).unwrap();
        givings.0.insert(giving, record);
    }

    fn finished_gadget(materials: &[(ItemId, u32)]) -> GivingRecord {
        GivingRecord {
            finished: true,
            last_group: 0,
            gadget: Some(GadgetGiving {
                group_id: GADGET_GROUP,
                config_id: GADGET_CONFIG,
                materials: materials.iter().copied().collect(),
            }),
        }
    }

    fn activate_gadget_here(harness: &mut Harness, giving: u32) -> Result<(), Retcode> {
        let player = harness.player;
        activate_gadget(
            &mut harness.world,
            player,
            giving,
            GADGET_GROUP,
            GADGET_CONFIG,
        )
    }

    fn take(harness: &mut Harness, giving: u32) -> i32 {
        let req = wire::TakeBackGivingItemReq { giving_id: giving, ..Default::default() };
        let ctx = harness.ctx();
        let rsp = on_take_back(&mut harness.world, &ctx, req);
        harness.settle();
        assert_eq!(rsp.giving_id, giving);

        rsp.retcode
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
                GivingRecord { finished: true, ..GivingRecord::default() },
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

        activate_gadget(&mut harness.world, harness.player, GIVE_EXACT, 133, 5).unwrap();

        let notify: wire::GivingRecordChangeNotify = harness.only_sent();
        let sent = notify.giving_record.unwrap();
        let told = (sent.giving_id, sent.is_finished, sent.is_gadget_giving);
        assert_eq!(told, (GIVE_EXACT, false, true));
        assert_eq!((sent.group_id, sent.config_id), (133, 5));
        let marked = GadgetGiving {
            group_id: 133,
            config_id: 5,
            materials: BTreeMap::new(),
        };

        assert_eq!(gadget(&harness, GIVE_EXACT), Some(marked.clone()));
        let mut givings = harness.world.get_mut::<Givings>(harness.player).unwrap();
        givings.0.get_mut(&GIVE_EXACT).unwrap().finished = true;

        let again = activate_gadget(&mut harness.world, harness.player, GIVE_EXACT, 133, 6);

        assert_eq!(again, Err(Retcode::FAIL));
        assert_eq!(gadget(&harness, GIVE_EXACT), Some(marked));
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
    fn a_giving_during_an_unanswered_entry_is_taken_in_the_old_scene() {
        let mut harness = Harness::new();
        ready(&mut harness, 5);
        harness.world.insert_resource(WorldReads {
            cur_scene: |_, _| Some(SceneId(3)),
            ..WorldReads::default()
        });

        activate(&mut harness.world, harness.player, GIVE_EXACT).unwrap();

        let rsp = give(&mut harness, GIVE_EXACT, 2);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
    }

    #[test]
    fn a_giving_refuses_in_check_order() {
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
                .map(|&(item_id, count)| wire::ItemParam { item_id, count, ..Default::default() })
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
                    ..GivingRecord::default()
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
            kind: TypeName::Known(QuestExecType::ActiveItemGiving),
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

    #[test]
    fn activate_gadget_starts_a_gadget_record_and_says_so() {
        let mut harness = Harness::new();

        assert_eq!(activate_gadget_here(&mut harness, 4242), Err(Retcode::FAIL));
        activate_gadget_here(&mut harness, GIVE_GADGET).unwrap();

        let notify: wire::GivingRecordChangeNotify = harness.only_sent();
        let sent = notify.giving_record.unwrap();
        assert!(sent.is_gadget_giving && !sent.is_finished);
        let ids = (sent.giving_id, sent.group_id, sent.config_id);
        assert_eq!(ids, (GIVE_GADGET, GADGET_GROUP, GADGET_CONFIG));
        assert_eq!(
            gadget(&harness, GIVE_GADGET),
            Some(GadgetGiving {
                group_id: GADGET_GROUP,
                config_id: GADGET_CONFIG,
                materials: BTreeMap::new(),
            })
        );
    }

    #[test]
    fn activate_gadget_refuses_a_finished_one_off_and_materials_not_taken_back() {
        let mut harness = Harness::new();
        set(&mut harness, GIVE_EXACT, finished_gadget(&[]));
        set(&mut harness, GIVE_GADGET, finished_gadget(&[(MATERIAL, 1)]));

        assert_eq!(
            activate_gadget_here(&mut harness, GIVE_EXACT),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            activate_gadget_here(&mut harness, GIVE_GADGET),
            Err(Retcode::FAIL)
        );
        set(&mut harness, GIVE_GADGET, finished_gadget(&[]));
        let player = harness.player;
        let restarted = activate_gadget(&mut harness.world, player, GIVE_GADGET, 7, 9);

        assert_eq!(restarted, Ok(()));
        assert!(!record(&harness, GIVE_GADGET).unwrap().finished);
        let held = gadget(&harness, GIVE_GADGET).unwrap();
        assert_eq!((held.group_id, held.config_id), (7, 9));
    }

    #[test]
    fn a_gadget_giving_keeps_the_offer_and_tells_its_group() {
        let mut harness = Harness::new();
        ready(&mut harness, 5);
        activate_gadget_here(&mut harness, GIVE_GADGET).unwrap();
        harness.sent();
        harness.clear_events();

        let rsp = give(&mut harness, GIVE_GADGET, 1);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        let held = gadget(&harness, GIVE_GADGET).unwrap();
        assert_eq!(held.materials, BTreeMap::from([(MATERIAL, 1)]));
        let changes: Vec<wire::GivingRecordChangeNotify> = of(&harness.sent());
        let sent = changes[0].giving_record.clone().unwrap();
        assert_eq!(sent.material_count_map.get(&MATERIAL.0), Some(&1));
        assert_eq!(
            harness.gadget_givings(),
            [GadgetGivingChanged {
                uid: UID,
                giving_id: GIVE_GADGET,
                group_id: GADGET_GROUP,
                config_id: GADGET_CONFIG,
                change: GadgetGivingChange::Finished,
            }]
        );
    }

    #[test]
    fn a_deactivated_gadget_giving_is_told_without_its_gadget() {
        let mut harness = Harness::new();
        set(&mut harness, GIVE_GADGET, finished_gadget(&[(MATERIAL, 1)]));

        deactivate(&mut harness.world, harness.player, GIVE_GADGET);

        let notify: wire::GivingRecordChangeNotify = harness.only_sent();
        let sent = notify.giving_record.unwrap();
        assert!(notify.is_deactive);
        assert!(!sent.is_gadget_giving);
        assert!(sent.material_count_map.is_empty());
    }

    #[test]
    fn a_gadget_record_on_a_quest_row_is_refused() {
        let mut harness = Harness::new();
        ready(&mut harness, 5);
        activate_gadget_here(&mut harness, GIVE_EXACT).unwrap();

        assert_eq!(give(&mut harness, GIVE_EXACT, 2).retcode, Retcode::FAIL.0);
        assert!(!record(&harness, GIVE_EXACT).unwrap().finished);
    }

    #[test]
    fn take_back_refuses_anything_but_a_finished_gadget_giving_holding_materials() {
        let mut harness = Harness::new();
        ready(&mut harness, 5);

        assert_eq!(take(&mut harness, 4242), Retcode::FAIL.0);
        set(&mut harness, GIVE_EXACT, finished_gadget(&[(MATERIAL, 1)]));
        assert_eq!(take(&mut harness, GIVE_EXACT), Retcode::FAIL.0);
        assert_eq!(take(&mut harness, GIVE_GADGET), Retcode::FAIL.0);
        let quest_record = GivingRecord { finished: true, ..GivingRecord::default() };
        set(&mut harness, GIVE_GADGET, quest_record);
        assert_eq!(take(&mut harness, GIVE_GADGET), Retcode::FAIL.0);
        activate_gadget_here(&mut harness, GIVE_GADGET).unwrap();
        assert_eq!(take(&mut harness, GIVE_GADGET), Retcode::FAIL.0);
        set(&mut harness, GIVE_GADGET, finished_gadget(&[]));
        assert_eq!(take(&mut harness, GIVE_GADGET), Retcode::FAIL.0);
    }

    #[test]
    fn take_back_returns_the_materials_and_tells_the_group() {
        let mut harness = Harness::new();
        ready(&mut harness, 5);
        activate_gadget_here(&mut harness, GIVE_GADGET).unwrap();
        give(&mut harness, GIVE_GADGET, 1);
        harness.sent();
        harness.clear_events();

        assert_eq!(take(&mut harness, GIVE_GADGET), Retcode::SUCC.0);

        let count = open_shen_player_core::item::count(&harness.world, harness.player, MATERIAL);
        assert_eq!(count, 5);
        assert!(record(&harness, GIVE_GADGET).unwrap().finished);
        assert!(gadget(&harness, GIVE_GADGET).unwrap().materials.is_empty());
        let changes: Vec<wire::GivingRecordChangeNotify> = of(&harness.sent());
        assert!(changes.is_empty());
        let heard = harness.gadget_givings();
        assert_eq!(heard.len(), 1);
        assert_eq!(heard[0].change, GadgetGivingChange::TakenBack);
        assert_eq!(activate_gadget_here(&mut harness, GIVE_GADGET), Ok(()));
    }

    #[test]
    fn gadget_items_lists_a_gadget_rows_materials_in_item_order() {
        let mut harness = Harness::new();
        let items =
            |harness: &Harness, giving| gadget_items(&harness.world, harness.player, giving);

        assert_eq!(items(&harness, 4242), None);
        assert_eq!(items(&harness, GIVE_GADGET), None);
        activate_gadget_here(&mut harness, GIVE_EXACT).unwrap();
        assert_eq!(items(&harness, GIVE_EXACT), None);
        activate_gadget_here(&mut harness, GIVE_GADGET).unwrap();
        assert_eq!(items(&harness, GIVE_GADGET), Some(Vec::new()));
        set(
            &mut harness,
            GIVE_GADGET,
            finished_gadget(&[(OTHER, 1), (MATERIAL, 2)]),
        );

        assert_eq!(items(&harness, GIVE_GADGET), Some(vec![MATERIAL, OTHER]));
    }
}
