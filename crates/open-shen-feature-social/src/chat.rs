//! Private chat: lines to the server contact and its pulled history.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::private_chat_req::Content;
use open_shen_proto::game::{
    ChatInfo, PrivateChatReq, PrivateChatRsp, PullPrivateChatReq, PullPrivateChatRsp,
    PullRecentChatReq, PullRecentChatRsp, ReadPrivateChatReq, ReadPrivateChatRsp,
};
use open_shen_types::Retcode;

use crate::contact::{self, ContactChat, ContactMessage, SERVER_CONTACT_UID};

/// The official multi caps `pull_num` at 100.
const MAX_PULL: u32 = 100;
/// Agent cap; the official `MpChatTextMaxLen` slot in the const table is not recovered.
const TEXT_MAX_CHARS: usize = 500;

/// Echo, response, then the line for the game's console, so its answer follows both.
pub(crate) fn on_private_chat(world: &mut World, ctx: &HandlerCtx, req: PrivateChatReq) {
    if req.target_uid != SERVER_CONTACT_UID.0 {
        return respond(world, ctx, Retcode::PRIVATE_CHAT_TARGET_IS_NOT_FRIEND);
    }
    let Some(Content::Text(text)) = req.content else {
        return respond(world, ctx, Retcode::PRIVATE_CHAT_CONTENT_NOT_SUPPORTED);
    };
    let text = text.trim();
    if text.is_empty() {
        return respond(world, ctx, Retcode::RPIVATE_CHAT_INVALID_CONTENT_TYPE);
    }
    if text.chars().count() > TEXT_MAX_CHARS {
        return respond(world, ctx, Retcode::PRIVATE_CHAT_CONTENT_TOO_LONG);
    }

    contact::record(world, ctx.player, ctx.uid, SERVER_CONTACT_UID, text);
    respond(world, ctx, Retcode::SUCC);
    let text = text.to_owned();
    request(world, ContactMessage { uid: ctx.uid, text });
}

fn respond(world: &mut World, ctx: &HandlerCtx, retcode: Retcode) {
    let rsp = PrivateChatRsp {
        retcode: retcode.0,
        ..PrivateChatRsp::default()
    };
    world.resource_mut::<Outbox>().respond(ctx, rsp);
}

/// The official multi takes the last `pull_num` lines and ignores `from_sequence`.
pub(crate) fn on_pull_private_chat(
    world: &mut World,
    ctx: &HandlerCtx,
    req: PullPrivateChatReq,
) -> PullPrivateChatRsp {
    if req.target_uid != SERVER_CONTACT_UID.0 {
        return PullPrivateChatRsp {
            retcode: Retcode::PRIVATE_CHAT_TARGET_IS_NOT_FRIEND.0,
            ..PullPrivateChatRsp::default()
        };
    }

    let count = req.pull_num.min(MAX_PULL) as usize;
    PullPrivateChatRsp {
        chat_info: contact_lines(world, ctx.player, count),
        ..PullPrivateChatRsp::default()
    }
}

/// AstaPS notes the client resends it each time the chat shows until it is answered.
pub(crate) fn on_read_private_chat(
    _: &mut World,
    _: &HandlerCtx,
    req: ReadPrivateChatReq,
) -> ReadPrivateChatRsp {
    let retcode = if req.target_uid == SERVER_CONTACT_UID.0 {
        Retcode::SUCC
    } else {
        Retcode::PRIVATE_CHAT_READ_NOT_FRIEND
    };

    ReadPrivateChatRsp {
        retcode: retcode.0,
        ..ReadPrivateChatRsp::default()
    }
}

pub(crate) fn on_pull_recent_chat(
    world: &mut World,
    ctx: &HandlerCtx,
    _: PullRecentChatReq,
) -> PullRecentChatRsp {
    PullRecentChatRsp {
        chat_info: contact_lines(world, ctx.player, 1),
        ..PullRecentChatRsp::default()
    }
}

