//! Routes from quest and world events into player-watcher's `feed`.

use open_shen_ecs::prelude::{Entity, GameData, PlayerIndex, Registrar, World};
use open_shen_player_quest::event::{ParentQuestStateChanged, QuestStateChanged};
use open_shen_player_quest::state::{ParentQuestState, QuestState};
use open_shen_player_watcher::{SceneClass, WatcherEvent, feed};
use open_shen_types::Uid;
use open_shen_world_combat::AvatarDied;
use open_shen_world_gadget::{Monster, MonsterDied};
use open_shen_world_scene::events::EnteredScene;
use open_shen_world_scene::kind::SceneKind;
use tracing::trace;

pub(super) fn register_quest(r: &mut Registrar) {
    r.on_event(quest_state_changed);
    r.on_event(parent_quest_state_changed);
}

pub(super) fn register_world(r: &mut Registrar) {
    r.on_event(monster_died);
    r.on_event(entered_scene);
    r.on_event(avatar_died);
}

fn quest_state_changed(world: &mut World, event: &QuestStateChanged) {
    if event.state == QuestState::Finished {
        let input = WatcherEvent::QuestFinished {
            quest_id: event.quest_id,
        };
        feed_uid(world, event.uid, &input);
    }
}

fn parent_quest_state_changed(world: &mut World, event: &ParentQuestStateChanged) {
    if event.state == ParentQuestState::Finished {
        let input = WatcherEvent::ParentQuestFinished {
            main_id: event.main_id,
        };
        feed_uid(world, event.uid, &input);
    }
}

/// Official `KillMonsterEvent` reaches the killer alone.
fn monster_died(world: &mut World, event: &MonsterDied) {
    let Some(killer) = event.killer else {
        return;
    };
    let input = WatcherEvent::MonsterKilled {
        group_id: event.group_id,
        config_id: event.config_id,
    };
    feed_uid(world, killer, &input);
}

fn entered_scene(world: &mut World, event: &EnteredScene) {
    feed_uid(world, event.uid, &scene_entered(event.kind));
}

pub(crate) fn scene_entered(kind: SceneKind) -> WatcherEvent {
    let scene = if kind == SceneKind::Dungeon {
        SceneClass::Dungeon
    } else {
        SceneClass::Other
    };
    WatcherEvent::SceneEntered { scene }
}

/// Official `triggerKilledByCertainMonster` names the killer's describe id, monsters only.
fn avatar_died(world: &mut World, event: &AvatarDied) {
    let Some(input) = killed_by(world, event.killer) else {
        return;
    };
    feed_uid(world, event.uid, &input);
}

fn killed_by(world: &World, killer: Option<Entity>) -> Option<WatcherEvent> {
    let monster_id = world.get::<Monster>(killer?)?.monster_id;
    let data = world.resource::<GameData>().0.clone();
    let describe_id = data.monster().monsters.get(monster_id)?.describe_id;
    Some(WatcherEvent::AvatarKilled { describe_id })
}

fn feed_uid(world: &mut World, uid: Uid, input: &WatcherEvent) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        trace!("watcher route for {uid}, who is not in this world, skipped");
        return;
    };
    feed(world, player, input);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_dungeon_entry_counts_as_a_dungeon() {
        assert_eq!(
            scene_entered(SceneKind::Dungeon),
            WatcherEvent::SceneEntered {
                scene: SceneClass::Dungeon
            }
        );
        assert_eq!(
            scene_entered(SceneKind::Room),
            WatcherEvent::SceneEntered {
                scene: SceneClass::Other
            }
        );
    }
}
