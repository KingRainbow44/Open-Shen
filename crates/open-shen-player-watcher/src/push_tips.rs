//! Push tips: the tutorial tips a finished global watcher starts.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_proto::game::{
    ActionReasonType, GetPushTipsRewardReq, GetPushTipsRewardRsp, PushTipsAllDataNotify,
    PushTipsChangeNotify, PushTipsData, PushTipsReadFinishReq, PushTipsReadFinishRsp, Retcode,
};
use open_shen_resources::reward;
use open_shen_types::{ItemLimitType, RewardId};

use crate::api::is_announced;
use crate::event::PushTipsChanged;

/// Saved by code: never renumber.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PushTipsState {
    None = 0,
    Start = 1,
    Read = 2,
    Finish = 3,
}

impl PushTipsState {
    pub const fn code(self) -> u32 {
        self as u32
    }

    pub const fn from_code(code: u32) -> Option<Self> {
        Some(match code {
            0 => Self::None,
            1 => Self::Start,
            2 => Self::Read,
            3 => Self::Finish,
            _ => return None,
        })
    }
}

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct PushTips(pub(crate) BTreeMap<u32, PushTipsState>);

impl PushTips {
    pub fn state(&self, push_tips_id: u32) -> PushTipsState {
        self.0
            .get(&push_tips_id)
            .copied()
            .unwrap_or(PushTipsState::None)
    }
}

/// Official `internalAddPushTips` for each, then one `PushTipsChangeNotify` naming them all.
pub fn start(world: &mut World, player: Entity, tips: &[u32]) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let mut started = Vec::new();
    let mut entity = world.entity_mut(player);
    let mut held = entity.entry::<PushTips>().or_default().into_mut();
    for &tip in tips {
        if let Entry::Vacant(slot) = held.0.entry(tip) {
            slot.insert(PushTipsState::Start);
            started.push(tip);
        }
    }
    let states: Vec<PushTipsData> = tips
        .iter()
        .map(|&tip| tip_data(tip, held.state(tip)))
        .collect();

    for push_tips_id in started {
        let state = PushTipsState::Start;
        emit(
            world,
            PushTipsChanged {
                uid,
                push_tips_id,
                state,
            },
        );
    }
    if !states.is_empty() && is_announced(world, player) {
        let notify = PushTipsChangeNotify {
            push_tips_list: states,
            ..Default::default()
        };
        send(world, Recipient::Player(uid), notify);
    }
}

/// Official `onGetPushTipsRewardReq`: the response echoes the request's list whatever happens.
pub(crate) fn on_get_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetPushTipsRewardReq,
) -> GetPushTipsRewardRsp {
    let taken = take_reward(world, ctx.player, &req.push_tips_id_list);

    GetPushTipsRewardRsp {
        retcode: taken.err().unwrap_or(Retcode::SUCC).0,
        push_tips_id_list: req.push_tips_id_list,
        ..Default::default()
    }
}

/// Official `onPushTipsReadFinishReq`: the response echoes the tip and follows the change notify.
pub(crate) fn on_read_finish(
    world: &mut World,
    ctx: &HandlerCtx,
    req: PushTipsReadFinishReq,
) -> PushTipsReadFinishRsp {
    let read = read_finish(world, ctx.player, req.push_tips_id);

    PushTipsReadFinishRsp {
        retcode: read.err().unwrap_or(Retcode::SUCC).0,
        push_tips_id: req.push_tips_id,
        ..Default::default()
    }
}

/// Official `onPushTipsReadFinish`: a started tip becomes read and is notified.
pub fn read_finish(world: &mut World, player: Entity, tip: u32) -> Result<(), Retcode> {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return Err(Retcode::PUSH_TIPS_NOT_FOUND);
    };

    let mut entity = world.entity_mut(player);
    let mut held = entity.entry::<PushTips>().or_default().into_mut();
    match held.0.get_mut(&tip) {
        None => return Err(Retcode::PUSH_TIPS_NOT_FOUND),
        Some(PushTipsState::Finish) => return Err(Retcode::FAIL),
        Some(state) => *state = PushTipsState::Read,
    }

    let state = PushTipsState::Read;
    emit(
        world,
        PushTipsChanged {
            uid,
            push_tips_id: tip,
            state,
        },
    );
    if is_announced(world, player) {
        let notify = PushTipsChangeNotify {
            push_tips_list: vec![tip_data(tip, state)],
            ..Default::default()
        };
        send(world, Recipient::Player(uid), notify);
    }

    Ok(())
}

