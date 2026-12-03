//! Typed lines and icons on the world chat channel.

use open_shen_ecs::prelude::{
    Component, Entity, HandlerCtx, Recipient, Registrar, World, WorldKind, WorldOwner, send,
};
use open_shen_player_core::basic::ChatBlock;
use open_shen_proto::game::chat_info::Content;
use open_shen_proto::game::{ChatInfo, PlayerChatCDNotify, PlayerChatReq, PlayerChatRsp};
use open_shen_types::Retcode;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::world::{WorldMode, WorldState};

use super::chat::{self, WORLD_CHANNEL};

/// Official `MpChatInterval`, slot 2 of the 7.2 `CONST_VALUE_MP_CHAT_PARAM` row.
const INTERVAL_SECS: u32 = 1;
/// Official `MpChatCheckInterval`, slot 3 of the same row.
const CHECK_WINDOW_SECS: u32 = 8;
/// Official `MpChatCheckNum`, slot 4 of the same row: one line more starts the cooldown.
const CHECK_COUNT: u32 = 8;
/// Official `MpChatCheckCD`, slot 5 of the same row.
const COOLDOWN_SECS: u32 = 60;

/// Official `SceneHandler`'s per-player flood check; runtime only, as official keeps it.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ChatPace {
    last_secs: u32,
    window_start_secs: u32,
    count: u32,
    cooldown_start_secs: u32,
}

impl ChatPace {
    fn admits(&self, now: u32) -> Result<(), Retcode> {
        if self.last_secs != 0 && now < self.last_secs.saturating_add(INTERVAL_SECS) {
            return Err(Retcode::CHAT_FREQUENTLY);
        }

        let cooldown_end = self.cooldown_start_secs.saturating_add(COOLDOWN_SECS);
        if self.cooldown_start_secs != 0 && now < cooldown_end {
            return Err(Retcode::CHAT_CD);
        }

        Ok(())
    }

    /// Counts a line sent at `now`; `Some` is the end of the cooldown it starts.
    fn record(&mut self, now: u32) -> Option<u32> {
        self.last_secs = now;
        self.count += 1;
        if self.window_start_secs == 0 {
            self.window_start_secs = now;
        }

        if now > self.window_start_secs.saturating_add(CHECK_WINDOW_SECS) {
            self.count = 1;
            self.window_start_secs = now;
            return None;
        }
        if self.count <= CHECK_COUNT {
            return None;
        }

        self.cooldown_start_secs = now;
        self.count = 0;
        self.window_start_secs = 0;

        Some(now.saturating_add(COOLDOWN_SECS))
    }
}

pub(super) fn register(r: &mut Registrar) {
    r.on_request(on_chat);
}

fn on_chat(world: &mut World, ctx: &HandlerCtx, req: PlayerChatReq) -> PlayerChatRsp {
    let retcode = match chat(world, ctx, req) {
        Ok(()) => Retcode::SUCC,
        Err(retcode) => retcode,
    };
    let chat_forbidden_endtime = match retcode {
        Retcode::CHAT_FORBIDDEN => blocked_until(world, ctx.player).unwrap_or_default(),
        _ => 0,
    };

    PlayerChatRsp {
        retcode: retcode.0,
        chat_forbidden_endtime,
        ..PlayerChatRsp::default()
    }
}

fn blocked_until(world: &World, player: Entity) -> Option<u32> {
    let block = world.get::<ChatBlock>(player)?;
    block.until(chat::now(world))
}

