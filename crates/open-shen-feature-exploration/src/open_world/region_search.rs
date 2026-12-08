//! Activity-opened plays whose searches fill region by region.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::ActionReason;
use open_shen_proto::game::{
    ActionReasonType, GetRegionSearchReq, RegionSearch, RegionSearchChangeRegionNotify,
    RegionSearchInfo, RegionSearchNotify, RegionSearchState, TakeRegionSearchRewardReq,
    TakeRegionSearchRewardRsp,
};
use open_shen_resources::{
    ExplorationTables, LogicType, RegionSearchCondRow, RegionSearchCondType,
    RegionSearchRecycleType, RegionSearchRegionRow, ResourcePack,
};
use open_shen_types::{GroupId, ItemLimitType, Retcode, SceneId, Uid, Vec3};
use tracing::{debug, warn};

use crate::events::groups::GroupRequest;
use crate::events::{AbilityChange, RegionSearchAbilityGroup, RegionSearchFinished};
use crate::open_world::blossom::revise_level;
use crate::{reward, send_to};

/// A held recycle group this close to the avatar stays out of the draw.
const NEAR_AVATAR_M: f32 = 40.0;

/// Period of the one-shot ability check timer.
const ABILITY_CHECK: Duration = Duration::from_secs(3);

/// The owner's plays.
///
/// A guest's stay dormant in the host's world.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct RegionSearches {
    pub plays: BTreeMap<u32, Play>,
}

/// One opened play, always from an activity's schedule.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Play {
    pub activity_id: u32,
    pub schedule_id: u32,
    pub searches: BTreeMap<u32, Search>,
    pub is_entered: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Search {
    pub state: RegionSearchState,
    pub progress: u32,
    pub is_entered: bool,
    pub regions: BTreeMap<u32, Region>,
}

/// The groups a started search holds in one region.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Region {
    pub oneoff: BTreeSet<GroupId>,
    pub recycle: BTreeSet<GroupId>,
    pub recycle_progress: u32,
}

/// An open or close of a play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayChange {
    /// `replaces` closes once this play opens.
    Open {
        play_id: u32,
        activity_id: u32,
        schedule_id: u32,
        replaces: Option<u32>,
    },
    Close {
        play_id: u32,
    },
}

/// The owner's pending ability check, kept at runtime only.
#[derive(Component, Clone, Copy, Debug)]
struct AbilityCheck(TimerId);

/// Changes asked while a guest.
///
/// They land when the player is back in their own world.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct PendingChanges(pub Vec<PlayChange>);

/// The world's answers.
///
/// Until the seam installs them no activity cond holds.
#[derive(Resource, Clone, Copy)]
pub struct RegionSearchReads {
    /// Whether the activity's cond holds for the owner: the activity, then the cond.
    pub activity_cond: fn(&World, Entity, u32, u32) -> bool,
    pub group_place: fn(&World, GroupId) -> Option<(SceneId, Vec3)>,
    /// The owner's current avatar in its own world.
    pub avatar_pos: fn(&World, Entity) -> Option<Vec3>,
    pub is_relogin: fn(&World, Entity) -> bool,
    /// The avatar's position, if a water sprite is slotted in a world scene.
    pub water_sprite_pos: fn(&World, Entity) -> Option<Vec3>,
}

impl Default for RegionSearchReads {
    fn default() -> Self {
        Self {
            activity_cond: |_, _, _, _| false,
            group_place: |_, _| None,
            avatar_pos: |_, _| None,
            is_relogin: |_, _| false,
            water_sprite_pos: |_, _| None,
        }
    }
}

/// The plays whose search group has a search in the region.
pub fn plays_of_region(tables: &ExplorationTables, region_id: u32) -> BTreeSet<u32> {
    let searches = tables.region_search_conds.iter();
    let groups: BTreeSet<u32> = searches
        .filter(|search| search.region_list.contains(&region_id))
        .map(|search| search.group_id)
        .collect();
    let plays = tables.region_searches.iter();

    plays
        .filter(|play| groups.contains(&play.search_group_id))
        .map(|play| play.id)
        .collect()
}

/// Runs the owner's change now.
///
/// A guest's waits for its own world's login.
pub fn change(world: &mut World, player: Entity, change: PlayChange) -> bool {
    if !is_owner(world, player) {
        let mut entity = world.entity_mut(player);
        let mut pending = entity.entry::<PendingChanges>().or_default().into_mut();
        pending.0.push(change);
        return true;
    }

    match change {
        PlayChange::Open { play_id, activity_id, schedule_id, replaces } => {
            let opened = open_play(world, player, play_id, activity_id, schedule_id);
            if opened && let Some(replaced) = replaces {
                close_play(world, player, replaced);
            }

            opened
        }
        PlayChange::Close { play_id } => close_play(world, player, play_id),
    }
}

/// Opens a play.
///
/// Refused for a play held or without a row.
pub fn open_play(
    world: &mut World,
    owner: Entity,
    play_id: u32,
    activity_id: u32,
    schedule_id: u32,
) -> bool {
    let opened = hold_play(world, owner, play_id, activity_id, schedule_id);
    if opened {
        try_start_ability_check(world, owner);
        broadcast(world, owner);
    }

    opened
}

fn hold_play(
    world: &mut World,
    owner: Entity,
    play_id: u32,
    activity_id: u32,
    schedule_id: u32,
) -> bool {
    let data = data(world);
    if held_play(world, owner, play_id).is_some() {
        debug!("region search play {play_id} already held");
        return false;
    }
    if data.exploration().region_searches.get(play_id).is_none() {
        warn!("region search play {play_id} has no row");
        return false;
    }

    let play = Play { activity_id, schedule_id, ..Play::default() };
    update(world, owner, |held| {
        held.plays.insert(play_id, play);
    });

    refresh_play(world, owner, play_id);

    true
}

/// Closes a play, taking every search's groups at once.
pub fn close_play(world: &mut World, owner: Entity, play_id: u32) -> bool {
    let closed = drop_play(world, owner, play_id);
    if closed {
        broadcast(world, owner);
    }

    closed
}

fn drop_play(world: &mut World, owner: Entity, play_id: u32) -> bool {
    let Some(mut play) = held_play(world, owner, play_id) else {
        debug!("region search play {play_id} not held, not closed");
        return false;
    };

    let groups: Vec<GroupId> = play.searches.values_mut().flat_map(close_search).collect();
    ask(world, owner, |uid| GroupRequest::Unregister {
        uid,
        groups,
        force: true,
    });

    update(world, owner, |held| {
        held.plays.remove(&play_id);
    });

    drop_ability_group(world, play_id);

    true
}

/// `ScriptLib.AddRegionSearchProgress` on the scene owner.
///
/// Returns -1 for a region no play searches.
pub fn add_search_progress(world: &mut World, owner: Entity, region_id: u32, add: u32) -> i32 {
    let plays = plays_of_region(data(world).exploration(), region_id);
    if plays.is_empty() {
        return -1;
    }

    for play_id in plays {
        add_play_progress(world, owner, play_id, region_id, add);
    }

    broadcast(world, owner);

    0
}

/// What one progress walk over a play's searches settled.
struct Advance {
    finished: Vec<u32>,
    closed: Vec<GroupId>,
    /// A search not started cut the walk short.
    stopped: bool,
}

