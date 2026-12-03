//! Effigy (both), slab, char amusement, mist trial, chess, trial avatar, crystal link and spray dungeons.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::dungeon_challenge_finish_notify::Detail as FinishDetail;
use open_shen_proto::game::dungeon_settle_notify::Detail as SettleDetail;
use open_shen_resources::{
    ActivityTables, EffigyConditionType, NewActivityType, SlabConditionType, TypeName,
};
use open_shen_types::{DungeonId, GroupId, Retcode, RewardId};

use crate::calendar::schedule_day_index;
use crate::crystal_link::CrystalLinkRun;
use crate::effigy::EffigyRun;
use crate::fungus_fighter::FungusFighterDungeon;
use crate::ids::{ActivityId, ActivityScheduleId};
use crate::instable_spray::InstableSprayRun;
use crate::ley_line::LeyLineFight;
use crate::mist_trial::MistTrialLend;
use crate::record::Activities;
use crate::roguelike_run::RoguelikeRun;
use crate::slab_loop::{LoopRun, loop_score};

/// Official `getDungeonExtraData<T>`: the activity dungeon context, on the dungeon's scene.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub enum ActivityDungeon {
    /// Official `EffigyActivity::EffigyDungeonContext`.
    Effigy {
        challenge_id: u32,
        difficulty: u32,
        conditions: Vec<u32>,
    },
    /// Official `EffigyChallengeV2DungeonContext`; difficulty 0 is the normal mode.
    EffigyV2 {
        level_id: u32,
        difficulty: u32,
        skill_no: u32,
    },
    /// Official `ChannellerSlabActivity::LoopDungeonContext`.
    SlabLoop {
        dungeon_index: u32,
        difficulty: u32,
        conditions: Vec<u32>,
    },
    /// World-play's `CharAmusementContext` holds the rest, for its multistage play.
    CharAmusement {
        stage_id: u32,
    },
    FungusFighter(FungusFighterDungeon),
    /// Official `MistTrialDungeonContext` and the activity's `select_avatar_index_vec_`.
    MistTrial {
        level_id: u32,
        lends: Vec<MistTrialLend>,
    },
    /// Official sets none; it carries the console's stand-in for `EnterChessDungeonReq`.
    Chess {
        map_id: u32,
    },
    /// World-play's `IrodoriChessContext` holds it on the scene; the cards stand in for the equipped.
    IrodoriChess {
        level_id: u32,
        is_hard_map: bool,
        card_ids: BTreeSet<u32>,
    },
    /// Official `TrialAvatarActivityContext`: the `TrialAvatarActivityDataExcelConfigData` index.
    TrialAvatar {
        index: u32,
    },
    LeyLine(LeyLineFight),
    CrystalLink(CrystalLinkRun),
    InstableSpray(InstableSprayRun),
    Roguelike(RoguelikeRun),
    /// Official `RogueDiaryDungeonContext`; its resume flag waits on the resume request.
    RogueDiary {
        stage_id: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DungeonStart {
    pub dungeon_id: DungeonId,
    pub context: ActivityDungeon,
    /// Official `setReviseLevel` of effigy `initLevel` and V2 challenge entry, for the scene.
    pub revise_level: Option<u32>,
}

/// What official's challenge settle callbacks read off the finished challenge and its group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChallengeEnd {
    pub index: u32,
    pub success: bool,
    /// The group's `IS_IN_LIMIT_TIME`, 0 when it has none.
    pub in_limit_time: i64,
}

/// Official `getDungeonResult` as the dungeon settle callbacks read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DungeonEnd {
    Cancelled,
    Settled,
}

/// Official's effigy and slab loop challenge settle callbacks; `None` in any other dungeon.
pub fn challenge_settle_detail(
    world: &mut World,
    player: Entity,
    context: &ActivityDungeon,
    end: ChallengeEnd,
) -> Option<FinishDetail> {
    match context {
        ActivityDungeon::Effigy {
            challenge_id,
            difficulty,
            conditions,
        } => {
            let run = EffigyRun {
                challenge_id: *challenge_id,
                difficulty: *difficulty,
                conditions,
            };
            let result = crate::effigy::settle_challenge(world, player, run, end)?;
            Some(FinishDetail::EffigyChallengeDungeonResultInfo(result))
        }
        ActivityDungeon::SlabLoop {
            dungeon_index,
            difficulty,
            conditions,
        } => {
            let run = LoopRun {
                dungeon_index: *dungeon_index,
                difficulty: *difficulty,
                conditions,
            };
            let result = crate::slab_loop::settle_challenge(world, player, run, end)?;
            Some(FinishDetail::ChannelerSlabLoopDungeonResultInfo(result))
        }
        _ => None,
    }
}

