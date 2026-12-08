use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::scene_progress::{ChainNotify, chain_level, set_chain_level as set};
use open_shen_resources::GadgetChainRow;
use open_shen_types::Uid;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::{Group, GroupIndex};
use open_shen_world_scene::scene::SceneRoot;
use tracing::debug;

use super::owner_player;
use crate::bind::cx::ScriptCx;
use crate::bind::{OrZero, bind};
use crate::error::ScriptError;

pub(super) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "GetChainLevel", get_chain_level)?;
    bind(lua, lib, "SetChainLevel", set_chain_level)
}

/// The owner's record for the owner's uid, else that online player's.
///
/// 0 on a miss.
fn get_chain_level(cx: &mut ScriptCx, (uid, chain_id): (u32, u32)) -> Result<OrZero, ScriptError> {
    let uid = Uid(uid);
    let player = if uid == cx.frame.owner_uid {
        owner_player(cx)?
    } else {
        let player = cx.world.resource::<PlayerIndex>().get(uid);
        player.ok_or(ScriptError::NoPlayer(uid))?
    };

    chain_row(cx, chain_id)?;
    let level = chain_level(cx.world, player, chain_id).ok_or(ScriptError::BadArgument {
        name: "chain_id",
        message: format!("{uid} has no record of chain {chain_id}"),
    })?;

    Ok(OrZero(level.into()))
}

/// Answers -1 without the owner, the row or its `isAllowLuaRevise`.
///
/// Past `maxLevel` only logs.
fn set_chain_level(
    cx: &mut ScriptCx,
    (chain_id, target_level, is_notify): (u32, u32, bool),
) -> Result<i64, ScriptError> {
    let owner = owner_player(cx)?;
    let row = chain_row(cx, chain_id)?;
    if !row.is_allow_lua_revise {
        return Err(ScriptError::BadArgument {
            name: "chain_id",
            message: format!("chain {chain_id} does not allow a Lua revise"),
        });
    }

    if target_level > row.max_level {
        debug!(
            "chain {chain_id} level {target_level} past its max {}",
            row.max_level
        );
    }

    let notify = if is_notify {
        ChainNotify::Send
    } else {
        ChainNotify::Silent
    };

    set(cx.world, owner, chain_id, target_level, notify);

    Ok(0)
}

fn chain_row(cx: &ScriptCx, chain_id: u32) -> Result<GadgetChainRow, ScriptError> {
    let data = &cx.world.resource::<GameData>().0;
    let row = data.gadget().chains.get(chain_id);

    row.cloned().ok_or(ScriptError::BadArgument {
        name: "chain_id",
        message: format!("no gadget chain row {chain_id}"),
    })
}

/// Raises `EVENT_GADGET_CHAIN_LEVEL_CHANGE` on each group a block registers for the chain.
pub(crate) fn on_chain_level_changed(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::GadgetChainLevelChanged { chain_id, old_level, level } = event.kind else {
        return;
    };

    if event.uid != world.resource::<WorldOwner>().uid {
        return;
    }

    let mut scenes = world.query::<(Entity, &SceneRoot)>();
    let mut scenes: Vec<_> = scenes
        .iter(world)
        .map(|(scene, root)| (root.id, scene))
        .collect();
    scenes.sort();
    for (_, scene) in scenes {
        for group in registered_groups(world, scene, chain_id) {
            let evt = ScriptEvent {
                param1: old_level.into(),
                param2: level.into(),
                source_name: chain_id.to_string(),
                uid: Some(event.uid),
                ..ScriptEvent::default()
            };
            let target = GroupTarget::Group(group);
            raise(
                world,
                GroupEvent::new(EventType::GadgetChainLevelChange, target, evt),
            );
        }
    }
}

