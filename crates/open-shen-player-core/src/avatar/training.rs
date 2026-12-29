//! The Training Guide's level-up plan: characters and the levels they should reach.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AddAvatarTrainingPlanReq, AddAvatarTrainingPlanRsp, AvatarTrainingPlan,
    AvatarTrainingPlanNotify, RemoveAvatarTrainingPlanReq, RemoveAvatarTrainingPlanRsp, Retcode,
    SetAvatarTrainingPlanReq, SetAvatarTrainingPlanRsp,
};
use open_shen_types::AvatarId;

use super::by_id;
use crate::proto::TrainingPlanBin;

const GUIDE_ROW: u32 = 1;
/// The client's own when it has no table row.
const DEFAULT_MAX_PLANS: u32 = 2;
/// Attack, elemental skill and burst.
const TALENTS: usize = 3;

/// In the order the characters were added.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct TrainingPlans(Vec<AvatarTrainingPlan>);

impl TrainingPlans {
    pub(super) fn to_bins(&self) -> Vec<TrainingPlanBin> {
        let bin = |plan: &AvatarTrainingPlan| TrainingPlanBin {
            avatar_id: plan.avatar_id,
            avatar_level: plan.avatar_level,
            weapon_level: plan.weapon_level,
            skill_levels: plan.skill_level_list.clone(),
            ..Default::default()
        };

        self.0.iter().map(bin).collect()
    }

    pub(super) fn from_bins(bins: Vec<TrainingPlanBin>) -> Self {
        let plan = |bin: TrainingPlanBin| AvatarTrainingPlan {
            avatar_id: bin.avatar_id,
            avatar_level: bin.avatar_level,
            weapon_level: bin.weapon_level,
            skill_level_list: bin.skill_levels,
            ..Default::default()
        };

        Self(bins.into_iter().map(plan).collect())
    }

    /// A character already planned keeps its targets.
    fn add(&mut self, avatar_id: u32, max_plans: usize) -> Result<(), Retcode> {
        if self.0.iter().any(|plan| plan.avatar_id == avatar_id) {
            return Ok(());
        }
        if self.0.len() >= max_plans {
            return Err(Retcode::FAIL);
        }

        self.0
            .push(AvatarTrainingPlan { avatar_id, ..Default::default() });

        Ok(())
    }

    fn remove(&mut self, avatar_id: u32) {
        self.0.retain(|plan| plan.avatar_id != avatar_id);
    }

    fn set(&mut self, plan: AvatarTrainingPlan) -> Result<(), Retcode> {
        let mut planned = self.0.iter_mut();
        let held = planned.find(|held| held.avatar_id == plan.avatar_id);
        let held = held.ok_or(Retcode::FAIL)?;
        if plan.skill_level_list.len() > TALENTS {
            return Err(Retcode::FAIL);
        }

        *held = plan;

        Ok(())
    }
}

pub(crate) fn on_add_plan(
    world: &mut World,
    ctx: &HandlerCtx,
    req: AddAvatarTrainingPlanReq,
) -> AddAvatarTrainingPlanRsp {
    let retcode = if by_id(world, ctx.player, AvatarId(req.avatar_id)).is_some() {
        let room = max_plans(world);
        change(world, ctx.player, |plans| plans.add(req.avatar_id, room))
    } else {
        Retcode::CAN_NOT_FIND_AVATAR
    };

    AddAvatarTrainingPlanRsp { retcode: retcode.0, ..Default::default() }
}

pub(crate) fn on_remove_plan(
    world: &mut World,
    ctx: &HandlerCtx,
    req: RemoveAvatarTrainingPlanReq,
) -> RemoveAvatarTrainingPlanRsp {
    let retcode = change(world, ctx.player, |plans| {
        plans.remove(req.avatar_id);
        Ok(())
    });

    RemoveAvatarTrainingPlanRsp { retcode: retcode.0, ..Default::default() }
}

pub(crate) fn on_set_plan(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SetAvatarTrainingPlanReq,
) -> SetAvatarTrainingPlanRsp {
    let plan = req.plan.unwrap_or_default();
    let retcode = change(world, ctx.player, |plans| plans.set(plan));

    SetAvatarTrainingPlanRsp { retcode: retcode.0, ..Default::default() }
}

fn max_plans(world: &World) -> usize {
    let guide = &world.resource::<GameData>().0.avatar().training_guide;
    let room = guide.get(GUIDE_ROW).map(|row| row.max_plans);

    room.filter(|room| *room != 0).unwrap_or(DEFAULT_MAX_PLANS) as usize
}

