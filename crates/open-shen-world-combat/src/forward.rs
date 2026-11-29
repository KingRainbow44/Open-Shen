//! Combat notifies the server only forwards, as official `FightHandler` does.

use open_shen_ecs::prelude::*;
use open_shen_proto::Command;
use open_shen_proto::game::{
    AnimatorForceSetAirMoveNotify, EntityAiSyncNotify, EvtAnimatorParameterListNotify,
    EvtAnimatorParameterNotify, EvtAnimatorStateChangedNotify, EvtAvatarEnterFocusNotify,
    EvtAvatarExitFocusNotify, EvtAvatarUpdateFocusNotify, EvtBulletDeactiveNotify,
    EvtBulletHitNotify, EvtBulletMoveNotify, EvtDoSkillSuccNotify, EvtEntityRenderersChangedNotify,
    EvtEntityStartDieEndNotify, EvtFaceToDirNotify, EvtFaceToEntityNotify, EvtRushMoveNotify,
    EvtSetAttackTargetNotify, ForwardType, MassiveEntityElementOpBatchNotify, Vector,
    massive_entity_element_op_batch_notify::CheckShape,
};
use open_shen_types::{EntityCategory, EntityId, PeerId, SkillId};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::EntityKind;
use open_shen_world_scene::ids::entity_by_id;
use open_shen_world_scene::invoke::recipients;
use open_shen_world_scene::scene::players_in_scene;
use tracing::debug;

use crate::events::SkillSucceeded;
use crate::invoke::cache_attack_target;
use crate::mist_trial;
use crate::statistic;

/// A notify forwarded whole: what it is about, and the vectors official checks before that.
trait Forwarded: Command {
    fn forward_type(&self) -> ForwardType;

    fn entity_id(&self) -> u32;

    /// Official answers 201 and forwards nothing when one of these is not finite.
    fn vectors(&self) -> Vec<Option<&Vector>> {
        Vec::new()
    }

    fn forward_peer(&self) -> u32 {
        0
    }
}

pub(crate) fn register(r: &mut Registrar) {
    r.on_notify(on_do_skill_succ);
    r.on_notify(on_entity_ai_sync);
    r.on_notify(on_forwarded::<AnimatorForceSetAirMoveNotify>);
    r.on_notify(on_forwarded::<EvtAnimatorParameterListNotify>);
    r.on_notify(on_forwarded::<EvtAnimatorParameterNotify>);
    r.on_notify(on_forwarded::<EvtAnimatorStateChangedNotify>);
    r.on_notify(on_forwarded::<EvtAvatarEnterFocusNotify>);
    r.on_notify(on_forwarded::<EvtAvatarExitFocusNotify>);
    r.on_notify(on_forwarded::<EvtAvatarUpdateFocusNotify>);
    r.on_notify(on_forwarded::<EvtBulletDeactiveNotify>);
    r.on_notify(on_forwarded::<EvtBulletHitNotify>);
    r.on_notify(on_forwarded::<EvtBulletMoveNotify>);
    r.on_notify(on_forwarded::<EvtEntityRenderersChangedNotify>);
    r.on_notify(on_forwarded::<EvtEntityStartDieEndNotify>);
    r.on_notify(on_forwarded::<EvtFaceToDirNotify>);
    r.on_notify(on_forwarded::<EvtFaceToEntityNotify>);
    r.on_notify(on_forwarded::<EvtRushMoveNotify>);
    r.on_notify(on_massive_element_op);
    r.on_notify(on_set_attack_target);
}

fn on_forwarded<M: Forwarded>(world: &mut World, ctx: &HandlerCtx, msg: M) {
    if !msg.vectors().into_iter().flatten().all(is_finite) {
        debug!(
            "{:?} from {} has a non-finite vector, dropped",
            M::KIND,
            ctx.uid
        );
        return;
    }

    let Some(scene) = world.get::<ScenePresence>(ctx.player).map(|at| at.scene) else {
        return;
    };
    let about = entity_by_id(world, scene, EntityId::from_raw(msg.entity_id()));
    let peers: Vec<PeerId> = match msg.forward_peer() {
        0 => Vec::new(),
        peer => vec![PeerId(peer)],
    };

    forward_send(world, ctx, about, msg.forward_type(), &peers, msg);
}

