//! Ley line blossoms: each city's camps of the day and their rounds.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::daily::DailyRules;
use open_shen_player_core::basic::is_open;
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::scene_progress::is_area_unlocked;
use open_shen_proto::game::{
    ActionReasonType, BlossomBriefInfo, BlossomBriefInfoNotify, BlossomScheduleInfo,
    GetBlossomBriefInfoListReq, GetBlossomBriefInfoListRsp, OpenBlossomCircleCampGuideNotify,
    Vector, WorldOwnerBlossomBriefInfoNotify,
};
use open_shen_resources::{
    BlossomCampRow, BlossomDrop, BlossomRefreshCond, BlossomRefreshCondType, BlossomRefreshRow,
    BlossomRefreshType, BlossomRewardType, ExplorationTables, ResourcePack, WorldAreaType,
};
use open_shen_types::{DropId, GroupId, QuestId, Retcode, SceneId, Uid, Vec3};
use tracing::debug;

use crate::city::city_of_area;
use crate::events::groups::GroupRequest;
use crate::events::{BlossomProgressFinished, GrantBlossomBagReward};
use crate::{CityId, conds, daily, send_to, watchers};

/// The schedule states the scripts set.
///
/// The server itself only writes 0.
pub const STATE_IN_PROGRESS: u32 = 2;
pub const STATE_REWARD: u32 = 3;

/// How often the check runs, rolling camps over at the refresh time.
const CHECK_PERIOD: Duration = Duration::from_secs(60);

/// The owner's camps.
///
/// A guest's stay dormant in the host's world.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Blossoms {
    /// By `BlossomRefresh` id.
    pub refreshes: BTreeMap<u32, RefreshRecord>,
    /// Section to the unix second a camp last went there.
    pub recent_sections: BTreeMap<u32, u32>,
    /// A city's first section of the day and the unix second it was drawn.
    pub initial_sections: BTreeMap<u32, (u32, u32)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RefreshRecord {
    pub camps: BTreeMap<u32, Camp>,
    pub last_refresh_time: u32,
    /// Every camp this refresh held, moves included.
    pub used_camps: BTreeSet<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Camp {
    pub refresh_id: u32,
    pub round: u32,
    pub state: u32,
    pub progress: u32,
    pub guide_opened: bool,
    /// Rounds a move already happened at.
    pub moved_rounds: BTreeSet<u32>,
    /// The world level its drop and monster level are read at.
    pub world_level: u32,
    /// Runtime only: camps it left with a delayed unload.
    pub delay_unload: BTreeSet<u32>,
}

/// The world's answers.
///
/// Until the seam installs them no camp has a place and every group fits.
#[derive(Resource, Clone, Copy)]
pub struct BlossomReads {
    /// The scene a group is in and the group's `pos` in that scene's script.
    pub group_place: fn(&World, GroupId) -> Option<(SceneId, Vec3)>,
    /// Whether the owner's scenes can register the groups.
    pub can_register: fn(&World, Uid, &[GroupId]) -> bool,
    /// A base monster level as shown at a world level, with its cap.
    pub show_level: fn(&World, u32, u32) -> u32,
    /// Whether the scene tag is valid in the player's own scene of that tag's row.
    pub scene_tag: fn(&World, Entity, u32) -> bool,
    /// Whether the activity is opening and the cond met.
    pub activity_cond: fn(&World, Entity, u32, u32) -> bool,
}

impl Default for BlossomReads {
    fn default() -> Self {
        Self {
            group_place: |_, _| None,
            can_register: |_, _, _| true,
            show_level: |_, base, _| base,
            scene_tag: |_, _, _| false,
            activity_cond: |_, _, _, _| false,
        }
    }
}

/// What a `TO_BAG` camp pays each player near its group at a finish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BagReward {
    pub drop_id: DropId,
    pub reason: ActionReasonType,
}

/// Runtime only: the 60 s check is scheduled.
#[derive(Component)]
struct Checking;

fn data(world: &World) -> Arc<ResourcePack> {
    world.resource::<GameData>().0.clone()
}

fn reads(world: &World) -> BlossomReads {
    world
        .get_resource::<BlossomReads>()
        .copied()
        .unwrap_or_default()
}

fn rules(world: &World) -> DailyRules {
    world
        .get_resource::<DailyRules>()
        .copied()
        .unwrap_or_default()
}

fn now_secs(world: &World) -> u32 {
    let millis = world.resource::<WallClock>().now().0;
    u32::try_from(millis / 1000).unwrap_or(u32::MAX)
}

fn player_level(world: &World, player: Entity) -> u32 {
    world.get::<PlayerLevel>(player).map_or(1, |level| level.0)
}

fn world_level(world: &World, player: Entity) -> u32 {
    world.get::<WorldLevel>(player).map_or(0, |level| level.0)
}

fn uid_of(world: &World, player: Entity) -> Option<Uid> {
    world.get::<PlayerUid>(player).map(|uid| uid.0)
}

fn own_world(world: &World, player: Entity) -> bool {
    uid_of(world, player) == Some(world.resource::<WorldOwner>().uid)
}

fn records(world: &World, player: Entity) -> Blossoms {
    world.get::<Blossoms>(player).cloned().unwrap_or_default()
}

fn update(world: &mut World, player: Entity, change: impl FnOnce(&mut Blossoms)) {
    let mut entity = world.entity_mut(player);
    change(&mut entity.entry::<Blossoms>().or_default().into_mut());
}

/// A city with no row, or a 0 open level, stays closed.
fn city_open(tables: &ExplorationTables, city: u32, level: u32) -> bool {
    tables
        .blossom_opens
        .get(city)
        .is_some_and(|row| row.open_level != 0 && level >= row.open_level)
}

/// The drop for the world level, or the last entry past the end.
fn drop_at(row: &BlossomRefreshRow, world_level: u32) -> Option<&BlossomDrop> {
    row.drop_vec
        .get(world_level as usize)
        .or(row.drop_vec.last())
}

/// The revise level grade at the world level, or the last grade past the end.
pub fn revise_level(tables: &ExplorationTables, id: u32, world_level: u32) -> u32 {
    tables.revise_level_grows.get(id).map_or(0, |row| {
        let grade = row.grade.get(world_level as usize).or(row.grade.last());
        grade.copied().unwrap_or(0)
    })
}

fn all_groups(row: &BlossomCampRow) -> Vec<GroupId> {
    let groups = row.new_group_vec.iter().chain(&row.decorate_group_vec);
    groups.copied().collect()
}

/// The camp whose new groups hold the group, not counting decoration groups.
fn camp_of_group(tables: &ExplorationTables, group: GroupId) -> Option<u32> {
    let mut camps = tables.blossom_camps.iter();
    camps
        .find(|row| row.new_group_vec.contains(&group))
        .map(|row| row.id)
}

fn find_camp(blossoms: &Blossoms, camp_id: u32) -> Option<&Camp> {
    let mut refreshes = blossoms.refreshes.values();
    refreshes.find_map(|refresh| refresh.camps.get(&camp_id))
}

fn camp_mut(blossoms: &mut Blossoms, camp_id: u32) -> Option<&mut Camp> {
    let mut refreshes = blossoms.refreshes.values_mut();
    refreshes.find_map(|refresh| refresh.camps.get_mut(&camp_id))
}

fn in_use(blossoms: &Blossoms, camp_id: u32) -> bool {
    find_camp(blossoms, camp_id).is_some()
}

/// The live camp whose group this is, with its id.
fn camp_by_group(world: &World, owner: Entity, group: GroupId) -> Option<(u32, Camp)> {
    let camp_id = camp_of_group(data(world).exploration(), group)?;
    let camp = find_camp(world.get::<Blossoms>(owner)?, camp_id)?.clone();

    Some((camp_id, camp))
}

