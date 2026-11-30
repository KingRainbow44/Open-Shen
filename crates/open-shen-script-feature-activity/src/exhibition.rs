use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::exhibition::{
    self, ExhibitionField, ExhibitionRefusal, PendingExhibition, SeriesKind,
};
use open_shen_feature_activity::{ExhibitionId, ExhibitionSeriesId};
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{OrZero, ScriptCx, ScriptError, bind};
use open_shen_types::{DungeonId, GroupId, SceneId, Uid};
use open_shen_world_dungeon::{DungeonScene, DungeonStarted};
use open_shen_world_group::challenge::{
    ChallengeFinished, ChallengeIndex, ChallengeResult, ChallengeSlots, ChallengeStarted,
};
use open_shen_world_group::group::Group;
use open_shen_world_group::scripts::SceneScripts;
use open_shen_world_play::gallery::{self, GalleryId};
use open_shen_world_play::{GallerySettled, GalleryStarted};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::events::EnteredScene;
use open_shen_world_scene::scene::SceneRoot;

use ExhibitionField::{Accumulable, Replaceable};

/// Official `ExhibitionPlayType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlayType {
    Challenge,
    Gallery,
}

impl PlayType {
    const fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Challenge),
            1 => Some(Self::Gallery),
            _ => None,
        }
    }
}

/// The play an `AfterSuccess` write waits on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum PlayKey {
    Challenge {
        scene_id: SceneId,
        group_id: GroupId,
        index: ChallengeIndex,
    },
    Gallery {
        scene: Entity,
        gallery_id: GalleryId,
    },
}

/// Which run of it; official keeps the writes on the play object, so every run starts empty.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Run {
    Challenge { trans_no: String },
    Gallery(Entity),
}

/// Writes held until their play ends.
#[derive(Resource, Debug, Default)]
pub(crate) struct ExhibitionPlays(BTreeMap<(PlayKey, Run), PendingExhibition>);

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "AddExhibitionReplaceableData", |cx, args| {
        add_by_key(cx, args, Replaceable)
    })?;
    bind(lua, lib, "AddExhibitionAccumulableData", |cx, args| {
        add_by_key(cx, args, Accumulable)
    })?;
    bind(lua, lib, "AddExhibitionReplaceableDataById", |cx, args| {
        add_by_id(cx, args, Replaceable)
    })?;
    bind(lua, lib, "AddExhibitionAccumulableDataById", |cx, args| {
        add_by_id(cx, args, Accumulable)
    })?;
    bind(
        lua,
        lib,
        "AddExhibitionReplaceableDataAfterSuccess",
        |cx, args| add_after_success(cx, args, Replaceable),
    )?;
    bind(
        lua,
        lib,
        "AddExhibitionAccumulableDataAfterSuccess",
        |cx, args| add_after_success(cx, args, Accumulable),
    )?;
    bind(lua, lib, "ClearExhibitionReplaceableData", clear_by_key)?;
    bind(lua, lib, "ClearExhibitionReplaceableDataById", clear_by_id)?;
    bind(
        lua,
        lib,
        "ClearPermanentSeriesExhibitionData",
        clear_permanent_series,
    )?;
    bind(lua, lib, "GetExhibitionReplaceableData", |cx, args| {
        read(cx, args, Replaceable)
    })?;
    bind(lua, lib, "GetExhibitionAccumulableData", |cx, args| {
        read(cx, args, Accumulable)
    })
}

fn add_by_key(
    cx: &mut ScriptCx,
    (uid, key, value): (u32, String, u32),
    field: ExhibitionField,
) -> Result<i64, ScriptError> {
    cx.group()?;
    let player = scene_player(cx, uid)?;
    may_write(cx, &key)?;
    exhibition::add_by_key(cx.world, player, &key, field, value).map_err(refused)?;
    Ok(0)
}

fn add_by_id(
    cx: &mut ScriptCx,
    (uid, id, value): (u32, u32, u32),
    field: ExhibitionField,
) -> Result<i64, ScriptError> {
    cx.group()?;
    let id = ExhibitionId(id);
    let player = player_of_exhibition(cx, uid, id)?;
    exhibition::add(cx.world, player, id, field, value);
    Ok(0)
}

fn clear_by_key(cx: &mut ScriptCx, (uid, key): (u32, String)) -> Result<i64, ScriptError> {
    cx.group()?;
    let player = scene_player(cx, uid)?;
    may_write(cx, &key)?;
    exhibition::clear_replaceable_by_key(cx.world, player, &key).map_err(refused)?;
    Ok(0)
}