/// Official's effigy and slab loop dungeon settle callbacks; `None` in any other dungeon.
pub fn dungeon_settle_detail(
    world: &World,
    player: Entity,
    context: &ActivityDungeon,
    end: DungeonEnd,
) -> Option<SettleDetail> {
    match context {
        ActivityDungeon::Effigy {
            challenge_id,
            difficulty,
            conditions,
        } => {
            let run = EffigyRun {
                challenge_id: *challenge_id,
                difficulty: *difficulty,
                conditions,
            };
            let result = crate::effigy::settle_dungeon(world, player, run, end)?;
            Some(SettleDetail::EffigyChallengeDungeonResultInfo(result))
        }
        ActivityDungeon::SlabLoop {
            dungeon_index,
            difficulty,
            conditions,
        } => {
            let run = LoopRun {
                dungeon_index: *dungeon_index,
                difficulty: *difficulty,
                conditions,
            };
            let result = crate::slab_loop::settle_dungeon(world, player, run, end)?;
            Some(SettleDetail::ChannelerSlabLoopDungeonResultInfo(result))
        }
        _ => None,
    }
}

/// What official's starts keep once the dungeon is entered: slab loop, crystal link, spray, rogue.
pub fn entered(world: &mut World, player: Entity, context: &ActivityDungeon) {
    match context {
        ActivityDungeon::SlabLoop {
            dungeon_index,
            difficulty,
            conditions,
        } => {
            let run = LoopRun {
                dungeon_index: *dungeon_index,
                difficulty: *difficulty,
                conditions,
            };
            crate::slab_loop::remember_entry(world, player, run);
        }
        ActivityDungeon::CrystalLink(run) => {
            crate::crystal_link::remember_entry(world, player, run)
        }
        ActivityDungeon::InstableSpray(run) => {
            crate::instable_spray::remember_entry(world, player, run)
        }
        ActivityDungeon::Roguelike(run) => crate::roguelike_run::remember_entry(world, player, run),
        _ => {}
    }
}

/// Official `findOpenningActivity<T>`: the player's opening record of that type.
pub fn opening_of_type(
    world: &World,
    player: Entity,
    activity_type: NewActivityType,
) -> Option<(ActivityId, ActivityScheduleId)> {
    openings_of_type(world, player, activity_type).next()
}

/// Every opening record of that type, for a hook official registers once per activity.
pub(crate) fn openings_of_type(
    world: &World,
    player: Entity,
    activity_type: NewActivityType,
) -> impl Iterator<Item = (ActivityId, ActivityScheduleId)> + '_ {
    let activities = world.get::<Activities>(player).into_iter();
    let rows = &world.resource::<GameData>().0.activity().activities;
    let now = world.resource::<WallClock>().now();
    let opening =
        activities
            .flat_map(|activities| activities.iter())
            .filter(move |(id, record)| {
                let row = rows.get(id.0);
                let of_type =
                    row.is_some_and(|row| row.activity_type == TypeName::Known(activity_type));
                of_type && record.is_opening(now)
            });

    opening.map(|(id, record)| (*id, record.schedule_id))
}

