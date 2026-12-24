//! The social glue: `SocialCall` against multi, the brief publish and the pushes' shapes.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use bevy_ecs::query::QueryState;
#[cfg(feature = "feature-achievement")]
use open_shen_common::FINISHED_ACHIEVEMENTS;
#[cfg(feature = "feature-home")]
use open_shen_common::proto::PlayerHomeBrief;
use open_shen_common::proto::{PlayerBrief, ShowAvatarBlobs};
#[cfg(feature = "feature-activity")]
use open_shen_common::{LEY_LINE_BEST_TIME_S, LEY_LINE_DIFFICULTY, LEY_LINE_SCHEDULE_ID};
#[cfg(feature = "feature-tower")]
use open_shen_common::{TOWER_FLOOR, TOWER_LEVEL, TOWER_STARS};
use open_shen_ecs::prelude::{
    Component, Entity, IntoScheduleConfigs, Phase, PlayerIndex, PlayerPhase, PlayerUid, Registrar,
    With, World,
};
#[cfg(feature = "feature-achievement")]
use open_shen_feature_achievement::{AchievementMoved, achievement::state::finished_count};
#[cfg(feature = "feature-activity")]
use open_shen_feature_activity::activities::ley_line::ley_line_profile;
#[cfg(feature = "feature-activity")]
use open_shen_feature_activity::avatar::assist::{
    FetchFriendBriefs, FriendBrief, ShownAvatar, on_friend_briefs,
};
#[cfg(feature = "feature-home")]
use open_shen_feature_home::FriendEnterHomeOptionChanged;
#[cfg(feature = "feature-home")]
use open_shen_feature_home::unlock::HomeUnlock;
use open_shen_feature_social::call::{
    self as social, BriefEntry, ChatBody, Deal, FriendRecord, RecentChat, SocialCall, SocialPush,
    SocialReply, SocialRequest,
};
use open_shen_feature_social::profile::showcase::{self, ShowcaseChanged};
use open_shen_feature_social::profile::{self, AddFigures, BriefHooks, stat};
#[cfg(feature = "feature-tower")]
use open_shen_feature_tower::tower_profile;
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_proto::game::ShowAvatarInfo;
use open_shen_protobuf::Message;
use open_shen_transport::catalogue::multi;
use open_shen_transport::proto::{
    AddBlacklistReq, AskFriendReq, DealFriendReq, DeleteFriendReq, GetFriendsReq, GetFriendsRsp,
    GetPlayerBriefsReq, GetShowAvatarsReq, PlayerBriefEntry, PullPrivateChatReq, PullRecentChatReq,
    ReadPrivateChatNotify, RecentChat as RecentChatBin, RemoveBlacklistReq, SendPrivateChatReq,
    SetFriendRemarkReq, UpdatePlayerBriefNotify, send_private_chat_req, social_push_notify,
};
use open_shen_types::{Retcode, Uid, UnixMillis};
use tracing::{debug, warn};

use super::{ServerCalls, calls, mp};
use crate::coop::judge::mp_mode_available;

/// Multi's cap on the uids of one `brief.get`.
const BRIEFS_PER_CALL: usize = 100;

/// Runtime only: the brief changed and goes out at the end of this react pass.
#[derive(Component)]
struct BriefChanged;

pub(crate) fn register(r: &mut Registrar) {
    r.on_intent(social_call);
    #[cfg(feature = "feature-activity")]
    if r.has(open_shen_feature_activity::PLUGIN.name) {
        r.on_intent(fetch_friend_briefs);
    }

    r.init_world(|world, _| {
        world.resource_mut::<BriefHooks>().0.extend(brief_hooks());
    });

    r.on_event::<ShowcaseChanged>(on_showcase_changed);
    #[cfg(feature = "feature-achievement")]
    r.on_event::<AchievementMoved>(on_achievement_moved);
    r.on_event::<PlayerEvent>(on_player_event);
    #[cfg(feature = "feature-home")]
    r.on_event::<FriendEnterHomeOptionChanged>(on_friend_option_changed);
    r.on_player(PlayerPhase::Login, publish_brief);
    r.on_player(PlayerPhase::Leaving, publish_brief);
    r.react(|schedule| {
        schedule.add_systems(publish_changed_briefs.in_set(Phase::Player));
    });
}