fn clear_by_id(cx: &mut ScriptCx, (uid, id): (u32, u32)) -> Result<i64, ScriptError> {
    cx.group()?;
    let id = ExhibitionId(id);
    let player = player_of_exhibition(cx, uid, id)?;
    exhibition::clear_replaceable(cx.world, player, id);
    Ok(0)
}

fn clear_permanent_series(
    cx: &mut ScriptCx,
    (uid, series): (u32, u32),
) -> Result<i64, ScriptError> {
    let player = scene_player(cx, uid)?;
    let series = ExhibitionSeriesId(series);
    exhibition::clear_permanent_series(cx.world, player, series).map_err(refused)?;
    Ok(0)
}

/// Official `getPlayerFromSceneOwnerOrThread`: any player of this world.
fn read(
    cx: &mut ScriptCx,
    (uid, id): (u32, u32),
    field: ExhibitionField,
) -> Result<OrZero, ScriptError> {
    let uid = Uid(uid);
    let player = cx.world.resource::<PlayerIndex>().get(uid);
    let player = player.ok_or(ScriptError::NoPlayer(uid))?;
    let value = exhibition::value(cx.world, player, ExhibitionId(id));
    let value = match field {
        Replaceable => value.replaceable,
        Accumulable => value.accumulable,
    };

    Ok(OrZero(value.into()))
}

/// Official checks only the writer and the play here, never `uid` or the key's ids.
fn add_after_success(
    cx: &mut ScriptCx,
    (uid, key, value, play_param): (u32, String, u32, Table),
    field: ExhibitionField,
) -> Result<i64, ScriptError> {
    may_write(cx, &key)?;
    let play = play_of(cx, &play_param)?;
    let mut plays = cx.world.resource_mut::<ExhibitionPlays>();
    let pending = plays.0.entry(play).or_default();
    pending.add(Uid(uid), &key, field, value).map_err(refused)?;

    Ok(0)
}

/// Official `checkLuaWriteExhibition` for the frame's group id, loaded or not.
fn may_write(cx: &ScriptCx, key: &str) -> Result<(), ScriptError> {
    let group_id = cx.frame.group_id;
    let tags = block_group_tags(cx.world, cx.frame.scene, group_id);
    exhibition::check_lua_write(cx.world, key, group_id, tags).map_err(refused)
}

/// Official `findGroupInfoConfig`'s tags: the scene's block entry; a group without one has none.
fn block_group_tags(world: &World, scene: Entity, group_id: GroupId) -> &[u32] {
    let Some(scene_id) = world.get::<SceneRoot>(scene).map(|root| root.id) else {
        return &[];
    };
    let scripts = world.get_resource::<SceneScripts>();
    let groups = scripts.and_then(|scripts| scripts.0.get(&scene_id));
    let entry = groups.and_then(|groups| groups.entries.get(&group_id));

    entry.map_or(&[], |(_, entry)| entry.group_tags.as_slice())
}

/// Official `getOrCreateExhibitionTemporaryData`.
fn play_of(cx: &mut ScriptCx, param: &Table) -> Result<(PlayKey, Run), ScriptError> {
    let code = play_param(param, "play_type")?;
    match PlayType::from_code(code) {
        Some(PlayType::Challenge) => challenge_play(cx, param),
        Some(PlayType::Gallery) => gallery_play(cx, param),
        None => Err(bad_play(format!("play type {code}"))),
    }
}

/// `group_id` falls back to the frame's group; official `Scene::findGroup` never loads one.
fn challenge_play(cx: &mut ScriptCx, param: &Table) -> Result<(PlayKey, Run), ScriptError> {
    let group = match param.get::<Option<u32>>("group_id") {
        Ok(Some(group_id)) => cx.group_in_scene(GroupId(group_id))?,
        _ => cx.group()?,
    };

    let index = ChallengeIndex(play_param(param, "challenge_index")?);
    let slots = cx.world.get::<ChallengeSlots>(group);
    let challenge = slots.and_then(|slots| slots.get(index));
    let challenge = challenge.ok_or_else(|| bad_play(format!("no challenge {}", index.0)))?;
    let trans_no = challenge.trans_no.clone();

    let held = cx.world.get::<Group>(group);
    let held = held.ok_or_else(|| bad_play("the group is gone".to_owned()))?;

    let play = PlayKey::Challenge {
        scene_id: held.scene_id,
        group_id: held.key.group,
        index,
    };
    Ok((play, Run::Challenge { trans_no }))
}

