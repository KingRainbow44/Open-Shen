//! Mp play and scene play records, opened and closed by world-play through the seam.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{ScenePlayInfo, ScenePlayInfoListNotify};
use open_shen_types::Uid;

use crate::match_state::{MatchState, MatchTarget, RemoveReason};
use crate::mp_play_battle::{Cleared, MpPlayBattle, MpPlayState};
use crate::request::CancelMatch;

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
    /// Official `uid_world_level_map_`: who qualified for the reward, at which world level.
    pub reward_world_levels: BTreeMap<Uid, u32>,
    /// An mp play's battle; never saved.
    pub battle: MpPlayBattle,
    /// Official `ScenePlaySourceInfo.param`: the schedule of the activity that activated it, or 0.
    pub source_schedule: u32,
}

/// Official `ScenePlayPhase`, saved in `PlayRecord::phase` in its declared order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayPhase {
    None,
    Activated,
    Open,
    Closed,
}

impl PlayPhase {
    pub const fn code(self) -> u32 {
        match self {
            Self::None => 0,
            Self::Activated => 1,
            Self::Open => 2,
            Self::Closed => 3,
        }
    }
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

/// Why official `openMpPlay` or `closeMpPlay` answers -1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MpPlayRefusal {
    /// The open mp play of the same type, which has to close first.
    TypeStillOpen(u32),
    NoSuchPlay,
}

/// Official `PlayerMpPlayComp::openMpPlay`: a closed play of the same type gives way to it.
pub fn open_mp_play(
    world: &mut World,
    player: Entity,
    play_id: u32,
    record: PlayRecord,
) -> Result<(), MpPlayRefusal> {
    let mut entity = world.entity_mut(player);
    let mut records = entity.entry::<PlayRecords>().or_default().into_mut();
    let same_type = records
        .mp_plays
        .iter()
        .find(|(_, held)| held.play_type == record.play_type)
        .map(|(&held_id, held)| (held_id, held.closed));
    if let Some((held_id, closed)) = same_type {
        if !closed {
            return Err(MpPlayRefusal::TypeStillOpen(held_id));
        }
        records.mp_plays.remove(&held_id);
    }

    records.mp_plays.insert(play_id, record);
    Ok(())
}

/// What a close leaves the seam: the entry's groups to unload, a prepare to interrupt, leftovers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClosedMpPlay {
    pub entry_id: u32,
    /// Official `close` interrupts a play still in its prepare.
    pub interrupted: bool,
    pub cleared: Cleared,
}

/// Official `closeMpPlay` and `BaseMpPlay::close`; `None` if closed already.
pub fn close_mp_play(
    world: &mut World,
    player: Entity,
    play_id: u32,
) -> Result<Option<ClosedMpPlay>, MpPlayRefusal> {
    let mut records = world
        .get_mut::<PlayRecords>(player)
        .ok_or(MpPlayRefusal::NoSuchPlay)?;
    let record = records
        .mp_plays
        .get_mut(&play_id)
        .ok_or(MpPlayRefusal::NoSuchPlay)?;
    if record.closed {
        return Ok(None);
    }
    record.closed = true;
    let interrupted = record.battle.state == MpPlayState::Prepare;
    let closed = ClosedMpPlay {
        entry_id: record.entry_id,
        interrupted,
        cleared: record.clear(),
    };

    let target = world.get::<MatchState>(player).and_then(MatchState::target);
    if target == Some(MatchTarget::MpPlay(play_id))
        && let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player)
    {
        let reason = RemoveReason::Cancelled;
        request(world, CancelMatch { uid, reason });
    }

    Ok(Some(closed))
}

/// Official `PlayerScenePlayComp::notifyAllData`, sent even when it lists nothing.
pub fn notify_scene_plays(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let notify = scene_play_list(world.get::<PlayRecords>(player));
    send(world, Recipient::Player(uid), notify);
}