fn social_call(world: &mut World, call: SocialCall) {
    let SocialCall { uid, ctx, request } = call;
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return debug!("social call for {uid}, who left, dropped");
    };

    let calls = calls(world);
    let sender = calls.clone();
    let sent = request.clone();
    calls.spawn_then(
        async move { send(&sender, uid, &sent).await },
        move |cx, reply| {
            if cx.world.resource::<PlayerIndex>().get(uid) != Some(player) {
                return debug!("social reply for {uid}, who left, dropped");
            }
            social::on_social_reply(cx.world, player, ctx, request, reply);
        },
    );
}

/// An activity assist's briefs, and anyone not a friend is left out.
#[cfg(feature = "feature-activity")]
fn fetch_friend_briefs(world: &mut World, fetch: FetchFriendBriefs) {
    let (uid, player) = (fetch.ctx.uid, fetch.ctx.player);
    let calls = calls(world);
    let sender = calls.clone();
    let uids = fetch.uids.clone();
    calls.spawn_then(
        async move { briefs(&sender, uid, &uids).await },
        move |cx, reply| {
            if cx.world.resource::<PlayerIndex>().get(uid) != Some(player) {
                return debug!("friend briefs for {uid}, who left, dropped");
            }
            let found = reply.map(|reply| match reply {
                SocialReply::Briefs(entries) => {
                    entries.into_iter().filter_map(friend_brief).collect()
                }
                _ => Vec::new(),
            });
            on_friend_briefs(cx.world, fetch, found);
        },
    );
}

#[cfg(feature = "feature-activity")]
fn friend_brief(entry: BriefEntry) -> Option<FriendBrief> {
    if !entry.friend {
        return None;
    }

    let shown = entry.brief.show_avatars.iter().map(|avatar| ShownAvatar {
        avatar_id: avatar.avatar_id,
        level: avatar.level,
        costume_id: avatar.costume_id,
    });

    Some(FriendBrief {
        uid: Uid(entry.brief.uid),
        nickname: entry.brief.nickname,
        avatars: shown.collect(),
    })
}

/// The uid whose partition serves `request`: a pair's lower uid, a shown player, else the caller.
fn owner(uid: Uid, request: &SocialRequest) -> Uid {
    match request {
        SocialRequest::ShowAvatars { of } => *of,
        SocialRequest::Ask { to: other }
        | SocialRequest::Deal { from: other, .. }
        | SocialRequest::Delete { other }
        | SocialRequest::Block { other }
        | SocialRequest::SendChat { to: other, .. }
        | SocialRequest::PullChat { peer: other, .. }
        | SocialRequest::ReadChat { peer: other } => uid.min(*other),
        SocialRequest::FetchRecord { .. }
        | SocialRequest::Unblock { .. }
        | SocialRequest::Remark { .. }
        | SocialRequest::Briefs { .. }
        | SocialRequest::PullRecent => uid,
    }
}

