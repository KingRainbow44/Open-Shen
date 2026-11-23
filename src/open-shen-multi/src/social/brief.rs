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
    use open_shen_common::proto::BriefStat;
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
