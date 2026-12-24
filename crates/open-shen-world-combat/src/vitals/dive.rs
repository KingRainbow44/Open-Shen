//! The dive meter: a dash in deep water drains it, and it fills again after a wait.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::MotionState;
use open_shen_resources::ConstValues;
use open_shen_types::UnixMillis;

use crate::vitals::stamina::{STAMINA_TICK, StaminaHooks, hundredths};

/// Points one kind of dash takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DashCost {
    pub start: f32,
    pub per_second: f32,
}

/// Dive points from `ConstValueExcelConfigData`.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct DiveCosts {
    pub underwater_dash: DashCost,
    pub surface_dash: DashCost,
    pub recover_per_second: f32,
    pub recover_wait: Duration,
}

impl Default for DiveCosts {
    /// The 7.3 constants, for a pack without them.
    fn default() -> Self {
        let dash = DashCost { start: 5.0, per_second: 5.0 };
        Self {
            underwater_dash: dash,
            surface_dash: dash,
            recover_per_second: 20.0,
            recover_wait: Duration::from_secs(1),
        }
    }
}

impl DiveCosts {
    /// `None` unless every constant is present and parses.
    pub fn from_consts(consts: &ConstValues) -> Option<Self> {
        let one = |name: &str| consts.get(name)?.first()?.parse::<f32>().ok();
        let wait = one("CONST_VALUE_DIVE_STAMINA_RECOVER_WAIT_TIME")?;

        Some(Self {
            underwater_dash: DashCost {
                start: one("CONST_VALUE_DIVE_DASH_BS_COST_STAMINA")?,
                per_second: one("CONST_VALUE_DIVE_DASH_COST_STAMINA_PER_SECOND")?,
            },
            surface_dash: DashCost {
                start: one("CONST_VALUE_DIVE_SWIM_DASH_BS_COST_STAMINA")?,
                per_second: one("CONST_VALUE_DIVE_SWIM_DASH_COST_STAMINA_PER_SECOND")?,
            },
            recover_per_second: one("CONST_VALUE_DIVE_STAMINA_RECOVER_VALUE_PER_SECOND")?,
            recover_wait: Duration::try_from_secs_f32(wait).ok()?,
        })
    }

    fn dash(&self, state: MotionState) -> Option<DashCost> {
        match state {
            MotionState::DIVE_DASH => Some(self.underwater_dash),
            MotionState::DIVE_SWIM_DASH => Some(self.surface_dash),
            _ => None,
        }
    }
}

/// Runtime only, on the player: when the dive meter last paid.
#[derive(Component, Clone, Copy, Debug)]
struct LastDiveCost(UnixMillis);

/// Charges the start of a dash the avatar just entered.
pub(crate) fn enter_state(world: &mut World, player: Entity, state: MotionState) {
    if let Some(dash) = costs(world).dash(state) {
        spend(world, player, dash.start);
    }
}

/// One stamina timer step in `state`.
pub(crate) fn tick(world: &mut World, player: Entity, state: MotionState) {
    let costs = costs(world);
    let step = STAMINA_TICK.as_secs_f32();
    if let Some(dash) = costs.dash(state) {
        spend(world, player, dash.per_second * step);
        return;
    }

    let now = world.resource::<WallClock>().now();
    let waiting = world
        .get::<LastDiveCost>(player)
        .is_some_and(|last| now <= last.0.saturating_add(costs.recover_wait));
    if !waiting {
        change(world, player, hundredths(costs.recover_per_second * step));
    }
}

fn costs(world: &World) -> DiveCosts {
    world.get_resource().copied().unwrap_or_default()
}

fn spend(world: &mut World, player: Entity, points: f32) {
    let now = world.resource::<WallClock>().now();
    world.entity_mut(player).insert(LastDiveCost(now));
    change(world, player, -hundredths(points));
}

