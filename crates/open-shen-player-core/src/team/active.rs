use open_shen_ecs::prelude::*;
use open_shen_proto::game::{AvatarDataNotify, AvatarTeam};
use open_shen_types::Guid;
use tracing::warn;

use super::Teams;

/// The field team, empty before the born avatar exists.
pub fn active_avatars(world: &World, player: Entity) -> Vec<Entity> {
    world
        .get::<ActiveTeam>(player)
        .map(|team| team.avatars.clone())
        .unwrap_or_default()
}

/// The team fields of `AvatarDataNotify`; `AvatarTeamAllDataNotify` is not sent at login.
pub fn fill_avatar_data(world: &World, player: Entity, out: &mut AvatarDataNotify) {
    let Some(teams) = world.get::<Teams>(player) else {
        return;
    };
    out.avatar_team_map = teams
        .presets
        .iter()
        .map(|(id, preset)| {
            let team = AvatarTeam {
                avatar_guid_list: preset.avatars.iter().map(|guid| guid.0).collect(),
                ..Default::default()
            };
            (id.0, team)
        })
        .collect();
    out.cur_avatar_team_id = teams.current.0;
    out.choose_avatar_guid = world
        .get::<ActiveTeam>(player)
        .and_then(|team| world.get::<ObjectGuid>(team.current))
        .map_or(0, |guid| guid.0.0);
}

/// Writes `ActiveTeam` from the selected preset; an equal team is not rewritten.
pub(crate) fn write_active(world: &mut World, player: Entity) {
    let Some(teams) = world.get::<Teams>(player) else {
        return;
    };
    let preset = teams
        .presets
        .get(&teams.current)
        .cloned()
        .unwrap_or_default();
    let resolve = |guid: Guid| {
        world
            .get_resource::<GuidIndex>()
            .and_then(|index| index.get(guid))
    };
    let avatars: Vec<Entity> = preset
        .avatars
        .iter()
        .filter_map(|guid| resolve(*guid))
        .collect();
    let current = preset
        .last_current
        .and_then(resolve)
        .filter(|avatar| avatars.contains(avatar))
        .or_else(|| avatars.first().copied());
    let active = current.map(|current| ActiveTeam { avatars, current });
    let mut entity = world.entity_mut(player);
    match active {
        Some(active) if entity.get::<ActiveTeam>() != Some(&active) => {
            entity.insert(active);
        }
        None if entity.contains::<ActiveTeam>() => {
            entity.remove::<ActiveTeam>();
        }
        _ => {}
    }
}

/// Drops preset guids that no longer name an avatar, then writes the active team.
pub(crate) fn on_spawned(world: &mut World, player: Entity) {
    let Some(teams) = world.get::<Teams>(player) else {
        return;
    };
    let mut kept = teams.clone();
    for (id, preset) in &mut kept.presets {
        preset.avatars.retain(|guid| {
            let found = is_avatar_of(world, player, *guid);
            if !found {
                warn!(
                    "team {} of {player} names avatar {guid}, which is gone",
                    id.0
                );
            }
            found
        });
        if preset
            .last_current
            .is_some_and(|guid| !preset.avatars.contains(&guid))
        {
            preset.last_current = None;
        }
    }
    if world.get::<Teams>(player) != Some(&kept) {
        world.entity_mut(player).insert(kept);
    }
    write_active(world, player);
}

fn is_avatar_of(world: &World, player: Entity, guid: Guid) -> bool {
    world
        .get_resource::<GuidIndex>()
        .and_then(|index| index.get(guid))
        .is_some_and(|avatar| {
            world.get::<Avatar>(avatar).is_some()
                && world.get::<ChildOf>(avatar).map(ChildOf::parent) == Some(player)
        })
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActionReasonType;

    use super::*;
    use crate::avatar::{self, AddNotify, by_id, obtain};
    use crate::basic::testing::{AETHER, Harness, NOW, OTHER_AVATAR, UID};
    use crate::team::TeamId;
    use crate::team::tests::born;

    fn changed_active_team(world: &World, player: Entity) -> bool {
        world
            .entity(player)
            .get_ref::<ActiveTeam>()
            .unwrap()
            .is_changed()
    }

    #[test]
    fn an_equal_active_team_is_not_rewritten() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let player = harness.player;
        harness.world.clear_trackers();
        write_active(&mut harness.world, player);
        assert!(!changed_active_team(&harness.world, player));
        assert_eq!(active_avatars(&harness.world, player).len(), 1);
    }

    #[test]
    fn the_avatar_data_notify_carries_every_team_and_the_current_avatar() {
        let mut harness = Harness::spawned();
        let guid = born(&mut harness);
        let data = avatar::avatar_data_notify(&harness.world, harness.player);
        let teams: Vec<_> = data
            .avatar_team_map
            .iter()
            .map(|(id, team)| (*id, team.avatar_guid_list.clone()))
            .collect();
        assert_eq!(
            teams,
            [(1, vec![guid.0]), (2, vec![]), (3, vec![]), (4, vec![])]
        );
        assert_eq!(data.cur_avatar_team_id, 1);
        assert_eq!(data.choose_avatar_guid, guid.0);
        assert!(data.backup_avatar_team_order_list.is_empty());
        assert!(data.temp_avatar_guid_list.is_empty());
    }

    #[test]
    fn a_preset_guid_that_no_longer_resolves_is_dropped_on_spawn() {
        let mut harness = Harness::spawned();
        let guid = born(&mut harness);
        let player = harness.player;
        let gone = Guid::new(UID, 77);
        let mut teams = harness.world.get_mut::<Teams>(player).unwrap();
        let first = teams.presets.get_mut(&TeamId::FIRST).unwrap();
        first.avatars.insert(0, gone);
        first.last_current = Some(gone);
        let envelope = harness.snapshot();

        let restored = Harness::restored(&envelope, NOW, false);
        let teams = restored.world.get::<Teams>(restored.player).unwrap();
        let first = &teams.presets[&TeamId::FIRST];
        assert_eq!(first.avatars, [guid]);
        assert_eq!(first.last_current, None);
        let traveler = by_id(&restored.world, restored.player, AETHER).unwrap();
        let active = restored.world.get::<ActiveTeam>(restored.player).unwrap();
        assert_eq!(active.current, traveler);
    }

    #[test]
    fn the_preset_last_current_is_the_active_current() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        let outcome = obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            reason,
            AddNotify::Skip,
        );
        let avatar::ObtainOutcome::Created { guid: other } = outcome else {
            panic!("no avatar: {outcome:?}");
        };
        let mut teams = harness.world.get_mut::<Teams>(player).unwrap();
        let first = teams.presets.get_mut(&TeamId::FIRST).unwrap();
        first.avatars.push(other);
        first.last_current = Some(other);
        write_active(&mut harness.world, player);

        let other = by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        let active = harness.world.get::<ActiveTeam>(player).unwrap();
        assert_eq!(active.avatars.len(), 2);
        assert_eq!(active.current, other);
    }

    #[test]
    fn a_player_without_avatars_has_no_active_team() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        write_active(&mut harness.world, player);
        assert!(harness.world.get::<ActiveTeam>(player).is_none());
        assert!(active_avatars(&harness.world, player).is_empty());
    }
}