/// Applies the change, then sends the whole plan, as the client keeps none of its own.
fn change(
    world: &mut World,
    player: Entity,
    apply: impl FnOnce(&mut TrainingPlans) -> Result<(), Retcode>,
) -> Retcode {
    let mut player_entity = world.entity_mut(player);
    let mut plans = player_entity
        .entry::<TrainingPlans>()
        .or_default()
        .into_mut();
    if let Err(retcode) = apply(&mut plans) {
        return retcode;
    }

    let notify = plans_notify(world, player);
    if let (Some(uid), Some(notify)) = (world.get::<PlayerUid>(player).map(|uid| uid.0), notify) {
        send(world, Recipient::Player(uid), notify);
    }

    Retcode::SUCC
}

/// `None` for a player who never planned.
pub(super) fn plans_notify(world: &World, player: Entity) -> Option<AvatarTrainingPlanNotify> {
    let plans = world.get::<TrainingPlans>(player)?;

    Some(AvatarTrainingPlanNotify { plan_list: plans.0.clone(), ..Default::default() })
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActionReasonType;

    use super::*;
    use crate::avatar::{AddNotify, notify_all, obtain};
    use crate::basic::testing::{Harness, NOW, OTHER_AVATAR, UNARMED_AVATAR};

    fn with_avatar() -> Harness {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            reason,
            AddNotify::Skip,
        );
        harness.sent();

        harness
    }

    fn add(harness: &mut Harness, avatar: AvatarId) -> i32 {
        let ctx = harness.ctx();
        let req = AddAvatarTrainingPlanReq { avatar_id: avatar.0, ..Default::default() };

        on_add_plan(&mut harness.world, &ctx, req).retcode
    }

    fn set(harness: &mut Harness, plan: AvatarTrainingPlan) -> i32 {
        let ctx = harness.ctx();
        let req = SetAvatarTrainingPlanReq { plan: Some(plan), ..Default::default() };

        on_set_plan(&mut harness.world, &ctx, req).retcode
    }

    fn told(harness: &mut Harness) -> Vec<Vec<AvatarTrainingPlan>> {
        let sent = harness.sent().into_iter();
        let notifies = sent.filter_map(|packet| AvatarTrainingPlanNotify::try_from(packet).ok());

        notifies.map(|notify| notify.plan_list).collect()
    }

    fn targets(avatar: AvatarId) -> AvatarTrainingPlan {
        AvatarTrainingPlan {
            avatar_id: avatar.0,
            avatar_level: 80,
            weapon_level: 70,
            skill_level_list: vec![0, 9, 8],
            ..Default::default()
        }
    }

    #[test]
    fn a_planned_character_keeps_its_targets_through_a_relog() {
        let mut harness = with_avatar();
        add(&mut harness, OTHER_AVATAR);
        assert_eq!(set(&mut harness, targets(OTHER_AVATAR)), Retcode::SUCC.0);
        let planned = |avatar_id| AvatarTrainingPlan { avatar_id, ..Default::default() };
        assert_eq!(
            told(&mut harness),
            [vec![planned(OTHER_AVATAR.0)], vec![targets(OTHER_AVATAR)]]
        );

        let envelope = harness.snapshot();
        let mut restored = Harness::restored(&envelope, NOW, false);
        let player = restored.player;
        restored.sent();
        notify_all(&mut restored.world, player);

        assert_eq!(told(&mut restored), [vec![targets(OTHER_AVATAR)]]);
    }

    #[test]
    fn a_removed_character_leaves_an_empty_plan_for_the_client() {
        let mut harness = with_avatar();
        add(&mut harness, OTHER_AVATAR);
        harness.sent();

        let ctx = harness.ctx();
        let req = RemoveAvatarTrainingPlanReq { avatar_id: OTHER_AVATAR.0, ..Default::default() };
        let rsp = on_remove_plan(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(told(&mut harness), [Vec::new()]);
    }

    #[test]
    fn a_character_the_player_lacks_or_never_planned_is_refused() {
        let mut harness = with_avatar();

        let lacking = add(&mut harness, UNARMED_AVATAR);
        let unplanned = set(&mut harness, targets(OTHER_AVATAR));

        assert_eq!(lacking, Retcode::CAN_NOT_FIND_AVATAR.0);
        assert_eq!(unplanned, Retcode::FAIL.0);
        assert!(told(&mut harness).is_empty());
    }

    #[test]
    fn a_full_plan_takes_no_more_characters_but_keeps_a_planned_one() {
        let mut plans = TrainingPlans::default();

        assert_eq!(plans.add(1, 2), Ok(()));
        assert_eq!(plans.add(2, 2), Ok(()));
        assert_eq!(plans.add(3, 2), Err(Retcode::FAIL));
        assert_eq!(plans.add(1, 2), Ok(()));
        assert_eq!(plans.0.len(), 2);
    }
}
