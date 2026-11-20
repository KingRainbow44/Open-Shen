//! Script cutscenes a scene waits on: every player's finish, or the timer.

use std::collections::BTreeSet;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    CutSceneBeginNotify, CutSceneEndNotify, CutSceneExtraParam, CutSceneFinishNotify,
};
use open_shen_types::{GroupId, Retcode, Uid};
use tracing::debug;

use crate::enter::ScenePresence;
use crate::error::SceneError;
use crate::events::CutSceneEnded;
use crate::scene::{SceneRoot, players_in_scene};

/// Official `SceneMiscComp`'s waiting cutscene, on the scene entity while it plays.
#[derive(Component, Clone, Debug)]
pub struct CutSceneWait {
    pub cutscene_id: u32,
    pub group_id: GroupId,
    pub waiting: BTreeSet<Uid>,
    pub wait: Duration,
    timer: TimerId,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CutScene {
    pub group_id: GroupId,
    pub cutscene_id: u32,
    /// Zero plays it and keeps nothing.
    pub wait: Duration,
    pub extra_param_list: Vec<CutSceneExtraParam>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CutSceneOutcome {
    Finished,
    TimedOut,
}

/// Official `SceneMiscComp::playCutScene`; refused while the scene waits on any cutscene.
pub fn play_cut_scene(
    world: &mut World,
    scene: Entity,
    cutscene: CutScene,
) -> Result<(), SceneError> {
    if world.get::<SceneRoot>(scene).is_none() {
        return Err(SceneError::UnknownEntity(scene));
    }
    if let Some(wait) = world.get::<CutSceneWait>(scene) {
        return Err(SceneError::CutSceneWaiting(wait.cutscene_id));
    }

    let waits = !cutscene.wait.is_zero();
    let notify = CutSceneBeginNotify {
        cutscene_id: cutscene.cutscene_id,
        is_wait_others: waits,
        extra_param_list: cutscene.extra_param_list,
        ..CutSceneBeginNotify::default()
    };
    let to = Recipient::Scene {
        scene,
        except: None,
    };
    send(world, to, notify);

    if !waits {
        return Ok(());
    }

    let spec = TimerSpec {
        clock: Clock::Game(scene),
        delay: cutscene.wait,
        repeat: Repeat::Once,
        owner: scene,
        callback: on_wait_over,
        payload: 0,
    };
    let timer = schedule(world, spec).expect("a scene root carries its clock");
    let wait = CutSceneWait {
        cutscene_id: cutscene.cutscene_id,
        group_id: cutscene.group_id,
        waiting: players_in_scene(world, scene).into_iter().collect(),
        wait: cutscene.wait,
        timer,
    };
    world.entity_mut(scene).insert(wait);

    Ok(())
}

pub(crate) fn on_cut_scene_finish(
    world: &mut World,
    ctx: &HandlerCtx,
    notify: CutSceneFinishNotify,
) {
    let Some(presence) = world.get::<ScenePresence>(ctx.player).copied() else {
        debug!(
            "{} finished cutscene {} outside any scene",
            ctx.uid, notify.cutscene_id
        );
        return;
    };
    finish(world, presence.scene, ctx.uid, notify.cutscene_id);
}

/// Official `onPlayerLeave`: a player leaving the scene counts as finished.
pub(crate) fn player_left(world: &mut World, scene: Entity, uid: Uid) {
    let Some(cutscene_id) = world
        .get::<CutSceneWait>(scene)
        .map(|wait| wait.cutscene_id)
    else {
        return;
    };
    finish(world, scene, uid, cutscene_id);
}

/// Official `onPlayerEnter`, same-scene jumps included: the last one waited on replays it.
pub(crate) fn player_entered(world: &mut World, scene: Entity, uid: Uid) {
    let Some(wait) = world.get::<CutSceneWait>(scene) else {
        return;
    };
    if !wait.waiting.contains(&uid) {
        return;
    }
    if wait.waiting.len() > 1 {
        let cutscene_id = wait.cutscene_id;
        finish(world, scene, uid, cutscene_id);
        return;
    }

    let wait = world
        .entity_mut(scene)
        .take::<CutSceneWait>()
        .expect("the wait was read just above");
    cancel(world, wait.timer);

    let replay = CutScene {
        group_id: wait.group_id,
        cutscene_id: wait.cutscene_id,
        wait: wait.wait,
        extra_param_list: Vec::new(),
    };
    if let Err(error) = play_cut_scene(world, scene, replay) {
        debug!(
            "{uid} entered, but cutscene {} did not replay: {error}",
            wait.cutscene_id
        );
    }
}

/// Official -1 for another cutscene or a player not waited on; nothing is sent either way.
fn finish(world: &mut World, scene: Entity, uid: Uid, cutscene_id: u32) {
    let Some(mut wait) = world.get_mut::<CutSceneWait>(scene) else {
        debug!("{uid} finished cutscene {cutscene_id}, but {scene} waits on none");
        return;
    };
    if wait.cutscene_id != cutscene_id || !wait.waiting.remove(&uid) {
        debug!("{uid} finished cutscene {cutscene_id}, which {scene} does not wait on for it");
        return;
    }

    if wait.waiting.is_empty() {
        end(world, scene, CutSceneOutcome::Finished);
    }
}

fn on_wait_over(world: &mut World, fired: Fired) {
    end(world, fired.owner, CutSceneOutcome::TimedOut);
}

/// Official `playCutSceneEnd`: retcode 0 when every player finished, -1 on the timer.
fn end(world: &mut World, scene: Entity, outcome: CutSceneOutcome) {
    let Some(wait) = world.entity_mut(scene).take::<CutSceneWait>() else {
        return;
    };
    cancel(world, wait.timer);

    let retcode = match outcome {
        CutSceneOutcome::Finished => Retcode::SUCC,
        CutSceneOutcome::TimedOut => Retcode::FAIL,
    };
    let notify = CutSceneEndNotify {
        cutscene_id: wait.cutscene_id,
        retcode: retcode.0,
        ..CutSceneEndNotify::default()
    };
    let to = Recipient::Scene {
        scene,
        except: None,
    };
    send(world, to, notify);
    let ended = CutSceneEnded {
        scene,
        group_id: wait.group_id,
        cutscene_id: wait.cutscene_id,
        outcome,
    };
    emit(world, ended);
}

#[cfg(test)]
mod tests {
    use open_shen_types::SceneId;

    use super::*;
    use crate::tags::{SceneTagOp, TagOp, set_scene_tag};
    use crate::testing::{self, Harness};

    const CUTSCENE: u32 = 790_271_301;
    const GROUP: GroupId = GroupId(199_002_050);
    const GUEST: Uid = Uid(20);

    fn cutscene(wait_s: u64) -> CutScene {
        CutScene {
            group_id: GROUP,
            cutscene_id: CUTSCENE,
            wait: Duration::from_secs(wait_s),
            extra_param_list: vec![CutSceneExtraParam {
                detail_param_list: vec![1.0, 2.5],
                ..CutSceneExtraParam::default()
            }],
        }
    }

    /// The owner and a guest, both in scene 3.
    fn two_in_scene() -> (Harness, Entity) {
        let mut harness = testing::harness();
        harness.entered_owner();
        let scene = harness.big_world();
        let guest = harness.add_player(GUEST);
        harness.join(guest, scene);
        harness.clear_sent();
        (harness, scene)
    }

    fn finish(harness: &mut Harness, uid: Uid, cutscene_id: u32) {
        let ctx = harness.ctx(uid);
        let notify = CutSceneFinishNotify {
            cutscene_id,
            ..CutSceneFinishNotify::default()
        };
        on_cut_scene_finish(&mut harness.world, &ctx, notify);
    }

    fn advance(world: &mut World, by: Duration) {
        let now = world.resource::<WallClock>().now();
        world
            .resource_mut::<WallClock>()
            .set(now.saturating_add(by));
        advance_clocks(world);
        fire_due(world, &mut |_| {});
    }

    fn ended(harness: &mut Harness, scene: Entity, outcome: CutSceneOutcome) {
        let retcode = match outcome {
            CutSceneOutcome::Finished => 0,
            CutSceneOutcome::TimedOut => -1,
        };
        let end = CutSceneEndNotify {
            cutscene_id: CUTSCENE,
            retcode,
            ..CutSceneEndNotify::default()
        };
        let to = Recipient::Scene {
            scene,
            except: None,
        };
        assert_eq!(harness.sent::<CutSceneEndNotify>(), [(to, end)]);
        assert!(harness.world.get::<CutSceneWait>(scene).is_none());
        harness.settle();
        let event = CutSceneEnded {
            scene,
            group_id: GROUP,
            cutscene_id: CUTSCENE,
            outcome,
        };
        assert_eq!(harness.events::<CutSceneEnded>(), [event]);
    }

    #[test]
    fn a_cutscene_without_a_wait_is_sent_and_keeps_nothing() {
        let (mut harness, scene) = two_in_scene();

        play_cut_scene(&mut harness.world, scene, cutscene(0)).unwrap();

        let begin = CutSceneBeginNotify {
            cutscene_id: CUTSCENE,
            is_wait_others: false,
            extra_param_list: cutscene(0).extra_param_list,
            ..CutSceneBeginNotify::default()
        };
        let to = Recipient::Scene {
            scene,
            except: None,
        };
        assert_eq!(harness.sent::<CutSceneBeginNotify>(), [(to, begin)]);
        assert!(harness.world.get::<CutSceneWait>(scene).is_none());
        play_cut_scene(&mut harness.world, scene, cutscene(0)).unwrap();
    }

    #[test]
    fn a_waiting_cutscene_ends_when_every_player_finishes() {
        let (mut harness, scene) = two_in_scene();

        play_cut_scene(&mut harness.world, scene, cutscene(60)).unwrap();
        let begin = harness.sent::<CutSceneBeginNotify>();
        assert!(begin[0].1.is_wait_others);
        let wait = harness.world.get::<CutSceneWait>(scene).unwrap();
        assert_eq!(wait.waiting, [testing::OWNER, GUEST].into());

        finish(&mut harness, testing::OWNER, CUTSCENE);
        assert!(harness.sent::<CutSceneEndNotify>().is_empty());
        finish(&mut harness, GUEST, CUTSCENE);

        ended(&mut harness, scene, CutSceneOutcome::Finished);
        advance(&mut harness.world, Duration::from_secs(61));
        assert!(harness.sent::<CutSceneEndNotify>().is_empty());
    }

    #[test]
    fn the_timer_ends_a_waiting_cutscene_as_failed() {
        let (mut harness, scene) = two_in_scene();
        play_cut_scene(&mut harness.world, scene, cutscene(18)).unwrap();
        finish(&mut harness, testing::OWNER, CUTSCENE);

        advance(&mut harness.world, Duration::from_secs(17));
        assert!(harness.sent::<CutSceneEndNotify>().is_empty());
        advance(&mut harness.world, Duration::from_secs(1));

        ended(&mut harness, scene, CutSceneOutcome::TimedOut);
    }

    #[test]
    fn another_cutscene_is_refused_while_one_waits() {
        let (mut harness, scene) = two_in_scene();
        play_cut_scene(&mut harness.world, scene, cutscene(60)).unwrap();
        harness.clear_sent();

        for wait_s in [0, 60] {
            let refused = play_cut_scene(&mut harness.world, scene, cutscene(wait_s));
            assert!(matches!(
                refused,
                Err(SceneError::CutSceneWaiting(CUTSCENE))
            ));
        }

        assert!(harness.sent::<CutSceneBeginNotify>().is_empty());
    }

    #[test]
    fn a_finish_for_another_cutscene_or_player_is_ignored() {
        let (mut harness, scene) = two_in_scene();
        let outsider = harness.add_player(Uid(30));
        let dungeon = harness.scene(testing::DUNGEON, crate::kind::SceneKind::Dungeon);
        harness.join(outsider, dungeon);
        play_cut_scene(&mut harness.world, scene, cutscene(60)).unwrap();

        finish(&mut harness, testing::OWNER, CUTSCENE + 1);
        finish(&mut harness, Uid(30), CUTSCENE);
        finish(&mut harness, GUEST, CUTSCENE);
        finish(&mut harness, GUEST, CUTSCENE);

        let wait = harness.world.get::<CutSceneWait>(scene).unwrap();
        assert_eq!(wait.waiting, [testing::OWNER].into());
        assert!(harness.sent::<CutSceneEndNotify>().is_empty());
    }

    fn reload_terrain(harness: &mut Harness) {
        let loading = SceneTagOp {
            tag: testing::LOADING_TAG,
            op: TagOp::Add,
        };
        set_scene_tag(&mut harness.world, SceneId(3), loading).unwrap();
        harness.clear_sent();
    }

    #[test]
    fn a_waited_player_jumping_in_the_scene_counts_as_finished() {
        let mut harness = testing::harness();
        harness.entered_owner();
        harness.add_player(GUEST);
        harness.arrive_until_init(GUEST);
        harness.done_and_post(GUEST);
        let scene = harness.big_world();
        play_cut_scene(&mut harness.world, scene, cutscene(60)).unwrap();
        reload_terrain(&mut harness);

        harness.ready_and_init(testing::OWNER);
        let wait = harness.world.get::<CutSceneWait>(scene).unwrap();
        assert_eq!(wait.waiting, [GUEST].into());
        assert!(harness.sent::<CutSceneBeginNotify>().is_empty());
        finish(&mut harness, GUEST, CUTSCENE);

        ended(&mut harness, scene, CutSceneOutcome::Finished);
    }

    #[test]
    fn the_last_waited_player_jumping_in_the_scene_replays_the_cutscene() {
        let mut harness = testing::harness();
        harness.entered_owner();
        let scene = harness.big_world();
        play_cut_scene(&mut harness.world, scene, cutscene(60)).unwrap();
        advance(&mut harness.world, Duration::from_secs(30));
        reload_terrain(&mut harness);

        harness.ready_and_init(testing::OWNER);

        let begin = CutSceneBeginNotify {
            cutscene_id: CUTSCENE,
            is_wait_others: true,
            ..CutSceneBeginNotify::default()
        };
        let to = Recipient::Scene {
            scene,
            except: None,
        };
        assert_eq!(harness.sent::<CutSceneBeginNotify>(), [(to, begin)]);
        let wait = harness.world.get::<CutSceneWait>(scene).unwrap();
        assert_eq!(wait.waiting, [testing::OWNER].into());
        advance(&mut harness.world, Duration::from_secs(59));
        assert!(harness.sent::<CutSceneEndNotify>().is_empty());
        advance(&mut harness.world, Duration::from_secs(1));
        ended(&mut harness, scene, CutSceneOutcome::TimedOut);
    }

    #[test]
    fn a_player_leaving_the_scene_counts_as_finished() {
        let (mut harness, scene) = two_in_scene();
        play_cut_scene(&mut harness.world, scene, cutscene(60)).unwrap();
        finish(&mut harness, testing::OWNER, CUTSCENE);

        let guest = harness.player(GUEST);
        let vision = crate::entity::VisionContext {
            kind: open_shen_proto::game::VisionType::REMOVE,
            param: 0,
        };
        crate::enter::membership::leave_scene(&mut harness.world, guest, vision);

        ended(&mut harness, scene, CutSceneOutcome::Finished);
        assert_eq!(
            harness.world.get::<SceneRoot>(scene).unwrap().id,
            SceneId(3)
        );
    }
}
