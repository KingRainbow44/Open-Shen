//! `QuestTransmitReq`: a quest's transmit point, after official 3.4 `onQuestTransmitReq`.

use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_lua::{LuaError, TableReader, Vm};
use open_shen_player_quest::parent_state;
use open_shen_player_quest::state::ParentQuestState;
use open_shen_proto::game::{QuestTransmitReq, QuestTransmitRsp, Retcode};
use open_shen_types::{MainQuestId, QuestId, SceneId};
use open_shen_world_group::vm::run_lua_call;
use open_shen_world_scene::enter::{
    Destination, Resolved, ScenePresence, TransferDest, TransferReason, begin_transfer, resolve,
};
use open_shen_world_scene::kind::SceneKind;
use tracing::{debug, warn};

use super::quest_entity::share_config;

/// One `quest_data[quest].transmit_points` row; `pos` names a dummy point of `scene_id`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct TransmitPoint {
    scene_id: SceneId,
    pos: Arc<str>,
}

pub(super) fn register(r: &mut Registrar) {
    r.on_request(quest_transmit);
}

fn quest_transmit(world: &mut World, ctx: &HandlerCtx, req: QuestTransmitReq) -> QuestTransmitRsp {
    let quest = QuestId(req.quest_id);
    let retcode = match transmit(world, ctx.player, quest, req.point_id) {
        Ok(()) => Retcode::SUCC,
        Err(Refusal::Fail(why)) => {
            debug!(
                "{} transmits by quest {quest} point {}: {why}",
                ctx.uid, req.point_id
            );
            Retcode::FAIL
        }
        Err(Refusal::Transfer(code)) => Retcode(code.0),
    };

    QuestTransmitRsp {
        quest_id: req.quest_id,
        point_id: req.point_id,
        retcode: retcode.0,
        ..QuestTransmitRsp::default()
    }
}

enum Refusal {
    Fail(&'static str),
    Transfer(open_shen_types::Retcode),
}

fn transmit(
    world: &mut World,
    player: Entity,
    quest: QuestId,
    point_id: u32,
) -> Result<(), Refusal> {
    let data = world.resource::<GameData>().0.clone();
    let main = data.quest().subs.get(quest).map(|row| row.main);
    let state = main.and_then(|main| parent_state(world, player, main));
    let main = running_parent(main, state).map_err(Refusal::Fail)?;

    let read = run_lua_call(world, |vm, _| read_point(vm, main, quest, point_id));
    let point = match read {
        Ok(Ok(point)) => point.ok_or(Refusal::Fail("no such transmit point"))?,
        Ok(Err(error)) => {
            warn!("quest {quest}: share config of {main} unreadable: {error}");
            return Err(Refusal::Fail("no share config"));
        }
        Err(error) => {
            warn!("quest {quest}: no script VM: {error}");
            return Err(Refusal::Fail("no script VM"));
        }
    };

    let dest = TransferDest::DummyPoint {
        scene_id: point.scene_id,
        name: point.pos,
    };
    let Resolved::Here(at) = resolve(world, player, &dest).map_err(Refusal::Transfer)? else {
        return Err(Refusal::Fail("the point is in another world"));
    };
    let current = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene_id);
    entered_scene(&at, current).map_err(Refusal::Fail)?;

    begin_transfer(world, player, dest, TransferReason::ClientTransmit)
        .map_err(Refusal::Transfer)?;
    Ok(())
}

/// The parent of a quest with a row, refused unless it is running.
fn running_parent(
    main: Option<MainQuestId>,
    state: Option<ParentQuestState>,
) -> Result<MainQuestId, &'static str> {
    let main = main.ok_or("no quest row")?;
    if state != Some(ParentQuestState::None) {
        return Err("parent not running");
    }
    Ok(main)
}

/// Official reuses the current scene only by id, and never creates a dungeon scene here.
fn entered_scene(dest: &Destination, current: Option<SceneId>) -> Result<(), &'static str> {
    if dest.kind == SceneKind::Dungeon && current != Some(dest.scene_id) {
        return Err("dungeon scene not entered");
    }

    Ok(())
}

