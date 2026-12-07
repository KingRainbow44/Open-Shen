//! Combine and conversion at the alchemy table.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar;
use open_shen_player_core::basic::{self, open_state::OpenStateId};
use open_shen_player_core::item::{self, ActionReason, Cost};
use open_shen_proto::game::{
    ActionReasonType, CombineDataNotify, CombineFormulaDataNotify, CombineReq, CombineRsp,
    MarkNewType, Retcode,
};
use open_shen_resources::{CombineRow, CombineUnlockMethod, RecipeType, ResourcePack};
use open_shen_types::{Guid, ItemCount, ItemId, ItemLimitType, QuestId};
use tracing::warn;

use crate::cook::item_params;
use crate::life::LifeEffect;
use crate::watchers::{self, CombineReport};
use crate::{roll, unlock};

pub const OPEN_STATE: OpenStateId = OpenStateId(30);
const MORA: ItemId = ItemId(202);
/// `FLT_EPSILON` is added before truncating the returned share.
const RETURN_EPSILON: f32 = 1.192_092_9e-7;

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct UnlockedCombines(pub BTreeSet<u32>);

/// The quest glue installs them, else none open.
#[derive(Resource, Clone, Copy)]
pub struct CombineQuestReads {
    pub started: fn(&World, Entity, QuestId) -> bool,
    pub ended: fn(&World, Entity, QuestId) -> bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Combined {
    pub cost: Vec<ItemCount>,
    pub result: Vec<ItemCount>,
    pub random: Vec<ItemCount>,
    pub returned: Vec<ItemCount>,
    pub extra: Vec<ItemCount>,
}

pub fn is_unlocked(world: &World, player: Entity, row: &CombineRow) -> bool {
    row.is_default_show
        || world
            .get::<UnlockedCombines>(player)
            .is_some_and(|unlocked| unlocked.0.contains(&row.combine_id))
        || unlocked_by_quest(world, player, row)
}

/// A `QUEST` combine is open from its start step until its end step.
fn unlocked_by_quest(world: &World, player: Entity, row: &CombineRow) -> bool {
    let Some((start, end)) = quest_steps(row) else {
        return false;
    };

    let Some(reads) = world.get_resource::<CombineQuestReads>() else {
        return false;
    };

    (reads.started)(world, player, start) && !(reads.ended)(world, player, end)
}

/// A `QUEST` row's start and end steps.
///
/// Those are the only two params read.
fn quest_steps(row: &CombineRow) -> Option<(QuestId, QuestId)> {
    if row.unlock_method != Some(CombineUnlockMethod::Quest) {
        return None;
    }

    let [start, end] = row.unlock_param.as_slice() else {
        return None;
    };

    Some((
        QuestId(start.trim().parse().ok()?),
        QuestId(end.trim().parse().ok()?),
    ))
}

/// Rows opened by `quest` are sent unlocked and new.
pub fn on_quest_accepted(world: &mut World, player: Entity, quest: QuestId) {
    let data = world.resource::<GameData>().0.clone();
    let opened = data
        .craft()
        .combines
        .iter()
        .filter(|row| quest_steps(row).is_some_and(|(start, _)| start == quest));
    for row in opened {
        let formula = CombineFormulaDataNotify {
            combine_id: row.combine_id,
            is_locked: false,
            ..CombineFormulaDataNotify::default()
        };
        unlock::send_to(world, player, formula);
        let mark = unlock::mark_new(MarkNewType::COMBINE, row.combine_id);
        unlock::send_to(world, player, mark);
    }
}

/// Rows closed by `quest` are sent locked.
pub fn on_quest_ended(world: &mut World, player: Entity, quest: QuestId) {
    lock_closed_by(world, player, |_, end| end == quest);
}

/// Rows whose end step `in_parent` holds are sent locked.
pub fn on_parent_quest_ended(
    world: &mut World,
    player: Entity,
    in_parent: impl Fn(&World, QuestId) -> bool,
) {
    lock_closed_by(world, player, in_parent);
}

fn lock_closed_by(world: &mut World, player: Entity, closes: impl Fn(&World, QuestId) -> bool) {
    let data = world.resource::<GameData>().0.clone();
    let closed: Vec<u32> = data
        .craft()
        .combines
        .iter()
        .filter(|row| quest_steps(row).is_some_and(|(_, end)| closes(world, end)))
        .map(|row| row.combine_id)
        .collect();

    for combine_id in closed {
        let formula = CombineFormulaDataNotify {
            combine_id,
            is_locked: true,
            ..CombineFormulaDataNotify::default()
        };
        unlock::send_to(world, player, formula);
    }
}

/// Checks run in a fixed order, each with its own retcode.
pub fn combine(world: &mut World, player: Entity, req: &CombineReq) -> Result<Combined, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let (chosen, row) = check_request(world, player, req, &data)?;
    let count = req.combine_count;