/// Adds search progress to each search in the region.
///
/// A search not started stops the walk.
fn add_play_progress(world: &mut World, owner: Entity, play_id: u32, region_id: u32, add: u32) {
    let data = data(world);
    let Some(mut play) = held_play(world, owner, play_id) else {
        return;
    };

    let advance = advance_searches(&mut play, data.exploration(), region_id, add);
    put_play(world, owner, play_id, play);

    if !advance.closed.is_empty() {
        ask(world, owner, |uid| GroupRequest::Unregister {
            uid,
            groups: advance.closed,
            force: true,
        });
    }

    if let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(owner) {
        for &search_id in &advance.finished {
            let event = RegionSearchFinished { uid, play_id, search_id };
            emit(world, event);
        }
    }

    if !advance.finished.is_empty() && !advance.stopped {
        refresh_play(world, owner, play_id);
    }
}

fn advance_searches(
    play: &mut Play,
    tables: &ExplorationTables,
    region_id: u32,
    add: u32,
) -> Advance {
    let mut advance = Advance {
        finished: Vec::new(),
        closed: Vec::new(),
        stopped: false,
    };
    for (search_id, search) in &mut play.searches {
        if !search.regions.contains_key(&region_id) {
            continue;
        }

        if search.state != RegionSearchState::STARTED {
            debug!(
                "region search {search_id} is {:?}, progress stops",
                search.state
            );
            advance.stopped = true;
            break;
        }

        search.progress = search.progress.saturating_add(add);
        let Some(row) = tables.region_search_conds.get(*search_id) else {
            warn!("region search {search_id} has no row");
            continue;
        };

        if search.progress < row.total_progress {
            continue;
        }

        search.state = if row.reward_id.0 == 0 {
            RegionSearchState::FINISHED
        } else {
            RegionSearchState::WAIT_REWARD
        };
        advance.closed.extend(close_search(search));
        advance.finished.push(*search_id);
    }

    advance
}

/// `ScriptLib.AddRegionRecycleProgress` on the scene owner.
///
/// Returns -1 for a region no play searches, and sends no notify.
pub fn add_recycle_progress(world: &mut World, owner: Entity, region_id: u32, add: u32) -> i32 {
    let data = data(world);
    let tables = data.exploration();
    let plays = plays_of_region(tables, region_id);
    if plays.is_empty() {
        return -1;
    }

    let region_row = tables.region_search_regions.get(region_id);
    for play_id in plays {
        let Some(mut play) = held_play(world, owner, play_id) else {
            continue;
        };

        let revise = play_revise_level(world, owner, tables, play_id);
        for (search_id, search) in &mut play.searches {
            let Some(region) = search.regions.get_mut(&region_id) else {
                continue;
            };

            if search.state != RegionSearchState::STARTED {
                debug!(
                    "region search {search_id} is {:?}, recycle stops",
                    search.state
                );
                break;
            }

            region.recycle_progress = region.recycle_progress.saturating_add(add);
            let Some(region_row) = region_row else {
                warn!("region search region {region_id} has no row, nothing drawn");
                continue;
            };

            let redraw = region_row.recycle_type == RegionSearchRecycleType::Progress
                && region.recycle_progress >= region_row.recycle_param;
            if redraw {
                region.recycle = draw_recycle(world, owner, &region.recycle, region_row, revise);
                region.recycle_progress = 0;
            }
        }

        put_play(world, owner, play_id, play);
    }

    0
}

/// Marks the plays and searches of a region entered, on enter and leave alike.
///
/// Runs in the owner's own world only.
pub(crate) fn on_change_region(
    world: &mut World,
    ctx: &HandlerCtx,
    notify: RegionSearchChangeRegionNotify,
) {
    if ctx.uid != world.resource::<WorldOwner>().uid {
        return;
    }

    let region_id = notify.region_id;
    let plays = plays_of_region(data(world).exploration(), region_id);
    if plays.is_empty() {
        return;
    }

    let mut changed = false;
    for play_id in plays {
        let Some(mut play) = held_play(world, ctx.player, play_id) else {
            continue;
        };

        play.is_entered = true;
        let searches = play.searches.values_mut();
        for search in searches.filter(|search| search.regions.contains_key(&region_id)) {
            changed |= !search.is_entered;
            search.is_entered = true;
        }

        put_play(world, ctx.player, play_id, play);
    }

    refresh_ability_groups(world, ctx.player);
    if changed {
        notify_all(world, ctx.player);
    }
}

/// Takes a search reward from the player's own plays.
pub(crate) fn on_take_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: TakeRegionSearchRewardReq,
) -> TakeRegionSearchRewardRsp {
    let mut rsp = TakeRegionSearchRewardRsp {
        retcode: -1,
        search_id: req.search_id,
        id: req.id,
        ..TakeRegionSearchRewardRsp::default()
    };
    if held_play(world, ctx.player, req.id).is_none() {
        return rsp;
    }

    rsp.retcode = match take_reward(world, ctx.player, req.id, req.search_id) {
        Ok(()) => {
            notify_all(world, ctx.player);
            0
        }
        Err(code) => code.0,
    };

    rsp
}

/// Takes one search's reward.
///
/// A waiting search without a reward finishes but answers -1.
fn take_reward(
    world: &mut World,
    player: Entity,
    play_id: u32,
    search_id: u32,
) -> Result<(), Retcode> {
    let data = data(world);
    let Some(mut play) = held_play(world, player, play_id) else {
        return Err(Retcode::FAIL);
    };

    let Some(search) = play.searches.get_mut(&search_id) else {
        return Err(Retcode::REGION_SEARCH_NO_SEARCH);
    };

    if search.state != RegionSearchState::WAIT_REWARD {
        return Err(Retcode::REGION_SEARCH_STATE_ERROR);
    }

    let Some(row) = data.exploration().region_search_conds.get(search_id) else {
        warn!("region search {search_id} has no row");
        return Err(Retcode::FAIL);
    };

    let rewarded = row.reward_id.0 != 0;
    if rewarded {
        let reason = ActionReason::limited(
            ActionReasonType::REGION_SEARCH_REWARD,
            reward_limit(&data, play.activity_id),
        );
        reward::check(world, player, row.reward_id, reason)?;
        reward::grant(world, player, row.reward_id, reason);
    }

    search.state = RegionSearchState::FINISHED;
    put_play(world, player, play_id, play);
    if !rewarded {
        return Err(Retcode::FAIL);
    }

    Ok(())
}

/// The activity type's reward limit.
fn reward_limit(data: &ResourcePack, activity_id: u32) -> ItemLimitType {
    let tables = data.activity();
    let row = tables.activities.get(activity_id);

    row.map_or(ItemLimitType::NONE, |row| {
        tables.item_limits.reward(&row.activity_type)
    })
}

/// Sends the player's own plays, then the host's to a guest.
pub(crate) fn on_get(world: &mut World, ctx: &HandlerCtx, _: GetRegionSearchReq) {
    notify_all(world, ctx.player);

    let owner_uid = world.resource::<WorldOwner>().uid;
    if ctx.uid == owner_uid {
        return;
    }
    let Some(owner) = world.resource::<PlayerIndex>().get(owner_uid) else {
        return;
    };

    let notify = world_notify(world, owner);
    send_to(world, ctx.player, notify);
}

