//! The home gallery kinds (official `BaseHomeGallery`'s three), recording into the home group.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::Command;
use open_shen_proto::game::{
    BalloonGallerySettleInfo, GalleryStopNotify, GalleryStopReason, HomeBalloonGalleryScoreNotify,
    HomeBalloonGallerySettleNotify, HomeGalleryInPlayingNotify, HomeGroupPlayerInfo,
    HomeRacingGallerySettleNotify, HomeSeekFurnitureGalleryScoreNotify, RacingGallerySettleInfo,
    SceneGalleryHomeBalloonInfo, SceneGalleryHomeSeekFurnitureInfo, SceneGalleryInfo,
    scene_gallery_info,
};
use open_shen_types::{GroupId, Retcode, Uid};
use open_shen_world_play::gallery::{SceneGalleries, mark_info, recipients, scene_s};
use open_shen_world_play::{
    Gallery, GalleryKind, GalleryKindDef, GalleryStage, ScoreUpdate, StopReason,
    register_gallery_kind,
};
use open_shen_world_scene::events::LeftScene;
use open_shen_world_scene::scene::{SceneRoot, players_in_scene, scene_entity};

use crate::records::{
    Rank, Run, SeekRound, SeekScore, add_run, add_seek_round, group_player, now_s, seek_to_client,
};
use crate::root::home_root;

const RACING: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::HomeRacing,
    init: |world, gallery| init(world, gallery, HomeRacing::default()),
    can_start: Some(furniture_scene),
    on_start: None,
    on_stop: Some(stop_racing),
    on_player_enter: Some(tell_in_playing),
    fill_info: None,
    settle_detail: None,
    update_score: Some(score_racing),
    on_avatar_died: None,
};

const BALLOON: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::HomeBalloon,
    init: |world, gallery| init(world, gallery, HomeBalloon::default()),
    can_start: Some(furniture_scene),
    on_start: None,
    on_stop: Some(stop_balloon),
    on_player_enter: Some(tell_in_playing),
    fill_info: Some(fill_balloon),
    settle_detail: None,
    update_score: Some(score_balloon),
    on_avatar_died: None,
};

const SEEK: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::HomeSeekFurniture,
    init: |world, gallery| init(world, gallery, HomeSeek::default()),
    can_start: Some(furniture_scene),
    on_start: Some(start_seek),
    on_stop: Some(stop_seek),
    on_player_enter: Some(tell_in_playing),
    fill_info: Some(fill_seek),
    settle_detail: None,
    update_score: Some(score_seek),
    on_avatar_died: None,
};

/// Official `HomeRacingGallery`'s `winner_uid_` and `use_time_`, on the gallery entity.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HomeRacing {
    pub winner: Option<Uid>,
    pub use_time_s: u32,
}

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HomeBalloon {
    pub score: u32,
    pub hit_count: u32,
}

#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct HomeSeek {
    /// Each gallery player's card at the start; official `home_group_player_info_map_`.
    pub players: BTreeMap<Uid, HomeGroupPlayerInfo>,
    pub scores: BTreeMap<Uid, u32>,
    pub tide_total: u32,
    pub tide_left: u32,
    pub tide_duration_s: u32,
}

pub(crate) fn register(world: &mut World) {
    for def in [RACING, BALLOON, SEEK] {
        register_gallery_kind(world, def);
    }
}

/// Official `getControlGroupId`: the group the row's furniture config names for the scene.
fn furniture_group(world: &World, gallery: Entity) -> Option<GroupId> {
    let held = world.get::<Gallery>(gallery)?;
    let scene_id = world.get::<SceneRoot>(held.scene)?.id;
    let data = &world.resource::<GameData>().0;
    let piece = data.dungeon().galleries.get(held.id.0)?.group_furniture_id;
    let config = data.home().furniture_groups.get(&piece)?;

    config.scene_groups.get(&scene_id).copied()
}

/// The gallery events and the record go to the home group, never the row's `controlGroupId`.
fn init(world: &mut World, gallery: Entity, state: impl Component) -> Result<(), Retcode> {
    let group = furniture_group(world, gallery).unwrap_or_default();
    let mut entity = world.entity_mut(gallery);
    if let Some(mut held) = entity.get_mut::<Gallery>() {
        held.control_group = group;
    }
    entity.insert(state);
    Ok(())
}

