use std::sync::atomic::AtomicU32;

use open_shen_ecs::prelude::{
    Handler, HandlerCtx, LastPing, Outbox, PlayerIndex, PlayerRtt, WallClock,
};
#[cfg(feature = "plugins")]
use open_shen_plugin_host::Kept;
use open_shen_proto::Packet;
use tracing::{debug, warn};

use super::InboundPacket;
use super::stats::{DropReason, count_dropped, throttle};
use super::task::WorldTask;

impl WorldTask {
    /// Runs the handler and settles, so a request's response lands after everything it caused.
    pub(super) fn dispatch(&mut self, input: InboundPacket) {
        static DECODE_FAILURES: AtomicU32 = AtomicU32::new(0);
        static UNHANDLED: AtomicU32 = AtomicU32::new(0);
        let kind = input.kind;
        let Some(player) = self.parts.world.resource::<PlayerIndex>().get(input.uid) else {
            debug!(
                "{} for a player no longer in this world, dropped",
                kind.name()
            );
            return;
        };

        // Before the decode: an unhandled or undecodable packet still counts.
        let now = self.parts.world.resource::<WallClock>().now();
        self.parts.world.entity_mut(player).insert(LastPing(now));

        #[cfg(feature = "plugins")]
        let replaced = match self.hook_inbound(&input) {
            Kept::Dropped => {
                // The hooks that dropped it may have raised events.
                self.settle();
                return;
            }
            Kept::Passed => None,
            Kept::Replaced(packet) => Some(packet),
        };
        #[cfg(not(feature = "plugins"))]
        let replaced = None;

        // The gate encoded these bytes from a `Packet`; a failure means the builds disagree.
        let decoded = replaced.map_or_else(|| Packet::decode_base(kind, &input.body), Ok);
        let packet = match decoded {
            Ok(packet) => packet,
            Err(error) => {
                count_dropped(DropReason::Decode);
                if let Some(count) = throttle(&DECODE_FAILURES) {
                    warn!("{} failed to decode ({count} so far): {error}", kind.name());
                }
                return;
            }
        };

        let Some(handler) = self.env.registry.handler(kind) else {
            if let Some(count) = throttle(&UNHANDLED) {
                debug!("no handler for {} ({count} unhandled so far)", kind.name());
            }
            return;
        };

        if let Some(rtt_ms) = input.rtt_ms {
            self.parts
                .world
                .entity_mut(player)
                .insert(PlayerRtt(rtt_ms));
        }

        let ctx = HandlerCtx {
            uid: input.uid,
            player,
            client_seq: input.client_seq,
            sent_ms: input.sent_ms,
        };

        let response = match handler {
            Handler::Notify(notify) => {
                notify(&mut self.parts.world, &ctx, packet);
                None
            }
            Handler::Request(request) => Some(request(&mut self.parts.world, &ctx, packet)),
        };

        self.settle();
        if let Some(response) = response {
            let mut outbox = self.parts.world.resource_mut::<Outbox>();
            outbox.respond_packet(&ctx, response);
        }
    }

