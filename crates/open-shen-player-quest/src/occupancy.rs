use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use open_shen_ecs::prelude::*;
use open_shen_proto::game as wire;
use open_shen_resources::{NpcBornGroups, QuestTables, ResourcePack, SubQuestRow};
use open_shen_types::{MainQuestId, NpcId, QuestId, Retcode, SceneId, Vec3};
use tracing::debug;

use crate::chapter;
use crate::focus;
use crate::gate::Gate;
use crate::notify;
use crate::ops::{self, AcceptSource, QuestOp, RemoveKind, Tell};
use crate::random::{self, is_random_parent, is_random_quest, plane_distance, substitute};
use crate::scripts::QuestScripts;
use crate::state::{QuestBook, QuestState, SubQuest};
use crate::tables;

const NPC_CONFLICT_DISTANCE: &str = "CONST_VALUE_NPC_CONFLICT_DISTANCE";

/// Which started steps hold each NPC or place.
#[derive(Debug, Default)]
pub struct Occupancy {
    npcs: BTreeMap<NpcId, BTreeMap<QuestId, MainQuestId>>,
    places: BTreeMap<u32, BTreeMap<QuestId, MainQuestId>>,
}

/// Where a step stands an NPC.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NpcSpot {
    pub scene: SceneId,
    pub root: u32,
    pub pos: Vec3,
}

/// The rest of what decides who holds an NPC.
///
/// Player-quest loads none of it.
pub struct NpcFacts<'a> {
    /// `NpcExcelConfigData.isDaily`.
    pub is_daily: &'a dyn Fn(NpcId) -> bool,
    /// Empty when unknown, which leaves the NPC free.
    pub spots: &'a dyn Fn(NpcId, QuestId) -> Vec<NpcSpot>,
    /// `CONST_VALUE_NPC_CONFLICT_DISTANCE`, compared to the plane distance.
    pub conflict_distance: f32,
}

/// The lacking resource lists: each held NPC or place with its holding quest.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Lacking {
    pub npcs: Vec<(NpcId, QuestId)>,
    pub places: Vec<(u32, QuestId)>,
}

impl Lacking {
    /// The 7.2 nested lists, left off when nothing is held.
    pub fn proto(&self) -> Option<wire::LackingResourceInfo> {
        if self.npcs.is_empty() && self.places.is_empty() {
            return None;
        }

        Some(wire::LackingResourceInfo {
            lacked_npc_list: self.npcs.iter().map(|(npc, _)| npc.0).collect(),
            lacked_npc_map: self
                .npcs
                .iter()
                .map(|(npc, holder)| (npc.0, holder.0))
                .collect(),
            lacked_place_list: self.places.iter().map(|(place, _)| *place).collect(),
            lacked_place_map: self
                .places
                .iter()
                .map(|(place, holder)| (*place, holder.0))
                .collect(),
            ..Default::default()
        })
    }
}

impl Occupancy {
    /// Registers the NPCs and places one step holds.
    pub fn register(&mut self, quest: QuestId, main: MainQuestId, npcs: &[NpcId], places: &[u32]) {
        for npc in npcs {
            self.npcs.entry(*npc).or_default().insert(quest, main);
        }

        for place in places {
            self.places.entry(*place).or_default().insert(quest, main);
        }
    }

    /// True when it held any.
    pub fn unregister(&mut self, quest: QuestId, npcs: &[NpcId], places: &[u32]) -> bool {
        let mut held = false;

        for npc in npcs {
            if let Some(holders) = self.npcs.get_mut(npc) {
                held |= holders.remove(&quest).is_some();
            }
        }

        for place in places {
            if let Some(holders) = self.places.get_mut(place) {
                held |= holders.remove(&quest).is_some();
            }
        }

        held
    }

    /// Held by another main, daily or standing near ours.
    pub fn is_npc_occupied(
        &self,
        npc: NpcId,
        quest: QuestId,
        main: MainQuestId,
        facts: &NpcFacts,
    ) -> bool {
        self.npc_holder(npc, quest, main, facts).is_some()
    }

    /// The first holder, by id, that `is_npc_occupied` counts.
    pub fn npc_holder(
        &self,
        npc: NpcId,
        quest: QuestId,
        main: MainQuestId,
        facts: &NpcFacts,
    ) -> Option<QuestId> {
        let holders = self.npcs.get(&npc)?;

        let spots = (facts.spots)(npc, quest);
        if spots.is_empty() {
            return None;
        }

        let mut others = holders
            .iter()
            .filter(|(_, holder_main)| **holder_main != main);
        let (holder, _) = others.find(|(holder, _)| {
            (facts.is_daily)(npc)
                || any_near(
                    &spots,
                    &(facts.spots)(npc, **holder),
                    facts.conflict_distance,
                )
        })?;

        Some(*holder)
    }

    /// The first holder, by id, of another main.
    pub fn place_holder(&self, place: u32, main: MainQuestId) -> Option<QuestId> {
        let holders = self.places.get(&place)?;
        let (holder, _) = holders
            .iter()
            .find(|(_, holder_main)| **holder_main != main)?;

        Some(*holder)
    }

    /// The lacking resources of one quest's lists: shared, exclusive, then places.
    pub fn lacking(
        &self,
        quest: QuestId,
        main: MainQuestId,
        lists: &StepNpcs,
        facts: &NpcFacts,
    ) -> Lacking {
        let npcs = lists
            .shared
            .iter()
            .chain(&lists.exclusive)
            .filter_map(|npc| Some((*npc, self.npc_holder(*npc, quest, main, facts)?)))
            .collect();
        let places = lists
            .places
            .iter()
            .filter_map(|place| Some((*place, self.place_holder(*place, main)?)))
            .collect();

        Lacking { npcs, places }
    }

    /// Only a holder of another main counts.
    pub fn is_place_occupied(&self, place: u32, main: MainQuestId) -> bool {
        self.place_holder(place, main).is_some()
    }

