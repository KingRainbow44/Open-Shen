use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_feature_exploration::open_world::blossom::{self, CampRefresh};
use open_shen_lua::ScriptEvent;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_proto::game::{BlossomChestCreateNotify, WorldOwnerBlossomScheduleInfoNotify};
use open_shen_script::{OrZero, ScriptCx, ScriptError, bind, refresh_group};
use open_shen_types::{ConfigId, GroupId, Retcode, Uid};
use open_shen_world_gadget::chest::blossom::{self as blossom_chest, BlossomChest};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::GroupViewers;
use open_shen_world_group::group::variable::Variables;

use crate::owner::scene_owner;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(
        lua,
        lib,
        "GetBlossomScheduleStateByGroupId",
        get_schedule_state,
    )?;
    bind(lua, lib, "GetBlossomRefreshTypeByGroupId", get_refresh_type)?;
    bind(
        lua,
        lib,
        "SetBlossomScheduleStateByGroupId",
        set_schedule_state,
    )?;
    bind(
        lua,
        lib,
        "AddBlossomScheduleProgressByGroupId",
        add_progress,
    )?;
    bind(
        lua,
        lib,
        "RefreshBlossomDropRewardByGroupId",
        refresh_drop_reward,
    )?;
    bind(lua, lib, "RefreshBlossomGroup", refresh_blossom_group)?;

    bind(
        lua,
        lib,
        "CreateBlossomChestByGroupId",
        create_blossom_chest,
    )
}

fn get_schedule_state(cx: &mut ScriptCx, group_id: u32) -> Result<OrZero, ScriptError> {
    let (_, id, owner) = camp_group(cx, group_id)?;
    let state = blossom::schedule_state(cx.world, owner, id).ok_or_else(|| no_camp(id))?;

    Ok(OrZero(state.into()))
}

fn get_refresh_type(cx: &mut ScriptCx, group_id: u32) -> Result<OrZero, ScriptError> {
    let (_, id, owner) = camp_group(cx, group_id)?;
    let code = blossom::refresh_type(cx.world, owner, id).ok_or_else(|| no_camp(id))?;

    Ok(OrZero(code.into()))
}

fn set_schedule_state(
    cx: &mut ScriptCx,
    (group_id, state): (u32, u32),
) -> Result<i64, ScriptError> {
    let (group, id, owner) = camp_group(cx, group_id)?;
    let variables = cx
        .world
        .get::<Variables>(group)
        .map(Variables::to_map)
        .unwrap_or_default();

    blossom::set_schedule_state(cx.world, owner, id, state, &variables)
        .map_err(|code| refused(id, code))?;
    send_schedule(cx.world, group, owner, id);

    Ok(0)
}

/// The kill that reaches the camp's total tells the group, as every later kill does.
fn add_progress(cx: &mut ScriptCx, group_id: u32) -> Result<i64, ScriptError> {
    let (group, id, owner) = camp_group(cx, group_id)?;
    let finished = blossom::add_progress(cx.world, owner, id).map_err(|code| refused(id, code))?;
    send_schedule(cx.world, group, owner, id);

    if let Some(finished) = finished {
        let evt = ScriptEvent {
            param1: finished.refresh_id.into(),
            param2: finished.camp_id.into(),
            param3: finished.round.into(),
            uid: Some(cx.frame.owner_uid),
            ..ScriptEvent::default()
        };

        let event = GroupEvent::new(
            EventType::BlossomProgressFinish,
            GroupTarget::Group(group),
            evt,
        );
        raise(cx.world, event);
    }

    Ok(0)
}

/// Only checks that the group holds a live camp.
fn refresh_drop_reward(cx: &mut ScriptCx, group_id: u32) -> Result<i64, ScriptError> {
    let (_, id, owner) = camp_group(cx, group_id)?;
    blossom::schedule_state(cx.world, owner, id).ok_or_else(|| no_camp(id))?;

    Ok(0)
}

/// Runs `ScriptLib.RefreshGroup` on the same table, then starts the next round.
fn refresh_blossom_group(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    let group_id = params.get::<u32>("group_id").unwrap_or(0);
    let (_, id, owner) = camp_group(cx, group_id)?;
    let delay_unload = params.get::<bool>("is_delay_unload").unwrap_or(false);
    let refreshed = blossom::refresh_camp(cx.world, owner, id, delay_unload);

    match refreshed.ok_or_else(|| no_camp(id))? {
        CampRefresh::Moved => Ok(0),
        CampRefresh::RefreshGroup => {
            if refresh_group(cx, params)? != 0 {
                return Ok(-1);
            }

            if !blossom::next_round(cx.world, owner, id) {
                return Err(no_camp(id));
            }

            Ok(0)
        }
    }
}

