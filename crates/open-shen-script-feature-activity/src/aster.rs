use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{ScriptCx, ScriptError, bind};
use open_shen_types::{ConfigId, ItemLimitType};
use open_shen_world_gadget::{GeneralReward, RewardDrop};
use open_shen_world_group::GroupError;
use open_shen_world_group::api::spawn_by_config;
use open_shen_world_group::group::MemberKind;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(
        lua,
        lib,
        "CreateAsterMidGeneralRewardGadget",
        create_mid_reward_gadget,
    )
}

/// `{config_id, difficulty_id}`; no Aster activity check, as official.
fn create_mid_reward_gadget(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    let uid = cx.frame.owner_uid;
    if cx.world.resource::<PlayerIndex>().get(uid).is_none() {
        return Err(ScriptError::NoPlayer(uid));
    }
    let config_id = whole_number(&params, "config_id")?;
    let difficulty_id = whole_number(&params, "difficulty_id")?;
    let data = cx.world.resource::<GameData>().0.clone();
    let difficulty = data.activity().aster_mid_difficulties.get(difficulty_id);
    let difficulty = difficulty.ok_or_else(|| ScriptError::BadArgument {
        name: "difficulty_id",
        message: format!("no Aster mid difficulty {difficulty_id}"),
    })?;

    let gadget = match spawn_by_config(cx.world, group, MemberKind::Gadget, ConfigId(config_id)) {
        Err(GroupError::OneoffDead { .. }) => return Ok(0),
        spawned => spawned?,
    };
    let players = cx.world.resource::<PlayerIndex>().iter();
    let players = players.map(|(uid, _)| uid).collect();
    let drop = RewardDrop {
        drop_id: difficulty.drop_id.0,
        drop_num: 1,
        ..RewardDrop::default()
    };
    let reward = GeneralReward {
        drop: Some(drop),
        resin: difficulty.resin,
        item_limit: ItemLimitType::ACTIVITY_ASTER_DROP,
        ..GeneralReward::for_players(difficulty.reward_id, players)
    };
    cx.world.entity_mut(gadget).insert(reward);

    Ok(0)
}

/// Official `getTableValue`: a missing or non-number key fails the call.
fn whole_number(params: &Table, key: &'static str) -> Result<u32, ScriptError> {
    match params.get::<Option<u32>>(key) {
        Ok(Some(value)) => Ok(value),
        _ => Err(ScriptError::BadArgument {
            name: key,
            message: "missing or not a whole number".into(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use open_shen_proto::game::GadgetGeneralRewardInfoNotify;
    use open_shen_types::{ConfigId, ItemLimitType, RewardId, Uid};
    use open_shen_world_gadget::{GeneralReward, RewardDrop};
    use open_shen_world_group::group::MemberKind;
    use open_shen_world_group::records::GroupRecords;

    use crate::testing::{ASTER_DIFFICULTY, ASTER_DROP, ASTER_REWARD, CAMP_GADGET, Harness};

    fn create(params: &str) -> String {
        format!("Record(context, ScriptLib.CreateAsterMidGeneralRewardGadget(context, {params}))")
    }

    #[test]
    fn create_aster_mid_general_reward_gadget_gives_every_world_player_the_difficulty_drop() {
        let mut harness = Harness::new(&create(&format!(
            "{{ config_id = {CAMP_GADGET}, difficulty_id = {ASTER_DIFFICULTY} }}"
        )));

        assert_eq!(harness.call(), ["0"]);

        let gadget = harness.member_gadget(CAMP_GADGET).unwrap();
        let reward = harness.world.get::<GeneralReward>(gadget).unwrap();
        let players = BTreeSet::from([Uid(1)]);
        let drop = RewardDrop {
            drop_id: ASTER_DROP.0,
            drop_num: 1,
            ..RewardDrop::default()
        };
        let expected = GeneralReward {
            drop: Some(drop),
            resin: 20,
            item_limit: ItemLimitType::ACTIVITY_ASTER_DROP,
            ..GeneralReward::for_players(RewardId(ASTER_REWARD), players)
        };
        assert_eq!(*reward, expected);
        assert!(
            harness
                .sent_of::<GadgetGeneralRewardInfoNotify>()
                .is_empty()
        );
    }

    #[test]
    fn create_aster_mid_general_reward_gadget_is_minus_one_for_a_bad_table_difficulty_or_config() {
        let calls = [
            format!("{{ config_id = {CAMP_GADGET} }}"),
            format!("{{ difficulty_id = {ASTER_DIFFICULTY} }}"),
            format!("{{ config_id = {CAMP_GADGET}, difficulty_id = 99 }}"),
            format!("{{ config_id = 99, difficulty_id = {ASTER_DIFFICULTY} }}"),
            format!("{CAMP_GADGET}"),
        ];
        let body = calls.map(|params| create(&params)).join("\n");
        let mut harness = Harness::new(&body);

        assert_eq!(harness.call(), ["-1"; 5]);
        assert!(harness.member_gadget(CAMP_GADGET).is_none());

        let mut no_group = Harness::new(&create(&format!(
            "{{ config_id = {CAMP_GADGET}, difficulty_id = {ASTER_DIFFICULTY} }}"
        )));
        assert_eq!(no_group.call_without_group(), ["-1"]);
        assert!(no_group.member_gadget(CAMP_GADGET).is_none());
    }

    #[test]
    fn create_aster_mid_general_reward_gadget_is_zero_for_a_dead_one_off() {
        let mut harness = Harness::new(&create(&format!(
            "{{ config_id = {CAMP_GADGET}, difficulty_id = {ASTER_DIFFICULTY} }}"
        )));
        let dead = (MemberKind::Gadget, ConfigId(CAMP_GADGET));
        let mut records = harness
            .world
            .get_mut::<GroupRecords>(harness.group)
            .unwrap();
        records.oneoff_dead.insert(dead, 0);

        assert_eq!(harness.call(), ["0"]);
        assert!(harness.member_gadget(CAMP_GADGET).is_none());
    }
}
