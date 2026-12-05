//! A pool's one-second timer, official `onUpdateTimer`: anglers, dispersal, fish and daily count.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_lua::MonsterScript;
use open_shen_proto::game::{FishBattleResult, FishPoolDataNotify, MonsterBornType, VisionType};
use open_shen_resources::FishRow;
use open_shen_types::{ConfigId, TimeZone, Uid, UnixMillis, Vec3};
use open_shen_world_group::load::RefreshZone;
use open_shen_world_scene::aoi::GroupVisionType;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::scene::players_in_scene;
use open_shen_world_scene::team::current_avatar;
use open_shen_world_scene::time::{MINUTES_PER_DAY, game_minutes};
use tracing::warn;

use super::angler::{Filter, exit_pool, fail, filter};
use super::stock::{LiveFish, plan_refresh};
use super::{
    Fish, FishPool, FishPoolSave, FishState, FishingRules, Notify, STATE_EMPTY, angler_of,
    fishing_zone, is_live_fish, kill_fish, live_fish, occupied_fish, plane_distance, position,
    send_scene, set_pool_state, with_angler,
};
use crate::gadget::now_s;
use crate::monster::{MonsterSpawn, spawn_monster};

const REFRESH_EVERY_S: u32 = 5;
const CHOOSE_TIMEOUT_S: u32 = 60;
/// Official `getTimeOffsetSec`: the daily count turns at 4 am, the server's daily reset.
const DAY_START_MS: i64 = 4 * 3_600_000;
/// Agent: official `MonsterParam`'s level is not in the sources.
const FISH_LEVEL: u32 = 1;
const STATE_DISPERSED: u32 = 201;
const STATE_FURNITURE_FISH: u32 = 203;

/// Official `onUpdateTimer`.
pub(super) fn tick(world: &mut World, fired: Fired) {
    let pool = fired.owner;
    if world.get::<FishPool>(pool).is_none() || world.get::<InScene>(pool).is_none() {
        return;
    }

    let now = now_s(world);
    refresh_anglers(world, pool, now);
    refresh_disperse(world, pool, now);
    refresh_fish(world, pool, now);
    refresh_daily(world, pool, now, Notify::Send);
}

/// Official `refreshAngler`: gone players, the auto-exit distance, the waits and their timeouts.
fn refresh_anglers(world: &mut World, pool: Entity, now: u32) {
    let uids: Vec<Uid> = world
        .get::<FishPool>(pool)
        .map(|held| held.anglers.keys().copied().collect())
        .unwrap_or_default();
    let check_max = world.resource::<FishingRules>().check_max_distance;
    let data = world.resource::<GameData>().0.clone();
    for uid in uids {
        let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
            if let Some(mut held) = world.get_mut::<FishPool>(pool) {
                held.anglers.remove(&uid);
            }
            continue;
        };
        // Official `checkAndExitFishing`: no current avatar freezes the angler for the tick.
        let Some(avatar) = current_avatar(world, player) else {
            continue;
        };
        if plane_distance(world, avatar, pool) > check_max {
            exit_pool(world, pool, uid, Notify::Silent);
            continue;
        }

        let Some(mut angler) = angler_of(world, pool, uid) else {
            continue;
        };
        let live = angler.fish.filter(|fish| is_live_fish(world, *fish));
        let timeout = match angler.state {
            FishState::Bite => live
                .and_then(|fish| world.get::<Fish>(fish))
                .and_then(|held| data.gadget().fish.get(held.fish_id))
                .map(|row| row.bite_timeout),
            FishState::Cast => {
                filter(world, pool, uid, Filter::Wait);
                None
            }
            FishState::Choose if live.is_some() => Some(CHOOSE_TIMEOUT_S),
            FishState::Choose => {
                filter(world, pool, uid, Filter::Wait);
                None
            }
            _ => None,
        };
        let Some(timeout) = timeout.filter(|timeout| *timeout != 0) else {
            continue;
        };
        if now > angler.changed_s.saturating_add(timeout) {
            fail(
                world,
                pool,
                uid,
                &mut angler,
                Notify::Send,
                FishBattleResult::TIMEOUT,
            );
            with_angler(world, pool, uid, |held| *held = angler);
        }
    }
}

/// Official `refreshDisperse`: a current avatar inside the zone's flee radius scatters the fish.
fn refresh_disperse(world: &mut World, pool: Entity, now: u32) {
    let Some(radius) = fishing_zone(world, pool).map(|zone| zone.flee_radius) else {
        return;
    };
    let Some(scene) = world.get::<InScene>(pool).map(|at| at.scene) else {
        return;
    };
    let near = players_in_scene(world, scene).into_iter().any(|uid| {
        world
            .resource::<PlayerIndex>()
            .get(uid)
            .and_then(|player| current_avatar(world, player))
            .is_some_and(|avatar| plane_distance(world, avatar, pool) < radius)
    });
    if near {
        disperse(world, pool, now);
    }
}

