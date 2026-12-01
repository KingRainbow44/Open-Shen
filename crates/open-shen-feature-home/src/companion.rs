//! Companions in the realm: finished talks and the reward events their suites trigger.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_proto::game::{
    ActionReasonType, HomeAvatarAllFinishRewardNotify, HomeAvatarRewardEventGetReq,
    HomeAvatarRewardEventGetRsp, HomeAvatarRewardEventInfo, HomeAvatarRewardEventNotify,
    HomeAvatarTalkFinishInfo, HomeAvatarTalkFinishInfoNotify, HomeAvatarTalkReq, HomeAvatarTalkRsp,
    ItemParam, Retcode,
};
use open_shen_resources::{HomeEventRow, HomeEventType, formula::reward};
use open_shen_types::{AvatarId, ItemCount, ItemLimitType};
use tracing::warn;

use crate::snapshot::HomeSnapshot;
use crate::{send_to, watchers};

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Companions {
    pub talks: BTreeMap<AvatarId, BTreeSet<u32>>,
    pub finished_events: BTreeMap<AvatarId, BTreeSet<u32>>,
    /// Official `reward_event_id_map_`, keyed by the event's `order` and served highest first.
    pub pending: BTreeMap<u32, RewardEvent>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RewardEvent {
    pub event_id: u32,
    pub random_position: u32,
    /// The guid of the placed suite the event shows on.
    pub guid: u32,
}

pub fn companions(world: &World, player: Entity) -> Companions {
    world.get::<Companions>(player).cloned().unwrap_or_default()
}

fn companions_mut(world: &mut World, player: Entity) -> Mut<'_, Companions> {
    crate::part_mut(world, player)
}

/// Official `recordHomeAvatarTalkIdFinish`; the talk id is not checked against the npc row.
pub fn talk(
    world: &mut World,
    player: Entity,
    avatar_id: AvatarId,
    talk_id: u32,
) -> Result<HomeAvatarTalkFinishInfo, Retcode> {
    if !HomeSnapshot::of(world, player)
        .deployed
        .contains(&avatar_id)
    {
        return Err(Retcode::HOME_AVATAR_NOT_SHOW);
    }
    let mut companions = companions_mut(world, player);
    let talks = companions.talks.entry(avatar_id).or_default();
    let new = talks.insert(talk_id);
    let info = talk_info(avatar_id, talks);
    if new {
        watchers::talk_finished(world, player, avatar_id);
    }
    Ok(info)
}

/// Official `isEventCanReward`; 7.2 rows carry no level or friendship condition.
fn can_reward(companions: &Companions, snapshot: &HomeSnapshot, row: &HomeEventRow) -> bool {
    let finished = companions.finished_events.get(&row.avatar_id);
    !finished.is_some_and(|finished| finished.contains(&row.event_id))
        && snapshot.deployed.contains(&row.avatar_id)
        && snapshot.shows_suite(row.suite_id)
}

/// Official `updateAllRewardEventIdMap` after a layout change; stale entries drop (agent).
pub(crate) fn refresh_rewards(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let events = &data.home().events;
    let snapshot = HomeSnapshot::of(world, player);
    let mut companions = companions(world, player);
    let before = companions.pending.clone();
    let view = companions.clone();
    companions.pending.retain(|_, event| {
        let row = events.get(event.event_id);
        let Some(row) = row.filter(|row| can_reward(&view, &snapshot, row)) else {
            return false;
        };
        // Official rebuilds the map, so a moved or replaced suite carries its new guid.
        event.guid = snapshot.suite_guid(row.suite_id).unwrap_or(0);
        true
    });
    let rows = events
        .iter()
        .filter(|row| row.event_type == HomeEventType::Reward);
    let mut rng = world.resource_mut::<WorldRng>();
    for row in rows {
        if !companions.pending.contains_key(&row.order) && can_reward(&companions, &snapshot, row) {
            let event = RewardEvent {
                event_id: row.event_id,
                random_position: rng.range(1..=100),
                guid: snapshot.suite_guid(row.suite_id).unwrap_or(0),
            };
            companions.pending.insert(row.order, event);
        }
    }
    if companions.pending == before {
        return;
    }
    world.entity_mut(player).insert(companions);
    notify_events(world, player, true);
}

