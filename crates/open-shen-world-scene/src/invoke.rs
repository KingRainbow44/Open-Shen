use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::combat_invoke_entry::CombatData;
use open_shen_proto::game::{
    CombatInvocationsNotify, CombatInvokeEntry, CombatTypeArgument, ForwardType,
};
use open_shen_types::{EntityId, PeerId, Uid};
use tracing::{debug, trace};

use crate::aoi::viewers_of;
use crate::authority::Authority;
use crate::enter::ScenePresence;
use crate::ids::entity_by_id;
use crate::peer::{Peer, uid_of_peer};
use crate::scene::players_in_scene;
use crate::team::current_avatar;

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
    /// Handled; the handlers after it still run, but the entry is never forwarded.
    Withhold,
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
    let routed = !handlers.is_empty();
    let mut about = None;
    let mut withheld = false;
    for handler in handlers {
        match handler(world, ctx, entry) {
            InvokeVerdict::Drop => return None,
            InvokeVerdict::Withhold => withheld = true,
            InvokeVerdict::Forward {
                about: Some(entity),
            } => about = Some(entity),
            InvokeVerdict::Forward { about: None } => {}
        }
    }
    if withheld {
        return None;
    }
    match official_forward(argument) {
        OfficialForward::Anyone => return Some(about),
        OfficialForward::Never if !routed => {
            trace!("{argument:?} from {} is never forwarded", ctx.uid);
            return None;
        }
        OfficialForward::Never => {}
        OfficialForward::Authority if about.is_none() => {
            // Official swaps a missing creature for the sender's avatar; a raw payload has no id.
            let raw = payload_entity_id(&entry.combat_data)?;
            about = entity_by_id(world, ctx.scene, EntityId::from_raw(raw))
                .or_else(|| current_avatar(world, ctx.player));
        }
        OfficialForward::Authority => {}
    }
    if let Some(entity) = about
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OfficialForward {
    Anyone,
    Authority,
    Never,
}

/// Official `onCombatInvocationsNotify`: hits forward from anyone, its `default` drops.
pub(crate) fn official_forward(argument: CombatTypeArgument) -> OfficialForward {
    match argument {
        CombatTypeArgument::EVT_BEING_HIT => OfficialForward::Anyone,
        CombatTypeArgument::ANIMATOR_STATE_CHANGED
        | CombatTypeArgument::FACE_TO_DIR
        | CombatTypeArgument::SET_ATTACK_TARGET
        | CombatTypeArgument::RUSH_MOVE
        | CombatTypeArgument::ANIMATOR_PARAMETER_CHANGED
        | CombatTypeArgument::SYNC_ENTITY_POSITION
        | CombatTypeArgument::STEER_MOTION_INFO
        | CombatTypeArgument::FORCE_SET_POS_INFO
        | CombatTypeArgument::COMPENSATE_POS_DIFF
        | CombatTypeArgument::MONSTER_DO_BLINK
        | CombatTypeArgument::FIXED_RUSH_MOVE
        | CombatTypeArgument::SYNC_TRANSFORM
        | CombatTypeArgument::LIGHT_CORE_MOVE
        | CombatTypeArgument::GRAPPLING_HOOK_MOVE => OfficialForward::Authority,
        // Post-3.4: the ones the 7.2 client reads from a peer, checked the same way.
        CombatTypeArgument::SPECIAL_MOTION_INFO
        | CombatTypeArgument::FIXED_AVATAR_FLASH_MOVE
        | CombatTypeArgument::MULTI_OVERRIDE_ANIM
        | CombatTypeArgument::ENTITY_INTERPOLATE_MOVE
        | CombatTypeArgument::DIE_ANIMATOR_CHANGE
        | CombatTypeArgument::AVATAR_TRANSFER_BY_SERVER
        | CombatTypeArgument::MONSTER_DISTURBER_SYNC_INFO => OfficialForward::Authority,
        _ => OfficialForward::Never,
    }
}

