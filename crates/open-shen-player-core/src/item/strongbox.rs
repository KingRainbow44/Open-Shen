//! `ReliquaryDecomposeReq`, the artifact strongbox.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ActionReasonType, ReliquaryDecomposeReq, ReliquaryDecomposeRsp, Retcode,
};
use open_shen_resources::{ReliquaryDecomposeRow, ResourcePack, drop};
use open_shen_types::{Guid, ItemCount, ItemLimitType};
use tracing::debug;

use super::pay::owned_equipment;
use super::{ActionReason, Reliquary, check_equipment_cost, grant, pay};
use crate::basic::open_state::OpenStateId;
use crate::basic::props::{is_open, level};

/// Official `OPEN_STATE_RELIQUARY_DECOMPOSE`, adventure rank 45 in 7.2.
const OPEN_STATE_STRONGBOX: OpenStateId = OpenStateId(1600);
const REASON: ActionReasonType = ActionReasonType::RELIQUARY_DECOMPOSE;

/// Official `processReliquaryDecomposeReq`; a refusal takes nothing and lists no guid.
pub(crate) fn on_reliquary_decompose(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ReliquaryDecomposeReq,
) -> ReliquaryDecomposeRsp {
    let (retcode, guid_list) = match decompose(world, ctx.player, &req) {
        Ok(made) => (Retcode::SUCC, made),
        Err(retcode) => (retcode, Vec::new()),
    };

    ReliquaryDecomposeRsp {
        retcode: retcode.0,
        guid_list,
        ..ReliquaryDecomposeRsp::default()
    }
}

/// The guids of the artifacts made, in guid order.
fn decompose(
    world: &mut World,
    player: Entity,
    req: &ReliquaryDecomposeReq,
) -> Result<Vec<u64>, Retcode> {
    if !is_open(world, player, OPEN_STATE_STRONGBOX) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }

    let data = world.resource::<GameData>().0.clone();
    let Some(recipe) = data.craft().reliquary_decomposes.get(req.config_id) else {
        return Err(Retcode::NOT_FOUND_CONFIG);
    };

    let guids = requested_guids(req, recipe)?;
    for &guid in &guids {
        check_piece(world, &data, player, guid, recipe)?;
    }
    // Official `checkSubItemBatch` keeps 691 for a locked piece but answers -1 for a worn one.
    let paid = check_equipment_cost(world, player, &guids, REASON).map_err(|retcode| {
        if retcode == Retcode::EQUIP_HAS_BEEN_WEARED {
            Retcode::FAIL
        } else {
            retcode
        }
    })?;

    let made = roll_made(world, &data, player, recipe, req.target_count, guids.len())?;
    pay(world, paid);
    let reason = ActionReason::limited(REASON, ItemLimitType::RELIQUARY_DECOMPOSE);
    let report = grant(world, player, &made, reason);

    let mut made_guids: Vec<u64> = report
        .obtained
        .iter()
        .filter_map(|item| item.guid)
        .map(|guid| guid.0)
        .collect();
    made_guids.sort_unstable();
    Ok(made_guids)
}

/// Official's `FAIL` cases: no target, not the recipe's count per target, a guid named twice.
fn requested_guids(
    req: &ReliquaryDecomposeReq,
    recipe: &ReliquaryDecomposeRow,
) -> Result<Vec<Guid>, Retcode> {
    let needed = recipe.need_reliquary_count.checked_mul(req.target_count);
    if req.target_count == 0 || needed != u32::try_from(req.guid_list.len()).ok() {
        return Err(Retcode::FAIL);
    }
    let distinct: BTreeSet<u64> = req.guid_list.iter().copied().collect();
    if distinct.len() != req.guid_list.len() {
        return Err(Retcode::FAIL);
    }

    Ok(req.guid_list.iter().map(|&guid| Guid(guid)).collect())
}

fn check_piece(
    world: &World,
    data: &ResourcePack,
    player: Entity,
    guid: Guid,
    recipe: &ReliquaryDecomposeRow,
) -> Result<(), Retcode> {
    let relic = owned_equipment(world, player, guid)
        .and_then(|entity| world.get::<Reliquary>(entity))
        .ok_or(Retcode::ITEM_NOT_EXIST)?;
    let rank = data
        .item()
        .reliquaries
        .get(relic.item_id)
        .map_or(0, |row| row.rank_level);
    if rank < recipe.need_reliquary_rank_level {
        return Err(Retcode::RELIQUARY_DECOMPOSE_PARAM_ERROR);
    }

    Ok(())
}

