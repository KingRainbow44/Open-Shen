//! The bird pinball of a quest's dungeon, which the client plays on a page of its own.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{BirdPinballSettleReq, BirdPinballSettleRsp, BirdPinballStartNotify};
use open_shen_types::Retcode;
use open_shen_world_scene::events::TransferFinished;

use crate::enter::fresh::enter_again;
use crate::error::DungeonError;
use crate::instance::{DungeonPhase, DungeonScene, dungeon_of, reset};
use crate::settle::{DungeonOutcome, FailReason, settle};

/// Opens the page for an arrival in the game, which nothing else does.
///
/// A relogin loses the result page, so a settled run starts over for the new game.
pub(crate) fn on_transfer_finished(world: &mut World, finished: &TransferFinished) {
    let Some(player) = world.resource::<PlayerIndex>().get(finished.uid) else {
        return;
    };
    let Some(game) = game_of(world, player) else {
        return;
    };

    match game.phase {
        DungeonPhase::Closing(_) => return,
        DungeonPhase::Settled(_) => reset(world, game.scene),
        DungeonPhase::Created | DungeonPhase::Running => {}
    }

    let notify = BirdPinballStartNotify {
        level_id: game.level_id,
        ..BirdPinballStartNotify::default()
    };
    send(world, Recipient::Player(finished.uid), notify);
}

/// Settles by the client's word, as the whole game runs there.
///
/// An error opens no result page, so a run settled before this is answered by its own outcome.
pub(crate) fn on_settle(
    world: &mut World,
    ctx: &HandlerCtx,
    req: BirdPinballSettleReq,
) -> BirdPinballSettleRsp {
    let Some(game) = game_of(world, ctx.player) else {
        return BirdPinballSettleRsp {
            retcode: Retcode::FAIL.0,
            ..BirdPinballSettleRsp::default()
        };
    };

    let outcome = match game.phase {
        DungeonPhase::Settled(outcome) | DungeonPhase::Closing(outcome) => outcome,
        DungeonPhase::Created | DungeonPhase::Running if req.is_succ => DungeonOutcome::Success,
        DungeonPhase::Created | DungeonPhase::Running => DungeonOutcome::Fail(FailReason::Quit),
    };
    settle(world, game.scene, outcome);

    BirdPinballSettleRsp {
        score: req.score,
        is_succ: outcome == DungeonOutcome::Success,
        ..BirdPinballSettleRsp::default()
    }
}

/// Enters the game anew, as its page asks by an entry: after the result or from the pause menu.
pub fn play_again(world: &mut World, player: Entity) -> Result<(), DungeonError> {
    let can_restart =
        game_of(world, player).is_some_and(|game| !matches!(game.phase, DungeonPhase::Closing(_)));
    if can_restart {
        enter_again(world, player)?;
    }

    Ok(())
}

/// A run of a pinball dungeon.
struct Game {
    scene: Entity,
    level_id: u32,
    phase: DungeonPhase,
}

/// The game the player stands in.
fn game_of(world: &World, player: Entity) -> Option<Game> {
    let scene = dungeon_of(world, player)?;
    let run = world.get::<DungeonScene>(scene)?;
    let data = &world.resource::<GameData>().0;

    Some(Game {
        scene,
        level_id: data.dungeon().only_pinball_level(run.def.id)?,
        phase: run.phase,
    })
}

#[cfg(test)]
mod tests {
    use open_shen_world_scene::enter::{LoginEnter, LoginEnterKind, begin_login_enter};
    use open_shen_world_scene::movement::location::SavedPresence;

    use super::*;
    use crate::Jump;
    use crate::testing::*;

    fn won() -> BirdPinballSettleReq {
        BirdPinballSettleReq {
            is_succ: true,
            score: 500,
            ..BirdPinballSettleReq::default()
        }
    }

    /// The run in `DUNGEON_SCENE` after `OWNER` ended the game with `result`.
    fn ended(result: BirdPinballSettleReq) -> (Harness, Entity, BirdPinballSettleRsp) {
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, PINBALL);

        let answer = harness.request(OWNER, result);
        harness.settle();