/// Whether a refresh cond holds.
///
/// 7.2's other conds never hold here.
fn cond_met(world: &World, player: Entity, cond: &BlossomRefreshCond) -> bool {
    if cond.kind == BlossomRefreshCondType::ActivityCond {
        return activity_conds_met(world, player, &cond.param);
    }

    let [param] = cond.param[..] else {
        return false;
    };

    match cond.kind {
        BlossomRefreshCondType::PlayerLevelEqualGreater => player_level(world, player) >= param,
        BlossomRefreshCondType::PlayerLevelLessThan => player_level(world, player) < param,
        BlossomRefreshCondType::OpenState => is_open(world, player, OpenStateId(param)),
        BlossomRefreshCondType::QuestFinish => conds::quest_finished(world, player, QuestId(param)),
        BlossomRefreshCondType::SceneTagAdded => (reads(world).scene_tag)(world, player, param),
        BlossomRefreshCondType::UnlockAnyAreaInCity => any_city_area_unlocked(world, player, param),
        _ => false,
    }
}

/// 7.2's city cond, read from its name: a level 1 area of the city unlocked in its scene.
fn any_city_area_unlocked(world: &World, player: Entity, city_id: u32) -> bool {
    let data = data(world);
    let scene = data.scene();
    let Some(city) = scene.cities.iter().find(|city| city.city_id == city_id) else {
        return false;
    };

    scene
        .world_areas
        .iter()
        .filter(|row| row.area_type == WorldAreaType::Level1)
        .filter(|row| city.area_id_vec.contains(&row.area_id1))
        .any(|row| is_area_unlocked(world, player, row.scene_id, row.area_id1))
}

/// Whether every `(activity, cond)` pair holds.
///
/// An odd param count never does.
fn activity_conds_met(world: &World, player: Entity, params: &[u32]) -> bool {
    let read = reads(world).activity_cond;
    let (pairs, rest) = params.as_chunks::<2>();
    if !rest.is_empty() {
        return false;
    }

    pairs
        .iter()
        .all(|[activity, cond]| read(world, player, *activity, *cond))
}

/// Whether some refresh row's activity cond names the cond.
fn is_refresh_activity_cond(tables: &ExplorationTables, cond_id: u32) -> bool {
    let conds = tables
        .blossom_refreshes
        .iter()
        .flat_map(|row| &row.refresh_cond_vec)
        .filter(|cond| cond.kind == BlossomRefreshCondType::ActivityCond);
    let mut named = conds.flat_map(|cond| cond.param.as_chunks::<2>().0.iter().map(|pair| pair[1]));

    named.any(|id| id == cond_id)
}

/// Like `is_refresh_activity_cond`, for 7.2's city cond: some row's cond names the area's city.
fn is_refresh_area(data: &ResourcePack, area_id: u32) -> bool {
    let Some(CityId(city)) = city_of_area(data, area_id) else {
        return false;
    };

    data.exploration()
        .blossom_refreshes
        .iter()
        .flat_map(|row| &row.refresh_cond_vec)
        .any(|cond| {
            cond.kind == BlossomRefreshCondType::UnlockAnyAreaInCity && cond.param == [city]
        })
}

/// Whether the refresh is due: its city open, its conds met and a count to place.
fn refresh_due(world: &World, player: Entity, row: &BlossomRefreshRow) -> bool {
    let tables = data(world);
    city_open(
        tables.exploration(),
        row.city_id,
        player_level(world, player),
    ) && row
        .refresh_cond_vec
        .iter()
        .all(|cond| cond_met(world, player, cond))
        && row.refresh_count != 0
}

fn section_day(at: u32, rules: DailyRules) -> i64 {
    daily::day_of(at, u32::from(rules.reset_hour) * 3600, rules)
}

pub(crate) fn on_login(world: &mut World, player: Entity) {
    if !own_world(world, player) {
        return;
    }

    prune_sections(world, player);
    try_refresh(world, player, false);
    start_all(world, player);

    if world.get::<Checking>(player).is_none() {
        let check = TimerSpec {
            clock: Clock::Wall,
            delay: CHECK_PERIOD,
            repeat: Repeat::Every(CHECK_PERIOD),
            owner: player,
            callback: on_check,
            payload: 0,
        };

        if schedule(world, check).is_ok() {
            world.entity_mut(player).insert(Checking);
        }
    }
}

fn on_check(world: &mut World, fired: Fired) {
    if world.get_entity(fired.owner).is_ok() {
        try_refresh(world, fired.owner, true);
    }
}

/// Camps follow level ups, area unlocks, world level changes and the daily refresh.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let player = event.player;
    if !own_world(world, player) {
        return;
    }

    match event.kind {
        PlayerEventKind::LevelUp { .. } => try_refresh(world, player, true),
        PlayerEventKind::AreaUnlocked { area_id, .. } if is_refresh_area(&data(world), area_id) => {
            try_refresh(world, player, true)
        }
        PlayerEventKind::WorldLevelChanged { new, .. } => world_level_changed(world, player, new),
        PlayerEventKind::DailyRefresh { .. } => prune_sections(world, player),
        _ => {}
    }
}

/// Reruns the refresh when a cond some refresh names is met or expires.
pub fn on_activity_cond_changed(world: &mut World, player: Entity, cond_id: u32) {
    let refreshes = is_refresh_activity_cond(data(world).exploration(), cond_id);
    if refreshes && own_world(world, player) {
        try_refresh(world, player, true);
    }
}

/// A camp waiting on a scene tag cond may place now.
pub fn on_scene_tag_changed(world: &mut World, owner: Entity) {
    if own_world(world, owner) {
        try_refresh(world, owner, true);
    }
}

/// Camps not yet started read their drops at the new level.
///
/// Their live groups keep theirs.
fn world_level_changed(world: &mut World, player: Entity, new: u32) {
    let mut changed = false;
    update(world, player, |blossoms| {
        let camps = blossoms
            .refreshes
            .values_mut()
            .flat_map(|refresh| refresh.camps.values_mut());
        for camp in camps.filter(|camp| camp.state <= 1) {
            camp.world_level = new;
            changed = true;
        }
    });

    if changed {
        broadcast(world, player);
    }
}

/// Drops sections of past days.
///
/// One from a later day (a rewound clock) stays.
fn prune_sections(world: &mut World, player: Entity) {
    let (now, rules) = (now_secs(world), rules(world));
    let today = section_day(now, rules);
    update(world, player, |blossoms| {
        let recent = &mut blossoms.recent_sections;
        recent.retain(|_, at| section_day(*at, rules) >= today - 1);
        let initial = &mut blossoms.initial_sections;
        initial.retain(|_, (_, at)| section_day(*at, rules) >= today);
    });
}

/// Drops what lapsed, then places every refresh now due that has none.
fn try_refresh(world: &mut World, player: Entity, notify: bool) {
    let repaired = repair(world, player);
    let data = data(world);
    let held = records(world, player);
    let by_city = due_by_city(world, player, data.exploration(), &held);
    if by_city.is_empty() {
        if notify && repaired {
            broadcast(world, player);
        }
        return;
    }

    let Some(picked) = pick_for_cities(world, player, by_city) else {
        return;
    };

    for (&refresh_id, camps) in &picked {
        place(world, player, refresh_id, camps);
    }

    if notify && (repaired || !picked.is_empty()) {
        broadcast(world, player);
    }

    for &refresh_id in picked.keys() {
        start_refresh(world, player, refresh_id);
    }
}

/// The ids of the refreshes now due that hold no camps yet, by city.
fn due_by_city(
    world: &World,
    player: Entity,
    tables: &ExplorationTables,
    held: &Blossoms,
) -> BTreeMap<u32, Vec<u32>> {
    let mut by_city: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for row in tables.blossom_refreshes.iter() {
        if !held.refreshes.contains_key(&row.id) && refresh_due(world, player, row) {
            by_city.entry(row.city_id).or_default().push(row.id);
        }
    }

    by_city
}

