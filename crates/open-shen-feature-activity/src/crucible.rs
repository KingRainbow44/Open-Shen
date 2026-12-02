//! Official `CrucibleActivity`: the best won Crucible battle and the players who fought it.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::profile::Profile;
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{CrucibleActivityDetailInfo, CrucibleBattleUidInfo, ProfilePicture};
use open_shen_resources::NewActivityType;
use open_shen_types::Uid;
use tracing::{debug, warn};

use crate::dungeon_context::openings_of_type;
use crate::ids::ActivityId;
use crate::kind::ActivityKind;
use crate::mp_play::mp_play_reads;
use crate::proto::{CrucibleBattleUidBin, CrucibleDetailBin};
use crate::record::{read_detail, write_detail};

pub(crate) const KIND: ActivityKind = ActivityKind {
    detail,
    ..ActivityKind::base(NewActivityType::Crucible)
};

/// Official `GadgetCruciblePlay::getPlayType`, the only battle the activity records.
const CRUCIBLE_PLAY_TYPE: u32 = 1;

/// Official `MpPlayBattleSettleEvent` as `onMpPlayBattleSettleEvent` reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CrucibleSettle {
    pub play_type: u32,
    pub is_win: bool,
    pub cost_time: u32,
    /// The world owner's world level.
    pub battle_world_level: u32,
    /// Every world player at the settle.
    pub uids: Vec<Uid>,
}

/// Official `onMpPlayBattleSettleEvent`: a won Crucible battle replaces each record it beats.
pub fn battle_settled(world: &mut World, player: Entity, settle: &CrucibleSettle) {
    if settle.play_type != CRUCIBLE_PLAY_TYPE || !settle.is_win {
        return;
    }
    if settle.cost_time == 0 {
        return warn!("a won crucible battle took no time, its record is not kept");
    }
    let openings: Vec<_> = openings_of_type(world, player, NewActivityType::Crucible)
        .map(|(activity, _)| activity)
        .collect();
    if openings.is_empty() {
        return debug!("no opening crucible activity, the battle is not recorded");
    }

    let best = CrucibleDetailBin {
        cost_time: settle.cost_time,
        battle_world_level: settle.battle_world_level,
        uids: settle
            .uids
            .iter()
            .filter_map(|&uid| battle_uid(world, uid))
            .collect(),
        ..CrucibleDetailBin::default()
    };
    for activity in openings {
        let record = read_detail::<CrucibleDetailBin>(world, player, activity).unwrap_or_default();
        if beats(&record, settle) {
            write_detail(world, player, activity, &best);
        }
    }
}

/// Official's record test: none kept, a higher world level, or the same level done faster.
fn beats(record: &CrucibleDetailBin, settle: &CrucibleSettle) -> bool {
    let same_level = settle.battle_world_level == record.battle_world_level;

    record.uids.is_empty()
        || settle.battle_world_level > record.battle_world_level
        || (same_level && settle.cost_time < record.cost_time)
}

/// Official `findPlayerPtr` in the world: a player no longer in it is left out.
fn battle_uid(world: &World, uid: Uid) -> Option<CrucibleBattleUidBin> {
    let player = world.resource::<PlayerIndex>().get(uid)?;
    let profile = world.get::<Profile>(player).cloned().unwrap_or_default();

    Some(CrucibleBattleUidBin {
        uid: uid.0,
        nickname: profile.nickname,
        avatar_id: profile.head_image.avatar_id.0,
        costume_id: profile.head_image.costume_id,
        ..CrucibleBattleUidBin::default()
    })
}

/// Official `toClient`: the record, then the target of the player's Crucible play if it has one.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let record = read_detail::<CrucibleDetailBin>(world, player, activity)?;
    let target = (mp_play_reads(world).target_pos)(world, player, CRUCIBLE_PLAY_TYPE);

    Some(Detail::CrucibleInfo(CrucibleActivityDetailInfo {
        pos: target.map(to_vector),
        uid_info_list: record.uids.iter().map(uid_info).collect(),
        cost_time: record.cost_time,
        battle_world_level: record.battle_world_level,
        ..CrucibleActivityDetailInfo::default()
    }))
}

