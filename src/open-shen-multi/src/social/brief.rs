use std::collections::BTreeMap;

use open_shen_common::proto::PlayerBrief;
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::PlayerBriefEntry;
use open_shen_types::Uid;

use super::record::SocialRecord;

pub(crate) const MAX_BRIEF_UIDS: usize = 100;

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
