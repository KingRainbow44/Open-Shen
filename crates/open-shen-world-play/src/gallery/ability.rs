//! A gallery's ability groups: the row's lists at start and stop, picks by index.

use open_shen_ecs::prelude::*;
use open_shen_resources::GalleryRow;
use open_shen_types::{Retcode, Uid};
use open_shen_world_ability::{
    GroupTarget, attach_ability_groups, detach_ability_groups, with_group_source,
};

use crate::gallery::{Gallery, recipients};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupChange {
    Attach,
    Detach,
}

/// Attaches or detaches the groups, avatar or team, and empty `uids` is all players.
pub fn change_selectable_group(
    world: &mut World,
    gallery: Entity,
    target: GroupTarget,
    change: GroupChange,
    uids: &[Uid],
    index: u32,
) -> Result<(), Retcode> {
    let held = world.get::<Gallery>(gallery).ok_or(Retcode::FAIL)?;
    if !held.stage.is_running() {
        return Err(Retcode::FAIL);
    }

    let data = world.resource::<GameData>().0.clone();
    let row = data
        .dungeon()
        .galleries
        .get(held.id.0)
        .ok_or(Retcode::FAIL)?;
    let list = match target {
        GroupTarget::Avatars => &row.selectable_ability_groups,
        GroupTarget::Team => &row.selectable_team_ability_group_list,
    };

    let name = usize::try_from(index)
        .ok()
        .and_then(|index| list.get(index))
        .ok_or(Retcode::FAIL)?;

    let mut players = recipients(world, gallery);
    if !uids.is_empty() {
        players.retain(|uid| uids.contains(uid));
    }

    for uid in players {
        let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
            continue;
        };

        let names = [name.as_str()];
        match change {
            GroupChange::Attach => {
                with_group_source(world, player, row.control_group_id, |world| {
                    attach_ability_groups(world, player, target, names)
                })
            }
            GroupChange::Detach => detach_ability_groups(world, player, target, names),
        };
    }

    Ok(())
}

/// Start lists on each player, the control group marked.
pub(crate) fn add_start_groups(world: &mut World, gallery: Entity, row: &GalleryRow) {
    for uid in recipients(world, gallery) {
        let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
            continue;
        };
        with_group_source(world, player, row.control_group_id, |world| {
            let team = row.team_ability_group_list.iter().map(String::as_str);
            attach_ability_groups(world, player, GroupTarget::Team, team);
            let avatars = row.ability_group_list.iter().map(String::as_str);
            attach_ability_groups(world, player, GroupTarget::Avatars, avatars);
        });
    }
}

/// All four of the row's lists come off `player`.
pub(crate) fn remove_all_groups(world: &mut World, player: Entity, row: &GalleryRow) {
    let team = row
        .team_ability_group_list
        .iter()
        .chain(&row.selectable_team_ability_group_list)
        .map(String::as_str);
    detach_ability_groups(world, player, GroupTarget::Team, team);
    let avatars = row
        .ability_group_list
        .iter()
        .chain(&row.selectable_ability_groups)
        .map(String::as_str);
    detach_ability_groups(world, player, GroupTarget::Avatars, avatars);
}

#[cfg(test)]
mod tests {
    use open_shen_types::AbilityHash;
    use open_shen_world_ability::{AbilityGroups, ability_source_group};
    use open_shen_world_scene::enter::{ScenePresence, leave_world};
    use open_shen_world_scene::events::LeftScene;
    use open_shen_world_scene::scene::despawn_scene;

    use super::*;
    use crate::Gallery;
    use crate::gallery::{self, GalleryStage, StopReason};
    use crate::testing::{
        BIG_WORLD, CONTROL_GROUP, GUEST, Harness, OTHER_SCENE, OWNER, PICKS, START_GROUP,
        TEAM_PICK, TEAM_START_GROUP, TIMED,
    };

    fn held(harness: &Harness, uid: Uid, target: GroupTarget) -> Vec<String> {
        harness
            .world
            .get::<AbilityGroups>(harness.player(uid))
            .map(|groups| groups.held(target).iter().cloned().collect())
            .unwrap_or_default()
    }

    fn start(harness: &mut Harness) -> Entity {
        let scene = harness.scene();
        let gallery = gallery::start(&mut harness.world, scene, TIMED).unwrap();
        harness.settle();

        gallery
    }

    #[test]
    fn start_adds_the_rows_groups_and_stop_takes_every_list_away() {
        let mut harness = Harness::new();
        let gallery = start(&mut harness);

        assert_eq!(held(&harness, OWNER, GroupTarget::Avatars), [START_GROUP]);
        assert_eq!(held(&harness, OWNER, GroupTarget::Team), [TEAM_START_GROUP]);

        let world = &mut harness.world;
        let attach = GroupChange::Attach;
        change_selectable_group(world, gallery, GroupTarget::Avatars, attach, &[], 1).unwrap();
        change_selectable_group(world, gallery, GroupTarget::Team, attach, &[], 0).unwrap();
        assert_eq!(
            held(&harness, OWNER, GroupTarget::Avatars),
            [PICKS[1], START_GROUP]
        );
        assert_eq!(
            held(&harness, OWNER, GroupTarget::Team),
            [TEAM_PICK, TEAM_START_GROUP]
        );

        gallery::stop(&mut harness.world, gallery, StopReason::LuaSuccess, false);
        harness.settle();

        assert!(held(&harness, OWNER, GroupTarget::Avatars).is_empty());
        assert!(held(&harness, OWNER, GroupTarget::Team).is_empty());
    }