/// Official `isCurSceneValid`.
fn furniture_scene(world: &World, gallery: Entity) -> bool {
    furniture_group(world, gallery).is_some()
}

/// Official `BaseHomeGallery::onPlayerEnter`: a started gallery tells a player not in it.
fn tell_in_playing(world: &mut World, gallery: Entity, uid: Uid) {
    let Some(held) = world.get::<Gallery>(gallery) else {
        return;
    };
    let started = matches!(held.stage, GalleryStage::Started { .. });
    if !started || held.players.contains(&uid) {
        return;
    }

    let notify = HomeGalleryInPlayingNotify {
        gallery_id: held.id.0,
        ..HomeGalleryInPlayingNotify::default()
    };
    send(world, Recipient::Player(uid), notify);
}

/// Official `BaseHomeGallery::onPlayerLeaveScene`; after 051's, so its leave event still fires.
pub(crate) fn on_left_scene(world: &mut World, left: &LeftScene) {
    let Some(scene) = scene_entity(world, left.scene_id) else {
        return;
    };
    let Some(galleries) = world.get::<SceneGalleries>(scene).cloned() else {
        return;
    };

    for gallery in galleries.0.into_values() {
        let Some(held) = world.get::<Gallery>(gallery) else {
            continue;
        };
        let id = held.id;
        let stopped = matches!(held.stage, GalleryStage::Stopped(_));
        let guest = held.owner != left.uid && starter(world, gallery).is_some();
        if stopped || !held.kind.is_home() || !guest {
            continue;
        }

        if let Some(mut held) = world.get_mut::<Gallery>(gallery)
            && held.players.contains(&left.uid)
        {
            held.players.retain(|uid| *uid != left.uid);
            held.player_count = held.player_count.saturating_sub(1);
        }
        let notify = GalleryStopNotify {
            gallery_id: id.0,
            ..GalleryStopNotify::default()
        };
        send(world, Recipient::Player(left.uid), notify);
    }
}

fn stop_reason(reason: StopReason) -> GalleryStopReason {
    GalleryStopReason(reason.code() as i32)
}

fn tell_players<M: Command>(world: &mut World, gallery: Entity, notify: M) {
    let players = recipients(world, gallery);
    send(world, Recipient::Players(players), notify);
}

fn number(update: &ScoreUpdate, key: &str) -> Option<u32> {
    let value = *update.numbers.get(key)?;
    u32::try_from(value).ok()
}

/// Official `HomeRacingGallery::updatePlayerScore`: `uid` names the winner, in the scene and race.
fn score_racing(world: &mut World, gallery: Entity, update: &ScoreUpdate) -> Result<(), Retcode> {
    let winner = number(update, "uid").filter(|uid| *uid != 0).map(Uid);
    let winner = winner.ok_or(Retcode::FAIL)?;
    let held = world.get::<Gallery>(gallery).ok_or(Retcode::FAIL)?;
    let GalleryStage::Started { start_s, .. } = held.stage else {
        return Err(Retcode::FAIL);
    };
    let in_scene = players_in_scene(world, held.scene).contains(&winner);
    if !in_scene || !held.players.contains(&winner) {
        return Err(Retcode::FAIL);
    }

    let use_time_s = scene_s(world, held.scene).saturating_sub(start_s);
    world.entity_mut(gallery).insert(HomeRacing {
        winner: Some(winner),
        use_time_s,
    });
    Ok(())
}

