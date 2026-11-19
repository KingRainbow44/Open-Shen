//! 7.2 trace effects, recovered from the 7.2 data and client.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AvatarChangeTraceEffectReq, AvatarChangeTraceEffectRsp, AvatarGainTraceEffectNotify, Retcode,
};
use open_shen_types::{Guid, ItemId};

use super::{by_guid, info};

/// A trace effect, the `itemId` of its `AvatarTraceEffectExcelConfigData` row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TraceEffectId(pub u32);

/// Player entity: the cosmetics the player owns.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Wardrobe {
    pub trace_effects: BTreeSet<TraceEffectId>,
}

/// Avatar entity: the cosmetics it wears.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AvatarFashion {
    pub trace_effect: Option<TraceEffectId>,
}

/// Built only by `check_trace`.
#[derive(Debug)]
pub struct TracePlan {
    avatar: Entity,
    trace: Option<TraceEffectId>,
}

/// `ITEM_USE_UNLOCK_AVATAR_TRACE`; false for an unknown or already owned trace effect.
pub fn unlock_trace_effect(world: &mut World, player: Entity, trace: TraceEffectId) -> bool {
    let data = world.resource::<GameData>().0.clone();
    if data.avatar().trace_effects.get(ItemId(trace.0)).is_none() {
        return false;
    }
    let mut player_entity = world.entity_mut(player);
    let mut wardrobe = player_entity.entry::<Wardrobe>().or_default().into_mut();
    if !wardrobe.trace_effects.insert(trace) {
        return false;
    }

    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        let notify = AvatarGainTraceEffectNotify {
            trace_effect_id: trace.0,
            ..Default::default()
        };
        send(world, Recipient::Player(uid), notify);
    }
    true
}

/// `None` takes the trace effect off; one the player lacks or made for another avatar is `FAIL`.
pub fn check_trace(
    world: &World,
    player: Entity,
    guid: Guid,
    trace: Option<TraceEffectId>,
) -> Result<TracePlan, Retcode> {
    let avatar = by_guid(world, player, guid).ok_or(Retcode::CAN_NOT_FIND_AVATAR)?;
    let Some(trace) = trace else {
        return Ok(TracePlan { avatar, trace });
    };
    let owned = world
        .get::<Wardrobe>(player)
        .is_some_and(|wardrobe| wardrobe.trace_effects.contains(&trace));
    let data = &world.resource::<GameData>().0;
    let row = data.avatar().trace_effects.get(ItemId(trace.0));
    let avatar_id = world.get::<Avatar>(avatar).map(|avatar| avatar.avatar_id);
    if !owned || row.map(|row| row.avatar_id) != avatar_id {
        return Err(Retcode::FAIL);
    }

    Ok(TracePlan {
        avatar,
        trace: Some(trace),
    })
}

pub fn set_trace(world: &mut World, plan: TracePlan) {
    let TracePlan { avatar, trace } = plan;
    let mut fashion = world
        .get::<AvatarFashion>(avatar)
        .copied()
        .unwrap_or_default();
    fashion.trace_effect = trace;
    world.entity_mut(avatar).insert(fashion);
    info::write_scene_info(world, avatar);
}

pub(crate) fn on_avatar_change_trace_effect(
    world: &mut World,
    ctx: &HandlerCtx,
    req: AvatarChangeTraceEffectReq,
) -> AvatarChangeTraceEffectRsp {
    let trace = (req.trace_effect_id != 0).then_some(TraceEffectId(req.trace_effect_id));
    let retcode = match check_trace(world, ctx.player, Guid(req.avatar_guid), trace) {
        Ok(plan) => {
            set_trace(world, plan);
            Retcode::SUCC
        }
        Err(retcode) => retcode,
    };
    AvatarChangeTraceEffectRsp {
        retcode: retcode.0,
        avatar_guid: req.avatar_guid,
        trace_effect_id: req.trace_effect_id,
        ..Default::default()
    }
}

pub(crate) fn owned_trace_effects(world: &World, player: Entity) -> Vec<u32> {
    world
        .get::<Wardrobe>(player)
        .into_iter()
        .flat_map(|wardrobe| &wardrobe.trace_effects)
        .map(|trace| trace.0)
        .collect()
}

