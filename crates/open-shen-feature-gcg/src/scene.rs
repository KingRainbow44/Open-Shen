//! The tavern scene builder: which regulars and week guests sit where in the card game tavern.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::is_open;
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_quest::api;
use open_shen_player_quest::event::QuestStateChanged;
use open_shen_player_quest::state::QuestState;
use open_shen_proto::game::{GCGTavernNpcInfo, GCGTavernNpcInfoNotify};
use open_shen_resources::{ConstValues, GcgPointMotionType, GcgSceneDistributionRow, GcgTables};
use open_shen_types::{GroupId, QuestId, SceneId, Uid};
use tracing::debug;

use crate::duel::StartError;
use crate::intent::{BroadcastTavernNpcs, RefreshTavernCats};
use crate::model::{
    GameId, GcgActiveDuel, GcgDuelLink, GcgTavern, GcgTavernInvite, GcgTavernRefreshed,
    TavernScene, WeekState,
};
use crate::tavern::SCENE_BUILDER_OPEN_STATE;
use crate::week::{is_busy, take_any};

const TAVERN_SCENE: &str = "CONST_VALUE_GCG_TAVERN_SCENE_ID";
const TAVERN_GROUP: &str = "CONST_VALUE_GCG_TAVERN_GROUP_ID";
const REGULAR_COUNT: &str = "CONST_VALUE_GCG_TAVERN_CONST_NPC_COUNT";
/// Official `checkCanRefreshScene`'s fixed wait between two reseatings, in real time.
const REFRESH_GAP: Duration = Duration::from_secs(12);

/// The tavern's scene and the group holding its cats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TavernIds {
    pub scene_id: SceneId,
    pub group_id: GroupId,
}

impl TavernIds {
    pub fn from_const_values(values: &ConstValues) -> Option<Self> {
        Some(Self {
            scene_id: SceneId(values.u32(TAVERN_SCENE)?),
            group_id: GroupId(values.u32(TAVERN_GROUP)?),
        })
    }
}

/// Someone the builder seats: a `GCGSceneConstNpcExcelConfigData` or week guest id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Seat {
    Regular(u32),
    Guest(u32),
}

/// What a reseating reads besides the tavern itself.
pub struct SceneInputs<'a> {
    pub tables: &'a GcgTables,
    pub regular_count: usize,
    pub quests: &'a dyn Fn(QuestId) -> QuestState,
}

/// What the seam knows of an entry into the tavern scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TavernEntry {
    /// Players in the tavern scene, the entering one included.
    pub players: usize,
    /// The entering player last left the duel dungeon, official `getLastDungeonId`.
    pub after_duel: bool,
    pub owner_in_duel_dungeon: bool,
}

/// Official `getRandomDistributionId`: another seating, each weighed by its own id as official.
pub fn pick_distribution(tables: &GcgTables, current: u32, rng: &mut WorldRng) -> Option<u32> {
    let ids = tables.scene_distributions.iter().map(|row| row.id);
    let weighted: Vec<(u32, u32)> = ids.filter(|&id| id != current).map(|id| (id, id)).collect();
    rng.pick_weighted(&weighted).copied()
}

/// Official `getRandomConstNpc`: regulars past their pre quest, those not busy in a quest first.
pub fn pick_regulars(inputs: &SceneInputs, rng: &mut WorldRng) -> BTreeSet<u32> {
    let quests = inputs.quests;
    let mut free = BTreeSet::new();
    let mut busy = BTreeSet::new();
    for row in inputs.tables.scene_const_npcs.iter() {
        let waiting =
            row.pre_quest_id != QuestId(0) && quests(row.pre_quest_id) != QuestState::Finished;
        if waiting {
            continue;
        }
        if is_busy(&row.cond_quest_list, quests) {
            busy.insert(row.id);
        } else {
            free.insert(row.id);
        }
    }

    let mut picked = BTreeSet::new();
    for pool in [&mut free, &mut busy] {
        while picked.len() < inputs.regular_count && !pool.is_empty() {
            picked.insert(take_any(pool, rng));
        }
    }

    picked
}

