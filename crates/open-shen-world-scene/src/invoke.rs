use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    CombatInvocationsNotify, CombatInvokeEntry, CombatTypeArgument, ForwardType,
};
use open_shen_types::{PeerId, Uid};
use tracing::{debug, trace};

use crate::aoi::viewers_of;
use crate::authority::Authority;
use crate::enter::ScenePresence;
use crate::peer::{Peer, uid_of_peer};
use crate::scene::players_in_scene;

#[derive(Clone, Copy, Debug)]
pub struct InvokeCtx {
    pub uid: Uid,
    pub player: Entity,
    pub scene: Entity,
    pub peer: PeerId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvokeVerdict {
    /// Recipients are the viewers of `about`, or every player of the scene when None.
    Forward {
        about: Option<Entity>,
    },
    Drop,
}

pub type InvokeHandler = fn(&mut World, &InvokeCtx, &mut CombatInvokeEntry) -> InvokeVerdict;

/// Handlers per argument; this crate owns the packet so higher crates register here.
#[derive(Resource, Default)]
pub struct CombatInvokeRoutes(HashMap<CombatTypeArgument, Vec<InvokeHandler>>);

impl CombatInvokeRoutes {
    pub fn add(&mut self, argument: CombatTypeArgument, handler: InvokeHandler) {
        self.0.entry(argument).or_default().push(handler);
    }
}

/// One entry's forward type and the players its base set holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForwardItem {
    pub forward: ForwardType,
    pub viewers: Vec<Uid>,
}

pub(crate) fn on_combat_invocations(
    world: &mut World,
    ctx: &HandlerCtx,
    msg: CombatInvocationsNotify,
) {
    let Some(presence) = world.get::<ScenePresence>(ctx.player).copied() else {
        trace!(
            "combat invocations from {} outside any scene, dropped",
            ctx.uid
        );
        return;
    };
    let Some(Peer(peer)) = world.get::<Peer>(ctx.player).copied() else {
        trace!(
            "combat invocations from {} without a peer, dropped",
            ctx.uid
        );
        return;
    };
    let invoke = InvokeCtx {
        uid: ctx.uid,
        player: ctx.player,
        scene: presence.scene,
        peer,
    };
    let mut kept = Vec::new();
    let mut items = Vec::new();
    for mut entry in msg.invoke_list {
        let Some(about) = route_entry(world, &invoke, &mut entry) else {
            continue;
        };
        let viewers = match about {
            Some(entity) => viewers_of(world, entity),
            None => players_in_scene(world, presence.scene),
        };
        if matches!(
            entry.forward_type,
            ForwardType::TO_PEER | ForwardType::TO_PEERS
        ) {
            debug!(
                "{:?} entry from {} has no peer list, dropped",
                entry.forward_type, ctx.uid
            );
        }
        items.push(ForwardItem {
            forward: entry.forward_type,
            viewers,
        });
        kept.push(entry);
    }
    for (receivers, indexes) in plan_forwards(&items, ctx.uid) {
        let notify = CombatInvocationsNotify {
            invoke_list: indexes.iter().map(|index| kept[*index].clone()).collect(),
            ..CombatInvocationsNotify::default()
        };
        send(world, Recipient::Players(receivers), notify);
    }
}

/// Runs the argument's handlers; None drops the entry, else what it is about.
fn route_entry(
    world: &mut World,
    ctx: &InvokeCtx,
    entry: &mut CombatInvokeEntry,
) -> Option<Option<Entity>> {
    let argument = entry.combat_data.argument();
    let handlers = world
        .resource::<CombatInvokeRoutes>()
        .0
        .get(&argument)
        .cloned()
        .unwrap_or_default();
    let mut about = None;
    for handler in handlers {
        match handler(world, ctx, entry) {
            InvokeVerdict::Drop => return None,
            InvokeVerdict::Forward {
                about: Some(entity),
            } => about = Some(entity),
            InvokeVerdict::Forward { about: None } => {}
        }
    }
    // Official `should_be_authority`, which hits are forwarded without.
    let exempt = argument == CombatTypeArgument::EVT_BEING_HIT;
    if let Some(entity) = about
        && !exempt
        && !controls(world, ctx, entity)
    {
        static FOREIGN: AtomicU32 = AtomicU32::new(0);
        let count = FOREIGN.fetch_add(1, Ordering::Relaxed) + 1;
        if count == 1 || count.is_power_of_two() {
            debug!(
                "{argument:?} from {} about {entity} it has no authority over ({count} so far)",
                ctx.uid
            );
        }
        return None;
    }
    Some(about)
}

/// Avatars belong to their owner; anything else to the peer holding its `Authority`.
pub(crate) fn controls(world: &World, ctx: &InvokeCtx, entity: Entity) -> bool {
    if world.get::<Avatar>(entity).is_some() {
        return owner_of(world, entity).is_some_and(|(_, uid)| uid == ctx.uid);
    }
    world.get::<Authority>(entity) == Some(&Authority(ctx.peer))
}

