//! The interact distance rule and its two beyond-distance log aggregates.

use std::time::Duration;

use bevy_ecs::query::With;
use open_shen_ecs::prelude::*;
use open_shen_proto::game::Retcode;
use open_shen_resources::ConstValues;
use open_shen_types::{EntityId, UnixMillis, Vec3};
use open_shen_world_scene::aoi::PlayerView;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::ids::{InScene, entity_by_id};
use open_shen_world_scene::team::CurrentAvatar;
use tracing::{debug, warn};

use crate::loot::trifle::Trifle;

const LOG_DISTANCE: &str = "CONST_VALUE_GADGET_INTERACT_CHECK_DISTANCE";
const CHECK_DISTANCE: &str = "CONST_VALUE_DISTANCE_CHECK";

/// `reject_m` when `CONST_VALUE_DISTANCE_CHECK` is missing or unreadable.
pub const INTERACT_REJECT_FALLBACK_M: f32 = 50.0;
const LOG_FALLBACK_M: f32 = 5.0;
/// Assumed: room for the way a flying avatar covers before its next position arrives.
const STANDS_AT_M: f32 = 15.0;
const REJECT_LOG_FALLBACK: Duration = Duration::from_secs(900);

/// 3.4: reject beyond `reject_m`, only log beyond `log_m`.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct InteractDistance {
    pub log_m: f32,
    pub reject_m: f32,
    pub reject_log_every: Duration,
}

impl InteractDistance {
    /// Slot 0 of the check row is metres, slot 1 seconds (read from the 50 and 900 of 7.2).
    pub fn from_const_values(values: &ConstValues) -> Self {
        let slot = |name, slot| values.u32_at(name, slot);
        Self {
            log_m: slot(LOG_DISTANCE, 0).map_or(LOG_FALLBACK_M, |metres| metres as f32),
            reject_m: slot(CHECK_DISTANCE, 0)
                .map_or(INTERACT_REJECT_FALLBACK_M, |metres| metres as f32),
            reject_log_every: slot(CHECK_DISTANCE, 1).map_or(REJECT_LOG_FALLBACK, |seconds| {
                Duration::from_secs(seconds.into())
            }),
        }
    }
}

impl Default for InteractDistance {
    fn default() -> Self {
        Self {
            log_m: LOG_FALLBACK_M,
            reject_m: INTERACT_REJECT_FALLBACK_M,
            reject_log_every: REJECT_LOG_FALLBACK,
        }
    }
}

/// `[game.world.interact_log]`, the log-only branch's throttle.
///
/// The values are not in 3.4.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct InteractLogLimit {
    pub interval: Duration,
    pub limit: u32,
    pub min_count: u32,
}

