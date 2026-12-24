//! Dust of Enlightenment: rerolls where a full level artifact's enhancements went.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ActionReasonType, ReliquaryDustConfirmReq, ReliquaryDustConfirmRsp, ReliquaryDustReq,
    ReliquaryDustRsp, ReliquaryPendingData, ReliquaryPendingDataNotify, Retcode,
};
use open_shen_resources::{ReliquaryAffixRow, ReliquaryDustRules, ReliquaryRow, ResourcePack};
use open_shen_types::{FightProp, Guid, ItemCount};

use super::upgrade::store_relic;
use super::{ChosenRolls, MAX_NEW_STATS, add_rolls, affix_depot};
use crate::item::Reliquary;
use crate::item::equipment::{PendingReshape, chosen_props};
use crate::item::pay::{Cost, check_cost, owned_equipment, pay};

/// The sub stats an artifact holds before any of them is enhanced.
const BASE_ROLLS: usize = MAX_NEW_STATS + 1;

/// Hallowed Exegesis, which turns some reshapes into better ones.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DustProgress(pub u32);

/// Sent at login and whenever a reshape starts or is settled.
pub(crate) fn send_pending(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let mut pending_list: Vec<ReliquaryPendingData> = world
        .get::<Children>(player)
        .into_iter()
        .flat_map(|children| children.iter().copied())
        .filter_map(|child| {
            let guid = world.get::<ObjectGuid>(child)?.0;
            let pending = world.get::<PendingReshape>(child)?;
            Some(ReliquaryPendingData {
                guid: guid.0,
                append_prop_id_list: pending.append_props.clone(),
                append_prop_type_list: codes(&pending.chosen),
                ..Default::default()
            })
        })
        .collect();
    pending_list.sort_unstable_by_key(|pending| pending.guid);

    let progress = world.get::<DustProgress>(player).copied();
    let notify = ReliquaryPendingDataNotify {
        pending_list,
        cur_progress: progress.unwrap_or_default().0,
        ..Default::default()
    };
    send(world, Recipient::Player(uid), notify);
}

pub(in crate::item) fn codes(props: &[FightProp]) -> Vec<u32> {
    props.iter().map(|prop| prop.code()).collect()
}

pub(crate) fn on_reliquary_dust(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ReliquaryDustReq,
) -> ReliquaryDustRsp {
    let retcode = match reshape(world, ctx.player, &req) {
        Ok(()) => Retcode::SUCC,
        Err(retcode) => retcode,
    };

    ReliquaryDustRsp {
        retcode: retcode.0,
        guid: req.guid,
        ..Default::default()
    }
}

fn reshape(world: &mut World, player: Entity, req: &ReliquaryDustReq) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let rules = data.item().reliquary_dust_rules.as_ref();
    let rules = rules.ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let entity = owned_equipment(world, player, Guid(req.guid)).ok_or(Retcode::ITEM_NOT_EXIST)?;
    let relic = world.get::<Reliquary>(entity).cloned();
    let relic = relic.ok_or(Retcode::ITEM_NOT_EXIST)?;
    if world.get::<PendingReshape>(entity).is_some() {
        return Err(Retcode::RELIQUARY_DUST_EXIST_CANDIDATE_APPEND_PROP);
    }

    let row = data.item().reliquaries.get(relic.item_id);
    let row = row.ok_or(Retcode::NOT_FOUND_CONFIG)?;
    check_reshapable(&relic, row, rules)?;
    let depot = affix_depot(&data, row.append_prop_depot_id);
    let defined = chosen_props(world, entity);
    let chosen = checked_choice(&relic, &depot, rules, &defined, &req.append_prop_type_list)?;

    let count = rules.cost_by_slot.get(&row.equip_type).copied();
    let dust = ItemCount { item: rules.dust, count: count.unwrap_or(0) };
    let reason = ActionReasonType::RELIQUARY_DUST;
    let paid = check_cost(world, player, &Cost(vec![dust]), reason)?;

    let held = world.get::<DustProgress>(player).copied();
    let outcome = rules.reshape(held.unwrap_or_default().0, row.equip_type);
    let rolls = ChosenRolls {
        chosen: &chosen,
        guaranteed: outcome.guaranteed,
        left: 0,
    };
    let append_props = reroll(world, &data, &relic, &depot, rolls);

    pay(world, paid);
    world
        .entity_mut(entity)
        .insert(PendingReshape { append_props, chosen });
    world
        .entity_mut(player)
        .insert(DustProgress(outcome.progress_after));
    send_pending(world, player);

    Ok(())
}