/// Refreshes the plays, loads their groups outside a relogin, then lands a guest's changes.
pub(crate) fn on_login(world: &mut World, player: Entity) {
    if !is_owner(world, player) {
        return;
    }

    let plays: Vec<u32> = records(world, player).plays.into_keys().collect();
    for &play_id in &plays {
        refresh_play(world, player, play_id);
    }

    if !(reads(world).is_relogin)(world, player) {
        register_held(world, player, plays);
    }

    land_pending(world, player);
    try_start_ability_check(world, player);
}

/// Registers every held play's groups.
///
/// A play whose row is gone only logs.
fn register_held(world: &mut World, owner: Entity, plays: Vec<u32>) {
    let data = data(world);
    let tables = data.exploration();
    for play_id in plays {
        let Some(play) = held_play(world, owner, play_id) else {
            continue;
        };

        if tables.region_searches.get(play_id).is_none() {
            warn!("region search play {play_id} has no row, its groups stay unloaded");
            continue;
        }

        let groups: Vec<GroupId> = play.searches.values().flat_map(search_groups).collect();
        let revise_level = play_revise_level(world, owner, tables, play_id);
        ask(world, owner, |uid| GroupRequest::Register {
            uid,
            groups,
            revise_level,
        });
    }
}

/// No broadcast: the login burst's `RegionSearchNotify` lists what landed.
fn land_pending(world: &mut World, owner: Entity) {
    let changes = match world.get_mut::<PendingChanges>(owner) {
        Some(mut pending) => std::mem::take(&mut pending.0),
        None => return,
    };

    for change in changes {
        match change {
            PlayChange::Open { play_id, activity_id, schedule_id, replaces } => {
                let opened = hold_play(world, owner, play_id, activity_id, schedule_id);
                if opened && let Some(replaced) = replaces {
                    drop_play(world, owner, replaced);
                }
            }
            PlayChange::Close { play_id } => {
                drop_play(world, owner, play_id);
            }
        }
    }
}

/// Refreshes the owner's plays on the daily reset and tells the world, if any is held.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    if !matches!(event.kind, PlayerEventKind::DailyRefresh { .. }) {
        return;
    }

    let owner = event.player;
    let plays: Vec<u32> = records(world, owner).plays.into_keys().collect();
    if plays.is_empty() {
        return;
    }

    for play_id in plays {
        refresh_play(world, owner, play_id);
    }

    broadcast(world, owner);
}

/// Whether every search of the play's group waits for its reward or is finished.
pub fn play_finished(world: &World, owner: Entity, play_id: u32) -> bool {
    let Some(play) = held_play(world, owner, play_id) else {
        return false;
    };

    let data = data(world);
    let tables = data.exploration();
    let Some(row) = tables.region_searches.get(play_id) else {
        return false;
    };

    let searches: Vec<u32> = tables
        .region_search_conds
        .iter()
        .filter(|search| search.group_id == row.search_group_id)
        .map(|search| search.id)
        .collect();

    !searches.is_empty() && searches.iter().all(|&id| is_search_finished(&play, id))
}

/// Whether the search waits for its reward or is finished.
pub fn search_finished(world: &World, owner: Entity, play_id: u32, search_id: u32) -> bool {
    let play = held_play(world, owner, play_id);
    play.is_some_and(|play| is_search_finished(&play, search_id))
}

/// Restarts the ability check timer while any held play is not finished.
fn try_start_ability_check(world: &mut World, owner: Entity) {
    let plays: Vec<u32> = records(world, owner).plays.into_keys().collect();
    if plays.iter().all(|&id| play_finished(world, owner, id)) {
        return;
    }

    if let Some(&AbilityCheck(pending)) = world.get::<AbilityCheck>(owner) {
        cancel(world, pending);
    }

    let check = TimerSpec {
        clock: Clock::Wall,
        delay: ABILITY_CHECK,
        repeat: Repeat::Once,
        owner,
        callback: on_ability_check,
        payload: 0,
    };
    match schedule(world, check) {
        Ok(id) => {
            world.entity_mut(owner).insert(AbilityCheck(id));
        }
        Err(error) => warn!("region search ability check for {owner} not scheduled: {error}"),
    }
}

fn on_ability_check(world: &mut World, fired: Fired) {
    world.entity_mut(fired.owner).remove::<AbilityCheck>();

    refresh_ability_groups(world, fired.owner);
    try_start_ability_check(world, fired.owner);
}

/// Attaches or detaches each play's ability group, for each player of the world.
fn refresh_ability_groups(world: &mut World, owner: Entity) {
    let data = data(world);
    let rows = &data.exploration().region_searches;
    let plays: Vec<(String, Play)> = records(world, owner)
        .plays
        .into_iter()
        .filter_map(|(play_id, play)| {
            let row = rows.get(play_id)?;
            (!row.ability_group.is_empty()).then(|| (row.ability_group.clone(), play))
        })
        .collect();
    let players: Vec<(Uid, Entity)> = world.resource::<PlayerIndex>().iter().collect();

    for (uid, player) in players {
        for (ability_group, play) in &plays {
            let change = if in_search_region(world, player, play) {
                AbilityChange::Attach
            } else {
                AbilityChange::Detach
            };
            let ability_group = ability_group.clone();
            request(
                world,
                RegionSearchAbilityGroup { uid, ability_group, change },
            );
        }
    }
}

/// Whether the avatar is inside a started search's region.
///
/// A region without a usable row fails the whole check.
fn in_search_region(world: &World, player: Entity, play: &Play) -> bool {
    let Some(pos) = (reads(world).water_sprite_pos)(world, player) else {
        return false;
    };

    let data = data(world);
    let rows = &data.exploration().region_search_regions;

    let started = play.searches.values();
    let started = started.filter(|search| search.state == RegionSearchState::STARTED);
    for &region_id in started.flat_map(|search| search.regions.keys()) {
        let Some(row) = rows.get(region_id) else {
            debug!("region search region {region_id} has no row, the ability check fails");
            return false;
        };

        let [x, y, z, ..] = row.region_center[..] else {
            debug!("region search region {region_id} has no center, the ability check fails");
            return false;
        };

        if Vec3::new(x, y, z).xz().distance(pos.xz()) <= row.region_radius {
            return true;
        }
    }

    false
}

/// Takes the play's ability group off every player of the world.
fn drop_ability_group(world: &mut World, play_id: u32) {
    let data = data(world);
    let Some(row) = data.exploration().region_searches.get(play_id) else {
        return;
    };

    if row.ability_group.is_empty() {
        return;
    }

    let uids: Vec<Uid> = world
        .resource::<PlayerIndex>()
        .iter()
        .map(|(uid, _)| uid)
        .collect();
    for uid in uids {
        let ability_group = row.ability_group.clone();
        request(
            world,
            RegionSearchAbilityGroup { uid, ability_group, change: AbilityChange::Detach },
        );
    }
}

/// Sends the owner's plays to the player.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let notify = world_notify(world, player);
    send_to(world, player, notify);
}

