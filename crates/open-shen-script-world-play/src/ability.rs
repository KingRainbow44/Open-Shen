use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{ScriptCx, ScriptError, bind};
use open_shen_types::Uid;
use open_shen_world_ability::GroupTarget;
use open_shen_world_play::gallery::ability::{GroupChange, change_selectable_group};

use crate::gallery::{find, refused};

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "AttachGalleryAbilityGroup", attach)?;
    bind(lua, lib, "DelGalleryAbilityGroup", detach)?;
    bind(lua, lib, "AttachGalleryTeamAbilityGroup", attach_team)?;

    bind(lua, lib, "DelGalleryTeamAbilityGroup", detach_team)
}

fn attach(cx: &mut ScriptCx, args: (Vec<u32>, u32, u32)) -> Result<i64, ScriptError> {
    change(cx, GroupTarget::Avatars, GroupChange::Attach, args)
}

fn detach(cx: &mut ScriptCx, args: (Vec<u32>, u32, u32)) -> Result<i64, ScriptError> {
    change(cx, GroupTarget::Avatars, GroupChange::Detach, args)
}

fn attach_team(cx: &mut ScriptCx, args: (Vec<u32>, u32, u32)) -> Result<i64, ScriptError> {
    change(cx, GroupTarget::Team, GroupChange::Attach, args)
}

fn detach_team(cx: &mut ScriptCx, args: (Vec<u32>, u32, u32)) -> Result<i64, ScriptError> {
    change(cx, GroupTarget::Team, GroupChange::Detach, args)
}

fn change(
    cx: &mut ScriptCx,
    target: GroupTarget,
    change: GroupChange,
    (uids, gallery_id, index): (Vec<u32>, u32, u32),
) -> Result<i64, ScriptError> {
    let gallery = find(cx, gallery_id)?;
    let uids: Vec<Uid> = uids.into_iter().map(Uid).collect();
    change_selectable_group(cx.world, gallery, target, change, &uids, index).map_err(refused)?;

    Ok(0)
}

#[cfg(test)]
mod tests {
    use open_shen_world_ability::{AbilityGroups, GroupTarget};

    use crate::testing::{Harness, PICKS, START_GROUP, TEAM_PICK, TEAM_START_GROUP};

    fn held(harness: &Harness, target: GroupTarget) -> Vec<String> {
        harness
            .world
            .get::<AbilityGroups>(harness.player())
            .map(|groups| groups.held(target).iter().cloned().collect())
            .unwrap_or_default()
    }

    #[test]
    fn attach_gallery_ability_group_grants_the_indexed_group_to_the_gallery_players() {
        let mut harness = Harness::new(
            "ScriptLib.StartGallery(context, 1001)
             Record(context, ScriptLib.AttachGalleryAbilityGroup(context, {99}, 1001, 0))
             Record(context, ScriptLib.AttachGalleryAbilityGroup(context, {}, 1001, 1))",
        );

        assert_eq!(harness.call(), ["0", "0"]);
        assert_eq!(
            held(&harness, GroupTarget::Avatars),
            [PICKS[1], START_GROUP]
        );
    }

    #[test]
    fn del_gallery_ability_group_takes_the_indexed_group_off() {
        let mut harness = Harness::new(
            "ScriptLib.StartGallery(context, 1001)
             ScriptLib.AttachGalleryAbilityGroup(context, {}, 1001, 0)
             Record(context, ScriptLib.DelGalleryAbilityGroup(context, {1}, 1001, 0))",
        );

        assert_eq!(harness.call(), ["0"]);
        assert_eq!(held(&harness, GroupTarget::Avatars), [START_GROUP]);
    }

    #[test]
    fn the_team_variants_reach_the_team_list() {
        let mut harness = Harness::new(
            "ScriptLib.StartGallery(context, 1001)
             Record(context, ScriptLib.AttachGalleryTeamAbilityGroup(context, {}, 1001, 0))",
        );
        assert_eq!(harness.call(), ["0"]);
        assert_eq!(
            held(&harness, GroupTarget::Team),
            [TEAM_PICK, TEAM_START_GROUP]
        );
        assert_eq!(held(&harness, GroupTarget::Avatars), [START_GROUP]);

        let mut harness = Harness::new(
            "ScriptLib.StartGallery(context, 1001)
             ScriptLib.AttachGalleryTeamAbilityGroup(context, {}, 1001, 0)
             Record(context, ScriptLib.DelGalleryTeamAbilityGroup(context, {1}, 1001, 0))",
        );
        assert_eq!(harness.call(), ["0"]);
        assert_eq!(held(&harness, GroupTarget::Team), [TEAM_START_GROUP]);
    }

    #[test]
    fn gallery_ability_group_calls_answer_minus_one_for_a_missing_or_stopped_gallery_or_a_bad_index()
     {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.AttachGalleryAbilityGroup(context, {}, 1001, 0))
             Record(context, ScriptLib.DelGalleryAbilityGroup(context, {}, 1001, 0))
             Record(context, ScriptLib.AttachGalleryTeamAbilityGroup(context, {}, 1001, 0))
             Record(context, ScriptLib.DelGalleryTeamAbilityGroup(context, {}, 1001, 0))
             ScriptLib.StartGallery(context, 1001)
             Record(context, ScriptLib.AttachGalleryAbilityGroup(context, {}, 1001, 2))
             Record(context, ScriptLib.AttachGalleryTeamAbilityGroup(context, {}, 1001, 1))
             Record(context, ScriptLib.DelGalleryAbilityGroup(context, {}, 1001, 9))
             Record(context, ScriptLib.AttachGalleryAbilityGroup(context, {1, 'x'}, 1001, 0))
             Record(context, ScriptLib.AttachGalleryAbilityGroup(context, {}, 1003, 0))
             ScriptLib.StopGallery(context, 1001, false)
             Record(context, ScriptLib.AttachGalleryAbilityGroup(context, {}, 1001, 0))
             Record(context, ScriptLib.DelGalleryTeamAbilityGroup(context, {}, 1001, 0))",
        );

        let mut expected = vec!["-1"; 11];
        expected.push("stop 1001 0 3");
        assert_eq!(harness.call(), expected);
        assert!(held(&harness, GroupTarget::Avatars).is_empty());
        assert!(held(&harness, GroupTarget::Team).is_empty());
    }
}
