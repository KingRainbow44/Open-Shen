//! Sorush: where she comes when called, and what a quick use asks of her.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{QuickUseWidgetReq, quick_use_widget_req};
use open_shen_resources::ResourcePack;
use open_shen_types::{GadgetId, Vec3};

use crate::config::WidgetConfig;
use crate::kind::WidgetKind;
use crate::slot::WidgetSlots;
use crate::slot::active::{self, WidgetPlace};

/// The two level 1 areas of the Girdle of the Sands. No table names them for her.
const GIRDLE_OF_THE_SANDS: [u32; 2] = [30, 31];

/// The client's widget rows let her into this dungeon type alone.
const PLOT_DUNGEON: &str = "DUNGEON_SORUSH_PLOT";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SorushAsk {
    Board {
        pos: Vec3,
        rot: Vec3,
    },
    GetOff {
        /// The client moves its avatar back itself.
        to_boarding_place: bool,
        /// Clear on her held skill, which goes on without her rider.
        takes_her_away: bool,
    },
}

impl SorushAsk {
    /// `None` for any other widget's request.
    pub fn of(req: &QuickUseWidgetReq) -> Option<Self> {
        let Some(quick_use_widget_req::Param::SorushInfo(info)) = &req.param else {
            return None;
        };

        if !info.is_enter_vehicle {
            return Some(Self::GetOff {
                to_boarding_place: info.is_can_shot_transfer,
                takes_her_away: info.is_destroy_vehicle,
            });
        }

        let read = |vector: &Option<_>| vector.as_ref().map(from_vector).unwrap_or_default();

        Some(Self::Board { pos: read(&info.pos), rot: read(&info.rot) })
    }
}

pub(crate) fn may_fly(place: &WidgetPlace) -> bool {
    GIRDLE_OF_THE_SANDS.contains(&place.area) || place.dungeon_type == PLOT_DUNGEON
}

/// The widget that calls `gadget`.
pub fn widget_of(data: &ResourcePack, gadget: GadgetId) -> Option<WidgetConfig> {
    let mut configs = data.widget().widgets.values().map(WidgetConfig::from_row);

    configs.find(|config| config.kind == Some(WidgetKind::Sorush) && config.gadget == Some(gadget))
}

/// Is the widget still in quick use, somewhere it may be used?
pub fn may_stay(world: &World, player: Entity, data: &ResourcePack, config: &WidgetConfig) -> bool {
    let slotted = world
        .get::<WidgetSlots>(player)
        .and_then(|slots| slots.quick_use);

    slotted == Some(config.material) && active::is_active(world, player, data, config.material)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{Vector, WidgetSorushInfo};
    use open_shen_types::Retcode;

    use super::*;
    use crate::slot::active::WidgetPlaceRead;
    use crate::slot::check_usable;
    use crate::testing::{Harness, SORUSH};

    fn ask(info: WidgetSorushInfo) -> Option<SorushAsk> {
        SorushAsk::of(&QuickUseWidgetReq {
            param: Some(quick_use_widget_req::Param::SorushInfo(info)),
            ..QuickUseWidgetReq::default()
        })
    }

    #[test]
    fn a_call_names_the_place_she_comes_to() {
        let info = WidgetSorushInfo {
            pos: Some(Vector { x: 1.0, y: 2.0, z: 3.0, ..Vector::default() }),
            is_enter_vehicle: true,
            ..WidgetSorushInfo::default()
        };

        let expected = SorushAsk::Board { pos: Vec3::new(1.0, 2.0, 3.0), rot: Vec3::ZERO };
        assert_eq!(ask(info), Some(expected));
    }

    #[test]
    fn getting_off_says_whether_to_go_back_and_whether_she_leaves() {
        let get_off = |is_can_shot_transfer, is_destroy_vehicle| {
            ask(WidgetSorushInfo {
                is_can_shot_transfer,
                is_destroy_vehicle,
                ..WidgetSorushInfo::default()
            })
        };

        for (to_boarding_place, takes_her_away) in [(false, true), (true, true), (false, false)] {
            let expected = SorushAsk::GetOff { to_boarding_place, takes_her_away };
            assert_eq!(get_off(to_boarding_place, takes_her_away), Some(expected));
        }

        assert_eq!(SorushAsk::of(&QuickUseWidgetReq::default()), None);
    }

    fn usable_at(read: fn(&World, Entity) -> Option<WidgetPlace>) -> Result<(), Retcode> {
        let mut harness = Harness::new();
        harness.give(SORUSH, 1);
        harness.world.insert_resource(WidgetPlaceRead(read));
        let data = harness.world.resource::<GameData>().0.clone();

        check_usable(&harness.world, harness.player, &data, SORUSH).map(drop)
    }

    #[test]
    fn she_comes_in_the_girdle_of_the_sands_and_her_plot_dungeons_alone() {
        let farakhkert = usable_at(|_, _| Some(WidgetPlace { area: 30, ..WidgetPlace::default() }));
        let barsom = usable_at(|_, _| Some(WidgetPlace { area: 31, ..WidgetPlace::default() }));
        let plot = usable_at(|_, _| {
            let dungeon_type = PLOT_DUNGEON.to_owned();
            Some(WidgetPlace { dungeon_type, ..WidgetPlace::default() })
        });
        let hypostyle_desert = usable_at(|_, _| {
            let place = WidgetPlace { own_scene: true, city: 4, ..WidgetPlace::default() };
            Some(WidgetPlace { area: 27, ..place })
        });

        assert_eq!([farakhkert, barsom, plot], [Ok(()); 3]);
        assert_eq!(hypostyle_desert, Err(Retcode::WIDGET_NOT_ACTIVE));
    }
}
