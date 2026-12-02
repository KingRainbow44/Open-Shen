//! Official `BounceConjuringGallery`: each player's hits and catches, settled as one total.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    GalleryBounceConjuringHitNotify, SceneGalleryBounceConjuringInfo, SceneGalleryInfo,
    scene_gallery_info,
};
use open_shen_types::{Retcode, Uid};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::scene::players_in_scene;

use crate::gallery::kinds::{GalleryKind, GalleryKindDef, ScoreUpdate};
use crate::gallery::{Gallery, SettleDetail, StopReason, mark_info, recipients, running_with};

pub(crate) const DEF: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::BounceConjuring,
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

/// Official `BounceConjuringPlayerInfo`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BounceConjuringPlayer {
    pub score: u32,
    pub destroyed_machine_count: u32,
    pub damage: f32,
    pub normal_hit_count: u32,
    pub perfect_hit_count: u32,
    pub fever_count: u32,
    /// Caught gadget id to its count.
    pub gadget_counts: BTreeMap<u32, u32>,
}

impl BounceConjuringPlayer {
    /// Official's `add*` calls; damage counts only when positive, a catch is one of its gadget.
    fn add(&mut self, update: &ScoreUpdate) {
        let count = |key: &str| count(update, key);
        self.score = self.score.wrapping_add(count("add_score"));
        self.destroyed_machine_count = self
            .destroyed_machine_count
            .wrapping_add(count("add_destroyed_machine_count"));
        self.normal_hit_count = self
            .normal_hit_count
            .wrapping_add(count("add_normal_hit_count"));
        self.perfect_hit_count = self
            .perfect_hit_count
            .wrapping_add(count("add_perfect_hit_count"));
        self.fever_count = self.fever_count.wrapping_add(count("add_fever_count"));

        let damage = update.floats.get("add_damage").copied().unwrap_or(0.0) as f32;
        if damage > 0.0 {
            self.damage += damage;
        }
        let caught = count("catch_gadget_id");
        if caught != 0 {
            *self.gadget_counts.entry(caught).or_default() += 1;
        }
    }
}

/// The script scales damage into `add_score`, so a count can arrive fractional.
fn count(update: &ScoreUpdate, key: &str) -> u32 {
    update.floats.get(key).map_or(0, |value| *value as u32)
}

/// Official `uid_info_map_`, on the gallery entity; a player joins it on its first score.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct BounceConjuring(pub BTreeMap<Uid, BounceConjuringPlayer>);

impl BounceConjuring {
    /// Official `getTotalScore`.
    pub fn total_score(&self) -> u32 {
        self.0.values().map(|player| player.score).sum()
    }

    /// Official `getTotalDestroyedMachingCount`.
    pub fn total_destroyed_machine_count(&self) -> u32 {
        let counts = self.0.values().map(|player| player.destroyed_machine_count);
        counts.sum()
    }
}

/// Official `GalleryBounceConjuringSettleEvent`: the totals and each gallery player's record.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BounceConjuringSettle {
    pub total_score: u32,
    pub total_destroyed_machine_count: u32,
    /// Every gallery player, a default record for one who never scored.
    pub players: BTreeMap<Uid, BounceConjuringPlayer>,
}

/// Official `onStart` takes the first match row of this sub type as the gallery's match.
const MATCH_SUB_TYPE: &str = "MATCH_SUB_TYPE_BOUNCE_CONJURING";

/// Official `onPlayerLeaveScene`: the match a leaver of a shared run is banned from.
pub fn force_quit_match(world: &World, player: Entity) -> Option<u32> {
    let uid = world.get::<PlayerUid>(player)?.0;
    let scene = world.get::<ScenePresence>(player)?.scene;
    let shared = running_with(world, scene, uid).into_iter().any(|gallery| {
        world
            .get::<Gallery>(gallery)
            .is_some_and(|held| held.kind == GalleryKind::BounceConjuring && held.players.len() > 1)
    });
    let others_stay = players_in_scene(world, scene)
        .into_iter()
        .any(|other| other != uid);
    if !shared || !others_stay {
        return None;
    }

    let data = world.resource::<GameData>().0.clone();
    let rows = data.dungeon().matches.iter();
    rows.filter(|row| row.match_sub_type == MATCH_SUB_TYPE)
        .map(|row| row.id)
        .min()
}

fn init(world: &mut World, gallery: Entity) -> Result<(), Retcode> {
    world.entity_mut(gallery).insert(BounceConjuring::default());
    Ok(())
}

