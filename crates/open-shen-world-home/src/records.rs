//! Home group records: what a gallery piece's record board lists, one record per home group.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::home_group_record::Detail;
use open_shen_proto::game::{
    HomeBalloonGalleryRecord, HomeBalloonRecord, HomeGroupPlayerInfo, HomeGroupRecord,
    HomeRacingGalleryRecord, HomeRacingRecord, HomeSeekFurnitureAllRecord,
    HomeSeekFurnitureOneRecord, HomeSeekFurniturePlayerScore, HomeStakePlayRecord, HomeStakeRecord,
};
use open_shen_types::{GroupId, Uid};
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::{SceneRoot, players_in_scene};

use crate::groups::{GroupRecordType, record_type};
use crate::root::home_root;

const RECORD_LIMIT: &str = "CONST_VALUE_HOME_FURNITURE_GROUP_RECORD_NUM_LIMIT";

/// Official `StakeHomeGroupRecord::addRecord`'s and the seek round's player count.
const MAX_ENGAGED: usize = 4;

/// Official `HomeGroupRecordComp::group_record_map_`, on the root.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct HomeGroupRecords(pub BTreeMap<GroupId, GroupRecord>);

#[derive(Clone, Debug, PartialEq)]
pub enum GroupRecord {
    /// Fastest first; a player may hold several entries.
    Racing(Vec<RacingRecord>),
    /// Highest first; a player may hold several entries.
    Balloon(Vec<BalloonRecord>),
    /// Newest first.
    Stake(VecDeque<StakePlay>),
    /// Newest first.
    Seek(VecDeque<SeekRound>),
}

impl GroupRecord {
    /// Official `createRecord`: `None` for a type that keeps no record.
    fn new(kind: GroupRecordType) -> Option<Self> {
        match kind {
            GroupRecordType::Racing => Some(Self::Racing(Vec::new())),
            GroupRecordType::Balloon => Some(Self::Balloon(Vec::new())),
            GroupRecordType::Stake => Some(Self::Stake(VecDeque::new())),
            GroupRecordType::Seek => Some(Self::Seek(VecDeque::new())),
            GroupRecordType::None | GroupRecordType::Explosion => None,
        }
    }
}

/// Official `StakePlayRecord`.
#[derive(Clone, Debug, PartialEq)]
pub struct StakePlay {
    pub timestamp_s: u32,
    pub players: Vec<HomeGroupPlayerInfo>,
}

/// Official `RacingGalleryRecord`.
#[derive(Clone, Debug, PartialEq)]
pub struct RacingRecord {
    pub player: HomeGroupPlayerInfo,
    pub timestamp_s: u32,
    pub use_time_s: u32,
}

/// Official `BalloonGalleryRecord`.
#[derive(Clone, Debug, PartialEq)]
pub struct BalloonRecord {
    pub player: HomeGroupPlayerInfo,
    pub score: u32,
    pub timestamp_s: u32,
    pub hit_count: u32,
}

/// Official `SeekFurnitureOneRecord`.
#[derive(Clone, Debug, PartialEq)]
pub struct SeekRound {
    pub timestamp_s: u32,
    pub scores: Vec<SeekScore>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SeekScore {
    pub player: HomeGroupPlayerInfo,
    pub score: u32,
}

/// One finished run of a ranked kind, as the gallery settles it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Run {
    Racing { use_time_s: u32 },
    Balloon { score: u32, hit_count: u32 },
}

/// Official `GallerySettleRankInfo`: the run's 1-based place, 0 when nothing was added.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rank {
    pub rank: u32,
    pub is_new_record: bool,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum RecordError {
    #[error("not a home scene")]
    NotHomeScene,
    #[error("no listed player stands in the scene")]
    NoPlayer,
    #[error("no home in this world")]
    NoHome,
    #[error("group {0} keeps no record")]
    NoRecordType(GroupId),
    #[error("group {0} keeps another kind of record")]
    OtherKind(GroupId),
    #[error("{0} engaged players, 1 to {MAX_ENGAGED} allowed")]
    PlayerCount(usize),
}

/// Official `HomeGroupPlayerInfo::fromPlayer`, from the player's card.
pub fn group_player(world: &World, uid: Uid) -> HomeGroupPlayerInfo {
    let player = world.resource::<PlayerIndex>().get(uid);
    let card = player.and_then(|player| world.get::<PlayerCard>(player));
    let card = card.map(|card| card.0.clone()).unwrap_or_default();

    HomeGroupPlayerInfo {
        uid: uid.0,
        nickname: card.nickname,
        player_level: card.player_level,
        profile_picture: Some(card.profile_picture.unwrap_or_default()),
        online_id: card.online_id,
        psn_id: card.psn_id,
        ..HomeGroupPlayerInfo::default()
    }
}

