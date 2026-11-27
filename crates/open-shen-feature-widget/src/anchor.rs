//! Portable waypoints: placing, expiring, teleporting to and removing anchor points.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{AnchorPointData, AnchorPointDataNotify, Uint32Pair};
use open_shen_resources::ResourcePack;
use open_shen_types::{Retcode, SceneId, UnixMillis, Vec3};
use tracing::warn;

use crate::config::WidgetConfig;
use crate::kind::WidgetKind;
use crate::state::{AnchorPoint, WidgetState};
use crate::use_plan::WidgetEffect;
use crate::{AnchorPointsExpired, send_to};

/// Runtime only: the timer at the earliest end of a live anchor point, rebuilt on spawn.
#[derive(Component, Clone, Copy, Debug)]
struct ExpiryTimer(TimerId);

/// Official `AnchorPointOpReq.anchor_point_op_type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnchorOp {
    Teleport,
    Remove,
}

impl AnchorOp {
    pub const fn from_client(op_type: u32) -> Option<Self> {
        match op_type {
            1 => Some(Self::Teleport),
            2 => Some(Self::Remove),
            _ => None,
        }
    }
}

/// Official `findWidgetConfig<ConfigWidgetToyAnchorPoint>`: the first anchor point row.
pub fn anchor_config(data: &ResourcePack) -> Option<WidgetConfig> {
    let rows = data.widget().widgets.values();
    rows.map(WidgetConfig::from_row)
        .find(|config| config.kind == Some(WidgetKind::AnchorPoint))
}

/// Official `checkUseAnchorPoint` past the item check and the own world check of the use.
pub fn check_place(
    state: &WidgetState,
    config: &WidgetConfig,
    scene: SceneId,
    now: UnixMillis,
) -> Result<(), Retcode> {
    if config.invalid_scenes.contains(&scene) {
        return Err(Retcode::INVALID_SCENE_TO_USE_ANCHOR_POINT);
    }
    let live = state
        .anchors
        .iter()
        .filter(|anchor| anchor.end > now)
        .count();
    if live >= config.max_in_scene as usize {
        return Err(Retcode::WIDGET_ANCHOR_POINT_FULL);
    }
    if now < next_usable(state, config) {
        return Err(Retcode::ITEM_IN_COOLDOWN);
    }

    Ok(())
}

pub fn next_usable(state: &WidgetState, config: &WidgetConfig) -> UnixMillis {
    let last = state.last_anchor_use.unwrap_or_default();
    UnixMillis(last.0 + config.cooldown.as_millis() as u64)
}

/// 7.2's cooldown list, keyed by the waypoint material and by each anchor id until probed.
pub(crate) fn usable_time_list(state: &WidgetState, config: &WidgetConfig) -> Vec<Uint32Pair> {
    let next_usable_time = seconds(next_usable(state, config));
    let keys = state.anchors.iter().map(|anchor| anchor.id);
    std::iter::once(config.material.0)
        .chain(keys)
        .map(|key| Uint32Pair {
            key,
            value: next_usable_time,
            ..Uint32Pair::default()
        })
        .collect()
}

pub fn place(
    state: &mut WidgetState,
    config: &WidgetConfig,
    scene: SceneId,
    pos: Vec3,
    rot: Vec3,
    now: UnixMillis,
) -> AnchorPoint {
    let lasting = config.lasting.unwrap_or_default().as_millis() as u64;
    let anchor = AnchorPoint {
        id: state.next_id(),
        scene,
        pos,
        rot,
        end: UnixMillis(now.0 + lasting),
    };
    state.anchors.push(anchor);
    state.last_anchor_use = Some(now);

    anchor
}

/// Drops every anchor point past its end; true when any went.
pub fn expire(state: &mut WidgetState, now: UnixMillis) -> bool {
    let before = state.anchors.len();
    state.anchors.retain(|anchor| anchor.end > now);
    state.anchors.len() != before
}