/// Official `onPlayerChatReq`'s checks in its order; the line and any cooldown go out first.
fn chat(world: &mut World, ctx: &HandlerCtx, req: PlayerChatReq) -> Result<(), Retcode> {
    if world.get::<ScenePresence>(ctx.player).is_none() {
        return Err(Retcode::FAIL);
    }
    // Official `HomeWorld::isInMpMode` is always true.
    let home = world
        .get_resource::<WorldOwner>()
        .is_some_and(|owner| owner.kind == WorldKind::Home);
    if !home && world.resource::<WorldState>().mode != WorldMode::Multi {
        return Err(Retcode::MP_NOT_IN_MP_MODE);
    }
    if blocked_until(world, ctx.player).is_some() {
        return Err(Retcode::CHAT_FORBIDDEN);
    }

    let mut info = req.chat_info.unwrap_or_default();
    let Some(content @ (Content::Text(_) | Content::Icon(_))) = info.content.take() else {
        return Err(Retcode::FAIL);
    };

    let mut pace = world
        .get::<ChatPace>(ctx.player)
        .copied()
        .unwrap_or_default();
    let now = chat::now(world);
    pace.admits(now)?;

    let content = match content {
        Content::Text(text) => Content::Text(checked_text(&text)?.to_owned()),
        icon => icon,
    };
    let line = ChatInfo {
        uid: ctx.uid.0,
        time: now,
        content: Some(content),
        ..info
    };
    // Another channel reaches only its members, and no extra channel is built.
    if req.channel_id == WORLD_CHANNEL {
        send(
            world,
            Recipient::World { except: None },
            chat::world_line(line),
        );
    }

    let cooldown_end = pace.record(now);
    world.entity_mut(ctx.player).insert(pace);
    if let Some(over_time) = cooldown_end {
        let notify = PlayerChatCDNotify {
            over_time,
            ..PlayerChatCDNotify::default()
        };
        send(world, Recipient::Player(ctx.uid), notify);
    }

    Ok(())
}