/// Lua `UpdateStakeHomePlayRecord`: a play of the listed players standing in `scene`.
pub fn add_stake_play(
    world: &mut World,
    scene: Entity,
    group: GroupId,
    uids: &[Uid],
) -> Result<(), RecordError> {
    let home_scene = world
        .get::<SceneRoot>(scene)
        .is_some_and(|root| matches!(root.kind, SceneKind::HomeWorld | SceneKind::HomeRoom));
    if !home_scene {
        return Err(RecordError::NotHomeScene);
    }

    let present = players_in_scene(world, scene);
    let mut listed = BTreeSet::new();
    let mut players = Vec::new();
    for uid in uids {
        if listed.insert(*uid) && present.contains(uid) {
            players.push(group_player(world, *uid));
        }
    }
    if players.is_empty() {
        return Err(RecordError::NoPlayer);
    }

    let play = StakePlay {
        timestamp_s: now_s(world),
        players,
    };
    with_record(world, group, |record, limit| {
        let GroupRecord::Stake(plays) = record else {
            return Err(RecordError::OtherKind(group));
        };
        engaged(play.players.len())?;
        plays.push_front(play);
        plays.truncate(limit);
        Ok(())
    })
}

/// Official racing and balloon `addRecord`: `uid`'s run placed by its time or score.
pub fn add_run(world: &mut World, group: GroupId, uid: Uid, run: Run) -> Result<Rank, RecordError> {
    let player = group_player(world, uid);
    let timestamp_s = now_s(world);
    with_record(world, group, |record, limit| match (record, run) {
        (GroupRecord::Racing(runs), Run::Racing { use_time_s }) => {
            let entry = RacingRecord {
                player,
                timestamp_s,
                use_time_s,
            };
            let behind = |held: &RacingRecord| held.use_time_s > use_time_s;
            Ok(place(runs, entry, behind, |held| held.player.uid, limit))
        }
        (GroupRecord::Balloon(runs), Run::Balloon { score, hit_count }) => {
            let entry = BalloonRecord {
                player,
                score,
                timestamp_s,
                hit_count,
            };
            let behind = |held: &BalloonRecord| held.score < score;
            Ok(place(runs, entry, behind, |held| held.player.uid, limit))
        }
        _ => Err(RecordError::OtherKind(group)),
    })
}

/// Official seek `addRecord`: the round goes first, the oldest past the limit goes.
pub fn add_seek_round(
    world: &mut World,
    group: GroupId,
    round: SeekRound,
) -> Result<(), RecordError> {
    with_record(world, group, |record, limit| {
        let GroupRecord::Seek(rounds) = record else {
            return Err(RecordError::OtherKind(group));
        };
        engaged(round.scores.len())?;
        rounds.push_front(round);
        rounds.truncate(limit);
        Ok(())
    })
}

/// Before the first entry it beats (ties go after), else last while under the limit.
fn place<T>(
    entries: &mut Vec<T>,
    entry: T,
    beats: impl Fn(&T) -> bool,
    uid_of: impl Fn(&T) -> u32,
    limit: usize,
) -> Rank {
    let uid = uid_of(&entry);
    let mut rank = Rank {
        rank: 1,
        is_new_record: true,
    };
    let mut at = None;
    for (index, held) in entries.iter().enumerate() {
        if beats(held) {
            at = Some(index);
            break;
        }
        if uid_of(held) == uid {
            rank.is_new_record = false;
        }
        rank.rank += 1;
    }

    match at {
        Some(index) => entries.insert(index, entry),
        None if entries.len() < limit => entries.push(entry),
        None => {}
    }
    entries.truncate(limit);

    rank
}

/// Official `addRecord`: the group's record, made first if new, which stays when `add` fails.
fn with_record<T>(
    world: &mut World,
    group: GroupId,
    add: impl FnOnce(&mut GroupRecord, usize) -> Result<T, RecordError>,
) -> Result<T, RecordError> {
    let root = home_root(world).ok_or(RecordError::NoHome)?;
    let data = world.resource::<GameData>().0.clone();
    let limit = data.item().const_values.u32(RECORD_LIMIT).unwrap_or(0) as usize;
    let kind = record_type(data.home(), group);

    let mut records = world
        .get_mut::<HomeGroupRecords>(root)
        .ok_or(RecordError::NoHome)?;
    let record = match records.0.entry(group) {
        Entry::Occupied(entry) => entry.into_mut(),
        Entry::Vacant(entry) => {
            entry.insert(GroupRecord::new(kind).ok_or(RecordError::NoRecordType(group))?)
        }
    };

    add(record, limit)
}

