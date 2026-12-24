//! The Artifact Transmuter: artifacts extracted into elixirs, and elixirs into chosen artifacts.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ActionReasonType, ItemParam, ReliquaryOfferPurchaseNotify, ReliquaryOfferReq,
    ReliquaryOfferRsp, ReliquaryPurchaseInfo, ReliquaryPurchaseReq, ReliquaryPurchaseRsp, Retcode,
};
use open_shen_resources::{
    ReliquaryAffixRow, ReliquaryOfferPurchaseRow, ReliquaryOfferRules, ReliquaryRow, ResourcePack,
};
use open_shen_types::{EquipType, FightProp, Guid, ItemCount, ItemId, UnixMillis};

use super::{affix_depot, main_depot, pick, roll_append};
use crate::basic::daily::{DailyRules, begin_secs_by_open_day, boundaries_crossed};
use crate::item::equipment::{ChosenProps, EquipInit};
use crate::item::grant::{grant, grant_defined};
use crate::item::pay::{Cost, CostToken, check_cost, check_equipment_cost, owned_equipment, pay};
use crate::item::{ActionReason, Reliquary, check_grant, count};

/// Noon UTC of the day the first cycle opened, which is that same day in every region.
const FIRST_CYCLE: UnixMillis = UnixMillis(1_724_846_400_000);
/// Six weeks, the length of a client version.
const CYCLE_DAYS: u32 = 42;

/// What the player extracted and defined this cycle.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct ReliquaryOffers {
    pub cycle: u32,
    /// Kept across cycles.
    pub half_progress: u32,
    pub elixirs_made: u32,
    /// Set id to the pieces of it defined.
    pub defined: BTreeMap<u32, u32>,
}

impl ReliquaryOffers {
    fn roll_over(&mut self, cycle: u32) {
        if self.cycle != cycle {
            self.cycle = cycle;
            self.elixirs_made = 0;
            self.defined.clear();
        }
    }

    /// Adds the progress and takes out the elixirs it is worth, up to the cycle's limit.
    fn extract(&mut self, gained: u32, rules: &ReliquaryOfferRules) -> u32 {
        self.half_progress = self.half_progress.saturating_add(gained);
        let worth = self
            .half_progress
            .checked_div(rules.half_progress_per_elixir);
        let elixirs = worth
            .unwrap_or(0)
            .min(rules.elixir_limit.saturating_sub(self.elixirs_made));
        self.half_progress -= elixirs * rules.half_progress_per_elixir;
        self.elixirs_made += elixirs;

        elixirs
    }
}

/// Counted from 1.
fn cycle_at(now: UnixMillis, rules: DailyRules) -> u32 {
    boundaries_crossed(FIRST_CYCLE, now, rules) / CYCLE_DAYS + 1
}

/// The reset that opens the next cycle.
fn cycle_end_secs(cycle: u32, rules: DailyRules) -> u32 {
    begin_secs_by_open_day(cycle * CYCLE_DAYS + 1, FIRST_CYCLE, rules)
}

fn current(world: &World, player: Entity) -> ReliquaryOffers {
    let now = world.resource::<WallClock>().now();
    let rules = *world.resource::<DailyRules>();
    let mut offers = world
        .get::<ReliquaryOffers>(player)
        .cloned()
        .unwrap_or_default();
    offers.roll_over(cycle_at(now, rules));

    offers
}

/// Sent at login and after each request that changed it.
pub(crate) fn send_offers(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let offers = current(world, player);
    let purchase_info_list = offers
        .defined
        .iter()
        .map(|(&set_id, &purchase_count)| ReliquaryPurchaseInfo {
            set_id,
            purchase_count,
            ..Default::default()
        })
        .collect();

    let notify = ReliquaryOfferPurchaseNotify {
        version_idx: offers.cycle,
        version_end_time: cycle_end_secs(offers.cycle, *world.resource::<DailyRules>()),
        progress: offers.half_progress / 2,
        progress_fraction: (offers.half_progress % 2) as f32 / 2.0,
        offer_count: offers.elixirs_made,
        purchase_info_list,
        ..Default::default()
    };
    send(world, Recipient::Player(uid), notify);
}

