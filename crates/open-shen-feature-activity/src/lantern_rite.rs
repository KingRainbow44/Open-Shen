//! Official `LanternRiteActivity`'s Lua-use value, the one part its scripts read.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_resources::NewActivityType;

use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;
use crate::kind::ActivityKind;

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_start: forget,
    on_settle: forget,
    ..ActivityKind::base(NewActivityType::SeaLamp24)
};

/// Official `lua_use_val_`: never saved, so a relog reads 0 as official's fresh activity does.
#[derive(Component, Clone, Debug, Default)]
pub struct LuaUseValues(BTreeMap<ActivityId, u32>);

/// Official `findOpenningActivity<LanternRiteActivity>`.
pub fn opening_lantern_rite(world: &World, player: Entity) -> Option<ActivityId> {
    opening_of_type(world, player, NewActivityType::SeaLamp24).map(|(activity, _)| activity)
}

pub fn lua_use_value(world: &World, player: Entity, activity: ActivityId) -> u32 {
    let values = world.get::<LuaUseValues>(player);
    values
        .and_then(|values| values.0.get(&activity).copied())
        .unwrap_or(0)
}

pub fn set_lua_use_value(world: &mut World, player: Entity, activity: ActivityId, value: u32) {
    let Ok(mut entity) = world.get_entity_mut(player) else {
        return;
    };
    let mut values = entity.entry::<LuaUseValues>().or_default();
    values.get_mut().0.insert(activity, value);
}

fn forget(world: &mut World, player: Entity, activity: ActivityId) {
    if let Some(mut values) = world.get_mut::<LuaUseValues>(player) {
        values.0.remove(&activity);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    fn set(harness: &mut Harness, value: u32) {
        let player = harness.player;
        set_lua_use_value(&mut harness.world, player, ActivityId(LANTERN), value);
    }

    fn value(harness: &Harness) -> u32 {
        lua_use_value(&harness.world, harness.player, ActivityId(LANTERN))
    }

    #[test]
    fn the_lua_use_value_reads_zero_until_set_and_is_never_saved() {
        let mut harness = Harness::open(LANTERN);
        let opening = opening_lantern_rite(&harness.world, harness.player);
        assert_eq!(opening, Some(ActivityId(LANTERN)));
        assert_eq!(value(&harness), 0);

        set(&mut harness, 1);
        assert_eq!(value(&harness), 1);

        harness.relog();
        assert_eq!(value(&harness), 0);
    }

    #[test]
    fn a_new_schedule_starts_the_lua_use_value_at_zero() {
        let mut harness = Harness::open(LANTERN);
        set(&mut harness, 1);

        harness.apply_next(vec![month(2, LANTERN)]);

        assert_eq!(value(&harness), 0);
        let banner = Harness::open(BANNER);
        assert_eq!(opening_lantern_rite(&banner.world, banner.player), None);
    }
}