/// Official `checkEnterActivityDungeon` for the eight kinds a candidate team asks about.
pub fn check_enter_activity_dungeon(
    world: &World,
    player: Entity,
    dungeon_id: DungeonId,
) -> Result<(), Retcode> {
    let data = &world.resource::<GameData>().0;
    let row = data
        .dungeon()
        .dungeons
        .get(dungeon_id)
        .ok_or(Retcode::FAIL)?;
    let activity_type = candidate_activity_type(&row.dungeon_type).ok_or(Retcode::FAIL)?;
    let (activity, schedule) =
        opening_of_type(world, player, activity_type).ok_or(Retcode::FAIL)?;
    if activity_type == NewActivityType::Chess {
        return crate::chess::check_enter_dungeon(world, player, activity, schedule, dungeon_id);
    }
    if activity_type == NewActivityType::FleurFair {
        return crate::fleur_fair::check_enter_dungeon(world, player, activity, dungeon_id);
    }
    if activity_type != NewActivityType::EffigyChallengeV2 {
        return Ok(());
    }

    let effigy = &data.activity().effigy;
    let level = effigy
        .v2_level_of_dungeon(dungeon_id)
        .ok_or(Retcode::FAIL)?;
    // Official reads the level record's `is_level_open`; `dayIndex` stands in, as in the detail.
    let day = schedule_day_index(world, schedule).unwrap_or(0);
    if day < level.day_index {
        return Err(Retcode::FAIL);
    }

    Ok(())
}

/// Official's activity factory: the type each kind's activity class is built for.
fn candidate_activity_type(dungeon_type: &str) -> Option<NewActivityType> {
    let activity_type = match dungeon_type {
        "DUNGEON_FLEUR_FAIR" => NewActivityType::FleurFair,
        "DUNGEON_CHANNELLER_SLAB_LOOP" => NewActivityType::ChannelerSlab,
        "DUNGEON_BLITZ_RUSH" => NewActivityType::BlitzRush,
        "DUNGEON_CHESS" => NewActivityType::Chess,
        "DUNGEON_HACHI" => NewActivityType::Hachi,
        "DUNGEON_SUMMER_V2" => NewActivityType::SummerTime28,
        "DUNGEON_WIND_FIELD" => NewActivityType::WindField,
        "DUNGEON_EFFIGY_CHALLENGE_V2" => NewActivityType::EffigyChallengeV2,
        _ => return None,
    };
    Some(activity_type)
}

/// Official `EffigyActivity::startEffigyChallenge`'s checks.
pub fn start_effigy(
    world: &World,
    player: Entity,
    challenge_id: u32,
    difficulty: u32,
    conditions: Vec<u32>,
) -> Result<DungeonStart, Retcode> {
    let day = opening_day(world, player, NewActivityType::Effigy)?;
    let data = world.resource::<GameData>().0.clone();
    let effigy = &data.activity().effigy;
    let challenge = effigy.challenges.get(challenge_id).ok_or(Retcode::FAIL)?;
    if day < challenge.day_index {
        return Err(Retcode::FAIL);
    }
    let picks = conditions.iter().map(|id| {
        let row = effigy.conditions.get(*id);
        let offered = row.filter(|_| challenge.conditions.contains(id));
        (*id, offered.map(|row| row.exclusive_id))
    });
    check_conditions(picks)?;
    let row = effigy.difficulty(challenge_id, difficulty);
    let row = row.ok_or(Retcode::FAIL)?;

    Ok(DungeonStart {
        dungeon_id: challenge.dungeon_id,
        context: ActivityDungeon::Effigy {
            challenge_id,
            difficulty,
            conditions,
        },
        revise_level: Some(row.monster_level),
    })
}

/// Official `EffigyChallengeV2Activity::enterEffigyChallengeDungeon`'s checks.
pub fn start_effigy_v2(
    world: &World,
    player: Entity,
    level_id: u32,
    difficulty: u32,
    skill_no: u32,
) -> Result<DungeonStart, Retcode> {
    let day = opening_day(world, player, NewActivityType::EffigyChallengeV2)?;
    let data = world.resource::<GameData>().0.clone();
    let effigy = &data.activity().effigy;
    if difficulty > effigy.v2_highest_difficulty() || (difficulty == 0 && skill_no != 0) {
        return Err(Retcode::FAIL);
    }
    let level = effigy.v2_levels.get(level_id).ok_or(Retcode::FAIL)?;
    let skill_known = level.challenge_skill_id_list.contains(&skill_no);
    if (difficulty != 0 && !skill_known) || day < level.day_index {
        return Err(Retcode::FAIL);
    }

    let dungeon_id = match difficulty {
        0 => level.normal_dungeon_id,
        _ => level.challenge_dungeon_id,
    };
    // Official `getChllangeModeDungeonLevelByDifficulty`; 0 (no row) leaves the dungeon's own.
    let revise_level = effigy.v2_difficulties.get(difficulty);
    let revise_level = revise_level
        .map(|row| row.revise_level)
        .filter(|&level| level != 0);
    Ok(DungeonStart {
        dungeon_id,
        context: ActivityDungeon::EffigyV2 {
            level_id,
            difficulty,
            skill_no,
        },
        revise_level,
    })
}