/// Official `getEventReward`: only the head event pays, once.
pub fn take_reward(
    world: &mut World,
    player: Entity,
    event_id: u32,
) -> Result<Vec<ItemCount>, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let snapshot = HomeSnapshot::of(world, player);
    let companions = companions(world, player);
    let row = data.home().events.get(event_id);
    let Some(row) = row.filter(|row| can_reward(&companions, &snapshot, row)) else {
        return Err(Retcode::HOME_EVENT_COND_NOT_SATISFIED);
    };
    let Some((&order, head)) = companions.pending.iter().next_back() else {
        return Err(Retcode::FAIL);
    };
    if head.event_id != event_id {
        return Err(Retcode::FAIL);
    }
    let items = reward::items(&data, row.reward_id).map_err(|error| {
        warn!("home event {event_id} reward: {error}");
        Retcode::FAIL
    })?;
    let reason = ActionReason::limited(
        ActionReasonType::HOME_EVENT_REWARD,
        ItemLimitType::HOME_EVENT_REWARD,
    );
    item::check_grant(world, player, &items, reason)?;
    let mut companions = companions_mut(world, player);
    companions.pending.remove(&order);
    let finished = companions.finished_events.entry(row.avatar_id).or_default();
    finished.insert(event_id);
    if item::check_and_record_reward(world, player, row.reward_id, reason.item_limit) {
        item::grant(world, player, &items, reason);
    }
    watchers::reward_taken(world, player, row.avatar_id);
    notify_events(world, player, false);
    notify_finished(world, player);
    Ok(items)
}

fn event_info(row: &HomeEventRow, event: &RewardEvent) -> HomeAvatarRewardEventInfo {
    HomeAvatarRewardEventInfo {
        event_id: event.event_id,
        suite_id: row.suite_id,
        guid: event.guid,
        avatar_id: row.avatar_id.0,
        random_position: event.random_position,
        ..HomeAvatarRewardEventInfo::default()
    }
}

/// Official `notifyHomeAvatarEventData`: the head event, then the rest.
fn notify_events(world: &mut World, player: Entity, is_event_trigger: bool) {
    let data = world.resource::<GameData>().0.clone();
    let events = &data.home().events;
    let mut infos = companions(world, player)
        .pending
        .values()
        .rev()
        .filter_map(|event| Some(event_info(events.get(event.event_id)?, event)))
        .collect::<Vec<_>>()
        .into_iter();
    let notify = HomeAvatarRewardEventNotify {
        reward_event: infos.next(),
        pending_list: infos.collect(),
        is_event_trigger,
        ..HomeAvatarRewardEventNotify::default()
    };
    send_to(world, player, notify);
}

/// Official `notifyHomeAvatarEventData`, sent again once the owner's home scene is ready.
pub fn notify_event_data(world: &mut World, player: Entity) {
    notify_events(world, player, false);
}

fn notify_finished(world: &mut World, player: Entity) {
    let finished = companions(world, player).finished_events;
    let notify = HomeAvatarAllFinishRewardNotify {
        event_id_list: finished.into_values().flatten().collect(),
        ..HomeAvatarAllFinishRewardNotify::default()
    };
    send_to(world, player, notify);
}

fn talk_info(avatar_id: AvatarId, talks: &BTreeSet<u32>) -> HomeAvatarTalkFinishInfo {
    HomeAvatarTalkFinishInfo {
        avatar_id: avatar_id.0,
        finish_talk_id_list: talks.iter().copied().collect(),
        ..HomeAvatarTalkFinishInfo::default()
    }
}

/// Official `HomeAvatar::notifyAllData`.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let talks = companions(world, player).talks;
    let notify = HomeAvatarTalkFinishInfoNotify {
        avatar_talk_info_list: talks
            .iter()
            .map(|(&id, talks)| talk_info(id, talks))
            .collect(),
        ..HomeAvatarTalkFinishInfoNotify::default()
    };
    send_to(world, player, notify);
    notify_events(world, player, false);
    notify_finished(world, player);
}

pub(crate) fn on_talk(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomeAvatarTalkReq,
) -> HomeAvatarTalkRsp {
    match talk(world, ctx.player, AvatarId(req.avatar_id), req.talk_id) {
        Ok(info) => HomeAvatarTalkRsp {
            avatar_talk_info: Some(info),
            ..HomeAvatarTalkRsp::default()
        },
        Err(retcode) => HomeAvatarTalkRsp {
            retcode: retcode.0,
            ..HomeAvatarTalkRsp::default()
        },
    }
}

pub(crate) fn on_reward_get(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomeAvatarRewardEventGetReq,
) -> HomeAvatarRewardEventGetRsp {
    let mut rsp = HomeAvatarRewardEventGetRsp {
        event_id: req.event_id,
        ..HomeAvatarRewardEventGetRsp::default()
    };
    match take_reward(world, ctx.player, req.event_id) {
        Ok(items) => {
            rsp.item_list = items
                .iter()
                .map(|line| ItemParam {
                    item_id: line.item.0,
                    count: line.count,
                    ..ItemParam::default()
                })
                .collect();
        }
        Err(retcode) => rsp.retcode = retcode.0,
    }
    rsp
}

