//! The places outside a dungeon where a running step fields the player's shooter.

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::trial::DelNotify;
use open_shen_resources::QuestExec;
use open_shen_types::{QuestId, Retcode, SceneId, Vec3};

use super::mirror::{
    end_unwanted_shooter, holds_shooter, is_locked_by_another, lend_shooter, run_waiting,
};
use crate::exec::{ExecCx, ExecError, ExecParams};
use crate::intent::{RangeEdge, RegisterQuestSceneRange};
use crate::reads::WorldReads;
use crate::state::QuestState;
use crate::{api, notify};

/// How much farther out the usual team comes back, so walking the edge doesn't flip the team.
const WAY_OUT_M: f32 = 20.0;

/// Scene `params[3]`, `"x,y,z,radius"` in `params[4]` of a mirror lock that names the shooter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ShooterPlace {
    scene_id: SceneId,
    center: Vec3,
    radius_m: f32,
}

impl ShooterPlace {
    pub fn read(exec: &QuestExec) -> Result<Self, ExecError> {
        const PLACE: usize = 4;

        let params = ExecParams::of(exec);
        let scene_id = params.u32(3).map(SceneId)?;
        let raw = exec
            .params
            .get(PLACE)
            .ok_or(ExecError::MissingParam { index: PLACE })?;
        let bad = || params.bad(PLACE, "x,y,z,radius");
        let numbers: Result<Vec<f32>, _> = raw.split(',').map(str::parse).collect();
        let [x, y, z, radius_m] = numbers.map_err(|_| bad())?[..] else {
            return Err(bad());
        };

        Ok(Self { scene_id, center: Vec3::new(x, y, z), radius_m })
    }

    fn holds(&self, world: &World, player: Entity) -> bool {
        let location = (WorldReads::of(world).location)(world, player);
        location.is_some_and(|at| self.is_within(at, 0.0))
    }

    /// Whether a shooter fielded here stays.
    ///
    /// A player whose transfer loads is nowhere, so we wait for its end.
    pub fn keeps(&self, world: &World, player: Entity) -> bool {
        let location = (WorldReads::of(world).location)(world, player);
        location.is_none_or(|at| self.is_within(at, WAY_OUT_M))
    }

    fn is_within(&self, (scene_id, pos): (SceneId, Vec3), margin_m: f32) -> bool {
        scene_id == self.scene_id && self.center.distance(pos) <= self.radius_m + margin_m
    }
}

/// Fields the shooter in the step's place or the usual team outside it, and waits for the edge.
pub(super) fn settle(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let place = ShooterPlace::read(exec)?;
    if api::state(cx.world, cx.player, cx.quest) != QuestState::Unfinished {
        return Err(ExecError::Refused(Retcode::FAIL));
    }

    let is_in = if holds_shooter(cx.world, cx.player) {
        place.keeps(cx.world, cx.player)
    } else {
        place.holds(cx.world, cx.player)
    };

    let (edge, radius) = if is_in && is_locked_by_another(cx.world, cx.player, cx.main) {
        // That quest needs its team, so we look again with the player's next step.
        (RangeEdge::ReachShooterPlace, place.radius_m)
    } else if is_in {
        lend_shooter(cx, None)?;
        (RangeEdge::LeaveShooterPlace, place.radius_m + WAY_OUT_M)
    } else {
        end_unwanted_shooter(cx.world, cx.player, DelNotify::Send);
        (RangeEdge::ReachShooterPlace, place.radius_m)
    };

    if let Some(uid) = notify::uid(cx.world, cx.player) {
        let register = RegisterQuestSceneRange {
            uid,
            quest: cx.quest,
            edge,
            scene_id: place.scene_id,
            center: place.center,
            radius,
        };
        request(cx.world, register);
    }

    Ok(())
}

/// Whether a team lock holds only near its place, so leaving gives the usual team back.
pub(crate) fn is_place_lock(exec: &QuestExec) -> bool {
    ShooterPlace::read(exec).is_ok()
}

/// The player went over the edge of the place `quest` names.
pub(crate) fn cross_shooter_place(world: &mut World, player: Entity, quest: QuestId) {
    run_waiting(world, player, |waiting| {
        waiting.quest == quest && waiting.place().is_some()
    });
}

