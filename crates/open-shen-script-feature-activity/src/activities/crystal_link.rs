use open_shen_ecs::prelude::*;
use open_shen_feature_activity::activities::crystal_link::{
    SetUpCrystalLinkTeam, team_set_up_check,
};
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{ScriptCx, ScriptError, bind};

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "CrystalLinkDungeonTeamSetUp", dungeon_team_set_up)
}

/// The forced team setup's reads, -1 for an all-dead team.
fn dungeon_team_set_up(
    cx: &mut ScriptCx,
    (team_id, params): (u32, Table),
) -> Result<i64, ScriptError> {
    let uid = cx.frame.owner_uid;
    let owner = cx.world.resource::<PlayerIndex>().get(uid);
    let owner = owner.ok_or(ScriptError::NoPlayer(uid))?;
    let scene = cx.frame.scene;
    if let Err(retcode) = team_set_up_check(cx.world, owner, scene, team_id) {
        return Err(ScriptError::BadArgument {
            name: "context",
            message: format!("no crystal link team {team_id} to set up: {retcode:?}"),
        });
    }

    let init_gallery_progress = params.get("init_gallery_progress").unwrap_or(0);
    let set_up = SetUpCrystalLinkTeam {
        player: owner,
        scene,
        team_id,
        init_gallery_progress,
    };

    request(cx.world, set_up);

    Ok(0)
}

#[cfg(test)]
mod tests {
    use open_shen_feature_activity::ActivityDungeon;
    use open_shen_feature_activity::activities::crystal_link::{
        CrystalLinkMember, CrystalLinkRun, CrystalLinkTeam,
    };
    use open_shen_types::Guid;

    use crate::testing::{CRYSTAL_LINK, Harness, OTHER_DUNGEON, TeamSetUps};

    const SET_UP: &str = "Record(context, ScriptLib.CrystalLinkDungeonTeamSetUp(context, 2,
        { init_gallery_progress = 50 }))";

    fn run(level_id: u32, copy: Guid) -> ActivityDungeon {
        let member = CrystalLinkMember {
            in_dungeon_guid: copy,
            ..CrystalLinkMember::default()
        };
        let team = CrystalLinkTeam {
            avatars: vec![member],
            ..CrystalLinkTeam::default()
        };

        ActivityDungeon::CrystalLink(CrystalLinkRun {
            level_id,
            upper_part: true,
            teams: vec![CrystalLinkTeam::default(), team],
            ..CrystalLinkRun::default()
        })
    }

    #[test]
    fn team_set_up_needs_the_owners_open_level_run_and_a_live_team() {
        let mut harness = Harness::new(SET_UP);
        let copy = harness.avatar_guid();
        harness.put_dungeon(OTHER_DUNGEON);
        assert_eq!(harness.call(), ["-1"]);

        harness.put_context(run(1, copy));
        assert_eq!(harness.call(), ["-1"]);
        harness.open(CRYSTAL_LINK);
        assert_eq!(harness.call(), ["0"]);
        harness.put_context(run(1, Guid(0)));
        assert_eq!(harness.call(), ["-1"]);
        harness.put_context(run(2, copy));
        assert_eq!(harness.call(), ["-1"]);

        let set_ups = &harness.world.resource::<TeamSetUps>().0;
        let asked: Vec<(u32, u32)> = set_ups
            .iter()
            .map(|set_up| (set_up.team_id, set_up.init_gallery_progress))
            .collect();
        assert_eq!(asked, [(2, 50)]);
    }
}
