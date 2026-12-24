//! The frame worn around the profile picture and the frames items unlocked.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{Retcode, SetPlayerHeadFrameReq, SetPlayerHeadFrameRsp};
use open_shen_resources::ItemUseOp;

use super::{Profile, current, profile_picture, rebuild_shared};
use crate::event::{PlayerEventKind, ProfileField, emit_player};
use crate::item::UsedUnlocks;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProfileFrameId(pub u32);

/// The plain frame, the one no item unlocks.
const DEFAULT_FRAME: ProfileFrameId = ProfileFrameId(100_000);

/// The client's code, which base `retcode.proto` lacks.
const PROFILE_FRAME_NOT_UNLOCKED: Retcode = Retcode(7052);

/// The default frame and each used frame item's.
pub(super) fn unlocked_frames(world: &World, player: Entity) -> BTreeSet<ProfileFrameId> {
    let materials = &world.resource::<GameData>().0.item().materials;
    let mut frames = BTreeSet::from([DEFAULT_FRAME]);
    let Some(used) = world.get::<UsedUnlocks>(player) else {
        return frames;
    };

    for item in used.iter() {
        let uses = materials
            .get(item)
            .into_iter()
            .flat_map(|row| &row.item_use);
        for item_use in uses.filter(|item_use| item_use.use_op == ItemUseOp::UnlockProfileFrame) {
            let frame = item_use.use_param.first().and_then(|id| id.parse().ok());
            frames.extend(frame.map(ProfileFrameId));
        }
    }

    frames
}

pub(super) fn on_set_head_frame(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SetPlayerHeadFrameReq,
) -> SetPlayerHeadFrameRsp {
    let result = wear_frame(world, ctx.player, ProfileFrameId(req.frame_id));
    let retcode = result.err().unwrap_or(Retcode::SUCC);

    SetPlayerHeadFrameRsp {
        profile_picture: Some(profile_picture(&current(world, ctx.player))),
        retcode: retcode.0,
        ..Default::default()
    }
}

fn wear_frame(world: &mut World, player: Entity, frame: ProfileFrameId) -> Result<(), Retcode> {
    if !unlocked_frames(world, player).contains(&frame) {
        return Err(PROFILE_FRAME_NOT_UNLOCKED);
    }

    let mut profile = world.get_mut::<Profile>(player).ok_or(Retcode::FAIL)?;
    profile.head_frame = frame;
    rebuild_shared(world, player);
    let field = ProfileField::HeadImage;
    emit_player(world, player, PlayerEventKind::ProfileChanged { field });

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActionReasonType;
    use open_shen_types::ItemCount;

    use super::*;
    use crate::basic::testing::{FRAME_ITEM, Harness};
    use crate::item::grant;

    const ITEM_FRAME: ProfileFrameId = ProfileFrameId(100_011);

    fn wear(harness: &mut Harness, frame: ProfileFrameId) -> SetPlayerHeadFrameRsp {
        let ctx = harness.ctx();
        let req = SetPlayerHeadFrameReq { frame_id: frame.0, ..Default::default() };

        on_set_head_frame(&mut harness.world, &ctx, req)
    }

    #[test]
    fn a_frame_is_worn_only_once_its_item_was_used() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let refused = wear(&mut harness, ITEM_FRAME);

        assert_eq!(refused.retcode, PROFILE_FRAME_NOT_UNLOCKED.0);
        assert_eq!(refused.profile_picture.unwrap().frame_id, 0);

        let item = [ItemCount { item: FRAME_ITEM, count: 1 }];
        grant(
            &mut harness.world,
            player,
            &item,
            ActionReasonType::SHOP.into(),
        );
        let worn = wear(&mut harness, ITEM_FRAME);

        assert_eq!(worn.retcode, Retcode::SUCC.0);
        assert_eq!(worn.profile_picture.unwrap().frame_id, ITEM_FRAME.0);
        let card = &harness.world.get::<PlayerCard>(player).unwrap().0;
        assert_eq!(
            card.profile_picture.as_ref().unwrap().frame_id,
            ITEM_FRAME.0
        );
    }

    #[test]
    fn the_default_frame_needs_no_item() {
        let mut harness = Harness::spawned();

        assert_eq!(
            unlocked_frames(&harness.world, harness.player),
            [DEFAULT_FRAME].into()
        );
        assert_eq!(wear(&mut harness, DEFAULT_FRAME).retcode, Retcode::SUCC.0);
    }
}
