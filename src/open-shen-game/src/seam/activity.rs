//! The activity glue: the calendar fetch that opens operator-scheduled activities.

use open_shen_ecs::prelude::{PlayerPhase, Registrar};

use crate::multi::calendar;

pub(super) fn register(r: &mut Registrar) {
    // Gacha's or shop's glue already fetches the calendar, and one fetch feeds every kind.
    #[cfg(feature = "feature-gacha")]
    if r.has(open_shen_feature_gacha::PLUGIN.name) {
        return;
    }
    #[cfg(feature = "feature-shop")]
    if r.has(open_shen_feature_shop::PLUGIN.name) {
        return;
    }
    r.init_world(|world, _| calendar::refresh(world));
    // A sleeping world reused for a returning player missed every push since it slept.
    r.on_player(PlayerPhase::Spawned, |world, _| calendar::refresh(world));
}
