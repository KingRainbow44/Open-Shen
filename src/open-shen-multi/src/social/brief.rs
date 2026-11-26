use std::collections::BTreeMap;

use open_shen_common::proto::PlayerBrief;
use open_shen_common::shows_avatar_details;
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::PlayerBriefEntry;
use open_shen_types::{Retcode, Uid};

use super::record::SocialRecord;

pub(crate) const MAX_BRIEF_UIDS: usize = 100;

/// A brief and the show avatar details the game published with it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct StoredBrief {
    pub(crate) brief: PlayerBrief,
    /// `ShowAvatarInfo` each, base encoding, showcase order; `None` on a row from before them.
    pub(crate) show_avatars: Option<Vec<Vec<u8>>>,
}

/// Official `onServerGetFriendShowAvatarInfoReq`; a row stored before the list is its read `FAIL`.
pub(crate) fn show_avatars(stored: Option<StoredBrief>) -> Result<Vec<Vec<u8>>, Retcode> {
    let stored = stored.ok_or(Retcode::PLAYER_NOT_EXIST)?;
    if !shows_avatar_details(&stored.brief) {
        return Err(Retcode::PLAYER_NOT_SHOW_AVATAR);
    }

    stored.show_avatars.ok_or(Retcode::FAIL)
}

/// Below `stored` in publish order; a newer login outranks every brief of an older one.
pub(crate) fn older(brief: &PlayerBrief, stored: &PlayerBrief) -> bool {
    (brief.login_epoch, brief.sequence) < (stored.login_epoch, stored.sequence)
}

/// `published` over `stored` unless older; one without show avatars or home keeps the stored ones.
pub(crate) fn merge(
    stored: &StoredBrief,
    mut published: PlayerBrief,
    show_avatars: Option<Vec<Vec<u8>>>,
) -> Option<StoredBrief> {
    if older(&published, &stored.brief) {
        return None;
    }
    if published.home.is_none() {
        published.home = stored.brief.home.clone();
    }

    Some(StoredBrief {
        brief: published,
        show_avatars: show_avatars.or_else(|| stored.show_avatars.clone()),
    })
}

/// `brief` as `viewer` sees it: online state and the viewer's own relation to its player.
pub(crate) fn entry(brief: PlayerBrief, viewer: &SocialRecord, online: bool) -> PlayerBriefEntry {
    let uid = Uid(brief.uid);
    let friendship = viewer.friends.get(&uid);
    PlayerBriefEntry {
        brief: Some(brief),
        online,
        friend: friendship.is_some(),
        blocked: viewer.blacklist.contains(&uid),
        remark: friendship
            .map(|friend| friend.remark.clone())
            .unwrap_or_default(),
        ..PlayerBriefEntry::default()
    }
}