/// `AnchorPointOpReq` for the seam: expired ones go first, then a teleport becomes `Transfer`.
pub fn on_anchor_op(
    world: &mut World,
    player: Entity,
    anchor_id: u32,
    op: AnchorOp,
) -> Result<WidgetEffect, Retcode> {
    let now = world.resource::<WallClock>().now();
    let mut entity = world.entity_mut(player);
    let mut state = entity.entry::<WidgetState>().or_default().into_mut();
    let expired = expire(&mut state, now);
    let index = state
        .anchors
        .iter()
        .position(|anchor| anchor.id == anchor_id);
    let result = match (index, op) {
        (None, _) => Err(Retcode::WIDGET_ANCHOR_POINT_NOT_FOUND),
        (Some(index), AnchorOp::Teleport) => {
            let anchor = state.anchors[index];
            Ok(WidgetEffect::Transfer {
                scene: anchor.scene,
                pos: anchor.pos,
                rot: anchor.rot,
            })
        }
        (Some(index), AnchorOp::Remove) => {
            state.anchors.remove(index);
            Ok(WidgetEffect::None)
        }
    };

    if expired || op == AnchorOp::Remove {
        notify(world, player);
    }
    arm_expiry(world, player);
    result
}

pub(crate) fn to_client(anchor: &AnchorPoint) -> AnchorPointData {
    AnchorPointData {
        anchor_point_id: anchor.id,
        scene_id: anchor.scene.0,
        pos: Some(to_vector(anchor.pos)),
        rot: Some(to_vector(anchor.rot)),
        end_time: seconds(anchor.end),
        ..AnchorPointData::default()
    }
}

pub(crate) fn seconds(at: UnixMillis) -> u32 {
    (at.0 / 1000) as u32
}

/// Official `notifyAnchorPoints`.
pub fn notify(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let state = world
        .get::<WidgetState>(player)
        .cloned()
        .unwrap_or_default();
    let config = anchor_config(&data);
    let next_usable_time = config
        .as_ref()
        .map_or(0, |config| seconds(next_usable(&state, config)));
    let notify = AnchorPointDataNotify {
        anchor_point_list: state.anchors.iter().map(to_client).collect(),
        next_usable_time,
        anchor_point_material_next_usable_time_list: config
            .map(|config| usable_time_list(&state, &config))
            .unwrap_or_default(),
        ..AnchorPointDataNotify::default()
    };
    send_to(world, player, notify);
}

/// Login drops expired anchor points silently; the burst carries the rest.
pub(crate) fn on_login(world: &mut World, player: Entity) {
    let now = world.resource::<WallClock>().now();
    if let Some(mut state) = world.get_mut::<WidgetState>(player) {
        expire(&mut state, now);
    }
}

/// The save keeps no timer, so every world the player lands in arms its own.
pub(crate) fn on_spawned(world: &mut World, player: Entity) {
    on_login(world, player);
    arm_expiry(world, player);
}

/// How long until the earliest live anchor point ends; `None` when none is live.
pub fn next_expiry(anchors: &[AnchorPoint], now: UnixMillis) -> Option<Duration> {
    let next = anchors
        .iter()
        .map(|anchor| anchor.end)
        .filter(|end| *end > now)
        .min()?;
    Some(next.saturating_since(now))
}

/// Official `refreshAllWidgets`' timer: replaced by one at the earliest live end, if any.
pub(crate) fn arm_expiry(world: &mut World, player: Entity) {
    let old = world.get::<ExpiryTimer>(player).map(|timer| timer.0);
    if let Some(old) = old {
        cancel(world, old);
        world.entity_mut(player).remove::<ExpiryTimer>();
    }

    let now = world.resource::<WallClock>().now();
    let next = world
        .get::<WidgetState>(player)
        .and_then(|state| next_expiry(&state.anchors, now));
    let Some(delay) = next else {
        return;
    };

    let spec = TimerSpec {
        clock: Clock::Wall,
        delay,
        repeat: Repeat::Once,
        owner: player,
        callback: expiry_fired,
        payload: 0,
    };
    match schedule(world, spec) {
        Ok(id) => {
            world.entity_mut(player).insert(ExpiryTimer(id));
        }
        Err(error) => warn!("anchor point expiry timer not scheduled: {error}"),
    }
}

/// Every anchor point and the placing cooldown keep the time they had left, resent.
pub(crate) fn on_clock_rewound(world: &mut World, rewound: &WallClockRewound) {
    let mut states = world.query::<(Entity, &mut WidgetState)>();
    let mut moved = Vec::new();
    for (player, mut state) in states.iter_mut(world) {
        if state.anchors.is_empty() && state.last_anchor_use.is_none() {
            continue;
        }
        for anchor in &mut state.anchors {
            anchor.end = anchor.end.saturating_sub(rewound.back);
        }
        state.last_anchor_use = state
            .last_anchor_use
            .map(|at| at.saturating_sub(rewound.back));
        moved.push(player);
    }

    for player in moved {
        arm_expiry(world, player);
        notify(world, player);
    }
}

