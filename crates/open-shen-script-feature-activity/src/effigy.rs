use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::ActivityDungeon;
use open_shen_feature_activity::dungeon_context::{self, opening_of_type};
use open_shen_lua::mlua::{self, Lua, Table, Value};
use open_shen_lua::{MonsterScript, PointScript};
use open_shen_resources::NewActivityType;
use open_shen_script::{ScriptCx, ScriptError, bind};
use open_shen_types::{ConfigId, DungeonId, GroupId, ItemLimitType};
use open_shen_world_dungeon::DungeonScene;
use open_shen_world_dungeon::def::DungeonKind;
use open_shen_world_gadget::GeneralReward;
use open_shen_world_group::api::spawn_by_config_with;
use open_shen_world_group::group::{Group, GroupMembers, MemberKind};
use open_shen_world_group::pool_tide::{FromMonsterPool, MonsterPools};
use open_shen_world_group::spawn::{SpawnSource, spawn_member_with_values};
use tracing::{debug, warn};

const ONE_OFF_DUNGEON: &str = "DUNGEON_CHANNELLER_SLAB_ONE_OFF";

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(
        lua,
        lib,
        "CreateChannellerSlabCampRewardGadget",
        create_camp_reward_gadget,
    )?;
    bind(
        lua,
        lib,
        "CreateEffigyChallengeMonster",
        create_effigy_monsters,
    )?;
    bind(
        lua,
        lib,
        "GetChannellerSlabLoopDungeonLimitTime",
        slab_loop_limit_time,
    )?;
    bind(lua, lib, "GetEffigyChallengeLimitTime", effigy_limit_time)?;
    bind(
        lua,
        lib,
        "GetEffigyChallengeMonsterLevel",
        effigy_monster_level,
    )?;
    bind(
        lua,
        lib,
        "GetEffigyChallengeV2DungeonDifficulty",
        effigy_v2_difficulty,
    )?;
    bind(
        lua,
        lib,
        "IsChannellerSlabLoopDungeonConditionSelected",
        slab_condition_selected,
    )?;
    bind(
        lua,
        lib,
        "IsEffigyChallengeConditionSelected",
        effigy_condition_selected,
    )
}

/// Official `EffigyDungeonContext`'s challenge, difficulty and picks.
struct EffigyPicks {
    challenge_id: u32,
    difficulty: u32,
    conditions: Vec<u32>,
}

fn effigy_limit_time(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    let picks = effigy_picks(cx)?;
    let data = cx.world.resource::<GameData>().0.clone();
    Ok(dungeon_context::effigy_limit_time(
        data.activity(),
        &picks.conditions,
    ))
}

fn effigy_monster_level(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    let picks = effigy_picks(cx)?;
    let data = cx.world.resource::<GameData>().0.clone();
    let level = dungeon_context::effigy_monster_level(
        data.activity(),
        picks.challenge_id,
        picks.difficulty,
    );
    let level = level.ok_or_else(|| refused("no effigy difficulty row"))?;

    Ok(level.into())
}

/// Official answers true in a dungeon with no context, false for the other failures.
fn effigy_condition_selected(cx: &mut ScriptCx, condition_id: u32) -> Result<bool, ScriptError> {
    dungeon_id(cx)?;
    effigy_opening(cx)?;
    let selected = match cx.world.get::<ActivityDungeon>(cx.frame.scene) {
        Some(ActivityDungeon::Effigy { conditions, .. }) => conditions.contains(&condition_id),
        _ => true,
    };

    Ok(selected)
}

