use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_resources::{QuestTables, ResourcePack};
use open_shen_types::{MainQuestId, NpcId, QuestId, SceneId, Vec3};
use tracing::debug;

use crate::chapter;
use crate::ops::{self, QuestOp};
use crate::random::{self, is_random_parent, plane_distance, substitute};
use crate::scripts::QuestScripts;
use crate::state::{QuestBook, QuestState};
use crate::tables;

const NPC_CONFLICT_DISTANCE: &str = "CONST_VALUE_NPC_CONFLICT_DISTANCE";

/// Official `occupied_npc_map_` and its place twin: which started steps hold each NPC or place.
#[derive(Debug, Default)]
pub struct Occupancy {
    npcs: BTreeMap<NpcId, BTreeMap<QuestId, MainQuestId>>,
    places: BTreeMap<u32, BTreeSet<QuestId>>,
}

/// Where a step stands an NPC, official `getNpcConfigPostion`'s `ScenePosition`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NpcSpot {
    pub scene: SceneId,
    pub root: u32,
    pub pos: Vec3,
}

/// The rest of what official `getNpcOccupiedQuest` reads; player-quest loads none of it.
pub struct NpcFacts<'a> {
    /// `NpcExcelConfigData.isDaily`.
    pub is_daily: &'a dyn Fn(NpcId) -> bool,
    /// Official `getNpcConfigPostion`; empty when unknown, which leaves the NPC free.
    pub spots: &'a dyn Fn(NpcId, QuestId) -> Vec<NpcSpot>,
    /// `CONST_VALUE_NPC_CONFLICT_DISTANCE`, compared to the plane distance.
    pub conflict_distance: f32,
}

impl Occupancy {
    /// Official `registerOccupiedNpc` and `registerOccupiedPlace` for one step.
    pub fn register(&mut self, quest: QuestId, main: MainQuestId, npcs: &[NpcId], places: &[u32]) {
        for npc in npcs {
            self.npcs.entry(*npc).or_default().insert(quest, main);
        }

        for place in places {
            self.places.entry(*place).or_default().insert(quest);
        }
    }

    /// Official `unregisterOccupiedNpc` and `unregisterOccupiedPlace`; true when it held any.
    pub fn unregister(&mut self, quest: QuestId, npcs: &[NpcId], places: &[u32]) -> bool {
        let mut held = false;

        for npc in npcs {
            if let Some(holders) = self.npcs.get_mut(npc) {
                held |= holders.remove(&quest).is_some();
            }
        }

        for place in places {
            if let Some(holders) = self.places.get_mut(place) {
                held |= holders.remove(&quest);
            }
        }

        held
    }

    /// Official `isNpcOccupied(npc, quest)`: held by another main, daily or standing near ours.
    pub fn is_npc_occupied(
        &self,
        npc: NpcId,
        quest: QuestId,
        main: MainQuestId,
        facts: &NpcFacts,
    ) -> bool {
        let Some(holders) = self.npcs.get(&npc) else {
            return false;
        };

        let spots = (facts.spots)(npc, quest);
        if spots.is_empty() {
            return false;
        }

        holders
            .iter()
            .filter(|(_, holder_main)| **holder_main != main)
            .any(|(holder, _)| {
                (facts.is_daily)(npc)
                    || any_near(
                        &spots,
                        &(facts.spots)(npc, *holder),
                        facts.conflict_distance,
                    )
            })
    }

    /// Official `checkIsQuestNpcAllAvailable` over a step's exclusive and shared NPCs.
    pub fn all_npcs_free_for(
        &self,
        quest: QuestId,
        main: MainQuestId,
        npcs: &[NpcId],
        shared: &[NpcId],
        facts: &NpcFacts,
    ) -> bool {
        !npcs
            .iter()
            .chain(shared)
            .any(|npc| self.is_npc_occupied(*npc, quest, main, facts))
    }
}

fn any_near(spots: &[NpcSpot], held: &[NpcSpot], conflict_distance: f32) -> bool {
    held.iter().any(|other| {
        spots.iter().any(|spot| {
            spot.scene.0 != 0
                && spot.scene == other.scene
                && spot.root == other.root
                && plane_distance(spot.pos, other.pos) < conflict_distance
        })
    })
}

/// An unstarted step waiting on a freed NPC or place, as official's candidate set sees it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Waiting {
    pub quest: QuestId,
    pub main: MainQuestId,
    /// Official `isSameParentQuestSeries` against the main that freed the resource.
    pub same_series: bool,
    pub place_exclusive: bool,
    pub npc_exclusive: bool,
    pub priority: u32,
    pub accept_time_secs: u32,
}

