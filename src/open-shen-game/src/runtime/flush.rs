use std::collections::HashMap;
use std::sync::atomic::AtomicU32;

#[cfg(feature = "plugins")]
use open_shen_ecs::prelude::Outbox;
use open_shen_ecs::prelude::{Outbound, Recipient, World};
use open_shen_transport::ServerId;
use open_shen_transport::tunnel::{ClientSeq, OutFrame, OutboundBatch, SessionId, TunnelTx};
use open_shen_types::Uid;
use open_shen_world_scene::scene::players_in_scene;
use tracing::{debug, trace, warn};

use super::SessionRef;
use super::sessions::ReaderId;
use super::stats::{self, throttle};

/// A hook sending what another hook answers by sending can't hold a flush forever.
#[cfg(feature = "plugins")]
const HOOK_SEND_ROUNDS: u32 = 4;

/// One tunnel's share of a flush: each entry once, with the sessions on that tunnel it reaches.
pub(crate) struct GateBatch {
    pub gate: ServerId,
    pub reader: ReaderId,
    pub tunnel: TunnelTx,
    pub entries: Vec<(OutFrame, Vec<SessionId>)>,
}

/// Attached receivers of `to`, deduplicated, in the order the recipient names them.
pub(crate) fn resolve(
    world: &World,
    attached: &HashMap<Uid, SessionRef>,
    to: &Recipient,
) -> Vec<Uid> {
    let (named, except): (Vec<Uid>, Option<Uid>) = match to {
        Recipient::Player(uid) => (vec![*uid], None),
        Recipient::Players(uids) => (uids.clone(), None),
        Recipient::World { except } => (attached.keys().copied().collect(), *except),
        Recipient::Scene { scene, except } => (players_in_scene(world, *scene), *except),
    };

    let mut receivers = Vec::with_capacity(named.len());
    for uid in named {
        if Some(uid) == except || receivers.contains(&uid) {
            continue;
        }

        if !attached.contains_key(&uid) {
            trace!("dropping an entry for detached player {}", uid.0);
            continue;
        }

        receivers.push(uid);
    }

    receivers
}

/// One batch per tunnel, entries in outbox order, and the uids an oversize frame left out.
///
/// What to-client hooks send meanwhile joins the batches, up to `HOOK_SEND_ROUNDS` rounds deep.
pub(crate) fn group(
    world: &mut World,
    attached: &HashMap<Uid, SessionRef>,
    entries: Vec<Outbound>,
) -> (Vec<GateBatch>, Vec<Uid>) {
    #[cfg(feature = "plugins")]
    let plugins = crate::plugin::GamePlugins::of(world);
    #[cfg(feature = "plugins")]
    let mut rounds = 0;
    let mut oversize: Vec<Uid> = Vec::new();
    let mut batches: Vec<GateBatch> = Vec::new();
    let mut entries = entries;
    loop {
        for entry in std::mem::take(&mut entries) {
            let mut receivers = resolve(world, attached, &entry.to);
            receivers.retain(|uid| !oversize.contains(uid));
            if receivers.is_empty() {
                continue;
            }

            let client_seq = entry.client_seq.unwrap_or(ClientSeq::NONE);
            #[cfg_attr(not(feature = "plugins"), expect(unused_mut))]
            let mut frame = OutFrame::encode(&entry.packet, client_seq);
            #[cfg(feature = "plugins")]
            if let Some(plugins) = &plugins {
                crate::plugin::outbound(world, plugins, &mut frame, &mut receivers);
                if receivers.is_empty() {
                    continue;
                }
            }

            let mut touched: Vec<(usize, Vec<Uid>)> = Vec::new();
            for uid in receivers {
                let index = batch_for(&mut batches, &attached[&uid]);
                match touched.iter_mut().find(|(batch, _)| *batch == index) {
                    Some((_, uids)) => uids.push(uid),
                    None => touched.push((index, vec![uid])),
                }
            }

            for (index, uids) in touched {
                if !frame.fits(uids.len()) {
                    count_oversize(&frame, uids.len());
                    oversize.extend(uids);
                    continue;
                }

                let sessions = uids.iter().map(|uid| attached[uid].key.session).collect();
                batches[index].entries.push((frame.clone(), sessions));
            }
        }

        #[cfg(feature = "plugins")]
        if plugins.is_some() && rounds < HOOK_SEND_ROUNDS {
            rounds += 1;
            entries = world.resource_mut::<Outbox>().take();
        }
        if entries.is_empty() {
            break;
        }
    }

    batches.retain(|batch| !batch.entries.is_empty());

    (batches, oversize)
}