/// Official `findTransmitPointConfig` looks in `quest_data` only, never in `rewind_data`.
fn read_point(
    vm: &mut Vm,
    main: MainQuestId,
    quest: QuestId,
    point_id: u32,
) -> Result<Option<TransmitPoint>, LuaError> {
    share_config(vm, main, |root| {
        let Some(data) = root.child("quest_data")? else {
            return Ok(None);
        };
        let Some(entry) = data.child(&quest.to_string())? else {
            return Ok(None);
        };
        for row in entry.list("transmit_points")? {
            if row.req::<u32>("point_id")? == point_id {
                return transmit_point(&row).map(Some);
            }
        }
        Ok(None)
    })
}

fn transmit_point(row: &TableReader) -> Result<TransmitPoint, LuaError> {
    Ok(TransmitPoint {
        scene_id: SceneId(row.req("scene_id")?),
        pos: row.req::<String>("pos")?.into(),
    })
}

#[cfg(test)]
mod tests {
    use open_shen_lua::{SandboxSpec, ScriptCache, VmLimits};
    use open_shen_types::Vec3;

    use super::*;

    const SHARE: &str = r#"
        main_id = 357
        rewind_data = {}
        rewind_data["35722"] = {
            transmit_points = { { point_id = 2, scene_id = 3, pos = "Rewound" } },
        }
        quest_data = {}
        quest_data["35722"] = {
            transmit_points = {
                { point_id = 1, scene_id = 3, pos = "Q35707Player" },
                { point_id = 3, scene_id = 1001, pos = "RoomPoint" },
            },
        }
        quest_data["35723"] = { npcs = {} }
    "#;

    fn vm() -> Vm {
        let files = [(
            "Quest/Share/Q357ShareConfig.lua".to_owned(),
            SHARE.as_bytes().to_vec(),
        )];
        let cache = ScriptCache::preload(files);
        let sandbox = SandboxSpec { constants: vec![] };
        Vm::new(cache, &sandbox, VmLimits::default()).unwrap()
    }

    #[test]
    fn a_transmit_point_is_found_by_id_under_the_quests_quest_data_only() {
        let mut vm = vm();
        let main = MainQuestId(357);
        let quest = QuestId(35722);

        let first = read_point(&mut vm, main, quest, 1).unwrap();
        let expected = TransmitPoint {
            scene_id: SceneId(3),
            pos: "Q35707Player".into(),
        };
        assert_eq!(first, Some(expected));
        let room = read_point(&mut vm, main, quest, 3).unwrap().unwrap();
        assert_eq!((room.scene_id, &*room.pos), (SceneId(1001), "RoomPoint"));

        assert_eq!(read_point(&mut vm, main, quest, 2).unwrap(), None);
        assert_eq!(read_point(&mut vm, main, QuestId(35723), 1).unwrap(), None);
        assert_eq!(read_point(&mut vm, main, QuestId(35724), 1).unwrap(), None);
    }

    #[test]
    fn a_main_without_a_share_config_is_an_error() {
        let mut vm = vm();
        assert!(read_point(&mut vm, MainQuestId(358), QuestId(35801), 1).is_err());
    }

    #[test]
    fn only_a_running_parent_of_a_known_quest_may_transmit() {
        let main = Some(MainQuestId(357));
        assert_eq!(
            running_parent(main, Some(ParentQuestState::None)),
            Ok(MainQuestId(357))
        );
        assert!(running_parent(None, Some(ParentQuestState::None)).is_err());
        assert!(running_parent(main, None).is_err());
        assert!(running_parent(main, Some(ParentQuestState::Finished)).is_err());
        assert!(running_parent(main, Some(ParentQuestState::Failed)).is_err());
    }

    #[test]
    fn a_dungeon_point_is_reachable_only_from_inside_that_dungeon_scene() {
        let dest = |scene_id, kind| Destination {
            scene_id: SceneId(scene_id),
            kind,
            pos: Vec3::ZERO,
            rot: Vec3::ZERO,
            dungeon: None,
        };
        let dungeon = dest(20134, SceneKind::Dungeon);
        let big_world = dest(3, SceneKind::BigWorld);

        assert_eq!(entered_scene(&dungeon, Some(SceneId(20134))), Ok(()));
        assert!(entered_scene(&dungeon, Some(SceneId(3))).is_err());
        assert!(entered_scene(&dungeon, Some(SceneId(20020))).is_err());
        assert!(entered_scene(&dungeon, None).is_err());
        assert_eq!(entered_scene(&big_world, Some(SceneId(20020))), Ok(()));
    }
}
