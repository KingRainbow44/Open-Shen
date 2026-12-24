//! A group's own curve gadget: a script sends it along one curve of the client's level data.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{SnezhnayaTrainRouteLine, SnezhnayaTrainState};
use open_shen_world_scene::ids::InScene;

use super::{SnezhnayaTrain, notify_state, scene_time_ms};
use crate::error::GadgetError;
use crate::gadget::Gadget;
use crate::gadget::consts::GadgetType;

/// Starts the gadget at the curve's first point, off whatever curve it was on.
///
/// The pack needn't know the curve: the client has it and moves the gadget itself.
pub fn send_along_curve(
    world: &mut World,
    gadget: Entity,
    curve_id: u32,
    speed: f32,
) -> Result<(), GadgetError> {
    let is_on_curves = world
        .get::<Gadget>(gadget)
        .is_some_and(|held| held.kind == GadgetType::CurveMoveGadget);
    if !is_on_curves {
        return Err(GadgetError::NotACurveGadget(gadget));
    }

    let scene = world.get::<InScene>(gadget).map(|at| at.scene);
    let scene = scene.ok_or(GadgetError::NotAGadget(gadget))?;
    let state = SnezhnayaTrainState {
        start_time: scene_time_ms(world, scene),
        route_id: curve_id,
        speed,
        is_started: true,
        route_line_list: vec![SnezhnayaTrainRouteLine {
            route_id_list: vec![curve_id],
            ..SnezhnayaTrainRouteLine::default()
        }],
        ..SnezhnayaTrainState::default()
    };

    world
        .entity_mut(gadget)
        .insert(SnezhnayaTrain { state, caller: None });
    notify_state(world, gadget);

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::SnezhnayaTrainStateNotify;
    use open_shen_types::{GadgetId, Vec3};

    use super::*;
    use crate::testing::{Harness, OWNER, QUEST_TRAIN, UI_BOARD};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    /// A curve only the client has.
    const CURVE: u32 = 360600035;

    fn spawned(gadget: GadgetId) -> (Harness, Entity) {
        let source = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {gadget}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n",
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let gadget = harness.gadget(group, 1).expect("spawned by the builder");
        harness.sent::<SnezhnayaTrainStateNotify>();

        (harness, gadget)
    }

    #[test]
    fn a_curve_gadget_starts_on_the_named_curve_for_who_sees_it() {
        let (mut harness, gadget) = spawned(QUEST_TRAIN);

        send_along_curve(&mut harness.world, gadget, CURVE, 12.0).expect("a curve gadget");
        harness.settle();

        let sent = harness.sent::<SnezhnayaTrainStateNotify>();
        let [(Recipient::Players(viewers), notify)] = sent.as_slice() else {
            panic!("{} notifies, or not to its viewers", sent.len());
        };
        let state = notify.train_state.as_ref().expect("a state");
        assert_eq!(viewers.as_slice(), [OWNER]);
        assert_eq!(notify.entity_id, harness.entity_id(gadget).raw());
        assert_eq!(
            (
                state.route_id,
                state.point_index,
                state.speed,
                state.is_started
            ),
            (CURVE, 0, 12.0, true)
        );
        assert_eq!(state.route_line_list[0].route_id_list, [CURVE]);
    }

    #[test]
    fn a_gadget_of_another_type_stays_where_it_is() {
        let (mut harness, gadget) = spawned(UI_BOARD);

        let refused = send_along_curve(&mut harness.world, gadget, CURVE, 12.0);
        harness.settle();

        assert!(matches!(refused, Err(GadgetError::NotACurveGadget(_))));
        assert!(harness.sent::<SnezhnayaTrainStateNotify>().is_empty());
    }
}
