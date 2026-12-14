//! The activity glue: the calendar fetch, and the quest's activity reads, exec and accepts.

#[cfg(feature = "world-play")]
pub(super) mod arena_challenge;
#[cfg(feature = "world-play")]
pub(super) mod aster;
#[cfg(feature = "world-play")]
pub(crate) mod bounce_conjuring;
#[cfg(feature = "world-play")]
pub(super) mod buoyant_combat;
#[cfg(feature = "world-play")]
pub(super) mod chess;
#[cfg(feature = "world-play")]
pub(super) mod coin_collect;
#[cfg(feature = "world-play")]
pub(super) mod crystal_link;
pub(super) mod drop;
pub(super) mod dungeon;
pub(super) mod echo_shell;
#[cfg(feature = "world-play")]
pub(super) mod effigy_v2;
#[cfg(feature = "world-play")]
pub(super) mod electrohercules;
#[cfg(feature = "world-play")]
pub(super) mod fleur_fair;
#[cfg(feature = "world-play")]
pub(super) mod fungus_fighter;
#[cfg(feature = "world-play")]
pub(crate) mod fungus_training;
#[cfg(feature = "feature-widget")]
pub(super) mod gacha_activity;
pub(super) mod graven_innocence;
#[cfg(feature = "world-play")]
pub(crate) mod hide_and_seek;
#[cfg(feature = "world-play")]
pub(super) mod instable_spray;
#[cfg(feature = "world-play")]
pub(super) mod irodori_chess;
#[cfg(feature = "world-play")]
pub(super) mod irodori_master;
pub(super) mod ley_line;
#[cfg(feature = "world-play")]
pub(super) mod luminance;
#[cfg(feature = "world-play")]
pub(super) mod mechanicus;
#[cfg(feature = "world-play")]
pub(super) mod mist_trial;
#[cfg(feature = "world-play")]
pub(super) mod ranked_match;
pub(super) mod rogue_diary;
pub(super) mod roguelike;
pub(super) mod trial_avatar;
#[cfg(feature = "world-play")]
pub(crate) mod vintage;
#[cfg(feature = "world-play")]
pub(crate) mod winter_camp;

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::activities::bartender::LockRoomScene;
use open_shen_feature_activity::activities::expedition::path::{
    SendExpeditionAssist, add_assist_record,
};
use open_shen_feature_activity::activities::graven_innocence as graven;
use open_shen_feature_activity::activities::summer_time::{
    self, SprintBoatMark, SprintBoatMarkKind,
};
use open_shen_feature_activity::activities::treasure_map::{self, TreasureReads};
use open_shen_feature_activity::activities::{treasure_hunt_v4, treasure_seelie};
use open_shen_feature_activity::avatar::assist::{FetchFriendBriefs, on_friend_briefs};
use open_shen_feature_activity::calendar::lifecycle::on_general_reward_taken;
use open_shen_feature_activity::index::ActivityIndex;
use open_shen_feature_activity::proto::ExpeditionAssistRecordBin;
use open_shen_feature_activity::quest::content::quest_content;
use open_shen_feature_activity::record::{Activities, ActivityRecord, CondState};
use open_shen_feature_activity::{
    AbilityGroupChange, ActivityCalendar, ActivityCondId, ActivityId, ActivityScheduleId,
    ActivitySettled, ActivityStarted, ActivityTriggerFailed, ActivityTriggerUpdated,
    ChangeActivityAbilityGroups, ExhibitionAccumulated, ExhibitionId, IrodoriFlowerThemeFinished,
    IrodoriPoetryFilled, IrodoriPoetryMinReached, progress::exhibition, set_cond_state,
};
use open_shen_feature_activity::{SendVintageDividend, receive_dividend};
use open_shen_player_core::scene_progress::relock_event_points;
use open_shen_player_quest::intent::{CondActive, SetActivityCondState};
use open_shen_player_quest::{IrodoriKind, QuestTrigger, WorldReads, trigger};
use open_shen_transport::catalogue::multi::OFFLINE_OP_ADD;
use open_shen_transport::proto::{
    AddOfflineOpReq, ExpeditionAssist, OfflineOp, VintageDividend, offline_op,
};
use open_shen_types::{GadgetId, GroupId, Retcode, Uid, UnixMillis, Vec3};
use open_shen_world_ability::{attach_avatar_ability_groups, detach_avatar_ability_groups};
use open_shen_world_gadget::chest::ChestOpened;
use open_shen_world_gadget::loot::reward::GeneralRewardTaken;
use open_shen_world_group::challenge::mark::{ChallengeMarked, EventMark};
use open_shen_world_group::challenge::{ChallengeFinished, ChallengeResult};
use open_shen_world_group::load::{ActivityGroupGate, block_group_script, forbidding_conds};
use open_shen_world_scene::world::room_lock::set_room_locked;
use tracing::{debug, warn};

