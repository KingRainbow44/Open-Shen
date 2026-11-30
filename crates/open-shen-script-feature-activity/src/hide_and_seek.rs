//! Official 3.4 `ScriptLib`'s hide and seek reads that need the player's activity.

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::ActivityId;
use open_shen_feature_activity::hide_and_seek::{
    opening_hide_and_seek, skill_gallery_indexes, state,
};
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_resources::HideAndSeekCamp;
use open_shen_script::{OrZero, ScriptCx, ScriptError, bind};
use open_shen_types::Uid;
use open_shen_world_play::multistage::hide_and_seek::{self, HideAndSeekPlay};
use open_shen_world_scene::enter::ScenePresence;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "GetHideAndSeekPlayIndex", play_index)?;
    bind(lua, lib, "GetHideAndSeekPlayerSkillList", skill_list)
}

/// The scene owner's opening `HIDEANDSEEK` play index.
fn play_index(cx: &mut ScriptCx, (): ()) -> Result<OrZero, ScriptError> {
    let uid = cx.frame.owner_uid;
    let owner = cx.world.resource::<PlayerIndex>().get(uid);
    let owner = owner.ok_or(ScriptError::NoPlayer(uid))?;
    let activity = opening(cx.world, owner)?;
    Ok(OrZero(state(cx.world, owner, activity).play_index.into()))
}

/// `uid`'s camp's gallery ability indexes, read off `uid`'s own activity.
fn skill_list(cx: &mut ScriptCx, (play_index, uid): (u32, u32)) -> Result<Vec<u32>, ScriptError> {
    let uid = Uid(uid);
    let player = cx.world.resource::<PlayerIndex>().get(uid);
    let presence = player.and_then(|player| cx.world.get::<ScenePresence>(player));
    let player = player
        .filter(|_| presence.is_some_and(|presence| presence.scene == cx.frame.scene))
        .ok_or(ScriptError::NoPlayer(uid))?;
    let activity = opening(cx.world, player)?;
    cx.group()?;
    let (scene, group_id) = (cx.frame.scene, cx.frame.group_id);
    let play = hide_and_seek::find(cx.world, scene, group_id, play_index)
        .and_then(|play| cx.world.get::<HideAndSeekPlay>(play))
        .ok_or_else(|| {
            refused(format!(
                "group {group_id} runs no hide and seek play {play_index}"
            ))
        })?;
    let camp = play
        .camp(uid)
        .ok_or_else(|| refused(format!("{uid} has no camp in the play")))?;
    let picked = play
        .skills
        .get(&uid)
        .map_or([None; 3], |skills| match camp {
            HideAndSeekCamp::Hunter => skills.hunter,
            HideAndSeekCamp::Prey => skills.prey,
            _ => [None; 3],
        });
    let data = cx.world.resource::<GameData>().0.clone();
    skill_gallery_indexes(&data, activity, camp, &picked)
        .ok_or_else(|| refused("a skill without a gallery index (079)".to_owned()))
}

/// Official `findOpenningActivity<HideAndSeekActivity>`.
fn opening(world: &World, player: Entity) -> Result<ActivityId, ScriptError> {
    opening_hide_and_seek(world, player)
        .ok_or_else(|| refused("no opening hide and seek activity".to_owned()))
}

fn refused(message: String) -> ScriptError {
    ScriptError::BadArgument {
        name: "context",
        message,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_feature_activity::hide_and_seek::next_play_index;
    use open_shen_world_play::multistage::hide_and_seek::{HideAndSeekStart, PickedSkills};

    use super::*;
    use crate::testing::*;

    const OTHER: Uid = Uid(2);
    const SKILLS: &str = "\
        Record(context, table.concat(ScriptLib.GetHideAndSeekPlayerSkillList(context, 1, 1), ','))
        Record(context, table.concat(ScriptLib.GetHideAndSeekPlayerSkillList(context, 2, 1), ','))";

    fn start(harness: &mut Harness, hunter: Uid, players: [Uid; 2]) {
        let start = HideAndSeekStart {
            map_id: HIDE_MAP,
            activity_id: HIDE_AND_SEEK,
            owner: OWNER,
            hunter,
            players: players.into(),
        };
        hide_and_seek::start(&mut harness.world, 1, start).unwrap();
    }

    #[test]
    fn the_play_index_reads_the_owners_activity_counter() {
        let mut harness =
            Harness::new("Record(context, ScriptLib.GetHideAndSeekPlayIndex(context))");
        assert_eq!(harness.call(), ["0"]);

        harness.open(HIDE_AND_SEEK);
        assert_eq!(harness.call(), ["0"]);
        let owner = harness.owner();
        let activity = ActivityId(HIDE_AND_SEEK);
        next_play_index(&mut harness.world, owner, activity).unwrap();
        next_play_index(&mut harness.world, owner, activity).unwrap();

        assert_eq!(harness.call(), ["2"]);
    }

    #[test]
    fn the_skill_list_is_empty_without_the_activity_play_or_camp() {
        let mut harness = Harness::new(SKILLS);
        start(&mut harness, OWNER, [OWNER, OTHER]);
        harness.enter_scene();
        assert_eq!(harness.call(), ["", ""]);

        harness.open(HIDE_AND_SEEK);
        harness.leave_scene();
        assert_eq!(harness.call(), ["", ""]);

        let mut outsider = Harness::new(SKILLS);
        outsider.open(HIDE_AND_SEEK);
        outsider.enter_scene();
        start(&mut outsider, OTHER, [OTHER, Uid(3)]);
        assert_eq!(outsider.call(), ["", ""]);
    }

    #[test]
    fn the_skill_list_answers_the_camps_indexes_and_empty_without_one() {
        let mut harness = Harness::new(SKILLS);
        harness.open(HIDE_AND_SEEK);
        harness.enter_scene();
        start(&mut harness, OWNER, [OWNER, OTHER]);
        assert_eq!(harness.call(), ["111,103,105", ""]);

        let mut prey = Harness::new(SKILLS);
        prey.open(HIDE_AND_SEEK);
        prey.enter_scene();
        start(&mut prey, OTHER, [OWNER, OTHER]);
        assert_eq!(prey.call(), ["", ""]);
    }

    #[test]
    fn a_held_v4_pick_takes_its_slots_index_from_the_3_4_skill_it_names() {
        let mut harness = Harness::new(SKILLS);
        harness.open(HIDE_AND_SEEK);
        harness.enter_scene();
        start(&mut harness, OWNER, [OWNER, OTHER]);
        let mut plays = harness.world.query::<&mut HideAndSeekPlay>();
        let mut play = plays.iter_mut(&mut harness.world).next().unwrap();
        let picked = PickedSkills {
            hunter: [None, Some(31), None],
            prey: [None; 3],
        };
        play.skills.insert(OWNER, picked);

        assert_eq!(harness.call(), ["111,104,105", ""]);
    }
}
