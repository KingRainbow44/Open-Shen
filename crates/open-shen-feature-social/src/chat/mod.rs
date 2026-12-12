//! Private chat: lines to the server contact stay here, lines to players go through multi.

pub mod contact;
pub(crate) mod stranger;

use open_shen_common::ChatPace;
use open_shen_common::proto::{ChatMessageBin, chat_message_bin};
use open_shen_ecs::checks::{self, ChatChannel, ChatLine, Check, Verdict};
use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::ChatBlock;
use open_shen_proto::game::private_chat_req::Content;
use open_shen_proto::game::{
    ChatEmojiCollectionData, ChatInfo, GetChatEmojiCollectionReq, GetChatEmojiCollectionRsp,
    PlayerChatCDNotify, PrivateChatNotify, PrivateChatReq, PrivateChatRsp, PullPrivateChatReq,
    PullPrivateChatRsp, PullRecentChatReq, PullRecentChatRsp, ReadPrivateChatReq,
    ReadPrivateChatRsp, SetChatEmojiCollectionReq, SetChatEmojiCollectionRsp, chat_info,
};
use open_shen_types::{Retcode, Uid, UnixMillis};
use tracing::debug;

use crate::call::{self, ChatBody, RecentChat, SocialCall, SocialReply, SocialRequest};
use crate::chat::contact::{ContactChat, ContactMessage, SERVER_CONTACT_UID, is_contact};
use crate::friends::cache;

/// Multi caps `pull_num` at 100.
const MAX_PULL: u32 = 100;

const EMOJI_COLLECT_NUM_LIMIT: &str = "CONST_VALUE_EMOJI_COLLECT_NUM_LIMIT";

/// A text line handed to multi, raised only while a server plugin listens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivateChatSent {
    pub uid: Uid,
    pub to: Uid,
    pub text: String,
}

impl Event for PrivateChatSent {}

/// The social flood check apart from the world channel's, runtime only.
#[derive(Component, Clone, Copy, Debug, Default)]
struct PrivateChatPace(ChatPace);

/// The chat favourites in the client's order.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct EmojiCollection {
    pub emoji_ids: Vec<u32>,
}

/// Echo, response, then the line for the game's console, so its answer follows both.
pub(crate) fn on_private_chat(world: &mut World, ctx: &HandlerCtx, req: PrivateChatReq) {
    if let Some(end) = blocked_until(world, ctx.player) {
        let rsp = PrivateChatRsp {
            retcode: Retcode::CHAT_FORBIDDEN.0,
            chat_forbidden_endtime: end,
            ..PrivateChatRsp::default()
        };
        return world.resource_mut::<Outbox>().respond(ctx, rsp);
    }

    let to = Uid(req.target_uid);
    if is_contact(world, to) {
        return to_contact(world, ctx, req.content);
    }

    let Some(content) = req.content else {
        return respond(world, ctx, Retcode::RPIVATE_CHAT_INVALID_CONTENT_TYPE);
    };

    let now = contact::seconds(world.resource::<WallClock>().now());
    let PrivateChatPace(pace) = world
        .get::<PrivateChatPace>(ctx.player)
        .copied()
        .unwrap_or_default();
    if let Err(retcode) = pace.admits(now) {
        return respond(world, ctx, retcode);
    }

    if to == ctx.uid {
        return respond(world, ctx, Retcode::FAIL);
    }

    let body = match content {
        Content::Text(text) => {
            let text = match trimmed(&text) {
                Ok(text) => text,
                Err(retcode) => return respond(world, ctx, retcode),
            };
            match checked_line(world, ctx.uid, to, text) {
                Ok(text) => ChatBody::Text(text),
                Err(retcode) => {
                    // A refused line counts, so refusals can't be sent at full rate.
                    count_line(world, ctx, pace, now);
                    return respond(world, ctx, retcode);
                }
            }
        }
        Content::Icon(icon) => ChatBody::Icon(icon),
    };

    count_line(world, ctx, pace, now);

    if cache::ready(world, ctx.player).is_some_and(|cache| !cache.friends.contains(&to)) {
        return respond(world, ctx, Retcode::PRIVATE_CHAT_TARGET_IS_NOT_FRIEND);
    }

    let sent = match &body {
        ChatBody::Text(text) if listened::<PrivateChatSent>(world) => {
            Some(PrivateChatSent { uid: ctx.uid, to, text: text.clone() })
        }
        _ => None,
    };
    call::call(world, ctx, SocialRequest::SendChat { to, body });
    if let Some(sent) = sent {
        emit(world, sent);
    }
}

/// The trimmed line as the checks leave it, a rewritten one trimmed and checked again.
fn checked_line(world: &mut World, uid: Uid, to: Uid, text: &str) -> Result<String, Retcode> {
    let line = ChatLine {
        uid,
        channel: ChatChannel::Private(to),
        text: text.to_owned(),
    };

    match checks::ask(world, &Check::ChatSend(line)) {
        Verdict::Allow => Ok(text.to_owned()),
        Verdict::Replace(rewritten) => Ok(trimmed(&rewritten)?.to_owned()),
        Verdict::Deny(_) => Err(Retcode::FAIL),
    }
}

/// A line counts before multi answers it, so a refused friendship still counts.
fn count_line(world: &mut World, ctx: &HandlerCtx, mut pace: ChatPace, now: u32) {
    let cooldown_end = pace.record(now);
    world.entity_mut(ctx.player).insert(PrivateChatPace(pace));

    if let Some(over_time) = cooldown_end {
        let notify = PlayerChatCDNotify { over_time, ..PlayerChatCDNotify::default() };
        send(world, Recipient::Player(ctx.uid), notify);
    }
}

