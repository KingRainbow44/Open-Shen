//! The `CombatInvocationsNotify` arguments official 3.4 stores state from.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::combat_invoke_entry::CombatData;
use open_shen_proto::game::{
    CombatInvokeEntry, EntityClientExtraInfo, EvtSetAttackTargetInfo, SceneEntityInfo,
};
use open_shen_types::{EntityCategory, EntityId, Vec3};
use open_shen_world_scene::entity::EntityKind;
use open_shen_world_scene::ids::entity_by_id;
use open_shen_world_scene::invoke::{InvokeCtx, InvokeVerdict};

use crate::forward::is_finite;

/// Official `Entity::skill_anchor_position_`, returned in the entity's authority info.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct SkillAnchor(pub Vec3);

/// Official `Monster::attack_target_id_`; world-gadget does not send it to viewers yet.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttackTarget(pub EntityId);

/// `SET_ATTACK_TARGET`: cached on a monster whoever sent it; 039 forwards it under authority.
pub(crate) fn on_set_attack_target(
    world: &mut World,
    ctx: &InvokeCtx,
    entry: &mut CombatInvokeEntry,
) -> InvokeVerdict {
    if let CombatData::SetAttackTarget(info) = &entry.combat_data {
        cache_attack_target(world, ctx.scene, info);
    }

    InvokeVerdict::Forward { about: None }
}

/// Official `Monster::cacheAttackTargetInfo`, for the invoke and the standalone notify alike.
pub(crate) fn cache_attack_target(world: &mut World, scene: Entity, info: &EvtSetAttackTargetInfo) {
    let Some(monster) = entity_by_id(world, scene, EntityId::from_raw(info.entity_id)) else {
        return;
    };

    let kind = world.get::<EntityKind>(monster).map(|kind| kind.0);
    if kind == Some(EntityCategory::Monster) {
        let target = AttackTarget(EntityId::from_raw(info.attack_target_id));
        world.entity_mut(monster).insert(target);
    }
}

/// `SKILL_ANCHOR_POSITION_NTF`: a finite one stored on any entity of the scene, never forwarded.
pub(crate) fn on_skill_anchor(
    world: &mut World,
    ctx: &InvokeCtx,
    entry: &mut CombatInvokeEntry,
) -> InvokeVerdict {
    if let CombatData::SkillAnchorPositionNtf(info) = &entry.combat_data
        && let Some(entity) = entity_by_id(world, ctx.scene, EntityId::from_raw(info.entity_id))
    {
        let vector = info.skill_anchor_position.as_ref();
        if vector.is_none_or(is_finite) {
            let pos = vector.map(from_vector).unwrap_or_default();
            world.entity_mut(entity).insert(SkillAnchor(pos));
        }
    }

    InvokeVerdict::Drop
}

