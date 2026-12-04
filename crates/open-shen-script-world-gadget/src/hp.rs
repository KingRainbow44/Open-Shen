//! The HP calls on group monsters and gadgets, as official `setCreatureHp` and its getters.

use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, IntoLua, Lua, Table, Value};
use open_shen_script::{Ret, ScriptCx, ScriptError, bind};
use open_shen_types::{ConfigId, GroupId};
use open_shen_world_combat::{
    FightProps, HpChange, HpGuards, HpOutcome, HpReason, PileSlot, change_hp,
};
use open_shen_world_gadget::die_by_script;
use open_shen_world_group::group::MemberKind;
use open_shen_world_group::member;
use tracing::debug;

use crate::gadget::find_gadget;
use crate::monster::find_monster;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "SetGadgetHp", set_gadget_hp)?;
    bind(lua, lib, "SetMonsterHp", set_monster_hp)?;
    bind(lua, lib, "GetGadgetHpPercent", get_gadget_hp_percent)?;
    bind(lua, lib, "GetMonsterHpPercent", get_monster_hp_percent)?;
    bind(lua, lib, "GetMonsterHp", get_monster_hp)?;
    bind(lua, lib, "LockMonsterHp", lock_monster_hp)?;
    bind(lua, lib, "UnlockMonsterHp", unlock_monster_hp)
}

/// Official's `float` getter reports -1.0 when the call fails.
struct Percent(f32);

impl Ret for Percent {
    fn failure() -> Self {
        Self(-1.0)
    }
}

impl IntoLua for Percent {
    fn into_lua(self, lua: &Lua) -> mlua::Result<Value> {
        self.0.into_lua(lua)
    }
}

fn set_gadget_hp(
    cx: &mut ScriptCx,
    (group_id, config_id, percent): (u32, u32, f32),
) -> Result<i64, ScriptError> {
    if percent.is_nan() || percent < f32::EPSILON {
        return Err(below_epsilon(percent));
    }

    let gadget = find_gadget(cx, group_id, config_id)?;
    set_hp_percent(cx.world, gadget, percent);
    Ok(0)
}

fn set_monster_hp(
    cx: &mut ScriptCx,
    (group_id, config_id, percent): (u32, u32, f32),
) -> Result<i64, ScriptError> {
    if percent.is_nan() || percent < f32::EPSILON {
        return Err(below_epsilon(percent));
    }

    let monster = find_monster(cx, GroupId(group_id), ConfigId(config_id))?;
    set_hp_percent(cx.world, monster, percent);
    Ok(0)
}

fn get_gadget_hp_percent(
    cx: &mut ScriptCx,
    (group_id, config_id): (u32, u32),
) -> Result<Percent, ScriptError> {
    let gadget = find_gadget(cx, group_id, config_id)?;
    Ok(Percent(hp_percent(cx.world, gadget)))
}

fn get_monster_hp_percent(
    cx: &mut ScriptCx,
    (group_id, config_id): (u32, u32),
) -> Result<i64, ScriptError> {
    let monster = find_monster(cx, GroupId(group_id), ConfigId(config_id))?;
    Ok(hp_percent(cx.world, monster).ceil() as i64)
}

fn get_monster_hp(
    cx: &mut ScriptCx,
    (group_id, config_id): (u32, u32),
) -> Result<i64, ScriptError> {
    let monster = find_monster(cx, GroupId(group_id), ConfigId(config_id))?;
    let props = cx.world.get::<FightProps>(monster);
    Ok(props.map_or(0.0, FightProps::cur_hp).ceil() as i64)
}

fn lock_monster_hp(cx: &mut ScriptCx, config_id: u32) -> Result<i64, ScriptError> {
    set_invincible(cx, config_id, true)
}

fn unlock_monster_hp(cx: &mut ScriptCx, config_id: u32) -> Result<i64, ScriptError> {
    set_invincible(cx, config_id, false)
}

/// Official `setCurHpPercent`: a `ByLua` change to `percent` of max HP; refusals are only logged.
fn set_hp_percent(world: &mut World, entity: Entity, percent: f32) {
    let Some(props) = world.get::<FightProps>(entity) else {
        return;
    };
    let delta = props.max_hp() * percent / 100.0 - props.cur_hp();
    let outcome = change_hp(world, entity, HpChange::new(delta, HpReason::ByLua));
    debug!("script HP of {entity} to {percent}%: {outcome:?}");
    if let HpOutcome::Killed { real_delta } = outcome {
        die_by_script(world, entity, HpReason::ByLua, -real_delta);
    }
}

/// 0 without max HP, as official.
fn hp_percent(world: &World, entity: Entity) -> f32 {
    let Some(props) = world.get::<FightProps>(entity) else {
        return 0.0;
    };
    let max_hp = props.max_hp();
    if max_hp.abs() < f32::EPSILON {
        return 0.0;
    }

    props.cur_hp() * 100.0 / max_hp
}

/// Official `getIsInvincible().set(0, ..)`, the slot the entity config also writes.
fn set_invincible(cx: &mut ScriptCx, config_id: u32, on: bool) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    let config_id = ConfigId(config_id);
    let monster =
        member(cx.world, group, MemberKind::Monster, config_id).ok_or(ScriptError::NoEntity {
            group_id: cx.frame.group_id,
            config_id,
        })?;

    let mut entity = cx.world.entity_mut(monster);
    let mut guards = entity.entry::<HpGuards>().or_default().into_mut();
    guards.invincible.set(PileSlot::Base, on);
    Ok(0)
}