/// Official `ChannellerSlabActivity::enterLoopDungeon`'s checks; it never reads `openDay`.
pub fn start_slab_loop(
    world: &World,
    player: Entity,
    dungeon_index: u32,
    difficulty: u32,
    conditions: Vec<u32>,
) -> Result<DungeonStart, Retcode> {
    opening_day(world, player, NewActivityType::ChannelerSlab)?;
    let data = world.resource::<GameData>().0.clone();
    let slab = &data.activity().slab;
    let dungeon = slab.loop_dungeons.get(dungeon_index).ok_or(Retcode::FAIL)?;
    let picks = conditions.iter().map(|id| {
        let row = slab.loop_conditions.get(*id);
        let offered = row.filter(|_| dungeon.conditions.contains(id));
        (*id, offered.map(|row| row.exclusive_id))
    });
    check_conditions(picks)?;
    if loop_score(slab, dungeon_index, difficulty, &conditions) == 0 {
        return Err(Retcode::FAIL);
    }
    let row = slab.loop_difficulty(dungeon_index, difficulty);
    let row = row.ok_or(Retcode::FAIL)?;

    Ok(DungeonStart {
        dungeon_id: row.dungeon_id,
        context: ActivityDungeon::SlabLoop {
            dungeon_index,
            difficulty,
            conditions,
        },
        revise_level: None,
    })
}

/// Official `CharAmusementActivity::createActivityDungeon`'s checks with the draft's stage day.
pub fn start_char_amusement(
    world: &World,
    player: Entity,
    stage_id: u32,
) -> Result<DungeonStart, Retcode> {
    let opening = opening_of_type(world, player, NewActivityType::CharAmusement);
    let (_, schedule) = opening.ok_or(Retcode::ACTIVITY_CLOSE)?;
    let day = schedule_day_index(world, schedule).unwrap_or(0);
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().char_amusement;
    tables.overall.get(schedule.0).ok_or(Retcode::FAIL)?;
    let stage = tables.stages.get(stage_id).ok_or(Retcode::FAIL)?;
    if day < stage.day_index {
        return Err(Retcode::FAIL);
    }
    let first = stage
        .level_list
        .first()
        .and_then(|id| tables.levels.get(*id));
    if first.is_some_and(|level| level.trial_avatar_list.is_empty()) {
        return Err(Retcode::FAIL);
    }
    let gallery = first.and_then(|level| data.dungeon().galleries.get(level.gallery_id));
    let scene = gallery.ok_or(Retcode::FAIL)?.scene_id;
    // The overall row's `dungeon_id` is server-only, so the gallery's scene picks the dungeon.
    let dungeon = data
        .dungeon()
        .dungeons
        .iter()
        .find(|row| row.scene_id == scene && row.dungeon_type == "DUNGEON_CHAR_AMUSEMENT");

    Ok(DungeonStart {
        dungeon_id: dungeon.ok_or(Retcode::FAIL)?.id,
        context: ActivityDungeon::CharAmusement { stage_id },
        revise_level: None,
    })
}

/// The schedule's day, or `ACTIVITY_CLOSE` without an opening activity of the type.
fn opening_day(
    world: &World,
    player: Entity,
    activity_type: NewActivityType,
) -> Result<u32, Retcode> {
    let (_, schedule) =
        opening_of_type(world, player, activity_type).ok_or(Retcode::ACTIVITY_CLOSE)?;
    Ok(schedule_day_index(world, schedule).unwrap_or(0))
}

