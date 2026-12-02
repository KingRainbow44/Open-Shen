//! Official `MusicGameActivity` without its plays and UGC: unlocked songs and the all-levels cond.

use open_shen_ecs::prelude::*;
use open_shen_player_watcher as watcher;
use open_shen_proto::game::activity_info::Detail;
use open_shen_proto::game::{MusicGameActivityDetailInfo, MusicGameRecord};
use open_shen_resources::{
    ActivityCondItem, NewActivityCondType, NewActivityType, ResourcePack, TypeName,
    WatcherTriggerType,
};
use tracing::debug;

use crate::cond_exec::{CondAction, met_actions};
use crate::ids::ActivityId;
use crate::info::send_info;
use crate::kind::ActivityKind;
use crate::proto::{MusicGameDetailBin, MusicGameRecordBin};
use crate::record::{Activities, read_detail, write_detail};

pub(crate) const KIND: ActivityKind = ActivityKind {
    on_login: unlock_held,
    cond: all_levels_cond,
    on_watcher_finished,
    detail,
    ..ActivityKind::base(NewActivityType::MusicGame)
};

/// Official `UNLOCK_MUSIC_BY_MUSIC_GAME_ACTIVITY`: every level of the song unlocked, then the info.
pub(crate) fn unlock_music(world: &mut World, player: Entity, activity: ActivityId, music: u32) {
    let data = world.resource::<GameData>().0.clone();
    let Some(song) = data.activity().music_infos.get(music) else {
        return debug!("music {music} has no row, nothing unlocked");
    };
    let Some(mut saved) = read_detail::<MusicGameDetailBin>(world, player, activity) else {
        return;
    };

    // The 7.2 rows pad the level list with 0.
    for &level in song.level_id.iter().filter(|&&level| level != 0) {
        saved.records.entry(level).or_default().is_unlock = true;
    }
    write_detail(world, player, activity, &saved);
    send_info(world, player, activity);
}

/// Not official: a record opened before its songs were saved unlocks those its met conds name.
fn unlock_held(world: &mut World, player: Entity, activity: ActivityId) {
    let held = read_detail::<MusicGameDetailBin>(world, player, activity);
    if held.is_none_or(|saved| !saved.records.is_empty()) {
        return;
    }

    for action in met_actions(world, player, activity) {
        if let CondAction::UnlockMusic(music) = action {
            unlock_music(world, player, activity, music);
        }
    }
}

/// Official `checkCondIsMeet`'s `FINISH_MUSIC_GAME_ALL_LEVEL`.
fn all_levels_cond(
    world: &World,
    player: Entity,
    activity: ActivityId,
    item: &ActivityCondItem,
) -> Option<bool> {
    if item.cond_type != TypeName::Known(NewActivityCondType::FinishMusicGameAllLevel) {
        return None;
    }

    let saved = read_detail::<MusicGameDetailBin>(world, player, activity).unwrap_or_default();
    Some(saved.all_cond_levels_finished)
}

/// Official `onWatcherFinish`.
fn on_watcher_finished(world: &mut World, player: Entity, activity: ActivityId, watcher: u32) {
    let data = world.resource::<GameData>().0.clone();
    let finished = |world: &World, id: u32| {
        let record = world
            .get::<Activities>(player)
            .and_then(|all| all.get(activity));
        record.is_some_and(|record| record.finished_watchers.contains(&id))
    };

    if let Some(easier) = easier_watcher(&data, watcher) {
        if !finished(world, easier) && reaches_score(&data, easier) {
            watcher::add_raw(world, player, easier, 1);
        }
        return;
    }

    let Some(mut saved) = read_detail::<MusicGameDetailBin>(world, player, activity) else {
        return;
    };
    if saved.all_cond_levels_finished {
        return;
    }
    let cond_watchers = cond_watchers(&data, activity);
    // Official's set never holds a watcher of 5050's, so its flag never sets.
    if !cond_watchers.is_empty() && cond_watchers.iter().all(|&id| finished(world, id)) {
        saved.all_cond_levels_finished = true;
        write_detail(world, player, activity, &saved);
    }
}

/// Official `findPreWatcherIdByWatcherId`: the watcher before it in its song's list.
fn easier_watcher(data: &ResourcePack, watcher: u32) -> Option<u32> {
    let mut songs = data.activity().music_infos.iter();
    songs.find_map(|song| {
        let at = song.watcher_list.iter().position(|&id| id == watcher)?;
        at.checked_sub(1).map(|before| song.watcher_list[before])
    })
}

fn reaches_score(data: &ResourcePack, watcher: u32) -> bool {
    let reach = TypeName::Known(WatcherTriggerType::FleurFairMusicGameReachScore);
    let row = data.activity().watchers.get(watcher);
    row.is_some_and(|row| row.trigger_config.trigger == reach)
}

