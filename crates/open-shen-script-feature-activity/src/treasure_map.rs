use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::ActivityId;
use open_shen_feature_activity::treasure_map::{
    SpotReward, bonus_solution, opening_treasure_map, spot_reward,
};
use open_shen_feature_exploration::blossom::revise_level;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_lua::{GroupMonsterPool, MonsterScript, PointScript};
use open_shen_script::{ScriptCx, ScriptError, bind};
use open_shen_types::{ConfigId, GroupId, ItemLimitType};
use open_shen_world_gadget::{GeneralReward, RewardDrop};
use open_shen_world_group::api::{member, spawn_by_config};
use open_shen_world_group::group::{Group, MemberKind};
use open_shen_world_group::pool_tide::{FromMonsterPool, MonsterPools};
use open_shen_world_group::records::GroupRecords;
use open_shen_world_group::spawn::{SpawnSource, spawn_member_with_values};
use tracing::{debug, warn};

/// Official `CreateMonstersFromMonsterPool` answers this for every failure before the pick.
const POOL_FAILED: i64 = -5;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(
        lua,
        lib,
        "CreateMonstersFromMonsterPool",
        create_pool_monsters,
    )?;
    bind(
        lua,
        lib,
        "CreateTreasureMapSpotRewardGadget",
        create_spot_reward_gadget,
    )?;
    bind(
        lua,
        lib,
        "GetBonusTreasureMapSolution",
        bonus_treasure_solution,
    )
}

/// `{}` for a group no solution was drawn for, as official.
fn bonus_treasure_solution(cx: &mut ScriptCx, group_id: u32) -> Result<Vec<u32>, ScriptError> {
    cx.group()?;
    let (owner, activity) = opening(cx)?;
    let group = match group_id {
        0 => cx.frame.group_id,
        other => GroupId(other),
    };

    Ok(bonus_solution(cx.world, owner, activity, group).unwrap_or_default())
}

/// A group holding no tokens still gets the gadget with none, as official.
fn create_spot_reward_gadget(cx: &mut ScriptCx, config_id: u32) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    let (owner, activity) = opening(cx)?;
    let data = cx.world.resource::<GameData>().0.clone();
    let row = data.activity().treasure_map.maps.get(activity.0);
    let row = row.ok_or_else(|| refused("no treasure map row for the activity"))?;

    let group_id = cx.frame.group_id;
    let reward = spot_reward(cx.world, owner, activity, group_id).unwrap_or_else(|| {
        debug!("treasure spot group {} holds no tokens", group_id.0);
        SpotReward {
            tokens: 0,
            misc_drop: None,
        }
    });
    let drop = RewardDrop {
        drop_id: row.unit_token_drop_id,
        drop_num: reward.tokens,
        drop_map: reward
            .misc_drop
            .map(|drop_id| (drop_id, 1))
            .into_iter()
            .collect(),
    };

    let gadget = spawn_by_config(cx.world, group, MemberKind::Gadget, ConfigId(config_id))?;
    let players = BTreeSet::from([cx.frame.owner_uid]);
    let reward = GeneralReward {
        item_limit: ItemLimitType::ACTIVITY_TREASURE_MAP_REWARD,
        ..GeneralReward::for_drop(drop, players)
    };
    cx.world.entity_mut(gadget).insert(reward);

    Ok(0)
}

fn create_pool_monsters(cx: &mut ScriptCx, drop_tag: String) -> Result<i64, ScriptError> {
    match spawn_pool_monsters(cx, &drop_tag) {
        Ok(()) => Ok(0),
        Err(error) => {
            debug!("ScriptLib.CreateMonstersFromMonsterPool answers {POOL_FAILED}: {error}");
            Ok(POOL_FAILED)
        }
    }
}

