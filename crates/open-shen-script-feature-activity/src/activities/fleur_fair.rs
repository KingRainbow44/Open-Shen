use open_shen_ecs::prelude::*;
use open_shen_feature_activity::activities::fleur_fair::latest_dungeon_section;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{OrZero, ScriptCx, ScriptError, bind};
use open_shen_world_dungeon::DungeonScene;
use open_shen_world_scene::scene::players_in_scene;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "GetFleurFairDungeonSectionId", dungeon_section_id)
}

/// In a dungeon, the first scene player's opening fleur fair section, 0 otherwise.
fn dungeon_section_id(cx: &mut ScriptCx, (): ()) -> Result<OrZero, ScriptError> {
    if cx.world.get::<DungeonScene>(cx.frame.scene).is_none() {
        return Ok(OrZero(0));
    }

    let first = players_in_scene(cx.world, cx.frame.scene)
        .into_iter()
        .next();
    let player = first.and_then(|uid| cx.world.resource::<PlayerIndex>().get(uid));
    let section = player.map_or(0, |player| latest_dungeon_section(cx.world, player));

    Ok(OrZero(section.into()))
}

#[cfg(test)]
mod tests {
    use open_shen_feature_activity::cond::update_conds;
    use open_shen_types::UnixMillis;

    use crate::testing::{BEGIN, FLEUR_FAIR, HOUR_MS, Harness, OTHER_DUNGEON};

    const SECTION: &str = "Record(context, ScriptLib.GetFleurFairDungeonSectionId(context))";

    #[test]
    fn the_section_is_the_dungeon_players_latest_opened_one() {
        let mut harness = Harness::new(SECTION);
        harness.open(FLEUR_FAIR);
        harness.put_dungeon(OTHER_DUNGEON);
        harness.enter_scene();
        let first_day = harness.call();

        harness.set_now(UnixMillis(BEGIN.0 + 5 * 24 * HOUR_MS));
        let owner = harness.owner();
        update_conds(&mut harness.world, owner);

        assert_eq!(first_day, ["1"]);
        assert_eq!(harness.call(), ["2"]);
    }

    #[test]
    fn the_section_is_0_outside_a_dungeon_without_a_player_or_without_the_activity() {
        let mut open_world = Harness::new(SECTION);
        open_world.open(FLEUR_FAIR);
        open_world.enter_scene();

        let mut empty = Harness::new(SECTION);
        empty.open(FLEUR_FAIR);
        empty.put_dungeon(OTHER_DUNGEON);

        let mut closed = Harness::new(SECTION);
        closed.put_dungeon(OTHER_DUNGEON);
        closed.enter_scene();

        assert_eq!(open_world.call(), ["0"]);
        assert_eq!(empty.call(), ["0"]);
        assert_eq!(closed.call(), ["0"]);
    }
}