/// Official `HomeRacingGallery::onStop`: only a Lua success records, and only with its winner.
fn stop_racing(world: &mut World, gallery: Entity, reason: StopReason) {
    let (Some(held), Some(racing)) = (
        world.get::<Gallery>(gallery),
        world.get::<HomeRacing>(gallery),
    ) else {
        return;
    };
    let (id, scene, group, racing) = (held.id, held.scene, held.control_group, *racing);
    let success = reason == StopReason::LuaSuccess;
    if (success && racing.winner.is_none()) || home_root(world).is_none() {
        return;
    }

    let mut rank = Rank::default();
    if let Some(winner) = racing.winner.filter(|_| success) {
        let present = players_in_scene(world, scene).contains(&winner);
        let run = Run::Racing {
            use_time_s: racing.use_time_s,
        };
        let added = (present && group.0 != 0).then(|| add_run(world, group, winner, run).ok());
        let Some(Some(added)) = added else {
            return;
        };
        rank = added;
    }

    let settle_info = RacingGallerySettleInfo {
        winner_uid: racing.winner.map_or(0, |uid| uid.0),
        use_time: racing.use_time_s,
        reason: stop_reason(reason),
        ..RacingGallerySettleInfo::default()
    };
    let notify = HomeRacingGallerySettleNotify {
        settle_info: Some(settle_info),
        gallery_id: id.0,
        is_new_record: rank.is_new_record,
        rank: rank.rank,
        ..HomeRacingGallerySettleNotify::default()
    };
    tell_players(world, gallery, notify);
}

/// Official `HomeBalloonGallery::updatePlayerScore`: `score` adds one hit.
fn score_balloon(world: &mut World, gallery: Entity, update: &ScoreUpdate) -> Result<(), Retcode> {
    let add_score = number(update, "score").ok_or(Retcode::FAIL)?;
    let id = world.get::<Gallery>(gallery).ok_or(Retcode::FAIL)?.id;
    let mut balloon = world.get_mut::<HomeBalloon>(gallery).ok_or(Retcode::FAIL)?;
    balloon.score = balloon.score.saturating_add(add_score);
    balloon.hit_count += 1;

    let notify = HomeBalloonGalleryScoreNotify {
        add_score,
        gallery_id: id.0,
        cur_score: balloon.score,
        trigger_entity_id: update.source_entity.map_or(0, |entity| entity.raw()),
        ..HomeBalloonGalleryScoreNotify::default()
    };
    tell_players(world, gallery, notify);
    Ok(())
}

fn fill_balloon(world: &World, gallery: Entity, info: &mut SceneGalleryInfo) {
    let Some(balloon) = world.get::<HomeBalloon>(gallery) else {
        return;
    };
    let balloon_info = SceneGalleryHomeBalloonInfo {
        score: balloon.score,
        ..SceneGalleryHomeBalloonInfo::default()
    };
    info.info = Some(scene_gallery_info::Info::HomeBalloonInfo(balloon_info));
}

/// The starter, official `getOwner`, while in this world.
fn starter(world: &World, gallery: Entity) -> Option<Uid> {
    let owner = world.get::<Gallery>(gallery)?.owner;
    world.resource::<PlayerIndex>().get(owner).map(|_| owner)
}

/// Official `HomeBalloonGallery::onStop`: a time-up records the starter's run.
fn stop_balloon(world: &mut World, gallery: Entity, reason: StopReason) {
    let (Some(held), Some(balloon)) = (
        world.get::<Gallery>(gallery),
        world.get::<HomeBalloon>(gallery),
    ) else {
        return;
    };
    let (id, group, balloon) = (held.id, held.control_group, *balloon);
    let Some(owner) = starter(world, gallery).filter(|_| home_root(world).is_some()) else {
        return;
    };

    let mut rank = Rank::default();
    if reason == StopReason::TimeUp {
        let run = Run::Balloon {
            score: balloon.score,
            hit_count: balloon.hit_count,
        };
        let added = (group.0 != 0).then(|| add_run(world, group, owner, run).ok());
        let Some(Some(added)) = added else {
            return;
        };
        rank = added;
    }

    let settle_info = BalloonGallerySettleInfo {
        score: balloon.score,
        owner_uid: owner.0,
        hit_count: balloon.hit_count,
        reason: stop_reason(reason),
        ..BalloonGallerySettleInfo::default()
    };
    let notify = HomeBalloonGallerySettleNotify {
        settle_info: Some(settle_info),
        is_new_record: rank.is_new_record,
        gallery_id: id.0,
        rank: rank.rank,
        ..HomeBalloonGallerySettleNotify::default()
    };
    tell_players(world, gallery, notify);
}