/// Every held play with its searches.
pub fn world_notify(world: &World, owner: Entity) -> RegionSearchNotify {
    let held = records(world, owner);
    let search = |(&region_search_id, search): (&u32, &Search)| RegionSearch {
        region_search_id,
        progress: search.progress,
        is_entered: search.is_entered,
        state: search.state,
        ..RegionSearch::default()
    };
    let play = |(&id, play): (&u32, &Play)| RegionSearchInfo {
        region_search_list: play.searches.iter().map(search).collect(),
        id,
        is_entered: play.is_entered,
        ..RegionSearchInfo::default()
    };

    RegionSearchNotify {
        region_search_list: held.plays.iter().map(play).collect(),
        uid: world.get::<PlayerUid>(owner).map_or(0, |uid| uid.0.0),
        ..RegionSearchNotify::default()
    }
}

/// Starts each search not yet held once its conds hold.
fn refresh_play(world: &mut World, owner: Entity, play_id: u32) -> bool {
    let data = data(world);
    let tables = data.exploration();
    let Some(row) = tables.region_searches.get(play_id) else {
        return false;
    };
    let searches = tables.region_search_conds.iter();
    let group: Vec<&RegionSearchCondRow> = searches
        .filter(|search| search.group_id == row.search_group_id)
        .collect();

    let mut added = false;
    for search in group {
        let Some(play) = held_play(world, owner, play_id) else {
            return added;
        };

        if play.searches.contains_key(&search.id) || !conds_hold(world, owner, &play, search) {
            continue;
        }

        add_search(world, owner, play_id, row.revise_level, search);
        added = true;
    }

    added
}

/// Whether a search's conds hold, with `LOGIC_NONE` reading as `AND`.
fn conds_hold(world: &World, owner: Entity, play: &Play, search: &RegionSearchCondRow) -> bool {
    let activity_cond = reads(world).activity_cond;
    let holds: Vec<bool> = search
        .cond
        .iter()
        .map(|cond| match cond.cond_type {
            RegionSearchCondType::ActivityCond => match cond.param[..] {
                [activity, cond_id, ..] => activity_cond(world, owner, activity, cond_id),
                _ => false,
            },
            RegionSearchCondType::FinishSearch => cond
                .param
                .first()
                .is_some_and(|id| is_search_finished(play, *id)),
            RegionSearchCondType::None | RegionSearchCondType::Other => true,
        })
        .collect();

    let logic = match search.logic_type {
        LogicType::None => LogicType::And,
        logic => logic,
    };

    logic.eval(&holds)
}

/// Whether the search is finished, counting one waiting for its reward.
fn is_search_finished(play: &Play, search_id: u32) -> bool {
    play.searches.get(&search_id).is_some_and(|search| {
        matches!(
            search.state,
            RegionSearchState::FINISHED | RegionSearchState::WAIT_REWARD
        )
    })
}

/// Starts a search: each region with a row registers its oneoff groups, then draws.
fn add_search(
    world: &mut World,
    owner: Entity,
    play_id: u32,
    revise_id: u32,
    search: &RegionSearchCondRow,
) {
    let data = data(world);
    let tables = data.exploration();
    let revise_level = revise_level(tables, revise_id, world_level(world, owner));

    let mut started = Search {
        state: RegionSearchState::STARTED,
        ..Search::default()
    };
    for &region_id in &search.region_list {
        let Some(row) = tables.region_search_regions.get(region_id) else {
            warn!("region search {}: region {region_id} has no row", search.id);
            continue;
        };

        let groups = row.oneoff_group_list.clone();
        ask(world, owner, |uid| GroupRequest::Register {
            uid,
            groups,
            revise_level,
        });

        let recycle = draw_recycle(world, owner, &BTreeSet::new(), row, revise_level);
        let region = Region {
            oneoff: row.oneoff_group_list.iter().copied().collect(),
            recycle,
            recycle_progress: 0,
        };
        started.regions.insert(region_id, region);
    }

    update(world, owner, |held| {
        if let Some(play) = held.plays.get_mut(&play_id) {
            play.searches.insert(search.id, started);
        }
    });
}

/// A fresh draw of recycle groups, leaving out held ones near the avatar.
fn draw_recycle(
    world: &mut World,
    owner: Entity,
    held: &BTreeSet<GroupId>,
    row: &RegionSearchRegionRow,
    revise_level: u32,
) -> BTreeSet<GroupId> {
    let pool = recycle_pool(world, owner, held, row);
    let drawn = draw(world, pool, row.recycle_group_num);
    sync_recycle_groups(world, owner, held, &drawn, revise_level);

    drawn.into_iter().collect()
}

fn recycle_pool(
    world: &World,
    owner: Entity,
    held: &BTreeSet<GroupId>,
    row: &RegionSearchRegionRow,
) -> Vec<GroupId> {
    let reads = reads(world);
    let avatar = (reads.avatar_pos)(world, owner).unwrap_or_default();
    let near = |group: GroupId| {
        let place = (reads.group_place)(world, group);
        place.is_some_and(|(_, pos)| pos.xz().distance(avatar.xz()) <= NEAR_AVATAR_M)
    };

    let pool: Vec<GroupId> = row
        .recycle_group_list
        .iter()
        .copied()
        .filter(|group| !(held.contains(group) && near(*group)))
        .collect();

    if pool.is_empty() {
        return row.recycle_group_list.clone();
    }

    pool
}

/// Refreshes the groups kept, loads the new ones and unloads the held ones left over.
fn sync_recycle_groups(
    world: &mut World,
    owner: Entity,
    held: &BTreeSet<GroupId>,
    drawn: &[GroupId],
    revise_level: u32,
) {
    let mut left = held.clone();
    let mut fresh = Vec::new();
    for &group in drawn {
        if left.remove(&group) {
            ask(world, owner, |uid| GroupRequest::Refresh {
                uid,
                group,
                suite: 0,
            });
        } else {
            fresh.push(group);
        }
    }

    if !fresh.is_empty() {
        let groups = fresh.clone();
        ask(world, owner, |uid| GroupRequest::Unregister {
            uid,
            groups,
            force: true,
        });
        ask(world, owner, |uid| GroupRequest::Register {
            uid,
            groups: fresh,
            revise_level,
        });
    }

    if !left.is_empty() {
        ask(world, owner, |uid| GroupRequest::Unregister {
            uid,
            groups: left.into_iter().collect(),
            force: false,
        });
    }
}

/// `count` distinct picks, or the whole pool when it is smaller.
fn draw(world: &mut World, mut pool: Vec<GroupId>, count: u32) -> Vec<GroupId> {
    let take = pool.len().min(count as usize);
    let mut rng = world.resource_mut::<WorldRng>();
    for at in 0..take {
        let left = u32::try_from(pool.len() - at).unwrap_or(u32::MAX);
        let pick = at + rng.below(left) as usize;
        pool.swap(at, pick);
    }

    pool.truncate(take);

    pool
}

/// Lets go of every group the search held and returns them.
fn close_search(search: &mut Search) -> Vec<GroupId> {
    let groups = search_groups(search);
    for region in search.regions.values_mut() {
        region.oneoff.clear();
        region.recycle.clear();
    }

    groups
}

fn search_groups(search: &Search) -> Vec<GroupId> {
    let regions = search.regions.values();
    let groups = regions.flat_map(|region| region.oneoff.iter().chain(&region.recycle));

    groups.copied().collect()
}