    // Step 1: Work out the unit amounts, then the life effects and the drop.
    let mut unit_cost = BTreeMap::new();
    for line in &row.material_items {
        roll::add(&mut unit_cost, line.item, line.count);
    }

    let mut unit_result = BTreeMap::new();
    if row.result_item_id.0 != 0 {
        roll::add(&mut unit_result, row.result_item_id, row.result_item_count);
    }

    let LifeBonus { extra, returned } =
        life_bonus(world, chosen, row, count, &unit_cost, &unit_result)?;
    let random = roll_drop_lines(world, player, row, count)?;

    // Step 2: Price the combine and check it.
    let cost = price(row, count, &unit_cost, &returned);
    let reason = match row.recipe_type {
        RecipeType::Convert => ActionReasonType::CONVERT,
        _ => ActionReasonType::COMBINE,
    };

    let paid = item::check_cost(world, player, &Cost(cost), reason)?;

    // Step 3: Pay, grant and report.
    let mut granted = BTreeMap::new();
    for (&item, &unit) in &unit_result {
        roll::add(&mut granted, item, unit.saturating_mul(count));
    }

    for map in [&random, &extra] {
        for (&item, &count) in map {
            roll::add(&mut granted, item, count);
        }
    }

    let granted = roll::lines(&granted);
    item::check_grant(world, player, &granted, ActionReason::new(reason))?;
    item::pay(world, paid);
    item::grant(world, player, &granted, ActionReason::new(reason));

    let report = CombineReport { count, combine_type: row.combine_type };
    watchers::combined(world, player, &report);

    Ok(Combined {
        cost: roll::lines(&unit_cost),
        result: roll::lines(&unit_result),
        random: roll::lines(&random),
        returned: roll::lines(&returned),
        extra: roll::lines(&extra),
    })
}

fn check_request<'a>(
    world: &World,
    player: Entity,
    req: &CombineReq,
    data: &'a ResourcePack,
) -> Result<(Entity, &'a CombineRow), Retcode> {
    if !basic::is_open(world, player, OPEN_STATE) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }

    if req.combine_count == 0 {
        return Err(Retcode::FAIL);
    }

    let Some(chosen) = avatar::by_guid(world, player, Guid(req.avatar_guid)) else {
        return Err(Retcode::CAN_NOT_FIND_AVATAR);
    };

    let Some(row) = data.craft().combines.get(req.combine_id) else {
        return Err(Retcode::NOT_FOUND_CONFIG);
    };

    if basic::level(world, player) < row.player_level {
        return Err(Retcode::PLAYER_LEVEL_LESS_THAN);
    }

    if !is_unlocked(world, player, row) {
        return Err(Retcode::COMBINE_IS_LOCKED);
    }

    Ok((chosen, row))
}

fn roll_drop_lines(
    world: &mut World,
    player: Entity,
    row: &CombineRow,
    count: u32,
) -> Result<BTreeMap<ItemId, u32>, Retcode> {
    let mut random = BTreeMap::new();
    if row.drop_id.0 == 0 {
        return Ok(random);
    }

    let level = basic::level(world, player);
    let limit = ItemLimitType::NONE;
    let dropped =
        item::roll_drop(world, player, row.drop_id, count, level, limit).map_err(|error| {
            warn!("combine {} drop not rolled: {error}", row.combine_id);
            Retcode::FAIL
        })?;
    for line in dropped {
        roll::add(&mut random, line.item, line.count);
    }

    Ok(random)
}