/// Official `getForwardSendPlayerUidVec`; also for hit and ability forwards in higher crates.
pub fn recipients(
    world: &World,
    sender: Uid,
    about: Option<Entity>,
    forward: ForwardType,
    peers: &[PeerId],
) -> Vec<Uid> {
    let viewers = match about {
        Some(entity) => viewers_of(world, entity),
        None => {
            let presence = world
                .resource::<PlayerIndex>()
                .get(sender)
                .and_then(|player| world.get::<ScenePresence>(player));
            presence
                .map(|presence| players_in_scene(world, presence.scene))
                .unwrap_or_default()
        }
    };
    let holders: Vec<Uid> = peers
        .iter()
        .filter_map(|peer| uid_of_peer(world, *peer))
        .collect();
    forward_rule(forward, sender, &viewers, &holders)
}

/// Pure: the recipients of `forward` among `viewers`, `peer_holders` for the peer types.
pub fn forward_rule(
    forward: ForwardType,
    sender: Uid,
    viewers: &[Uid],
    peer_holders: &[Uid],
) -> Vec<Uid> {
    match forward {
        ForwardType::TO_ALL => viewers.to_vec(),
        ForwardType::TO_ALL_EXCEPT_CUR => viewers
            .iter()
            .copied()
            .filter(|uid| *uid != sender)
            .collect(),
        ForwardType::TO_PEER | ForwardType::TO_PEERS => peer_holders.to_vec(),
        _ => Vec::new(),
    }
}

/// Pure: receivers grouped by identical entry lists, each list in entry order.
pub fn plan_forwards(entries: &[ForwardItem], sender: Uid) -> Vec<(Vec<Uid>, Vec<usize>)> {
    let lists: Vec<Vec<Uid>> = entries
        .iter()
        .map(|entry| forward_rule(entry.forward, sender, &entry.viewers, &[]))
        .collect();
    group_receivers(&lists)
}

