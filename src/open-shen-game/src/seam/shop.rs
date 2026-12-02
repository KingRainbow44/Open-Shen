//! The shop glue: battle pass calendar fetch, activity windows, the trust rank, quest sell-outs.

use open_shen_ecs::prelude::{PlayerIndex, PlayerPhase, Registrar, World};
use open_shen_feature_shop::shop::buy::{ShopSoldOut, is_sold_out};
use open_shen_player_quest::{QuestTrigger, WorldReads, trigger};

use crate::multi::calendar;

pub(super) fn register(r: &mut Registrar) {
    #[cfg(feature = "feature-activity")]
    if r.has(open_shen_feature_activity::PLUGIN.name) {
        r.init_world(|world, _| world.insert_resource(activity::READS));
    }
    #[cfg(feature = "feature-home")]
    if r.has(open_shen_feature_home::PLUGIN.name) {
        r.init_world(|world, _| world.insert_resource(home::READS));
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

pub(super) fn register_quest(r: &mut Registrar) {
    r.on_event(shop_sold_out);
    r.init_world(|world, _| install_quest_reads(world));
}

/// Runs after `quest::register` installed `WorldReads`, whose sell-out read it fills in.
fn install_quest_reads(world: &mut World) {
    let mut reads = WorldReads::of(world);
    reads.shop_sold_out = is_sold_out;
    world.insert_resource(reads);
}

fn shop_sold_out(world: &mut World, event: &ShopSoldOut) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let shop_type = event.shop_type;
    trigger(world, player, QuestTrigger::ShopSoldOut { shop_type });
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

#[cfg(feature = "feature-home")]
mod home {
    use open_shen_ecs::prelude::{Entity, World};
    use open_shen_feature_home::HomeSnapshot;
    use open_shen_feature_shop::HomeReads;

    pub(super) const READS: HomeReads = HomeReads { level };

    fn level(world: &World, player: Entity) -> u32 {
        world
            .get::<HomeSnapshot>(player)
            .map_or(1, HomeSnapshot::level)
    }
}
