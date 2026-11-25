//! Companion summon events running in the realm: official `Home::event_data_.summon_event_map`.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{HomeAvatarSummonAllEventNotify, HomeAvatarSummonEventInfo};
use open_shen_resources::{HomeEventRow, HomeEventType, HomeTables};
use open_shen_types::{AvatarId, Retcode, Uid};

use crate::module::{ModuleState, current_module};
use crate::root::home_root;
use crate::visitors::{HomeRole, role};

/// Official `RandomUtils::rand(1, 100)`.
const RANDOM_POSITIONS: RangeInclusive<u32> = 1..=100;

/// Official `summon_event_map` by event id; on the root, never saved, as official.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct HomeSummons(pub BTreeMap<u32, SummonEvent>);

/// Official `HomeEventInfo`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SummonEvent {
    pub event_id: u32,
    pub avatar: AvatarId,
    pub suite_id: u32,
    /// Unix seconds: the start plus the row's `lasttime`.
    pub over_secs: u32,
    pub random_position: u32,
    /// The request's suite guid, kept as sent.
    pub guid: u32,
}

impl SummonEvent {
    /// Official `HomeEventInfo::toClient`.
    fn to_client(self) -> HomeAvatarSummonEventInfo {
        HomeAvatarSummonEventInfo {
            event_id: self.event_id,
            avatar_id: self.avatar.0,
            suit_id: self.suite_id,
            event_over_time: self.over_secs,
            random_position: self.random_position,
            guid: self.guid,
            ..HomeAvatarSummonEventInfo::default()
        }
    }
}

impl HomeSummons {
    /// Official `updateSummonEventInfo`: one running event per companion and per suite guid.
    pub fn start(&mut self, event: SummonEvent) {
        self.0
            .retain(|_, running| running.avatar != event.avatar && running.guid != event.guid);
        self.0.insert(event.event_id, event);
    }

    /// Official `summonEventFinish`: an id not running changes nothing.
    pub fn finish(&mut self, event_id: u32) {
        self.0.remove(&event_id);
    }

    /// The events not over at `now_secs`; the rest go, as official's notify drops them.
    pub fn running(&mut self, now_secs: u32) -> Vec<SummonEvent> {
        self.0.retain(|_, event| now_secs <= event.over_secs);
        self.0.values().copied().collect()
    }
}

/// Official `isEventCanSummon` without its two conditions, server-only data 7.2 lacks.
pub fn summon_row<'a>(
    tables: &'a HomeTables,
    module: &ModuleState,
    avatar: AvatarId,
    suite_id: u32,
) -> Result<&'a HomeEventRow, Retcode> {
    if !module.placed_avatars().contains(&avatar) {
        return Err(Retcode::FAIL);
    }
    if !has_suite(module, suite_id) {
        return Err(Retcode::FAIL);
    }

    let mut rows = tables.events.iter();
    rows.find(|row| {
        row.event_type == HomeEventType::Summon
            && row.avatar_id == avatar
            && row.suite_id == suite_id
    })
    .ok_or(Retcode::FAIL)
}

/// Official `isFurnitureSuitShowInModule`: any scene of the module, `is_allow_summon` unread.
fn has_suite(module: &ModuleState, suite_id: u32) -> bool {
    let blocks = module
        .scenes
        .values()
        .flat_map(|scene| scene.blocks.values());
    let mut suites = blocks.flat_map(|block| &block.suites);
    suites.any(|suite| suite.suite_id == suite_id)
}

/// Official `onHomeAvatarSummonEventReq`: the started event's id, the running list to the home.
pub fn summon(
    world: &mut World,
    uid: Uid,
    avatar: AvatarId,
    suite_id: u32,
    guid: u32,
) -> Result<u32, Retcode> {
    let root = home_root(world).ok_or(Retcode::FAIL)?;
    if role(world, uid) != HomeRole::Owner {
        return Err(Retcode::FAIL);
    }
    let module = current_module(world).ok_or(Retcode::FAIL)?;
    let data = world.resource::<GameData>().0.clone();
    let row = *summon_row(data.home(), module, avatar, suite_id)?;

    let now = now_secs(world);
    let random_position = world.resource_mut::<WorldRng>().range(RANDOM_POSITIONS);
    let event = SummonEvent {
        event_id: row.event_id,
        avatar,
        suite_id,
        over_secs: now.saturating_add(row.duration_secs),
        random_position,
        guid,
    };
    if let Some(mut summons) = world.get_mut::<HomeSummons>(root) {
        summons.start(event);
    }

    notify_home(world);
    Ok(row.event_id)
}