fn check_reshapable(
    relic: &Reliquary,
    row: &ReliquaryRow,
    rules: &ReliquaryDustRules,
) -> Result<(), Retcode> {
    if row.rank_level < rules.min_rank {
        return Err(Retcode::RELIQUARY_DUST_RANK_LEVEL_INVALID);
    }

    if relic.level < rules.min_level {
        return Err(Retcode::RELIQUARY_DUST_LEVEL_INVALID);
    }

    let initial = relic
        .append_props
        .len()
        .saturating_sub(row.add_prop_levels.len());
    if initial < rules.min_initial_affixes as usize || relic.append_props.len() <= BASE_ROLLS {
        return Err(Retcode::RELIQUARY_DUST_INIT_APPEND_PROP_NUM_INVALID);
    }

    Ok(())
}

/// The picked sub stats: all held, and a defined artifact's own ones.
fn checked_choice(
    relic: &Reliquary,
    depot: &[&ReliquaryAffixRow],
    rules: &ReliquaryDustRules,
    defined: &[FightProp],
    picked: &[u32],
) -> Result<Vec<FightProp>, Retcode> {
    let invalid = Retcode::RELIQUARY_DUST_CHOOSE_APPEND_PROP_INVALID;
    let distinct: BTreeSet<u32> = picked.iter().copied().collect();
    if distinct.len() != picked.len() || picked.len() != rules.chosen_affix_num as usize {
        return Err(invalid);
    }

    if !defined.is_empty() && !defined.iter().all(|prop| distinct.contains(&prop.code())) {
        return Err(invalid);
    }

    let held: Vec<FightProp> = depot
        .iter()
        .filter(|row| relic.append_props.contains(&row.id))
        .map(|row| row.prop_type)
        .collect();
    let chosen = picked.iter().map(|&code| {
        let prop = held.iter().find(|prop| prop.code() == code);
        prop.copied().ok_or(invalid)
    });

    chosen.collect()
}

/// Keeps the four sub stats' first rolls and draws every enhancement again.
fn reroll(
    world: &mut World,
    data: &ResourcePack,
    relic: &Reliquary,
    depot: &[&ReliquaryAffixRow],
    rolls: ChosenRolls,
) -> Vec<u32> {
    let main = data.item().reliquary_main_props.get(relic.main_prop);
    let main_type = main.map_or(FightProp::Unknown, |main| main.prop_type);
    let (base, enhancements) = relic.append_props.split_at(BASE_ROLLS);
    let left = enhancements.len() as u32;
    let mut append_props = base.to_vec();
    let mut rng = world.resource_mut::<WorldRng>();
    let rolls = ChosenRolls { left, ..rolls };
    add_rolls(
        depot,
        main_type,
        &mut append_props,
        left,
        rolls,
        &mut |bound| rng.below(bound),
    );

    append_props
}

pub(crate) fn on_reliquary_dust_confirm(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ReliquaryDustConfirmReq,
) -> ReliquaryDustConfirmRsp {
    let retcode = match settle(world, ctx.player, &req) {
        Some(()) => Retcode::SUCC,
        None => Retcode::ITEM_NOT_EXIST,
    };

    ReliquaryDustConfirmRsp { retcode: retcode.0, ..Default::default() }
}

