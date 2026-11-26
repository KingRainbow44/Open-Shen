//! Vehicle riders moving with their vehicle.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::CombatInvokeEntry;
use open_shen_proto::game::combat_invoke_entry::CombatData;
use open_shen_types::{EntityId, Uid};
use open_shen_world_scene::ids::entity_by_id;
use open_shen_world_scene::invoke::{InvokeCtx, InvokeVerdict};
use open_shen_world_scene::movement::carry_rider;

use crate::vehicle::Vehicle;

/// `ENTITY_MOVE` after world-scene's, which dropped the move unless it applied it.
pub(crate) fn carry_riders(
    world: &mut World,
    ctx: &InvokeCtx,
    entry: &mut CombatInvokeEntry,
) -> InvokeVerdict {
    let keep = InvokeVerdict::Forward { about: None };
    let CombatData::EntityMove(info) = &entry.combat_data else {
        return keep;
    };
    let Some(vehicle) = entity_by_id(world, ctx.scene, EntityId::from_raw(info.entity_id)) else {
        return keep;
    };

    let riders: Vec<Uid> = world
        .get::<Vehicle>(vehicle)
        .map(|held| held.seats.values().map(|rider| rider.uid).collect())
        .unwrap_or_default();
    for rider in riders {
        carry_rider(world, ctx.scene, rider, info);
    }

    keep
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        CombatInvocationsNotify, EntityMoveInfo, ForwardType, MotionInfo, MotionState,
        SceneEntityDisappearNotify, VehicleInteractReq, VehicleInteractType,
    };
    use open_shen_types::Vec3;
    use open_shen_world_scene::entity::Transform;

    use super::*;
    use crate::testing::{Harness, OWNER, SKIFF};
    use crate::vehicle::{VehicleSpawn, create_player_vehicle};

    const BOARDED_AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn sail(harness: &Harness, vehicle: Entity, pos: Vec3) -> CombatInvocationsNotify {
        let info = EntityMoveInfo {
            entity_id: harness.entity_id(vehicle).raw(),
            motion_info: Some(MotionInfo {
                pos: Some(to_vector(pos)),
                state: MotionState::SKIFF_NORMAL,
                ..MotionInfo::default()
            }),
            ..EntityMoveInfo::default()
        };
        let entry = CombatInvokeEntry {
            combat_data: CombatData::EntityMove(info),
            forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
            ..CombatInvokeEntry::default()
        };
        CombatInvocationsNotify {
            invoke_list: vec![entry],
            ..CombatInvocationsNotify::default()
        }
    }

    #[test]
    fn a_rider_sailing_far_from_where_it_boarded_keeps_its_boat_in_sight() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, BOARDED_AT);
        let spawn = VehicleSpawn {
            scene,
            owner: OWNER,
            gadget_id: SKIFF,
            pos: BOARDED_AT,
            rot: Vec3::ZERO,
        };
        let skiff = create_player_vehicle(&mut harness.world, spawn).unwrap();
        let board = VehicleInteractReq {
            entity_id: harness.entity_id(skiff).raw(),
            interact_type: VehicleInteractType::IN,
            ..VehicleInteractReq::default()
        };
        harness.notify(OWNER, board);
        harness.sent_kinds();

        let far = Vec3::new(450.0, 0.0, 190.0);
        let moved = sail(&harness, skiff, far);
        harness.notify(OWNER, moved);
        harness.tick();

        assert_eq!(harness.sent::<SceneEntityDisappearNotify>(), []);
        assert_eq!(harness.world.get::<Transform>(skiff).unwrap().pos, far);
        assert_eq!(harness.world.get::<Transform>(avatar).unwrap().pos, far);
    }
}