/// The play's grow row at the owner's world level.
fn play_revise_level(
    world: &World,
    owner: Entity,
    tables: &ExplorationTables,
    play_id: u32,
) -> u32 {
    let revise_id = tables
        .region_searches
        .get(play_id)
        .map_or(0, |row| row.revise_level);
    revise_level(tables, revise_id, world_level(world, owner))
}

/// Whether the player is in their own world.
fn is_owner(world: &World, player: Entity) -> bool {
    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);
    uid == Some(world.resource::<WorldOwner>().uid)
}

fn world_level(world: &World, owner: Entity) -> u32 {
    world.get::<WorldLevel>(owner).map_or(0, |level| level.0)
}

fn ask(world: &mut World, owner: Entity, request_of: impl FnOnce(Uid) -> GroupRequest) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(owner) else {
        return;
    };
    request(world, request_of(uid));
}

/// Sends the owner's plays to every player in the world.
fn broadcast(world: &mut World, owner: Entity) {
    let notify = world_notify(world, owner);
    send(world, Recipient::World { except: None }, notify);
}

fn data(world: &World) -> Arc<ResourcePack> {
    world.resource::<GameData>().0.clone()
}

fn reads(world: &World) -> RegionSearchReads {
    world
        .get_resource::<RegionSearchReads>()
        .copied()
        .unwrap_or_default()
}

fn records(world: &World, owner: Entity) -> RegionSearches {
    world
        .get::<RegionSearches>(owner)
        .cloned()
        .unwrap_or_default()
}

fn held_play(world: &World, owner: Entity, play_id: u32) -> Option<Play> {
    world
        .get::<RegionSearches>(owner)?
        .plays
        .get(&play_id)
        .cloned()
}

fn put_play(world: &mut World, owner: Entity, play_id: u32, play: Play) {
    update(world, owner, |held| {
        held.plays.insert(play_id, play);
    });
}

