//! Portable waypoints: placing, expiring, teleporting to and removing anchor points.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{AnchorPointData, AnchorPointDataNotify};
use open_shen_resources::ResourcePack;
use open_shen_types::{Retcode, SceneId, UnixMillis, Vec3};

use crate::config::WidgetConfig;
use crate::kind::WidgetKind;
use crate::send_to;
use crate::state::{AnchorPoint, WidgetState};
use crate::use_plan::WidgetEffect;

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

/// Official `checkUseAnchorPoint` past the item check; the seam checks the world is the player's.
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
    let next_usable_time =
        anchor_config(&data).map_or(0, |config| seconds(next_usable(&state, &config)));
    let notify = AnchorPointDataNotify {
        anchor_point_list: state.anchors.iter().map(to_client).collect(),
        next_usable_time,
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

#[cfg(test)]
mod tests {
    use std::time::Duration;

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
}