use crate::multi::{calendar, calls};
use crate::save::offline::OfflineOpRejected;

pub(super) fn register(r: &mut Registrar) {
    if r.has(open_shen_world_gadget::PLUGIN.name) {
        r.on_event(general_reward_taken);
        r.on_event(chest_opened);
    }
    r.on_event(challenge_finished);
    r.on_event(challenge_marked);

    r.on_intent(send_expedition_assist);
    r.on_intent(send_vintage_dividend);
    r.on_intent(change_activity_ability_groups);
    r.on_intent(lock_room_scene);
    if !has_social(r) {
        r.on_intent(no_friend_briefs);
    }

    r.init_world(|world, _| world.insert_resource(TreasureReads { worktop_pos }));
    r.init_world(install_group_gate);
    r.on_player(PlayerPhase::Login, relock_event_points_on_login);

    // Gacha's or shop's glue already fetches the calendar, and one fetch feeds every kind.
    #[cfg(feature = "feature-gacha")]
    if r.has(open_shen_feature_gacha::PLUGIN.name) {
        return;
    }
    #[cfg(feature = "feature-shop")]
    if r.has(open_shen_feature_shop::PLUGIN.name) {
        return;
    }

    r.init_world(|world, _| calendar::refresh(world));
    // A sleeping world reused for a returning player missed every push since it slept.
    r.on_player(PlayerPhase::Spawned, |world, _| calendar::refresh(world));
}

/// Keeps a group out while an activity cond that forbids it is met, or its activity is shut.
fn install_group_gate(world: &mut World, init: &WorldInit) {
    let activities = init.data.activity().activities.iter();
    world.insert_resource(ActivityGroupGate {
        forbidding: forbidding_conds(init.data.activity().conds.iter()),
        cond_met: |world, player, cond| any_cond_in(world, player, cond, CondState::Met),
        activities: activities.map(|row| row.activity_id).collect(),
        activity_open,
    });
}

/// Relocks the event points an earlier `unlockmap` opened outside their event.
fn relock_event_points_on_login(world: &mut World, player: Entity) {
    let held = move |world: &World, cond| {
        let activities = world.resource::<ActivityIndex>().cond(ActivityCondId(cond));

        activities
            .iter()
            .any(|activity| activity_open(world, player, activity.0))
            || any_cond_in(world, player, cond, CondState::Met)
    };
    relock_event_points(world, player, held);
}

#[cfg(feature = "feature-social")]
fn has_social(r: &Registrar) -> bool {
    r.has(open_shen_feature_social::PLUGIN.name)
}

#[cfg(not(feature = "feature-social"))]
fn has_social(_: &Registrar) -> bool {
    false
}

/// A refused lock is only logged.
///
/// The bartender gets no reply.
fn lock_room_scene(world: &mut World, intent: LockRoomScene) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };
    if !set_room_locked(world, player, intent.scene_id, intent.locked) {
        debug!("{intent:?} refused");
    }
}

