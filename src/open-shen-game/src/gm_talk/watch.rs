//! The `quests` event: a subscribed player's quest changes, pushed at most once per world tick.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::{
    Commands, Component, DetectChanges, Entity, Outbox, PlayerUid, Query, Recipient, Ref, ResMut,
    World,
};
use open_shen_player_quest::state::QuestBook;
use open_shen_proto::game::GmTalkRsp;
use serde::Serialize;

use super::{PROTOCOL_VERSION, RETCODE_OK, holds_quest};
use crate::login::Grants;

const QUESTS_EVENT: &str = "quests";

/// The book as the last event saw it, on a player whose session subscribed to `quests`.
#[derive(Component)]
pub(super) struct QuestWatch(QuestBook);

#[derive(Debug, Default, PartialEq, Serialize)]
struct QuestChanges {
    mains: Vec<u32>,
    global_vars: Vec<u32>,
}

#[derive(Serialize)]
struct EventMsg<'a> {
    v: u32,
    event: &'static str,
    data: &'a QuestChanges,
}

/// Starts the player's watch from the book as it stands, or ends it.
pub(super) fn watch(world: &mut World, player: Entity, on: bool) {
    let book = on.then(|| world.get::<QuestBook>(player).cloned().unwrap_or_default());
    let Ok(mut player) = world.get_entity_mut(player) else {
        return;
    };

    match book {
        Some(book) => player.insert(QuestWatch(book)),
        None => player.remove::<QuestWatch>(),
    };
}

/// A relog in the same world keeps the entity, so its subscription ends here.
pub(super) fn end_on_login(world: &mut World, player: Entity) {
    watch(world, player, false);
}

type Watched<'a> = (
    Entity,
    &'a PlayerUid,
    Option<&'a Grants>,
    Ref<'a, QuestBook>,
    &'a mut QuestWatch,
);

/// Matches no entity, so it costs nothing, until a session subscribes.
pub(super) fn push_quest_events(
    mut watched: Query<Watched>,
    mut outbox: ResMut<Outbox>,
    mut commands: Commands,
) {
    for (player, uid, grants, book, mut seen) in &mut watched {
        if !grants.is_some_and(|grants| holds_quest(&grants.0)) {
            commands.entity(player).remove::<QuestWatch>();
            continue;
        }

        if !book.is_changed() {
            continue;
        }

        let changes = QuestChanges::between(&seen.0, &book);
        if changes.mains.is_empty() && changes.global_vars.is_empty() {
            continue;
        }

        seen.0 = QuestBook::clone(&book);
        outbox.send(Recipient::Player(uid.0), event_rsp(&changes));
    }
}

fn event_rsp(changes: &QuestChanges) -> GmTalkRsp {
    let event = EventMsg {
        v: PROTOCOL_VERSION,
        event: QUESTS_EVENT,
        data: changes,
    };

    GmTalkRsp {
        msg: serde_json::to_string(&event).expect("events have string keys only"),
        retcode: RETCODE_OK,
        ..GmTalkRsp::default()
    }
}

