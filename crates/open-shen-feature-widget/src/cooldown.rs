//! `Cooldowns` by cooldown group.

use std::collections::BTreeMap;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{WidgetCoolDownData, WidgetCoolDownNotify};
use open_shen_resources::WidgetTables;
use open_shen_types::{ItemId, PermissionNode, PermissionSet, Retcode, UnixMillis};
use tracing::debug;

use crate::config::{CdGroupId, WidgetConfig};
use crate::kind::WidgetKind;
use crate::send_to;
use crate::state::WidgetState;

/// Lets `is_force_ignore_cd` skip the cooldown check.
pub const IGNORE_CD_NODE: &str = "testing.widget.ignore_cd";

/// Defaults for a group with no config row.
const DEFAULT_SUCCESS: Duration = Duration::from_secs(60);
const DEFAULT_FAIL: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UseOutcome {
    Success,
    Fail,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CooldownEntry {
    /// Player game time instead of wall time for an `isUnderTimeScale` group, see `now_of`.
    pub last_use: UnixMillis,
    pub outcome: UseOutcome,
}

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Cooldowns {
    pub groups: BTreeMap<CdGroupId, CooldownEntry>,
}

pub fn duration(tables: &WidgetTables, group: CdGroupId, outcome: UseOutcome) -> Duration {
    let Some(row) = tables.cd_group(group.0) else {
        return match outcome {
            UseOutcome::Success => DEFAULT_SUCCESS,
            UseOutcome::Fail => DEFAULT_FAIL,
        };
    };

    let seconds = match outcome {
        UseOutcome::Success => row.success_s,
        UseOutcome::Fail => row.fail_s,
    };

    Duration::from_secs_f32(seconds.max(0.0))
}

/// `None` for a group never used.
pub fn ready_at(cd: &Cooldowns, tables: &WidgetTables, group: CdGroupId) -> Option<UnixMillis> {
    let entry = cd.groups.get(&group)?;
    let length = duration(tables, group, entry.outcome).as_millis() as u64;

    Some(UnixMillis(entry.last_use.0 + length))
}

/// Now on the wall clock and on the player's game time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clocks {
    pub wall: UnixMillis,
    pub game: UnixMillis,
}

impl Clocks {
    pub fn of(world: &World, player: Entity) -> Self {
        let game = world
            .get::<PausableClock>(player)
            .map_or(0, PausableClock::now_ms);
        Self {
            wall: world.resource::<WallClock>().now(),
            game: UnixMillis(game),
        }
    }

    /// The player time in ms for a time-scaled group, which the 7.2 client reads so.
    pub fn for_group(self, tables: &WidgetTables, group: CdGroupId) -> UnixMillis {
        if is_scaled(tables, group) {
            self.game
        } else {
            self.wall
        }
    }
}

fn is_scaled(tables: &WidgetTables, group: CdGroupId) -> bool {
    tables
        .cd_group(group.0)
        .is_some_and(|row| row.is_under_time_scale)
}

pub fn now_of(
    world: &World,
    player: Entity,
    tables: &WidgetTables,
    group: CdGroupId,
) -> UnixMillis {
    Clocks::of(world, player).for_group(tables, group)
}

/// A group with no config row is `NOT_FOUND_CONFIG`.
pub fn check(
    cd: &Cooldowns,
    tables: &WidgetTables,
    group: CdGroupId,
    now: UnixMillis,
) -> Result<(), Retcode> {
    if tables.cd_group(group.0).is_none() {
        return Err(Retcode::NOT_FOUND_CONFIG);
    }
    match ready_at(cd, tables, group) {
        Some(ready) if now < ready => Err(Retcode::ITEM_IN_COOLDOWN),
        _ => Ok(()),
    }
}