#[cfg(test)]
mod tests {
    use open_shen_types::SceneId;

    use super::*;
    use crate::snapshot::{self, ArrangementFacts};
    use crate::testing::*;
    use crate::unlock::HomeModuleId;

    fn arrange(harness: &mut Harness, deployed: Vec<AvatarId>, suites: Vec<u32>) {
        let facts = ArrangementFacts {
            module: HomeModuleId(FREE_MODULE),
            scene: SceneId(2001),
            deployed,
            suites: suites
                .into_iter()
                .map(|suite| (suite, SUITE_GUID))
                .collect(),
            ..ArrangementFacts::default()
        };
        snapshot::on_arrangement(&mut harness.world, harness.player, facts);
    }

    #[test]
    fn a_talk_of_an_undeployed_avatar_is_refused() {
        let mut harness = Harness::new();

        let away = talk(&mut harness.world, harness.player, COMPANION, 6900301);
        arrange(&mut harness, vec![COMPANION], vec![]);
        let home = talk(&mut harness.world, harness.player, COMPANION, 6900301).unwrap();

        assert_eq!(away, Err(Retcode::HOME_AVATAR_NOT_SHOW));
        assert_eq!(home.finish_talk_id_list, [6900301]);
    }

    #[test]
    fn a_reward_event_appears_when_its_suite_holds_the_avatar() {
        let mut harness = Harness::new();

        arrange(&mut harness, vec![COMPANION], vec![]);
        let without_suite = companions(&harness.world, harness.player).pending.len();
        harness.sent();
        arrange(&mut harness, vec![COMPANION], vec![SUITE]);

        assert_eq!(without_suite, 0);
        let pending = companions(&harness.world, harness.player).pending;
        assert_eq!(pending.keys().copied().collect::<Vec<_>>(), [1, 2]);
        let [notify] = harness
            .sent_of::<HomeAvatarRewardEventNotify>()
            .try_into()
            .unwrap();
        assert!(notify.is_event_trigger);
        let head = notify.reward_event.unwrap();
        assert_eq!((head.event_id, head.guid), (SECOND_EVENT, SUITE_GUID));
        assert_eq!(notify.pending_list[0].event_id, FIRST_EVENT);
    }

    #[test]
    fn a_reward_event_pays_once() {
        let mut harness = Harness::new();
        arrange(&mut harness, vec![COMPANION], vec![SUITE]);

        let paid = take_reward(&mut harness.world, harness.player, SECOND_EVENT);
        let again = take_reward(&mut harness.world, harness.player, SECOND_EVENT);

        assert_eq!(paid, Ok(vec![line(REWARD_ITEM, 5)]));
        assert_eq!(again, Err(Retcode::HOME_EVENT_COND_NOT_SATISFIED));
        assert_eq!(harness.count(REWARD_ITEM), 5);
    }

    #[test]
    fn only_the_head_event_pays() {
        let mut harness = Harness::new();
        arrange(&mut harness, vec![COMPANION], vec![SUITE]);

        let result = take_reward(&mut harness.world, harness.player, FIRST_EVENT);

        assert_eq!(result, Err(Retcode::FAIL));
    }

    #[test]
    fn a_pending_event_follows_its_suite_to_a_new_guid() {
        let mut harness = Harness::new();
        arrange(&mut harness, vec![COMPANION], vec![SUITE]);
        harness.sent();

        let moved = ArrangementFacts {
            module: HomeModuleId(FREE_MODULE),
            scene: SceneId(2001),
            deployed: vec![COMPANION],
            suites: vec![(SUITE, SUITE_GUID + 1)],
            ..ArrangementFacts::default()
        };
        snapshot::on_arrangement(&mut harness.world, harness.player, moved);

        let pending = companions(&harness.world, harness.player).pending;
        assert!(pending.values().all(|event| event.guid == SUITE_GUID + 1));
        let [notify] = harness
            .sent_of::<HomeAvatarRewardEventNotify>()
            .try_into()
            .unwrap();
        assert_eq!(notify.reward_event.unwrap().guid, SUITE_GUID + 1);
    }

    #[test]
    fn removing_the_suite_drops_its_pending_events() {
        let mut harness = Harness::new();
        arrange(&mut harness, vec![COMPANION], vec![SUITE]);

        arrange(&mut harness, vec![COMPANION], vec![]);

        assert!(
            companions(&harness.world, harness.player)
                .pending
                .is_empty()
        );
    }
}
