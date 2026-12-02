//! Official `GadgetSealComp` and `SealBattleBase`: keep-alive, kill-monster, energy charge.

use std::collections::BTreeMap;
use std::time::Duration;

use bevy_ecs::lifecycle::HookContext;
use bevy_ecs::world::DeferredWorld;
use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_proto::game::{
    SealBattleBeginNotify, SealBattleEndNotify, SealBattleProgressNotify, SealBattleType,
};
use open_shen_types::{ConfigId, EntityId, GroupId, LifeState, SceneId, Uid, Vec3};
use open_shen_world_combat::{AvatarDied, Life};
use open_shen_world_gadget::{Gadget, GadgetType, MonsterDied};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise, raise_now};
use open_shen_world_group::group::FromGroup;
use open_shen_world_scene::aoi::viewers_of;
use open_shen_world_scene::enter::{Entering, ScenePresence};
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::events::LeftScene;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::scene::{SceneRoot, players_in_scene};
use open_shen_world_scene::team::current_avatar;

use crate::error::PlayError;
use crate::events::SealBattleEnded;
use crate::team::all_dead;

/// Lua `SealBattleType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SealKind {
    KeepAlive,
    KillMonster,
    EnergyCharge,
}

impl SealKind {
    pub const fn code(self) -> u32 {
        match self {
            Self::KeepAlive => 0,
            Self::KillMonster => 1,
            Self::EnergyCharge => 2,
        }
    }
}

/// `StartSealBattle`'s table, by `battle_type`; seconds and per-second rates as Lua passes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SealParams {
    KeepAlive {
        radius: u32,
        max_progress: u32,
        in_add: u32,
        out_sub: u32,
        fail_time: u32,
    },
    KillMonster {
        radius: u32,
        max_progress: u32,
        kill_time: u32,
        monster_group_id: GroupId,
    },
    EnergyCharge {
        radius: u32,
        max_energy: u32,
        battle_time: u32,
        monster_group_id: GroupId,
        auto_charge: u32,
        auto_decline: u32,
        default_kill_charge: u32,
    },
}

/// One battle per seal gadget, keyed by the gadget; kept apart so a gone gadget still ends it.
#[derive(Resource, Default)]
pub struct SealBattles(BTreeMap<Entity, SealBattle>);

#[derive(Clone, Debug)]
pub struct SealBattle {
    pub params: SealParams,
    pub starter: Uid,
    pub scene: Entity,
    pub scene_id: SceneId,
    pub group: Entity,
    pub group_id: GroupId,
    pub config_id: ConfigId,
    pub entity_id: EntityId,
    pub progress: u32,
    /// Unix seconds, as official's `SceneUnixTimer` ticks.
    pub start_s: u64,
    last_tick_s: u64,
    was_inside: bool,
    fail_start_s: Option<u64>,
    timer: TimerId,
}

impl SealParams {
    pub const fn kind(self) -> SealKind {
        match self {
            Self::KeepAlive { .. } => SealKind::KeepAlive,
            Self::KillMonster { .. } => SealKind::KillMonster,
            Self::EnergyCharge { .. } => SealKind::EnergyCharge,
        }
    }

    const fn radius(self) -> u32 {
        match self {
            Self::KeepAlive { radius, .. }
            | Self::KillMonster { radius, .. }
            | Self::EnergyCharge { radius, .. } => radius,
        }
    }

    const fn max_progress(self) -> u32 {
        match self {
            Self::KeepAlive { max_progress, .. } | Self::KillMonster { max_progress, .. } => {
                max_progress
            }
            Self::EnergyCharge { max_energy, .. } => max_energy,
        }
    }
}

/// Official `StartSealBattle` on a seal gadget the caller's group holds.
pub fn start(
    world: &mut World,
    gadget: Entity,
    uid: Uid,
    params: SealParams,
) -> Result<(), PlayError> {
    let is_seal = world
        .get::<Gadget>(gadget)
        .is_some_and(|held| held.kind == GadgetType::SealGadget);
    let (Some(at), Some(from)) = (world.get::<InScene>(gadget), world.get::<FromGroup>(gadget))
    else {
        return Err(PlayError::NotASeal);
    };
    if !is_seal {
        return Err(PlayError::NotASeal);
    }
    let (at, from) = (*at, *from);
    if world.resource::<SealBattles>().0.contains_key(&gadget) {
        return Err(PlayError::SealBusy);
    }
    if world.resource::<PlayerIndex>().get(uid).is_none() {
        return Err(PlayError::NotInWorld(uid));
    }
    let scene_id = world
        .get::<SceneRoot>(at.scene)
        .map_or(SceneId(0), |root| root.id);

    // Owned by the scene: a timer whose owner is gone never fires again.
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: TICK,
        repeat: Repeat::Every(TICK),
        owner: at.scene,
        callback: on_tick,
        payload: gadget.to_bits(),
    };
    let timer = schedule(world, spec).expect("the tick has a non-zero period");
    let battle = SealBattle {
        params,
        starter: uid,
        scene: at.scene,
        scene_id,
        group: from.group,
        group_id: from.group_id,
        config_id: from.config_id,
        entity_id: at.id,
        progress: 0,
        start_s: now_s(world),
        last_tick_s: 0,
        was_inside: false,
        fail_start_s: None,
        timer,
    };
    let begin = SealBattleBeginNotify {
        battle_type: SealBattleType(params.kind().code() as i32),
        seal_entity_id: at.id.raw(),
        seal_max_progress: params.max_progress(),
        seal_radius: params.radius(),
        ..SealBattleBeginNotify::default()
    };
    send(world, Recipient::Players(viewers_of(world, gadget)), begin);
    world.resource_mut::<SealBattles>().0.insert(gadget, battle);
    world.entity_mut(gadget).insert(SealWatch);

    Ok(())
}