/// World-scene forgets the edges on a relog, and a transfer jumps over them.
pub(crate) fn rearm_shooter_places(world: &mut World, player: Entity) {
    run_waiting(world, player, |waiting| waiting.place().is_some());
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::avatar::ChooseAvatar;
    use open_shen_player_core::avatar::{self, AddNotify, ObtainOutcome};
    use open_shen_player_core::team::specified::{is_specified, set_specified};
    use open_shen_player_core::team::{init_first_team, lock};
    use open_shen_proto::game::ActionReasonType;
    use open_shen_resources::{QuestExecType, TypeName};
    use open_shen_types::AvatarId;

    use super::*;
    use crate::exec::EXECS;
    use crate::exec::trial::mirror::{
        end_place_loan, lock_mirror_avatar_team, unlock_mirror_avatar_team,
    };
    use crate::exec::trial::{grant_trial_avatar_and_lock_team, unlock_avatar_team};
    use crate::gate::Gate;
    use crate::gate::handler::Handlers;
    use crate::ops::{AcceptSource, QuestOp};
    use crate::testing::{Harness, MAIN, NEXT, PLACED_STEPS, QUEST, SHOOTER, TRAVELER, run_exec};
    use crate::trigger::{Entered, QuestTrigger, trigger};

    const BIG_WORLD: SceneId = SceneId(3);
    const FIRST: QuestId = PLACED_STEPS[0].0;
    const SECOND: QuestId = PLACED_STEPS[1].0;

    /// Nowhere while a transfer loads.
    #[derive(Resource, Clone, Copy)]
    struct StandsAt(Option<(SceneId, f32)>);

    struct Walk {
        harness: Harness,
        usual: Vec<AvatarId>,
    }

    impl Walk {
        /// A player with the Traveler as the usual team, `x` away from the first place.
        fn at(x: f32) -> Self {
            Self::from(Harness::new(), x)
        }

        fn from(mut harness: Harness, x: f32) -> Self {
            harness.world.resource_mut::<Handlers>().execs = EXECS;
            harness
                .world
                .insert_resource(StandsAt(Some((BIG_WORLD, x))));
            harness.world.insert_resource(WorldReads {
                location: |world, _| {
                    let (scene_id, x) = world.resource::<StandsAt>().0?;
                    Some((scene_id, Vec3::new(x, 0.0, 0.0)))
                },
                ..WorldReads::default()
            });

            let (world, player) = (&mut harness.world, harness.player);
            let reason = ActionReasonType::INIT_AVATAR;
            let outcome = avatar::obtain(world, player, TRAVELER, reason, AddNotify::Skip);
            let ObtainOutcome::Created { guid } = outcome else {
                panic!("no avatar: {outcome:?}");
            };
            world.entity_mut(player).insert(ChooseAvatar(guid));
            init_first_team(world, player, guid);

            Self { harness, usual: vec![TRAVELER] }
        }

        fn accept(&mut self, quest: QuestId) {
            let source = AcceptSource::Gm;
            let accept = QuestOp::Accept { quest, source, gate: Gate::Honour };
            self.harness.push(accept);
        }

        fn stand(&mut self, place: Option<(SceneId, f32)>) {
            self.harness.world.insert_resource(StandsAt(place));
        }

        fn raise(&mut self, raised: QuestTrigger) {
            trigger(&mut self.harness.world, self.harness.player, raised);
        }

        /// Goes to `x` over the edge of `quest`'s place.
        fn cross(&mut self, quest: QuestId, x: f32) {
            self.stand(Some((BIG_WORLD, x)));
            self.raise(QuestTrigger::CrossShooterPlace { quest });
        }

        /// Enters another scene, or the first after a login.
        fn enter(&mut self, scene_id: SceneId, x: f32) {
            self.stand(Some((scene_id, x)));
            self.raise(QuestTrigger::EnterScene { scene_id, kind: Entered::Other });
            self.raise(QuestTrigger::TransferFinished { scene_id });
        }

        /// A teleport within the big world, with a quest update while it loads.
        ///
        /// It raises no `EnterScene`.
        fn teleport(&mut self, x: f32) {
            self.stand(None);
            self.raise(QuestTrigger::GameTime { minutes: 100 });
            self.stand(Some((BIG_WORLD, x)));
            self.raise(QuestTrigger::TransferFinished { scene_id: BIG_WORLD });
        }

        fn fielded(&self) -> Vec<AvatarId> {
            let world = &self.harness.world;
            let team = world.get::<ActiveTeam>(self.harness.player).unwrap();
            let avatars = team.avatars.iter();
            avatars
                .map(|avatar| world.get::<Avatar>(*avatar).unwrap().avatar_id)
                .collect()
        }

        /// The edges asked for since the last look, with their radius.
        fn edges(&mut self) -> Vec<(RangeEdge, f32)> {
            self.harness.settle();
            let edges = [
                (RangeEdge::ReachShooterPlace, 100.0),
                (RangeEdge::LeaveShooterPlace, 120.0),
            ];
            let asked = self.harness.intents();
            edges
                .into_iter()
                .filter(|(edge, radius)| {
                    let names = |intent: &String| {
                        intent.contains(&format!("{edge:?}"))
                            && intent.contains(&format!("radius: {radius:?}"))
                    };
                    asked.iter().any(names)
                })
                .collect()
        }
    }

    #[test]
    fn a_step_fields_the_shooter_only_in_its_place() {
        let mut walk = Walk::at(500.0);
        walk.accept(FIRST);
        assert_eq!(walk.fielded(), walk.usual);
        assert_eq!(walk.edges(), [(RangeEdge::ReachShooterPlace, 100.0)]);

        walk.cross(FIRST, 90.0);
        assert_eq!(walk.fielded(), [SHOOTER]);
        assert!(
            walk.edges()
                .contains(&(RangeEdge::LeaveShooterPlace, 120.0))
        );

        walk.cross(FIRST, 130.0);
        assert_eq!(walk.fielded(), walk.usual);
        assert!(!lock::is_locked(&walk.harness.world, walk.harness.player));
    }

    #[test]
    fn a_player_already_in_the_place_is_the_shooter_as_the_step_starts() {
        let mut walk = Walk::at(10.0);

        walk.accept(FIRST);
        assert_eq!(walk.fielded(), [SHOOTER]);

        walk.harness.push(QuestOp::Finish { quest: FIRST });
        assert_eq!(walk.fielded(), walk.usual);
    }

    #[test]
    fn a_teleport_out_and_back_swaps_the_team_without_an_edge() {
        let mut walk = Walk::at(10.0);
        walk.accept(FIRST);

        walk.teleport(3000.0);
        assert_eq!(walk.fielded(), walk.usual);
        walk.teleport(10.0);
        assert_eq!(walk.fielded(), [SHOOTER]);
        // The same numbers in another scene are another place.
        walk.enter(SceneId(7), 10.0);
        assert_eq!(walk.fielded(), walk.usual);
    }

    #[test]
    fn a_quest_update_while_a_teleport_loads_leaves_the_shooter() {
        let mut walk = Walk::at(10.0);
        walk.accept(FIRST);

        walk.stand(None);
        walk.raise(QuestTrigger::GameTime { minutes: 100 });
        assert_eq!(walk.fielded(), [SHOOTER]);

        walk.harness.push(QuestOp::Finish { quest: FIRST });
        assert_eq!(walk.fielded(), walk.usual);
    }

    #[test]
    fn a_relog_in_the_place_fields_the_shooter_again() {
        let mut walk = Walk::at(10.0);
        walk.accept(FIRST);

        // The login starts the step over before the player is in any scene.
        walk.stand(None);
        walk.harness.login();
        assert_eq!(walk.fielded(), walk.usual);
        walk.enter(BIG_WORLD, 10.0);

        assert_eq!(walk.fielded(), [SHOOTER]);
    }

    #[test]
    fn a_guest_sends_the_shooter_home() {
        let mut walk = Walk::at(10.0);
        walk.accept(FIRST);

        walk.harness.set_players(2);
        walk.teleport(10.0);

        assert!(!walk.fielded().contains(&SHOOTER));
        assert!(!lock::is_locked(&walk.harness.world, walk.harness.player));
    }

    #[test]
    fn where_two_steps_places_overlap_the_shooter_stays_until_the_last_ends() {
        let mut walk = Walk::at(75.0);
        walk.accept(FIRST);
        walk.accept(SECOND);

        walk.harness.push(QuestOp::Finish { quest: FIRST });
        assert_eq!(walk.fielded(), [SHOOTER]);

        walk.harness.push(QuestOp::Finish { quest: SECOND });
        assert_eq!(walk.fielded(), walk.usual);
    }

    #[test]
    fn leaving_one_place_for_the_next_keeps_the_shooter() {
        let mut walk = Walk::at(75.0);
        walk.accept(FIRST);
        walk.accept(SECOND);

        walk.cross(FIRST, 160.0);

        assert_eq!(walk.fielded(), [SHOOTER]);
    }

    #[test]
    fn another_running_quests_team_stays_in_the_place_and_the_shooter_comes_after_it() {
        type Run = fn(&mut ExecCx, &QuestExec) -> Result<(), ExecError>;
        let lenders: [(Run, Run, &str); 2] = [
            (lock_mirror_avatar_team, unlock_mirror_avatar_team, "1,2"),
            (grant_trial_avatar_and_lock_team, unlock_avatar_team, "1"),
        ];

        for (lend, unlock, trials) in lenders {
            let mut walk = Walk::from(Harness::with_live_quest(), 500.0);
            // A lend stays only for a finished step, as every lock is a finish exec.
            walk.harness.push(QuestOp::Finish { quest: QUEST });
            run_exec(&mut walk.harness, QUEST, MAIN, lend, &[trials]).unwrap();
            let lent = walk.fielded();
            assert_ne!(lent, walk.usual);
            walk.accept(FIRST);

            for x in [90.0, 130.0, 90.0] {
                walk.cross(FIRST, x);
                assert_eq!(walk.fielded(), lent);
                assert!(lock::is_locked(&walk.harness.world, walk.harness.player));
            }
            let reach = (RangeEdge::ReachShooterPlace, 100.0);
            assert!(walk.edges().contains(&reach));

            run_exec(&mut walk.harness, NEXT, MAIN, unlock, &[]).unwrap();
            walk.cross(FIRST, 90.0);
            assert_eq!(walk.fielded(), [SHOOTER]);
        }
    }

    #[test]
    fn an_unlock_of_another_quest_leaves_the_shooter() {
        let mut walk = Walk::from(Harness::with_live_quest(), 10.0);
        walk.accept(FIRST);

        run_exec(&mut walk.harness, QUEST, MAIN, unlock_avatar_team, &[]).unwrap();

        assert_eq!(walk.fielded(), [SHOOTER]);
    }

    #[test]
    fn a_team_locked_over_the_shooter_outlasts_the_way_out() {
        let mut walk = Walk::from(Harness::with_live_quest(), 10.0);
        walk.accept(FIRST);
        walk.harness.push(QuestOp::Finish { quest: QUEST });
        let lend = grant_trial_avatar_and_lock_team;
        run_exec(&mut walk.harness, QUEST, MAIN, lend, &["1"]).unwrap();
        let lent = walk.fielded();
        assert!(lent != [SHOOTER] && lent != walk.usual);

        walk.cross(FIRST, 130.0);
        assert_eq!(walk.fielded(), lent);

        run_exec(&mut walk.harness, QUEST, MAIN, unlock_avatar_team, &[]).unwrap();
        assert!(!lock::is_locked(&walk.harness.world, walk.harness.player));
    }

    #[test]
    fn leaving_the_scene_ends_the_loan_before_the_next_scene_sets_its_team() {
        let mut walk = Walk::at(10.0);
        walk.accept(FIRST);

        walk.stand(None);
        let (world, player) = (&mut walk.harness.world, walk.harness.player);
        end_place_loan(world, player);
        assert!(set_specified(world, player, &[TRAVELER], 1));
        walk.enter(SceneId(7), 10.0);

        assert!(is_specified(&walk.harness.world, walk.harness.player));
        assert_eq!(walk.fielded(), walk.usual);
    }

    #[test]
    fn a_lock_without_a_place_is_refused() {
        let place = |params: &[&str]| {
            let exec = QuestExec {
                kind: TypeName::Known(QuestExecType::LockMirrorAvatarTeam),
                params: params.iter().map(|param| Box::from(*param)).collect(),
            };
            ShooterPlace::read(&exec)
        };

        let missing = place(&["shooter", "1", "1", "3"]);
        assert!(matches!(missing, Err(ExecError::MissingParam { index: 4 })));
        let short = place(&["shooter", "1", "1", "3", "1,2,3"]);
        assert!(matches!(short, Err(ExecError::BadParam { index: 4, .. })));
        let unreadable = place(&["shooter", "1", "1", "3", "10,x5,20,30,40"]);
        assert!(matches!(
            unreadable,
            Err(ExecError::BadParam { index: 4, .. })
        ));
        let read = place(&["shooter", "1", "1", "3", "-1.5,2,3,40"]).unwrap();
        assert_eq!(read.center, Vec3::new(-1.5, 2.0, 3.0));
        assert_eq!((read.scene_id, read.radius_m), (BIG_WORLD, 40.0));
    }
}
