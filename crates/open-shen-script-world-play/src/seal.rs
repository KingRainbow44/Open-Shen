use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{ScriptCx, ScriptError, bind};
use open_shen_types::{ConfigId, GroupId};
use open_shen_world_group::group::MemberKind;
use open_shen_world_group::member;
use open_shen_world_play::SealParams;
use open_shen_world_play::seal;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "StartSealBattle", start_seal_battle)
}

/// Official finds the gadget in the context's own group and the starter by `context.uid`.
fn start_seal_battle(
    cx: &mut ScriptCx,
    (config_id, params): (u32, Table),
) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    let gadget = member(cx.world, group, MemberKind::Gadget, ConfigId(config_id)).ok_or(
        ScriptError::NoEntity {
            group_id: cx.frame.group_id,
            config_id: ConfigId(config_id),
        },
    )?;
    let uid = cx.frame.uid.ok_or_else(|| ScriptError::BadArgument {
        name: "context",
        message: "no uid starts the battle".into(),
    })?;
    let params = seal_params(&params)?;

    seal::start(cx.world, gadget, uid, params).map_err(|error| ScriptError::BadArgument {
        name: "config_id",
        message: error.to_string(),
    })?;
    Ok(0)
}

/// Official `SealBattleBase::createBattle`: a missing `battle_type` reads as keep alive.
fn seal_params(params: &Table) -> Result<SealParams, ScriptError> {
    let field = |name: &'static str| {
        params
            .get::<u32>(name)
            .map_err(|error| ScriptError::BadArgument {
                name,
                message: error.to_string(),
            })
    };
    let battle_type = params.get::<i64>("battle_type").unwrap_or(0);

    match battle_type {
        0 => Ok(SealParams::KeepAlive {
            radius: field("radius")?,
            max_progress: field("max_progress")?,
            in_add: field("in_add")?,
            out_sub: field("out_sub")?,
            fail_time: field("fail_time")?,
        }),
        1 => Ok(SealParams::KillMonster {
            radius: field("radius")?,
            max_progress: field("max_progress")?,
            kill_time: field("kill_time")?,
            monster_group_id: GroupId(field("monster_group_id")?),
        }),
        2 => Ok(SealParams::EnergyCharge {
            radius: field("radius")?,
            max_energy: field("max_energy")?,
            battle_time: field("battle_time")?,
            monster_group_id: GroupId(field("monster_group_id")?),
            auto_charge: field("auto_charge")?,
            auto_decline: field("auto_decline")?,
            default_kill_charge: field("default_kill_charge")?,
        }),
        other => Err(ScriptError::BadArgument {
            name: "battle_type",
            message: format!("{other} is no `SealBattleType`"),
        }),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::GroupId;
    use open_shen_world_play::seal::battle;
    use open_shen_world_play::{SealBattle, SealParams};

    use crate::testing::{Harness, OWNER, SEAL};

    fn seal_battle(harness: &Harness) -> Option<SealBattle> {
        battle(&harness.world, harness.gadget(SEAL)).cloned()
    }

    #[test]
    fn start_seal_battle_starts_a_kill_monster_battle_on_the_own_groups_seal() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.StartSealBattle(context, 91, { radius = 18, kill_time = 100,
                monster_group_id = 133001275, max_progress = 10,
                battle_type = SealBattleType.KILL_MONSTER }))",
        );

        assert_eq!(harness.call(), ["0"]);
        let started = seal_battle(&harness).unwrap();
        let params = SealParams::KillMonster {
            radius: 18,
            max_progress: 10,
            kill_time: 100,
            monster_group_id: GroupId(133001275),
        };
        assert_eq!(started.params, params);
        assert_eq!(started.starter, OWNER);
    }

    #[test]
    fn start_seal_battle_starts_an_energy_charge_battle_with_max_energy_as_its_max() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.StartSealBattle(context, 91, { radius = 10, battle_time = 600,
                monster_group_id = 302001143, default_kill_charge = 0, auto_charge = 0,
                auto_decline = 30, max_energy = 300, battle_type = SealBattleType.ENERGY_CHARGE }))",
        );

        assert_eq!(harness.call(), ["0"]);
        let params = SealParams::EnergyCharge {
            radius: 10,
            max_energy: 300,
            battle_time: 600,
            monster_group_id: GroupId(302001143),
            auto_charge: 0,
            auto_decline: 30,
            default_kill_charge: 0,
        };
        assert_eq!(seal_battle(&harness).unwrap().params, params);
    }

    #[test]
    fn start_seal_battle_reads_a_missing_battle_type_as_keep_alive() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.StartSealBattle(context, 91, { radius = 10, in_add = 1,
                out_sub = 2, fail_time = 5, max_progress = 60 }))",
        );

        assert_eq!(harness.call(), ["0"]);
        let params = SealParams::KeepAlive {
            radius: 10,
            max_progress: 60,
            in_add: 1,
            out_sub: 2,
            fail_time: 5,
        };
        assert_eq!(seal_battle(&harness).unwrap().params, params);
    }

    #[test]
    fn start_seal_battle_refuses_a_missing_field_a_non_seal_and_no_uid() {
        let mut harness = Harness::new(
            "local keep = { radius = 10, in_add = 1, out_sub = 2, fail_time = 5, max_progress = 60 }
             if evt.uid == 0 then
                 Record(context, ScriptLib.StartSealBattle(context, 91, keep))
                 return 0
             end
             Record(context, ScriptLib.StartSealBattle(context, 91, { radius = 10, in_add = 1,
                 out_sub = 2, max_progress = 60 }))
             Record(context, ScriptLib.StartSealBattle(context, 91, { radius = 10, in_add = 1,
                 out_sub = 'two', fail_time = 5, max_progress = 60 }))
             Record(context, ScriptLib.StartSealBattle(context, 92, keep))
             Record(context, ScriptLib.StartSealBattle(context, 93, keep))
             Record(context, ScriptLib.StartSealBattle(context, 91, { battle_type = 2, radius = 10 }))
             Record(context, ScriptLib.StartSealBattle(context, 91, { battle_type = 7, radius = 10 }))",
        );

        assert_eq!(harness.call(), ["-1", "-1", "-1", "-1", "-1", "-1"]);
        assert_eq!(harness.call_as(None), ["-1"]);
        assert!(seal_battle(&harness).is_none());
    }
}