fn to_contact(world: &mut World, ctx: &HandlerCtx, content: Option<Content>) {
    let Some(Content::Text(text)) = content else {
        return respond(world, ctx, Retcode::PRIVATE_CHAT_CONTENT_NOT_SUPPORTED);
    };

    let text = match trimmed(&text) {
        Ok(text) => text.to_owned(),
        Err(retcode) => return respond(world, ctx, retcode),
    };

    contact::record(world, ctx.player, ctx.uid, SERVER_CONTACT_UID, &text);
    respond(world, ctx, Retcode::SUCC);
    request(world, ContactMessage { uid: ctx.uid, text });
}

fn blocked_until(world: &World, player: Entity) -> Option<u32> {
    let block = world.get::<ChatBlock>(player)?;
    block.until(contact::seconds(world.resource::<WallClock>().now()))
}

/// The pace is stamped in wall seconds, so a backward `time shift` moves it back too.
pub(crate) fn on_clock_rewound(world: &mut World, rewound: &WallClockRewound) {
    let mut paces = world.query::<&mut PrivateChatPace>();
    for mut pace in paces.iter_mut(world) {
        pace.0.rewind(rewound.back_secs());
    }
}

/// Trimmed before the checks, which multi repeats.
fn trimmed(text: &str) -> Result<&str, Retcode> {
    let text = text.trim_ascii();
    open_shen_common::check_chat_text(text)?;

    Ok(text)
}

/// The stored line reaches the sender before the response.
pub(crate) fn on_sent(
    world: &mut World,
    player: Entity,
    ctx: Option<HandlerCtx>,
    to: Uid,
    body: ChatBody,
    reply: Result<SocialReply, Retcode>,
) {
    let sent = call::expect(reply, |reply| match reply {
        SocialReply::ChatSent { seq, at } => Some((seq, at)),
        _ => None,
    });

    let retcode = match sent {
        Ok((sequence, at)) => {
            let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
                return;
            };
            let line = ChatInfo {
                uid: uid.0,
                to_uid: to.0,
                sequence,
                time: contact::seconds(at),
                content: Some(content(body)),
                ..ChatInfo::default()
            };
            notify(world, uid, line);

            Retcode::SUCC
        }
        Err(retcode) => retcode,
    };

    if let Some(ctx) = ctx {
        respond(world, &ctx, retcode);
    }
}

pub(crate) fn on_chat_push(world: &mut World, player: Entity, message: &ChatMessageBin) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };
    notify(world, uid, chat_line(message, uid, Uid(message.from)));
}

fn notify(world: &mut World, uid: Uid, line: ChatInfo) {
    let notify = PrivateChatNotify {
        chat_info: Some(line),
        ..PrivateChatNotify::default()
    };
    send(world, Recipient::Player(uid), notify);
}

fn respond(world: &mut World, ctx: &HandlerCtx, retcode: Retcode) {
    let rsp = PrivateChatRsp { retcode: retcode.0, ..PrivateChatRsp::default() };
    world.resource_mut::<Outbox>().respond(ctx, rsp);
}

/// The last `pull_num` lines, oldest first, ignoring `from_sequence`.
pub(crate) fn on_pull_private_chat(world: &mut World, ctx: &HandlerCtx, req: PullPrivateChatReq) {
    let count = req.pull_num.min(MAX_PULL);
    let peer = Uid(req.target_uid);
    if is_contact(world, peer) {
        let lines = contact_lines(world, ctx.player, count as usize);
        return respond_pull(world, ctx, Ok(lines));
    }

    call::call(world, ctx, SocialRequest::PullChat { peer, count });
}

pub(crate) fn on_pulled(
    world: &mut World,
    player: Entity,
    ctx: Option<HandlerCtx>,
    peer: Uid,
    reply: Result<SocialReply, Retcode>,
) {
    let Some(ctx) = ctx else {
        return;
    };

    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };

    let pulled = call::expect(reply, |reply| match reply {
        SocialReply::Chat(messages) => Some(messages),
        _ => None,
    });

    let lines = pulled.map(|messages| {
        let line = |message: &ChatMessageBin| {
            chat_line(message, peer_of(message, uid, peer), Uid(message.from))
        };
        messages.iter().map(line).collect()
    });

    respond_pull(world, &ctx, lines);
}

fn respond_pull(world: &mut World, ctx: &HandlerCtx, lines: Result<Vec<ChatInfo>, Retcode>) {
    let rsp = match lines {
        Ok(chat_info) => PullPrivateChatRsp { chat_info, ..PullPrivateChatRsp::default() },
        Err(retcode) => PullPrivateChatRsp {
            retcode: retcode.0,
            ..PullPrivateChatRsp::default()
        },
    };
    world.resource_mut::<Outbox>().respond(ctx, rsp);
}

/// Multi takes no count: it answers each conversation's last line.
pub(crate) fn on_pull_recent_chat(world: &mut World, ctx: &HandlerCtx, _: PullRecentChatReq) {
    call::call(world, ctx, SocialRequest::PullRecent);
}

/// The contact's last line first.
///
/// Without multi it stands alone, so the console still works.
pub(crate) fn on_recent(
    world: &mut World,
    player: Entity,
    ctx: Option<HandlerCtx>,
    reply: Result<SocialReply, Retcode>,
) {
    let Some(ctx) = ctx else {
        return;
    };

    let recent = call::expect(reply, |reply| match reply {
        SocialReply::Recent(chats) => Some(chats),
        _ => None,
    });

    let chats = recent.unwrap_or_else(|retcode| {
        debug!("recent chats failed with retcode {}", retcode.0);
        Vec::new()
    });

    let mut chat_info = contact_lines(world, player, 1);
    chat_info.extend(chats.iter().map(|chat| recent_line(chat, ctx.uid)));
    let rsp = PullRecentChatRsp { chat_info, ..PullRecentChatRsp::default() };
    world.resource_mut::<Outbox>().respond(&ctx, rsp);
}