/// Official `takePushTipsReward`: all or nothing; a tip listed twice pays its reward twice.
pub fn take_reward(world: &mut World, player: Entity, tips: &[u32]) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let held = world.get::<PushTips>(player);
    let mut rewards = Vec::new();
    for &tip in tips {
        let Some(row) = data.watcher().push_tips.get(tip) else {
            return Err(Retcode::NOT_FOUND_CONFIG);
        };
        match held.and_then(|held| held.0.get(&tip)) {
            None => return Err(Retcode::PUSH_TIPS_NOT_FOUND),
            Some(PushTipsState::Finish) => return Err(Retcode::FAIL),
            Some(_) => {}
        }
        if row.reward_id != 0 {
            rewards.push(RewardId(row.reward_id));
        }
    }

    let mut lines_of = Vec::new();
    for reward_id in rewards {
        lines_of.push((
            reward_id,
            reward::items(&data, reward_id).map_err(|_| Retcode::FAIL)?,
        ));
    }
    let items: Vec<_> = lines_of
        .iter()
        .flat_map(|(_, lines)| lines.clone())
        .collect();
    let reason = ActionReason::limited(
        ActionReasonType::PUSH_TIPS_REWARD,
        ItemLimitType::PUSH_TIPS_REWARD,
    );
    item::check_grant(world, player, &items, reason)?;

    finish(world, player, tips);
    let mut kept = Vec::new();
    for (reward_id, lines) in lines_of {
        if item::check_and_record_reward(world, player, reward_id, reason.item_limit) {
            kept.extend(lines);
        }
    }
    item::grant(world, player, &kept, reason);

    if is_announced(world, player)
        && let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0)
    {
        let push_tips_list = tips
            .iter()
            .map(|&tip| tip_data(tip, PushTipsState::Finish))
            .collect();
        let notify = PushTipsChangeNotify {
            push_tips_list,
            ..Default::default()
        };
        send(world, Recipient::Player(uid), notify);
    }

    Ok(())
}

fn finish(world: &mut World, player: Entity, tips: &[u32]) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let mut entity = world.entity_mut(player);
    let mut held = entity.entry::<PushTips>().or_default().into_mut();
    for &tip in tips {
        held.0.insert(tip, PushTipsState::Finish);
    }

    for &push_tips_id in tips {
        let state = PushTipsState::Finish;
        emit(
            world,
            PushTipsChanged {
                uid,
                push_tips_id,
                state,
            },
        );
    }
}

pub(crate) fn all_data(world: &World, player: Entity) -> PushTipsAllDataNotify {
    let push_tips_list = world
        .get::<PushTips>(player)
        .map(|tips| {
            tips.0
                .iter()
                .map(|(&tip, &state)| tip_data(tip, state))
                .collect()
        })
        .unwrap_or_default();
    PushTipsAllDataNotify {
        push_tips_list,
        ..Default::default()
    }
}