fn create_blossom_chest(
    cx: &mut ScriptCx,
    (group_id, config_id): (u32, u32),
) -> Result<i64, ScriptError> {
    let (group, id, owner) = camp_group(cx, group_id)?;
    let plan = blossom::chest_plan(cx.world, owner, id).map_err(|code| refused(id, code))?;
    let players: BTreeSet<Uid> = cx
        .world
        .resource::<PlayerIndex>()
        .iter()
        .map(|(uid, _)| uid)
        .collect();

    let chest = BlossomChest {
        blossom_chest_id: plan.blossom_chest_id,
        drop: plan.drop_id,
        refresh_id: plan.refresh_id,
        qualify: players.clone(),
        remain: players,
        dead_time: 0,
    };

    blossom_chest::create(cx.world, group, ConfigId(config_id), chest).map_err(|error| {
        ScriptError::BadArgument { name: "config_id", message: error.to_string() }
    })?;

    let notify = BlossomChestCreateNotify {
        refresh_id: plan.refresh_id,
        circle_camp_id: plan.camp_id,
        ..BlossomChestCreateNotify::default()
    };
    send(
        cx.world,
        Recipient::Players(viewers(cx.world, group)),
        notify,
    );

    Ok(0)
}

/// The loaded group (0 is the context's own), its id and the scene owner.
fn camp_group(cx: &mut ScriptCx, group_id: u32) -> Result<(Entity, GroupId, Entity), ScriptError> {
    let group = cx.load_group_or_own(GroupId(group_id))?;
    let id = if group_id == 0 {
        cx.frame.group_id
    } else {
        GroupId(group_id)
    };
    let owner = scene_owner(cx)?;

    Ok((group, id, owner))
}

/// Sends the camp's schedule to the group's viewers.
fn send_schedule(world: &mut World, group: Entity, owner: Entity, id: GroupId) {
    let Some(info) = blossom::schedule_info(world, owner, id) else {
        return;
    };
    let notify = WorldOwnerBlossomScheduleInfoNotify {
        schedule_info: Some(info),
        ..WorldOwnerBlossomScheduleInfoNotify::default()
    };
    send(world, Recipient::Players(viewers(world, group)), notify);
}

fn viewers(world: &World, group: Entity) -> Vec<Uid> {
    world
        .get::<GroupViewers>(group)
        .map(|viewers| viewers.uids().collect())
        .unwrap_or_default()
}

fn no_camp(id: GroupId) -> ScriptError {
    ScriptError::BadArgument {
        name: "group_id",
        message: format!("group {id} holds no live blossom camp"),
    }
}

