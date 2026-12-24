//! A run's battlefields on the player: each win or loss settled, the records kept between entries.

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar;
use open_shen_player_watcher as watcher;
use open_shen_proto::game::{
    LeyLineChallengeCommitRecordRsp, LeyLineChallengeSettleNotify, LeyLineChallengeTeamInfo,
    LeyLineChallengeTeamRecord, SocialShowAvatarInfo,
};
use open_shen_resources::{LeyLineFightMonster, WatcherTriggerType};
use open_shen_types::{AvatarId, GroupId, Retcode};

use super::rounds::{RoundRecord, RoundWin, Rounds, TeamUse};
use super::{
    LeyLineClears, LeyLineFight, ReliquaryBlossom, TeamRules, cleared, current_season, keep_clear,
    season_popular, validate_teams,
};
use crate::info::send_info;
use crate::proto::LeyLineRunBin;
use crate::send_to;

/// The wiki's ten minutes per boss, until Menacing cuts them to two.
const SHARED_LIMIT_SECS: u32 = 600;
const EXCLUSIVE_LIMIT_SECS: u32 = 120;

impl LeyLineFight {
    pub fn team_use(&self, world: &World) -> TeamUse {
        let tables = &world.resource::<GameData>().0.activity().ley_line;
        let row = tables.difficulties.get(self.difficulty);
        match row.is_some_and(|row| row.exclusive_avatars) {
            true => TeamUse::Exclusive,
            false => TeamUse::Shared,
        }
    }

    pub fn time_limit_secs(&self, world: &World) -> u32 {
        match self.team_use(world) {
            TeamUse::Shared => SHARED_LIMIT_SECS,
            TeamUse::Exclusive => EXCLUSIVE_LIMIT_SECS,
        }
    }

    /// The boss of `round`, from the pack's fight row.
    ///
    /// A row may name another arena, so `group` is only preferred.
    pub fn boss(&self, world: &World, round: u32, group: GroupId) -> Option<LeyLineFightMonster> {
        let slot = usize::try_from(round.checked_sub(1)?).ok()?;
        let config = *self.bosses.get(slot)?;
        let tables = &world.resource::<GameData>().0.activity().ley_line;
        let row = tables
            .fights
            .get((self.schedule_id, self.difficulty, config))?;

        // The boss's own summons carry no config id in the rows.
        let mut placed = row.monsters.iter().filter(|spawn| spawn.config_id.0 != 0);
        let here = placed.clone().find(|spawn| spawn.group_id == group);

        here.or_else(|| placed.next()).cloned()
    }
}

/// The battlefields won so far, those of earlier entries included.
pub fn rounds(world: &World, player: Entity, fight: &LeyLineFight) -> Rounds {
    let kept = world.get::<LeyLineClears>(player);
    let run = kept.and_then(|kept| kept.runs.iter().find(|run| is_run_of(run, fight)));

    Rounds::from_bins(
        fight.bosses.len(),
        run.map_or(&[], |run| run.rounds.as_slice()),
    )
}

fn is_run_of(run: &LeyLineRunBin, fight: &LeyLineFight) -> bool {
    (run.schedule_id, run.difficulty) == (fight.schedule_id, fight.difficulty)
}

/// Another season's runs go: their clears are kept apart.
fn keep_rounds(world: &mut World, player: Entity, fight: &LeyLineFight, rounds: &Rounds) {
    let mut kept = world
        .get::<LeyLineClears>(player)
        .cloned()
        .unwrap_or_default();
    kept.runs
        .retain(|run| run.schedule_id == fight.schedule_id && !is_run_of(run, fight));
    kept.runs.push(LeyLineRunBin {
        schedule_id: fight.schedule_id,
        difficulty: fight.difficulty,
        rounds: rounds.to_bins(),
        ..LeyLineRunBin::default()
    });

    world.entity_mut(player).insert(kept);
}

/// A won battlefield: kept, or asked about by the settle page, which then commits it.
pub fn round_won(
    world: &mut World,
    player: Entity,
    fight: &LeyLineFight,
    round: u32,
    record: &RoundRecord,
) -> RoundWin {
    let mut rounds = rounds(world, player, fight);
    let win = rounds.win(round, record, fight.team_use(world));

    let blossom = ReliquaryBlossom { difficulty: fight.difficulty, taken: false };
    world.entity_mut(player).insert(blossom);

    let is_new_record =
        win == RoundWin::Kept && take_rounds(world, player, fight, &rounds) == Clear::NewRecord;
    let mut notify = settle_notify(world, player, fight, round);
    notify.is_succ = true;
    notify.is_new_record = is_new_record;
    if let RoundWin::NeedsCommit { resets } = &win {
        notify.team_record = Some(team_record(world, player, round, Some(record)));
        notify.reset_round_list.clone_from(resets);
    }

    send_to(world, player, notify);

    win
}