/// A random step's NPC lists as official `initChildQuestConfig` fills them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StepNpcs {
    pub exclusive: Vec<NpcId>,
    pub shared: Vec<NpcId>,
    pub priority: u32,
}

/// Official `replaceElemContent` then `splitToList` on `,`; `None` when a piece is no id.
pub(crate) fn npc_list(text: &str, contents: &BTreeMap<Box<str>, Box<str>>) -> Option<Vec<NpcId>> {
    let filled = substitute(text, contents);
    let pieces = filled.split(',').filter(|piece| !piece.is_empty());

    pieces.map(|piece| piece.parse().ok().map(NpcId)).collect()
}

/// Official `isSameParentQuestSeries`: two fixed mains of one nonzero series.
pub(crate) fn same_series(quests: &QuestTables, lhs: MainQuestId, rhs: MainQuestId) -> bool {
    if is_random_parent(lhs) || is_random_parent(rhs) {
        return false;
    }

    let series = |main| quests.mains.get(main).map(|row| row.series);
    match (series(lhs), series(rhs)) {
        (Some(lhs), Some(rhs)) => lhs != 0 && lhs == rhs,
        _ => false,
    }
}

/// Official `internalUnregisterResource`'s start list, each step once: every startable one in
/// order, and from the first startable one without exclusive NPCs, the rest of the set.
pub(crate) fn start_queue(
    sorted: &[QuestId],
    can_start: impl Fn(QuestId) -> bool,
    npc_exclusive: impl Fn(QuestId) -> bool,
) -> Vec<QuestId> {
    let mut queue = Vec::new();
    for (at, quest) in sorted.iter().enumerate() {
        if !can_start(*quest) {
            continue;
        }
        if npc_exclusive(*quest) {
            queue.push(*quest);
        } else {
            queue.extend(&sorted[at..]);
        }
    }

    let mut seen = BTreeSet::new();
    queue.retain(|quest| seen.insert(*quest));
    queue
}

/// Official `internalUnregisterResource` candidate order: who takes the freed one first.
pub fn waiting_order(freed_main: MainQuestId, lhs: &Waiting, rhs: &Waiting) -> Ordering {
    let first = |step: &Waiting| {
        (
            step.same_series,
            step.place_exclusive,
            step.npc_exclusive,
            step.main == freed_main,
        )
    };

    first(rhs)
        .cmp(&first(lhs))
        .then(lhs.priority.cmp(&rhs.priority))
        .then(lhs.accept_time_secs.cmp(&rhs.accept_time_secs))
        .then(lhs.quest.cmp(&rhs.quest))
}

/// Runtime only, like the random steps it serves: the map and what each started step holds.
#[derive(Component, Debug, Default)]
pub(crate) struct HeldNpcs {
    occupancy: Occupancy,
    held: BTreeMap<QuestId, (MainQuestId, Vec<NpcId>)>,
}

/// Official `checkIsQuestNpcAllAvailable` in `canStartQuest`; a step without lists is free.
pub(crate) fn npcs_free(world: &World, player: Entity, quest: QuestId, main: MainQuestId) -> bool {
    let Some(npcs) = random::step_npcs(world, player, quest) else {
        return true;
    };
    let Some(held) = world.get::<HeldNpcs>(player) else {
        return true;
    };

    let data = tables(world);
    let is_daily = |npc: NpcId| data.npc().npcs.get(npc).is_some_and(|row| row.is_daily);
    let spots = |npc: NpcId, quest: QuestId| npc_spots(world, player, &data, npc, quest);
    let facts = NpcFacts {
        is_daily: &is_daily,
        spots: &spots,
        conflict_distance: conflict_distance(&data),
    };

    held.occupancy
        .all_npcs_free_for(quest, main, &npcs.exclusive, &npcs.shared, &facts)
}

/// Official `registerOccupiedNpc` from `Quest::onStart`: the step holds its exclusive NPCs.
pub(crate) fn hold(world: &mut World, player: Entity, quest: QuestId, main: MainQuestId) {
    let Some(npcs) = random::step_npcs(world, player, quest) else {
        return;
    };
    if npcs.exclusive.is_empty() {
        return;
    }

    if world.get::<HeldNpcs>(player).is_none() {
        world.entity_mut(player).insert(HeldNpcs::default());
    }
    let Some(mut held) = world.get_mut::<HeldNpcs>(player) else {
        return;
    };
    held.occupancy.register(quest, main, &npcs.exclusive, &[]);
    held.held.insert(quest, (main, npcs.exclusive));
}