async fn send(
    calls: &ServerCalls,
    uid: Uid,
    request: &SocialRequest,
) -> Result<SocialReply, Retcode> {
    let at = owner(uid, request);
    match request {
        SocialRequest::FetchRecord { .. } => {
            let request = GetFriendsReq { uid: uid.0, ..GetFriendsReq::default() };
            let listed = calls
                .request_as(uid, at, &multi::SOCIAL_FRIEND_LIST, &request)
                .await;
            let rsp = answered(listed, |rsp| rsp.retcode)?;
            Ok(SocialReply::Record(record(rsp)))
        }
        SocialRequest::Ask { to } => {
            let request = AskFriendReq { from: uid.0, to: to.0, ..AskFriendReq::default() };
            let asked = calls
                .request_as(uid, at, &multi::SOCIAL_FRIEND_ASK, &request)
                .await;
            done(answered(asked, |rsp| rsp.retcode))
        }
        SocialRequest::Deal { from, deal } => {
            let request = DealFriendReq {
                uid: uid.0,
                asker: from.0,
                accept: *deal == Deal::Accept,
                ..DealFriendReq::default()
            };
            let dealt = calls
                .request_as(uid, at, &multi::SOCIAL_FRIEND_DEAL, &request)
                .await;
            done(answered(dealt, |rsp| rsp.retcode))
        }
        SocialRequest::Delete { other } => {
            let request = DeleteFriendReq {
                uid: uid.0,
                other: other.0,
                ..DeleteFriendReq::default()
            };
            let deleted = calls
                .request_as(uid, at, &multi::SOCIAL_FRIEND_DELETE, &request)
                .await;
            done(answered(deleted, |rsp| rsp.retcode))
        }
        SocialRequest::Block { other } => {
            let request = AddBlacklistReq {
                uid: uid.0,
                other: other.0,
                ..AddBlacklistReq::default()
            };
            let blocked = calls
                .request_as(uid, at, &multi::SOCIAL_BLOCK_ADD, &request)
                .await;
            done(answered(blocked, |rsp| rsp.retcode))
        }
        SocialRequest::Unblock { other } => {
            let request = RemoveBlacklistReq {
                uid: uid.0,
                other: other.0,
                ..RemoveBlacklistReq::default()
            };
            let unblocked = calls
                .request_as(uid, at, &multi::SOCIAL_BLOCK_REMOVE, &request)
                .await;
            done(answered(unblocked, |rsp| rsp.retcode))
        }
        SocialRequest::Remark { other, remark } => {
            let request = SetFriendRemarkReq {
                uid: uid.0,
                other: other.0,
                remark: remark.clone(),
                ..SetFriendRemarkReq::default()
            };
            let remarked = calls
                .request_as(uid, at, &multi::SOCIAL_FRIEND_REMARK, &request)
                .await;
            done(answered(remarked, |rsp| rsp.retcode))
        }
        SocialRequest::Briefs { uids, .. } => briefs(calls, uid, uids).await,
        SocialRequest::SendChat { to, body } => {
            let request = SendPrivateChatReq {
                from: uid.0,
                to: to.0,
                body: Some(chat_body(body)),
                ..SendPrivateChatReq::default()
            };

            let sent = calls
                .request_as(uid, at, &multi::SOCIAL_CHAT_SEND, &request)
                .await;
            let rsp = answered(sent, |rsp| rsp.retcode)?;
            let at = UnixMillis(rsp.at_ms);
            Ok(SocialReply::ChatSent { seq: rsp.seq, at })
        }
        SocialRequest::PullChat { peer, count } => {
            let request = PullPrivateChatReq {
                uid: uid.0,
                peer: peer.0,
                count: *count,
                ..PullPrivateChatReq::default()
            };

            let pulled = calls
                .request_as(uid, at, &multi::SOCIAL_CHAT_PULL, &request)
                .await;
            let rsp = answered(pulled, |rsp| rsp.retcode)?;
            Ok(SocialReply::Chat(rsp.messages))
        }
        SocialRequest::PullRecent => {
            let request = PullRecentChatReq { uid: uid.0, ..PullRecentChatReq::default() };
            let recent = calls
                .request_as(uid, at, &multi::SOCIAL_CHAT_RECENT, &request)
                .await;
            let rsp = answered(recent, |rsp| rsp.retcode)?;
            Ok(SocialReply::Recent(recent_chats(rsp.chats)))
        }
        SocialRequest::ReadChat { peer } => {
            let notify = ReadPrivateChatNotify {
                uid: uid.0,
                peer: peer.0,
                ..ReadPrivateChatNotify::default()
            };

            let read = calls
                .publish(uid, at, &multi::SOCIAL_CHAT_READ, &notify)
                .await;
            reached(read)?;
            Ok(SocialReply::Done)
        }
        SocialRequest::ShowAvatars { of } => {
            let request = GetShowAvatarsReq { uid: of.0, ..GetShowAvatarsReq::default() };
            let shown = calls
                .request_as(uid, at, &multi::SOCIAL_BRIEF_AVATARS, &request)
                .await;
            let rsp = answered(shown, |rsp| rsp.retcode)?;
            let shown = decode_show_avatars(&rsp.show_avatars)?;
            Ok(SocialReply::ShowAvatars(shown))
        }
    }
}

