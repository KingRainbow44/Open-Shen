//! The post-3.4 vehicle execs, built on assumed readings over world-gadget's player vehicles.

use open_shen_ecs::prelude::*;
use open_shen_resources::QuestExec;
use open_shen_types::{GadgetId, Retcode, SceneId};

use super::{ExecCx, ExecError, ExecParams, scene_point};
use crate::intent::{Boarding, ClearVehicle, ExitVehicle, SpawnVehicle};
use crate::reads::WorldReads;
use crate::tables;

/// `["45004101", "3", "[3_352000004:734.6,268.5,13724.7,0,10,0]"]`: summoned, the player driving.
pub(super) fn enter_vehicle(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    spawn(cx, exec, Boarding::Driver)
}

/// `["45001001", "3", "Q201002_Skiff"]`: `ENTER_VEHICLE` with nobody seated.
pub(super) fn create_vehicle(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    spawn(cx, exec, Boarding::Empty)
}

/// In the player's own world only, as the talk transfer to a scene point.
fn spawn(cx: &mut ExecCx, exec: &QuestExec, boarding: Boarding) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let gadget_id = GadgetId(params.u32(0)?);
    let (scene_id, point) = scene_point(cx.world, params, 1, 2)?;
    own_world(cx)?;

    let spawn = SpawnVehicle {
        uid: cx.uid,
        scene_id,
        gadget_id,
        point,
        boarding,
    };
    request(cx.world, spawn);
    Ok(())
}

/// A vehicle gadget, or `0` or nothing for any: the player gets off what they ride.
pub(super) fn exit_vehicle(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let gadget_id = if exec.params.is_empty() {
        0
    } else {
        ExecParams::of(exec).u32(0)?
    };
    own_world(cx)?;
    let exit = ExitVehicle {
        uid: cx.uid,
        gadget_id: (gadget_id != 0).then_some(GadgetId(gadget_id)),
    };
    request(cx.world, exit);
    Ok(())
}

/// `["20321", "45007001"]`: the scene, then the vehicle gadget whose player vehicles die.
pub(super) fn clear_vehicle(cx: &mut ExecCx, exec: &QuestExec) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let clear = ClearVehicle {
        uid: cx.uid,
        scene_id: SceneId(params.u32(0)?),
        gadget_id: GadgetId(params.u32(1)?),
    };
    own_world(cx)?;

    request(cx.world, clear);
    Ok(())
}

/// `["30010", "20238"]`: a feature tag, then the scene; `CLEAR_VEHICLE` for each gadget holding it.
pub(super) fn clear_feature_tag_vehicle(
    cx: &mut ExecCx,
    exec: &QuestExec,
) -> Result<(), ExecError> {
    let params = ExecParams::of(exec);
    let (tag, scene_id) = (params.u32(0)?, SceneId(params.u32(1)?));
    own_world(cx)?;

    for gadget_id in vehicles_holding(cx.world, tag) {
        let clear = ClearVehicle {
            uid: cx.uid,
            scene_id,
            gadget_id,
        };
        request(cx.world, clear);
    }
    Ok(())
}

/// Through each `VehicleExcelConfigData` row's tag group; 0, the groups' padding, holds none.
fn vehicles_holding(world: &World, tag: u32) -> Vec<GadgetId> {
    let data = tables(world);
    let (Some(gadget), Some(ability)) = (data.try_gadget(), data.try_ability()) else {
        return Vec::new();
    };

    let holds = |group| tag != 0 && ability.feature_tags.tags(group).contains(&tag);
    gadget
        .vehicles
        .iter()
        .filter(|vehicle| holds(vehicle.feature_tag_group_id))
        .map(|vehicle| vehicle.id)
        .collect()
}

