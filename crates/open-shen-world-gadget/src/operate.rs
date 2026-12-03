//! 7.2's `OperateEntityMixin`: the player whose client added its modifier operates its entity.

use open_shen_ecs::prelude::*;
use open_shen_resources::ConfigMixin;
use open_shen_types::Uid;
use open_shen_world_ability::{
    ExecCtx, ExecError, InstancedModifierId, MixinHooks, MixinSlot, ModifierScope, Modifiers,
};
use open_shen_world_scene::authority::{AuthorityLocked, force_authority, unlock_authority};
use open_shen_world_scene::peer::peer_of;
use tracing::debug;

use crate::vehicle::{DRIVER_SEAT, Vehicle, tell_phlogiston};

/// The player operating this entity; the 7.2 client operates one entity at a time.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Operator {
    pub uid: Uid,
    /// Only this modifier's removal ends the operating; another player may have taken over.
    pub modifier: (ModifierScope, InstancedModifierId),
}

pub(crate) const HOOKS: MixinHooks = MixinHooks {
    on_invoke: None,
    on_added: Some(start),
    on_removed: Some(stop),
    on_owner_killed: None,
};

fn start(world: &mut World, ctx: &ExecCtx, _: &ConfigMixin, _: MixinSlot) -> Result<(), ExecError> {
    let operator = ctx.modifier.and_then(|modifier| {
        let uid = world
            .get::<Modifiers>(ctx.entity)?
            .get(modifier)?
            .added_by?;

        Some(Operator { uid, modifier })
    });
    let Some(operator) = operator else {
        debug!(
            "{}: operated through a modifier no player added",
            ctx.entity
        );
        return Ok(());
    };

    set_operator(world, ctx.entity, operator);
    Ok(())
}

fn stop(world: &mut World, ctx: &ExecCtx, _: &ConfigMixin, _: MixinSlot) -> Result<(), ExecError> {
    let ours = world
        .get::<Operator>(ctx.entity)
        .is_some_and(|operator| Some(operator.modifier) == ctx.modifier);

    if ours {
        release(world, ctx.entity);
    }

    Ok(())
}

/// The operator works `entity` alone, holding its authority under no driver; hears phlogiston.
pub(crate) fn set_operator(world: &mut World, entity: Entity, operator: Operator) {
    stop_operating(world, operator.uid);
    world.entity_mut(entity).insert(operator);
    settle_authority(world, entity);
    tell_phlogiston(world, entity, operator.uid);
}

/// Locks on the driver (3.4's seat rule), else the operator: the 7.2 mixin runs on the authority.
pub(crate) fn settle_authority(world: &mut World, entity: Entity) {
    let driver = world
        .get::<Vehicle>(entity)
        .and_then(|held| held.seats.get(&DRIVER_SEAT))
        .map(|rider| rider.uid);
    let operator = world.get::<Operator>(entity).map(|operator| operator.uid);
    let holder = driver.or(operator).and_then(|uid| peer_of(world, uid));

    unlock_authority(world, entity);
    if let Some(peer) = holder
        && force_authority(world, entity, peer)
    {
        world.entity_mut(entity).insert(AuthorityLocked);
    }
}

fn release(world: &mut World, entity: Entity) {
    world.entity_mut(entity).remove::<Operator>();
    settle_authority(world, entity);
}

/// The entity `uid` operates.
pub fn operating(world: &World, uid: Uid) -> Option<Entity> {
    let mut operated = world.try_query::<(Entity, &Operator)>()?;
    operated
        .iter(world)
        .find_map(|(entity, operator)| (operator.uid == uid).then_some(entity))
}