/// Each blob is a `ShowAvatarInfo` this game's glue encoded, and one that won't decode is `FAIL`.
fn decode_show_avatars(blobs: &[Vec<u8>]) -> Result<Vec<ShowAvatarInfo>, Retcode> {
    let mut shown = Vec::with_capacity(blobs.len());
    for blob in blobs {
        match ShowAvatarInfo::decode(&blob[..]) {
            Ok(info) => shown.push(info),
            Err(error) => {
                warn!("published show avatar does not decode: {error}");
                return Err(Retcode::FAIL);
            }
        }
    }

    Ok(shown)
}

async fn briefs(calls: &ServerCalls, viewer: Uid, uids: &[Uid]) -> Result<SocialReply, Retcode> {
    let mut entries = Vec::with_capacity(uids.len());
    for chunk in uids.chunks(BRIEFS_PER_CALL) {
        let request = GetPlayerBriefsReq {
            viewer: viewer.0,
            uids: chunk.iter().map(|uid| uid.0).collect(),
            ..GetPlayerBriefsReq::default()
        };

        let found = calls
            .request(viewer, &multi::SOCIAL_BRIEF_GET, &request)
            .await;
        let rsp = answered(found, |rsp| rsp.retcode)?;
        entries.extend(rsp.entries.into_iter().filter_map(brief_entry));
    }

    Ok(SocialReply::Briefs(entries))
}

/// A broker failure is `SVR_ERROR` to the client, and multi's own retcode goes through as is.
fn answered<R>(reply: Result<R, String>, retcode: impl FnOnce(&R) -> i32) -> Result<R, Retcode> {
    let rsp = reached(reply)?;
    match Retcode(retcode(&rsp)) {
        Retcode::SUCC => Ok(rsp),
        refused => Err(refused),
    }
}

fn done<R>(answered: Result<R, Retcode>) -> Result<SocialReply, Retcode> {
    answered.map(|_| SocialReply::Done)
}

/// The friend list polls every few seconds, so a multi that is down would storm the log.
const WARN_EVERY: Duration = Duration::from_secs(60);

static FAILURES: Mutex<FailureLog> = Mutex::new(FailureLog { warned_at: None, held: 0 });

#[derive(Debug, Default)]
struct FailureLog {
    warned_at: Option<Instant>,
    held: u32,
}

impl FailureLog {
    /// `Some(failures held back since the last warning)` when this one should be logged.
    fn note(&mut self, now: Instant) -> Option<u32> {
        let quiet = self
            .warned_at
            .is_some_and(|at| now.duration_since(at) < WARN_EVERY);
        if quiet {
            self.held += 1;
            return None;
        }

        self.warned_at = Some(now);

        Some(std::mem::take(&mut self.held))
    }
}

fn reached<R>(reply: Result<R, String>) -> Result<R, Retcode> {
    reply.map_err(failed)
}

fn failed(error: String) -> Retcode {
    let held = FAILURES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .note(Instant::now());
    if let Some(held) = held {
        warn!("social call failed ({held} more since the last warning): {error}");
    }

    Retcode::SVR_ERROR
}

fn record(rsp: GetFriendsRsp) -> FriendRecord {
    FriendRecord {
        friends: rsp.friends.iter().map(|friend| Uid(friend.uid)).collect(),
        asks: rsp.asks.iter().map(|ask| Uid(ask.uid)).collect(),
        blacklist: rsp.blacklist.into_iter().map(Uid).collect(),
    }
}

