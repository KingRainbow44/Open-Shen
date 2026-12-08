//! The card game tavern and duel dungeon: entries reseat the tavern or brief a running duel.

use open_shen_ecs::prelude::*;
use open_shen_feature_gcg::duel::{self, DUEL_DUNGEON};
use open_shen_feature_gcg::intent::{BroadcastTavernInfo, BroadcastTavernNpcs, RefreshTavernCats};
use open_shen_feature_gcg::tavern::scene::{self, TavernEntry, TavernIds};
use open_shen_feature_gcg::tavern::{self, SCENE_BUILDER_OPEN_STATE};
use open_shen_lua::ScriptEvent;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_proto::game::{GCGSettleOptionReq, GCGSettleOptionRsp};
use open_shen_types::Uid;
use open_shen_world_dungeon::{DungeonLeft, DungeonScene, dungeon_of};
use open_shen_world_group::api::{find_group, notify_lua};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::GroupTarget;
use open_shen_world_scene::events::{EnteredScene, LeftScene};
use open_shen_world_scene::scene::{players_in_scene, scene_entity};
use open_shen_world_scene::world::WorldState;
use tracing::debug;

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.on_event(on_left_scene);
    r.on_event(on_entered_scene);
    r.on_event(brief_running_duel);
    r.on_event(on_dungeon_left);
    r.on_event(on_player_event);
    r.on_intent(refresh_cats);
    r.on_intent(broadcast_npcs);
    r.on_intent(broadcast_info);
    r.on_request(settle_option);
}

/// The scene left last was a duel table.
#[derive(Component, Clone, Copy, Debug)]
struct LeftDuelLast;

/// The owner left their own tavern, and the destination is read at once.
#[derive(Component, Clone, Copy, Debug)]
struct LeftTavernLast;

fn on_left_scene(world: &mut World, left: &LeftScene) {
    let Some(ids) = tavern_ids(world) else {
        return;
    };

    if left.scene_id != ids.scene_id || world.resource::<WorldState>().owner != left.uid {
        return;
    }

    if let Some(player) = world.resource::<PlayerIndex>().get(left.uid) {
        world.entity_mut(player).insert(LeftTavernLast);
    }
}

fn on_dungeon_left(world: &mut World, left: &DungeonLeft) {
    if left.dungeon_id != DUEL_DUNGEON {
        return;
    }

    if let Some(player) = world.resource::<PlayerIndex>().get(left.uid) {
        world.entity_mut(player).insert(LeftDuelLast);
        tavern::on_owner_leave_duel(world, player, left.uid);
    }
}

/// Takes the last-scene marks, which last one scene entry, and enters the tavern.
fn on_entered_scene(world: &mut World, entered: &EnteredScene) {
    let index = world.resource::<PlayerIndex>();
    let (Some(player), owner) = (index.get(entered.uid), index.get(entered.owner_uid)) else {
        return;
    };

    let after_duel = world.entity_mut(player).take::<LeftDuelLast>().is_some();
    let left_tavern = world.entity_mut(player).take::<LeftTavernLast>().is_some();
    if left_tavern && !in_duel_dungeon(world, player) {
        tavern::on_owner_leave_tavern(world, player, entered.uid);
    }

    if entered.uid == entered.owner_uid && in_duel_dungeon(world, player) {
        tavern::on_owner_enter_duel(world, player, entered.uid);
    }

    enter_tavern(world, entered, owner, after_duel);
}

fn enter_tavern(
    world: &mut World,
    entered: &EnteredScene,
    owner: Option<Entity>,
    after_duel: bool,
) {
    let Some(ids) = tavern_ids(world) else {
        return;
    };

    if entered.scene_id != ids.scene_id {
        return;
    }

    let Some(owner) = owner else {
        return debug!("{entered:?} names a player outside this world, ignored");
    };

    let tavern = scene_entity(world, ids.scene_id);
    let entry = TavernEntry {
        players: tavern.map_or(0, |tavern| players_in_scene(world, tavern).len()),
        after_duel,
        owner_in_duel_dungeon: in_duel_dungeon(world, owner),
    };

    tavern::on_enter_tavern(world, entered.uid, owner);
    scene::on_enter_tavern(world, entered.uid, owner, entered.owner_uid, entry);
}

