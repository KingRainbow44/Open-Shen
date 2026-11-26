//! The shop glue: the calendar fetch that opens battle pass seasons, and the activity windows.

use open_shen_ecs::prelude::{PlayerPhase, Registrar};

use crate::multi::calendar;

pub(super) fn register(r: &mut Registrar) {
    #[cfg(feature = "feature-activity")]
    if r.has(open_shen_feature_activity::PLUGIN.name) {
        r.init_world(|world, _| world.insert_resource(activity::READS));
    }
    // Gacha's glue already fetches the calendar, and one fetch hands every kind to its owner.
    #[cfg(feature = "feature-gacha")]
    if r.has(open_shen_feature_gacha::PLUGIN.name) {
        return;
    }
    r.init_world(|world, _| calendar::refresh(world));
    // A sleeping world reused for a returning player missed every push since it slept.
    r.on_player(PlayerPhase::Spawned, |world, _| calendar::refresh(world));
}

#[cfg(feature = "feature-activity")]
mod activity {
    use open_shen_ecs::prelude::World;
    use open_shen_feature_activity::{ActivityCalendar, ActivityScheduleId};
    use open_shen_feature_shop::{ScheduleReads, ScheduleWindow};

    pub(super) const READS: ScheduleReads = ScheduleReads { window };

    /// The entry's times only, its open conds unread, as official `isScheduleBeginning`.
    fn window(world: &World, schedule: u32) -> Option<ScheduleWindow> {
        let calendar = world.get_resource::<ActivityCalendar>()?;
        let entry = calendar.schedule(ActivityScheduleId(schedule))?;
        Some(ScheduleWindow {
            begin: entry.begin,
            end: entry.end,
        })
    }
}