/// Official `disperseFishPool`, at most once a second; hooked fish stay.
pub(super) fn disperse(world: &mut World, pool: Entity, now: u32) {
    let Some(mut held) = world.get_mut::<FishPool>(pool) else {
        return;
    };
    if now <= held.last_disperse_s {
        return;
    }
    held.last_disperse_s = now;

    let occupied = occupied_fish(world, pool);
    let fish = live_fish(world, pool);
    for live in &fish {
        if !occupied.contains(&live.entity) {
            kill_fish(world, pool, live.entity, VisionType::FISH_BIG_SHOCK);
        }
    }
    if !fish.is_empty() {
        set_pool_state(world, pool, STATE_DISPERSED);
    }
}

/// Official `refreshFish`, every 5 s outside the disperse time.
fn refresh_fish(world: &mut World, pool: Entity, now: u32) {
    let disperse_s = world.resource::<FishingRules>().disperse_s;
    let Some(mut held) = world.get_mut::<FishPool>(pool) else {
        return;
    };
    let due = now > held.last_refresh_s.saturating_add(REFRESH_EVERY_S)
        && now > held.last_disperse_s.saturating_add(disperse_s);
    if !due {
        return;
    }
    held.last_refresh_s = now;
    let pool_id = held.pool_id;

    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.gadget().fish_pools.get(pool_id) else {
        return;
    };
    let minute = game_minutes(world) % u64::from(MINUTES_PER_DAY);
    let hour = u32::try_from(minute / 60).expect("an hour of the day fits u32");
    let occupied = occupied_fish(world, pool);
    let live: Vec<LiveFish> = live_fish(world, pool)
        .into_iter()
        .map(|live| LiveFish {
            entity: live.entity,
            fish_id: live.fish.fish_id,
            hooked: occupied.contains(&live.entity),
        })
        .collect();
    let mut save = world.get::<FishPoolSave>(pool).cloned().unwrap_or_default();
    let plan = {
        let mut rng = world.resource_mut::<WorldRng>();
        let mut below = |bound| rng.below(bound);
        plan_refresh(
            row,
            &data.gadget().fish_stocks,
            hour,
            &mut save,
            &live,
            &mut below,
        )
    };
    if world.get::<FishPoolSave>(pool) != Some(&save) {
        world.entity_mut(pool).insert(save);
    }

    for fish in plan.leave {
        kill_fish(world, pool, fish, VisionType::FISH_REFRESH);
    }
    gen_fish(world, pool, &plan.add, row.max_num);
    refresh_pool_state(world, pool);
}

/// Official `genFish`: the pool's max is checked per fish id, not per fish, as official.
fn gen_fish(world: &mut World, pool: Entity, add: &BTreeMap<u32, u32>, max: u32) {
    let Some(zone) = fishing_zone(world, pool) else {
        return;
    };
    let (Some(scene), Some(center)) = (
        world.get::<InScene>(pool).map(|at| at.scene),
        position(world, pool),
    ) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    for (&fish_id, &count) in add {
        let held = world
            .get::<FishPool>(pool)
            .map_or(0, |held| held.fish.len());
        if u32::try_from(held).unwrap_or(u32::MAX) >= max {
            break;
        }
        let Some(row) = data.gadget().fish.get(fish_id) else {
            warn!("fish pool {pool} owes fish {fish_id}, which has no fish row");
            continue;
        };
        for _ in 0..count {
            spawn_fish(world, pool, scene, center, row, zone.born_radius);
        }
    }
}

