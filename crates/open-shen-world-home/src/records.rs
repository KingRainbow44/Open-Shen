//! Home group records: what a gallery piece's record board lists, one record per home group.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::HomeGroupPlayerInfo;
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
    /// Newest first.
    Stake(VecDeque<StakePlay>),
}

impl GroupRecord {
    /// Official `createRecord`: `None` for a type that keeps no record.
    fn new(kind: GroupRecordType) -> Option<Self> {
        match kind {
            GroupRecordType::Stake => Some(Self::Stake(VecDeque::new())),
            _ => None,
        }
    }
}

/// Official `StakePlayRecord`.
#[derive(Clone, Debug, PartialEq)]
pub struct StakePlay {
    pub timestamp_s: u32,
    pub players: Vec<HomeGroupPlayerInfo>,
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
        let GroupRecord::Stake(plays) = record;
        engaged(play.players.len())?;
        plays.push_front(play);
        plays.truncate(limit);
        Ok(())
    })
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
fn now_s(world: &World) -> u32 {
    u32::try_from(world.resource::<WallClock>().now().0 / 1000).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{OnlinePlayerInfo, ProfilePicture};
    use open_shen_world_scene::enter::ScenePresence;
    use open_shen_world_scene::peer::Peer;

    use super::*;
    use crate::testing::{EXTERIOR, GUEST, MONDAY, OWNER, RECORD_LIMIT, STAKE_GROUP, world};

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
        match &records(world)[&STAKE_GROUP] {
            GroupRecord::Stake(plays) => plays.iter().cloned().collect(),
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
}