pub fn battle(world: &World, gadget: Entity) -> Option<&SealBattle> {
    world.resource::<SealBattles>().0.get(&gadget)
}

/// Official's kill counters ignore the radius: any kill of the group counts.
pub(crate) fn on_monster_died(world: &mut World, event: &MonsterDied) {
    let mut charged = Vec::new();
    let mut won = Vec::new();
    for (gadget, battle) in &mut world.resource_mut::<SealBattles>().0 {
        if battle.scene != event.scene {
            continue;
        }
        let Some(added) = kill_progress(battle.params, event) else {
            continue;
        };

        battle.progress = battle.progress.saturating_add(added);
        if battle.params.kind() == SealKind::EnergyCharge {
            charged.push((*gadget, progress_notify(battle)));
        }
        if battle.progress >= battle.params.max_progress() {
            won.push(*gadget);
        }
    }

    for (gadget, progress) in charged {
        send(
            world,
            Recipient::Players(viewers_of(world, gadget)),
            progress,
        );
    }
    for gadget in won {
        end(world, gadget, true);
    }
}

/// A kill of the seal's group: 1 for kill monster, else the monster's `kill_score` or the default.
fn kill_progress(params: SealParams, event: &MonsterDied) -> Option<u32> {
    match params {
        SealParams::KillMonster {
            monster_group_id, ..
        } if monster_group_id == event.group_id => Some(1),
        SealParams::EnergyCharge {
            monster_group_id,
            default_kill_charge,
            ..
        } if monster_group_id == event.group_id => {
            let charge = match event.kill_score {
                0 => default_kill_charge,
                score => score,
            };
            (charge != 0).then_some(charge)
        }
        _ => None,
    }
}

pub(crate) fn on_left_scene(world: &mut World, event: &LeftScene) {
    let lost = battles_where(world, |battle| {
        battle.starter == event.uid && battle.scene_id == event.scene_id
    });
    for gadget in lost {
        end(world, gadget, false);
    }
}

/// Official `TeamDeadEvent`: a loss only while the starter is alone in the scene.
pub(crate) fn on_avatar_died(world: &mut World, event: &AvatarDied) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let alone = players_in_scene(world, event.scene).len() <= 1;
    if !alone || !all_dead(world, player) {
        return;
    }

    let lost = battles_where(world, |battle| {
        battle.starter == event.uid && battle.scene == event.scene
    });
    for gadget in lost {
        end(world, gadget, false);
    }
}

/// 039's `leaving` hook: ends while viewers still see the seal and its group still lists it.
pub(crate) fn on_leaving(world: &mut World, gadget: Entity) {
    end_raising(world, gadget, false, raise_now);
}

const TICK: Duration = Duration::from_secs(1);

/// Official energy charge's leash: the starter, and a transfer's destination, within 50 m.
const ENERGY_CHARGE_REACH: f32 = 50.0;

/// On a seal gadget that ran a battle: a despawn skipping `despawn_entities` still loses it.
#[derive(Component)]
#[component(on_despawn = lose_on_despawn)]
struct SealWatch;

fn lose_on_despawn(mut world: DeferredWorld, context: HookContext) {
    let gadget = context.entity;
    world
        .commands()
        .queue(move |world: &mut World| end(world, gadget, false));
}

/// What one second did to a battle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Skip,
    Continue,
    /// Energy charge: everyone left the ring, `EVENT_SEAL_BATTLE_PROGRESS_DECREASE` goes first.
    LeftRing,
    /// Energy charge: the progress notify, then the win.
    Charged,
    Win,
    Lose,
}