fn contact_lines(world: &World, player: Entity, count: usize) -> Vec<ChatInfo> {
    world
        .get::<ContactChat>(player)
        .map(|chat| chat.last(count))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::PrivateChatNotify;
    use open_shen_proto::{Command, MessageKind, Packet};
    use open_shen_types::{ClientSeq, Uid};

    use super::*;
    use crate::contact::tests::{UID, text, world_with_player};

    #[derive(Resource, Default)]
    struct Pushed(Vec<ContactMessage>);

    const CAPTURE: Plugin = Plugin {
        name: "test-capture",
        api: 1,
        build: |r| {
            r.on_intent::<ContactMessage>(|world, message| {
                world.get_resource_or_init::<Pushed>().0.push(message);
            });
        },
    };

    fn ctx(player: Entity) -> HandlerCtx {
        HandlerCtx {
            uid: UID,
            player,
            client_seq: ClientSeq(7),
            sent_ms: None,
        }
    }

    fn say(target: Uid, content: Content) -> PrivateChatReq {
        PrivateChatReq {
            target_uid: target.0,
            content: Some(content),
            ..PrivateChatReq::default()
        }
    }

    fn pushed(world: &mut World) -> Vec<ContactMessage> {
        let mut registrar = Registrar::new();
        registrar.add(CAPTURE);
        let registry = registrar.finish().unwrap();
        let limits = SettleLimits::default();
        settle(world, registry.routes(), &mut Schedule::default(), limits);
        world.remove_resource::<Pushed>().unwrap_or_default().0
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

    #[test]
    fn a_chat_to_the_contact_is_echoed_answered_then_pushed() {
        let (mut world, player) = world_with_player();
        let line = say(SERVER_CONTACT_UID, Content::Text("help".to_owned()));

        on_private_chat(&mut world, &ctx(player), line);

        assert_eq!(sent(&mut world), [notify("help"), rsp(Retcode::SUCC)]);
        let message = ContactMessage {
            uid: UID,
            text: "help".to_owned(),
        };
        assert_eq!(pushed(&mut world), [message]);
        let history = world.get::<ContactChat>(player).unwrap().last(1);
        assert_eq!(
            (history[0].uid, history[0].to_uid),
            (UID.0, SERVER_CONTACT_UID.0)
        );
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
    fn a_line_past_500_characters_is_too_long_after_the_trim() {
        let (mut world, player) = world_with_player();
        let longest = format!("  {}  ", "é".repeat(500));
        let too_long = "é".repeat(501);

        let longest = say(SERVER_CONTACT_UID, Content::Text(longest));
        on_private_chat(&mut world, &ctx(player), longest);
        let too_long = say(SERVER_CONTACT_UID, Content::Text(too_long));
        on_private_chat(&mut world, &ctx(player), too_long);

        let refused = rsp(Retcode::PRIVATE_CHAT_CONTENT_TOO_LONG);
        let expected = [notify(&"é".repeat(500)), rsp(Retcode::SUCC), refused];
        assert_eq!(sent(&mut world), expected);
        assert_eq!(pushed(&mut world).len(), 1);
        assert_eq!(world.get::<ContactChat>(player).unwrap().last(2).len(), 1);
    }

    #[test]
    fn reading_the_contacts_chat_succeeds_and_another_uid_is_not_a_friend() {
        let (mut world, player) = world_with_player();
        let read = |target: Uid| ReadPrivateChatReq {
            target_uid: target.0,
            ..ReadPrivateChatReq::default()
        };

        let contact = on_read_private_chat(&mut world, &ctx(player), read(SERVER_CONTACT_UID));
        let other = on_read_private_chat(&mut world, &ctx(player), read(Uid(100_000_002)));

        assert_eq!(contact.retcode, Retcode::SUCC.0);
        assert_eq!(other.retcode, Retcode::PRIVATE_CHAT_READ_NOT_FRIEND.0);
    }

    #[test]
    fn a_chat_to_another_uid_is_not_a_friend() {
        let (mut world, player) = world_with_player();
        let line = say(Uid(100_000_002), Content::Text("hi".to_owned()));

        on_private_chat(&mut world, &ctx(player), line);

        let refused = rsp(Retcode::PRIVATE_CHAT_TARGET_IS_NOT_FRIEND);
        assert_eq!(sent(&mut world), [refused]);
        assert!(pushed(&mut world).is_empty());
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
    fn pulling_the_contact_returns_its_last_lines() {
        let (mut world, player) = world_with_player();
        for n in 1..=5 {
            contact::reply(&mut world, player, &n.to_string());
        }
        let pull = |target: Uid, pull_num| PullPrivateChatReq {
            target_uid: target.0,
            pull_num,
            from_sequence: 1,
            ..PullPrivateChatReq::default()
        };

        let rsp = on_pull_private_chat(&mut world, &ctx(player), pull(SERVER_CONTACT_UID, 3));
        let other = on_pull_private_chat(&mut world, &ctx(player), pull(Uid(100_000_002), 3));

        let texts: Vec<_> = rsp.chat_info.iter().map(text).collect();
        assert_eq!((rsp.retcode, texts), (Retcode::SUCC.0, vec!["3", "4", "5"]));
        let not_friend = Retcode::PRIVATE_CHAT_TARGET_IS_NOT_FRIEND.0;
        assert_eq!((other.retcode, other.chat_info.len()), (not_friend, 0));
    }

    #[test]
    fn the_recent_list_carries_the_contacts_last_line() {
        let (mut world, player) = world_with_player();
        let empty = on_pull_recent_chat(&mut world, &ctx(player), PullRecentChatReq::default());
        contact::reply(&mut world, player, "first");
        contact::reply(&mut world, player, "second");

        let recent = on_pull_recent_chat(&mut world, &ctx(player), PullRecentChatReq::default());

        assert!(empty.chat_info.is_empty());
        let texts: Vec<_> = recent.chat_info.iter().map(text).collect();
        assert_eq!(texts, ["second"]);
    }
}
