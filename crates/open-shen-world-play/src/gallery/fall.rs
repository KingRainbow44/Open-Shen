//! Official `FallGallery`: balls caught on the way down, then the seconds left at the landing.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    FallPlayerBrief, FallPlayerInfo, GalleryFallCatchNotify, GalleryFallScoreNotify,
    SceneGalleryFallInfo, SceneGalleryInfo, scene_gallery_info,
};
use open_shen_types::{GadgetId, Retcode, Uid};

use crate::gallery::kinds::{GalleryKind, GalleryKindDef, ScoreUpdate};
use crate::gallery::param::{row_param, split_map};
use crate::gallery::{
    Gallery, GalleryStage, PlayerScores, SettleDetail, StopReason, is_single, recipients, scene_s,
    scoring_player, stop,
};

pub(crate) const DEF: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::Fall,
    init,
    can_start: None,
    on_start: None,
    on_stop: None,
    on_player_enter: None,
    fill_info: Some(fill_info),
    settle_detail: Some(settle_detail),
    update_score: Some(update_score),
    on_avatar_died: None,
};

/// Official `GalleryFallParam`, from a row's `param`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FallParam {
    scores: BTreeMap<GadgetId, u32>,
    remain_second_score: u32,
}

impl FallParam {
    /// `["70360137:35,70360139:400", "70360139", "10", ...]`: scores, the final ring, per second.
    pub fn from_param(param: &[String]) -> Option<Self> {
        let [scores, final_ring, remain_second_score, ..] = param else {
            return None;
        };
        let scores = split_map::<u32, u32>(scores, ',')?;
        // Official's config load needs the final ring gadget, then never reads it.
        final_ring.trim().parse::<u32>().ok()?;

        Some(Self {
            scores: scores
                .into_iter()
                .map(|(id, score)| (GadgetId(id), score))
                .collect(),
            remain_second_score: remain_second_score.trim().parse().ok()?,
        })
    }
}

/// Official `FallPlayerInfo`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FallPlayer {
    pub score: u32,
    pub catches: BTreeMap<GadgetId, u32>,
    pub grounded: bool,
    pub time_cost_s: u32,
}

impl FallPlayer {
    /// Returns the ball's score; refused after the landing or for a ball not in the row.
    fn catch(&mut self, ball: GadgetId, param: &FallParam) -> Result<u32, Retcode> {
        if self.grounded {
            return Err(Retcode::FAIL);
        }
        let score = *param.scores.get(&ball).ok_or(Retcode::FAIL)?;
        self.score = self.score.saturating_add(score);
        *self.catches.entry(ball).or_default() += 1;

        Ok(score)
    }

    /// Scores the seconds left once; refused unless `start_s < now_s <= end_s`.
    fn land(
        &mut self,
        now_s: u32,
        (start_s, end_s): (u32, u32),
        param: &FallParam,
    ) -> Result<(), Retcode> {
        if !self.grounded {
            if now_s <= start_s || now_s > end_s {
                return Err(Retcode::FAIL);
            }
            self.time_cost_s = now_s - start_s;
            let remain_score = (end_s - now_s).saturating_mul(param.remain_second_score);
            self.score = self.score.saturating_add(remain_score);
        }
        self.grounded = true;

        Ok(())
    }
}

/// On the gallery entity.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct Fall {
    param: FallParam,
    pub players: BTreeMap<Uid, FallPlayer>,
    single: bool,
}

fn init(world: &mut World, gallery: Entity) -> Result<(), Retcode> {
    let param = row_param(world, gallery).and_then(|param| FallParam::from_param(&param));
    let fall = Fall {
        param: param.ok_or(Retcode::FAIL)?,
        players: BTreeMap::new(),
        single: is_single(world),
    };
    world.entity_mut(gallery).insert(fall);
    Ok(())
}

/// Official `onStop`'s `GalleryFallSettleEvent`.
fn settle_detail(world: &World, gallery: Entity, _: StopReason) -> SettleDetail {
    let (Some(held), Some(fall)) = (world.get::<Gallery>(gallery), world.get::<Fall>(gallery))
    else {
        return SettleDetail::None;
    };
    let score = |uid| fall.players.get(&uid).map(|player| player.score);
    SettleDetail::Fall(PlayerScores::of(held, fall.single, score))
}

