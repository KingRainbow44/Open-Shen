//! `DrawPlaySyncMixin`: the shots of paint on an object, as its client tells them.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::ability_invoke_entry::AbilityData;
use open_shen_proto::game::{AbilityMixinRecoverInfo, MixinRecoverDrawPlayInfo};
use open_shen_resources::{ConfigMixin, MixinKind};
use tracing::debug;

use crate::exec::mixins::{MixinSlot, MixinState, MixinStates, set_state};
use crate::exec::{ExecCtx, ExecError, MixinHooks};

/// The highest limit of `CONST_VALUE_DRAW_PLAY_PAINT_LIMIT`, past which the client drops shots.
const MAX_SHOTS_PER_RECEIVER: u32 = 256;
/// Far past any object of 7.3, so a made-up list can't grow the board.
const MAX_RECEIVERS: usize = 16;
/// Bits in a packed shot, the client leaves the rest at 0.
const SHOT_BITS: u32 = 26;
const COLOR_MASK: u32 = 0b111;
const BLANK_COLOR: u32 = 7;

pub(super) const HOOKS: MixinHooks = MixinHooks {
    on_invoke: Some(sync),
    on_added: Some(added),
    on_removed: None,
    on_owner_killed: None,
};

/// The shots on a paintable object, each packed into one word by the client.
///
/// Bits 0 to 2 hold the color, 3 and 4 the size, then z, y and x take 7 bits each.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PaintBoard {
    shots: Vec<u32>,
    receiver_counts: Vec<u32>,
}

impl PaintBoard {
    /// None when a receiver holds too many shots, the counts don't add up or a word is no shot.
    pub fn new(shots: Vec<u32>, receiver_counts: Vec<u32>) -> Option<Self> {
        let in_limit = receiver_counts.len() <= MAX_RECEIVERS
            && receiver_counts
                .iter()
                .all(|count| *count <= MAX_SHOTS_PER_RECEIVER);
        let total: u64 = receiver_counts.iter().copied().map(u64::from).sum();
        let are_shots = shots.iter().all(|shot| shot >> SHOT_BITS == 0);

        (in_limit && are_shots && total == shots.len() as u64)
            .then_some(Self { shots, receiver_counts })
    }

    pub fn shots(&self) -> &[u32] {
        &self.shots
    }

    /// How many of the shots each receiver of the object holds, in order.
    pub fn receiver_counts(&self) -> &[u32] {
        &self.receiver_counts
    }

    /// 0 is red, 6 brown and 7 blank.
    pub fn colors(&self) -> impl Iterator<Item = u32> + '_ {
        self.shots.iter().map(|shot| shot & COLOR_MASK)
    }

    /// Whether no shot on it has a color.
    pub fn is_blank(&self) -> bool {
        self.colors().all(|color| color == BLANK_COLOR)
    }
}

/// None for an object that takes no paint, an empty board before the first sync.
pub fn synced_paint(world: &World, entity: Entity) -> Option<PaintBoard> {
    let states = world.get::<MixinStates>(entity)?;

    states.iter().find_map(|(_, _, state)| match state {
        MixinState::Paint(board) => Some(board),
        _ => None,
    })
}

fn added(
    world: &mut World,
    ctx: &ExecCtx,
    _: &ConfigMixin,
    slot: MixinSlot,
) -> Result<(), ExecError> {
    let state = MixinState::Paint(PaintBoard::default());
    set_state(world, ctx.entity, slot, MixinKind::DrawPlaySync, state);

    Ok(())
}