fn count_oversize(frame: &OutFrame, receivers: usize) {
    static OVERSIZE: AtomicU32 = AtomicU32::new(0);
    stats::oversize_frame();
    if let Some(count) = throttle(&OVERSIZE) {
        warn!(
            "dropping a {} of {} bytes over the tunnel frame cap, kicking {receivers} \
             receivers ({count} so far)",
            frame.kind.name(),
            frame.body.len()
        );
    }
}

fn batch_for(batches: &mut Vec<GateBatch>, session: &SessionRef) -> usize {
    if let Some(index) = batches
        .iter()
        .position(|batch| batch.reader == session.reader)
    {
        return index;
    }
    batches.push(GateBatch {
        gate: session.key.gate,
        reader: session.reader,
        tunnel: session.tunnel.clone(),
        entries: Vec::new(),
    });

    batches.len() - 1
}

/// Sends each batch in one go and returns the number of frames sent.
pub(crate) fn send(batches: Vec<GateBatch>) -> u64 {
    let mut sent = 0;
    for gate_batch in batches {
        let mut batch = OutboundBatch::default();
        for (frame, sessions) in &gate_batch.entries {
            match sessions.as_slice() {
                [session] => batch.frames(*session, std::slice::from_ref(frame)),
                // A fan-out frame has no client_seq; only single-receiver responses carry one.
                _ => batch.fanout(sessions, frame),
            }
        }

        let frames = gate_batch.entries.len() as u64;
        // A stalled or lost tunnel is cleaned up by its reader's `Lost` event.
        match gate_batch.tunnel.send(batch) {
            Ok(()) => sent += frames,
            Err(error) => debug!("flush to gate {} failed: {error}", gate_batch.gate.get()),
        }
    }

    sent
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::spawn_player;
    use open_shen_proto::game::{PingRsp, PlayerNicknameNotify, ServerTimeNotify};
    use open_shen_proto::{MessageKind, Packet};
    use open_shen_transport::tunnel::{MAX_FRAME, Tunnel, TunnelEvent};
    use open_shen_types::{PeerId, SceneId};
    use open_shen_world_scene::enter::ScenePresence;
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::peer::Peer;

    use super::*;
    use crate::runtime::testing::{Gate, Link};

    fn time(server_time: u64) -> Packet {
        ServerTimeNotify { server_time, ..Default::default() }.into()
    }

    /// Encodes past the cap whatever the receiver count.
    fn oversize() -> Packet {
        PlayerNicknameNotify {
            nickname: "x".repeat(MAX_FRAME as usize),
            ..Default::default()
        }
        .into()
    }

    fn outbound(to: Recipient, packet: Packet) -> Outbound {
        Outbound { to, packet, client_seq: None }
    }

    fn server_time(frame: &OutFrame) -> u64 {
        let packet = Packet::decode_base(frame.kind, &frame.body).unwrap();
        ServerTimeNotify::try_from(packet).unwrap().server_time
    }

    struct Fixture {
        gates: Vec<(Gate, Tunnel)>,
        attached: HashMap<Uid, SessionRef>,
        world: World,
        _link: Link,
    }

    /// Players 1 and 2 on gate 2 (sessions 1 and 2), player 3 on gate 3 (session 1).
    async fn fixture() -> Fixture {
        let mut link = Link::new().await;
        let gates = vec![link.gate(2).await, link.gate(3).await];
        let mut attached = HashMap::new();
        let places = [(1, 0, 1), (2, 0, 2), (3, 1, 1)];
        for (uid, gate, session) in places {
            let (gate, game_end) = &gates[gate];
            attached.insert(Uid(uid), gate.session_ref(session, game_end));
        }

        Fixture { gates, attached, world: World::new(), _link: link }
    }

    /// A scene whose members are new players `uids`, each holding peer `uid`.
    fn scene_of(world: &mut World, uids: &[u32]) -> Recipient {
        let scene = world.spawn_empty().id();
        let presence = ScenePresence {
            scene,
            scene_id: SceneId(3),
            kind: SceneKind::BigWorld,
        };

        for &uid in uids {
            let player = spawn_player(world, Uid(uid)).unwrap();
            let peer = Peer(PeerId(uid));
            world.entity_mut(player).insert((presence, peer));
        }

        Recipient::Scene { scene, except: None }
    }

    #[tokio::test(start_paused = true)]
    async fn entries_for_one_receiver_keep_push_order() {
        let mut fixture = fixture().await;
        let entries = vec![
            outbound(Recipient::Player(Uid(1)), time(1)),
            outbound(Recipient::World { except: None }, time(2)),
            outbound(Recipient::Players(vec![Uid(1), Uid(2)]), time(3)),
        ];
        let (batches, _) = group(&mut fixture.world, &fixture.attached, entries);
        let gate_two = batches.iter().find(|batch| batch.gate.get() == 2).unwrap();
        let reaching_one: Vec<u64> = gate_two
            .entries
            .iter()
            .filter(|(_, sessions)| sessions.contains(&SessionId::new(1).unwrap()))
            .map(|(frame, _)| server_time(frame))
            .collect();
        assert_eq!(reaching_one, [1, 2, 3]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_world_recipient_reaches_every_attached_player_once() {
        let fixture = fixture().await;
        let mut everyone = resolve(
            &fixture.world,
            &fixture.attached,
            &Recipient::World { except: None },
        );
        everyone.sort();
        assert_eq!(everyone, [Uid(1), Uid(2), Uid(3)]);

        let to = Recipient::World { except: Some(Uid(2)) };
        let mut others = resolve(&fixture.world, &fixture.attached, &to);
        others.sort();
        assert_eq!(others, [Uid(1), Uid(3)]);

        let twice = Recipient::Players(vec![Uid(3), Uid(1), Uid(3)]);
        assert_eq!(
            resolve(&fixture.world, &fixture.attached, &twice),
            [Uid(3), Uid(1)]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn an_entry_for_a_detached_player_is_dropped() {
        let mut fixture = fixture().await;
        let to = Recipient::Players(vec![Uid(9), Uid(1)]);
        assert_eq!(resolve(&fixture.world, &fixture.attached, &to), [Uid(1)]);
        let entries = vec![outbound(Recipient::Player(Uid(9)), time(1))];
        assert!(
            group(&mut fixture.world, &fixture.attached, entries)
                .0
                .is_empty()
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_scene_recipient_reaches_the_attached_members_of_that_scene_only() {
        let mut fixture = fixture().await;
        let world = &mut fixture.world;
        let scene = scene_of(world, &[3, 9, 1]);
        scene_of(world, &[2]);
        assert_eq!(resolve(world, &fixture.attached, &scene), [Uid(1), Uid(3)]);

        let (batches, _) = group(world, &fixture.attached, vec![outbound(scene, time(4))]);
        let gates: Vec<u32> = batches.iter().map(|batch| batch.gate.get()).collect();
        assert_eq!(gates, [2, 3]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_scene_recipient_skips_its_except_uid() {
        let mut fixture = fixture().await;
        let Recipient::Scene { scene, .. } = scene_of(&mut fixture.world, &[1, 2, 3]) else {
            unreachable!()
        };

        let to = Recipient::Scene { scene, except: Some(Uid(2)) };
        assert_eq!(
            resolve(&fixture.world, &fixture.attached, &to),
            [Uid(1), Uid(3)]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn an_entry_is_encoded_once_for_all_receivers() {
        let mut fixture = fixture().await;
        let entries = vec![outbound(Recipient::World { except: None }, time(5))];
        let (batches, _) = group(&mut fixture.world, &fixture.attached, entries);
        assert_eq!(batches.len(), 2);
        let bodies: Vec<_> = batches
            .iter()
            .map(|batch| batch.entries[0].0.body.as_ptr())
            .collect();
        assert_eq!(bodies[0], bodies[1]);
    }

    #[tokio::test(start_paused = true)]
    async fn receivers_on_two_gates_get_one_batch_per_tunnel() {
        let mut fixture = fixture().await;
        let entries = vec![
            outbound(Recipient::Player(Uid(3)), time(1)),
            outbound(Recipient::Player(Uid(1)), time(2)),
            outbound(Recipient::Player(Uid(3)), time(3)),
        ];
        let (batches, _) = group(&mut fixture.world, &fixture.attached, entries);
        let gates: Vec<u32> = batches.iter().map(|batch| batch.gate.get()).collect();
        assert_eq!(gates, [3, 2]);
        assert_eq!(batches[0].entries.len(), 2);
        assert_eq!(batches[1].entries.len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_replacement_tunnel_from_the_same_gate_gets_its_own_batch() {
        let mut link = Link::new().await;
        let (old_gate, old_end) = link.gate(2).await;
        let (mut new_gate, new_end) = link.gate(2).await;
        new_gate.open(2);
        let mut attached = HashMap::new();
        attached.insert(Uid(1), old_gate.session_ref(1, &old_end));
        attached.insert(Uid(2), new_gate.session_ref(2, &new_end));

        let entries = vec![outbound(Recipient::Player(Uid(2)), time(7))];
        let (batches, _) = group(&mut World::new(), &attached, entries);
        assert_eq!(batches.len(), 1);
        send(batches);
        match new_gate.next().await {
            TunnelEvent::Frame { session, body, .. } => {
                assert_eq!(session, SessionId::new(2).unwrap());
                let frame = OutFrame::encode(&time(7), ClientSeq::NONE);
                assert_eq!(body, frame.body);
            }
            other => panic!("expected a frame, got {other:?}"),
        }

        let entries = vec![outbound(Recipient::World { except: None }, time(8))];
        assert_eq!(group(&mut World::new(), &attached, entries).0.len(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn an_entry_for_several_receivers_on_one_gate_becomes_one_fanout_frame() {
        let mut fixture = fixture().await;
        let response = Outbound {
            to: Recipient::Player(Uid(1)),
            packet: PingRsp::default().into(),
            client_seq: Some(ClientSeq(9)),
        };

        let entries = vec![
            outbound(Recipient::Players(vec![Uid(1), Uid(2)]), time(1)),
            response,
        ];
        let (gate, _) = &mut fixture.gates[0];
        gate.open(1);
        gate.open(2);
        let (batches, _) = group(&mut fixture.world, &fixture.attached, entries);
        assert_eq!(send(batches), 2);

        match gate.next().await {
            TunnelEvent::Fanout { sessions, kind, .. } => {
                let one = SessionId::new(1).unwrap();
                let two = SessionId::new(2).unwrap();
                assert_eq!(&*sessions, [one, two]);
                assert_eq!(kind, MessageKind::ServerTimeNotify);
            }
            other => panic!("expected a fan-out, got {other:?}"),
        }

        match gate.next().await {
            TunnelEvent::Frame { session, kind, client_seq, flags, .. } => {
                assert_eq!(session, SessionId::new(1).unwrap());
                assert_eq!((kind, client_seq), (MessageKind::PingRsp, ClientSeq(9)));
                assert!(flags.is_batch_end());
            }
            other => panic!("expected a frame, got {other:?}"),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_entry_over_the_frame_cap_is_dropped_and_names_its_receivers() {
        let mut fixture = fixture().await;
        let entries = vec![
            outbound(Recipient::Players(vec![Uid(1), Uid(3)]), oversize()),
            outbound(Recipient::Player(Uid(2)), time(1)),
        ];
        let (batches, mut dropped) = group(&mut fixture.world, &fixture.attached, entries);
        dropped.sort();
        assert_eq!(dropped, [Uid(1), Uid(3)]);
        assert_eq!(batches.len(), 1);
        let [(frame, sessions)] = &batches[0].entries[..] else {
            panic!("expected one entry");
        };

        assert_eq!(batches[0].gate.get(), 2);
        assert_eq!(server_time(frame), 1);
        assert_eq!(sessions, &[SessionId::new(2).unwrap()]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_receiver_of_an_oversize_entry_gets_no_later_entry_of_the_flush() {
        let mut fixture = fixture().await;
        let entries = vec![
            outbound(Recipient::Player(Uid(1)), time(1)),
            outbound(Recipient::Player(Uid(1)), oversize()),
            outbound(Recipient::World { except: None }, time(2)),
        ];
        let (batches, dropped) = group(&mut fixture.world, &fixture.attached, entries);
        assert_eq!(dropped, [Uid(1)]);
        let gate_two = batches.iter().find(|batch| batch.gate.get() == 2).unwrap();
        let sent: Vec<(u64, Vec<SessionId>)> = gate_two
            .entries
            .iter()
            .map(|(frame, sessions)| (server_time(frame), sessions.clone()))
            .collect();
        let (one, two) = (SessionId::new(1).unwrap(), SessionId::new(2).unwrap());
        assert_eq!(sent, [(1, vec![one]), (2, vec![two])]);
    }
}