/// The camps drawn for each refresh, or `None` once a city has no sections to place camps in.
fn pick_for_cities(
    world: &mut World,
    player: Entity,
    by_city: BTreeMap<u32, Vec<u32>>,
) -> Option<BTreeMap<u32, Vec<u32>>> {
    let mut picked = BTreeMap::new();
    for (city, mut ids) in by_city {
        ids.sort_unstable();
        let Some(camps) = pick_camps(world, player, city, &ids) else {
            debug!("city {city}: no blossom sections to place camps in");
            return None;
        };

        for (refresh_id, camps) in camps {
            if camps.is_empty() {
                debug!("blossom refresh {refresh_id} found no free camp");
                continue;
            }
            picked.insert(refresh_id, camps);
        }
    }

    Some(picked)
}

/// Drops each refresh past its refresh time or no longer due, and says whether any went.
fn repair(world: &mut World, player: Entity) -> bool {
    let (now, rules) = (now_secs(world), rules(world));
    let data = data(world);
    let tables = data.exploration();
    let held = records(world, player);
    let lapsed: Vec<u32> = held
        .refreshes
        .iter()
        .filter(|(id, record)| {
            // A refresh whose row is gone is kept.
            let Some(row) = tables.blossom_refreshes.get(**id) else {
                return false;
            };
            let placed = record.last_refresh_time;
            !refresh_due(world, player, row)
                || past_refresh_time(row.refresh_time, placed, now, rules)
        })
        .map(|(id, _)| *id)
        .collect();

    for &refresh_id in &lapsed {
        clear_refresh(world, player, refresh_id);
        update(world, player, |blossoms| {
            blossoms.refreshes.remove(&refresh_id);
        });
    }

    !lapsed.is_empty()
}

/// A refresh placed at `placed` has crossed its row's time of day by `now`.
fn past_refresh_time(refresh_time: u32, placed: u32, now: u32, rules: DailyRules) -> bool {
    let day = |at| daily::day_of(at, refresh_time, rules);
    day(now) > day(placed)
}

/// Unregisters at once the decorations of camps it left, then each camp's groups.
fn clear_refresh(world: &mut World, player: Entity, refresh_id: u32) {
    let data = data(world);
    let tables = data.exploration();
    let held = records(world, player);
    let (Some(uid), Some(record)) = (uid_of(world, player), held.refreshes.get(&refresh_id)) else {
        return;
    };

    let left = record.used_camps.iter().filter(|id| !in_use(&held, **id));
    let mut groups: Vec<GroupId> = left
        .filter_map(|id| tables.blossom_camps.get(*id))
        .flat_map(|row| row.decorate_group_vec.iter().copied())
        .collect();
    for (camp_id, camp) in &record.camps {
        let camps = std::iter::once(camp_id).chain(&camp.delay_unload);
        let rows = camps.filter_map(|id| tables.blossom_camps.get(*id));
        groups.extend(rows.flat_map(all_groups));
    }

    if !groups.is_empty() {
        let force = true;
        request(world, GroupRequest::Unregister { uid, groups, force });
    }
}

/// Walks the day's sections, drawing free initial camps for each refresh.
fn pick_camps(
    world: &mut World,
    player: Entity,
    city: u32,
    ids: &[u32],
) -> Option<BTreeMap<u32, Vec<u32>>> {
    let sections = candidate_sections(world, player, city)?;
    let data = data(world);
    let tables = data.exploration();
    let rows: Vec<&BlossomRefreshRow> = ids
        .iter()
        .map(|id| tables.blossom_refreshes.get(*id))
        .collect::<Option<_>>()?;
    let (level, held) = (player_level(world, player), records(world, player));
    let uid = uid_of(world, player)?;
    let can_register = reads(world).can_register;

    let mut picked: BTreeMap<u32, Vec<u32>> = ids.iter().map(|id| (*id, Vec::new())).collect();
    for section in sections {
        let camps = initial_camps(world, tables, section);

        for camp_id in camps {
            let camp = tables.blossom_camps.get(camp_id)?;
            if in_use(&held, camp_id)
                || level < camp.limit_level
                || !can_register(world, uid, &all_groups(camp))
            {
                continue;
            }

            let open = rows.iter().find(|row| {
                let wanted = row.refresh_count as usize;
                picked[&row.id].len() != wanted && types_match(camp, row)
            });
            if let Some(row) = open {
                picked.entry(row.id).or_default().push(camp_id);
            }

            let full =
                |row: &&BlossomRefreshRow| picked[&row.id].len() >= row.refresh_count as usize;
            if rows.iter().all(full) {
                return Some(picked);
            }
        }
    }

    debug!("city {city}: not every blossom refresh found all its camps");

    Some(picked)
}

/// The section's initial camps in a random order.
fn initial_camps(world: &mut World, tables: &ExplorationTables, section: u32) -> Vec<u32> {
    let mut camps: Vec<u32> = tables
        .blossom_camps
        .iter()
        .filter(|row| row.section_id == section && row.is_initial_refresh)
        .map(|row| row.id)
        .collect();
    shuffle(world, &mut camps);

    camps
}

/// Whether the camp's refresh types include the row's.
fn types_match(camp: &BlossomCampRow, row: &BlossomRefreshRow) -> bool {
    row.refresh_type
        .code()
        .is_some_and(|code| camp.refresh_type_vec.contains(&code))
}

fn shuffle(world: &mut World, items: &mut [u32]) {
    let mut rng = world.resource_mut::<WorldRng>();
    for last in (1..items.len()).rev() {
        let other = rng.below(last as u32 + 1) as usize;
        items.swap(last, other);
    }
}

/// The city's sections from the day's first one on, wrapping round.
fn candidate_sections(world: &mut World, player: Entity, city: u32) -> Option<Vec<u32>> {
    let data = data(world);
    let sections = city_sections(data.exploration(), city);
    let first = initial_section(world, player, city, &sections)?;
    let at = sections.iter().position(|section| *section == first)?;

    Some([&sections[at..], &sections[..at]].concat())
}

/// The day's first section of the city: the stored one, else a fresh draw that is stored.
fn initial_section(world: &mut World, player: Entity, city: u32, sections: &[u32]) -> Option<u32> {
    let (now, rules) = (now_secs(world), rules(world));
    let held = records(world, player);
    let today = section_day(now, rules);
    let stored = held.initial_sections.get(&city);

    if let Some(&(section, _)) = stored.filter(|(_, at)| section_day(*at, rules) == today) {
        return Some(section);
    }

    let pool = eligible_sections(sections, &held.recent_sections, now, rules);
    if pool.is_empty() {
        return None;
    }

    let at = world.resource_mut::<WorldRng>().below(pool.len() as u32);
    let section = pool[at as usize];
    update(world, player, |blossoms| {
        blossoms.initial_sections.insert(city, (section, now));
    });

    Some(section)
}

/// The sections of a city's camps, in `BlossomSectionOrder` order.
fn city_sections(tables: &ExplorationTables, city: u32) -> Vec<u32> {
    let sections: BTreeSet<u32> = tables
        .blossom_camps
        .iter()
        .filter(|row| row.city_id == city)
        .map(|row| row.section_id)
        .collect();
    let order = |section: &u32| {
        let mut rows = tables.blossom_section_orders.iter();
        let row = rows.find(|row| row.section_id == *section);
        row.map_or(u32::MAX, |row| row.order)
    };

    let mut sections: Vec<u32> = sections.into_iter().collect();
    sections.sort_by_key(order);

    sections
}