/// 23344: the player took a win `round_won` asked about.
pub fn commit_round(
    world: &mut World,
    player: Entity,
    fight: &LeyLineFight,
    round: u32,
    record: RoundRecord,
) -> LeyLineChallengeCommitRecordRsp {
    let mut rounds = rounds(world, player, fight);
    let resets = rounds.commit(round, record);
    let clear = take_rounds(world, player, fight, &rounds);

    LeyLineChallengeCommitRecordRsp {
        is_new_record: clear == Clear::NewRecord,
        cur_round: round,
        reset_round_list: resets,
        team_record_list: team_records(world, player, &rounds),
        ..LeyLineChallengeCommitRecordRsp::default()
    }
}

/// Out of time, out of characters or given up.
///
/// The earlier wins stay.
pub fn round_lost(world: &mut World, player: Entity, fight: &LeyLineFight, round: u32) {
    let notify = settle_notify(world, player, fight, round);
    send_to(world, player, notify);
}

fn settle_notify(
    world: &World,
    player: Entity,
    fight: &LeyLineFight,
    round: u32,
) -> LeyLineChallengeSettleNotify {
    let rounds = rounds(world, player, fight);
    LeyLineChallengeSettleNotify {
        difficulty: fight.difficulty,
        cur_round: round,
        team_record_list: team_records(world, player, &rounds),
        ..LeyLineChallengeSettleNotify::default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Clear {
    /// A battlefield is still to be won, or an earlier clear was as fast.
    Unchanged,
    NewRecord,
}

/// Keeps the battlefields, and the whole challenge's clear once each one is won.
fn take_rounds(world: &mut World, player: Entity, fight: &LeyLineFight, rounds: &Rounds) -> Clear {
    keep_rounds(world, player, fight, rounds);
    let Some(total_s) = rounds.total_s() else {
        return Clear::Unchanged;
    };

    let is_new_record = keep_clear(world, player, fight, total_s, rounds);
    if is_new_record {
        send_info(world, player, fight.activity);
    }

    let kind = WatcherTriggerType::LeyLineChallengeFinishDifficulty;
    watcher::report_with(world, player, kind, &(fight.difficulty, total_s), cleared);

    match is_new_record {
        true => Clear::NewRecord,
        false => Clear::Unchanged,
    }
}

/// The in-run team page: `teams` checked as at the confirm, then the records of `resets` wiped.
pub fn change_teams(
    world: &mut World,
    player: Entity,
    fight: &LeyLineFight,
    teams: &[Vec<AvatarId>],
    resets: &[u32],
) -> Result<(), Retcode> {
    check_teams(world, player, fight, teams)?;

    let mut rounds = rounds(world, player, fight);
    rounds.reset(resets);
    keep_rounds(world, player, fight, &rounds);

    Ok(())
}

pub fn check_teams(
    world: &World,
    player: Entity,
    fight: &LeyLineFight,
    teams: &[Vec<AvatarId>],
) -> Result<(), Retcode> {
    let rules = TeamRules {
        max_teams: fight.bosses.len(),
        exclusive_avatars: fight.team_use(world) == TeamUse::Exclusive,
    };
    let owned = avatar::ids(world, player);

    validate_teams(teams, rules, |avatar_id| owned.contains(&avatar_id))
}

/// The current season's popular characters, as the popular list notify carries them.
pub fn popular_avatars(world: &World) -> Vec<u32> {
    let tables = &world.resource::<GameData>().0.activity().ley_line;
    let popular = current_season(world).map(|season| season_popular(tables, &season.row));

    popular.into_iter().flatten().map(|id| id.0).collect()
}

/// Each battlefield in order, an unwon one with only its round.
pub fn team_records(
    world: &World,
    player: Entity,
    rounds: &Rounds,
) -> Vec<LeyLineChallengeTeamRecord> {
    rounds
        .iter()
        .map(|(round, record)| team_record(world, player, round, record))
        .collect()
}

/// The client finds a battlefield's record by its round, never by its place.
fn team_record(
    world: &World,
    player: Entity,
    round: u32,
    record: Option<&RoundRecord>,
) -> LeyLineChallengeTeamRecord {
    let Some(record) = record else {
        return LeyLineChallengeTeamRecord { round, ..LeyLineChallengeTeamRecord::default() };
    };

    let shown = record.avatars.iter().map(|id| SocialShowAvatarInfo {
        avatar_id: id.0,
        level: avatar_level(world, player, *id),
        ..SocialShowAvatarInfo::default()
    });
    let team = LeyLineChallengeTeamInfo {
        uid: world.get::<PlayerUid>(player).map_or(0, |uid| uid.0.0),
        avatar_info_list: shown.collect(),
        ..LeyLineChallengeTeamInfo::default()
    };

    LeyLineChallengeTeamRecord {
        round,
        is_finished: true,
        cost_time: record.cost_time_s,
        team_info_list: vec![team],
        equip_guid_list: record.equips.iter().map(|guid| guid.0).collect(),
        ..LeyLineChallengeTeamRecord::default()
    }
}

fn avatar_level(world: &World, player: Entity, avatar_id: AvatarId) -> u32 {
    avatar::by_id(world, player, avatar_id)
        .and_then(|avatar| world.get::<avatar::AvatarCore>(avatar))
        .map_or(0, |core| core.level)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_resources::{LeyLineFightRow, LeyLineTables, Table};
    use open_shen_types::{ConfigId, Guid, MonsterId};

    use super::*;
    use crate::ids::ActivityId;
    use crate::testing::*;

    const BOSSES: [u32; 3] = [1_013_041, 1_006_043, 1_008_041];
    const GROUP: GroupId = GroupId(230_002_001);
    const OTHER_GROUP: GroupId = GroupId(230_003_001);

    fn fight(difficulty: u32) -> LeyLineFight {
        LeyLineFight {
            activity: ActivityId(LEY_LINE),
            schedule_id: LEY_LINE_SEASON,
            difficulty,
            teams: Vec::new(),
            bosses: BOSSES.to_vec(),
        }
    }

    fn record(cost_time_s: u32, avatar: u32) -> RoundRecord {
        RoundRecord {
            cost_time_s,
            avatars: vec![AvatarId(avatar)],
            equips: vec![Guid(avatar.into())],
        }
    }

    fn win(harness: &mut Harness, difficulty: u32, round: u32, record: &RoundRecord) -> RoundWin {
        let player = harness.player;
        let win = round_won(
            &mut harness.world,
            player,
            &fight(difficulty),
            round,
            record,
        );
        harness.settle();

        win
    }

    fn last_settle(harness: &mut Harness) -> LeyLineChallengeSettleNotify {
        harness
            .sent_of::<LeyLineChallengeSettleNotify>()
            .pop()
            .expect("a settle notify went out")
    }

    fn times(records: &[LeyLineChallengeTeamRecord]) -> Vec<(u32, bool, u32)> {
        records
            .iter()
            .map(|record| (record.round, record.is_finished, record.cost_time))
            .collect()
    }

    #[test]
    fn a_settle_carries_every_battlefield_and_the_last_win_makes_the_record() {
        let mut harness = Harness::open(LEY_LINE);

        win(&mut harness, 1, 2, &record(30, 7));
        let first = last_settle(&mut harness);
        assert_eq!((first.cur_round, first.is_new_record), (2, false));
        assert_eq!(first.team_record, None);
        assert_eq!(
            times(&first.team_record_list),
            [(1, false, 0), (2, true, 30), (3, false, 0)]
        );

        win(&mut harness, 1, 1, &record(20, 7));
        win(&mut harness, 1, 3, &record(40, 7));

        let last = last_settle(&mut harness);
        assert_eq!((last.cur_round, last.is_new_record), (3, true));
        let total: u32 = last.team_record_list.iter().map(|won| won.cost_time).sum();
        assert_eq!(total, 90);
    }

    #[test]
    fn won_battlefields_are_kept_through_a_relog() {
        let mut harness = Harness::open(LEY_LINE);
        win(&mut harness, 1, 2, &record(30, 7));

        harness.relog();

        let kept = rounds(&harness.world, harness.player, &fight(1));
        assert_eq!(kept.get(2), Some(&record(30, 7)));
        assert_eq!(
            rounds(&harness.world, harness.player, &fight(4)).get(2),
            None
        );
    }

    #[test]
    fn a_win_sharing_a_character_from_menacing_up_waits_for_its_commit() {
        let mut harness = Harness::open(LEY_LINE);
        win(&mut harness, 4, 1, &record(30, 7));
        harness.sent();

        let asked = win(&mut harness, 4, 2, &record(50, 7));
        assert_eq!(asked, RoundWin::NeedsCommit { resets: vec![1] });
        let settle = last_settle(&mut harness);
        let offered = settle.team_record.clone().unwrap_or_default();
        assert_eq!((offered.round, offered.cost_time), (2, 50));
        assert_eq!(settle.reset_round_list, [1]);
        assert_eq!(
            times(&settle.team_record_list),
            [(1, true, 30), (2, false, 0), (3, false, 0)]
        );

        let player = harness.player;
        let rsp = commit_round(&mut harness.world, player, &fight(4), 2, record(50, 7));

        assert_eq!((rsp.retcode, rsp.cur_round), (0, 2));
        assert_eq!(rsp.reset_round_list, [1]);
        assert_eq!(
            times(&rsp.team_record_list),
            [(1, false, 0), (2, true, 50), (3, false, 0)]
        );
    }

    #[test]
    fn a_loss_settles_unsuccessful_with_the_earlier_wins_kept() {
        let mut harness = Harness::open(LEY_LINE);
        win(&mut harness, 1, 1, &record(30, 7));
        harness.sent();
        let player = harness.player;

        round_lost(&mut harness.world, player, &fight(1), 2);

        let settle = last_settle(&mut harness);
        assert!(!settle.is_succ && !settle.is_new_record);
        assert_eq!((settle.cur_round, settle.difficulty), (2, 1));
        assert_eq!(times(&settle.team_record_list)[0], (1, true, 30));
    }

    #[test]
    fn a_new_team_wipes_only_the_battlefields_its_page_named() {
        let mut harness = Harness::open(LEY_LINE);
        win(&mut harness, 1, 1, &record(30, 7));
        win(&mut harness, 1, 2, &record(40, 7));
        let player = harness.player;

        let changed = change_teams(&mut harness.world, player, &fight(1), &[], &[2]);
        let unowned = [vec![AvatarId(999)]];
        let refused = change_teams(&mut harness.world, player, &fight(1), &unowned, &[1]);

        let kept = rounds(&harness.world, player, &fight(1));
        assert_eq!(changed, Ok(()));
        assert_eq!(refused, Err(Retcode::LEY_LINE_CHALLENGE_INVALID_TEAM));
        assert_eq!((kept.get(1), kept.get(2)), (Some(&record(30, 7)), None));
    }

    fn spawn(group_id: GroupId, config_id: u32, monster_id: u32) -> LeyLineFightMonster {
        LeyLineFightMonster {
            group_id,
            config_id: ConfigId(config_id),
            monster_id: MonsterId(monster_id),
            ..LeyLineFightMonster::default()
        }
    }

    #[test]
    fn a_battlefield_s_boss_is_its_row_s_placed_monster_from_this_arena_first() {
        let row = LeyLineFightRow {
            schedule_id: LEY_LINE_SEASON,
            difficulty_id: 1,
            level_config_id: BOSSES[1],
            monsters: vec![
                spawn(GroupId(0), 0, 1),
                spawn(OTHER_GROUP, 1003, 2),
                spawn(GROUP, 1003, 3),
            ],
            ..LeyLineFightRow::default()
        };
        let tables = LeyLineTables {
            fights: Table::from_rows("fights", vec![row]).unwrap(),
            ..ley_line_tables()
        };
        let harness = Harness::with_ley_line(tables);
        let boss = |round, group| {
            let boss = fight(1).boss(&harness.world, round, group);
            boss.map(|boss| boss.monster_id.0)
        };

        assert_eq!(boss(2, GROUP), Some(3));
        assert_eq!(boss(2, GroupId(230_004_001)), Some(2));
        assert_eq!((boss(1, GROUP), boss(0, GROUP)), (None, None));
    }

    #[test]
    fn menacing_up_gives_two_minutes_and_the_easier_ones_ten() {
        let harness = Harness::open(LEY_LINE);

        assert_eq!(fight(1).time_limit_secs(&harness.world), 600);
        assert_eq!(fight(4).time_limit_secs(&harness.world), 120);
    }

    #[test]
    fn a_new_record_resends_the_detail_before_the_settle() {
        let mut harness = Harness::open(LEY_LINE);
        for round in 1..=3 {
            win(&mut harness, 1, round, &record(30, 7));
        }

        let kinds: Vec<MessageKind> = harness
            .sent()
            .iter()
            .map(|packet| packet.kind())
            .filter(|kind| {
                [
                    MessageKind::ActivityInfoNotify,
                    MessageKind::LeyLineChallengeSettleNotify,
                ]
                .contains(kind)
            })
            .collect();

        let settle = MessageKind::LeyLineChallengeSettleNotify;
        assert_eq!(
            kinds,
            [settle, settle, MessageKind::ActivityInfoNotify, settle]
        );
    }
}
