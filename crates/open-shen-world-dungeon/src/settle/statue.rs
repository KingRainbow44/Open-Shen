//! A dungeon's reward statue, claimed once per player for resin.

use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_proto::game::{ResinCostType, Retcode};
use open_shen_types::{DropId, DungeonId, ItemCount, Uid};
use open_shen_world_gadget::loot::reward::{
    CONDENSED_ROLLS, ClaimCost, PRIVILEGE_ROLLS, PrivilegeClaim, claim_times,
    reunion_privilege_valid, stand_in_cost,
};
use open_shen_world_gadget::{Gadget, GadgetState, GadgetStateComp, GadgetType, StatueClaims};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};

use crate::events::DungeonStatueClaimed;
use crate::instance::{DungeonScene, dungeon_of};

/// The seam pays `cost`, rolls `drop` `drop_count` times and checks the bag before `apply`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatuePlan {
    pub gadget: Entity,
    pub scene: Entity,
    pub uid: Uid,
    pub dungeon_id: DungeonId,
    pub cost: ClaimCost,
    pub drop: DropId,
    pub drop_count: u32,
}

/// Whether the seam takes the statue path for this gadget instead of world-gadget's interact.
pub fn is_statue(world: &World, gadget: Entity) -> bool {
    world
        .get::<Gadget>(gadget)
        .is_some_and(|held| held.kind == GadgetType::RewardStatue)
}

/// Checks a claim up to the bag check, changing nothing.
pub fn plan(
    world: &World,
    player: Entity,
    gadget: Entity,
    cost_type: ResinCostType,
    times: u32,
) -> Result<StatuePlan, Retcode> {
    let uid = world.get::<PlayerUid>(player).ok_or(Retcode::FAIL)?.0;
    check_claimable(world, gadget, uid)?;

    let scene = dungeon_of(world, player).ok_or(Retcode::FAIL)?;
    let instance = world.get::<DungeonScene>(scene).ok_or(Retcode::FAIL)?;
    let statue = instance.def.statue.ok_or(Retcode::FAIL)?;

    if cost_type == ResinCostType::REUNION_PRIVILEGE {
        let data = world.resource::<GameData>().0.clone();
        let row = data.dungeon().dungeons.get(instance.def.id);
        let claim = PrivilegeClaim::Dungeon(row.map_or("", |row| row.dungeon_type.as_str()));

        if !reunion_privilege_valid(world, player, claim) {
            return Err(Retcode::FAIL);
        }
    }

    let times = claim_times(cost_type, times)?;

    let original = ItemCount {
        item: statue.cost_item,
        count: statue.cost_count.saturating_mul(times),
    };

    let (cost, drop_count) = claim_price(world, cost_type, original, times)?;

    Ok(StatuePlan {
        gadget,
        scene,
        uid,
        dungeon_id: instance.def.id,
        cost,
        drop: statue.drop,
        drop_count,
    })
}

/// Refuses a statue that is not active or that `uid` already claimed.
fn check_claimable(world: &World, gadget: Entity, uid: Uid) -> Result<(), Retcode> {
    let state = world
        .get::<GadgetStateComp>(gadget)
        .map_or(0, |state| state.0);
    if state != GadgetState::STATUE_ACTIVE {
        return Err(Retcode::GADGET_STATUE_NOT_ACTIVE);
    }

    let claimed = world.get::<StatueClaims>(gadget);
    if claimed.is_some_and(|claims| claims.0.contains(&uid)) {
        return Err(Retcode::GADGET_STATUE_OPENED);
    }

    Ok(())
}

/// What a claim costs and how many drop rolls it gives, by the way it is paid.
fn claim_price(
    world: &World,
    cost_type: ResinCostType,
    original: ItemCount,
    times: u32,
) -> Result<(ClaimCost, u32), Retcode> {
    Ok(match cost_type {
        ResinCostType::NORMAL => (ClaimCost::Items(original), times),
        // The seam's `pick_op_bonus` gives the rolls once the cost checks out.
        ResinCostType::OP_ACTIVITY => (ClaimCost::Items(original), 0),
        ResinCostType::REUNION_PRIVILEGE => (ClaimCost::Items(original), PRIVILEGE_ROLLS),
        _ => match stand_in_cost(world, cost_type, Some(original)) {
            Some(stand_in) => (stand_in?, CONDENSED_ROLLS),
            None => return Err(Retcode::GADGET_INTERACT_PARAM_ERROR),
        },
    })
}

