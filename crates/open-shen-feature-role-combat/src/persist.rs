//! The `feature-role-combat/run` save part: the `RoleCombat` run.

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::AvatarId;

use crate::cast::CastSource;
use crate::proto::cast_bin::Source;
use crate::proto::{CastBin, RoleCombatCompBin, RunBin};
use crate::run::{RoleCombat, Run, RunState};
use crate::{DifficultyId, ScheduleId, TrialAvatarId};

pub const RUN: PersistEntry = PersistEntry {
    tag: "feature-role-combat/run",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed,
    save,
    load,
};

fn changed(cx: &DirtyCx) -> bool {
    changed_on_root::<RoleCombat>(cx)
}

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let role_combat = cx.root().get::<RoleCombat>().cloned().unwrap_or_default();

    let bin = RoleCombatCompBin {
        run: role_combat.run.as_ref().map(run_to_bin),
        ..RoleCombatCompBin::default()
    };
    bin.encode(out);
    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let bin = RoleCombatCompBin::decode(bytes)?;

    let loaded = RoleCombat {
        run: bin.run.map(run_from_bin),
    };
    cx.world().entity_mut(root).insert(loaded);
    Ok(())
}

fn run_to_bin(run: &Run) -> RunBin {
    let cast = run.cast.iter().map(|source| {
        let source = match *source {
            CastSource::Own(avatar) => Source::AvatarId(avatar.0),
            CastSource::Trial(trial) => Source::TrialId(trial.0),
        };
        CastBin {
            source: Some(source),
            ..CastBin::default()
        }
    });

    RunBin {
        schedule_id: run.schedule.0,
        difficulty_id: run.difficulty.0,
        state: run.state as u32,
        coin: run.coin,
        cast: cast.collect(),
        ..RunBin::default()
    }
}

/// A cast slot saved without a source is dropped.
fn run_from_bin(bin: RunBin) -> Run {
    let cast = bin.cast.into_iter().filter_map(|slot| match slot.source? {
        Source::AvatarId(id) => Some(CastSource::Own(AvatarId(id))),
        Source::TrialId(id) => Some(CastSource::Trial(TrialAvatarId(id))),
    });

    Run {
        schedule: ScheduleId(bin.schedule_id),
        difficulty: DifficultyId(bin.difficulty_id),
        state: RunState::from_wire(bin.state),
        coin: bin.coin,
        cast: cast.collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_survives_its_save_part() {
        let run = Run {
            schedule: ScheduleId(31),
            difficulty: DifficultyId(127),
            state: RunState::ReadyEnterFight,
            cast: vec![
                CastSource::Own(AvatarId(10_000_089)),
                CastSource::Trial(TrialAvatarId(6062)),
            ],
            coin: 40,
        };

        let mut bytes = Vec::new();
        run_to_bin(&run).encode(&mut bytes);

        let decoded = RunBin::decode(&bytes).unwrap();
        assert_eq!(run_from_bin(decoded), run);
    }
}