pub(crate) fn on_reliquary_offer(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ReliquaryOfferReq,
) -> ReliquaryOfferRsp {
    let retcode = match offer(world, ctx.player, &req) {
        Ok(()) => Retcode::SUCC,
        Err(retcode) => retcode,
    };

    ReliquaryOfferRsp {
        retcode: retcode.0,
        reliquary_guid_list: req.reliquary_guid_list,
        item_list: req.item_list,
        version_idx: req.version_idx,
        ..Default::default()
    }
}

fn offer(world: &mut World, player: Entity, req: &ReliquaryOfferReq) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let mut offers = current(world, player);
    let rules = usable_rules(world, player, &data, &offers, req.version_idx)?;
    if offers.elixirs_made >= rules.elixir_limit {
        return Err(Retcode::RELIQUARY_OFFER_VERSION_TIMES_LIMIT);
    }

    let gained = offered_progress(world, player, &data, rules, req)?;
    let elixirs = offers.extract(gained, rules);
    if gained == 0 && elixirs == 0 {
        return Err(Retcode::RELIQUARY_OFFER_PROGRESS_NOT_ENOUGH);
    }

    let made: Vec<ItemCount> = (elixirs > 0)
        .then_some(ItemCount { item: rules.elixir, count: elixirs })
        .into_iter()
        .collect();
    let reason = ActionReason::new(ActionReasonType::RELIQUARY_OFFER);
    check_grant(world, player, &made, reason)?;
    let paid = check_offered(world, player, req)?;

    pay(world, paid);
    grant(world, player, &made, reason);
    world.entity_mut(player).insert(offers);
    send_offers(world, player);

    Ok(())
}

/// Refused without the transmuter, or from a page opened in an earlier cycle.
fn usable_rules<'a>(
    world: &World,
    player: Entity,
    data: &'a ResourcePack,
    offers: &ReliquaryOffers,
    version: u32,
) -> Result<&'a ReliquaryOfferRules, Retcode> {
    let rules = data.item().reliquary_offer_rules.as_ref();
    let rules = rules.ok_or(Retcode::NOT_FOUND_CONFIG)?;
    if count(world, player, rules.widget) == 0 {
        return Err(Retcode::ITEM_NOT_EXIST);
    }
    if version != offers.cycle {
        return Err(Retcode::RELIQUARY_OFFER_PURCHASE_VERSION_IDX_ERROR);
    }

    Ok(rules)
}

fn offered_progress(
    world: &World,
    player: Entity,
    data: &ResourcePack,
    rules: &ReliquaryOfferRules,
    req: &ReliquaryOfferReq,
) -> Result<u32, Retcode> {
    if req.reliquary_guid_list.len() > rules.max_offered as usize {
        return Err(Retcode::RELIQUARY_DECOMPOSE_PARAM_ERROR);
    }

    let mut progress = 0u32;
    for &guid in &req.reliquary_guid_list {
        let relic = owned_equipment(world, player, Guid(guid))
            .and_then(|entity| world.get::<Reliquary>(entity))
            .ok_or(Retcode::ITEM_NOT_EXIST)?;
        let row = data.item().reliquaries.get(relic.item_id);
        if row.is_none_or(|row| row.rank_level < rules.min_rank) || relic.level < rules.min_level {
            return Err(Retcode::RELIQUARY_DECOMPOSE_PARAM_ERROR);
        }

        let points = rules.half_progress_by_level.get(&relic.level);
        progress = progress.saturating_add(points.copied().unwrap_or(0));
    }

    for line in &req.item_list {
        let points = rules.half_progress_by_material.get(&ItemId(line.item_id));
        let points = points.ok_or(Retcode::ITEM_INVALID_TARGET)?;
        progress = progress.saturating_add(points.saturating_mul(line.count));
    }

    Ok(progress)
}

fn check_offered(
    world: &World,
    player: Entity,
    req: &ReliquaryOfferReq,
) -> Result<CostToken, Retcode> {
    let line = |param: &ItemParam| ItemCount { item: ItemId(param.item_id), count: param.count };
    let guids: Vec<Guid> = req.reliquary_guid_list.iter().copied().map(Guid).collect();
    let materials = Cost(req.item_list.iter().map(line).collect());
    let reason = ActionReasonType::RELIQUARY_OFFER;
    let relics = check_equipment_cost(world, player, &guids, reason)?;

    Ok(relics.and(check_cost(world, player, &materials, reason)?))
}