pub(crate) fn worn_trace_effect(world: &World, avatar: Entity) -> u32 {
    world
        .get::<AvatarFashion>(avatar)
        .and_then(|fashion| fashion.trace_effect)
        .map_or(0, |trace| trace.0)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::ActionReasonType;

    use super::*;
    use crate::avatar::{AddNotify, ObtainOutcome, avatar_data_notify, avatar_info, by_id, obtain};
    use crate::basic::testing::{AETHER_TRACE, Harness, OTHER_AVATAR, OTHER_TRACE};

    fn with_avatar() -> (Harness, Entity, Guid) {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        let outcome = obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            reason,
            AddNotify::Skip,
        );
        let ObtainOutcome::Created { guid } = outcome else {
            panic!("no avatar: {outcome:?}");
        };
        harness.sent();
        let avatar = by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        (harness, avatar, guid)
    }

    #[test]
    fn unlocking_a_trace_effect_adds_it_to_the_wardrobe() {
        let (mut harness, _, _) = with_avatar();
        let player = harness.player;

        assert!(unlock_trace_effect(&mut harness.world, player, OTHER_TRACE));
        assert!(!unlock_trace_effect(
            &mut harness.world,
            player,
            OTHER_TRACE
        ));
        assert!(!unlock_trace_effect(
            &mut harness.world,
            player,
            TraceEffectId(1)
        ));

        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        assert_eq!(kinds, [MessageKind::AvatarGainTraceEffectNotify]);
        let gain = AvatarGainTraceEffectNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!(gain.trace_effect_id, OTHER_TRACE.0);
        let data = avatar_data_notify(&harness.world, player);
        assert_eq!(data.owned_trails_list, [OTHER_TRACE.0]);
    }

    #[test]
    fn a_trace_effect_goes_only_on_its_avatar() {
        let (mut harness, avatar, guid) = with_avatar();
        let player = harness.player;
        unlock_trace_effect(&mut harness.world, player, OTHER_TRACE);
        unlock_trace_effect(&mut harness.world, player, AETHER_TRACE);
        let world = &harness.world;

        let foreign = check_trace(world, player, guid, Some(AETHER_TRACE));
        assert_eq!(foreign.unwrap_err(), Retcode::FAIL);
        let unowned = check_trace(world, player, guid, Some(TraceEffectId(1)));
        assert_eq!(unowned.unwrap_err(), Retcode::FAIL);
        let plan = check_trace(world, player, guid, Some(OTHER_TRACE)).unwrap();
        set_trace(&mut harness.world, plan);

        let info = avatar_info(&harness.world, avatar).unwrap();
        assert_eq!(info.trace_effect_id, OTHER_TRACE.0);
        let scene = &harness.world.get::<AvatarSceneInfo>(avatar).unwrap().0;
        assert_eq!(scene.trace_effect_id, OTHER_TRACE.0);
    }

    #[test]
    fn a_trace_effect_the_player_lacks_is_refused() {
        let (harness, _, guid) = with_avatar();

        let unowned = check_trace(&harness.world, harness.player, guid, Some(OTHER_TRACE));

        assert_eq!(unowned.unwrap_err(), Retcode::FAIL);
    }

    #[test]
    fn trace_effect_zero_takes_it_off() {
        let (mut harness, avatar, guid) = with_avatar();
        let player = harness.player;
        unlock_trace_effect(&mut harness.world, player, OTHER_TRACE);
        let plan = check_trace(&harness.world, player, guid, Some(OTHER_TRACE)).unwrap();
        set_trace(&mut harness.world, plan);
        let ctx = harness.ctx();

        let req = AvatarChangeTraceEffectReq {
            avatar_guid: guid.0,
            trace_effect_id: 0,
            ..Default::default()
        };
        let rsp = on_avatar_change_trace_effect(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!((rsp.avatar_guid, rsp.trace_effect_id), (guid.0, 0));
        assert_eq!(worn_trace_effect(&harness.world, avatar), 0);
    }

    #[test]
    fn the_trace_handler_answers_can_not_find_avatar_for_an_unknown_guid() {
        let (mut harness, _, guid) = with_avatar();
        let ctx = harness.ctx();
        let req = AvatarChangeTraceEffectReq {
            avatar_guid: guid.0 + 99,
            trace_effect_id: OTHER_TRACE.0,
            ..Default::default()
        };

        let rsp = on_avatar_change_trace_effect(&mut harness.world, &ctx, req);

        assert_eq!(rsp.retcode, Retcode::CAN_NOT_FIND_AVATAR.0);
        assert_eq!(rsp.trace_effect_id, OTHER_TRACE.0);
    }
}