/// Official `onHomeAvatarSummonFinishReq`: the running list goes to the home even for an unknown id.
pub fn finish(world: &mut World, uid: Uid, event_id: u32) -> Result<(), Retcode> {
    let root = home_root(world).ok_or(Retcode::FAIL)?;
    if role(world, uid) != HomeRole::Owner {
        return Ok(());
    }

    if let Some(mut summons) = world.get_mut::<HomeSummons>(root) {
        summons.finish(event_id);
    }
    notify_home(world);
    Ok(())
}

/// Official `clearAllSummonEvent` after a save or a realm change; the empty list goes to the home.
pub fn clear_all(world: &mut World) {
    let summons = home_root(world).and_then(|root| world.get_mut::<HomeSummons>(root));
    if let Some(mut summons) = summons {
        summons.0.clear();
    }
    notify_home(world);
}

/// Official `notifyHomeSummonEventInfo` after scene init: nothing when no event is kept.
pub fn notify_after_init(world: &mut World, uid: Uid) {
    let root = home_root(world);
    let kept = root.and_then(|root| world.get::<HomeSummons>(root));
    if kept.is_none_or(|summons| summons.0.is_empty()) {
        return;
    }

    let notify = running_notify(world);
    send(world, Recipient::Player(uid), notify);
}

/// Official `notifyHomeSummonEventToAllPlayer`.
fn notify_home(world: &mut World) {
    let notify = running_notify(world);
    send(world, Recipient::World { except: None }, notify);
}

fn running_notify(world: &mut World) -> HomeAvatarSummonAllEventNotify {
    let now = now_secs(world);
    let summons = home_root(world).and_then(|root| world.get_mut::<HomeSummons>(root));
    let running = summons.map_or_else(Vec::new, |mut summons| summons.running(now));

    HomeAvatarSummonAllEventNotify {
        summon_event_list: running.into_iter().map(SummonEvent::to_client).collect(),
        ..HomeAvatarSummonAllEventNotify::default()
    }
}