/// Official `fillNpcScenePoint`: standing guests take stand points, then all in list order.
pub fn seat(
    mut points: Vec<u32>,
    seats: BTreeSet<Seat>,
    tables: &GcgTables,
    rng: &mut WorldRng,
) -> BTreeMap<Seat, u32> {
    let mut left = seats;
    let mut standing: BTreeSet<Seat> = left
        .iter()
        .copied()
        .filter(|&seat| stands(tables, seat))
        .collect();
    let mut placed = BTreeMap::new();

    for point in &mut points {
        if standing.is_empty() {
            break;
        }
        if !is_stand_point(tables, *point) {
            continue;
        }
        let seat = take_any(&mut standing, rng);
        left.remove(&seat);
        placed.insert(seat, std::mem::take(point));
    }

    for point in points.into_iter().filter(|&point| point != 0) {
        if left.is_empty() {
            break;
        }
        placed.insert(take_any(&mut left, rng), point);
    }
    if !left.is_empty() {
        debug!("{left:?} find no tavern scene point");
    }

    placed
}

/// Official `refreshNpcInfo` past its open state: the new seating's cat suite; `None` keeps it.
pub fn refresh(tavern: &mut GcgTavern, inputs: &SceneInputs, rng: &mut WorldRng) -> Option<u32> {
    let tables = inputs.tables;
    let id = pick_distribution(tables, tavern.scene.distribution_id, rng)?;
    let row = tables.scene_distributions.get(id)?;
    let regulars = pick_regulars(inputs, rng);

    for guest in &mut tavern.week.guests {
        guest.scene_point = 0;
    }
    let guests = tavern.week.guests.iter().filter(|guest| guest.unlocked);
    let seats = regulars
        .into_iter()
        .map(Seat::Regular)
        .chain(guests.map(|guest| Seat::Guest(guest.id)))
        .collect();
    let placed = seat(points_of(row), seats, tables, rng);

    tavern.scene = TavernScene {
        distribution_id: id,
        regulars: BTreeMap::new(),
    };
    for (seat, point) in placed {
        match seat {
            Seat::Regular(regular) => {
                tavern.scene.regulars.insert(regular, point);
            }
            Seat::Guest(guest) => place_guest(&mut tavern.week, guest, point),
        }
    }

    Some(row.cat_suite_index)
}

/// Official `appendWeekNpcScenePointInfo`: unlocked guests without a seat take the free points.
pub fn seat_new_guests(
    week: &mut WeekState,
    scene: &TavernScene,
    tables: &GcgTables,
    rng: &mut WorldRng,
) {
    let Some(row) = tables.scene_distributions.get(scene.distribution_id) else {
        return;
    };
    let waiting = week
        .guests
        .iter()
        .filter(|guest| guest.unlocked && guest.scene_point == 0);
    let seats: BTreeSet<Seat> = waiting.map(|guest| Seat::Guest(guest.id)).collect();
    if seats.is_empty() {
        return;
    }

    let guest_points = week.guests.iter().map(|guest| guest.scene_point);
    let held: BTreeSet<u32> = guest_points
        .chain(scene.regulars.values().copied())
        .collect();
    let free = points_of(row)
        .into_iter()
        .filter(|point| !held.contains(point))
        .collect();
    for (seat, point) in seat(free, seats, tables, rng) {
        if let Seat::Guest(guest) = seat {
            place_guest(week, guest, point);
        }
    }
}

/// Official `fillNpcInfo` past 3309: regulars and guests not in a quest, the invited character.
pub fn npc_notify(
    tavern: &GcgTavern,
    invite: Option<&GcgTavernInvite>,
    tables: &GcgTables,
    quests: &dyn Fn(QuestId) -> QuestState,
) -> GCGTavernNpcInfoNotify {
    let mut notify = GCGTavernNpcInfoNotify::default();
    for (&id, &point) in &tavern.scene.regulars {
        let Some(row) = tables.scene_const_npcs.get(id) else {
            continue;
        };
        if !is_busy(&row.cond_quest_list, quests) {
            notify
                .const_npc_list
                .push(npc_info(id, row.level_id, point));
        }
    }

    for guest in tavern.week.guests.iter().filter(|guest| guest.unlocked) {
        let Some(row) = tables.week_levels.get(guest.id) else {
            continue;
        };
        if !is_busy(&row.cond_quest_list, quests) {
            let info = npc_info(guest.id, guest.level_id.0, guest.scene_point);
            notify.week_npc_list.push(info);
        }
    }

    let seated = invite.map_or_else(GCGTavernNpcInfo::default, |invite| {
        npc_info(invite.character_id, invite.level_id.0, invite.point_id)
    });
    notify.character_npc = Some(seated);

    notify
}