fn battles_where(world: &World, wanted: impl Fn(&SealBattle) -> bool) -> Vec<Entity> {
    world
        .resource::<SealBattles>()
        .0
        .iter()
        .filter(|(_, battle)| wanted(battle))
        .map(|(gadget, _)| *gadget)
        .collect()
}

fn now_s(world: &World) -> u64 {
    world.resource::<WallClock>().now().0 / 1000
}

/// Every running battle keeps the time it had left; its next tick sends the moved end time.
pub(crate) fn on_clock_rewound(world: &mut World, rewound: &WallClockRewound) {
    let back = u64::from(rewound.back_secs());
    let mut battles = world.resource_mut::<SealBattles>();
    for battle in battles.0.values_mut() {
        battle.start_s = battle.start_s.saturating_sub(back);
        battle.last_tick_s = battle.last_tick_s.saturating_sub(back);
        battle.fail_start_s = battle.fail_start_s.map(|at| at.saturating_sub(back));
    }
}

fn on_tick(world: &mut World, fired: Fired) {
    let gadget = Entity::from_bits(fired.payload);
    let Some(mut battle) = battle(world, gadget).cloned() else {
        return;
    };
    if !still_valid(world, gadget, &battle) {
        end(world, gadget, false);
        return;
    }

    let now = now_s(world);
    let inside = anyone_inside(world, gadget, &battle);
    let step = match battle.params {
        SealParams::KeepAlive { .. } => keep_alive_step(&mut battle, now, inside),
        SealParams::KillMonster { .. } => kill_monster_step(&battle, now, inside),
        SealParams::EnergyCharge { .. } => {
            let near = starter_near(world, gadget, &battle);
            energy_charge_step(&mut battle, now, near, inside)
        }
    };
    match step {
        Step::Skip => {
            world.resource_mut::<SealBattles>().0.insert(gadget, battle);
        }
        Step::Continue | Step::LeftRing | Step::Charged => {
            if step == Step::LeftRing {
                raise_progress_decrease(world, &battle);
            }

            let progress = progress_notify(&battle);
            world.resource_mut::<SealBattles>().0.insert(gadget, battle);
            send(
                world,
                Recipient::Players(viewers_of(world, gadget)),
                progress,
            );

            if step == Step::Charged {
                end(world, gadget, true);
            }
        }
        Step::Win => end(world, gadget, true),
        Step::Lose => end(world, gadget, false),
    }
}

/// The starter, their current avatar and the gadget all still in the battle's scene.
fn still_valid(world: &World, gadget: Entity, battle: &SealBattle) -> bool {
    let gadget_here = world
        .get::<InScene>(gadget)
        .is_some_and(|at| at.scene == battle.scene);
    let Some(player) = world.resource::<PlayerIndex>().get(battle.starter) else {
        return false;
    };
    let starter_here = world
        .get::<ScenePresence>(player)
        .is_some_and(|presence| presence.scene == battle.scene);

    gadget_here && starter_here && current_avatar(world, player).is_some()
}

/// Any scene player's current avatar strictly within the radius on the plane.
fn anyone_inside(world: &World, gadget: Entity, battle: &SealBattle) -> bool {
    let Some(seal) = world.get::<Transform>(gadget).map(|at| at.pos.xz()) else {
        return false;
    };
    let radius = battle.params.radius() as f32;
    let index = world.resource::<PlayerIndex>();
    players_in_scene(world, battle.scene)
        .into_iter()
        .filter_map(|uid| index.get(uid))
        .filter_map(|player| current_avatar(world, player))
        .filter(|avatar| holds_ring(world, battle, *avatar))
        .filter_map(|avatar| world.get::<Transform>(avatar))
        .any(|at| at.pos.xz().distance(seal) < radius)
}

/// Only official's energy charge leaves a dead avatar out of the ring.
fn holds_ring(world: &World, battle: &SealBattle, avatar: Entity) -> bool {
    battle.params.kind() != SealKind::EnergyCharge
        || world
            .get::<Life>(avatar)
            .is_some_and(|life| life.state == LifeState::Alive)
}

/// The starter's current avatar, and the destination of a transfer under way, near the seal.
fn starter_near(world: &World, gadget: Entity, battle: &SealBattle) -> bool {
    let Some(seal) = world.get::<Transform>(gadget).map(|at| at.pos.xz()) else {
        return false;
    };
    let Some(player) = world.resource::<PlayerIndex>().get(battle.starter) else {
        return false;
    };

    let near = |pos: Vec3| pos.xz().distance(seal) < ENERGY_CHARGE_REACH;
    let avatar_near = current_avatar(world, player)
        .and_then(|avatar| world.get::<Transform>(avatar))
        .is_some_and(|at| near(at.pos));
    let bound_away = world
        .get::<Entering>(player)
        .is_some_and(|entering| !near(entering.dest.pos));

    avatar_near && !bound_away
}