/// One weighted pool of the group's script, each monster on its tagged point, skipped if held.
fn spawn_pool_monsters(cx: &mut ScriptCx, drop_tag: &str) -> Result<(), ScriptError> {
    let group = cx.group()?;
    let (owner, activity) = opening(cx)?;
    let data = cx.world.resource::<GameData>().0.clone();
    let row = data.activity().treasure_map.maps.get(activity.0);
    let row = row.ok_or_else(|| refused("no treasure map row for the activity"))?;
    let script = cx.world.get::<Group>(group);
    let script = script
        .ok_or(ScriptError::NoGroup(cx.frame.group_id))?
        .script
        .clone();

    let Some(pool_id) = pick_pool(cx.world, &script.monster_pools) else {
        debug!(
            "group {} has no monster pool to spawn from",
            cx.frame.group_id.0
        );
        return Ok(());
    };
    let held = cx.world.get_resource::<MonsterPools>();
    let held = held.map(|pools| pools.0.clone()).unwrap_or_default();
    let Some(pool) = held.get(&pool_id) else {
        debug!("monster pool {pool_id} is missing");
        return Ok(());
    };
    let world_level = cx.world.get::<WorldLevel>(owner).map_or(0, |level| level.0);
    let bonus = revise_level(data.exploration(), row.spot_revise_level_id, world_level);

    for monster in on_points(&pool.monsters, &script.points) {
        if is_held(cx.world, group, monster.config_id) {
            continue;
        }
        let monster = MonsterScript {
            level: monster.level + bonus,
            drop_tag: Some(drop_tag.to_owned()),
            ..monster
        };
        let source = SpawnSource::PoolMonster(&monster);
        match spawn_member_with_values(cx.world, group, monster.level, source, &BTreeMap::new()) {
            Ok(spawned) => {
                cx.world.entity_mut(spawned).insert(FromMonsterPool);
            }
            Err(error) => warn!("treasure pool monster {}: {error}", monster.config_id),
        }
    }
    Ok(())
}

/// Official `weightSelectOne` over the pools by id; `None` when the weights sum to 0.
fn pick_pool(world: &mut World, pools: &[GroupMonsterPool]) -> Option<u32> {
    let mut pools = pools.to_vec();
    pools.sort_by_key(|pool| pool.pool_id);
    let total: u32 = pools.iter().map(|pool| pool.rand_weight).sum();
    if total == 0 {
        return None;
    }

    let mut roll = world.resource_mut::<WorldRng>().below(total);
    for pool in pools {
        if roll < pool.rand_weight {
            return Some(pool.pool_id);
        }
        roll -= pool.rand_weight;
    }
    None
}

/// Official `GroupScriptConfig`'s pool binding: by config id, the first free point of the tag.
fn on_points(monsters: &[MonsterScript], points: &[PointScript]) -> Vec<MonsterScript> {
    let mut monsters = monsters.to_vec();
    monsters.sort_by_key(|monster| monster.config_id);
    let mut free: Vec<&PointScript> = points.iter().collect();
    free.sort_by_key(|point| point.config_id);

    let mut bound = Vec::new();
    for monster in monsters {
        let Some(at) = free.iter().position(|point| point.tag == monster.tag) else {
            continue;
        };
        let point = free.remove(at);
        bound.push(MonsterScript {
            config_id: point.config_id,
            pos: point.pos,
            rot: point.rot,
            ..monster
        });
    }
    bound
}

/// A live monster of the config id, or a dead one-off (official `isOneoffMonsterDead`).
fn is_held(world: &World, group: Entity, config_id: ConfigId) -> bool {
    let live = member(world, group, MemberKind::Monster, config_id).is_some();
    let records = world.get::<GroupRecords>(group);
    let dead = records.is_some_and(|records| {
        records
            .oneoff_dead
            .contains_key(&(MemberKind::Monster, config_id))
    });

    live || dead
}

/// Official `Group::getOwnerPlayer`, then its opening treasure map.
fn opening(cx: &ScriptCx) -> Result<(Entity, ActivityId), ScriptError> {
    let uid = cx.frame.owner_uid;
    let owner = cx.world.resource::<PlayerIndex>().get(uid);
    let owner = owner.ok_or(ScriptError::NoPlayer(uid))?;
    let activity = opening_treasure_map(cx.world, owner);
    let activity = activity.ok_or_else(|| refused("no opening treasure map activity"))?;

    Ok((owner, activity))
}