    /// Whether a step's exclusive and shared NPCs are all free.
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

/// An unstarted step waiting on a freed NPC or place.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Waiting {
    pub quest: QuestId,
    pub main: MainQuestId,
    /// Whether it belongs to the same parent quest series as the main that freed the resource.
    pub same_series: bool,
    pub place_exclusive: bool,
    pub npc_exclusive: bool,
    pub priority: u32,
    pub accept_time_secs: u32,
}

/// A step's NPC and place lists: a random step's as the roll fills them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StepNpcs {
    pub exclusive: Vec<NpcId>,
    pub shared: Vec<NpcId>,
    pub places: Vec<u32>,
    pub priority: u32,
}

/// `None` when a piece is no id.
pub(crate) fn npc_list(text: &str, contents: &BTreeMap<Box<str>, Box<str>>) -> Option<Vec<NpcId>> {
    let filled = substitute(text, contents);
    let pieces = filled.split(',').filter(|piece| !piece.is_empty());

    pieces.map(|piece| piece.parse().ok().map(NpcId)).collect()
}

/// Two fixed mains of one nonzero series.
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

/// The start list after a resource is freed.
///
/// A startable non-exclusive step adds the rest.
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

/// The candidate order: who takes the freed one first.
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

/// Runtime only: a load registers the unfinished quests again.
#[derive(Component, Debug, Default)]
pub(crate) struct HeldNpcs {
    occupancy: Occupancy,
    held: BTreeMap<QuestId, Held>,
    /// Steps naming a freed NPC or place, for the last queued `QuestOp::NotifyOccupied`.
    to_tell: BTreeSet<QuestId>,
}

/// What one started step registered, so its release frees the same after its row is gone.
#[derive(Debug)]
struct Held {
    main: MainQuestId,
    npcs: Vec<NpcId>,
    places: Vec<u32>,
}

/// A random step's filled lists, else the row's.
pub(crate) fn quest_npcs(world: &World, player: Entity, quest: QuestId) -> Option<StepNpcs> {
    if is_random_quest(quest) {
        return random::step_npcs(world, player, quest);
    }
    tables(world).quest().subs.get(quest).map(row_npcs)
}

fn row_npcs(row: &SubQuestRow) -> StepNpcs {
    StepNpcs {
        exclusive: row.exclusive_npc_list.clone(),
        shared: row.shared_npc_list.clone(),
        places: row.exclusive_place_list.clone(),
        priority: row.exclusive_npc_priority,
    }
}

/// `GetQuestLackingResourceReq`: reads the quest's row whatever the player's state of it.
pub(crate) fn on_get_lacking_resource(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::GetQuestLackingResourceReq,
) -> wire::GetQuestLackingResourceRsp {
    let Some(lacking) = lacking(world, ctx.player, QuestId(req.quest_id)) else {
        return wire::GetQuestLackingResourceRsp {
            retcode: Retcode::FAIL.0,
            quest_id: req.quest_id,
            ..Default::default()
        };
    };
    wire::GetQuestLackingResourceRsp {
        retcode: Retcode::SUCC.0,
        quest_id: req.quest_id,
        lacking_resource_info: lacking.proto(),
        ..Default::default()
    }
}

/// The quest's own row, so `None` for a random step's id.
fn lacking(world: &World, player: Entity, quest: QuestId) -> Option<Lacking> {
    let data = tables(world);
    let row = data.quest().subs.get(quest)?;

    Some(lacking_in(world, player, quest, row.main, &row_npcs(row)))
}

fn lacking_in(
    world: &World,
    player: Entity,
    quest: QuestId,
    main: MainQuestId,
    lists: &StepNpcs,
) -> Lacking {
    let Some(held) = world.get::<HeldNpcs>(player) else {
        return Lacking::default();
    };

    let data = tables(world);

    with_facts(world, player, &data, |facts| {
        held.occupancy.lacking(quest, main, lists, facts)
    })
}

/// The NPCs and places an unstarted quest lacks, as the client lists them.
pub(crate) fn sent_lacking(
    world: &World,
    player: Entity,
    quest: &SubQuest,
) -> Option<wire::LackingResourceInfo> {
    if quest.state != QuestState::Unstarted {
        return None;
    }
    let lists = quest_npcs(world, player, quest.id)?;

    lacking_in(world, player, quest.id, quest.main, &lists).proto()
}

/// The place check, then whether the step's NPCs are all free.
///
/// The focused main waits for nobody.
pub(crate) fn resources_free(
    world: &World,
    player: Entity,
    quest: QuestId,
    main: MainQuestId,
) -> bool {
    if focus::focused(world, player) == Some(main) {
        return true;
    }

    let Some(npcs) = quest_npcs(world, player, quest) else {
        return true;
    };

    let Some(held) = world.get::<HeldNpcs>(player) else {
        return true;
    };

    let mut places = npcs.places.iter();
    if places.any(|place| held.occupancy.is_place_occupied(*place, main)) {
        return false;
    }

    let data = tables(world);

    with_facts(world, player, &data, |facts| {
        held.occupancy
            .all_npcs_free_for(quest, main, &npcs.exclusive, &npcs.shared, facts)
    })
}

/// Runs `check` with the NPC facts the pack and the player's share configs give.
fn with_facts<R>(
    world: &World,
    player: Entity,
    data: &ResourcePack,
    check: impl FnOnce(&NpcFacts) -> R,
) -> R {
    let is_daily = |npc: NpcId| data.npc().npcs.get(npc).is_some_and(|row| row.is_daily);
    let spots = |npc: NpcId, quest: QuestId| npc_spots(world, player, data, npc, quest);
    let facts = NpcFacts {
        is_daily: &is_daily,
        spots: &spots,
        conflict_distance: conflict_distance(data),
    };

    check(&facts)
}