/// Without social no briefs come, so the waiting slab save or expedition start fails at once.
fn no_friend_briefs(world: &mut World, fetch: FetchFriendBriefs) {
    on_friend_briefs(world, fetch, Err(Retcode::FAIL));
}

/// Sent through the offline message service, so an offline friend gets it too.
fn send_expedition_assist(world: &mut World, intent: SendExpeditionAssist) {
    let SendExpeditionAssist { to, record } = intent;
    let from = Uid(record.target_uid);

    let assist = ExpeditionAssist {
        avatar_id: record.avatar_id,
        assist_time: record.assist_time,
        target_uid: record.target_uid,
        target_nick_name: record.target_nick_name,
        online_id: record.online_id,
        ..ExpeditionAssist::default()
    };

    let request = AddOfflineOpReq {
        uid: to.0,
        op: Some(OfflineOp {
            op: Some(offline_op::Op::ExpeditionAssist(assist)),
            ..OfflineOp::default()
        }),
        ..AddOfflineOpReq::default()
    };

    let calls = calls(world);
    let sender = calls.clone();
    calls.spawn_then(
        async move { sender.request_as(from, to, &OFFLINE_OP_ADD, &request).await },
        move |_, added| match added {
            Ok(rsp) if rsp.retcode == Retcode::SUCC.0 => {}
            Ok(rsp) => warn!(
                "expedition assist for {to} refused: retcode {}",
                rsp.retcode
            ),
            Err(error) => warn!("expedition assist for {to} not queued: {error}"),
        },
    );
}

/// Stores an expedition assist a friend sent as a record on the player.
pub(crate) fn on_expedition_assist(
    world: &mut World,
    player: Entity,
    op: &OfflineOp,
) -> Result<(), OfflineOpRejected> {
    let Some(offline_op::Op::ExpeditionAssist(assist)) = &op.op else {
        return Err(OfflineOpRejected("not an expedition assist".to_owned()));
    };

    let record = ExpeditionAssistRecordBin {
        avatar_id: assist.avatar_id,
        assist_time: assist.assist_time,
        target_uid: assist.target_uid,
        target_nick_name: assist.target_nick_name.clone(),
        online_id: assist.online_id.clone(),
        ..ExpeditionAssistRecordBin::default()
    };
    add_assist_record(world, player, record);

    Ok(())
}

/// Queued through the offline service, and only to a friend.
fn send_vintage_dividend(world: &mut World, intent: SendVintageDividend) {
    let SendVintageDividend { from, to, .. } = intent;
    let Some(request) = dividend_request(world, &intent) else {
        debug!("vintage dividend from {from} to {to} dropped: not a friend");
        return;
    };

    let calls = calls(world);
    let sender = calls.clone();
    calls.spawn_then(
        async move { sender.request_as(from, to, &OFFLINE_OP_ADD, &request).await },
        move |_, added| match added {
            Ok(rsp) if rsp.retcode == Retcode::SUCC.0 => {}
            Ok(rsp) => warn!("vintage dividend for {to} refused: retcode {}", rsp.retcode),
            Err(error) => warn!("vintage dividend for {to} not queued: {error}"),
        },
    );
}

/// The dividend's offline op, none for a `to` who is no friend of the settling player.
fn dividend_request(world: &World, intent: &SendVintageDividend) -> Option<AddOfflineOpReq> {
    let player = world.resource::<PlayerIndex>().get(intent.from)?;
    if !is_dividend_friend(world, player, intent.to) {
        return None;
    }

    let dividend = VintageDividend {
        uid: intent.from.0,
        schedule_id: intent.schedule_id,
        ..VintageDividend::default()
    };

    Some(AddOfflineOpReq {
        uid: intent.to.0,
        op: Some(OfflineOp {
            op: Some(offline_op::Op::VintageDividend(dividend)),
            ..OfflineOp::default()
        }),
        ..AddOfflineOpReq::default()
    })
}

