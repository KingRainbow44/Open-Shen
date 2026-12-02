//! Official `BaseMpPlay`'s battle: jump, prepare, battle, settle and the reward it leaves.

use open_shen_ecs::prelude::*;
use open_shen_types::{DropId, ItemLimitType, Retcode, Uid};

use crate::mp_play::{self, MpPlayInvite};
use crate::play::{PlayRecord, PlayRecords};

/// Official `tryRevertMiddleState`: a battle whose gadget never started is dropped this late.
const UNSTARTED_BATTLE_GRACE_S: u32 = 30;

/// Official `BaseMpPlay::State`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MpPlayState {
    #[default]
    None,
    Jump,
    Prepare,
    Battle,
}

/// Official `BaseMpPlay`'s runtime half; never saved, as official `MpPlayBin` has no state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MpPlayBattle {
    pub state: MpPlayState,
    /// Unix seconds; 0 until a prepare.
    pub prepare_end_time: u32,
    pub battle_started: bool,
    /// The 5 s repeating player count, from the jump to the clear.
    pub count_timer: Option<TimerId>,
    /// The prepare countdown.
    pub start_timer: Option<TimerId>,
    pub reward_gadget: Option<Entity>,
}

/// What a clear leaves for the seam to cancel and destroy.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cleared {
    pub timers: Vec<TimerId>,
    pub reward_gadget: Option<Entity>,
}

/// Official `onPlayerCountTimer`'s branches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CountStep {
    Wait,
    Prepare,
    Interrupt,
    /// The players outside the battle area go back to the born point.
    PullBack,
}

/// Whether a prepare waits on its countdown or goes straight to the battle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrepareStep {
    Countdown,
    Battle,
}

impl PlayRecord {
    /// Official `BaseMpPlay::clear`; owed rewards and their world levels go with it.
    pub fn clear(&mut self) -> Cleared {
        let battle = std::mem::take(&mut self.battle);
        self.reward_remaining.clear();
        self.reward_world_levels.clear();

        let timers = [battle.count_timer, battle.start_timer];
        Cleared {
            timers: timers.into_iter().flatten().collect(),
            reward_gadget: battle.reward_gadget,
        }
    }

    /// Official `BaseMpPlay::jumpMpPlay`: whatever ran before is cleared.
    pub fn jump(&mut self) -> Cleared {
        let cleared = self.clear();
        self.battle.state = MpPlayState::Jump;
        cleared
    }

    /// Official `onPlayerCountTimer` once the players inside the battle area are counted.
    pub fn count_step(&self, inside: u32, min_players: u32, in_mp_mode: bool) -> CountStep {
        match self.battle.state {
            MpPlayState::Jump if inside >= min_players => CountStep::Prepare,
            MpPlayState::Prepare if !in_mp_mode => CountStep::Interrupt,
            MpPlayState::Prepare | MpPlayState::Battle => CountStep::PullBack,
            MpPlayState::None | MpPlayState::Jump => CountStep::Wait,
        }
    }

    /// Official `prepareMpPlay`; the prepare end stays set through the battle.
    pub fn prepare(&mut self, now_s: u32, prepare_secs: u32) -> PrepareStep {
        self.battle.state = MpPlayState::Prepare;
        self.battle.prepare_end_time = now_s.saturating_add(prepare_secs);
        if prepare_secs != 0 {
            return PrepareStep::Countdown;
        }

        self.battle();
        PrepareStep::Battle
    }

    /// Official `battleMpPlay`.
    pub fn battle(&mut self) {
        self.battle.state = MpPlayState::Battle;
    }

    /// Official `onBattleStop`: a win owes every listed player a reward at its world level.
    pub fn settle(&mut self, won: bool, world_levels: &[(Uid, u32)]) -> Cleared {
        let cleared = self.clear();
        if won {
            for &(uid, level) in world_levels {
                self.reward_remaining.push(uid);
                self.reward_world_levels.insert(uid, level);
            }
        }

        cleared
    }