/// A use stamped after its clock's now (a rewind, or a wall stamp on a game time group) restarts.
pub fn settle(cd: &mut Cooldowns, state: &mut WidgetState, tables: &WidgetTables, clocks: Clocks) {
    for (&group, entry) in cd.groups.iter_mut() {
        entry.last_use = entry.last_use.min(clocks.for_group(tables, group));
    }
    for last_use in [&mut state.last_anchor_use, &mut state.last_bonfire_use] {
        *last_use = last_use.map(|at| at.min(clocks.wall));
    }
}

/// `settle` at each login, since a lowered offset takes the world's clock back too.
pub fn settle_player(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let clocks = Clocks::of(world, player);
    let mut entity = world.entity_mut(player);
    let cooldowns = entity.get::<Cooldowns>().cloned().unwrap_or_default();
    let state = entity.get::<WidgetState>().cloned().unwrap_or_default();

    let (mut settled_cd, mut settled_state) = (cooldowns.clone(), state.clone());
    settle(&mut settled_cd, &mut settled_state, data.widget(), clocks);
    if (&settled_cd, &settled_state) != (&cooldowns, &state) {
        entity.insert((settled_cd, settled_state));
    }
}

/// Wall stamps keep the cooldown they had left.
///
/// A game time group's clock was rewound already.
pub(crate) fn on_clock_rewound(world: &mut World, rewound: &WallClockRewound) {
    let mut states = world.query::<&mut WidgetState>();
    for mut state in states.iter_mut(world) {
        if let Some(at) = state.last_bonfire_use {
            state.last_bonfire_use = Some(at.saturating_sub(rewound.back));
        }
    }

    let data = world.resource::<GameData>().0.clone();
    let mut players = world.query::<(Entity, &mut Cooldowns)>();
    let mut moved = Vec::new();
    for (player, mut cd) in players.iter_mut(world) {
        if cd.groups.is_empty() {
            continue;
        }

        let groups = rewind(&mut cd, data.widget(), rewound.back);
        let list: Vec<_> = groups
            .into_iter()
            .filter_map(|group| to_client(&cd, data.widget(), group))
            .collect();
        if !list.is_empty() {
            moved.push((player, list));
        }
    }

    for (player, list) in moved {
        let notify = WidgetCoolDownNotify {
            group_cool_down_data_list: list,
            ..WidgetCoolDownNotify::default()
        };
        send_to(world, player, notify);
    }
}

/// Moves every wall group's use back by `back`.
///
/// Returns the groups moved.
fn rewind(cd: &mut Cooldowns, tables: &WidgetTables, back: Duration) -> Vec<CdGroupId> {
    let mut moved = Vec::new();
    for (&group, entry) in cd.groups.iter_mut() {
        if !is_scaled(tables, group) {
            entry.last_use = entry.last_use.saturating_sub(back);
            moved.push(group);
        }
    }

    moved
}

pub fn start(cd: &mut Cooldowns, group: CdGroupId, now: UnixMillis, outcome: UseOutcome) {
    let entry = CooldownEntry { last_use: now, outcome };
    cd.groups.insert(group, entry);
}

/// The flag counts only for a holder of `IGNORE_CD_NODE`.
///
/// Anyone else's is logged and dropped.
pub fn may_ignore(requested: bool, permissions: &PermissionSet) -> bool {
    if !requested {
        return false;
    }

    let node = PermissionNode::parse(IGNORE_CD_NODE).expect("the ignore cd node is valid");
    let allowed = permissions.allows(&node);
    if !allowed {
        debug!("is_force_ignore_cd without {IGNORE_CD_NODE}, ignored");
    }

    allowed
}

pub(crate) fn to_client(
    cd: &Cooldowns,
    tables: &WidgetTables,
    group: CdGroupId,
) -> Option<WidgetCoolDownData> {
    let entry = cd.groups.get(&group)?;
    let ready = ready_at(cd, tables, group)?;

    Some(WidgetCoolDownData {
        id: group.0,
        cool_down_time: ready.0,
        is_success: entry.outcome == UseOutcome::Success,
        ..WidgetCoolDownData::default()
    })
}