fn brief_entry(entry: PlayerBriefEntry) -> Option<BriefEntry> {
    Some(BriefEntry {
        brief: entry.brief?,
        online: entry.online,
        friend: entry.friend,
        blocked: entry.blocked,
        remark: entry.remark,
    })
}

fn recent_chats(chats: Vec<RecentChatBin>) -> Vec<RecentChat> {
    let recent = |chat: RecentChatBin| {
        Some(RecentChat {
            peer: Uid(chat.peer),
            last: chat.last?,
            unread: chat.unread,
        })
    };
    chats.into_iter().filter_map(recent).collect()
}

fn chat_body(body: &ChatBody) -> send_private_chat_req::Body {
    match body {
        ChatBody::Text(text) => send_private_chat_req::Body::Text(text.clone()),
        ChatBody::Icon(icon) => send_private_chat_req::Body::Icon(*icon),
    }
}

/// `None` for an empty push or a chat push without its line.
pub(crate) fn social_push(push: social_push_notify::Push) -> Option<SocialPush> {
    let push = match push {
        social_push_notify::Push::Asked(asked) => {
            SocialPush::Asked { from: Uid(asked.from), brief: asked.brief }
        }
        social_push_notify::Push::Added(added) => {
            SocialPush::Added { uid: Uid(added.uid), brief: added.brief }
        }
        social_push_notify::Push::Removed(removed) => SocialPush::Removed { uid: Uid(removed.uid) },
        social_push_notify::Push::Chat(chat) => SocialPush::Chat(chat.message?),
    };

    Some(push)
}

fn on_showcase_changed(world: &mut World, changed: &ShowcaseChanged) {
    if let Some(player) = world.resource::<PlayerIndex>().get(changed.uid) {
        mark_changed(world, player);
    }
}

#[cfg(feature = "feature-achievement")]
fn on_achievement_moved(world: &mut World, moved: &AchievementMoved) {
    if let Some(player) = world.resource::<PlayerIndex>().get(moved.uid) {
        mark_changed(world, player);
    }
}

fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let republish = matches!(
        event.kind,
        PlayerEventKind::ProfileChanged { .. }
            | PlayerEventKind::LevelUp { .. }
            | PlayerEventKind::WorldLevelChanged { .. }
            | PlayerEventKind::AvatarLevelUp { .. }
            | PlayerEventKind::TalentUnlocked { .. }
            | PlayerEventKind::ElementChanged { .. }
            | PlayerEventKind::FetterLevelUp { .. }
            | PlayerEventKind::CostumeChanged { .. }
            | PlayerEventKind::DungeonFinished { .. }
            | PlayerEventKind::PropChanged {
                prop: PlayerProp::MpSettingType | PlayerProp::IsMpModeAvailable,
                ..
            }
    );
    if republish {
        mark_changed(world, event.player);
    }
}

/// Republishes the brief that offline visits read.
#[cfg(feature = "feature-home")]
fn on_friend_option_changed(world: &mut World, changed: &FriendEnterHomeOptionChanged) {
    if let Some(player) = world.resource::<PlayerIndex>().get(changed.owner) {
        mark_changed(world, player);
    }
}

pub(crate) fn mark_changed(world: &mut World, player: Entity) {
    if let Ok(mut player) = world.get_entity_mut(player) {
        player.insert(BriefChanged);
    }
}

/// Once per react pass, so a level-up and its new world level go out in one brief.
fn publish_changed_briefs(world: &mut World, changed: &mut QueryState<Entity, With<BriefChanged>>) {
    let players: Vec<Entity> = changed.iter(world).collect();
    for player in players {
        publish_brief(world, player);
    }
}