/// Takes the whole board, which comes with every sync.
fn sync(
    world: &mut World,
    ctx: &ExecCtx,
    _: &ConfigMixin,
    slot: MixinSlot,
) -> Result<(), ExecError> {
    let AbilityData::AbilityMixinAvatarDrawPlaySyncMixin(msg) = ctx.payload else {
        debug!("{}: paint sync invoke without its payload", ctx.entity);
        return Ok(());
    };

    let board = PaintBoard::new(msg.paint_info_list.clone(), msg.paint_count_list.clone());
    let Some(board) = board else {
        debug!("{}: paint sync past the limits, dropped", ctx.entity);
        return Ok(());
    };

    let is_painted = |held: PaintBoard| !held.is_blank();
    let from_guest = ctx.sender != Some(world.resource::<WorldOwner>().uid);
    // A guest's first board is blank until its client has loaded the painted one.
    if from_guest && board.is_blank() && synced_paint(world, ctx.entity).is_some_and(is_painted) {
        debug!("{}: blank paint sync of a guest, dropped", ctx.entity);
        return Ok(());
    }

    let state = MixinState::Paint(board);
    set_state(world, ctx.entity, slot, MixinKind::DrawPlaySync, state);

    Ok(())
}

/// The recover info, nothing for a board without a shot.
pub(super) fn recovered(board: &PaintBoard) -> Option<AbilityMixinRecoverInfo> {
    if board.shots.is_empty() {
        return None;
    }

    let info = MixinRecoverDrawPlayInfo {
        paint_info_list: board.shots.clone(),
        paint_count_list: board.receiver_counts.clone(),
        ..MixinRecoverDrawPlayInfo::default()
    };

    Some(AbilityMixinRecoverInfo {
        draw_play_info: Some(info),
        ..AbilityMixinRecoverInfo::default()
    })
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        AbilityInvocationsNotify, AbilityInvokeEntry, AbilityInvokeEntryHead,
        AbilityMixinAvatarDrawPlaySyncMixin,
    };
    use open_shen_resources::{Area, LocalId, MixinParams, ResourcePack, ResourcesConfig};
    use open_shen_types::{FightProp, Uid, Vec3};

    use super::*;
    use crate::exec::mixins::recover_infos;
    use crate::exec::testing::{Stage, mixin};
    use crate::instance::ids::InstancedAbilityId;
    use crate::testing::{GUEST, OWNER};

    const SITE: LocalId = LocalId::AbilityMixin { mixin: 0, config: 0, action: 0 };
    /// One throw of the 7.3 client's Paint Seelie on a statue.
    const RED: u32 = 0x01EC_1800;
    /// What the 7.3 client syncs for an object nobody painted.
    const BLANK: u32 = 0x01FB_F7E7;

    fn painted(shots: &[u32], counts: &[u32]) -> AbilityData {
        AbilityData::AbilityMixinAvatarDrawPlaySyncMixin(AbilityMixinAvatarDrawPlaySyncMixin {
            paint_info_list: shots.to_vec(),
            paint_count_list: counts.to_vec(),
            is_host: true,
            ..AbilityMixinAvatarDrawPlaySyncMixin::default()
        })
    }

    #[test]
    fn the_color_of_a_shot_is_its_low_three_bits() {
        let board = PaintBoard::new(vec![RED, BLANK], vec![1, 1]).expect("two receivers");
        assert_eq!(board.colors().collect::<Vec<_>>(), [0, 7]);
    }

    #[test]
    fn a_board_whose_counts_miss_the_shots_or_pass_the_limit_is_refused() {
        let full = MAX_SHOTS_PER_RECEIVER as usize;
        assert!(PaintBoard::new(vec![RED; full], vec![MAX_SHOTS_PER_RECEIVER]).is_some());

        assert_eq!(PaintBoard::new(vec![RED], vec![2]), None);
        assert_eq!(PaintBoard::new(vec![RED], vec![]), None);
        let over = PaintBoard::new(vec![RED; full + 1], vec![MAX_SHOTS_PER_RECEIVER + 1]);
        assert_eq!(over, None);
        assert_eq!(PaintBoard::new(vec![], vec![0; MAX_RECEIVERS + 1]), None);
        assert_eq!(PaintBoard::new(vec![RED], vec![u32::MAX, 2]), None);
    }

    #[test]
    fn a_board_with_a_word_past_the_bits_of_a_shot_is_refused() {
        let highest = (1 << SHOT_BITS) - 1;
        assert!(PaintBoard::new(vec![RED, highest], vec![2]).is_some());
        assert_eq!(PaintBoard::new(vec![RED, highest + 1], vec![2]), None);
    }

    #[test]
    fn a_board_is_blank_until_a_shot_has_a_color() {
        let blank = |shots: &[u32]| {
            let count = shots.len() as u32;
            PaintBoard::new(shots.to_vec(), vec![count]).map(|board| board.is_blank())
        };

        assert_eq!(blank(&[]), Some(true));
        assert_eq!(blank(&[BLANK, BLANK]), Some(true));
        assert_eq!(blank(&[BLANK, RED]), Some(false));
    }

    #[test]
    fn the_shot_limit_is_the_highest_of_the_real_pack() {
        let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
            return;
        };

        let config = ResourcesConfig { path: path.into() };
        let pack = ResourcePack::load(&config, &[Area::Item]).unwrap();
        let limits = pack
            .item()
            .const_values
            .get("CONST_VALUE_DRAW_PLAY_PAINT_LIMIT");
        let highest = limits
            .expect("the paint limits")
            .iter()
            .filter_map(|limit| limit.parse::<u32>().ok())
            .max();
        assert_eq!(highest, Some(MAX_SHOTS_PER_RECEIVER));
    }

    #[test]
    fn a_painted_object_recovers_the_last_board_its_client_synced() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let statue = stage.avatar;
        assert_eq!(synced_paint(&stage.harness.world, statue), None);

        let site = mixin(MixinKind::DrawPlaySync, MixinParams::None);
        let id = stage.ability(statue, vec![(SITE, site)], &[]);
        let unsynced = synced_paint(&stage.harness.world, statue);
        assert_eq!(unsynced, Some(PaintBoard::default()));
        assert!(recover_infos(&stage.harness.world, statue).is_empty());

        stage.invoke(statue, id, SITE, None, painted(&[BLANK], &[1]));
        stage.invoke(statue, id, SITE, None, painted(&[RED], &[1]));
        stage.invoke(statue, id, SITE, None, painted(&[RED], &[9]));

        let infos = recover_infos(&stage.harness.world, statue);
        let info = infos[0].draw_play_info.as_ref().expect("the board");
        assert_eq!(info.paint_info_list, [RED]);
        assert_eq!(info.paint_count_list, [1]);
    }

    fn sync_from(stage: &mut Stage, uid: Uid, id: InstancedAbilityId, shots: &[u32]) -> Vec<u32> {
        let statue = stage.avatar;
        let head = AbilityInvokeEntryHead {
            instanced_ability_id: id.0,
            local_id: SITE.encode(),
            ..AbilityInvokeEntryHead::default()
        };

        let entry = AbilityInvokeEntry {
            entity_id: stage.harness.entity_id(statue),
            head: Some(head),
            ability_data: painted(shots, &[shots.len() as u32]),
            is_ignore_auth: true,
            ..AbilityInvokeEntry::default()
        };

        let notify = AbilityInvocationsNotify {
            invokes: vec![entry],
            ..AbilityInvocationsNotify::default()
        };
        stage.harness.ability_invoke(uid, notify);
        let board = synced_paint(&stage.harness.world, statue).expect("a board");

        board.shots().to_vec()
    }

    #[test]
    fn a_guest_wipes_no_paint_with_a_blank_board_but_its_host_does() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let scene = stage.harness.big_world();
        stage.harness.enter(GUEST, scene, Vec3::ZERO);
        let site = mixin(MixinKind::DrawPlaySync, MixinParams::None);
        let id = stage.ability(stage.avatar, vec![(SITE, site)], &[]);

        assert_eq!(sync_from(&mut stage, GUEST, id, &[BLANK]), [BLANK]);
        assert_eq!(sync_from(&mut stage, OWNER, id, &[RED]), [RED]);
        assert_eq!(sync_from(&mut stage, GUEST, id, &[BLANK]), [RED]);
        assert_eq!(sync_from(&mut stage, GUEST, id, &[RED, RED]), [RED, RED]);
        assert_eq!(sync_from(&mut stage, OWNER, id, &[BLANK]), [BLANK]);
    }
}