pub(crate) fn all_to_client(cd: &Cooldowns, tables: &WidgetTables) -> Vec<WidgetCoolDownData> {
    let groups = cd.groups.keys();
    groups
        .filter_map(|&group| to_client(cd, tables, group))
        .collect()
}

/// Starts the group and sends it alone.
pub fn start_and_notify(world: &mut World, player: Entity, group: CdGroupId, outcome: UseOutcome) {
    let data = world.resource::<GameData>().0.clone();
    let now = now_of(world, player, data.widget(), group);
    let mut entity = world.entity_mut(player);
    let mut cooldowns = entity.entry::<Cooldowns>().or_default().into_mut();
    start(&mut cooldowns, group, now, outcome);

    let Some(entry) = to_client(&cooldowns, data.widget(), group) else {
        return;
    };

    let notify = WidgetCoolDownNotify {
        group_cool_down_data_list: vec![entry],
        ..WidgetCoolDownNotify::default()
    };

    send_to(world, player, notify);
}

/// Drops every group, anchor and bonfire cooldown.
///
/// Returns how many groups were cooling.
pub fn clear(world: &mut World, player: Entity) -> usize {
    let mut entity = world.entity_mut(player);
    let groups = entity
        .get_mut::<Cooldowns>()
        .map(|mut cd| std::mem::take(&mut cd.groups))
        .unwrap_or_default();
    if let Some(mut state) = entity.get_mut::<WidgetState>() {
        state.last_anchor_use = None;
        state.last_bonfire_use = None;
    }

    // Time 0 is ready, as the ignore-cd notify sends it.
    let ready = groups.iter().map(|(group, entry)| WidgetCoolDownData {
        id: group.0,
        cool_down_time: 0,
        is_success: entry.outcome == UseOutcome::Success,
        ..WidgetCoolDownData::default()
    });

    let notify = WidgetCoolDownNotify {
        group_cool_down_data_list: ready.collect(),
        ..WidgetCoolDownNotify::default()
    };

    if !notify.group_cool_down_data_list.is_empty() {
        send_to(world, player, notify);
    }

    crate::anchor::notify(world, player);

    groups.len()
}