/// Holds a started quest's exclusive NPCs and places.
pub(crate) fn hold(world: &mut World, player: Entity, quest: QuestId, main: MainQuestId) {
    let Some(npcs) = quest_npcs(world, player, quest) else {
        return;
    };

    if npcs.exclusive.is_empty() && npcs.places.is_empty() {
        return;
    }

    if world.get::<HeldNpcs>(player).is_none() {
        world.entity_mut(player).insert(HeldNpcs::default());
    }

    let Some(mut held) = world.get_mut::<HeldNpcs>(player) else {
        return;
    };

    held.occupancy
        .register(quest, main, &npcs.exclusive, &npcs.places);
    let step = Held { main, npcs: npcs.exclusive, places: npcs.places };
    held.held.insert(quest, step);
}

/// At load: every unfinished quest holds its NPCs and places again.
pub(crate) fn hold_unfinished(world: &mut World, player: Entity) {
    world.entity_mut(player).remove::<HeldNpcs>();
    let running: Vec<(QuestId, MainQuestId)> = world
        .get::<QuestBook>(player)
        .into_iter()
        .flat_map(|book| book.quests())
        .filter(|live| live.state == QuestState::Unfinished)
        .map(|live| (live.id, live.main))
        .collect();

    for (quest, main) in running {
        hold(world, player, quest, main);
    }
}

/// The other mains holding what a live step of `main` needs, each once.
pub(crate) fn mains_in_the_way(
    world: &World,
    player: Entity,
    main: MainQuestId,
) -> BTreeSet<MainQuestId> {
    let Some(book) = world.get::<QuestBook>(player) else {
        return BTreeSet::new();
    };

    let steps = book.quests().filter(|live| {
        live.main == main && matches!(live.state, QuestState::Unstarted | QuestState::Unfinished)
    });
    let holders = steps.flat_map(|live| {
        let lists = quest_npcs(world, player, live.id).unwrap_or_default();
        let lacking = lacking_in(world, player, live.id, main, &lists);
        let npcs = lacking.npcs.into_iter().map(|(_, holder)| holder);
        let places = lacking.places.into_iter().map(|(_, holder)| holder);

        npcs.chain(places).collect::<Vec<_>>()
    });

    holders
        .filter_map(|holder| book.quest(holder).map(|live| live.main))
        .collect()
}

/// Whether a started step holds `place`.
///
/// An anecdote has no main, so every holder counts.
pub(crate) fn is_place_held(world: &World, player: Entity, place: u32) -> bool {
    let held = world.get::<HeldNpcs>(player);
    held.is_some_and(|held| {
        held.occupancy
            .is_place_occupied(place, MainQuestId::default())
    })
}

/// The first started step, by id, that holds `place` against an anecdote.
pub(crate) fn place_holder(world: &World, player: Entity, place: u32) -> Option<QuestId> {
    let held = world.get::<HeldNpcs>(player)?;
    held.occupancy.place_holder(place, MainQuestId::default())
}

pub(crate) fn is_npc_held_by(world: &World, player: Entity, npc: NpcId, quest: QuestId) -> bool {
    let held = world.get::<HeldNpcs>(player);
    held.and_then(|held| held.held.get(&quest))
        .is_some_and(|step| step.npcs.contains(&npc))
}

/// Whether finishing frees resources, before a release is queued.
pub(crate) fn frees_resources(world: &World, player: Entity, quest: QuestId) -> bool {
    let listed = quest_npcs(world, player, quest)
        .is_some_and(|npcs| !npcs.exclusive.is_empty() || !npcs.places.is_empty());
    let held = world
        .get::<HeldNpcs>(player)
        .is_some_and(|held| held.held.contains_key(&quest));

    listed || held
}

/// A rollback's removal frees them, and nobody started.
pub(crate) fn release_on_rollback(world: &mut World, player: Entity, quest: QuestId) {
    take_held(world, player, quest);
}

/// Frees a step's NPCs and places, running the waiters first.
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
    let Some(freed_main) = row_main.or(held.as_ref().map(|held| held.main)) else {
        return;
    };

    let listed = quest_npcs(world, player, quest).map(|npcs| (npcs.exclusive, npcs.places));
    let held_lists = held.map(|held| (held.npcs, held.places));
    let (freed_npcs, freed_places) = listed.or(held_lists).unwrap_or_default();

    let candidates = candidates(world, player, data.quest(), &freed_npcs, &freed_places);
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
            chapter::can_start_parent(world, player, main)
                && resources_free(world, player, quest, main)
        })
    };

    let npc_exclusive = |quest| {
        waiting
            .iter()
            .any(|step| step.quest == quest && step.npc_exclusive)
    };

    let queue = start_queue(&sorted, can_start, npc_exclusive);

    debug!("quest {quest} freed its NPCs and places; starting {queue:?}");
    ops::push_front(
        world,
        player,
        queue.into_iter().map(|quest| QuestOp::Start { quest }),
    );
}

fn take_held(world: &mut World, player: Entity, quest: QuestId) -> Option<Held> {
    let mut held = world.get_mut::<HeldNpcs>(player)?;
    let step = held.held.remove(&quest)?;
    held.occupancy.unregister(quest, &step.npcs, &step.places);

    Some(step)
}

/// The candidates: the static indexes and live random steps.
fn candidates(
    world: &World,
    player: Entity,
    quests: &QuestTables,
    npcs: &[NpcId],
    places: &[u32],
) -> BTreeSet<QuestId> {
    let mut candidates = BTreeSet::new();
    for place in places {
        candidates.extend(quests.exclusive_place_quests(*place));
    }

    for npc in npcs {
        candidates.extend(quests.exclusive_npc_quests(*npc));
        candidates.extend(quests.shared_npc_quests(*npc));
        candidates.extend(random::steps_naming(world, player, *npc));
    }

    candidates
}

