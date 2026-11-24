//! Official `BalloonGallery`: balloon scores with a combo that rises inside a time window.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    BalloonPlayerInfo, GalleryBalloonScoreNotify, GalleryBalloonShootNotify,
    SceneGalleryBalloonInfo, SceneGalleryInfo, scene_gallery_info,
};
use open_shen_types::{GadgetId, Retcode, Uid};

use crate::gallery::kinds::{GalleryKind, GalleryKindDef, ScoreUpdate};
use crate::gallery::param::{row_param, split_map};
use crate::gallery::{
    Gallery, PlayerScores, SettleDetail, StopReason, is_single, recipients, scoring_player,
};

pub(crate) const DEF: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::Balloon,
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

/// Official `GalleryBalloonParam`, from a row's `param`.
#[derive(Clone, Debug, PartialEq)]
pub struct BalloonParam {
    scores: BTreeMap<GadgetId, i32>,
    combo_window_ms: u64,
    ratios: BTreeMap<u32, f32>,
}

impl BalloonParam {
    /// `["70350174:100,70350175:-50", "3", "1:1.2,5:1.5", ...]`: scores, window seconds, ratios.
    pub fn from_param(param: &[String]) -> Option<Self> {
        let [scores, window_s, ratios, ..] = param else {
            return None;
        };
        let scores = split_map::<u32, i32>(scores, ',')?;
        let window_s: u64 = window_s.trim().parse().ok()?;
        let ratios = split_map(ratios, ',')?;
        if ratios.is_empty() {
            return None;
        }

        Some(Self {
            scores: scores
                .into_iter()
                .map(|(id, score)| (GadgetId(id), score))
                .collect(),
            combo_window_ms: window_s.saturating_mul(1000),
            ratios,
        })
    }

    /// Official `getComboUpRatio`: the combo's own ratio, else the one of the highest combo below.
    fn ratio(&self, combo: u32) -> Option<f32> {
        self.ratios
            .range(..=combo)
            .next_back()
            .map(|(_, ratio)| *ratio)
    }
}

/// Official `BalloonPlayerInfo`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BalloonPlayer {
    pub score: u32,
    pub combo: u32,
    pub max_combo: u32,
    pub shoot_count: u32,
    /// Wall clock, the moment the combo lapses.
    pub combo_disable_ms: u64,
}

impl BalloonPlayer {
    /// One balloon worth `base`, returning the score added; `None` when no ratio covers the combo.
    fn shoot(&mut self, base: i32, param: &BalloonParam, now_ms: u64) -> Option<i32> {
        let mut added = base;
        if base > 0 {
            if now_ms > self.combo_disable_ms {
                // Official restarts at 1 without raising `max_combo`.
                self.combo = 1;
            } else {
                self.combo += 1;
                self.max_combo = self.max_combo.max(self.combo);
                let ratio = param.ratio(self.combo)?;
                added = (ratio * base as f32) as i32;
            }
            self.shoot_count += 1;
            self.combo_disable_ms = now_ms.saturating_add(param.combo_window_ms);
        } else if base < 0 {
            self.combo = 0;
        }
        self.add_score(added);

        Some(added)
    }

    fn add_score(&mut self, delta: i32) {
        self.score = if delta >= 0 {
            self.score.saturating_add(delta.unsigned_abs())
        } else {
            self.score.saturating_sub(delta.unsigned_abs())
        };
    }
}

/// On the gallery entity.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Balloon {
    param: BalloonParam,
    pub players: BTreeMap<Uid, BalloonPlayer>,
    single: bool,
}

fn init(world: &mut World, gallery: Entity) -> Result<(), Retcode> {
    let param = row_param(world, gallery).and_then(|param| BalloonParam::from_param(&param));
    let balloon = Balloon {
        param: param.ok_or(Retcode::FAIL)?,
        players: BTreeMap::new(),
        single: is_single(world),
    };
    world.entity_mut(gallery).insert(balloon);
    Ok(())
}

/// Official `onStop`'s `GalleryBalloonSettleEvent`.
fn settle_detail(world: &World, gallery: Entity, _: StopReason) -> SettleDetail {
    let (Some(held), Some(balloon)) =
        (world.get::<Gallery>(gallery), world.get::<Balloon>(gallery))
    else {
        return SettleDetail::None;
    };
    let score = |uid| balloon.players.get(&uid).map(|player| player.score);
    SettleDetail::Balloon(PlayerScores::of(held, balloon.single, score))
}