pub(crate) fn on_reliquary_purchase(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ReliquaryPurchaseReq,
) -> ReliquaryPurchaseRsp {
    let retcode = match define(world, ctx.player, &req) {
        Ok(()) => Retcode::SUCC,
        Err(retcode) => retcode,
    };

    ReliquaryPurchaseRsp {
        retcode: retcode.0,
        purchase_id: req.purchase_id,
        version_idx: req.version_idx,
        ..Default::default()
    }
}

fn define(world: &mut World, player: Entity, req: &ReliquaryPurchaseReq) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let mut offers = current(world, player);
    let rules = usable_rules(world, player, &data, &offers, req.version_idx)?;
    let row = data.item().reliquary_offers.get(req.purchase_id);
    let row = row.ok_or(Retcode::NOT_FOUND_CONFIG)?;

    let defined = offers.defined.entry(row.set_id).or_default();
    if *defined >= rules.set_limit {
        return Err(Retcode::RELIQUARY_PURCHASE_SUITE_TIMES_OVER_LIMIT);
    }
    *defined += 1;

    let slot = EquipType::from_code(req.equip_type).unwrap_or(EquipType::None);
    let wanted = Wanted::check(&data, rules, row, slot, req)?;
    let cost = rules.cost_by_slot.get(&slot).copied().unwrap_or(0);
    let elixirs = Cost(vec![ItemCount { item: rules.elixir, count: cost }]);
    let reason = ActionReasonType::RELIQUARY_PURCHASE;
    let paid = check_cost(world, player, &elixirs, reason)?;

    let mut rng = world.resource_mut::<WorldRng>();
    let relic = wanted.roll(&data, row, &mut |bound| rng.below(bound));
    let relic = relic.ok_or(Retcode::FAIL)?;
    let one = [ItemCount { item: relic.item_id, count: 1 }];
    check_grant(world, player, &one, ActionReason::new(reason))?;

    pay(world, paid);
    grant_defined(world, player, relic, ChosenProps(wanted.chosen), reason);
    world.entity_mut(player).insert(offers);
    send_offers(world, player);

    Ok(())
}

/// A definition whose stats the slot can really carry.
struct Wanted {
    slot: EquipType,
    main_prop: u32,
    main_type: FightProp,
    chosen: Vec<FightProp>,
}

impl Wanted {
    fn check(
        data: &ResourcePack,
        rules: &ReliquaryOfferRules,
        row: &ReliquaryOfferPurchaseRow,
        slot: EquipType,
        req: &ReliquaryPurchaseReq,
    ) -> Result<Self, Retcode> {
        let invalid = Retcode::RELIQUARY_DECOMPOSE_PARAM_ERROR;
        let piece = row.pieces(slot).first().ok_or(invalid)?;
        let piece = data.item().reliquaries.get(*piece);
        let piece = piece.ok_or(Retcode::NOT_FOUND_CONFIG)?;
        let mains = main_depot(data, piece.main_prop_depot_id);
        let main = mains
            .iter()
            .find(|main| main.weight > 0 && main.prop_type.code() == req.main_prop_type)
            .ok_or(invalid)?;

        let affixes = affix_depot(data, piece.append_prop_depot_id);
        let mut chosen = Vec::new();
        for &code in &req.append_prop_type_list {
            let affix = affixes
                .iter()
                .find(|affix| affix.weight > 0 && affix.prop_type.code() == code)
                .ok_or(invalid)?;
            if affix.prop_type == main.prop_type || chosen.contains(&affix.prop_type) {
                return Err(invalid);
            }
            chosen.push(affix.prop_type);
        }

        if chosen.len() != rules.chosen_affix_num as usize {
            return Err(invalid);
        }

        Ok(Self {
            slot,
            main_prop: main.id,
            main_type: main.prop_type,
            chosen,
        })
    }