/// Pure: each receiver of `lists`, grouped with those owed the same indexes, first seen first.
pub(crate) fn group_receivers(lists: &[Vec<Uid>]) -> Vec<(Vec<Uid>, Vec<usize>)> {
    let mut owed: Vec<(Uid, Vec<usize>)> = Vec::new();
    for (index, receivers) in lists.iter().enumerate() {
        for uid in receivers {
            match owed.iter_mut().find(|(owed_uid, _)| owed_uid == uid) {
                Some((_, indexes)) => indexes.push(index),
                None => owed.push((*uid, vec![index])),
            }
        }
    }
    let mut groups: Vec<(Vec<Uid>, Vec<usize>)> = Vec::new();
    for (uid, indexes) in owed {
        match groups.iter_mut().find(|(_, group)| *group == indexes) {
            Some((uids, _)) => uids.push(uid),
            None => groups.push((vec![uid], indexes)),
        }
    }
    groups
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::combat_invoke_entry::CombatData;
    use open_shen_types::{EntityCategory, Vec3};

    use super::*;
    use crate::ids::InScene;
    use crate::testing;

    const SENDER: Uid = Uid(1);

    fn item(forward: ForwardType, viewers: &[u32]) -> ForwardItem {
        ForwardItem {
            forward,
            viewers: viewers.iter().copied().map(Uid).collect(),
        }
    }

    fn uids(raw: &[u32]) -> Vec<Uid> {
        raw.iter().copied().map(Uid).collect()
    }

    #[test]
    fn plan_forwards_excludes_the_sender_for_all_except_cur() {
        let planned = plan_forwards(&[item(ForwardType::TO_ALL_EXCEPT_CUR, &[1, 2, 3])], SENDER);
        assert_eq!(planned, [(uids(&[2, 3]), vec![0])]);
        let planned = plan_forwards(&[item(ForwardType::TO_ALL, &[1, 2])], SENDER);
        assert_eq!(planned, [(uids(&[1, 2]), vec![0])]);
    }

    #[test]
    fn plan_forwards_groups_receivers_with_identical_entries() {
        let planned = plan_forwards(
            &[
                item(ForwardType::TO_ALL, &[1, 2, 3]),
                item(ForwardType::TO_ALL_EXCEPT_CUR, &[1, 2]),
                item(ForwardType::TO_ALL, &[3]),
            ],
            SENDER,
        );
        assert_eq!(
            planned,
            [
                (uids(&[1]), vec![0]),
                (uids(&[2]), vec![0, 1]),
                (uids(&[3]), vec![0, 2])
            ]
        );
    }

    #[test]
    fn local_and_only_server_entries_reach_nobody() {
        for forward in [ForwardType::LOCAL, ForwardType::ONLY_SERVER] {
            assert!(plan_forwards(&[item(forward, &[1, 2])], SENDER).is_empty());
        }
    }

    #[test]
    fn to_host_and_to_all_guest_entries_reach_nobody() {
        for forward in [
            ForwardType::TO_HOST,
            ForwardType::TO_ALL_GUEST,
            ForwardType::TO_ALL_EXIST_EXCEPT_CUR,
        ] {
            assert!(plan_forwards(&[item(forward, &[1, 2])], SENDER).is_empty());
        }
    }

    #[test]
    fn entries_keep_their_order_inside_one_forward() {
        let entries: Vec<ForwardItem> = (0..4).map(|_| item(ForwardType::TO_ALL, &[2])).collect();
        assert_eq!(
            plan_forwards(&entries, SENDER),
            [(uids(&[2]), vec![0, 1, 2, 3])]
        );
    }

    #[test]
    fn to_peer_reaches_only_that_peer() {
        let viewers = uids(&[1, 2, 3]);
        assert_eq!(
            forward_rule(ForwardType::TO_PEER, SENDER, &viewers, &uids(&[3])),
            uids(&[3])
        );
        assert_eq!(
            forward_rule(ForwardType::TO_PEERS, SENDER, &viewers, &uids(&[2, 3])),
            uids(&[2, 3])
        );
        assert!(forward_rule(ForwardType::TO_PEER, SENDER, &viewers, &[]).is_empty());
    }

    #[test]
    fn recipients_matches_the_handler_rules() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let owner_avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::ZERO);
        let world = &harness.world;

        let about = Some(owner_avatar);
        assert_eq!(
            recipients(
                world,
                harness.owner,
                about,
                ForwardType::TO_ALL_EXCEPT_CUR,
                &[]
            ),
            [Uid(20)]
        );
        assert_eq!(
            recipients(world, harness.owner, None, ForwardType::TO_ALL, &[]),
            [harness.owner, Uid(20)]
        );
        assert_eq!(
            recipients(
                world,
                harness.owner,
                about,
                ForwardType::TO_PEER,
                &[PeerId(2)]
            ),
            [Uid(20)]
        );
        assert!(recipients(world, harness.owner, about, ForwardType::TO_HOST, &[]).is_empty());
    }

    fn entry(argument: CombatTypeArgument, forward: ForwardType) -> CombatInvokeEntry {
        CombatInvokeEntry {
            combat_data: CombatData::Raw {
                argument,
                origin: 0,
                bytes: Vec::new(),
            },
            forward_type: forward,
            ..CombatInvokeEntry::default()
        }
    }

    fn drop_everything(_: &mut World, _: &InvokeCtx, _: &mut CombatInvokeEntry) -> InvokeVerdict {
        InvokeVerdict::Drop
    }

    fn about_first_monster(
        world: &mut World,
        ctx: &InvokeCtx,
        _: &mut CombatInvokeEntry,
    ) -> InvokeVerdict {
        let mut monsters = world.query_filtered::<(Entity, &InScene), With<Authority>>();
        let about = monsters
            .iter(world)
            .find(|(_, in_scene)| {
                in_scene.scene == ctx.scene
                    && in_scene.id.category() == Some(EntityCategory::Monster)
            })
            .map(|(entity, _)| entity);
        InvokeVerdict::Forward { about }
    }

    #[test]
    fn a_dropped_entry_is_not_forwarded() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::ZERO);
        let dropped = CombatTypeArgument::FACE_TO_DIR;
        harness
            .world
            .resource_mut::<CombatInvokeRoutes>()
            .add(dropped, drop_everything);
        let kept = CombatTypeArgument::ANIMATOR_PARAMETER_CHANGED;

        let msg = CombatInvocationsNotify {
            invoke_list: vec![
                entry(dropped, ForwardType::TO_ALL_EXCEPT_CUR),
                entry(kept, ForwardType::TO_ALL_EXCEPT_CUR),
            ],
            ..CombatInvocationsNotify::default()
        };
        harness.invoke(harness.owner, msg);

        let sent = harness.sent::<CombatInvocationsNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Players(vec![Uid(20)]));
        let arguments: Vec<_> = sent[0]
            .1
            .invoke_list
            .iter()
            .map(|entry| entry.combat_data.argument())
            .collect();
        assert_eq!(arguments, [kept]);
    }

    #[test]
    fn a_non_authority_senders_entry_reaches_nobody() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::ZERO);
        harness.spawn_in(scene, EntityCategory::Monster, Vec3::ZERO);
        let argument = CombatTypeArgument::ANIMATOR_STATE_CHANGED;
        harness
            .world
            .resource_mut::<CombatInvokeRoutes>()
            .add(argument, about_first_monster);
        let msg = CombatInvocationsNotify {
            invoke_list: vec![entry(argument, ForwardType::TO_ALL_EXCEPT_CUR)],
            ..CombatInvocationsNotify::default()
        };

        harness.invoke(Uid(20), msg.clone());
        assert!(harness.sent::<CombatInvocationsNotify>().is_empty());
        harness.invoke(harness.owner, msg);
        let sent = harness.sent::<CombatInvocationsNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Players(vec![Uid(20)]));
    }
}