fn own_world(cx: &ExecCx) -> Result<(), ExecError> {
    if (WorldReads::of(cx.world).own_world)(cx.world, cx.uid) {
        Ok(())
    } else {
        Err(ExecError::Refused(Retcode::FAIL))
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::Vec3;

    use super::*;
    use crate::intent::ScenePoint;
    use crate::testing::{Harness, MAIN, QUEST, UID, run_exec};

    const PLACED: &str = "[3_352000004:734.5,268.5,13724.5,0.000,10.000,0.000]";

    fn with_point(harness: &mut Harness) {
        harness.world.insert_resource(WorldReads {
            dummy_point: |_, scene_id, name| {
                (scene_id == SceneId(3) && name == "Q7508301").then_some(Vec3::default())
            },
            ..WorldReads::default()
        });
    }

    fn spawn(point: ScenePoint, boarding: Boarding) -> String {
        let spawn = SpawnVehicle {
            uid: UID,
            scene_id: SceneId(3),
            gadget_id: GadgetId(45003021),
            point,
            boarding,
        };
        format!("{spawn:?}")
    }

    #[test]
    fn enter_vehicle_summons_at_a_placed_or_named_point_with_the_player_driving() {
        let mut harness = Harness::new();
        with_point(&mut harness);

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            enter_vehicle,
            &["45003021", "3", PLACED],
        )
        .unwrap();
        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            enter_vehicle,
            &["45003021", "3", "Q7508301"],
        )
        .unwrap();
        let run = create_vehicle;
        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            run,
            &["45003021", "3", "Q7508301"],
        )
        .unwrap();

        let placed = ScenePoint::Placed {
            pos: Vec3::new(734.5, 268.5, 13724.5),
            rot: Some(Vec3::new(0.0, 10.0, 0.0)),
        };
        let named = ScenePoint::Named("Q7508301".into());
        let wanted = [
            spawn(placed, Boarding::Driver),
            spawn(named.clone(), Boarding::Driver),
            spawn(named, Boarding::Empty),
        ];
        assert_eq!(harness.intents(), wanted);
    }

    #[test]
    fn a_vehicle_exec_with_a_bad_point_or_outside_the_own_world_asks_for_nothing() {
        let mut harness = Harness::new();
        let run = enter_vehicle;

        let unknown = run_exec(
            &mut harness,
            QUEST,
            MAIN,
            run,
            &["45003021", "3", "Q7508301"],
        );
        let short = run_exec(&mut harness, QUEST, MAIN, run, &["45003021", "3"]);
        let bad = run_exec(&mut harness, QUEST, MAIN, run, &["skiff", "3", PLACED]);
        harness.world.insert_resource(WorldReads {
            own_world: |_, _| false,
            ..WorldReads::default()
        });
        let guest = run_exec(&mut harness, QUEST, MAIN, run, &["45003021", "3", PLACED]);

        assert!(matches!(unknown, Err(ExecError::BadParam { index: 2, .. })));
        assert!(matches!(short, Err(ExecError::MissingParam { index: 2 })));
        assert!(matches!(bad, Err(ExecError::BadParam { index: 0, .. })));
        assert!(matches!(guest, Err(ExecError::Refused(Retcode::FAIL))));
        assert!(harness.intents().is_empty());
    }

    #[test]
    fn exit_vehicle_names_its_gadget_and_zero_or_nothing_means_any() {
        let mut harness = Harness::new();

        run_exec(&mut harness, QUEST, MAIN, exit_vehicle, &["45004103"]).unwrap();
        run_exec(&mut harness, QUEST, MAIN, exit_vehicle, &["0"]).unwrap();
        run_exec(&mut harness, QUEST, MAIN, exit_vehicle, &[]).unwrap();

        let exit = |gadget_id| {
            format!(
                "{:?}",
                ExitVehicle {
                    uid: UID,
                    gadget_id
                }
            )
        };
        let wanted = [exit(Some(GadgetId(45004103))), exit(None), exit(None)];
        assert_eq!(harness.intents(), wanted);
    }

    #[test]
    fn exit_and_clear_vehicle_outside_the_own_world_ask_for_nothing() {
        let mut harness = Harness::new();
        harness.world.insert_resource(WorldReads {
            own_world: |_, _| false,
            ..WorldReads::default()
        });

        let exit = run_exec(&mut harness, QUEST, MAIN, exit_vehicle, &["0"]);
        let clear = run_exec(&mut harness, QUEST, MAIN, clear_vehicle, &["3", "45004103"]);

        assert!(matches!(exit, Err(ExecError::Refused(Retcode::FAIL))));
        assert!(matches!(clear, Err(ExecError::Refused(Retcode::FAIL))));
        assert!(harness.intents().is_empty());
    }

    #[test]
    fn clear_vehicle_names_the_scene_then_the_gadget() {
        let mut harness = Harness::new();

        run_exec(
            &mut harness,
            QUEST,
            MAIN,
            clear_vehicle,
            &["20321", "45007001"],
        )
        .unwrap();
        let short = run_exec(&mut harness, QUEST, MAIN, clear_vehicle, &["3"]);

        let clear = ClearVehicle {
            uid: UID,
            scene_id: SceneId(20321),
            gadget_id: GadgetId(45007001),
        };
        assert_eq!(harness.intents(), [format!("{clear:?}")]);
        assert!(matches!(short, Err(ExecError::MissingParam { index: 1 })));
    }

    fn cleared(gadget: u32) -> String {
        let clear = ClearVehicle {
            uid: UID,
            scene_id: SceneId(20238),
            gadget_id: GadgetId(gadget),
        };
        format!("{clear:?}")
    }

    #[test]
    fn clear_feature_tag_vehicle_clears_each_vehicle_gadget_holding_the_tag() {
        let mut harness = Harness::new();
        let run = clear_feature_tag_vehicle;

        run_exec(&mut harness, QUEST, MAIN, run, &["30010", "20238"]).unwrap();
        let saurians = harness.intents();
        run_exec(&mut harness, QUEST, MAIN, run, &["30012", "20238"]).unwrap();
        run_exec(&mut harness, QUEST, MAIN, run, &["30019", "20238"]).unwrap();

        assert_eq!(saurians, [cleared(45003011), cleared(45003021)]);
        let wanted = [cleared(45003011), cleared(45003021), cleared(45003021)];
        assert_eq!(harness.intents(), wanted);
    }

    #[test]
    fn clear_feature_tag_vehicle_with_tag_0_outside_the_own_world_or_short_asks_for_nothing() {
        let mut harness = Harness::new();
        let run = clear_feature_tag_vehicle;

        let padding = run_exec(&mut harness, QUEST, MAIN, run, &["0", "20238"]);
        let short = run_exec(&mut harness, QUEST, MAIN, run, &["30010"]);
        harness.world.insert_resource(WorldReads {
            own_world: |_, _| false,
            ..WorldReads::default()
        });
        let guest = run_exec(&mut harness, QUEST, MAIN, run, &["30010", "20238"]);

        assert!(padding.is_ok());
        assert!(matches!(short, Err(ExecError::MissingParam { index: 1 })));
        assert!(matches!(guest, Err(ExecError::Refused(Retcode::FAIL))));
        assert!(harness.intents().is_empty());
    }
}