fn gallery_play(cx: &ScriptCx, param: &Table) -> Result<(PlayKey, Run), ScriptError> {
    let gallery_id = GalleryId(play_param(param, "gallery_id")?);
    let gallery = gallery::find(cx.world, cx.frame.scene, gallery_id);
    let gallery = gallery.ok_or_else(|| bad_play(format!("no gallery {}", gallery_id.0)))?;

    let play = PlayKey::Gallery {
        scene: cx.frame.scene,
        gallery_id,
    };
    Ok((play, Run::Gallery(gallery)))
}

/// Official `getTableValue`: a missing or non-number field fails the call.
fn play_param(param: &Table, key: &'static str) -> Result<u32, ScriptError> {
    match param.get::<Option<u32>>(key) {
        Ok(Some(value)) => Ok(value),
        _ => Err(bad_play(format!("no {key}"))),
    }
}

fn scene_player(cx: &ScriptCx, uid: u32) -> Result<Entity, ScriptError> {
    let uid = Uid(uid);
    let player = player_standing(cx.world, uid, |presence| presence.scene == cx.frame.scene);
    player.ok_or(ScriptError::NoPlayer(uid))
}

/// Official `getPlayerPtrByExhibitionId`: by uid for a permanent series, else the scene player.
fn player_of_exhibition(cx: &ScriptCx, uid: u32, id: ExhibitionId) -> Result<Entity, ScriptError> {
    match exhibition::series_kind(cx.world, id) {
        None => Err(ScriptError::BadArgument {
            name: "exhibition",
            message: format!("exhibition {} has no series", id.0),
        }),
        Some(SeriesKind::Permanent) => {
            let player = cx.world.resource::<PlayerIndex>().get(Uid(uid));
            player.ok_or(ScriptError::NoPlayer(Uid(uid)))
        }
        Some(SeriesKind::Activity(_) | SeriesKind::Dungeon(_)) => scene_player(cx, uid),
    }
}

/// 062's `ExhibitionReads`: the dungeon of the scene the player stands in.
pub(crate) fn cur_dungeon(world: &World, player: Entity) -> Option<DungeonId> {
    let scene = world.get::<ScenePresence>(player)?.scene;
    world
        .get::<DungeonScene>(scene)
        .map(|dungeon| dungeon.def.id)
}

/// Official `onEnterScene` of a new instance: a creation or a restart, before the groups load.
pub(crate) fn on_dungeon_started(world: &mut World, started: &DungeonStarted) {
    for &uid in &started.players {
        if let Some(player) = world.resource::<PlayerIndex>().get(uid) {
            exhibition::on_dungeon_entered(world, player, started.dungeon_id);
        }
    }
}

/// Also a player joining a running instance; runs after the groups load, official's before.
pub(crate) fn on_entered_scene(world: &mut World, entered: &EnteredScene) {
    let Some(player) = world.resource::<PlayerIndex>().get(entered.uid) else {
        return;
    };
    let Some(dungeon) = cur_dungeon(world, player) else {
        return;
    };
    exhibition::on_dungeon_entered(world, player, dungeon);
}

pub(crate) fn on_challenge_started(world: &mut World, started: &ChallengeStarted) {
    let play = PlayKey::Challenge {
        scene_id: started.scene_id,
        group_id: started.group_id,
        index: started.index,
    };
    let trans_no = started.trans_no.clone();
    forget_earlier_runs(world, play, &Run::Challenge { trans_no });
}

pub(crate) fn on_gallery_started(world: &mut World, started: &GalleryStarted) {
    let play = PlayKey::Gallery {
        scene: started.scene,
        gallery_id: started.gallery_id,
    };
    forget_earlier_runs(world, play, &Run::Gallery(started.gallery));
}

/// Every earlier run's end event is handled by now, so what is left there ended with none.
fn forget_earlier_runs(world: &mut World, play: PlayKey, run: &Run) {
    let mut plays = world.resource_mut::<ExhibitionPlays>();
    plays
        .0
        .retain(|(held, held_run), _| *held != play || held_run == run);
}