/// Sections not used yesterday, else every section.
fn eligible_sections(
    sections: &[u32],
    recent: &BTreeMap<u32, u32>,
    now: u32,
    rules: DailyRules,
) -> Vec<u32> {
    let today = section_day(now, rules);
    let fresh: Vec<u32> = sections
        .iter()
        .copied()
        .filter(|section| {
            recent
                .get(section)
                .is_none_or(|at| section_day(*at, rules) == today)
        })
        .collect();

    if fresh.is_empty() {
        sections.to_vec()
    } else {
        fresh
    }
}

/// Records the refresh with its camps and notes their sections as used now.
fn place(world: &mut World, player: Entity, refresh_id: u32, camps: &[u32]) {
    let now = now_secs(world);
    let world_level = world_level(world, player);
    let data = data(world);
    let tables = data.exploration();

    update(world, player, |blossoms| {
        let mut record = RefreshRecord { last_refresh_time: now, ..RefreshRecord::default() };
        for &camp_id in camps {
            let Some(row) = tables.blossom_camps.get(camp_id) else {
                return;
            };
            let camp = Camp { refresh_id, world_level, ..Camp::default() };
            record.camps.insert(camp_id, camp);
            record.used_camps.insert(camp_id);
            blossoms.recent_sections.insert(row.section_id, now);
        }
        blossoms.refreshes.insert(refresh_id, record);
    });
}

/// Registers the groups of every held refresh.
fn start_all(world: &mut World, player: Entity) {
    let ids: Vec<u32> = records(world, player).refreshes.into_keys().collect();
    for refresh_id in ids {
        start_refresh(world, player, refresh_id);
    }
}

fn start_refresh(world: &mut World, player: Entity, refresh_id: u32) {
    let held = records(world, player);
    let Some(record) = held.refreshes.get(&refresh_id) else {
        return;
    };

    for (&camp_id, camp) in &record.camps {
        start_camp(world, player, camp_id, camp);
    }
}

/// Registers the camp's groups at its refresh's revise level.
fn start_camp(world: &mut World, player: Entity, camp_id: u32, camp: &Camp) {
    let data = data(world);
    let tables = data.exploration();
    let (Some(uid), Some(row), Some(refresh)) = (
        uid_of(world, player),
        tables.blossom_camps.get(camp_id),
        tables.blossom_refreshes.get(camp.refresh_id),
    ) else {
        return;
    };

    let groups = all_groups(row);
    if groups.is_empty() {
        return;
    }

    let revise_level = revise_level(tables, refresh.revise_level, camp.world_level);
    let register = GroupRequest::Register { uid, groups, revise_level };
    request(world, register);
}

/// The camp's brief info, or `None` for a camp with no group place, row or chest row.
fn brief_info(world: &World, camp_id: u32, camp: &Camp) -> Option<BlossomBriefInfo> {
    let data = data(world);
    let tables = data.exploration();
    let group = *tables.blossom_camps.get(camp_id)?.new_group_vec.first()?;
    let (scene_id, pos) = (reads(world).group_place)(world, group)?;
    let refresh = tables.blossom_refreshes.get(camp.refresh_id)?;
    let resin = match refresh.blossom_chest_id {
        0 => 0,
        chest => tables.blossom_chests.get(chest)?.resin,
    };
    let reward = drop_at(refresh, camp.world_level);
    let base = revise_level(tables, refresh.revise_level, camp.world_level) + 1;

    Some(BlossomBriefInfo {
        pos: Some(Vector { x: pos.x, y: pos.y, z: pos.z, ..Vector::default() }),
        city_id: refresh.city_id,
        reward_id: reward.map_or(0, |reward| reward.preview_reward.0),
        monster_level: (reads(world).show_level)(world, base, camp.world_level),
        state: camp.state,
        refresh_id: camp.refresh_id,
        circle_camp_id: camp_id,
        scene_id: scene_id.0,
        is_guide_opened: camp.guide_opened,
        resin,
        ..BlossomBriefInfo::default()
    })
}

/// The brief info of every camp, leaving out an entry that fails.
fn brief_list(world: &World, player: Entity) -> Vec<BlossomBriefInfo> {
    let held = records(world, player);
    let camps = held.refreshes.values().flat_map(|refresh| &refresh.camps);

    camps
        .filter_map(|(&camp_id, camp)| brief_info(world, camp_id, camp))
        .collect()
}

/// Sends the owner's camps.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let notify = BlossomBriefInfoNotify {
        brief_info_list: brief_list(world, player),
        ..BlossomBriefInfoNotify::default()
    };
    send_to(world, player, notify);
}

/// The owner's camps, for whoever enters the world.
pub fn world_notify(world: &World, owner: Entity) -> WorldOwnerBlossomBriefInfoNotify {
    WorldOwnerBlossomBriefInfoNotify {
        brief_info_list: brief_list(world, owner),
        ..WorldOwnerBlossomBriefInfoNotify::default()
    }
}

/// Sends the owner's camps to the owner, then to every player in the world.
fn broadcast(world: &mut World, player: Entity) {
    notify_all(world, player);

    let notify = world_notify(world, player);
    let players: Vec<Entity> = world
        .resource::<PlayerIndex>()
        .iter()
        .map(|(_, entity)| entity)
        .collect();

    for target in players {
        send_to(world, target, notify.clone());
    }
}

/// Lists the asked cities' camps.
///
/// An entry that fails stays empty and fails the reply.
pub(crate) fn on_get_brief_info_list(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetBlossomBriefInfoListReq,
) -> GetBlossomBriefInfoListRsp {
    let mut rsp = GetBlossomBriefInfoListRsp::default();
    let cities: BTreeSet<u32> = req.city_id_list.into_iter().collect();
    let data = data(world);
    let held = records(world, ctx.player);

    for (refresh_id, record) in &held.refreshes {
        let Some(row) = data.exploration().blossom_refreshes.get(*refresh_id) else {
            rsp.retcode = Retcode::FAIL.0;
            return rsp;
        };

        if !cities.contains(&row.city_id) {
            continue;
        }

        for (&camp_id, camp) in &record.camps {
            let Some(info) = brief_info(world, camp_id, camp) else {
                rsp.brief_info_list.push(BlossomBriefInfo::default());
                rsp.retcode = Retcode::FAIL.0;
                return rsp;
            };
            rsp.brief_info_list.push(info);
        }
    }

    rsp
}

/// Marks the camps' guides opened.
///
/// There is no reply: the next brief info shows it.
pub(crate) fn on_open_guide(
    world: &mut World,
    ctx: &HandlerCtx,
    notify: OpenBlossomCircleCampGuideNotify,
) {
    update(world, ctx.player, |blossoms| {
        let Some(record) = blossoms.refreshes.get_mut(&notify.refresh_id) else {
            return;
        };
        for camp_id in &notify.circle_camp_id_list {
            if let Some(camp) = record.camps.get_mut(camp_id) {
                camp.guide_opened = true;
            }
        }
    });
}

/// What `ScriptLib.RefreshBlossomGroup` leaves to its caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CampRefresh {
    /// The camp moved, so its old group is left as it is.
    Moved,
    /// Refresh the camp's group, then call [`next_round`].
    RefreshGroup,
}

/// Moves the group's camp if its round is due, else leaves the group refresh to the caller.
///
/// `None` for a group of no live camp.
pub fn refresh_camp(
    world: &mut World,
    owner: Entity,
    group: GroupId,
    delay_unload: bool,
) -> Option<CampRefresh> {
    let (camp_id, camp) = camp_by_group(world, owner, group)?;
    if needs_move(data(world).exploration(), &camp)
        && let Some(next) = next_camp(world, owner, camp_id, &camp)
    {
        move_camp(world, owner, camp_id, next, delay_unload);
        return Some(CampRefresh::Moved);
    }

    Some(CampRefresh::RefreshGroup)
}