fn payload_entity_id(data: &CombatData) -> Option<u32> {
    let id = match data {
        CombatData::AnimatorStateChanged(info) => info.entity_id,
        CombatData::FaceToDir(info) => info.entity_id,
        CombatData::SetAttackTarget(info) => info.entity_id,
        CombatData::RushMove(info) => info.entity_id,
        CombatData::AnimatorParameterChanged(info) => info.entity_id,
        CombatData::SyncEntityPosition(info) => info.entity_id,
        CombatData::SteerMotionInfo(info) => info.entity_id,
        CombatData::ForceSetPosInfo(info) => info.entity_id,
        CombatData::CompensatePosDiff(info) => info.entity_id,
        CombatData::MonsterDoBlink(info) => info.entity_id,
        CombatData::FixedRushMove(info) => info.entity_id,
        CombatData::SyncTransform(info) => info.entity_id,
        CombatData::LightCoreMove(info) => info.entity_id,
        CombatData::GrapplingHookMove(info) => info.entity_id,
        CombatData::SpecialMotionInfo(info) => info.entity_id,
        CombatData::FixedAvatarFlashMove(info) => info.entity_id,
        CombatData::MultiOverrideAnim(info) => info.entity_id,
        CombatData::EntityInterpolateMove(info) => info.entity_id,
        CombatData::DieAnimatorChange(info) => info.entity_id,
        CombatData::AvatarTransferByServer(info) => info.entity_id,
        CombatData::MonsterDisturberSyncInfo(info) => info.entity_id,
        _ => return None,
    };
    Some(id)
}

