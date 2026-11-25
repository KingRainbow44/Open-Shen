//! World challenge and boss unlocks, official `tryUnlockWorldChallenge` and its boss siblings.

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::is_open;
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_quest::event::ParentQuestStateChanged;
use open_shen_player_quest::state::ParentQuestState;
use open_shen_proto::game::{GCGBossChallengeUpdateNotify, GCGWorldChallengeUnlockNotify};
use open_shen_resources::{GcgBossLevelRow, GcgTables};
use open_shen_types::{MainQuestId, Uid};
use tracing::warn;

use crate::challenge::{FINISH_LEVEL_CHALLENGE, is_unlocked};
use crate::login::boss_data;
use crate::model::{GameId, GcgChallenges, GcgProgress};
use crate::progress::parent_finished;

/// Official `OPEN_STATE_GCG_WORLD_CHALLENGE`; no world challenge unlocks before it.
pub(crate) const WORLD_CHALLENGE_OPEN_STATE: OpenStateId = OpenStateId(3307);
/// Official `OPEN_STATE_GCG_BOSS_CHALLENGE`; no boss unlocks before it.
pub(crate) const BOSS_CHALLENGE_OPEN_STATE: OpenStateId = OpenStateId(3306);

const UNLOCK_QUEST: &str = "GCG_LEVEL_UNLOCK_QUEST";

/// What a world or boss row's `unlockCond` reads.
pub(crate) struct UnlockView<'a> {
    pub progress: &'a GcgProgress,
    pub quest_done: &'a dyn Fn(MainQuestId) -> bool,
}

/// Official `checkLevelUnlockCondIsMeet`; the 7.2 rows leave a condition-free `unlockCond` out.
fn cond_met(cond: &str, param: u32, view: &UnlockView<'_>) -> bool {
    match cond {
        "" | "GCG_LEVEL_UNLOCK_NONE" => true,
        "GCG_LEVEL_UNLOCK_LEVEL" => param <= view.progress.level,
        UNLOCK_QUEST => (view.quest_done)(MainQuestId(param)),
        other => {
            warn!("no check for unlock cond {other}, nothing unlocks on it");
            false
        }
    }
}

/// Official `tryUnlockWorldChallenge`; returns the world level ids it unlocked.
pub(crate) fn unlock_world(
    ch: &mut GcgChallenges,
    tables: &GcgTables,
    view: &UnlockView<'_>,
) -> Vec<u32> {
    let mut unlocked = Vec::new();
    for row in tables.world_levels.iter() {
        if ch.world_unlocked.contains(&row.id)
            || !cond_met(&row.unlock_cond, row.unlock_param, view)
        {
            continue;
        }
        ch.world_unlocked.insert(row.id);
        unlocked.push(row.id);
    }

    unlocked
}

/// Official `tryUnlockBossChallenge`: bosses whose `unlockCond` holds, with their startable levels.
pub(crate) fn unlock_bosses(
    ch: &mut GcgChallenges,
    tables: &GcgTables,
    view: &UnlockView<'_>,
) -> Vec<u32> {
    let mut unlocked = Vec::new();
    for row in tables.boss_levels.iter() {
        if ch.boss_unlocked.contains_key(&row.id)
            || !cond_met(&row.unlock_cond, row.unlock_param, view)
        {
            continue;
        }
        unlock_boss(ch, row, tables, view.progress);
        unlocked.push(row.id);
    }

    unlocked
}

/// Official `tryUnlockBossLevel`: unlocked bosses gain the levels that can start now.
pub(crate) fn unlock_boss_levels(
    ch: &mut GcgChallenges,
    tables: &GcgTables,
    progress: &GcgProgress,
) -> Vec<u32> {
    let mut changed = Vec::new();
    for row in tables.boss_levels.iter() {
        if ch.boss_unlocked.contains_key(&row.id) && unlock_boss(ch, row, tables, progress) {
            changed.push(row.id);
        }
    }

    changed
}