/// Official times are unix seconds; past 2106 they pin at the top.
fn now_secs(world: &World) -> u32 {
    let now = world.resource::<WallClock>().now();
    u32::try_from(now.as_secs()).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use open_shen_types::SceneId;

    use super::*;
    use crate::arrangement::{FurnitureSuite, PlacedNpc};
    use crate::module::{HomeModules, choose_first_module};
    use crate::root::HomeRootEntity;
    use crate::testing::{
        COMPANION, EXTERIOR, GUEST, MONDAY, OTHER_SUMMON_EVENT, OTHER_SUMMON_SUITE, OWNER, ROOM,
        SECOND_COMPANION, SECOND_SUMMON_EVENT, SUMMON_EVENT, SUMMON_SECS, SUMMON_SUITE, tables,
        world,
    };

    const GUID: u32 = 40;
    const OTHER_GUID: u32 = 41;

    fn monday_secs() -> u32 {
        u32::try_from(MONDAY.as_secs()).unwrap()
    }

    fn event(event_id: u32, avatar: AvatarId, guid: u32) -> SummonEvent {
        SummonEvent {
            event_id,
            avatar,
            suite_id: SUMMON_SUITE,
            over_secs: monday_secs() + SUMMON_SECS,
            random_position: 1,
            guid,
        }
    }

    fn place_companion(module: &mut ModuleState, scene: SceneId, avatar_id: AvatarId) {
        let arrangement = module.scenes.get_mut(&scene).unwrap();
        let block = arrangement.blocks.values_mut().next().unwrap();
        block.npcs.push(PlacedNpc {
            avatar_id,
            ..PlacedNpc::default()
        });
    }

    fn place_suite(module: &mut ModuleState, scene: SceneId, suite_id: u32, guid: u32) {
        let arrangement = module.scenes.get_mut(&scene).unwrap();
        let block = arrangement.blocks.values_mut().next().unwrap();
        block.suites.push(FurnitureSuite {
            suite_id,
            guid,
            ..FurnitureSuite::default()
        });
    }

    /// A home of `OWNER` with both companions and the summon suite in the exterior, nothing sent.
    fn summon_world() -> World {
        let mut world = world();
        choose_first_module(&mut world, 1).unwrap();
        let root = home_root(&world).unwrap();
        let mut modules = world.get_mut::<HomeModules>(root).unwrap();
        let module = modules.modules.get_mut(&1).unwrap();
        place_companion(module, EXTERIOR, COMPANION);
        place_companion(module, EXTERIOR, SECOND_COMPANION);
        place_suite(module, EXTERIOR, SUMMON_SUITE, GUID);
        spawn_player(&mut world, OWNER).unwrap();
        world.resource_mut::<Outbox>().take();
        world
    }

    fn sent_lists(world: &mut World) -> Vec<(Recipient, Vec<u32>)> {
        let sent = world.resource_mut::<Outbox>().take();
        let list = |entry: Outbound| {
            let notify = HomeAvatarSummonAllEventNotify::try_from(entry.packet).unwrap();
            let ids = notify.summon_event_list.iter().map(|info| info.event_id);
            (entry.to, ids.collect())
        };
        sent.into_iter().map(list).collect()
    }

    fn running_ids(world: &mut World) -> Vec<u32> {
        let root = home_root(world).unwrap();
        let summons = world.get::<HomeSummons>(root);
        summons.map_or_else(Vec::new, |summons| summons.0.keys().copied().collect())
    }

    #[test]
    fn a_companion_placed_with_its_suite_finds_its_summon_row_not_the_reward_row() {
        let tables = tables();
        let mut module = ModuleState::new(&tables, 1, 1).unwrap();
        place_companion(&mut module, EXTERIOR, COMPANION);
        place_suite(&mut module, EXTERIOR, SUMMON_SUITE, GUID);

        let row = summon_row(&tables, &module, COMPANION, SUMMON_SUITE).unwrap();

        assert_eq!(row.event_id, SUMMON_EVENT);
    }

    #[test]
    fn a_summon_of_a_companion_not_placed_in_the_realm_is_refused() {
        let tables = tables();
        let mut module = ModuleState::new(&tables, 1, 1).unwrap();
        place_suite(&mut module, EXTERIOR, SUMMON_SUITE, GUID);

        let result = summon_row(&tables, &module, COMPANION, SUMMON_SUITE);

        assert_eq!(result.map(|row| row.event_id), Err(Retcode::FAIL));
    }

    #[test]
    fn a_summon_to_a_suite_not_placed_in_the_realm_is_refused() {
        let tables = tables();
        let mut module = ModuleState::new(&tables, 1, 1).unwrap();
        place_companion(&mut module, EXTERIOR, COMPANION);

        let result = summon_row(&tables, &module, COMPANION, SUMMON_SUITE);

        assert_eq!(result.map(|row| row.event_id), Err(Retcode::FAIL));
    }

    #[test]
    fn a_suite_the_companion_has_no_summon_row_for_is_refused() {
        let tables = tables();
        let mut module = ModuleState::new(&tables, 1, 1).unwrap();
        place_companion(&mut module, EXTERIOR, SECOND_COMPANION);
        place_suite(&mut module, EXTERIOR, OTHER_SUMMON_SUITE, GUID);

        let result = summon_row(&tables, &module, SECOND_COMPANION, OTHER_SUMMON_SUITE);

        assert_eq!(result.map(|row| row.event_id), Err(Retcode::FAIL));
    }

    #[test]
    fn a_companion_and_suite_in_any_scene_of_the_realm_count() {
        let tables = tables();
        let mut module = ModuleState::new(&tables, 1, 1).unwrap();
        place_companion(&mut module, EXTERIOR, COMPANION);
        place_suite(&mut module, ROOM, OTHER_SUMMON_SUITE, GUID);

        let row = summon_row(&tables, &module, COMPANION, OTHER_SUMMON_SUITE).unwrap();

        assert_eq!(row.event_id, OTHER_SUMMON_EVENT);
    }

    #[test]
    fn a_new_summon_ends_the_running_one_of_the_same_companion_or_guid() {
        let mut summons = HomeSummons::default();
        summons.start(event(SUMMON_EVENT, COMPANION, GUID));
        summons.start(event(SECOND_SUMMON_EVENT, SECOND_COMPANION, OTHER_GUID));

        summons.start(event(OTHER_SUMMON_EVENT, COMPANION, OTHER_GUID));

        let ids: Vec<u32> = summons.0.keys().copied().collect();
        assert_eq!(ids, [OTHER_SUMMON_EVENT]);
    }

    #[test]
    fn finishing_ends_the_event_once_and_an_unknown_id_changes_nothing() {
        let mut summons = HomeSummons::default();
        summons.start(event(SUMMON_EVENT, COMPANION, GUID));
        summons.start(event(SECOND_SUMMON_EVENT, SECOND_COMPANION, OTHER_GUID));

        summons.finish(SUMMON_EVENT);
        summons.finish(SUMMON_EVENT);
        summons.finish(OTHER_SUMMON_EVENT);

        let ids: Vec<u32> = summons.0.keys().copied().collect();
        assert_eq!(ids, [SECOND_SUMMON_EVENT]);
    }

    #[test]
    fn an_event_past_its_end_is_dropped_from_the_running_list() {
        let mut summons = HomeSummons::default();
        let mut over = event(SUMMON_EVENT, COMPANION, GUID);
        over.over_secs = monday_secs() - 1;
        summons.start(over);
        summons.start(event(SECOND_SUMMON_EVENT, SECOND_COMPANION, OTHER_GUID));

        let running = summons.running(monday_secs());

        assert_eq!(
            running,
            [event(SECOND_SUMMON_EVENT, SECOND_COMPANION, OTHER_GUID)]
        );
        assert_eq!(summons.0.len(), 1);
    }

    #[test]
    fn a_summon_starts_the_rows_event_and_tells_everyone_in_the_home() {
        let mut world = summon_world();

        let started = summon(&mut world, OWNER, COMPANION, SUMMON_SUITE, GUID);

        assert_eq!(started, Ok(SUMMON_EVENT));
        let root = home_root(&world).unwrap();
        let summons = world.get::<HomeSummons>(root).unwrap();
        let running = summons.0[&SUMMON_EVENT];
        assert_eq!((running.avatar, running.guid), (COMPANION, GUID));
        assert_eq!(running.over_secs, monday_secs() + SUMMON_SECS);
        assert!((1..=100).contains(&running.random_position));
        let everyone = Recipient::World { except: None };
        assert_eq!(sent_lists(&mut world), [(everyone, vec![SUMMON_EVENT])]);
    }

    #[test]
    fn a_visitors_summon_is_refused_and_changes_nothing() {
        let mut world = summon_world();
        spawn_player(&mut world, GUEST).unwrap();

        let started = summon(&mut world, GUEST, COMPANION, SUMMON_SUITE, GUID);

        assert_eq!(started, Err(Retcode::FAIL));
        assert!(running_ids(&mut world).is_empty());
        assert!(world.resource::<Outbox>().is_empty());
    }

    #[test]
    fn a_finish_ends_the_event_and_tells_everyone_even_for_an_unknown_id() {
        let mut world = summon_world();
        summon(&mut world, OWNER, COMPANION, SUMMON_SUITE, GUID).unwrap();
        world.resource_mut::<Outbox>().take();

        let finished = finish(&mut world, OWNER, SUMMON_EVENT);
        let unknown = finish(&mut world, OWNER, OTHER_SUMMON_EVENT);

        assert_eq!((finished, unknown), (Ok(()), Ok(())));
        assert!(running_ids(&mut world).is_empty());
        let everyone = Recipient::World { except: None };
        assert_eq!(
            sent_lists(&mut world),
            [(everyone.clone(), vec![]), (everyone, vec![])]
        );
    }

    #[test]
    fn a_visitors_finish_succeeds_and_leaves_the_owners_event_running() {
        let mut world = summon_world();
        spawn_player(&mut world, GUEST).unwrap();
        summon(&mut world, OWNER, COMPANION, SUMMON_SUITE, GUID).unwrap();
        world.resource_mut::<Outbox>().take();

        let finished = finish(&mut world, GUEST, SUMMON_EVENT);

        assert_eq!(finished, Ok(()));
        assert_eq!(running_ids(&mut world), [SUMMON_EVENT]);
        assert!(world.resource::<Outbox>().is_empty());
    }

    #[test]
    fn both_requests_outside_a_home_world_are_refused() {
        let mut world = summon_world();
        world.insert_resource(WorldOwner {
            uid: OWNER,
            kind: WorldKind::Big,
        });
        world.remove_resource::<HomeRootEntity>();

        let started = summon(&mut world, OWNER, COMPANION, SUMMON_SUITE, GUID);
        let finished = finish(&mut world, OWNER, SUMMON_EVENT);

        assert_eq!(
            (started, finished),
            (Err(Retcode::FAIL), Err(Retcode::FAIL))
        );
        assert!(world.resource::<Outbox>().is_empty());
    }

    #[test]
    fn clearing_ends_every_event_and_sends_the_empty_list_to_everyone() {
        let mut world = summon_world();
        summon(&mut world, OWNER, COMPANION, SUMMON_SUITE, GUID).unwrap();
        world.resource_mut::<Outbox>().take();

        clear_all(&mut world);

        assert!(running_ids(&mut world).is_empty());
        let everyone = Recipient::World { except: None };
        assert_eq!(sent_lists(&mut world), [(everyone, vec![])]);
    }

    #[test]
    fn the_init_notify_sends_the_running_events_to_the_asker_only_when_any_is_kept() {
        let mut world = summon_world();
        notify_after_init(&mut world, OWNER);
        let before = sent_lists(&mut world);
        summon(&mut world, OWNER, COMPANION, SUMMON_SUITE, GUID).unwrap();
        world.resource_mut::<Outbox>().take();

        notify_after_init(&mut world, GUEST);

        assert!(before.is_empty());
        let guest = Recipient::Player(GUEST);
        assert_eq!(sent_lists(&mut world), [(guest, vec![SUMMON_EVENT])]);
    }
}