/// Table keys `trigger_gadget_id` (a ball caught, 0 for none) and `has_end_game` (landed).
fn update_score(world: &mut World, gallery: Entity, update: &ScoreUpdate) -> Result<(), Retcode> {
    let uid = scoring_player(world, gallery, update)?;
    let ball = GadgetId(u32::try_from(update.get("trigger_gadget_id")).unwrap_or_default());
    let landed = update.flag("has_end_game").unwrap_or_default();

    let held = world.get::<Gallery>(gallery).ok_or(Retcode::FAIL)?;
    let (gallery_id, scene) = (held.id.0, held.scene);
    let GalleryStage::Started { start_s, end_s } = held.stage else {
        return Err(Retcode::FAIL);
    };
    let now_s = scene_s(world, scene);

    let mut fall = world.get_mut::<Fall>(gallery).ok_or(Retcode::FAIL)?;
    let Fall { param, players, .. } = &mut *fall;
    let player = players.entry(uid).or_default();
    let add_score = if ball.0 == 0 {
        0
    } else {
        player.catch(ball, param)?
    };
    if landed {
        player.land(now_s, (start_s, end_s), param)?;
    }
    let caught = catch_notify(gallery_id, add_score, player);
    let scores = GalleryFallScoreNotify {
        uid_brief_map: players
            .iter()
            .map(|(uid, scorer)| (uid.0, brief(*uid, scorer)))
            .collect(),
        gallery_id,
        ..GalleryFallScoreNotify::default()
    };

    send(world, Recipient::Player(uid), caught);
    send(
        world,
        Recipient::Players(recipients(world, gallery)),
        scores,
    );
    if all_landed(world, gallery) {
        stop(world, gallery, StopReason::None, false);
    }

    Ok(())
}

fn catch_notify(gallery_id: u32, add_score: u32, player: &FallPlayer) -> GalleryFallCatchNotify {
    GalleryFallCatchNotify {
        ball_catch_count_map: catch_counts(player),
        time_cost: player.time_cost_s,
        add_score,
        is_ground: player.grounded,
        gallery_id,
        cur_score: player.score,
        ..GalleryFallCatchNotify::default()
    }
}

fn brief(uid: Uid, player: &FallPlayer) -> FallPlayerBrief {
    FallPlayerBrief {
        uid: uid.0,
        is_ground: player.grounded,
        score: player.score,
        ..FallPlayerBrief::default()
    }
}

fn catch_counts(player: &FallPlayer) -> BTreeMap<u32, u32> {
    player
        .catches
        .iter()
        .map(|(ball, count)| (ball.0, *count))
        .collect()
}

/// Official `isAllPlayerGround`: every gallery player standing in its scene has landed.
fn all_landed(world: &World, gallery: Entity) -> bool {
    let Some(fall) = world.get::<Fall>(gallery) else {
        return false;
    };
    recipients(world, gallery)
        .iter()
        .all(|uid| fall.players.get(uid).is_some_and(|player| player.grounded))
}

fn fill_info(world: &World, gallery: Entity, info: &mut SceneGalleryInfo) {
    let (Some(held), Some(fall)) = (world.get::<Gallery>(gallery), world.get::<Fall>(gallery))
    else {
        return;
    };
    let scene_player_fall_info_map = fall
        .players
        .iter()
        .map(|(uid, player)| (uid.0, player_info(*uid, player)))
        .collect();
    let fall_info = SceneGalleryFallInfo {
        scene_player_fall_info_map,
        end_time: held.stage.end_s(),
        ..SceneGalleryFallInfo::default()
    };
    info.info = Some(scene_gallery_info::Info::FallInfo(fall_info));
}