/// A world without `ServerCalls` is a test world with no broker, so it publishes nothing.
fn publish_brief(world: &mut World, player: Entity) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };

    world.entity_mut(player).remove::<BriefChanged>();
    let Some(calls) = world.get_resource::<ServerCalls>().cloned() else {
        return;
    };

    let mut brief = brief_of(world, player);
    stamp(world, player, &mut brief);

    let show_avatars = ShowAvatarBlobs {
        avatars: showcase::show_avatar_info_list(world, player)
            .iter()
            .map(Message::encode_to_vec)
            .collect(),
        ..ShowAvatarBlobs::default()
    };

    let notify = UpdatePlayerBriefNotify {
        uid: uid.0,
        brief: Some(brief),
        show_avatars: Some(show_avatars),
        ..UpdatePlayerBriefNotify::default()
    };

    let sender = calls.clone();
    let publish = async move {
        let topic = &multi::SOCIAL_BRIEF_UPDATE;
        sender.publish(uid, uid, topic, &notify).await
    };

    calls.spawn_then(publish, move |_, sent| {
        let sent = sent.map_err(|error| format!("brief of {uid} not published: {error}"));
        let _ = reached(sent);
    });
}

/// Fills the mp brief, reading the mode availability at publish time.
fn brief_of(world: &World, player: Entity) -> PlayerBrief {
    PlayerBrief {
        mp_available: mp_mode_available(world, player).is_ok(),
        ..profile::brief(world, player)
    }
}

/// The figures of the features built in.
fn brief_hooks() -> Vec<AddFigures> {
    vec![
        #[cfg(feature = "feature-achievement")]
        add_achievement_stat,
        #[cfg(feature = "feature-tower")]
        add_tower_stats,
        #[cfg(feature = "feature-activity")]
        add_ley_line_stats,
        #[cfg(feature = "feature-home")]
        add_home_brief,
    ]
}

#[cfg(feature = "feature-achievement")]
fn add_achievement_stat(world: &World, player: Entity, brief: &mut PlayerBrief) {
    let finished = finished_count(world, player);
    brief.stats.push(stat(FINISHED_ACHIEVEMENTS, finished));
}

#[cfg(feature = "feature-tower")]
fn add_tower_stats(world: &World, player: Entity, brief: &mut PlayerBrief) {
    let tower = tower_profile(world, player);
    brief.stats.extend([
        stat(TOWER_FLOOR, tower.floor_index),
        stat(TOWER_LEVEL, tower.level_index),
        stat(TOWER_STARS, tower.stars),
    ]);
}

/// The Stygian Onslaught record a friend's `SocialDetail` carries at 37 to 39.
#[cfg(feature = "feature-activity")]
fn add_ley_line_stats(world: &World, player: Entity, brief: &mut PlayerBrief) {
    let Some(record) = ley_line_profile(world, player) else {
        return;
    };
    brief.stats.extend([
        stat(LEY_LINE_DIFFICULTY, record.difficulty),
        stat(LEY_LINE_BEST_TIME_S, record.best_time_s),
        stat(LEY_LINE_SCHEDULE_ID, record.schedule_id),
    ]);
}

/// Fills the home brief, as far as an offline owner's visit reads it.
#[cfg(feature = "feature-home")]
fn add_home_brief(world: &World, player: Entity, brief: &mut PlayerBrief) {
    let unlock = world.get::<HomeUnlock>(player);
    let option = unlock
        .map(|unlock| unlock.friend_option)
        .unwrap_or_default();

    brief.home = Some(PlayerHomeBrief {
        enter_option: option.0 as u32,
        ..PlayerHomeBrief::default()
    });
}

/// Multi keeps the brief latest in login epoch, then count, whatever the clock says.
fn stamp(world: &mut World, player: Entity, brief: &mut PlayerBrief) {
    let version = mp::next_version(world, player);
    brief.login_epoch = version.login_epoch;
    brief.sequence = version.sequence;
}

#[cfg(test)]
mod tests {
    use open_shen_common::proto::ChatMessageBin;
    use open_shen_transport::proto::{ChatReceived, FriendAdded};
    use open_shen_world_scene::enter::ScenePresence;
    use open_shen_world_scene::kind::SceneKind;

    use super::*;
    use crate::coop::testing::{self, GUEST, HOST};
    use crate::login::LoginEpoch;

    const LOW: Uid = Uid(100_000_001);
    const HIGH: Uid = Uid(100_000_002);