/// The server contact counts as a friend for chat, never for a dividend.
#[cfg(feature = "feature-social")]
fn is_dividend_friend(world: &World, player: Entity, to: Uid) -> bool {
    use open_shen_feature_social::chat::contact::SERVER_CONTACT_UID;
    use open_shen_feature_social::friends::cache::is_friend;

    to != SERVER_CONTACT_UID && is_friend(world, player, to)
}

#[cfg(not(feature = "feature-social"))]
fn is_dividend_friend(_: &World, _: Entity, _: Uid) -> bool {
    false
}

/// Takes a vintage dividend a friend sent.
pub(crate) fn on_vintage_dividend(
    world: &mut World,
    player: Entity,
    op: &OfflineOp,
) -> Result<(), OfflineOpRejected> {
    let Some(offline_op::Op::VintageDividend(dividend)) = &op.op else {
        return Err(OfflineOpRejected("not a vintage dividend".to_owned()));
    };

    receive_dividend(world, player, Uid(dividend.uid), dividend.schedule_id);

    Ok(())
}

fn change_activity_ability_groups(world: &mut World, intent: ChangeActivityAbilityGroups) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };
    let groups = intent
        .groups
        .iter()
        .map(|(avatar, name)| (*avatar, name.as_str()));
    match intent.change {
        AbilityGroupChange::Attach => attach_avatar_ability_groups(world, player, groups),
        AbilityGroupChange::Detach => detach_avatar_ability_groups(world, player, groups),
    };
}

fn general_reward_taken(world: &mut World, event: &GeneralRewardTaken) {
    on_general_reward_taken(world, event.uid, event.group_id, event.gadget_id);
}

/// Only the world owner's activities see a chest open.
fn chest_opened(world: &mut World, event: &ChestOpened) {
    let owner = world.resource::<WorldOwner>().uid;
    if let Some(player) = world.resource::<PlayerIndex>().get(owner) {
        treasure_seelie::on_chest_opened(world, player, event.group_id, event.config_id);
        treasure_hunt_v4::on_chest_opened(world, player, event.group_id, event.config_id);
    }
}

/// Reaches each player of the challenge.
fn challenge_finished(world: &mut World, event: &ChallengeFinished) {
    let success = event.result == ChallengeResult::Success;
    let owner = world.resource::<WorldOwner>().uid;

    for uid in &event.uids {
        let Some(player) = world.resource::<PlayerIndex>().get(*uid) else {
            continue;
        };

        let (group, index) = (event.group_id, event.index.0);
        treasure_map::on_challenge_finished(world, player, group, index, success);

        // Graven Innocence camps count only in the player's own world.
        if *uid == owner {
            graven::on_challenge_finished(world, player, group, index, success);
        }
    }
}

/// Only sprint boat races listen.
///
/// The flight marks have no listener built.
fn challenge_marked(world: &mut World, event: &ChallengeMarked) {
    let kind = match event.mark {
        EventMark::SprintBoatTime => SprintBoatMarkKind::Time,
        EventMark::SprintBoatGatherPoint => SprintBoatMarkKind::GatherPoint,
        EventMark::FlightTime | EventMark::FlightGatherPoint => return,
    };

    let Some(player) = world.resource::<PlayerIndex>().get(event.owner) else {
        return;
    };

    let mark = SprintBoatMark {
        group_id: event.group_id,
        kind,
        value: event.value,
        limit: event.limit,
        success: event.success,
    };
    summer_time::sprint_boat_marked(world, player, &mark);
}

/// The first gadget config of that id, in config id order.
fn worktop_pos(world: &mut World, group: GroupId, gadget: GadgetId) -> Option<Vec3> {
    let script = block_group_script(world, group)?;

    let mut gadgets: Vec<_> = script.gadgets.iter().collect();
    gadgets.sort_by_key(|config| config.config_id);
    let worktop = gadgets
        .into_iter()
        .find(|config| config.gadget_id == gadget)?;

    Some(worktop.pos)
}