/// The live camp of each replaced group moves on, if it can.
pub fn on_groups_replaced(world: &mut World, owner: Entity, replaced: &[GroupId]) {
    let camps: BTreeSet<u32> = replaced
        .iter()
        .filter_map(|group| camp_by_group(world, owner, *group))
        .map(|(camp_id, _)| camp_id)
        .collect();
    for camp_id in camps {
        let Some(camp) = find_camp(&records(world, owner), camp_id).cloned() else {
            continue;
        };

        if let Some(next) = next_camp(world, owner, camp_id, &camp) {
            move_camp(world, owner, camp_id, next, false);
        }
    }
}

/// Whether the camp's round is due a move it has not made yet.
fn needs_move(tables: &ExplorationTables, camp: &Camp) -> bool {
    let Some(row) = tables.blossom_refreshes.get(camp.refresh_id) else {
        return false;
    };
    let every = row.camp_update_need_count;

    camp.round != 0
        && every != 0
        && camp.round.is_multiple_of(every)
        && !camp.moved_rounds.contains(&camp.round)
        && camp.state != 0
}

/// The nearest free camp along the camp's next camps, else a safe one of its section.
fn next_camp(world: &mut World, owner: Entity, old: u32, camp: &Camp) -> Option<u32> {
    let data = data(world);
    let tables = data.exploration();
    let refresh = tables.blossom_refreshes.get(camp.refresh_id)?;
    let section = tables.blossom_camps.get(old)?.section_id;

    let mut queue = VecDeque::from([old]);
    let mut seen = BTreeSet::from([old]);
    while let Some(current) = queue.pop_front() {
        let Some(row) = tables.blossom_camps.get(current) else {
            continue;
        };

        let mut nexts = row.next_camp_id_vec.clone();
        shuffle(world, &mut nexts);
        for next in nexts {
            if seen.contains(&next) {
                continue;
            }

            if camp_fits(world, owner, next, refresh) {
                return Some(next);
            }

            seen.insert(next);
            queue.push_back(next);
        }
    }

    let mut safe = tables
        .blossom_camps
        .iter()
        .filter(|row| row.section_id == section && row.is_safe);

    safe.find(|row| camp_fits(world, owner, row.id, refresh))
        .map(|row| row.id)
        .filter(|id| *id != old)
}

fn camp_fits(world: &World, owner: Entity, camp_id: u32, refresh: &BlossomRefreshRow) -> bool {
    let data = data(world);
    let Some(row) = data.exploration().blossom_camps.get(camp_id) else {
        return false;
    };

    let Some(uid) = uid_of(world, owner) else {
        return false;
    };

    player_level(world, owner) >= row.limit_level
        && !in_use(&records(world, owner), camp_id)
        && types_match(row, refresh)
        && (reads(world).can_register)(world, uid, &all_groups(row))
}

/// Moves the camp to a new one: the round carries over and the new camp starts waiting.
fn move_camp(world: &mut World, owner: Entity, old: u32, new: u32, delay_unload: bool) {
    let data = data(world);
    let tables = data.exploration();
    let (Some(uid), Some(row)) = (uid_of(world, owner), tables.blossom_camps.get(old)) else {
        return;
    };

    let Some(mut camp) = find_camp(&records(world, owner), old).cloned() else {
        return;
    };

    let delay = delay_unload || row.delay_unload_sec != 0;

    camp.state = 0;
    camp.moved_rounds.insert(camp.round);
    camp.world_level = world_level(world, owner);
    if delay {
        camp.delay_unload.insert(old);
    }

    let unregister = GroupRequest::Unregister {
        uid,
        groups: row.new_group_vec.clone(),
        force: !delay,
    };
    request(world, unregister);

    update(world, owner, |blossoms| {
        let Some(record) = blossoms.refreshes.get_mut(&camp.refresh_id) else {
            return;
        };
        if record.camps.remove(&old).is_some() {
            record.camps.insert(new, camp.clone());
        }
        record.used_camps.insert(new);
    });

    broadcast(world, owner);
    start_camp(world, owner, new, &camp);
}

/// Starts the next round of the group's camp, once the caller refreshed its group.
pub fn next_round(world: &mut World, owner: Entity, group: GroupId) -> bool {
    let Some(camp_id) = camp_of_group(data(world).exploration(), group) else {
        return false;
    };

    let mut found = false;
    update(world, owner, |blossoms| {
        if let Some(camp) = camp_mut(blossoms, camp_id) {
            camp.round += 1;
            camp.state = 0;
            camp.progress = 0;
            found = true;
        }
    });

    found
}

/// The kill that finished a round, for the group's `EVENT_BLOSSOM_PROGRESS_FINISH`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProgressFinished {
    pub refresh_id: u32,
    pub camp_id: u32,
    pub round: u32,
}

/// Adds one kill to the group's camp round.
///
/// Every kill past the total finishes again.
pub fn add_progress(
    world: &mut World,
    owner: Entity,
    group: GroupId,
) -> Result<Option<ProgressFinished>, Retcode> {
    let (camp_id, camp) = camp_by_group(world, owner, group).ok_or(Retcode::FAIL)?;
    let data = data(world);
    let tables = data.exploration();
    let refresh = tables
        .blossom_refreshes
        .get(camp.refresh_id)
        .ok_or(Retcode::FAIL)?;
    let row = tables.blossom_camps.get(camp_id).ok_or(Retcode::FAIL)?;
    if refresh.round_max_count != 0 && camp.round > refresh.round_max_count {
        return Err(Retcode::FAIL);
    }

    if camp.round == 0 || camp.state != STATE_IN_PROGRESS {
        return Err(Retcode::FAIL);
    }

    let progress = camp.progress + 1;
    update(world, owner, |blossoms| {
        if let Some(camp) = camp_mut(blossoms, camp_id) {
            camp.progress = progress;
        }
    });

    if progress < row.finish_progress {
        return Ok(None);
    }

    if let Some(reward) = bag_reward(refresh, camp.world_level) {
        let bag = GrantBlossomBagReward { group_id: group, reward };
        request(world, bag);
    }

    Ok(Some(ProgressFinished {
        refresh_id: camp.refresh_id,
        camp_id,
        round: camp.round,
    }))
}

/// The `TO_BAG` reward of a finish, or nothing for a refresh type with no bag reason.
fn bag_reward(row: &BlossomRefreshRow, world_level: u32) -> Option<BagReward> {
    if row.reward_type != BlossomRewardType::ToBag {
        return None;
    }

    let drop_id = drop_at(row, world_level)?.drop_id;
    let reason = match row.refresh_type {
        BlossomRefreshType::IslandSentryTowerA | BlossomRefreshType::IslandSentryTowerB => {
            ActionReasonType::SUMMER_TIME_SENTRY_TOWER_REWARD
        }
        BlossomRefreshType::IslandBomb => ActionReasonType::SUMMER_TIME_BOMB_REWARD,
        _ => return None,
    };

    Some(BagReward { drop_id, reason })
}

/// The state of the group's camp.
pub fn schedule_state(world: &World, owner: Entity, group: GroupId) -> Option<u32> {
    camp_by_group(world, owner, group).map(|(_, camp)| camp.state)
}

