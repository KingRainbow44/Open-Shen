use open_shen_ecs::prelude::*;
use open_shen_feature_activity::dungeon_context::opening_of_type;
use open_shen_feature_activity::fungus_fighter::{FungusFighterDungeon, is_captured};
use open_shen_feature_activity::fungus_training;
use open_shen_feature_activity::{ActivityDungeon, ActivityId};
use open_shen_lua::mlua::{self, IntoLua, Lua, Table, Value};
use open_shen_resources::NewActivityType;
use open_shen_script::{Ret, ScriptCx, ScriptError, bind};
use open_shen_types::MonsterId;
use open_shen_world_dungeon::DungeonScene;
use open_shen_world_dungeon::def::DungeonKind;

const TRAINING: &str = "DUNGEON_FUNGUS_FIGHTER_TRAINING";
const PLOT: &str = "DUNGEON_FUNGUS_FIGHTER_PLOT";

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(
        lua,
        lib,
        "GetCurFungusFighterPlotConfigIdList",
        plot_config_ids,
    )?;
    bind(
        lua,
        lib,
        "GetCurFungusFighterTrainingParams",
        training_params,
    )?;
    bind(
        lua,
        lib,
        "GetCurFungusFighterTrainingValidBackupFungusIdList",
        valid_backup_fungus,
    )?;
    bind(lua, lib, "IsFungusCaptured", fungus_captured)?;
    bind(
        lua,
        lib,
        "SetCurFungusFighterTrainingParams",
        set_training_params,
    )
}

/// Official's initial `{0, 0, 0}` on failure, not an empty table.
struct TrainingParams(Vec<u32>);

impl Ret for TrainingParams {
    fn failure() -> Self {
        Self(vec![0, 0, 0])
    }
}

impl IntoLua for TrainingParams {
    fn into_lua(self, lua: &Lua) -> mlua::Result<Value> {
        self.0.into_lua(lua)
    }
}

fn plot_config_ids(cx: &mut ScriptCx, (): ()) -> Result<Vec<u32>, ScriptError> {
    let (_, context) = context(cx, PLOT)?;
    Ok(context.fungus_config_ids)
}

/// `{dungeon_id, cur_round, rand_index, pool...}`.
fn training_params(cx: &mut ScriptCx, (): ()) -> Result<TrainingParams, ScriptError> {
    let (dungeon_id, context) = context(cx, TRAINING)?;
    let mut params = vec![dungeon_id, context.cur_round, context.rand_index];
    params.extend(context.monster_pool);
    Ok(TrainingParams(params))
}

/// `{rand_index = n, monster_pool_list = {...}}`, the pool appended as official's; both or nothing.
fn set_training_params(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    let (_, mut context) = context(cx, TRAINING)?;
    let bad = |name, message: String| ScriptError::BadArgument { name, message };
    let rand_index = params.get::<Option<u32>>("rand_index");
    let rand_index = rand_index.map_err(|error| bad("rand_index", error.to_string()))?;
    let rand_index = rand_index.ok_or_else(|| bad("rand_index", "missing".into()))?;
    let pool = match params.get::<Value>("monster_pool_list") {
        Ok(Value::Table(pool)) => pool.sequence_values::<u32>().collect::<Result<Vec<_>, _>>(),
        Ok(other) => return Err(bad("monster_pool_list", format!("a {}", other.type_name()))),
        Err(error) => return Err(bad("monster_pool_list", error.to_string())),
    };
    let pool = pool.map_err(|error| bad("monster_pool_list", error.to_string()))?;

    context.rand_index = rand_index;
    context.monster_pool.extend(pool);
    let context = ActivityDungeon::FungusFighter(context);
    cx.world.entity_mut(cx.frame.scene).insert(context);
    Ok(0)
}

/// Official's running backup list, filled by the select request, its 7.2 id unrecovered.
fn valid_backup_fungus(cx: &mut ScriptCx, (): ()) -> Result<Vec<u32>, ScriptError> {
    context(cx, TRAINING)?;
    let (owner, _) = owner(cx)?;
    Ok(fungus_training::valid_backup_fungus(cx.world, owner))
}