fn refused(id: GroupId, code: Retcode) -> ScriptError {
    ScriptError::BadArgument {
        name: "group_id",
        message: format!("the camp of group {id} refused: {code:?}"),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::Recipient;
    use open_shen_proto::game::WorldOwnerBlossomScheduleInfoNotify;

    use open_shen_feature_exploration::open_world::blossom::Blossoms;
    use open_shen_proto::game::BlossomChestCreateNotify;
    use open_shen_world_gadget::chest::blossom::BlossomChest;
    use open_shen_world_group::group::MemberKind;
    use open_shen_world_scene::aoi::viewers_of;

    use crate::testing::{
        BLOSSOM_CHEST, BLOSSOM_DROP, CAMP, CAMP_GROUP, CHEST_CONFIG, Harness, OUTCROP_CONFIG,
        OWNER, REFRESH,
    };

    #[test]
    fn blossom_reads_answer_the_owners_camp_and_0_for_a_group_without_one() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.GetBlossomScheduleStateByGroupId(context, 0))
             Record(context, ScriptLib.GetBlossomRefreshTypeByGroupId(context, 7))
             Record(context, ScriptLib.RefreshBlossomDropRewardByGroupId(context, 7))
             Record(context, ScriptLib.GetBlossomScheduleStateByGroupId(context, 8))
             Record(context, ScriptLib.GetBlossomRefreshTypeByGroupId(context, 8))
             Record(context, ScriptLib.GetBlossomScheduleStateByGroupId(context, 99))",
        );
        assert_eq!(harness.call(), ["0", "0", "-1", "0", "0", "0"]);
        harness.put_camp();
        assert_eq!(harness.call(), ["2", "1", "0", "0", "0", "0"]);
    }

    #[test]
    fn set_blossom_schedule_state_sets_the_camp_and_sends_the_schedule() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.SetBlossomScheduleStateByGroupId(context, 7, 3))
             Record(context, ScriptLib.SetBlossomScheduleStateByGroupId(context, 8, 3))",
        );
        harness.put_camp();

        assert_eq!(harness.call(), ["0", "-1"]);
        assert_eq!(harness.camp().state, 3);
        let sent = harness.sent::<WorldOwnerBlossomScheduleInfoNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Players(vec![OWNER]));
        let info = sent[0].1.schedule_info.clone().unwrap();
        assert_eq!((info.state, info.circle_camp_id), (3, CAMP));
        assert_eq!((info.refresh_id, info.finish_progress), (REFRESH, 2));
    }

    #[test]
    fn add_blossom_schedule_progress_raises_progress_finish_at_the_total() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.AddBlossomScheduleProgressByGroupId(context, 0))",
        );
        harness.put_camp();

        assert_eq!(harness.call(), ["0"]);
        assert_eq!(harness.camp().progress, 1);
        let finish = format!("finish {REFRESH} {CAMP} 1 1");
        assert_eq!(harness.call(), ["0".to_owned(), finish]);
        let sent = harness.sent::<WorldOwnerBlossomScheduleInfoNotify>();
        assert!(
            sent.iter()
                .all(|(to, _)| *to == Recipient::Players(vec![OWNER]))
        );
        let progress: Vec<u32> = sent
            .iter()
            .map(|(_, notify)| notify.schedule_info.clone().unwrap().progress)
            .collect();
        assert_eq!(progress, [1, 2]);
    }

    #[test]
    fn add_blossom_schedule_progress_outside_the_in_progress_state_is_minus_one() {
        let mut harness = Harness::new(
            "ScriptLib.SetBlossomScheduleStateByGroupId(context, 7, 1)
             Record(context, ScriptLib.AddBlossomScheduleProgressByGroupId(context, 7))",
        );
        harness.put_camp();
        assert_eq!(harness.call(), ["-1"]);
        assert_eq!(harness.camp().progress, 0);
    }

    #[test]
    fn refresh_blossom_group_refreshes_the_group_and_starts_the_next_round() {
        let mut harness = Harness::new(
            "step = (step or 0) + 1
             if step == 1 then
                 Record(context, ScriptLib.RefreshBlossomGroup(context, { group_id = 0, suite = 2 }))
             else
                 Record(context, ScriptLib.GetGroupSuite(context, 7))
             end",
        );
        harness.put_camp();

        assert_eq!(harness.call(), ["0", "refreshed 1", "0"]);
        let camp = harness.camp();
        assert_eq!((camp.round, camp.state, camp.progress), (2, 0, 0));
        assert_eq!(harness.call(), ["2"]);
        assert!(outcrop_seen(&harness));
    }

    fn outcrop_seen(harness: &Harness) -> bool {
        let group = harness.group(CAMP_GROUP);
        let outcrop = harness.member(group, MemberKind::Gadget, OUTCROP_CONFIG);

        viewers_of(&harness.world, outcrop) == [OWNER]
    }

    #[test]
    fn a_camp_group_loading_among_a_crowd_refreshes_to_its_camp_suite_and_creates_the_outcrop() {
        let harness = Harness::camped();
        assert_eq!(harness.camp().round, 2);
        assert!(outcrop_seen(&harness));
    }

    #[test]
    fn refresh_blossom_drop_reward_and_refresh_group_are_minus_one_without_a_camp() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.RefreshBlossomDropRewardByGroupId(context, 8))
             Record(context, ScriptLib.RefreshBlossomGroup(context, { group_id = 8, suite = 1 }))
             Record(context, ScriptLib.RefreshBlossomGroup(context, { group_id = 99 }))",
        );
        harness.put_camp();
        assert_eq!(harness.call(), ["-1", "-1", "-1"]);
        assert_eq!(harness.camp().round, 1);
    }

    #[test]
    fn create_blossom_chest_is_minus_one_before_the_camp_finishes_then_creates_the_chest() {
        let mut harness = Harness::new(&format!(
            "Record(context, ScriptLib.CreateBlossomChestByGroupId(context, 0, {CHEST_CONFIG}))"
        ));
        assert_eq!(harness.call(), ["-1"]);
        harness.put_camp();
        assert_eq!(harness.call(), ["-1"]);

        let owner = harness.owner();
        let mut blossoms = harness.world.get_mut::<Blossoms>(owner).unwrap();
        let camp = blossoms.refreshes.get_mut(&REFRESH).unwrap();
        camp.camps.get_mut(&CAMP).unwrap().progress = 2;
        assert_eq!(harness.call(), ["0"]);

        let group = harness.group(CAMP_GROUP);
        let gadget = harness.member(group, MemberKind::Gadget, CHEST_CONFIG);
        let chest = harness.world.get::<BlossomChest>(gadget).unwrap();
        assert_eq!(
            (chest.blossom_chest_id, chest.drop),
            (BLOSSOM_CHEST, BLOSSOM_DROP)
        );
        assert_eq!(chest.refresh_id, REFRESH);
        assert_eq!(chest.qualify, [OWNER].into());
        assert_eq!(chest.remain, [OWNER].into());
        let sent = harness.sent::<BlossomChestCreateNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Players(vec![OWNER]));
        assert_eq!(
            (sent[0].1.refresh_id, sent[0].1.circle_camp_id),
            (REFRESH, CAMP)
        );

        assert_eq!(harness.call(), ["-1"]);
    }
}