/// The quest crossing: activity reads, trigger counts, cond state exec, open and settle accepts.
pub(super) fn register_quest(r: &mut Registrar) {
    r.on_event(activity_started);
    r.on_event(activity_settled);
    r.on_event(activity_trigger_updated);
    r.on_event(activity_trigger_failed);
    r.on_event(irodori_flower_theme_finished);
    r.on_event(irodori_poetry_min_reached);
    r.on_event(irodori_poetry_filled);
    r.on_event(exhibition_accumulated);

    r.on_intent(set_activity_cond_state);

    r.init_world(|world, _| install_quest_reads(world));
}

/// Runs after `quest::register` installed `WorldReads`, whose leaf reads it fills in.
fn install_quest_reads(world: &mut World) {
    let mut reads = WorldReads::of(world);
    reads.activity_cond_met =
        |world, player, cond| any_cond_in(world, player, cond, CondState::Met);
    reads.activity_cond_expired =
        |world, player, cond| any_cond_in(world, player, cond, CondState::Expired);
    reads.activity_schedule_cond_met = schedule_cond_met;
    reads.activity_schedule_ended = schedule_ended;
    reads.activity_open = activity_open;
    reads.activity_quest_content =
        |world, player, activity, key| quest_content(world, player, ActivityId(activity), key);
    reads.exhibition_accumulable =
        |world, player, id| Some(exhibition::value(world, player, ExhibitionId(id)).accumulable);
    world.insert_resource(reads);
}

/// A record holds a cond state only while opening.
fn cond_in(
    record: &ActivityRecord,
    now: UnixMillis,
    cond: ActivityCondId,
    state: CondState,
) -> bool {
    record.is_opening(now) && record.conds.get(&cond) == Some(&state)
}

/// A record only ever holds its own activity's conds, so any record holding it will do.
fn any_cond_in(world: &World, player: Entity, cond: u32, state: CondState) -> bool {
    let Some(activities) = world.get::<Activities>(player) else {
        return false;
    };

    let now = world.resource::<WallClock>().now();
    let cond = ActivityCondId(cond);

    activities
        .iter()
        .any(|(_, record)| cond_in(record, now, cond, state))
}

/// The schedule's activity is opening on that very schedule, with the cond met.
fn schedule_cond_met(world: &World, player: Entity, schedule: u32, cond: u32) -> bool {
    let schedule = ActivityScheduleId(schedule);
    let calendar = world.resource::<ActivityCalendar>();
    let Some(entry) = calendar.schedule(schedule) else {
        return false;
    };

    let Some(record) = world
        .get::<Activities>(player)
        .and_then(|activities| activities.get(entry.activity_id))
    else {
        return false;
    };
    let now = world.resource::<WallClock>().now();

    record.schedule_id == schedule && cond_in(record, now, ActivityCondId(cond), CondState::Met)
}

/// The player's record of the activity is opening.
fn activity_open(world: &World, player: Entity, activity: u32) -> bool {
    let record = world
        .get::<Activities>(player)
        .and_then(|activities| activities.get(ActivityId(activity)));
    let now = world.resource::<WallClock>().now();

    record.is_some_and(|record| record.is_opening(now))
}

/// A schedule nobody entered has ended once a calendar arrived.
fn schedule_ended(world: &World, schedule: u32) -> bool {
    let now = world.resource::<WallClock>().now();
    let calendar = world.resource::<ActivityCalendar>();

    calendar.schedule_ended(ActivityScheduleId(schedule), now)
}

/// An open re-runs the `PERSONAL_LINE_UNLOCK` accepts, login's too.
fn activity_started(world: &mut World, event: &ActivityStarted) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    trigger(world, player, QuestTrigger::ActivityStarted);
}

/// A settle re-runs the `ACTIVITY_END` accepts.
fn activity_settled(world: &mut World, event: &ActivitySettled) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    trigger(world, player, QuestTrigger::ActivityEnded);
}

