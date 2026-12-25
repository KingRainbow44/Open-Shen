//! `SpectacleBuildRecreateGadget`: a gadget the player carries in a level bank, set down again.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_lua::GadgetScript;
use open_shen_proto::game::ability_invoke_entry::AbilityData;
use open_shen_resources::{ActionParams, ConfigAction};
use open_shen_types::Vec3;
use open_shen_world_ability::{ExecCtx, ExecError, level_bank};
use open_shen_world_combat::original_player;
use open_shen_world_group::group::{Group, GroupIndex, GroupKey, MemberKind};
use open_shen_world_group::remove_by_config;
use open_shen_world_group::spawn::{RemoveMode, SpawnSource, spawn_member_with_values};
use open_shen_world_scene::entity::ConfigRef;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::movement::{valid_pos, valid_rot};
use tracing::debug;

use super::vec3;

/// The gadget's ability shows its effect on the first, the second lets it fall to the ground.
const SET_DOWN_VALUES: [&str; 2] = [
    "SGV_PlayEffect",
    "SGV_Pickable_Entity_Enable_CollisionChecker",
];

/// Spawns the carried gadget as the member of its group it was, where the client puts it.
///
/// The player keeps it while its group isn't loaded.
pub(crate) fn set_down(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::LevelBank(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };

    let AbilityData::AbilityActionSpectacleBuildRecreateGadget(place) = ctx.payload else {
        debug!("{}: a gadget set down without its place", ctx.entity);
        return Ok(());
    };

    let player =
        original_player(world, ctx.entity).and_then(|uid| world.resource::<PlayerIndex>().get(uid));
    let scene = world.get::<InScene>(ctx.entity).map(|at| at.scene);
    let (Some(player), Some(scene)) = (player, scene) else {
        return Ok(());
    };

    let (pos, rot) = (vec3(place.pos.as_ref()), vec3(place.rot.as_ref()));
    if !valid_pos(world, scene, pos) || !valid_rot(rot) {
        debug!("{}: a gadget set down at {pos:?} refused", ctx.entity);
        return Ok(());
    }

    let carried = level_bank::carried(world, player, params.bank_id, &params.stuff);
    let Some((group, script)) = carried.and_then(|gadget| member_script(world, scene, gadget))
    else {
        debug!("{}: no {} to set down", ctx.entity, params.stuff);
        return Ok(());
    };

    // A reloaded group may have brought the gadget back while it was carried.
    let config = script.config_id;
    remove_by_config(world, group, MemberKind::Gadget, config, RemoveMode::Silent);

    if let Err(error) = spawn_at(world, group, script, pos, rot) {
        debug!("{}: {} not set down: {error}", ctx.entity, params.stuff);
        return Ok(());
    }

    level_bank::remove(world, player, params.bank_id, &params.stuff, 1);

    Ok(())
}

/// The gadget's loaded group and script entry.
fn member_script(
    world: &World,
    scene: Entity,
    gadget: ConfigRef,
) -> Option<(Entity, GadgetScript)> {
    let key = GroupKey { scene, group: gadget.group };
    let group = world.resource::<GroupIndex>().get(key)?;
    let gadgets = &world.get::<Group>(group)?.script.gadgets;
    let script = gadgets
        .iter()
        .find(|script| script.config_id == gadget.config)?;

    Some((group, script.clone()))
}