/// `NOT_FOUND_CONFIG` unless the widget detects.
pub fn set_detector_result(
    world: &mut World,
    player: Entity,
    material: ItemId,
    outcome: UseOutcome,
) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let config = WidgetConfig::find(&data, material)
        .filter(|config| config.kind == Some(WidgetKind::ClientDetector))
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    start_and_notify(world, player, config.group, outcome);

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_resources::CdGroupRow;

    use super::*;
    use crate::testing::{
        CAPTURE_SHARED_GROUP, CLIENT_DETECTOR, CLIENT_DETECTOR_GROUP, DETECTOR, Harness,
        NOW as LOGIN, PLAIN, UNRESOLVED,
    };

    const GROUP: CdGroupId = CdGroupId(1);
    const NOW: UnixMillis = UnixMillis(1_000_000);

    fn tables() -> WidgetTables {
        let mut tables = WidgetTables::default();
        let detector = CdGroupRow {
            success_s: 300.0,
            fail_s: 5.0,
            is_under_time_scale: false,
        };
        tables.cd_groups.insert(GROUP.0, detector);

        tables
    }

    fn at(offset: Duration) -> UnixMillis {
        UnixMillis(NOW.0 + offset.as_millis() as u64)
    }

    fn wall_clocks(wall: UnixMillis) -> Clocks {
        Clocks { wall, game: UnixMillis(0) }
    }

    #[test]
    fn a_group_cooldown_blocks_every_widget_of_the_group() {
        let tables = tables();
        let mut cooldowns = Cooldowns::default();

        start(&mut cooldowns, GROUP, NOW, UseOutcome::Success);

        let blocked = check(&cooldowns, &tables, GROUP, at(Duration::from_secs(299)));
        let ready = check(&cooldowns, &tables, GROUP, at(Duration::from_secs(300)));
        assert_eq!(blocked, Err(Retcode::ITEM_IN_COOLDOWN));
        assert_eq!(ready, Ok(()));
    }

    #[test]
    fn a_failed_detection_uses_the_fail_cooldown() {
        let tables = tables();
        let mut cooldowns = Cooldowns::default();

        start(&mut cooldowns, GROUP, NOW, UseOutcome::Fail);

        assert_eq!(
            ready_at(&cooldowns, &tables, GROUP),
            Some(at(Duration::from_secs(5)))
        );
        let data = to_client(&cooldowns, &tables, GROUP).unwrap();
        assert_eq!((data.id, data.cool_down_time), (1, NOW.0 + 5000));
        assert!(!data.is_success);
    }

    #[test]
    fn a_use_stamped_on_a_clock_later_rewound_lasts_no_longer_than_its_group() {
        let tables = tables();
        let mut cooldowns = Cooldowns::default();
        let mut state = WidgetState::default();
        let moved = at(Duration::from_secs(8 * 3600));
        start(&mut cooldowns, GROUP, moved, UseOutcome::Success);
        state.last_anchor_use = Some(moved);
        state.last_bonfire_use = Some(moved);

        settle(&mut cooldowns, &mut state, &tables, wall_clocks(NOW));

        let ready = at(Duration::from_secs(300));
        assert_eq!(ready_at(&cooldowns, &tables, GROUP), Some(ready));

        let blocked = check(&cooldowns, &tables, GROUP, at(Duration::from_secs(299)));
        assert_eq!(blocked, Err(Retcode::ITEM_IN_COOLDOWN));
        assert_eq!(check(&cooldowns, &tables, GROUP, ready), Ok(()));

        let uses = (state.last_anchor_use, state.last_bonfire_use);
        assert_eq!(uses, (Some(NOW), Some(NOW)));
    }

    #[test]
    fn settling_keeps_a_use_stamped_before_now() {
        let mut cd = Cooldowns::default();
        let mut state = WidgetState {
            last_anchor_use: Some(NOW),
            ..WidgetState::default()
        };

        start(&mut cd, GROUP, NOW, UseOutcome::Fail);
        let before = (cd.clone(), state.clone());
        let later = wall_clocks(at(Duration::from_secs(60)));

        settle(&mut cd, &mut state, &tables(), later);

        assert_eq!((cd, state), before);
    }

    #[test]
    fn settling_a_player_keeps_the_clamped_uses() {
        let mut harness = Harness::new();
        let player = harness.player;
        let group = CdGroupId(CLIENT_DETECTOR_GROUP);
        let moved = UnixMillis(LOGIN.0 + 8 * 3_600_000);
        let mut cd = Cooldowns::default();
        start(&mut cd, group, moved, UseOutcome::Fail);
        harness.world.entity_mut(player).insert(cd);

        settle_player(&mut harness.world, player);

        let cd = harness.world.get::<Cooldowns>(player).unwrap();
        assert_eq!(cd.groups[&group].last_use, LOGIN);
    }

    #[test]
    fn a_relog_after_a_rewind_restarts_a_later_stamped_use_at_now() {
        let mut harness = Harness::new();
        let player = harness.player;
        let group = CdGroupId(CLIENT_DETECTOR_GROUP);
        let moved = UnixMillis(LOGIN.0 + 8 * 3_600_000);
        let mut cd = Cooldowns::default();
        start(&mut cd, group, moved, UseOutcome::Success);
        harness.world.entity_mut(player).insert(cd);

        harness.login();

        let cd = harness.world.get::<Cooldowns>(player).unwrap();
        assert_eq!(cd.groups[&group].last_use, LOGIN);
    }

    #[test]
    fn a_clock_set_back_keeps_a_wall_group_its_remaining_cooldown_and_resends_it() {
        let mut harness = Harness::new();
        let player = harness.player;
        let wall = CdGroupId(CLIENT_DETECTOR_GROUP);
        let scaled = CdGroupId(CAPTURE_SHARED_GROUP);
        let game_use = UnixMillis(5_000);
        let mut cd = Cooldowns::default();
        start(&mut cd, wall, LOGIN, UseOutcome::Success);
        start(&mut cd, scaled, game_use, UseOutcome::Success);

        let state = WidgetState {
            last_bonfire_use: Some(LOGIN),
            ..WidgetState::default()
        };

        harness.world.entity_mut(player).insert((cd, state));
        let moved = LOGIN.saturating_sub(Duration::from_secs(3600));

        rewind_wall_clock(&mut harness.world, moved);
        harness.settle();

        let cd = harness.world.get::<Cooldowns>(player).unwrap();
        assert_eq!(cd.groups[&wall].last_use, moved);
        assert_eq!(cd.groups[&scaled].last_use, game_use);
        assert_eq!(harness.state().last_bonfire_use, Some(moved));

        let [notify] = harness
            .sent_of::<WidgetCoolDownNotify>()
            .try_into()
            .unwrap();
        let [data] = notify.group_cool_down_data_list.try_into().unwrap();
        assert_eq!((data.id, data.cool_down_time), (wall.0, moved.0 + 30_000));
    }

    #[test]
    fn a_wall_stamped_use_of_a_game_time_group_restarts_at_the_game_time() {
        let mut tables = tables();
        let scaled = CdGroupId(23);
        let row = CdGroupRow {
            success_s: 10.0,
            fail_s: 0.0,
            is_under_time_scale: true,
        };

        tables.cd_groups.insert(scaled.0, row);
        let clocks = Clocks {
            wall: UnixMillis(1_795_530_300_000),
            game: UnixMillis(1_470_639_000),
        };

        let mut cooldowns = Cooldowns::default();
        start(
            &mut cooldowns,
            scaled,
            UnixMillis(1_795_525_629_328),
            UseOutcome::Success,
        );
        start(
            &mut cooldowns,
            GROUP,
            UnixMillis(1_795_525_629_328),
            UseOutcome::Success,
        );
        let before = cooldowns.groups[&GROUP];

        settle(&mut cooldowns, &mut WidgetState::default(), &tables, clocks);

        assert_eq!(cooldowns.groups[&scaled].last_use, clocks.game);
        assert_eq!(cooldowns.groups[&GROUP], before);
        let ten_seconds_on = UnixMillis(clocks.game.0 + 10_000);
        assert_eq!(check(&cooldowns, &tables, scaled, ten_seconds_on), Ok(()));
    }

    #[test]
    fn a_relog_settles_a_game_time_group_on_the_player_time() {
        const PLAYER_TIME_MS: u64 = 1_470_639_000;

        let mut harness = Harness::new();
        let player = harness.player;
        let scaled = CdGroupId(CAPTURE_SHARED_GROUP);
        let mut cd = Cooldowns::default();
        start(&mut cd, scaled, LOGIN, UseOutcome::Success);

        let clock = PausableClock::new(PLAYER_TIME_MS, LOGIN);
        harness.world.entity_mut(player).insert((cd, clock));

        harness.login();

        let cd = harness.world.get::<Cooldowns>(player).unwrap();
        assert_eq!(cd.groups[&scaled].last_use, UnixMillis(PLAYER_TIME_MS));
    }

    #[test]
    fn clearing_drops_every_cooldown_and_sends_each_group_ready() {
        let mut harness = Harness::new();
        let group = CdGroupId(CLIENT_DETECTOR_GROUP);
        let player = harness.player;
        let detected = set_detector_result(
            &mut harness.world,
            player,
            CLIENT_DETECTOR,
            UseOutcome::Success,
        );
        detected.unwrap();

        let mut entity = harness.world.entity_mut(player);
        let mut state = entity.entry::<WidgetState>().or_default().into_mut();
        state.last_anchor_use = Some(LOGIN);
        state.last_bonfire_use = Some(LOGIN);
        harness.sent_of::<WidgetCoolDownNotify>();

        let cleared = clear(&mut harness.world, player);

        assert_eq!(cleared, 1);

        let cooldowns = harness.world.get::<Cooldowns>(player).unwrap();
        assert!(cooldowns.groups.is_empty());

        let state = harness.world.get::<WidgetState>(player).unwrap();
        let uses = (state.last_anchor_use, state.last_bonfire_use);
        assert_eq!(uses, (None, None));

        let [notify] = harness
            .sent_of::<WidgetCoolDownNotify>()
            .try_into()
            .unwrap();
        let [data] = notify.group_cool_down_data_list.try_into().unwrap();
        assert_eq!((data.id, data.cool_down_time), (group.0, 0));
    }

    #[test]
    fn a_group_without_a_config_row_is_not_found() {
        let tables = tables();
        let unknown = CdGroupId(99);

        let checked = check(&Cooldowns::default(), &tables, unknown, NOW);

        assert_eq!(checked, Err(Retcode::NOT_FOUND_CONFIG));
        assert_eq!(
            duration(&tables, unknown, UseOutcome::Success),
            DEFAULT_SUCCESS
        );
        assert_eq!(duration(&tables, unknown, UseOutcome::Fail), DEFAULT_FAIL);
    }

    #[test]
    fn a_detector_result_starts_the_detector_group_with_its_outcome() {
        let mut harness = Harness::new();

        let result = set_detector_result(
            &mut harness.world,
            harness.player,
            CLIENT_DETECTOR,
            UseOutcome::Fail,
        );

        assert_eq!(result, Ok(()));

        let group = CdGroupId(CLIENT_DETECTOR_GROUP);
        let cooldowns = harness.world.get::<Cooldowns>(harness.player).unwrap();
        let entry = cooldowns.groups[&group];
        assert_eq!((entry.last_use, entry.outcome), (LOGIN, UseOutcome::Fail));

        let [notify] = harness
            .sent_of::<WidgetCoolDownNotify>()
            .try_into()
            .unwrap();
        let [data] = notify.group_cool_down_data_list.try_into().unwrap();
        assert_eq!((data.id, data.cool_down_time), (group.0, LOGIN.0 + 5_000));
        assert!(!data.is_success);
    }

    #[test]
    fn a_detector_result_for_a_widget_that_is_no_detector_is_not_found() {
        let mut harness = Harness::new();

        for material in [DETECTOR, PLAIN, UNRESOLVED] {
            let result = set_detector_result(
                &mut harness.world,
                harness.player,
                material,
                UseOutcome::Success,
            );
            assert_eq!(result, Err(Retcode::NOT_FOUND_CONFIG), "{material:?}");
        }

        let cooldowns = harness.world.get::<Cooldowns>(harness.player);
        assert!(cooldowns.is_none_or(|cooldowns| cooldowns.groups.is_empty()));
        assert!(harness.sent_of::<WidgetCoolDownNotify>().is_empty());
    }

    #[test]
    fn force_ignore_cd_is_ignored_without_the_testing_node() {
        let held = PermissionSet::parse("command.heal").unwrap();
        assert!(!may_ignore(true, &held));
        assert!(!may_ignore(true, &PermissionSet::empty()));
    }

    #[test]
    fn force_ignore_cd_skips_the_cooldown_for_a_holder_of_the_testing_node() {
        let held = PermissionSet::parse("testing.*").unwrap();
        assert!(may_ignore(true, &held));
        assert!(!may_ignore(false, &held));
    }

    #[test]
    fn a_negated_testing_node_withholds_force_ignore_cd() {
        let held = PermissionSet::parse("testing.*,-testing.widget.ignore_cd").unwrap();
        assert!(!may_ignore(true, &held));
    }
}
