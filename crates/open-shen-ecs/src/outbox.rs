use open_shen_proto::{Command, Packet};
use open_shen_types::{ClientSeq, Uid};

use crate::plugin::HandlerCtx;
use crate::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recipient {
    Player(Uid),
    Players(Vec<Uid>),
    /// Every player whose current scene is this entity when the outbox is flushed.
    Scene {
        scene: Entity,
        except: Option<Uid>,
    },
    /// Every player in this world task when the outbox is flushed.
    World {
        except: Option<Uid>,
    },
}

#[derive(Debug)]
pub struct Outbound {
    pub to: Recipient,
    pub packet: Packet,
    /// Set on responses only: by the runtime for `on_request`, or by `Outbox::respond`.
    pub client_seq: Option<ClientSeq>,
}

/// Client messages in push order.
///
/// Nothing is coalesced or reordered.
#[derive(Resource, Default, Debug)]
pub struct Outbox(Vec<Outbound>);

impl Outbox {
    pub fn send<M: Command>(&mut self, to: Recipient, message: M) {
        self.send_packet(to, message.into());
    }

    pub fn send_packet(&mut self, to: Recipient, packet: Packet) {
        self.0.push(Outbound { to, packet, client_seq: None });
    }

    /// For a handler registered with `on_notify` that must place its response itself.
    pub fn respond<M: Command>(&mut self, ctx: &HandlerCtx, message: M) {
        self.respond_packet(ctx, message.into());
    }

    /// Same, for a response another server built.
    pub fn respond_packet(&mut self, ctx: &HandlerCtx, packet: Packet) {
        self.0.push(Outbound {
            to: Recipient::Player(ctx.uid),
            packet,
            client_seq: Some(ctx.client_seq),
        });
    }

    pub fn take(&mut self) -> Vec<Outbound> {
        std::mem::take(&mut self.0)
    }

    /// What this pass has queued so far, for a change a queued packet has to carry too.
    pub fn packets_mut(&mut self) -> impl Iterator<Item = &mut Packet> {
        self.0.iter_mut().map(|entry| &mut entry.packet)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Drops every entry pushed after the first `len`, to roll back a failed login.
    pub fn truncate(&mut self, len: usize) {
        self.0.truncate(len);
    }
}

pub fn send<M: Command>(world: &mut World, to: Recipient, message: M) {
    world.resource_mut::<Outbox>().send(to, message);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{PingRsp, PlayerTimeNotify, ServerTimeNotify};

    use super::*;

    fn time(server_time: u64) -> ServerTimeNotify {
        ServerTimeNotify { server_time, ..Default::default() }
    }

    #[test]
    fn outbox_keeps_push_order_across_recipients() {
        let mut world = World::new();
        world.init_resource::<Outbox>();
        send(&mut world, Recipient::World { except: None }, time(1));
        send(
            &mut world,
            Recipient::Player(Uid(2)),
            PlayerTimeNotify::default(),
        );
        send(
            &mut world,
            Recipient::Players(vec![Uid(1), Uid(2)]),
            time(3),
        );

        let sent = world.resource_mut::<Outbox>().take();
        let recipients: Vec<_> = sent.iter().map(|outbound| outbound.to.clone()).collect();
        assert_eq!(
            recipients,
            [
                Recipient::World { except: None },
                Recipient::Player(Uid(2)),
                Recipient::Players(vec![Uid(1), Uid(2)]),
            ]
        );
        assert_eq!(sent[0].packet, time(1).into());
        assert_eq!(sent[2].packet, time(3).into());
        assert!(sent.iter().all(|outbound| outbound.client_seq.is_none()));
    }

    #[test]
    fn take_leaves_the_outbox_empty() {
        let mut outbox = Outbox::default();
        outbox.send(Recipient::Player(Uid(1)), time(1));
        assert_eq!(outbox.take().len(), 1);
        assert!(outbox.is_empty());
        assert!(outbox.take().is_empty());
    }

    #[test]
    fn truncate_drops_only_entries_pushed_after_the_mark() {
        let mut outbox = Outbox::default();
        outbox.send(Recipient::Player(Uid(1)), time(1));
        let mark = outbox.len();
        outbox.send(Recipient::Player(Uid(1)), time(2));
        outbox.send(Recipient::Player(Uid(1)), time(3));

        outbox.truncate(mark);
        let sent = outbox.take();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].packet, time(1).into());
    }

    #[test]
    fn respond_packet_carries_the_request_client_seq() {
        let mut world = World::new();
        let ctx = HandlerCtx {
            uid: Uid(5),
            player: world.spawn_empty().id(),
            client_seq: ClientSeq(42),
            sent_ms: None,
        };

        let mut outbox = Outbox::default();
        outbox.respond_packet(&ctx, PingRsp::default().into());
        outbox.respond(&ctx, PingRsp::default());

        for outbound in outbox.take() {
            assert_eq!(outbound.to, Recipient::Player(Uid(5)));
            assert_eq!(outbound.client_seq, Some(ClientSeq(42)));
            assert_eq!(outbound.packet, PingRsp::default().into());
        }
    }
}