fn player_info(uid: Uid, player: &FallPlayer) -> FallPlayerInfo {
    FallPlayerInfo {
        ball_catch_count_map: catch_counts(player),
        is_ground: player.grounded,
        cur_score: player.score,
        uid: uid.0,
        time_cost: player.time_cost_s,
        ..FallPlayerInfo::default()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::GallerySettled;
    use crate::gallery::{find, start, stop, update_player_score};
    use crate::testing::*;

    const SMALL: GadgetId = GadgetId(70360137);
    const MIDDLE: GadgetId = GadgetId(70360138);
    const LARGE: GadgetId = GadgetId(70360139);

    fn row_param() -> FallParam {
        let row = [
            "70360137:35,70360138:200,70360139:400",
            "70360139",
            "10",
            "",
        ];
        FallParam::from_param(&row.map(str::to_owned)).unwrap()
    }

    fn play(uid: Uid, ball: GadgetId, landed: bool) -> ScoreUpdate {
        ScoreUpdate {
            numbers: BTreeMap::from([("trigger_gadget_id".to_owned(), i64::from(ball.0))]),
            flags: BTreeMap::from([("has_end_game".to_owned(), landed)]),
            uid: Some(uid),
            ..ScoreUpdate::default()
        }
    }

    #[test]
    fn a_catch_scores_the_ball_and_a_landing_the_remaining_seconds() {
        let param = row_param();
        let mut player = FallPlayer::default();

        let caught = [MIDDLE, MIDDLE, SMALL].map(|ball| player.catch(ball, &param));
        player.land(50, (10, 160), &param).unwrap();
        player.land(60, (10, 160), &param).unwrap();

        assert_eq!(caught, [Ok(200), Ok(200), Ok(35)]);
        assert_eq!(player.catches, BTreeMap::from([(SMALL, 1), (MIDDLE, 2)]));
        assert_eq!(player.score, 435 + 110 * 10);
        assert!(player.grounded);
        assert_eq!(player.time_cost_s, 40);
    }

    #[test]
    fn a_catch_after_landing_and_a_landing_outside_the_run_are_refused() {
        let param = row_param();
        let mut player = FallPlayer::default();

        let at_start = player.land(10, (10, 160), &param);
        let past_end = player.land(161, (10, 160), &param);
        let grounded_before = player.grounded;
        player.land(160, (10, 160), &param).unwrap();
        let after_landing = player.catch(LARGE, &param);
        let unknown = FallPlayer::default().catch(GadgetId(1), &param);

        for refused in [at_start, past_end] {
            assert_eq!(refused, Err(Retcode::FAIL));
        }
        assert!(!grounded_before);
        assert_eq!(
            (after_landing, unknown),
            (Err(Retcode::FAIL), Err(Retcode::FAIL))
        );
        assert_eq!((player.score, player.time_cost_s), (0, 150));
    }

    #[test]
    fn catches_reach_the_catcher_and_scores_every_player() {
        let mut harness = Harness::new();
        harness.load_control_group();
        harness.add_guest();
        let scene = harness.scene();
        let gallery = start(&mut harness.world, scene, FALL).unwrap();
        harness.settle();
        harness.drain();

        update_player_score(&mut harness.world, gallery, &play(GUEST, LARGE, false)).unwrap();
        harness.settle();

        let catches = harness.sent::<GalleryFallCatchNotify>();
        assert_eq!(catches[0].0, Recipient::Player(GUEST));
        let caught = &catches[0].1;
        assert_eq!(
            (caught.add_score, caught.cur_score, caught.is_ground),
            (400, 400, false)
        );
        assert_eq!(caught.ball_catch_count_map, BTreeMap::from([(LARGE.0, 1)]));
        let scores = harness.sent::<GalleryFallScoreNotify>();
        assert_eq!(scores[0].0, Recipient::Players(vec![OWNER, GUEST]));
        let brief = &scores[0].1.uid_brief_map[&GUEST.0];
        assert_eq!(
            (brief.uid, brief.score, brief.is_ground),
            (GUEST.0, 400, false)
        );
        assert!(find(&harness.world, scene, FALL).is_some());
    }

    #[test]
    fn the_gallery_stops_once_every_player_in_its_scene_has_landed() {
        let mut harness = Harness::new();
        harness.load_control_group();
        harness.add_guest();
        let scene = harness.scene();
        let gallery = start(&mut harness.world, scene, FALL).unwrap();
        harness.settle();
        harness.advance(Duration::from_secs(5));
        harness.sequence();
        harness.drain();

        update_player_score(&mut harness.world, gallery, &play(OWNER, GadgetId(0), true)).unwrap();
        harness.settle();
        let one_landed = find(&harness.world, scene, FALL).is_some();
        let owner = harness.sent::<GalleryFallCatchNotify>()[0].1.clone();
        update_player_score(&mut harness.world, gallery, &play(GUEST, SMALL, true)).unwrap();
        harness.settle();

        assert!(one_landed);
        assert_eq!((owner.add_score, owner.cur_score), (0, 145 * 10));
        assert_eq!((owner.is_ground, owner.time_cost), (true, 5));
        assert!(find(&harness.world, scene, FALL).is_none());
        assert_eq!(harness.sequence(), ["9 71 2001 0"]);
        let settled = harness.events::<GallerySettled>();
        assert_eq!(settled[0].result.reason, StopReason::None);
    }

    fn last_settle(harness: &Harness) -> PlayerScores {
        let settled = harness.events::<GallerySettled>();
        match &settled.last().unwrap().result.detail {
            SettleDetail::Fall(scores) => scores.clone(),
            other => panic!("not a fall settle: {other:?}"),
        }
    }

    #[test]
    fn the_settle_scores_every_player_for_the_owner() {
        let mut harness = Harness::new();
        harness.load_control_group();
        let scene = harness.scene();

        let gallery = start(&mut harness.world, scene, FALL).unwrap();
        harness.advance(Duration::from_secs(5));
        update_player_score(&mut harness.world, gallery, &play(OWNER, LARGE, true)).unwrap();
        harness.settle();
        let alone = last_settle(&harness);
        harness.add_guest();
        let gallery = start(&mut harness.world, scene, FALL).unwrap();
        update_player_score(&mut harness.world, gallery, &play(GUEST, SMALL, false)).unwrap();
        stop(&mut harness.world, gallery, StopReason::TimeUp, false);
        harness.settle();
        let co_op = last_settle(&harness);

        let alone_scores = BTreeMap::from([(OWNER, 400 + 145 * 10)]);
        assert_eq!((alone.owner, alone.single), (OWNER, true));
        assert_eq!(alone.scores, alone_scores);
        let co_op_scores = BTreeMap::from([(OWNER, 0), (GUEST, 35)]);
        assert_eq!((co_op.owner, co_op.single), (OWNER, false));
        assert_eq!(co_op.scores, co_op_scores);
    }
}