fn activity_trigger_updated(world: &mut World, event: &ActivityTriggerUpdated) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let updated =
        QuestTrigger::ActivityTriggerUpdate { activity_id: event.activity_id.0, key: event.key };
    trigger(world, player, updated);
}

fn activity_trigger_failed(world: &mut World, event: &ActivityTriggerFailed) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let failed = QuestTrigger::ActivityTriggerFailed { activity_id: event.activity_id.0 };
    trigger(world, player, failed);
}

fn irodori_flower_theme_finished(world: &mut World, event: &IrodoriFlowerThemeFinished) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let finished = QuestTrigger::Irodori {
        kind: IrodoriKind::FlowerCombination,
        theme_id: event.theme_id,
    };
    trigger(world, player, finished);
}

fn irodori_poetry_min_reached(world: &mut World, event: &IrodoriPoetryMinReached) {
    irodori_poetry(
        world,
        event.uid,
        IrodoriKind::PoetryMinProgress,
        event.theme_id,
    );
}

fn irodori_poetry_filled(world: &mut World, event: &IrodoriPoetryFilled) {
    irodori_poetry(world, event.uid, IrodoriKind::PoetryFilled, event.theme_id);
}

fn exhibition_accumulated(world: &mut World, event: &ExhibitionAccumulated) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let quest_trigger = QuestTrigger::ExhibitionAccumulated {
        exhibition_id: event.exhibition_id,
        accumulable: event.accumulable,
    };
    trigger(world, player, quest_trigger);
}

fn irodori_poetry(world: &mut World, uid: Uid, kind: IrodoriKind, theme_id: u32) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    trigger(world, player, QuestTrigger::Irodori { kind, theme_id });
}

/// An opening activity that lists the cond takes the state.
fn takes_cond_state(
    record: Option<&ActivityRecord>,
    listed: &[ActivityId],
    activity: ActivityId,
    now: UnixMillis,
) -> bool {
    listed.contains(&activity) && record.is_some_and(|record| record.is_opening(now))
}

fn set_activity_cond_state(world: &mut World, intent: SetActivityCondState) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };

    let (activity, cond) = (
        ActivityId(intent.activity_id),
        ActivityCondId(intent.cond_id),
    );
    let listed = world.resource::<ActivityIndex>().cond(cond);
    let record = world
        .get::<Activities>(player)
        .and_then(|activities| activities.get(activity));
    let now = world.resource::<WallClock>().now();
    if !takes_cond_state(record, listed, activity, now) {
        debug!("{intent:?} ignored: the activity is not opening or does not list the cond");
        return;
    }

    let state = match intent.state {
        CondActive::Active => open_shen_feature_activity::CondActive::Active,
        CondActive::Inactive => open_shen_feature_activity::CondActive::Inactive,
    };
    set_cond_state(world, player, cond, state);
}

#[cfg(test)]
mod tests {
    use open_shen_feature_activity::avatar::assist::AssistAsk;
    use open_shen_feature_activity::record::ActivityPhase;
    use open_shen_proto::game::ChannellerSlabSaveAssistInfoRsp;
    use open_shen_types::ClientSeq;

    use super::*;

    const DAY_MS: u64 = 86_400_000;
    /// 2026-11-18 12:00 UTC, inside a schedule that runs a day either side of it.
    const NOW: UnixMillis = UnixMillis(1_795_003_200_000);
    const BEGIN: UnixMillis = UnixMillis(NOW.0 - DAY_MS);
    const END: UnixMillis = UnixMillis(NOW.0 + DAY_MS);
    const SCHEDULE: ActivityScheduleId = ActivityScheduleId(2005001);
    const ACTIVITY: ActivityId = ActivityId(2005);
    const COND: ActivityCondId = ActivityCondId(2005005);

    fn record_with(cond: ActivityCondId, state: CondState) -> ActivityRecord {
        let mut record = ActivityRecord::new(SCHEDULE, BEGIN, END);
        record.conds.insert(cond, state);

        record
    }