/// Official `startConstLevel`'s gate; the duel's custom params `[npc_id]` on success.
pub fn const_start_params(
    scene: &TavernScene,
    npc_id: u32,
    level_id: GameId,
    tables: &GcgTables,
    is_open: &dyn Fn(OpenStateId) -> bool,
    can_start: &dyn Fn(GameId) -> bool,
) -> Result<Vec<u32>, StartError> {
    if !is_open(SCENE_BUILDER_OPEN_STATE) {
        return Err(StartError::NotOpen(SCENE_BUILDER_OPEN_STATE));
    }
    let row = tables.scene_const_npcs.get(npc_id);
    let seated = scene.regulars.contains_key(&npc_id);
    if !seated || row.is_none_or(|row| GameId(row.level_id) != level_id) {
        return Err(StartError::RegularNotSeated(npc_id));
    }
    if !can_start(level_id) {
        return Err(StartError::ConstLocked(level_id));
    }

    Ok(vec![npc_id])
}

/// Official `onEnterScene` in the tavern: the owner's builder may reseat, the player hears it.
pub fn on_enter_tavern(
    world: &mut World,
    uid: Uid,
    owner: Entity,
    owner_uid: Uid,
    entry: TavernEntry,
) {
    let alone = entry.players <= 1;
    if alone && !entry.after_duel && can_refresh(world, owner, entry.owner_in_duel_dungeon) {
        refresh_scene(world, owner, owner_uid);
    }
    let notify = notify_of(world, owner);
    send(world, Recipient::Player(uid), notify);
}

/// Official `onOpenStateChange` with someone in the owner's tavern: reseat it and tell them.
pub fn reseat_and_broadcast(world: &mut World, owner: Entity, owner_uid: Uid) {
    refresh_scene(world, owner, owner_uid);
    broadcast(world, owner, owner_uid);
}

/// Official `broadNpcInfo`: the seam sends the owner's notify to everyone in the tavern scene.
pub(crate) fn broadcast(world: &mut World, owner: Entity, owner_uid: Uid) {
    let notify = notify_of(world, owner);
    request(
        world,
        BroadcastTavernNpcs {
            uid: owner_uid,
            notify,
        },
    );
}

/// Both official `onQuestStateChangeEvent`s, the scene's and the week's, on any state change.
pub(crate) fn on_quest_state(world: &mut World, event: &QuestStateChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(tavern) = world.get::<GcgTavern>(player) else {
        return;
    };
    let tables = data.gcg();
    let quest = event.quest_id;

    let regulars = tavern.scene.regulars.keys();
    let mut regular_rows = regulars.filter_map(|id| tables.scene_const_npcs.get(*id));
    let regular = regular_rows.any(|row| row.cond_quest_list.contains(&quest));
    let mut guest_rows = tavern.week.guests.iter();
    let guest = guest_rows.any(|guest| {
        let row = tables.week_levels.get(guest.id);
        row.is_some_and(|row| row.cond_quest_list.contains(&quest))
    });

    if regular || guest {
        broadcast(world, player, event.uid);
    }
}

/// Official `checkCanRefreshScene` minus the game-time gate (079#gcg-tavern-refresh-interval).
fn can_refresh(world: &World, owner: Entity, in_duel_dungeon: bool) -> bool {
    let now = world.resource::<WallClock>().now();
    let owner = world.entity(owner);
    let last = owner.get::<GcgTavernRefreshed>();
    let waited = last.is_none_or(|last| now.saturating_since(last.0) >= REFRESH_GAP);
    let in_duel = owner.contains::<GcgActiveDuel>() || owner.contains::<GcgDuelLink>();

    waited && !owner.contains::<GcgTavernInvite>() && !in_duel_dungeon && !in_duel
}