    /// The chosen stats first, then what the piece still starts with.
    fn roll(
        &self,
        data: &ResourcePack,
        row: &ReliquaryOfferPurchaseRow,
        below: &mut dyn FnMut(u32) -> u32,
    ) -> Option<Reliquary> {
        let weighted: Vec<(ItemId, u32)> = row
            .pieces(self.slot)
            .iter()
            .copied()
            .zip(row.append_num_weight_list.iter().copied())
            .collect();
        let (item_id, _) = *pick(
            &weighted.iter().collect::<Vec<_>>(),
            |(_, weight)| *weight,
            below,
        )?;
        let piece = data.item().reliquaries.get(item_id)?;
        let append_props = self.roll_appends(data, piece, below)?;

        Some(Reliquary {
            item_id,
            level: EquipInit::NEW_RELIQUARY.levels().0,
            exp: 0,
            main_prop: self.main_prop,
            append_props,
        })
    }

    fn roll_appends(
        &self,
        data: &ResourcePack,
        piece: &ReliquaryRow,
        below: &mut dyn FnMut(u32) -> u32,
    ) -> Option<Vec<u32>> {
        let depot = affix_depot(data, piece.append_prop_depot_id);
        let mut appends = Vec::new();
        for &prop in &self.chosen {
            let values: Vec<&ReliquaryAffixRow> = depot
                .iter()
                .copied()
                .filter(|row| row.prop_type == prop)
                .collect();
            appends.push(pick(&values, |row| row.weight, below)?.id);
        }

        while appends.len() < piece.append_prop_num as usize {
            appends.push(roll_append(&depot, self.main_type, &appends, below)?);
        }

        Some(appends)
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;

    use super::*;
    use crate::basic::testing::{
        DEFINED_FOUR, DEFINITION, ELIXIR, Harness, NOW, RELIC, RELIC_SET, TRANSMUTER, UNCTION,
    };
    use crate::item::{EquipInit, EquipLock, grant_equipment, set_lock};

    const ATTACK_PERCENT: u32 = FightProp::AttackPercent.code();
    const CHOSEN: [u32; 2] = [FightProp::Critical.code(), FightProp::CriticalHurt.code()];

    fn holding(items: &[(ItemId, u32)]) -> Harness {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let items: Vec<ItemCount> = items
            .iter()
            .map(|&(item, count)| ItemCount { item, count })
            .collect();
        grant(
            &mut harness.world,
            player,
            &items,
            ActionReason::new(ActionReasonType::GM),
        );
        harness.settle();
        harness.sent();

        harness
    }

    fn artifact(harness: &mut Harness, level: u32) -> u64 {
        let init = EquipInit::Reliquary { level };
        let report = grant_equipment(&mut harness.world, harness.player, RELIC, init);

        report.obtained[0].guid.unwrap().0
    }

    fn extract(harness: &mut Harness, guids: &[u64], unctions: u32) -> i32 {
        let materials = ItemParam {
            item_id: UNCTION.0,
            count: unctions,
            ..Default::default()
        };
        let req = ReliquaryOfferReq {
            version_idx: current(&harness.world, harness.player).cycle,
            reliquary_guid_list: guids.to_vec(),
            item_list: (unctions > 0).then_some(materials).into_iter().collect(),
            ..Default::default()
        };
        let ctx = harness.ctx();

        on_reliquary_offer(&mut harness.world, &ctx, req).retcode
    }

    fn define_flower(harness: &mut Harness, main: u32, chosen: &[u32]) -> i32 {
        let req = ReliquaryPurchaseReq {
            version_idx: current(&harness.world, harness.player).cycle,
            purchase_id: DEFINITION,
            equip_type: EquipType::Bracer.code(),
            main_prop_type: main,
            append_prop_type_list: chosen.to_vec(),
            ..Default::default()
        };
        let ctx = harness.ctx();

        on_reliquary_purchase(&mut harness.world, &ctx, req).retcode
    }

    fn held(harness: &Harness, item: ItemId) -> u32 {
        count(&harness.world, harness.player, item)
    }

    #[test]
    fn two_full_level_artifacts_make_an_elixir_and_leave_the_bag() {
        let mut harness = holding(&[(TRANSMUTER, 1)]);
        let guids = [artifact(&mut harness, 21), artifact(&mut harness, 21)];

        assert_eq!(extract(&mut harness, &guids, 0), Retcode::SUCC.0);

        assert_eq!(held(&harness, ELIXIR), 1);
        let index = harness.world.resource::<GuidIndex>();
        assert!(guids.iter().all(|&guid| index.get(Guid(guid)).is_none()));
    }

    #[test]
    fn progress_short_of_an_elixir_is_kept_for_the_next_extraction() {
        let mut harness = holding(&[(TRANSMUTER, 1), (UNCTION, 60)]);

        assert_eq!(extract(&mut harness, &[], 49), Retcode::SUCC.0);
        assert_eq!(held(&harness, ELIXIR), 0);
        assert_eq!(extract(&mut harness, &[], 2), Retcode::SUCC.0);

        assert_eq!(held(&harness, ELIXIR), 1);
        let offers = harness.world.get::<ReliquaryOffers>(harness.player);
        assert_eq!(offers.unwrap().half_progress, 4);
    }

    #[test]
    fn a_cycle_gives_one_elixir_and_the_next_one_gives_another() {
        let mut harness = holding(&[(TRANSMUTER, 1), (UNCTION, 200)]);

        assert_eq!(extract(&mut harness, &[], 50), Retcode::SUCC.0);
        let refused = Retcode::RELIQUARY_OFFER_VERSION_TIMES_LIMIT.0;
        assert_eq!(extract(&mut harness, &[], 50), refused);
        assert_eq!(held(&harness, UNCTION), 150);

        let six_weeks = u64::from(CYCLE_DAYS) * 24 * 60 * 60 * 1000;
        harness.set_now(UnixMillis(NOW.0 + six_weeks));
        assert_eq!(extract(&mut harness, &[], 50), Retcode::SUCC.0);
        assert_eq!(held(&harness, ELIXIR), 2);
    }

    #[test]
    fn a_low_level_or_locked_artifact_is_not_extracted() {
        let mut harness = holding(&[(TRANSMUTER, 1)]);
        let low = artifact(&mut harness, 4);
        let locked = artifact(&mut harness, 21);
        let player = harness.player;
        set_lock(&mut harness.world, player, Guid(locked), EquipLock::Locked).unwrap();

        let low = extract(&mut harness, &[low], 0);
        let locked = extract(&mut harness, &[locked], 0);

        assert_eq!(low, Retcode::RELIQUARY_DECOMPOSE_PARAM_ERROR.0);
        assert_eq!(locked, Retcode::EQUIP_IS_LOCKED.0);
    }

    #[test]
    fn both_requests_need_the_gadget() {
        let mut harness = holding(&[(ELIXIR, 1), (UNCTION, 60)]);

        let extracted = extract(&mut harness, &[], 60);
        let defined = define_flower(&mut harness, ATTACK_PERCENT, &CHOSEN);

        assert_eq!(extracted, Retcode::ITEM_NOT_EXIST.0);
        assert_eq!(defined, Retcode::ITEM_NOT_EXIST.0);
        assert_eq!(held(&harness, ELIXIR), 1);
    }

    #[test]
    fn a_defined_artifact_has_the_picked_main_and_sub_stats() {
        let mut harness = holding(&[(TRANSMUTER, 1), (ELIXIR, 1)]);

        let retcode = define_flower(&mut harness, ATTACK_PERCENT, &CHOSEN);

        assert_eq!(retcode, Retcode::SUCC.0);
        assert_eq!(held(&harness, ELIXIR), 0);
        let mut relics = harness.world.query::<(&Reliquary, &ChosenProps)>();
        let (relic, chosen) = relics.single(&harness.world).unwrap();
        assert_eq!((relic.item_id, relic.level), (DEFINED_FOUR, 1));
        assert_eq!(relic.main_prop, 90002);
        assert_eq!(relic.append_props.len(), 4);
        assert_eq!(relic.append_props[..2], [902201, 902221]);
        assert_eq!(chosen.0, [FightProp::Critical, FightProp::CriticalHurt]);
    }

    #[test]
    fn the_sent_artifact_names_its_chosen_sub_stats_before_the_reply() {
        let mut harness = holding(&[(TRANSMUTER, 1), (ELIXIR, 1)]);

        define_flower(&mut harness, ATTACK_PERCENT, &CHOSEN);
        harness.settle();

        let sent = harness.sent();
        let offers = sent
            .iter()
            .find(|packet| packet.kind() == MessageKind::ReliquaryOfferPurchaseNotify);
        let offers = ReliquaryOfferPurchaseNotify::try_from(offers.unwrap().clone()).unwrap();
        assert_eq!(offers.purchase_info_list[0].set_id, RELIC_SET);
        assert_eq!(offers.purchase_info_list[0].purchase_count, 1);
    }

    #[test]
    fn a_set_is_defined_twice_a_cycle() {
        let mut harness = holding(&[(TRANSMUTER, 1), (ELIXIR, 3)]);

        assert_eq!(define_flower(&mut harness, ATTACK_PERCENT, &CHOSEN), 0);
        assert_eq!(define_flower(&mut harness, ATTACK_PERCENT, &CHOSEN), 0);
        let third = define_flower(&mut harness, ATTACK_PERCENT, &CHOSEN);

        assert_eq!(third, Retcode::RELIQUARY_PURCHASE_SUITE_TIMES_OVER_LIMIT.0);
        assert_eq!(held(&harness, ELIXIR), 1);
    }

    #[test]
    fn stats_the_slot_cannot_carry_are_refused_and_cost_nothing() {
        let mut harness = holding(&[(TRANSMUTER, 1), (ELIXIR, 1)]);
        let invalid = Retcode::RELIQUARY_DECOMPOSE_PARAM_ERROR.0;
        let twice = [CHOSEN[0]; 2];

        let foreign_main = define_flower(&mut harness, CHOSEN[0], &CHOSEN);
        let one_chosen = define_flower(&mut harness, ATTACK_PERCENT, &CHOSEN[..1]);
        let repeated = define_flower(&mut harness, ATTACK_PERCENT, &twice);

        assert_eq!([foreign_main, one_chosen, repeated], [invalid; 3]);
        assert_eq!(held(&harness, ELIXIR), 1);
    }

    #[test]
    fn a_cycle_lasts_six_weeks_from_the_first_day() {
        let rules = DailyRules::default();
        let day = 24 * 60 * 60 * 1000;
        let after = |days: u64| cycle_at(UnixMillis(FIRST_CYCLE.0 + days * day), rules);

        assert_eq!((after(0), after(41), after(42), after(84)), (1, 1, 2, 3));
    }

    #[test]
    fn a_cycle_ends_at_the_reset_that_opens_the_next() {
        let rules = DailyRules::default();
        let at = |secs: u32| cycle_at(UnixMillis(u64::from(secs) * 1000), rules);
        let end = cycle_end_secs(21, rules);

        assert_eq!((at(end - 1), at(end)), (21, 22));
    }

    #[test]
    fn a_page_from_an_earlier_cycle_is_refused_and_costs_nothing() {
        let mut harness = holding(&[(TRANSMUTER, 1), (UNCTION, 60)]);
        let materials = ItemParam {
            item_id: UNCTION.0,
            count: 60,
            ..Default::default()
        };
        let req = ReliquaryOfferReq {
            version_idx: current(&harness.world, harness.player).cycle - 1,
            item_list: vec![materials],
            ..Default::default()
        };
        let ctx = harness.ctx();

        let rsp = on_reliquary_offer(&mut harness.world, &ctx, req);

        let stale = Retcode::RELIQUARY_OFFER_PURCHASE_VERSION_IDX_ERROR;
        assert_eq!(rsp.retcode, stale.0);
        assert_eq!(held(&harness, UNCTION), 60);
    }

    #[test]
    fn the_transmuter_state_and_a_defined_artifact_survive_a_relog() {
        let mut harness = holding(&[(TRANSMUTER, 1), (ELIXIR, 1), (UNCTION, 10)]);
        extract(&mut harness, &[], 10);
        define_flower(&mut harness, ATTACK_PERCENT, &CHOSEN);
        let offers = harness
            .world
            .get::<ReliquaryOffers>(harness.player)
            .cloned();

        let mut restored = Harness::restored(&harness.snapshot(), NOW, false);

        let saved = restored
            .world
            .get::<ReliquaryOffers>(restored.player)
            .cloned();
        assert_eq!(saved, offers);
        let mut chosen = restored.world.query::<&ChosenProps>();
        assert_eq!(chosen.iter(&restored.world).count(), 1);
    }
}