/// Official `HomeSeekFurnitureGallery::onStart`: each player's card and a score of 0.
fn start_seek(world: &mut World, gallery: Entity) {
    let Some(held) = world.get::<Gallery>(gallery) else {
        return;
    };
    let mut seek = HomeSeek::default();
    for uid in held.players.clone() {
        let mut player = group_player(world, uid);
        // Official copies only the avatar and costume of the card's picture here.
        if let Some(picture) = &mut player.profile_picture {
            picture.picture_id = 0;
            picture.frame_id = 0;
        }
        seek.players.insert(uid, player);
        seek.scores.insert(uid, 0);
    }
    world.entity_mut(gallery).insert(seek);
}

/// Official `HomeSeekFurnitureGallery::updatePlayerScore`; a missing `stage_time` reads 0.
fn score_seek(world: &mut World, gallery: Entity, update: &ScoreUpdate) -> Result<(), Retcode> {
    let mut seek = world.get_mut::<HomeSeek>(gallery).ok_or(Retcode::FAIL)?;
    let score = number(update, "score").unwrap_or(0);
    if score != 0 {
        let uid = update.uid.unwrap_or_default();
        let held = seek.scores.get_mut(&uid).ok_or(Retcode::FAIL)?;
        *held = held.saturating_add(score);
    }
    if let Some(total) = number(update, "cur_tide_total_num") {
        seek.tide_total = total;
    }
    if let Some(left) = number(update, "cur_tide_left_num") {
        seek.tide_left = left;
    }
    seek.tide_duration_s = number(update, "stage_time").unwrap_or(0);

    mark_info(world, gallery);
    Ok(())
}

fn fill_seek(world: &World, gallery: Entity, info: &mut SceneGalleryInfo) {
    let Some(seek) = world.get::<HomeSeek>(gallery) else {
        return;
    };
    let seek_info = SceneGalleryHomeSeekFurnitureInfo {
        player_score_map: seek
            .scores
            .iter()
            .map(|(uid, score)| (uid.0, *score))
            .collect(),
        cur_tide_duration_time: seek.tide_duration_s,
        cur_tide_left_num: seek.tide_left,
        cur_tide_total_num: seek.tide_total,
        ..SceneGalleryHomeSeekFurnitureInfo::default()
    };
    info.info = Some(scene_gallery_info::Info::HomeSeekFurnitureInfo(seek_info));
}