fn stop_operating(world: &mut World, uid: Uid) {
    if let Some(entity) = operating(world, uid) {
        release(world, entity);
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
    use open_shen_types::{AbilityHash, AvatarId, PeerId, UnixMillis, Vec3};
    use open_shen_world_ability::{
        AppliedModifier, DEFAULT_OVERRIDE, InstancedAbilityId, InstancedModifierId, MixinFn,
        MixinSource, ModifierScope, apply_modifier,
    };
    use open_shen_world_scene::authority::{Authority, AuthorityRule};
    use open_shen_world_scene::enter::leave_world;
    use open_shen_world_scene::team::current_avatar;

    use super::*;
    use crate::testing::{GUEST, Harness, OPERATE, OWNER, SKIFF, phlogiston_pack};
    use crate::vehicle::{VehicleSpawn, create_player_vehicle, enter, exit};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const HELD: f32 = 12.5;
    const TAKEN_OVER: InstancedModifierId = InstancedModifierId(8);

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
        fn add(&mut self, entity: Entity, id: InstancedModifierId, added_by: Option<Uid>) {
            let modifier = AppliedModifier {
                id,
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
            self.hook(entity, id, HOOKS.on_added.unwrap());
        }

        fn remove(&mut self, entity: Entity, id: InstancedModifierId) {
            self.hook(entity, id, HOOKS.on_removed.unwrap());
        }

        fn hook(&mut self, entity: Entity, id: InstancedModifierId, hook: MixinFn) {
            let key = (ModifierScope::Ability, id);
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

        fn drive(&mut self, vehicle: Entity, uid: Uid) {
            let player = self.harness.player(uid);

            enter(&mut self.harness.world, vehicle, player, DRIVER_SEAT).unwrap();
            self.harness.settle();
        }

        fn get_out(&mut self, vehicle: Entity, uid: Uid) {
            exit(&mut self.harness.world, vehicle, uid).unwrap();
            self.harness.settle();
        }

        /// Through the real `player_leaving` hooks; the harness avatar needs an `Avatar` first.
        fn leave_world(&mut self, uid: Uid) {
            let player = self.harness.player(uid);
            let world = &mut self.harness.world;
            let avatar = current_avatar(world, player).unwrap();
            let real = Avatar {
                avatar_id: AvatarId(10_000_007),
            };

            world.entity_mut(avatar).insert(real);
            leave_world(world, player);
            self.harness.tick();
        }

        fn operator(&self, entity: Entity) -> Option<Uid> {
            self.harness.world.get::<Operator>(entity).map(|it| it.uid)
        }

        fn authority(&self, entity: Entity) -> Option<PeerId> {
            self.harness.world.get::<Authority>(entity).map(|it| it.0)
        }

        fn locked(&self, entity: Entity) -> bool {
            self.harness.world.get::<AuthorityLocked>(entity).is_some()
        }

        fn peer(&self, uid: Uid) -> Option<PeerId> {
            peer_of(&self.harness.world, uid)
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

        stage.add(saurian, OPERATE.1, Some(GUEST));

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

        stage.add(first, OPERATE.1, Some(GUEST));
        stage.add(second, OPERATE.1, Some(GUEST));

        assert_eq!(stage.operator(first), None);
        assert_eq!(stage.operator(second), Some(GUEST));
    }

    #[test]
    fn removing_the_modifier_ends_the_operating() {
        let mut stage = Stage::new();
        let saurian = stage.saurian(OWNER);
        stage.add(saurian, OPERATE.1, Some(GUEST));

        stage.remove(saurian, OPERATE.1);

        assert_eq!(stage.operator(saurian), None);
        assert_eq!(operating(&stage.harness.world, GUEST), None);
    }

    #[test]
    fn removing_an_earlier_operators_modifier_keeps_the_player_who_took_over() {
        let mut stage = Stage::new();
        let saurian = stage.saurian(OWNER);
        stage.add(saurian, OPERATE.1, Some(GUEST));
        stage.add(saurian, TAKEN_OVER, Some(OWNER));

        stage.remove(saurian, OPERATE.1);

        assert_eq!(stage.operator(saurian), Some(OWNER));
        assert_eq!(operating(&stage.harness.world, OWNER), Some(saurian));
    }

    #[test]
    fn a_modifier_no_player_added_names_no_operator() {
        let mut stage = Stage::new();
        let saurian = stage.saurian(OWNER);

        stage.add(saurian, OPERATE.1, None);

        assert_eq!(stage.operator(saurian), None);
        assert!(stage.phlogiston_told().is_empty());
    }

    #[test]
    fn the_operator_leaving_ends_its_operating_and_no_one_elses() {
        let mut stage = Stage::new();
        let theirs = stage.saurian(OWNER);
        let ours = stage.saurian(GUEST);
        stage.add(theirs, OPERATE.1, Some(GUEST));
        stage.add(ours, OPERATE.1, Some(OWNER));

        let guest = stage.harness.player(GUEST);
        on_leaving(&mut stage.harness.world, guest);

        assert_eq!(stage.operator(theirs), None);
        assert_eq!(stage.operator(ours), Some(OWNER));
    }

    #[test]
    fn the_operator_holds_its_entitys_authority_locked_until_the_modifier_goes() {
        let mut stage = Stage::new();
        let saurian = stage.saurian(OWNER);

        stage.add(saurian, OPERATE.1, Some(GUEST));
        assert_eq!(stage.authority(saurian), stage.peer(GUEST));
        assert!(stage.locked(saurian));

        stage.remove(saurian, OPERATE.1);
        assert!(!stage.locked(saurian));
    }

    #[test]
    fn a_player_taking_over_takes_the_locked_authority() {
        let mut stage = Stage::new();
        let saurian = stage.saurian(OWNER);
        stage.add(saurian, OPERATE.1, Some(GUEST));

        stage.add(saurian, TAKEN_OVER, Some(OWNER));

        assert_eq!(stage.authority(saurian), stage.peer(OWNER));
        assert!(stage.locked(saurian));
    }

    #[test]
    fn operating_another_entity_unlocks_the_first() {
        let mut stage = Stage::new();
        let first = stage.saurian(OWNER);
        let second = stage.saurian(GUEST);
        stage.add(first, OPERATE.1, Some(GUEST));

        stage.add(second, OPERATE.1, Some(GUEST));

        assert!(!stage.locked(first));
        assert!(stage.locked(second));
    }

    #[test]
    fn the_operator_leaving_unlocks_its_entitys_authority() {
        let mut stage = Stage::new();
        let saurian = stage.saurian(OWNER);
        stage.add(saurian, OPERATE.1, Some(GUEST));

        stage.leave_world(GUEST);

        assert_eq!(stage.operator(saurian), None);
        assert!(!stage.locked(saurian));
    }

    #[test]
    fn a_driver_boarding_an_operated_vehicle_takes_the_lock_and_hands_it_back_on_exit() {
        let mut stage = Stage::new();
        let saurian = stage.saurian(OWNER);
        stage.add(saurian, OPERATE.1, Some(GUEST));

        stage.drive(saurian, OWNER);
        assert_eq!(stage.authority(saurian), stage.peer(OWNER));
        assert!(stage.locked(saurian));

        stage.get_out(saurian, OWNER);
        assert_eq!(stage.authority(saurian), stage.peer(GUEST));
        assert!(stage.locked(saurian));
    }

    #[test]
    fn the_driver_keeps_the_lock_through_an_operators_start_and_end() {
        let mut stage = Stage::new();
        let saurian = stage.saurian(OWNER);
        stage.drive(saurian, OWNER);

        stage.add(saurian, OPERATE.1, Some(GUEST));
        assert_eq!(stage.authority(saurian), stage.peer(OWNER));
        assert!(stage.locked(saurian));

        stage.remove(saurian, OPERATE.1);
        assert_eq!(stage.authority(saurian), stage.peer(OWNER));
        assert!(stage.locked(saurian));
    }

    #[test]
    fn the_driver_leaving_the_world_hands_the_lock_to_the_operator() {
        let mut stage = Stage::new();
        let saurian = stage.saurian(OWNER);
        stage.drive(saurian, GUEST);
        stage.add(saurian, OPERATE.1, Some(OWNER));

        stage.leave_world(GUEST);

        assert_eq!(stage.authority(saurian), stage.peer(OWNER));
        assert!(stage.locked(saurian));
    }

    #[test]
    fn the_operator_leaving_the_world_leaves_the_lock_on_the_driver() {
        let mut stage = Stage::new();
        let saurian = stage.saurian(OWNER);
        stage.drive(saurian, OWNER);
        stage.add(saurian, OPERATE.1, Some(GUEST));

        stage.leave_world(GUEST);

        assert_eq!(stage.authority(saurian), stage.peer(OWNER));
        assert!(stage.locked(saurian));
    }

    #[test]
    fn an_entity_whose_authority_cannot_move_is_operated_unlocked() {
        let mut stage = Stage::new();
        let saurian = stage.saurian(OWNER);
        let world = &mut stage.harness.world;
        world.entity_mut(saurian).insert(AuthorityRule::Host);

        stage.add(saurian, OPERATE.1, Some(GUEST));

        assert_eq!(stage.operator(saurian), Some(GUEST));
        assert!(!stage.locked(saurian));
    }
}