/// Official `unlockBossChallenge`; true when the boss is new or gained a level.
fn unlock_boss(
    ch: &mut GcgChallenges,
    row: &GcgBossLevelRow,
    tables: &GcgTables,
    progress: &GcgProgress,
) -> bool {
    let startable: Vec<GameId> = [row.normal_level_id, row.hard_level_id]
        .into_iter()
        .map(GameId)
        .filter(|level| can_start(ch, tables, progress, *level))
        .collect();

    let is_new = !ch.boss_unlocked.contains_key(&row.id);
    let levels = ch.boss_unlocked.entry(row.id).or_default();
    let mut changed = is_new;
    for level in startable {
        changed |= levels.insert(level);
    }

    changed
}

/// Official `isLevelCanStart`: a level without a reward row never starts.
pub(crate) fn can_start(
    ch: &GcgChallenges,
    tables: &GcgTables,
    progress: &GcgProgress,
    level: GameId,
) -> bool {
    let row = tables.game_rewards.get(level.0);

    row.is_some_and(|row| is_unlocked(row, progress, ch))
}

/// Official `is*ChallengeUnlockLevel`: a `FINISH_LEVEL_CHALLENGE` of one of `levels` names `won`.
pub(crate) fn named_by_finish_cond(tables: &GcgTables, levels: &[u32], won: GameId) -> bool {
    let rows = levels
        .iter()
        .filter_map(|level| tables.game_rewards.get(*level));
    let mut conds = rows.flat_map(|row| &row.cond_list);

    conds.any(|cond| {
        cond.cond_type == FINISH_LEVEL_CHALLENGE && cond.param_list.first() == Some(&won.0)
    })
}

fn world_level_ids(tables: &GcgTables) -> Vec<u32> {
    tables.world_levels.iter().map(|row| row.level_id).collect()
}

fn boss_level_ids(tables: &GcgTables) -> Vec<u32> {
    let levels = tables.boss_levels.iter();

    levels
        .flat_map(|row| [row.normal_level_id, row.hard_level_id])
        .collect()
}