fn price(
    row: &CombineRow,
    count: u32,
    unit_cost: &BTreeMap<ItemId, u32>,
    returned: &BTreeMap<ItemId, u32>,
) -> Vec<ItemCount> {
    let mut cost = Vec::new();
    for (&item, &unit) in unit_cost {
        let total = unit.saturating_mul(count);
        let back = returned.get(&item).copied().unwrap_or(0);
        if total > back {
            cost.push(ItemCount { item, count: total - back });
        }
    }

    let scoin = row.scoin_cost.saturating_mul(count);
    if scoin > 0 {
        cost.push(ItemCount { item: MORA, count: scoin });
    }

    cost
}

/// The extra output and returned materials the avatar's life effects add to a combine.
struct LifeBonus {
    extra: BTreeMap<ItemId, u32>,
    returned: BTreeMap<ItemId, u32>,
}

fn life_bonus(
    world: &mut World,
    chosen: Entity,
    row: &CombineRow,
    count: u32,
    unit_cost: &BTreeMap<ItemId, u32>,
    unit_result: &BTreeMap<ItemId, u32>,
) -> Result<LifeBonus, Retcode> {
    let mut extra = BTreeMap::new();
    let mut returned = BTreeMap::new();
    for (_, effect) in crate::life::effects_of(world, chosen) {
        let rng = world.resource_mut::<WorldRng>().into_inner();
        match effect {
            LifeEffect::CombineMultiplyOutput { probability_per_10000, combine_types, ratio }
                if combine_types.contains(&row.combine_type) =>
            {
                let hits = roll::binomial(rng, count, f64::from(probability_per_10000) / 10000.0);
                for (&item, &unit) in unit_result {
                    let per_hit = (unit as f32 * ratio).max(1.0);
                    roll::add(&mut extra, item, (hits as f32 * per_hit) as u32);
                }
            }
            LifeEffect::CombineReturnMaterial { probability_per_10000, combine_types, ratio }
                if combine_types.contains(&row.combine_type) =>
            {
                let batch = roll::binomial(rng, count, f64::from(probability_per_10000) / 10000.0);
                let Some(back) = return_share(unit_cost, batch, ratio, rng) else {
                    warn!("combine return ratio {ratio} is outside 0..=1");
                    return Err(Retcode::FAIL);
                };
                for (item, back) in back {
                    roll::add(&mut returned, item, back);
                }
            }
            _ => {}
        }
    }

    Ok(LifeBonus { extra, returned })
}

/// Leftover units go by remainder weight.
pub fn return_share(
    cost: &BTreeMap<ItemId, u32>,
    batch: u32,
    ratio: f32,
    rng: &mut WorldRng,
) -> Option<BTreeMap<ItemId, u32>> {
    if !(0.0..=1.0).contains(&ratio) {
        return None;
    }

    let total: u32 = cost
        .values()
        .fold(0, |sum, count| sum.saturating_add(*count));
    if total == 0 || batch == 0 {
        return Some(BTreeMap::new());
    }

    let share = ratio * total as f32 + RETURN_EPSILON;
    let to_return = if share >= 1.0 {
        (share as u32).saturating_mul(batch)
    } else {
        batch
    };

    let mut back = BTreeMap::new();
    let mut weights = Vec::new();
    let mut given: u64 = 0;
    for (&item, &count) in cost {
        let scaled = u64::from(to_return) * u64::from(count);
        let whole = (scaled / u64::from(total)) as u32;
        back.insert(item, whole);
        weights.push((item, (scaled % u64::from(total)) as u32));
        given += u64::from(whole);
    }

    for _ in 0..cost.len() {
        let total_weight: u32 = weights.iter().map(|(_, weight)| weight).sum();
        if given >= u64::from(to_return) || total_weight == 0 {
            break;
        }

        let mut pick = rng.range(1..=total_weight);
        for (item, weight) in &mut weights {
            if pick <= *weight {
                *back.entry(*item).or_default() += 1;
                *weight = 0;
                given += 1;
                break;
            }

            pick -= *weight;
        }
    }

    back.retain(|_, count| *count > 0);

    Some(back)
}

