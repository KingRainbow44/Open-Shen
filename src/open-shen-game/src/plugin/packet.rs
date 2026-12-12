//! Packet hooks at dispatch and flush, and the packets a plugin sends or injects.

use bytes::Bytes;
use open_shen_ecs::prelude::{Outbox, Recipient, World};
use open_shen_plugin_host::wit::packets::{Direction, PacketTarget};
use open_shen_plugin_host::wit::types::HostError;
use open_shen_plugin_host::{Hooked, Kept};
use open_shen_proto::{MessageKind, Packet};
use open_shen_transport::tunnel::{ClientSeq, OutFrame};
use open_shen_types::Uid;
use tokio::time::Instant;

use super::GamePlugins;
use super::reads::{player_of, with_world};
use super::world::{self, PluginWorld};
use crate::runtime::{InboundError, InboundPacket};

/// Runs the to-server hooks on a packet from `uid`, but not those of the plugin injecting it.
pub(crate) fn inbound(
    world: &mut World,
    plugins: &GamePlugins,
    uid: Uid,
    kind: MessageKind,
    body: &[u8],
    injected_by: Option<usize>,
) -> Kept {
    let routing = plugins.routing();
    let hooks = &routing.to_server;
    if !hooks.hears(kind) {
        return Kept::Passed;
    }

    let target = PacketTarget::Player(uid.0);
    hooks.run(kind, body, Some(uid.0), injected_by, |plugin, current| {
        let action = world::call(world, plugin, |instance| {
            instance.on_packet(Direction::ToServer, &target, kind, current)
        })?;

        Some(plugins.host.plugins()[plugin].accepted(kind, action))
    })
}

/// Runs the to-client hooks on one encoded entry.
///
/// A rewrite goes to every receiver left; a drop empties `receivers`.
pub(crate) fn outbound(
    world: &mut World,
    plugins: &GamePlugins,
    frame: &mut OutFrame,
    receivers: &mut Vec<Uid>,
) {
    let kind = frame.kind;
    let routing = plugins.routing();
    if !routing.to_client.hears(kind) {
        return;
    }

    for &plugin in routing.to_client.plugins(kind) {
        if receivers.is_empty() {
            return;
        }

        let target = match receivers.as_slice() {
            [uid] => PacketTarget::Player(uid.0),
            uids => PacketTarget::Players(uids.iter().map(|uid| uid.0).collect()),
        };
        let called = world::call(world, plugin, |instance| {
            instance.on_packet(Direction::ToClient, &target, kind, &frame.body)
        });
        let Some(action) = called else {
            continue;
        };

        match plugins.host.plugins()[plugin].accepted(kind, action) {
            Hooked::Pass => {}
            Hooked::Drop => receivers.clear(),
            Hooked::Exclude(uids) => receivers.retain(|uid| !uids.contains(&uid.0)),
            Hooked::Replace { body, .. } => frame.body = body,
        }
    }
}

/// `packets.send-to-client`: onto the world's outbox, after what the world already queued.
///
/// Every receiver must be in the calling world, as for `inject-from-client`.
pub(super) fn send_to_client(target: PacketTarget, packet: Packet) -> Result<(), HostError> {
    let (to, uids) = match target {
        PacketTarget::Player(uid) => (Recipient::Player(Uid(uid)), vec![uid]),
        PacketTarget::Players(uids) => {
            let to = Recipient::Players(uids.iter().copied().map(Uid).collect());
            (to, uids)
        }
        PacketTarget::Session(_) => return Err(no_sessions()),
    };

    with_world(|world, _| {
        for uid in uids {
            player_of(world, uid)?;
        }

        world.resource_mut::<Outbox>().send_packet(to, packet);
        Ok(())
    })
}

/// `packets.inject-from-client`: queued as the player's own input, the other plugins' hooks too.
pub(super) fn inject_from_client(
    target: PacketTarget,
    kind: MessageKind,
    body: Bytes,
) -> Result<(), HostError> {
    let uid = match target {
        PacketTarget::Player(uid) => uid,
        PacketTarget::Players(_) => {
            let why = "a client packet comes from one player";
            return Err(HostError::InvalidArgument(why.into()));
        }
        PacketTarget::Session(_) => return Err(no_sessions()),
    };

    with_world(|world, plugin| {
        player_of(world, uid)?;
        let packet = InboundPacket {
            uid: Uid(uid),
            client_seq: ClientSeq::NONE,
            sent_ms: None,
            rtt_ms: None,
            kind,
            body,
            received: Instant::now(),
            injected_by: Some(plugin),
        };

        let inputs = world.resource::<PluginWorld>().inputs();
        inputs.try_packet(packet).map_err(|error| match error {
            InboundError::Full => HostError::LimitReached("the world's input queue".into()),
            InboundError::Gone => HostError::Unavailable("the world has stopped".into()),
        })
    })
}