fn refresh_scene(world: &mut World, owner: Entity, owner_uid: Uid) {
    if !is_open(world, owner, SCENE_BUILDER_OPEN_STATE) {
        return;
    }
    let data = world.resource::<GameData>().0.clone();
    let count = data.item().const_values.u32(REGULAR_COUNT).unwrap_or(0);
    let mut tavern = world.get::<GcgTavern>(owner).cloned().unwrap_or_default();

    let suite = world.resource_scope(|world, mut rng: Mut<WorldRng>| {
        let reader: &World = world;
        let quests = |quest| api::state(reader, owner, quest);
        let inputs = SceneInputs {
            tables: data.gcg(),
            regular_count: usize::try_from(count).unwrap_or(usize::MAX),
            quests: &quests,
        };
        refresh(&mut tavern, &inputs, &mut rng)
    });
    let Some(suite) = suite else {
        return debug!("{owner_uid}'s tavern found no other seating, kept");
    };

    let now = world.resource::<WallClock>().now();
    world
        .entity_mut(owner)
        .insert((tavern, GcgTavernRefreshed(now)));
    request(
        world,
        RefreshTavernCats {
            uid: owner_uid,
            suite,
        },
    );
}

/// Empty before open state 3309, as official.
fn notify_of(world: &World, owner: Entity) -> GCGTavernNpcInfoNotify {
    if !is_open(world, owner, SCENE_BUILDER_OPEN_STATE) {
        return GCGTavernNpcInfoNotify::default();
    }
    let data = world.resource::<GameData>().0.clone();
    let tavern = world.get::<GcgTavern>(owner).cloned().unwrap_or_default();
    let invite = world.get::<GcgTavernInvite>(owner);
    let quests = |quest| api::state(world, owner, quest);

    npc_notify(&tavern, invite, data.gcg(), &quests)
}

fn points_of(row: &GcgSceneDistributionRow) -> Vec<u32> {
    let basic = row.basic_scene_point_list.iter();
    basic.chain(&row.extra_scene_point_list).copied().collect()
}

fn place_guest(week: &mut WeekState, id: u32, point: u32) {
    if let Some(guest) = week.guests.iter_mut().find(|guest| guest.id == id) {
        guest.scene_point = point;
    }
}

fn stands(tables: &GcgTables, seat: Seat) -> bool {
    let Seat::Guest(id) = seat else {
        return false;
    };
    let row = tables.week_levels.get(id);
    row.is_some_and(|row| row.is_use_stand_scene_point)
}

fn is_stand_point(tables: &GcgTables, point: u32) -> bool {
    let row = tables.scene_points.get(point);
    row.is_some_and(|row| row.motion_type == GcgPointMotionType::Stand)
}