/// Every combine `isUnlocked` passes.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let combine_id_list = data
        .craft()
        .combines
        .iter()
        .filter(|row| is_unlocked(world, player, row))
        .map(|row| row.combine_id)
        .collect();
    let notify = CombineDataNotify { combine_id_list, ..CombineDataNotify::default() };
    send(world, Recipient::Player(uid), notify);
}

pub(crate) fn on_combine(world: &mut World, ctx: &HandlerCtx, req: CombineReq) -> CombineRsp {
    let echo = CombineRsp {
        combine_id: req.combine_id,
        combine_count: req.combine_count,
        avatar_guid: req.avatar_guid,
        ..CombineRsp::default()
    };
    match combine(world, ctx.player, &req) {
        Ok(combined) => CombineRsp {
            cost_item_list: item_params(&combined.cost),
            result_item_list: item_params(&combined.result),
            total_random_item_list: item_params(&combined.random),
            total_return_item_list: item_params(&combined.returned),
            total_extra_item_list: item_params(&combined.extra),
            ..echo
        },
        Err(retcode) => CombineRsp { retcode: retcode.0, ..echo },
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use open_shen_ecs::prelude::ObjectGuid;
    use open_shen_player_core::basic::open_state;
    use open_shen_proto::game::{ItemAddHintNotify, MarkNewNotify};
    use open_shen_resources::WatcherTriggerType;
    use open_shen_types::AvatarId;

    use super::*;
    use crate::testing::*;

    fn guid(harness: &Harness, avatar_id: AvatarId) -> u64 {
        let avatar = avatar::by_id(&harness.world, harness.player, avatar_id).unwrap();
        harness.world.get::<ObjectGuid>(avatar).unwrap().0.0
    }

    fn req(
        harness: &Harness,
        combine_id: u32,
        combine_count: u32,
        avatar_id: AvatarId,
    ) -> CombineReq {
        CombineReq {
            combine_id,
            combine_count,
            avatar_guid: guid(harness, avatar_id),
            ..CombineReq::default()
        }
    }

    /// The quest steps a test has started and ended, read by the installed `CombineQuestReads`.
    #[derive(Component, Default)]
    struct Steps {
        started: BTreeSet<QuestId>,
        ended: BTreeSet<QuestId>,
    }

    fn with_steps(harness: &mut Harness, started: &[QuestId], ended: &[QuestId]) {
        let steps = Steps {
            started: started.iter().copied().collect(),
            ended: ended.iter().copied().collect(),
        };
        harness.world.entity_mut(harness.player).insert(steps);
        harness.world.insert_resource(CombineQuestReads {
            started: |world, player, quest| {
                world
                    .get::<Steps>(player)
                    .is_some_and(|steps| steps.started.contains(&quest))
            },
            ended: |world, player, quest| {
                world
                    .get::<Steps>(player)
                    .is_some_and(|steps| steps.ended.contains(&quest))
            },
        });
    }

    fn ready() -> Harness {
        let mut harness = Harness::new();
        open_state::set(&mut harness.world, harness.player, OPEN_STATE_COMBINE, 1);
        harness.give(RICE, 100);
        harness.give(MORA, 1000);

        harness
    }

    #[test]
    fn combining_pays_materials_and_mora_and_grants_the_result() {
        let mut harness = ready();
        let request = req(&harness, COMBINE, 3, COOK);

        let combined = combine(&mut harness.world, harness.player, &request).unwrap();

        assert_eq!(combined.cost, [line(RICE, 2)]);
        assert_eq!(combined.result, [line(FLOUR, 1)]);
        assert_eq!(harness.count(RICE), 94);
        assert_eq!(harness.count(MORA), 985);
        assert_eq!(harness.count(FLOUR), 3);
    }

    #[test]
    fn a_zero_count_and_an_unknown_avatar_are_refused_in_check_order() {
        let mut harness = ready();
        let zero = req(&harness, 42, 0, COOK);
        let stranger = CombineReq { avatar_guid: 1, ..req(&harness, 42, 1, COOK) };
        let unknown = req(&harness, 42, 1, COOK);

        assert_eq!(
            combine(&mut harness.world, harness.player, &zero),
            Err(Retcode::FAIL)
        );
        assert_eq!(
            combine(&mut harness.world, harness.player, &stranger),
            Err(Retcode::CAN_NOT_FIND_AVATAR)
        );
        assert_eq!(
            combine(&mut harness.world, harness.player, &unknown),
            Err(Retcode::NOT_FOUND_CONFIG)
        );
    }

    #[test]
    fn talents_multiply_the_output_and_return_half_the_materials() {
        let mut harness = ready();
        let request = req(&harness, COMBINE, 2, DOUBLER);

        let combined = combine(&mut harness.world, harness.player, &request).unwrap();

        assert_eq!(combined.extra, [line(FLOUR, 2)]);
        assert_eq!(combined.returned, [line(RICE, 2)]);
        assert_eq!(harness.count(FLOUR), 4);
        assert_eq!(harness.count(RICE), 98);
    }

    #[test]
    fn a_convert_row_grants_with_the_convert_reason() {
        let mut harness = ready();
        let request = req(&harness, CONVERT, 1, COOK);

        combine(&mut harness.world, harness.player, &request).unwrap();
        harness.settle();

        let [hint] = harness.sent_of::<ItemAddHintNotify>().try_into().unwrap();
        assert_eq!(hint.reason, ActionReasonType::CONVERT.0 as u32);
    }

    #[test]
    fn a_drop_only_convert_grants_only_the_dropped_items() {
        let mut harness = ready();
        let request = req(&harness, DROP_CONVERT, 2, DOUBLER);

        let combined = combine(&mut harness.world, harness.player, &request).unwrap();

        assert!(combined.result.is_empty());
        assert!(combined.extra.is_empty());
        assert_eq!(combined.random, [line(DROPPED_DISH, 2)]);
        assert_eq!(harness.count(DROPPED_DISH), 2);
    }

    #[test]
    fn a_huge_count_with_a_talented_avatar_is_refused_without_paying() {
        let mut harness = ready();
        let request = req(&harness, COMBINE, u32::MAX, NO_COOK);
        let started = Instant::now();

        let result = combine(&mut harness.world, harness.player, &request);

        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(result.is_err());
        assert_eq!(harness.count(RICE), 100);
    }

    #[test]
    fn a_closed_alchemy_table_is_refused() {
        let mut harness = Harness::new();
        let request = req(&harness, COMBINE, 1, COOK);

        let result = combine(&mut harness.world, harness.player, &request);

        assert_eq!(result, Err(Retcode::OPEN_STATE_NOT_OPEN));
    }

    #[test]
    fn return_share_splits_by_cost_share_and_draws_the_remainders() {
        let mut rng = WorldRng::from_seed(5);
        let cost = BTreeMap::from([(RICE, 3), (FLOUR, 1)]);

        let half = return_share(&cost, 2, 0.5, &mut rng).unwrap();
        let tiny = return_share(&cost, 1, 0.1, &mut rng).unwrap();

        assert_eq!(half, BTreeMap::from([(RICE, 3), (FLOUR, 1)]));
        assert_eq!(tiny.values().sum::<u32>(), 1);
        assert_eq!(return_share(&cost, 1, 1.5, &mut rng), None);
    }

    #[test]
    fn a_combine_counts_once_toward_do_combine() {
        let mut harness = ready();
        let watcher = harness.watch(1, WatcherTriggerType::DoCombine, ["", ""]);
        let request = req(&harness, COMBINE, 3, COOK);

        combine(&mut harness.world, harness.player, &request).unwrap();

        assert_eq!(harness.watched(watcher), 1);
    }

    #[test]
    fn combine_item_counts_the_combined_items_of_its_type() {
        let mut harness = ready();
        let own_type = harness.watch(1, WatcherTriggerType::CombineItem, ["1", ""]);
        let other_type = harness.watch(2, WatcherTriggerType::CombineItem, ["2", ""]);
        let request = req(&harness, COMBINE, 3, COOK);

        combine(&mut harness.world, harness.player, &request).unwrap();

        assert_eq!(harness.watched(own_type), 3);
        assert_eq!(harness.watched(other_type), 0);
    }

    #[test]
    fn a_quest_combine_is_open_from_its_start_step_until_its_end_step() {
        let mut harness = ready();
        let request = req(&harness, QUEST_COMBINE, 1, COOK);
        let attempt = |harness: &mut Harness, started: &[QuestId], ended: &[QuestId]| {
            with_steps(harness, started, ended);
            combine(&mut harness.world, harness.player, &request).map(|_| ())
        };

        let before = attempt(&mut harness, &[], &[]);
        let during = attempt(&mut harness, &[QUEST_START], &[]);
        let after = attempt(&mut harness, &[QUEST_START], &[QUEST_END]);

        assert_eq!(before, Err(Retcode::COMBINE_IS_LOCKED));
        assert_eq!(during, Ok(()));
        assert_eq!(after, Err(Retcode::COMBINE_IS_LOCKED));
    }

    #[test]
    fn a_quest_combine_stays_locked_without_quest_reads() {
        let mut harness = ready();
        let request = req(&harness, QUEST_COMBINE, 1, COOK);

        let result = combine(&mut harness.world, harness.player, &request);

        assert_eq!(result, Err(Retcode::COMBINE_IS_LOCKED));
    }

    #[test]
    fn the_login_data_lists_a_quest_combine_only_while_open() {
        let mut harness = ready();
        let listed = |harness: &mut Harness| {
            notify_all(&mut harness.world, harness.player);
            let [notify] = harness.sent_of::<CombineDataNotify>().try_into().unwrap();

            notify.combine_id_list.contains(&QUEST_COMBINE)
        };

        with_steps(&mut harness, &[QUEST_START], &[]);
        let during = listed(&mut harness);
        with_steps(&mut harness, &[QUEST_START], &[QUEST_END]);
        let after = listed(&mut harness);

        assert!(during);
        assert!(!after);
    }

    #[test]
    fn accepting_the_start_step_sends_the_combine_unlocked_and_new() {
        let mut harness = ready();

        on_quest_accepted(&mut harness.world, harness.player, QUEST_START);
        on_quest_accepted(&mut harness.world, harness.player, QUEST_END);

        let sent = harness.sent();
        let formulas: Vec<CombineFormulaDataNotify> = sent
            .iter()
            .filter_map(|packet| CombineFormulaDataNotify::try_from(packet.clone()).ok())
            .collect();
        let marks: Vec<MarkNewNotify> = sent
            .into_iter()
            .filter_map(|packet| MarkNewNotify::try_from(packet).ok())
            .collect();
        let formula = CombineFormulaDataNotify {
            combine_id: QUEST_COMBINE,
            is_locked: false,
            ..CombineFormulaDataNotify::default()
        };

        let mark = MarkNewNotify {
            id_list: vec![QUEST_COMBINE],
            mark_new_type: MarkNewType::COMBINE.0 as u32,
            ..MarkNewNotify::default()
        };

        assert_eq!(formulas, [formula]);
        assert_eq!(marks, [mark]);
    }

    #[test]
    fn ending_the_end_step_sends_the_combine_locked() {
        let mut harness = ready();

        on_quest_ended(&mut harness.world, harness.player, QUEST_START);
        on_quest_ended(&mut harness.world, harness.player, QUEST_END);

        let formula = CombineFormulaDataNotify {
            combine_id: QUEST_COMBINE,
            is_locked: true,
            ..CombineFormulaDataNotify::default()
        };

        assert_eq!(harness.sent_of::<CombineFormulaDataNotify>(), [formula]);
    }

    #[test]
    fn ending_the_parent_quest_sends_its_end_steps_combines_locked() {
        let mut harness = ready();

        on_parent_quest_ended(&mut harness.world, harness.player, |_, step| {
            step == QUEST_START
        });

        let start_only = harness.sent_of::<CombineFormulaDataNotify>();
        on_parent_quest_ended(&mut harness.world, harness.player, |_, step| {
            step == QUEST_START || step == QUEST_END
        });

        let with_end = harness.sent_of::<CombineFormulaDataNotify>();

        let formula = CombineFormulaDataNotify {
            combine_id: QUEST_COMBINE,
            is_locked: true,
            ..CombineFormulaDataNotify::default()
        };

        assert!(start_only.is_empty());
        assert_eq!(with_end, [formula]);
    }
}