/// Runs `change` on a copy of the player's challenges, kept only when it changed something.
fn update(
    world: &mut World,
    player: Entity,
    change: impl FnOnce(&mut GcgChallenges, &GcgTables, &UnlockView<'_>) -> Vec<u32>,
) -> Vec<u32> {
    let data = world.resource::<GameData>().0.clone();
    let progress = world
        .get::<GcgProgress>(player)
        .cloned()
        .unwrap_or_default();
    let mut ch = world
        .get::<GcgChallenges>(player)
        .cloned()
        .unwrap_or_default();

    let quest_done = |main| parent_finished(world, player, main);
    let view = UnlockView {
        progress: &progress,
        quest_done: &quest_done,
    };
    let changed = change(&mut ch, data.gcg(), &view);

    if !changed.is_empty() {
        world.entity_mut(player).insert(ch);
    }

    changed
}

fn try_unlock_world(world: &mut World, player: Entity) -> Vec<u32> {
    if !is_open(world, player, WORLD_CHALLENGE_OPEN_STATE) {
        return Vec::new();
    }
    update(world, player, unlock_world)
}

/// Official `notifyWorldChallengeUnlock`, sent only when something unlocked.
fn notify_worlds(world: &mut World, uid: Uid, ids: Vec<u32>) {
    if ids.is_empty() {
        return;
    }
    let notify = GCGWorldChallengeUnlockNotify {
        unlock_id_list: ids,
        ..GCGWorldChallengeUnlockNotify::default()
    };
    send(world, Recipient::Player(uid), notify);
}

fn try_unlock_bosses(world: &mut World, player: Entity) -> Vec<u32> {
    if !is_open(world, player, BOSS_CHALLENGE_OPEN_STATE) {
        return Vec::new();
    }

    update(world, player, unlock_bosses)
}

/// `GCGBossChallengeUpdateNotify` per changed boss.
fn notify_bosses(world: &mut World, player: Entity, uid: Uid, bosses: &[u32]) {
    let Some(ch) = world.get::<GcgChallenges>(player) else {
        return;
    };
    let notifies: Vec<GCGBossChallengeUpdateNotify> = bosses
        .iter()
        .filter_map(|id| {
            ch.boss_unlocked
                .get(id)
                .map(|levels| boss_data(*id, levels))
        })
        .map(|data| GCGBossChallengeUpdateNotify {
            boss_challenge: Some(data),
            ..GCGBossChallengeUpdateNotify::default()
        })
        .collect();

    for notify in notifies {
        send(world, Recipient::Player(uid), notify);
    }
}

/// Official `GCGLevelChallenge::onLogin`; the login burst right after carries the result.
pub(crate) fn on_login(world: &mut World, player: Entity) {
    try_unlock_world(world, player);
    try_unlock_bosses(world, player);
}

/// Official `GCGLevelChallenge::onGCGLevelUp`.
pub(crate) fn on_level_up(world: &mut World, player: Entity, uid: Uid) {
    let worlds = try_unlock_world(world, player);
    notify_worlds(world, uid, worlds);
    let bosses = try_unlock_bosses(world, player);
    notify_bosses(world, player, uid, &bosses);
}

/// Official `GCGLevelChallenge::onOpenStateChange`, for any opened state.
pub(crate) fn on_open_state(world: &mut World, player: Entity, uid: Uid, id: OpenStateId) {
    if id == WORLD_CHALLENGE_OPEN_STATE {
        let worlds = try_unlock_world(world, player);
        notify_worlds(world, uid, worlds);
    } else if id == BOSS_CHALLENGE_OPEN_STATE {
        let bosses = try_unlock_bosses(world, player);
        notify_bosses(world, player, uid, &bosses);
    }
}

/// Official `GCGLevelChallenge::onFinishParentQuestEvent`, for the quests a row unlocks on.
pub(crate) fn on_parent_quest(world: &mut World, event: &ParentQuestStateChanged) {
    if event.state != ParentQuestState::Finished {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let tables = data.gcg();
    let unlocks_on = |cond: &str, param: u32| cond == UNLOCK_QUEST && param == event.main_id.0;

    let mut world_rows = tables.world_levels.iter();
    if world_rows.any(|row| unlocks_on(&row.unlock_cond, row.unlock_param)) {
        let worlds = try_unlock_world(world, player);
        notify_worlds(world, event.uid, worlds);
    }
    let mut boss_rows = tables.boss_levels.iter();
    if boss_rows.any(|row| unlocks_on(&row.unlock_cond, row.unlock_param)) {
        let bosses = try_unlock_bosses(world, player);
        notify_bosses(world, player, event.uid, &bosses);
    }
}

/// Official `onGCGLevelSettleEvent` on a win, for levels a `FINISH_LEVEL_CHALLENGE` names.
pub(crate) fn on_win(world: &mut World, player: Entity, uid: Uid, level: GameId) {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.gcg();

    if named_by_finish_cond(tables, &world_level_ids(tables), level) {
        let worlds = try_unlock_world(world, player);
        notify_worlds(world, uid, worlds);
    }
    if named_by_finish_cond(tables, &boss_level_ids(tables), level) {
        let bosses = update(world, player, |ch, tables, view| {
            unlock_boss_levels(ch, tables, view.progress)
        });
        notify_bosses(world, player, uid, &bosses);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use open_shen_resources::{GcgGameRewardRow, GcgLevelCond, GcgWorldLevelRow, Table};

    use super::*;
    use crate::model::ChallengeId;
    use crate::testing::Harness;

    const NORMAL: u32 = 220101;
    const HARD: u32 = 220102;

    fn cond(cond_type: &str, param_list: Vec<u32>) -> GcgLevelCond {
        GcgLevelCond {
            cond_type: cond_type.into(),
            param_list,
        }
    }

    /// Boss 1 at level 3; its hard level needs level 7 and two of the normal level's challenges.
    fn tables() -> GcgTables {
        let world_level = |id, level_id, unlock_cond: &str, unlock_param| GcgWorldLevelRow {
            id,
            level_id,
            unlock_cond: unlock_cond.into(),
            unlock_param,
            ..GcgWorldLevelRow::default()
        };
        let boss = GcgBossLevelRow {
            id: 1,
            normal_level_id: NORMAL,
            hard_level_id: HARD,
            unlock_cond: "GCG_LEVEL_UNLOCK_LEVEL".into(),
            unlock_param: 3,
            ..GcgBossLevelRow::default()
        };
        let normal = GcgGameRewardRow {
            level_id: NORMAL,
            cond_list: vec![cond("GCG_LEVEL", vec![3, 0])],
            ..GcgGameRewardRow::default()
        };
        let hard = GcgGameRewardRow {
            level_id: HARD,
            cond_list: vec![
                cond("GCG_LEVEL", vec![7, 0]),
                cond(FINISH_LEVEL_CHALLENGE, vec![NORMAL, 2]),
            ],
            ..GcgGameRewardRow::default()
        };
        let worlds = vec![
            world_level(3, 11001, "", 0),
            world_level(4, 11002, UNLOCK_QUEST, 70666),
        ];

        GcgTables {
            world_levels: Table::from_rows("world", worlds).unwrap(),
            boss_levels: Table::from_rows("boss", vec![boss]).unwrap(),
            game_rewards: Table::from_rows("rewards", vec![normal, hard]).unwrap(),
            ..GcgTables::default()
        }
    }

    fn at(level: u32) -> GcgProgress {
        GcgProgress {
            level,
            ..GcgProgress::default()
        }
    }

    #[test]
    fn world_challenges_unlock_on_no_cond_or_a_finished_quest_once() {
        let mut ch = GcgChallenges::default();
        let progress = at(1);
        let none_done = |_: MainQuestId| false;
        let quest_done = |main| main == MainQuestId(70666);
        let before = UnlockView {
            progress: &progress,
            quest_done: &none_done,
        };
        let after = UnlockView {
            progress: &progress,
            quest_done: &quest_done,
        };

        assert_eq!(unlock_world(&mut ch, &tables(), &before), [3]);
        assert_eq!(unlock_world(&mut ch, &tables(), &after), [4]);
        assert!(unlock_world(&mut ch, &tables(), &after).is_empty());
        assert_eq!(ch.world_unlocked, BTreeSet::from([3, 4]));
    }

    #[test]
    fn a_boss_unlocks_at_its_level_with_only_the_levels_that_can_start() {
        let mut ch = GcgChallenges::default();
        let none_done = |_: MainQuestId| false;
        let (low, high) = (at(2), at(7));
        let below = UnlockView {
            progress: &low,
            quest_done: &none_done,
        };
        let reached = UnlockView {
            progress: &high,
            quest_done: &none_done,
        };

        assert!(unlock_bosses(&mut ch, &tables(), &below).is_empty());
        assert_eq!(unlock_bosses(&mut ch, &tables(), &reached), [1]);
        assert_eq!(ch.boss_unlocked[&1], BTreeSet::from([GameId(NORMAL)]));
        assert!(unlock_bosses(&mut ch, &tables(), &reached).is_empty());
    }

    #[test]
    fn a_win_opens_the_hard_level_once_its_finish_cond_holds() {
        let mut ch = GcgChallenges::default();
        ch.boss_unlocked.insert(1, BTreeSet::from([GameId(NORMAL)]));
        let finished = BTreeSet::from([ChallengeId(1), ChallengeId(2)]);

        assert!(unlock_boss_levels(&mut ch, &tables(), &at(7)).is_empty());
        ch.finished.insert(GameId(NORMAL), finished);
        assert_eq!(unlock_boss_levels(&mut ch, &tables(), &at(7)), [1]);
        let both = BTreeSet::from([GameId(NORMAL), GameId(HARD)]);
        assert_eq!(ch.boss_unlocked[&1], both);
        assert!(named_by_finish_cond(
            &tables(),
            &boss_level_ids(&tables()),
            GameId(NORMAL)
        ));
        assert!(!named_by_finish_cond(
            &tables(),
            &boss_level_ids(&tables()),
            GameId(HARD)
        ));
    }

    #[test]
    fn opening_the_world_challenge_state_mid_session_notifies_the_new_unlocks_once() {
        let mut harness = Harness::new();

        harness.open(WORLD_CHALLENGE_OPEN_STATE);
        let unlocked = GCGWorldChallengeUnlockNotify {
            unlock_id_list: vec![1],
            ..GCGWorldChallengeUnlockNotify::default()
        };
        assert_eq!(
            harness.sent_of::<GCGWorldChallengeUnlockNotify>(),
            [unlocked]
        );

        let uid = harness.ctx(0).uid;
        on_open_state(
            &mut harness.world,
            harness.player,
            uid,
            WORLD_CHALLENGE_OPEN_STATE,
        );
        assert!(
            harness
                .sent_of::<GCGWorldChallengeUnlockNotify>()
                .is_empty()
        );
    }
}
