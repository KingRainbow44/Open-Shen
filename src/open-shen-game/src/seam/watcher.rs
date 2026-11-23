//! Routes from quest and world events into player-watcher's `feed`.

use open_shen_ecs::prelude::{Entity, GameData, PlayerIndex, Registrar, World};
use open_shen_player_quest::event::{ParentQuestStateChanged, QuestStateChanged};
use open_shen_player_quest::state::{ParentQuestState, QuestState};
use open_shen_player_watcher::{SceneClass, WatcherEvent, feed};
use open_shen_types::Uid;
use open_shen_world_combat::AvatarDied;
use open_shen_world_gadget::{BossKilledByHate, Gadget, Monster, MonsterDied};
#[cfg(feature = "world-play")]
use open_shen_world_play::{GalleryId, GallerySettled, StopReason};
#[cfg(feature = "world-play")]
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::events::EnteredScene;
use open_shen_world_scene::kind::SceneKind;
use tracing::trace;

/// Official `findTopOwner` gives up after ten owners.
const OWNER_HOPS: usize = 10;

pub(super) fn register_quest(r: &mut Registrar) {
    r.on_event(quest_state_changed);
    r.on_event(parent_quest_state_changed);
}

pub(super) fn register_world(r: &mut Registrar) {
    r.on_event(monster_died);
    r.on_event(boss_killed_by_hate);
    r.on_event(entered_scene);
    r.on_event(avatar_died);
}

#[cfg(feature = "world-play")]
pub(super) fn register_play(r: &mut Registrar) {
    r.on_event(gallery_settled);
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

fn boss_killed_by_hate(world: &mut World, event: &BossKilledByHate) {
    let input = WatcherEvent::BossKilledByHate {
        monster_id: event.monster_id,
    };
    for &uid in &event.uids {
        feed_uid(world, uid, &input);
    }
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

/// Official `Avatar::onDie` reads the killer's top owner, so a gadget a monster owns counts too.
fn killed_by(world: &World, killer: Option<Entity>) -> Option<WatcherEvent> {
    let top = top_owner_or_self(world, killer?);
    let monster_id = world.get::<Monster>(top)?.monster_id;
    let data = &world.resource::<GameData>().0;
    let describe_id = data.monster().creature_describe_id(monster_id)?;
    Some(WatcherEvent::AvatarKilled { describe_id })
}

/// Official `findTopOwnerOrSelf` over gadget owners, the only ones kept; past ten hops, self.
fn top_owner_or_self(world: &World, entity: Entity) -> Entity {
    let owner = |of| world.get::<Gadget>(of).and_then(|gadget| gadget.owner);
    let mut top = entity;
    for _ in 0..OWNER_HOPS {
        let Some(next) = owner(top) else {
            return top;
        };
        top = next;
    }

    if owner(top).is_none() { top } else { entity }
}

/// Official `onGalleryTimer` tells the gallery's players standing in its scene, no one else.
#[cfg(feature = "world-play")]
fn gallery_settled(world: &mut World, event: &GallerySettled) {
    let Some(input) = gallery_time_up(event.result.reason, event.gallery_id) else {
        return;
    };
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let in_scene = world
        .get::<ScenePresence>(player)
        .is_some_and(|presence| presence.scene == event.scene);

    if in_scene {
        feed(world, player, &input);
    }
}

/// Official `GalleryTimeUpEvent` comes from the timer alone, not from any other stop.
#[cfg(feature = "world-play")]
fn gallery_time_up(reason: StopReason, gallery_id: GalleryId) -> Option<WatcherEvent> {
    let input = WatcherEvent::GalleryTimeUp {
        gallery_id: gallery_id.0,
    };
    (reason == StopReason::TimeUp).then_some(input)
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
    use std::sync::Arc;

    use open_shen_proto::game::{GadgetBornType, MonsterBornType};
    use open_shen_resources::{MonsterDescribeRow, MonsterTables, ResourcePack, Table};
    use open_shen_types::{GadgetId, MonsterId};
    use open_shen_world_gadget::{Gadget, GadgetType, MonsterKind};

    use super::*;

    const HILICHURL: MonsterId = MonsterId(21010101);

    fn world_with_hilichurl() -> (World, Entity) {
        let mut pack = ResourcePack::for_tests("7.2.0");
        let describe = MonsterDescribeRow {
            id: 10101,
            ..MonsterDescribeRow::default()
        };
        pack.set_monster(MonsterTables {
            describes: Table::from_rows("describes", vec![describe]).unwrap(),
            ..MonsterTables::default()
        });
        let mut world = World::new();
        world.insert_resource(GameData(Arc::new(pack)));
        let monster = world
            .spawn(Monster {
                monster_id: HILICHURL,
                kind: MonsterKind::Ordinary,
                born: MonsterBornType::default(),
                level: 1,
                pose_id: 0,
                init_pose_id: 0,
                affixes: Vec::new(),
                is_elite: false,
                title_id: 0,
                special_name_id: 0,
                drop: None,
                weapons: Vec::new(),
                ai_config_id: 0,
                drop_tag: None,
            })
            .id();
        (world, monster)
    }

    fn spawn_gadget(world: &mut World, owner: Option<Entity>) -> Entity {
        let gadget = Gadget {
            gadget_id: GadgetId(42001001),
            kind: GadgetType::Unknown,
            born: GadgetBornType::default(),
            owner,
            mark_flag: 0,
            interact_id: None,
        };
        world.spawn(gadget).id()
    }

    #[test]
    fn a_death_to_a_monster_s_gadget_counts_as_the_monster() {
        let (mut world, monster) = world_with_hilichurl();
        let bullet = spawn_gadget(&mut world, Some(monster));
        let shard = spawn_gadget(&mut world, Some(bullet));
        let stray = spawn_gadget(&mut world, None);
        let hilichurl = Some(WatcherEvent::AvatarKilled { describe_id: 10101 });

        assert_eq!(killed_by(&world, Some(monster)), hilichurl);
        assert_eq!(killed_by(&world, Some(shard)), hilichurl);
        assert_eq!(killed_by(&world, Some(stray)), None);
    }

    #[cfg(feature = "world-play")]
    #[test]
    fn only_a_gallery_s_time_up_reaches_its_watchers() {
        let gallery = GalleryId(7006);

        assert_eq!(
            gallery_time_up(StopReason::TimeUp, gallery),
            Some(WatcherEvent::GalleryTimeUp { gallery_id: 7006 })
        );
        assert_eq!(gallery_time_up(StopReason::LuaSuccess, gallery), None);
        assert_eq!(gallery_time_up(StopReason::ClientInterrupt, gallery), None);
    }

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
