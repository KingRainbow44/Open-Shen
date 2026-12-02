//! 7.2's `OperateEntityMixin`: the player whose client added its modifier operates its entity.

use open_shen_ecs::prelude::*;
use open_shen_resources::ConfigMixin;
use open_shen_types::Uid;
use open_shen_world_ability::{ExecCtx, ExecError, MixinHooks, MixinSlot, Modifiers};
use tracing::debug;

use crate::vehicle::tell_phlogiston;

/// The player operating this entity; the 7.2 client operates one entity at a time.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Operator(pub Uid);

pub(crate) const HOOKS: MixinHooks = MixinHooks {
    on_invoke: None,
    on_added: Some(start),
    on_removed: Some(stop),
    on_owner_killed: None,
};

fn start(world: &mut World, ctx: &ExecCtx, _: &ConfigMixin, _: MixinSlot) -> Result<(), ExecError> {
    let added_by = ctx
        .modifier
        .and_then(|key| world.get::<Modifiers>(ctx.entity)?.get(key)?.added_by);
    let Some(uid) = added_by else {
        debug!(
            "{}: operated through a modifier no player added",
            ctx.entity
        );
        return Ok(());
    };

    set_operator(world, ctx.entity, uid);
    Ok(())
}

fn stop(world: &mut World, ctx: &ExecCtx, _: &ConfigMixin, _: MixinSlot) -> Result<(), ExecError> {
    if let Ok(mut entity) = world.get_entity_mut(ctx.entity) {
        entity.remove::<Operator>();
    }

    Ok(())
}

/// `uid` operates `entity` and nothing else, told the phlogiston of a vehicle holding some.
pub(crate) fn set_operator(world: &mut World, entity: Entity, uid: Uid) {
    stop_operating(world, uid);
    world.entity_mut(entity).insert(Operator(uid));
    tell_phlogiston(world, entity, uid);
}

/// The entity `uid` operates.
pub fn operating(world: &World, uid: Uid) -> Option<Entity> {
    let mut operated = world.try_query::<(Entity, &Operator)>()?;
    operated
        .iter(world)
        .find_map(|(entity, operator)| (operator.0 == uid).then_some(entity))
}

fn stop_operating(world: &mut World, uid: Uid) {
    if let Some(entity) = operating(world, uid) {
        world.entity_mut(entity).remove::<Operator>();
    }
}

