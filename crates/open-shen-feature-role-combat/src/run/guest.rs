use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::TrialId;
use open_shen_player_core::avatar::trial::{self, GrantMode, TrialGrant};
use tracing::warn;

use crate::handlers::{notify_data, run};
use crate::run::cast::CastSource;
use crate::wire::guid_of;

/// For the game's seam in the lounge and on an act's stage: lends the run's guests.
///
/// The team page only lists members the client holds an avatar for, so the run goes out again.
pub fn lend_guests(world: &mut World, player: Entity) {
    let Some(run) = run(world, player) else {
        return;
    };

    let guests: Vec<CastSource> = run
        .principal
        .iter()
        .map(|member| member.source)
        .chain(run.alternates.iter().copied())
        .collect();

    let mut lent = false;
    for source in guests {
        let CastSource::Trial(trial, avatar) = source else {
            continue;
        };
        if guid_of(world, player, source).is_some() {
            continue;
        }

        let id = TrialId(trial.0);
        match trial::grant(world, player, id, TrialGrant::RoleCombat, GrantMode::Force) {
            Ok(_) => lent = true,
            Err(retcode) => warn!("guest {trial:?} ({avatar}) cannot be lent: {retcode:?}"),
        }
    }

    if lent {
        notify_data(world, player);
    }
}