/// Official `HomeSeekFurnitureGallery::onStop`: the scores as one round, a time-up records it.
fn stop_seek(world: &mut World, gallery: Entity, reason: StopReason) {
    let (Some(held), Some(seek)) = (
        world.get::<Gallery>(gallery),
        world.get::<HomeSeek>(gallery),
    ) else {
        return;
    };
    let (id, group) = (held.id, held.control_group);
    let mut scores: Vec<SeekScore> = seek
        .scores
        .iter()
        .filter_map(|(uid, score)| {
            let player = seek.players.get(uid)?.clone();
            Some(SeekScore {
                player,
                score: *score,
            })
        })
        .collect();
    if starter(world, gallery).is_none() || home_root(world).is_none() {
        return;
    }

    scores.sort_by_key(|score| Reverse(score.score));
    let round = SeekRound {
        timestamp_s: now_s(world),
        scores,
    };
    if reason == StopReason::TimeUp
        && (group.0 == 0 || add_seek_round(world, group, round.clone()).is_err())
    {
        return;
    }

    let notify = HomeSeekFurnitureGalleryScoreNotify {
        record: Some(seek_to_client(&round)),
        reason: stop_reason(reason),
        gallery_id: id.0,
        ..HomeSeekFurnitureGalleryScoreNotify::default()
    };
    tell_players(world, gallery, notify);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::Packet;
    use open_shen_proto::game::{HomeBalloonGallerySettleNotify, HomeRacingGallerySettleNotify};
    use open_shen_resources::{
        AbilityGroup, AbilityGroupTable, AvatarTables, DungeonTables, GalleryRow, Table,
    };
    use open_shen_types::{ItemId, SceneId};
    use open_shen_world_ability::{AbilityGroups, GroupTarget};
    use open_shen_world_play::GalleryId;
    use open_shen_world_play::gallery::{start_home, stop, update_player_score};
    use open_shen_world_scene::enter::ScenePresence;
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::peer::Peer;

    use super::*;
    use crate::module::choose_first_module;
    use crate::records::{GroupRecord, HomeGroupRecords};
    use crate::scenes::LiveScenes;
    use crate::testing::{
        BALLOON_GROUP, BALLOON_PIECE, EXTERIOR, GROUP_PIECE, GUEST, MONDAY, OWNER, RACING_GROUP,
        SEEK_GROUP, SEEK_PIECE, live_pack, live_world_from,
    };

    const RACING_GALLERY: GalleryId = GalleryId(410001);
    const BALLOON_GALLERY: GalleryId = GalleryId(410002);
    const SEEK_GALLERY: GalleryId = GalleryId(20001);
    /// The balloon row's start ability group, which comes off whoever leaves its gallery.
    const BALLOON_ABILITY_GROUP: &str = "AbilityGroup_Test_HomeBalloon";

    fn row(id: GalleryId, kind: &str, piece: ItemId) -> GalleryRow {
        GalleryRow {
            id: id.0,
            gallery_type: kind.to_owned(),
            group_furniture_id: piece,
            duration_secs: 600,
            ..GalleryRow::default()
        }
    }

    /// The live exterior with `uids` standing in it and the three home gallery rows.
    fn gallery_world(uids: &[Uid]) -> (World, Entity) {
        let balloon = GalleryRow {
            ability_group_list: vec![BALLOON_ABILITY_GROUP.to_owned()],
            ..row(BALLOON_GALLERY, "GALLERY_TYPE_HOME_BALLOON", BALLOON_PIECE)
        };
        let rows = vec![
            row(RACING_GALLERY, "GALLERY_TYPE_HOME_RACING", GROUP_PIECE),
            balloon,
            row(SEEK_GALLERY, "GALLERY_TYPE_HOME_SEEK_FURNITURE", SEEK_PIECE),
        ];
        let group = AbilityGroup {
            target_type: "ABILITY_GROUP_TARGET_AVATAR".to_owned(),
            target_abilities: Vec::new(),
        };
        let groups = [(BALLOON_ABILITY_GROUP.to_owned(), group)].into();
        let mut pack = live_pack();
        pack.set_avatar(AvatarTables {
            ability_groups: AbilityGroupTable::from_files(vec![groups]),
            ..AvatarTables::default()
        });
        pack.set_dungeon(DungeonTables {
            galleries: Table::from_rows("galleries", rows).unwrap(),
            ..DungeonTables::default()
        });
        let mut world = live_world_from(pack);
        choose_first_module(&mut world, 1).unwrap();
        let root = home_root(&world).unwrap();
        let scene = world.get::<LiveScenes>(root).unwrap().exterior;
        world.register_component::<Peer>();
        for uid in uids {
            let player = spawn_player(&mut world, *uid).unwrap();
            let presence = ScenePresence {
                scene,
                scene_id: EXTERIOR,
                kind: SceneKind::HomeWorld,
            };
            world.entity_mut(player).insert(presence);
        }
        world.resource_mut::<Outbox>().take();
        (world, scene)
    }

    fn start(world: &mut World, scene: Entity, id: GalleryId, uids: &[Uid]) -> Entity {
        start_home(world, scene, id, uids.to_vec(), uids[0]).unwrap()
    }

    fn score(
        world: &mut World,
        gallery: Entity,
        uid: Uid,
        pairs: &[(&str, i64)],
    ) -> Result<(), Retcode> {
        let numbers = pairs.iter().map(|(key, value)| ((*key).to_owned(), *value));
        let update = ScoreUpdate {
            numbers: numbers.collect(),
            uid: Some(uid),
            ..ScoreUpdate::default()
        };
        update_player_score(world, gallery, &update)
    }

    fn record(world: &World, group: GroupId) -> Option<GroupRecord> {
        let root = home_root(world).unwrap();
        world
            .get::<HomeGroupRecords>(root)
            .unwrap()
            .0
            .get(&group)
            .cloned()
    }

    fn sent<T: TryFrom<Packet>>(world: &mut World) -> Vec<T> {
        let sent = world.resource_mut::<Outbox>().take();
        let packets = sent.into_iter().map(|entry| entry.packet);
        packets
            .filter_map(|packet| T::try_from(packet).ok())
            .collect()
    }

    #[test]
    fn a_home_gallery_sends_its_events_to_the_group_its_piece_names_in_the_scene() {
        let (mut world, scene) = gallery_world(&[OWNER]);

        let gallery = start(&mut world, scene, RACING_GALLERY, &[OWNER]);

        let held = world.get::<Gallery>(gallery).unwrap();
        assert_eq!(held.control_group, RACING_GROUP);
    }

    #[test]
    fn a_home_gallery_whose_piece_names_no_group_in_the_scene_cannot_start() {
        let (mut world, scene) = gallery_world(&[OWNER]);
        world.get_mut::<SceneRoot>(scene).unwrap().id = SceneId(2002);

        let started = start_home(&mut world, scene, RACING_GALLERY, vec![OWNER], OWNER);

        assert!(started.is_err());
    }

    #[test]
    fn a_racing_win_records_the_winners_time_and_settles_with_its_rank() {
        let (mut world, scene) = gallery_world(&[OWNER, GUEST]);
        let gallery = start(&mut world, scene, RACING_GALLERY, &[OWNER, GUEST]);
        world
            .entity_mut(scene)
            .insert(PausableClock::new(42_000, MONDAY));
        let stage = GalleryStage::Started {
            start_s: 2,
            end_s: 602,
        };
        world.get_mut::<Gallery>(gallery).unwrap().stage = stage;
        score(&mut world, gallery, OWNER, &[("uid", GUEST.0.into())]).unwrap();
        world.resource_mut::<Outbox>().take();

        stop(&mut world, gallery, StopReason::LuaSuccess, false);

        let sent = sent::<HomeRacingGallerySettleNotify>(&mut world);
        let [notify] = sent.as_slice() else {
            panic!("one settle expected: {sent:?}");
        };
        assert_eq!((notify.rank, notify.is_new_record), (1, true));
        let settle = notify.settle_info.clone().unwrap();
        assert_eq!((settle.winner_uid, settle.use_time), (GUEST.0, 40));
        let Some(GroupRecord::Racing(runs)) = record(&world, RACING_GROUP) else {
            panic!("a racing record");
        };
        assert_eq!((runs[0].player.uid, runs[0].use_time_s), (GUEST.0, 40));
    }

    #[test]
    fn a_racing_stop_other_than_a_lua_success_settles_unranked_and_records_nothing() {
        let (mut world, scene) = gallery_world(&[OWNER]);
        let gallery = start(&mut world, scene, RACING_GALLERY, &[OWNER]);
        world.resource_mut::<Outbox>().take();

        stop(&mut world, gallery, StopReason::TimeUp, false);

        let sent = sent::<HomeRacingGallerySettleNotify>(&mut world);
        let [notify] = sent.as_slice() else {
            panic!("one settle expected: {sent:?}");
        };
        assert_eq!((notify.rank, notify.is_new_record), (0, false));
        assert_eq!(record(&world, RACING_GROUP), None);
    }

    #[test]
    fn a_lua_success_without_a_winner_sends_no_settle() {
        let (mut world, scene) = gallery_world(&[OWNER]);
        let gallery = start(&mut world, scene, RACING_GALLERY, &[OWNER]);
        let stranger = score(&mut world, gallery, OWNER, &[("uid", 9)]);
        world.resource_mut::<Outbox>().take();

        stop(&mut world, gallery, StopReason::LuaSuccess, false);

        assert_eq!(stranger, Err(Retcode::FAIL));
        assert!(sent::<HomeRacingGallerySettleNotify>(&mut world).is_empty());
    }

    #[test]
    fn balloon_hits_add_up_and_a_time_up_records_the_starters_run() {
        let (mut world, scene) = gallery_world(&[OWNER]);
        let gallery = start(&mut world, scene, BALLOON_GALLERY, &[OWNER]);
        world.resource_mut::<Outbox>().take();
        score(&mut world, gallery, OWNER, &[("score", 30)]).unwrap();
        score(&mut world, gallery, OWNER, &[("score", 50)]).unwrap();
        let scores = sent::<HomeBalloonGalleryScoreNotify>(&mut world);

        stop(&mut world, gallery, StopReason::TimeUp, false);

        let cur: Vec<u32> = scores.iter().map(|notify| notify.cur_score).collect();
        assert_eq!(cur, [30, 80]);
        let sent = sent::<HomeBalloonGallerySettleNotify>(&mut world);
        let [notify] = sent.as_slice() else {
            panic!("one settle expected: {sent:?}");
        };
        let settle = notify.settle_info.clone().unwrap();
        assert_eq!(
            (settle.score, settle.hit_count, settle.owner_uid),
            (80, 2, OWNER.0)
        );
        assert_eq!((notify.rank, notify.is_new_record), (1, true));
        assert!(matches!(
            record(&world, BALLOON_GROUP),
            Some(GroupRecord::Balloon(_))
        ));
    }

    #[test]
    fn a_balloon_update_without_a_score_is_refused() {
        let (mut world, scene) = gallery_world(&[OWNER]);
        let gallery = start(&mut world, scene, BALLOON_GALLERY, &[OWNER]);

        assert_eq!(score(&mut world, gallery, OWNER, &[]), Err(Retcode::FAIL));
    }

    #[test]
    fn a_seek_round_lists_the_players_highest_first_and_a_time_up_records_it() {
        let (mut world, scene) = gallery_world(&[OWNER, GUEST]);
        let gallery = start(&mut world, scene, SEEK_GALLERY, &[OWNER, GUEST]);
        let pairs = [("score", 2), ("cur_tide_total_num", 4)];
        score(&mut world, gallery, GUEST, &pairs).unwrap();
        world.resource_mut::<Outbox>().take();

        stop(&mut world, gallery, StopReason::TimeUp, false);

        let sent = sent::<HomeSeekFurnitureGalleryScoreNotify>(&mut world);
        let [notify] = sent.as_slice() else {
            panic!("one score notify expected: {sent:?}");
        };
        let round = notify.record.clone().unwrap();
        let scores: Vec<(u32, u32)> = round
            .engaged_player_score_list
            .iter()
            .map(|score| (score.player_info.as_ref().unwrap().uid, score.score))
            .collect();
        assert_eq!(scores, [(GUEST.0, 2), (OWNER.0, 0)]);
        assert!(matches!(
            record(&world, SEEK_GROUP),
            Some(GroupRecord::Seek(_))
        ));
    }

    #[test]
    fn a_seek_score_for_someone_outside_the_gallery_is_refused() {
        let (mut world, scene) = gallery_world(&[OWNER, GUEST]);
        let gallery = start(&mut world, scene, SEEK_GALLERY, &[OWNER]);

        let refused = score(&mut world, gallery, GUEST, &[("score", 1)]);

        assert_eq!(refused, Err(Retcode::FAIL));
    }

    fn leave(world: &mut World, uid: Uid) {
        let left = LeftScene {
            uid,
            scene_id: EXTERIOR,
        };
        on_left_scene(world, &left);
    }

    #[test]
    fn a_guest_leaving_a_running_home_gallery_drops_out_and_is_told_it_stopped() {
        let (mut world, scene) = gallery_world(&[OWNER, GUEST]);
        let gallery = start(&mut world, scene, BALLOON_GALLERY, &[OWNER, GUEST]);
        world.resource_mut::<Outbox>().take();

        leave(&mut world, GUEST);

        assert_eq!(world.get::<Gallery>(gallery).unwrap().players, [OWNER]);
        let sent = world.resource_mut::<Outbox>().take();
        let [entry] = sent.as_slice() else {
            panic!("one notify expected: {sent:?}");
        };
        assert_eq!(entry.to, Recipient::Player(GUEST));
        let notify = GalleryStopNotify::try_from(entry.packet.clone()).unwrap();
        assert_eq!(notify.gallery_id, BALLOON_GALLERY.0);
    }

    #[test]
    fn a_listed_guest_leaving_lowers_the_player_count_the_gallery_reports() {
        let (mut world, scene) = gallery_world(&[OWNER, GUEST]);
        let gallery = start(&mut world, scene, SEEK_GALLERY, &[OWNER, GUEST]);

        leave(&mut world, GUEST);

        assert_eq!(world.get::<Gallery>(gallery).unwrap().player_count, 1);
    }

    #[test]
    fn a_leaver_outside_the_gallery_keeps_its_count_but_is_still_told_it_stopped() {
        let (mut world, scene) = gallery_world(&[OWNER, GUEST]);
        let gallery = start(&mut world, scene, SEEK_GALLERY, &[OWNER]);
        world.resource_mut::<Outbox>().take();

        leave(&mut world, GUEST);

        assert_eq!(world.get::<Gallery>(gallery).unwrap().player_count, 1);
        let sent = sent::<GalleryStopNotify>(&mut world);
        assert_eq!(sent.len(), 1);
    }

    /// Delivers the pending signals through the real plugins, so world-play's handlers go first.
    fn deliver(world: &mut World) {
        let mut registrar = Registrar::new();
        registrar.add(crate::PLUGIN);
        let registry = registrar.finish().unwrap();

        let mut react = Schedule::default();
        settle(
            world,
            registry.routes(),
            &mut react,
            SettleLimits::default(),
        );
    }

    fn holds_balloon_group(world: &World, uid: Uid) -> bool {
        let player = world.resource::<PlayerIndex>().get(uid).unwrap();
        world.get::<AbilityGroups>(player).is_some_and(|groups| {
            let held = groups.held(GroupTarget::Avatars);
            held.contains(BALLOON_ABILITY_GROUP)
        })
    }

    #[test]
    fn a_guest_leaving_through_the_plugins_still_hears_world_plays_leave_first() {
        let (mut world, scene) = gallery_world(&[OWNER, GUEST]);
        let gallery = start(&mut world, scene, BALLOON_GALLERY, &[OWNER, GUEST]);
        let held_at_start = holds_balloon_group(&world, GUEST);
        let left = LeftScene {
            uid: GUEST,
            scene_id: EXTERIOR,
        };

        emit(&mut world, left);
        deliver(&mut world);

        assert!(held_at_start);
        assert!(!holds_balloon_group(&world, GUEST));
        assert_eq!(world.get::<Gallery>(gallery).unwrap().players, [OWNER]);
    }

    #[test]
    fn a_guest_leaving_while_the_starter_is_offline_stays_listed_and_is_told_nothing() {
        let (mut world, scene) = gallery_world(&[OWNER, GUEST]);
        let gallery = start(&mut world, scene, RACING_GALLERY, &[OWNER, GUEST]);
        let owner = world.resource::<PlayerIndex>().get(OWNER).unwrap();
        world.despawn(owner);
        world.resource_mut::<Outbox>().take();

        leave(&mut world, GUEST);

        let held = world.get::<Gallery>(gallery).unwrap();
        assert_eq!(
            (held.players.clone(), held.player_count),
            (vec![OWNER, GUEST], 2)
        );
        assert!(world.resource_mut::<Outbox>().take().is_empty());
    }

    #[test]
    fn the_starter_leaving_keeps_their_place_and_is_told_nothing_here() {
        let (mut world, scene) = gallery_world(&[OWNER, GUEST]);
        let gallery = start(&mut world, scene, RACING_GALLERY, &[OWNER, GUEST]);
        world.resource_mut::<Outbox>().take();

        leave(&mut world, OWNER);

        assert_eq!(
            world.get::<Gallery>(gallery).unwrap().players,
            [OWNER, GUEST]
        );
        assert!(world.resource_mut::<Outbox>().take().is_empty());
    }

    #[test]
    fn a_player_entering_a_started_home_gallery_they_are_not_in_is_told() {
        let (mut world, scene) = gallery_world(&[OWNER]);
        let gallery = start(&mut world, scene, BALLOON_GALLERY, &[OWNER]);
        world.resource_mut::<Outbox>().take();

        tell_in_playing(&mut world, gallery, GUEST);
        tell_in_playing(&mut world, gallery, OWNER);

        let sent = world.resource_mut::<Outbox>().take();
        let [entry] = sent.as_slice() else {
            panic!("one notify expected: {sent:?}");
        };
        assert_eq!(entry.to, Recipient::Player(GUEST));
        let notify = HomeGalleryInPlayingNotify::try_from(entry.packet.clone()).unwrap();
        assert_eq!(notify.gallery_id, BALLOON_GALLERY.0);
    }
}