/// Each pick with its exclusive id, `None` when not offered; no repeat, no shared nonzero id.
fn check_conditions(picks: impl Iterator<Item = (u32, Option<u32>)>) -> Result<(), Retcode> {
    let mut ids = BTreeSet::new();
    let mut exclusive_ids = BTreeSet::new();
    for (id, exclusive_id) in picks {
        let exclusive_id = exclusive_id.ok_or(Retcode::FAIL)?;
        let shared = exclusive_id != 0 && !exclusive_ids.insert(exclusive_id);
        if !ids.insert(id) || shared {
            return Err(Retcode::FAIL);
        }
    }
    Ok(())
}

/// The first picked time limit's seconds, 0 without one, -1 for an unknown id met before it.
pub fn effigy_limit_time(tables: &ActivityTables, conditions: &[u32]) -> i64 {
    for id in conditions {
        let Some(row) = tables.effigy.conditions.get(*id) else {
            return -1;
        };
        if row.condition_type == EffigyConditionType::TimeLimit {
            return row.condition_param1.into();
        }
    }
    0
}

pub fn effigy_monster_level(
    tables: &ActivityTables,
    challenge_id: u32,
    difficulty: u32,
) -> Option<u32> {
    let row = tables.effigy.difficulty(challenge_id, difficulty)?;
    Some(row.monster_level)
}

/// Official `EffigyDungeonContext::getAffixConditionMap`: affixes by monster pool id.
pub fn effigy_affixes(tables: &ActivityTables, conditions: &[u32]) -> BTreeMap<u32, Vec<u32>> {
    let mut affixes: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    let rows = conditions
        .iter()
        .filter_map(|id| tables.effigy.conditions.get(*id));
    for row in rows {
        if row.condition_type != EffigyConditionType::MonsterConfig {
            continue;
        }
        for pool in &row.condition_param2 {
            affixes.entry(*pool).or_default().push(row.condition_param1);
        }
    }
    affixes
}

/// Official `GetEffigyChallengeV2DungeonDifficulty` past its scene checks.
pub fn effigy_v2_difficulty(
    tables: &ActivityTables,
    dungeon_id: DungeonId,
    difficulty: u32,
) -> Option<u32> {
    let effigy = &tables.effigy;
    effigy.v2_level_of_challenge_dungeon(dungeon_id)?;
    let in_range = difficulty != 0 && difficulty <= effigy.v2_highest_difficulty();

    in_range.then_some(difficulty)
}

/// As `effigy_limit_time`, over the slab's loop conditions.
pub fn slab_loop_limit_time(tables: &ActivityTables, conditions: &[u32]) -> i64 {
    for id in conditions {
        let Some(row) = tables.slab.loop_conditions.get(*id) else {
            return -1;
        };
        if row.condition_type == SlabConditionType::Limit {
            return row.condition_param1.into();
        }
    }
    0
}

/// Official effigy `initLevel` and slab `enterLoopDungeon`: the picks' level config ids, in order.
pub fn level_config_ids(tables: &ActivityTables, context: &ActivityDungeon) -> Vec<u32> {
    match context {
        ActivityDungeon::Effigy { conditions, .. } => conditions
            .iter()
            .filter_map(|id| tables.effigy.conditions.get(*id))
            .filter(|row| row.condition_type == EffigyConditionType::LevelConfig)
            .map(|row| row.condition_param1)
            .collect(),
        ActivityDungeon::SlabLoop { conditions, .. } => conditions
            .iter()
            .filter_map(|id| tables.slab.loop_conditions.get(*id))
            .filter(|row| row.condition_type == SlabConditionType::Config)
            .map(|row| row.condition_param1)
            .collect(),
        _ => Vec::new(),
    }
}

