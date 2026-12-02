//! Official `PlayerMpPlayComp` over 071's records: the groups, the activity execs, the GM.

use open_shen_ecs::prelude::*;
#[cfg(feature = "feature-activity")]
use open_shen_feature_activity::mp_play::{MpPlayChange, ToggleMpPlay};
use open_shen_feature_match::play::{
    MpPlayRefusal, PlayRecord, PlayRecords, close_mp_play, open_mp_play,
};
use open_shen_world_gadget::play::MpPlayRead;
#[cfg(feature = "feature-activity")]
use tracing::warn;

use super::scene_play::{entry, entry_of, load, unload};
use crate::login::{LoginInfo, LoginKind};

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| world.insert_resource(MpPlayRead(owner_open_play)));
    r.on_player(PlayerPhase::Login, reload_groups);
}

#[cfg(feature = "feature-activity")]
pub(super) fn register_activity(r: &mut Registrar) {
    r.on_intent(toggle_by_activity);
}

/// Official `execAction`'s `OPEN_MP_PLAY` and `CLOSE_MP_PLAY`, which only log a refusal.
#[cfg(feature = "feature-activity")]
fn toggle_by_activity(world: &mut World, intent: ToggleMpPlay) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };

    let done = match intent.change {
        MpPlayChange::Open => open(world, player, intent.play_id),
        MpPlayChange::Close => close(world, player, intent.play_id),
    };
    if let Err(error) = done {
        warn!("{intent:?} refused: {error}");
    }
}

/// Official `openMpPlay` then `BaseMpPlay::open`, which loads the entry's groups.
pub(crate) fn open(world: &mut World, player: Entity, play_id: u32) -> Result<(), String> {
    let uid = world.get::<PlayerUid>(player).ok_or("no player here")?.0;
    let play_type = world
        .resource::<GameData>()
        .0
        .dungeon()
        .mp_play_matches
        .get(play_id)
        .map(|row| row.play_type)
        .ok_or_else(|| format!("no mp play match row {play_id}"))?;
    let entry = entry_of(world, play_id).ok_or_else(|| format!("no entry for {play_id}"))?;

    let record = PlayRecord {
        entry_id: entry.entry_id,
        play_type,
        ..PlayRecord::default()
    };
    open_mp_play(world, player, play_id, record).map_err(refusal_text)?;
    load(world, uid, &entry.group_list, entry.revise_id);
    Ok(())
}

/// Official `closeMpPlay`; a play closed already keeps its groups as they are.
pub(crate) fn close(world: &mut World, player: Entity, play_id: u32) -> Result<(), String> {
    let uid = world.get::<PlayerUid>(player).ok_or("no player here")?.0;
    let Some(entry_id) = close_mp_play(world, player, play_id).map_err(refusal_text)? else {
        return Ok(());
    };
    let entry = entry(world, entry_id).ok_or_else(|| format!("no entry {entry_id}"))?;

    unload(world, uid, &entry.group_list);
    Ok(())
}

fn refusal_text(refusal: MpPlayRefusal) -> String {
    match refusal {
        MpPlayRefusal::TypeStillOpen(open) => format!("mp play {open} of its type is still open"),
        MpPlayRefusal::NoSuchPlay => "no such mp play".to_owned(),
    }
}

/// Official `BaseMpPlay::onLogin` for each open play, a relogin skipped.
fn reload_groups(world: &mut World, player: Entity) {
    let relogin = world
        .get::<LoginInfo>(player)
        .is_some_and(|info| info.kind == LoginKind::Relogin);
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    if relogin {
        return;
    }

    let open: Vec<u32> = world
        .get::<PlayRecords>(player)
        .into_iter()
        .flat_map(|records| records.mp_plays.values())
        .filter(|record| !record.closed)
        .map(|record| record.entry_id)
        .collect();
    for entry_id in open {
        if let Some(entry) = entry(world, entry_id) {
            load(world, uid, &entry.group_list, entry.revise_id);
        }
    }
}

/// The world owner's open play with a `prepare_end_time` of 0: no play here prepares yet.
fn owner_open_play(world: &World, _scene: Entity, play_id: u32) -> Option<u32> {
    let owner = world.resource::<WorldOwner>().uid;
    let player = world.resource::<PlayerIndex>().get(owner)?;
    let record = world.get::<PlayRecords>(player)?.mp_plays.get(&play_id)?;

    (!record.closed).then_some(0)
}