/// Official `onEvtSetAttackTargetNotify`: cached as the combat invoke is, then forwarded.
fn on_set_attack_target(world: &mut World, ctx: &HandlerCtx, msg: EvtSetAttackTargetNotify) {
    let scene = world.get::<ScenePresence>(ctx.player).map(|at| at.scene);
    if let (Some(scene), Some(info)) = (scene, &msg.evt_set_attack_target_info) {
        cache_attack_target(world, scene, info);
    }

    on_forwarded(world, ctx, msg);
}

/// Official `onEvtDoSkillSuccNotify`: about the caster only when it is an avatar.
fn on_do_skill_succ(world: &mut World, ctx: &HandlerCtx, msg: EvtDoSkillSuccNotify) {
    if !msg.forward.as_ref().is_none_or(is_finite) {
        debug!(
            "skill notify from {} has a non-finite forward, dropped",
            ctx.uid
        );
        return;
    }

    let Some(scene) = world.get::<ScenePresence>(ctx.player).map(|at| at.scene) else {
        return;
    };
    let caster = entity_by_id(world, scene, EntityId::from_raw(msg.caster_id));
    let about = caster.filter(|caster| {
        world.get::<EntityKind>(*caster) == Some(&EntityKind(EntityCategory::Avatar))
    });
    if let Some(caster) = about {
        let succeeded = SkillSucceeded {
            uid: ctx.uid,
            caster,
            skill_id: SkillId(msg.skill_id),
        };
        emit(world, succeeded);
        statistic::on_skill(world, scene, caster, SkillId(msg.skill_id));
        mist_trial::on_skill(world, scene, caster, SkillId(msg.skill_id));
    }

    forward_send(world, ctx, about, msg.forward_type, &[], msg);
}

/// Official `onEntityAiSyncNotify`'s alert list, ids unresolved; an empty list ends every alert.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiSyncAlerts {
    pub player: Entity,
    pub scene: Entity,
    pub monsters: Vec<EntityId>,
}

impl Event for AiSyncAlerts {}

/// Official `onEntityAiSyncNotify`: the alert list to world-gadget, whole to the rest of the scene.
fn on_entity_ai_sync(world: &mut World, ctx: &HandlerCtx, msg: EntityAiSyncNotify) {
    let Some(scene) = world.get::<ScenePresence>(ctx.player).map(|at| at.scene) else {
        return;
    };
    let monsters = msg
        .local_avatar_alerted_monster_list
        .iter()
        .map(|raw| EntityId::from_raw(*raw))
        .collect();
    let alerts = AiSyncAlerts {
        player: ctx.player,
        scene,
        monsters,
    };
    emit(world, alerts);

    let mut others = players_in_scene(world, scene);
    others.retain(|uid| *uid != ctx.uid);

    if !others.is_empty() {
        send(world, Recipient::Players(others), msg);
    }
}

/// Official `Scene::getNextMassiveEntityOpIndex`: one count per scene, from 0.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
struct MassiveOpIndex(u32);

/// Official `onMassiveEntityElementOpBatchNotify`: grass and foliage element hits, to everyone.
fn on_massive_element_op(
    world: &mut World,
    ctx: &HandlerCtx,
    mut msg: MassiveEntityElementOpBatchNotify,
) {
    if !msg.attack_element_durability.is_finite()
        || !msg.check_shape.as_ref().is_none_or(shape_is_finite)
    {
        debug!("element op from {} is not finite, dropped", ctx.uid);
        return;
    }

    let Some(scene) = world.get::<ScenePresence>(ctx.player).map(|at| at.scene) else {
        return;
    };
    let Ok(mut scene_entity) = world.get_entity_mut(scene) else {
        debug!("element op from {} names a missing scene, dropped", ctx.uid);
        return;
    };

    let mut next = scene_entity
        .entry::<MassiveOpIndex>()
        .or_default()
        .into_mut();
    msg.op_idx = next.0;
    next.0 = next.0.wrapping_add(1);

    let everyone = players_in_scene(world, scene);
    send(world, Recipient::Players(everyone), msg);
}

/// Official `Vector3::isValid` on each vector, and the sphere radius.
fn shape_is_finite(shape: &CheckShape) -> bool {
    let finite = |vector: &Option<Vector>| vector.as_ref().is_none_or(is_finite);
    match shape {
        CheckShape::ShapeSphere(sphere) => finite(&sphere.center) && sphere.radius.is_finite(),
        CheckShape::ShapeBox(shape) => [
            &shape.center,
            &shape.axis0,
            &shape.axis1,
            &shape.axis2,
            &shape.extents,
        ]
        .into_iter()
        .all(finite),
    }
}