fn below_epsilon(percent: f32) -> ScriptError {
    ScriptError::BadArgument {
        name: "hp_percent",
        message: format!("{percent} is below epsilon"),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::Entity;
    use open_shen_world_combat::{FightProps, HpChange, HpGuards, HpReason, change_hp};

    use crate::testing::{HILI, Harness, PLAIN};

    fn group(body: &str) -> String {
        format!(
            "monsters = {{ {{ config_id = 10, monster_id = {HILI}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             gadgets = {{ {{ config_id = 1, gadget_id = {PLAIN}, \
               pos = {{ x = 151, y = 0, z = 150 }}, level = 1 }}, \
               {{ config_id = 2, gadget_id = {PLAIN}, \
               pos = {{ x = 152, y = 0, z = 150 }}, level = 1 }} }}\n\
             triggers = {{ {{ config_id = 100, name = \"call\", \
               event = EventType.EVENT_LUA_NOTIFY, source = \"\", action = \"action_call\", \
               trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 10 }}, gadgets = {{ 1, 2 }}, \
               triggers = {{ \"call\" }}, rand_weight = 100 }} }}\n\
             function action_call(context, evt)\n{body}\nend\n"
        )
    }

    /// Group 7 with monster 10 at 1000 HP and gadget 1 at 200; gadget 2 has no HP.
    fn harness(body: &str) -> (Harness, Entity, Entity) {
        let own = group(body);
        let mut harness = Harness::new(&[(7, own.as_str())]);
        let loaded = harness.load(7);
        let monster = harness.monster(loaded, 10).unwrap();
        let gadget = harness.gadget(loaded, 1).unwrap();
        harness.give_hp(monster, 1000.0);
        harness.give_hp(gadget, 200.0);
        (harness, loaded, monster)
    }

    fn cur_hp(harness: &Harness, entity: Entity) -> f32 {
        harness.world.get::<FightProps>(entity).unwrap().cur_hp()
    }

    #[test]
    fn set_hp_takes_a_percent_of_max_hp_and_refuses_zero() {
        let (mut harness, own, monster) = harness(
            "Record(context, ScriptLib.SetMonsterHp(context, 0, 10, 25))\n\
             Record(context, ScriptLib.SetGadgetHp(context, 7, 1, 50.5))\n\
             Record(context, ScriptLib.SetMonsterHp(context, 0, 10, 0))\n\
             Record(context, ScriptLib.SetMonsterHp(context, 0, 99, 10))\n\
             Record(context, ScriptLib.SetGadgetHp(context, 0, 2, 10))\n\
             Record(context, ScriptLib.SetGadgetHp(context, 9, 1, 10))\n\
             Record(context, ScriptLib.SetMonsterHp(context, 0, 10, 0/0))\n\
             Record(context, ScriptLib.SetGadgetHp(context, 0, 1, 0/0))",
        );
        let gadget = harness.gadget(own, 1).unwrap();

        harness.notify(own);

        assert_eq!(harness.log(), ["0", "0", "-1", "-1", "0", "-1", "-1", "-1"]);
        assert_eq!(cur_hp(&harness, monster), 250.0);
        assert_eq!(cur_hp(&harness, gadget), 101.0);
    }

    #[test]
    fn hp_getters_read_the_percent_and_ceil_the_monster_values() {
        let (mut harness, own, monster) = harness(
            "Record(context, ScriptLib.GetMonsterHp(context, 0, 10))\n\
             Record(context, ScriptLib.GetMonsterHpPercent(context, 7, 10))\n\
             Record(context, ScriptLib.GetGadgetHpPercent(context, 0, 1))\n\
             Record(context, ScriptLib.GetGadgetHpPercent(context, 0, 2))\n\
             Record(context, ScriptLib.GetGadgetHpPercent(context, 0, 99))\n\
             Record(context, ScriptLib.GetMonsterHpPercent(context, 0, 99))\n\
             Record(context, ScriptLib.GetMonsterHp(context, 9, 10))",
        );
        let gadget = harness.gadget(own, 1).unwrap();
        harness.give_hp(gadget, 300.0);
        let hurt = |harness: &mut Harness, entity, delta| {
            let change = HpChange::new(delta, HpReason::SubGm);
            change_hp(&mut harness.world, entity, change);
        };
        hurt(&mut harness, monster, -666.5);
        hurt(&mut harness, gadget, -200.0);

        harness.notify(own);

        assert_eq!(
            harness.log(),
            ["334", "34", "33.33333206176758", "0", "-1", "-1", "-1"]
        );
    }

    #[test]
    fn lock_and_unlock_set_the_base_invincible_slot_of_an_own_group_monster() {
        let (mut harness, own, monster) = harness(
            "step = (step or 0) + 1\n\
             if step == 1 then\n\
               Record(context, ScriptLib.LockMonsterHp(context, 10))\n\
               Record(context, ScriptLib.LockMonsterHp(context, 99))\n\
             else\n\
               Record(context, ScriptLib.UnlockMonsterHp(context, 10))\n\
             end",
        );
        let invincible = |harness: &Harness| {
            harness
                .world
                .get::<HpGuards>(monster)
                .unwrap()
                .invincible
                .is_set()
        };

        harness.notify(own);
        let locked = invincible(&harness);
        harness.notify(own);

        assert_eq!(harness.log(), ["0", "-1", "0"]);
        assert!(locked);
        assert!(!invincible(&harness));
    }
}