/// Unfinished quests sharing a started step's NPC start over.
pub(crate) fn rollback_shared(world: &mut World, player: Entity, quest: QuestId) {
    let Some(npcs) = quest_npcs(world, player, quest) else {
        return;
    };

    let Some(book) = world.get::<QuestBook>(player) else {
        return;
    };

    let data = tables(world);
    let unfinished = |sharer: &QuestId| {
        book.quest(*sharer)
            .is_some_and(|live| live.state == QuestState::Unfinished)
    };

    let sharers: BTreeSet<QuestId> = npcs
        .exclusive
        .iter()
        .flat_map(|npc| data.quest().shared_npc_quests(*npc))
        .filter(unfinished)
        .collect();

    let sharers = ops::claim_rollbacks(world, player, quest, sharers);
    if sharers.is_empty() {
        return;
    }

    debug!("quest {quest} took an NPC that {sharers:?} share; they start over");
    ops::guarded(world, player, |world| {
        let again = sharers.iter().flat_map(|&sharer| {
            let remove = QuestOp::Remove {
                quest: sharer,
                tell: Tell::Client,
                kind: RemoveKind::SharedNpcTaken,
            };
            let accept = QuestOp::Accept {
                quest: sharer,
                source: AcceptSource::Cond,
                gate: Gate::Honour,
            };

            [remove, accept]
        });

        ops::push_all(world, player, again);
        crate::cond::meet::check(world, player, &sharers);
    });
}

fn told_of_release(quests: &QuestTables, npcs: &[NpcId], places: &[u32]) -> BTreeSet<QuestId> {
    let mut told = BTreeSet::new();
    for place in places {
        told.extend(quests.exclusive_place_quests(*place));
    }

    for npc in npcs {
        told.extend(quests.exclusive_npc_quests(*npc));
        told.extend(quests.shared_npc_quests(*npc));
    }

    told
}

/// Notes who is told once `quest` has freed its NPCs and places.
pub(crate) fn will_tell(world: &mut World, player: Entity, quest: QuestId) {
    let lists = quest_npcs(world, player, quest).unwrap_or_default();
    let data = tables(world);
    let told = told_of_release(data.quest(), &lists.exclusive, &lists.places);

    // Without the component nothing was ever held, so nobody waits.
    if let Some(mut held) = world.get_mut::<HeldNpcs>(player) {
        held.to_tell.extend(told);
    }
}

/// `QuestOp::NotifyOccupied`: each unstarted quest naming a freed NPC or place is sent again.
pub(crate) fn notify_occupied(world: &mut World, player: Entity) {
    // An ended main frees step after step, and only the last release shows who holds what.
    if ops::is_queued(world, player, QuestOp::NotifyOccupied) {
        return;
    }

    let Some(mut held) = world.get_mut::<HeldNpcs>(player) else {
        return;
    };
    let mut told = std::mem::take(&mut held.to_tell);

    let Some(book) = world.get::<QuestBook>(player) else {
        return;
    };
    told.retain(|quest| {
        book.quest(*quest)
            .is_some_and(|live| live.state == QuestState::Unstarted)
    });

    for quest in told {
        notify::send_list_update(world, player, quest);
    }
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
    let npcs = quest_npcs(world, player, quest)?;

    Some(Waiting {
        quest,
        main: live.main,
        same_series: same_series(data.quest(), live.main, freed_main),
        place_exclusive: !npcs.places.is_empty(),
        npc_exclusive: !npcs.exclusive.is_empty(),
        priority: npcs.priority,
        accept_time_secs: live.accept_time_secs,
    })
}

/// The spots from the step's template row, else a daily NPC's born spots.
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
    let scripts = world.get_resource::<QuestScripts>();
    let script = main
        .zip(scripts)
        .and_then(|(main, scripts)| scripts.parents().get(&main))
        .and_then(|parent| parent.quest.get(&config));

    let entries: Vec<_> = script
        .into_iter()
        .flat_map(|script| &script.npcs)
        .filter(|script| script.id == npc)
        .collect();
    let scripted = (!entries.is_empty()).then(|| {
        let placed = entries.iter().filter(|script| script.point.scene_id.0 != 0);
        placed
            .filter_map(|script| {
                let placed = script.point.placed?;
                Some(NpcSpot {
                    scene: script.point.scene_id,
                    root: script.room_id,
                    pos: placed.pos,
                })
            })
            .collect()
    });

    let is_daily = data.npc().npcs.get(npc).is_some_and(|row| row.is_daily);

    spots_or_born(scripted, is_daily, || {
        born_spots(&data.scene().npc_born, npc)
    })
}

/// The step's own entry wins.
///
/// Only a daily NPC falls back.
fn spots_or_born(
    scripted: Option<Vec<NpcSpot>>,
    is_daily: bool,
    born: impl FnOnce() -> Vec<NpcSpot>,
) -> Vec<NpcSpot> {
    match scripted {
        Some(spots) => spots,
        None if is_daily => born(),
        None => Vec::new(),
    }
}

/// Every scene's born entries naming `npc`.
fn born_spots(scenes: &HashMap<SceneId, NpcBornGroups>, npc: NpcId) -> Vec<NpcSpot> {
    let mut spots = Vec::new();
    for (scene, born) in scenes {
        let named = born.npcs.iter().filter(|entry| entry.npc == npc);
        spots.extend(named.map(|entry| NpcSpot {
            scene: *scene,
            root: entry.room,
            pos: entry.pos,
        }));
    }

    spots
}