/// Trimmed, then official `checkStrUtf8Len`'s raw codes, which private chat maps to its own.
fn checked_text(text: &str) -> Result<&str, Retcode> {
    let text = text.trim();
    if text.is_empty() {
        return Err(Retcode::FAIL);
    }
    match open_shen_common::check_chat_text(text) {
        Ok(()) => Ok(text),
        Err(Retcode::PRIVATE_CHAT_CONTENT_TOO_LONG) => Err(Retcode::NICKNAME_TOO_LONG),
        Err(_) => Err(Retcode::NICKNAME_UTF8_ERROR),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::{PlayerIndex, WallClock};
    use open_shen_proto::Packet;
    use open_shen_proto::game::{PlayerChatNotify, chat_info};
    use open_shen_resources::{Area, ResourcePack, ResourcesConfig};
    use open_shen_types::{ClientSeq, Uid, UnixMillis};
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::world::set_mode;

    use super::*;
    use crate::coop::testing::{self, GUEST, HOST, NOW};

    fn host_and_guest(mode: WorldMode) -> World {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        testing::player(&mut world, &registry, GUEST, SceneKind::BigWorld);
        set_mode(&mut world, mode);
        testing::sent(&mut world);
        world
    }

    fn ctx(world: &World, uid: Uid) -> HandlerCtx {
        let player: Entity = world.resource::<PlayerIndex>().get(uid).unwrap();
        HandlerCtx {
            uid,
            player,
            client_seq: ClientSeq(1),
            sent_ms: None,
        }
    }

    fn request(content: Option<Content>, channel_id: u32) -> PlayerChatReq {
        let chat_info = ChatInfo {
            content,
            ..ChatInfo::default()
        };
        PlayerChatReq {
            chat_info: Some(chat_info),
            channel_id,
            ..PlayerChatReq::default()
        }
    }

    fn text(text: &str) -> PlayerChatReq {
        request(Some(Content::Text(text.to_owned())), WORLD_CHANNEL)
    }

    /// The chat from `uid` and what it queued.
    fn chat_as(world: &mut World, uid: Uid, req: PlayerChatReq) -> (Retcode, Vec<Packet>) {
        let ctx = ctx(world, uid);
        let rsp = on_chat(world, &ctx, req);
        let sent = testing::sent(world);
        let packets = sent.into_iter().map(|(_, packet)| packet).collect();
        (Retcode(rsp.retcode), packets)
    }

    fn at_secs(world: &mut World, secs: u64) {
        world
            .resource_mut::<WallClock>()
            .set(UnixMillis(secs * 1000));
    }

    fn world_line(uid: Uid, time: u32, content: Content) -> Packet {
        let chat_info = ChatInfo {
            uid: uid.0,
            time,
            content: Some(content),
            ..ChatInfo::default()
        };
        let notify = PlayerChatNotify {
            chat_info: Some(chat_info),
            channel_id: WORLD_CHANNEL,
            ..PlayerChatNotify::default()
        };
        notify.into()
    }

    #[test]
    fn a_line_reaches_every_world_player_trimmed_and_stamped_with_the_sender_and_time() {
        let mut world = host_and_guest(WorldMode::Multi);
        let ctx = ctx(&world, GUEST);

        let rsp = on_chat(&mut world, &ctx, text("  hello \n"));

        assert_eq!(Retcode(rsp.retcode), Retcode::SUCC);
        let now = u32::try_from(NOW.as_secs()).unwrap();
        let line = world_line(GUEST, now, Content::Text("hello".to_owned()));
        let everyone = Recipient::World { except: None };
        assert_eq!(testing::sent(&mut world), [(everyone, line)]);
    }

    #[test]
    fn an_icon_reaches_the_world_as_it_came() {
        let mut world = host_and_guest(WorldMode::Multi);

        let (retcode, sent) = chat_as(&mut world, HOST, request(Some(Content::Icon(7)), 0));

        assert_eq!(retcode, Retcode::SUCC);
        let now = u32::try_from(NOW.as_secs()).unwrap();
        assert_eq!(sent, [world_line(HOST, now, Content::Icon(7))]);
    }

    #[test]
    fn a_line_on_another_channel_reaches_nobody_and_is_answered_zero() {
        let mut world = host_and_guest(WorldMode::Multi);

        let req = request(Some(Content::Text("hi".to_owned())), 5);
        let (retcode, sent) = chat_as(&mut world, GUEST, req);

        assert_eq!(retcode, Retcode::SUCC);
        assert!(sent.is_empty());
    }

    #[test]
    fn a_banned_sender_is_refused_with_the_ban_end_until_it_passes() {
        let mut world = host_and_guest(WorldMode::Multi);
        at_secs(&mut world, 1000);
        let guest = ctx(&world, GUEST);
        let block = ChatBlock { end_secs: 1060 };
        world.entity_mut(guest.player).insert(block);

        let rsp = on_chat(&mut world, &guest, text("hi"));
        assert_eq!(Retcode(rsp.retcode), Retcode::CHAT_FORBIDDEN);
        assert_eq!(rsp.chat_forbidden_endtime, 1060);
        assert!(testing::sent(&mut world).is_empty());

        at_secs(&mut world, 1060);
        let rsp = on_chat(&mut world, &guest, text("hi"));
        assert_eq!(Retcode(rsp.retcode), Retcode::SUCC);
        assert_eq!(rsp.chat_forbidden_endtime, 0);
    }

    #[test]
    fn a_banned_sender_in_a_single_world_hears_not_in_mp_mode_first() {
        let mut world = host_and_guest(WorldMode::Single);
        let host = ctx(&world, HOST);
        let block = ChatBlock { end_secs: u32::MAX };
        world.entity_mut(host.player).insert(block);

        let rsp = on_chat(&mut world, &host, text("hi"));

        assert_eq!(Retcode(rsp.retcode), Retcode::MP_NOT_IN_MP_MODE);
        assert_eq!(rsp.chat_forbidden_endtime, 0);
    }

    #[test]
    fn a_world_out_of_multiplayer_refuses_with_not_in_mp_mode() {
        let mut world = host_and_guest(WorldMode::Single);

        let (retcode, sent) = chat_as(&mut world, HOST, text("hi"));

        assert_eq!(retcode, Retcode::MP_NOT_IN_MP_MODE);
        assert!(sent.is_empty());
    }

    #[test]
    fn a_home_world_counts_as_multiplayer_whatever_its_mode() {
        let mut world = host_and_guest(WorldMode::Single);
        world.insert_resource(WorldOwner {
            uid: HOST,
            kind: WorldKind::Home,
        });

        let (retcode, sent) = chat_as(&mut world, HOST, text("hi"));

        assert_eq!(retcode, Retcode::SUCC);
        assert_eq!(sent.len(), 1);
    }

    #[test]
    fn a_sender_without_a_scene_or_content_fails() {
        let mut world = host_and_guest(WorldMode::Multi);
        let hint = chat_info::SystemHint::default();

        for content in [None, Some(Content::SystemHint(hint))] {
            let (retcode, sent) = chat_as(&mut world, GUEST, request(content, 0));
            assert_eq!(retcode, Retcode::FAIL);
            assert!(sent.is_empty());
        }

        let guest = ctx(&world, GUEST).player;
        world.entity_mut(guest).remove::<ScenePresence>();
        let (retcode, _) = chat_as(&mut world, GUEST, text("hi"));
        assert_eq!(retcode, Retcode::FAIL);
    }

    #[test]
    fn text_is_checked_after_trimming_with_the_raw_utf8_codes() {
        let longest = "a".repeat(80);

        assert_eq!(checked_text(" ok "), Ok("ok"));
        assert_eq!(checked_text(&longest), Ok(longest.as_str()));
        assert_eq!(checked_text(" \t "), Err(Retcode::FAIL));
        assert_eq!(
            checked_text(&"a".repeat(81)),
            Err(Retcode::NICKNAME_TOO_LONG)
        );
        assert_eq!(checked_text("a\u{1}b"), Err(Retcode::NICKNAME_UTF8_ERROR));
        assert_eq!(
            checked_text("a\u{1f600}"),
            Err(Retcode::NICKNAME_UTF8_ERROR)
        );
    }

    #[test]
    fn a_rejected_text_sends_nothing_and_does_not_count() {
        let mut world = host_and_guest(WorldMode::Multi);

        let (retcode, sent) = chat_as(&mut world, GUEST, text("   "));
        assert_eq!(retcode, Retcode::FAIL);
        assert!(sent.is_empty());

        let (retcode, _) = chat_as(&mut world, GUEST, text("hi"));
        assert_eq!(retcode, Retcode::SUCC);
    }

    #[test]
    fn a_second_line_within_the_interval_is_too_frequent() {
        let mut world = host_and_guest(WorldMode::Multi);
        at_secs(&mut world, 1000);

        assert_eq!(chat_as(&mut world, GUEST, text("a")).0, Retcode::SUCC);
        let (retcode, sent) = chat_as(&mut world, GUEST, text("b"));
        assert_eq!(retcode, Retcode::CHAT_FREQUENTLY);
        assert!(sent.is_empty());
        assert_eq!(chat_as(&mut world, HOST, text("c")).0, Retcode::SUCC);

        at_secs(&mut world, 1001);
        assert_eq!(chat_as(&mut world, GUEST, text("d")).0, Retcode::SUCC);
    }

    #[test]
    fn the_ninth_line_in_the_window_starts_the_cooldown_and_tells_the_sender() {
        let mut world = host_and_guest(WorldMode::Multi);

        for second in 1000..1008 {
            at_secs(&mut world, second);
            let (_, sent) = chat_as(&mut world, GUEST, text("x"));
            assert_eq!(sent.len(), 1, "line at {second}");
        }
        at_secs(&mut world, 1008);
        let ctx = ctx(&world, GUEST);
        let rsp = on_chat(&mut world, &ctx, text("x"));

        assert_eq!(Retcode(rsp.retcode), Retcode::SUCC);
        let sent = testing::sent(&mut world);
        let cooldown = PlayerChatCDNotify {
            over_time: 1068,
            ..PlayerChatCDNotify::default()
        };
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[1], (Recipient::Player(GUEST), cooldown.into()));

        at_secs(&mut world, 1067);
        assert_eq!(chat_as(&mut world, GUEST, text("x")).0, Retcode::CHAT_CD);
        at_secs(&mut world, 1068);
        assert_eq!(chat_as(&mut world, GUEST, text("x")).0, Retcode::SUCC);
    }

    #[test]
    fn the_count_restarts_once_the_window_has_passed() {
        let mut pace = ChatPace::default();

        for second in 1000..1008 {
            assert_eq!(pace.record(second), None);
        }
        assert_eq!(pace.record(1009), None);
        for second in 1010..1017 {
            assert_eq!(pace.record(second), None);
        }

        assert_eq!(pace.record(1017), Some(1077));
        assert_eq!(pace.admits(1076), Err(Retcode::CHAT_CD));
        assert_eq!(pace.admits(1077), Ok(()));
    }

    #[test]
    fn the_chat_limits_match_the_7_2_mp_chat_param_row() {
        let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
            return;
        };
        let config = ResourcesConfig { path: pack.into() };
        let data = ResourcePack::load(&config, &[Area::Item]).unwrap();
        let consts = &data.item().const_values;

        let slot = |slot| consts.u32_at("CONST_VALUE_MP_CHAT_PARAM", slot);
        let max_chars = u32::try_from(open_shen_common::CHAT_TEXT_MAX_CHARS).unwrap();
        assert_eq!(slot(1), Some(max_chars));
        assert_eq!(slot(2), Some(INTERVAL_SECS));
        assert_eq!(slot(3), Some(CHECK_WINDOW_SECS));
        assert_eq!(slot(4), Some(CHECK_COUNT));
        assert_eq!(slot(5), Some(COOLDOWN_SECS));
    }
}
