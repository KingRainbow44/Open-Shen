//! `QuestTransmitReq`: teleports the player to a quest's transmit point.

use open_shen_ecs::prelude::*;
use open_shen_player_quest::scripts::{ScriptPoint, TransmitPointScript};
use open_shen_player_quest::state::ParentQuestState;
use open_shen_player_quest::{QuestScripts, parent_state};
use open_shen_proto::game::{QuestTransmitReq, QuestTransmitRsp, Retcode};
use open_shen_types::{MainQuestId, PointId, QuestId, SceneId};
use open_shen_world_dungeon::{StoryRevive, replace_rule, set_story_revive};
use open_shen_world_scene::enter::{
    Destination, Resolved, ScenePresence, TransferDest, TransferReason, begin_transfer_or_queue,
    resolve,
};
use open_shen_world_scene::events::TransferFinished;
use open_shen_world_scene::kind::SceneKind;
use tracing::debug;

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.on_request(quest_transmit);
    r.on_event(transmit_arrived);
}

/// The revive spot of the last transmit asked for, set once the player arrives.
#[derive(Component)]
struct ReviveOnArrival {
    scene_id: SceneId,
    spot: StoryRevive,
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

    let scripts = world
        .get_resource::<QuestScripts>()
        .ok_or(Refusal::Fail("no quest scripts loaded"))?;
    let transmit =
        transmit_point(scripts, main, quest, PointId(point_id)).map_err(Refusal::Fail)?;
    let set_revive_point = transmit.set_revive_point;
    let dest = destination(&transmit.point).ok_or(Refusal::Fail("transmit point never placed"))?;

    let Resolved::Here(at) = resolve(world, player, &dest).map_err(Refusal::Transfer)? else {
        return Err(Refusal::Fail("the point is in another world"));
    };

    // Checked again when a held move runs: the quest or the scene may have changed by then.
    let still_wanted = move |world: &World, player| {
        running_parent(Some(main), parent_state(world, player, main))?;
        let current = world
            .get::<ScenePresence>(player)
            .map(|presence| presence.scene_id);
        entered_scene(&at, current)
    };
    still_wanted(world, player).map_err(Refusal::Fail)?;

    let replace = replace_rule(world);
    let reason = TransferReason::ClientTransmit;
    begin_transfer_or_queue(world, player, dest, reason, replace, still_wanted)
        .map_err(Refusal::Transfer)?;

    let mut player = world.entity_mut(player);
    player.remove::<ReviveOnArrival>();
    if set_revive_point {
        let spot = StoryRevive { pos: at.pos, rot: at.rot };
        player.insert(ReviveOnArrival { scene_id: at.scene_id, spot });
    }

    Ok(())
}

/// A held transmit may never run, so its spot waits for the arrival.
fn transmit_arrived(world: &mut World, finished: &TransferFinished) {
    if finished.reason != TransferReason::ClientTransmit {
        return;
    }

    let player = world.resource::<PlayerIndex>().get(finished.uid);
    let arrived = player.and_then(|player| world.entity_mut(player).take::<ReviveOnArrival>());
    if let Some(ReviveOnArrival { scene_id, spot }) = arrived
        && scene_id == finished.scene_id
    {
        set_story_revive(world, scene_id, spot);
    }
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

/// A dungeon scene is reused only when it is the current one.
///
/// None is created here.
fn entered_scene(dest: &Destination, current: Option<SceneId>) -> Result<(), &'static str> {
    if dest.kind == SceneKind::Dungeon && current != Some(dest.scene_id) {
        return Err("dungeon scene not entered");
    }

    Ok(())
}

/// The pose resolved at load.
///
/// A `[3_340100040:x,y,z,...]` name is no dummy point to look up.
fn destination(point: &ScriptPoint) -> Option<TransferDest> {
    let placed = point.placed?;
    Some(TransferDest::Pos {
        scene_id: point.scene_id,
        pos: placed.pos,
        rot: Some(placed.rot),
    })
}