fn recent_line(chat: &RecentChat, viewer: Uid) -> ChatInfo {
    let from = Uid(chat.last.from);
    let to = if from == viewer { chat.peer } else { viewer };
    let mut line = chat_line(&chat.last, to, from);
    line.is_read = chat.unread == 0;

    line
}

/// The client resends it each time the chat shows, until it is answered.
pub(crate) fn on_read_private_chat(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ReadPrivateChatReq,
) -> ReadPrivateChatRsp {
    let peer = Uid(req.target_uid);
    let not_friend =
        cache::ready(world, ctx.player).is_some_and(|cache| !cache.friends.contains(&peer));
    let retcode = if is_contact(world, peer) {
        Retcode::SUCC
    } else if not_friend {
        Retcode::PRIVATE_CHAT_READ_NOT_FRIEND
    } else {
        let call = SocialCall {
            uid: ctx.uid,
            ctx: None,
            request: SocialRequest::ReadChat { peer },
        };
        request(world, call);

        Retcode::SUCC
    };

    ReadPrivateChatRsp {
        retcode: retcode.0,
        ..ReadPrivateChatRsp::default()
    }
}

pub(crate) fn on_get_emoji_collection(
    world: &mut World,
    ctx: &HandlerCtx,
    _: GetChatEmojiCollectionReq,
) -> GetChatEmojiCollectionRsp {
    let emoji_id_list = world
        .get::<EmojiCollection>(ctx.player)
        .map(|collection| collection.emoji_ids.clone())
        .unwrap_or_default();
    let data = ChatEmojiCollectionData {
        emoji_id_list,
        ..ChatEmojiCollectionData::default()
    };

    GetChatEmojiCollectionRsp {
        chat_emoji_collection_data: Some(data),
        ..GetChatEmojiCollectionRsp::default()
    }
}

/// Only the count is checked.
///
/// Ids and repeats stay as sent.
pub(crate) fn on_set_emoji_collection(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SetChatEmojiCollectionReq,
) -> SetChatEmojiCollectionRsp {
    let emoji_ids = req
        .chat_emoji_collection_data
        .map(|data| data.emoji_id_list)
        .unwrap_or_default();
    let retcode = if emoji_ids.len() > emoji_limit(world) {
        Retcode::EMOJI_COLLECTION_NUM_EXCEED_LIMIT
    } else {
        let collection = EmojiCollection { emoji_ids };
        world.entity_mut(ctx.player).insert(collection);

        Retcode::SUCC
    };

    SetChatEmojiCollectionRsp {
        retcode: retcode.0,
        ..SetChatEmojiCollectionRsp::default()
    }
}

/// A pack without the row refuses any favourite.
fn emoji_limit(world: &World) -> usize {
    let limit = world.get_resource::<GameData>().and_then(|data| {
        let consts = &data.0.item().const_values;
        consts.u32(EMOJI_COLLECT_NUM_LIMIT)
    });
    limit.map_or(0, |limit| limit as usize)
}

fn contact_lines(world: &World, player: Entity, count: usize) -> Vec<ChatInfo> {
    world
        .get::<ContactChat>(player)
        .map(|chat| chat.last(count))
        .unwrap_or_default()
}

/// A pulled line was sent by one side of the pair, so it went to the other.
fn peer_of(message: &ChatMessageBin, viewer: Uid, peer: Uid) -> Uid {
    if Uid(message.from) == viewer {
        peer
    } else {
        viewer
    }
}

fn chat_line(message: &ChatMessageBin, to: Uid, from: Uid) -> ChatInfo {
    let content = match &message.body {
        Some(chat_message_bin::Body::Text(text)) => Some(chat_info::Content::Text(text.clone())),
        Some(chat_message_bin::Body::Icon(icon)) => Some(chat_info::Content::Icon(*icon)),
        None => None,
    };
    ChatInfo {
        uid: from.0,
        to_uid: to.0,
        sequence: message.seq,
        time: contact::seconds(UnixMillis(message.at_ms)),
        content,
        ..ChatInfo::default()
    }
}

