//! Mp play and scene play records, opened and closed by world-play through the seam.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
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
}