/// Official `triggerPostQuest`'s test before it queues `unregisterResource`.
pub(crate) fn frees_npcs(world: &World, player: Entity, quest: QuestId) -> bool {
    let listed =
        random::step_npcs(world, player, quest).is_some_and(|npcs| !npcs.exclusive.is_empty());
    let held = world
        .get::<HeldNpcs>(player)
        .is_some_and(|held| held.held.contains_key(&quest));

    listed || held
}

/// Official `unregisterOccupiedResource` on a rollback's removal: freed, nobody started.
pub(crate) fn release_on_rollback(world: &mut World, player: Entity, quest: QuestId) {
    take_held(world, player, quest);
}

/// Official `internalUnregisterResource`: an ended step frees its NPCs, and the steps waiting on
/// them run ahead of the queued ops, in official order.
pub(crate) fn release(world: &mut World, player: Entity, quest: QuestId) {
    let running = world
        .get::<QuestBook>(player)
        .and_then(|book| book.quest(quest))
        .is_some_and(|live| live.state == QuestState::Unfinished);
    if running {
        return;
    }

    let held = take_held(world, player, quest);
    let data = tables(world);
    let row_main = random::sub_row(world, player, data.quest(), quest).map(|row| row.main);
    let Some(freed_main) = row_main.or(held.as_ref().map(|(main, _)| *main)) else {
        return;
    };
    let listed = random::step_npcs(world, player, quest).map(|npcs| npcs.exclusive);
    let freed = listed.or(held.map(|(_, npcs)| npcs)).unwrap_or_default();

    let candidates: BTreeSet<QuestId> = freed
        .iter()
        .flat_map(|npc| random::steps_naming(world, player, *npc))
        .collect();
    let mut waiting: Vec<Waiting> = candidates
        .into_iter()
        .filter_map(|step| waiting_step(world, player, &data, step, freed_main))
        .collect();
    waiting.sort_by(|lhs, rhs| waiting_order(freed_main, lhs, rhs));

    let sorted: Vec<QuestId> = waiting.iter().map(|step| step.quest).collect();
    let main_of = |quest: QuestId| {
        waiting
            .iter()
            .find(|step| step.quest == quest)
            .map(|step| step.main)
    };
    let can_start = |quest| {
        main_of(quest).is_some_and(|main| {
            chapter::can_start_parent(world, player, main) && npcs_free(world, player, quest, main)
        })
    };
    let npc_exclusive = |quest| {
        waiting
            .iter()
            .any(|step| step.quest == quest && step.npc_exclusive)
    };
    let queue = start_queue(&sorted, can_start, npc_exclusive);

    debug!("quest {quest} freed its NPCs; starting {queue:?}");
    ops::push_front(
        world,
        player,
        queue.into_iter().map(|quest| QuestOp::Start { quest }),
    );
}

fn take_held(
    world: &mut World,
    player: Entity,
    quest: QuestId,
) -> Option<(MainQuestId, Vec<NpcId>)> {
    let mut held = world.get_mut::<HeldNpcs>(player)?;
    let (main, npcs) = held.held.remove(&quest)?;
    held.occupancy.unregister(quest, &npcs, &[]);

    Some((main, npcs))
}

fn waiting_step(
    world: &World,
    player: Entity,
    data: &ResourcePack,
    quest: QuestId,
    freed_main: MainQuestId,
) -> Option<Waiting> {
    let book = world.get::<QuestBook>(player)?;
    let live = book
        .quest(quest)
        .filter(|live| live.state == QuestState::Unstarted)?;
    let npcs = random::step_npcs(world, player, quest)?;

    Some(Waiting {
        quest,
        main: live.main,
        same_series: same_series(data.quest(), live.main, freed_main),
        place_exclusive: false,
        npc_exclusive: !npcs.exclusive.is_empty(),
        priority: npcs.priority,
        accept_time_secs: live.accept_time_secs,
    })
}

/// Official `getNpcConfigPostion`: the NPC's points in the step's share config, read by the
/// step's template row for a random one; a daily NPC's born spots are not loaded, so it has none.
fn npc_spots(
    world: &World,
    player: Entity,
    data: &ResourcePack,
    npc: NpcId,
    quest: QuestId,
) -> Vec<NpcSpot> {
    let config = random::config_id(world, player, quest);
    let quests = data.quest();
    let random_main = quests.random_subs.get(config).map(|row| row.main);
    let main = random_main.or_else(|| quests.subs.get(config).map(|row| row.main));
    let Some(scripts) = world.get_resource::<QuestScripts>() else {
        return Vec::new();
    };
    let script = main
        .and_then(|main| scripts.parents().get(&main))
        .and_then(|parent| parent.quest.get(&config));

    let points = script.into_iter().flat_map(|script| &script.npcs);
    points
        .filter(|script| script.id == npc && script.point.scene_id.0 != 0)
        .filter_map(|script| {
            let placed = script.point.placed?;
            Some(NpcSpot {
                scene: script.point.scene_id,
                root: script.room_id,
                pos: placed.pos,
            })
        })
        .collect()
}