/// `InfoHooks::entity`, as official `Entity::toClient` fills `client_extra_info`.
pub(crate) fn anchor_info(world: &World, entity: Entity, info: &mut SceneEntityInfo) {
    let Some(anchor) = world.get::<SkillAnchor>(entity) else {
        return;
    };
    let extra = EntityClientExtraInfo {
        skill_anchor_position: Some(to_vector(anchor.0)),
        ..EntityClientExtraInfo::default()
    };
    let authority = info.entity_authority_info.get_or_insert_default();
    authority.client_extra_info = Some(extra);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{EvtSyncSkillAnchorPosition, Vector};
    use open_shen_types::{FightProp, PeerId};
    use open_shen_world_scene::info::{InfoHooks, build_entity_info};

    use super::*;
    use crate::props::testing::with_base;
    use crate::testing::{OWNER, Scene};

    const ANCHOR: Vec3 = Vec3::new(10.0, 2.5, -4.0);

    fn ctx(scene: &Scene) -> InvokeCtx {
        InvokeCtx {
            uid: OWNER,
            player: scene.player,
            scene: scene.scene,
            peer: PeerId(1),
        }
    }

    fn anchor_entry(entity_id: u32) -> CombatInvokeEntry {
        CombatInvokeEntry {
            combat_data: CombatData::SkillAnchorPositionNtf(EvtSyncSkillAnchorPosition {
                skill_anchor_position: Some(to_vector(ANCHOR)),
                entity_id,
                ..EvtSyncSkillAnchorPosition::default()
            }),
            ..CombatInvokeEntry::default()
        }
    }

    fn target_entry(entity_id: u32, attack_target_id: u32) -> CombatInvokeEntry {
        CombatInvokeEntry {
            combat_data: CombatData::SetAttackTarget(EvtSetAttackTargetInfo {
                entity_id,
                attack_target_id,
                ..EvtSetAttackTargetInfo::default()
            }),
            ..CombatInvokeEntry::default()
        }
    }

    #[test]
    fn skill_anchor_is_stored_and_not_forwarded() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 100.0)]));
        let ctx = ctx(&scene);
        let mut entry = anchor_entry(scene.entity_id(avatar));

        let verdict = on_skill_anchor(&mut scene.world, &ctx, &mut entry);

        assert_eq!(verdict, InvokeVerdict::Drop);
        assert_eq!(
            scene.world.get::<SkillAnchor>(avatar),
            Some(&SkillAnchor(ANCHOR))
        );
    }

    #[test]
    fn a_non_finite_skill_anchor_is_not_stored() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 100.0)]));
        let ctx = ctx(&scene);
        let mut entry = anchor_entry(scene.entity_id(avatar));
        if let CombatData::SkillAnchorPositionNtf(info) = &mut entry.combat_data {
            info.skill_anchor_position = Some(Vector {
                y: f32::NAN,
                ..Vector::default()
            });
        }

        let verdict = on_skill_anchor(&mut scene.world, &ctx, &mut entry);

        assert_eq!(verdict, InvokeVerdict::Drop);
        assert_eq!(scene.world.get::<SkillAnchor>(avatar), None);
    }

    #[test]
    fn a_stored_skill_anchor_appears_in_the_authority_info() {
        let mut scene = Scene::new();
        let monster = scene.monster(with_base(&[(FightProp::BaseHp, 100.0)]));
        scene.world.init_resource::<InfoHooks>();
        scene
            .world
            .resource_mut::<InfoHooks>()
            .entity
            .push(anchor_info);
        let bare = build_entity_info(&scene.world, monster);
        scene.world.entity_mut(monster).insert(SkillAnchor(ANCHOR));

        let info = build_entity_info(&scene.world, monster);

        let anchor = |info: SceneEntityInfo| {
            let extra = info.entity_authority_info.unwrap().client_extra_info;
            from_vector(&extra.unwrap().skill_anchor_position.unwrap())
        };
        assert_eq!(anchor(bare), Vec3::ZERO);
        assert_eq!(anchor(info), ANCHOR);
    }

    #[test]
    fn set_attack_target_stores_the_target_and_leaves_the_forward_to_039() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 100.0)]));
        let monster = scene.monster(with_base(&[(FightProp::BaseHp, 100.0)]));
        let ctx = ctx(&scene);
        let target = scene.entity_id(avatar);
        let mut entry = target_entry(scene.entity_id(monster), target);

        let verdict = on_set_attack_target(&mut scene.world, &ctx, &mut entry);

        assert_eq!(verdict, InvokeVerdict::Forward { about: None });
        assert_eq!(
            scene.world.get::<AttackTarget>(monster),
            Some(&AttackTarget(EntityId::from_raw(target)))
        );
    }

    #[test]
    fn an_attack_target_on_an_avatar_is_not_stored() {
        let mut scene = Scene::new();
        let avatar = scene.avatar(with_base(&[(FightProp::BaseHp, 100.0)]));
        let monster = scene.monster(with_base(&[(FightProp::BaseHp, 100.0)]));
        let ctx = ctx(&scene);
        let mut entry = target_entry(scene.entity_id(avatar), scene.entity_id(monster));

        let verdict = on_set_attack_target(&mut scene.world, &ctx, &mut entry);

        assert_eq!(verdict, InvokeVerdict::Forward { about: None });
        assert_eq!(scene.world.get::<AttackTarget>(avatar), None);
    }
}