fn spawn_fish(
    world: &mut World,
    pool: Entity,
    scene: Entity,
    center: Vec3,
    row: &FishRow,
    radius: f32,
) {
    let (pos, rot) = {
        let mut rng = world.resource_mut::<WorldRng>();
        let x = center.x + spread(&mut rng, radius);
        let z = center.z + spread(&mut rng, radius);
        let yaw = rng.range(0..=360) as f32;
        (Vec3::new(x, center.y, z), Vec3::new(0.0, yaw, 0.0))
    };
    let held = Fish {
        fish_id: row.id,
        pool,
        last_shock_s: 0,
    };
    let fish = world.spawn(held).id();
    if let Some(vision) = world.get::<GroupVisionType>(pool).copied() {
        world.entity_mut(fish).insert(vision);
    }

    // Only for the pose: official sets the fish row's `initPose` on a scriptless monster.
    let script = MonsterScript {
        config_id: ConfigId(0),
        monster_id: row.monster_id,
        pos,
        rot,
        level: FISH_LEVEL,
        area_id: None,
        room: 0,
        drop_id: None,
        drop_tag: None,
        pose_id: Some(row.init_pose),
        affix: Vec::new(),
        is_oneoff: false,
        persistent: false,
        disable_wander: false,
        is_elite: false,
        is_light_config: false,
        title_id: None,
        special_name_id: None,
        ai_config_id: None,
        vision_level: None,
        tag: 0,
        kill_score: 0,
        guest_ban_drop: 0,
        ban_excel_drop: false,
        climate_area_id: 0,
        mark_flag: 0,
    };
    let spawn = MonsterSpawn {
        entity: Some(fish),
        scene,
        monster_id: row.monster_id,
        pos,
        rot,
        level: FISH_LEVEL,
        born: MonsterBornType::DEFAULT,
        script: Some(&script),
        affixes: &[],
        is_elite: false,
    };
    match spawn_monster(world, spawn) {
        Ok(_) => {
            if let Some(mut held) = world.get_mut::<FishPool>(pool) {
                held.fish.insert(fish);
            }
        }
        Err(error) => {
            world.despawn(fish);
            warn!("fish {} of pool {pool} did not spawn: {error}", row.id);
        }
    }
}

/// A uniform offset in `-radius..=radius`, official `rand<float>(-r, r)`.
fn spread(rng: &mut WorldRng, radius: f32) -> f32 {
    let unit = rng.next_u32() as f32 / u32::MAX as f32;
    radius * (2.0 * unit - 1.0)
}

/// Official `refreshFishPoolState`.
fn refresh_pool_state(world: &mut World, pool: Entity) {
    let empty = world
        .get::<FishPoolSave>(pool)
        .is_some_and(FishPoolSave::is_empty);
    let data = world.resource::<GameData>().0.clone();
    let furniture = live_fish(world, pool).iter().any(|live| {
        data.gadget()
            .fish
            .get(live.fish.fish_id)
            .is_some_and(FishRow::is_furniture)
    });
    let state = if empty {
        STATE_EMPTY
    } else if furniture {
        STATE_FURNITURE_FISH
    } else {
        0
    };

    set_pool_state(world, pool, state);
}

/// Official `refreshDailyOutput`; the count resets on a new day in the refresh zone.
pub(super) fn refresh_daily(world: &mut World, pool: Entity, now: u32, notify: Notify) {
    let zone = world
        .get_resource::<RefreshZone>()
        .map_or_else(TimeZone::default, |zone| zone.timezone);
    let Some(save) = world.get::<FishPoolSave>(pool) else {
        return;
    };
    if refreshed_today(zone, save.today_refreshed_s, now) {
        return;
    }
    let reset = save.today != 0;
    if let Some(mut save) = world.get_mut::<FishPoolSave>(pool) {
        save.today = 0;
        save.today_refreshed_s = now;
    }

    if notify == Notify::Send && reset {
        notify_pool_data(world, pool);
    }
}

/// Official `isSameDay`, but a reset stamped at a later clock holds through its own day.
fn refreshed_today(zone: TimeZone, refreshed_s: u32, now_s: u32) -> bool {
    let day = |at_s: u32| zone.local_day(UnixMillis(u64::from(at_s) * 1000), DAY_START_MS);
    day(refreshed_s) >= day(now_s)
}

/// Official `notifyFishPoolData`.
pub(super) fn notify_pool_data(world: &mut World, pool: Entity) {
    let Some(id) = world.get::<InScene>(pool).map(|at| at.id) else {
        return;
    };
    let today = world.get::<FishPoolSave>(pool).map_or(0, |save| save.today);
    let notify = FishPoolDataNotify {
        entity_id: id.raw(),
        today_fish_num: today,
        ..FishPoolDataNotify::default()
    };
    send_scene(world, pool, notify);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_daily_count_turns_at_four_in_the_morning() {
        let zone = TimeZone::default();
        let day = 86_400 * 20_000;
        let three_am = day + 3 * 3600;
        let five_am = day + 5 * 3600;
        let next_three_am = day + 27 * 3600;

        assert!(!refreshed_today(zone, three_am, five_am));
        assert!(refreshed_today(zone, five_am, next_three_am));
    }

    #[test]
    fn a_count_reset_at_a_later_clock_holds_through_that_day_after_a_rewind() {
        let zone = TimeZone::default();
        let day = 86_400 * 20_000;
        let refreshed = day + 86_400 + 12 * 3600;

        let held = [
            day + 13 * 3600,
            day + 86_400 + 12 * 3600,
            day + 2 * 86_400 + 3 * 3600,
            day + 2 * 86_400 + 4 * 3600,
        ]
        .map(|now| refreshed_today(zone, refreshed, now));

        assert_eq!(held, [true, true, true, false]);
    }
}