fn refused(message: &str) -> ScriptError {
    ScriptError::BadArgument {
        name: "context",
        message: message.into(),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_world_gadget::Monster;

    use super::*;
    use crate::testing::{
        Harness, OWNER, TREASURE_MAP, TREASURE_POINTS, TREASURE_SOLUTION, TREASURE_SPOT_GADGET,
        TREASURE_SPOT_TOKENS, TREASURE_TOKEN_DROP,
    };

    #[test]
    fn the_bonus_solution_is_the_one_drawn_for_the_group() {
        let call = "local solution = ScriptLib.GetBonusTreasureMapSolution(context, 0)
             for _, cell in ipairs(solution) do Record(context, cell) end";
        let mut harness = Harness::new(call);
        harness.open(TREASURE_MAP);

        let expected: Vec<String> = TREASURE_SOLUTION.iter().map(u32::to_string).collect();
        assert_eq!(harness.call(), expected);
    }

    #[test]
    fn the_bonus_solution_is_empty_without_the_activity_or_a_drawn_group() {
        let call = "Record(context, #ScriptLib.GetBonusTreasureMapSolution(context, 0))
             Record(context, #ScriptLib.GetBonusTreasureMapSolution(context, 8))";
        let mut harness = Harness::new(call);
        assert_eq!(harness.call(), ["0", "0"]);

        harness.open(TREASURE_MAP);
        assert_eq!(harness.call(), ["3", "0"]);
        assert_eq!(harness.call_without_group(), ["0", "0"]);
    }

    #[test]
    fn the_spot_reward_gadget_carries_the_spot_tokens_for_the_owner() {
        let call = format!(
            "Record(context, ScriptLib.CreateTreasureMapSpotRewardGadget(context, {TREASURE_SPOT_GADGET}))"
        );
        let mut harness = Harness::new(&call);
        harness.open(TREASURE_MAP);

        assert_eq!(harness.call(), ["0"]);
        let gadget = harness.member_gadget(TREASURE_SPOT_GADGET).unwrap();
        let reward = harness.world.get::<GeneralReward>(gadget).unwrap();
        let drop = reward.drop.as_ref().unwrap();
        assert_eq!(
            (drop.drop_id, drop.drop_num),
            (TREASURE_TOKEN_DROP, TREASURE_SPOT_TOKENS)
        );
        assert_eq!(reward.qualified, BTreeSet::from([OWNER]));
        assert_eq!(
            reward.item_limit,
            ItemLimitType::ACTIVITY_TREASURE_MAP_REWARD
        );
    }

    #[test]
    fn the_spot_reward_gadget_is_minus_one_without_the_activity() {
        let call = format!(
            "Record(context, ScriptLib.CreateTreasureMapSpotRewardGadget(context, {TREASURE_SPOT_GADGET}))"
        );
        let mut harness = Harness::new(&call);

        assert_eq!(harness.call(), ["-1"]);
        assert!(harness.member_gadget(TREASURE_SPOT_GADGET).is_none());
    }

    const POOL_CALL: &str =
        "Record(context, ScriptLib.CreateMonstersFromMonsterPool(context, \"treasure\"))";

    #[test]
    fn pool_monsters_spawn_on_their_tagged_points_with_the_drop_tag() {
        let mut harness = Harness::new(POOL_CALL);
        harness.open(TREASURE_MAP);

        assert_eq!(harness.call(), ["0"]);
        let spawned: Vec<ConfigId> = harness
            .pool_monsters()
            .into_iter()
            .map(|(config, _)| config)
            .collect();
        assert_eq!(spawned, TREASURE_POINTS.map(ConfigId));
        let first = member(
            &harness.world,
            harness.group,
            MemberKind::Monster,
            ConfigId(TREASURE_POINTS[0]),
        );
        let monster = harness.world.get::<Monster>(first.unwrap()).unwrap();
        assert_eq!(monster.drop_tag.as_deref(), Some("treasure"));
    }

    #[test]
    fn pool_monsters_already_alive_are_not_spawned_again() {
        let mut harness = Harness::new(POOL_CALL);
        harness.open(TREASURE_MAP);
        harness.call();
        let before = harness.pool_monsters();

        assert_eq!(harness.call(), ["0"]);
        assert_eq!(harness.pool_monsters(), before);
    }

    #[test]
    fn monster_pool_calls_answer_minus_five_without_the_activity_or_group() {
        let mut harness = Harness::new(POOL_CALL);
        assert_eq!(harness.call(), ["-5"]);
        assert!(harness.pool_monsters().is_empty());

        harness.open(TREASURE_MAP);
        assert_eq!(harness.call_without_group(), ["-5"]);
    }
}