impl QuestChanges {
    /// Each main whose parent or a live step differs, and each global var that differs.
    fn between(old: &QuestBook, new: &QuestBook) -> Self {
        let mut mains = BTreeSet::new();
        for parent in old.parents().chain(new.parents()) {
            if old.parent(parent.id) != new.parent(parent.id) {
                mains.insert(parent.id.0);
            }
        }

        for quest in old.quests().chain(new.quests()) {
            if old.quest(quest.id) != new.quest(quest.id) {
                mains.insert(quest.main.0);
            }
        }

        let (old_vars, new_vars) = (old.global_vars(), new.global_vars());
        let global_vars: BTreeSet<u32> = old_vars
            .keys()
            .chain(new_vars.keys())
            .filter(|key| old_vars.get(key) != new_vars.get(key))
            .copied()
            .collect();

        Self {
            mains: mains.into_iter().collect(),
            global_vars: global_vars.into_iter().collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_ecs::prelude::{GameData, Schedule, SignalQueue, spawn_player};
    use open_shen_player_quest::set_global_var;
    use open_shen_player_quest::state::{ParentQuest, QuestState, SubQuest};
    use open_shen_proto::Packet;
    use open_shen_types::{MainQuestId, PermissionSet, QuestId, Uid};

    use super::*;
    use crate::runtime::testing::test_pack;

    const WATCHER: Uid = Uid(100_000_001);
    const BYSTANDER: Uid = Uid(100_000_002);

    fn world() -> World {
        let mut world = World::new();
        world.insert_resource(GameData(Arc::new(test_pack())));
        world.init_resource::<Outbox>();
        world.init_resource::<SignalQueue>();

        world
    }

    fn player(world: &mut World, uid: Uid) -> Entity {
        let player = spawn_player(world, uid).unwrap();
        world
            .entity_mut(player)
            .insert((QuestBook::default(), grants("command.quest")));

        player
    }

    fn grants(text: &str) -> Grants {
        Grants(PermissionSet::parse(text).unwrap())
    }

    /// 351 with quest var 0 at `var`, and 35201 running.
    fn book(var: i32) -> QuestBook {
        let mut parent = ParentQuest::new(MainQuestId(351));
        parent.quest_vars[0] = var;
        let live = SubQuest {
            id: QuestId(35201),
            main: MainQuestId(352),
            state: QuestState::Unfinished,
            ..SubQuest::default()
        };

        QuestBook::with_parents([parent]).with_live([live], [])
    }

    fn change(world: &mut World, player: Entity) {
        *world.get_mut::<QuestBook>(player).unwrap() = book(1);
        *world.get_mut::<QuestBook>(player).unwrap() = book(2);
        set_global_var(world, player, 1001, 2);
        set_global_var(world, player, 1001, 3);
        set_global_var(world, player, 1002, 1);
    }

    /// Every event pushed, by receiver.
    fn events(world: &mut World) -> Vec<(Recipient, String)> {
        let sent = world.resource_mut::<Outbox>().take();
        let events = sent
            .into_iter()
            .filter_map(|outbound| match outbound.packet {
                Packet::GmTalkRsp(rsp) => Some((outbound.to, rsp.msg)),
                _ => None,
            });

        events.collect()
    }

    #[test]
    fn several_changes_in_one_tick_push_one_event_naming_each_main_once() {
        let mut world = world();
        let watcher = player(&mut world, WATCHER);
        let bystander = player(&mut world, BYSTANDER);
        watch(&mut world, watcher, true);
        let mut tick = Schedule::default();
        tick.add_systems(push_quest_events);
        tick.run(&mut world);

        change(&mut world, watcher);
        change(&mut world, bystander);
        tick.run(&mut world);
        let first = events(&mut world);
        tick.run(&mut world);
        let quiet = events(&mut world);

        let msg =
            r#"{"v":1,"event":"quests","data":{"mains":[351,352],"global_vars":[1001,1002]}}"#;
        assert_eq!(first, [(Recipient::Player(WATCHER), msg.to_owned())]);
        assert!(quiet.is_empty());
    }

    #[test]
    fn a_player_who_never_subscribed_or_relogged_hears_no_event() {
        let mut world = world();
        let player = player(&mut world, WATCHER);
        let mut tick = Schedule::default();
        tick.add_systems(push_quest_events);

        change(&mut world, player);
        tick.run(&mut world);
        let unsubscribed = events(&mut world);
        watch(&mut world, player, true);
        end_on_login(&mut world, player);
        *world.get_mut::<QuestBook>(player).unwrap() = book(5);
        tick.run(&mut world);
        let relogged = events(&mut world);

        assert!(unsubscribed.is_empty());
        assert!(relogged.is_empty());
    }

    #[test]
    fn a_write_that_leaves_the_book_as_it_was_pushes_nothing() {
        let mut world = world();
        let player = player(&mut world, WATCHER);
        *world.get_mut::<QuestBook>(player).unwrap() = book(1);
        watch(&mut world, player, true);
        let mut tick = Schedule::default();
        tick.add_systems(push_quest_events);
        tick.run(&mut world);

        *world.get_mut::<QuestBook>(player).unwrap() = book(1);
        tick.run(&mut world);

        assert!(events(&mut world).is_empty());
    }

    #[test]
    fn revoking_the_quest_node_ends_the_subscription() {
        let mut world = world();
        let player = player(&mut world, WATCHER);
        watch(&mut world, player, true);
        let mut tick = Schedule::default();
        tick.add_systems(push_quest_events);
        tick.run(&mut world);

        world.entity_mut(player).insert(grants("command.give"));
        change(&mut world, player);
        tick.run(&mut world);
        let revoked = events(&mut world);
        world.entity_mut(player).insert(grants("command.quest"));
        *world.get_mut::<QuestBook>(player).unwrap() = book(5);
        tick.run(&mut world);
        let regranted = events(&mut world);

        assert!(revoked.is_empty());
        assert!(regranted.is_empty());
        assert!(world.get::<QuestWatch>(player).is_none());
    }
}
