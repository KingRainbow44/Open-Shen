//! "Go to collect": the areas the map marks for a tracked local specialty.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_types::{ConfigId, GroupId, ItemId, SceneId, Vec2};

/// The client calls out a new area only among three or more.
pub const MAX_AREAS: usize = 3;

/// Assumed, the client takes any radius: how far from its first point an area gathers more.
const AREA_REACH_M: f32 = 100.0;

/// Assumed: kept around the outermost point, so no circle is a dot.
const AREA_MARGIN_M: f32 = 20.0;

/// A gather point of the tracked item that can be picked now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub group: GroupId,
    pub config: ConfigId,
    pub pos: Vec2,
}

/// One circle on the map.
#[derive(Clone, Debug, PartialEq)]
pub struct Area {
    pub center: Vec2,
    pub radius: f32,
    /// The points left to pick in it.
    pub left: BTreeSet<(GroupId, ConfigId)>,
}

impl Area {
    fn around(spots: &[Spot]) -> Self {
        let sum = spots
            .iter()
            .fold(Vec2::new(0.0, 0.0), |sum, spot| sum + spot.pos);
        let center = sum / spots.len() as f32;
        let reach = spots
            .iter()
            .map(|spot| center.distance(spot.pos))
            .fold(0.0, f32::max);

        Self {
            center,
            radius: reach + AREA_MARGIN_M,
            left: spots.iter().map(|spot| (spot.group, spot.config)).collect(),
        }
    }

    fn overlaps(&self, other: &Self) -> bool {
        self.center.distance(other.center) < self.radius + other.radius
    }
}

/// On the player: the item their map tracks, until they stop or leave the server.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct TrackedSpecialty {
    pub item: ItemId,
    pub scene: SceneId,
    /// Echoed on every update: the client opens the map only for its own request's string.
    pub client_params: String,
    pub areas: Vec<Area>,
}

impl TrackedSpecialty {
    /// Takes a picked point off its area. True if one held it.
    pub fn pick(&mut self, group: GroupId, config: ConfigId) -> bool {
        self.areas
            .iter_mut()
            .any(|area| area.left.remove(&(group, config)))
    }

    /// Fills the places of emptied areas from `spots`, leaving the others where they are.
    pub fn refill(&mut self, from: Vec2, spots: &[Spot]) {
        let marked: BTreeSet<_> = self
            .areas
            .iter()
            .flat_map(|area| area.left.iter().copied())
            .collect();
        let mut free: Vec<Spot> = spots
            .iter()
            .filter(|spot| !marked.contains(&(spot.group, spot.config)))
            .copied()
            .collect();

        self.areas.retain(|area| !area.left.is_empty());
        while self.areas.len() < MAX_AREAS {
            let Some(area) = nearest_area(from, &mut free) else {
                return;
            };
            if !self.areas.iter().any(|held| held.overlaps(&area)) {
                self.areas.push(area);
            }
        }
    }
}

/// Takes the spot nearest to `from` and every other within its reach out of `free`.
fn nearest_area(from: Vec2, free: &mut Vec<Spot>) -> Option<Area> {
    let distance = |spot: &Spot| from.distance(spot.pos);
    let first = *free
        .iter()
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))?;
    let taken: Vec<Spot> = free
        .extract_if(.., |spot| first.pos.distance(spot.pos) <= AREA_REACH_M)
        .collect();

    Some(Area::around(&taken))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: Vec2 = Vec2::new(0.0, 0.0);

    fn spot(config: u32, x: f32) -> Spot {
        Spot {
            group: GroupId(7),
            config: ConfigId(config),
            pos: Vec2::new(x, 0.0),
        }
    }

    fn tracked(spots: &[Spot]) -> TrackedSpecialty {
        let mut tracked = TrackedSpecialty {
            item: ItemId(100055),
            scene: SceneId(3),
            client_params: String::new(),
            areas: Vec::new(),
        };
        tracked.refill(HERE, spots);

        tracked
    }

    fn counts(tracked: &TrackedSpecialty) -> Vec<usize> {
        tracked.areas.iter().map(|area| area.left.len()).collect()
    }

    #[test]
    fn nearby_points_share_an_area_that_holds_them_all() {
        let tracked = tracked(&[spot(1, 100.0), spot(2, 160.0)]);

        let [area] = &tracked.areas[..] else {
            panic!("{:?}", tracked.areas);
        };
        assert_eq!(area.center, Vec2::new(130.0, 0.0));
        assert_eq!(area.radius, 30.0 + AREA_MARGIN_M);
        assert_eq!(area.left.len(), 2);
    }

    #[test]
    fn the_three_nearest_areas_are_marked_nearest_first() {
        let spots = [
            spot(1, 4000.0),
            spot(2, 3000.0),
            spot(3, 1000.0),
            spot(4, 2000.0),
        ];

        let tracked = tracked(&spots);

        let centers: Vec<f32> = tracked.areas.iter().map(|area| area.center.x).collect();
        assert_eq!(centers, [1000.0, 2000.0, 3000.0]);
    }

    #[test]
    fn a_pick_lowers_its_areas_count_and_moves_no_circle() {
        let spots = [spot(1, 1000.0), spot(2, 1050.0), spot(3, 2000.0)];
        let mut tracked = tracked(&spots);
        let before = tracked.areas[0].center;

        assert!(tracked.pick(GroupId(7), ConfigId(1)));
        tracked.refill(HERE, &spots[1..]);

        assert_eq!(tracked.areas[0].center, before);
        assert_eq!(counts(&tracked), [1, 1]);
    }

    #[test]
    fn an_emptied_area_gives_its_place_to_the_next_nearest() {
        let spots = [
            spot(1, 1000.0),
            spot(2, 2000.0),
            spot(3, 3000.0),
            spot(4, 4000.0),
        ];
        let mut tracked = tracked(&spots);

        tracked.pick(GroupId(7), ConfigId(1));
        tracked.refill(HERE, &spots[1..]);

        let centers: Vec<f32> = tracked.areas.iter().map(|area| area.center.x).collect();
        assert_eq!(centers, [2000.0, 3000.0, 4000.0]);
    }

    #[test]
    fn a_pick_outside_every_area_changes_nothing() {
        let mut tracked = tracked(&[spot(1, 1000.0)]);

        assert!(!tracked.pick(GroupId(7), ConfigId(9)));
    }

    #[test]
    fn an_item_with_no_point_left_marks_no_area() {
        assert!(tracked(&[]).areas.is_empty());
    }
}
