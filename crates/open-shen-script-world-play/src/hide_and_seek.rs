//! Official 3.4 `ScriptLib`'s hide and seek play reads, over world-play's hide and seek kind.

use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{OrZero, ScriptCx, ScriptError, bind};
use open_shen_world_play::multistage::hide_and_seek::{self, HideAndSeekPlay};

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "GetHideAndSeekHunter", hunter)?;
    bind(lua, lib, "GetHideAndSeekMap", map)?;
    bind(lua, lib, "GetHideAndSeekPlayGalleryId", gallery_id)?;
    bind(lua, lib, "GetHideAndSeekPreyUidList", prey_uids)
}

/// Official `findPlay<HideAndSeekMultistagePlay>(frame group, play_index)`.
fn frame_play<'w>(cx: &'w ScriptCx, play_index: u32) -> Result<&'w HideAndSeekPlay, ScriptError> {
    cx.group()?;
    let (scene, group_id) = (cx.frame.scene, cx.frame.group_id);
    hide_and_seek::find(cx.world, scene, group_id, play_index)
        .and_then(|play| cx.world.get::<HideAndSeekPlay>(play))
        .ok_or_else(|| ScriptError::BadArgument {
            name: "play_index",
            message: format!("group {group_id} runs no hide and seek play {play_index}"),
        })
}

fn hunter(cx: &mut ScriptCx, play_index: u32) -> Result<OrZero, ScriptError> {
    Ok(OrZero(frame_play(cx, play_index)?.hunter.0.into()))
}

fn map(cx: &mut ScriptCx, play_index: u32) -> Result<OrZero, ScriptError> {
    Ok(OrZero(frame_play(cx, play_index)?.map_id.into()))
}

fn gallery_id(cx: &mut ScriptCx, play_index: u32) -> Result<OrZero, ScriptError> {
    Ok(OrZero(frame_play(cx, play_index)?.gallery_id.0.into()))
}

fn prey_uids(cx: &mut ScriptCx, play_index: u32) -> Result<Vec<u32>, ScriptError> {
    let play = frame_play(cx, play_index)?;
    Ok(play.prey_uids().into_iter().map(|uid| uid.0).collect())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use open_shen_types::Uid;
    use open_shen_world_play::multistage::hide_and_seek::HideAndSeekStart;

    use super::*;
    use crate::testing::*;

    const HUNTER: Uid = Uid(2);

    fn start(harness: &mut Harness, players: &[Uid]) {
        let start = HideAndSeekStart {
            map_id: HIDE_MAP,
            activity_id: 5111,
            owner: OWNER,
            hunter: HUNTER,
            players: players.iter().copied().collect(),
            match_id: 0,
        };
        hide_and_seek::start(&mut harness.world, 1, start).unwrap();
    }

    #[test]
    fn the_play_reads_answer_0_and_empty_without_a_play() {
        let mut harness = Harness::new(
            r#"
            Record(context, ScriptLib.GetHideAndSeekHunter(context, 1))
            Record(context, ScriptLib.GetHideAndSeekMap(context, 1))
            Record(context, ScriptLib.GetHideAndSeekPlayGalleryId(context, 1))
            Record(context, #ScriptLib.GetHideAndSeekPreyUidList(context, 1))
            ScriptLib.InitSceneMultistagePlay(context, 1, 7, {}, { 1 })
            Record(context, ScriptLib.GetHideAndSeekHunter(context, 1))
            Record(context, #ScriptLib.GetHideAndSeekPreyUidList(context, 1))
            "#,
        );

        assert_eq!(harness.call(), ["0", "0", "0", "0", "0", "0"]);
    }

    #[test]
    fn the_play_reads_follow_the_started_play() {
        let mut harness = Harness::new(
            r#"
            Record(context, ScriptLib.GetHideAndSeekHunter(context, 1))
            Record(context, ScriptLib.GetHideAndSeekMap(context, 1))
            Record(context, ScriptLib.GetHideAndSeekPlayGalleryId(context, 1))
            Record(context, ScriptLib.GetHideAndSeekHunter(context, 2))
            "#,
        );
        start(&mut harness, &[OWNER, HUNTER]);

        let expected = ["stage 78 1 0 0 ", "2", "1001039", "7055", "0"];
        assert_eq!(harness.call(), expected);
    }

    #[test]
    fn the_prey_list_holds_entered_players_but_the_hunter() {
        let mut harness = Harness::new(
            r#"
            Record(context, table.concat(ScriptLib.GetHideAndSeekPreyUidList(context, 1), ','))
            "#,
        );
        start(&mut harness, &[OWNER, HUNTER, Uid(3)]);
        let scene = harness.scene();
        let play = hide_and_seek::find(&harness.world, scene, CONTROL_GROUP, 1).unwrap();
        let mut held = harness.world.get_mut::<HideAndSeekPlay>(play).unwrap();
        held.entered = BTreeSet::from([OWNER, HUNTER, Uid(3)]);

        assert_eq!(harness.call(), ["stage 78 1 0 0 ", "1,3"]);
    }
}
