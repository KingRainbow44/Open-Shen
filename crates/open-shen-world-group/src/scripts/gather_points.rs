//! Every gather point of a scene's scripts by type, one-off or not.

use std::collections::HashMap;
use std::sync::Arc;

use open_shen_lua::{BlockGroupEntry, GroupScript};
use open_shen_types::{ConfigId, GroupId, Vec3};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GatherPoint {
    pub group: GroupId,
    pub config: ConfigId,
    pub pos: Vec3,
}

/// A scene's gather points by `point_type`.
#[derive(Clone, Debug, Default)]
pub struct GatherPoints(HashMap<u32, Vec<GatherPoint>>);

impl GatherPoints {
    /// A dynamic group is left out: a quest or an activity decides whether it stands.
    pub(crate) fn build(groups: &[(BlockGroupEntry, Arc<GroupScript>)]) -> Self {
        let mut points: HashMap<u32, Vec<GatherPoint>> = HashMap::new();
        for (entry, script) in groups.iter().filter(|(entry, _)| !entry.dynamic_load) {
            for gadget in &script.gadgets {
                let point_type = gadget.point_type.unwrap_or_default();
                if point_type == 0 {
                    continue;
                }

                points.entry(point_type).or_default().push(GatherPoint {
                    group: entry.id,
                    config: gadget.config_id,
                    pos: gadget.pos,
                });
            }
        }

        Self(points)
    }

    pub fn of_type(&self, point_type: u32) -> &[GatherPoint] {
        self.0
            .get(&point_type)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scripts::SceneScripts;
    use crate::testing::{BIG_WORLD, Harness, Setup};

    const POINTS: &str = r#"
gadgets = {
    { config_id = 1, gadget_id = 1, pos = { x = 150, y = 0, z = 150 }, point_type = 2001 },
    { config_id = 2, gadget_id = 1, pos = { x = 160, y = 0, z = 150 },
      point_type = 2001, isOneoff = true },
    { config_id = 3, gadget_id = 1, pos = { x = 170, y = 0, z = 150 }, point_type = 2002 },
    { config_id = 4, gadget_id = 1, pos = { x = 180, y = 0, z = 150 } },
}
init_config = { suite = 1 }
suites = { { gadgets = { 1, 2, 3, 4 }, rand_weight = 100 } }
"#;

    fn configs(keys: &'static [(u32, &'static str)]) -> Vec<u32> {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), POINTS)],
            entry_keys: keys,
            ..Setup::default()
        };
        let harness = Harness::new(setup);
        let scripts = harness.world.resource::<SceneScripts>().clone();
        let points = scripts.0[&BIG_WORLD].gathers.of_type(2001);

        points.iter().map(|point| point.config.0).collect()
    }

    #[test]
    fn a_types_points_are_listed_one_off_or_not() {
        assert_eq!(configs(&[]), [1, 2]);
    }

    #[test]
    fn a_dynamic_groups_points_are_left_out() {
        assert!(configs(&[(7, "dynamic_load = true")]).is_empty());
    }
}
