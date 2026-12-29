//! Vehicle riders moving with their vehicle, and the move that destroys it.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::CombatInvokeEntry;
use open_shen_proto::game::MotionState;
use open_shen_proto::game::combat_invoke_entry::CombatData;
use open_shen_types::{EntityId, Uid};
use open_shen_world_combat::{HpReason, kill};
use open_shen_world_scene::ids::entity_by_id;
use open_shen_world_scene::invoke::{InvokeCtx, InvokeVerdict};
use open_shen_world_scene::movement::carry_rider;

use crate::vehicle::Vehicle;

/// `ENTITY_MOVE` after world-scene's, which drops a move it rejects.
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

    let destroyed = info
        .motion_info
        .as_ref()
        .is_some_and(|motion| motion.state == MotionState::DESTROY_VEHICLE);
    if destroyed && world.get::<Vehicle>(vehicle).is_some() {
        kill(world, vehicle, HpReason::SubKillSelf, None);
        return keep;
    }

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
        CombatInvocationsNotify, EntityMoveInfo, ForwardType, MotionInfo, SceneEntityAppearNotify,
        SceneEntityDisappearNotify, VehicleInteractReq, VehicleInteractRsp, VehicleInteractType,
    };
    use open_shen_types::Vec3;
    use open_shen_world_combat::CreatureDied;
    use open_shen_world_scene::entity::Transform;
    use open_shen_world_scene::ids::InScene;

    use super::*;
    use crate::testing::{Harness, OWNER, SKIFF};
    use crate::vehicle::{VehicleSpawn, create_player_vehicle, riding};

    const BOARDED_AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn sail(harness: &Harness, vehicle: Entity, pos: Vec3) -> CombatInvocationsNotify {
        sail_as(harness, vehicle, pos, MotionState::SKIFF_NORMAL)
    }

    fn sail_as(
        harness: &Harness,
        vehicle: Entity,
        pos: Vec3,
        state: MotionState,
    ) -> CombatInvocationsNotify {
        let info = EntityMoveInfo {
            entity_id: harness.entity_id(vehicle).raw(),
            motion_info: Some(MotionInfo {
                pos: Some(to_vector(pos)),
                state,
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

    #[test]
    fn a_parked_vehicle_a_far_player_destroys_stands_there_as_it_comes_back() {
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
        harness.give_hp(skiff, 1_000.0);
        harness.world.get_mut::<Transform>(avatar).unwrap().pos.x += 100.0;
        let team = ActiveTeam { avatars: vec![avatar], current: avatar };
        let player = harness.player(OWNER);
        harness.world.entity_mut(player).insert(team);
        harness.sent_kinds();

        let destroyed = sail_as(&harness, skiff, BOARDED_AT, MotionState::DESTROY_VEHICLE);
        harness.notify(OWNER, destroyed);
        assert!(harness.world.get::<InScene>(skiff).is_some());
        let back = sail_as(&harness, avatar, BOARDED_AT, MotionState::RUN);
        harness.notify(OWNER, back);

        let id = harness.entity_id(skiff).raw();
        let gone = harness.sent::<SceneEntityDisappearNotify>();
        let shown = harness.sent::<SceneEntityAppearNotify>();
        assert_eq!(gone[0].1.entity_list, [id]);
        assert_eq!(shown[0].1.entity_list[0].entity_id, id);
    }

    #[test]
    fn a_destroy_vehicle_move_kills_the_vehicle_and_leaves_its_rider_behind() {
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
        harness.give_hp(skiff, 1_000.0);
        let board = VehicleInteractReq {
            entity_id: harness.entity_id(skiff).raw(),
            interact_type: VehicleInteractType::IN,
            ..VehicleInteractReq::default()
        };

        harness.notify(OWNER, board);
        assert!(riding(&harness.world, OWNER).is_some());
        harness.sent::<VehicleInteractRsp>();

        let ahead = Vec3::new(160.0, 0.0, 150.0);
        let destroyed = sail_as(&harness, skiff, ahead, MotionState::DESTROY_VEHICLE);
        harness.notify(OWNER, destroyed);
        harness.settle();

        let died: Vec<(Entity, HpReason)> = harness
            .events::<CreatureDied>()
            .into_iter()
            .map(|died| (died.entity, died.reason))
            .collect();
        assert_eq!(died, [(skiff, HpReason::SubKillSelf)]);
        assert!(harness.world.get::<InScene>(skiff).is_none());
        assert_eq!(
            harness.world.get::<Transform>(avatar).unwrap().pos,
            BOARDED_AT
        );
        assert_eq!(riding(&harness.world, OWNER), None);
        let got_off: Vec<VehicleInteractType> = harness
            .sent::<VehicleInteractRsp>()
            .into_iter()
            .map(|(_, rsp)| rsp.interact_type)
            .collect();
        assert_eq!(got_off, [VehicleInteractType::OUT]);
    }
}