    #[test]
    fn failures_warn_once_a_window_with_the_count_held_back() {
        let mut log = FailureLog::default();
        let start = Instant::now();
        let second = Duration::from_secs(1);

        assert_eq!(log.note(start), Some(0));
        assert_eq!(log.note(start + second), None);
        assert_eq!(log.note(start + WARN_EVERY - second), None);
        assert_eq!(log.note(start + WARN_EVERY), Some(2));
        assert_eq!(log.note(start + WARN_EVERY + second), None);
        assert_eq!(log.note(start + 5 * WARN_EVERY), Some(1));
    }

    #[test]
    fn a_login_brief_before_any_scene_and_a_hosts_with_guests_are_available() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        world.entity_mut(host).remove::<ScenePresence>();
        assert!(brief_of(&world, host).mp_available);
        assert_eq!(brief_of(&world, host).uid, HOST.0);

        testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        assert!(brief_of(&world, host).mp_available);
    }

    #[test]
    fn a_flip_of_the_stored_availability_marks_the_brief_changed() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let flip = |prop| PlayerEvent {
            uid: HOST,
            player: host,
            kind: PlayerEventKind::PropChanged { prop, old: 1, new: 0 },
        };

        on_player_event(&mut world, &flip(PlayerProp::IsFlyable));
        assert!(world.get::<BriefChanged>(host).is_none());

        on_player_event(&mut world, &flip(PlayerProp::IsMpModeAvailable));
        assert!(world.get::<BriefChanged>(host).is_some());
    }

    #[cfg(feature = "feature-home")]
    #[test]
    fn the_brief_carries_the_friend_option_and_a_change_republishes_it() {
        use open_shen_proto::game::FriendEnterHomeOption;

        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        world.insert_resource(BriefHooks(brief_hooks()));
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let direct = FriendEnterHomeOption::DIRECT;
        let unlock = HomeUnlock { friend_option: direct, ..HomeUnlock::default() };
        world.entity_mut(host).insert(unlock);
        let changed = FriendEnterHomeOptionChanged { owner: HOST, option: direct };

        on_friend_option_changed(&mut world, &changed);

        let home = brief_of(&world, host).home;
        assert_eq!(home.map(|home| home.enter_option), Some(direct.0 as u32));
        assert!(world.get::<BriefChanged>(host).is_some());
    }

    #[test]
    fn a_brief_is_stamped_with_its_sessions_login_epoch_and_count() {
        let mut world = World::new();
        let player = world.spawn_empty().id();
        let epoch = |value| LoginEpoch::new(value).unwrap();
        let (mut first, mut second, mut relogged) = Default::default();

        mp::begin_session(&mut world, player, epoch(7));
        stamp(&mut world, player, &mut first);
        stamp(&mut world, player, &mut second);
        mp::begin_session(&mut world, player, epoch(9));
        stamp(&mut world, player, &mut relogged);

        let order = |brief: &PlayerBrief| (brief.login_epoch, brief.sequence);
        assert_eq!((order(&first), order(&second)), ((7, 1), (7, 2)));
        assert_eq!(order(&relogged), (9, 1));
    }

    #[test]
    fn a_pair_call_goes_to_the_lower_uids_partition() {
        let pair = [
            SocialRequest::Ask { to: LOW },
            SocialRequest::Deal { from: LOW, deal: Deal::Reject },
            SocialRequest::Delete { other: LOW },
            SocialRequest::Block { other: LOW },
            SocialRequest::SendChat { to: LOW, body: ChatBody::Icon(1) },
            SocialRequest::PullChat { peer: LOW, count: 5 },
            SocialRequest::ReadChat { peer: LOW },
        ];
        let own = [
            SocialRequest::FetchRecord { generation: 0 },
            SocialRequest::Unblock { other: LOW },
            SocialRequest::Remark { other: LOW, remark: String::new() },
            SocialRequest::Briefs {
                uids: vec![LOW],
                purpose: open_shen_feature_social::call::BriefPurpose::Detail { param: 0 },
            },
            SocialRequest::PullRecent,
        ];

        for request in &pair {
            assert_eq!(owner(HIGH, request), LOW, "{request:?}");
            assert_eq!(owner(LOW, request), LOW, "{request:?}");
        }

        for request in &own {
            assert_eq!(owner(HIGH, request), HIGH, "{request:?}");
        }
    }

    #[test]
    fn show_avatar_details_go_to_the_shown_players_partition() {
        let request = SocialRequest::ShowAvatars { of: HIGH };
        assert_eq!(owner(LOW, &request), HIGH);
    }

    #[test]
    fn published_show_avatars_decode_and_a_broken_one_fails() {
        let amber = ShowAvatarInfo { avatar_id: 10_000_021, ..ShowAvatarInfo::default() };
        let kaeya = ShowAvatarInfo { avatar_id: 10_000_015, ..ShowAvatarInfo::default() };
        let blobs = [amber.encode_to_vec(), kaeya.encode_to_vec()];
        let broken = [amber.encode_to_vec(), vec![0xff]];

        assert_eq!(decode_show_avatars(&blobs), Ok(vec![amber, kaeya]));
        assert_eq!(decode_show_avatars(&broken), Err(Retcode::FAIL));
        assert_eq!(decode_show_avatars(&[]), Ok(vec![]));
    }

    #[cfg(feature = "feature-activity")]
    #[test]
    fn an_assist_reads_only_a_friends_showcase() {
        let shown = open_shen_common::proto::ShowAvatar {
            avatar_id: 10_000_002,
            level: 90,
            costume_id: 7,
            ..open_shen_common::proto::ShowAvatar::default()
        };

        let entry = |friend| BriefEntry {
            brief: PlayerBrief {
                uid: HIGH.0,
                nickname: "Aether".to_owned(),
                show_avatars: vec![shown.clone()],
                ..PlayerBrief::default()
            },
            online: false,
            friend,
            blocked: false,
            remark: String::new(),
        };

        let friend = friend_brief(entry(true)).unwrap();

        assert!(friend_brief(entry(false)).is_none());
        assert_eq!((friend.uid, friend.nickname.as_str()), (HIGH, "Aether"));
        let expected = ShownAvatar { avatar_id: 10_000_002, level: 90, costume_id: 7 };
        assert_eq!(friend.avatars, [expected]);
    }

    #[test]
    fn brief_entries_and_recent_chats_reach_the_feature_shape() {
        let brief = PlayerBrief {
            uid: HIGH.0,
            nickname: "Aether".to_owned(),
            ..PlayerBrief::default()
        };

        let found = PlayerBriefEntry {
            brief: Some(brief.clone()),
            online: true,
            friend: true,
            remark: "bro".to_owned(),
            ..PlayerBriefEntry::default()
        };

        let line = ChatMessageBin { seq: 3, from: HIGH.0, ..ChatMessageBin::default() };
        let chats = vec![
            RecentChatBin {
                peer: HIGH.0,
                last: Some(line.clone()),
                unread: 2,
                ..RecentChatBin::default()
            },
            RecentChatBin::default(),
        ];

        let entry = brief_entry(found).unwrap();
        let recent = recent_chats(chats);

        assert_eq!(
            (entry.brief.nickname.as_str(), entry.remark.as_str()),
            ("Aether", "bro")
        );
        assert!(entry.online && entry.friend && !entry.blocked);
        assert!(brief_entry(PlayerBriefEntry::default()).is_none());
        let expected = RecentChat { peer: HIGH, last: line.clone(), unread: 2 };
        assert_eq!(recent, [expected]);
        let added = social_push_notify::Push::Added(FriendAdded {
            uid: HIGH.0,
            brief: Some(brief.clone()),
            ..FriendAdded::default()
        });

        let pushed = SocialPush::Added { uid: HIGH, brief: Some(brief) };
        assert_eq!(social_push(added), Some(pushed));
        let empty_chat = social_push_notify::Push::Chat(ChatReceived::default());
        assert_eq!(social_push(empty_chat), None);
    }
}