/// Official sit down and stand up: `Scene::notifyAllPlayer` excluding nobody, so the sender too.
pub(crate) fn on_to_whole_scene<M: Command>(world: &mut World, ctx: &HandlerCtx, msg: M) {
    let Some(scene) = world.get::<ScenePresence>(ctx.player).map(|at| at.scene) else {
        return;
    };
    let everyone = players_in_scene(world, scene);

    send(world, Recipient::Players(everyone), msg);
}

/// Official `forwardSendPacket` with `should_be_authority` false.
fn forward_send<M: Command>(
    world: &mut World,
    ctx: &HandlerCtx,
    about: Option<Entity>,
    forward: ForwardType,
    peers: &[PeerId],
    msg: M,
) {
    let receivers = recipients(world, ctx.uid, about, forward, peers);
    if !receivers.is_empty() {
        send(world, Recipient::Players(receivers), msg);
    }
}

/// Official `Vector3::isValid`.
pub(crate) fn is_finite(vector: &Vector) -> bool {
    vector.x.is_finite() && vector.y.is_finite() && vector.z.is_finite()
}

impl Forwarded for EvtAnimatorParameterNotify {
    fn forward_type(&self) -> ForwardType {
        self.forward_type
    }

    fn entity_id(&self) -> u32 {
        self.animator_param_info
            .as_ref()
            .map_or(0, |info| info.entity_id)
    }
}

/// 7.2 only: no forward type; the client applies it only to an entity it has no authority over.
impl Forwarded for EvtAnimatorParameterListNotify {
    fn forward_type(&self) -> ForwardType {
        ForwardType::TO_ALL_EXCEPT_CUR
    }

    fn entity_id(&self) -> u32 {
        self.entity_id
    }
}

impl Forwarded for EvtFaceToDirNotify {
    fn forward_type(&self) -> ForwardType {
        self.forward_type
    }

    fn entity_id(&self) -> u32 {
        self.evt_face_to_dir_info
            .as_ref()
            .map_or(0, |info| info.entity_id)
    }

    fn vectors(&self) -> Vec<Option<&Vector>> {
        let info = self.evt_face_to_dir_info.as_ref();
        vec![info.and_then(|info| info.face_dir.as_ref())]
    }
}

impl Forwarded for EvtFaceToEntityNotify {
    fn forward_type(&self) -> ForwardType {
        self.forward_type
    }

    fn entity_id(&self) -> u32 {
        self.entity_id
    }
}

impl Forwarded for EvtSetAttackTargetNotify {
    fn forward_type(&self) -> ForwardType {
        self.forward_type
    }

    fn entity_id(&self) -> u32 {
        let info = self.evt_set_attack_target_info.as_ref();
        info.map_or(0, |info| info.entity_id)
    }
}

impl Forwarded for EvtAnimatorStateChangedNotify {
    fn forward_type(&self) -> ForwardType {
        self.forward_type
    }

    fn entity_id(&self) -> u32 {
        let info = self.evt_animator_state_changed_info.as_ref();
        info.map_or(0, |info| info.entity_id)
    }

    fn vectors(&self) -> Vec<Option<&Vector>> {
        let info = self.evt_animator_state_changed_info.as_ref();
        vec![info.and_then(|info| info.pos.as_ref())]
    }
}

impl Forwarded for EvtRushMoveNotify {
    fn forward_type(&self) -> ForwardType {
        self.forward_type
    }

    fn entity_id(&self) -> u32 {
        self.evt_rush_move_info
            .as_ref()
            .map_or(0, |info| info.entity_id)
    }

    fn vectors(&self) -> Vec<Option<&Vector>> {
        let Some(info) = self.evt_rush_move_info.as_ref() else {
            return Vec::new();
        };
        vec![
            info.velocity.as_ref(),
            info.pos.as_ref(),
            info.rush_attack_target_pos.as_ref(),
            info.rush_to_pos.as_ref(),
        ]
    }
}

impl Forwarded for EvtBulletHitNotify {
    fn forward_type(&self) -> ForwardType {
        self.forward_type
    }

    fn entity_id(&self) -> u32 {
        self.entity_id
    }