/// Each uid once, ascending, under the partition that owns it.
pub(crate) fn by_partition(uids: &[Uid], map: PartitionMap) -> BTreeMap<Partition, Vec<Uid>> {
    let mut grouped: BTreeMap<Partition, Vec<Uid>> = BTreeMap::new();
    for &uid in uids {
        let group = grouped.entry(map.of_uid(uid)).or_default();
        if !group.contains(&uid) {
            group.push(uid);
        }
    }
    for group in grouped.values_mut() {
        group.sort();
    }

    grouped
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU16;

    use open_shen_common::SHOW_AVATAR_DETAILS;
    use open_shen_common::proto::{BriefStat, PlayerHomeBrief};
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::social::record::Friendship;

    fn brief(uid: u32) -> PlayerBrief {
        PlayerBrief {
            uid,
            nickname: format!("player {uid}"),
            ..PlayerBrief::default()
        }
    }

    #[test]
    fn an_entry_carries_the_viewers_relation() {
        let mut viewer = SocialRecord::default();
        let friendship = Friendship {
            since: UnixMillis(1),
            remark: "pal".into(),
        };
        viewer.friends.insert(Uid(2), friendship);
        viewer.blacklist.insert(Uid(3));

        let friend = entry(brief(2), &viewer, true);
        assert_eq!(friend.brief, Some(brief(2)));
        assert!(friend.online && friend.friend && !friend.blocked);
        assert_eq!(friend.remark, "pal");
        let blocked = entry(brief(3), &viewer, false);
        assert!(!blocked.online && !blocked.friend && blocked.blocked);
        assert!(blocked.remark.is_empty());
    }

    #[test]
    fn show_avatars_need_a_brief_then_shown_details() {
        let shown = BriefStat {
            kind: SHOW_AVATAR_DETAILS,
            value: 1,
            ..BriefStat::default()
        };
        let published = StoredBrief {
            brief: PlayerBrief {
                stats: vec![shown],
                ..brief(2)
            },
            show_avatars: Some(vec![vec![1], vec![2]]),
        };
        let hidden = StoredBrief {
            brief: brief(2),
            ..published.clone()
        };
        let before_the_details = StoredBrief {
            show_avatars: None,
            ..published.clone()
        };

        assert_eq!(show_avatars(None), Err(Retcode::PLAYER_NOT_EXIST));
        assert_eq!(
            show_avatars(Some(hidden)),
            Err(Retcode::PLAYER_NOT_SHOW_AVATAR)
        );
        assert_eq!(show_avatars(Some(before_the_details)), Err(Retcode::FAIL));
        assert_eq!(show_avatars(Some(published)), Ok(vec![vec![1], vec![2]]));
    }

    fn published(login_epoch: u64, sequence: u64) -> PlayerBrief {
        PlayerBrief {
            login_epoch,
            sequence,
            ..brief(2)
        }
    }

    #[test]
    fn an_old_sessions_late_leave_is_older_than_a_new_logins_brief() {
        let leave = published(7, 40);
        let login = published(9, 1);

        assert!(older(&leave, &login));
        assert!(!older(&login, &leave));
    }

    #[test]
    fn a_restarted_games_reset_count_wins_under_its_newer_epoch() {
        let before_restart = published(1_795_000_000_000_000, 812);
        let after_restart = published(1_795_000_090_000_000, 1);

        assert!(!older(&after_restart, &before_restart));
    }

    #[test]
    fn within_a_login_the_count_orders_and_a_redelivery_is_not_older() {
        assert!(older(&published(7, 2), &published(7, 3)));
        assert!(!older(&published(7, 3), &published(7, 2)));
        assert!(!older(&published(7, 3), &published(7, 3)));
    }

    #[test]
    fn a_row_from_before_the_version_loses_even_with_a_later_last_active() {
        let ahead_of_the_clock = PlayerBrief {
            last_active_ms: u64::MAX,
            ..brief(2)
        };
        let login = PlayerBrief {
            last_active_ms: 1,
            ..published(9, 1)
        };

        assert!(!older(&login, &ahead_of_the_clock));
    }

    fn homed(sequence: u64, option: Option<u32>) -> PlayerBrief {
        PlayerBrief {
            login_epoch: 7,
            sequence,
            home: option.map(|enter_option| PlayerHomeBrief {
                enter_option,
                ..PlayerHomeBrief::default()
            }),
            ..brief(2)
        }
    }

    fn stored(brief: PlayerBrief) -> StoredBrief {
        StoredBrief {
            brief,
            show_avatars: Some(vec![vec![1]]),
        }
    }

    #[test]
    fn a_newer_brief_replaces_the_home_option_and_an_older_one_is_dropped() {
        let current = stored(homed(20, Some(2)));

        let stale = merge(&current, homed(10, Some(0)), None);
        let tied = merge(&current, homed(20, Some(1)), None);
        let newer = merge(&current, homed(30, Some(0)), None);

        assert_eq!(stale, None);
        assert_eq!(tied.map(|merged| merged.brief), Some(homed(20, Some(1))));
        let newer = newer.unwrap();
        assert_eq!(newer.brief, homed(30, Some(0)));
        assert_eq!(newer.show_avatars, Some(vec![vec![1]]));
    }

    #[test]
    fn a_brief_without_home_facts_keeps_the_stored_ones() {
        let current = stored(homed(20, Some(2)));

        let homeless = merge(&current, homed(30, None), Some(Vec::new()));
        let first = merge(&StoredBrief::default(), homed(30, None), None);

        let homeless = homeless.unwrap();
        assert_eq!(homeless.brief, homed(30, Some(2)));
        assert_eq!(homeless.show_avatars, Some(Vec::new()));
        assert_eq!(first.map(|merged| merged.brief), Some(homed(30, None)));
    }

    #[test]
    fn uids_group_once_each_under_their_partition() {
        let map = PartitionMap::new(NonZeroU16::new(2).unwrap());
        let uids = [Uid(5), Uid(2), Uid(3), Uid(5), Uid(4)];
        let grouped = by_partition(&uids, map);
        let expected = BTreeMap::from([
            (Partition(0), vec![Uid(2), Uid(4)]),
            (Partition(1), vec![Uid(3), Uid(5)]),
        ]);
        assert_eq!(grouped, expected);
    }
}