/// Official `updatePlayerScore`: the context's player, else the table's `uid`, in the scene.
fn update_score(world: &mut World, gallery: Entity, update: &ScoreUpdate) -> Result<(), Retcode> {
    let uid = update.uid.filter(|uid| uid.0 != 0);
    let uid = uid
        .or_else(|| u32::try_from(update.get("uid")).ok().map(Uid))
        .ok_or(Retcode::FAIL)?;
    if !recipients(world, gallery).contains(&uid) {
        return Err(Retcode::FAIL);
    }
    let gallery_id = world.get::<Gallery>(gallery).ok_or(Retcode::FAIL)?.id.0;

    let add_score = count(update, "add_score");
    let add_normal = count(update, "add_normal_hit_count");
    let add_perfect = count(update, "add_perfect_hit_count");
    let mut held = world
        .get_mut::<BounceConjuring>(gallery)
        .ok_or(Retcode::FAIL)?;
    held.0.entry(uid).or_default().add(update);

    mark_info(world, gallery);
    if add_score != 0 || add_normal != 0 || add_perfect != 0 {
        let hit = GalleryBounceConjuringHitNotify {
            gallery_id,
            add_score,
            is_perfect: add_perfect != 0,
            ..GalleryBounceConjuringHitNotify::default()
        };
        send(world, Recipient::Player(uid), hit);
    }

    Ok(())
}

fn fill_info(world: &World, gallery: Entity, info: &mut SceneGalleryInfo) {
    let Some(held) = world.get::<BounceConjuring>(gallery) else {
        return;
    };
    let bounce = SceneGalleryBounceConjuringInfo {
        total_score: held.total_score(),
        total_destroyed_machine_count: held.total_destroyed_machine_count(),
        ..SceneGalleryBounceConjuringInfo::default()
    };
    info.info = Some(scene_gallery_info::Info::BounceConjuringInfo(bounce));
}