    #[test]
    fn the_galleries_groups_take_its_control_group_as_their_abilities_source() {
        let mut harness = Harness::new();
        let gallery = start(&mut harness);
        let attach = GroupChange::Attach;
        let world = &mut harness.world;
        change_selectable_group(world, gallery, GroupTarget::Avatars, attach, &[], 0).unwrap();

        let player = harness.player(OWNER);
        let avatar = harness.world.get::<ActiveTeam>(player).unwrap().current;
        let source = |name: &str| {
            let ability = AbilityHash::of(&format!("{name}_Ability"));
            ability_source_group(&harness.world, avatar, ability)
        };

        assert_eq!(source(START_GROUP), Some(CONTROL_GROUP));
        assert_eq!(source(PICKS[0]), Some(CONTROL_GROUP));
        assert_eq!(source(PICKS[1]), None);
    }

    #[test]
    fn a_selectable_group_needs_a_running_gallery_and_an_index_in_the_list() {
        let mut harness = Harness::new();
        let gallery = start(&mut harness);
        let world = &mut harness.world;
        let (attach, detach) = (GroupChange::Attach, GroupChange::Detach);

        let past = change_selectable_group(world, gallery, GroupTarget::Avatars, attach, &[], 2);
        let team_past = change_selectable_group(world, gallery, GroupTarget::Team, attach, &[], 1);
        let unheld = change_selectable_group(world, gallery, GroupTarget::Avatars, detach, &[], 0);
        world.get_mut::<Gallery>(gallery).unwrap().stage = GalleryStage::Init;
        let stopped = change_selectable_group(world, gallery, GroupTarget::Avatars, attach, &[], 0);

        assert_eq!(past, Err(Retcode::FAIL));
        assert_eq!(team_past, Err(Retcode::FAIL));
        assert_eq!(unheld, Ok(()));
        assert_eq!(stopped, Err(Retcode::FAIL));
        assert_eq!(held(&harness, OWNER, GroupTarget::Avatars), [START_GROUP]);
    }

    #[test]
    fn a_selectable_group_reaches_the_listed_gallery_players_only() {
        let mut harness = Harness::new();
        harness.add_guest();
        let gallery = start(&mut harness);
        let world = &mut harness.world;
        let (avatars, attach) = (GroupTarget::Avatars, GroupChange::Attach);

        let listed = change_selectable_group(world, gallery, avatars, attach, &[GUEST, Uid(99)], 0);
        assert_eq!(listed, Ok(()));
        assert_eq!(held(&harness, OWNER, avatars), [START_GROUP]);
        assert_eq!(held(&harness, GUEST, avatars), [PICKS[0], START_GROUP]);

        let world = &mut harness.world;
        change_selectable_group(world, gallery, avatars, attach, &[], 1).unwrap();
        assert_eq!(held(&harness, OWNER, avatars), [PICKS[1], START_GROUP]);
        assert_eq!(
            held(&harness, GUEST, avatars),
            [PICKS[0], PICKS[1], START_GROUP]
        );
    }

    #[test]
    fn leaving_the_scene_takes_the_galleries_groups_off_the_leaver() {
        let mut harness = Harness::new();
        harness.add_guest();
        let gallery = start(&mut harness);
        let world = &mut harness.world;
        change_selectable_group(
            world,
            gallery,
            GroupTarget::Avatars,
            GroupChange::Attach,
            &[],
            0,
        )
        .unwrap();

        harness.transfer(GUEST, OTHER_SCENE);

        assert!(held(&harness, GUEST, GroupTarget::Avatars).is_empty());
        assert!(held(&harness, GUEST, GroupTarget::Team).is_empty());
        assert_eq!(
            held(&harness, OWNER, GroupTarget::Avatars),
            [PICKS[0], START_GROUP]
        );
    }

    #[test]
    fn a_stop_before_a_leavers_queued_leave_event_still_takes_its_groups() {
        let mut harness = Harness::new();
        harness.add_guest();
        let gallery = start(&mut harness);
        let guest = harness.player(GUEST);

        harness.world.entity_mut(guest).remove::<ScenePresence>();
        let left = LeftScene { uid: GUEST, scene_id: BIG_WORLD };
        emit(&mut harness.world, left);
        gallery::stop(&mut harness.world, gallery, StopReason::TimeUp, false);
        harness.settle();

        assert!(held(&harness, GUEST, GroupTarget::Avatars).is_empty());
        assert!(held(&harness, GUEST, GroupTarget::Team).is_empty());
    }

    #[test]
    fn a_scene_gone_with_its_last_player_takes_the_galleries_groups_off() {
        let mut harness = Harness::new();
        start(&mut harness);
        let (player, scene) = (harness.player(OWNER), harness.scene());

        leave_world(&mut harness.world, player);
        despawn_scene(&mut harness.world, scene);
        harness.settle();

        assert!(held(&harness, OWNER, GroupTarget::Avatars).is_empty());
        assert!(held(&harness, OWNER, GroupTarget::Team).is_empty());
    }
}