/// `(group_id, {pool_id, ...})`; 0 even when no pool spawns a monster.
fn create_effigy_monsters(
    cx: &mut ScriptCx,
    (group_id, pools): (u32, Value),
) -> Result<i64, ScriptError> {
    let picks = effigy_picks(cx)?;
    let group = cx.load_group_or_own(GroupId(group_id))?;
    let pools = pool_ids(pools)?;

    let script = cx
        .world
        .get::<Group>(group)
        .ok_or(ScriptError::NoGroup(GroupId(group_id)))?
        .script
        .clone();
    let picked = pick_pool_monsters(cx.world, &pools);
    let occupied = cx
        .world
        .get::<GroupMembers>(group)
        .map(|members| {
            members
                .of_kind(MemberKind::Monster)
                .map(|(config, _)| config)
                .collect()
        })
        .unwrap_or_default();
    let data = cx.world.resource::<GameData>().0.clone();
    let affixes = dungeon_context::effigy_affixes(data.activity(), &picks.conditions);

    let monsters = bind_to_points(picked, &script.points, &occupied, &affixes);
    let no_values = BTreeMap::new();
    for monster in &monsters {
        let source = SpawnSource::PoolMonster(monster);
        match spawn_member_with_values(cx.world, group, monster.level, source, &no_values) {
            Ok(spawned) => {
                cx.world.entity_mut(spawned).insert(FromMonsterPool);
            }
            Err(error) => warn!("effigy pool monster {}: {error}", monster.config_id),
        }
    }

    Ok(0)
}

/// No activity check, as official.
fn effigy_v2_difficulty(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    let dungeon = dungeon_id(cx)?;
    let Some(ActivityDungeon::EffigyV2 { difficulty, .. }) =
        cx.world.get::<ActivityDungeon>(cx.frame.scene).cloned()
    else {
        return Err(refused("no effigy challenge V2 context"));
    };
    let data = cx.world.resource::<GameData>().0.clone();
    let difficulty = dungeon_context::effigy_v2_difficulty(data.activity(), dungeon, difficulty);
    let difficulty = difficulty.ok_or_else(|| refused("not a V2 challenge difficulty"))?;

    Ok(difficulty.into())
}

/// Official `Group::getOwnerPlayer` is the scene owner here too.
fn create_camp_reward_gadget(cx: &mut ScriptCx, config_id: u32) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    let owner = owner(cx)?;
    if opening_of_type(cx.world, owner, NewActivityType::ChannelerSlab).is_none() {
        return Err(refused("no opening channeller slab activity"));
    }
    let oneoff = match cx.world.get::<DungeonScene>(cx.frame.scene) {
        Some(instance) if instance.def.kind == DungeonKind::Other(ONE_OFF_DUNGEON.into()) => {
            Some(instance.def.id)
        }
        Some(_) => return Err(refused("a dungeon other than a one-off")),
        None => None,
    };
    let data = cx.world.resource::<GameData>().0.clone();
    let reward = dungeon_context::slab_camp_reward(data.activity(), oneoff, cx.frame.group_id);
    let reward = reward.ok_or_else(|| refused("no camp reward"))?;

    let players = BTreeSet::from([cx.frame.owner_uid]);
    let reward = GeneralReward {
        item_limit: ItemLimitType::ACTIVITY_CHANNELLER_SLAB,
        ..GeneralReward::for_players(reward, players)
    };
    let config = ConfigId(config_id);
    spawn_by_config_with(cx.world, group, MemberKind::Gadget, config, reward)?;

    Ok(0)
}

/// No activity check, as official.
fn slab_loop_limit_time(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    let conditions = slab_picks(cx)?;
    let data = cx.world.resource::<GameData>().0.clone();
    Ok(dungeon_context::slab_loop_limit_time(
        data.activity(),
        &conditions,
    ))
}

fn slab_condition_selected(cx: &mut ScriptCx, condition_id: u32) -> Result<bool, ScriptError> {
    let conditions = slab_picks(cx)?;
    Ok(conditions.contains(&condition_id))
}

/// Official's checks in order: a dungeon, the owner, an opening effigy, then the context.
fn effigy_picks(cx: &ScriptCx) -> Result<EffigyPicks, ScriptError> {
    dungeon_id(cx)?;
    effigy_opening(cx)?;
    match cx.world.get::<ActivityDungeon>(cx.frame.scene) {
        Some(ActivityDungeon::Effigy {
            challenge_id,
            difficulty,
            conditions,
        }) => Ok(EffigyPicks {
            challenge_id: *challenge_id,
            difficulty: *difficulty,
            conditions: conditions.clone(),
        }),
        _ => Err(refused("no effigy context")),
    }
}

