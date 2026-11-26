//! A scene's specified avatars, official `initEnterSceneAvatar`'s `specified_avatar_list` branch.

use open_shen_ecs::prelude::*;
use open_shen_types::{AvatarId, Guid, SceneId};
use tracing::warn;

use super::active::{place_active, write_active};
use crate::avatar;

/// Unsaved: each scene entry sets or drops it, a quest lock or unlock drops it, as official.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct SpecifiedTeam {
    pub(crate) guids: Vec<Guid>,
    pub(crate) lead: Guid,
}

/// Each listed id's formal avatar in list order, cut to `max`; official never takes a trial.
pub fn specified_avatars(
    ids: &[AvatarId],
    max: u32,
    formal: impl Fn(AvatarId) -> Option<Guid>,
) -> Vec<Guid> {
    let max = usize::try_from(max).unwrap_or(usize::MAX);
    let mut picked = Vec::new();
    for guid in ids.iter().filter_map(|id| formal(*id)) {
        if picked.len() == max {
            break;
        }
        if !picked.contains(&guid) {
            picked.push(guid);
        }
    }
    picked
}

/// World-scene's `joining` hook: the entered scene row's list, before the field is placed.
pub fn enter_scene(world: &mut World, player: Entity, scene_id: SceneId) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.scene().scenes.get(scene_id) else {
        set_specified(world, player, &[], 0);
        return;
    };
    let ids = &row.specified_avatar_list;
    if !set_specified(world, player, ids, row.max_specified_avatar_num) && !ids.is_empty() {
        warn!("{player} owns no specified avatar of scene {scene_id}, its selected team fields");
    }
}

/// The picked avatars become `ActiveTeam`, the first leading; none owned drops the list (false).
pub fn set_specified(world: &mut World, player: Entity, ids: &[AvatarId], max: u32) -> bool {
    let guids = specified_avatars(ids, max, |id| {
        let avatar = avatar::by_id(world, player, id)?;
        world.get::<ObjectGuid>(avatar).map(|guid| guid.0)
    });
    let held = match guids.first() {
        Some(&lead) => {
            world
                .entity_mut(player)
                .insert(SpecifiedTeam { guids, lead });
            true
        }
        None => {
            world.entity_mut(player).remove::<SpecifiedTeam>();
            false
        }
    };
    // Official `initEnterSceneAvatar` fields the scene's team without `changeCurAvatar`.
    place_active(world, player);
    held
}

/// Official `setSceneTeamAndAddToScene` for held guids, trials too; an empty list drops it.
pub fn set_scene_team(world: &mut World, player: Entity, guids: &[Guid]) {
    let lead = guids.first().copied().unwrap_or_default();
    set_scene_team_led(world, player, guids, lead);
}

/// `set_scene_team` led by `lead`, official's `cur_avatar_guid` argument; an empty list drops it.
pub fn set_scene_team_led(world: &mut World, player: Entity, guids: &[Guid], lead: Guid) {
    hold_scene_team(world, player, guids, lead);
    write_active(world, player);
}

/// A team lent on scene entry: `set_scene_team` without official `changeCurAvatar`.
pub fn set_entry_team(world: &mut World, player: Entity, guids: &[Guid]) {
    let lead = guids.first().copied().unwrap_or_default();
    hold_scene_team(world, player, guids, lead);
    place_active(world, player);
}

fn hold_scene_team(world: &mut World, player: Entity, guids: &[Guid], lead: Guid) {
    if guids.is_empty() {
        world.entity_mut(player).remove::<SpecifiedTeam>();
    } else {
        let team = SpecifiedTeam {
            guids: guids.to_vec(),
            lead,
        };
        world.entity_mut(player).insert(team);
    }
}

/// Official `beginEnterScene`: a listed scene refuses a player who owns none of its avatars.
pub fn may_enter(world: &World, player: Entity, ids: &[AvatarId], max: u32) -> bool {
    ids.is_empty()
        || !specified_avatars(ids, max, |id| {
            let avatar = avatar::by_id(world, player, id)?;
            world.get::<ObjectGuid>(avatar).map(|guid| guid.0)
        })
        .is_empty()
}