/// Table key `trigger_gadget_id`, the balloon shot.
fn update_score(world: &mut World, gallery: Entity, update: &ScoreUpdate) -> Result<(), Retcode> {
    let uid = scoring_player(world, gallery, update)?;
    let shot = update
        .numbers
        .get("trigger_gadget_id")
        .ok_or(Retcode::FAIL)?;
    let shot = GadgetId(u32::try_from(*shot).map_err(|_| Retcode::FAIL)?);
    let gallery_id = world.get::<Gallery>(gallery).ok_or(Retcode::FAIL)?.id.0;
    let now_ms = world.resource::<WallClock>().now().0;

    let mut balloon = world.get_mut::<Balloon>(gallery).ok_or(Retcode::FAIL)?;
    let Balloon { param, players, .. } = &mut *balloon;
    let base = *param.scores.get(&shot).ok_or(Retcode::FAIL)?;
    let player = players.entry(uid).or_default();
    let add_score = player.shoot(base, param, now_ms).ok_or(Retcode::FAIL)?;
    let shoot = GalleryBalloonShootNotify {
        gallery_id,
        add_score,
        cur_score: player.score,
        trigger_entity_id: update.source_entity.map_or(0, |entity| entity.raw()),
        combo_disable_time: player.combo_disable_ms,
        combo: player.combo,
        ..GalleryBalloonShootNotify::default()
    };
    let scores = GalleryBalloonScoreNotify {
        uid_score_map: players
            .iter()
            .map(|(uid, held)| (uid.0, held.score))
            .collect(),
        gallery_id,
        ..GalleryBalloonScoreNotify::default()
    };

    send(world, Recipient::Player(uid), shoot);
    send(
        world,
        Recipient::Players(recipients(world, gallery)),
        scores,
    );

    Ok(())
}

fn fill_info(world: &World, gallery: Entity, info: &mut SceneGalleryInfo) {
    let (Some(held), Some(balloon)) =
        (world.get::<Gallery>(gallery), world.get::<Balloon>(gallery))
    else {
        return;
    };
    let scene_player_balloon_info_map = balloon
        .players
        .iter()
        .map(|(uid, player)| (uid.0, player_info(*uid, player)))
        .collect();
    let balloon_info = SceneGalleryBalloonInfo {
        scene_player_balloon_info_map,
        end_time: held.stage.end_s(),
        ..SceneGalleryBalloonInfo::default()
    };
    info.info = Some(scene_gallery_info::Info::BalloonInfo(balloon_info));
}

