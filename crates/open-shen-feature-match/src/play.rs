//! Mp play and scene play records, opened and closed by world-play through the seam.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{ScenePlayInfo, ScenePlayInfoListNotify};
use open_shen_types::Uid;

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayRecords {
    /// Keyed by mp play id.
    pub mp_plays: BTreeMap<u32, PlayRecord>,
    /// Keyed by scene play id.
    pub scene_plays: BTreeMap<u32, PlayRecord>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayRecord {
    pub entry_id: u32,
    pub play_type: u32,
    pub closed: bool,
    pub phase: u32,
    pub reward_remaining: Vec<Uid>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayKind {
    MpPlay,
    ScenePlay,
}

impl PlayRecords {
    fn of_kind(&mut self, kind: PlayKind) -> &mut BTreeMap<u32, PlayRecord> {
        match kind {
            PlayKind::MpPlay => &mut self.mp_plays,
            PlayKind::ScenePlay => &mut self.scene_plays,
        }
    }
}

/// The seam's route of 051's `PlayOpened`; a reopened play starts over.
pub fn on_play_opened(
    world: &mut World,
    player: Entity,
    kind: PlayKind,
    id: u32,
    record: PlayRecord,
) {
    let mut entity = world.entity_mut(player);
    let mut records = entity.entry::<PlayRecords>().or_default().into_mut();
    records.of_kind(kind).insert(id, record);
}

/// The seam's route of 051's `PlayClosed`; the record stays for its remaining rewards.
pub fn on_play_closed(world: &mut World, player: Entity, kind: PlayKind, id: u32) {
    let Some(mut records) = world.get_mut::<PlayRecords>(player) else {
        return;
    };
    if let Some(record) = records.of_kind(kind).get_mut(&id) {
        record.closed = true;
    }
}

/// Official `PlayerScenePlayComp::notifyAllData`, sent even when it lists nothing.
pub(crate) fn notify_scene_plays(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let notify = scene_play_list(world.get::<PlayRecords>(player));
    send(world, Recipient::Player(uid), notify);
}

/// Official lists its activated and open plays; a record here is open until it closes.
fn scene_play_list(records: Option<&PlayRecords>) -> ScenePlayInfoListNotify {
    let open = records
        .into_iter()
        .flat_map(|records| &records.scene_plays)
        .filter(|(_, record)| !record.closed);
    let play_info_list = open
        .map(|(&play_id, record)| ScenePlayInfo {
            play_type: record.play_type,
            entry_id: record.entry_id,
            play_id,
            is_open: true,
            ..ScenePlayInfo::default()
        })
        .collect();
    ScenePlayInfoListNotify {
        play_info_list,
        ..ScenePlayInfoListNotify::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    #[test]
    fn a_closed_play_keeps_its_record_marked_closed() {
        let mut harness = Harness::alone();
        let record = PlayRecord {
            entry_id: 3,
            play_type: 1,
            ..PlayRecord::default()
        };

        on_play_opened(
            &mut harness.world,
            harness.host,
            PlayKind::ScenePlay,
            9,
            record,
        );
        on_play_closed(&mut harness.world, harness.host, PlayKind::ScenePlay, 9);

        let records = harness.world.get::<PlayRecords>(harness.host).unwrap();
        assert!(records.scene_plays[&9].closed);
        assert_eq!(records.scene_plays[&9].entry_id, 3);
        assert!(records.mp_plays.is_empty());
    }

    #[test]
    fn the_login_list_holds_each_scene_play_not_closed() {
        let mut harness = Harness::alone();
        let open = PlayRecord {
            entry_id: 3,
            play_type: 1,
            ..PlayRecord::default()
        };
        let closed = PlayRecord {
            closed: true,
            ..open.clone()
        };
        let records = PlayRecords {
            mp_plays: BTreeMap::from([(5, open.clone())]),
            scene_plays: BTreeMap::from([(9, open), (11, closed)]),
        };
        harness.world.entity_mut(harness.host).insert(records);

        notify_scene_plays(&mut harness.world, harness.host);

        let listed = ScenePlayInfo {
            play_type: 1,
            entry_id: 3,
            play_id: 9,
            is_open: true,
            ..ScenePlayInfo::default()
        };
        let sent = harness.sent_of::<ScenePlayInfoListNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].play_info_list, [listed]);
    }

    #[test]
    fn a_player_without_scene_plays_still_gets_an_empty_list() {
        let mut harness = Harness::alone();

        notify_scene_plays(&mut harness.world, harness.host);

        let sent = harness.sent_of::<ScenePlayInfoListNotify>();
        assert_eq!(sent.len(), 1);
        assert!(sent[0].play_info_list.is_empty());
    }
}
