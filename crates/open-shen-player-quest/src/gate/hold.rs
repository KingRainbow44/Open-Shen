//! What a main keeps from its player when the accept data runs out partway through it.

use std::collections::BTreeSet;

use open_shen_resources::{QuestExec, QuestExecType, QuestTables, SubQuestRow};
use open_shen_types::{MainQuestId, QuestId};

use crate::exec::is_place_lock;

/// Something a quest exec takes and only a later exec of the same main gives back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Hold {
    GameTime,
    Team,
    HiddenWaypoint,
    WorldScene,
}

/// The first step, by order, the main can't reach, and what its earlier steps still hold there.
pub(super) fn held_at_gap(
    tables: &QuestTables,
    main: MainQuestId,
) -> Option<(QuestId, BTreeSet<Hold>)> {
    let mut held = Held::default();
    for row in tables
        .subs_of(main)
        .iter()
        .filter_map(|&id| tables.subs.get(id))
    {
        if row.accept.is_none() {
            return Some((row.id, held.kinds()));
        }
        held.run_step(row);
    }

    None
}

#[derive(Default)]
struct Held {
    game_time: bool,
    team: bool,
    /// Scene, then point.
    waypoints: BTreeSet<(u32, u32)>,
    world_scenes: BTreeSet<u32>,
}

impl Held {
    fn run_step(&mut self, row: &SubQuestRow) {
        let begin = row.accept.iter().flat_map(|accept| &accept.begin_exec);
        for exec in begin.chain(&row.finish_exec) {
            self.run(exec);
        }
    }

    fn run(&mut self, exec: &QuestExec) {
        let Some(kind) = exec.kind.known() else {
            return;
        };

        match kind {
            QuestExecType::SetIsGameTimeLocked | QuestExecType::SetIsGameTimeLockedV2 => {
                self.game_time = numbers(exec, 0) == [1];
            }
            QuestExecType::LockMirrorAvatarTeam if is_place_lock(exec) => {}
            QuestExecType::LockAvatarTeam
            | QuestExecType::LockAvatarTeamV2
            | QuestExecType::LockMirrorAvatarTeam
            | QuestExecType::GrantTrialAvatarAndLockTeam
            | QuestExecType::GrantTrialAvatarAndLockTeamV2
            | QuestExecType::GrantTrialAvatarBatchAndLockTeam
            | QuestExecType::GrantTrialAvatarBatchAndLockTeamV2 => self.team = true,
            QuestExecType::UnlockAvatarTeam
            | QuestExecType::UnlockAvatarTeamV2
            | QuestExecType::UnlockMirrorAvatarTeam => self.team = false,
            QuestExecType::HideScenePoint => self.waypoints.extend(scene_points(exec)),
            QuestExecType::UnhideScenePoint => {
                for point in scene_points(exec) {
                    self.waypoints.remove(&point);
                }
            }
            QuestExecType::LockPlayerWorldScene => self.world_scenes.extend(numbers(exec, 0)),
            QuestExecType::UnlockPlayerWorldScene => {
                for scene in numbers(exec, 0) {
                    self.world_scenes.remove(&scene);
                }
            }
            _ => {}
        }
    }

    fn kinds(&self) -> BTreeSet<Hold> {
        let holds = [
            (self.game_time, Hold::GameTime),
            (self.team, Hold::Team),
            (!self.waypoints.is_empty(), Hold::HiddenWaypoint),
            (!self.world_scenes.is_empty(), Hold::WorldScene),
        ];

        holds
            .into_iter()
            .filter_map(|(held, hold)| held.then_some(hold))
            .collect()
    }
}

/// `["3", "1286,1287"]`: a scene, then its points.
fn scene_points(exec: &QuestExec) -> Vec<(u32, u32)> {
    let Some(&scene) = numbers(exec, 0).first() else {
        return Vec::new();
    };

    numbers(exec, 1)
        .into_iter()
        .map(|point| (scene, point))
        .collect()
}

/// The numbers of one param's `,` list, none when it is missing.
fn numbers(exec: &QuestExec, index: usize) -> Vec<u32> {
    let list = exec.params.get(index).map_or("", |param| &**param);
    list.split(',')
        .filter_map(|piece| piece.trim().parse().ok())
        .collect()
}
