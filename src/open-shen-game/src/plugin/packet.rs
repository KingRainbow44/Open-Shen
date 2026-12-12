//! Packet hooks at dispatch and flush, and the packets a plugin sends or injects.

use std::collections::HashMap;
use std::sync::atomic::AtomicU32;

use bytes::Bytes;
use open_shen_ecs::prelude::{Outbox, Recipient, World};
use open_shen_plugin_host::wit::packets::{Direction, PacketAction, PacketTarget};
use open_shen_plugin_host::wit::types::HostError;
use open_shen_plugin_host::{Hooked, KindSet, Registrations};
use open_shen_proto::{MessageKind, Packet};
use open_shen_transport::tunnel::{ClientSeq, OutFrame};
use open_shen_types::Uid;
use tokio::time::Instant;
use tracing::warn;

use super::GamePlugins;
use super::reads::{player_of, with_world};
use super::world::{self, PluginWorld};
use crate::runtime::{InboundError, InboundPacket, throttle};

/// The plugins hooking one direction: every kind one of them hears, then who, by priority.
#[derive(Default)]
pub(super) struct Hooks {
    heard: KindSet,
    plugins: HashMap<MessageKind, Vec<usize>>,
}

/// What the to-server hooks left of a client packet.
pub(crate) enum Inbound {
    Passed,
    Dropped,
    Replaced(Packet),
}

impl Hooks {
    /// `registrations` by plugin index, highest priority first.
    pub(super) fn new(registrations: &[Registrations], direction: Direction) -> Self {
        let mut hooks = Self::default();
        for (plugin, registration) in registrations.iter().enumerate() {
            let hooked = registration.packet_hooks().iter();
            for hook in hooked.filter(|hook| hook.direction == direction) {
                hooks.heard.insert(hook.kind);
                hooks.plugins.entry(hook.kind).or_default().push(plugin);
            }
        }

        hooks
    }

    fn plugins(&self, kind: MessageKind) -> &[usize] {
        self.plugins.get(&kind).map_or(&[], Vec::as_slice)
    }
}

/// Runs the to-server hooks on a packet from `uid`, each seeing the last one's rewrite.
pub(crate) fn inbound(
    world: &mut World,
    plugins: &GamePlugins,
    uid: Uid,
    kind: MessageKind,
    body: &[u8],
) -> Inbound {
    if !plugins.to_server.heard.contains(kind) {
        return Inbound::Passed;
    }

    let target = PacketTarget::Player(uid.0);
    let mut replaced: Option<(Packet, Bytes)> = None;
    for &plugin in plugins.to_server.plugins(kind) {
        let current = replaced.as_ref().map_or(body, |(_, body)| body);
        let called = world::call(world, plugin, |instance| {
            instance.on_packet(Direction::ToServer, &target, kind, current)
        });
        let Some(action) = called else {
            continue;
        };

        match accepted(plugins, plugin, kind, action) {
            Hooked::Pass => {}
            Hooked::Drop => return Inbound::Dropped,
            Hooked::Exclude(uids) if uids.contains(&uid.0) => return Inbound::Dropped,
            Hooked::Exclude(_) => {}
            Hooked::Replace { packet, body } => replaced = Some((packet, body)),
        }
    }

    match replaced {
        Some((packet, _)) => Inbound::Replaced(packet),
        None => Inbound::Passed,
    }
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
    if !plugins.to_client.heard.contains(kind) {
        return;
    }

    for &plugin in plugins.to_client.plugins(kind) {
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

        match accepted(plugins, plugin, kind, action) {
            Hooked::Pass => {}
            Hooked::Drop => receivers.clear(),
            Hooked::Exclude(uids) => receivers.retain(|uid| !uids.contains(&uid.0)),
            Hooked::Replace { body, .. } => frame.body = body,
        }
    }
}

/// The hook's answer, or a pass when its plugin may not give that answer.
fn accepted(
    plugins: &GamePlugins,
    plugin: usize,
    kind: MessageKind,
    action: PacketAction,
) -> Hooked {
    static REFUSED: AtomicU32 = AtomicU32::new(0);
    let loaded = &plugins.host.plugins()[plugin];

    loaded.accept(kind, action).unwrap_or_else(|refused| {
        if let Some(count) = throttle(&REFUSED) {
            let id = loaded.id();
            warn!(plugin = %id, "passed {} unchanged ({count} so far): {refused}", kind.name());
        }

        Hooked::Pass
    })
}

/// `packets.send-to-client`: onto the world's outbox, after what the world already queued.
pub(super) fn send_to_client(target: PacketTarget, packet: Packet) -> Result<(), HostError> {
    let to = match target {
        PacketTarget::Player(uid) => Recipient::Player(Uid(uid)),
        PacketTarget::Players(uids) => Recipient::Players(uids.into_iter().map(Uid).collect()),
        PacketTarget::Session(_) => return Err(no_sessions()),
    };

    with_world(|world, _| {
        world.resource_mut::<Outbox>().send_packet(to, packet);
        Ok(())
    })
}

/// `packets.inject-from-client`: queued as the player's own input, hooks and handler included.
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

    with_world(|world, _| {
        player_of(world, uid)?;
        let packet = InboundPacket {
            uid: Uid(uid),
            client_seq: ClientSeq::NONE,
            sent_ms: None,
            rtt_ms: None,
            kind,
            body,
            received: Instant::now(),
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
    use std::sync::Arc;

    use open_shen_ecs::prelude::{Registry, spawn_player};
    use open_shen_proto::game::{PingReq, PrivateChatNotify, ServerAnnounceNotify};

    use super::*;
    use crate::plugin::reads::scoped;
    use crate::plugin::testing::{Fixtures, NOTHING, world, world_with_inputs};
    use crate::runtime::WorldInput;

    const READ_CHAT: &str = "packet.read.private_chat_notify";
    const WRITE_CHAT: &str = "packet.write.private_chat_notify";
    const WRITE_ANNOUNCE: &str = "packet.write.server_announce_notify";
    const WRITE_PING: &str = "packet.write.ping_req";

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

        let dropped = inbound(
            &mut world,
            &plugins,
            Uid(10_001),
            MessageKind::PingReq,
            &body,
        );
        let passed = inbound(&mut world, &plugins, Uid(10_001), MessageKind::PingRsp, &[]);

        assert!(matches!(dropped, Inbound::Dropped));
        assert!(matches!(passed, Inbound::Passed));
    }

    #[test]
    fn send_to_client_queues_behind_what_the_world_already_sent() {
        let fixtures = Fixtures::new("packet-send").add("noop", "noop", &[], 0);
        let (_plugins, mut world, _) = plugins(&fixtures);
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
            (packet.uid, packet.kind, packet.body),
            (Uid(10_001), kind, body)
        );
    }
}
