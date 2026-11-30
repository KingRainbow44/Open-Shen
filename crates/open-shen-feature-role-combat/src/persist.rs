//! The `feature-role-combat/run` save part: the `RoleCombat` run.

use open_shen_ecs::prelude::*;
use open_shen_protobuf::Message;
use open_shen_types::AvatarId;

use crate::cast::CastSource;
use crate::proto::cast_bin::Source;
use crate::proto::{CastBin, RoleCombatCompBin, RunBin};
use crate::run::{Fight, RoleCombat, Run, RunState};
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
        levels: run.levels.clone(),
        ..RunBin::default()
    }
}

/// A cast slot saved without a source is dropped; no fight is under way after a load.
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
        levels: bin.levels,
        fight: Fight::Idle,
        targets: Vec::new(),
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
            levels: vec![911, 0, 903],
            fight: Fight::Idle,
            targets: Vec::new(),
        };

        let mut bytes = Vec::new();
        run_to_bin(&run).encode(&mut bytes);

        let decoded = RunBin::decode(&bytes).unwrap();
        assert_eq!(run_from_bin(decoded), run);
    }

    #[test]
    fn a_mid_run_save_without_its_rounds_won_counts_them_from_its_act() {
        let bin = RunBin {
            schedule_id: 31,
            difficulty_id: 127,
            state: RunState::ReadySelectAvatar as u32,
            act: 2,
            ..RunBin::default()
        };

        let run = run_from_bin(bin);

        assert_eq!(crate::fight::won_rounds(&run), 1);
    }

    fn saved(run: &Run) -> Vec<u8> {
        let mut bytes = Vec::new();
        run_to_bin(run).encode(&mut bytes);
        bytes
    }

    #[test]
    fn a_fight_under_way_leaves_the_save_as_it_was() {
        let idle = Run::start(ScheduleId(31), DifficultyId(127), Vec::new());
        let fighting = Run {
            fight: Fight::UnderWay,
            ..idle.clone()
        };

        assert_eq!(saved(&fighting), saved(&idle));
    }

    #[test]
    fn a_save_from_before_acts_moved_on_or_rolls_is_on_act_one_with_nothing_rolled() {
        let old = RunBin {
            schedule_id: 31,
            ..RunBin::default()
        };

        let run = run_from_bin(old);

        assert_eq!(run.act, 1);
        assert!(run.levels.is_empty());
    }
}
