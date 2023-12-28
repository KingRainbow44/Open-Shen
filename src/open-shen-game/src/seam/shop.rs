//! The shop glue: the calendar fetch that opens battle pass seasons.

use open_shen_ecs::prelude::{PlayerPhase, Registrar};

use crate::multi::calendar;

pub(super) fn register(r: &mut Registrar) {
    // Gacha's glue already fetches the calendar, and one fetch hands every kind to its owner.
    #[cfg(feature = "feature-gacha")]
    if r.has(open_shen_feature_gacha::PLUGIN.name) {
        return;
    }
    r.init_world(|world, _| calendar::refresh(world));
    // A sleeping world reused for a returning player missed every push since it slept.
    r.on_player(PlayerPhase::Spawned, |world, _| calendar::refresh(world));
}