/// Official `onStop`'s settle event, built whatever the stop reason.
fn settle_detail(world: &World, gallery: Entity, _: StopReason) -> SettleDetail {
    let (Some(held), Some(bounce)) = (
        world.get::<Gallery>(gallery),
        world.get::<BounceConjuring>(gallery),
    ) else {
        return SettleDetail::None;
    };
    let players = held.players.iter().map(|uid| {
        let record = bounce.0.get(uid).cloned().unwrap_or_default();
        (*uid, record)
    });

    SettleDetail::BounceConjuring(BounceConjuringSettle {
        total_score: bounce.total_score(),
        total_destroyed_machine_count: bounce.total_destroyed_machine_count(),
        players: players.collect(),
    })
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::SceneGalleryInfoNotify;

    use super::*;
    use crate::GallerySettled;
    use crate::gallery::{scene_info, start, stop, update_player_score};
    use crate::testing::*;

    fn hit(uid: Option<Uid>, numbers: &[(&str, i64)]) -> ScoreUpdate {
        let numbers = numbers
            .iter()
            .map(|(key, value)| ((*key).to_owned(), *value));
        let numbers: BTreeMap<String, i64> = numbers.collect();
        let floats = numbers
            .iter()
            .map(|(key, value)| (key.clone(), *value as f64));

        ScoreUpdate {
            floats: floats.collect(),
            numbers,
            uid,
            ..ScoreUpdate::default()
        }
    }

    fn started(harness: &mut Harness) -> Entity {
        harness.load_control_group();
        let scene = harness.scene();
        let gallery = start(&mut harness.world, scene, BOUNCE_CONJURING).unwrap();
        harness.settle();
        harness.drain();
        gallery
    }

    fn held(harness: &Harness, gallery: Entity) -> BounceConjuring {
        harness
            .world
            .get::<BounceConjuring>(gallery)
            .unwrap()
            .clone()
    }

    #[test]
    fn each_score_adds_to_its_player_and_the_info_shows_the_totals() {
        let mut harness = Harness::new();
        harness.add_guest();
        let gallery = started(&mut harness);
        let owner_hit = hit(
            Some(OWNER),
            &[
                ("add_score", 120),
                ("add_destroyed_machine_count", 2),
                ("add_damage", 30),
                ("add_perfect_hit_count", 1),
                ("catch_gadget_id", 70_350_001),
            ],
        );
        let guest_hit = hit(None, &[("uid", 2), ("add_score", 80)]);

        update_player_score(&mut harness.world, gallery, &owner_hit).unwrap();
        update_player_score(&mut harness.world, gallery, &owner_hit).unwrap();
        update_player_score(&mut harness.world, gallery, &guest_hit).unwrap();
        harness.settle();

        let held = held(&harness, gallery);
        let owner = &held.0[&OWNER];
        assert_eq!((owner.score, owner.destroyed_machine_count), (240, 4));
        assert_eq!((owner.damage, owner.perfect_hit_count), (60.0, 2));
        assert_eq!(owner.gadget_counts, BTreeMap::from([(70_350_001, 2)]));
        assert_eq!(held.0[&GUEST].score, 80);
        let info = scene_info(&harness.world, gallery).unwrap().info;
        let totals = SceneGalleryBounceConjuringInfo {
            total_score: 320,
            total_destroyed_machine_count: 4,
            ..SceneGalleryBounceConjuringInfo::default()
        };
        assert_eq!(
            info,
            Some(scene_gallery_info::Info::BounceConjuringInfo(totals))
        );
        assert_eq!(harness.sent::<SceneGalleryInfoNotify>().len(), 1);
    }

    #[test]
    fn a_leaver_of_a_shared_run_is_banned_while_another_player_stays() {
        let mut harness = Harness::new();
        harness.add_guest();
        started(&mut harness);
        let owner = harness.player(OWNER);
        assert_eq!(force_quit_match(&harness.world, owner), Some(BOUNCE_MATCH));

        harness.leave(GUEST);

        assert_eq!(force_quit_match(&harness.world, owner), None);
    }

    #[test]
    fn a_lone_run_bans_nobody() {
        let mut harness = Harness::new();
        started(&mut harness);
        harness.add_guest();

        let owner = harness.player(OWNER);
        assert_eq!(force_quit_match(&harness.world, owner), None);
    }

    #[test]
    fn a_hit_tells_its_scorer_and_a_catch_alone_tells_nobody() {
        let mut harness = Harness::new();
        let gallery = started(&mut harness);

        let perfect = hit(
            Some(OWNER),
            &[("add_score", 50), ("add_perfect_hit_count", 1)],
        );
        update_player_score(&mut harness.world, gallery, &perfect).unwrap();
        let catch = hit(Some(OWNER), &[("catch_gadget_id", 70_350_001)]);
        update_player_score(&mut harness.world, gallery, &catch).unwrap();
        harness.settle();

        let hits = harness.sent::<GalleryBounceConjuringHitNotify>();
        let expected = GalleryBounceConjuringHitNotify {
            gallery_id: BOUNCE_CONJURING.0,
            add_score: 50,
            is_perfect: true,
            ..GalleryBounceConjuringHitNotify::default()
        };
        assert_eq!(hits, [(Recipient::Player(OWNER), expected)]);
    }

    #[test]
    fn a_fractional_score_counts_its_whole_part() {
        let mut harness = Harness::new();
        let gallery = started(&mut harness);
        let scaled = ScoreUpdate {
            floats: BTreeMap::from([("add_score".to_owned(), 37.5)]),
            uid: Some(OWNER),
            ..ScoreUpdate::default()
        };

        update_player_score(&mut harness.world, gallery, &scaled).unwrap();

        assert_eq!(held(&harness, gallery).0[&OWNER].score, 37);
    }

    #[test]
    fn a_player_outside_the_gallery_or_its_scene_is_refused() {
        let mut harness = Harness::new();
        let gallery = started(&mut harness);

        let stranger = hit(None, &[("uid", 99), ("add_score", 50)]);
        let nobody = hit(None, &[("add_score", 50)]);

        let refused = update_player_score(&mut harness.world, gallery, &stranger);
        assert_eq!(refused, Err(Retcode::FAIL));
        let refused = update_player_score(&mut harness.world, gallery, &nobody);
        assert_eq!(refused, Err(Retcode::FAIL));
        assert!(held(&harness, gallery).0.is_empty());
    }

    #[test]
    fn the_settle_carries_the_total_and_every_players_record() {
        let mut harness = Harness::new();
        harness.add_guest();
        let gallery = started(&mut harness);
        let owner_hit = hit(Some(OWNER), &[("add_score", 1700)]);
        update_player_score(&mut harness.world, gallery, &owner_hit).unwrap();

        stop(&mut harness.world, gallery, StopReason::TimeUp, false);
        harness.settle();

        let settled = harness.events::<GallerySettled>();
        let SettleDetail::BounceConjuring(settle) = &settled[0].result.detail else {
            panic!("a bounce conjuring settle");
        };
        assert_eq!(settle.total_score, 1700);
        assert_eq!(settle.players[&OWNER].score, 1700);
        assert_eq!(settle.players[&GUEST], BounceConjuringPlayer::default());
    }
}