/// Official lists activated and open plays, `is_open` only in the open phase.
fn scene_play_list(records: Option<&PlayRecords>) -> ScenePlayInfoListNotify {
    let listed = [PlayPhase::Activated.code(), PlayPhase::Open.code()];
    let live = records
        .into_iter()
        .flat_map(|records| &records.scene_plays)
        .filter(|(_, record)| !record.closed && listed.contains(&record.phase));
    let play_info_list = live
        .map(|(&play_id, record)| ScenePlayInfo {
            play_type: record.play_type,
            entry_id: record.entry_id,
            play_id,
            is_open: record.phase == PlayPhase::Open.code(),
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

    fn mp_play_of_type(play_type: u32) -> PlayRecord {
        PlayRecord {
            entry_id: 4,
            play_type,
            ..PlayRecord::default()
        }
    }

    fn mp_plays(harness: &Harness) -> BTreeMap<u32, PlayRecord> {
        let records = harness.world.get::<PlayRecords>(harness.host);
        records
            .map(|records| records.mp_plays.clone())
            .unwrap_or_default()
    }

    fn entry(closed: Option<ClosedMpPlay>) -> Option<u32> {
        closed.map(|closed| closed.entry_id)
    }

    #[test]
    fn closing_a_preparing_mp_play_interrupts_it_and_hands_back_its_gadget() {
        let mut harness = Harness::alone();
        let host = harness.host;
        let gadget = harness.world.spawn_empty().id();
        let mut preparing = mp_play_of_type(1);
        preparing.prepare(1_795_003_200, 20);
        preparing.battle.reward_gadget = Some(gadget);
        let mut jumped = mp_play_of_type(2);
        jumped.jump();
        open_mp_play(&mut harness.world, host, 1, preparing).unwrap();
        open_mp_play(&mut harness.world, host, 2, jumped).unwrap();

        let first = close_mp_play(&mut harness.world, host, 1).unwrap().unwrap();
        let second = close_mp_play(&mut harness.world, host, 2).unwrap().unwrap();

        assert!(first.interrupted);
        assert_eq!(first.cleared.reward_gadget, Some(gadget));
        assert!(!second.interrupted);
        assert_eq!(mp_plays(&harness)[&1].battle, MpPlayBattle::default());
    }

    #[test]
    fn an_mp_play_opens_unless_one_of_its_type_is_still_open() {
        let mut harness = Harness::alone();
        let host = harness.host;

        let opened = open_mp_play(&mut harness.world, host, 1, mp_play_of_type(1));
        let again = open_mp_play(&mut harness.world, host, 1, mp_play_of_type(1));
        let same_type = open_mp_play(&mut harness.world, host, 5, mp_play_of_type(1));
        let other_type = open_mp_play(&mut harness.world, host, 2, mp_play_of_type(2));

        assert_eq!(opened, Ok(()));
        assert_eq!(again, Err(MpPlayRefusal::TypeStillOpen(1)));
        assert_eq!(same_type, Err(MpPlayRefusal::TypeStillOpen(1)));
        assert_eq!(other_type, Ok(()));
        let plays = mp_plays(&harness);
        assert_eq!(plays.keys().copied().collect::<Vec<_>>(), [1, 2]);
        assert!(plays.values().all(|record| !record.closed));
    }

    #[test]
    fn a_closed_mp_play_of_the_type_gives_way_to_the_new_one() {
        let mut harness = Harness::alone();
        let host = harness.host;
        let owed = PlayRecord {
            closed: true,
            reward_remaining: vec![HOST],
            ..mp_play_of_type(1)
        };
        harness.world.entity_mut(host).insert(PlayRecords {
            mp_plays: BTreeMap::from([(1, owed)]),
            ..PlayRecords::default()
        });

        let opened = open_mp_play(&mut harness.world, host, 5, mp_play_of_type(1));

        assert_eq!(opened, Ok(()));
        assert_eq!(
            mp_plays(&harness),
            BTreeMap::from([(5, mp_play_of_type(1))])
        );
    }

    #[test]
    fn closing_an_mp_play_keeps_it_marked_and_cancels_only_its_own_match() {
        let mut harness = Harness::alone();
        let host = harness.host;
        open_mp_play(&mut harness.world, host, 1, mp_play_of_type(1)).unwrap();
        open_mp_play(&mut harness.world, host, 2, mp_play_of_type(2)).unwrap();
        harness.set_state(queued_for(MatchTarget::MpPlay(2)));

        let first = close_mp_play(&mut harness.world, host, 1).map(entry);
        harness.settle();
        assert_eq!(first, Ok(Some(4)));
        assert!(harness.captured().cancels.is_empty());

        let second = close_mp_play(&mut harness.world, host, 2).map(entry);
        harness.settle();
        assert_eq!(second, Ok(Some(4)));
        let cancels = harness.captured().cancels;
        assert_eq!(cancels.len(), 1);
        assert_eq!(cancels[0].reason, RemoveReason::Cancelled);
        assert!(mp_plays(&harness).values().all(|record| record.closed));
    }

    #[test]
    fn closing_an_mp_play_drops_the_rewards_it_still_owed() {
        let mut harness = Harness::alone();
        let host = harness.host;
        let owing = PlayRecord {
            reward_remaining: vec![HOST],
            ..mp_play_of_type(1)
        };
        open_mp_play(&mut harness.world, host, 1, owing).unwrap();

        close_mp_play(&mut harness.world, host, 1).unwrap();

        assert!(mp_plays(&harness)[&1].reward_remaining.is_empty());
    }

    #[test]
    fn closing_an_unknown_mp_play_is_refused_and_a_closed_one_changes_nothing() {
        let mut harness = Harness::alone();
        let host = harness.host;
        open_mp_play(&mut harness.world, host, 1, mp_play_of_type(1)).unwrap();
        close_mp_play(&mut harness.world, host, 1).unwrap();
        harness.set_state(queued_for(MatchTarget::MpPlay(1)));

        let unknown = close_mp_play(&mut harness.world, host, 9);
        let closed = close_mp_play(&mut harness.world, host, 1);
        harness.settle();

        assert_eq!(unknown, Err(MpPlayRefusal::NoSuchPlay));
        assert_eq!(closed, Ok(None));
        assert!(harness.captured().cancels.is_empty());
    }

    #[test]
    fn the_login_list_holds_the_activated_and_open_scene_plays_open_only_when_open() {
        let mut harness = Harness::alone();
        let in_phase = |phase: PlayPhase| PlayRecord {
            entry_id: 3,
            play_type: 1,
            phase: phase.code(),
            ..PlayRecord::default()
        };
        let closed = PlayRecord {
            closed: true,
            ..in_phase(PlayPhase::Open)
        };
        let scene_plays = BTreeMap::from([
            (7, in_phase(PlayPhase::Activated)),
            (9, in_phase(PlayPhase::Open)),
            (11, closed),
            (13, in_phase(PlayPhase::None)),
            (15, in_phase(PlayPhase::Closed)),
        ]);
        let records = PlayRecords {
            mp_plays: BTreeMap::from([(5, in_phase(PlayPhase::Open))]),
            scene_plays,
        };
        harness.world.entity_mut(harness.host).insert(records);

        notify_scene_plays(&mut harness.world, harness.host);

        let listed = |play_id, is_open| ScenePlayInfo {
            play_type: 1,
            entry_id: 3,
            play_id,
            is_open,
            ..ScenePlayInfo::default()
        };
        let sent = harness.sent_of::<ScenePlayInfoListNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].play_info_list, [listed(7, false), listed(9, true)]);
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