/// Gives or takes dive points outside a dash. Taking them starts the wait too.
pub fn change_dive_stamina(world: &mut World, player: Entity, points: f32) {
    if points < 0.0 {
        spend(world, player, -points);
    } else {
        change(world, player, hundredths(points));
    }
}

fn change(world: &mut World, player: Entity, delta: i32) {
    let hook = world
        .get_resource::<StaminaHooks>()
        .and_then(|hooks| hooks.change_dive);
    if let Some(change_dive) = hook {
        change_dive(world, player, delta);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::ConstValueRow;

    use super::*;
    use crate::testing::Scene;

    #[derive(Component)]
    struct Meter(i32);

    fn scene() -> Scene {
        let mut scene = Scene::new();
        scene.world.entity_mut(scene.player).insert(Meter(12_000));
        scene.world.insert_resource(StaminaHooks {
            change_dive: Some(|world, player, delta| {
                let mut meter = world.get_mut::<Meter>(player).unwrap();
                meter.0 = (meter.0 + delta).clamp(0, 12_000);
            }),
            ..StaminaHooks::default()
        });

        scene
    }

    fn meter(scene: &Scene) -> i32 {
        scene.world.get::<Meter>(scene.player).unwrap().0
    }

    fn ticks(scene: &mut Scene, count: u32, state: MotionState) {
        for _ in 0..count {
            let later = scene
                .world
                .resource::<WallClock>()
                .now()
                .saturating_add(STAMINA_TICK);
            scene.world.resource_mut::<WallClock>().set(later);
            tick(&mut scene.world, scene.player, state);
        }
    }

    #[test]
    fn each_dive_dash_takes_its_start_cost_then_its_rate() {
        let costs = DiveCosts {
            surface_dash: DashCost { start: 3.0, per_second: 10.0 },
            ..DiveCosts::default()
        };

        for (state, left) in [
            (MotionState::DIVE_DASH, 12_000 - 500 - 500),
            (MotionState::DIVE_SWIM_DASH, 12_000 - 300 - 1_000),
        ] {
            let mut scene = scene();
            scene.world.insert_resource(costs);

            enter_state(&mut scene.world, scene.player, state);
            ticks(&mut scene, 5, state);

            assert_eq!(meter(&scene), left, "{state:?}");
        }
    }

    #[test]
    fn the_meter_fills_once_the_wait_after_a_dash_is_over() {
        let mut scene = scene();
        enter_state(&mut scene.world, scene.player, MotionState::DIVE_DASH);

        ticks(&mut scene, 5, MotionState::DIVE_MOVE);
        assert_eq!(meter(&scene), 11_500);

        ticks(&mut scene, 1, MotionState::DIVE_IDLE);
        assert_eq!(meter(&scene), 11_900);
        ticks(&mut scene, 1, MotionState::RUN);
        assert_eq!(meter(&scene), 12_000);
    }

    #[test]
    fn dive_costs_parse_from_the_7_3_constants() {
        let rows = [
            ("CONST_VALUE_DIVE_DASH_COST_STAMINA_PER_SECOND", "5"),
            ("CONST_VALUE_DIVE_SWIM_DASH_COST_STAMINA_PER_SECOND", "5"),
            ("CONST_VALUE_DIVE_DASH_BS_COST_STAMINA", "5"),
            ("CONST_VALUE_DIVE_SWIM_DASH_BS_COST_STAMINA", "5"),
            ("CONST_VALUE_DIVE_STAMINA_RECOVER_VALUE_PER_SECOND", "20"),
            ("CONST_VALUE_DIVE_STAMINA_RECOVER_WAIT_TIME", "1"),
        ]
        .map(|(name, slot)| ConstValueRow {
            name: name.to_owned(),
            value: vec![slot.to_owned()],
        });
        let consts = ConstValues::from_rows("ConstValueExcelConfigData.json", rows.into()).unwrap();

        assert_eq!(DiveCosts::from_consts(&consts), Some(DiveCosts::default()));
        assert_eq!(DiveCosts::from_consts(&ConstValues::default()), None);
    }
}