fn conflict_distance(data: &ResourcePack) -> f32 {
    let value = data.item().const_values.get(NPC_CONFLICT_DISTANCE);
    let first = value.and_then(|slots| slots.first());

    first.and_then(|slot| slot.parse().ok()).unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use open_shen_proto::game as wire;
    use open_shen_resources::{MainQuestRow, NpcBorn, NpcBornGroups, Table};

    use super::*;
    use crate::{
        cond::CONDS,
        content::CONTENTS,
        exec::EXECS,
        gate::handler::Handlers,
        scripts::{NpcScript, ParentQuestScript, QuestScript, ScriptPoint},
        testing::{
            CONVERGE_LEFT, CONVERGE_RIGHT, CONVERGE_ROOT, CONVERGE_TAIL, HELD_NPC, HELD_PLACE,
            HOLDER_MAIN, HOLDER_QUEST, Harness, MUTUAL_FIRST, MUTUAL_SECOND, PLACE_WAITER, PLACED,
            SECOND_WAITER, SELF_SHARER, SHARE_VAR, SHARER_QUEST, WAITER_QUEST, of, test_tables,
        },
    };

    fn accept(harness: &mut Harness, quest: QuestId, source: AcceptSource) {
        harness.push(QuestOp::Accept { quest, source, gate: Gate::Honour });
    }

    fn state(harness: &Harness, quest: QuestId) -> Option<QuestState> {
        harness.book().quest(quest).map(|live| live.state)
    }

    /// A harness running the real conds, with `SHARE_VAR` set so the sharers accept.
    fn sharing_harness() -> Harness {
        let mut harness = Harness::new();
        harness
            .world
            .insert_resource(Handlers { conds: CONDS, contents: CONTENTS, execs: EXECS });

        let player = harness.player;
        let mut book = harness.world.get_mut::<QuestBook>(player).unwrap();
        book.global_vars.insert(SHARE_VAR, 1);

        harness
    }

    fn deletions(sent: &[wire::QuestDelNotify], quest: QuestId) -> usize {
        sent.iter().filter(|del| del.quest_id == quest.0).count()
    }

    /// Every step naming `HELD_NPC` stands it at the same point of scene 3.
    fn place_held_npc(harness: &mut Harness) {
        let npc = NpcScript {
            id: HELD_NPC,
            room_id: 0,
            point: ScriptPoint {
                scene_id: SceneId(3),
                name: "HeldNpc".into(),
                placed: None,
            },
        };

        let script = QuestScript { npcs: vec![npc], ..QuestScript::default() };
        let data = test_tables();
        let parent = |quest: QuestId| {
            let main = data.subs.get(quest).unwrap().main;
            let parent = ParentQuestScript {
                quest: BTreeMap::from([(quest, script.clone())]),
                ..ParentQuestScript::default()
            };

            (main, parent)
        };

        let quests = [HOLDER_QUEST, SHARER_QUEST, WAITER_QUEST, SECOND_WAITER];
        let parents = HashMap::from(quests.map(parent));
        let (scripts, _) = QuestScripts::resolve(parents, |_, _| Some(PLACED));
        harness.world.insert_resource(scripts);
    }

    #[test]
    fn a_place_is_occupied_only_by_a_step_of_another_main() {
        let mut occupancy = Occupancy::default();

        occupancy.register(QuestId(1), MainQuestId(10), &[], &[7]);

        assert!(occupancy.is_place_occupied(7, MainQuestId(20)));
        assert!(!occupancy.is_place_occupied(7, MainQuestId(10)));
        assert!(!occupancy.is_place_occupied(8, MainQuestId(20)));
        assert!(occupancy.unregister(QuestId(1), &[], &[7]));
        assert!(!occupancy.is_place_occupied(7, MainQuestId(20)));
    }

    #[test]
    fn a_release_tells_the_quests_naming_its_places_and_npcs() {
        let told = told_of_release(&test_tables(), &[HELD_NPC], &[HELD_PLACE]);

        let expected = [
            HOLDER_QUEST,
            PLACE_WAITER,
            WAITER_QUEST,
            SECOND_WAITER,
            SHARER_QUEST,
        ];
        assert_eq!(told, BTreeSet::from(expected));
    }

    #[test]
    fn a_steps_own_npc_entry_wins_and_only_a_daily_npc_falls_back_to_its_born_spots() {
        let born = || vec![spot(3, 0, 5.0)];

        assert_eq!(spots_or_born(Some(Vec::new()), true, born), []);
        assert_eq!(
            spots_or_born(Some(vec![spot(3, 1, 0.0)]), true, born),
            [spot(3, 1, 0.0)]
        );
        assert_eq!(spots_or_born(None, true, born), born());
        assert_eq!(spots_or_born(None, false, born), []);
    }

    #[test]
    fn an_npcs_born_spots_gather_every_scene_entry_naming_it() {
        let entry = |npc: u32, room: u32, x: f32| NpcBorn {
            npc: NpcId(npc),
            room,
            pos: Vec3::new(x, 50.0, 0.0),
        };

        let scene = |npcs: Vec<NpcBorn>| NpcBornGroups { npcs, ..NpcBornGroups::default() };
        let scenes = HashMap::from([
            (
                SceneId(3),
                scene(vec![entry(100, 1, 0.0), entry(101, 0, 1.0)]),
            ),
            (SceneId(5), scene(vec![entry(100, 0, 9.9)])),
        ]);

        let mut spots = born_spots(&scenes, NpcId(100));
        spots.sort_by_key(|spot| spot.scene.0);

        assert_eq!(spots, [spot(3, 1, 0.0), spot(5, 0, 9.9)]);
        assert!(born_spots(&scenes, NpcId(7)).is_empty());
    }

    #[test]
    fn a_fixed_step_waits_on_an_npc_another_main_holds_and_starts_once_it_is_freed() {
        let mut harness = Harness::new();
        place_held_npc(&mut harness);

        accept(&mut harness, HOLDER_QUEST, AcceptSource::Gm);
        accept(&mut harness, WAITER_QUEST, AcceptSource::Gm);
        assert_eq!(state(&harness, WAITER_QUEST), Some(QuestState::Unstarted));
        harness.push(QuestOp::Finish { quest: HOLDER_QUEST });

        assert_eq!(state(&harness, WAITER_QUEST), Some(QuestState::Unfinished));
    }

    #[test]
    fn a_gm_accept_past_the_gate_starts_a_step_whose_npc_and_place_another_main_holds() {
        let mut harness = Harness::new();
        place_held_npc(&mut harness);
        accept(&mut harness, HOLDER_QUEST, AcceptSource::Gm);

        for waiter in [WAITER_QUEST, PLACE_WAITER] {
            harness.push(QuestOp::Accept {
                quest: waiter,
                source: AcceptSource::Gm,
                gate: Gate::Skip,
            });
        }

        assert_eq!(state(&harness, WAITER_QUEST), Some(QuestState::Unfinished));
        assert_eq!(state(&harness, PLACE_WAITER), Some(QuestState::Unfinished));
    }

    #[test]
    fn a_fixed_step_waits_on_a_place_another_main_holds_and_starts_once_it_is_freed() {
        let mut harness = Harness::new();

        accept(&mut harness, HOLDER_QUEST, AcceptSource::Gm);
        accept(&mut harness, PLACE_WAITER, AcceptSource::Gm);
        assert_eq!(state(&harness, PLACE_WAITER), Some(QuestState::Unstarted));
        harness.push(QuestOp::Finish { quest: HOLDER_QUEST });

        assert_eq!(state(&harness, PLACE_WAITER), Some(QuestState::Unfinished));
    }

    #[test]
    fn starting_an_exclusive_holder_sends_a_running_quest_sharing_its_npc_back_to_wait() {
        let mut harness = sharing_harness();
        place_held_npc(&mut harness);

        accept(&mut harness, SHARER_QUEST, AcceptSource::Cond);
        assert_eq!(state(&harness, SHARER_QUEST), Some(QuestState::Unfinished));
        harness.sent();
        accept(&mut harness, HOLDER_QUEST, AcceptSource::Gm);

        assert_eq!(state(&harness, SHARER_QUEST), Some(QuestState::Unstarted));
        let deleted: Vec<wire::QuestDelNotify> = of(&harness.sent());
        assert!(deleted.iter().any(|del| del.quest_id == SHARER_QUEST.0));
        harness.push(QuestOp::Finish { quest: HOLDER_QUEST });
        assert_eq!(state(&harness, SHARER_QUEST), Some(QuestState::Unfinished));
    }

    #[test]
    fn a_step_sharing_the_npc_it_holds_never_rolls_itself_back() {
        let mut harness = sharing_harness();

        accept(&mut harness, SELF_SHARER, AcceptSource::Cond);

        assert_eq!(state(&harness, SELF_SHARER), Some(QuestState::Unfinished));
        let deleted: Vec<wire::QuestDelNotify> = of(&harness.sent());
        assert_eq!(deletions(&deleted, SELF_SHARER), 0);
    }

    #[test]
    fn a_restarted_step_never_rolls_back_the_start_that_restarted_it() {
        let mut harness = sharing_harness();

        accept(&mut harness, MUTUAL_FIRST, AcceptSource::Cond);
        accept(&mut harness, MUTUAL_SECOND, AcceptSource::Cond);

        assert_eq!(state(&harness, MUTUAL_FIRST), Some(QuestState::Unfinished));
        assert_eq!(state(&harness, MUTUAL_SECOND), Some(QuestState::Unfinished));
        let deleted: Vec<wire::QuestDelNotify> = of(&harness.sent());
        assert_eq!(deletions(&deleted, MUTUAL_FIRST), 1);
        assert_eq!(deletions(&deleted, MUTUAL_SECOND), 0);
    }

    #[test]
    fn two_rollback_chains_meeting_on_one_step_roll_it_back_twice() {
        let mut harness = sharing_harness();
        for quest in [CONVERGE_LEFT, CONVERGE_RIGHT, CONVERGE_TAIL] {
            accept(&mut harness, quest, AcceptSource::Cond);
            assert_eq!(state(&harness, quest), Some(QuestState::Unfinished));
        }

        harness.sent();

        accept(&mut harness, CONVERGE_ROOT, AcceptSource::Gm);

        assert_eq!(state(&harness, CONVERGE_TAIL), Some(QuestState::Unfinished));
        let deleted: Vec<wire::QuestDelNotify> = of(&harness.sent());
        assert_eq!(deletions(&deleted, CONVERGE_LEFT), 1);
        assert_eq!(deletions(&deleted, CONVERGE_RIGHT), 1);
        assert_eq!(deletions(&deleted, CONVERGE_TAIL), 2);
    }

    #[test]
    fn a_load_drops_earlier_holds_and_holds_each_unfinished_quest_again() {
        let mut harness = Harness::new();
        accept(&mut harness, HOLDER_QUEST, AcceptSource::Gm);
        let player = harness.player;
        let stale = Held {
            main: MainQuestId(1),
            npcs: Vec::new(),
            places: vec![5],
        };

        let mut held = harness.world.get_mut::<HeldNpcs>(player).unwrap();
        held.occupancy
            .register(QuestId(1), MainQuestId(1), &[], &[5]);
        held.held.insert(QuestId(1), stale);

        hold_unfinished(&mut harness.world, player);

        let held = harness.world.get::<HeldNpcs>(player).unwrap();
        assert_eq!(
            held.held.keys().copied().collect::<Vec<_>>(),
            [HOLDER_QUEST]
        );
        assert!(!held.occupancy.is_place_occupied(5, MainQuestId(2)));
        assert!(held.occupancy.is_place_occupied(HELD_PLACE, MainQuestId(2)));
    }

    #[test]
    fn a_freed_npc_tells_the_client_again_about_a_quest_still_waiting_on_it() {
        let mut harness = Harness::new();
        place_held_npc(&mut harness);
        accept(&mut harness, HOLDER_QUEST, AcceptSource::Gm);
        accept(&mut harness, WAITER_QUEST, AcceptSource::Gm);
        accept(&mut harness, SECOND_WAITER, AcceptSource::Gm);
        harness.sent();

        harness.push(QuestOp::Finish { quest: HOLDER_QUEST });

        assert_eq!(state(&harness, WAITER_QUEST), Some(QuestState::Unfinished));
        assert_eq!(state(&harness, SECOND_WAITER), Some(QuestState::Unstarted));
        let updates: Vec<wire::QuestListUpdateNotify> = of(&harness.sent());
        let told: Vec<u32> = updates
            .iter()
            .flat_map(|update| &update.quest_list)
            .map(|quest| quest.quest_id)
            .collect();
        assert_eq!(told.last(), Some(&SECOND_WAITER.0));
    }

    #[test]
    fn a_main_that_ends_tells_a_waiting_quest_once_who_holds_its_npc_now() {
        let mut harness = Harness::new();
        place_held_npc(&mut harness);
        accept(&mut harness, HOLDER_QUEST, AcceptSource::Gm);
        accept(&mut harness, WAITER_QUEST, AcceptSource::Gm);
        accept(&mut harness, SECOND_WAITER, AcceptSource::Gm);
        harness.sent();

        let player = harness.player;
        ops::guarded(&mut harness.world, player, |world| {
            let end = [
                QuestOp::Finish { quest: HOLDER_QUEST },
                QuestOp::FinishParent { main: HOLDER_MAIN },
            ];
            ops::push_all(world, player, end);
        });
        harness.settle();

        let updates: Vec<wire::QuestListUpdateNotify> = of(&harness.sent());
        let told: Vec<&wire::Quest> = updates
            .iter()
            .flat_map(|update| &update.quest_list)
            .filter(|quest| quest.quest_id == SECOND_WAITER.0)
            .collect();
        assert_eq!(told.len(), 1);
        let lacking = told[0].lacking_resource_info.as_ref().unwrap();
        assert_eq!(
            lacking.lacked_npc_map.get(&HELD_NPC.0),
            Some(&WAITER_QUEST.0)
        );
    }

    fn ask(harness: &mut Harness, quest: QuestId) -> wire::GetQuestLackingResourceRsp {
        let ctx = harness.ctx();
        let req = wire::GetQuestLackingResourceReq { quest_id: quest.0, ..Default::default() };

        on_get_lacking_resource(&mut harness.world, &ctx, req)
    }

    fn info(rsp: &wire::GetQuestLackingResourceRsp) -> wire::LackingResourceInfo {
        rsp.lacking_resource_info.clone().unwrap_or_default()
    }

    #[test]
    fn a_quest_lacks_the_npc_and_place_another_main_holds_whether_or_not_it_is_accepted() {
        let mut harness = Harness::new();
        place_held_npc(&mut harness);
        accept(&mut harness, HOLDER_QUEST, AcceptSource::Gm);
        accept(&mut harness, WAITER_QUEST, AcceptSource::Gm);

        let waiting = ask(&mut harness, WAITER_QUEST);
        let unaccepted = ask(&mut harness, SECOND_WAITER);
        let place = ask(&mut harness, PLACE_WAITER);

        for rsp in [&waiting, &unaccepted] {
            assert_eq!(rsp.retcode, Retcode::SUCC.0);
            let lists = info(rsp);
            assert_eq!(lists.lacked_npc_list, [HELD_NPC.0]);
            assert_eq!(lists.lacked_npc_map.get(&HELD_NPC.0), Some(&HOLDER_QUEST.0));
            assert!(lists.lacked_place_list.is_empty());
        }

        assert_eq!(unaccepted.quest_id, SECOND_WAITER.0);
        let place = info(&place);
        assert_eq!(place.lacked_place_list, [HELD_PLACE]);
        assert_eq!(
            place.lacked_place_map.get(&HELD_PLACE),
            Some(&HOLDER_QUEST.0)
        );
        assert!(place.lacked_npc_list.is_empty());
    }

    #[test]
    fn a_quest_lacks_nothing_once_the_holder_ends() {
        let mut harness = Harness::new();
        place_held_npc(&mut harness);
        accept(&mut harness, HOLDER_QUEST, AcceptSource::Gm);
        harness.push(QuestOp::Finish { quest: HOLDER_QUEST });

        let rsp = ask(&mut harness, WAITER_QUEST);

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(rsp.lacking_resource_info, None);
    }

    #[test]
    fn a_quest_without_a_row_is_refused_echoing_its_id() {
        let mut harness = Harness::new();
        let unknown = QuestId(1);

        let rsp = ask(&mut harness, unknown);

        assert_eq!((rsp.retcode, rsp.quest_id), (Retcode::FAIL.0, unknown.0));
        assert_eq!(rsp.lacking_resource_info, None);
    }

    fn sent_quest(harness: &mut Harness, quest: QuestId) -> Option<wire::Quest> {
        let updates: Vec<wire::QuestListUpdateNotify> = of(&harness.sent());
        updates
            .into_iter()
            .flat_map(|update| update.quest_list)
            .rfind(|sent| sent.quest_id == quest.0)
    }

    #[test]
    fn a_waiting_step_is_sent_with_the_npc_or_place_another_main_holds() {
        let mut harness = Harness::new();
        place_held_npc(&mut harness);
        accept(&mut harness, HOLDER_QUEST, AcceptSource::Gm);
        harness.sent();

        accept(&mut harness, WAITER_QUEST, AcceptSource::Gm);
        let waiter = sent_quest(&mut harness, WAITER_QUEST).unwrap();
        accept(&mut harness, PLACE_WAITER, AcceptSource::Gm);
        let place = sent_quest(&mut harness, PLACE_WAITER).unwrap();

        let npcs = waiter.lacking_resource_info.unwrap();
        assert_eq!(npcs.lacked_npc_list, [HELD_NPC.0]);
        assert_eq!(npcs.lacked_npc_map.get(&HELD_NPC.0), Some(&HOLDER_QUEST.0));
        let places = place.lacking_resource_info.unwrap();
        assert_eq!(places.lacked_place_list, [HELD_PLACE]);
        assert_eq!(
            places.lacked_place_map.get(&HELD_PLACE),
            Some(&HOLDER_QUEST.0)
        );
    }

    #[test]
    fn a_started_step_is_sent_without_lacking_lists() {
        let mut harness = Harness::new();
        place_held_npc(&mut harness);
        accept(&mut harness, HOLDER_QUEST, AcceptSource::Gm);
        accept(&mut harness, WAITER_QUEST, AcceptSource::Gm);
        harness.sent();

        harness.push(QuestOp::Finish { quest: HOLDER_QUEST });

        assert_eq!(state(&harness, WAITER_QUEST), Some(QuestState::Unfinished));
        let waiter = sent_quest(&mut harness, WAITER_QUEST).unwrap();
        assert_eq!(waiter.lacking_resource_info, None);
    }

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
        let row = |id: u32, series: u32| MainQuestRow {
            id: MainQuestId(id),
            series,
            ..MainQuestRow::default()
        };

        let mut quests = QuestTables::default();
        let mains = vec![row(1, 7), row(2, 7), row(3, 0), row(4, 0)];
        quests.mains = Table::from_rows("mains", mains).unwrap();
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

    fn never_daily(_: NpcId) -> bool {
        false
    }

    fn one_spot(_: NpcId, _: QuestId) -> Vec<NpcSpot> {
        vec![spot(3, 1, 0.0)]
    }

    fn near_facts() -> NpcFacts<'static> {
        NpcFacts {
            is_daily: &never_daily,
            spots: &one_spot,
            conflict_distance: 10.0,
        }
    }

    fn lists(shared: &[u32], exclusive: &[u32], places: &[u32]) -> StepNpcs {
        StepNpcs {
            exclusive: exclusive.iter().map(|npc| NpcId(*npc)).collect(),
            shared: shared.iter().map(|npc| NpcId(*npc)).collect(),
            places: places.to_vec(),
            priority: 0,
        }
    }

    #[test]
    fn free_npcs_and_places_or_ones_the_same_main_holds_lack_nothing() {
        let mut occupancy = Occupancy::default();
        let wanted = lists(&[100], &[101], &[7]);

        let empty = occupancy.lacking(QuestId(2), MainQuestId(20), &wanted, &near_facts());
        occupancy.register(QuestId(1), MainQuestId(20), &[NpcId(100), NpcId(101)], &[7]);
        let own = occupancy.lacking(QuestId(2), MainQuestId(20), &wanted, &near_facts());

        assert_eq!(empty, Lacking::default());
        assert_eq!(own, Lacking::default());
    }

    #[test]
    fn a_held_npc_or_place_is_lacked_with_its_first_holder_of_another_main() {
        let mut occupancy = Occupancy::default();
        occupancy.register(QuestId(1), MainQuestId(20), &[NpcId(100)], &[7]);
        occupancy.register(QuestId(4), MainQuestId(10), &[NpcId(100)], &[7]);
        occupancy.register(QuestId(9), MainQuestId(30), &[NpcId(100)], &[7]);

        let wanted = lists(&[], &[100], &[7]);
        let lacking = occupancy.lacking(QuestId(2), MainQuestId(20), &wanted, &near_facts());

        assert_eq!(lacking.npcs, [(NpcId(100), QuestId(4))]);
        assert_eq!(lacking.places, [(7, QuestId(4))]);
    }

    #[test]
    fn shared_npcs_are_lacked_before_exclusive_ones_and_one_on_both_lists_twice() {
        let mut occupancy = Occupancy::default();
        occupancy.register(QuestId(1), MainQuestId(10), &[NpcId(100), NpcId(101)], &[]);

        let wanted = lists(&[101, 100], &[100, 102], &[]);
        let lacking = occupancy.lacking(QuestId(2), MainQuestId(20), &wanted, &near_facts());

        let holder = QuestId(1);
        let expected = [
            (NpcId(101), holder),
            (NpcId(100), holder),
            (NpcId(100), holder),
        ];
        assert_eq!(lacking.npcs, expected);
    }

    #[test]
    fn lacking_lists_go_out_as_lists_and_holder_maps_and_nothing_lacking_stays_off() {
        let lacking = Lacking {
            npcs: vec![(NpcId(5), QuestId(70)), (NpcId(5), QuestId(70))],
            places: vec![(9, QuestId(71))],
        };

        let info = lacking.proto().unwrap();

        assert_eq!(info.lacked_npc_list, [5, 5]);
        assert_eq!(info.lacked_npc_map, BTreeMap::from([(5, 70)]));
        assert_eq!(info.lacked_place_list, [9]);
        assert_eq!(info.lacked_place_map, BTreeMap::from([(9, 71)]));
        assert_eq!(Lacking::default().proto(), None);
    }

    #[test]
    fn an_npc_the_asker_does_not_stand_near_the_holder_is_not_lacked() {
        let mut occupancy = Occupancy::default();
        occupancy.register(QuestId(1), MainQuestId(10), &[NpcId(100)], &[]);
        let far = |_: NpcId, quest: QuestId| {
            vec![spot(3, 1, if quest == QuestId(1) { 50.0 } else { 0.0 })]
        };

        let facts = NpcFacts {
            is_daily: &never_daily,
            spots: &far,
            conflict_distance: 10.0,
        };

        let lacking = occupancy.lacking(
            QuestId(2),
            MainQuestId(20),
            &lists(&[100], &[], &[]),
            &facts,
        );

        assert_eq!(lacking, Lacking::default());
    }
}