/// Official `SealKeepAliveBattle::onTimer`; a tick that crosses the edge changes nothing.
fn keep_alive_step(battle: &mut SealBattle, now: u64, inside: bool) -> Step {
    let SealParams::KeepAlive {
        max_progress,
        in_add,
        out_sub,
        fail_time,
        ..
    } = battle.params
    else {
        return Step::Lose;
    };
    if battle.last_tick_s != 0 && battle.last_tick_s >= now {
        return Step::Skip;
    }
    if battle.last_tick_s == 0 {
        battle.last_tick_s = now;
    }
    let elapsed = u32::try_from(now - battle.last_tick_s).unwrap_or(u32::MAX);

    match (battle.was_inside, inside) {
        (true, true) => {
            battle.progress = battle
                .progress
                .saturating_add(in_add.saturating_mul(elapsed));
            if battle.progress >= max_progress {
                return Step::Win;
            }
        }
        (false, false) => {
            if battle.progress > 0 {
                battle.fail_start_s = None;
            } else if battle.fail_start_s.is_none() {
                battle.fail_start_s = Some(now);
            }
            if let Some(fail_start) = battle.fail_start_s
                && fail_start < now
                && now - fail_start >= u64::from(fail_time)
            {
                return Step::Lose;
            }
            battle.progress = battle
                .progress
                .saturating_sub(out_sub.saturating_mul(elapsed));
        }
        _ => {}
    }
    battle.was_inside = inside;
    battle.last_tick_s = now;

    Step::Continue
}

/// Official `SealKillMonsterBattle::onTimer`: nobody inside for one tick loses it.
fn kill_monster_step(battle: &SealBattle, now: u64, inside: bool) -> Step {
    let SealParams::KillMonster { kill_time, .. } = battle.params else {
        return Step::Lose;
    };
    if now > battle.start_s && now - battle.start_s > u64::from(kill_time) {
        return Step::Lose;
    }
    if !inside {
        return Step::Lose;
    }

    Step::Continue
}

/// Official `SealEnergyChargeBattle::onTimer`: charge or decline only on staying in or out.
fn energy_charge_step(battle: &mut SealBattle, now: u64, near: bool, inside: bool) -> Step {
    let SealParams::EnergyCharge {
        max_energy,
        battle_time,
        auto_charge,
        auto_decline,
        ..
    } = battle.params
    else {
        return Step::Lose;
    };
    if battle.last_tick_s == 0 {
        battle.last_tick_s = now;
        return Step::Skip;
    }
    if battle.last_tick_s >= now {
        return Step::Skip;
    }
    let timed_out = now > battle.start_s && now - battle.start_s > u64::from(battle_time);
    if timed_out || !near {
        return Step::Lose;
    }

    let elapsed = u32::try_from(now - battle.last_tick_s).unwrap_or(u32::MAX);
    let left = battle.was_inside && !inside;
    match (battle.was_inside, inside) {
        (true, true) => {
            let charge = auto_charge.saturating_mul(elapsed);
            battle.progress = battle.progress.saturating_add(charge);
        }
        (false, false) => {
            let decline = auto_decline.saturating_mul(elapsed);
            battle.progress = battle.progress.saturating_sub(decline);
        }
        _ => {}
    }
    battle.was_inside = inside;
    battle.last_tick_s = now;

    if battle.progress >= max_energy {
        Step::Charged
    } else if left {
        Step::LeftRing
    } else {
        Step::Continue
    }
}

/// Official raises it on the seal's group with the seal as source and the starter as uid.
fn raise_progress_decrease(world: &mut World, battle: &SealBattle) {
    let evt = ScriptEvent {
        param1: battle.config_id.0.into(),
        source_eid: Some(battle.entity_id),
        uid: Some(battle.starter),
        ..ScriptEvent::default()
    };
    let target = GroupTarget::Group(battle.group);
    let decrease = GroupEvent::new(EventType::SealBattleProgressDecrease, target, evt);
    raise(world, decrease);
}

fn progress_notify(battle: &SealBattle) -> SealBattleProgressNotify {
    let end_s = match battle.params {
        SealParams::KillMonster { kill_time, .. } => battle.start_s + u64::from(kill_time),
        SealParams::EnergyCharge { battle_time, .. } => battle.start_s + u64::from(battle_time),
        SealParams::KeepAlive { .. } => 0,
    };

    SealBattleProgressNotify {
        end_time: u32::try_from(end_s).unwrap_or(u32::MAX),
        progress: battle.progress,
        seal_entity_id: battle.entity_id.raw(),
        max_progress: battle.params.max_progress(),
        seal_radius: battle.params.radius(),
        ..SealBattleProgressNotify::default()
    }
}