        (harness, scene, answer)
    }

    fn phase(harness: &Harness, scene: Entity) -> DungeonPhase {
        harness.world.get::<DungeonScene>(scene).unwrap().phase
    }

    #[test]
    fn arriving_in_the_pinball_dungeon_opens_the_page_of_its_level() {
        let mut harness = Harness::new();

        harness.enter(OWNER, PINBALL);

        let opened: Vec<u32> = harness
            .sent::<BirdPinballStartNotify>()
            .iter()
            .map(|(_, notify)| notify.level_id)
            .collect();
        assert_eq!(opened, [PINBALL_LEVEL]);
    }

    #[test]
    fn a_dungeon_without_a_level_opens_no_page() {
        let mut harness = Harness::new();

        harness.enter(OWNER, FIGHT);

        assert!(harness.sent::<BirdPinballStartNotify>().is_empty());
    }

    #[test]
    fn a_finished_game_wins_the_dungeon_and_answers_its_score() {
        let (harness, scene, answer) = ended(won());

        assert_eq!(
            phase(&harness, scene),
            DungeonPhase::Settled(DungeonOutcome::Success)
        );
        assert_eq!(
            (answer.retcode, answer.score, answer.is_succ),
            (0, 500, true)
        );
    }

    #[test]
    fn a_game_left_early_fails_the_dungeon_and_is_answered_too() {
        let left = BirdPinballSettleReq { is_succ: false, ..won() };

        let (harness, scene, answer) = ended(left);

        let failed = DungeonOutcome::Fail(FailReason::Quit);
        assert_eq!(phase(&harness, scene), DungeonPhase::Settled(failed));
        assert_eq!((answer.retcode, answer.is_succ), (0, false));
    }

    #[test]
    fn a_result_from_another_dungeon_is_refused_and_settles_nothing() {
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, FIGHT);

        let answer: BirdPinballSettleRsp = harness.request(OWNER, won());

        assert_eq!(answer.retcode, Retcode::FAIL.0);
        assert_eq!(phase(&harness, scene), DungeonPhase::Running);
    }

    #[test]
    fn playing_again_enters_a_new_run_that_keeps_the_way_back() {
        let (mut harness, old, _) = ended(won());
        let back = Jump {
            dungeon_id: REVISED,
            arrival: None,
            entry_point: None,
        };
        let mut run = harness.world.get_mut::<DungeonScene>(old).unwrap();
        run.quit_to = Some(back);
        let player = harness.player(OWNER);

        play_again(&mut harness.world, player).unwrap();

        harness.settle();
        harness.arrive(OWNER);
        let scene = dungeon_of(&harness.world, player).unwrap();
        assert_ne!(scene, old);
        let run = harness.world.get::<DungeonScene>(scene).unwrap();
        assert_eq!(
            (run.phase, run.quit_to),
            (DungeonPhase::Running, Some(back))
        );
    }

    #[test]
    fn a_retry_in_the_middle_of_a_game_enters_a_new_run() {
        let mut harness = Harness::new();
        let old = harness.enter(OWNER, PINBALL);
        let player = harness.player(OWNER);

        play_again(&mut harness.world, player).unwrap();

        harness.settle();
        harness.arrive(OWNER);
        let scene = dungeon_of(&harness.world, player).unwrap();
        assert_ne!(scene, old);
        assert_eq!(phase(&harness, scene), DungeonPhase::Running);
    }

    #[test]
    fn a_second_press_before_the_new_run_is_reached_changes_nothing() {
        let mut harness = Harness::new();
        harness.enter(OWNER, PINBALL);
        let player = harness.player(OWNER);
        play_again(&mut harness.world, player).unwrap();
        let entering = harness.entering(OWNER);

        play_again(&mut harness.world, player).unwrap();

        assert!(entering.is_some());
        assert_eq!(harness.entering(OWNER), entering);
    }

    #[test]
    fn a_result_the_run_did_not_wait_for_is_answered_by_how_the_run_ended() {
        let (mut harness, scene, _) = ended(won());
        let left = BirdPinballSettleReq { is_succ: false, ..won() };

        let answer: BirdPinballSettleRsp = harness.request(OWNER, left);

        assert!(answer.is_succ);
        assert_eq!(
            phase(&harness, scene),
            DungeonPhase::Settled(DungeonOutcome::Success)
        );
    }

    #[test]
    fn a_relogin_after_the_result_opens_the_page_for_a_game_that_counts_anew() {
        let left = BirdPinballSettleReq { is_succ: false, ..won() };
        let (mut harness, scene, _) = ended(left);
        let player = harness.player(OWNER);
        let saved = SavedPresence {
            cur_scene: Some(DUNGEON_SCENE),
            ..SavedPresence::default()
        };
        harness.world.entity_mut(player).insert(saved);
        harness.sent::<BirdPinballStartNotify>();

        let relogin = LoginEnter { kind: LoginEnterKind::Relogin };
        begin_login_enter(&mut harness.world, player, relogin).unwrap();
        harness.settle();
        harness.arrive(OWNER);

        assert_eq!(harness.sent::<BirdPinballStartNotify>().len(), 1);
        assert_eq!(phase(&harness, scene), DungeonPhase::Running);
        let answer: BirdPinballSettleRsp = harness.request(OWNER, won());
        assert!(answer.is_succ);
    }
}