fn conflict_distance(data: &ResourcePack) -> f32 {
    let value = data.item().const_values.get(NPC_CONFLICT_DISTANCE);
    let first = value.and_then(|slots| slots.first());

    first.and_then(|slot| slot.parse().ok()).unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn waiting(quest: u32, main: u32) -> Waiting {
        Waiting {
            quest: QuestId(quest),
            main: MainQuestId(main),
            npc_exclusive: true,
            ..Waiting::default()
        }
    }

    fn order(freed: u32, mut steps: Vec<Waiting>) -> Vec<u32> {
        steps.sort_by(|lhs, rhs| waiting_order(MainQuestId(freed), lhs, rhs));

        steps.iter().map(|step| step.quest.0).collect()
    }

    fn spot(scene: u32, root: u32, x: f32) -> NpcSpot {
        NpcSpot {
            scene: SceneId(scene),
            root,
            pos: Vec3::new(x, 50.0, 0.0),
        }
    }

    fn occupied(
        occupancy: &Occupancy,
        daily: bool,
        asker: Vec<NpcSpot>,
        held: Vec<NpcSpot>,
    ) -> bool {
        let spots = |_: NpcId, quest: QuestId| {
            if quest == QuestId(2) {
                asker.clone()
            } else {
                held.clone()
            }
        };
        let facts = NpcFacts {
            is_daily: &|_| daily,
            spots: &spots,
            conflict_distance: 10.0,
        };

        occupancy.is_npc_occupied(NpcId(100), QuestId(2), MainQuestId(20), &facts)
    }

    #[test]
    fn a_registered_npc_is_occupied_for_another_main_until_unregistered() {
        let mut occupancy = Occupancy::default();
        let near = || vec![spot(3, 1, 0.0)];

        occupancy.register(QuestId(1), MainQuestId(10), &[NpcId(100)], &[7]);

        assert!(occupied(&occupancy, false, near(), near()));
        assert!(occupancy.unregister(QuestId(1), &[NpcId(100)], &[7]));
        assert!(!occupied(&occupancy, false, near(), near()));
        assert!(!occupancy.unregister(QuestId(1), &[NpcId(100)], &[7]));
    }

    #[test]
    fn a_step_of_the_same_main_never_occupies_the_npc() {
        let mut occupancy = Occupancy::default();
        let near = || vec![spot(3, 1, 0.0)];

        occupancy.register(QuestId(1), MainQuestId(20), &[NpcId(100)], &[]);

        assert!(!occupied(&occupancy, true, near(), near()));
    }

    #[test]
    fn a_daily_npc_is_occupied_anywhere_once_the_asker_has_a_spot() {
        let mut occupancy = Occupancy::default();

        occupancy.register(QuestId(1), MainQuestId(10), &[NpcId(100)], &[]);

        assert!(occupied(&occupancy, true, vec![spot(3, 1, 0.0)], vec![]));
        assert!(!occupied(&occupancy, true, vec![], vec![spot(3, 1, 0.0)]));
    }

    #[test]
    fn another_npc_is_occupied_only_in_the_same_scene_and_root_under_the_distance() {
        let mut occupancy = Occupancy::default();
        let asker = || vec![spot(0, 1, 0.0), spot(3, 1, 0.0)];

        occupancy.register(QuestId(1), MainQuestId(10), &[NpcId(100)], &[]);

        assert!(occupied(
            &occupancy,
            false,
            asker(),
            vec![spot(5, 1, 0.0), spot(3, 1, 9.9)]
        ));
        assert!(!occupied(
            &occupancy,
            false,
            asker(),
            vec![spot(3, 1, 10.0)]
        ));
        assert!(!occupied(&occupancy, false, asker(), vec![spot(3, 2, 0.0)]));
        assert!(!occupied(&occupancy, false, asker(), vec![spot(4, 1, 0.0)]));
        assert!(!occupied(&occupancy, false, asker(), vec![spot(0, 1, 0.0)]));
        assert!(!occupied(&occupancy, false, asker(), vec![]));
    }

    #[test]
    fn all_npcs_free_checks_the_exclusive_and_the_shared_list() {
        let mut occupancy = Occupancy::default();
        let near = |_: NpcId, _: QuestId| vec![spot(3, 1, 0.0)];
        let facts = NpcFacts {
            is_daily: &|_| false,
            spots: &near,
            conflict_distance: 10.0,
        };

        occupancy.register(QuestId(1), MainQuestId(10), &[NpcId(100)], &[]);

        let free = |npcs: &[NpcId], shared: &[NpcId]| {
            occupancy.all_npcs_free_for(QuestId(2), MainQuestId(20), npcs, shared, &facts)
        };

        assert!(!free(&[NpcId(101), NpcId(100)], &[]));
        assert!(!free(&[], &[NpcId(100)]));
        assert!(free(&[NpcId(101)], &[NpcId(102)]));
    }

    #[test]
    fn the_lower_exclusive_npc_priority_takes_a_freed_npc_first() {
        let mut high = waiting(3002601, 30026);
        high.priority = 1100;
        let mut low = waiting(3002701, 30027);
        low.priority = 900;

        assert_eq!(order(30000, vec![high, low]), [3002701, 3002601]);
    }

    #[test]
    fn series_place_npc_and_own_main_outrank_the_priority_in_that_order() {
        let mut series = waiting(10, 1);
        series.same_series = true;
        series.priority = 9;
        let mut place = waiting(20, 2);
        place.place_exclusive = true;
        place.priority = 8;
        let mut own = waiting(30, 5);
        own.priority = 7;
        let mut no_npc = waiting(40, 3);
        no_npc.npc_exclusive = false;
        let other = waiting(50, 4);

        assert_eq!(
            order(5, vec![other, no_npc, own, place, series]),
            [10, 20, 30, 50, 40]
        );
    }

    #[test]
    fn an_other_mains_npc_exclusive_step_outranks_an_own_main_step_without_one() {
        let mut own = waiting(10, 5);
        own.npc_exclusive = false;
        let other = waiting(20, 4);

        assert_eq!(order(5, vec![own, other]), [20, 10]);
    }

    #[test]
    fn npc_lists_fill_their_placeholders_and_split_on_commas() {
        let contents = BTreeMap::from([("{QuestNpcID}".into(), "1001".into())]);
        let list = |text: &str| npc_list(text, &contents);

        assert_eq!(
            list("{QuestNpcID},1002"),
            Some(vec![NpcId(1001), NpcId(1002)])
        );
        assert_eq!(list(""), Some(Vec::new()));
        assert_eq!(list("{Other}"), None);
    }

    #[test]
    fn only_two_fixed_mains_of_one_nonzero_series_are_the_same_series() {
        let row = |id: u32, series: u32| open_shen_resources::MainQuestRow {
            id: MainQuestId(id),
            series,
            ..open_shen_resources::MainQuestRow::default()
        };
        let mut quests = QuestTables::default();
        let mains = vec![row(1, 7), row(2, 7), row(3, 0), row(4, 0)];
        quests.mains = open_shen_resources::Table::from_rows("mains", mains).unwrap();
        let same = |lhs, rhs| same_series(&quests, MainQuestId(lhs), MainQuestId(rhs));

        assert!(same(1, 2));
        assert!(!same(3, 4));
        assert!(!same(1, 100_001));
        assert!(!same(1, 5));
    }

    #[test]
    fn startable_steps_queue_in_order_and_one_without_npcs_queues_the_rest() {
        let ids = |ids: &[u32]| ids.iter().map(|id| QuestId(*id)).collect::<Vec<_>>();
        let sorted = ids(&[1, 2, 3]);
        let blocked = |quest: QuestId| quest != QuestId(2);

        let exclusive = start_queue(&sorted, blocked, |_| true);
        let first_shared = start_queue(&sorted, blocked, |quest| quest != QuestId(1));
        let none = start_queue(&sorted, |_| false, |_| true);

        assert_eq!(exclusive, ids(&[1, 3]));
        assert_eq!(first_shared, ids(&[1, 2, 3]));
        assert_eq!(none, ids(&[]));
    }

    #[test]
    fn equal_priorities_go_by_accept_time_then_quest_id() {
        let mut late = waiting(1, 1);
        late.accept_time_secs = 200;
        let mut early = waiting(9, 1);
        early.accept_time_secs = 100;
        let mut tie = waiting(5, 1);
        tie.accept_time_secs = 100;

        assert_eq!(order(2, vec![late, early, tie]), [5, 9, 1]);
    }
}
