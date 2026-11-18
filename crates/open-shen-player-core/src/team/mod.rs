//! Team presets and the active team they write into `ActiveTeam`.

mod active;
pub mod facts;
mod persist;

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_types::Guid;
use tracing::warn;

pub use active::{active_avatars, fill_avatar_data};
pub use persist::TEAMS;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TeamId(pub u32);

impl TeamId {
    /// The official `INIT_TEAM_ID`, where the born avatar goes.
    pub const FIRST: Self = Self(1);
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TeamPreset {
    pub avatars: Vec<Guid>,
    pub last_current: Option<Guid>,
}

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Teams {
    pub presets: BTreeMap<TeamId, TeamPreset>,
    pub current: TeamId,
}

/// Four teams is AstaPS's `DEFAULT_TEAMS`.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TeamRules {
    pub team_size: usize,
    pub default_teams: u32,
}

impl Default for TeamRules {
    fn default() -> Self {
        Self {
            team_size: 4,
            default_teams: 4,
        }
    }
}

/// Presets 1 to `default_teams`, the first holding `main` and selected; never over a team.
pub fn init_first_team(world: &mut World, player: Entity, main: Guid) {
    let has_team = world.get::<Teams>(player).is_some_and(|teams| {
        teams
            .presets
            .values()
            .any(|preset| !preset.avatars.is_empty())
    });
    if has_team {
        warn!("{player} already has a team; the first team is not written over it");
        return;
    }
    let rules = *world.resource::<TeamRules>();
    let mut presets: BTreeMap<_, _> = (1..=rules.default_teams)
        .map(|id| (TeamId(id), TeamPreset::default()))
        .collect();
    presets.insert(
        TeamId::FIRST,
        TeamPreset {
            avatars: vec![main],
            last_current: Some(main),
        },
    );
    let teams = Teams {
        presets,
        current: TeamId::FIRST,
    };
    world.entity_mut(player).insert(teams);
    active::write_active(world, player);
}

pub(crate) fn register(registrar: &mut Registrar) {
    registrar.init_world(init_world);
    registrar.persist(TEAMS);
    registrar.on_player(PlayerPhase::Spawned, active::on_spawned);
}

fn init_world(world: &mut World, _: &WorldInit) {
    world.init_resource::<TeamRules>();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::avatar::by_id;
    use crate::basic::set_born_data;
    use crate::basic::testing::{AETHER, Harness};

    pub(super) fn born(harness: &mut Harness) -> Guid {
        let player = harness.player;
        set_born_data(&mut harness.world, player, AETHER, "Aether").unwrap();
        harness.sent();
        let aether = by_id(&harness.world, player, AETHER).unwrap();
        harness.world.get::<ObjectGuid>(aether).unwrap().0
    }

    #[test]
    fn a_first_login_has_four_teams_with_the_traveler_in_team_one() {
        let mut harness = Harness::spawned();
        let guid = born(&mut harness);
        let teams = harness.world.get::<Teams>(harness.player).unwrap();
        let ids: Vec<_> = teams.presets.keys().map(|id| id.0).collect();
        assert_eq!(ids, [1, 2, 3, 4]);
        assert_eq!(teams.current, TeamId::FIRST);
        let first = &teams.presets[&TeamId::FIRST];
        assert_eq!(first.avatars, [guid]);
        assert_eq!(first.last_current, Some(guid));
        assert!(teams.presets[&TeamId(2)].avatars.is_empty());

        let traveler = by_id(&harness.world, harness.player, AETHER).unwrap();
        let active = harness.world.get::<ActiveTeam>(harness.player).unwrap();
        assert_eq!(active.avatars, [traveler]);
        assert_eq!(active.current, traveler);
    }

    #[test]
    fn the_first_team_is_not_written_over_an_existing_team() {
        let mut harness = Harness::spawned();
        let guid = born(&mut harness);
        let player = harness.player;
        let saved = harness.world.get::<Teams>(player).unwrap().clone();
        init_first_team(&mut harness.world, player, Guid(guid.0 + 1));
        assert_eq!(harness.world.get::<Teams>(player), Some(&saved));
    }
}