/// Official refuses a roll that is not all artifacts, or at least as many pieces as were taken.
fn roll_made(
    world: &mut World,
    data: &ResourcePack,
    player: Entity,
    recipe: &ReliquaryDecomposeRow,
    target_count: u32,
    taken: usize,
) -> Result<Vec<ItemCount>, Retcode> {
    let level = level(world, player);
    let mut rng = world.resource_mut::<WorldRng>();
    let made = drop::roll(data, recipe.drop_id, target_count, level, &mut |bound| {
        rng.below(bound)
    })
    .map_err(|error| {
        debug!("strongbox recipe {} made nothing: {error}", recipe.id);
        Retcode::FAIL
    })?;

    if let Some(line) = made
        .iter()
        .find(|line| !data.item().reliquaries.contains(line.item))
    {
        debug!(
            "strongbox recipe {} rolled item {}, not an artifact",
            recipe.id, line.item
        );
        return Err(Retcode::FAIL);
    }
    let pieces = made
        .iter()
        .fold(0, |sum: u32, line| sum.saturating_add(line.count));
    if pieces as usize >= taken {
        debug!(
            "strongbox recipe {} rolled {pieces} pieces for {taken} taken",
            recipe.id
        );
        return Err(Retcode::FAIL);
    }

    Ok(made)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::open_state;
    use crate::basic::testing::{
        DROPLESS_RECIPE, DULL_BLADE, Harness, ONE_PIECE_RECIPE, ORE_RECIPE, RANK_SIX_RECIPE, RELIC,
        RELIC_NECKLACE, STRONGBOX_RECIPE,
    };
    use crate::item::{EquipInit, EquipLock, Reliquary, grant_equipment, set_lock};

    const UNKNOWN_RECIPE: u32 = 999;

    fn open_harness() -> Harness {
        let mut harness = Harness::spawned();
        let player = harness.player;
        open_state::set(&mut harness.world, player, OPEN_STATE_STRONGBOX, 1);
        harness
    }

    fn artifacts(harness: &mut Harness, count: usize) -> Vec<u64> {
        let player = harness.player;
        let guids = (0..count)
            .map(|_| {
                let report =
                    grant_equipment(&mut harness.world, player, RELIC, EquipInit::NEW_RELIQUARY);
                report.obtained[0].guid.unwrap().0
            })
            .collect();
        harness.settle();
        harness.sent();
        guids
    }

    fn decompose_with(
        harness: &mut Harness,
        config_id: u32,
        target_count: u32,
        guid_list: &[u64],
    ) -> ReliquaryDecomposeRsp {
        let req = ReliquaryDecomposeReq {
            guid_list: guid_list.to_vec(),
            config_id,
            target_count,
            ..ReliquaryDecomposeReq::default()
        };
        let ctx = harness.ctx();

        on_reliquary_decompose(&mut harness.world, &ctx, req)
    }

    fn held(harness: &Harness, guid: u64) -> bool {
        harness
            .world
            .resource::<GuidIndex>()
            .get(Guid(guid))
            .is_some()
    }

    fn assert_refused(harness: &mut Harness, rsp: &ReliquaryDecomposeRsp, retcode: Retcode) {
        assert_eq!(rsp.retcode, retcode.0);
        assert!(rsp.guid_list.is_empty());
        harness.settle();
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_closed_strongbox_answers_open_state_not_open() {
        let mut harness = Harness::spawned();
        let guids = artifacts(&mut harness, 3);

        let rsp = decompose_with(&mut harness, STRONGBOX_RECIPE, 1, &guids);

        assert_refused(&mut harness, &rsp, Retcode::OPEN_STATE_NOT_OPEN);
        assert!(guids.iter().all(|&guid| held(&harness, guid)));
    }

    #[test]
    fn an_unknown_recipe_answers_not_found_config_before_the_count_checks() {
        let mut harness = open_harness();
        let guids = artifacts(&mut harness, 3);

        let unknown = decompose_with(&mut harness, UNKNOWN_RECIPE, 1, &guids);
        let unknown_without_target = decompose_with(&mut harness, UNKNOWN_RECIPE, 0, &guids);

        assert_refused(&mut harness, &unknown, Retcode::NOT_FOUND_CONFIG);
        assert_refused(
            &mut harness,
            &unknown_without_target,
            Retcode::NOT_FOUND_CONFIG,
        );
    }

    #[test]
    fn a_zero_target_count_fails() {
        let mut harness = open_harness();
        let guids = artifacts(&mut harness, 3);

        let rsp = decompose_with(&mut harness, STRONGBOX_RECIPE, 0, &guids);

        assert_refused(&mut harness, &rsp, Retcode::FAIL);
    }

    #[test]
    fn a_guid_count_off_the_recipe_times_the_target_fails() {
        let mut harness = open_harness();
        let guids = artifacts(&mut harness, 4);

        let short = decompose_with(&mut harness, STRONGBOX_RECIPE, 1, &guids[..2]);
        let long = decompose_with(&mut harness, STRONGBOX_RECIPE, 1, &guids);
        let twice_short = decompose_with(&mut harness, STRONGBOX_RECIPE, 2, &guids);

        assert_refused(&mut harness, &short, Retcode::FAIL);
        assert_refused(&mut harness, &long, Retcode::FAIL);
        assert_refused(&mut harness, &twice_short, Retcode::FAIL);
    }

    #[test]
    fn a_repeated_guid_fails_before_the_bag_is_searched() {
        let mut harness = open_harness();
        let guids = artifacts(&mut harness, 2);

        let repeated = decompose_with(
            &mut harness,
            STRONGBOX_RECIPE,
            1,
            &[guids[0], guids[0], guids[1]],
        );
        let repeated_missing = decompose_with(&mut harness, STRONGBOX_RECIPE, 1, &[7, 7, guids[1]]);

        assert_refused(&mut harness, &repeated, Retcode::FAIL);
        assert_refused(&mut harness, &repeated_missing, Retcode::FAIL);
    }

    #[test]
    fn a_guid_outside_the_bag_answers_item_not_exist() {
        let mut harness = open_harness();
        let guids = artifacts(&mut harness, 2);

        let rsp = decompose_with(&mut harness, STRONGBOX_RECIPE, 1, &[guids[0], guids[1], 7]);

        assert_refused(&mut harness, &rsp, Retcode::ITEM_NOT_EXIST);
        assert!(guids.iter().all(|&guid| held(&harness, guid)));
    }

    #[test]
    fn an_artifact_below_the_recipe_rank_answers_param_error() {
        let mut harness = open_harness();
        let guids = artifacts(&mut harness, 3);

        let rsp = decompose_with(&mut harness, RANK_SIX_RECIPE, 1, &guids);

        assert_refused(&mut harness, &rsp, Retcode::RELIQUARY_DECOMPOSE_PARAM_ERROR);
        assert!(guids.iter().all(|&guid| held(&harness, guid)));
    }

    #[test]
    fn the_bag_and_rank_checks_run_per_guid_in_list_order() {
        let mut harness = open_harness();
        let guids = artifacts(&mut harness, 3);

        let missing_first =
            decompose_with(&mut harness, RANK_SIX_RECIPE, 1, &[7, guids[0], guids[1]]);
        let low_first = decompose_with(&mut harness, RANK_SIX_RECIPE, 1, &[guids[0], guids[1], 7]);

        assert_refused(&mut harness, &missing_first, Retcode::ITEM_NOT_EXIST);
        assert_refused(
            &mut harness,
            &low_first,
            Retcode::RELIQUARY_DECOMPOSE_PARAM_ERROR,
        );
    }

    #[test]
    fn a_locked_artifact_answers_equip_is_locked_after_the_rank_check() {
        let mut harness = open_harness();
        let player = harness.player;
        let guids = artifacts(&mut harness, 3);
        set_lock(
            &mut harness.world,
            player,
            Guid(guids[1]),
            EquipLock::Locked,
        )
        .unwrap();
        harness.settle();
        harness.sent();

        let locked = decompose_with(&mut harness, STRONGBOX_RECIPE, 1, &guids);
        let locked_low = decompose_with(&mut harness, RANK_SIX_RECIPE, 1, &guids);

        assert_refused(&mut harness, &locked, Retcode::EQUIP_IS_LOCKED);
        assert_refused(
            &mut harness,
            &locked_low,
            Retcode::RELIQUARY_DECOMPOSE_PARAM_ERROR,
        );
        assert!(guids.iter().all(|&guid| held(&harness, guid)));
    }

    #[test]
    fn a_worn_artifact_fails_as_official_check_sub_item_batch() {
        let mut harness = open_harness();
        let guids = artifacts(&mut harness, 3);
        let worn = harness
            .world
            .resource::<GuidIndex>()
            .get(Guid(guids[1]))
            .unwrap();
        let wearer = harness.world.spawn_empty().id();
        harness.world.entity_mut(worn).insert(EquippedBy(wearer));
        harness.settle();
        harness.sent();

        let rsp = decompose_with(&mut harness, STRONGBOX_RECIPE, 1, &guids);

        assert_refused(&mut harness, &rsp, Retcode::FAIL);
        assert!(guids.iter().all(|&guid| held(&harness, guid)));
    }

    #[test]
    fn a_weapon_guid_answers_item_not_exist() {
        let mut harness = open_harness();
        let player = harness.player;
        let mut guids = artifacts(&mut harness, 2);
        let weapon = grant_equipment(
            &mut harness.world,
            player,
            DULL_BLADE,
            EquipInit::NEW_WEAPON,
        );
        guids.push(weapon.obtained[0].guid.unwrap().0);
        harness.settle();
        harness.sent();

        let rsp = decompose_with(&mut harness, STRONGBOX_RECIPE, 1, &guids);

        assert_refused(&mut harness, &rsp, Retcode::ITEM_NOT_EXIST);
        assert!(guids.iter().all(|&guid| held(&harness, guid)));
    }

    #[test]
    fn a_recipe_without_a_drop_fails_after_the_lock_check_and_keeps_the_artifacts() {
        let mut harness = open_harness();
        let player = harness.player;
        let guids = artifacts(&mut harness, 3);

        let dropless = decompose_with(&mut harness, DROPLESS_RECIPE, 1, &guids);
        assert_refused(&mut harness, &dropless, Retcode::FAIL);

        set_lock(
            &mut harness.world,
            player,
            Guid(guids[2]),
            EquipLock::Locked,
        )
        .unwrap();
        harness.settle();
        harness.sent();
        let dropless_locked = decompose_with(&mut harness, DROPLESS_RECIPE, 1, &guids);

        assert_refused(&mut harness, &dropless_locked, Retcode::EQUIP_IS_LOCKED);
        assert!(guids.iter().all(|&guid| held(&harness, guid)));
    }

    #[test]
    fn a_drop_that_rolls_anything_but_artifacts_fails() {
        let mut harness = open_harness();
        let guids = artifacts(&mut harness, 3);

        let rsp = decompose_with(&mut harness, ORE_RECIPE, 1, &guids);

        assert_refused(&mut harness, &rsp, Retcode::FAIL);
        assert!(guids.iter().all(|&guid| held(&harness, guid)));
    }

    #[test]
    fn a_drop_as_large_as_the_artifacts_taken_fails() {
        let mut harness = open_harness();
        let guids = artifacts(&mut harness, 1);

        let rsp = decompose_with(&mut harness, ONE_PIECE_RECIPE, 1, &guids);

        assert_refused(&mut harness, &rsp, Retcode::FAIL);
        assert!(held(&harness, guids[0]));
    }

    #[test]
    fn a_decompose_takes_the_artifacts_and_gives_the_rolled_ones() {
        let mut harness = open_harness();
        let guids = artifacts(&mut harness, 6);

        let rsp = decompose_with(&mut harness, STRONGBOX_RECIPE, 2, &guids);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert!(guids.iter().all(|&guid| !held(&harness, guid)));
        assert_eq!(rsp.guid_list.len(), 2);
        assert!(rsp.guid_list.is_sorted());
        for &guid in &rsp.guid_list {
            let index = harness.world.resource::<GuidIndex>();
            let entity = index.get(Guid(guid)).unwrap();
            let made = harness.world.get::<Reliquary>(entity).unwrap();
            assert_eq!(made.item_id, RELIC_NECKLACE);
        }
    }
}