fn slab_picks(cx: &ScriptCx) -> Result<Vec<u32>, ScriptError> {
    dungeon_id(cx)?;
    match cx.world.get::<ActivityDungeon>(cx.frame.scene) {
        Some(ActivityDungeon::SlabLoop { conditions, .. }) => Ok(conditions.clone()),
        _ => Err(refused("no slab loop context")),
    }
}

fn effigy_opening(cx: &ScriptCx) -> Result<(), ScriptError> {
    let owner = owner(cx)?;
    match opening_of_type(cx.world, owner, NewActivityType::Effigy) {
        Some(_) => Ok(()),
        None => Err(refused("no opening effigy activity")),
    }
}

/// Official `Scene::getOwnPlayer`.
fn owner(cx: &ScriptCx) -> Result<Entity, ScriptError> {
    let uid = cx.frame.owner_uid;
    let owner = cx.world.resource::<PlayerIndex>().get(uid);
    owner.ok_or(ScriptError::NoPlayer(uid))
}

fn dungeon_id(cx: &ScriptCx) -> Result<DungeonId, ScriptError> {
    let instance = cx.world.get::<DungeonScene>(cx.frame.scene);
    let instance = instance.ok_or_else(|| refused("not a dungeon scene"))?;
    Ok(instance.def.id)
}

/// Official `getTableValueAsVector`: an array of ids; an empty one is refused too.
fn pool_ids(pools: Value) -> Result<Vec<u32>, ScriptError> {
    let bad = |message: String| ScriptError::BadArgument {
        name: "pool_list",
        message,
    };
    let Value::Table(pools) = pools else {
        return Err(bad(format!("a {} is no table", pools.type_name())));
    };
    let ids = pools
        .sequence_values::<u32>()
        .collect::<Result<Vec<_>, _>>();
    let ids = ids.map_err(|error| bad(error.to_string()))?;
    if ids.is_empty() {
        return Err(bad("empty".into()));
    }
    Ok(ids)
}

/// One monster of each known, non-empty pool, at random, with its pool id.
fn pick_pool_monsters(world: &mut World, pools: &[u32]) -> Vec<(u32, MonsterScript)> {
    let held = world
        .get_resource::<MonsterPools>()
        .map(|pools| pools.0.clone())
        .unwrap_or_default();
    let mut picked = Vec::new();
    for pool_id in pools {
        let Some(pool) = held.get(pool_id).filter(|pool| !pool.monsters.is_empty()) else {
            debug!("effigy monster pool {pool_id} is missing or empty");
            continue;
        };
        let count = u32::try_from(pool.monsters.len()).unwrap_or(u32::MAX);
        let index = world.resource_mut::<WorldRng>().below(count);
        let monster = pool.monsters[usize::try_from(index).unwrap_or_default()].clone();
        picked.push((*pool_id, monster));
    }
    picked
}

/// Each pick takes the first point by config id of its tag, free and not taken earlier in the call.
pub(crate) fn bind_to_points(
    picks: Vec<(u32, MonsterScript)>,
    points: &[PointScript],
    occupied: &BTreeSet<ConfigId>,
    affixes: &BTreeMap<u32, Vec<u32>>,
) -> Vec<MonsterScript> {
    let mut free: Vec<&PointScript> = points
        .iter()
        .filter(|point| !occupied.contains(&point.config_id))
        .collect();
    free.sort_by_key(|point| point.config_id);

    let mut bound = Vec::new();
    for (pool_id, monster) in picks {
        let Some(at) = free.iter().position(|point| point.tag == monster.tag) else {
            continue;
        };
        let point = free.remove(at);
        let picked = affixes.get(&pool_id).into_iter().flatten();
        let affix: BTreeSet<u32> = monster.affix.iter().chain(picked).copied().collect();
        // Official `MonsterParam::fromConfig` copies the drop id but not the drop tag.
        bound.push(MonsterScript {
            config_id: point.config_id,
            pos: point.pos,
            rot: point.rot,
            drop_tag: None,
            affix: affix.into_iter().collect(),
            ..monster
        });
    }
    bound
}