impl Default for InteractLogLimit {
    fn default() -> Self {
        Self {
            interval: Duration::from_secs(60),
            limit: 1,
            min_count: 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DistanceLog {
    pub min_m: f32,
    pub max_m: f32,
    pub check_m: f32,
    pub count: u32,
    pub first_at: UnixMillis,
}

/// Runtime only, per player: the beyond-distance and beyond-check-distance logs.
#[derive(Component, Debug, Default)]
pub struct InteractLogRecord {
    beyond_reject: Option<DistanceLog>,
    beyond_log: Option<DistanceLog>,
    last_reject_flush: Option<UnixMillis>,
    window_start: UnixMillis,
    window_count: u32,
}

impl InteractLogRecord {
    /// The aggregate to write now: the first after login, then once per `every`.
    pub fn record_reject(
        &mut self,
        distance_m: f32,
        check_m: f32,
        now: UnixMillis,
        every: Duration,
    ) -> Option<DistanceLog> {
        fold(&mut self.beyond_reject, distance_m, check_m, now);
        let due = self
            .last_reject_flush
            .is_none_or(|last| now.saturating_since(last) >= every);
        if !due {
            return None;
        }

        self.last_reject_flush = Some(now);

        self.beyond_reject.take()
    }

    /// The aggregate to write now: `limit` per `interval`, once it holds `min_count`.
    pub fn record_beyond_log(
        &mut self,
        distance_m: f32,
        check_m: f32,
        now: UnixMillis,
        limit: InteractLogLimit,
    ) -> Option<DistanceLog> {
        let held = fold(&mut self.beyond_log, distance_m, check_m, now);
        if now.saturating_since(self.window_start) >= limit.interval {
            self.window_start = now;
            self.window_count = 0;
        }

        if self.window_count >= limit.limit || held < limit.min_count {
            return None;
        }

        self.window_count += 1;

        self.beyond_log.take()
    }

    /// Both aggregates, on disconnect.
    pub fn take_all(&mut self) -> [Option<DistanceLog>; 2] {
        [self.beyond_reject.take(), self.beyond_log.take()]
    }
}

/// Returns the aggregate's count after the fold.
fn fold(log: &mut Option<DistanceLog>, distance_m: f32, check_m: f32, now: UnixMillis) -> u32 {
    let log = log.get_or_insert(DistanceLog {
        min_m: distance_m,
        max_m: distance_m,
        check_m,
        count: 0,
        first_at: now,
    });

    log.min_m = log.min_m.min(distance_m);
    log.max_m = log.max_m.max(distance_m);
    log.check_m = check_m;
    log.count += 1;

    log.count
}

/// Position of the player's current avatar in its scene.
pub(crate) fn avatar_pos(world: &World, player: Entity) -> Option<Vec3> {
    let mut avatars =
        world.try_query_filtered::<(Entity, &Transform), (With<CurrentAvatar>, With<InScene>)>()?;
    avatars
        .iter(world)
        .find(|(avatar, _)| owner_of(world, *avatar).is_some_and(|(owner, _)| owner == player))
        .map(|(_, transform)| transform.pos)
}

/// Current avatar to `gadget`.
///
/// `None` without a current avatar.
pub(crate) fn distance_to(world: &World, player: Entity, gadget: Entity) -> Option<f32> {
    let avatar = avatar_pos(world, player)?;
    let pos = world.get::<Transform>(gadget)?.pos;

    Some(avatar.distance(pos))
}

/// The gadget under `id` in the player's scene, when the player sees it.
pub(crate) fn visible(world: &World, player: Entity, id: EntityId) -> Option<Entity> {
    let scene = world.get::<ScenePresence>(player)?.scene;
    let gadget = entity_by_id(world, scene, id)?;

    world
        .get::<PlayerView>(player)?
        .visible
        .contains_key(&gadget)
        .then_some(gadget)
}

/// Beyond `reject_m` is `DISTANCE_LONG`.
///
/// The log-only branch is `record_distance`'s.
pub(crate) fn within_reach(world: &World, player: Entity, gadget: Entity) -> Result<(), Retcode> {
    let reject_m = world.resource::<InteractDistance>().reject_m;
    let distance_m = distance_to(world, player, gadget).ok_or(Retcode::FAIL)?;
    if distance_m > reject_m {
        let avatar = avatar_pos(world, player).unwrap_or_default();
        debug!("{player} at {avatar:?}: {gadget} is {distance_m} m away, past {reject_m} m");

        return Err(Retcode::DISTANCE_LONG);
    }

    Ok(())
}

/// Closer than `within_reach`, for what a client can ask in another player's name.
pub(crate) fn stands_at(world: &World, player: Entity, entity: Entity) -> bool {
    stands_within(world, player, entity, 0.0)
}

/// `stands_at` for an entity the client reaches from `reach_m` away.
pub(crate) fn stands_within(world: &World, player: Entity, entity: Entity, reach_m: f32) -> bool {
    is_within(world, player, entity, reach_m + STANDS_AT_M)
}

/// Is the player's avatar at most `max_m` from the entity, with no room for lag on top?
pub(crate) fn is_within(world: &World, player: Entity, entity: Entity, max_m: f32) -> bool {
    distance_to(world, player, entity).is_some_and(|distance_m| distance_m <= max_m)
}

/// Called with each `GadgetInteractReq`, after `plan`, to fold the distance logs.
pub fn record_distance(world: &mut World, player: Entity, gadget_entity_id: EntityId) {
    let Some(gadget) = world
        .get::<ScenePresence>(player)
        .and_then(|presence| entity_by_id(world, presence.scene, gadget_entity_id))
    else {
        return;
    };

    // `INTERACT_TYPE_PICK_ITEM` checks no distance, so it logs nothing.
    if world.get::<Trifle>(gadget).is_some() {
        return;
    }

    let Some(distance_m) = distance_to(world, player, gadget) else {
        return;
    };

    let limits = *world.resource::<InteractDistance>();
    let log_limit = *world.resource::<InteractLogLimit>();
    let now = world.resource::<WallClock>().now();
    if distance_m <= limits.log_m {
        return;
    }

    if world.get::<InteractLogRecord>(player).is_none() {
        world
            .entity_mut(player)
            .insert(InteractLogRecord::default());
    }

    let mut record = world
        .get_mut::<InteractLogRecord>(player)
        .expect("inserted above");
    if distance_m > limits.reject_m {
        let every = limits.reject_log_every;
        if let Some(log) = record.record_reject(distance_m, limits.reject_m, now, every) {
            warn!("{player}: gadget interactions beyond the reject distance: {log:?}");
        }
    } else if let Some(log) = record.record_beyond_log(distance_m, limits.log_m, now, log_limit) {
        warn!("{player}: gadget interactions beyond the check distance: {log:?}");
    }
}

/// `PlayerPhase::Leaving`: whatever both aggregates still hold.
pub fn flush_logs(world: &mut World, player: Entity) {
    let Some(mut record) = world.get_mut::<InteractLogRecord>(player) else {
        return;
    };

    let [reject, beyond] = record.take_all();
    if let Some(log) = reject {
        warn!("{player}: gadget interactions beyond the reject distance: {log:?}");
    }

    if let Some(log) = beyond {
        warn!("{player}: gadget interactions beyond the check distance: {log:?}");
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::ConstValueRow;

    use super::*;

    fn values(rows: &[(&str, &[&str])]) -> ConstValues {
        let rows = rows
            .iter()
            .map(|(name, slots)| ConstValueRow {
                name: (*name).to_owned(),
                value: slots.iter().map(|slot| (*slot).to_owned()).collect(),
            })
            .collect();
        ConstValues::from_rows("ConstValueExcelConfigData.json", rows).unwrap()
    }

    const AT: UnixMillis = UnixMillis(1_000_000);

    fn later(seconds: u64) -> UnixMillis {
        AT.saturating_add(Duration::from_secs(seconds))
    }

    #[test]
    fn interact_distance_reads_both_const_rows() {
        let distance = InteractDistance::from_const_values(&values(&[
            (LOG_DISTANCE, &["5", ""]),
            (CHECK_DISTANCE, &["50", "900"]),
        ]));
        let expected = InteractDistance {
            log_m: 5.0,
            reject_m: 50.0,
            reject_log_every: Duration::from_secs(900),
        };
        assert_eq!(distance, expected);
    }

    #[test]
    fn interact_distance_falls_back_to_50_without_the_row() {
        let distance = InteractDistance::from_const_values(&values(&[(LOG_DISTANCE, &["6"])]));
        assert_eq!(distance.reject_m, INTERACT_REJECT_FALLBACK_M);
        assert_eq!(distance.reject_log_every, REJECT_LOG_FALLBACK);
        assert_eq!(distance.log_m, 6.0);
        let broken = values(&[(CHECK_DISTANCE, &["far", "x"])]);
        assert_eq!(
            InteractDistance::from_const_values(&broken),
            InteractDistance::default()
        );
    }

    #[test]
    fn the_reject_log_flushes_on_the_first_record_then_once_per_interval() {
        let every = Duration::from_secs(900);
        let mut record = InteractLogRecord::default();
        let first = record.record_reject(60.0, 50.0, AT, every).unwrap();
        assert_eq!(first.count, 1);
        assert!(record.record_reject(70.0, 50.0, later(10), every).is_none());
        assert!(
            record
                .record_reject(55.0, 50.0, later(899), every)
                .is_none()
        );
        let second = record.record_reject(80.0, 50.0, later(900), every).unwrap();
        assert_eq!((second.count, second.min_m, second.max_m), (3, 55.0, 80.0));
        assert_eq!(second.first_at, later(10));
        assert_eq!(second.check_m, 50.0);
    }

    #[test]
    fn the_beyond_log_aggregate_flushes_only_within_its_window_limit() {
        let limit = InteractLogLimit {
            interval: Duration::from_secs(60),
            limit: 1,
            min_count: 2,
        };

        let mut record = InteractLogRecord::default();
        assert!(record.record_beyond_log(6.0, 5.0, AT, limit).is_none());
        let flushed = record.record_beyond_log(7.0, 5.0, later(1), limit).unwrap();
        assert_eq!((flushed.count, flushed.min_m, flushed.max_m), (2, 6.0, 7.0));
        record.record_beyond_log(8.0, 5.0, later(2), limit);
        assert!(
            record
                .record_beyond_log(9.0, 5.0, later(3), limit)
                .is_none()
        );
        let next_window = record
            .record_beyond_log(6.5, 5.0, later(61), limit)
            .unwrap();
        assert_eq!(next_window.count, 3);
    }
}