/// Official `flushTemporaryData`: the end takes the whole run, landing it only on success.
pub(crate) fn on_challenge_finished(world: &mut World, finished: &ChallengeFinished) {
    let play = PlayKey::Challenge {
        scene_id: finished.scene_id,
        group_id: finished.group_id,
        index: finished.index,
    };
    let run = Run::Challenge {
        trans_no: finished.trans_no.clone(),
    };
    let Some(mut pending) = world
        .resource_mut::<ExhibitionPlays>()
        .0
        .remove(&(play, run))
    else {
        return;
    };

    if finished.result != ChallengeResult::Success {
        return;
    }

    for &uid in &finished.uids {
        let player = player_standing(world, uid, |presence| {
            presence.scene_id == finished.scene_id
        });
        if let Some(player) = player {
            pending.flush(world, uid, player);
        }
    }
}

/// One per gallery player, all with one result; official flushes the gallery's players only.
pub(crate) fn on_gallery_settled(world: &mut World, settled: &GallerySettled) {
    let play = PlayKey::Gallery {
        scene: settled.scene,
        gallery_id: settled.gallery_id,
    };
    let play = (play, Run::Gallery(settled.gallery));
    let Some(mut pending) = world.resource_mut::<ExhibitionPlays>().0.remove(&play) else {
        return;
    };

    if !settled.result.success {
        return;
    }

    let uid = settled.uid;
    let player = player_standing(world, uid, |presence| presence.scene == settled.scene);
    if let Some(player) = player {
        pending.flush(world, uid, player);
    }

    if !pending.is_empty() {
        world
            .resource_mut::<ExhibitionPlays>()
            .0
            .insert(play, pending);
    }
}

/// Official `Scene::findPlayer`: online, and standing where `here` says.
fn player_standing(
    world: &World,
    uid: Uid,
    here: impl Fn(&ScenePresence) -> bool,
) -> Option<Entity> {
    let player = world.resource::<PlayerIndex>().get(uid)?;
    let presence = world.get::<ScenePresence>(player)?;
    here(presence).then_some(player)
}

fn refused(refusal: ExhibitionRefusal) -> ScriptError {
    ScriptError::BadArgument {
        name: "exhibition",
        message: format!("{refusal:?}"),
    }
}

