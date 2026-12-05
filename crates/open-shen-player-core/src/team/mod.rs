//! Team presets and the active team they write into `ActiveTeam`.

mod active;
pub mod counters;
pub mod facts;
pub mod lock;
mod persist;
mod presets;
pub mod resonance;
pub mod specified;
pub mod talents;

use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_resources::ConstValues;
use open_shen_types::Guid;
use tracing::warn;

pub use active::{
    MpTeam, TeamMode, active_avatars, fill_avatar_data, mode, restore_mp_team, revived_share,
    selected_avatars, set_mp_team, set_mp_team_after_revive, share_grown_field,
    team_product_avatars,
};
pub(crate) use active::{lead_with, write_active_without};
pub use persist::TEAMS;
pub use presets::{
    LastAvatarChange, add_backup, change_avatar, choose_team, del_backup, rename, replace_current,
    set_up_team,
};
pub(crate) use presets::{append_to_current, takes_new_avatar};

const CHANGE_AVATAR_CD: &str = "CONST_VALUE_CHANGE_AVATAR_CD";
const TEAM_NAME_MAX_LENGTH: &str = "CONST_VALUE_TEAMNAME_MAX_LENGTH";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TeamId(pub u32);

impl TeamId {
    /// The official `INIT_TEAM_ID`, where the born avatar goes.
    pub const FIRST: Self = Self(1);
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TeamPreset {
    pub avatars: Vec<Guid>,
    pub name: String,
    pub last_current: Option<Guid>,
}

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Teams {
    pub presets: BTreeMap<TeamId, TeamPreset>,
    pub current: TeamId,
    pub backup_order: Vec<TeamId>,
}

/// `[game.player.teams]`: 4 formal teams, 20 in all (7.x; official 3.4 stops at 10).
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TeamLimits {
    pub default_teams: u32,
    pub max_teams: u32,
}

impl Default for TeamLimits {
    fn default() -> Self {
        Self {
            default_teams: 4,
            max_teams: 20,
        }
    }
}

/// The preset's `TeamLimits` and 7.2's constants.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TeamRules {
    pub team_size: usize,
    pub default_teams: u32,
    pub max_teams: u32,
    pub change_avatar_cd: Duration,
    pub name_max_chars: usize,
}

impl Default for TeamRules {
    fn default() -> Self {
        let limits = TeamLimits::default();
        Self {
            team_size: 4,
            default_teams: limits.default_teams,
            max_teams: limits.max_teams,
            change_avatar_cd: Duration::from_secs(1),
            name_max_chars: 16,
        }
    }
}

impl TeamRules {
    fn from_consts(consts: &ConstValues) -> Self {
        let defaults = Self::default();
        let change_avatar_cd = consts
            .u32(CHANGE_AVATAR_CD)
            .map_or(defaults.change_avatar_cd, |secs| {
                Duration::from_secs(secs.into())
            });
        let name_max_chars = consts
            .u32(TEAM_NAME_MAX_LENGTH)
            .map_or(defaults.name_max_chars, |chars| chars as usize);
        Self {
            change_avatar_cd,
            name_max_chars,
            ..defaults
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
            ..TeamPreset::default()
        },
    );
    let teams = Teams {
        presets,
        current: TeamId::FIRST,
        backup_order: Vec::new(),
    };
    world.entity_mut(player).insert(teams);
    active::write_active(world, player);
}

pub(crate) fn register(registrar: &mut Registrar) {
    registrar.init_world(init_world);
    registrar.init_world(counters::insert_lists);
    registrar.persist(TEAMS);
    registrar.on_player(PlayerPhase::Spawned, active::on_spawned);
    registrar.react(|schedule| {
        schedule.add_systems(active::follow_world_facts.in_set(Phase::Player));
        let changed = resonance::field_changed;
        schedule.add_systems(resonance::rebuild.run_if(changed).in_set(Phase::Player));
        schedule.add_systems(talents::rebuild.run_if(changed).in_set(Phase::Player));
    });
}

/// The pack's constants under the preset's `TeamLimits`; a world given `TeamRules` keeps them.
fn init_world(world: &mut World, _: &WorldInit) {
    if world.contains_resource::<TeamRules>() {
        return;
    }

    let rules = world
        .get_resource::<GameData>()
        .map(|data| TeamRules::from_consts(&data.0.item().const_values))
        .unwrap_or_default();
    let limits = world
        .get_resource::<TeamLimits>()
        .copied()
        .unwrap_or_default();
    world.insert_resource(TeamRules {
        default_teams: limits.default_teams,
        max_teams: limits.max_teams,
        ..rules
    });
}

#[cfg(test)]
pub(crate) mod tests {
    use open_shen_resources::ConstValueRow;

    use super::*;
    use crate::avatar::by_id;
    use crate::basic::set_born_data;
    use crate::basic::testing::{AETHER, Harness, NOW, UID};
    use crate::event::PlayerEventKind;

    pub(crate) fn born(harness: &mut Harness) -> Guid {
        let player = harness.player;
        set_born_data(&mut harness.world, player, AETHER, "Aether").unwrap();
        harness.sent();
        let aether = by_id(&harness.world, player, AETHER).unwrap();
        harness.world.get::<ObjectGuid>(aether).unwrap().0
    }

    /// Settles, then every `CurrentAvatarChanged` raised so far as (old, new).
    pub(crate) fn avatar_changes(harness: &mut Harness) -> Vec<(Guid, Guid)> {
        harness.settle();
        harness
            .events()
            .into_iter()
            .filter_map(|kind| match kind {
                PlayerEventKind::CurrentAvatarChanged { old, new } => Some((old, new)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_first_team_raises_no_current_avatar_change() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        assert!(avatar_changes(&mut harness).is_empty());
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
    fn the_cooldown_in_seconds_and_the_name_length_come_from_the_consts() {
        let row = |name: &str, value: &str| ConstValueRow {
            name: name.to_owned(),
            value: vec![value.to_owned()],
        };
        let rows = vec![row(CHANGE_AVATAR_CD, "3"), row(TEAM_NAME_MAX_LENGTH, "12")];
        let consts = ConstValues::from_rows("consts", rows).unwrap();
        let rules = TeamRules::from_consts(&consts);
        assert_eq!(rules.change_avatar_cd, Duration::from_secs(3));
        assert_eq!(rules.name_max_chars, 12);
        let missing = TeamRules::from_consts(&ConstValues::default());
        assert_eq!(missing, TeamRules::default());
    }

    #[test]
    fn a_world_takes_the_pack_constants_under_the_preset_team_limits() {
        let data = Harness::spawned().world.resource::<GameData>().clone();
        let init = WorldInit {
            owner: UID,
            kind: WorldKind::Big,
            seed: 1,
            data: data.0.clone(),
            now: NOW,
        };
        let expected = TeamRules {
            default_teams: 3,
            max_teams: 10,
            ..TeamRules::from_consts(&data.0.item().const_values)
        };
        let mut world = World::new();
        world.insert_resource(data);
        world.insert_resource(TeamLimits {
            default_teams: 3,
            max_teams: 10,
        });

        init_world(&mut world, &init);

        assert_eq!(*world.resource::<TeamRules>(), expected);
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