fn spawn_at(
    world: &mut World,
    group: Entity,
    script: GadgetScript,
    pos: Vec3,
    rot: Vec3,
) -> Result<Entity, open_shen_world_group::GroupError> {
    let script = GadgetScript { pos, rot, ..script };
    let values: BTreeMap<String, f32> = SET_DOWN_VALUES.map(|key| (key.to_owned(), 1.0)).into();

    spawn_member_with_values(
        world,
        group,
        script.level,
        SpawnSource::Gadget(&script),
        &values,
    )
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{AbilityActionSpectacleBuildRecreateGadget, Vector};
    use open_shen_resources::{ActionKind, ActionTarget, ConfigTypeName, LevelBankParams};
    use open_shen_types::{ConfigId, GroupId};
    use open_shen_world_ability::InstancedAbilityId;
    use open_shen_world_scene::entity::Transform;
    use open_shen_world_scene::team::current_avatar;

    use super::*;
    use crate::testing::{CARRY_BANK, CARRY_STUFF, GUEST, Harness, OWNER, UI_BOARD};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const NEXT: Vec3 = Vec3::new(156.0, 0.0, 152.0);
    const GROUP: u32 = 7;
    const LOTUS: ConfigRef = ConfigRef { group: GroupId(GROUP), config: ConfigId(1) };

    struct Carried {
        harness: Harness,
        player: Entity,
        group: Entity,
    }

    /// The owner carries the group's gadget, which left the ground.
    fn carried() -> Carried {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {UI_BOARD}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(GROUP, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness
            .group(scene, GROUP)
            .expect("loaded around the anchor");
        let player = harness
            .world
            .resource::<PlayerIndex>()
            .get(OWNER)
            .expect("the owner is in the world");

        let bank = (CARRY_BANK, CARRY_STUFF);
        assert!(level_bank::carry(&mut harness.world, player, bank, LOTUS));
        harness.settle();

        Carried { harness, player, group }
    }

    impl Carried {
        fn pick_up(&mut self) {
            let world = &mut self.harness.world;
            let is_removed = remove_by_config(
                world,
                self.group,
                MemberKind::Gadget,
                LOTUS.config,
                RemoveMode::Silent,
            );
            assert!(is_removed);
            self.harness.settle();
        }

        fn set_down(&mut self, at: Vec3) {
            let world = &mut self.harness.world;
            let avatar = current_avatar(world, self.player).expect("an avatar");
            let place = AbilityActionSpectacleBuildRecreateGadget {
                pos: Some(Vector { x: at.x, y: at.y, z: at.z, ..Vector::default() }),
                rot: Some(Vector::default()),
                ..AbilityActionSpectacleBuildRecreateGadget::default()
            };
            let payload = AbilityData::AbilityActionSpectacleBuildRecreateGadget(place);
            let ctx = ExecCtx {
                entity: avatar,
                caster: avatar,
                target: avatar,
                ability: InstancedAbilityId(1),
                modifier: None,
                payload: &payload,
                sender: Some(OWNER),
            };
            let params = LevelBankParams {
                bank_id: CARRY_BANK,
                stuff: CARRY_STUFF.to_owned(),
                ..LevelBankParams::default()
            };
            let action = ConfigAction {
                kind: ActionKind::SpectacleBuildRecreateGadget,
                type_name: ConfigTypeName("SpectacleBuildRecreateGadget".into()),
                target: ActionTarget::SelfEntity,
                predicates: Vec::new(),
                params: ActionParams::LevelBank(params),
            };

            super::set_down(world, &ctx, &action).expect("the action's own params");
            self.harness.settle();
        }

        fn is_carried(&self) -> bool {
            let world = &self.harness.world;

            level_bank::carried(world, self.player, CARRY_BANK, CARRY_STUFF).is_some()
        }
    }

    #[test]
    fn a_carried_gadget_stands_in_its_group_again_where_the_client_puts_it() {
        let mut carried = carried();
        carried.pick_up();

        carried.set_down(NEXT);

        let gadget = carried.harness.gadget(carried.group, 1).expect("set down");
        let at = carried.harness.world.get::<Transform>(gadget).unwrap().pos;
        assert_eq!(at, NEXT);
        assert!(!carried.is_carried());
    }

    #[test]
    fn a_gadget_put_back_frees_the_hands_of_whoever_carries_it_and_no_others() {
        let mut carried = carried();
        let scene = carried.harness.big_world();
        carried.harness.add_guest();
        carried.harness.enter(GUEST, scene, AT);
        let guest = carried.harness.player(GUEST);
        let other = ConfigRef { config: ConfigId(2), ..LOTUS };
        let bank = (CARRY_BANK, CARRY_STUFF);
        let world = &mut carried.harness.world;
        assert!(level_bank::carry(world, guest, bank, other));

        level_bank::put_back(world, LOTUS);

        let held = level_bank::carried(world, guest, CARRY_BANK, CARRY_STUFF);
        assert_eq!(held, Some(other));
        assert!(level_bank::carry(world, carried.player, bank, LOTUS));

        level_bank::put_back(world, other);
        assert!(level_bank::carry(world, guest, bank, other));
    }

    #[test]
    fn a_carried_gadget_replaces_the_one_that_stands_in_its_group_again() {
        let mut carried = carried();
        let standing = carried.harness.gadget(carried.group, 1).expect("spawned");

        carried.set_down(NEXT);

        let gadget = carried.harness.gadget(carried.group, 1).expect("set down");
        let at = carried.harness.world.get::<Transform>(gadget).unwrap().pos;
        assert_eq!(at, NEXT);
        assert!(carried.harness.world.get_entity(standing).is_err());
        assert!(!carried.is_carried());
    }
}