/// Official `battleEnd`: the battle goes first, then the group event, the notify and the event.
fn end(world: &mut World, gadget: Entity, win: bool) {
    end_raising(world, gadget, win, raise);
}

fn end_raising(world: &mut World, gadget: Entity, win: bool, raise: fn(&mut World, GroupEvent)) {
    let Some(battle) = world.resource_mut::<SealBattles>().0.remove(&gadget) else {
        return;
    };
    cancel(world, battle.timer);

    let evt = ScriptEvent {
        param1: battle.config_id.0.into(),
        param2: i64::from(win),
        source_eid: Some(battle.entity_id),
        uid: Some(battle.starter),
        ..ScriptEvent::default()
    };
    let target = GroupTarget::Group(battle.group);
    raise(
        world,
        GroupEvent::new(EventType::SealBattleEnd, target, evt),
    );
    // A gadget already gone has no viewers left; its scene stands in for them.
    let to = match world.get::<InScene>(gadget) {
        Some(_) => Recipient::Players(viewers_of(world, gadget)),
        None => Recipient::Scene {
            scene: battle.scene,
            except: None,
        },
    };
    let notify = SealBattleEndNotify {
        is_win: win,
        seal_entity_id: battle.entity_id.raw(),
        ..SealBattleEndNotify::default()
    };
    send(world, to, notify);
    let ended = SealBattleEnded {
        uid: battle.starter,
        kind: battle.params.kind(),
        scene_id: battle.scene_id,
        group_id: battle.group_id,
        config_id: battle.config_id,
        win,
    };
    emit(world, ended);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::VisionType;
    use open_shen_types::{ItemLimitType, MonsterId, Vec3};
    use open_shen_world_gadget::MonsterKind;
    use open_shen_world_group::group::MemberKind;
    use open_shen_world_group::member;
    use open_shen_world_scene::enter::{TransferDest, TransferReason, begin_transfer};
    use open_shen_world_scene::entity::{VisionContext, despawn_entities};

    use super::*;
    use crate::testing::*;

    fn seal(harness: &mut Harness) -> Entity {
        let group = harness.load_control_group();
        member(&harness.world, group, MemberKind::Gadget, SEAL_CONFIG).unwrap()
    }

    fn kill_monster(kill_time: u32) -> SealParams {
        SealParams::KillMonster {
            radius: 18,
            max_progress: 2,
            kill_time,
            monster_group_id: GroupId(77),
        }
    }

    fn keep_alive() -> SealParams {
        SealParams::KeepAlive {
            radius: 10,
            max_progress: 3,
            in_add: 1,
            out_sub: 2,
            fail_time: 2,
        }
    }

    fn energy_charge(auto_charge: u32, default_kill_charge: u32) -> SealParams {
        SealParams::EnergyCharge {
            radius: 10,
            max_energy: 10,
            battle_time: 100,
            monster_group_id: GroupId(77),
            auto_charge,
            auto_decline: 1,
            default_kill_charge,
        }
    }

    fn died(harness: &Harness, group_id: GroupId) -> MonsterDied {
        MonsterDied {
            scene: harness.scene(),
            entity_id: EntityId::from_raw(1),
            pos: Vec3::ZERO,
            rot: Vec3::ZERO,
            room: 0,
            killer: Some(OWNER),
            monster_id: MonsterId(1),
            group_id,
            config_id: ConfigId(1),
            owners: vec![OWNER],
            script_drop_owners: vec![OWNER],
            kill_drop_owners: vec![OWNER],
            kind: MonsterKind::Unknown,
            drop: None,
            drop_tag: None,
            drop_limit: ItemLimitType::NONE,
            level: 1,
            kill_drop: None,
            kill_score: 0,
        }
    }

    fn progress(harness: &Harness, gadget: Entity) -> u32 {
        battle(&harness.world, gadget).unwrap().progress
    }

    /// Puts the owner's current avatar `distance` metres from the seal on the plane.
    fn stand_at(harness: &mut Harness, distance: f32) {
        let player = harness.player(OWNER);
        let avatar = open_shen_world_scene::team::current_avatar(&harness.world, player).unwrap();
        let pos = Vec3::new(SEAL_POS.x + distance, 0.0, SEAL_POS.z);
        harness.world.get_mut::<Transform>(avatar).unwrap().pos = pos;
    }

    #[test]
    fn a_kill_monster_seal_counts_kills_of_its_group_only() {
        let mut harness = Harness::new();
        let gadget = seal(&mut harness);
        start(&mut harness.world, gadget, OWNER, kill_monster(100)).unwrap();
        harness.sequence();

        let other = died(&harness, GroupId(5));
        emit(&mut harness.world, other);
        let ours = died(&harness, GroupId(77));
        emit(&mut harness.world, ours.clone());
        harness.settle();
        assert_eq!(battle(&harness.world, gadget).unwrap().progress, 1);

        emit(&mut harness.world, ours);
        harness.settle();

        assert!(battle(&harness.world, gadget).is_none());
        let ended = harness.events::<SealBattleEnded>();
        assert_eq!((ended[0].win, ended[0].kind), (true, SealKind::KillMonster));
        assert_eq!(
            (ended[0].group_id, ended[0].config_id),
            (CONTROL_GROUP, SEAL_CONFIG)
        );
        assert_eq!(harness.sequence(), ["9 19 91 1"]);
        assert!(harness.sent::<SealBattleEndNotify>()[0].1.is_win);
    }

    #[test]
    fn a_seal_battle_is_lost_when_time_runs_out() {
        let mut harness = Harness::new();
        let gadget = seal(&mut harness);
        start(&mut harness.world, gadget, OWNER, kill_monster(5)).unwrap();
        harness.sequence();

        harness.advance(Duration::from_secs(5));
        assert!(battle(&harness.world, gadget).is_some());
        harness.advance(Duration::from_secs(1));

        assert!(battle(&harness.world, gadget).is_none());
        assert!(!harness.events::<SealBattleEnded>()[0].win);
        assert_eq!(harness.sequence(), ["9 19 91 0"]);
    }

    #[test]
    fn a_kill_monster_seal_is_lost_the_first_second_nobody_stands_inside() {
        let mut harness = Harness::new();
        let gadget = seal(&mut harness);
        start(&mut harness.world, gadget, OWNER, kill_monster(100)).unwrap();
        harness.advance(Duration::from_secs(1));
        let progress = harness.sent::<SealBattleProgressNotify>();
        assert_eq!(progress[0].1.end_time, 1_700_000_100);

        stand_at(&mut harness, 18.0);
        harness.advance(Duration::from_secs(1));

        assert!(battle(&harness.world, gadget).is_none());
        assert!(!harness.events::<SealBattleEnded>()[0].win);
    }

    #[test]
    fn a_clock_set_back_keeps_a_seal_battle_its_remaining_time() {
        let mut harness = Harness::new();
        let gadget = seal(&mut harness);
        start(&mut harness.world, gadget, OWNER, kill_monster(100)).unwrap();
        harness.advance(Duration::from_secs(1));
        harness.sent::<SealBattleProgressNotify>();

        let now = harness.world.resource::<WallClock>().now();
        rewind_wall_clock(
            &mut harness.world,
            now.saturating_sub(Duration::from_secs(3600)),
        );
        harness.settle();
        harness.advance(Duration::from_secs(1));
        let progress = harness.sent::<SealBattleProgressNotify>();
        harness.advance(Duration::from_secs(98));
        let before_the_end = battle(&harness.world, gadget).is_some();
        harness.advance(Duration::from_secs(1));

        assert_eq!(progress[0].1.end_time, 1_700_000_100 - 3600);
        assert!(before_the_end);
        assert!(battle(&harness.world, gadget).is_none());
        assert!(!harness.events::<SealBattleEnded>()[0].win);
    }

    #[test]
    fn keep_alive_gains_only_while_staying_inside() {
        let mut harness = Harness::new();
        let gadget = seal(&mut harness);
        start(&mut harness.world, gadget, OWNER, keep_alive()).unwrap();

        harness.advance(Duration::from_secs(3));
        assert_eq!(battle(&harness.world, gadget).unwrap().progress, 2);
        harness.advance(Duration::from_secs(1));

        assert!(harness.events::<SealBattleEnded>()[0].win);
    }

    #[test]
    fn keep_alive_fails_once_it_sat_at_zero_for_the_fail_time() {
        let mut harness = Harness::new();
        let gadget = seal(&mut harness);
        stand_at(&mut harness, 50.0);
        start(&mut harness.world, gadget, OWNER, keep_alive()).unwrap();

        harness.advance(Duration::from_secs(2));
        assert!(battle(&harness.world, gadget).is_some());
        harness.advance(Duration::from_secs(1));

        assert!(!harness.events::<SealBattleEnded>()[0].win);
    }

    #[test]
    fn the_starter_leaving_the_scene_loses_the_battle() {
        let mut harness = Harness::new();
        let gadget = seal(&mut harness);
        start(&mut harness.world, gadget, OWNER, kill_monster(100)).unwrap();

        harness.transfer(OWNER, OTHER_SCENE);

        assert!(battle(&harness.world, gadget).is_none());
        assert!(!harness.events::<SealBattleEnded>()[0].win);
    }

    #[test]
    fn a_seal_battle_is_lost_at_once_when_its_gadget_despawns() {
        let mut harness = Harness::new();
        let gadget = seal(&mut harness);
        start(&mut harness.world, gadget, OWNER, kill_monster(100)).unwrap();
        harness.sequence();
        harness.drain();

        harness.world.despawn(gadget);
        harness.settle();

        assert!(battle(&harness.world, gadget).is_none());
        assert!(!harness.events::<SealBattleEnded>()[0].win);
        assert_eq!(harness.sequence(), ["9 19 91 0"]);
        let ends = harness.sent::<SealBattleEndNotify>();
        let scene = harness.scene();
        assert_eq!(
            ends[0].0,
            Recipient::Scene {
                scene,
                except: None
            }
        );
    }

    #[test]
    fn a_seal_leaving_the_scene_ends_its_battle_for_its_viewers_before_the_disappear() {
        let mut harness = Harness::new();
        let gadget = seal(&mut harness);
        start(&mut harness.world, gadget, OWNER, kill_monster(100)).unwrap();
        harness.sequence();
        harness.drain();
        let viewers = viewers_of(&harness.world, gadget);
        assert!(!viewers.is_empty());

        let miss = VisionContext {
            kind: VisionType::MISS,
            param: 0,
        };
        despawn_entities(&mut harness.world, &[gadget], miss);
        harness.settle();

        assert!(battle(&harness.world, gadget).is_none());
        assert!(!harness.events::<SealBattleEnded>()[0].win);
        assert_eq!(harness.sequence(), ["9 19 91 0"]);
        let ends = harness.sent::<SealBattleEndNotify>();
        assert_eq!(ends.len(), 1);
        assert_eq!(ends[0].0, Recipient::Players(viewers));
    }

    #[test]
    fn a_seal_end_trigger_condition_still_finds_the_leaving_seal_in_its_group() {
        let mut harness = Harness::new();
        let gadget = seal(&mut harness);
        start(&mut harness.world, gadget, OWNER, kill_monster(100)).unwrap();
        harness.sequence();

        let miss = VisionContext {
            kind: VisionType::MISS,
            param: 0,
        };
        despawn_entities(&mut harness.world, &[gadget], miss);
        harness.settle();

        assert_eq!(harness.sequence(), ["9 19 91 0"]);
    }

    #[test]
    fn a_second_battle_on_one_seal_is_refused() {
        let mut harness = Harness::new();
        let gadget = seal(&mut harness);
        start(&mut harness.world, gadget, OWNER, kill_monster(100)).unwrap();
        harness.settle();
        assert_eq!(harness.sent::<SealBattleBeginNotify>().len(), 1);

        let busy = start(&mut harness.world, gadget, OWNER, energy_charge(1, 1));

        assert!(matches!(busy, Err(PlayError::SealBusy)));
    }

    #[test]
    fn an_energy_charge_seal_charges_by_kill_score_else_its_default_from_its_group_only() {
        let mut harness = Harness::new();
        let gadget = seal(&mut harness);
        start(&mut harness.world, gadget, OWNER, energy_charge(0, 3)).unwrap();
        let begin = harness.sent::<SealBattleBeginNotify>();
        assert_eq!(
            (begin[0].1.seal_max_progress, begin[0].1.seal_radius),
            (10, 10)
        );
        harness.sequence();

        let other = died(&harness, GroupId(5));
        emit(&mut harness.world, other);
        let unscored = died(&harness, GroupId(77));
        emit(&mut harness.world, unscored);
        harness.settle();
        assert_eq!(progress(&harness, gadget), 3);
        let charged = harness.sent::<SealBattleProgressNotify>();
        assert_eq!(charged.len(), 1);
        assert_eq!(
            (charged[0].1.progress, charged[0].1.end_time),
            (3, 1_700_000_100)
        );

        let scored = MonsterDied {
            kill_score: 7,
            ..died(&harness, GroupId(77))
        };
        emit(&mut harness.world, scored);
        harness.settle();

        assert_eq!(harness.sent::<SealBattleProgressNotify>()[0].1.progress, 10);
        assert!(battle(&harness.world, gadget).is_none());
        assert!(harness.events::<SealBattleEnded>()[0].win);
        assert_eq!(harness.sequence(), ["9 19 91 1"]);
    }

    #[test]
    fn a_kill_worth_no_charge_leaves_an_energy_charge_seal_as_it_was() {
        let mut harness = Harness::new();
        let gadget = seal(&mut harness);
        start(&mut harness.world, gadget, OWNER, energy_charge(0, 0)).unwrap();

        let ours = died(&harness, GroupId(77));
        emit(&mut harness.world, ours);
        harness.settle();

        assert_eq!(progress(&harness, gadget), 0);
        assert!(harness.sent::<SealBattleProgressNotify>().is_empty());
    }

    #[test]
    fn an_energy_charge_seal_charges_while_someone_stays_inside_and_declines_while_nobody_is() {
        let mut harness = Harness::new();
        let gadget = seal(&mut harness);
        start(&mut harness.world, gadget, OWNER, energy_charge(2, 0)).unwrap();
        harness.sequence();

        harness.advance(Duration::from_secs(1));
        assert!(harness.sent::<SealBattleProgressNotify>().is_empty());
        harness.advance(Duration::from_secs(1));
        assert_eq!(harness.sent::<SealBattleProgressNotify>().len(), 1);
        harness.advance(Duration::from_secs(2));
        assert_eq!(progress(&harness, gadget), 4);

        stand_at(&mut harness, 20.0);
        harness.advance(Duration::from_secs(1));
        assert_eq!(progress(&harness, gadget), 4);
        assert_eq!(harness.sequence(), ["9 52 91 0"]);
        harness.advance(Duration::from_secs(2));

        assert_eq!(progress(&harness, gadget), 2);
        assert!(harness.sequence().is_empty());
    }

    #[test]
    fn an_energy_charge_seal_is_won_once_charged_to_its_max_energy() {
        let mut harness = Harness::new();
        let gadget = seal(&mut harness);
        start(&mut harness.world, gadget, OWNER, energy_charge(5, 0)).unwrap();

        harness.advance(Duration::from_secs(3));
        assert_eq!(progress(&harness, gadget), 5);
        harness.advance(Duration::from_secs(1));

        let last = harness.sent::<SealBattleProgressNotify>().pop().unwrap();
        assert_eq!(last.1.progress, 10);
        assert!(battle(&harness.world, gadget).is_none());
        let ended = harness.events::<SealBattleEnded>();
        assert_eq!(
            (ended[0].win, ended[0].kind),
            (true, SealKind::EnergyCharge)
        );
    }

    #[test]
    fn a_dead_avatar_in_the_ring_leaves_an_energy_charge_seal() {
        let mut harness = Harness::new();
        let gadget = seal(&mut harness);
        start(&mut harness.world, gadget, OWNER, energy_charge(2, 0)).unwrap();
        harness.advance(Duration::from_secs(2));
        harness.sequence();

        let player = harness.player(OWNER);
        let avatar = current_avatar(&harness.world, player).unwrap();
        harness.world.get_mut::<Life>(avatar).unwrap().state = LifeState::Dead;
        harness.advance(Duration::from_secs(1));

        assert_eq!(progress(&harness, gadget), 0);
        assert_eq!(harness.sequence(), ["9 52 91 0"]);
    }

    #[test]
    fn an_energy_charge_seal_is_lost_past_its_battle_time() {
        let mut harness = Harness::new();
        let gadget = seal(&mut harness);
        start(&mut harness.world, gadget, OWNER, energy_charge(0, 0)).unwrap();

        harness.advance(Duration::from_secs(100));
        assert!(battle(&harness.world, gadget).is_some());
        harness.advance(Duration::from_secs(1));

        assert!(battle(&harness.world, gadget).is_none());
        assert!(!harness.events::<SealBattleEnded>()[0].win);
    }

    #[test]
    fn an_energy_charge_seal_is_lost_with_its_starter_50_m_away() {
        let mut harness = Harness::new();
        let gadget = seal(&mut harness);
        start(&mut harness.world, gadget, OWNER, energy_charge(0, 0)).unwrap();
        harness.advance(Duration::from_secs(1));
        stand_at(&mut harness, 49.0);
        harness.advance(Duration::from_secs(1));
        assert!(battle(&harness.world, gadget).is_some());

        stand_at(&mut harness, 50.0);
        harness.advance(Duration::from_secs(1));

        assert!(battle(&harness.world, gadget).is_none());
        assert!(!harness.events::<SealBattleEnded>()[0].win);
    }

    #[test]
    fn a_starter_bound_50_m_away_is_out_of_an_energy_charge_seals_reach() {
        let mut harness = Harness::new();
        let gadget = seal(&mut harness);
        start(&mut harness.world, gadget, OWNER, energy_charge(0, 0)).unwrap();
        let started = battle(&harness.world, gadget).cloned().unwrap();
        assert!(starter_near(&harness.world, gadget, &started));

        let player = harness.player(OWNER);
        let dest = TransferDest::Pos {
            scene_id: BIG_WORLD,
            pos: Vec3::new(SEAL_POS.x + 50.0, 0.0, SEAL_POS.z),
            rot: None,
        };
        begin_transfer(&mut harness.world, player, dest, TransferReason::Gm).unwrap();

        assert!(!starter_near(&harness.world, gadget, &started));
    }

    #[test]
    fn a_non_seal_entity_is_refused() {
        let mut harness = Harness::new();
        let player = harness.player(OWNER);

        let refused = start(&mut harness.world, player, OWNER, keep_alive());

        assert!(matches!(refused, Err(PlayError::NotASeal)));
    }
}