/// Official `isAuthorityOf`: avatars belong to their owner, anything else to its `Authority` peer.
pub fn controls(world: &World, ctx: &InvokeCtx, entity: Entity) -> bool {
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
pub fn group_receivers(lists: &[Vec<Uid>]) -> Vec<(Vec<Uid>, Vec<usize>)> {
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
    use open_shen_proto::game::EvtFaceToDirInfo;
    use open_shen_proto::{MessageKind, Packet, Version};
    use open_shen_types::{EntityCategory, Vec3};

    use super::*;
    use crate::entity::Transform;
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
        let kept = CombatTypeArgument::EVT_BEING_HIT;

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

    #[derive(Resource, Default)]
    struct Reached(u32);

    fn withhold(_: &mut World, _: &InvokeCtx, _: &mut CombatInvokeEntry) -> InvokeVerdict {
        InvokeVerdict::Withhold
    }

    fn count_reached(world: &mut World, _: &InvokeCtx, _: &mut CombatInvokeEntry) -> InvokeVerdict {
        world.get_resource_or_init::<Reached>().0 += 1;
        InvokeVerdict::Forward { about: None }
    }

    #[test]
    fn a_withheld_entry_reaches_the_later_handlers_but_nobody_else() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::ZERO);
        let argument = CombatTypeArgument::EVT_BEING_HIT;
        let mut routes = harness.world.resource_mut::<CombatInvokeRoutes>();
        routes.add(argument, withhold);
        routes.add(argument, count_reached);

        let msg = CombatInvocationsNotify {
            invoke_list: vec![entry(argument, ForwardType::TO_ALL)],
            ..CombatInvocationsNotify::default()
        };
        harness.invoke(harness.owner, msg);

        assert_eq!(harness.world.resource::<Reached>().0, 1);
        assert!(harness.sent::<CombatInvocationsNotify>().is_empty());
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

    fn face_to_dir(entity_id: u32) -> CombatInvokeEntry {
        CombatInvokeEntry {
            combat_data: CombatData::FaceToDir(EvtFaceToDirInfo {
                entity_id,
                ..EvtFaceToDirInfo::default()
            }),
            forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
            ..CombatInvokeEntry::default()
        }
    }

    #[test]
    fn official_forward_follows_the_should_be_authority_table() {
        let cases = [
            (CombatTypeArgument::EVT_BEING_HIT, OfficialForward::Anyone),
            (CombatTypeArgument::FACE_TO_DIR, OfficialForward::Authority),
            (
                CombatTypeArgument::SYNC_ENTITY_POSITION,
                OfficialForward::Authority,
            ),
            (
                CombatTypeArgument::FORCE_SET_POS_INFO,
                OfficialForward::Authority,
            ),
            (
                CombatTypeArgument::SYNC_TRANSFORM,
                OfficialForward::Authority,
            ),
            (
                CombatTypeArgument::GRAPPLING_HOOK_MOVE,
                OfficialForward::Authority,
            ),
            (CombatTypeArgument::BEING_HEALED_NTF, OfficialForward::Never),
            (
                CombatTypeArgument::SKILL_ANCHOR_POSITION_NTF,
                OfficialForward::Never,
            ),
            (CombatTypeArgument::NONE, OfficialForward::Never),
            (
                CombatTypeArgument::SPECIAL_MOTION_INFO,
                OfficialForward::Authority,
            ),
            (
                CombatTypeArgument::FIXED_AVATAR_FLASH_MOVE,
                OfficialForward::Authority,
            ),
            (
                CombatTypeArgument::MULTI_OVERRIDE_ANIM,
                OfficialForward::Authority,
            ),
            (
                CombatTypeArgument::ENTITY_INTERPOLATE_MOVE,
                OfficialForward::Authority,
            ),
            (
                CombatTypeArgument::DIE_ANIMATOR_CHANGE,
                OfficialForward::Authority,
            ),
            (
                CombatTypeArgument::AVATAR_TRANSFER_BY_SERVER,
                OfficialForward::Authority,
            ),
            (
                CombatTypeArgument::MONSTER_DISTURBER_SYNC_INFO,
                OfficialForward::Authority,
            ),
            (
                CombatTypeArgument::DEBUG_SYNC_MOTION,
                OfficialForward::Never,
            ),
        ];
        for (argument, forward) in cases {
            assert_eq!(official_forward(argument), forward, "{argument:?}");
        }
    }

    #[test]
    fn an_unrouted_entry_reaches_others_only_from_the_entitys_authority() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::ZERO);
        let monster = harness.spawn_in(scene, EntityCategory::Monster, Vec3::ZERO);
        let id = harness.world.get::<InScene>(monster).unwrap().id.raw();
        let msg = |entry| CombatInvocationsNotify {
            invoke_list: vec![entry],
            ..CombatInvocationsNotify::default()
        };

        harness.invoke(Uid(20), msg(face_to_dir(id)));
        harness.invoke(
            Uid(20),
            msg(entry(CombatTypeArgument::FACE_TO_DIR, ForwardType::TO_ALL)),
        );
        harness.invoke(
            Uid(20),
            msg(entry(
                CombatTypeArgument::BEING_HEALED_NTF,
                ForwardType::TO_ALL,
            )),
        );
        assert!(harness.sent::<CombatInvocationsNotify>().is_empty());

        harness.invoke(harness.owner, msg(face_to_dir(id)));
        harness.invoke(Uid(20), msg(face_to_dir(0x1F_FFFF)));
        let sent = harness.sent::<CombatInvocationsNotify>();
        let to: Vec<Recipient> = sent.into_iter().map(|(to, _)| to).collect();
        assert_eq!(
            to,
            [
                Recipient::Players(vec![Uid(20)]),
                Recipient::Players(vec![harness.owner])
            ]
        );
    }

    #[test]
    fn a_hit_about_an_entity_reaches_others_from_any_sender() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::ZERO);
        harness.spawn_in(scene, EntityCategory::Monster, Vec3::ZERO);
        let argument = CombatTypeArgument::EVT_BEING_HIT;
        harness
            .world
            .resource_mut::<CombatInvokeRoutes>()
            .add(argument, about_first_monster);
        let msg = CombatInvocationsNotify {
            invoke_list: vec![entry(argument, ForwardType::TO_ALL_EXCEPT_CUR)],
            ..CombatInvocationsNotify::default()
        };

        harness.invoke(Uid(20), msg);
        let sent = harness.sent::<CombatInvocationsNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Players(vec![harness.owner]));
    }

    /// A logged 7.2 entry under `argument`, its entity id swapped for `entity_id`.
    fn logged_entry(argument: u8, body: &[u8], entity_id: u32) -> CombatInvokeEntry {
        let entry_bytes = [
            &[0x42, body.len() as u8][..],
            body,
            &[0x30, argument, 0x78, 0x02],
        ]
        .concat();
        let bytes = [&[0x72, entry_bytes.len() as u8][..], &entry_bytes].concat();
        let cmd_id = Version::V72
            .cmd_id(MessageKind::CombatInvocationsNotify)
            .unwrap();
        let packet = Version::V72.decode(cmd_id, &bytes).unwrap();
        let mut notify = CombatInvocationsNotify::try_from(packet).unwrap();

        let mut entry = notify.invoke_list.remove(0);
        let id = match &mut entry.combat_data {
            CombatData::SteerMotionInfo(info) => &mut info.entity_id,
            CombatData::ForceSetPosInfo(info) => &mut info.entity_id,
            CombatData::MonsterDoBlink(info) => &mut info.entity_id,
            CombatData::FixedRushMove(info) => &mut info.entity_id,
            CombatData::SpecialMotionInfo(info) => &mut info.entity_id,
            other => panic!("logged body decoded as {other:?}"),
        };
        *id = entity_id;

        entry
    }

    /// Logged 7.2 bodies of steer, forced position, blink, fixed rush and special motion.
    const LOGGED: [(u8, &[u8]); 5] = [
        (
            9,
            &[
                0x1A, 0x0F, 0x0D, 0xD3, 0x41, 0xC2, 0x44, 0x15, 0x4D, 0x17, 0x7C, 0x43, 0x1D, 0x10,
                0x9A, 0xCC, 0xC4, 0x2A, 0x00, 0x42, 0x0A, 0x0D, 0xEC, 0x6B, 0x12, 0xBF, 0x1D, 0x01,
                0xFE, 0x51, 0x3F, 0x70, 0xC2, 0x89, 0x80, 0x80, 0x01,
            ],
        ),
        (
            10,
            &[
                0x18, 0x9B, 0x99, 0x80, 0x80, 0x01, 0x4A, 0x0F, 0x0D, 0x48, 0xED, 0xAE, 0x44, 0x15,
                0x04, 0x46, 0x88, 0x43, 0x1D, 0x60, 0xA5, 0xDB, 0xC4,
            ],
        ),
        (
            12,
            &[
                0x12, 0x0F, 0x0D, 0xD0, 0x37, 0x60, 0x3D, 0x15, 0x27, 0xA6, 0xD0, 0xBD, 0x1D, 0xF2,
                0xF6, 0x4E, 0x41, 0x40, 0x8C, 0x80, 0x80, 0x80, 0x01, 0x72, 0x0A, 0x0D, 0x61, 0x5A,
                0x7B, 0xBB, 0x1D, 0x88, 0xFF, 0x7F, 0xBF,
            ],
        ),
        (
            13,
            &[
                0x10, 0x8F, 0x80, 0x80, 0x80, 0x01, 0x20, 0x01, 0x35, 0x00, 0x00, 0x80, 0xBF, 0x45,
                0x00, 0x00, 0x80, 0xBF, 0x48, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
                0x01, 0x65, 0x0F, 0x33, 0x18, 0x41, 0x72, 0x0F, 0x0D, 0xE8, 0x41, 0xBA, 0xBD, 0x15,
                0x48, 0xF7, 0xB9, 0x3D, 0x1D, 0x31, 0x5B, 0xB9, 0x41, 0x7A, 0x06, 0x00, 0xFE, 0xD6,
                0xA6, 0xB4, 0x03,
            ],
        ),
        (
            19,
            &[
                0x15, 0x00, 0x00, 0xC0, 0x3F, 0x20, 0x01, 0x32, 0x0A, 0x0D, 0x00, 0x00, 0xA0, 0x40,
                0x1D, 0x00, 0x00, 0x80, 0x3F, 0x68, 0x01, 0x70, 0xE4, 0x8A, 0x80, 0x80, 0x01,
            ],
        ),
    ];

    #[test]
    fn logged_monster_motion_reaches_the_peer_only_from_the_monsters_authority() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::ZERO);
        let monster = harness.spawn_in(scene, EntityCategory::Monster, Vec3::ZERO);
        let id = harness.world.get::<InScene>(monster).unwrap().id.raw();

        for (argument, body) in LOGGED {
            let msg = CombatInvocationsNotify {
                invoke_list: vec![logged_entry(argument, body, id)],
                ..CombatInvocationsNotify::default()
            };
            harness.invoke(Uid(20), msg.clone());
            assert!(
                harness.sent::<CombatInvocationsNotify>().is_empty(),
                "argument {argument} from a guest without authority"
            );

            harness.invoke(harness.owner, msg.clone());
            let sent = harness.sent::<CombatInvocationsNotify>();
            assert_eq!(sent.len(), 1, "argument {argument}");
            assert_eq!(sent[0].0, Recipient::Players(vec![Uid(20)]));
            assert_eq!(sent[0].1.invoke_list, msg.invoke_list);
        }
    }

    #[test]
    fn an_unknown_entity_id_is_about_the_senders_avatar() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let player = harness.player(harness.owner);
        let Peer(peer) = *harness.world.get::<Peer>(player).unwrap();
        let ctx = InvokeCtx {
            uid: harness.owner,
            player,
            scene,
            peer,
        };
        let (argument, body) = LOGGED[0];
        let mut entry = logged_entry(argument, body, 0xDEAD);

        let about = route_entry(&mut harness.world, &ctx, &mut entry);
        assert_eq!(about, Some(Some(avatar)));
    }

    #[test]
    fn a_logged_forced_position_moves_the_monster_to_its_target() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let monster = harness.spawn_in(scene, EntityCategory::Monster, Vec3::ZERO);
        let id = harness.world.get::<InScene>(monster).unwrap().id.raw();
        let force_set_pos = CombatTypeArgument::FORCE_SET_POS_INFO.0 as u8;
        let (argument, body) = *LOGGED
            .iter()
            .find(|(arg, _)| *arg == force_set_pos)
            .unwrap();

        let msg = CombatInvocationsNotify {
            invoke_list: vec![logged_entry(argument, body, id)],
            ..CombatInvocationsNotify::default()
        };
        harness.invoke(harness.owner, msg);

        let pos = harness.world.get::<Transform>(monster).unwrap().pos;
        assert_eq!(pos.x, f32::from_bits(0x44AE_ED48));
        assert_eq!(pos.z, f32::from_bits(0xC4DB_A560));
    }

    /// The gate-to-game hop or back: base bytes, as the tunnel carries them.
    fn tunnel(packet: Packet) -> Packet {
        let mut base = Vec::new();
        packet.encode_base(&mut base);
        Packet::decode_base(packet.kind(), &base).unwrap()
    }

    #[test]
    fn a_hit_with_unknown_fields_echoes_byte_identical_through_the_tunnel() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        // 7.2 numbering: damage 100.0 at 14, then 547 = 1 and 1995 = { 1 = 1 }, which 7.2 lacks.
        let attack = [
            0x75, 0, 0, 0xc8, 0x42, 0x98, 0x22, 0x01, 0xda, 0x7c, 0x02, 0x08, 0x01,
        ];
        let hit = [&[0x62, attack.len() as u8][..], &attack, &[0x30, 0x05]].concat();
        let rest = [0x30, 0x01, 0x78, 0x01, 0x20, 0x09];
        let entry = [&[0x42, hit.len() as u8][..], &hit, &rest].concat();
        let body = [&[0x72, entry.len() as u8][..], &entry].concat();
        let cmd_id = Version::V72
            .cmd_id(MessageKind::CombatInvocationsNotify)
            .unwrap();

        let received = tunnel(Version::V72.decode(cmd_id, &body).unwrap());
        harness.invoke(
            harness.owner,
            CombatInvocationsNotify::try_from(received).unwrap(),
        );
        let sent = harness.sent::<CombatInvocationsNotify>();
        assert_eq!(sent.len(), 1);
        let echoed = tunnel(sent[0].1.clone().into());

        let mut out = Vec::new();
        Version::V72.encode(&echoed, &mut out).unwrap();
        assert_eq!(out, body);
    }
}