/// Looks in `quest_data` only, never in `rewind_data`.
fn transmit_point(
    scripts: &QuestScripts,
    main: MainQuestId,
    quest: QuestId,
    point_id: PointId,
) -> Result<&TransmitPointScript, &'static str> {
    let parent = scripts
        .parents()
        .get(&main)
        .ok_or("the parent has no share config")?;
    parent
        .quest
        .get(&quest)
        .and_then(|script| {
            script
                .transmit_points
                .iter()
                .find(|point| point.point_id == point_id)
        })
        .ok_or("no such transmit point")
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};

    use open_shen_player_quest::scripts::{ParentQuestScript, Placement, QuestScript};
    use open_shen_types::Vec3;

    use super::*;

    const MAIN: MainQuestId = MainQuestId(357);
    const FIGHT: QuestId = QuestId(35722);

    fn transmit(point_id: u32, scene_id: u32, name: &str) -> TransmitPointScript {
        TransmitPointScript {
            point_id: PointId(point_id),
            point: ScriptPoint {
                scene_id: SceneId(scene_id),
                name: name.into(),
                placed: None,
            },
            set_revive_point: false,
        }
    }

    fn scripts() -> QuestScripts {
        let rewound = QuestScript {
            transmit_points: vec![transmit(2, 3, "Rewound")],
            ..QuestScript::default()
        };
        let fight = QuestScript {
            transmit_points: vec![
                transmit(1, 3, "Q35707Player"),
                transmit(3, 1001, "RoomPoint"),
            ],
            ..QuestScript::default()
        };
        let parent = ParentQuestScript {
            rewind: BTreeMap::from([(FIGHT, rewound)]),
            quest: BTreeMap::from([(FIGHT, fight), (QuestId(35723), QuestScript::default())]),
            ..ParentQuestScript::default()
        };

        QuestScripts::resolve(HashMap::from([(MAIN, parent)]), |_, _| None).0
    }

    #[test]
    fn a_transmit_point_is_found_by_id_under_the_quests_quest_data_only() {
        let scripts = scripts();
        let found = |main, quest, point_id| {
            transmit_point(&scripts, main, quest, PointId(point_id))
                .ok()
                .map(|transmit| (transmit.point.scene_id, transmit.point.name.to_string()))
        };

        let first = found(MAIN, FIGHT, 1);
        assert_eq!(first, Some((SceneId(3), "Q35707Player".to_owned())));
        let room = found(MAIN, FIGHT, 3);
        assert_eq!(room, Some((SceneId(1001), "RoomPoint".to_owned())));

        assert_eq!(found(MAIN, FIGHT, 2), None);
        assert_eq!(found(MAIN, QuestId(35723), 1), None);
        assert_eq!(found(MAIN, QuestId(35724), 1), None);
        assert_eq!(found(MainQuestId(358), QuestId(35801), 1), None);
    }

    #[test]
    fn a_parent_with_no_share_config_is_told_apart_from_a_missing_point() {
        let scripts = scripts();
        let refused = |main, quest| transmit_point(&scripts, main, quest, PointId(1)).err();

        let unlisted = refused(MAIN, QuestId(35724));
        let unconfigured = refused(MainQuestId(75145), QuestId(7514502));

        assert_eq!(unlisted, Some("no such transmit point"));
        assert_eq!(unconfigured, Some("the parent has no share config"));
    }

    #[test]
    fn a_transmit_goes_to_the_points_placed_pose_and_never_to_an_unplaced_one() {
        let placement = Placement {
            pos: Vec3::new(3231.22, 483.676, 4261.957),
            rot: Vec3::new(0.0, 60.481, 0.0),
        };

        let mut point = ScriptPoint {
            scene_id: SceneId(3),
            name: "[3_340100040:3231.220,483.676,4261.957,0.000,60.481,0.000]".into(),
            placed: Some(placement),
        };

        let placed = TransferDest::Pos {
            scene_id: SceneId(3),
            pos: placement.pos,
            rot: Some(placement.rot),
        };

        assert_eq!(destination(&point), Some(placed));
        point.placed = None;
        assert_eq!(destination(&point), None);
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