fn uid_info(uid: &CrucibleBattleUidBin) -> CrucibleBattleUidInfo {
    let picture = ProfilePicture {
        avatar_id: uid.avatar_id,
        costume_id: uid.costume_id,
        ..ProfilePicture::default()
    };

    CrucibleBattleUidInfo {
        uid: uid.uid,
        nickname: uid.nickname.clone(),
        profile_picture: Some(picture),
        ..CrucibleBattleUidInfo::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::basic::profile::HeadImage;
    use open_shen_types::{AvatarId, Vec3};

    use super::*;
    use crate::mp_play::MpPlayReads;
    use crate::testing::*;

    const GUEST: Uid = Uid(10_002);

    fn won(cost_time: u32, battle_world_level: u32) -> CrucibleSettle {
        CrucibleSettle {
            play_type: CRUCIBLE_PLAY_TYPE,
            is_win: true,
            cost_time,
            battle_world_level,
            uids: vec![UID],
        }
    }

    fn record(harness: &Harness) -> Option<CrucibleDetailBin> {
        read_detail(&harness.world, harness.player, ActivityId(CRUCIBLE))
    }

    fn named(harness: &mut Harness, player: Entity, nickname: &str, avatar: u32) {
        let profile = Profile {
            nickname: nickname.to_owned(),
            head_image: HeadImage {
                avatar_id: AvatarId(avatar),
                costume_id: 3,
                ..HeadImage::default()
            },
            ..Profile::default()
        };
        harness.world.entity_mut(player).insert(profile);
    }

    fn settle(harness: &mut Harness, settle: &CrucibleSettle) {
        let player = harness.player;
        battle_settled(&mut harness.world, player, settle);
        harness.settle();
    }

    #[test]
    fn a_won_battle_keeps_its_level_time_and_the_world_players_found_through_a_relog() {
        let mut harness = Harness::open(CRUCIBLE);
        let player = harness.player;
        named(&mut harness, player, "Lumine", 10_000_007);
        let guest = harness.add_guest(GUEST);
        named(&mut harness, guest, "Paimon", 10_000_046);
        let gone = Uid(404);

        let settled = CrucibleSettle {
            uids: vec![UID, gone, GUEST],
            ..won(240, 8)
        };
        settle(&mut harness, &settled);
        harness.relog();

        let uid = |uid: Uid, nickname: &str, avatar_id| CrucibleBattleUidBin {
            uid: uid.0,
            nickname: nickname.to_owned(),
            avatar_id,
            costume_id: 3,
            ..CrucibleBattleUidBin::default()
        };
        let expected = CrucibleDetailBin {
            cost_time: 240,
            battle_world_level: 8,
            uids: vec![
                uid(UID, "Lumine", 10_000_007),
                uid(GUEST, "Paimon", 10_000_046),
            ],
            ..CrucibleDetailBin::default()
        };
        assert_eq!(record(&harness), Some(expected));
    }

    #[test]
    fn a_won_battle_is_recorded_into_every_opening_crucible_activity() {
        let mut harness = Harness::new();
        harness.apply_next(vec![month(1, CRUCIBLE), month(2, LATE_CRUCIBLE)]);
        settle(&mut harness, &won(240, 8));

        let player = harness.player;
        let record_of = |activity| {
            let record = read_detail::<CrucibleDetailBin>(&harness.world, player, activity);
            record.map(|record| (record.cost_time, record.battle_world_level))
        };
        assert_eq!(record_of(ActivityId(CRUCIBLE)), Some((240, 8)));
        assert_eq!(record_of(ActivityId(LATE_CRUCIBLE)), Some((240, 8)));
    }

    #[test]
    fn a_higher_world_level_or_the_same_level_done_faster_beats_the_record() {
        let empty = CrucibleDetailBin::default();
        let kept = CrucibleDetailBin {
            cost_time: 240,
            battle_world_level: 8,
            uids: vec![CrucibleBattleUidBin::default()],
            ..CrucibleDetailBin::default()
        };

        assert!(beats(&empty, &won(900, 0)));
        assert!(beats(&kept, &won(900, 9)));
        assert!(beats(&kept, &won(239, 8)));
        assert!(!beats(&kept, &won(240, 8)));
        assert!(!beats(&kept, &won(10, 7)));
    }

    #[test]
    fn a_loss_another_play_a_zero_cost_time_or_a_closed_activity_records_nothing() {
        let mut harness = Harness::open(CRUCIBLE);
        let lost = CrucibleSettle {
            is_win: false,
            ..won(240, 8)
        };
        let other_play = CrucibleSettle {
            play_type: 2,
            ..won(240, 8)
        };

        settle(&mut harness, &lost);
        settle(&mut harness, &other_play);
        settle(&mut harness, &won(0, 8));
        let mut closed = Harness::open(BANNER);
        settle(&mut closed, &won(240, 8));

        assert_eq!(record(&harness), Some(CrucibleDetailBin::default()));
        assert_eq!(record(&closed), None);
    }

    fn target_of_crucible(_: &World, _: Entity, play_type: u32) -> Option<Vec3> {
        (play_type == CRUCIBLE_PLAY_TYPE).then_some(Vec3::new(2346.0, 238.5, -1735.5))
    }

    #[test]
    fn the_detail_carries_the_record_and_the_target_of_the_players_crucible_play() {
        let mut harness = Harness::open(CRUCIBLE);
        let player = harness.player;
        named(&mut harness, player, "Lumine", 10_000_007);
        settle(&mut harness, &won(240, 8));
        let activity = ActivityId(CRUCIBLE);
        let unread = detail(&harness.world, player, activity);

        let reads = MpPlayReads {
            target_pos: target_of_crucible,
        };
        harness.world.insert_resource(reads);
        let read = detail(&harness.world, player, activity);

        let info = |pos| CrucibleActivityDetailInfo {
            pos,
            uid_info_list: vec![CrucibleBattleUidInfo {
                uid: UID.0,
                nickname: "Lumine".to_owned(),
                profile_picture: Some(ProfilePicture {
                    avatar_id: 10_000_007,
                    costume_id: 3,
                    ..ProfilePicture::default()
                }),
                ..CrucibleBattleUidInfo::default()
            }],
            cost_time: 240,
            battle_world_level: 8,
            ..CrucibleActivityDetailInfo::default()
        };
        let target = to_vector(Vec3::new(2346.0, 238.5, -1735.5));
        assert_eq!(unread, Some(Detail::CrucibleInfo(info(None))));
        assert_eq!(read, Some(Detail::CrucibleInfo(info(Some(target)))));
    }
}
