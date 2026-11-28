//! The `feature-role-combat/run` save part: the `RoleCombat` run.

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::AvatarId;

use crate::cast::CastSource;
use crate::proto::cast_bin::Source;
use crate::proto::{CastBin, RoleCombatCompBin, RunBin};
use crate::run::{RoleCombat, Run, RunState};
use crate::{DifficultyId, ScheduleId, TrialAvatarId};

/// A save from before acts moved on holds 0, and its run was on its first act.
const FIRST_SAVED_ACT: u32 = 1;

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
        act: run.act,
        team: run.team.iter().map(|avatar| avatar.0).collect(),
        ..RunBin::default()
    }
}

/// A cast slot saved without a source is dropped; no act is under way after a load.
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
        act: bin.act.max(FIRST_SAVED_ACT),
        team: bin.team.into_iter().map(AvatarId).collect(),
        in_act: false,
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
            act: 2,
            team: vec![AvatarId(10_000_089), AvatarId(10_000_096)],
            in_act: false,
        };

        let mut bytes = Vec::new();
        run_to_bin(&run).encode(&mut bytes);

        let decoded = RunBin::decode(&bytes).unwrap();
        assert_eq!(run_from_bin(decoded), run);
    }

    #[test]
    fn an_act_under_way_is_not_saved_and_an_old_save_is_on_act_one() {
        let mut run = Run::start(ScheduleId(31), DifficultyId(127), Vec::new());
        run.in_act = true;
        let old = RunBin {
            schedule_id: 31,
            ..RunBin::default()
        };

        let mut bytes = Vec::new();
        run_to_bin(&run).encode(&mut bytes);

        let reloaded = run_from_bin(RunBin::decode(&bytes).unwrap());
        assert!(!reloaded.in_act);
        assert_eq!(run_from_bin(old).act, 1);
    }
}