    #[test]
    fn a_record_holds_a_cond_state_only_while_opening() {
        let met = record_with(COND, CondState::Met);
        let expired = record_with(COND, CondState::Expired);

        assert!(cond_in(&met, NOW, COND, CondState::Met));
        assert!(!cond_in(&met, NOW, COND, CondState::Expired));
        assert!(cond_in(&expired, NOW, COND, CondState::Expired));
        assert!(!cond_in(&met, NOW, ActivityCondId(2005006), CondState::Met));
        assert!(!cond_in(&met, END, COND, CondState::Met));
        assert!(!cond_in(
            &met,
            UnixMillis(BEGIN.0 - 1),
            COND,
            CondState::Met
        ));
    }

    #[test]
    fn a_settled_record_holds_no_cond_state_inside_its_window() {
        let mut met = record_with(COND, CondState::Met);
        met.phase = ActivityPhase::Settled;

        assert!(!cond_in(&met, NOW, COND, CondState::Met));
    }

    #[test]
    fn a_cond_state_exec_needs_an_opening_record_of_an_activity_listing_the_cond() {
        let record = ActivityRecord::new(SCHEDULE, BEGIN, END);
        let listed = [ACTIVITY];

        assert!(takes_cond_state(Some(&record), &listed, ACTIVITY, NOW));
        assert!(!takes_cond_state(Some(&record), &[], ACTIVITY, NOW));
        assert!(!takes_cond_state(
            Some(&record),
            &[ActivityId(2006)],
            ACTIVITY,
            NOW
        ));
        assert!(!takes_cond_state(None, &listed, ACTIVITY, NOW));
        assert!(!takes_cond_state(Some(&record), &listed, ACTIVITY, END));
    }

    #[test]
    fn a_dividend_to_anyone_but_a_friend_of_a_player_here_is_dropped() {
        let mut world = World::new();
        world.init_resource::<PlayerIndex>();
        world.spawn(PlayerUid(Uid(1)));
        let dividend = |from, to| SendVintageDividend {
            from: Uid(from),
            to: Uid(to),
            schedule_id: 2016001,
            max_length: 3,
        };

        assert_eq!(dividend_request(&world, &dividend(1, 2)), None);
        assert_eq!(dividend_request(&world, &dividend(1, 1)), None);
        assert_eq!(dividend_request(&world, &dividend(3, 2)), None);
        assert_eq!(dividend_request(&world, &dividend(1, 99)), None);
    }

    #[test]
    fn a_dividend_handler_refuses_any_other_op() {
        let mut world = World::new();
        let player = world.spawn_empty().id();
        let op = OfflineOp {
            op: Some(offline_op::Op::ExpeditionAssist(ExpeditionAssist::default())),
            ..OfflineOp::default()
        };

        assert!(on_vintage_dividend(&mut world, player, &op).is_err());
    }

    #[test]
    fn without_social_an_assist_fetch_fails_its_request_at_once() {
        let mut world = World::new();
        world.init_resource::<Outbox>();
        let ctx = HandlerCtx {
            uid: Uid(1),
            player: world.spawn_empty().id(),
            client_seq: ClientSeq(3),
            sent_ms: None,
        };

        let fetch = FetchFriendBriefs {
            ctx,
            uids: vec![Uid(2)],
            ask: AssistAsk::SlabSave(Vec::new()),
        };

        no_friend_briefs(&mut world, fetch);

        let sent = world.resource_mut::<Outbox>().take();
        let packets = sent.into_iter().map(|outbound| outbound.packet);
        let rsp: Vec<ChannellerSlabSaveAssistInfoRsp> = packets
            .filter_map(|packet| packet.try_into().ok())
            .collect();
        assert_eq!(rsp.len(), 1);
        assert_eq!(rsp[0].retcode, Retcode::FAIL.0);
    }
}