fn engaged(count: usize) -> Result<(), RecordError> {
    if count == 0 || count > MAX_ENGAGED {
        return Err(RecordError::PlayerCount(count));
    }
    Ok(())
}

/// Official `TimeUtils::getNow`.
pub(crate) fn now_s(world: &World) -> u32 {
    u32::try_from(world.resource::<WallClock>().now().0 / 1000).unwrap_or(u32::MAX)
}

/// Official `toClient` of `group`'s record, as `HomeGetGroupRecordRsp` carries it.
pub fn to_client(group: GroupId, record: &GroupRecord) -> HomeGroupRecord {
    let detail = match record {
        GroupRecord::Racing(runs) => Detail::RacingGalleryInfo(HomeRacingRecord {
            record_list: runs.iter().map(racing_to_client).collect(),
            ..HomeRacingRecord::default()
        }),
        GroupRecord::Balloon(runs) => Detail::BalloonGalleryInfo(HomeBalloonRecord {
            record_list: runs.iter().map(balloon_to_client).collect(),
            ..HomeBalloonRecord::default()
        }),
        GroupRecord::Stake(plays) => Detail::StakePlayInfo(HomeStakeRecord {
            record_list: plays.iter().map(stake_to_client).collect(),
            ..HomeStakeRecord::default()
        }),
        GroupRecord::Seek(rounds) => Detail::SeekFurnitureGalleryInfo(HomeSeekFurnitureAllRecord {
            record_list: rounds.iter().map(seek_to_client).collect(),
            ..HomeSeekFurnitureAllRecord::default()
        }),
    };

    HomeGroupRecord {
        group_id: group.0,
        detail: Some(detail),
        ..HomeGroupRecord::default()
    }
}

fn racing_to_client(run: &RacingRecord) -> HomeRacingGalleryRecord {
    HomeRacingGalleryRecord {
        player_info: Some(run.player.clone()),
        timestamp: run.timestamp_s,
        use_time: run.use_time_s,
        ..HomeRacingGalleryRecord::default()
    }
}

fn balloon_to_client(run: &BalloonRecord) -> HomeBalloonGalleryRecord {
    HomeBalloonGalleryRecord {
        player_info: Some(run.player.clone()),
        score: run.score,
        timestamp: run.timestamp_s,
        hit_count: run.hit_count,
        ..HomeBalloonGalleryRecord::default()
    }
}

fn stake_to_client(play: &StakePlay) -> HomeStakePlayRecord {
    HomeStakePlayRecord {
        engaged_player_info_list: play.players.clone(),
        timestamp: play.timestamp_s,
        ..HomeStakePlayRecord::default()
    }
}