/// A one-off dungeon's reward, else the camp group's.
pub fn slab_camp_reward(
    tables: &ActivityTables,
    oneoff_dungeon: Option<DungeonId>,
    group_id: GroupId,
) -> Option<RewardId> {
    let slab = &tables.slab;
    match oneoff_dungeon {
        Some(dungeon) => slab.oneoff_dungeons.get(dungeon).map(|row| row.reward_id),
        None => slab.camp_of_group(group_id).map(|camp| camp.reward_id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    fn effigy_start(
        harness: &Harness,
        challenge_id: u32,
        difficulty: u32,
        conditions: &[u32],
    ) -> Result<DungeonStart, Retcode> {
        start_effigy(
            &harness.world,
            harness.player,
            challenge_id,
            difficulty,
            conditions.to_vec(),
        )
    }

    #[test]
    fn opening_of_type_finds_the_opening_record_of_a_type() {
        let mut harness = Harness::new();
        let player = harness.player;
        assert_eq!(
            opening_of_type(&harness.world, player, NewActivityType::Effigy),
            None
        );

        harness.apply_next(vec![month(7, EFFIGY), month(8, SLAB)]);

        let opening = |activity_type| opening_of_type(&harness.world, player, activity_type);
        assert_eq!(
            opening(NewActivityType::Effigy),
            Some((ActivityId(EFFIGY), ActivityScheduleId(7)))
        );
        assert_eq!(
            opening(NewActivityType::ChannelerSlab),
            Some((ActivityId(SLAB), ActivityScheduleId(8)))
        );
        assert_eq!(opening(NewActivityType::EffigyChallengeV2), None);
    }

    #[test]
    fn start_effigy_takes_a_challenge_its_day_has_reached_with_its_conditions_and_difficulty() {
        let harness = Harness::open(EFFIGY);

        let start = effigy_start(&harness, CHALLENGE, HARD, &[TIME_300, MONSTER_A]).unwrap();

        let context = ActivityDungeon::Effigy {
            challenge_id: CHALLENGE,
            difficulty: HARD,
            conditions: vec![TIME_300, MONSTER_A],
        };
        let expected = DungeonStart {
            dungeon_id: EFFIGY_DUNGEON,
            context,
            revise_level: Some(69),
        };
        assert_eq!(start, expected);
    }

    #[test]
    fn start_effigy_refuses_a_closed_activity_an_unknown_challenge_or_a_bad_pick() {
        let closed = Harness::new();
        assert_eq!(
            effigy_start(&closed, CHALLENGE, HARD, &[]),
            Err(Retcode::ACTIVITY_CLOSE)
        );

        let harness = Harness::open(EFFIGY);
        let refused = |challenge, difficulty, conditions: &[u32]| {
            effigy_start(&harness, challenge, difficulty, conditions) == Err(Retcode::FAIL)
        };
        assert!(refused(99, HARD, &[]));
        assert!(refused(LATE_CHALLENGE, HARD, &[]));
        assert!(refused(CHALLENGE, 4, &[]));
        assert!(refused(CHALLENGE, HARD, &[TIME_300, TIME_240]));
        assert!(refused(CHALLENGE, HARD, &[MONSTER_A, MONSTER_A]));
        assert!(refused(CHALLENGE, HARD, &[OTHER_CHALLENGE_CONDITION]));
        assert!(refused(CHALLENGE, HARD, &[404]));
    }

    #[test]
    fn start_effigy_v2_enters_the_normal_or_the_challenge_dungeon_by_difficulty() {
        let harness = Harness::open(EFFIGY_V2);
        let start = |level, difficulty, skill| {
            start_effigy_v2(&harness.world, harness.player, level, difficulty, skill)
        };

        let normal = start(V2_LEVEL, 0, 0).unwrap();
        let challenge = start(V2_LEVEL, 3, V2_SKILL).unwrap();

        assert_eq!(normal.dungeon_id, V2_NORMAL_DUNGEON);
        assert_eq!(challenge.dungeon_id, V2_CHALLENGE_DUNGEON);
        let context = ActivityDungeon::EffigyV2 {
            level_id: V2_LEVEL,
            difficulty: 3,
            skill_no: V2_SKILL,
        };
        assert_eq!(challenge.context, context);
        assert_eq!(challenge.revise_level, Some(V2_REVISE_LEVEL + 3));
        assert_eq!(normal.revise_level, None);
        assert_eq!(start(V2_LEVEL, 5, V2_SKILL), Err(Retcode::FAIL));
        assert_eq!(start(V2_LEVEL, 0, V2_SKILL), Err(Retcode::FAIL));
        assert_eq!(start(V2_LEVEL, 2, 99), Err(Retcode::FAIL));
        assert_eq!(start(V2_LATE_LEVEL, 0, 0), Err(Retcode::FAIL));
        assert_eq!(start(99, 0, 0), Err(Retcode::FAIL));
    }

    #[test]
    fn an_activity_dungeon_needs_its_activity_open() {
        let check = |harness: &Harness, dungeon| {
            check_enter_activity_dungeon(&harness.world, harness.player, dungeon)
        };
        let closed = Harness::new();
        let open = Harness::open(SLAB);

        assert_eq!(check(&closed, LOOP_DUNGEON), Err(Retcode::FAIL));
        assert_eq!(check(&open, LOOP_DUNGEON), Ok(()));
        assert_eq!(check(&open, CHESS_DUNGEON), Err(Retcode::FAIL));
    }

    #[test]
    fn an_effigy_v2_dungeon_needs_a_level_whose_day_is_reached() {
        let harness = Harness::open(EFFIGY_V2);
        let check = |dungeon| check_enter_activity_dungeon(&harness.world, harness.player, dungeon);

        assert_eq!(check(V2_NORMAL_DUNGEON), Ok(()));
        assert_eq!(check(V2_CHALLENGE_DUNGEON), Ok(()));
        assert_eq!(check(V2_LATE_DUNGEON), Err(Retcode::FAIL));
        assert_eq!(check(V2_UNLISTED_DUNGEON), Err(Retcode::FAIL));
    }

    #[test]
    fn a_dungeon_of_no_candidate_activity_kind_is_refused() {
        let harness = Harness::open(AMUSEMENT);
        let check = |dungeon| check_enter_activity_dungeon(&harness.world, harness.player, dungeon);

        assert_eq!(check(AMUSEMENT_DUNGEON), Err(Retcode::FAIL));
        assert_eq!(check(DungeonId(1)), Err(Retcode::FAIL));
    }

    #[test]
    fn start_char_amusement_enters_the_dungeon_on_its_first_level_gallery_scene() {
        let harness = Harness::open(AMUSEMENT);
        let start = |stage| start_char_amusement(&harness.world, harness.player, stage);

        let started = start(AMUSEMENT_STAGE).unwrap();

        let expected = DungeonStart {
            dungeon_id: AMUSEMENT_DUNGEON,
            context: ActivityDungeon::CharAmusement {
                stage_id: AMUSEMENT_STAGE,
            },
            revise_level: None,
        };
        assert_eq!(started, expected);
        assert_eq!(start(LATE_AMUSEMENT_STAGE), Err(Retcode::FAIL));
        assert_eq!(start(RANDOM_AMUSEMENT_STAGE), Err(Retcode::FAIL));
        assert_eq!(start(STRAY_AMUSEMENT_STAGE), Err(Retcode::FAIL));
        assert_eq!(start(NO_TRIAL_AMUSEMENT_STAGE), Err(Retcode::FAIL));
        assert_eq!(start(99), Err(Retcode::FAIL));
    }

    #[test]
    fn start_char_amusement_needs_the_opening_activity_and_its_overall_row() {
        let mut harness = Harness::new();
        let start = |harness: &Harness| {
            start_char_amusement(&harness.world, harness.player, AMUSEMENT_STAGE)
        };
        assert_eq!(start(&harness), Err(Retcode::ACTIVITY_CLOSE));

        harness.apply_next(vec![month(2, AMUSEMENT)]);

        assert_eq!(start(&harness), Err(Retcode::FAIL));
    }

    #[test]
    fn start_slab_loop_maps_the_stage_and_difficulty_to_its_dungeon() {
        let harness = Harness::open(SLAB);
        let start = |index, difficulty, conditions: &[u32]| {
            let conditions = conditions.to_vec();
            start_slab_loop(
                &harness.world,
                harness.player,
                index,
                difficulty,
                conditions,
            )
        };

        let started = start(LOOP_INDEX, PRIMER, &[SLAB_LIMIT, SLAB_CONFIG_A]).unwrap();

        let context = ActivityDungeon::SlabLoop {
            dungeon_index: LOOP_INDEX,
            difficulty: PRIMER,
            conditions: vec![SLAB_LIMIT, SLAB_CONFIG_A],
        };
        assert_eq!(started.dungeon_id, LOOP_DUNGEON);
        assert_eq!(started.context, context);
        assert_eq!(start(LOOP_INDEX, HARD, &[]), Err(Retcode::FAIL));
        assert!(
            start(LATE_LOOP_INDEX, PRIMER, &[]).is_ok(),
            "official never reads openDay"
        );
        let exclusive = [SLAB_CONFIG_A, SLAB_CONFIG_B];
        assert_eq!(start(LOOP_INDEX, PRIMER, &exclusive), Err(Retcode::FAIL));
        let repeated = [SLAB_LIMIT, SLAB_LIMIT];
        assert_eq!(start(LOOP_INDEX, PRIMER, &repeated), Err(Retcode::FAIL));
        assert_eq!(start(LOOP_INDEX, PRIMER, &[404]), Err(Retcode::FAIL));
    }

    #[test]
    fn limit_time_is_the_first_time_condition_0_without_one_and_minus_one_for_an_unknown_id() {
        let tables = activity_tables();

        assert_eq!(effigy_limit_time(&tables, &[MONSTER_A, TIME_240]), 240);
        assert_eq!(effigy_limit_time(&tables, &[MONSTER_A]), 0);
        assert_eq!(effigy_limit_time(&tables, &[404, TIME_240]), -1);
        assert_eq!(effigy_limit_time(&tables, &[TIME_300, 404]), 300);
        assert_eq!(
            slab_loop_limit_time(&tables, &[SLAB_CONFIG_A, SLAB_LIMIT]),
            600
        );
        assert_eq!(slab_loop_limit_time(&tables, &[SLAB_CONFIG_A]), 0);
        assert_eq!(slab_loop_limit_time(&tables, &[404]), -1);
    }

    #[test]
    fn effigy_affixes_map_each_monster_condition_onto_its_pools() {
        let tables = activity_tables();

        let affixes = effigy_affixes(&tables, &[MONSTER_A, TIME_300, MONSTER_B, 404]);

        let expected = BTreeMap::from([(POOL_A, vec![AFFIX_A, AFFIX_B]), (POOL_B, vec![AFFIX_A])]);
        assert_eq!(affixes, expected);
        assert_eq!(effigy_monster_level(&tables, CHALLENGE, PRIMER), Some(29));
        assert_eq!(effigy_monster_level(&tables, CHALLENGE, 4), None);
    }

    #[test]
    fn only_effigy_and_slab_level_config_picks_name_level_config_ids() {
        let tables = activity_tables();
        let effigy = ActivityDungeon::Effigy {
            challenge_id: CHALLENGE,
            difficulty: PRIMER,
            conditions: vec![TIME_300, LEVEL_EASED, 404],
        };
        let slab = ActivityDungeon::SlabLoop {
            dungeon_index: 1,
            difficulty: 1,
            conditions: vec![SLAB_CONFIG_B, SLAB_LIMIT, SLAB_CONFIG_A],
        };

        assert_eq!(level_config_ids(&tables, &effigy), [1330]);
        assert_eq!(level_config_ids(&tables, &slab), [1402, 1401]);
        let other = ActivityDungeon::CharAmusement { stage_id: 1 };
        assert!(level_config_ids(&tables, &other).is_empty());
    }

    #[test]
    fn effigy_v2_difficulty_needs_a_challenge_dungeon_and_a_difficulty_up_to_the_highest() {
        let tables = activity_tables();

        let difficulty = |dungeon, difficulty| effigy_v2_difficulty(&tables, dungeon, difficulty);
        assert_eq!(difficulty(V2_CHALLENGE_DUNGEON, 4), Some(4));
        assert_eq!(difficulty(V2_CHALLENGE_DUNGEON, 5), None);
        assert_eq!(difficulty(V2_CHALLENGE_DUNGEON, 0), None);
        assert_eq!(difficulty(V2_NORMAL_DUNGEON, 2), None);
    }

    #[test]
    fn slab_camp_reward_reads_the_one_off_dungeon_or_the_camp_group() {
        let tables = activity_tables();

        let reward = |dungeon, group| slab_camp_reward(&tables, dungeon, group);
        assert_eq!(reward(None, CAMP_GROUP), Some(CAMP_REWARD));
        assert_eq!(reward(None, GroupId(1)), None);
        assert_eq!(
            reward(Some(ONEOFF_DUNGEON), GroupId(1)),
            Some(ONEOFF_REWARD)
        );
        assert_eq!(reward(Some(LOOP_DUNGEON), CAMP_GROUP), None);
    }
}