/// `uid` is unread: official asks the scene owner, as here.
fn fungus_captured(cx: &mut ScriptCx, (_uid, monster_id): (u32, u32)) -> Result<i64, ScriptError> {
    let (owner, activity) = owner(cx)?;
    let captured = is_captured(cx.world, owner, activity, MonsterId(monster_id));
    let captured = captured.ok_or_else(|| refused("no fungus is captured as that monster"))?;
    Ok(i64::from(captured))
}

/// Official's checks in order: a dungeon, the context, then the dungeon's type.
fn context(cx: &ScriptCx, dungeon_type: &str) -> Result<(u32, FungusFighterDungeon), ScriptError> {
    let instance = cx.world.get::<DungeonScene>(cx.frame.scene);
    let instance = instance.ok_or_else(|| refused("not a dungeon scene"))?;
    let context = match cx.world.get::<ActivityDungeon>(cx.frame.scene) {
        Some(ActivityDungeon::FungusFighter(context)) => context.clone(),
        _ => return Err(refused("no fungus fighter context")),
    };
    if instance.def.kind != DungeonKind::Other(dungeon_type.into()) {
        return Err(refused("not that fungus fighter dungeon type"));
    }
    Ok((instance.def.id.0, context))
}

/// Official `Scene::getOwnPlayer`, with its opening `FUNGUS_FIGHTER`.
fn owner(cx: &ScriptCx) -> Result<(Entity, ActivityId), ScriptError> {
    let uid = cx.frame.owner_uid;
    let owner = cx.world.resource::<PlayerIndex>().get(uid);
    let owner = owner.ok_or(ScriptError::NoPlayer(uid))?;
    let opening = opening_of_type(cx.world, owner, NewActivityType::FungusFighter);
    let (activity, _) = opening.ok_or_else(|| refused("no opening fungus fighter activity"))?;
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
    use open_shen_feature_activity::fungus_fighter::capture_by_gm;
    use open_shen_types::EntityId;

    use super::*;
    use crate::testing::*;

    const PLOT_LIST: &str = "Record(context, table.concat(ScriptLib.GetCurFungusFighterPlotConfigIdList(context), ','))";
    const TRAINING_PARAMS: &str =
        "Record(context, table.concat(ScriptLib.GetCurFungusFighterTrainingParams(context), ','))";

    fn fungus_context(cur_round: u32) -> ActivityDungeon {
        ActivityDungeon::FungusFighter(FungusFighterDungeon {
            fungus_ids: vec![4, 1],
            fungus_config_ids: vec![10_001_026, 10_001_023],
            rand_index: 7,
            monster_pool: vec![301, 302],
            cur_round,
            ..FungusFighterDungeon::default()
        })
    }

    fn held_context(harness: &Harness) -> FungusFighterDungeon {
        match harness.world.get::<ActivityDungeon>(harness.scene) {
            Some(ActivityDungeon::FungusFighter(context)) => context.clone(),
            other => panic!("no fungus fighter context: {other:?}"),
        }
    }

    #[test]
    fn plot_config_ids_read_the_plot_context_only() {
        let mut harness = Harness::new(PLOT_LIST);
        assert_eq!(harness.call(), [""]);

        harness.put_dungeon(FUNGUS_PLOT_DUNGEON);
        assert_eq!(harness.call(), [""]);
        harness.put_context(fungus_context(0));
        assert_eq!(harness.call(), ["10001026,10001023"]);

        harness.put_dungeon(FUNGUS_TRAINING_DUNGEON);
        assert_eq!(harness.call(), [""]);
    }

    #[test]
    fn training_params_read_the_context_and_fail_as_three_zeros() {
        let mut harness = Harness::new(TRAINING_PARAMS);
        assert_eq!(harness.call(), ["0,0,0"]);

        harness.put_dungeon(FUNGUS_TRAINING_DUNGEON);
        assert_eq!(harness.call(), ["0,0,0"]);
        harness.put_context(fungus_context(2));
        assert_eq!(harness.call(), ["8101,2,7,301,302"]);

        harness.put_dungeon(FUNGUS_PLOT_DUNGEON);
        assert_eq!(harness.call(), ["0,0,0"]);
    }

    #[test]
    fn set_training_params_writes_the_index_and_appends_the_pool() {
        let mut harness = Harness::new(&format!(
            "Record(context, ScriptLib.SetCurFungusFighterTrainingParams(context,
                 {{ rand_index = 999, monster_pool_list = {{ 401, 402, 403 }} }}))
             {TRAINING_PARAMS}"
        ));
        harness.put_dungeon(FUNGUS_TRAINING_DUNGEON);
        harness.put_context(fungus_context(1));

        assert_eq!(harness.call(), ["0", "8101,1,999,301,302,401,402,403"]);
        let held = held_context(&harness);
        assert_eq!(held.fungus_ids, [4, 1], "the rest of the context is kept");

        let again = harness.call();
        assert_eq!(again[1], "8101,1,999,301,302,401,402,403,401,402,403");
    }

    #[test]
    fn set_training_params_takes_an_empty_pool() {
        let mut harness = Harness::new(&format!(
            "Record(context, ScriptLib.SetCurFungusFighterTrainingParams(context,
                 {{ rand_index = 3, monster_pool_list = {{}} }}))
             {TRAINING_PARAMS}"
        ));
        harness.put_dungeon(FUNGUS_TRAINING_DUNGEON);
        harness.put_context(fungus_context(1));

        assert_eq!(harness.call(), ["0", "8101,1,3,301,302"]);
    }

    #[test]
    fn set_training_params_refuses_a_missing_key_or_a_bad_pool() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.SetCurFungusFighterTrainingParams(context,
                 { monster_pool_list = { 401 } }))
             Record(context, ScriptLib.SetCurFungusFighterTrainingParams(context,
                 { rand_index = 3 }))
             Record(context, ScriptLib.SetCurFungusFighterTrainingParams(context,
                 { rand_index = 3, monster_pool_list = { 'x' } }))
             Record(context, ScriptLib.SetCurFungusFighterTrainingParams(context,
                 { rand_index = 3, monster_pool_list = 401 }))",
        );
        assert_eq!(harness.call(), ["-1", "-1", "-1", "-1"]);

        harness.put_dungeon(FUNGUS_TRAINING_DUNGEON);
        harness.put_context(fungus_context(1));
        assert_eq!(harness.call(), ["-1", "-1", "-1", "-1"]);
        assert_eq!(held_context(&harness), {
            let ActivityDungeon::FungusFighter(context) = fungus_context(1) else {
                unreachable!()
            };
            context
        });
    }

    #[test]
    fn valid_backup_fungus_lists_the_running_picks_alive_backups() {
        let mut harness = Harness::new(
            "Record(context, table.concat(ScriptLib.GetCurFungusFighterTrainingValidBackupFungusIdList(context), ','))",
        );
        assert_eq!(harness.call(), [""]);

        harness.put_dungeon(FUNGUS_TRAINING_DUNGEON);
        harness.put_context(ActivityDungeon::FungusFighter(FungusFighterDungeon {
            candidates: [FUNGUS_ID, 9].into(),
            cur_round: 1,
            ..FungusFighterDungeon::default()
        }));
        harness.open(FUNGUS);
        assert_eq!(harness.call(), [""]);

        let (owner, scene) = (harness.owner(), harness.scene);
        let world = &mut harness.world;
        fungus_training::training_entered(world, owner, scene, FUNGUS_TRAINING_DUNGEON);
        let monster = EntityId::from_raw(1);
        let mut spawn = |_: &mut World, _: &fungus_training::FungusSpawn| Some(monster);
        let dungeon = FUNGUS_TRAINING_DUNGEON;
        fungus_training::select_fungus(world, owner, dungeon, &[FUNGUS_ID], &[9], &mut spawn)
            .unwrap();
        assert_eq!(harness.call(), ["9"]);
    }

    #[test]
    fn is_fungus_captured_reads_the_owners_record_and_is_minus_one_for_an_unknown_monster() {
        let mut harness = Harness::new(&format!(
            "Record(context, ScriptLib.IsFungusCaptured(context, 1, {FUNGUS_MONSTER}))
             Record(context, ScriptLib.IsFungusCaptured(context, 99, 21010101))"
        ));
        assert_eq!(harness.call(), ["-1", "-1"]);

        harness.open(FUNGUS);
        assert_eq!(harness.call(), ["0", "-1"]);

        let owner = harness.owner();
        capture_by_gm(&mut harness.world, owner, FUNGUS_ID).unwrap();
        assert_eq!(harness.call(), ["1", "-1"]);
    }
}