    fn vectors(&self) -> Vec<Option<&Vector>> {
        vec![self.hit_point.as_ref(), self.hit_normal.as_ref()]
    }

    fn forward_peer(&self) -> u32 {
        self.forward_peer
    }
}

impl Forwarded for EvtBulletDeactiveNotify {
    fn forward_type(&self) -> ForwardType {
        self.forward_type
    }

    fn entity_id(&self) -> u32 {
        self.entity_id
    }

    fn vectors(&self) -> Vec<Option<&Vector>> {
        vec![self.disappear_pos.as_ref()]
    }
}

impl Forwarded for EvtBulletMoveNotify {
    fn forward_type(&self) -> ForwardType {
        self.forward_type
    }

    fn entity_id(&self) -> u32 {
        self.entity_id
    }
}

impl Forwarded for EvtAvatarEnterFocusNotify {
    fn forward_type(&self) -> ForwardType {
        self.forward_type
    }

    fn entity_id(&self) -> u32 {
        self.entity_id
    }

    fn vectors(&self) -> Vec<Option<&Vector>> {
        vec![self.focus_forward.as_ref()]
    }
}

impl Forwarded for EvtAvatarUpdateFocusNotify {
    fn forward_type(&self) -> ForwardType {
        self.forward_type
    }

    fn entity_id(&self) -> u32 {
        self.entity_id
    }

    fn vectors(&self) -> Vec<Option<&Vector>> {
        vec![self.focus_forward.as_ref()]
    }
}

impl Forwarded for EvtAvatarExitFocusNotify {
    fn forward_type(&self) -> ForwardType {
        self.forward_type
    }

    fn entity_id(&self) -> u32 {
        self.entity_id
    }

    fn vectors(&self) -> Vec<Option<&Vector>> {
        vec![self.finish_forward.as_ref()]
    }
}

impl Forwarded for EvtEntityStartDieEndNotify {
    fn forward_type(&self) -> ForwardType {
        self.forward_type
    }

    fn entity_id(&self) -> u32 {
        self.entity_id
    }
}

impl Forwarded for EvtEntityRenderersChangedNotify {
    fn forward_type(&self) -> ForwardType {
        self.forward_type
    }

    fn entity_id(&self) -> u32 {
        self.entity_id
    }
}

impl Forwarded for AnimatorForceSetAirMoveNotify {
    fn forward_type(&self) -> ForwardType {
        self.forward_type
    }

    fn entity_id(&self) -> u32 {
        self.entity_id
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        EvtAvatarSitDownNotify, EvtAvatarStandUpNotify, EvtSetAttackTargetInfo, ShapeBox,
        ShapeSphere,
    };
    use open_shen_types::FightProp;
    use open_shen_world_scene::peer::{Peers, assign_peer};
    use open_shen_world_scene::world::{WorldMode, WorldState};

    use super::*;
    use crate::invoke::AttackTarget;
    use crate::props::testing::with_base;
    use crate::testing::{GUEST, OWNER, Scene};

    fn setup() -> (Scene, HandlerCtx) {
        let mut scene = Scene::new();
        let guest = scene.guest();
        let player = scene.player;
        let state = WorldState {
            owner: OWNER,
            mode: WorldMode::Multi,
            main_scene: None,
            root: scene.scene,
            owner_pause: ClockState::Running,
        };
        scene.world.insert_resource(state);
        scene.world.init_resource::<Peers>();
        assign_peer(&mut scene.world, player).unwrap();
        assign_peer(&mut scene.world, guest).unwrap();
        let ctx = HandlerCtx {
            uid: OWNER,
            player,
            client_seq: open_shen_types::ClientSeq(1),
            sent_ms: None,
        };
        (scene, ctx)
    }

    fn monster(scene: &mut Scene) -> Entity {
        scene.monster(with_base(&[(FightProp::BaseHp, 100.0)]))
    }

    fn finite(x: f32) -> Option<Vector> {
        Some(Vector {
            x,
            y: 0.0,
            z: 0.0,
            ..Vector::default()
        })
    }