fn no_sessions() -> HostError {
    HostError::InvalidArgument("a game knows players, not gate sessions".into())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use open_shen_ecs::prelude::{Outbound, Registry, spawn_player};
    use open_shen_proto::game::{PingReq, PrivateChatNotify, ServerAnnounceNotify};

    use super::*;
    use crate::plugin::reads::scoped;
    use crate::plugin::testing::{Fixtures, NOTHING, world, world_with_inputs};
    use crate::runtime::testing::Link;
    use crate::runtime::{WorldInput, flush_group};

    const READ_CHAT: &str = "packet.read.private_chat_notify";
    const WRITE_CHAT: &str = "packet.write.private_chat_notify";
    const WRITE_ANNOUNCE: &str = "packet.write.server_announce_notify";
    const WRITE_PING: &str = "packet.write.ping_req";
    const WRITE_PING_RSP: &str = "packet.write.ping_rsp";
    const UID: Uid = Uid(10_001);

    fn uids(uids: &[u32]) -> Vec<Uid> {
        uids.iter().copied().map(Uid).collect()
    }

    fn frame(packet: impl Into<Packet>) -> OutFrame {
        OutFrame::encode(&packet.into(), ClientSeq::NONE)
    }

    fn encoded(packet: impl Into<Packet>) -> Vec<u8> {
        let mut body = Vec::new();
        packet.into().encode_base(&mut body);
        body
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn plugins(fixtures: &Fixtures) -> (Arc<GamePlugins>, World, Arc<Registry>) {
        let plugins = fixtures.load();
        let (world, registry) = world(&plugins, NOTHING);
        (plugins, world, registry)
    }

    #[test]
    fn an_outbound_rewrite_reaches_every_receiver_of_the_entry() {
        let notify = ServerAnnounceNotify {
            announce_data_list: vec![Default::default()],
            ..Default::default()
        };
        let rewrite = encoded(notify);
        let rules = format!("replace server_announce_notify {}", hex(&rewrite));
        let fixtures = Fixtures::new("packet-rewrite")
            .add("packet_rules", "packet_rules", &[WRITE_ANNOUNCE], 0)
            .configured("packet_rules", &rules);
        let (plugins, mut world, _) = plugins(&fixtures);
        let mut sent = frame(ServerAnnounceNotify::default());
        let mut receivers = uids(&[10_001, 10_002]);

        outbound(&mut world, &plugins, &mut sent, &mut receivers);

        assert_eq!(&sent.body[..], &rewrite[..]);
        assert_eq!(receivers, uids(&[10_001, 10_002]));
    }

    #[test]
    fn exclude_removes_only_the_named_receivers() {
        let fixtures = Fixtures::new("packet-exclude")
            .add("do_not_disturb", "do_not_disturb", &[WRITE_CHAT], 0)
            .configured("do_not_disturb", "10002\n10009");
        let (plugins, mut world, _) = plugins(&fixtures);
        let mut sent = frame(PrivateChatNotify::default());
        let body = sent.body.clone();
        let mut receivers = uids(&[10_001, 10_002, 10_003]);

        outbound(&mut world, &plugins, &mut sent, &mut receivers);

        assert_eq!(receivers, uids(&[10_001, 10_003]));
        assert_eq!(sent.body, body);
    }

    #[test]
    fn a_read_only_plugin_cannot_drop_a_packet() {
        let fixtures = Fixtures::new("packet-read-only")
            .add("packet_rules", "packet_rules", &[READ_CHAT], 0)
            .configured("packet_rules", "drop private_chat_notify");
        let (plugins, mut world, _) = plugins(&fixtures);
        let mut sent = frame(PrivateChatNotify::default());
        let mut receivers = uids(&[10_001]);

        outbound(&mut world, &plugins, &mut sent, &mut receivers);

        assert_eq!(receivers, uids(&[10_001]));
    }

    #[test]
    fn a_drop_stops_a_client_packet_before_its_handler() {
        let fixtures = Fixtures::new("packet-drop")
            .add("packet_rules", "packet_rules", &[WRITE_PING], 0)
            .configured("packet_rules", "drop ping_req");
        let (plugins, mut world, _) = plugins(&fixtures);
        let body = encoded(PingReq::default());

        let dropped = inbound(&mut world, &plugins, UID, MessageKind::PingReq, &body, None);
        let passed = inbound(&mut world, &plugins, UID, MessageKind::PingRsp, &[], None);

        assert!(matches!(dropped, Kept::Dropped));
        assert!(matches!(passed, Kept::Passed));
    }

    #[test]
    fn send_to_client_reaches_only_players_in_the_calling_world() {
        let fixtures = Fixtures::new("packet-send-stranger").add("noop", "noop", &[], 0);
        let (_plugins, mut world, _) = plugins(&fixtures);
        spawn_player(&mut world, UID).unwrap();
        let announce = || Packet::from(ServerAnnounceNotify::default());

        let sent = scoped(&mut world, 0, || {
            [
                send_to_client(PacketTarget::Player(10_009), announce()),
                send_to_client(PacketTarget::Players(vec![UID.0, 10_009]), announce()),
                send_to_client(PacketTarget::Player(UID.0), announce()),
            ]
        });

        let [stranger, one_stranger, player] = sent;
        assert!(matches!(stranger, Err(HostError::NotFound)), "{stranger:?}");
        assert!(
            matches!(one_stranger, Err(HostError::NotFound)),
            "{one_stranger:?}"
        );
        assert!(player.is_ok());
        assert_eq!(world.resource_mut::<Outbox>().take().len(), 1);
    }

    #[cfg(feature = "feature-social")]
    #[test]
    fn the_host_knows_the_server_contact_by_its_uid() {
        use open_shen_feature_social::chat::contact::SERVER_CONTACT_UID;
        use open_shen_proto::game::PrivateChatReq;

        let line = PrivateChatReq {
            target_uid: SERVER_CONTACT_UID.0,
            ..PrivateChatReq::default()
        };

        assert!(open_shen_plugin_host::runs_commands(&line.into()));
    }

    #[test]
    fn send_to_client_queues_behind_what_the_world_already_sent() {
        let fixtures = Fixtures::new("packet-send").add("noop", "noop", &[], 0);
        let (_plugins, mut world, _) = plugins(&fixtures);
        spawn_player(&mut world, Uid(10_001)).unwrap();
        spawn_player(&mut world, Uid(10_002)).unwrap();
        world
            .resource_mut::<Outbox>()
            .send(Recipient::Player(Uid(10_001)), PingReq::default());

        let sent = scoped(&mut world, 0, || {
            let players = PacketTarget::Players(vec![10_001, 10_002]);
            send_to_client(players, ServerAnnounceNotify::default().into())
        });

        assert!(sent.is_ok());
        let queued = world.resource_mut::<Outbox>().take();
        let kinds: Vec<MessageKind> = queued.iter().map(|entry| entry.packet.kind()).collect();
        assert_eq!(
            kinds,
            [MessageKind::PingReq, MessageKind::ServerAnnounceNotify]
        );
        assert_eq!(queued[1].to, Recipient::Players(uids(&[10_001, 10_002])));
    }

    #[test]
    fn inject_from_client_queues_the_packet_as_the_players_own_input() {
        let fixtures = Fixtures::new("packet-inject").add("noop", "noop", &[], 0);
        let plugins = fixtures.load();
        let (mut world, _registry, mut inputs) = world_with_inputs(&plugins);
        spawn_player(&mut world, Uid(10_001)).unwrap();
        let body = Bytes::from(encoded(PingReq::default()));
        let kind = MessageKind::PingReq;

        let injected = scoped(&mut world, 0, || {
            let stranger = inject_from_client(PacketTarget::Player(10_009), kind, body.clone());
            let players =
                inject_from_client(PacketTarget::Players(vec![10_001]), kind, body.clone());
            let injected = inject_from_client(PacketTarget::Player(10_001), kind, body.clone());
            [stranger, players, injected]
        });

        let [stranger, players, injected] = injected;
        assert!(matches!(stranger, Err(HostError::NotFound)));
        assert!(matches!(players, Err(HostError::InvalidArgument(_))));
        assert!(injected.is_ok());
        let Ok(WorldInput::Packet(packet)) = inputs.try_recv() else {
            panic!("the injected packet is queued");
        };
        assert_eq!(
            (packet.uid, packet.kind, packet.body, packet.injected_by),
            (Uid(10_001), kind, body, Some(0))
        );
    }

    #[test]
    fn each_hook_sees_the_rewrite_before_it_and_the_last_rewrite_wins() {
        let ping = |seq| encoded(PingReq { seq, ..PingReq::default() });
        let (first, second) = (hex(&ping(1)), hex(&ping(2)));
        let chain = |test: &str, second_rule: String| {
            Fixtures::new(test)
                .add("first", "packet_rules", &[WRITE_PING], 10)
                .configured("first", &format!("replace ping_req {first}"))
                .add("second", "packet_rules", &[WRITE_PING], 0)
                .configured("second", &second_rule)
        };
        let rewrites = chain(
            "packet-chain-rewrites",
            format!("replace ping_req {second}"),
        );
        let drops = chain("packet-chain-drops", format!("drop ping_req {first}"));
        let (rewrites, mut rewritten_world, _) = plugins(&rewrites);
        let (drops, mut dropped_world, _) = plugins(&drops);
        let kind = MessageKind::PingReq;

        let rewritten = inbound(&mut rewritten_world, &rewrites, UID, kind, &ping(0), None);
        let dropped = inbound(&mut dropped_world, &drops, UID, kind, &ping(0), None);

        let Kept::Replaced(Packet::PingReq(rewritten)) = rewritten else {
            panic!("{rewritten:?}");
        };
        assert_eq!(rewritten.seq, 2);
        assert!(matches!(dropped, Kept::Dropped));
    }

    #[test]
    fn an_injection_skips_its_injectors_hooks_and_meets_the_others() {
        let injected = encoded(PingReq { seq: 7, ..PingReq::default() });
        let fixtures = Fixtures::new("packet-inject-hooks")
            .add("injector", "packet_rules", &[WRITE_PING], 10)
            .configured(
                "injector",
                &format!("inject ping_req ping_req {}", hex(&injected)),
            )
            .add("dropper", "packet_rules", &[WRITE_PING], 0)
            .configured("dropper", &format!("drop ping_req {}", hex(&injected)));
        let plugins = fixtures.load();
        let (mut world, _registry, mut inputs) = world_with_inputs(&plugins);
        spawn_player(&mut world, UID).unwrap();
        let kind = MessageKind::PingReq;

        let passed = inbound(
            &mut world,
            &plugins,
            UID,
            kind,
            &encoded(PingReq::default()),
            None,
        );
        let Ok(WorldInput::Packet(packet)) = inputs.try_recv() else {
            panic!("the injector's hook injected a packet");
        };
        let dropped = inbound(
            &mut world,
            &plugins,
            UID,
            kind,
            &packet.body,
            packet.injected_by,
        );

        assert!(matches!(passed, Kept::Passed));
        assert_eq!(
            (packet.injected_by, &packet.body[..]),
            (Some(0), &injected[..])
        );
        assert!(matches!(dropped, Kept::Dropped));
        assert!(
            inputs.try_recv().is_err(),
            "the injector never hooked its own packet"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn what_a_to_client_hook_sends_leaves_in_the_same_flush() {
        let fixtures = Fixtures::new("packet-flush-send")
            .add("echo", "packet_rules", &[WRITE_ANNOUNCE, WRITE_PING_RSP], 0)
            .configured("echo", "send server_announce_notify ping_rsp");
        let (_plugins, mut world, _) = plugins(&fixtures);
        spawn_player(&mut world, UID).unwrap();
        let mut link = Link::new().await;
        let (gate, game_end) = link.gate(2).await;
        let attached = HashMap::from([(UID, gate.session_ref(1, &game_end))]);
        let announce = Outbound {
            to: Recipient::Player(UID),
            packet: ServerAnnounceNotify::default().into(),
            client_seq: None,
        };

        let (batches, _) = flush_group(&mut world, &attached, vec![announce]);

        let entries = batches.iter().flat_map(|batch| &batch.entries);
        let kinds: Vec<MessageKind> = entries.map(|(frame, _)| frame.kind).collect();
        assert_eq!(
            kinds,
            [MessageKind::ServerAnnounceNotify, MessageKind::PingRsp]
        );
    }
}