/// Sets the group's camp state.
///
/// Any state goes, and `STATE_REWARD` tells the world.
pub fn set_schedule_state(
    world: &mut World,
    owner: Entity,
    group: GroupId,
    state: u32,
    group_variables: &BTreeMap<String, i64>,
) -> Result<(), Retcode> {
    let (camp_id, camp) = camp_by_group(world, owner, group).ok_or(Retcode::FAIL)?;
    let data = data(world);
    let tables = data.exploration();
    let refresh = tables
        .blossom_refreshes
        .get(camp.refresh_id)
        .ok_or(Retcode::FAIL)?;
    tables.blossom_camps.get(camp_id).ok_or(Retcode::FAIL)?;

    update(world, owner, |blossoms| {
        if let Some(camp) = camp_mut(blossoms, camp_id) {
            camp.state = state;
        }
    });

    if state == STATE_REWARD {
        let uids: Vec<Uid> = world
            .resource::<PlayerIndex>()
            .iter()
            .map(|(uid, _)| uid)
            .collect();
        let refresh_type = refresh.refresh_type.code().unwrap_or(0);
        for uid in uids {
            let finished = BlossomProgressFinished {
                uid,
                refresh_id: camp.refresh_id,
                refresh_type,
                group_variables: group_variables.clone(),
            };
            emit(world, finished);
        }
    }

    Ok(())
}

/// The group's camp schedule, for the world to send.
pub fn schedule_info(world: &World, owner: Entity, group: GroupId) -> Option<BlossomScheduleInfo> {
    let (camp_id, camp) = camp_by_group(world, owner, group)?;
    let finish_progress = data(world)
        .exploration()
        .blossom_camps
        .get(camp_id)?
        .finish_progress;

    Some(BlossomScheduleInfo {
        progress: camp.progress,
        finish_progress,
        circle_camp_id: camp_id,
        round: camp.round,
        state: camp.state,
        refresh_id: camp.refresh_id,
        ..BlossomScheduleInfo::default()
    })
}

/// What a finished camp's chest drops.
///
/// The world creates it for every player in the world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChestPlan {
    pub refresh_id: u32,
    pub camp_id: u32,
    pub blossom_chest_id: u32,
    pub drop_id: DropId,
}

/// The chest a finished camp creates.
///
/// The checks never read the camp's state.
pub fn chest_plan(world: &World, owner: Entity, group: GroupId) -> Result<ChestPlan, Retcode> {
    let (camp_id, camp) = camp_by_group(world, owner, group).ok_or(Retcode::FAIL)?;
    let data = data(world);
    let tables = data.exploration();
    let refresh = tables
        .blossom_refreshes
        .get(camp.refresh_id)
        .ok_or(Retcode::FAIL)?;
    if refresh.reward_type != BlossomRewardType::Default {
        return Err(Retcode::FAIL);
    }

    let row = tables.blossom_camps.get(camp_id).ok_or(Retcode::FAIL)?;
    if camp.progress < row.finish_progress {
        return Err(Retcode::FAIL);
    }

    let reward = drop_at(refresh, camp.world_level).ok_or(Retcode::FAIL)?;
    if reward.drop_id.0 == 0 {
        return Err(Retcode::FAIL);
    }

    Ok(ChestPlan {
        refresh_id: camp.refresh_id,
        camp_id,
        blossom_chest_id: refresh.blossom_chest_id,
        drop_id: reward.drop_id,
    })
}

/// Reports the claim of a chest of that refresh type code to the watchers.
pub fn on_chest_opened(world: &mut World, player: Entity, refresh_type: u32) {
    watchers::report_open_blossom_chest(world, player, refresh_type);
}