/// The scene's groups whose block entry lists 3101 and whose condition, if any, names the chain.
fn registered_groups(world: &World, scene: Entity, chain_id: u32) -> Vec<Entity> {
    let code = EventType::GadgetChainLevelChange.code();
    let groups = world.resource::<GroupIndex>().of_scene(scene);

    groups
        .into_iter()
        .map(|(_, group)| group)
        .filter(|&group| {
            world.get::<Group>(group).is_some_and(|held| {
                let condition = held.entry.chain_condition.as_ref();
                held.entry.register_events.contains(&code)
                    && condition.is_none_or(|chains| chains.contains(&chain_id))
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_ecs::prelude::*;
    use open_shen_player_core::scene_progress::{GadgetChains, chain_level};
    use open_shen_proto::game::GadgetChainLevelChangeNotify;
    use open_shen_resources::{GadgetChainRow, GadgetTables, Table as ResourceTable};
    use open_shen_types::Uid;
    use open_shen_world_group::consts::EventType;
    use open_shen_world_group::group::Group;

    use crate::testing::{Harness, OWNER, group_script};

    const SEEDED: u32 = 100001;
    const REVISABLE: u32 = 100004;
    const GUEST: Uid = Uid(2);

    /// Group 7 runs `calls` on a Lua notify.
    ///
    /// 8 and 9 record chain changes, only 8 registers 3101.
    fn harness(calls: &str) -> Harness {
        let caller = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            &format!("function action_call(context, evt)\n{calls}\nend"),
        );
        let listener = group_script(
            &[],
            &[("EVENT_GADGET_CHAIN_LEVEL_CHANGE", "action_change")],
            "function action_change(context, evt)\n\
             Record(context, evt.source_name .. ' ' .. evt.param1 .. ' ' .. evt.param2)\nend",
        );
        let mut harness = Harness::new(&[(7, &caller), (8, &listener), (9, &listener)]);
        let row = |chain_id, max_level, is_allow_lua_revise| GadgetChainRow {
            chain_id,
            init_level: 0,
            max_level,
            is_allow_lua_revise,
            ..GadgetChainRow::default()
        };

        let rows = vec![row(SEEDED, 5, false), row(REVISABLE, 5, true)];
        harness.set_gadget_tables(GadgetTables {
            chains: ResourceTable::from_rows("chains", rows).unwrap(),
            ..GadgetTables::default()
        });

        let owner = harness.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        let chains = GadgetChains(BTreeMap::from([(SEEDED, 2), (REVISABLE, 1)]));
        harness.world.entity_mut(owner).insert(chains);
        harness.load(7);
        let registered = harness.load(8);
        harness.load(9);
        let mut group = harness.world.get_mut::<Group>(registered).unwrap();
        group.entry.register_events = vec![EventType::GadgetChainLevelChange.code()];

        harness
    }

    fn call(harness: &mut Harness) -> Vec<String> {
        let group = harness.group(7);
        harness.notify(group);

        harness.log()
    }

    #[test]
    fn get_chain_level_reads_the_owners_and_a_guests_records_and_0_on_a_miss() {
        let mut harness = harness(
            "Record(context, ScriptLib.GetChainLevel(context, 1, 100001))
             Record(context, ScriptLib.GetChainLevel(context, 2, 100001))
             Record(context, ScriptLib.GetChainLevel(context, 1, 100099))
             Record(context, ScriptLib.GetChainLevel(context, 3, 100001))",
        );
        let guest = harness.enter_guest(GUEST);
        let chains = GadgetChains(BTreeMap::from([(SEEDED, 4)]));
        harness.world.entity_mut(guest).insert(chains);

        assert_eq!(call(&mut harness), ["7 2", "7 4", "7 0", "7 0"]);
    }

    #[test]
    fn set_chain_level_answers_official_codes_and_clamps_to_the_max() {
        let mut harness = harness(
            "Record(context, ScriptLib.SetChainLevel(context, 100004, 9, true))
             Record(context, ScriptLib.SetChainLevel(context, 100001, 1, true))
             Record(context, ScriptLib.SetChainLevel(context, 100099, 1, true))",
        );
        let owner = harness.world.resource::<PlayerIndex>().get(OWNER).unwrap();

        let log = call(&mut harness);

        assert_eq!(log, ["7 0", "7 -1", "7 -1", "8 100004 1 5"]);
        assert_eq!(chain_level(&harness.world, owner, REVISABLE), Some(5));
        assert_eq!(chain_level(&harness.world, owner, SEEDED), Some(2));
    }

    #[test]
    fn a_chain_level_change_raises_the_change_event_only_on_registered_groups() {
        let mut harness = harness("ScriptLib.SetChainLevel(context, 100004, 3, false)");
        let owner = harness.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        harness.world.resource_mut::<Outbox>().take();

        assert_eq!(call(&mut harness), ["8 100004 1 3"]);
        assert_eq!(chain_level(&harness.world, owner, REVISABLE), Some(3));
        let notified = harness
            .world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .any(|out| GadgetChainLevelChangeNotify::try_from(out.packet).is_ok());
        assert!(!notified);
    }

    #[test]
    fn a_chain_condition_limits_the_change_event_to_the_chains_it_names() {
        let mut harness = harness(
            "ScriptLib.SetChainLevel(context, 100004, 3, false)
             ScriptLib.SetChainLevel(context, 100004, 4, false)",
        );
        let conditioned = harness.group(9);
        let mut group = harness.world.get_mut::<Group>(conditioned).unwrap();
        group.entry.register_events = vec![EventType::GadgetChainLevelChange.code()];
        group.entry.chain_condition = Some(vec![SEEDED]);
        assert_eq!(call(&mut harness), ["8 100004 1 3", "8 100004 3 4"]);

        let mut group = harness.world.get_mut::<Group>(conditioned).unwrap();
        group.entry.chain_condition = Some(vec![SEEDED, REVISABLE]);
        let log = call(&mut harness);

        assert_eq!(
            log,
            [
                "8 100004 4 3",
                "9 100004 4 3",
                "8 100004 3 4",
                "9 100004 3 4"
            ]
        );
    }
}