fn player_info(uid: Uid, player: &BalloonPlayer) -> BalloonPlayerInfo {
    BalloonPlayerInfo {
        uid: uid.0,
        cur_score: player.score,
        // Truncated to the field's 32 bits, as official.
        combo_disable_time: player.combo_disable_ms as u32,
        combo: player.combo,
        ..BalloonPlayerInfo::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::SceneGalleryInfoNotify;
    use open_shen_types::EntityId;

    use super::*;
    use crate::GallerySettled;
    use crate::gallery::{start, stop, update_player_score};
    use crate::testing::*;

    const ROW: [&str; 4] = [
        "70350172:0,70350173:20,70350174:100,70350175:-50",
        "3",
        "1:1.2,5:1.5",
        "",
    ];
    const BALLOON_ENTITY: EntityId = EntityId::from_raw(0x1000_0007);

    fn param(entries: [&str; 4]) -> Vec<String> {
        entries.map(str::to_owned).to_vec()
    }

    fn row_param() -> BalloonParam {
        BalloonParam::from_param(&param(ROW)).unwrap()
    }

    fn shot(uid: Uid, gadget: u32) -> ScoreUpdate {
        ScoreUpdate {
            numbers: BTreeMap::from([("trigger_gadget_id".to_owned(), i64::from(gadget))]),
            uid: Some(uid),
            source_entity: Some(BALLOON_ENTITY),
            ..ScoreUpdate::default()
        }
    }

    #[test]
    fn a_row_needs_scores_a_combo_window_and_a_ratio() {
        let no_ratio = ["70350174:100", "3", "", ""];
        let bad_window = ["70350174:100", "x", "1:1.2", ""];

        assert!(BalloonParam::from_param(&param(ROW)).is_some());
        assert!(BalloonParam::from_param(&param(no_ratio)).is_none());
        assert!(BalloonParam::from_param(&param(bad_window)).is_none());
        assert!(BalloonParam::from_param(&param(ROW)[..2]).is_none());
    }

    #[test]
    fn a_hit_inside_the_window_takes_the_ratio_at_or_below_the_combo() {
        let row = row_param();
        let mut player = BalloonPlayer::default();

        let first = player.shoot(100, &row, 1_000);
        let second = player.shoot(100, &row, 2_000);
        let rising: Vec<Option<i32>> = (0..3).map(|_| player.shoot(100, &row, 3_000)).collect();
        let after_window = player.shoot(20, &row, 10_000);

        assert_eq!((first, second), (Some(100), Some(120)));
        assert_eq!(rising, [Some(120), Some(120), Some(150)]);
        assert_eq!(after_window, Some(20));
        assert_eq!(
            (player.combo, player.max_combo, player.shoot_count),
            (1, 5, 6)
        );
        assert_eq!(player.score, 100 + 120 + 120 + 120 + 150 + 20);
        assert_eq!(player.combo_disable_ms, 13_000);
    }

    #[test]
    fn a_negative_balloon_breaks_the_combo_and_the_score_floors_at_zero() {
        let row = row_param();
        let mut player = BalloonPlayer::default();
        player.shoot(20, &row, 1_000);
        player.shoot(20, &row, 1_500);

        let zero = player.shoot(0, &row, 1_600);
        let negative = player.shoot(-50, &row, 1_700);

        assert_eq!((zero, negative), (Some(0), Some(-50)));
        assert_eq!(
            (player.combo, player.max_combo, player.shoot_count),
            (0, 2, 2)
        );
        assert_eq!(player.score, 0);
        assert_eq!(player.combo_disable_ms, 4_500);
    }

    #[test]
    fn a_combo_with_no_ratio_at_or_below_it_is_refused_after_counting() {
        let row = BalloonParam::from_param(&param(["70350174:100", "3", "3:2", ""])).unwrap();
        let mut player = BalloonPlayer::default();
        player.shoot(100, &row, 1_000);

        let refused = player.shoot(100, &row, 1_500);

        assert_eq!(refused, None);
        assert_eq!(
            (player.combo, player.score, player.shoot_count),
            (2, 100, 1)
        );
        assert_eq!(row.ratio(4), Some(2.0));
    }

    #[test]
    fn a_shot_tells_the_shooter_and_every_player_the_scores() {
        let mut harness = Harness::new();
        harness.load_control_group();
        harness.add_guest();
        let scene = harness.scene();
        let gallery = start(&mut harness.world, scene, BALLOON).unwrap();
        harness.settle();
        harness.drain();

        update_player_score(&mut harness.world, gallery, &shot(GUEST, 70350174)).unwrap();
        harness.settle();

        let shots = harness.sent::<GalleryBalloonShootNotify>();
        assert_eq!(shots.len(), 1);
        let (to, notify) = &shots[0];
        assert_eq!(*to, Recipient::Player(GUEST));
        assert_eq!(
            (notify.add_score, notify.cur_score, notify.combo),
            (100, 100, 1)
        );
        assert_eq!(notify.trigger_entity_id, BALLOON_ENTITY.raw());
        let now_ms = harness.world.resource::<WallClock>().now().0;
        assert_eq!(notify.combo_disable_time, now_ms + 3_000);
        let scores = harness.sent::<GalleryBalloonScoreNotify>();
        assert_eq!(scores[0].0, Recipient::Players(vec![OWNER, GUEST]));
        assert_eq!(scores[0].1.uid_score_map, BTreeMap::from([(GUEST.0, 100)]));
        assert!(harness.sent::<SceneGalleryInfoNotify>().is_empty());
    }

    #[test]
    fn a_shot_by_a_stranger_or_at_an_unknown_balloon_is_refused() {
        let mut harness = Harness::new();
        harness.load_control_group();
        let scene = harness.scene();
        let gallery = start(&mut harness.world, scene, BALLOON).unwrap();
        let nobody = ScoreUpdate {
            uid: None,
            ..shot(OWNER, 70350174)
        };

        let unknown = update_player_score(&mut harness.world, gallery, &shot(OWNER, 70350999));
        let stranger = update_player_score(&mut harness.world, gallery, &shot(Uid(99), 70350174));
        let anonymous = update_player_score(&mut harness.world, gallery, &nobody);
        harness.settle();

        for refused in [unknown, stranger, anonymous] {
            assert_eq!(refused, Err(Retcode::FAIL));
        }
        assert!(harness.sent::<GalleryBalloonShootNotify>().is_empty());
        let infos = harness.sent::<SceneGalleryInfoNotify>();
        let info = infos[0].1.gallery_info.clone().unwrap().info;
        let Some(scene_gallery_info::Info::BalloonInfo(balloon)) = info else {
            panic!("{info:?}");
        };
        assert!(balloon.scene_player_balloon_info_map.is_empty());
        assert_ne!(balloon.end_time, 0);
    }

    /// Starts a balloon gallery, lets `uid` hit one 100 balloon, and stops it on its timer.
    fn settle_one_shot(harness: &mut Harness, uid: Uid) -> PlayerScores {
        let scene = harness.scene();
        let gallery = start(&mut harness.world, scene, BALLOON).unwrap();
        update_player_score(&mut harness.world, gallery, &shot(uid, 70350174)).unwrap();
        stop(&mut harness.world, gallery, StopReason::TimeUp, false);
        harness.settle();

        let settled = harness.events::<GallerySettled>();
        match &settled.last().unwrap().result.detail {
            SettleDetail::Balloon(scores) => scores.clone(),
            other => panic!("not a balloon settle: {other:?}"),
        }
    }

    #[test]
    fn the_settle_scores_every_player_for_the_owner() {
        let mut harness = Harness::new();
        harness.load_control_group();

        let alone = settle_one_shot(&mut harness, OWNER);
        harness.add_guest();
        let co_op = settle_one_shot(&mut harness, GUEST);

        let alone_scores = BTreeMap::from([(OWNER, 100)]);
        assert_eq!((alone.owner, alone.single), (OWNER, true));
        assert_eq!(alone.scores, alone_scores);
        let co_op_scores = BTreeMap::from([(OWNER, 0), (GUEST, 100)]);
        assert_eq!((co_op.owner, co_op.single), (OWNER, false));
        assert_eq!(co_op.scores, co_op_scores);
    }
}