fn bad_play(message: String) -> ScriptError {
    ScriptError::BadArgument {
        name: "play_param",
        message,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_feature_activity::exhibition::ExhibitionValue;
    use open_shen_proto::game::EnterType;
    use open_shen_types::UnixMillis;
    use open_shen_world_group::api::find_group;
    use open_shen_world_group::challenge::{self, ChallengeId, ChallengeStarted};
    use open_shen_world_play::GalleryStarted;
    use open_shen_world_play::gallery::{GalleryResult, SettleDetail, StopReason};
    use open_shen_world_scene::kind::SceneKind;

    use super::*;
    use crate::testing::{
        BEGIN, FOREIGN_KEY, GALLERY, HOUR_MS, Harness, LEVEL_KEY, OTHER_DUNGEON, OWNER, TAGGED_KEY,
    };

    const LEVEL: u32 = 11_601_101;
    const TAGGED: u32 = 11_601_103;
    const FOREIGN: u32 = 11_601_104;
    const KAZUHA_GUIDE: u32 = 11_401_108;
    const BLITZ: u32 = 10_401_003;

    fn settled(harness: &Harness, success: bool) -> GallerySettled {
        let reason = if success {
            StopReason::LuaSuccess
        } else {
            StopReason::LuaFail
        };
        GallerySettled {
            scene: harness.scene,
            gallery: live_gallery(harness),
            gallery_id: GalleryId(GALLERY),
            uid: OWNER,
            result: GalleryResult {
                reason,
                success,
                score: 0,
                duration: std::time::Duration::ZERO,
                detail: SettleDetail::None,
            },
        }
    }

    fn begin_challenge(harness: &mut Harness) {
        let group = harness.group;
        let index = ChallengeIndex(4);
        challenge::begin(&mut harness.world, group, index, ChallengeId(1), vec![7, 1]).unwrap();
    }

    fn live_gallery(harness: &Harness) -> Entity {
        gallery::find(&harness.world, harness.scene, GalleryId(GALLERY)).unwrap()
    }

    fn live_trans_no(harness: &Harness) -> String {
        let slots = harness.world.get::<ChallengeSlots>(harness.group).unwrap();
        slots.get(ChallengeIndex(4)).unwrap().trans_no.clone()
    }

    fn started(harness: &Harness) -> ChallengeStarted {
        ChallengeStarted {
            scene_id: SceneId(3),
            group_id: GroupId(7),
            index: ChallengeIndex(4),
            challenge_id: ChallengeId(1),
            trans_no: live_trans_no(harness),
            uids: vec![OWNER],
        }
    }

    fn finished(harness: &Harness, result: ChallengeResult) -> ChallengeFinished {
        ChallengeFinished {
            scene_id: SceneId(3),
            group_id: GroupId(7),
            index: ChallengeIndex(4),
            challenge_id: ChallengeId(1),
            trans_no: live_trans_no(harness),
            result,
            time_cost_s: 1,
            left_time_s: 0,
            uids: vec![OWNER],
        }
    }

    /// The owner standing in `OTHER_DUNGEON`'s instance, holding replaceable 4 and accumulable 6.
    fn in_blitz_dungeon() -> Harness {
        let mut harness = Harness::new("");
        harness.put_dungeon(OTHER_DUNGEON);
        harness.enter_scene();
        let owner = harness.owner();
        let world = &mut harness.world;
        exhibition::add(world, owner, ExhibitionId(BLITZ), Replaceable, 4);
        exhibition::add(world, owner, ExhibitionId(BLITZ), Accumulable, 6);

        harness
    }

    #[test]
    fn entering_a_dungeon_scene_zeroes_its_series_replaceable_values() {
        let mut harness = in_blitz_dungeon();
        assert_eq!(harness.exhibition(BLITZ).replaceable, 4);

        harness.emit(EnteredScene {
            uid: OWNER,
            scene_id: SceneId(3),
            kind: SceneKind::Dungeon,
            owner_uid: OWNER,
            enter_type: EnterType::ENTER_DUNGEON,
        });

        assert_eq!(harness.exhibition(BLITZ).replaceable, 0);
        assert_eq!(harness.exhibition(BLITZ).accumulable, 6);
    }

    #[test]
    fn a_dungeon_restart_zeroes_its_series_replaceable_values_with_no_scene_entry() {
        let mut harness = in_blitz_dungeon();

        let scene = harness.scene;
        harness.emit(DungeonStarted {
            scene,
            dungeon_id: OTHER_DUNGEON,
            players: vec![OWNER],
        });

        assert_eq!(harness.exhibition(BLITZ).replaceable, 0);
        assert_eq!(harness.exhibition(BLITZ).accumulable, 6);
    }

    #[test]
    fn a_key_write_reaches_the_scene_player_and_reads_back_by_id() {
        let mut harness = Harness::new(&format!(
            "Record(context, ScriptLib.AddExhibitionReplaceableData(context, 1, '{LEVEL_KEY}', 5))
             Record(context, ScriptLib.AddExhibitionAccumulableData(context, 1, '{LEVEL_KEY}', 2))
             Record(context, ScriptLib.GetExhibitionReplaceableData(context, 1, {LEVEL}))
             Record(context, ScriptLib.GetExhibitionAccumulableData(context, 1, {LEVEL}))"
        ));
        harness.enter_scene();

        assert_eq!(harness.call(), ["0", "0", "5", "2"]);
        assert_eq!(harness.call(), ["0", "0", "10", "4"]);
    }

    #[test]
    fn a_key_write_is_minus_one_for_an_unknown_key_or_a_player_outside_the_scene() {
        let mut harness = Harness::new(&format!(
            "Record(context, ScriptLib.AddExhibitionReplaceableData(context, 1, 'Nope', 5))
             Record(context, ScriptLib.AddExhibitionReplaceableData(context, 1, '{LEVEL_KEY}', 5))
             Record(context, ScriptLib.ClearExhibitionReplaceableData(context, 1, '{LEVEL_KEY}'))
             Record(context, ScriptLib.GetExhibitionReplaceableData(context, 1, {LEVEL}))"
        ));
        assert_eq!(harness.call(), ["-1", "-1", "-1", "0"]);

        harness.enter_scene();

        assert_eq!(harness.call(), ["-1", "0", "0", "0"]);
    }

    #[test]
    fn a_key_write_clear_or_held_write_from_a_group_the_storage_row_lacks_is_minus_one() {
        let mut harness = Harness::new(&format!(
            "local play = {{play_type = ExhibitionPlayType.Gallery, gallery_id = {GALLERY}}}
             Record(context, ScriptLib.AddExhibitionReplaceableData(context, 1, '{FOREIGN_KEY}', 5))
             Record(context, ScriptLib.AddExhibitionAccumulableData(context, 1, '{TAGGED_KEY}', 2))
             Record(context, ScriptLib.ClearExhibitionReplaceableData(context, 1, '{FOREIGN_KEY}'))
             Record(context, ScriptLib.AddExhibitionAccumulableDataAfterSuccess(context, 1, '{FOREIGN_KEY}', 3, play))
             Record(context, ScriptLib.AddExhibitionAccumulableDataAfterSuccess(context, 1, '{TAGGED_KEY}', 3, play))
             Record(context, ScriptLib.GetExhibitionAccumulableData(context, 1, {TAGGED}))"
        ));
        harness.enter_scene();
        harness.start_gallery();

        assert_eq!(harness.call(), ["-1", "0", "-1", "-1", "0", "2"]);
        let succeeded = settled(&harness, true);
        harness.emit(succeeded);

        assert_eq!(harness.exhibition(TAGGED).accumulable, 5);
        assert_eq!(harness.exhibition(FOREIGN), ExhibitionValue::default());
    }

    #[test]
    fn clearing_a_key_zeroes_the_replaceable_value_only() {
        let mut harness = Harness::new(&format!(
            "ScriptLib.AddExhibitionReplaceableData(context, 1, '{LEVEL_KEY}', 5)
             ScriptLib.AddExhibitionAccumulableData(context, 1, '{LEVEL_KEY}', 2)
             Record(context, ScriptLib.ClearExhibitionReplaceableData(context, 1, '{LEVEL_KEY}'))
             Record(context, ScriptLib.ClearExhibitionReplaceableData(context, 1, 'Nope'))
             Record(context, ScriptLib.GetExhibitionReplaceableData(context, 1, {LEVEL}))
             Record(context, ScriptLib.GetExhibitionAccumulableData(context, 1, {LEVEL}))
             ScriptLib.AddExhibitionReplaceableDataById(context, 1, {LEVEL}, 3)
             Record(context, ScriptLib.ClearExhibitionReplaceableDataById(context, 1, {LEVEL}))
             Record(context, ScriptLib.GetExhibitionReplaceableData(context, 1, {LEVEL}))"
        ));
        harness.enter_scene();

        assert_eq!(harness.call(), ["0", "-1", "0", "2", "0", "0"]);
    }

    #[test]
    fn an_id_write_needs_a_recovered_series_and_lands_only_while_it_is_active() {
        let mut harness = Harness::new(&format!(
            "Record(context, ScriptLib.AddExhibitionReplaceableDataById(context, 1, {LEVEL}, 4))
             Record(context, ScriptLib.AddExhibitionAccumulableDataById(context, 1, 99999001, 4))
             Record(context, ScriptLib.AddExhibitionAccumulableDataById(context, 1, {KAZUHA_GUIDE}, 1))
             Record(context, ScriptLib.GetExhibitionReplaceableData(context, 1, {LEVEL}))
             Record(context, ScriptLib.GetExhibitionAccumulableData(context, 1, {KAZUHA_GUIDE}))"
        ));
        assert_eq!(harness.call(), ["0", "-1", "-1", "4", "0"]);

        harness.enter_scene();
        assert_eq!(harness.call(), ["0", "-1", "0", "8", "0"]);

        harness.schedule(BEGIN, UnixMillis(BEGIN.0 + 24 * HOUR_MS));

        assert_eq!(harness.call(), ["0", "-1", "0", "12", "1"]);
    }

    #[test]
    fn clearing_a_permanent_series_is_0_and_any_other_series_minus_one() {
        let mut harness = Harness::new(&format!(
            "ScriptLib.AddExhibitionReplaceableDataById(context, 1, {LEVEL}, 4)
             Record(context, ScriptLib.ClearPermanentSeriesExhibitionData(context, 1, 11601))
             Record(context, ScriptLib.ClearPermanentSeriesExhibitionData(context, 1, 11401))
             Record(context, ScriptLib.ClearPermanentSeriesExhibitionData(context, 1, 99999))
             Record(context, ScriptLib.GetExhibitionReplaceableData(context, 1, {LEVEL}))"
        ));
        assert_eq!(harness.call(), ["-1", "-1", "-1", "4"]);

        harness.enter_scene();

        assert_eq!(harness.call(), ["0", "-1", "-1", "0"]);
    }

    #[test]
    fn a_read_for_a_player_outside_the_world_is_0() {
        let mut harness = Harness::new(&format!(
            "ScriptLib.AddExhibitionReplaceableDataById(context, 1, {LEVEL}, 4)
             Record(context, ScriptLib.GetExhibitionReplaceableData(context, 2, {LEVEL}))
             Record(context, ScriptLib.GetExhibitionAccumulableData(context, 2, {LEVEL}))"
        ));

        assert_eq!(harness.call(), ["0", "0"]);
    }

    #[test]
    fn after_success_writes_land_on_a_successful_gallery_settle_only() {
        let mut harness = Harness::new(&format!(
            "local play = {{play_type = ExhibitionPlayType.Gallery, gallery_id = {GALLERY}}}
             Record(context, ScriptLib.AddExhibitionReplaceableDataAfterSuccess(context, 1, '{LEVEL_KEY}', 3, play))
             Record(context, ScriptLib.AddExhibitionAccumulableDataAfterSuccess(context, 1, '{LEVEL_KEY}', 1, play))
             Record(context, ScriptLib.GetExhibitionReplaceableData(context, 1, {LEVEL}))"
        ));
        harness.enter_scene();
        harness.start_gallery();

        assert_eq!(harness.call(), ["0", "0", "0"]);
        let failed = settled(&harness, false);
        harness.emit(failed);
        assert_eq!(harness.call(), ["0", "0", "0"]);

        let succeeded = settled(&harness, true);
        harness.emit(succeeded);

        assert_eq!(harness.call(), ["0", "0", "3"]);
        assert_eq!(harness.exhibition(LEVEL).accumulable, 1);
    }

    #[test]
    fn after_success_writes_land_on_a_successful_challenge_finish_only() {
        let mut harness = Harness::new(&format!(
            "Record(context, ScriptLib.AddExhibitionReplaceableDataAfterSuccess(context, 1, '{LEVEL_KEY}', 3,
                 {{play_type = ExhibitionPlayType.Challenge, challenge_index = 4}}))"
        ));
        harness.enter_scene();
        begin_challenge(&mut harness);

        assert_eq!(harness.call(), ["0"]);
        harness.emit(finished(&harness, ChallengeResult::Fail));
        harness.emit(finished(&harness, ChallengeResult::Success));
        assert_eq!(harness.exhibition(LEVEL).replaceable, 0);

        harness.call();
        harness.emit(started(&harness));
        harness.emit(finished(&harness, ChallengeResult::Success));

        assert_eq!(harness.exhibition(LEVEL).replaceable, 3);
    }

    #[test]
    fn a_play_start_after_a_held_write_keeps_it() {
        let mut harness = Harness::new(&format!(
            "ScriptLib.AddExhibitionReplaceableDataAfterSuccess(context, 1, '{LEVEL_KEY}', 3,
                 {{play_type = ExhibitionPlayType.Gallery, gallery_id = {GALLERY}}})"
        ));
        harness.enter_scene();
        harness.start_gallery();

        harness.call();
        let started = GalleryStarted {
            scene: harness.scene,
            gallery: live_gallery(&harness),
            gallery_id: GalleryId(GALLERY),
            owner: OWNER,
            players: vec![OWNER],
        };
        harness.emit(started);
        let succeeded = settled(&harness, true);
        harness.emit(succeeded);

        assert_eq!(harness.exhibition(LEVEL).replaceable, 3);
    }

    #[test]
    fn a_held_uid_outside_the_play_scene_is_not_flushed() {
        let mut harness = Harness::new(&format!(
            "ScriptLib.AddExhibitionReplaceableDataAfterSuccess(context, 1, '{LEVEL_KEY}', 3,
                 {{play_type = ExhibitionPlayType.Gallery, gallery_id = {GALLERY}}})
             ScriptLib.AddExhibitionAccumulableDataAfterSuccess(context, 1, '{LEVEL_KEY}', 2,
                 {{play_type = ExhibitionPlayType.Challenge, challenge_index = 4}})"
        ));
        harness.enter_scene();
        harness.start_gallery();
        begin_challenge(&mut harness);
        harness.call();

        harness.leave_scene();
        let succeeded = settled(&harness, true);
        harness.emit(succeeded);
        harness.emit(finished(&harness, ChallengeResult::Success));

        assert_eq!(harness.exhibition(LEVEL), ExhibitionValue::default());
    }

    #[test]
    fn after_success_is_minus_one_for_a_bad_play_param_or_a_missing_play() {
        let mut harness = Harness::new(&format!(
            "local function add(play)
                 Record(context, ScriptLib.AddExhibitionReplaceableDataAfterSuccess(context, 1, '{LEVEL_KEY}', 1, play))
             end
             Record(context, ScriptLib.AddExhibitionReplaceableDataAfterSuccess(context, 1, 'Nope', 1,
                 {{play_type = 1, gallery_id = {GALLERY}}}))
             add({{gallery_id = {GALLERY}}})
             add({{play_type = 2}})
             add({{play_type = 1}})
             add({{play_type = 1, gallery_id = {GALLERY} + 1}})
             add({{play_type = 0}})
             add({{play_type = 0, challenge_index = 9}})
             add({{play_type = 0, challenge_index = 4, group_id = 8}})
             add({{play_type = 0, challenge_index = 4, group_id = 7}})"
        ));
        harness.enter_scene();
        harness.start_gallery();
        begin_challenge(&mut harness);

        assert_eq!(
            harness.call(),
            ["-1", "-1", "-1", "-1", "-1", "-1", "-1", "-1", "0"]
        );
        assert!(find_group(&harness.world, harness.scene, GroupId(8)).is_none());
    }

    #[test]
    fn a_run_begun_by_the_fail_handler_keeps_its_held_writes() {
        let mut harness = Harness::new(&format!(
            "if evt.param1 == 1 then
                 ScriptLib.ActiveChallenge(context, 4, 1, 7, 1, 0, 0)
             end
             ScriptLib.AddExhibitionReplaceableDataAfterSuccess(context, 1, '{LEVEL_KEY}',
                 evt.param1 == 1 and 5 or 3, {{play_type = ExhibitionPlayType.Challenge, challenge_index = 4}})"
        ));
        harness.enter_scene();
        begin_challenge(&mut harness);
        harness.call();

        let (group, index) = (harness.group, ChallengeIndex(4));
        challenge::stop(&mut harness.world, group, index, false).unwrap();
        harness.settle();
        harness.emit(finished(&harness, ChallengeResult::Success));

        assert_eq!(harness.exhibition(LEVEL).replaceable, 5);
    }

    #[test]
    fn a_play_ended_with_no_event_leaves_nothing_for_the_next_run() {
        let mut harness = Harness::new(&format!(
            "ScriptLib.AddExhibitionReplaceableDataAfterSuccess(context, 1, '{LEVEL_KEY}', 3,
                 {{play_type = ExhibitionPlayType.Challenge, challenge_index = 4}})"
        ));
        harness.enter_scene();
        begin_challenge(&mut harness);
        harness.call();

        harness.reload_group();
        begin_challenge(&mut harness);
        harness.settle();
        assert!(harness.world.resource::<ExhibitionPlays>().0.is_empty());
        harness.emit(finished(&harness, ChallengeResult::Success));

        assert_eq!(harness.exhibition(LEVEL).replaceable, 0);
    }

    #[test]
    fn a_gallery_settle_flushes_only_the_settled_player() {
        let mut harness = Harness::new(&format!(
            "ScriptLib.AddExhibitionReplaceableDataAfterSuccess(context, 1, '{LEVEL_KEY}', 3,
                 {{play_type = ExhibitionPlayType.Gallery, gallery_id = {GALLERY}}})"
        ));
        harness.enter_scene();
        harness.start_gallery();
        harness.call();

        let guest = GallerySettled {
            uid: Uid(2),
            ..settled(&harness, true)
        };
        harness.emit(guest);
        assert_eq!(harness.exhibition(LEVEL).replaceable, 0);
        let owner = settled(&harness, true);
        harness.emit(owner);

        assert_eq!(harness.exhibition(LEVEL).replaceable, 3);
    }

    #[test]
    fn after_success_is_minus_one_once_the_play_holds_1000_uids() {
        let mut harness = Harness::new(&format!(
            "local play = {{play_type = ExhibitionPlayType.Gallery, gallery_id = {GALLERY}}}
             for uid = 2, 1000 do
                 ScriptLib.AddExhibitionReplaceableDataAfterSuccess(context, uid, '{LEVEL_KEY}', 1, play)
             end
             Record(context, ScriptLib.AddExhibitionReplaceableDataAfterSuccess(context, 1, '{LEVEL_KEY}', 1, play))
             Record(context, ScriptLib.AddExhibitionReplaceableDataAfterSuccess(context, 1, '{LEVEL_KEY}', 1, play))
             Record(context, ScriptLib.AddExhibitionReplaceableDataAfterSuccess(context, 1001, '{LEVEL_KEY}', 1, play))"
        ));
        harness.enter_scene();
        harness.start_gallery();

        assert_eq!(harness.call(), ["0", "-1", "-1"]);
    }
}