    /// Official `tryRevertMiddleState`, the count timer handed back to cancel.
    pub fn revert_middle_state(&mut self, now_s: u32) -> Option<TimerId> {
        if self.battle.state == MpPlayState::Jump {
            self.battle.state = MpPlayState::None;
        }
        let battle = &self.battle;
        let deadline = battle
            .prepare_end_time
            .saturating_add(UNSTARTED_BATTLE_GRACE_S);
        let stuck = battle.state == MpPlayState::Battle
            && !battle.battle_started
            && battle.prepare_end_time != 0
            && now_s > deadline;
        if !stuck {
            return None;
        }

        let count_timer = self.battle.count_timer;
        self.battle = MpPlayBattle {
            start_timer: self.battle.start_timer,
            reward_gadget: self.battle.reward_gadget,
            ..MpPlayBattle::default()
        };
        count_timer
    }

    /// Official `checkTakeReward`; `drop` is the reward of the uid's world level.
    pub fn check_take_reward(
        &self,
        uid: Uid,
        drop: Option<DropId>,
        resin_short: bool,
    ) -> Result<(), Retcode> {
        if !self.reward_world_levels.contains_key(&uid) {
            return Err(Retcode::MP_PLAY_REWARD_NO_QUALIFICATION);
        }
        if !self.reward_remaining.contains(&uid) {
            return Err(Retcode::MP_PLAY_REWARD_HAS_TAKEN);
        }
        if drop.is_none_or(|drop| drop.0 == 0) {
            return Err(Retcode::MP_PLAY_NO_REWARD);
        }
        if resin_short {
            return Err(Retcode::RESIN_NOT_ENOUGH);
        }

        Ok(())
    }

    /// Official `takeReward`'s bookkeeping; false when nothing was owed.
    pub fn take_reward(&mut self, uid: Uid) -> bool {
        let Some(index) = self.reward_remaining.iter().position(|&owed| owed == uid) else {
            return false;
        };
        self.reward_remaining.remove(index);
        true
    }
}

/// Official `onMatchCancel`; only in the player's own world.
pub fn revert_middle_state(world: &mut World, player: Entity, play_id: u32) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };
    if world.resource::<WorldOwner>().uid != uid {
        return;
    }
    let now_s = world.resource::<WallClock>().now().as_secs();
    let now_s = u32::try_from(now_s).unwrap_or(u32::MAX);
    let Some(mut records) = world.get_mut::<PlayRecords>(player) else {
        return;
    };
    let Some(record) = records
        .mp_plays
        .get_mut(&play_id)
        .filter(|held| !held.closed)
    else {
        return;
    };

    if let Some(timer) = record.revert_middle_state(now_s) {
        cancel(world, timer);
    }
}

/// Official `clearByGm`: the records and the invite go, each play's timers and gadget handed back.
pub fn clear_by_gm(world: &mut World, player: Entity) -> Vec<Cleared> {
    let cleared = match world.get_mut::<PlayRecords>(player) {
        Some(mut records) => {
            let plays = std::mem::take(&mut records.mp_plays);
            plays
                .into_values()
                .map(|mut record| record.clear())
                .collect()
        }
        None => Vec::new(),
    };

    world.entity_mut(player).remove::<MpPlayInvite>();
    cleared
}

/// Official `forceMatchByGm`: an open play, then the invite flow without its checks.
pub fn force_match_by_gm(world: &mut World, player: Entity, play_id: u32) -> Retcode {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return Retcode::FAIL;
    };

    mp_play::start_invite(world, player, uid, play_id, false)
}

