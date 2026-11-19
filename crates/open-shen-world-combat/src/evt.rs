//! The standalone hit notifies: each hit as in a combat invoke, then the notify forwarded whole.

use std::sync::atomic::{AtomicU32, Ordering};

use open_shen_ecs::prelude::*;
use open_shen_proto::Command;
use open_shen_proto::game::{EvtBeingHitNotify, EvtBeingHitsCombineNotify, ForwardType};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::invoke::{InvokeCtx, recipients};
use open_shen_world_scene::peer::Peer;
use tracing::warn;

use crate::hit::{CombatLimits, take_hit};

/// Official `onEvtBeingHitsCombineNotify` takes this many hits and ignores the rest.
const MAX_COMBINED_HITS: usize = 50;

/// Official `onEvtBeingHitNotify` forwards even a hit it refused, about no creature.
pub(crate) fn on_being_hit(world: &mut World, ctx: &HandlerCtx, mut msg: EvtBeingHitNotify) {
    let Some(invoke) = invoke_ctx(world, ctx) else {
        return;
    };
    take_hit(world, &invoke, msg.being_hit_info.get_or_insert_default());
    let forward = msg.forward_type;
    forward_whole(world, ctx, msg, forward);
}

/// Official `onEvtBeingHitsCombineNotify` forwards to everyone whatever the notify asks.
pub(crate) fn on_being_hits_combine(
    world: &mut World,
    ctx: &HandlerCtx,
    mut msg: EvtBeingHitsCombineNotify,
) {
    let Some(invoke) = invoke_ctx(world, ctx) else {
        return;
    };
    let count = msg.evt_being_hit_info_list.len();
    if count > MAX_COMBINED_HITS {
        warn_too_many_hits(count, ctx);
    }
    for info in msg
        .evt_being_hit_info_list
        .iter_mut()
        .take(MAX_COMBINED_HITS)
    {
        take_hit(world, &invoke, info);
    }

    // Official forwards the unchecked tail too; a strict switch must not let it through.
    let limits = *world.resource::<CombatLimits>();
    if limits.max_hit_damage.is_some() || limits.check_hit_sender {
        msg.evt_being_hit_info_list.truncate(MAX_COMBINED_HITS);
    }

    forward_whole(world, ctx, msg, ForwardType::TO_ALL);
}

fn warn_too_many_hits(count: usize, ctx: &HandlerCtx) {
    static OVERSIZED: AtomicU32 = AtomicU32::new(0);
    let seen = OVERSIZED.fetch_add(1, Ordering::Relaxed) + 1;
    if seen == 1 || seen.is_power_of_two() {
        warn!(
            "evt_being_hit_info_list too large: {count} from {} ({seen} so far)",
            ctx.uid
        );
    }
}

/// 039's context for a sender in a scene with a peer, as its combat invoke handler builds it.
fn invoke_ctx(world: &World, ctx: &HandlerCtx) -> Option<InvokeCtx> {
    let scene = world.get::<ScenePresence>(ctx.player)?.scene;
    let Peer(peer) = *world.get::<Peer>(ctx.player)?;
    Some(InvokeCtx {
        uid: ctx.uid,
        player: ctx.player,
        scene,
        peer,
    })
}