/// The group's camp refresh type, a `BlossomRefreshType::code`.
pub fn refresh_type(world: &World, owner: Entity, group: GroupId) -> Option<u32> {
    let (_, camp) = camp_by_group(world, owner, group)?;
    let data = data(world);

    data.exploration()
        .blossom_refreshes
        .get(camp.refresh_id)?
        .refresh_type
        .code()
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::event::emit_player;
    use open_shen_proto::game::{BlossomBriefInfoNotify, WorldOwnerBlossomBriefInfoNotify};

    use super::*;
    use crate::testing::*;

    fn blossoms(harness: &Harness) -> Blossoms {
        harness
            .world
            .get::<Blossoms>(harness.player)
            .cloned()
            .unwrap()
    }

    fn first_camp(harness: &Harness) -> Camp {
        let blossoms = blossoms(harness);
        blossoms.refreshes[&BLOSSOM_WEALTH].camps[&CAMP_FIRST].clone()
    }

    fn edit_camp(harness: &mut Harness, change: impl FnOnce(&mut Camp)) {
        let mut blossoms = harness.world.get_mut::<Blossoms>(harness.player).unwrap();
        let refresh = blossoms.refreshes.get_mut(&BLOSSOM_WEALTH).unwrap();
        change(refresh.camps.get_mut(&CAMP_FIRST).unwrap());
    }

    fn register(groups: &[GroupId]) -> GroupRequest {
        GroupRequest::Register {
            uid: UID,
            groups: groups.to_vec(),
            revise_level: BLOSSOM_REVISE_LEVEL,
        }
    }

    #[test]
    fn login_places_each_due_refresh_on_an_initial_camp() {
        let harness = Harness::new();

        let blossoms = blossoms(&harness);
        let refreshes: Vec<_> = blossoms.refreshes.keys().copied().collect();
        assert_eq!(refreshes, [BLOSSOM_WEALTH]);
        let camps: Vec<_> = blossoms.refreshes[&BLOSSOM_WEALTH]
            .camps
            .keys()
            .copied()
            .collect();
        assert_eq!(camps, [CAMP_FIRST]);
        let requests = harness.intents_of::<GroupRequest>();
        assert!(requests.contains(&register(&[CAMP_GROUP, CAMP_DECOR])));
    }

    #[test]
    fn the_brief_info_shows_the_camp_where_its_group_stands() {
        let mut harness = Harness::new();

        notify_all(&mut harness.world, harness.player);

        let notifies = harness.sent_of::<BlossomBriefInfoNotify>();
        let info = &notifies[0].brief_info_list[0];
        let ids = (
            info.refresh_id,
            info.circle_camp_id,
            info.city_id,
            info.scene_id,
        );
        assert_eq!(ids, (BLOSSOM_WEALTH, CAMP_FIRST, CITY, CITY_SCENE));
        assert_eq!(info.reward_id, BLOSSOM_PREVIEW.0);
        assert_eq!(info.resin, BLOSSOM_RESIN);
        assert_eq!(info.monster_level, BLOSSOM_REVISE_LEVEL + 1);
        assert_eq!(info.pos.as_ref().map(|pos| pos.y), Some(BLOSSOM_POS.y));
    }

    #[test]
    fn a_refresh_lasts_until_its_refresh_time() {
        let mut harness = Harness::new();
        let first = blossoms(&harness).refreshes[&BLOSSOM_WEALTH].last_refresh_time;

        harness.advance_to(NEXT_REFRESH.0 - 1000);
        assert_eq!(
            blossoms(&harness).refreshes[&BLOSSOM_WEALTH].last_refresh_time,
            first
        );

        harness.advance_to(NEXT_REFRESH.0);
        let renewed = blossoms(&harness).refreshes[&BLOSSOM_WEALTH].last_refresh_time;
        assert_eq!(u64::from(renewed), NEXT_REFRESH.0 / 1000);
        let unregister = GroupRequest::Unregister {
            uid: UID,
            groups: vec![CAMP_GROUP, CAMP_DECOR],
            force: true,
        };
        assert!(harness.intents_of::<GroupRequest>().contains(&unregister));
        assert_eq!(
            harness.sent_of::<WorldOwnerBlossomBriefInfoNotify>().len(),
            1
        );
    }

    #[test]
    fn a_refresh_crosses_its_own_time_of_day_and_a_later_one_holds_past_the_reset() {
        let rules = DailyRules::default();
        let reset = (NEXT_REFRESH.0 / 1000) as u32;
        let placed = reset - 3600;
        let (four, six) = (4 * 3600, 6 * 3600);

        assert!(!past_refresh_time(four, placed, reset - 1, rules));
        assert!(past_refresh_time(four, placed, reset, rules));
        assert!(!past_refresh_time(six, placed, reset, rules));
        assert!(past_refresh_time(six, placed, reset + 2 * 3600, rules));
    }

    #[test]
    fn a_level_up_places_a_refresh_it_now_meets() {
        let mut harness = Harness::new();
        harness.level_up(BLOSSOM_LOCKED_LEVEL);
        let camps = &blossoms(&harness).refreshes[&BLOSSOM_LOCKED].camps;
        assert_eq!(camps.keys().copied().collect::<Vec<_>>(), [CAMP_SECOND]);
    }

    #[test]
    fn the_days_first_section_is_never_one_used_yesterday() {
        let rules = DailyRules::default();
        let now = 2 * DAY_SECS + 12 * 3600;
        let recent = BTreeMap::from([(1, now - DAY_SECS), (2, now - 3600)]);

        assert_eq!(eligible_sections(&[1, 2, 3], &recent, now, rules), [2, 3]);
        assert_eq!(eligible_sections(&[1], &recent, now, rules), [1]);
    }

    #[test]
    fn sections_used_on_a_later_day_hold_until_that_day_has_passed() {
        let mut harness = Harness::new();
        let player = harness.player;
        let now = now_secs(&harness.world);
        let (older, yesterday, later) = (now - 2 * DAY_SECS, now - DAY_SECS, now + 2 * DAY_SECS);
        update(&mut harness.world, player, |blossoms| {
            blossoms.recent_sections = BTreeMap::from([(1, older), (2, yesterday), (3, later)]);
            blossoms.initial_sections = BTreeMap::from([(1, (4, yesterday)), (2, (5, later))]);
        });

        prune_sections(&mut harness.world, player);

        let blossoms = blossoms(&harness);
        let recent: Vec<u32> = blossoms.recent_sections.keys().copied().collect();
        let initial: Vec<u32> = blossoms.initial_sections.keys().copied().collect();
        assert_eq!((recent, initial), (vec![2, 3], vec![2]));
    }

    #[test]
    fn a_camp_moves_once_its_claims_reach_the_count() {
        let mut harness = Harness::new();
        edit_camp(&mut harness, |camp| {
            camp.round = 1;
            camp.state = STATE_REWARD;
        });

        let outcome = refresh_camp(&mut harness.world, harness.player, CAMP_GROUP, false);
        harness.settle();

        assert_eq!(outcome, Some(CampRefresh::Moved));
        let blossoms = blossoms(&harness);
        let moved = &blossoms.refreshes[&BLOSSOM_WEALTH].camps[&CAMP_NEXT];
        assert_eq!((moved.round, moved.state), (1, 0));
        assert!(moved.moved_rounds.contains(&1));
        let requests = harness.intents_of::<GroupRequest>();
        let unregister =
            GroupRequest::Unregister { uid: UID, groups: vec![CAMP_GROUP], force: true };
        assert!(requests.contains(&unregister));
        assert_eq!(requests.last(), Some(&register(&[NEXT_GROUP])));
    }

    #[test]
    fn a_camp_not_due_to_move_starts_its_next_round() {
        let mut harness = Harness::new();
        edit_camp(&mut harness, |camp| camp.progress = 2);

        let outcome = refresh_camp(&mut harness.world, harness.player, CAMP_GROUP, true);
        assert!(next_round(&mut harness.world, harness.player, CAMP_GROUP));

        assert_eq!(outcome, Some(CampRefresh::RefreshGroup));
        let camp = first_camp(&harness);
        assert_eq!((camp.round, camp.state, camp.progress), (1, 0, 0));
    }

    #[test]
    fn progress_counts_while_in_progress_and_finishes_at_the_camp_total() {
        let mut harness = Harness::new();
        edit_camp(&mut harness, |camp| camp.round = 1);
        let (world, player) = (&mut harness.world, harness.player);
        let no_vars = BTreeMap::new();

        assert!(add_progress(world, player, CAMP_GROUP).is_err());
        set_schedule_state(world, player, CAMP_GROUP, STATE_IN_PROGRESS, &no_vars).unwrap();
        assert_eq!(add_progress(world, player, CAMP_GROUP), Ok(None));
        assert_eq!(add_progress(world, player, CAMP_GROUP), Ok(None));
        let finished = ProgressFinished {
            refresh_id: BLOSSOM_WEALTH,
            camp_id: CAMP_FIRST,
            round: 1,
        };
        assert_eq!(add_progress(world, player, CAMP_GROUP), Ok(Some(finished)));
        let info = schedule_info(world, player, CAMP_GROUP).unwrap();
        assert_eq!(
            (info.progress, info.finish_progress),
            (CAMP_FINISH, CAMP_FINISH)
        );
    }

    #[test]
    fn the_reward_state_tells_every_player_the_progress_finished() {
        let mut harness = Harness::new();

        let state = STATE_REWARD;
        let vars = BTreeMap::from([("remainingHeat".to_owned(), 3)]);
        set_schedule_state(&mut harness.world, harness.player, CAMP_GROUP, state, &vars).unwrap();
        harness.settle();

        let finished = BlossomProgressFinished {
            uid: UID,
            refresh_id: BLOSSOM_WEALTH,
            refresh_type: 1,
            group_variables: vars,
        };
        assert_eq!(harness.events_of::<BlossomProgressFinished>(), [finished]);
        assert_eq!(
            schedule_state(&harness.world, harness.player, CAMP_GROUP),
            Some(state)
        );
    }

    #[test]
    fn a_chest_needs_the_full_progress_and_drops_at_the_camp_world_level() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);
        assert!(chest_plan(world, player, CAMP_GROUP).is_err());

        edit_camp(&mut harness, |camp| {
            camp.progress = CAMP_FINISH;
            camp.world_level = 1;
        });

        let plan = chest_plan(&harness.world, harness.player, CAMP_GROUP).unwrap();
        assert_eq!(plan.drop_id, BLOSSOM_DROP_WL1);
        assert_eq!(
            (plan.refresh_id, plan.camp_id),
            (BLOSSOM_WEALTH, CAMP_FIRST)
        );
    }

    #[test]
    fn a_world_level_change_reaches_only_camps_not_yet_started() {
        let mut harness = Harness::new();
        let change = |harness: &mut Harness, old, new| {
            let kind = PlayerEventKind::WorldLevelChanged { old, new };
            emit_player(&mut harness.world, harness.player, kind);
            harness.settle();
        };

        change(&mut harness, 0, 1);
        assert_eq!(first_camp(&harness).world_level, 1);
        edit_camp(&mut harness, |camp| camp.state = STATE_IN_PROGRESS);
        change(&mut harness, 1, 2);

        assert_eq!(first_camp(&harness).world_level, 1);
    }

    #[test]
    fn the_brief_info_request_lists_only_the_asked_cities() {
        let mut harness = Harness::new();
        let ask = |harness: &mut Harness, city_id_list| {
            let req = GetBlossomBriefInfoListReq {
                city_id_list,
                ..GetBlossomBriefInfoListReq::default()
            };
            harness.call(on_get_brief_info_list, req)
        };

        let asked = ask(&mut harness, vec![CITY]);
        let other = ask(&mut harness, vec![CITY + 1]);

        assert_eq!((asked.retcode, asked.brief_info_list.len()), (0, 1));
        assert!(other.brief_info_list.is_empty());
    }

    #[test]
    fn a_city_area_cond_holds_once_any_level_1_area_of_the_city_is_unlocked() {
        let mut harness = Harness::new();
        let cond = |city| BlossomRefreshCond {
            kind: BlossomRefreshCondType::UnlockAnyAreaInCity,
            param: vec![city],
        };

        let locked = cond_met(&harness.world, harness.player, &cond(CITY));
        harness.unlock_city_area();

        assert!(!locked);
        assert!(cond_met(&harness.world, harness.player, &cond(CITY)));
        assert!(!cond_met(&harness.world, harness.player, &cond(CITY + 1)));
    }

    #[test]
    fn unlocking_a_city_area_places_its_city_area_refresh_at_once() {
        let mut harness = Harness::new();
        assert!(!blossoms(&harness).refreshes.contains_key(&BLOSSOM_AREA));

        harness.unlock_city_area();

        let camps = &blossoms(&harness).refreshes[&BLOSSOM_AREA].camps;
        assert_eq!(camps.keys().copied().collect::<Vec<_>>(), [CAMP_SECOND]);
        assert!(!harness.sent_of::<BlossomBriefInfoNotify>().is_empty());
    }

    #[test]
    fn an_area_unlock_outside_every_city_area_cond_does_not_refresh() {
        let mut harness = Harness::new();
        let met = BlossomReads {
            activity_cond: |_, _, _, _| true,
            ..reads(&harness.world)
        };
        harness.world.insert_resource(met);
        let kind = PlayerEventKind::AreaUnlocked {
            scene_id: SceneId(CITY_SCENE),
            area_id: AREA_2 + 100,
        };

        emit_player(&mut harness.world, harness.player, kind);
        harness.settle();

        assert!(!blossoms(&harness).refreshes.contains_key(&BLOSSOM_EVENT));
    }

    #[test]
    fn a_due_refresh_with_no_free_camp_sends_nothing() {
        let mut harness = Harness::new();
        harness.unlock_city_area();
        harness.sent();
        let met = BlossomReads {
            activity_cond: |_, _, _, _| true,
            ..reads(&harness.world)
        };
        harness.world.insert_resource(met);

        on_activity_cond_changed(&mut harness.world, harness.player, EVENT_COND);
        harness.settle();

        assert!(!blossoms(&harness).refreshes.contains_key(&BLOSSOM_EVENT));
        assert!(harness.sent_of::<BlossomBriefInfoNotify>().is_empty());
        assert!(
            harness
                .sent_of::<WorldOwnerBlossomBriefInfoNotify>()
                .is_empty()
        );
    }

    #[test]
    fn a_scene_tag_cond_holds_only_while_its_tag_is_on() {
        let mut harness = Harness::new();
        let mut reads = reads(&harness.world);
        reads.scene_tag = |_, _, tag| tag == 108;
        harness.world.insert_resource(reads);
        let cond = |tag| BlossomRefreshCond {
            kind: BlossomRefreshCondType::SceneTagAdded,
            param: vec![tag],
        };

        assert!(cond_met(&harness.world, harness.player, &cond(108)));
        assert!(!cond_met(&harness.world, harness.player, &cond(109)));
    }

    #[test]
    fn an_activity_cond_holds_only_when_every_pair_is_met_and_an_empty_one_holds() {
        let mut harness = Harness::new();
        let mut reads = reads(&harness.world);
        reads.activity_cond = |_, _, activity, cond| (activity, cond) == (2005, 2005011);
        harness.world.insert_resource(reads);
        let cond = |param: &[u32]| BlossomRefreshCond {
            kind: BlossomRefreshCondType::ActivityCond,
            param: param.to_vec(),
        };

        let one = cond(&[2005, 2005011]);
        let both = cond(&[2005, 2005011, 2005, 2005041]);
        assert!(cond_met(&harness.world, harness.player, &one));
        assert!(!cond_met(&harness.world, harness.player, &both));
        assert!(!cond_met(&harness.world, harness.player, &cond(&[2005])));
        assert!(cond_met(&harness.world, harness.player, &cond(&[])));
    }

    #[test]
    fn a_refresh_activity_cond_change_refreshes_and_another_cond_does_not() {
        let mut harness = Harness::new();
        let met = BlossomReads {
            activity_cond: |_, _, _, _| true,
            ..reads(&harness.world)
        };
        harness.world.insert_resource(met);

        on_activity_cond_changed(&mut harness.world, harness.player, EVENT_COND + 1);
        assert!(!blossoms(&harness).refreshes.contains_key(&BLOSSOM_EVENT));

        on_activity_cond_changed(&mut harness.world, harness.player, EVENT_COND);
        harness.settle();
        let camps = &blossoms(&harness).refreshes[&BLOSSOM_EVENT].camps;
        assert_eq!(camps.keys().copied().collect::<Vec<_>>(), [CAMP_SECOND]);
        assert!(!harness.sent_of::<BlossomBriefInfoNotify>().is_empty());

        harness
            .world
            .insert_resource(BlossomReads { activity_cond: |_, _, _, _| false, ..met });
        on_activity_cond_changed(&mut harness.world, harness.player, EVENT_COND);
        harness.settle();
        assert!(!blossoms(&harness).refreshes.contains_key(&BLOSSOM_EVENT));
    }

    #[test]
    fn a_replaced_camp_group_moves_its_camp_to_the_next_camp() {
        let mut harness = Harness::new();

        on_groups_replaced(&mut harness.world, harness.player, &[CAMP_GROUP]);
        harness.settle();

        let blossoms = blossoms(&harness);
        let camps = &blossoms.refreshes[&BLOSSOM_WEALTH].camps;
        assert_eq!(camps.keys().copied().collect::<Vec<_>>(), [CAMP_NEXT]);
        let requests = harness.intents_of::<GroupRequest>();
        let unregister =
            GroupRequest::Unregister { uid: UID, groups: vec![CAMP_GROUP], force: true };
        assert!(requests.contains(&unregister));
        assert_eq!(requests.last(), Some(&register(&[NEXT_GROUP])));
    }

    #[test]
    fn a_replaced_group_of_no_camp_moves_nothing() {
        let mut harness = Harness::new();
        let before = blossoms(&harness);

        on_groups_replaced(&mut harness.world, harness.player, &[CAMP_DECOR]);
        harness.settle();

        assert_eq!(blossoms(&harness), before);
    }

    #[test]
    fn only_an_island_to_bag_blossom_pays_into_the_bag_at_the_camp_world_level() {
        let drop = |id| BlossomDrop { drop_id: DropId(id), ..BlossomDrop::default() };
        let row = |refresh_type, reward_type| BlossomRefreshRow {
            refresh_type,
            reward_type,
            drop_vec: vec![drop(1), drop(2)],
            ..BlossomRefreshRow::default()
        };
        let to_bag = |refresh_type| row(refresh_type, BlossomRewardType::ToBag);

        let tower = bag_reward(&to_bag(BlossomRefreshType::IslandSentryTowerB), 1);
        let bomb = bag_reward(&to_bag(BlossomRefreshType::IslandBomb), 5);

        let sentry = ActionReasonType::SUMMER_TIME_SENTRY_TOWER_REWARD;
        let expected = BagReward { drop_id: DropId(2), reason: sentry };
        assert_eq!(tower, Some(expected));
        assert_eq!(
            bomb.map(|reward| reward.reason),
            Some(ActionReasonType::SUMMER_TIME_BOMB_REWARD)
        );
        assert_eq!(bag_reward(&to_bag(BlossomRefreshType::Scoin), 0), None);
        let chest = row(BlossomRefreshType::IslandBomb, BlossomRewardType::Default);
        assert_eq!(bag_reward(&chest, 0), None);
    }

    #[test]
    fn opening_the_guide_marks_only_the_named_camps() {
        let mut harness = Harness::new();
        let notify = OpenBlossomCircleCampGuideNotify {
            refresh_id: BLOSSOM_WEALTH,
            circle_camp_id_list: vec![CAMP_FIRST],
            ..OpenBlossomCircleCampGuideNotify::default()
        };
        harness.call(on_open_guide, notify);

        assert!(first_camp(&harness).guide_opened);
    }
}