/// Official `MpPlayExcelConfigMgr::getDropLimitType`, by the record's play type code.
pub fn drop_limit_type(play_type: u32) -> ItemLimitType {
    match play_type {
        1 => ItemLimitType::MP_PLAY_CRUCIBLE_DROP,
        2 => ItemLimitType::ACTIVITY_ASTER_DROP,
        3 => ItemLimitType::ACTIVITY_DRAGON_SPINE_DROP,
        4 => ItemLimitType::WATER_SPIRIT_DROP,
        5 => ItemLimitType::WINTER_CAMP_DROP,
        _ => ItemLimitType::MP_PLAY_DROP,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::MatchReason;

    use super::*;
    use crate::match_state::{MatchState, MatchTarget, stop};
    use crate::testing::*;

    const NOW_S: u32 = 1_795_003_200;
    const LEVEL_0_DROP: DropId = DropId(209_000_600);

    fn timer(world: &mut World, owner: Entity) -> TimerId {
        let spec = TimerSpec {
            clock: Clock::Wall,
            delay: std::time::Duration::from_secs(5),
            repeat: Repeat::Once,
            owner,
            callback: |_, _| {},
            payload: 0,
        };
        schedule(world, spec).unwrap()
    }

    fn owed(record: &PlayRecord) -> (Vec<Uid>, Vec<(Uid, u32)>) {
        let levels = record.reward_world_levels.iter();
        let levels = levels.map(|(&uid, &level)| (uid, level)).collect();
        (record.reward_remaining.clone(), levels)
    }

    fn won_record() -> PlayRecord {
        let mut record = PlayRecord::default();
        record.settle(true, &[(HOST, 8), (GUEST, 0)]);
        record
    }

    #[test]
    fn a_clear_resets_the_battle_and_hands_back_its_timers_and_gadget() {
        let mut harness = Harness::alone();
        let count = timer(&mut harness.world, harness.host);
        let start = timer(&mut harness.world, harness.host);
        let gadget = harness.world.spawn_empty().id();
        let mut record = won_record();
        record.battle = MpPlayBattle {
            state: MpPlayState::Battle,
            prepare_end_time: NOW_S,
            battle_started: true,
            count_timer: Some(count),
            start_timer: Some(start),
            reward_gadget: Some(gadget),
        };

        let cleared = record.clear();

        assert_eq!(record.battle, MpPlayBattle::default());
        assert_eq!(owed(&record), (Vec::new(), Vec::new()));
        assert_eq!(cleared.timers, vec![count, start]);
        assert_eq!(cleared.reward_gadget, Some(gadget));
    }

    #[test]
    fn a_jump_clears_the_last_battle_and_its_rewards_then_waits_for_players() {
        let mut record = won_record();
        record.battle.state = MpPlayState::Battle;
        record.battle.prepare_end_time = NOW_S;

        record.jump();

        assert_eq!(record.battle.state, MpPlayState::Jump);
        assert_eq!(record.battle.prepare_end_time, 0);
        assert_eq!(owed(&record), (Vec::new(), Vec::new()));
    }

    #[test]
    fn a_jump_prepares_once_the_area_holds_the_minimum_players() {
        let mut record = PlayRecord::default();
        record.jump();

        assert_eq!(record.count_step(1, 2, true), CountStep::Wait);
        assert_eq!(record.count_step(2, 2, false), CountStep::Prepare);
        assert_eq!(record.count_step(3, 2, true), CountStep::Prepare);
    }

    #[test]
    fn a_prepare_out_of_multiplayer_is_interrupted_and_otherwise_pulls_players_back() {
        let mut record = PlayRecord::default();
        record.prepare(NOW_S, 20);

        assert_eq!(record.count_step(4, 2, false), CountStep::Interrupt);
        assert_eq!(record.count_step(0, 2, true), CountStep::PullBack);
    }

    #[test]
    fn a_battle_pulls_players_back_even_out_of_multiplayer_and_no_play_waits() {
        let mut record = PlayRecord::default();
        let idle = record.count_step(4, 2, true);
        record.battle();

        assert_eq!(idle, CountStep::Wait);
        assert_eq!(record.count_step(1, 2, false), CountStep::PullBack);
    }

    #[test]
    fn a_prepare_counts_down_to_its_end_and_a_zero_time_battles_at_once() {
        let mut timed = PlayRecord::default();
        let mut instant = PlayRecord::default();

        let timed_step = timed.prepare(NOW_S, 20);
        let instant_step = instant.prepare(NOW_S, 0);

        assert_eq!(timed_step, PrepareStep::Countdown);
        assert_eq!(timed.battle.state, MpPlayState::Prepare);
        assert_eq!(timed.battle.prepare_end_time, NOW_S + 20);
        assert_eq!(instant_step, PrepareStep::Battle);
        assert_eq!(instant.battle.state, MpPlayState::Battle);
        assert_eq!(instant.battle.prepare_end_time, NOW_S);
    }

    #[test]
    fn a_win_owes_each_player_a_reward_at_its_world_level_and_a_loss_owes_none() {
        let mut lost = PlayRecord::default();
        lost.battle.state = MpPlayState::Battle;

        let won = won_record();
        lost.settle(false, &[(HOST, 8)]);

        assert_eq!(owed(&won), (vec![HOST, GUEST], vec![(HOST, 8), (GUEST, 0)]));
        assert_eq!(owed(&lost), (Vec::new(), Vec::new()));
        assert_eq!(lost.battle.state, MpPlayState::None);
    }

    #[test]
    fn a_settle_clears_the_battle_and_the_rewards_of_the_last_one() {
        let mut record = won_record();
        record.battle.state = MpPlayState::Battle;

        record.settle(true, &[(GUEST, 3)]);

        assert_eq!(record.battle.state, MpPlayState::None);
        assert_eq!(owed(&record), (vec![GUEST], vec![(GUEST, 3)]));
    }

    #[test]
    fn a_reverted_jump_goes_back_to_none() {
        let mut record = PlayRecord::default();
        record.jump();

        let cancelled = record.revert_middle_state(NOW_S);

        assert_eq!(record.battle.state, MpPlayState::None);
        assert_eq!(cancelled, None);
    }

    #[test]
    fn an_unstarted_battle_reverts_only_past_thirty_seconds_after_its_prepare() {
        let mut harness = Harness::alone();
        let count = timer(&mut harness.world, harness.host);
        let mut record = PlayRecord::default();
        record.prepare(NOW_S, 20);
        record.battle();
        record.battle.count_timer = Some(count);
        let mut started = record.clone();
        started.battle.battle_started = true;

        let early = record.revert_middle_state(NOW_S + 50);
        let early_state = record.battle.state;
        let late = record.revert_middle_state(NOW_S + 51);
        let running = started.revert_middle_state(NOW_S + 100);

        assert_eq!((early, early_state), (None, MpPlayState::Battle));
        assert_eq!(late, Some(count));
        assert_eq!(record.battle, MpPlayBattle::default());
        assert_eq!((running, started.battle.state), (None, MpPlayState::Battle));
    }

    #[test]
    fn a_take_needs_a_qualified_owed_player_a_drop_and_the_resin() {
        let mut record = won_record();
        record.reward_world_levels.insert(OTHER, 1);

        let unqualified = record.check_take_reward(Uid(4), Some(LEVEL_0_DROP), false);
        let taken = record.check_take_reward(OTHER, Some(LEVEL_0_DROP), false);
        let no_drop = record.check_take_reward(GUEST, None, false);
        let short = record.check_take_reward(GUEST, Some(LEVEL_0_DROP), true);
        let fine = record.check_take_reward(GUEST, Some(LEVEL_0_DROP), false);

        assert_eq!(unqualified, Err(Retcode::MP_PLAY_REWARD_NO_QUALIFICATION));
        assert_eq!(taken, Err(Retcode::MP_PLAY_REWARD_HAS_TAKEN));
        assert_eq!(no_drop, Err(Retcode::MP_PLAY_NO_REWARD));
        assert_eq!(short, Err(Retcode::RESIN_NOT_ENOUGH));
        assert_eq!(fine, Ok(()));
    }

    #[test]
    fn a_take_drops_only_the_taker_from_the_owed_list_once() {
        let mut record = won_record();

        let first = record.take_reward(GUEST);
        let again = record.take_reward(GUEST);

        assert!(first);
        assert!(!again);
        assert_eq!(owed(&record), (vec![HOST], vec![(HOST, 8), (GUEST, 0)]));
    }

    #[test]
    fn each_play_type_takes_its_own_drop_limit_and_any_other_the_mp_play_one() {
        let limits = [0, 1, 2, 3, 4, 5, 6].map(drop_limit_type);

        assert_eq!(
            limits,
            [
                ItemLimitType::MP_PLAY_DROP,
                ItemLimitType::MP_PLAY_CRUCIBLE_DROP,
                ItemLimitType::ACTIVITY_ASTER_DROP,
                ItemLimitType::ACTIVITY_DRAGON_SPINE_DROP,
                ItemLimitType::WATER_SPIRIT_DROP,
                ItemLimitType::WINTER_CAMP_DROP,
                ItemLimitType::MP_PLAY_DROP,
            ]
        );
    }

    fn jumped_play() -> PlayRecord {
        let mut record = PlayRecord {
            play_type: 1,
            ..PlayRecord::default()
        };
        record.jump();
        record
    }

    #[test]
    fn a_match_cancel_reverts_the_owners_jump_but_not_a_guests() {
        let mut harness = Harness::host_with_guest();
        harness.set_mp_play(harness.host, MP_PLAY, jumped_play());
        harness.set_mp_play(harness.guest, MP_PLAY, jumped_play());

        revert_middle_state(&mut harness.world, harness.host, MP_PLAY);
        revert_middle_state(&mut harness.world, harness.guest, MP_PLAY);

        let state = |player| harness.mp_play(player, MP_PLAY).battle.state;
        assert_eq!(state(harness.host), MpPlayState::None);
        assert_eq!(state(harness.guest), MpPlayState::Jump);
    }

    #[test]
    fn a_stopped_mp_play_match_reverts_its_jump_but_a_finished_one_does_not() {
        let stopped = |reason| {
            let mut harness = Harness::alone();
            harness.set_mp_play(harness.host, MP_PLAY, jumped_play());
            harness.set_state(hosting_for(MatchTarget::MpPlay(MP_PLAY)));
            stop(&mut harness.world, harness.host, reason);
            harness.mp_play(harness.host, MP_PLAY).battle.state
        };

        assert_eq!(stopped(MatchReason::PLAYER_CANCEL), MpPlayState::None);
        assert_eq!(stopped(MatchReason::FINISH), MpPlayState::Jump);
    }

    #[test]
    fn the_gm_clear_drops_every_mp_play_and_the_invite_but_keeps_scene_plays() {
        let mut harness = Harness::alone();
        harness.set_mp_play(harness.host, MP_PLAY, jumped_play());
        let scene_play = PlayRecord::default();
        let mut records = harness.world.get_mut::<PlayRecords>(harness.host).unwrap();
        records.scene_plays.insert(2, scene_play);
        let invite = MpPlayInvite {
            play_id: MP_PLAY,
            agreed: vec![HOST],
            refused: Vec::new(),
            deadline: NOW,
            is_skip_match: false,
        };
        harness.world.entity_mut(harness.host).insert(invite);

        clear_by_gm(&mut harness.world, harness.host);

        let records = harness.world.get::<PlayRecords>(harness.host).unwrap();
        assert!(records.mp_plays.is_empty());
        assert_eq!(records.scene_plays.len(), 1);
        assert!(harness.world.get::<MpPlayInvite>(harness.host).is_none());
    }

    #[test]
    fn the_gm_clear_hands_back_each_plays_timers_and_reward_gadget() {
        let mut harness = Harness::alone();
        let count = timer(&mut harness.world, harness.host);
        let gadget = harness.world.spawn_empty().id();
        let mut record = jumped_play();
        record.battle.count_timer = Some(count);
        record.battle.reward_gadget = Some(gadget);
        harness.set_mp_play(harness.host, MP_PLAY, record);

        let cleared = clear_by_gm(&mut harness.world, harness.host);

        let expected = Cleared {
            timers: vec![count],
            reward_gadget: Some(gadget),
        };
        assert_eq!(cleared, [expected]);
    }

    #[test]
    fn the_gm_match_needs_an_open_play_then_starts_its_match_unchecked() {
        let mut harness = Harness::alone();
        let unopened = force_match_by_gm(&mut harness.world, harness.host, MP_PLAY);
        let closed = PlayRecord {
            closed: true,
            ..PlayRecord::default()
        };
        harness.set_mp_play(harness.host, MP_PLAY, closed);
        let closed_answer = force_match_by_gm(&mut harness.world, harness.host, MP_PLAY);
        harness.set_mp_play(harness.host, MP_PLAY, PlayRecord::default());

        let started = force_match_by_gm(&mut harness.world, harness.host, MP_PLAY);

        assert_eq!(unopened, Retcode::FAIL);
        assert_eq!(closed_answer, Retcode::FAIL);
        assert_eq!(started, Retcode::SUCC);
        let target = harness
            .world
            .get::<MatchState>(harness.host)
            .unwrap()
            .target();
        assert_eq!(target, Some(MatchTarget::MpPlay(MP_PLAY)));
    }
}