/// Official `forwardSendPacket` about no creature: the sender's scene, by `forward`.
fn forward_whole<M: Command>(world: &mut World, ctx: &HandlerCtx, msg: M, forward: ForwardType) {
    let receivers = recipients(world, ctx.uid, None, forward, &[]);
    if !receivers.is_empty() {
        send(world, Recipient::Players(receivers), msg);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{AttackResult, EvtBeingHitInfo};
    use open_shen_types::{ClientSeq, EntityCategory, EntityId, FightProp, PeerId};

    use super::*;
    use crate::hit::PendingHits;
    use crate::props::testing::with_base;
    use crate::testing::{GUEST, OWNER, Scene};

    fn hit_info(scene: &Scene, attacker: Entity, defender: Entity, damage: f32) -> EvtBeingHitInfo {
        let attack = AttackResult {
            attacker_id: scene.entity_id(attacker),
            defense_id: scene.entity_id(defender),
            damage,
            ..AttackResult::default()
        };
        EvtBeingHitInfo {
            attack_result: Some(attack),
            ..EvtBeingHitInfo::default()
        }
    }

    fn setup() -> (Scene, Entity, Entity, HandlerCtx) {
        let mut scene = Scene::new();
        scene.guest();
        let player = scene.player;
        scene.world.entity_mut(player).insert(Peer(PeerId(1)));
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 100.0)]));
        let monster = scene.monster(with_base(&[(FightProp::BaseHp, 100.0)]));
        let ctx = HandlerCtx {
            uid: OWNER,
            player,
            client_seq: ClientSeq(1),
            sent_ms: None,
        };
        (scene, avatar, monster, ctx)
    }

    fn pending(scene: &Scene) -> usize {
        scene.world.resource::<PendingHits>().0.len()
    }

    #[test]
    fn a_standalone_being_hit_notify_is_validated_then_forwarded_whole() {
        let (mut scene, avatar, monster, ctx) = setup();
        let mut unknown = hit_info(&scene, avatar, monster, 30.0);
        let missing = EntityId::new(EntityCategory::Avatar, 99).unwrap();
        unknown.attack_result.as_mut().unwrap().attacker_id = missing.raw();
        let msg = |info| EvtBeingHitNotify {
            being_hit_info: Some(info),
            forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
            ..EvtBeingHitNotify::default()
        };

        let accepted = msg(hit_info(&scene, avatar, monster, 30.0));
        on_being_hit(&mut scene.world, &ctx, accepted);
        on_being_hit(&mut scene.world, &ctx, msg(unknown));

        assert_eq!(pending(&scene), 1);
        let sent = scene.sent::<EvtBeingHitNotify>();
        let damage = |index: usize| {
            let info = sent[index].1.being_hit_info.as_ref().unwrap();
            info.attack_result.as_ref().unwrap().damage
        };
        assert_eq!(sent[0].0, Recipient::Players(vec![GUEST]));
        assert_eq!((damage(0), damage(1)), (30.0, 0.0));
    }

    #[test]
    fn a_combined_notify_takes_every_hit_and_goes_to_everyone() {
        let (mut scene, avatar, monster, ctx) = setup();
        let msg = EvtBeingHitsCombineNotify {
            evt_being_hit_info_list: vec![
                hit_info(&scene, avatar, monster, 10.0),
                hit_info(&scene, monster, avatar, 20.0),
            ],
            forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
            ..EvtBeingHitsCombineNotify::default()
        };

        on_being_hits_combine(&mut scene.world, &ctx, msg);

        assert_eq!(pending(&scene), 2);
        let [(to, _)] = scene
            .sent::<EvtBeingHitsCombineNotify>()
            .try_into()
            .unwrap();
        assert_eq!(to, Recipient::Players(vec![OWNER, GUEST]));
    }

    #[test]
    fn a_combined_notify_takes_only_its_first_50_hits_but_forwards_them_all() {
        let (mut scene, avatar, monster, ctx) = setup();
        let msg = EvtBeingHitsCombineNotify {
            evt_being_hit_info_list: vec![hit_info(&scene, avatar, monster, 1.0); 51],
            ..EvtBeingHitsCombineNotify::default()
        };

        on_being_hits_combine(&mut scene.world, &ctx, msg);

        assert_eq!(pending(&scene), 50);
        let [(_, forwarded)] = scene
            .sent::<EvtBeingHitsCombineNotify>()
            .try_into()
            .unwrap();
        assert_eq!(forwarded.evt_being_hit_info_list.len(), 51);
    }

    #[test]
    fn a_combined_notify_under_a_strict_switch_forwards_only_the_hits_it_took() {
        let (mut scene, avatar, monster, ctx) = setup();
        scene.world.insert_resource(CombatLimits {
            max_hit_damage: Some(1.0),
            ..CombatLimits::default()
        });
        let mut hits = vec![hit_info(&scene, avatar, monster, 1.0); 50];
        hits.push(hit_info(&scene, avatar, monster, 1e9));
        let msg = EvtBeingHitsCombineNotify {
            evt_being_hit_info_list: hits,
            ..EvtBeingHitsCombineNotify::default()
        };

        on_being_hits_combine(&mut scene.world, &ctx, msg);

        let [(_, forwarded)] = scene
            .sent::<EvtBeingHitsCombineNotify>()
            .try_into()
            .unwrap();
        let list = &forwarded.evt_being_hit_info_list;
        assert_eq!(list.len(), 50);
        assert!(
            list.iter()
                .all(|info| info.attack_result.as_ref().unwrap().damage <= 1.0)
        );
    }

    #[test]
    fn a_hit_over_the_damage_limit_is_forwarded_with_no_damage() {
        let (mut scene, avatar, monster, ctx) = setup();
        scene.world.insert_resource(CombatLimits {
            max_hit_damage: Some(1.0),
            ..CombatLimits::default()
        });
        let single = EvtBeingHitNotify {
            being_hit_info: Some(hit_info(&scene, avatar, monster, 1e9)),
            forward_type: ForwardType::TO_ALL,
            ..EvtBeingHitNotify::default()
        };
        let combined = EvtBeingHitsCombineNotify {
            evt_being_hit_info_list: vec![hit_info(&scene, avatar, monster, 1e9)],
            ..EvtBeingHitsCombineNotify::default()
        };

        on_being_hit(&mut scene.world, &ctx, single);
        on_being_hits_combine(&mut scene.world, &ctx, combined);

        assert_eq!(pending(&scene), 0);
        let damage = |info: &EvtBeingHitInfo| info.attack_result.as_ref().unwrap().damage;
        let [(_, single)] = scene.sent::<EvtBeingHitNotify>().try_into().unwrap();
        assert_eq!(damage(single.being_hit_info.as_ref().unwrap()), 0.0);
        let [(_, combined)] = scene
            .sent::<EvtBeingHitsCombineNotify>()
            .try_into()
            .unwrap();
        assert_eq!(damage(&combined.evt_being_hit_info_list[0]), 0.0);
    }

    #[test]
    fn a_hit_notify_from_a_player_outside_any_scene_is_dropped() {
        let (mut scene, avatar, monster, ctx) = setup();
        let player = scene.player;
        scene.world.entity_mut(player).remove::<ScenePresence>();
        let msg = EvtBeingHitNotify {
            being_hit_info: Some(hit_info(&scene, avatar, monster, 30.0)),
            forward_type: ForwardType::TO_ALL,
            ..EvtBeingHitNotify::default()
        };

        on_being_hit(&mut scene.world, &ctx, msg);

        assert_eq!(pending(&scene), 0);
        assert!(scene.sent::<EvtBeingHitNotify>().is_empty());
    }
}