/// Briefs a running duel, only outside the duel dungeon.
fn brief_running_duel(world: &mut World, entered: &EnteredScene) {
    let Some(player) = world.resource::<PlayerIndex>().get(entered.uid) else {
        return;
    };
    if !in_duel_dungeon(world, player) {
        duel::brief_running_duel(world, player);
    }
}

/// Reseats the owner's tavern when the scene builder state opens while someone is in it.
fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::OpenStateChanged { id, value } = event.kind else {
        return;
    };

    if id != SCENE_BUILDER_OPEN_STATE || value == 0 {
        return;
    }

    let Some(tavern) = own_tavern(world, event.uid) else {
        return;
    };

    if !players_in_scene(world, tavern).is_empty() {
        scene::reseat_and_broadcast(world, event.player, event.uid);
    }
}

/// Tells the tavern group to refresh its suite.
///
/// Only a loaded group hears it.
fn refresh_cats(world: &mut World, intent: RefreshTavernCats) {
    let Some(ids) = tavern_ids(world) else {
        return;
    };

    let Some(tavern) = own_tavern(world, intent.uid) else {
        return debug!("{intent:?} outside the owner's own world, ignored");
    };

    let Some(group) = find_group(world, tavern, ids.group_id) else {
        return debug!("{intent:?} finds tavern group {} unloaded", ids.group_id.0);
    };

    let event = ScriptEvent {
        event_type: i64::from(EventType::GcgTavernSceneRefresh.code()),
        param1: i64::from(intent.suite),
        uid: Some(intent.uid),
        ..Default::default()
    };

    notify_lua(world, GroupTarget::Group(group), event);
}

fn broadcast_npcs(world: &mut World, intent: BroadcastTavernNpcs) {
    let Some(tavern) = own_tavern(world, intent.uid) else {
        return;
    };
    for uid in players_in_scene(world, tavern) {
        send(world, Recipient::Player(uid), intent.notify.clone());
    }
}

fn broadcast_info(world: &mut World, intent: BroadcastTavernInfo) {
    let Some(tavern) = own_tavern(world, intent.uid) else {
        return;
    };
    for uid in players_in_scene(world, tavern) {
        send(world, Recipient::Player(uid), intent.notify.clone());
    }
}

fn settle_option(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GCGSettleOptionReq,
) -> GCGSettleOptionRsp {
    let at_duel_table = in_duel_dungeon(world, ctx.player);
    duel::on_settle_option(world, ctx, req, at_duel_table)
}

fn tavern_ids(world: &World) -> Option<TavernIds> {
    let data = &world.resource::<GameData>().0;
    TavernIds::from_const_values(&data.item().const_values)
}

/// The owner's tavern scene, when this world is the owner's own and has it.
fn own_tavern(world: &World, owner: Uid) -> Option<Entity> {
    if world.resource::<WorldState>().owner != owner {
        return None;
    }

    scene_entity(world, tavern_ids(world)?.scene_id)
}

fn in_duel_dungeon(world: &World, player: Entity) -> bool {
    let dungeon = dungeon_of(world, player).and_then(|scene| world.get::<DungeonScene>(scene));
    dungeon.is_some_and(|dungeon| dungeon.def.id == DUEL_DUNGEON)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_proto::game::EnterType;
    use open_shen_types::SceneId;
    use open_shen_world_dungeon::QuitReason;
    use open_shen_world_scene::kind::SceneKind;

    use super::*;
    use crate::runtime::testing::fixture_pack;

    const UID: Uid = Uid(10001);

    #[test]
    fn leaving_the_duel_marks_only_the_next_scene_entry() {
        let mut world = World::new();
        world.insert_resource(GameData(Arc::new(fixture_pack())));
        let player = spawn_player(&mut world, UID).unwrap();
        let left = DungeonLeft {
            uid: UID,
            dungeon_id: DUEL_DUNGEON,
            reason: QuitReason::Client,
        };

        let elsewhere = EnteredScene {
            uid: UID,
            scene_id: SceneId(3),
            kind: SceneKind::BigWorld,
            owner_uid: UID,
            enter_type: EnterType::ENTER_JUMP,
        };

        on_dungeon_left(&mut world, &left);
        let marked = world.entity(player).contains::<LeftDuelLast>();
        on_entered_scene(&mut world, &elsewhere);

        assert!(marked);
        assert!(!world.entity(player).contains::<LeftDuelLast>());
    }
}