fn content(body: ChatBody) -> chat_info::Content {
    match body {
        ChatBody::Text(text) => chat_info::Content::Text(text),
        ChatBody::Icon(icon) => chat_info::Content::Icon(icon),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_proto::{Command, MessageKind, Packet};
    use open_shen_resources::{ConstValueRow, ConstValues, ItemTables, ResourcePack};
    use open_shen_types::ClientSeq;

    use open_shen_ecs::checks::Checks;

    use super::*;
    use crate::call::{SocialPush, on_social_push, on_social_reply};
    use crate::chat::contact::tests::{UID, text, world_with_player};
    use crate::testing::{calls, calls_and_messages, ctx, only, only_of, packets, ready};

    const FRIEND: Uid = Uid(100_000_002);

    fn say(target: Uid, content: Content) -> PrivateChatReq {
        PrivateChatReq {
            target_uid: target.0,
            content: Some(content),
            ..PrivateChatReq::default()
        }
    }

    fn pushed(world: &mut World) -> Vec<ContactMessage> {
        calls_and_messages(world).1
    }

    /// Each packet sent, in order: its kind, the response's seq, a line's text or a retcode.
    fn sent(world: &mut World) -> Vec<(MessageKind, Option<ClientSeq>, String)> {
        let sent = world.resource_mut::<Outbox>().take();
        sent.into_iter()
            .map(|sent| {
                let detail = match &sent.packet {
                    Packet::PrivateChatNotify(notify) => {
                        text(notify.chat_info.as_ref().unwrap()).to_owned()
                    }
                    Packet::PrivateChatRsp(rsp) => rsp.retcode.to_string(),
                    _ => String::new(),
                };
                (sent.packet.kind(), sent.client_seq, detail)
            })
            .collect()
    }

    fn rsp(retcode: Retcode) -> (MessageKind, Option<ClientSeq>, String) {
        (
            PrivateChatRsp::KIND,
            Some(ClientSeq(7)),
            retcode.0.to_string(),
        )
    }

    fn notify(text: &str) -> (MessageKind, Option<ClientSeq>, String) {
        (PrivateChatNotify::KIND, None, text.to_owned())
    }

    fn message(seq: u32, from: Uid, text: &str) -> ChatMessageBin {
        ChatMessageBin {
            seq,
            from: from.0,
            at_ms: 1_795_003_260_000,
            body: Some(chat_message_bin::Body::Text(text.to_owned())),
            ..ChatMessageBin::default()
        }
    }

    #[test]
    fn a_banned_sender_is_refused_before_any_other_check_with_the_ban_end() {
        let (mut world, player) = world_with_player();
        let end = contact::seconds(world.resource::<WallClock>().now()) + 60;
        world.entity_mut(player).insert(ChatBlock { end_secs: end });

        for target in [SERVER_CONTACT_UID, FRIEND] {
            let line = say(target, Content::Text("hi".to_owned()));
            on_private_chat(&mut world, &ctx(player), line);

            let sent = world.resource_mut::<Outbox>().take();
            let [sent] = sent.as_slice() else {
                panic!("one response to {target:?}, got {sent:?}");
            };

            let Packet::PrivateChatRsp(rsp) = &sent.packet else {
                panic!("a response, got {:?}", sent.packet);
            };

            assert_eq!(Retcode(rsp.retcode), Retcode::CHAT_FORBIDDEN);
            assert_eq!(rsp.chat_forbidden_endtime, end);
            let (calls, messages) = calls_and_messages(&mut world);
            assert!(calls.is_empty() && messages.is_empty());
        }
    }

    #[test]
    fn a_ban_that_has_ended_lets_the_line_through() {
        let (mut world, player) = world_with_player();
        let now = contact::seconds(world.resource::<WallClock>().now());
        world.entity_mut(player).insert(ChatBlock { end_secs: now });
        let line = say(SERVER_CONTACT_UID, Content::Text("help".to_owned()));

        on_private_chat(&mut world, &ctx(player), line);

        assert_eq!(sent(&mut world), [notify("help"), rsp(Retcode::SUCC)]);
    }

    #[test]
    fn a_chat_to_the_contact_pushes_a_contact_message_and_no_social_call() {
        let (mut world, player) = world_with_player();
        let line = say(SERVER_CONTACT_UID, Content::Text("help".to_owned()));

        on_private_chat(&mut world, &ctx(player), line);

        assert_eq!(sent(&mut world), [notify("help"), rsp(Retcode::SUCC)]);
        let message = ContactMessage { uid: UID, text: "help".to_owned() };
        let (calls, messages) = calls_and_messages(&mut world);
        assert_eq!((calls.len(), messages), (0, vec![message]));
        let history = world.get::<ContactChat>(player).unwrap().last(1);
        assert_eq!(
            (history[0].uid, history[0].to_uid),
            (UID.0, SERVER_CONTACT_UID.0)
        );
    }

    #[test]
    fn without_the_contact_profile_a_line_to_its_uid_runs_no_command() {
        let (mut world, player) = world_with_player();
        world.remove_resource::<crate::chat::contact::ContactProfile>();

        let line = say(SERVER_CONTACT_UID, Content::Text("help".to_owned()));
        on_private_chat(&mut world, &ctx(player), line);

        assert!(pushed(&mut world).is_empty());
        assert!(world.get::<ContactChat>(player).is_none());
    }

    #[test]
    fn an_icon_to_the_contact_is_not_supported() {
        let (mut world, player) = world_with_player();

        on_private_chat(
            &mut world,
            &ctx(player),
            say(SERVER_CONTACT_UID, Content::Icon(3)),
        );

        let refused = rsp(Retcode::PRIVATE_CHAT_CONTENT_NOT_SUPPORTED);
        assert_eq!(sent(&mut world), [refused]);
        assert!(pushed(&mut world).is_empty());
        assert!(world.get::<ContactChat>(player).is_none());
    }

    #[test]
    fn a_blank_line_to_the_contact_is_refused() {
        let (mut world, player) = world_with_player();

        for blank in ["", " \t\n "] {
            let line = say(SERVER_CONTACT_UID, Content::Text(blank.to_owned()));
            on_private_chat(&mut world, &ctx(player), line);
        }

        let refused = rsp(Retcode::RPIVATE_CHAT_INVALID_CONTENT_TYPE);
        assert_eq!(sent(&mut world), [refused.clone(), refused]);
        assert!(pushed(&mut world).is_empty());
        assert!(world.get::<ContactChat>(player).is_none());
    }

    #[test]
    fn a_line_past_80_characters_is_too_long_after_the_trim() {
        let (mut world, player) = world_with_player();
        let longest = format!("  {}  ", "é".repeat(80));
        let too_long = "é".repeat(81);

        let longest = say(SERVER_CONTACT_UID, Content::Text(longest));
        on_private_chat(&mut world, &ctx(player), longest);
        let too_long = say(SERVER_CONTACT_UID, Content::Text(too_long));
        on_private_chat(&mut world, &ctx(player), too_long);

        let refused = rsp(Retcode::PRIVATE_CHAT_CONTENT_TOO_LONG);
        let expected = [notify(&"é".repeat(80)), rsp(Retcode::SUCC), refused];
        assert_eq!(sent(&mut world), expected);
        assert_eq!(pushed(&mut world).len(), 1);
        assert_eq!(world.get::<ContactChat>(player).unwrap().last(2).len(), 1);
    }

    #[test]
    fn reading_the_contacts_chat_succeeds_and_a_non_friend_is_refused() {
        let (mut world, player) = world_with_player();
        ready(&mut world, player, &[FRIEND.0], &[]);
        let read = |target: Uid| ReadPrivateChatReq {
            target_uid: target.0,
            ..ReadPrivateChatReq::default()
        };

        let contact = on_read_private_chat(&mut world, &ctx(player), read(SERVER_CONTACT_UID));
        let stranger = on_read_private_chat(&mut world, &ctx(player), read(Uid(100_000_009)));
        let friend = on_read_private_chat(&mut world, &ctx(player), read(FRIEND));

        assert_eq!(contact.retcode, Retcode::SUCC.0);
        assert_eq!(stranger.retcode, Retcode::PRIVATE_CHAT_READ_NOT_FRIEND.0);
        assert_eq!(friend.retcode, Retcode::SUCC.0);
        let [call] = calls(&mut world).try_into().unwrap();
        assert_eq!(call.request, SocialRequest::ReadChat { peer: FRIEND });
        assert!(call.ctx.is_none());
    }

    #[test]
    fn chat_to_a_non_friend_is_refused_locally() {
        let (mut world, player) = world_with_player();
        ready(&mut world, player, &[FRIEND.0], &[]);
        let line = say(Uid(100_000_009), Content::Text("hi".to_owned()));

        on_private_chat(&mut world, &ctx(player), line);

        let refused = rsp(Retcode::PRIVATE_CHAT_TARGET_IS_NOT_FRIEND);
        assert_eq!(sent(&mut world), [refused]);
        assert!(calls(&mut world).is_empty());
    }

    #[test]
    fn a_blank_line_to_a_non_friend_is_refused_for_its_text_first() {
        let (mut world, player) = world_with_player();
        ready(&mut world, player, &[FRIEND.0], &[]);
        let line = say(Uid(100_000_009), Content::Text("  ".to_owned()));

        on_private_chat(&mut world, &ctx(player), line);

        let refused = rsp(Retcode::RPIVATE_CHAT_INVALID_CONTENT_TYPE);
        assert_eq!(sent(&mut world), [refused]);
        assert!(calls(&mut world).is_empty());
    }

    #[test]
    fn chat_text_over_80_characters_or_with_an_emoji_is_refused() {
        let (mut world, player) = world_with_player();
        ready(&mut world, player, &[FRIEND.0], &[]);

        let too_long = say(FRIEND, Content::Text("é".repeat(81)));
        on_private_chat(&mut world, &ctx(player), too_long);
        let emoji = say(FRIEND, Content::Text("hi \u{1f600}".to_owned()));
        on_private_chat(&mut world, &ctx(player), emoji);
        let longest = say(FRIEND, Content::Text(format!(" {} ", "é".repeat(80))));
        on_private_chat(&mut world, &ctx(player), longest);

        let too_long = rsp(Retcode::PRIVATE_CHAT_CONTENT_TOO_LONG);
        let unsupported = rsp(Retcode::PRIVATE_CHAT_CONTENT_NOT_SUPPORTED);
        assert_eq!(sent(&mut world), [too_long, unsupported]);
        let [call] = calls(&mut world).try_into().unwrap();
        let body = ChatBody::Text("é".repeat(80));
        assert_eq!(call.request, SocialRequest::SendChat { to: FRIEND, body });
    }

    fn filter_spoilers(_: &mut World, check: &Check) -> Verdict {
        let Check::ChatSend(line) = check else {
            return Verdict::Allow;
        };

        match line.text.as_str() {
            "spoiler" => Verdict::Replace(" *** ".to_owned()),
            "rude" => Verdict::Deny("rude".to_owned()),
            _ => Verdict::Allow,
        }
    }

    #[test]
    fn a_denied_chat_send_check_refuses_the_line_and_a_replace_rewrites_it() {
        let (mut world, player) = world_with_player();
        ready(&mut world, player, &[FRIEND.0], &[]);
        world.insert_resource(Checks { ask: filter_spoilers });

        on_private_chat(
            &mut world,
            &ctx(player),
            say(FRIEND, Content::Text("rude".to_owned())),
        );
        at_secs(&mut world, 1_795_003_210);
        let spoiler = say(FRIEND, Content::Text(" spoiler ".to_owned()));
        on_private_chat(&mut world, &ctx(player), spoiler);

        assert_eq!(sent(&mut world), [rsp(Retcode::FAIL)]);
        let [call] = calls(&mut world).try_into().unwrap();
        let body = ChatBody::Text("***".to_owned());
        assert_eq!(call.request, SocialRequest::SendChat { to: FRIEND, body });
    }

    #[test]
    fn a_line_the_checks_refuse_counts_toward_the_pace() {
        let (mut world, player) = world_with_player();
        ready(&mut world, player, &[FRIEND.0], &[]);
        world.insert_resource(Checks { ask: filter_spoilers });
        at_secs(&mut world, 1_795_003_200);

        let rude = say(FRIEND, Content::Text("rude".to_owned()));
        on_private_chat(&mut world, &ctx(player), rude);
        on_private_chat(
            &mut world,
            &ctx(player),
            say(FRIEND, Content::Text("hi".to_owned())),
        );

        let refused = [rsp(Retcode::FAIL), rsp(Retcode::CHAT_FREQUENTLY)];
        assert_eq!(sent(&mut world), refused);
        assert!(calls(&mut world).is_empty());
    }

    #[derive(Resource, Default)]
    struct Heard(Vec<PrivateChatSent>);

    #[test]
    fn a_text_line_raises_private_chat_sent_only_while_a_plugin_listens() {
        let (mut world, player) = world_with_player();
        ready(&mut world, player, &[FRIEND.0], &[]);
        let line = || say(FRIEND, Content::Text("hi".to_owned()));

        at_secs(&mut world, 1_795_003_200);
        on_private_chat(&mut world, &ctx(player), line());
        assert!(heard(&mut world).is_empty());
        let listened = [std::any::TypeId::of::<PrivateChatSent>()];
        world.insert_resource(PluginListeners::new([], listened));
        at_secs(&mut world, 1_795_003_210);
        on_private_chat(&mut world, &ctx(player), line());

        let sent = PrivateChatSent { uid: UID, to: FRIEND, text: "hi".to_owned() };
        assert_eq!(heard(&mut world), [sent]);
    }

    fn heard(world: &mut World) -> Vec<PrivateChatSent> {
        let mut registrar = Registrar::new();
        registrar.add(Plugin {
            name: "test-heard",
            api: 1,
            build: |r| {
                r.on_event(|world, sent: &PrivateChatSent| {
                    world.get_resource_or_init::<Heard>().0.push(sent.clone());
                });
            },
        });
        let registry = registrar.finish().unwrap();
        let limits = SettleLimits::default();
        settle(world, registry.routes(), &mut Schedule::default(), limits);

        world.remove_resource::<Heard>().unwrap_or_default().0
    }

    fn at_secs(world: &mut World, secs: u64) {
        world.insert_resource(WallClock::new(UnixMillis(secs * 1000)));
    }

    #[test]
    fn a_second_private_line_within_the_interval_is_too_frequent() {
        let (mut world, player) = world_with_player();
        ready(&mut world, player, &[FRIEND.0], &[]);
        at_secs(&mut world, 1_795_003_200);

        on_private_chat(&mut world, &ctx(player), say(FRIEND, Content::Icon(5)));
        on_private_chat(&mut world, &ctx(player), say(FRIEND, Content::Icon(6)));
        at_secs(&mut world, 1_795_003_201);
        on_private_chat(&mut world, &ctx(player), say(FRIEND, Content::Icon(7)));

        assert_eq!(sent(&mut world), [rsp(Retcode::CHAT_FREQUENTLY)]);
        let icons: Vec<_> = calls(&mut world)
            .into_iter()
            .map(|call| call.request)
            .collect();
        let send = |icon| SocialRequest::SendChat { to: FRIEND, body: ChatBody::Icon(icon) };
        assert_eq!(icons, [send(5), send(7)]);
    }

    #[test]
    fn the_ninth_private_line_in_the_window_starts_the_cooldown() {
        let (mut world, player) = world_with_player();
        ready(&mut world, player, &[FRIEND.0], &[]);
        let start = 1_795_003_200;

        for second in 0..9 {
            at_secs(&mut world, start + second);
            on_private_chat(&mut world, &ctx(player), say(FRIEND, Content::Icon(5)));
        }

        let cooldown = packets(&mut world);
        at_secs(&mut world, start + 67);
        on_private_chat(&mut world, &ctx(player), say(FRIEND, Content::Icon(5)));
        let refused = sent(&mut world);
        at_secs(&mut world, start + 68);
        on_private_chat(&mut world, &ctx(player), say(FRIEND, Content::Icon(5)));

        let Packet::PlayerChatCDNotify(notify) = only_of(cooldown) else {
            panic!("a cooldown notify expected");
        };

        assert_eq!(notify.over_time, 1_795_003_268);
        assert_eq!(refused, [rsp(Retcode::CHAT_CD)]);
        assert_eq!(calls(&mut world).len(), 10);
    }

    #[test]
    fn a_refused_text_does_not_count_and_a_non_friend_line_does() {
        let (mut world, player) = world_with_player();
        ready(&mut world, player, &[FRIEND.0], &[]);
        let stranger = Uid(100_000_009);

        on_private_chat(
            &mut world,
            &ctx(player),
            say(FRIEND, Content::Text("  ".into())),
        );
        on_private_chat(&mut world, &ctx(player), say(stranger, Content::Icon(5)));
        on_private_chat(&mut world, &ctx(player), say(FRIEND, Content::Icon(5)));

        let expected = [
            rsp(Retcode::RPIVATE_CHAT_INVALID_CONTENT_TYPE),
            rsp(Retcode::PRIVATE_CHAT_TARGET_IS_NOT_FRIEND),
            rsp(Retcode::CHAT_FREQUENTLY),
        ];
        assert_eq!(sent(&mut world), expected);
        assert!(calls(&mut world).is_empty());
    }

    #[test]
    fn lines_to_the_contact_are_not_paced() {
        let (mut world, player) = world_with_player();
        ready(&mut world, player, &[FRIEND.0], &[]);

        on_private_chat(&mut world, &ctx(player), say(FRIEND, Content::Icon(5)));
        for line in ["help", "help"] {
            let line = say(SERVER_CONTACT_UID, Content::Text(line.to_owned()));
            on_private_chat(&mut world, &ctx(player), line);
        }

        let succ = rsp(Retcode::SUCC);
        let expected = [notify("help"), succ.clone(), notify("help"), succ];
        assert_eq!(sent(&mut world), expected);
    }

    #[test]
    fn a_line_to_oneself_fails_and_does_not_count() {
        let (mut world, player) = world_with_player();
        ready(&mut world, player, &[FRIEND.0], &[]);

        on_private_chat(&mut world, &ctx(player), say(UID, Content::Icon(5)));
        on_private_chat(&mut world, &ctx(player), say(FRIEND, Content::Icon(5)));

        assert_eq!(sent(&mut world), [rsp(Retcode::FAIL)]);
        assert_eq!(calls(&mut world).len(), 1);
    }

    #[test]
    fn a_rewound_clock_lets_the_next_line_through() {
        let (mut world, player) = world_with_player();
        ready(&mut world, player, &[FRIEND.0], &[]);
        at_secs(&mut world, 1_795_003_200);
        on_private_chat(&mut world, &ctx(player), say(FRIEND, Content::Icon(5)));

        let back = rewind_wall_clock(&mut world, UnixMillis(1_795_000_000_000));
        on_clock_rewound(&mut world, &WallClockRewound { back });
        at_secs(&mut world, 1_795_000_001);
        on_private_chat(&mut world, &ctx(player), say(FRIEND, Content::Icon(6)));

        assert!(sent(&mut world).is_empty());
        assert_eq!(calls(&mut world).len(), 2);
    }

    #[test]
    fn only_ascii_whitespace_is_trimmed() {
        let (mut world, player) = world_with_player();
        let line = say(
            SERVER_CONTACT_UID,
            Content::Text(" \u{3000}help\u{a0}\t".to_owned()),
        );

        on_private_chat(&mut world, &ctx(player), line);

        let kept = "\u{3000}help\u{a0}";
        assert_eq!(sent(&mut world), [notify(kept), rsp(Retcode::SUCC)]);
    }

    #[test]
    fn a_sent_line_is_echoed_before_the_response() {
        let (mut world, player) = world_with_player();
        ready(&mut world, player, &[FRIEND.0], &[]);
        on_private_chat(&mut world, &ctx(player), say(FRIEND, Content::Icon(5)));
        let [call] = calls(&mut world).try_into().unwrap();

        let reply = SocialReply::ChatSent { seq: 4, at: UnixMillis(1_795_003_260_000) };
        on_social_reply(&mut world, player, call.ctx, call.request, Ok(reply));

        let sent = packets(&mut world);
        let [Packet::PrivateChatNotify(echo), Packet::PrivateChatRsp(rsp)] = sent.as_slice() else {
            panic!("echo then response expected, got {sent:?}");
        };

        let line = echo.chat_info.as_ref().unwrap();
        assert_eq!((line.uid, line.to_uid, line.sequence), (UID.0, FRIEND.0, 4));
        assert_eq!(line.time, 1_795_003_260);
        assert_eq!(line.content, Some(chat_info::Content::Icon(5)));
        assert_eq!(rsp.retcode, 0);
    }

    #[test]
    fn a_pushed_line_reaches_the_recipient() {
        let (mut world, player) = world_with_player();

        on_social_push(
            &mut world,
            player,
            SocialPush::Chat(message(9, FRIEND, "yo")),
        );

        let [(to, line)] = crate::chat::contact::tests::sent_lines(&mut world)
            .try_into()
            .unwrap();
        assert_eq!(to, Recipient::Player(UID));
        assert_eq!((line.uid, line.to_uid, line.sequence), (FRIEND.0, UID.0, 9));
        assert_eq!(text(&line), "yo");
    }

    #[test]
    fn contact_replies_follow_the_echo_and_the_response() {
        let (mut world, player) = world_with_player();
        let line = say(SERVER_CONTACT_UID, Content::Text("help".to_owned()));

        on_private_chat(&mut world, &ctx(player), line);
        contact::reply(&mut world, player, "commands: help");

        let expected = [notify("help"), rsp(Retcode::SUCC), notify("commands: help")];
        assert_eq!(sent(&mut world), expected);
        let sequences: Vec<_> = world
            .get::<ContactChat>(player)
            .unwrap()
            .last(2)
            .iter()
            .map(|line| line.sequence)
            .collect();
        assert_eq!(sequences, [1, 2]);
    }

    #[test]
    fn pulling_the_contact_returns_its_last_lines_and_a_player_goes_to_multi() {
        let (mut world, player) = world_with_player();
        for n in 1..=5 {
            contact::reply(&mut world, player, &n.to_string());
        }

        world.resource_mut::<Outbox>().take();
        let pull = |target: Uid, pull_num| PullPrivateChatReq {
            target_uid: target.0,
            pull_num,
            from_sequence: 1,
            ..PullPrivateChatReq::default()
        };

        on_pull_private_chat(&mut world, &ctx(player), pull(SERVER_CONTACT_UID, 3));
        let contact = packets(&mut world);
        on_pull_private_chat(&mut world, &ctx(player), pull(FRIEND, 500));
        let [call] = calls(&mut world).try_into().unwrap();
        let pulled = vec![message(1, UID, "hi"), message(2, FRIEND, "hey")];
        on_social_reply(
            &mut world,
            player,
            call.ctx,
            call.request.clone(),
            Ok(SocialReply::Chat(pulled)),
        );

        let Packet::PullPrivateChatRsp(rsp) = only_of(contact) else {
            panic!("a pull response expected");
        };

        let texts: Vec<_> = rsp.chat_info.iter().map(text).collect();
        assert_eq!((rsp.retcode, texts), (Retcode::SUCC.0, vec!["3", "4", "5"]));
        assert_eq!(
            call.request,
            SocialRequest::PullChat { peer: FRIEND, count: 100 }
        );
        let Packet::PullPrivateChatRsp(rsp) = only(&mut world) else {
            panic!("a pull response expected");
        };

        let pairs: Vec<_> = rsp
            .chat_info
            .iter()
            .map(|line| (line.uid, line.to_uid))
            .collect();
        assert_eq!(pairs, [(UID.0, FRIEND.0), (FRIEND.0, UID.0)]);
    }

    #[test]
    fn the_recent_list_holds_the_contact_then_each_conversation() {
        let (mut world, player) = world_with_player();
        contact::reply(&mut world, player, "first");
        contact::reply(&mut world, player, "second");
        world.resource_mut::<Outbox>().take();

        on_pull_recent_chat(&mut world, &ctx(player), PullRecentChatReq::default());
        let [call] = calls(&mut world).try_into().unwrap();
        let recent = RecentChat {
            peer: FRIEND,
            last: message(3, UID, "bye"),
            unread: 0,
        };

        let reply = Ok(SocialReply::Recent(vec![recent]));
        on_social_reply(&mut world, player, call.ctx, call.request.clone(), reply);

        assert_eq!(call.request, SocialRequest::PullRecent);
        let Packet::PullRecentChatRsp(rsp) = only(&mut world) else {
            panic!("a recent list expected");
        };

        let texts: Vec<_> = rsp.chat_info.iter().map(text).collect();
        assert_eq!(texts, ["second", "bye"]);
        let line = &rsp.chat_info[1];
        assert_eq!(
            (line.uid, line.to_uid, line.is_read),
            (UID.0, FRIEND.0, true)
        );
    }

    /// A pack holding only the 7.2 emoji collection limit.
    fn emoji_limit_data(limit: u32) -> GameData {
        let row = ConstValueRow {
            name: EMOJI_COLLECT_NUM_LIMIT.to_owned(),
            value: vec![limit.to_string(), "10".to_owned()],
        };
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_item(ItemTables {
            const_values: ConstValues::from_rows("constants", vec![row]).unwrap(),
            ..ItemTables::default()
        });

        GameData(Arc::new(pack))
    }

    fn set_emojis(world: &mut World, player: Entity, ids: &[u32]) -> i32 {
        let req = SetChatEmojiCollectionReq {
            chat_emoji_collection_data: Some(ChatEmojiCollectionData {
                emoji_id_list: ids.to_vec(),
                ..ChatEmojiCollectionData::default()
            }),
            ..SetChatEmojiCollectionReq::default()
        };
        on_set_emoji_collection(world, &ctx(player), req).retcode
    }

    fn get_emojis(world: &mut World, player: Entity) -> Option<Vec<u32>> {
        let req = GetChatEmojiCollectionReq::default();
        let rsp = on_get_emoji_collection(world, &ctx(player), req);
        assert_eq!(rsp.retcode, 0);

        rsp.chat_emoji_collection_data
            .map(|data| data.emoji_id_list)
    }

    #[test]
    fn a_stored_emoji_collection_is_listed_as_sent() {
        let (mut world, player) = world_with_player();
        world.insert_resource(emoji_limit_data(32));
        assert_eq!(set_emojis(&mut world, player, &[1001, 7, 1001]), 0);
        assert_eq!(get_emojis(&mut world, player), Some(vec![1001, 7, 1001]));
    }

    #[test]
    fn an_emoji_collection_past_the_limit_is_refused_and_the_stored_one_kept() {
        let (mut world, player) = world_with_player();
        world.insert_resource(emoji_limit_data(2));
        set_emojis(&mut world, player, &[1001, 1002]);

        let retcode = set_emojis(&mut world, player, &[1001, 1002, 1003]);

        assert_eq!(retcode, Retcode::EMOJI_COLLECTION_NUM_EXCEED_LIMIT.0);
        assert_eq!(get_emojis(&mut world, player), Some(vec![1001, 1002]));
    }

    #[test]
    fn an_empty_emoji_collection_clears_the_stored_one() {
        let (mut world, player) = world_with_player();
        world.insert_resource(emoji_limit_data(32));
        set_emojis(&mut world, player, &[1001]);

        assert_eq!(set_emojis(&mut world, player, &[]), 0);

        assert_eq!(get_emojis(&mut world, player), Some(Vec::new()));
    }

    #[test]
    fn a_pack_without_the_limit_refuses_any_favourite() {
        let (mut world, player) = world_with_player();
        let retcode = set_emojis(&mut world, player, &[1001]);
        assert_eq!(retcode, Retcode::EMOJI_COLLECTION_NUM_EXCEED_LIMIT.0);
        assert_eq!(get_emojis(&mut world, player), Some(Vec::new()));
    }

    #[test]
    fn the_recent_list_without_multi_carries_the_contacts_last_line() {
        let (mut world, player) = world_with_player();
        contact::reply(&mut world, player, "only");
        world.resource_mut::<Outbox>().take();

        on_pull_recent_chat(&mut world, &ctx(player), PullRecentChatReq::default());
        let [call] = calls(&mut world).try_into().unwrap();
        on_social_reply(
            &mut world,
            player,
            call.ctx,
            call.request,
            Err(Retcode::SVR_ERROR),
        );

        let Packet::PullRecentChatRsp(rsp) = only(&mut world) else {
            panic!("a recent list expected");
        };

        let texts: Vec<_> = rsp.chat_info.iter().map(text).collect();
        assert_eq!((rsp.retcode, texts), (0, vec!["only"]));
    }
}