pub fn is_specified(world: &World, player: Entity) -> bool {
    world.get::<SpecifiedTeam>(player).is_some()
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActionReasonType;

    use super::*;
    use crate::avatar::{AddNotify, ObtainOutcome, by_id, obtain};
    use crate::basic::testing::{AETHER, Harness, LUMINE, OTHER_AVATAR};
    use crate::team::tests::{avatar_changes, born};
    use crate::team::{TeamId, TeamMode, Teams, active_avatars, lock, mode};

    const TRAVELERS: [AvatarId; 2] = [AETHER, LUMINE];

    #[test]
    fn the_pick_keeps_list_order_skips_unowned_ids_and_stops_at_max() {
        let owned = |id: AvatarId| match id {
            AvatarId(2) => Some(Guid(20)),
            AvatarId(3) => Some(Guid(30)),
            AvatarId(4) => Some(Guid(40)),
            _ => None,
        };
        let ids = [AvatarId(1), AvatarId(3), AvatarId(2), AvatarId(4)];

        assert_eq!(specified_avatars(&ids, 1, owned), [Guid(30)]);
        assert_eq!(specified_avatars(&ids, 2, owned), [Guid(30), Guid(20)]);
        assert_eq!(
            specified_avatars(&ids, 4, owned),
            [Guid(30), Guid(20), Guid(40)]
        );
        assert!(specified_avatars(&[AvatarId(1)], 1, owned).is_empty());
    }

    #[test]
    fn a_listed_id_twice_is_picked_once() {
        let owned = |id: AvatarId| (id == AvatarId(2)).then_some(Guid(20));
        let ids = [AvatarId(2), AvatarId(2)];

        assert_eq!(specified_avatars(&ids, 4, owned), [Guid(20)]);
    }

    /// The traveler in team one with `OTHER_AVATAR` leading it.
    fn full_team(harness: &mut Harness) -> (Entity, Entity) {
        born(harness);
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        let other = match obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            reason,
            AddNotify::Skip,
        ) {
            ObtainOutcome::Created { guid } => guid,
            outcome => panic!("no avatar: {outcome:?}"),
        };
        let mut teams = harness.world.get_mut::<Teams>(player).unwrap();
        let first = teams.presets.get_mut(&TeamId::FIRST).unwrap();
        first.avatars.push(other);
        first.last_current = Some(other);
        write_active(&mut harness.world, player);
        let aether = by_id(&harness.world, player, AETHER).unwrap();
        let other = by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        (aether, other)
    }

    #[test]
    fn a_specified_scene_fields_the_owned_traveler_alone() {
        let mut harness = Harness::spawned();
        let (aether, _) = full_team(&mut harness);
        let player = harness.player;

        assert!(set_specified(&mut harness.world, player, &TRAVELERS, 1));

        assert_eq!(mode(&harness.world, player), TeamMode::Specified);
        let active = harness.world.get::<ActiveTeam>(player).unwrap();
        assert_eq!(active.avatars, [aether]);
        assert_eq!(active.current, aether);
    }

    #[test]
    fn a_scene_without_a_list_brings_the_selected_team_back() {
        let mut harness = Harness::spawned();
        let (aether, other) = full_team(&mut harness);
        let player = harness.player;
        set_specified(&mut harness.world, player, &TRAVELERS, 1);

        assert!(!set_specified(&mut harness.world, player, &[], 0));

        assert!(!is_specified(&harness.world, player));
        let active = harness.world.get::<ActiveTeam>(player).unwrap();
        assert_eq!(active.avatars, [aether, other]);
        assert_eq!(active.current, other);
    }

    #[test]
    fn no_listed_avatar_owned_keeps_the_selected_team() {
        let mut harness = Harness::spawned();
        let (aether, other) = full_team(&mut harness);
        let player = harness.player;

        assert!(!set_specified(&mut harness.world, player, &[LUMINE], 1));

        assert!(!is_specified(&harness.world, player));
        assert_eq!(active_avatars(&harness.world, player), [aether, other]);
    }

    #[test]
    fn a_scene_team_fields_exactly_its_guids_until_an_empty_one_drops_it() {
        let mut harness = Harness::spawned();
        let (aether, other) = full_team(&mut harness);
        let player = harness.player;
        let guid = |avatar| harness.world.get::<ObjectGuid>(avatar).unwrap().0;
        let guids = [guid(other), guid(aether)];

        set_scene_team(&mut harness.world, player, &guids);

        assert_eq!(mode(&harness.world, player), TeamMode::Specified);
        let active = harness.world.get::<ActiveTeam>(player).unwrap();
        assert_eq!(
            (active.avatars.clone(), active.current),
            (vec![other, aether], other)
        );
        set_scene_team(&mut harness.world, player, &[]);
        assert!(!is_specified(&harness.world, player));
        assert_eq!(active_avatars(&harness.world, player), [aether, other]);
    }

    #[test]
    fn a_led_scene_team_keeps_its_order_and_fields_the_named_lead() {
        let mut harness = Harness::spawned();
        let (aether, other) = full_team(&mut harness);
        let player = harness.player;
        let guid = |avatar| harness.world.get::<ObjectGuid>(avatar).unwrap().0;
        let guids = [guid(other), guid(aether)];
        let lead = guid(aether);

        set_scene_team_led(&mut harness.world, player, &guids, lead);

        let active = harness.world.get::<ActiveTeam>(player).unwrap();
        assert_eq!(
            (active.avatars.clone(), active.current),
            (vec![other, aether], aether)
        );
    }

    #[test]
    fn a_scene_team_raises_current_avatar_changed_and_a_scene_entry_does_not() {
        let mut harness = Harness::spawned();
        let (aether, other) = full_team(&mut harness);
        let player = harness.player;
        let guid = |avatar| harness.world.get::<ObjectGuid>(avatar).unwrap().0;
        let (aether, other) = (guid(aether), guid(other));
        let before = avatar_changes(&mut harness).len();

        set_specified(&mut harness.world, player, &TRAVELERS, 1);
        set_specified(&mut harness.world, player, &[], 0);
        set_scene_team(&mut harness.world, player, &[aether]);

        assert_eq!(avatar_changes(&mut harness)[before..], [(other, aether)]);
    }

    #[test]
    fn an_entry_team_fields_the_lent_avatars_without_a_current_avatar_change() {
        let mut harness = Harness::spawned();
        let (aether, _) = full_team(&mut harness);
        let player = harness.player;
        let aether_guid = harness.world.get::<ObjectGuid>(aether).unwrap().0;
        let before = avatar_changes(&mut harness).len();

        set_entry_team(&mut harness.world, player, &[aether_guid]);

        let active = harness.world.get::<ActiveTeam>(player).unwrap();
        assert_eq!(
            (active.avatars.clone(), active.current),
            (vec![aether], aether)
        );
        assert!(avatar_changes(&mut harness)[before..].is_empty());
    }

    #[test]
    fn a_listed_scene_admits_only_an_owner_of_a_listed_avatar() {
        let mut harness = Harness::spawned();
        full_team(&mut harness);
        let player = harness.player;

        assert!(may_enter(&harness.world, player, &[], 0));
        assert!(may_enter(&harness.world, player, &TRAVELERS, 1));
        assert!(!may_enter(&harness.world, player, &[LUMINE], 1));
    }

    #[test]
    fn the_specified_list_wins_over_a_quest_lock() {
        let mut harness = Harness::spawned();
        let (aether, other) = full_team(&mut harness);
        let player = harness.player;
        let other_guid = harness.world.get::<ObjectGuid>(other).unwrap().0;
        lock::lock_guids(&mut harness.world, player, &[other_guid]).unwrap();

        set_specified(&mut harness.world, player, &TRAVELERS, 1);

        assert_eq!(active_avatars(&harness.world, player), [aether]);
        set_specified(&mut harness.world, player, &[], 0);
        assert_eq!(active_avatars(&harness.world, player), [other]);
    }

    #[test]
    fn a_quest_lock_after_entry_replaces_the_specified_team() {
        let mut harness = Harness::spawned();
        let (_, other) = full_team(&mut harness);
        let player = harness.player;
        let other_guid = harness.world.get::<ObjectGuid>(other).unwrap().0;
        set_specified(&mut harness.world, player, &TRAVELERS, 1);

        lock::lock_guids(&mut harness.world, player, &[other_guid]).unwrap();

        assert!(!is_specified(&harness.world, player));
        assert_eq!(mode(&harness.world, player), TeamMode::QuestLock);
        assert_eq!(active_avatars(&harness.world, player), [other]);
    }

    #[test]
    fn a_quest_unlock_after_entry_brings_the_selected_team_back() {
        let mut harness = Harness::spawned();
        let (aether, other) = full_team(&mut harness);
        let player = harness.player;
        let aether_guid = harness.world.get::<ObjectGuid>(aether).unwrap().0;
        lock::lock_guids(&mut harness.world, player, &[aether_guid]).unwrap();
        set_specified(&mut harness.world, player, &TRAVELERS, 1);

        assert!(lock::unlock(&mut harness.world, player));

        assert!(!is_specified(&harness.world, player));
        assert_eq!(active_avatars(&harness.world, player), [aether, other]);
    }

    #[test]
    fn an_unlock_without_a_lock_keeps_the_specified_team() {
        let mut harness = Harness::spawned();
        let (aether, _) = full_team(&mut harness);
        let player = harness.player;
        set_specified(&mut harness.world, player, &TRAVELERS, 1);

        assert!(!lock::unlock(&mut harness.world, player));

        assert!(is_specified(&harness.world, player));
        assert_eq!(active_avatars(&harness.world, player), [aether]);
    }
}