fn refused(message: &str) -> ScriptError {
    ScriptError::BadArgument {
        name: "context",
        message: message.into(),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        GadgetGeneralRewardInfoNotify, SceneEntityAppearNotify, VisionType, scene_entity_info,
        scene_gadget_info,
    };
    use open_shen_types::{MonsterId, RewardId, Uid, Vec3};
    use open_shen_world_gadget::GeneralReward;

    use super::*;
    use crate::testing::*;

    fn pool_monster(monster: u32, tag: u32, affix: &[u32]) -> MonsterScript {
        MonsterScript {
            config_id: ConfigId(monster),
            monster_id: MonsterId(monster),
            pos: Vec3::ZERO,
            rot: Vec3::ZERO,
            level: 1,
            area_id: None,
            room: 0,
            drop_id: Some(9),
            drop_tag: Some("tag".into()),
            pose_id: None,
            affix: affix.to_vec(),
            is_oneoff: false,
            persistent: false,
            disable_wander: false,
            is_elite: false,
            is_light_config: false,
            title_id: None,
            special_name_id: None,
            ai_config_id: None,
            vision_level: None,
            tag,
            kill_score: 0,
            guest_ban_drop: 0,
            ban_excel_drop: false,
            climate_area_id: 0,
            mark_flag: 0,
        }
    }

    fn point(config_id: u32, tag: u32) -> PointScript {
        PointScript {
            config_id: ConfigId(config_id),
            pos: Vec3::new(config_id as f32, 0.0, 0.0),
            rot: Vec3::ZERO,
            tag,
        }
    }

    #[test]
    fn pool_monsters_take_free_points_of_their_tag_once() {
        let picks = vec![
            (1, pool_monster(11, 2, &[4145, 7])),
            (2, pool_monster(12, 2, &[])),
            (3, pool_monster(13, 2, &[])),
            (4, pool_monster(14, 5, &[])),
        ];
        let points = [point(52, 2), point(50, 2), point(51, 3), point(53, 2)];
        let occupied = BTreeSet::from([ConfigId(50)]);
        let affixes = BTreeMap::from([(1, vec![4145, 3]), (3, vec![1, 2])]);

        let bound = bind_to_points(picks, &points, &occupied, &affixes);

        let placed: Vec<(u32, u32, Vec<u32>)> = bound
            .iter()
            .map(|monster| {
                (
                    monster.monster_id.0,
                    monster.config_id.0,
                    monster.affix.clone(),
                )
            })
            .collect();
        assert_eq!(
            placed,
            [(11, 52, vec![3, 7, 4145]), (12, 53, vec![])],
            "pool 3 finds no free tag 2 point and pool 4 none of its tag"
        );
        assert_eq!(bound[0].pos, Vec3::new(52.0, 0.0, 0.0));
        assert!(bound.iter().all(|monster| monster.drop_id == Some(9)));
        assert!(bound.iter().all(|monster| monster.drop_tag.is_none()));
    }

    const EFFIGY_READS: &str = "
        Record(context, ScriptLib.GetEffigyChallengeLimitTime(context))
        Record(context, ScriptLib.GetEffigyChallengeMonsterLevel(context))
        Record(context, ScriptLib.IsEffigyChallengeConditionSelected(context, 21))
        Record(context, ScriptLib.IsEffigyChallengeConditionSelected(context, 22))";

    fn effigy_picks() -> ActivityDungeon {
        ActivityDungeon::Effigy {
            challenge_id: EFFIGY_CHALLENGE,
            difficulty: 3,
            conditions: vec![MONSTER_PICK, TIME_PICK],
        }
    }

    #[test]
    fn effigy_reads_are_minus_one_outside_a_dungeon_and_read_the_context_inside() {
        let mut harness = Harness::new(EFFIGY_READS);
        harness.open(EFFIGY);
        assert_eq!(harness.call(), ["-1", "-1", "false", "false"]);

        harness.put_dungeon(EFFIGY_DUNGEON);
        harness.put_context(effigy_picks());
        assert_eq!(harness.call(), ["300", "69", "true", "false"]);

        harness.close(EFFIGY);
        assert_eq!(harness.call(), ["-1", "-1", "false", "false"]);
    }

    #[test]
    fn is_effigy_condition_selected_is_true_in_a_dungeon_without_a_context() {
        let mut harness = Harness::new(EFFIGY_READS);
        harness.open(EFFIGY);
        harness.put_dungeon(EFFIGY_DUNGEON);

        assert_eq!(harness.call(), ["-1", "-1", "true", "true"]);
    }

    #[test]
    fn create_effigy_challenge_monster_spawns_one_pool_monster_per_pool_on_a_point_of_its_tag() {
        let mut harness = Harness::new(&format!(
            "Record(context, ScriptLib.CreateEffigyChallengeMonster(context, 0, {{{POOL}, 404}}))"
        ));
        harness.open(EFFIGY);
        harness.put_dungeon(EFFIGY_DUNGEON);
        harness.put_context(effigy_picks());

        assert_eq!(harness.call(), ["0"]);
        assert_eq!(harness.call(), ["0"]);
        assert_eq!(harness.call(), ["0"]);

        let monsters = harness.pool_monsters();
        let configs: Vec<u32> = monsters.iter().map(|(config, _)| config.0).collect();
        assert_eq!(configs, [FIRST_POINT, SECOND_POINT]);
        assert!(
            monsters
                .iter()
                .all(|(_, affix)| affix == &[9, MONSTER_AFFIX])
        );
    }

    #[test]
    fn create_effigy_challenge_monster_is_minus_one_for_a_bad_pool_list_or_no_activity() {
        let mut harness = Harness::new(&format!(
            "Record(context, ScriptLib.CreateEffigyChallengeMonster(context, 0, {POOL}))
             Record(context, ScriptLib.CreateEffigyChallengeMonster(context, 0, {{}}))
             Record(context, ScriptLib.CreateEffigyChallengeMonster(context, 99, {{{POOL}}}))
             Record(context, ScriptLib.CreateEffigyChallengeMonster(context, 0, {{{POOL}}}))"
        ));
        harness.put_dungeon(EFFIGY_DUNGEON);
        harness.put_context(effigy_picks());
        assert_eq!(harness.call(), ["-1", "-1", "-1", "-1"]);

        harness.open(EFFIGY);
        assert_eq!(harness.call(), ["-1", "-1", "-1", "0"]);
    }

    #[test]
    fn effigy_v2_difficulty_reads_the_challenge_dungeon_context_only() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.GetEffigyChallengeV2DungeonDifficulty(context))",
        );
        let picks = ActivityDungeon::EffigyV2 {
            level_id: 1,
            difficulty: 3,
            skill_no: 11,
        };
        assert_eq!(harness.call(), ["-1"]);

        harness.put_dungeon(V2_CHALLENGE_DUNGEON);
        assert_eq!(harness.call(), ["-1"]);
        harness.put_context(picks.clone());
        assert_eq!(harness.call(), ["3"]);

        harness.put_dungeon(V2_NORMAL_DUNGEON);
        assert_eq!(harness.call(), ["-1"]);
    }

    #[test]
    fn slab_loop_reads_need_the_context_and_no_activity() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.GetChannellerSlabLoopDungeonLimitTime(context))
             Record(context, ScriptLib.IsChannellerSlabLoopDungeonConditionSelected(context, 1))
             Record(context, ScriptLib.IsChannellerSlabLoopDungeonConditionSelected(context, 2))",
        );
        assert_eq!(harness.call(), ["-1", "false", "false"]);

        harness.put_dungeon(LOOP_DUNGEON);
        assert_eq!(harness.call(), ["-1", "false", "false"]);

        harness.put_context(ActivityDungeon::SlabLoop {
            dungeon_index: 5,
            difficulty: 1,
            conditions: vec![SLAB_LIMIT_PICK],
        });
        assert_eq!(harness.call(), ["600", "true", "false"]);
    }

    #[test]
    fn create_channeller_slab_camp_reward_gadget_makes_the_camp_gadget_with_its_reward() {
        let mut harness = Harness::new(&format!(
            "Record(context,
                ScriptLib.CreateChannellerSlabCampRewardGadget(context, {CAMP_GADGET}))"
        ));
        harness.open(SLAB);

        assert_eq!(harness.call(), ["0"]);

        let gadget = harness.member_gadget(CAMP_GADGET).unwrap();
        let reward = harness.world.get::<GeneralReward>(gadget).unwrap();
        let owner = BTreeSet::from([Uid(1)]);
        let expected = GeneralReward {
            item_limit: ItemLimitType::ACTIVITY_CHANNELLER_SLAB,
            ..GeneralReward::for_players(RewardId(CAMP_REWARD), owner)
        };
        assert_eq!(*reward, expected);
        assert!(
            harness
                .sent_of::<GadgetGeneralRewardInfoNotify>()
                .is_empty()
        );
    }

    #[test]
    fn the_camp_reward_gadgets_born_appear_carries_the_owner_as_its_taker() {
        let mut harness = Harness::new(&format!(
            "Record(context,
                ScriptLib.CreateChannellerSlabCampRewardGadget(context, {CAMP_GADGET}))"
        ));
        harness.open(SLAB);
        harness.stand_avatar(Vec3::new(150.0, 0.0, 150.0));
        harness.sent_of::<SceneEntityAppearNotify>();

        assert_eq!(harness.call(), ["0"]);

        let appears = harness.sent_of::<SceneEntityAppearNotify>();
        let born = appears
            .iter()
            .find(|appear| appear.appear_type == VisionType::BORN)
            .expect("a BORN appear");
        let Some(scene_entity_info::Entity::Gadget(gadget)) = &born.entity_list[0].entity else {
            panic!("no gadget in {born:?}");
        };
        let Some(scene_gadget_info::Content::GeneralReward(reward)) = &gadget.content else {
            panic!("no general reward in {gadget:?}");
        };
        assert_eq!(reward.qualify_uid_list, [OWNER.0]);
    }

    #[test]
    fn create_channeller_slab_camp_reward_gadget_leaves_a_held_camp_gadget_alone() {
        let mut harness = Harness::new(&format!(
            "Record(context,
                ScriptLib.CreateChannellerSlabCampRewardGadget(context, {CAMP_GADGET}))"
        ));
        harness.open(SLAB);
        assert_eq!(harness.call(), ["0"]);
        let gadget = harness.member_gadget(CAMP_GADGET).unwrap();
        let mut reward = harness.world.get_mut::<GeneralReward>(gadget).unwrap();
        reward.remaining.clear();

        assert_eq!(harness.call(), ["-1"]);

        let reward = harness.world.get::<GeneralReward>(gadget).unwrap();
        assert!(reward.remaining.is_empty());
    }

    #[test]
    fn create_channeller_slab_camp_reward_gadget_refuses_no_activity_and_a_loop_dungeon() {
        let mut harness = Harness::new(&format!(
            "Record(context,
                ScriptLib.CreateChannellerSlabCampRewardGadget(context, {CAMP_GADGET}))"
        ));
        assert_eq!(harness.call(), ["-1"]);

        harness.open(SLAB);
        harness.put_dungeon(LOOP_DUNGEON);
        assert_eq!(harness.call(), ["-1"]);
        assert!(harness.member_gadget(CAMP_GADGET).is_none());

        harness.put_dungeon(ONEOFF_DUNGEON);
        assert_eq!(harness.call(), ["0"]);
        let gadget = harness.member_gadget(CAMP_GADGET).unwrap();
        let reward = harness.world.get::<GeneralReward>(gadget).unwrap();
        assert_eq!(reward.reward_id, RewardId(ONEOFF_REWARD));
    }
}