fn npc_info(id: u32, level_id: u32, scene_point_id: u32) -> GCGTavernNpcInfo {
    GCGTavernNpcInfo {
        id,
        level_id,
        scene_point_id,
        ..GCGTavernNpcInfo::default()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_resources::{
        GcgPointMotionType, GcgSceneConstNpcRow, GcgSceneDistributionRow, GcgScenePointRow,
        GcgWeekLevelRow, Table,
    };
    use open_shen_types::Retcode;

    use super::*;
    use crate::model::WeekGuest;
    use crate::testing::{self, Harness, UID};

    const STANDING: u32 = 501;
    const SITTING: u32 = 502;
    const QUEST: QuestId = QuestId(7);

    fn sit(id: u32) -> GcgScenePointRow {
        GcgScenePointRow {
            id,
            motion_type: GcgPointMotionType::Sit,
        }
    }

    fn stand(id: u32) -> GcgScenePointRow {
        GcgScenePointRow {
            id,
            motion_type: GcgPointMotionType::Stand,
        }
    }

    fn regular(id: u32) -> GcgSceneConstNpcRow {
        GcgSceneConstNpcRow {
            id,
            npc_id: 1700 + id,
            level_id: 40000 + id,
            ..GcgSceneConstNpcRow::default()
        }
    }

    fn seating(id: u32, basic: &[u32], extra: &[u32]) -> GcgSceneDistributionRow {
        GcgSceneDistributionRow {
            id,
            basic_scene_point_list: basic.to_vec(),
            extra_scene_point_list: extra.to_vec(),
            cat_suite_index: id + 10,
            invite_scene_point: 0,
        }
    }

    /// Seatings 1 and 2, points 101, 102, 201 sitting and 111 standing, regulars 1 to 3.
    fn tables() -> GcgTables {
        let guest = |id, stands| GcgWeekLevelRow {
            id,
            is_use_stand_scene_point: stands,
            ..GcgWeekLevelRow::default()
        };
        let points = vec![sit(101), sit(102), stand(111), sit(201)];
        let seatings = vec![
            seating(1, &[101, 102], &[111]),
            seating(2, &[201, 102], &[111, 101]),
        ];
        let regulars = (1..=3).map(regular).collect();

        GcgTables {
            scene_points: Table::from_rows("points", points).unwrap(),
            scene_distributions: Table::from_rows("seatings", seatings).unwrap(),
            scene_const_npcs: Table::from_rows("regulars", regulars).unwrap(),
            week_levels: Table::from_rows(
                "guests",
                vec![guest(STANDING, true), guest(SITTING, false)],
            )
            .unwrap(),
            ..GcgTables::default()
        }
    }

    fn no_quests(_: QuestId) -> QuestState {
        QuestState::Finished
    }

    fn running(quest: QuestId) -> QuestState {
        if quest == QUEST {
            QuestState::Unfinished
        } else {
            QuestState::Unstarted
        }
    }

    fn inputs<'a>(
        tables: &'a GcgTables,
        quests: &'a dyn Fn(QuestId) -> QuestState,
        regular_count: usize,
    ) -> SceneInputs<'a> {
        SceneInputs {
            tables,
            regular_count,
            quests,
        }
    }

    fn unlocked(id: u32, level: u32) -> WeekGuest {
        WeekGuest {
            level_id: GameId(level),
            unlocked: true,
            ..WeekGuest::new(id)
        }
    }

    fn guest_point(tavern: &GcgTavern, id: u32) -> u32 {
        let guest = tavern.week.guests.iter().find(|guest| guest.id == id);
        guest.unwrap().scene_point
    }

    #[test]
    fn a_new_seating_is_never_the_current_one() {
        let tables = tables();
        let mut rng = WorldRng::from_seed(1);

        for _ in 0..20 {
            assert_eq!(pick_distribution(&tables, 1, &mut rng), Some(2));
        }
        let only = GcgTables {
            scene_distributions: Table::from_rows("one", vec![seating(1, &[101], &[])]).unwrap(),
            ..tables
        };
        assert_eq!(pick_distribution(&only, 1, &mut rng), None);
    }

    #[test]
    fn seatings_are_weighed_by_their_own_id() {
        let tables = tables();
        let mut rng = WorldRng::from_seed(3);

        let mut picks = [0u32; 3];
        for _ in 0..3000 {
            let id = pick_distribution(&tables, 0, &mut rng).unwrap();
            picks[usize::try_from(id).unwrap()] += 1;
        }

        assert!((1800..2200).contains(&picks[2]), "{picks:?}");
        assert_eq!(picks[1] + picks[2], 3000);
    }

    #[test]
    fn regulars_past_their_pre_quest_are_drawn_the_ones_not_in_a_quest_first() {
        let busy = GcgSceneConstNpcRow {
            cond_quest_list: vec![QUEST],
            ..regular(2)
        };
        let waiting = GcgSceneConstNpcRow {
            pre_quest_id: QuestId(8),
            ..regular(3)
        };
        let tables = GcgTables {
            scene_const_npcs: Table::from_rows("regulars", vec![regular(1), busy, waiting])
                .unwrap(),
            ..tables()
        };
        let mut rng = WorldRng::from_seed(1);

        let one = pick_regulars(&inputs(&tables, &running, 1), &mut rng);
        let all = pick_regulars(&inputs(&tables, &running, 3), &mut rng);

        assert_eq!(one, BTreeSet::from([1]));
        assert_eq!(all, BTreeSet::from([1, 2]));
    }

    #[test]
    fn a_standing_guest_takes_a_stand_point_before_anyone_sits() {
        let tables = tables();
        let seats = BTreeSet::from([Seat::Regular(1), Seat::Guest(STANDING)]);
        let mut rng = WorldRng::from_seed(1);

        let placed = seat(vec![101, 111], seats, &tables, &mut rng);

        assert_eq!(placed[&Seat::Guest(STANDING)], 111);
        assert_eq!(placed[&Seat::Regular(1)], 101);
    }

    #[test]
    fn seats_past_the_last_point_stay_unseated() {
        let tables = tables();
        let seats = BTreeSet::from([Seat::Regular(1), Seat::Regular(2), Seat::Guest(SITTING)]);
        let mut rng = WorldRng::from_seed(1);

        let placed = seat(vec![101, 102], seats, &tables, &mut rng);

        assert_eq!(placed.len(), 2);
        let points: BTreeSet<u32> = placed.values().copied().collect();
        assert_eq!(points, BTreeSet::from([101, 102]));
    }

    #[test]
    fn a_refresh_reseats_the_regulars_and_the_unlocked_guests_and_names_the_cat_suite() {
        let tables = tables();
        let mut tavern = GcgTavern::default();
        tavern.scene.distribution_id = 1;
        tavern.scene.regulars.insert(3, 999);
        tavern.week.guests = vec![unlocked(STANDING, 5011), WeekGuest::new(SITTING)];
        tavern.week.guests[1].scene_point = 999;
        let mut rng = WorldRng::from_seed(1);

        let suite = refresh(&mut tavern, &inputs(&tables, &no_quests, 2), &mut rng);

        assert_eq!(suite, Some(12));
        assert_eq!(tavern.scene.distribution_id, 2);
        assert_eq!(guest_point(&tavern, STANDING), 111);
        assert_eq!(guest_point(&tavern, SITTING), 0);
        let points: BTreeSet<u32> = tavern.scene.regulars.values().copied().collect();
        assert_eq!(points, BTreeSet::from([201, 102]));
    }

    #[test]
    fn a_refresh_without_another_seating_keeps_the_scene() {
        let tables = GcgTables {
            scene_distributions: Table::from_rows("one", vec![seating(1, &[101], &[])]).unwrap(),
            ..tables()
        };
        let mut tavern = GcgTavern::default();
        tavern.scene.distribution_id = 1;
        tavern.scene.regulars.insert(3, 101);
        tavern.week.guests = vec![unlocked(SITTING, 5021)];
        tavern.week.guests[0].scene_point = 102;
        let before = tavern.clone();
        let mut rng = WorldRng::from_seed(1);

        let suite = refresh(&mut tavern, &inputs(&tables, &no_quests, 2), &mut rng);

        assert_eq!(suite, None);
        assert_eq!(tavern, before);
    }

    #[test]
    fn new_guests_take_the_points_nobody_holds() {
        let tables = tables();
        let scene = TavernScene {
            distribution_id: 2,
            regulars: BTreeMap::from([(1, 201), (2, 111)]),
        };
        let mut seated = unlocked(9, 1);
        seated.scene_point = 102;
        let mut week = WeekState {
            guests: vec![seated, unlocked(SITTING, 5021), WeekGuest::new(STANDING)],
            ..WeekState::default()
        };
        let mut rng = WorldRng::from_seed(1);

        seat_new_guests(&mut week, &scene, &tables, &mut rng);

        let points: Vec<u32> = week.guests.iter().map(|guest| guest.scene_point).collect();
        assert_eq!(points, [102, 101, 0]);
    }

    #[test]
    fn no_guest_is_seated_before_a_first_seating() {
        let tables = tables();
        let mut week = WeekState {
            guests: vec![unlocked(SITTING, 5021)],
            ..WeekState::default()
        };
        let mut rng = WorldRng::from_seed(1);

        seat_new_guests(&mut week, &TavernScene::default(), &tables, &mut rng);

        assert_eq!(week.guests[0].scene_point, 0);
    }

    #[test]
    fn the_notify_lists_seated_regulars_and_unlocked_guests_not_busy_in_a_quest() {
        let busy = GcgWeekLevelRow {
            id: 503,
            cond_quest_list: vec![QUEST],
            ..GcgWeekLevelRow::default()
        };
        let mut tables = tables();
        let mut guests: Vec<GcgWeekLevelRow> = tables.week_levels.iter().cloned().collect();
        guests.push(busy);
        tables.week_levels = Table::from_rows("guests", guests).unwrap();
        let mut tavern = GcgTavern::default();
        tavern.scene.regulars = BTreeMap::from([(1, 101), (9, 102)]);
        let mut seated = unlocked(STANDING, 5011);
        seated.scene_point = 111;
        tavern.week.guests = vec![seated, WeekGuest::new(SITTING), unlocked(503, 5031)];

        let notify = npc_notify(&tavern, None, &tables, &running);

        assert_eq!(notify.const_npc_list, [npc_info(1, 40001, 101)]);
        assert_eq!(notify.week_npc_list, [npc_info(STANDING, 5011, 111)]);
        assert_eq!(notify.character_npc, Some(GCGTavernNpcInfo::default()));
    }

    #[test]
    fn the_notify_names_the_invited_character_its_level_and_point() {
        let invite = GcgTavernInvite {
            character_id: 4,
            level_id: GameId(41),
            point_id: 104,
            ..GcgTavernInvite::default()
        };

        let notify = npc_notify(&GcgTavern::default(), Some(&invite), &tables(), &no_quests);

        assert_eq!(notify.character_npc, Some(npc_info(4, 41, 104)));
    }

    fn open(_: OpenStateId) -> bool {
        true
    }

    fn startable(_: GameId) -> bool {
        true
    }

    #[test]
    fn a_const_start_needs_its_regular_seated_on_that_level() {
        let tables = tables();
        let scene = TavernScene {
            distribution_id: 1,
            regulars: BTreeMap::from([(1, 101), (9, 102)]),
        };
        let start = |npc_id, level| {
            const_start_params(&scene, npc_id, GameId(level), &tables, &open, &startable)
        };
        let closed = |_| false;

        assert_eq!(start(1, 40001), Ok(vec![1]));
        assert_eq!(start(2, 40002), Err(StartError::RegularNotSeated(2)));
        assert_eq!(start(9, 40009), Err(StartError::RegularNotSeated(9)));
        assert_eq!(start(1, 40002), Err(StartError::RegularNotSeated(1)));
        let shut = const_start_params(&scene, 1, GameId(40001), &tables, &closed, &startable);
        assert_eq!(shut, Err(StartError::NotOpen(SCENE_BUILDER_OPEN_STATE)));
        assert_eq!(StartError::RegularNotSeated(1).retcode(), Retcode::FAIL);
    }

    #[test]
    fn a_const_level_that_cannot_start_answers_const_level_locked() {
        let tables = tables();
        let scene = TavernScene {
            distribution_id: 1,
            regulars: BTreeMap::from([(1, 101)]),
        };
        let locked = |_| false;

        let refused = const_start_params(&scene, 1, GameId(40001), &tables, &open, &locked);

        assert_eq!(refused, Err(StartError::ConstLocked(GameId(40001))));
        assert_eq!(
            StartError::ConstLocked(GameId(40001)).retcode(),
            Retcode::GCG_CONST_LEVEL_LOCKED
        );
    }

    const ALONE: TavernEntry = TavernEntry {
        players: 1,
        after_duel: false,
        owner_in_duel_dungeon: false,
    };

    fn enter(harness: &mut Harness, entry: TavernEntry) -> Vec<GCGTavernNpcInfoNotify> {
        let player = harness.player;
        on_enter_tavern(&mut harness.world, UID, player, UID, entry);
        harness.settle();
        harness.sent_of::<GCGTavernNpcInfoNotify>()
    }

    fn reseats(harness: &mut Harness) -> usize {
        harness.captured().cats.len()
    }

    fn tavern_harness() -> Harness {
        let mut harness = Harness::new();
        harness.open(SCENE_BUILDER_OPEN_STATE);
        harness
    }

    const COND: QuestId = QuestId(7_066_501);

    fn quests_change(harness: &mut Harness, tables: GcgTables, tavern: GcgTavern) -> usize {
        let mut pack = testing::test_pack();
        pack.set_gcg(tables);
        harness.world.insert_resource(GameData(Arc::new(pack)));
        harness.world.entity_mut(harness.player).insert(tavern);

        for quest_id in [QuestId(1), COND] {
            let state = QuestState::Unfinished;
            emit(
                &mut harness.world,
                QuestStateChanged {
                    uid: UID,
                    quest_id,
                    state,
                },
            );
            harness.settle();
        }

        harness.captured().npcs.len()
    }

    #[test]
    fn a_seated_regulars_cond_quest_changing_tells_the_tavern() {
        let mut harness = tavern_harness();
        let busy = GcgSceneConstNpcRow {
            id: 2,
            cond_quest_list: vec![COND],
            ..GcgSceneConstNpcRow::default()
        };
        let tables = GcgTables {
            scene_const_npcs: Table::from_rows("regulars", vec![busy]).unwrap(),
            ..testing::gcg_tables()
        };
        let mut tavern = GcgTavern::default();
        tavern.scene.regulars.insert(2, 101);

        assert_eq!(quests_change(&mut harness, tables, tavern), 1);
    }

    #[test]
    fn a_week_guests_cond_quest_changing_tells_the_tavern() {
        let mut harness = tavern_harness();
        let busy = GcgWeekLevelRow {
            id: 9,
            cond_quest_list: vec![COND],
            ..GcgWeekLevelRow::default()
        };
        let tables = GcgTables {
            week_levels: Table::from_rows("week", vec![busy]).unwrap(),
            ..testing::gcg_tables()
        };
        let mut tavern = GcgTavern::default();
        tavern.week.guests.push(WeekGuest::new(9));

        assert_eq!(quests_change(&mut harness, tables, tavern), 1);
    }

    #[test]
    fn entering_the_tavern_alone_reseats_it_and_tells_the_player() {
        let mut harness = tavern_harness();

        let sent = enter(&mut harness, ALONE);

        let tavern = harness.world.get::<GcgTavern>(harness.player).unwrap();
        assert_ne!(tavern.scene.distribution_id, 0);
        assert_eq!(tavern.scene.regulars.len(), testing::TAVERN_REGULARS);
        assert_eq!(reseats(&mut harness), 1);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].const_npc_list.len(), testing::TAVERN_REGULARS);
    }

    #[test]
    fn a_lone_entry_within_12_seconds_of_the_last_reseat_keeps_the_seats() {
        let mut harness = tavern_harness();
        enter(&mut harness, ALONE);
        let clock = |harness: &mut Harness, secs| {
            let at = testing::NOW.saturating_add(Duration::from_secs(secs));
            harness.world.resource_mut::<WallClock>().set(at);
        };

        clock(&mut harness, 11);
        let sent = enter(&mut harness, ALONE);
        assert_eq!((reseats(&mut harness), sent.len()), (1, 1));

        clock(&mut harness, 12);
        enter(&mut harness, ALONE);
        assert_eq!(reseats(&mut harness), 2);
    }

    #[test]
    fn a_crowded_tavern_a_return_from_a_duel_an_invite_or_a_duel_keeps_the_seats() {
        let crowded = TavernEntry {
            players: 2,
            ..ALONE
        };
        let after_duel = TavernEntry {
            after_duel: true,
            ..ALONE
        };
        let in_dungeon = TavernEntry {
            owner_in_duel_dungeon: true,
            ..ALONE
        };
        let mut harness = tavern_harness();

        for entry in [crowded, after_duel, in_dungeon] {
            assert_eq!(enter(&mut harness, entry).len(), 1);
        }
        let invite = GcgTavernInvite {
            character_id: 1,
            level_id: GameId(1),
            point_id: 0,
            ..GcgTavernInvite::default()
        };
        harness.world.entity_mut(harness.player).insert(invite);
        enter(&mut harness, ALONE);
        harness
            .world
            .entity_mut(harness.player)
            .remove::<GcgTavernInvite>();
        let duel = GcgActiveDuel {
            duel_id: 1,
            verify_code: 1,
            business: crate::model::BusinessType::WorldChallenge,
            game_id: GameId(1),
            custom_params: Vec::new(),
        };
        harness.world.entity_mut(harness.player).insert(duel);
        enter(&mut harness, ALONE);

        assert_eq!(reseats(&mut harness), 0);
    }

    #[test]
    fn before_3309_an_entry_reseats_nothing_and_lists_nobody() {
        let mut harness = Harness::new();

        let sent = enter(&mut harness, ALONE);

        assert_eq!(reseats(&mut harness), 0);
        assert_eq!(sent, [GCGTavernNpcInfoNotify::default()]);
    }
}