    #[test]
    fn a_forwarded_notify_goes_by_its_type_to_the_viewers_of_its_entity() {
        let (mut scene, ctx) = setup();
        let (seen, unseen) = (monster(&mut scene), monster(&mut scene));
        scene.show(seen);
        let face = |scene: &Scene, entity| EvtFaceToEntityNotify {
            entity_id: scene.entity_id(entity),
            forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
            ..EvtFaceToEntityNotify::default()
        };

        let (to_seen, to_unseen) = (face(&scene, seen), face(&scene, unseen));
        on_forwarded(&mut scene.world, &ctx, to_seen);
        on_forwarded(&mut scene.world, &ctx, to_unseen);

        let sent = scene.sent::<EvtFaceToEntityNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Players(vec![GUEST]));
        assert_eq!(sent[0].1.entity_id, scene.entity_id(seen));
    }

    #[test]
    fn an_animator_parameter_list_goes_to_the_other_viewers_of_its_entity() {
        let (mut scene, ctx) = setup();
        let (seen, unseen) = (monster(&mut scene), monster(&mut scene));
        scene.show(seen);
        let list = |scene: &Scene, entity| EvtAnimatorParameterListNotify {
            entity_id: scene.entity_id(entity),
            ..EvtAnimatorParameterListNotify::default()
        };

        let (to_seen, to_unseen) = (list(&scene, seen), list(&scene, unseen));
        on_forwarded(&mut scene.world, &ctx, to_seen.clone());
        on_forwarded(&mut scene.world, &ctx, to_unseen);

        let sent = scene.sent::<EvtAnimatorParameterListNotify>();
        assert_eq!(sent, vec![(Recipient::Players(vec![GUEST]), to_seen)]);
    }

    #[test]
    fn a_standalone_attack_target_is_cached_on_the_monster_and_forwarded() {
        let (mut scene, ctx) = setup();
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 100.0)]));
        let attacker = monster(&mut scene);
        scene.show(attacker);
        let target = scene.entity_id(avatar);
        let notify = EvtSetAttackTargetNotify {
            evt_set_attack_target_info: Some(EvtSetAttackTargetInfo {
                entity_id: scene.entity_id(attacker),
                attack_target_id: target,
                ..EvtSetAttackTargetInfo::default()
            }),
            forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
            ..EvtSetAttackTargetNotify::default()
        };

        on_set_attack_target(&mut scene.world, &ctx, notify);

        let cached = scene.world.get::<AttackTarget>(attacker);
        assert_eq!(cached, Some(&AttackTarget(EntityId::from_raw(target))));
        let sent = scene.sent::<EvtSetAttackTargetNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Players(vec![GUEST]));
    }

    #[test]
    fn a_notify_with_a_non_finite_vector_is_not_forwarded() {
        let (mut scene, ctx) = setup();
        let rush = |to: f32| EvtRushMoveNotify {
            evt_rush_move_info: Some(open_shen_proto::game::EvtRushMoveInfo {
                velocity: finite(1.0),
                rush_to_pos: finite(to),
                ..Default::default()
            }),
            forward_type: ForwardType::TO_ALL,
            ..EvtRushMoveNotify::default()
        };

        on_forwarded(&mut scene.world, &ctx, rush(f32::NAN));
        on_forwarded(&mut scene.world, &ctx, rush(f32::INFINITY));
        assert!(scene.sent::<EvtRushMoveNotify>().is_empty());

        on_forwarded(&mut scene.world, &ctx, rush(2.0));
        assert_eq!(scene.sent::<EvtRushMoveNotify>().len(), 1);
    }

    #[test]
    fn a_bullet_hit_for_a_peer_goes_to_that_peer_alone() {
        let (mut scene, ctx) = setup();
        let hit = EvtBulletHitNotify {
            forward_type: ForwardType::TO_PEER,
            forward_peer: 2,
            hit_point: finite(3.0),
            ..EvtBulletHitNotify::default()
        };

        on_forwarded(&mut scene.world, &ctx, hit);

        let sent = scene.sent::<EvtBulletHitNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Players(vec![GUEST]));
    }

    #[test]
    fn a_skill_notify_is_about_its_caster_only_when_the_caster_is_an_avatar() {
        let (mut scene, ctx) = setup();
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 100.0)]));
        let unseen = monster(&mut scene);
        let skill = |scene: &Scene, caster| EvtDoSkillSuccNotify {
            caster_id: scene.entity_id(caster),
            forward_type: ForwardType::TO_ALL,
            skill_id: 10_024,
            ..EvtDoSkillSuccNotify::default()
        };

        let (by_avatar, by_monster) = (skill(&scene, avatar), skill(&scene, unseen));
        on_do_skill_succ(&mut scene.world, &ctx, by_avatar.clone());
        assert!(scene.sent::<EvtDoSkillSuccNotify>().is_empty());

        scene.show(avatar);
        on_do_skill_succ(&mut scene.world, &ctx, by_avatar.clone());
        on_do_skill_succ(&mut scene.world, &ctx, by_monster);
        let sent = scene.sent::<EvtDoSkillSuccNotify>();
        assert_eq!(sent.len(), 2);
        assert!(
            sent.iter()
                .all(|(to, _)| *to == Recipient::Players(vec![OWNER, GUEST]))
        );

        let mut bad = by_avatar;
        bad.forward = finite(f32::NAN);
        on_do_skill_succ(&mut scene.world, &ctx, bad);
        assert!(scene.sent::<EvtDoSkillSuccNotify>().is_empty());
    }

    #[test]
    fn an_ai_sync_goes_whole_to_everyone_else_in_the_scene() {
        let (mut scene, ctx) = setup();
        let sync = EntityAiSyncNotify {
            local_avatar_alerted_monster_list: vec![7],
            ..EntityAiSyncNotify::default()
        };

        on_entity_ai_sync(&mut scene.world, &ctx, sync.clone());

        let sent = scene.sent::<EntityAiSyncNotify>();
        assert_eq!(sent, vec![(Recipient::Players(vec![GUEST]), sync)]);
    }

    #[test]
    fn an_ai_sync_hands_its_alert_list_to_subscribers() {
        let (mut scene, ctx) = setup();
        let sync = EntityAiSyncNotify {
            local_avatar_alerted_monster_list: vec![7, 9],
            ..EntityAiSyncNotify::default()
        };

        on_entity_ai_sync(&mut scene.world, &ctx, sync);

        let alerts = AiSyncAlerts {
            player: scene.player,
            scene: scene.scene,
            monsters: vec![EntityId::from_raw(7), EntityId::from_raw(9)],
        };
        assert_eq!(scene.events::<AiSyncAlerts>(), [alerts]);
    }

    #[test]
    fn a_sit_down_and_a_stand_up_go_to_the_whole_scene_sender_included() {
        let (mut scene, ctx) = setup();
        let sit = EvtAvatarSitDownNotify {
            chair_id: 3,
            ..EvtAvatarSitDownNotify::default()
        };
        let stand = EvtAvatarStandUpNotify {
            chair_id: 3,
            ..EvtAvatarStandUpNotify::default()
        };

        on_to_whole_scene(&mut scene.world, &ctx, sit.clone());
        on_to_whole_scene(&mut scene.world, &ctx, stand.clone());

        let everyone = Recipient::Players(vec![OWNER, GUEST]);
        let sat = scene.sent::<EvtAvatarSitDownNotify>();
        assert_eq!(sat, vec![(everyone.clone(), sit)]);
        let stood = scene.sent::<EvtAvatarStandUpNotify>();
        assert_eq!(stood, vec![(everyone, stand)]);
    }

    #[test]
    fn a_massive_element_op_reaches_the_whole_scene_unless_a_shape_is_not_finite() {
        let (mut scene, ctx) = setup();
        let burn = MassiveEntityElementOpBatchNotify {
            attack_element_durability: 50.0,
            check_shape: Some(CheckShape::ShapeBox(ShapeBox {
                center: Some(Vector {
                    x: 1.0,
                    ..Vector::default()
                }),
                ..ShapeBox::default()
            })),
            ..MassiveEntityElementOpBatchNotify::default()
        };
        let broken = MassiveEntityElementOpBatchNotify {
            check_shape: Some(CheckShape::ShapeSphere(ShapeSphere {
                radius: f32::NAN,
                ..ShapeSphere::default()
            })),
            ..burn.clone()
        };

        on_massive_element_op(&mut scene.world, &ctx, burn.clone());
        on_massive_element_op(&mut scene.world, &ctx, broken);

        let everyone = Recipient::Players(vec![OWNER, GUEST]);
        let sent = scene.sent::<MassiveEntityElementOpBatchNotify>();
        assert_eq!(sent, vec![(everyone, burn)]);
    }

    #[test]
    fn a_massive_element_op_gets_the_scene_op_index_and_keeps_the_sender_fields() {
        let (mut scene, ctx) = setup();
        let fire = MassiveEntityElementOpBatchNotify {
            source_element_type: 1,
            reaction_source_type: 2,
            user_id: OWNER.into(),
            op_idx: 7,
            attack_element_durability: 25.0,
            ..MassiveEntityElementOpBatchNotify::default()
        };

        on_massive_element_op(&mut scene.world, &ctx, fire.clone());
        on_massive_element_op(&mut scene.world, &ctx, fire.clone());

        let sent = scene.sent::<MassiveEntityElementOpBatchNotify>();
        let first = MassiveEntityElementOpBatchNotify {
            op_idx: 0,
            ..fire.clone()
        };
        let second = MassiveEntityElementOpBatchNotify { op_idx: 1, ..fire };
        let everyone = Recipient::Players(vec![OWNER, GUEST]);
        assert_eq!(sent, vec![(everyone.clone(), first), (everyone, second)]);
    }

    #[test]
    fn a_dropped_massive_element_op_takes_no_op_index() {
        let (mut scene, ctx) = setup();
        let burn = MassiveEntityElementOpBatchNotify {
            attack_element_durability: 50.0,
            op_idx: 7,
            ..MassiveEntityElementOpBatchNotify::default()
        };
        let broken = MassiveEntityElementOpBatchNotify {
            attack_element_durability: f32::INFINITY,
            ..burn.clone()
        };

        on_massive_element_op(&mut scene.world, &ctx, broken);
        on_massive_element_op(&mut scene.world, &ctx, burn.clone());

        let sent = scene.sent::<MassiveEntityElementOpBatchNotify>();
        let first = MassiveEntityElementOpBatchNotify { op_idx: 0, ..burn };
        assert_eq!(sent, vec![(Recipient::Players(vec![OWNER, GUEST]), first)]);
    }

    #[test]
    fn each_scene_counts_its_own_massive_element_op_index() {
        let (mut scene, ctx) = setup();
        let (guest, _) = scene
            .world
            .query::<(Entity, &PlayerUid)>()
            .iter(&scene.world)
            .find(|(_, uid)| uid.0 == GUEST)
            .unwrap();
        let elsewhere = scene.world.spawn_empty().id();
        scene.world.get_mut::<ScenePresence>(guest).unwrap().scene = elsewhere;
        let guest_ctx = HandlerCtx {
            uid: GUEST,
            player: guest,
            ..ctx
        };
        let burn = MassiveEntityElementOpBatchNotify {
            attack_element_durability: 50.0,
            ..MassiveEntityElementOpBatchNotify::default()
        };

        on_massive_element_op(&mut scene.world, &ctx, burn.clone());
        on_massive_element_op(&mut scene.world, &ctx, burn.clone());
        on_massive_element_op(&mut scene.world, &guest_ctx, burn.clone());

        let stamped = |op_idx| MassiveEntityElementOpBatchNotify {
            op_idx,
            ..burn.clone()
        };
        let (owner, guest) = (
            Recipient::Players(vec![OWNER]),
            Recipient::Players(vec![GUEST]),
        );
        let sent = scene.sent::<MassiveEntityElementOpBatchNotify>();
        assert_eq!(
            sent,
            vec![
                (owner.clone(), stamped(0)),
                (owner, stamped(1)),
                (guest, stamped(0)),
            ]
        );
    }

    #[test]
    fn a_forwarded_notify_from_a_player_outside_any_scene_is_dropped() {
        let (mut scene, ctx) = setup();
        let player = scene.player;
        scene.world.entity_mut(player).remove::<ScenePresence>();
        let die = EvtEntityStartDieEndNotify {
            forward_type: ForwardType::TO_ALL,
            ..EvtEntityStartDieEndNotify::default()
        };

        on_forwarded(&mut scene.world, &ctx, die);
        on_entity_ai_sync(&mut scene.world, &ctx, EntityAiSyncNotify::default());
        on_to_whole_scene(&mut scene.world, &ctx, EvtAvatarSitDownNotify::default());

        assert!(scene.sent::<EvtEntityStartDieEndNotify>().is_empty());
        assert!(scene.sent::<EntityAiSyncNotify>().is_empty());
        assert!(scene.events::<AiSyncAlerts>().is_empty());
        assert!(scene.sent::<EvtAvatarSitDownNotify>().is_empty());
    }
}