/// Official `refreshAnchorPoints(now, true)`: the expired go and the seam takes their gadgets.
fn expiry_fired(world: &mut World, fired: Fired) {
    let player = fired.owner;
    let now = world.resource::<WallClock>().now();
    let expired = world
        .get_mut::<WidgetState>(player)
        .is_some_and(|mut state| expire(&mut state, now));

    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);
    if expired && let Some(uid) = uid {
        notify(world, player);
        emit(world, AnchorPointsExpired { uid });
    }

    arm_expiry(world, player);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    const SCENE: SceneId = SceneId(3);

    fn config() -> WidgetConfig {
        WidgetConfig::find(&test_pack(), WAYPOINT).unwrap()
    }

    fn at(seconds: u64) -> UnixMillis {
        UnixMillis(NOW.0 + seconds * 1000)
    }

    #[test]
    fn placing_past_the_anchor_cap_is_refused() {
        let config = config();
        let mut state = WidgetState::default();
        let origin = Vec3::default();

        assert_eq!(check_place(&state, &config, SCENE, NOW), Ok(()));
        place(&mut state, &config, SCENE, origin, origin, NOW);
        let full = check_place(&state, &config, SCENE, at(3600));
        let invalid = check_place(&WidgetState::default(), &config, SceneId(4), NOW);

        assert_eq!(full, Err(Retcode::WIDGET_ANCHOR_POINT_FULL));
        assert_eq!(invalid, Err(Retcode::INVALID_SCENE_TO_USE_ANCHOR_POINT));
    }

    #[test]
    fn an_expired_anchor_no_longer_counts_toward_the_cap() {
        let config = config();
        let mut state = WidgetState::default();
        let origin = Vec3::default();
        let anchor = place(&mut state, &config, SCENE, origin, origin, NOW);

        let after = check_place(&state, &config, SCENE, anchor.end);

        assert_eq!(after, Ok(()));
    }

    #[test]
    fn placing_again_waits_for_the_anchor_cooldown() {
        let mut config = config();
        config.max_in_scene = 2;
        let mut state = WidgetState::default();
        let origin = Vec3::default();
        place(&mut state, &config, SCENE, origin, origin, NOW);

        let early = check_place(&state, &config, SCENE, at(59));
        let late = check_place(&state, &config, SCENE, at(60));

        assert_eq!((early, late), (Err(Retcode::ITEM_IN_COOLDOWN), Ok(())));
    }

    #[test]
    fn the_cooldown_list_keys_the_next_use_by_the_waypoint_material_and_each_anchor() {
        let config = config();
        let mut state = WidgetState::default();
        let origin = Vec3::default();
        let first = place(&mut state, &config, SCENE, origin, origin, NOW);
        let second = place(&mut state, &config, SCENE, origin, origin, NOW);
        let ready = seconds(next_usable(&state, &config));

        let list = usable_time_list(&state, &config);

        let pair = |key, value| Uint32Pair {
            key,
            value,
            ..Uint32Pair::default()
        };
        let expected = [
            pair(WAYPOINT.0, ready),
            pair(first.id, ready),
            pair(second.id, ready),
        ];
        assert_eq!(list, expected);
    }

    #[test]
    fn expired_anchors_are_dropped_at_login() {
        let mut harness = Harness::new();
        let config = config();
        let mut state = WidgetState::default();
        let origin = Vec3::default();
        let anchor = place(&mut state, &config, SCENE, origin, origin, NOW);
        assert_eq!(
            anchor.end,
            UnixMillis(NOW.0 + config.lasting.unwrap().as_millis() as u64)
        );
        harness.world.entity_mut(harness.player).insert(state);

        harness.set_now(UnixMillis(
            anchor.end.0 + Duration::from_secs(1).as_millis() as u64,
        ));
        harness.login();

        assert!(harness.state().anchors.is_empty());
    }

    #[test]
    fn using_an_anchor_returns_a_transfer_effect() {
        let mut harness = Harness::new();
        let config = config();
        let mut state = WidgetState::default();
        let pos = Vec3::new(10.0, 200.0, -30.0);
        let rot = Vec3::new(0.0, 90.0, 0.0);
        let anchor = place(&mut state, &config, SCENE, pos, rot, NOW);
        harness.world.entity_mut(harness.player).insert(state);

        let (world, player) = (&mut harness.world, harness.player);
        let used = on_anchor_op(world, player, anchor.id, AnchorOp::Teleport);
        let unknown = on_anchor_op(world, player, anchor.id + 1, AnchorOp::Teleport);
        let removed = on_anchor_op(world, player, anchor.id, AnchorOp::Remove);

        let transfer = WidgetEffect::Transfer {
            scene: SCENE,
            pos,
            rot,
        };
        assert_eq!(used, Ok(transfer));
        assert_eq!(unknown, Err(Retcode::WIDGET_ANCHOR_POINT_NOT_FOUND));
        assert_eq!(removed, Ok(WidgetEffect::None));
        assert!(harness.state().anchors.is_empty());
        let notify = harness.sent_of::<AnchorPointDataNotify>();
        assert_eq!(notify.len(), 1);
        assert!(notify[0].anchor_point_list.is_empty());
    }

    #[test]
    fn a_clock_set_back_keeps_an_anchor_its_remaining_time_and_resends_it() {
        let mut harness = Harness::new();
        let config = config();
        let mut state = WidgetState::default();
        let origin = Vec3::default();
        let anchor = place(&mut state, &config, SCENE, origin, origin, NOW);
        harness.world.entity_mut(harness.player).insert(state);
        harness.spawned();
        harness.sent();
        let back = Duration::from_secs(3600);

        rewind_wall_clock(&mut harness.world, NOW.saturating_sub(back));
        harness.settle();
        let resent = harness.sent_of::<AnchorPointDataNotify>();
        let lasting = anchor.end.saturating_since(NOW).as_secs();
        harness.advance_secs(lasting);

        let moved = anchor.end.saturating_sub(back);
        assert_eq!(resent.len(), 1);
        assert_eq!(resent[0].anchor_point_list[0].end_time, seconds(moved));
        assert!(harness.state().anchors.is_empty());
        assert_eq!(harness.expired_anchors(), [UID]);
    }

    #[test]
    fn a_clock_set_back_keeps_the_anchor_cooldown_its_remaining_time_and_resends_it() {
        let mut harness = Harness::new();
        let state = WidgetState {
            last_anchor_use: Some(NOW),
            ..WidgetState::default()
        };
        harness.world.entity_mut(harness.player).insert(state);
        harness.spawned();
        harness.sent();
        let moved = NOW.saturating_sub(Duration::from_secs(3600));

        rewind_wall_clock(&mut harness.world, moved);
        harness.settle();

        assert_eq!(harness.state().last_anchor_use, Some(moved));
        let resent = harness.sent_of::<AnchorPointDataNotify>();
        let ready = UnixMillis(moved.0 + config().cooldown.as_millis() as u64);
        assert_eq!(resent.len(), 1);
        assert_eq!(resent[0].next_usable_time, seconds(ready));
    }

    #[test]
    fn the_expiry_timer_waits_for_the_earliest_live_end() {
        let ending = |id, seconds| AnchorPoint {
            id,
            scene: SCENE,
            pos: Vec3::default(),
            rot: Vec3::default(),
            end: at(seconds),
        };
        let anchors = [ending(1, 30), ending(2, 10), ending(3, 0)];

        assert_eq!(next_expiry(&anchors, NOW), Some(Duration::from_secs(10)));
        assert_eq!(next_expiry(&anchors, at(10)), Some(Duration::from_secs(20)));
        assert_eq!(next_expiry(&anchors, at(30)), None);
        assert_eq!(next_expiry(&[], NOW), None);
    }

    #[test]
    fn the_expiry_timer_drops_the_anchor_at_its_end_and_tells_the_client() {
        let mut harness = Harness::new();
        let config = config();
        let mut state = WidgetState::default();
        let origin = Vec3::default();
        let anchor = place(&mut state, &config, SCENE, origin, origin, NOW);
        harness.world.entity_mut(harness.player).insert(state);
        harness.spawned();
        harness.sent();

        let lasting = anchor.end.saturating_since(NOW).as_secs();
        harness.advance_secs(lasting - 1);
        let before_the_end = harness.state().anchors.len();
        harness.advance_secs(1);

        assert_eq!(before_the_end, 1);
        assert!(harness.state().anchors.is_empty());
        let notify = harness.sent_of::<AnchorPointDataNotify>();
        assert_eq!(notify.len(), 1);
        assert!(notify[0].anchor_point_list.is_empty());
        assert_eq!(harness.expired_anchors(), [UID]);
    }
}