/// 039's `player_leaving` hook: a scene change, a logout or leaving co-op.
pub(crate) fn on_leaving(world: &mut World, player: Entity) {
    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        stop_operating(world, uid);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_proto::game::{AbilityInvokeArgument, VehiclePhlogistonNotify};
    use open_shen_resources::{ConfigTypeName, MixinKind, MixinParams};
    use open_shen_types::{AbilityHash, UnixMillis, Vec3};
    use open_shen_world_ability::{
        AppliedModifier, DEFAULT_OVERRIDE, InstancedAbilityId, InstancedModifierId, MixinFn,
        MixinSource, ModifierScope, apply_modifier,
    };

    use super::*;
    use crate::testing::{GUEST, Harness, OWNER, SKIFF, phlogiston_pack};
    use crate::vehicle::{Vehicle, VehicleSpawn, create_player_vehicle};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const HELD: f32 = 12.5;
    const OPERATE: InstancedModifierId = InstancedModifierId(7);

    struct Stage {
        harness: Harness,
        scene: Entity,
    }

    impl Stage {
        fn new() -> Self {
            let mut harness = Harness::with_data(&[], phlogiston_pack(&["Skiff_Normal_01"]));
            let scene = harness.big_world();
            harness.add_guest();
            harness.enter(OWNER, scene, AT);
            harness.enter(GUEST, scene, AT);

            Self { harness, scene }
        }

        /// A skiff nobody rides, holding `HELD` phlogiston; one per owner.
        fn saurian(&mut self, owner: Uid) -> Entity {
            let spawn = VehicleSpawn {
                scene: self.scene,
                owner,
                gadget_id: SKIFF,
                pos: AT,
                rot: Vec3::ZERO,
            };
            let saurian = create_player_vehicle(&mut self.harness.world, spawn).unwrap();
            let world = &mut self.harness.world;
            world.get_mut::<Vehicle>(saurian).unwrap().cur_phlogiston = Some(HELD);
            self.harness.settle();
            self.harness.sent_kinds();

            saurian
        }

        /// The modifier lands, then its `OperateEntityMixin` hook runs as world-ability's would.
        fn add(&mut self, entity: Entity, added_by: Option<Uid>) {
            let modifier = AppliedModifier {
                id: OPERATE,
                scope: ModifierScope::Ability,
                parent_entity: Some(entity),
                parent_ability: InstancedAbilityId(1),
                parent_name: AbilityHash(1),
                parent_override: DEFAULT_OVERRIDE,
                config_index: 0,
                state: None,
                apply_entity_id: 0,
                attached: None,
                is_attached_parent_ability: false,
                is_mute_remote: false,
                durability: None,
                is_durability_zero: false,
                server_buff_uid: 0,
                properties: Vec::new(),
                hp_threshold_ratio: None,
                ability_properties: Vec::new(),
                duration: None,
                element: None,
                applied_at: UnixMillis(0),
                added_by,
            };
            apply_modifier(&mut self.harness.world, entity, modifier).unwrap();
            self.hook(entity, HOOKS.on_added.unwrap());
        }

        fn remove(&mut self, entity: Entity) {
            self.hook(entity, HOOKS.on_removed.unwrap());
        }

        fn hook(&mut self, entity: Entity, hook: MixinFn) {
            let key = (ModifierScope::Ability, OPERATE);
            let ctx = ExecCtx {
                entity,
                caster: entity,
                target: entity,
                ability: InstancedAbilityId(1),
                modifier: Some(key),
                payload: &NO_PAYLOAD,
                sender: None,
            };
            let kind = MixinKind::OperateEntity;
            let mixin = ConfigMixin {
                kind,
                type_name: ConfigTypeName(kind.type_name().into()),
                predicates: Vec::new(),
                params: MixinParams::None,
            };
            let slot = MixinSlot {
                source: MixinSource::Modifier(key),
                local_id: 1,
            };

            hook(&mut self.harness.world, &ctx, &mixin, slot).unwrap();
            self.harness.settle();
        }

        fn operator(&self, entity: Entity) -> Option<Uid> {
            self.harness.world.get::<Operator>(entity).map(|it| it.0)
        }

        fn phlogiston_told(&mut self) -> Vec<(Recipient, f32)> {
            let told = self.harness.sent::<VehiclePhlogistonNotify>();
            told.into_iter()
                .map(|(to, notify)| (to, notify.cur_phlogiston))
                .collect()
        }
    }

    static NO_PAYLOAD: AbilityData = AbilityData::Raw {
        argument: AbilityInvokeArgument(0),
        origin: 0,
        bytes: Vec::new(),
    };

    #[test]
    fn the_player_who_added_the_modifier_operates_its_entity_and_hears_its_phlogiston() {
        let mut stage = Stage::new();
        let saurian = stage.saurian(OWNER);

        stage.add(saurian, Some(GUEST));

        assert_eq!(stage.operator(saurian), Some(GUEST));
        assert_eq!(operating(&stage.harness.world, GUEST), Some(saurian));
        assert_eq!(operating(&stage.harness.world, OWNER), None);
        assert_eq!(stage.phlogiston_told(), [(Recipient::Player(GUEST), HELD)]);
    }

    #[test]
    fn operating_a_second_entity_stops_operating_the_first() {
        let mut stage = Stage::new();
        let first = stage.saurian(OWNER);
        let second = stage.saurian(GUEST);

        stage.add(first, Some(GUEST));
        stage.add(second, Some(GUEST));

        assert_eq!(stage.operator(first), None);
        assert_eq!(stage.operator(second), Some(GUEST));
    }

    #[test]
    fn removing_the_modifier_ends_the_operating() {
        let mut stage = Stage::new();
        let saurian = stage.saurian(OWNER);
        stage.add(saurian, Some(GUEST));

        stage.remove(saurian);

        assert_eq!(stage.operator(saurian), None);
        assert_eq!(operating(&stage.harness.world, GUEST), None);
    }

    #[test]
    fn a_modifier_no_player_added_names_no_operator() {
        let mut stage = Stage::new();
        let saurian = stage.saurian(OWNER);

        stage.add(saurian, None);

        assert_eq!(stage.operator(saurian), None);
        assert!(stage.phlogiston_told().is_empty());
    }

    #[test]
    fn the_operator_leaving_ends_its_operating_and_no_one_elses() {
        let mut stage = Stage::new();
        let theirs = stage.saurian(OWNER);
        let ours = stage.saurian(GUEST);
        stage.add(theirs, Some(GUEST));
        stage.add(ours, Some(OWNER));

        let guest = stage.harness.player(GUEST);
        on_leaving(&mut stage.harness.world, guest);

        assert_eq!(stage.operator(theirs), None);
        assert_eq!(stage.operator(ours), Some(OWNER));
    }
}