/// Official's every song's first watcher, cut to the activity's songs: 3.4 held only 5072's.
fn cond_watchers(data: &ResourcePack, activity: ActivityId) -> Vec<u32> {
    let Some(row) = data.activity().activities.get(activity.0) else {
        return Vec::new();
    };
    let songs = data.activity().music_infos.iter();
    let firsts = songs.filter_map(|song| song.watcher_list.first().copied());

    firsts
        .filter(|first| row.watchers.contains(first))
        .collect()
}

/// Official `toClient`: every record, by music basic id.
fn detail(world: &World, player: Entity, activity: ActivityId) -> Option<Detail> {
    let saved = read_detail::<MusicGameDetailBin>(world, player, activity)?;
    let record = |saved: &MusicGameRecordBin| MusicGameRecord {
        max_score: saved.max_score,
        max_combo: saved.max_combo,
        is_unlock: saved.is_unlock,
        ..MusicGameRecord::default()
    };
    let music_game_record_map = saved
        .records
        .iter()
        .map(|(&level, saved)| (level, record(saved)))
        .collect();

    Some(Detail::MusicGameInfo(MusicGameActivityDetailInfo {
        music_game_record_map,
        ..MusicGameActivityDetailInfo::default()
    }))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_player_watcher::{WatcherId, WatcherKind};
    use open_shen_proto::game::ActivityInfoNotify;
    use open_shen_resources::{
        ActivityCondExec, ActivityCondRow, ActivityWatcherRow, MusicInfoRow, NewActivityActionType,
        NewActivityRow, Table, TriggerConfig,
    };

    use super::*;
    use crate::cond::update_conds;
    use crate::record::CondState;
    use crate::testing::*;

    const MUSIC_GAME: u32 = 5050;
    /// Song 1's watchers, easy to hard; easy is its cond watcher.
    const SONG_ONE: [u32; 3] = [15_050_001, 15_050_002, 15_050_003];
    const SONG_TWO: [u32; 3] = [15_050_004, 15_050_005, 15_050_006];
    /// Another activity's song; its first watcher is no cond watcher of this one.
    const OTHER_SONG: u32 = 12_020_101;
    const ALL_LEVELS_COND: u32 = 5_050_011;
    /// Its watcher is in no song's list, as 5050's are in 7.2.
    const UNLISTED: u32 = 5051;
    const UNLISTED_WATCHER: u32 = 15_051_001;

    fn reach_score(id: u32) -> ActivityWatcherRow {
        let mut params: [Box<str>; 5] = Default::default();
        params[0] = "1".into();
        ActivityWatcherRow {
            id,
            trigger_config: TriggerConfig {
                trigger: TypeName::Known(WatcherTriggerType::FleurFairMusicGameReachScore),
                params,
            },
            progress: 1,
            ..ActivityWatcherRow::default()
        }
    }

    fn song(music_id: u32, level_id: Vec<u32>, watcher_list: Vec<u32>) -> MusicInfoRow {
        MusicInfoRow {
            music_id,
            level_id,
            watcher_list,
        }
    }

    fn music_row(activity_id: u32, watchers: Vec<u32>) -> NewActivityRow {
        NewActivityRow {
            activity_id,
            activity_type: TypeName::Known(NewActivityType::MusicGame),
            watchers,
            ..NewActivityRow::default()
        }
    }

    fn pack() -> ResourcePack {
        pack_unlocking_on("7")
    }

    /// The day `day` cond unlocks song 1.
    fn pack_unlocking_on(day: &str) -> ResourcePack {
        let mut tables = activity_tables();
        let mut activities: Vec<NewActivityRow> = tables.activities.iter().cloned().collect();
        activities.push(music_row(
            MUSIC_GAME,
            SONG_ONE.into_iter().chain(SONG_TWO).collect(),
        ));
        activities.push(music_row(UNLISTED, vec![UNLISTED_WATCHER]));
        tables.activities = Table::from_rows("activities", activities).unwrap();
        let mut watchers: Vec<ActivityWatcherRow> = tables.watchers.iter().cloned().collect();
        let listed = SONG_ONE.into_iter().chain(SONG_TWO);
        watchers.extend(listed.chain([UNLISTED_WATCHER]).map(reach_score));
        tables.watchers = Table::from_rows("watchers", watchers).unwrap();
        let songs = vec![
            song(1, vec![1, 2, 3, 0], SONG_ONE.to_vec()),
            song(2, vec![4, 5, 6, 0], SONG_TWO.to_vec()),
            song(8, vec![22, 23, 24, 0], vec![OTHER_SONG]),
        ];
        tables.music_infos = Table::from_rows("music infos", songs).unwrap();
        add_cond(
            &mut tables,
            MUSIC_GAME,
            ActivityCondRow {
                cond_id: ALL_LEVELS_COND,
                items: vec![cond_item(NewActivityCondType::FinishMusicGameAllLevel, &[])],
                ..ActivityCondRow::default()
            },
        );
        let unlock = ActivityCondRow {
            cond_id: 5_050_001,
            items: vec![cond_item(NewActivityCondType::DaysGreatEqual, &[day])],
            meet_exec: vec![ActivityCondExec {
                exec_type: TypeName::Known(NewActivityActionType::UnlockMusicByMusicGameActivity),
                param: vec!["1".to_owned()],
            }],
            ..ActivityCondRow::default()
        };
        add_cond(&mut tables, MUSIC_GAME, unlock);
        let mut pack = test_pack();
        pack.set_activity(tables);
        pack
    }

    fn finish(harness: &mut Harness, id: u32) {
        let player = harness.player;
        watcher::finish(
            &mut harness.world,
            player,
            WatcherId::new(WatcherKind::Activity, id),
        );
        harness.settle();
    }

    fn records(harness: &Harness) -> MusicGameActivityDetailInfo {
        let Some(Detail::MusicGameInfo(info)) =
            detail(&harness.world, harness.player, ActivityId(MUSIC_GAME))
        else {
            panic!("no music game detail");
        };
        info
    }

    #[test]
    fn an_unlocked_song_unlocks_each_of_its_levels_and_resends_the_info() {
        let mut harness = Harness::open_in(MUSIC_GAME, pack());
        let player = harness.player;

        unlock_music(&mut harness.world, player, ActivityId(MUSIC_GAME), 1);
        harness.settle();

        let notifies = harness.sent_of::<ActivityInfoNotify>();
        let unlocked = MusicGameRecord {
            is_unlock: true,
            ..MusicGameRecord::default()
        };
        let levels: BTreeMap<u32, MusicGameRecord> = records(&harness)
            .music_game_record_map
            .into_iter()
            .collect();
        assert_eq!(notifies.len(), 1);
        assert_eq!(
            levels,
            BTreeMap::from([(1, unlocked.clone()), (2, unlocked.clone()), (3, unlocked)])
        );
    }

    #[test]
    fn a_song_without_a_row_unlocks_nothing() {
        let mut harness = Harness::open_in(MUSIC_GAME, pack());
        let player = harness.player;

        unlock_music(&mut harness.world, player, ActivityId(MUSIC_GAME), 99);
        harness.settle();

        assert!(harness.sent_of::<ActivityInfoNotify>().is_empty());
        assert!(records(&harness).music_game_record_map.is_empty());
    }

    #[test]
    fn a_finished_harder_watcher_steps_its_unfinished_easier_one() {
        let mut harness = Harness::open_in(MUSIC_GAME, pack());

        finish(&mut harness, SONG_ONE[2]);

        let record = harness.record(MUSIC_GAME);
        assert!(record.finished_watchers.contains(&SONG_ONE[1]));
        assert!(record.finished_watchers.contains(&SONG_ONE[0]));
    }

    #[test]
    fn the_all_levels_cond_meets_once_every_listed_songs_first_watcher_finished() {
        let mut harness = Harness::open_in(MUSIC_GAME, pack());
        let player = harness.player;

        finish(&mut harness, SONG_ONE[0]);
        update_conds(&mut harness.world, player);
        harness.settle();
        let after_one = harness.record(MUSIC_GAME).conds_in(CondState::Met);
        finish(&mut harness, SONG_TWO[0]);

        assert!(!after_one.contains(&ALL_LEVELS_COND));
        let met = harness.record(MUSIC_GAME).conds_in(CondState::Met);
        assert!(met.contains(&ALL_LEVELS_COND));
    }

    #[test]
    fn an_activity_listing_no_songs_watcher_never_finishes_all_levels() {
        let mut harness = Harness::open_in(UNLISTED, pack());
        let player = harness.player;

        finish(&mut harness, UNLISTED_WATCHER);

        let saved = read_detail::<MusicGameDetailBin>(&harness.world, player, ActivityId(UNLISTED));
        assert!(!saved.unwrap().all_cond_levels_finished);
    }

    #[test]
    fn a_record_held_from_before_its_songs_unlocks_those_its_met_conds_name_at_login() {
        let mut harness = Harness::open_in(MUSIC_GAME, pack_unlocking_on("1"));
        harness.clear_detail(MUSIC_GAME);

        harness.relog();

        let mut levels: Vec<u32> = records(&harness)
            .music_game_record_map
            .into_iter()
            .filter(|(_, record)| record.is_unlock)
            .map(|(level, _)| level)
            .collect();
        levels.sort_unstable();
        assert_eq!(levels, [1, 2, 3]);
    }
}