    #[cfg(feature = "plugins")]
    fn hook_inbound(&mut self, input: &InboundPacket) -> Kept {
        let Some(plugins) = &self.env.plugins else {
            return Kept::Passed;
        };

        let world = &mut self.parts.world;
        let (uid, kind, body) = (input.uid, input.kind, &input.body);
        crate::plugin::inbound(world, plugins, uid, kind, body, input.injected_by)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bytes::Bytes;
    use open_shen_ecs::prelude::{
        Event, LastPing, Recipient, Registrar, Registry, Resource, WallClock, World, emit, send,
        spawn_player,
    };
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::{PingReq, PingRsp, PlayerTimeNotify, ServerTimeNotify};
    use open_shen_transport::tunnel::{ClientSeq, OutFrame, TunnelEvent};
    use open_shen_types::Uid;
    use tokio::time::Instant;

    use super::*;
    use crate::runtime::WorldHandle;
    use crate::runtime::testing::{Link, big, env, in_world, spawn_reader, within};

    #[derive(Debug)]
    struct Pinged(Uid);

    impl Event for Pinged {}

    #[derive(Resource, Default)]
    struct Handled(u32);

    fn ping(world: &mut World, ctx: &HandlerCtx, request: PingReq) -> PingRsp {
        world.resource_mut::<Handled>().0 += 1;
        let notify = ServerTimeNotify { server_time: 1, ..Default::default() };
        send(world, Recipient::Player(ctx.uid), notify);
        emit(world, Pinged(ctx.uid));

        PingRsp { seq: request.seq, ..Default::default() }
    }

    fn pinged(world: &mut World, event: &Pinged) {
        send(
            world,
            Recipient::Player(event.0),
            PlayerTimeNotify::default(),
        );
    }

    fn registry() -> Registry {
        let mut registrar = Registrar::new();
        registrar.init_world(|world, _| {
            world.init_resource::<Handled>();
        });

        registrar.on_request(ping);
        registrar.on_event(pinged);

        registrar.finish().unwrap()
    }

    fn request(seq: u32) -> OutFrame {
        let ping = PingReq { seq, ..Default::default() };
        OutFrame::encode(&ping.into(), ClientSeq(seq))
    }

    fn inbound(uid: u32, kind: MessageKind, body: Vec<u8>) -> InboundPacket {
        InboundPacket {
            uid: Uid(uid),
            client_seq: ClientSeq(1),
            sent_ms: None,
            rtt_ms: None,
            kind,
            body: Bytes::from(body),
            received: Instant::now(),
            #[cfg(feature = "plugins")]
            injected_by: None,
        }
    }

    async fn handled(world: &WorldHandle) -> u32 {
        world
            .run(|cx| cx.world.resource::<Handled>().0)
            .await
            .unwrap()
    }

    fn kind_and_seq(event: TunnelEvent) -> (MessageKind, ClientSeq) {
        match event {
            TunnelEvent::Frame { kind, client_seq, .. } => (kind, client_seq),
            other => panic!("expected a frame, got {other:?}"),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_response_is_flushed_after_the_notifies_its_request_caused() {
        let env = env(registry());
        let mut link = Link::new().await;
        let (mut gate, game_end) = link.gate(2).await;
        let reader = spawn_reader(game_end, &env);
        in_world(&env, &gate, 7, 10001).await;

        gate.send(7, &[request(5)]);
        let kinds = [
            kind_and_seq(gate.next().await).0,
            kind_and_seq(gate.next().await).0,
            kind_and_seq(gate.next().await).0,
        ];
        assert_eq!(
            kinds,
            [
                MessageKind::ServerTimeNotify,
                MessageKind::PlayerTimeNotify,
                MessageKind::PingRsp
            ]
        );
        env.shutdown.cancel();
        within(reader).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_response_carries_its_request_client_seq() {
        let env = env(registry());
        let mut link = Link::new().await;
        let (mut gate, game_end) = link.gate(2).await;
        let reader = spawn_reader(game_end, &env);
        in_world(&env, &gate, 7, 10001).await;

        gate.send(7, &[request(42)]);
        let mut response = None;
        for _ in 0..3 {
            let (kind, client_seq) = kind_and_seq(gate.next().await);
            if kind == MessageKind::PingRsp {
                response = Some(client_seq);
            } else {
                assert_eq!(client_seq, ClientSeq::NONE);
            }
        }

        assert_eq!(response, Some(ClientSeq(42)));
        env.shutdown.cancel();
        within(reader).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_packet_for_a_player_not_in_the_world_is_dropped() {
        let env = env(registry());
        let world = env.directory.get_or_start(big(1), &env);
        let mut body = Vec::new();
        Packet::from(PingReq::default()).encode_base(&mut body);
        world
            .try_packet(inbound(2, MessageKind::PingReq, body))
            .unwrap();
        assert_eq!(handled(&world).await, 0);
    }

    #[tokio::test(start_paused = true)]
    async fn an_unhandled_kind_is_dropped_without_a_response() {
        let env = env(registry());
        let mut link = Link::new().await;
        let (mut gate, game_end) = link.gate(2).await;
        let reader = spawn_reader(game_end, &env);
        let world = in_world(&env, &gate, 7, 10001).await;

        let unhandled = OutFrame::encode(&PlayerTimeNotify::default().into(), ClientSeq(1));
        gate.send(7, &[unhandled, request(2)]);
        let first = kind_and_seq(gate.next().await);
        assert_eq!(first, (MessageKind::ServerTimeNotify, ClientSeq::NONE));
        let inputs = world.run(|cx| cx.stats().inputs).await.unwrap();
        assert_eq!(inputs, 2);
        env.shutdown.cancel();
        within(reader).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_body_that_fails_to_decode_is_dropped() {
        let env = env(registry());
        let world = env.directory.get_or_start(big(1), &env);
        world
            .run(|cx| {
                spawn_player(cx.world, Uid(1)).unwrap();
            })
            .await
            .unwrap();
        world
            .try_packet(inbound(1, MessageKind::PingReq, vec![0xff, 0xff, 0xff]))
            .unwrap();
        tokio::time::sleep(Duration::from_millis(1)).await;
        assert_eq!(handled(&world).await, 0);
    }

    #[tokio::test(start_paused = true)]
    async fn any_client_packet_stamps_the_last_ping_even_one_nothing_handles() {
        let env = env(registry());
        let world = env.directory.get_or_start(big(1), &env);
        world
            .run(|cx| {
                spawn_player(cx.world, Uid(1)).unwrap();
            })
            .await
            .unwrap();
        let mut body = Vec::new();
        Packet::from(PlayerTimeNotify::default()).encode_base(&mut body);

        world
            .try_packet(inbound(1, MessageKind::PlayerTimeNotify, body))
            .unwrap();

        let (last, now) = world
            .run(|cx| {
                let player = cx.world.resource::<PlayerIndex>().get(Uid(1)).unwrap();
                let last = cx.world.get::<LastPing>(player).copied();
                (last, cx.world.resource::<WallClock>().now())
            })
            .await
            .unwrap();
        assert_eq!(last, Some(LastPing(now)));
    }
}