fn update(world: &mut World, owner: Entity, change: impl FnOnce(&mut RegionSearches)) {
    let mut entity = world.entity_mut(owner);
    change(&mut entity.entry::<RegionSearches>().or_default().into_mut());
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{RegionSearchCondRow, RegionSearchRow, Table};

    use super::*;
    use crate::events::groups::GroupRequest;
    use crate::testing::*;

    fn search(id: u32, group_id: u32, region_list: Vec<u32>) -> RegionSearchCondRow {
        RegionSearchCondRow {
            id,
            group_id,
            region_list,
            ..RegionSearchCondRow::default()
        }
    }

    #[test]
    fn a_region_maps_to_the_plays_of_its_search_groups() {
        let plays = [(1001, 1), (1002, 2), (1003, 1)];
        let plays = plays.map(|(id, search_group_id)| RegionSearchRow {
            id,
            search_group_id,
            ..RegionSearchRow::default()
        });
        let searches = vec![
            search(1, 1, vec![3_102_001, 3_002_001]),
            search(2, 2, vec![3_002_001]),
            search(3, 3, vec![4_000_001]),
        ];
        let tables = ExplorationTables {
            region_searches: Table::from_rows("plays", plays.to_vec()).unwrap(),
            region_search_conds: Table::from_rows("searches", searches).unwrap(),
            ..ExplorationTables::default()
        };

        assert_eq!(
            plays_of_region(&tables, 3_102_001),
            BTreeSet::from([1001, 1003])
        );
        assert_eq!(
            plays_of_region(&tables, 3_002_001),
            BTreeSet::from([1001, 1002, 1003])
        );
        assert!(plays_of_region(&tables, 4_000_001).is_empty());
        assert!(plays_of_region(&tables, 7).is_empty());
    }

    fn held(harness: &Harness) -> RegionSearches {
        let held = harness.world.get::<RegionSearches>(harness.player);
        held.cloned().unwrap_or_default()
    }

    fn play(harness: &Harness) -> Play {
        held(harness).plays[&RS_PLAY].clone()
    }

    fn first_region(harness: &Harness) -> Region {
        play(harness).searches[&RS_FIRST].regions[&RS_FIRST_REGION].clone()
    }

    /// The cond met, the play opened, the requests and packets so far dropped.
    fn opened() -> Harness {
        let mut harness = Harness::new();
        harness.meet_activity_cond(RS_ACTIVITY, RS_COND);
        let player = harness.player;
        let world = &mut harness.world;
        assert!(open_play(world, player, RS_PLAY, RS_ACTIVITY, RS_SCHEDULE));
        harness.settle();
        harness.sent();
        harness.world.remove_resource::<Recorded<GroupRequest>>();

        harness
    }

    fn requests(harness: &Harness) -> Vec<GroupRequest> {
        harness.intents_of::<GroupRequest>()
    }

    fn registered(harness: &Harness) -> BTreeSet<GroupId> {
        let mut groups = BTreeSet::new();
        for request in requests(harness) {
            if let GroupRequest::Register { groups: list, .. } = request {
                groups.extend(list);
            }
        }

        groups
    }

    /// The group sets of each unregistration of the given kind, in order.
    fn unloads(harness: &Harness, forced: bool) -> Vec<BTreeSet<GroupId>> {
        let mut sets = Vec::new();
        for request in requests(harness) {
            if let GroupRequest::Unregister { groups, force, .. } = request
                && force == forced
            {
                sets.push(groups.into_iter().collect());
            }
        }

        sets
    }

    /// A fresh login with the cond met and the login's own requests dropped.
    fn met() -> Harness {
        let mut harness = Harness::new();
        harness.meet_activity_cond(RS_ACTIVITY, RS_COND);
        harness.world.remove_resource::<Recorded<GroupRequest>>();

        harness
    }

    fn progress(harness: &mut Harness, region: u32, add: u32) -> i32 {
        let player = harness.player;
        let code = add_search_progress(&mut harness.world, player, region, add);
        harness.settle();

        code
    }

    fn take(harness: &mut Harness, search_id: u32) -> TakeRegionSearchRewardRsp {
        let req = TakeRegionSearchRewardReq {
            search_id,
            id: RS_PLAY,
            ..TakeRegionSearchRewardReq::default()
        };
        let rsp = harness.call(on_take_reward, req);
        harness.settle();

        rsp
    }

    #[test]
    fn opening_a_play_starts_the_searches_whose_conds_hold_and_registers_their_groups() {
        let mut harness = met();
        let player = harness.player;

        let opened = open_play(
            &mut harness.world,
            player,
            RS_PLAY,
            RS_ACTIVITY,
            RS_SCHEDULE,
        );
        harness.settle();

        assert!(opened);
        let play = play(&harness);
        assert_eq!(
            (play.activity_id, play.schedule_id),
            (RS_ACTIVITY, RS_SCHEDULE)
        );
        assert_eq!(
            play.searches.keys().copied().collect::<Vec<_>>(),
            [RS_FIRST]
        );
        assert_eq!(play.searches[&RS_FIRST].state, RegionSearchState::STARTED);
        let region = first_region(&harness);
        assert_eq!(region.oneoff, BTreeSet::from(RS_ONEOFF));
        assert_eq!(region.recycle.len(), 2);
        assert!(
            region
                .recycle
                .iter()
                .all(|group| RS_RECYCLE.contains(group))
        );
        let mut expected = region.oneoff.clone();
        expected.extend(&region.recycle);
        assert_eq!(registered(&harness), expected);
        let first = requests(&harness)[0].clone();
        let oneoff = GroupRequest::Register {
            uid: UID,
            groups: RS_ONEOFF.to_vec(),
            revise_level: BLOSSOM_REVISE_LEVEL,
        };
        assert_eq!(first, oneoff);
        let notify = harness.sent_of::<RegionSearchNotify>();
        assert_eq!(notify.len(), 1);
        assert_eq!(notify[0].region_search_list[0].id, RS_PLAY);
    }

    #[test]
    fn a_play_held_or_without_a_row_is_refused() {
        let mut harness = opened();
        let player = harness.player;
        let world = &mut harness.world;

        assert!(!open_play(world, player, RS_PLAY, RS_ACTIVITY, RS_SCHEDULE));
        assert!(!open_play(
            world,
            player,
            RS_EMPTY_PLAY + 1,
            RS_ACTIVITY,
            RS_SCHEDULE
        ));
        assert_eq!(held(&harness).plays.len(), 1);
    }

    #[test]
    fn a_play_whose_activity_cond_fails_starts_no_search() {
        let mut harness = Harness::new();
        harness.world.remove_resource::<Recorded<GroupRequest>>();
        let player = harness.player;

        assert!(open_play(
            &mut harness.world,
            player,
            RS_PLAY,
            RS_ACTIVITY,
            RS_SCHEDULE
        ));
        harness.settle();

        assert!(play(&harness).searches.is_empty());
        assert!(requests(&harness).is_empty());
    }

    #[test]
    fn search_progress_finishes_a_search_into_its_reward_and_starts_the_next() {
        let mut harness = opened();
        let held_groups = {
            let region = first_region(&harness);
            let mut groups = region.oneoff;
            groups.extend(region.recycle);
            groups
        };

        assert_eq!(progress(&mut harness, RS_FIRST_REGION, 10), 0);
        assert_eq!(play(&harness).searches[&RS_FIRST].progress, 10);
        assert_eq!(progress(&mut harness, RS_FIRST_REGION, 5), 0);

        let play = play(&harness);
        let first = &play.searches[&RS_FIRST];
        assert_eq!(first.state, RegionSearchState::WAIT_REWARD);
        assert_eq!(first.regions[&RS_FIRST_REGION], Region::default());
        assert_eq!(play.searches[&RS_SECOND].state, RegionSearchState::STARTED);
        assert!(unloads(&harness, true).contains(&held_groups));
        assert!(registered(&harness).contains(&RS_SECOND_ONEOFF));
        assert_eq!(harness.sent_of::<RegionSearchNotify>().len(), 2);
    }

    #[test]
    fn search_progress_past_a_finished_search_adds_nothing_more() {
        let mut harness = opened();
        progress(&mut harness, RS_FIRST_REGION, RS_TOTAL);
        assert_eq!(progress(&mut harness, RS_FIRST_REGION, 3), 0);

        assert_eq!(play(&harness).searches[&RS_FIRST].progress, RS_TOTAL);
    }

    #[test]
    fn search_progress_without_a_play_answers_minus_one() {
        let mut harness = Harness::new();
        assert_eq!(progress(&mut harness, 7, 1), -1);
        assert_eq!(progress(&mut harness, RS_FIRST_REGION, 1), 0);
        assert!(held(&harness).plays.is_empty());
    }

    #[test]
    fn recycle_progress_redraws_the_recycle_groups_at_its_param() {
        let mut harness = opened();
        let player = harness.player;
        let before = first_region(&harness).recycle;

        let world = &mut harness.world;
        let code = add_recycle_progress(world, player, RS_FIRST_REGION, RS_RECYCLE_PARAM - 1);
        assert_eq!(code, 0);
        assert_eq!(
            first_region(&harness).recycle_progress,
            RS_RECYCLE_PARAM - 1
        );
        assert!(requests(&harness).is_empty());

        add_recycle_progress(&mut harness.world, player, RS_FIRST_REGION, 1);
        harness.settle();

        let region = first_region(&harness);
        assert_eq!(region.recycle_progress, 0);
        assert_eq!(region.recycle.len(), 2);
        assert!(!requests(&harness).is_empty());
        let kept: Vec<_> = before.intersection(&region.recycle).collect();
        for group in kept {
            let refresh = GroupRequest::Refresh { uid: UID, group: *group, suite: 0 };
            assert!(requests(&harness).contains(&refresh));
        }
        assert!(harness.sent_of::<RegionSearchNotify>().is_empty());
        assert_eq!(add_recycle_progress(&mut harness.world, player, 7, 1), -1);
    }

    #[test]
    fn recycle_progress_in_a_region_whose_row_is_gone_is_kept_without_a_draw() {
        let mut harness = opened();
        let player = harness.player;
        let before = first_region(&harness).recycle;
        harness.drop_region_search_regions();

        let world = &mut harness.world;
        let code = add_recycle_progress(world, player, RS_FIRST_REGION, RS_RECYCLE_PARAM);
        harness.settle();

        assert_eq!(code, 0);
        let region = first_region(&harness);
        assert_eq!(region.recycle_progress, RS_RECYCLE_PARAM);
        assert_eq!(region.recycle, before);
        assert!(requests(&harness).is_empty());
    }

    #[test]
    fn the_draw_skips_held_groups_near_the_avatar() {
        let mut harness = opened();
        let player = harness.player;
        let before = first_region(&harness).recycle;
        harness.move_avatar(Some(RS_RECYCLE_POS));

        add_recycle_progress(
            &mut harness.world,
            player,
            RS_FIRST_REGION,
            RS_RECYCLE_PARAM,
        );
        harness.settle();

        let all: BTreeSet<GroupId> = RS_RECYCLE.into();
        let rest: BTreeSet<GroupId> = all.difference(&before).copied().collect();
        assert_eq!(first_region(&harness).recycle, rest);
        assert_eq!(unloads(&harness, false), [before]);
    }

    #[test]
    fn entering_a_region_marks_its_play_and_searches_entered() {
        let mut harness = opened();
        let notify = RegionSearchChangeRegionNotify {
            region_id: RS_FIRST_REGION,
            ..RegionSearchChangeRegionNotify::default()
        };

        harness.call(on_change_region, notify.clone());
        harness.settle();

        let play = play(&harness);
        assert!(play.is_entered && play.searches[&RS_FIRST].is_entered);
        assert_eq!(harness.sent_of::<RegionSearchNotify>().len(), 1);
        harness.call(on_change_region, notify);
        assert!(harness.sent_of::<RegionSearchNotify>().is_empty());
    }

    #[test]
    fn taking_a_reward_pays_it_and_finishes_the_search() {
        let mut harness = opened();
        progress(&mut harness, RS_FIRST_REGION, RS_TOTAL);
        harness.sent();

        let rsp = take(&mut harness, RS_FIRST);

        assert_eq!((rsp.retcode, rsp.id, rsp.search_id), (0, RS_PLAY, RS_FIRST));
        assert_eq!(harness.count(GEM), RS_GEMS);
        let state = play(&harness).searches[&RS_FIRST].state;
        assert_eq!(state, RegionSearchState::FINISHED);
        assert_eq!(harness.sent_of::<RegionSearchNotify>().len(), 1);
    }

    #[test]
    fn taking_a_reward_refuses_a_missing_or_unready_search() {
        let mut harness = opened();

        let unready = take(&mut harness, RS_FIRST);
        let missing = take(&mut harness, RS_SECOND);

        assert_eq!(unready.retcode, Retcode::REGION_SEARCH_STATE_ERROR.0);
        assert_eq!(missing.retcode, Retcode::REGION_SEARCH_NO_SEARCH.0);
        let mut fresh = Harness::new();
        assert_eq!(take(&mut fresh, RS_FIRST).retcode, -1);
    }

    #[test]
    fn closing_a_play_unregisters_its_groups_and_drops_it() {
        let mut harness = opened();
        let player = harness.player;
        let region = first_region(&harness);
        let mut groups = region.oneoff;
        groups.extend(region.recycle);

        assert!(close_play(&mut harness.world, player, RS_PLAY));
        harness.settle();

        assert!(held(&harness).plays.is_empty());
        assert_eq!(requests(&harness).len(), 1);
        assert_eq!(unloads(&harness, true), [groups]);
        let notify = harness.sent_of::<RegionSearchNotify>();
        assert!(notify[0].region_search_list.is_empty());
        assert!(!close_play(&mut harness.world, player, RS_PLAY));
    }

    #[test]
    fn the_notify_lists_each_play_with_its_searches() {
        let mut harness = opened();
        progress(&mut harness, RS_FIRST_REGION, 4);

        let notify = world_notify(&harness.world, harness.player);

        let first = RegionSearch {
            region_search_id: RS_FIRST,
            progress: 4,
            state: RegionSearchState::STARTED,
            ..RegionSearch::default()
        };
        let info = RegionSearchInfo {
            region_search_list: vec![first],
            id: RS_PLAY,
            ..RegionSearchInfo::default()
        };
        assert_eq!(notify.region_search_list, [info]);
        assert_eq!(notify.uid, UID.0);
        let guest = harness.add_guest(Uid(UID.0 + 1));
        assert!(
            world_notify(&harness.world, guest)
                .region_search_list
                .is_empty()
        );
    }

    fn daily_refresh(harness: &mut Harness) {
        let refresh = PlayerEventKind::DailyRefresh { boundaries: 1 };
        open_shen_player_core::event::emit_player(&mut harness.world, harness.player, refresh);
        harness.settle();
    }

    #[test]
    fn a_daily_refresh_starts_a_search_whose_cond_now_holds_and_tells_the_world() {
        let mut harness = Harness::new();
        let player = harness.player;
        open_play(
            &mut harness.world,
            player,
            RS_PLAY,
            RS_ACTIVITY,
            RS_SCHEDULE,
        );
        harness.settle();
        harness.sent();
        harness.meet_activity_cond(RS_ACTIVITY, RS_COND);

        daily_refresh(&mut harness);

        assert!(play(&harness).searches.contains_key(&RS_FIRST));
        assert_eq!(harness.sent_of::<RegionSearchNotify>().len(), 1);
    }

    #[test]
    fn a_daily_refresh_without_a_play_sends_nothing() {
        let mut harness = opened();
        let player = harness.player;
        close_play(&mut harness.world, player, RS_PLAY);
        harness.settle();
        harness.sent();

        daily_refresh(&mut harness);

        assert!(harness.sent_of::<RegionSearchNotify>().is_empty());
    }

    #[test]
    fn login_registers_every_held_group_again() {
        let mut harness = opened();
        let region = first_region(&harness);
        let mut groups = region.oneoff;
        groups.extend(region.recycle);

        on_login(&mut harness.world, harness.player);
        harness.settle();

        assert_eq!(registered(&harness), groups);
    }

    fn take_waiting(harness: &mut Harness, search_id: u32) -> TakeRegionSearchRewardRsp {
        let player = harness.player;
        update(&mut harness.world, player, |held| {
            let play = held.plays.get_mut(&RS_PLAY).unwrap();
            play.searches.get_mut(&search_id).unwrap().state = RegionSearchState::WAIT_REWARD;
        });
        harness.sent();

        take(harness, search_id)
    }

    #[test]
    fn a_waiting_search_without_a_reward_finishes_but_answers_minus_one() {
        let mut harness = opened();
        progress(&mut harness, RS_FIRST_REGION, RS_TOTAL);
        let rewarded_gems = harness.count(GEM);

        let rsp = take_waiting(&mut harness, RS_SECOND);

        assert_eq!(rsp.retcode, Retcode::FAIL.0);
        let state = play(&harness).searches[&RS_SECOND].state;
        assert_eq!(state, RegionSearchState::FINISHED);
        assert_eq!(harness.count(GEM), rewarded_gems);
        assert!(harness.sent_of::<RegionSearchNotify>().is_empty());
    }

    #[test]
    fn login_registers_no_group_of_a_play_whose_row_is_gone() {
        let mut harness = opened();
        let player = harness.player;
        update(&mut harness.world, player, |held| {
            let play = held.plays.remove(&RS_PLAY).unwrap();
            held.plays.insert(RS_EMPTY_PLAY + 1, play);
        });

        on_login(&mut harness.world, player);
        harness.settle();

        assert!(registered(&harness).is_empty());
    }

    #[test]
    fn finishing_a_search_announces_it_once() {
        let mut harness = opened();

        progress(&mut harness, RS_FIRST_REGION, RS_TOTAL);
        progress(&mut harness, RS_FIRST_REGION, 1);

        let finished = RegionSearchFinished { uid: UID, play_id: RS_PLAY, search_id: RS_FIRST };
        assert_eq!(harness.events_of::<RegionSearchFinished>(), [finished]);
    }

    #[test]
    fn a_play_finishes_once_every_search_of_its_group_has() {
        let mut harness = opened();
        let finished = |harness: &Harness| {
            let world = &harness.world;
            let player = harness.player;
            (
                search_finished(world, player, RS_PLAY, RS_FIRST),
                play_finished(world, player, RS_PLAY),
            )
        };
        assert_eq!(finished(&harness), (false, false));

        progress(&mut harness, RS_FIRST_REGION, RS_TOTAL);
        assert_eq!(finished(&harness), (true, false));
        progress(&mut harness, RS_SECOND_REGION, RS_TOTAL);
        assert_eq!(finished(&harness), (true, true));

        let player = harness.player;
        open_play(&mut harness.world, player, RS_EMPTY_PLAY, RS_ACTIVITY, 0);
        let world = &harness.world;
        assert!(!play_finished(world, player, RS_EMPTY_PLAY));
        assert!(!search_finished(world, player, RS_EMPTY_PLAY + 1, RS_FIRST));
    }

    fn open_change(play_id: u32, replaces: Option<u32>) -> PlayChange {
        PlayChange::Open {
            play_id,
            activity_id: RS_ACTIVITY,
            schedule_id: RS_SCHEDULE,
            replaces,
        }
    }

    fn held_ids(harness: &Harness) -> Vec<u32> {
        held(harness).plays.into_keys().collect()
    }

    #[test]
    fn an_open_closes_the_play_it_replaces_only_once_it_opens() {
        let mut harness = met();
        let player = harness.player;
        open_play(&mut harness.world, player, RS_EMPTY_PLAY, RS_ACTIVITY, 0);

        let replacing = open_change(RS_PLAY, Some(RS_EMPTY_PLAY));
        assert!(change(&mut harness.world, player, replacing));
        assert_eq!(held_ids(&harness), [RS_PLAY]);

        open_play(&mut harness.world, player, RS_EMPTY_PLAY, RS_ACTIVITY, 0);
        assert!(!change(&mut harness.world, player, replacing));
        assert_eq!(held_ids(&harness), [RS_PLAY, RS_EMPTY_PLAY]);
    }

    #[test]
    fn a_guests_changes_wait_for_its_own_world() {
        let mut harness = met();
        let guest = harness.add_guest(Uid(UID.0 + 1));
        let world = &mut harness.world;

        assert!(change(world, guest, open_change(RS_PLAY, None)));
        assert!(change(world, guest, PlayChange::Close { play_id: RS_PLAY }));
        assert!(change(world, guest, open_change(RS_PLAY, None)));
        harness.settle();

        let guest_plays = harness.world.get::<RegionSearches>(guest);
        assert!(guest_plays.is_none_or(|held| held.plays.is_empty()));
        assert!(requests(&harness).is_empty());
        assert!(harness.sent_of::<RegionSearchNotify>().is_empty());
        let waiting = harness.world.get::<PendingChanges>(guest).cloned().unwrap();
        assert_eq!(waiting.0.len(), 3);

        let player = harness.player;
        harness.world.entity_mut(player).insert(waiting);
        harness.relogin();

        assert_eq!(held_ids(&harness), [RS_PLAY]);
        assert!(play(&harness).searches.contains_key(&RS_FIRST));
        let left = harness.world.get::<PendingChanges>(player);
        assert!(left.is_none_or(|left| left.0.is_empty()));
    }

    const GUEST: Uid = Uid(UID.0 + 1);
    /// 100 m off the first region's center on the plane, far above it: height is ignored.
    const IN_FIRST: Vec3 = Vec3::new(
        RS_RECYCLE_POS.x + 100.0,
        RS_RECYCLE_POS.y + 400.0,
        RS_RECYCLE_POS.z,
    );
    const OUTSIDE: Vec3 = Vec3::new(
        RS_RECYCLE_POS.x + RS_FIRST_RADIUS + 1.0,
        RS_RECYCLE_POS.y,
        RS_RECYCLE_POS.z,
    );

    fn tick(harness: &mut Harness) {
        let now = harness.world.resource::<WallClock>().now();
        harness.advance_to(now.0 + 3_000);
    }

    /// The ability changes asked since the last call, by uid, then dropped.
    fn abilities(harness: &mut Harness) -> Vec<(Uid, AbilityChange)> {
        let intents = harness.intents_of::<RegionSearchAbilityGroup>();
        let mut asked: Vec<(Uid, AbilityChange)> = intents
            .into_iter()
            .inspect(|intent| assert_eq!(intent.ability_group, RS_ABILITY))
            .map(|intent| (intent.uid, intent.change))
            .collect();
        harness
            .world
            .remove_resource::<Recorded<RegionSearchAbilityGroup>>();

        asked.sort_by_key(|(uid, _)| uid.0);

        asked
    }

    #[test]
    fn the_ability_group_goes_on_inside_a_started_searchs_region_and_off_outside() {
        let mut harness = opened();
        harness.add_guest(GUEST);
        harness.hold_water_sprite(Some(IN_FIRST));

        tick(&mut harness);
        let on = [(UID, AbilityChange::Attach), (GUEST, AbilityChange::Attach)];
        assert_eq!(abilities(&mut harness), on);

        harness.hold_water_sprite(Some(OUTSIDE));
        tick(&mut harness);
        let off = [(UID, AbilityChange::Detach), (GUEST, AbilityChange::Detach)];
        assert_eq!(abilities(&mut harness), off);
    }

    #[test]
    fn without_the_water_sprite_the_ability_group_comes_off() {
        let mut harness = opened();
        harness.hold_water_sprite(None);
        tick(&mut harness);

        assert_eq!(abilities(&mut harness), [(UID, AbilityChange::Detach)]);
    }

    #[test]
    fn a_region_without_a_row_fails_the_ability_check() {
        let mut harness = opened();
        harness.hold_water_sprite(Some(IN_FIRST));
        harness.drop_region_search_regions();

        tick(&mut harness);

        assert_eq!(abilities(&mut harness), [(UID, AbilityChange::Detach)]);
    }

    #[test]
    fn only_a_started_searchs_regions_hold_the_ability_group() {
        let mut harness = opened();
        progress(&mut harness, RS_FIRST_REGION, RS_TOTAL);
        harness.hold_water_sprite(Some(IN_FIRST));

        tick(&mut harness);
        assert_eq!(abilities(&mut harness), [(UID, AbilityChange::Detach)]);

        harness.hold_water_sprite(Some(RS_SECOND_CENTER));
        tick(&mut harness);
        assert_eq!(abilities(&mut harness), [(UID, AbilityChange::Attach)]);
    }

    #[test]
    fn the_ability_check_reruns_every_3_s_while_a_play_is_ongoing() {
        let mut harness = opened();
        harness.hold_water_sprite(Some(IN_FIRST));
        let now = harness.world.resource::<WallClock>().now().0;

        harness.advance_to(now + 2_999);
        assert!(abilities(&mut harness).is_empty());
        harness.advance_to(now + 3_000);
        assert_eq!(abilities(&mut harness), [(UID, AbilityChange::Attach)]);
        harness.advance_to(now + 6_000);
        assert_eq!(abilities(&mut harness), [(UID, AbilityChange::Attach)]);
    }

    #[test]
    fn a_finished_play_stops_the_ability_check() {
        let mut harness = opened();
        progress(&mut harness, RS_FIRST_REGION, RS_TOTAL);
        progress(&mut harness, RS_SECOND_REGION, RS_TOTAL);
        let player = harness.player;
        assert!(play_finished(&harness.world, player, RS_PLAY));

        tick(&mut harness);
        abilities(&mut harness);
        tick(&mut harness);

        assert!(abilities(&mut harness).is_empty());
    }

    #[test]
    fn closing_a_play_takes_its_ability_group_off_every_player() {
        let mut harness = opened();
        harness.add_guest(GUEST);
        let player = harness.player;

        assert!(close_play(&mut harness.world, player, RS_PLAY));
        harness.settle();

        let off = [(UID, AbilityChange::Detach), (GUEST, AbilityChange::Detach)];
        assert_eq!(abilities(&mut harness), off);
    }

    #[test]
    fn entering_a_region_runs_the_ability_check() {
        let mut harness = opened();
        harness.hold_water_sprite(Some(IN_FIRST));
        let notify = RegionSearchChangeRegionNotify {
            region_id: RS_FIRST_REGION,
            ..RegionSearchChangeRegionNotify::default()
        };

        harness.call(on_change_region, notify);
        harness.settle();

        assert_eq!(abilities(&mut harness), [(UID, AbilityChange::Attach)]);
    }

    #[test]
    fn a_login_with_a_held_play_starts_the_ability_check() {
        let held = held(&opened());
        let mut harness = Harness::new();
        let player = harness.player;
        harness.world.entity_mut(player).insert(held);
        harness.hold_water_sprite(Some(IN_FIRST));

        harness.relogin();
        tick(&mut harness);

        assert_eq!(abilities(&mut harness), [(UID, AbilityChange::Attach)]);
    }
}