/// `None` when the artifact is gone or has no reshape waiting.
fn settle(world: &mut World, player: Entity, req: &ReliquaryDustConfirmReq) -> Option<()> {
    let entity = owned_equipment(world, player, Guid(req.guid))?;
    let pending = world.entity_mut(entity).take::<PendingReshape>()?;
    if req.is_use_new {
        let relic = world.get::<Reliquary>(entity)?;
        let kept = Reliquary {
            append_props: pending.append_props,
            ..relic.clone()
        };
        store_relic(world, player, entity, &kept);
    }
    send_pending(world, player);

    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::testing::{DEFINED_THREE, DUST, Harness, NOW};
    use crate::item::equipment::{ChosenProps, place_reliquary};
    use crate::item::{ActionReason, count, grant};

    const HP: u32 = FightProp::Hp.code();
    const ATTACK: u32 = FightProp::Attack.code();
    const CRITICAL: u32 = FightProp::Critical.code();
    const CRITICAL_HURT: u32 = FightProp::CriticalHurt.code();

    /// Hp, Attack, Defense and Critical, then every enhancement on Hp.
    const ALL_ON_HP: [u32; 8] = [
        902021, 902051, 902081, 902201, 902021, 902021, 902021, 902021,
    ];

    fn holding_dust(dust: u32) -> (Harness, u64) {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let relic = Reliquary {
            item_id: DEFINED_THREE,
            level: 21,
            exp: 0,
            main_prop: 90002,
            append_props: ALL_ON_HP.to_vec(),
        };
        let entity = place_reliquary(&mut harness.world, player, relic).unwrap();
        let guid = harness.world.get::<ObjectGuid>(entity).unwrap().0;
        let reason = ActionReason::new(ActionReasonType::GM);
        let dust = [ItemCount { item: DUST, count: dust }];
        grant(&mut harness.world, player, &dust, reason);

        (harness, guid.0)
    }

    fn dust(harness: &mut Harness, guid: u64, picked: &[u32]) -> i32 {
        let req = ReliquaryDustReq {
            guid,
            append_prop_type_list: picked.to_vec(),
            ..Default::default()
        };
        let ctx = harness.ctx();

        on_reliquary_dust(&mut harness.world, &ctx, req).retcode
    }

    fn confirm(harness: &mut Harness, guid: u64, is_use_new: bool) -> i32 {
        let req = ReliquaryDustConfirmReq { guid, is_use_new, ..Default::default() };
        let ctx = harness.ctx();

        on_reliquary_dust_confirm(&mut harness.world, &ctx, req).retcode
    }

    fn relic_of(harness: &Harness, guid: u64) -> Entity {
        harness
            .world
            .resource::<GuidIndex>()
            .get(Guid(guid))
            .unwrap()
    }

    fn append_props(harness: &Harness, guid: u64) -> Vec<u32> {
        let relic = harness.world.get::<Reliquary>(relic_of(harness, guid));
        relic.unwrap().append_props.clone()
    }

    #[test]
    fn a_reshape_keeps_the_first_rolls_and_enhances_the_picked_stats_twice() {
        let (mut harness, guid) = holding_dust(1);

        let retcode = dust(&mut harness, guid, &[ATTACK, CRITICAL]);

        assert_eq!(retcode, Retcode::SUCC.0);
        assert_eq!(count(&harness.world, harness.player, DUST), 0);
        assert_eq!(append_props(&harness, guid), ALL_ON_HP);
        let pending = harness
            .world
            .get::<PendingReshape>(relic_of(&harness, guid));
        let reshaped = &pending.unwrap().append_props;
        assert_eq!(reshaped[..4], ALL_ON_HP[..4]);
        assert_eq!(reshaped.len(), ALL_ON_HP.len());
        let picked = reshaped[4..]
            .iter()
            .filter(|id| [902051, 902201].contains(id));
        assert!(picked.count() >= 2);
    }

    #[test]
    fn a_reshape_is_listed_with_its_picked_stats_and_the_progress_it_made() {
        let (mut harness, guid) = holding_dust(1);
        harness.sent();

        dust(&mut harness, guid, &[ATTACK, CRITICAL]);
        harness.settle();

        let sent = harness.sent();
        let mut notifies = sent
            .into_iter()
            .filter_map(|packet| ReliquaryPendingDataNotify::try_from(packet).ok());
        let pending = notifies.next().unwrap();
        assert_eq!(pending.cur_progress, 1);
        assert_eq!(pending.pending_list[0].guid, guid);
        let picked = &pending.pending_list[0].append_prop_type_list;
        assert_eq!(*picked, [ATTACK, CRITICAL]);
    }

    #[test]
    fn keeping_the_new_stats_replaces_the_old_ones_and_dropping_them_does_not() {
        let (mut harness, guid) = holding_dust(2);

        dust(&mut harness, guid, &[ATTACK, CRITICAL]);
        assert_eq!(confirm(&mut harness, guid, false), Retcode::SUCC.0);
        assert_eq!(append_props(&harness, guid), ALL_ON_HP);

        dust(&mut harness, guid, &[ATTACK, CRITICAL]);
        assert_eq!(confirm(&mut harness, guid, true), Retcode::SUCC.0);
        assert_ne!(append_props(&harness, guid), ALL_ON_HP);
        assert_eq!(confirm(&mut harness, guid, true), Retcode::ITEM_NOT_EXIST.0);
    }

    #[test]
    fn a_second_reshape_waits_for_the_first_to_be_settled() {
        let (mut harness, guid) = holding_dust(2);

        dust(&mut harness, guid, &[ATTACK, CRITICAL]);
        let second = dust(&mut harness, guid, &[ATTACK, CRITICAL]);

        assert_eq!(
            second,
            Retcode::RELIQUARY_DUST_EXIST_CANDIDATE_APPEND_PROP.0
        );
        assert_eq!(count(&harness.world, harness.player, DUST), 1);
    }

    #[test]
    fn only_two_different_held_stats_can_be_picked() {
        let (mut harness, guid) = holding_dust(1);
        let invalid = Retcode::RELIQUARY_DUST_CHOOSE_APPEND_PROP_INVALID.0;

        let one = dust(&mut harness, guid, &[ATTACK]);
        let repeated = dust(&mut harness, guid, &[ATTACK, ATTACK]);
        let not_held = dust(&mut harness, guid, &[ATTACK, CRITICAL_HURT]);

        assert_eq!([one, repeated, not_held], [invalid; 3]);
    }

    #[test]
    fn a_defined_artifact_reshapes_only_toward_its_own_stats() {
        let (mut harness, guid) = holding_dust(1);
        let relic = relic_of(&harness, guid);
        let chosen = ChosenProps(vec![FightProp::Attack, FightProp::Critical]);
        harness.world.entity_mut(relic).insert(chosen);

        let other = dust(&mut harness, guid, &[HP, ATTACK]);
        let own = dust(&mut harness, guid, &[ATTACK, CRITICAL]);

        assert_eq!(other, Retcode::RELIQUARY_DUST_CHOOSE_APPEND_PROP_INVALID.0);
        assert_eq!(own, Retcode::SUCC.0);
    }

    #[test]
    fn an_artifact_below_full_level_is_not_reshaped() {
        let (mut harness, guid) = holding_dust(1);
        let relic = relic_of(&harness, guid);
        harness.world.get_mut::<Reliquary>(relic).unwrap().level = 20;

        let retcode = dust(&mut harness, guid, &[ATTACK, CRITICAL]);

        assert_eq!(retcode, Retcode::RELIQUARY_DUST_LEVEL_INVALID.0);
    }

    #[test]
    fn a_waiting_reshape_and_its_progress_survive_a_relog() {
        let (mut harness, guid) = holding_dust(1);
        dust(&mut harness, guid, &[ATTACK, CRITICAL]);
        let relic = relic_of(&harness, guid);
        let pending = harness.world.get::<PendingReshape>(relic).cloned();

        let restored = Harness::restored(&harness.snapshot(), NOW, false);

        let relic = relic_of(&restored, guid);
        assert_eq!(
            restored.world.get::<PendingReshape>(relic).cloned(),
            pending
        );
        let progress = restored.world.get::<DustProgress>(restored.player);
        assert_eq!(progress, Some(&DustProgress(1)));
    }
}