fn tip_data(push_tips_id: u32, state: PushTipsState) -> PushTipsData {
    PushTipsData {
        push_tips_id,
        state: state.code(),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Harness, OTHER_ITEM, OTHER_REWARD_TIP, REWARD_TIP, TIP, of};

    fn take(harness: &mut Harness, push_tips_id_list: Vec<u32>) -> GetPushTipsRewardRsp {
        let req = GetPushTipsRewardReq {
            push_tips_id_list,
            ..Default::default()
        };
        let ctx = harness.ctx();
        let rsp = on_get_reward(&mut harness.world, &ctx, req);
        harness.settle();
        rsp
    }

    fn state(harness: &Harness, tip: u32) -> PushTipsState {
        harness
            .world
            .get::<PushTips>(harness.player)
            .map_or(PushTipsState::None, |tips| tips.state(tip))
    }

    fn read(harness: &mut Harness, tip: u32) -> Result<(), Retcode> {
        let read = read_finish(&mut harness.world, harness.player, tip);
        harness.settle();
        read
    }

    fn held(harness: &Harness) -> u32 {
        item::count(&harness.world, harness.player, OTHER_ITEM)
    }

    #[test]
    fn taking_a_reward_finishes_the_tips_and_grants_once() {
        let mut harness = Harness::new();
        harness.login();
        harness.set_tip(REWARD_TIP, PushTipsState::Start);
        harness.set_tip(OTHER_REWARD_TIP, PushTipsState::Read);
        harness.sent();

        let rsp = take(&mut harness, vec![REWARD_TIP, OTHER_REWARD_TIP]);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(rsp.push_tips_id_list, [REWARD_TIP, OTHER_REWARD_TIP]);
        assert_eq!(state(&harness, REWARD_TIP), PushTipsState::Finish);
        assert_eq!(state(&harness, OTHER_REWARD_TIP), PushTipsState::Finish);
        assert_eq!(held(&harness), 2);
        let changes: Vec<PushTipsChangeNotify> = of(&harness.sent());
        assert_eq!(changes.len(), 1);
        let finished =
            [REWARD_TIP, OTHER_REWARD_TIP].map(|tip| tip_data(tip, PushTipsState::Finish));
        assert_eq!(changes[0].push_tips_list, finished);

        let again = take(&mut harness, vec![REWARD_TIP]);

        assert_eq!(again.retcode, Retcode::FAIL.0);
        assert_eq!(again.push_tips_id_list, [REWARD_TIP]);
        assert_eq!(held(&harness), 2);
    }

    #[test]
    fn one_bad_tip_refuses_the_whole_batch() {
        let mut harness = Harness::new();
        harness.login();
        harness.set_tip(REWARD_TIP, PushTipsState::Start);
        harness.sent();

        let unknown = take(&mut harness, vec![REWARD_TIP, 999_999]);
        let not_started = take(&mut harness, vec![REWARD_TIP, OTHER_REWARD_TIP]);
        let never_started = take(&mut harness, vec![TIP]);

        assert_eq!(unknown.retcode, Retcode::NOT_FOUND_CONFIG.0);
        assert_eq!(not_started.retcode, Retcode::PUSH_TIPS_NOT_FOUND.0);
        assert_eq!(never_started.retcode, Retcode::PUSH_TIPS_NOT_FOUND.0);
        assert_eq!(state(&harness, REWARD_TIP), PushTipsState::Start);
        assert_eq!(held(&harness), 0);
        assert!(of::<PushTipsChangeNotify>(&harness.sent()).is_empty());
    }

    #[test]
    fn reading_a_started_tip_marks_it_read_and_notifies() {
        let mut harness = Harness::new();
        harness.login();
        harness.set_tip(REWARD_TIP, PushTipsState::Start);
        harness.sent();

        let read = read(&mut harness, REWARD_TIP);

        assert_eq!(read, Ok(()));
        assert_eq!(state(&harness, REWARD_TIP), PushTipsState::Read);
        assert_eq!(held(&harness), 0);
        let changes: Vec<PushTipsChangeNotify> = of(&harness.sent());
        assert_eq!(changes.len(), 1);
        let read_tip = [tip_data(REWARD_TIP, PushTipsState::Read)];
        assert_eq!(changes[0].push_tips_list, read_tip);
    }

    #[test]
    fn reading_an_unknown_or_finished_tip_fails_silently() {
        let mut harness = Harness::new();
        harness.login();
        harness.set_tip(REWARD_TIP, PushTipsState::Finish);
        harness.sent();

        let finished = read(&mut harness, REWARD_TIP);
        let unknown = read(&mut harness, TIP);

        assert_eq!(finished, Err(Retcode::FAIL));
        assert_eq!(unknown, Err(Retcode::PUSH_TIPS_NOT_FOUND));
        assert_eq!(state(&harness, REWARD_TIP), PushTipsState::Finish);
        assert_eq!(state(&harness, TIP), PushTipsState::None);
        assert!(of::<PushTipsChangeNotify>(&harness.sent()).is_empty());
    }

    #[test]
    fn the_read_reply_echoes_the_tip_with_the_read_result() {
        let mut harness = Harness::new();
        harness.login();
        harness.set_tip(REWARD_TIP, PushTipsState::Start);
        harness.sent();
        let read = |harness: &mut Harness, push_tips_id| {
            let req = PushTipsReadFinishReq {
                push_tips_id,
                ..Default::default()
            };
            let ctx = harness.ctx();
            on_read_finish(&mut harness.world, &ctx, req)
        };

        let started = read(&mut harness, REWARD_TIP);
        let unknown = read(&mut harness, TIP);

        assert_eq!(started.retcode, Retcode::SUCC.0);
        assert_eq!(started.push_tips_id, REWARD_TIP);
        assert_eq!(state(&harness, REWARD_TIP), PushTipsState::Read);
        assert_eq!(unknown.retcode, Retcode::PUSH_TIPS_NOT_FOUND.0);
        assert_eq!(unknown.push_tips_id, TIP);
    }

    #[test]
    fn a_state_code_round_trips() {
        for code in 0..4 {
            assert_eq!(PushTipsState::from_code(code).unwrap().code(), code);
        }
        assert_eq!(PushTipsState::from_code(4), None);
    }
}