/// Records the claim and fires its events, after the items.
pub fn apply(world: &mut World, plan: &StatuePlan) {
    let mut gadget = world.entity_mut(plan.gadget);
    let mut claims = gadget.entry::<StatueClaims>().or_default().into_mut();
    claims.0.insert(plan.uid);

    let evt = ScriptEvent {
        param1: i64::from(plan.uid.0),
        ..ScriptEvent::default()
    };

    let event = GroupEvent::new(
        EventType::DungeonRewardGet,
        GroupTarget::Scene(plan.scene),
        evt,
    );
    raise(world, event);

    let claimed = DungeonStatueClaimed { uid: plan.uid, dungeon_id: plan.dungeon_id };
    emit(world, claimed);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::GadgetBornType;
    use open_shen_types::GadgetId;

    use open_shen_types::ItemId;
    use open_shen_world_gadget::loot::reward::ReunionPrivilegeRead;

    use super::*;
    use crate::testing::{CONDENSED_RESIN, DAILY, FIGHT, Harness, OWNER, STATUE_DROP};

    const ORIGINAL_RESIN: ItemId = ItemId(106);
    const TRANSIENT_RESIN: ItemId = ItemId(107_012);

    fn statue(harness: &mut Harness, state: u32) -> Entity {
        let gadget = Gadget {
            gadget_id: GadgetId(70_350_001),
            kind: GadgetType::RewardStatue,
            born: GadgetBornType::NONE,
            owner: None,
            mark_flag: 0,
            interact_id: None,
        };
        harness.world.spawn((gadget, GadgetStateComp(state))).id()
    }

    fn claim(
        harness: &mut Harness,
        dungeon: DungeonId,
        cost_type: ResinCostType,
    ) -> Result<StatuePlan, Retcode> {
        harness.enter(OWNER, dungeon);
        let gadget = statue(harness, GadgetState::STATUE_ACTIVE);

        plan(&harness.world, harness.player(OWNER), gadget, cost_type, 1)
    }

    #[test]
    fn original_resin_pays_the_row_cost_for_one_roll() {
        let mut harness = Harness::new();

        let plan = claim(&mut harness, FIGHT, ResinCostType::NORMAL).unwrap();

        let cost = ItemCount { item: ORIGINAL_RESIN, count: 20 };
        assert_eq!(
            (plan.cost, plan.drop, plan.drop_count),
            (ClaimCost::Items(cost), STATUE_DROP, 1)
        );
        assert_eq!((plan.uid, plan.dungeon_id), (OWNER, FIGHT));
    }

    #[test]
    fn a_double_claim_pays_twice_the_row_cost_for_two_rolls() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let gadget = statue(&mut harness, GadgetState::STATUE_ACTIVE);
        let player = harness.player(OWNER);

        let double = plan(&harness.world, player, gadget, ResinCostType::NORMAL, 2).unwrap();
        let condensed = plan(&harness.world, player, gadget, ResinCostType::CONDENSE, 2);

        let cost = ItemCount { item: ORIGINAL_RESIN, count: 40 };
        assert_eq!(
            (double.cost, double.drop_count),
            (ClaimCost::Items(cost), 2)
        );
        assert_eq!(condensed, Err(Retcode::GADGET_INTERACT_PARAM_ERROR));
    }

    #[test]
    fn condensed_resin_pays_one_condensed_resin_for_three_rolls() {
        let mut harness = Harness::new();

        let plan = claim(&mut harness, FIGHT, ResinCostType::CONDENSE).unwrap();

        let cost = ItemCount { item: CONDENSED_RESIN, count: 1 };
        assert_eq!((plan.cost, plan.drop_count), (ClaimCost::Items(cost), 3));
    }

    #[test]
    fn transient_resin_and_primogems_pay_for_three_rolls_as_condensed_resin_does() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let gadget = statue(&mut harness, GadgetState::STATUE_ACTIVE);
        let player = harness.player(OWNER);

        let transient = plan(&harness.world, player, gadget, ResinCostType::TIMING, 1).unwrap();
        let primogems = plan(&harness.world, player, gadget, ResinCostType::HCOIN, 1).unwrap();

        let one = ItemCount { item: TRANSIENT_RESIN, count: 1 };
        let transient_cost = ClaimCost::Items(one);
        assert_eq!((transient.cost, transient.drop_count), (transient_cost, 3));
        let primogem_cost = ClaimCost::Primogems;
        assert_eq!((primogems.cost, primogems.drop_count), (primogem_cost, 3));
    }

    #[test]
    fn transient_resin_and_primogems_are_refused_where_the_cost_is_not_twenty_resin() {
        for cost_type in [ResinCostType::TIMING, ResinCostType::HCOIN] {
            let mut harness = Harness::new();

            let refused = claim(&mut harness, DAILY, cost_type);

            let invalid = Err(Retcode::INVALID_REPLACE_RESIN_COUNT);
            assert_eq!(refused, invalid, "{cost_type:?}");
        }
    }

    #[test]
    fn condensed_resin_is_refused_when_the_cost_is_not_twenty_original_resin() {
        let mut harness = Harness::new();

        let refused = claim(&mut harness, DAILY, ResinCostType::CONDENSE);

        assert_eq!(refused, Err(Retcode::INVALID_REPLACE_RESIN_COUNT));
    }

    #[test]
    fn a_cost_type_without_a_resin_is_a_param_error() {
        for cost_type in [ResinCostType::NONE, ResinCostType::MATERIAL] {
            let mut harness = Harness::new();

            let refused = claim(&mut harness, FIGHT, cost_type);

            assert_eq!(
                refused,
                Err(Retcode::GADGET_INTERACT_PARAM_ERROR),
                "{cost_type:?}"
            );
        }
    }

    #[test]
    fn a_reunion_privilege_claim_is_refused_while_no_reunion_is_read() {
        let mut harness = Harness::new();

        let refused = claim(&mut harness, DAILY, ResinCostType::REUNION_PRIVILEGE);

        assert_eq!(refused, Err(Retcode::FAIL));
    }

    /// Valid only for a daily domain, as 7.2's privilege row lists it.
    fn daily_privilege(_: &World, _: Entity, claim: PrivilegeClaim<'_>) -> bool {
        claim == PrivilegeClaim::Dungeon("DUNGEON_DAILY_FIGHT")
    }

    #[test]
    fn a_reunion_privilege_claim_pays_the_row_cost_for_two_rolls_where_it_covers_the_dungeon() {
        let mut harness = Harness::new();
        harness
            .world
            .insert_resource(ReunionPrivilegeRead(daily_privilege));

        let doubled = claim(&mut harness, DAILY, ResinCostType::REUNION_PRIVILEGE).unwrap();
        let mut other = Harness::new();
        other
            .world
            .insert_resource(ReunionPrivilegeRead(daily_privilege));
        let refused = claim(&mut other, FIGHT, ResinCostType::REUNION_PRIVILEGE);

        let cost = ItemCount { item: ORIGINAL_RESIN, count: 40 };
        assert_eq!(
            (doubled.cost, doubled.drop_count),
            (ClaimCost::Items(cost), 2)
        );
        assert_eq!(refused, Err(Retcode::FAIL));
    }

    #[test]
    fn an_op_activity_claim_is_priced_as_original_resin() {
        let mut harness = Harness::new();

        let plan = claim(&mut harness, FIGHT, ResinCostType::OP_ACTIVITY).unwrap();

        let cost = ItemCount { item: ORIGINAL_RESIN, count: 20 };
        assert_eq!(plan.cost, ClaimCost::Items(cost));
    }

    #[test]
    fn a_statue_cannot_be_claimed_before_it_is_active() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let gadget = statue(&mut harness, GadgetState::DEFAULT);

        let refused = plan(
            &harness.world,
            harness.player(OWNER),
            gadget,
            ResinCostType::NORMAL,
            1,
        );

        assert_eq!(refused, Err(Retcode::GADGET_STATUE_NOT_ACTIVE));
    }

    #[test]
    fn a_statue_outside_a_dungeon_is_refused() {
        let mut harness = Harness::new();
        let gadget = statue(&mut harness, GadgetState::STATUE_ACTIVE);

        let refused = plan(
            &harness.world,
            harness.player(OWNER),
            gadget,
            ResinCostType::NORMAL,
            1,
        );

        assert_eq!(refused, Err(Retcode::FAIL));
    }

    #[test]
    fn a_statue_cannot_be_claimed_twice_by_one_player() {
        let mut harness = Harness::new();
        let first = claim(&mut harness, FIGHT, ResinCostType::NORMAL).unwrap();
        harness.load_settle_group();
        harness.sequence();

        apply(&mut harness.world, &first);
        harness.settle();
        let again = plan(
            &harness.world,
            harness.player(OWNER),
            first.gadget,
            ResinCostType::NORMAL,
            1,
        );

        assert_eq!(again, Err(Retcode::GADGET_STATUE_OPENED));
        let claimed = DungeonStatueClaimed { uid: OWNER, dungeon_id: FIGHT };
        assert_eq!(harness.events::<DungeonStatueClaimed>(), [claimed]);
        assert!(
            harness
                .sequence()
                .contains(&format!("7 statue {}", OWNER.0))
        );
    }
}