/// Also the round of `HomeSeekFurnitureGalleryScoreNotify`.
pub fn seek_to_client(round: &SeekRound) -> HomeSeekFurnitureOneRecord {
    let scores = round
        .scores
        .iter()
        .map(|score| HomeSeekFurniturePlayerScore {
            player_info: Some(score.player.clone()),
            score: score.score,
            ..HomeSeekFurniturePlayerScore::default()
        });

    HomeSeekFurnitureOneRecord {
        engaged_player_score_list: scores.collect(),
        timestamp: round.timestamp_s,
        ..HomeSeekFurnitureOneRecord::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{OnlinePlayerInfo, ProfilePicture};
    use open_shen_world_scene::enter::ScenePresence;
    use open_shen_world_scene::peer::Peer;

    use super::*;
    use crate::testing::{
        BALLOON_GROUP, EXTERIOR, GUEST, MONDAY, OWNER, RACING_GROUP, RECORD_LIMIT, SEEK_GROUP,
        STAKE_GROUP, world,
    };

    const STRANGER: Uid = Uid(9);

    fn card(uid: Uid) -> OnlinePlayerInfo {
        OnlinePlayerInfo {
            uid: uid.0,
            nickname: format!("player {}", uid.0),
            player_level: 50 + uid.0,
            profile_picture: Some(ProfilePicture {
                avatar_id: 10000007,
                costume_id: 1,
                picture_id: 2,
                frame_id: 3,
                ..ProfilePicture::default()
            }),
            online_id: "online".to_owned(),
            psn_id: "psn".to_owned(),
            world_level: 8,
            ..OnlinePlayerInfo::default()
        }
    }

    fn info(uid: Uid) -> HomeGroupPlayerInfo {
        let card = card(uid);
        HomeGroupPlayerInfo {
            uid: card.uid,
            nickname: card.nickname,
            player_level: card.player_level,
            profile_picture: card.profile_picture,
            online_id: card.online_id,
            psn_id: card.psn_id,
            ..HomeGroupPlayerInfo::default()
        }
    }

    /// The home's exterior as `kind`, `uids` standing in it with their cards.
    fn stake_world(kind: SceneKind, uids: &[Uid]) -> (World, Entity) {
        let mut world = world();
        let root = SceneRoot {
            id: EXTERIOR,
            kind,
            owner: OWNER,
        };
        let scene = world.spawn(root).id();
        world.register_component::<Peer>();
        for uid in uids {
            let player = spawn_player(&mut world, *uid).unwrap();
            let presence = ScenePresence {
                scene,
                scene_id: EXTERIOR,
                kind,
            };
            world
                .entity_mut(player)
                .insert((presence, PlayerCard(card(*uid))));
        }
        (world, scene)
    }

    fn records(world: &World) -> &BTreeMap<GroupId, GroupRecord> {
        &world
            .get::<HomeGroupRecords>(home_root(world).unwrap())
            .unwrap()
            .0
    }

    fn plays(world: &World) -> Vec<StakePlay> {
        let GroupRecord::Stake(plays) = &records(world)[&STAKE_GROUP] else {
            panic!("a stake record");
        };
        plays.iter().cloned().collect()
    }

    /// `(uid, use time)` of the racing group's runs, fastest first.
    fn racing(world: &World) -> Vec<(u32, u32)> {
        let GroupRecord::Racing(runs) = &records(world)[&RACING_GROUP] else {
            panic!("a racing record");
        };
        runs.iter()
            .map(|run| (run.player.uid, run.use_time_s))
            .collect()
    }

    fn rank(rank: u32, is_new_record: bool) -> Rank {
        Rank {
            rank,
            is_new_record,
        }
    }

    #[test]
    fn a_group_player_is_the_cards_uid_name_level_picture_and_ids() {
        let (world, _) = stake_world(SceneKind::HomeWorld, &[GUEST]);

        assert_eq!(group_player(&world, GUEST), info(GUEST));
    }

    #[test]
    fn a_stake_play_lists_each_listed_player_standing_in_the_scene_once() {
        let (mut world, scene) = stake_world(SceneKind::HomeWorld, &[OWNER, GUEST]);
        let listed = [GUEST, OWNER, GUEST, STRANGER];

        let result = add_stake_play(&mut world, scene, STAKE_GROUP, &listed);

        assert_eq!(result, Ok(()));
        let play = StakePlay {
            timestamp_s: (MONDAY.0 / 1000) as u32,
            players: vec![info(GUEST), info(OWNER)],
        };
        assert_eq!(plays(&world), [play]);
    }

    #[test]
    fn a_new_stake_play_goes_first_and_the_oldest_past_the_limit_goes() {
        let (mut world, scene) = stake_world(SceneKind::HomeRoom, &[OWNER, GUEST]);
        add_stake_play(&mut world, scene, STAKE_GROUP, &[OWNER]).unwrap();
        for _ in 1..RECORD_LIMIT {
            add_stake_play(&mut world, scene, STAKE_GROUP, &[OWNER, GUEST]).unwrap();
        }

        add_stake_play(&mut world, scene, STAKE_GROUP, &[GUEST]).unwrap();

        let players: Vec<Vec<u32>> = plays(&world)
            .iter()
            .map(|play| play.players.iter().map(|player| player.uid).collect())
            .collect();
        assert_eq!(players, [vec![GUEST.0], vec![1, 2], vec![1, 2]]);
    }

    #[test]
    fn a_stake_play_outside_a_home_scene_or_with_nobody_listed_present_is_refused() {
        let (mut big, scene) = stake_world(SceneKind::BigWorld, &[OWNER]);
        let (mut home, home_scene) = stake_world(SceneKind::HomeWorld, &[OWNER]);

        let outside = add_stake_play(&mut big, scene, STAKE_GROUP, &[OWNER]);
        let absent = add_stake_play(&mut home, home_scene, STAKE_GROUP, &[STRANGER]);
        let empty = add_stake_play(&mut home, home_scene, STAKE_GROUP, &[]);

        assert_eq!(outside, Err(RecordError::NotHomeScene));
        assert_eq!(absent, Err(RecordError::NoPlayer));
        assert_eq!(empty, Err(RecordError::NoPlayer));
        assert!(records(&big).is_empty() && records(&home).is_empty());
    }

    #[test]
    fn a_group_no_piece_gives_a_record_type_keeps_no_record() {
        let (mut world, scene) = stake_world(SceneKind::HomeWorld, &[OWNER]);
        let unknown = GroupId(1);

        let result = add_stake_play(&mut world, scene, unknown, &[OWNER]);

        assert_eq!(result, Err(RecordError::NoRecordType(unknown)));
        assert!(records(&world).is_empty());
    }

    #[test]
    fn five_engaged_players_are_refused_and_leave_the_new_record_empty() {
        let uids = [OWNER, GUEST, Uid(3), Uid(4), Uid(5)];
        let (mut world, scene) = stake_world(SceneKind::HomeWorld, &uids);

        let result = add_stake_play(&mut world, scene, STAKE_GROUP, &uids);

        assert_eq!(result, Err(RecordError::PlayerCount(5)));
        assert!(plays(&world).is_empty());
    }

    #[test]
    fn a_racing_run_goes_before_the_first_slower_one_and_ranks_new_unless_the_player_is_ahead() {
        let (mut world, _) = stake_world(SceneKind::HomeWorld, &[OWNER, GUEST]);
        let mut add = |uid, use_time_s| {
            add_run(&mut world, RACING_GROUP, uid, Run::Racing { use_time_s }).unwrap()
        };

        let ranks = [
            add(OWNER, 50),
            add(GUEST, 40),
            add(OWNER, 45),
            add(OWNER, 60),
        ];

        assert_eq!(
            ranks,
            [rank(1, true), rank(1, true), rank(2, true), rank(4, false)]
        );
        assert_eq!(racing(&world), [(2, 40), (1, 45), (1, 50)]);
    }

    #[test]
    fn a_balloon_run_ties_after_the_equal_score() {
        let (mut world, _) = stake_world(SceneKind::HomeWorld, &[OWNER, GUEST]);
        let run = |score| Run::Balloon {
            score,
            hit_count: 1,
        };
        add_run(&mut world, BALLOON_GROUP, OWNER, run(80)).unwrap();

        let tied = add_run(&mut world, BALLOON_GROUP, GUEST, run(80)).unwrap();
        let best = add_run(&mut world, BALLOON_GROUP, GUEST, run(90)).unwrap();

        assert_eq!((tied, best), (rank(2, true), rank(1, true)));
        let GroupRecord::Balloon(runs) = &records(&world)[&BALLOON_GROUP] else {
            panic!("a balloon record");
        };
        let scores: Vec<(u32, u32)> = runs.iter().map(|run| (run.player.uid, run.score)).collect();
        assert_eq!(scores, [(2, 90), (1, 80), (2, 80)]);
    }

    #[test]
    fn a_seek_round_goes_first_and_needs_one_to_four_players() {
        let (mut world, _) = stake_world(SceneKind::HomeWorld, &[OWNER]);
        let round = |count: u32| SeekRound {
            timestamp_s: count,
            scores: (0..count)
                .map(|uid| SeekScore {
                    player: info(Uid(uid)),
                    score: uid,
                })
                .collect(),
        };
        add_seek_round(&mut world, SEEK_GROUP, round(1)).unwrap();

        let second = add_seek_round(&mut world, SEEK_GROUP, round(2));
        let empty = add_seek_round(&mut world, SEEK_GROUP, round(0));

        assert_eq!((second, empty), (Ok(()), Err(RecordError::PlayerCount(0))));
        let GroupRecord::Seek(rounds) = &records(&world)[&SEEK_GROUP] else {
            panic!("a seek record");
        };
        let stamps: Vec<u32> = rounds.iter().map(|round| round.timestamp_s).collect();
        assert_eq!(stamps, [2, 1]);
    }

    #[test]
    fn a_run_on_a_group_keeping_another_kind_is_refused() {
        let (mut world, scene) = stake_world(SceneKind::HomeWorld, &[OWNER]);
        add_stake_play(&mut world, scene, STAKE_GROUP, &[OWNER]).unwrap();

        let run = Run::Racing { use_time_s: 9 };
        let refused = add_run(&mut world, STAKE_GROUP, OWNER, run);

        assert_eq!(refused, Err(RecordError::OtherKind(STAKE_GROUP)));
        assert_eq!(plays(&world).len(), 1);
    }
}
