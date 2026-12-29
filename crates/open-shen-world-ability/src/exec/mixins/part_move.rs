//! `PartMoveMixin`: a part of an object that slides or turns, as its client tells it.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::ability_invoke_entry::AbilityData;
use open_shen_resources::{ConfigMixin, MixinKind};
use open_shen_types::Vec3;
use tracing::debug;

use crate::exec::mixins::{MixinSlot, MixinState, MixinStates, set_state};
use crate::exec::{ExecCtx, ExecError};

/// Where the part stood before its move and how far that move is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PartMove {
    /// Local to the part's parent.
    start_pos: Vec3,
    /// In degrees.
    start_rot: Vec3,
    /// The client's server time in milliseconds, pauses taken off.
    started_at_ms: u64,
    /// 0 waits, 1 moves and 2 has arrived.
    state: u32,
}

impl PartMove {
    /// The client's own recover list: both halves of the time, the state, then the start by 1000.
    pub(super) fn recover_data(&self) -> Vec<u32> {
        let head = [
            (self.started_at_ms >> u32::BITS) as u32,
            self.started_at_ms as u32,
            self.state,
        ];
        let start = [self.start_pos, self.start_rot]
            .into_iter()
            .flat_map(|vector| [vector.x, vector.y, vector.z]);

        head.into_iter()
            .chain(start.map(|value| (value * 1000.0) as i32 as u32))
            .collect()
    }
}

/// Keeps the last report for whoever sees the object next.
pub(super) fn sync(
    world: &mut World,
    ctx: &ExecCtx,
    _: &ConfigMixin,
    slot: MixinSlot,
) -> Result<(), ExecError> {
    let AbilityData::AbilityMixinPartMove(msg) = ctx.payload else {
        debug!("{}: part move invoke without its payload", ctx.entity);
        return Ok(());
    };

    // Only the first report names the start.
    let start = msg.pos.as_ref().zip(msg.rot.as_ref());
    let start = start.map(|(pos, rot)| (from_vector(pos), from_vector(rot)));
    let held = world
        .get::<MixinStates>(ctx.entity)
        .and_then(|held| held.get(slot))
        .and_then(|state| match state {
            MixinState::PartMove(part) => Some((part.start_pos, part.start_rot)),
            _ => None,
        });
    let Some((start_pos, start_rot)) = start.or(held) else {
        debug!("{}: part move without a start, dropped", ctx.entity);
        return Ok(());
    };

    let state = MixinState::PartMove(PartMove {
        start_pos,
        start_rot,
        started_at_ms: msg.timestamp,
        state: msg.state,
    });

    set_state(world, ctx.entity, slot, MixinKind::PartMove, state);

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::AbilityMixinPartMove;
    use open_shen_resources::{LocalId, MixinParams};
    use open_shen_types::FightProp;

    use super::*;
    use crate::exec::mixins::recover_infos;
    use crate::exec::testing::{Stage, mixin};

    const SITE: LocalId = LocalId::AbilityMixin { mixin: 0, config: 0, action: 0 };
    const STARTED_AT: u64 = 1_766_800_000_123;

    fn report(start: Option<(Vec3, Vec3)>, timestamp: u64, state: u32) -> AbilityData {
        AbilityData::AbilityMixinPartMove(AbilityMixinPartMove {
            pos: start.map(|(pos, _)| to_vector(pos)),
            rot: start.map(|(_, rot)| to_vector(rot)),
            timestamp,
            state,
            ..AbilityMixinPartMove::default()
        })
    }

    #[test]
    fn a_moved_part_recovers_its_start_and_the_last_state_its_client_told() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let rock = stage.avatar;
        let site = mixin(MixinKind::PartMove, MixinParams::None);
        let id = stage.ability(rock, vec![(SITE, site)], &[]);
        assert!(recover_infos(&stage.harness.world, rock).is_empty());

        let start = (Vec3::new(0.0, 1.5, -0.25), Vec3::new(0.0, 90.0, 0.0));
        stage.invoke(rock, id, SITE, None, report(Some(start), STARTED_AT, 0));
        stage.invoke(rock, id, SITE, None, report(None, STARTED_AT + 5, 2));

        let infos = recover_infos(&stage.harness.world, rock);
        let started = STARTED_AT + 5;
        let time = [(started >> 32) as u32, started as u32];
        let minus_quarter = -250_i32 as u32;
        assert_eq!(infos[0].data_list[..2], time);
        assert_eq!(
            infos[0].data_list[2..],
            [2, 0, 1500, minus_quarter, 0, 90_000, 0]
        );
    }

    #[test]
    fn a_part_whose_start_was_never_told_recovers_nothing() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let rock = stage.avatar;
        let site = mixin(MixinKind::PartMove, MixinParams::None);
        let id = stage.ability(rock, vec![(SITE, site)], &[]);

        stage.invoke(rock, id, SITE, None, report(None, STARTED_AT, 1));

        assert!(recover_infos(&stage.harness.world, rock).is_empty());
    }
}
