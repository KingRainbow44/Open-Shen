//! Tower levels, official `PlayerTowerComp`'s world half: level entry, star conditions, buffs.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    DungeonDataType, TowerLevelStarCondData, TowerLevelStarCondNotify,
    TowerMiddleLevelChangeTeamNotify,
};
use open_shen_resources::TowerCond;
use open_shen_types::{
    ConfigId, DungeonId, GadgetId, GroupId, Guid, PointId, Retcode, SceneId, Uid, Vec3,
};
use open_shen_world_combat::{
    AvatarBeaten, BuffId, CreatureHurt, DungeonFightStatistic, FightProps, TeamBuffs,
    add_team_buff, del_all_buffs, del_team_buff_id,
};
use open_shen_world_gadget::{Gadget, SceneReviseLevel};
use open_shen_world_group::challenge::cond::Cond;
use open_shen_world_group::challenge::{
    ChallengeFinished, ChallengeIndex, ChallengeSlots, ChallengeStarted, SceneDungeonType,
};
use open_shen_world_group::find_group;
use open_shen_world_group::group::{GroupMembers, MemberKind};
use open_shen_world_group::persist::DeadGroups;
use open_shen_world_scene::enter::{Entering, ScenePresence, is_entering};
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::events::{SceneTeamChanged, TransferFinished};
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::location::PlayerLocation;
use open_shen_world_scene::movement::SpeedSamples;
use open_shen_world_scene::scene::{SceneLayouts, reinstate_scene, retire_scene, scene_entity};
use open_shen_world_scene::team::current_avatar;
use tracing::warn;

use crate::combat_end::{self, CombatEnd};
use crate::def::DungeonDef;
use crate::enter::{EnterPlan, ReturnPoint, enter};
use crate::error::DungeonError;
use crate::instance::{DungeonPhase, DungeonScene, dungeon_of, scene_ms};
use crate::level_config::add_level_config_set;
use crate::settle::{DungeonOutcome, DungeonSettled, settle};

const TICK: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, PartialEq)]
pub struct TowerLevelPlan {
    /// 070's counter, echoed back so a stale settle is told apart.
    pub attempt: u32,
    pub dungeon_id: DungeonId,
    pub floor_id: u32,
    pub level_index: u32,
    pub entry_point: Option<(SceneId, PointId)>,
    /// Team buffs put on at each arrival.
    pub buffs: Vec<BuffId>,
    pub stars: Vec<StarCond>,
    /// The level row's `monsterLevel`, added to every group member's level.
    pub monster_level: u32,
    /// 070's chosen tower teams, team 1 first.
    pub teams: Vec<Vec<Guid>>,
    /// The schedule row's `monthlyLevelConfigId`, 0 without a schedule.
    pub monthly_level_config_id: u32,
    /// The floor row's `floorLevelConfigId`.
    pub floor_level_config_id: u32,
}

/// Official `TowerCondType`, as `isTowerConditionMeet` reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StarCond {
    LeftTime {
        lower: ChallengeIndex,
        upper: ChallengeIndex,
        seconds: u32,
    },
    GadgetHp {
        group: GroupId,
        config: ConfigId,
        percent: u32,
    },
    /// A type or argument count official answers false for.
    Never,
}

impl StarCond {
    pub fn from_row(cond: &TowerCond) -> Self {
        let (lower, upper) = (&cond.argument_list, &cond.argument_list_upper);
        match (cond.tower_cond_type.as_str(), lower.as_slice()) {
            ("TOWER_COND_CHALLENGE_LEFT_TIME_MORE_THAN", &[lower, seconds]) if upper.len() == 2 => {
                Self::LeftTime {
                    lower: ChallengeIndex(lower),
                    upper: ChallengeIndex(upper[0]),
                    seconds,
                }
            }
            ("TOWER_COND_LEFT_HP_GREATER_THAN", &[group, config, percent]) => Self::GadgetHp {
                group: GroupId(group),
                config: ConfigId(config),
                percent,
            },
            _ => Self::Never,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    Live,
    Settle,
}

/// Official `isTowerConditionMeet`; `left_time` is the scene's smallest for a challenge index.
pub fn star_met(
    cond: &StarCond,
    moment: Moment,
    left_time: impl Fn(ChallengeIndex) -> Option<u32>,
    gadget_hp: impl Fn(GroupId, ConfigId) -> Option<f32>,
) -> bool {
    match *cond {
        StarCond::LeftTime {
            lower,
            upper,
            seconds,
        } => {
            let left = match moment {
                Moment::Live => left_time(lower)
                    .or_else(|| left_time(upper))
                    .unwrap_or(u32::MAX),
                Moment::Settle => left_time(lower).unwrap_or(0),
            };
            left >= seconds
        }
        StarCond::GadgetHp {
            group,
            config,
            percent,
        } => gadget_hp(group, config)
            .is_some_and(|ratio| ratio - percent as f32 / 100.0 > -f32::EPSILON),
        StarCond::Never => false,
    }
}

#[derive(Clone, Debug)]
enum Timing {
    Live(Cond),
    Done(u32),
}

/// On a tower level's scene entity while its run lasts.
#[derive(Component, Clone, Debug)]
pub struct TowerRun {
    pub uid: Uid,
    pub attempt: u32,
    pub floor_id: u32,
    pub level_index: u32,
    pub buffs: Vec<BuffId>,
    pub stars: Vec<StarCond>,
    pub teams: Vec<Vec<Guid>>,
    /// Official `cur_tower_team_id`, 1 at entry.
    pub team: u32,
    /// The last immediate pick, put on again for a later team.
    immediate: Option<BuffId>,
    /// The immediate pick waiting for the later team to reach the field.
    rebuff: Option<BuffId>,
    /// Immediate picks made on the way in, put on once at the arrival.
    pending: Vec<BuffId>,
    /// 1-based indices of the conditions failed at the last check.
    failed: BTreeSet<u32>,
    /// Official `is_hurt_`: an avatar of the run's player took a damaging hit.
    hurt: bool,
    /// Official `gadget_hurt_set_`.
    hurt_gadgets: BTreeSet<GadgetId>,
    timing: BTreeMap<(GroupId, ChallengeIndex), Timing>,
    timer: Option<TimerId>,
}

impl TowerRun {
    /// A run as `enter_level` starts it, on team 1 with no pick yet.
    pub fn new(uid: Uid, plan: TowerLevelPlan) -> Self {
        Self {
            uid,
            attempt: plan.attempt,
            floor_id: plan.floor_id,
            level_index: plan.level_index,
            buffs: plan.buffs,
            stars: plan.stars,
            teams: plan.teams,
            team: 1,
            immediate: None,
            rebuff: None,
            pending: Vec::new(),
            failed: BTreeSet::new(),
            hurt: false,
            hurt_gadgets: BTreeSet::new(),
            timing: BTreeMap::new(),
            timer: None,
        }
    }

    /// Official `DungeonScene::getChallengeLeftTime`: the smallest over the scene's groups.
    fn left_time(&self, index: ChallengeIndex, now_ms: u64) -> Option<u32> {
        self.timing
            .iter()
            .filter(|((_, at), _)| *at == index)
            .filter_map(|(_, timing)| match timing {
                Timing::Live(cond) => cond.left_time_s(now_ms),
                Timing::Done(left) => Some(*left),
            })
            .min()
    }

    /// 1-based indices of the conditions met at `moment`.
    fn met(&self, world: &World, scene: Entity, moment: Moment) -> BTreeSet<u32> {
        let now_ms = scene_ms(world, scene);
        let left_time = |index| self.left_time(index, now_ms);
        let gadget_hp = |group, config| gadget_hp(world, scene, group, config);
        (1..)
            .zip(&self.stars)
            .filter(|(_, cond)| star_met(cond, moment, left_time, gadget_hp))
            .map(|(index, _)| index)
            .collect()
    }
}

fn gadget_hp(world: &World, scene: Entity, group: GroupId, config: ConfigId) -> Option<f32> {
    let group = find_group(world, scene, group)?;
    let gadget = world
        .get::<GroupMembers>(group)?
        .get(MemberKind::Gadget, config)?;
    let props = world.get::<FightProps>(gadget)?;
    if props.max_hp() <= 0.0 {
        return Some(0.0);
    }
    Some((props.cur_hp() / props.max_hp()).min(1.0))
}

/// Outcomes of levels a teleport or logout despawned mid-run, until 032 takes them at the settle.
#[derive(Resource, Default)]
pub(crate) struct DespawnedLevels(HashMap<Entity, TowerOutcome>);

#[derive(Clone, Debug, PartialEq)]
pub struct TowerOutcome {
    pub uid: Uid,
    pub attempt: u32,
    /// 1-based indices of the conditions met at settle.
    pub finished_conds: Vec<u32>,
    /// An avatar of the player took a damaging hit in the level.
    pub hurt: bool,
    pub hurt_gadgets: BTreeSet<GadgetId>,
    pub fight: DungeonFightStatistic,
}

/// `enter_level` refused the attempt; 070 goes back to `live`, else to its chosen teams.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TowerEnterFailed {
    pub uid: Uid,
    pub attempt: u32,
    /// The attempt of a level not yet settled that the player stands in or is heading to.
    pub live: Option<u32>,
}

impl Event for TowerEnterFailed {}

/// `set_up_team` chose the tower team; the seam fields `guids`, then `field_team` or `keep_team`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TowerTeamSetUp {
    pub uid: Uid,
    pub guids: Vec<Guid>,
}

impl Event for TowerTeamSetUp {}

/// Official `enterTowerLevelDungeon`; an `Err` also emits `TowerEnterFailed`.
pub fn enter_level(
    world: &mut World,
    player: Entity,
    plan: TowerLevelPlan,
) -> Result<Entity, DungeonError> {
    let id = plan.dungeon_id;
    let uid = world
        .get::<PlayerUid>(player)
        .ok_or(DungeonError::Refused(id, Retcode::FAIL))?
        .0;
    let attempt = plan.attempt;
    let entered = if is_entering(world, player) {
        Err(DungeonError::Refused(id, Retcode::FAIL))
    } else {
        try_enter(world, player, uid, plan)
    };
    if entered.is_err() {
        let live = live_level(world, player, uid)
            .and_then(|scene| world.get::<TowerRun>(scene))
            .map(|run| run.attempt);
        emit(world, TowerEnterFailed { uid, attempt, live });
    }
    entered
}

/// Official `PlayerTowerComp::isInTowerLevel`: the player stands in a tower level, settled or not.
pub fn in_level(world: &World, player: Entity) -> bool {
    dungeon_of(world, player).is_some_and(|scene| world.get::<TowerRun>(scene).is_some())
}

/// A tower level of `uid` not yet settled, where the player is heading or stands.
fn live_level(world: &World, player: Entity, uid: Uid) -> Option<Entity> {
    let heading = world
        .get::<Entering>(player)
        .and_then(|entering| scene_entity(world, entering.dest.scene_id));
    let here = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene);
    [heading, here].into_iter().flatten().find(|scene| {
        let ours = world
            .get::<TowerRun>(*scene)
            .is_some_and(|run| run.uid == uid);
        ours && is_open(world, *scene)
    })
}

/// Official `getDungeonResult() == DUNGEON_RESULT_NONE`.
fn is_open(world: &World, scene: Entity) -> bool {
    world.get::<DungeonScene>(scene).is_some_and(|instance| {
        matches!(
            instance.phase,
            DungeonPhase::Created | DungeonPhase::Running
        )
    })
}

/// A level left for the next or a retry, taken off its scene so `enter` lets the player go.
struct Left {
    scene: Entity,
    instance: DungeonScene,
    kind: Option<SceneDungeonType>,
    back: Option<ReturnPoint>,
}

fn try_enter(
    world: &mut World,
    player: Entity,
    uid: Uid,
    plan: TowerLevelPlan,
) -> Result<Entity, DungeonError> {
    let left = leave_level(world, player);
    // Official `enterDungeon` makes a new scene, so a retry leaves this one for a fresh instance.
    let retired = left
        .as_ref()
        .filter(|left| scene_of(world, plan.dungeon_id) == Some(left.instance.def.scene_id))
        .map(|left| left.scene);
    if let Some(scene) = retired {
        retire_scene(world, scene);
    }
    // `create` forgets the id's dead groups, which the old level keeps if the retry is refused.
    let dead = retired.and_then(|_| owner_dead_groups(world));

    let entry = EnterPlan {
        dungeon_id: plan.dungeon_id,
        entry_point: plan.entry_point,
        arrival: None,
        players: vec![player],
    };
    let scene = match enter(world, entry) {
        Ok(scene) => scene,
        Err(error) => {
            if let Some(scene) = retired {
                reinstate_scene(world, scene);
            }
            if let Some((owner, dead)) = dead {
                world.entity_mut(owner).insert(dead);
            }
            if let Some(left) = left {
                put_back(world, left);
            }
            return Err(error);
        }
    };

    if let Some(left) = left {
        if let Some(back) = left.back {
            world.entity_mut(player).insert(back);
        }
        retire(world, left);
    }
    // Official clears them before the entry; after it here, so a refusal keeps the live ones.
    del_all_buffs(world, player);
    let monthly = DungeonDataType::DUNGEON_DATA_TOWER_MONTHLY_LEVEL_CONFIG_ID;
    add_level_config_set(world, scene, monthly, plan.monthly_level_config_id);
    let floor = DungeonDataType::DUNGEON_DATA_TOWER_FLOOR_LEVEL_CONFIG_ID;
    add_level_config_set(world, scene, floor, plan.floor_level_config_id);
    // After `enter`: the level's revise level wins over the instance's; groups load on arrival.
    let revise = SceneReviseLevel(plan.monster_level);
    let fight = DungeonFightStatistic::default();
    world
        .entity_mut(scene)
        .insert((revise, TowerRun::new(uid, plan), fight));
    Ok(scene)
}

fn leave_level(world: &mut World, player: Entity) -> Option<Left> {
    let scene = dungeon_of(world, player)?;
    world.get::<TowerRun>(scene)?;
    let back = world.get::<ReturnPoint>(player).copied();
    let mut entity = world.entity_mut(scene);
    let instance = entity.take::<DungeonScene>()?;
    let kind = entity.take::<SceneDungeonType>();
    Some(Left {
        scene,
        instance,
        kind,
        back,
    })
}

fn owner_dead_groups(world: &World) -> Option<(Entity, DeadGroups)> {
    let owner = world.resource::<WorldOwner>().uid;
    let player = world.resource::<PlayerIndex>().get(owner)?;
    let dead = world.get::<DeadGroups>(player)?.clone();

    Some((player, dead))
}

fn scene_of(world: &World, dungeon_id: DungeonId) -> Option<SceneId> {
    let def = DungeonDef::resolve(world.resource::<GameData>(), dungeon_id).ok()?;
    Some(def.scene_id)
}

fn put_back(world: &mut World, left: Left) {
    let mut entity = world.entity_mut(left.scene);
    entity.insert(left.instance);
    if let Some(kind) = left.kind {
        entity.insert(kind);
    }
}

/// Official settles the old level as a cancel; its scene goes once the player has left it.
fn retire(world: &mut World, left: Left) {
    let scene = left.scene;
    if let Some(timer) = world
        .get_mut::<TowerRun>(scene)
        .and_then(|mut run| run.timer.take())
    {
        cancel(world, timer);
    }
    let timers = left.instance.timers;
    for timer in [timers.time_limit, timers.countdown].into_iter().flatten() {
        cancel(world, timer);
    }

    world.entity_mut(scene).remove::<TowerRun>();
    put_back(world, left);
    settle(world, scene, DungeonOutcome::Cancel);
    let mut entity = world.entity_mut(scene);
    let countdown = entity
        .take::<DungeonScene>()
        .and_then(|instance| instance.timers.countdown);
    entity.remove::<SceneDungeonType>();
    if let Some(timer) = countdown {
        cancel(world, timer);
    }
}

/// Official `getCurDungeonScene`: a retry's fresh level from its entry on, not the one left.
fn running_level(world: &World, player: Entity) -> Result<Entity, DungeonError> {
    let uid = world
        .get::<PlayerUid>(player)
        .ok_or(DungeonError::NotInDungeon)?
        .0;
    let scene = live_level(world, player, uid).ok_or(DungeonError::NotInDungeon)?;
    let running = world
        .get::<DungeonScene>(scene)
        .is_some_and(|instance| instance.phase == DungeonPhase::Running);
    if !running {
        return Err(DungeonError::NotInDungeon);
    }

    Ok(scene)
}

/// Official `surrenderTowerProgress`: the running level settles as a cancel.
pub fn surrender(world: &mut World, player: Entity) -> Result<(), DungeonError> {
    let scene = running_level(world, player)?;
    settle(world, scene, DungeonOutcome::Cancel);
    Ok(())
}

/// Official `addTowerTeamBuff`; a lasting pick goes on at every arrival, an immediate one once.
pub fn add_buff(
    world: &mut World,
    player: Entity,
    buff: BuffId,
    lasting: bool,
) -> Result<(), DungeonError> {
    let uid = world
        .get::<PlayerUid>(player)
        .ok_or(DungeonError::NotInDungeon)?
        .0;
    let scene = live_level(world, player, uid).ok_or(DungeonError::NotInDungeon)?;
    let arrived = dungeon_of(world, player) == Some(scene) && !is_entering(world, player);

    if let Some(mut run) = world.get_mut::<TowerRun>(scene) {
        if !lasting {
            run.immediate = Some(buff);
        }
        if lasting && !run.buffs.contains(&buff) {
            run.buffs.push(buff);
        } else if !lasting && !arrived {
            run.pending.push(buff);
        }
    }
    if arrived {
        put_on(world, player, buff);
    }
    Ok(())
}

/// A buff the team already holds is not stacked again; official clears them all first.
fn put_on(world: &mut World, player: Entity, buff: BuffId) {
    let held = world
        .get::<TeamBuffs>(player)
        .is_some_and(|team| team.iter().any(|held| held.id == buff));
    if held {
        return;
    }
    if let Err(error) = add_team_buff(world, player, buff, 0) {
        warn!("tower team buff {buff:?} not added: {error}");
    }
}

/// Lua `TowerCountTimeStatus` past its dungeon check: starts or stops the instance's count.
pub fn count_time(world: &mut World, scene: Entity, stop: bool) -> Result<(), DungeonError> {
    owner_player(world)?;
    let now = scene_ms(world, scene);
    let mut instance = world
        .get_mut::<DungeonScene>(scene)
        .ok_or(DungeonError::NotInDungeon)?;
    let time = &mut instance.tower_time;
    if stop {
        if time.last_ms == 0 || time.last_ms > now {
            return Err(DungeonError::Rejected("the tower count is not running"));
        }
        time.total_ms += now - time.last_ms;
        time.last_ms = 0;
    } else {
        if time.last_ms != 0 {
            return Err(DungeonError::Rejected("the tower count already runs"));
        }
        time.last_ms = now;
    }
    Ok(())
}

/// Official `forceSetUpTowerTeam`, for the world owner's level on `scene`.
pub fn set_up_team(
    world: &mut World,
    scene: Entity,
    tower_team_id: u32,
) -> Result<(), DungeonError> {
    let (owner, player) = owner_player(world)?;
    let run = world
        .get::<TowerRun>(scene)
        .filter(|run| run.uid == owner)
        .ok_or(DungeonError::NotInDungeon)?;
    let guids = tower_team_id
        .checked_sub(1)
        .and_then(|index| run.teams.get(index as usize))
        .cloned()
        .ok_or(DungeonError::Rejected("no such tower team"))?;
    if guids.is_empty() {
        return Err(DungeonError::Rejected("the tower team is empty"));
    }
    let immediate = run.immediate;
    born_point(world, scene)?;
    current_avatar(world, player)
        .ok_or(DungeonError::Rejected("the owner has no current avatar"))?;

    combat_end::trigger(world, player, CombatEnd::TowerHalfLevelEnd);
    send(
        world,
        Recipient::Player(owner),
        TowerMiddleLevelChangeTeamNotify::default(),
    );
    // Official `resetAllMoveSpeedCheck`.
    world.entity_mut(player).remove::<SpeedSamples>();

    if let Some(mut run) = world.get_mut::<TowerRun>(scene) {
        run.team = tower_team_id;
        run.rebuff = immediate.filter(|_| tower_team_id > 1);
    }
    emit(world, TowerTeamSetUp { uid: owner, guids });
    Ok(())
}

fn born_point(world: &World, scene: Entity) -> Result<(Vec3, Vec3), DungeonError> {
    let scene_id = world
        .get::<DungeonScene>(scene)
        .ok_or(DungeonError::NotInDungeon)?
        .def
        .scene_id;
    world
        .resource::<SceneLayouts>()
        .0
        .get(&scene_id)
        .map(|layout| (layout.born_pos, layout.born_rot))
        .ok_or(DungeonError::Rejected("the level scene has no layout"))
}

/// The seam put the new team on: the current avatar goes to the born point before the field sync.
pub fn field_team(world: &mut World, player: Entity) -> Result<(), DungeonError> {
    let scene = dungeon_of(world, player).ok_or(DungeonError::NotInDungeon)?;
    let (pos, rot) = born_point(world, scene)?;
    let current = current_avatar(world, player)
        .ok_or(DungeonError::Rejected("the owner has no current avatar"))?;

    if let Some(mut transform) = world.get_mut::<Transform>(current) {
        (transform.pos, transform.rot) = (pos, rot);
    }
    if let Some(mut location) = world.get_mut::<PlayerLocation>(player) {
        (location.pos, location.rot) = (pos, rot);
        (location.last_valid_pos, location.last_valid_rot) = (pos, rot);
    }
    Ok(())
}

/// The seam kept the old team: it stays put, as no re-add tells the client of a move.
pub fn keep_team(world: &mut World, player: Entity) {
    let (Some(scene), Some(uid)) = (
        dungeon_of(world, player),
        world.get::<PlayerUid>(player).map(|uid| uid.0),
    ) else {
        return;
    };
    let Some(buff) = world
        .get_mut::<TowerRun>(scene)
        .filter(|run| run.uid == uid)
        .and_then(|mut run| run.rebuff.take())
    else {
        return;
    };
    del_team_buff_id(world, player, buff);
    put_on(world, player, buff);
}

fn owner_player(world: &World) -> Result<(Uid, Entity), DungeonError> {
    let owner = world.resource::<WorldOwner>().uid;
    let player = world
        .resource::<PlayerIndex>()
        .get(owner)
        .ok_or(DungeonError::Rejected(
            "the world owner is not in the world",
        ))?;
    Ok((owner, player))
}

/// Official re-adds the immediate pick after the team change, so the new field takes it.
pub(crate) fn on_team_changed(world: &mut World, changed: &SceneTeamChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(changed.uid) else {
        return;
    };
    let Some(scene) = dungeon_of(world, player) else {
        return;
    };
    let Some(buff) = world
        .get_mut::<TowerRun>(scene)
        .filter(|run| run.uid == changed.uid)
        .and_then(|mut run| run.rebuff.take())
    else {
        return;
    };
    del_team_buff_id(world, player, buff);
    put_on(world, player, buff);
}

/// The conditions met at settle; `None` off a tower level or before its settle.
pub fn outcome(world: &World, scene: Entity) -> Option<TowerOutcome> {
    if !is_settled(world, scene) {
        return None;
    }
    let run = world.get::<TowerRun>(scene)?;
    let fight = world.get::<DungeonFightStatistic>(scene).cloned();
    Some(TowerOutcome {
        uid: run.uid,
        attempt: run.attempt,
        finished_conds: run.met(world, scene, Moment::Settle).into_iter().collect(),
        hurt: run.hurt,
        hurt_gadgets: run.hurt_gadgets.clone(),
        fight: fight.unwrap_or_default(),
    })
}

/// `outcome`, or the one kept when a teleport or logout despawned the level before its settle.
pub fn settled_outcome(world: &mut World, scene: Entity) -> Option<TowerOutcome> {
    let kept = world.get_resource_mut::<DespawnedLevels>();
    let kept = kept.and_then(|mut kept| kept.0.remove(&scene));
    outcome(world, scene).or(kept)
}

/// Right after a despawn's cancel settle, while the scene still holds what `outcome` reads.
pub(crate) fn keep_despawned(world: &mut World, scene: Entity) {
    if let Some(outcome) = outcome(world, scene) {
        world
            .resource_mut::<DespawnedLevels>()
            .0
            .insert(scene, outcome);
    }
}

/// Official `onDoHurt`: a damaging hit on an avatar of the run's player, before the settle.
pub(crate) fn on_avatar_beaten(world: &mut World, beaten: &AvatarBeaten) {
    if !is_open(world, beaten.scene) {
        return;
    }
    if let Some(mut run) = world.get_mut::<TowerRun>(beaten.scene)
        && run.uid == beaten.uid
    {
        run.hurt = true;
    }
}

/// Official `onGadgetHurt`: any gadget of the level hurt before the settle, damage or not.
pub(crate) fn on_creature_hurt(world: &mut World, hurt: &CreatureHurt) {
    let Some(gadget) = world
        .get::<Gadget>(hurt.target)
        .map(|gadget| gadget.gadget_id)
    else {
        return;
    };
    let Some(scene) = world.get::<InScene>(hurt.target).map(|at| at.scene) else {
        return;
    };
    if !is_open(world, scene) {
        return;
    }

    if let Some(mut run) = world.get_mut::<TowerRun>(scene) {
        run.hurt_gadgets.insert(gadget);
    }
}

/// Official `onPostEnterSceneEvent` while unsettled: the buffs again, a star notify, the timer.
pub(crate) fn on_transfer_finished(world: &mut World, finished: &TransferFinished) {
    let Some(scene) = scene_entity(world, finished.scene_id) else {
        return;
    };
    if !is_open(world, scene) {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(finished.uid) else {
        return;
    };
    let Some(mut run) = world.get_mut::<TowerRun>(scene) else {
        return;
    };
    if run.uid != finished.uid {
        return;
    }
    let pending = std::mem::take(&mut run.pending);
    let (buffs, armed) = ([run.buffs.clone(), pending].concat(), run.timer.is_some());

    del_all_buffs(world, player);
    for buff in buffs {
        put_on(world, player, buff);
    }
    check_stars(world, scene, true);
    if !armed {
        arm(world, scene);
    }
}

fn arm(world: &mut World, scene: Entity) {
    let spec = TimerSpec {
        clock: Clock::Game(scene),
        delay: TICK,
        repeat: Repeat::Every(TICK),
        owner: scene,
        callback: on_tick,
        payload: 0,
    };
    match schedule(world, spec) {
        Ok(timer) => {
            if let Some(mut run) = world.get_mut::<TowerRun>(scene) {
                run.timer = Some(timer);
            }
        }
        Err(error) => warn!("tower star timer not scheduled, stars update only at settle: {error}"),
    }
}

fn on_tick(world: &mut World, fired: Fired) {
    let scene = fired.owner;
    let running = world
        .get::<DungeonScene>(scene)
        .is_some_and(|instance| instance.phase == DungeonPhase::Running);
    if running {
        refresh_live(world, scene);
        check_stars(world, scene, false);
    }
}

/// Official `checkStarCondFailAndNotify`: a failed condition may recover, nothing is sticky.
fn check_stars(world: &mut World, scene: Entity, forced: bool) {
    let Some(run) = world.get::<TowerRun>(scene) else {
        return;
    };
    let met = run.met(world, scene, Moment::Live);
    let failed: BTreeSet<u32> = (1..=run.stars.len() as u32)
        .filter(|index| !met.contains(index))
        .collect();
    if !forced && failed == run.failed {
        return;
    }
    let notify = TowerLevelStarCondNotify {
        floor_id: run.floor_id,
        level_index: run.level_index,
        cond_data_list: (1..=run.stars.len() as u32)
            .map(|index| TowerLevelStarCondData {
                star_cond_index: index,
                is_fail: failed.contains(&index),
                ..TowerLevelStarCondData::default()
            })
            .collect(),
        ..TowerLevelStarCondNotify::default()
    };
    let uid = run.uid;
    if let Some(mut run) = world.get_mut::<TowerRun>(scene) {
        run.failed = failed;
    }
    send(world, Recipient::Player(uid), notify);
}

/// The left time keeping condition of a live challenge, official's `InTime` one.
fn timed_cond(world: &World, scene: Entity, group: GroupId, index: ChallengeIndex) -> Option<Cond> {
    let now_ms = scene_ms(world, scene);
    let group = find_group(world, scene, group)?;
    let challenge = world.get::<ChallengeSlots>(group)?.get(index)?;
    challenge
        .conds
        .iter()
        .find(|cond| cond.left_time_s(now_ms).is_some())
        .cloned()
}

fn refresh_live(world: &mut World, scene: Entity) {
    let Some(run) = world.get::<TowerRun>(scene) else {
        return;
    };
    let fresh: Vec<_> = run
        .timing
        .iter()
        .filter(|(_, timing)| matches!(timing, Timing::Live(_)))
        .filter_map(|(&(group, index), _)| {
            let cond = timed_cond(world, scene, group, index)?;
            Some(((group, index), Timing::Live(cond)))
        })
        .collect();
    if let Some(mut run) = world.get_mut::<TowerRun>(scene) {
        run.timing.extend(fresh);
    }
}

pub(crate) fn on_challenge_started(world: &mut World, started: &ChallengeStarted) {
    let Some(scene) = scene_entity(world, started.scene_id) else {
        return;
    };
    if world.get::<TowerRun>(scene).is_none() {
        return;
    }
    let Some(cond) = timed_cond(world, scene, started.group_id, started.index) else {
        return;
    };
    if let Some(mut run) = world.get_mut::<TowerRun>(scene) {
        let key = (started.group_id, started.index);
        run.timing.insert(key, Timing::Live(cond));
    }
}

/// The challenge is already out of its slot, so its last copy gives the left time.
pub(crate) fn on_challenge_finished(world: &mut World, finished: &ChallengeFinished) {
    let Some(scene) = scene_entity(world, finished.scene_id) else {
        return;
    };
    let now_ms = scene_ms(world, scene);
    let Some(mut run) = world.get_mut::<TowerRun>(scene) else {
        return;
    };
    let key = (finished.group_id, finished.index);
    if let Some(Timing::Live(cond)) = run.timing.get(&key) {
        let left = cond.left_time_s(now_ms).unwrap_or(0);
        run.timing.insert(key, Timing::Done(left));
    }
}

/// A retired level's instance is gone by the time its cancel drains, so it reads unsettled.
fn is_settled(world: &World, scene: Entity) -> bool {
    world
        .get::<DungeonScene>(scene)
        .is_some_and(|instance| matches!(instance.phase, DungeonPhase::Settled(_)))
}

/// Official `onDungeonSettle` starts with `delAllBuffs`, then the level's combat end.
pub(crate) fn on_settled(world: &mut World, settled: &DungeonSettled) {
    let uid = settled_run_uid(world, settled.scene);
    // The seam takes a kept outcome only from a settle that reaches players.
    if settled.players.is_empty() {
        world
            .resource_mut::<DespawnedLevels>()
            .0
            .remove(&settled.scene);
    }
    let Some(uid) = uid else {
        return;
    };
    if let Some(player) = world.resource::<PlayerIndex>().get(uid) {
        del_all_buffs(world, player);
        combat_end::trigger(world, player, CombatEnd::TowerLevelEnd);
    }
}

/// The settled run's player with its star timer stopped; a despawned level's from its outcome.
fn settled_run_uid(world: &mut World, scene: Entity) -> Option<Uid> {
    if !is_settled(world, scene) {
        let kept = world.resource::<DespawnedLevels>().0.get(&scene);
        return kept.map(|outcome| outcome.uid);
    }

    let mut run = world.get_mut::<TowerRun>(scene)?;
    let (timer, uid) = (run.timer.take(), run.uid);
    if let Some(timer) = timer {
        cancel(world, timer);
    }

    Some(uid)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_proto::game::{
        DungeonDataNotify, EnterType, GadgetBornType, PlayerEnterSceneNotify, ServerCombatEndNotify,
    };
    use open_shen_types::{ElementType, EntityCategory, EntityId, Vec3};
    use open_shen_world_combat::add_team_buff;
    use open_shen_world_gadget::GadgetType;
    use open_shen_world_gadget::monster::Monster;
    use open_shen_world_group::challenge;
    use open_shen_world_group::challenge::cond::InitCx;
    use open_shen_world_group::challenge::kind::{CondKind, CondSpec};
    use open_shen_world_group::challenge::{ChallengeId, ChallengeResult};
    use open_shen_world_group::{is_group_dead, set_group_dead};
    use open_shen_world_scene::enter::{TransferReason, leave_world};
    use open_shen_world_scene::ids::SceneTagId;
    use open_shen_world_scene::scene::SceneStamp;
    use open_shen_world_scene::tags::{SceneTagOp, TagOp};
    use open_shen_world_scene::team::on_field;
    use open_shen_world_scene::world::{owned_world, owned_world_mut};

    use super::*;
    use crate::enter::{Departure, QuitReason, quit_request};
    use crate::testing::*;

    const LOWER: ChallengeIndex = ChallengeIndex(1);
    const UPPER: ChallengeIndex = ChallengeIndex(2);
    const LEFT_TIME: StarCond = StarCond::LeftTime {
        lower: LOWER,
        upper: UPPER,
        seconds: 90,
    };
    const GUARD: StarCond = StarCond::GadgetHp {
        group: GroupId(7),
        config: ConfigId(3),
        percent: 50,
    };

    fn met_with_left_times(moment: Moment, lower: Option<u32>, upper: Option<u32>) -> bool {
        let left_time = |index| if index == LOWER { lower } else { upper };
        star_met(&LEFT_TIME, moment, left_time, |_, _| None)
    }

    fn met_at_hp(hp: Option<f32>) -> bool {
        star_met(&GUARD, Moment::Live, |_| None, |_, _| hp)
    }

    #[test]
    fn a_live_left_time_reads_the_lower_index_first() {
        assert!(met_with_left_times(Moment::Live, Some(90), Some(10)));
        assert!(!met_with_left_times(Moment::Live, Some(89), Some(200)));
    }

    #[test]
    fn a_live_left_time_falls_back_to_the_upper_index_then_counts_as_met() {
        assert!(!met_with_left_times(Moment::Live, None, Some(10)));
        assert!(met_with_left_times(Moment::Live, None, None));
    }

    #[test]
    fn a_settle_left_time_reads_only_the_lower_index() {
        assert!(met_with_left_times(Moment::Settle, Some(90), None));
        assert!(!met_with_left_times(Moment::Settle, None, Some(200)));
        assert!(!met_with_left_times(Moment::Settle, None, None));
    }

    #[test]
    fn a_gadget_at_exactly_the_percent_still_meets_it() {
        assert!(met_at_hp(Some(0.5)));
        assert!(!met_at_hp(Some(0.49)));
        assert!(!met_at_hp(None));
    }

    #[test]
    fn never_is_never_met() {
        assert!(!star_met(
            &StarCond::Never,
            Moment::Live,
            |_| None,
            |_, _| Some(1.0)
        ));
    }

    fn row(kind: &str, lower: &[u32], upper: &[u32]) -> TowerCond {
        TowerCond {
            tower_cond_type: kind.to_owned(),
            argument_list: lower.to_vec(),
            argument_list_upper: upper.to_vec(),
        }
    }

    #[test]
    fn rows_read_their_arguments_as_official() {
        let left = "TOWER_COND_CHALLENGE_LEFT_TIME_MORE_THAN";
        let hp = "TOWER_COND_LEFT_HP_GREATER_THAN";

        assert_eq!(
            StarCond::from_row(&row(left, &[1, 90], &[2, 30])),
            LEFT_TIME
        );
        assert_eq!(StarCond::from_row(&row(hp, &[7, 3, 50], &[])), GUARD);
        assert_eq!(
            StarCond::from_row(&row(left, &[1, 90], &[])),
            StarCond::Never
        );
        assert_eq!(
            StarCond::from_row(&row("TOWER_COND_FINISH_TIME_LESS_THAN", &[60], &[])),
            StarCond::Never
        );
    }

    fn plan(dungeon_id: DungeonId, stars: Vec<StarCond>) -> TowerLevelPlan {
        TowerLevelPlan {
            attempt: 1,
            dungeon_id,
            floor_id: 1001,
            level_index: 1,
            entry_point: Some((BIG_WORLD, ENTRANCE)),
            buffs: Vec::new(),
            stars,
            monster_level: 24,
            teams: Vec::new(),
            monthly_level_config_id: 0,
            floor_level_config_id: 0,
        }
    }

    #[test]
    fn a_tower_level_s_arrival_gets_its_level_config_ids() {
        let mut harness = Harness::new();
        let level = TowerLevelPlan {
            monthly_level_config_id: MONTHLY_SET,
            floor_level_config_id: 1313,
            ..plan(TOWER, Vec::new())
        };
        let player = harness.player(OWNER);
        enter_level(&mut harness.world, player, level).unwrap();
        harness.settle();

        harness.init_scene(OWNER);

        let sent = harness.sent::<DungeonDataNotify>();
        let maps: Vec<BTreeMap<u32, u32>> = sent
            .into_iter()
            .map(|(_, notify)| notify.dungeon_data_map)
            .collect();
        // The floor's 1313 has no rows, so official keeps only the monthly id.
        assert_eq!(maps, [BTreeMap::from([(4, MONTHLY_SET)])]);
    }

    fn teams() -> Vec<Vec<Guid>> {
        vec![vec![Guid::new(OWNER, 1)], vec![Guid::new(OWNER, 2)]]
    }

    fn count(harness: &mut Harness, scene: Entity, stop: bool) -> Result<(), DungeonError> {
        let counted = count_time(&mut harness.world, scene, stop);
        harness.settle();
        counted
    }

    fn set_up(harness: &mut Harness, scene: Entity, team: u32) -> Result<(), DungeonError> {
        let set = set_up_team(&mut harness.world, scene, team);
        harness.settle();
        set
    }

    #[test]
    fn count_time_adds_each_started_span_to_the_total() {
        let mut harness = Harness::new();
        let scene = enter_tower(&mut harness, plan(TOWER, Vec::new()));
        harness.advance(Duration::from_secs(1));

        count(&mut harness, scene, false).unwrap();
        harness.advance(Duration::from_secs(5));
        count(&mut harness, scene, true).unwrap();
        harness.advance(Duration::from_secs(9));
        count(&mut harness, scene, false).unwrap();
        harness.advance(Duration::from_secs(2));
        count(&mut harness, scene, true).unwrap();

        let time = harness.instance().tower_time;
        assert_eq!((time.last_ms, time.total_ms), (0, 7000));
    }

    #[test]
    fn count_time_refuses_a_stop_before_a_start_and_a_second_start() {
        let mut harness = Harness::new();
        let scene = enter_tower(&mut harness, plan(TOWER, Vec::new()));
        harness.advance(Duration::from_secs(1));

        let early_stop = count(&mut harness, scene, true);
        count(&mut harness, scene, false).unwrap();
        let again = count(&mut harness, scene, false);

        assert!(early_stop.is_err());
        assert!(again.is_err());
        assert_eq!(harness.instance().tower_time.total_ms, 0);
    }

    #[test]
    fn set_up_team_moves_to_the_born_point_and_hands_the_team_over() {
        let mut harness = Harness::new();
        let level = TowerLevelPlan {
            teams: teams(),
            ..plan(TOWER, Vec::new())
        };
        let scene = enter_tower(&mut harness, level);
        let player = harness.player(OWNER);
        let current = on_field(&harness.world, player)[0];
        harness.world.get_mut::<Transform>(current).unwrap().pos = Vec3::new(50.0, 0.0, 50.0);
        harness.sent::<TowerMiddleLevelChangeTeamNotify>();

        set_up(&mut harness, scene, 2).unwrap();

        let born = Vec3::new(10.0, 0.0, 10.0);
        assert_eq!(harness.world.get::<Transform>(current).unwrap().pos, born);
        let location = harness.world.get::<PlayerLocation>(player).unwrap();
        assert_eq!((location.pos, location.last_valid_pos), (born, born));
        let sent = harness.sent::<TowerMiddleLevelChangeTeamNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Player(OWNER));
        let handed = TowerTeamSetUp {
            uid: OWNER,
            guids: vec![Guid::new(OWNER, 2)],
        };
        assert_eq!(harness.events::<TowerTeamSetUp>(), [handed]);
        assert_eq!(harness.world.get::<TowerRun>(scene).unwrap().team, 2);
    }

    #[test]
    fn set_up_team_ends_the_first_halfs_combat() {
        let mut harness = Harness::new();
        let level = TowerLevelPlan {
            teams: teams(),
            ..plan(TOWER, Vec::new())
        };
        let scene = enter_tower(&mut harness, level);
        harness.sent::<ServerCombatEndNotify>();

        set_up(&mut harness, scene, 2).unwrap();

        let sent = harness.sent::<ServerCombatEndNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Player(OWNER));
        let half_end = CombatEnd::TowerHalfLevelEnd.code();
        assert_eq!(sent[0].1.combat_end_type_list, [half_end]);
    }

    #[test]
    fn set_up_team_refuses_team_0_one_past_the_chosen_and_an_empty_one() {
        let mut harness = Harness::new();
        let level = TowerLevelPlan {
            teams: vec![vec![Guid::new(OWNER, 1)], Vec::new()],
            ..plan(TOWER, Vec::new())
        };
        let scene = enter_tower(&mut harness, level);
        harness.sent::<TowerMiddleLevelChangeTeamNotify>();

        for team in [0, 2, 3] {
            assert!(set_up(&mut harness, scene, team).is_err(), "team {team}");
        }

        assert!(
            harness
                .sent::<TowerMiddleLevelChangeTeamNotify>()
                .is_empty()
        );
        assert!(harness.events::<TowerTeamSetUp>().is_empty());
        assert_eq!(harness.world.get::<TowerRun>(scene).unwrap().team, 1);
    }

    #[test]
    fn set_up_team_is_refused_off_a_tower_level() {
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, FIGHT);

        assert!(set_up(&mut harness, scene, 2).is_err());
    }

    #[test]
    fn a_later_team_takes_the_immediate_pick_again() {
        let mut harness = Harness::new();
        let level = TowerLevelPlan {
            teams: teams(),
            ..plan(TOWER, Vec::new())
        };
        let scene = enter_tower(&mut harness, level);
        let player = harness.player(OWNER);
        add_buff(&mut harness.world, player, FEAST, false).unwrap();
        add_buff(&mut harness.world, player, BLESSING, true).unwrap();
        del_all_buffs(&mut harness.world, player);

        set_up(&mut harness, scene, 2).unwrap();

        assert_eq!(team_buffs(&harness), [FEAST]);
    }

    #[test]
    fn a_kept_team_stays_put_and_takes_the_immediate_pick_at_once() {
        let mut harness = Harness::new();
        let level = TowerLevelPlan {
            teams: teams(),
            ..plan(TOWER, Vec::new())
        };
        let scene = enter_tower(&mut harness, level);
        let player = harness.player(OWNER);
        let current = on_field(&harness.world, player)[0];
        let away = Vec3::new(50.0, 0.0, 50.0);
        harness.world.get_mut::<Transform>(current).unwrap().pos = away;
        add_buff(&mut harness.world, player, FEAST, false).unwrap();
        del_all_buffs(&mut harness.world, player);

        set_up_team(&mut harness.world, scene, 2).unwrap();
        keep_team(&mut harness.world, player);

        assert_eq!(harness.world.get::<Transform>(current).unwrap().pos, away);
        assert_eq!(team_buffs(&harness), [FEAST]);
        assert_eq!(harness.world.get::<TowerRun>(scene).unwrap().rebuff, None);
    }

    fn enter_tower(harness: &mut Harness, plan: TowerLevelPlan) -> Entity {
        let player = harness.player(OWNER);
        let scene = enter_level(&mut harness.world, player, plan).unwrap();
        harness.settle();
        harness.arrive(OWNER);
        scene
    }

    fn star_fails(harness: &mut Harness) -> Vec<Vec<bool>> {
        harness
            .sent::<TowerLevelStarCondNotify>()
            .into_iter()
            .map(|(_, notify)| {
                notify
                    .cond_data_list
                    .iter()
                    .map(|cond| cond.is_fail)
                    .collect()
            })
            .collect()
    }

    fn team_buffs(harness: &Harness) -> Vec<BuffId> {
        let player = harness.player(OWNER);
        harness
            .world
            .get::<TeamBuffs>(player)
            .map(|team| team.iter().map(|buff| buff.id).collect())
            .unwrap_or_default()
    }

    #[test]
    fn a_level_group_monster_spawns_at_its_script_level_plus_the_monster_level() {
        let mut harness = Harness::new();
        let scene = enter_tower(&mut harness, plan(REVISED, vec![LEFT_TIME]));

        let group = harness.group(scene, MONSTER_GROUP_ID);

        let members = harness.world.get::<GroupMembers>(group).unwrap();
        let slime = members.get(MemberKind::Monster, ConfigId(1)).unwrap();
        assert_eq!(harness.world.get::<Monster>(slime).unwrap().level, 25);
    }

    #[test]
    fn the_arrival_replaces_the_team_buffs_with_the_runs() {
        let mut harness = Harness::new();
        let player = harness.player(OWNER);
        let blessed = TowerLevelPlan {
            buffs: vec![BLESSING],
            ..plan(TOWER, vec![LEFT_TIME])
        };
        enter_level(&mut harness.world, player, blessed).unwrap();
        harness.settle();
        add_team_buff(&mut harness.world, player, FEAST, 0).unwrap();

        harness.arrive(OWNER);

        assert_eq!(team_buffs(&harness), [BLESSING]);
    }

    #[test]
    fn the_team_buffs_go_at_the_settle() {
        let mut harness = Harness::new();
        let blessed = TowerLevelPlan {
            buffs: vec![BLESSING],
            ..plan(TOWER, vec![LEFT_TIME])
        };
        enter_tower(&mut harness, blessed);
        let player = harness.player(OWNER);

        surrender(&mut harness.world, player).unwrap();
        harness.settle();

        assert!(team_buffs(&harness).is_empty());
    }

    #[test]
    fn the_settle_ends_the_levels_combat() {
        let mut harness = Harness::new();
        enter_tower(&mut harness, plan(TOWER, vec![LEFT_TIME]));
        let player = harness.player(OWNER);
        harness.sent::<ServerCombatEndNotify>();

        surrender(&mut harness.world, player).unwrap();
        harness.settle();

        let sent = harness.sent::<ServerCombatEndNotify>();
        let level_end = CombatEnd::TowerLevelEnd.code();
        let lists: Vec<_> = sent
            .into_iter()
            .map(|(_, notify)| notify.combat_end_type_list)
            .collect();
        assert_eq!(lists, [vec![level_end]]);
    }

    #[test]
    fn a_level_left_by_logout_still_ends_its_combat_and_drops_its_buffs() {
        let mut harness = Harness::new();
        let blessed = TowerLevelPlan {
            buffs: vec![BLESSING],
            ..plan(TOWER, vec![LEFT_TIME])
        };
        enter_tower(&mut harness, blessed);
        let player = harness.player(OWNER);
        harness.sent::<ServerCombatEndNotify>();

        leave_world(&mut harness.world, player);
        harness.settle();

        let sent = harness.sent::<ServerCombatEndNotify>();
        let level_end = CombatEnd::TowerLevelEnd.code();
        let lists: Vec<_> = sent
            .into_iter()
            .map(|(_, notify)| notify.combat_end_type_list)
            .collect();
        assert_eq!(lists, [vec![level_end]]);
        assert!(team_buffs(&harness).is_empty());
    }

    #[test]
    fn a_level_left_by_logout_hands_its_outcome_over_once() {
        let mut harness = Harness::new();
        let scene = enter_tower(&mut harness, plan(TOWER, vec![LEFT_TIME]));
        let player = harness.player(OWNER);

        leave_world(&mut harness.world, player);
        harness.settle();

        let outcome = settled_outcome(&mut harness.world, scene);
        let handed = outcome.map(|outcome| (outcome.uid, outcome.attempt));
        assert_eq!(handed, Some((OWNER, 1)));
        assert_eq!(settled_outcome(&mut harness.world, scene), None);
    }

    #[test]
    fn a_level_despawned_with_no_players_left_keeps_no_outcome() {
        let mut harness = Harness::new();
        let scene = enter_tower(&mut harness, plan(TOWER, vec![LEFT_TIME]));
        let mut instance = harness.world.get_mut::<DungeonScene>(scene).unwrap();
        instance.players.clear();

        open_shen_world_scene::scene::despawn_scene(&mut harness.world, scene);
        harness.settle();

        assert_eq!(settled_outcome(&mut harness.world, scene), None);
    }

    #[test]
    fn entering_the_next_level_clears_the_team_buffs() {
        let mut harness = Harness::new();
        enter_tower(&mut harness, plan(TOWER, vec![LEFT_TIME]));
        let player = harness.player(OWNER);
        add_team_buff(&mut harness.world, player, FEAST, 0).unwrap();
        let next = TowerLevelPlan {
            attempt: 2,
            entry_point: None,
            ..plan(TOWER_NEXT, vec![LEFT_TIME])
        };

        enter_level(&mut harness.world, player, next).unwrap();

        assert!(team_buffs(&harness).is_empty());
    }

    #[test]
    fn a_buff_picked_before_the_arrival_is_put_on_at_it() {
        let mut harness = Harness::new();
        let player = harness.player(OWNER);
        let level = plan(TOWER, vec![LEFT_TIME]);
        let scene = enter_level(&mut harness.world, player, level).unwrap();
        harness.settle();

        add_buff(&mut harness.world, player, BLESSING, true).unwrap();
        let before_arrival = team_buffs(&harness);
        harness.arrive(OWNER);

        assert!(before_arrival.is_empty());
        assert_eq!(team_buffs(&harness), [BLESSING]);
        let run = harness.world.get::<TowerRun>(scene).unwrap();
        assert_eq!(run.buffs, [BLESSING]);
    }

    fn transfer_within(harness: &mut Harness, scene_id: SceneId) {
        let finished = TransferFinished {
            uid: OWNER,
            scene_id,
            reason: TransferReason::ForceDragBack,
        };
        on_transfer_finished(&mut harness.world, &finished);
    }

    #[test]
    fn an_immediate_pick_after_the_arrival_goes_on_only_once() {
        let mut harness = Harness::new();
        let scene = enter_tower(&mut harness, plan(TOWER, vec![LEFT_TIME]));
        let player = harness.player(OWNER);

        add_buff(&mut harness.world, player, BLESSING, false).unwrap();
        let picked = team_buffs(&harness);
        transfer_within(&mut harness, DUNGEON_SCENE);

        assert_eq!(picked, [BLESSING]);
        assert!(team_buffs(&harness).is_empty());
        let run = harness.world.get::<TowerRun>(scene).unwrap();
        assert!(run.buffs.is_empty());
    }

    #[test]
    fn an_immediate_pick_before_the_arrival_goes_on_at_it_once() {
        let mut harness = Harness::new();
        let player = harness.player(OWNER);
        enter_level(&mut harness.world, player, plan(TOWER, vec![LEFT_TIME])).unwrap();
        harness.settle();

        add_buff(&mut harness.world, player, BLESSING, false).unwrap();
        harness.arrive(OWNER);
        let arrived = team_buffs(&harness);
        transfer_within(&mut harness, DUNGEON_SCENE);

        assert_eq!(arrived, [BLESSING]);
        assert!(team_buffs(&harness).is_empty());
    }

    #[test]
    fn a_transfer_after_the_settle_puts_nothing_back() {
        let mut harness = Harness::new();
        let blessed = TowerLevelPlan {
            buffs: vec![BLESSING],
            ..plan(TOWER, vec![LEFT_TIME])
        };
        let scene = enter_tower(&mut harness, blessed);
        let player = harness.player(OWNER);
        surrender(&mut harness.world, player).unwrap();
        harness.settle();

        transfer_within(&mut harness, DUNGEON_SCENE);

        assert!(team_buffs(&harness).is_empty());
        assert_eq!(harness.world.get::<TowerRun>(scene).unwrap().timer, None);
    }

    #[test]
    fn the_arrival_sends_every_condition_then_the_tick_only_changes() {
        let mut harness = Harness::new();

        enter_tower(&mut harness, plan(TOWER, vec![LEFT_TIME, GUARD]));
        let first = star_fails(&mut harness);
        harness.advance(Duration::from_secs(3));

        assert_eq!(first, [vec![false, true]]);
        assert!(star_fails(&mut harness).is_empty());
    }

    #[test]
    fn the_notify_numbers_conditions_from_one() {
        let mut harness = Harness::new();

        enter_tower(&mut harness, plan(TOWER, vec![LEFT_TIME, GUARD]));

        let (_, notify) = harness.sent::<TowerLevelStarCondNotify>().remove(0);
        let indices: Vec<u32> = notify
            .cond_data_list
            .iter()
            .map(|cond| cond.star_cond_index)
            .collect();
        assert_eq!(indices, [1, 2]);
        assert_eq!((notify.floor_id, notify.level_index), (1001, 1));
    }

    #[test]
    fn the_next_level_keeps_the_spire_return_point_and_cancels_the_old_run() {
        let mut harness = Harness::new();
        let first = enter_tower(&mut harness, plan(TOWER, vec![LEFT_TIME]));
        let next = TowerLevelPlan {
            attempt: 2,
            entry_point: None,
            ..plan(TOWER_NEXT, vec![LEFT_TIME])
        };

        let second = enter_tower(&mut harness, next);

        let settled = harness.events::<DungeonSettled>();
        assert_eq!(settled.len(), 1);
        assert_eq!(settled[0].dungeon_id, TOWER);
        assert_eq!(settled[0].result.outcome, DungeonOutcome::Cancel);
        let player = harness.player(OWNER);
        let back = harness.world.get::<ReturnPoint>(player).copied().unwrap();
        assert_eq!((back.scene_id, back.pos), (BIG_WORLD, ENTRANCE_TRAN_POS));
        assert_eq!(dungeon_of(&harness.world, player), Some(second));
        assert_ne!(first, second);
        let instance = harness.world.get::<DungeonScene>(second).unwrap();
        assert_eq!(instance.phase, DungeonPhase::Running);
    }

    #[test]
    fn a_retry_in_the_same_scene_enters_a_fresh_dungeon_scene() {
        let mut harness = Harness::new();
        let first = enter_tower(&mut harness, plan(TOWER, vec![LEFT_TIME]));
        let old = harness.world.get::<SceneStamp>(first).cloned().unwrap();
        harness.sent::<PlayerEnterSceneNotify>();
        let player = harness.player(OWNER);
        let retry = TowerLevelPlan {
            attempt: 2,
            entry_point: None,
            ..plan(TOWER, vec![LEFT_TIME])
        };

        let again = enter_level(&mut harness.world, player, retry).unwrap();
        harness.settle();
        let (_, notify) = harness.sent::<PlayerEnterSceneNotify>().remove(0);
        harness.arrive(OWNER);

        assert_eq!(notify.r#type, EnterType::ENTER_DUNGEON);
        assert_ne!(notify.scene_transaction, old.transaction);
        assert_ne!(first, again);
        assert!(harness.world.get_entity(first).is_err());
        assert_eq!(dungeon_of(&harness.world, player), Some(again));
        let instance = harness.world.get::<DungeonScene>(again).unwrap();
        assert_eq!(
            (instance.phase, instance.players.clone()),
            (DungeonPhase::Running, vec![OWNER])
        );
        assert_eq!(harness.world.get::<TowerRun>(again).unwrap().attempt, 2);
        let player = harness.player(OWNER);
        let back = harness.world.get::<ReturnPoint>(player).copied().unwrap();
        assert_eq!(back.scene_id, BIG_WORLD);
    }

    #[test]
    fn a_retry_of_a_running_level_settles_the_old_one_as_a_cancel() {
        let mut harness = Harness::new();
        let scene = enter_tower(&mut harness, plan(TOWER, vec![LEFT_TIME]));
        let retry = TowerLevelPlan {
            attempt: 2,
            entry_point: None,
            ..plan(TOWER, vec![LEFT_TIME])
        };

        let again = enter_tower(&mut harness, retry);
        harness.advance(Duration::from_secs(30));

        let settled: Vec<_> = harness
            .events::<DungeonSettled>()
            .iter()
            .map(|settled| (settled.scene, settled.result.outcome))
            .collect();
        assert_eq!(settled, [(scene, DungeonOutcome::Cancel)]);
        let instance = harness.world.get::<DungeonScene>(again).unwrap();
        assert_eq!(instance.phase, DungeonPhase::Running);
        let player = harness.player(OWNER);
        assert_eq!(dungeon_of(&harness.world, player), Some(again));
        assert_eq!(outcome(&harness.world, again), None);
    }

    #[test]
    fn a_refused_entry_tells_070_and_leaves_the_old_run_running() {
        let mut harness = Harness::new();
        let scene = enter_tower(&mut harness, plan(TOWER, vec![LEFT_TIME]));
        let player = harness.player(OWNER);
        let unknown = TowerLevelPlan {
            attempt: 2,
            ..plan(DungeonId(404), Vec::new())
        };

        let refused = enter_level(&mut harness.world, player, unknown);
        harness.settle();

        assert!(matches!(refused, Err(DungeonError::UnknownDungeon(_))));
        let failed = harness.events::<TowerEnterFailed>();
        assert_eq!(
            failed,
            [TowerEnterFailed {
                uid: OWNER,
                attempt: 2,
                live: Some(1)
            }]
        );
        assert_eq!(dungeon_of(&harness.world, player), Some(scene));
        surrender(&mut harness.world, player).unwrap();
        let settled = outcome(&harness.world, scene).unwrap();
        assert_eq!(settled.attempt, 1);
    }

    #[test]
    fn an_entry_during_the_transfer_names_the_level_on_the_way() {
        let mut harness = Harness::new();
        let player = harness.player(OWNER);
        let level = plan(TOWER, vec![LEFT_TIME]);
        enter_level(&mut harness.world, player, level).unwrap();
        harness.settle();
        let again = TowerLevelPlan {
            attempt: 2,
            ..plan(TOWER, vec![LEFT_TIME])
        };

        let refused = enter_level(&mut harness.world, player, again);
        harness.settle();

        assert!(matches!(
            refused,
            Err(DungeonError::Refused(_, Retcode::FAIL))
        ));
        let failed = harness.events::<TowerEnterFailed>();
        assert_eq!(failed[0].live, Some(1));
    }

    #[test]
    fn a_refused_retry_leaves_the_old_level_running_in_its_scene() {
        let mut harness = Harness::new();
        let scene = enter_tower(&mut harness, plan(TOWER, vec![LEFT_TIME]));
        let player = harness.player(OWNER);
        let lost = TowerLevelPlan {
            attempt: 2,
            entry_point: Some((BIG_WORLD, PointId(404))),
            ..plan(TOWER, vec![LEFT_TIME])
        };

        let added = SceneTagOp {
            tag: SceneTagId(301),
            op: TagOp::Add,
        };
        let mut owned = owned_world_mut(&mut harness.world).unwrap();
        owned.scenes.entry(DUNGEON_SCENE).or_default().tag_ops = vec![added];
        assert!(set_group_dead(&mut harness.world, scene, SETTLE_GROUP_ID));

        let refused = enter_level(&mut harness.world, player, lost);
        harness.settle();

        assert!(refused.is_err());
        let instance = harness.world.get::<DungeonScene>(scene).unwrap();
        assert_eq!(instance.phase, DungeonPhase::Running);
        assert_eq!(harness.events::<TowerEnterFailed>()[0].live, Some(1));
        assert_eq!(dungeon_of(&harness.world, player), Some(scene));
        let tower_scene = scene_of(&harness.world, TOWER).unwrap();
        assert_eq!(scene_entity(&harness.world, tower_scene), Some(scene));
        let owned = owned_world(&harness.world).unwrap();
        assert_eq!(owned.scenes[&DUNGEON_SCENE].tag_ops, [added]);
        assert!(is_group_dead(&harness.world, scene, SETTLE_GROUP_ID));
    }

    #[test]
    fn a_surrender_during_the_retry_transfer_cancels_the_fresh_level() {
        let mut harness = Harness::new();
        let first = enter_tower(&mut harness, plan(TOWER, vec![LEFT_TIME]));
        let player = harness.player(OWNER);
        let retry = TowerLevelPlan {
            attempt: 2,
            entry_point: None,
            ..plan(TOWER, vec![LEFT_TIME])
        };
        let again = enter_level(&mut harness.world, player, retry).unwrap();
        harness.settle();

        surrender(&mut harness.world, player).unwrap();

        assert_ne!(first, again);
        let instance = harness.world.get::<DungeonScene>(again).unwrap();
        let cancelled = DungeonPhase::Settled(DungeonOutcome::Cancel);
        assert_eq!(instance.phase, cancelled);
    }

    #[test]
    fn a_retired_levels_challenge_leaves_the_fresh_level_alone() {
        let mut harness = Harness::new();
        let scene = enter_tower(&mut harness, plan(TOWER, vec![LEFT_TIME]));
        let group = harness.group(scene, SETTLE_GROUP_ID);
        let params = vec![60, SETTLE_GROUP_ID.0, 2, 0];
        challenge::begin(&mut harness.world, group, LOWER, ChallengeId(1), params).unwrap();
        harness.settle();
        let player = harness.player(OWNER);
        let retry = TowerLevelPlan {
            attempt: 2,
            entry_point: None,
            ..plan(TOWER, vec![LEFT_TIME])
        };

        let again = enter_level(&mut harness.world, player, retry).unwrap();
        harness.settle();
        challenge::stop(&mut harness.world, group, LOWER, false).unwrap();
        harness.settle();
        harness.arrive(OWNER);

        let instance = harness.world.get::<DungeonScene>(again).unwrap();
        assert!(instance.challenge_left_times.0.is_empty());
        assert!(run(&harness, again).timing.is_empty());
    }

    #[test]
    fn surrender_settles_the_level_as_a_cancel() {
        let mut harness = Harness::new();
        let scene = enter_tower(&mut harness, plan(TOWER, vec![LEFT_TIME]));
        let player = harness.player(OWNER);

        surrender(&mut harness.world, player).unwrap();

        let instance = harness.world.get::<DungeonScene>(scene).unwrap();
        let cancelled = DungeonPhase::Settled(DungeonOutcome::Cancel);
        assert_eq!(instance.phase, cancelled);
    }

    // Official surrender sets no quit reason, so the level waits its fail countdown.
    #[test]
    fn surrender_closes_the_level_on_the_fail_countdown() {
        let mut harness = Harness::new();
        enter_tower(&mut harness, plan(TOWER, vec![LEFT_TIME]));
        let player = harness.player(OWNER);
        let now = harness.world.resource::<WallClock>().now();

        surrender(&mut harness.world, player).unwrap();
        harness.settle();

        let result = &harness.events::<DungeonSettled>()[0].result;
        assert_eq!(result.close_at, now.saturating_add(Duration::from_secs(20)));
    }

    #[test]
    fn a_quit_request_leaves_a_tower_level_at_once() {
        let mut harness = Harness::new();
        let scene = enter_tower(&mut harness, plan(TOWER, vec![LEFT_TIME]));
        let player = harness.player(OWNER);

        quit_request(
            &mut harness.world,
            player,
            Departure::AfterSettle,
            QuitReason::Client,
        )
        .unwrap();

        let instance = harness.world.get::<DungeonScene>(scene).unwrap();
        let cancelled = DungeonPhase::Settled(DungeonOutcome::Cancel);
        assert_eq!(instance.phase, cancelled);
        assert!(harness.entering(OWNER).is_some());
    }

    #[test]
    fn surrender_off_a_tower_level_is_refused() {
        let mut harness = Harness::new();
        harness.enter(OWNER, FIGHT);
        let player = harness.player(OWNER);

        let refused = surrender(&mut harness.world, player);

        assert!(matches!(refused, Err(DungeonError::NotInDungeon)));
    }

    fn in_time(scene_ms: u64, limit_s: u32) -> Cond {
        let spec = CondSpec {
            kind: CondKind::InTime,
            param_index: 1,
            params: vec![limit_s],
        };
        let cx = InitCx {
            now_ms: scene_ms,
            is_child: false,
            guarded_hp: None,
        };
        Cond::new(&spec, cx).unwrap()
    }

    #[test]
    fn a_finished_challenge_freezes_its_left_time_for_the_settle() {
        let mut harness = Harness::new();
        let lower_only = StarCond::LeftTime {
            lower: LOWER,
            upper: LOWER,
            seconds: 90,
        };
        let upper_only = StarCond::LeftTime {
            lower: UPPER,
            upper: UPPER,
            seconds: 90,
        };
        let scene = enter_tower(&mut harness, plan(TOWER, vec![lower_only, upper_only]));
        let started = scene_ms(&harness.world, scene);
        let mut run = harness.world.get_mut::<TowerRun>(scene).unwrap();
        let key = (SETTLE_GROUP_ID, LOWER);
        run.timing.insert(key, Timing::Live(in_time(started, 120)));
        let finished = ChallengeFinished {
            scene_id: DUNGEON_SCENE,
            group_id: SETTLE_GROUP_ID,
            index: LOWER,
            challenge_id: ChallengeId(1),
            trans_no: String::new(),
            result: ChallengeResult::Success,
            time_cost_s: 0,
            left_time_s: 0,
            uids: vec![OWNER],
        };
        on_challenge_finished(&mut harness.world, &finished);
        harness.advance(Duration::from_secs(60));
        settle(&mut harness.world, scene, DungeonOutcome::Success);

        let outcome = outcome(&harness.world, scene).unwrap();

        assert_eq!(outcome.finished_conds, [1]);
        assert_eq!((outcome.uid, outcome.attempt), (OWNER, 1));
    }

    #[test]
    fn outcome_is_none_off_a_tower_level() {
        let mut harness = Harness::new();
        let scene = harness.enter(OWNER, FIGHT);

        assert_eq!(outcome(&harness.world, scene), None);
    }

    const MONOLITH: GadgetId = GadgetId(70_350_035);

    fn beaten(harness: &mut Harness, scene: Entity, uid: Uid) {
        let beaten = AvatarBeaten {
            uid,
            scene,
            avatar: Guid::new(uid, 1),
            attacker: None,
        };
        emit(&mut harness.world, beaten);
        harness.settle();
    }

    fn gadget_hurt(harness: &mut Harness, scene: Entity, gadget_id: GadgetId) {
        let gadget = Gadget {
            gadget_id,
            kind: GadgetType::RewardStatue,
            born: GadgetBornType::NONE,
            owner: None,
            mark_flag: 0,
            interact_id: None,
        };
        let id = EntityId::new(EntityCategory::Gadget, 900).unwrap();
        let target = harness.world.spawn((gadget, InScene { scene, id })).id();
        let hurt = CreatureHurt {
            target,
            attacker_uid: Some(OWNER),
            element: ElementType::None,
        };
        emit(&mut harness.world, hurt);
        harness.settle();
    }

    fn run(harness: &Harness, scene: Entity) -> &TowerRun {
        harness.world.get::<TowerRun>(scene).unwrap()
    }

    #[test]
    fn a_damaging_hit_on_the_runs_avatar_marks_the_run_hurt() {
        let mut harness = Harness::new();
        let scene = enter_tower(&mut harness, plan(TOWER, Vec::new()));

        beaten(&mut harness, scene, GUEST);
        let after_another = run(&harness, scene).hurt;
        beaten(&mut harness, scene, OWNER);

        assert!(!after_another);
        assert!(run(&harness, scene).hurt);
    }

    #[test]
    fn a_hurt_gadget_is_kept_and_a_retry_starts_clean() {
        let mut harness = Harness::new();
        let scene = enter_tower(&mut harness, plan(TOWER, Vec::new()));
        beaten(&mut harness, scene, OWNER);

        gadget_hurt(&mut harness, scene, MONOLITH);
        let kept = run(&harness, scene).hurt_gadgets.clone();
        let retry = TowerLevelPlan {
            attempt: 2,
            entry_point: None,
            ..plan(TOWER, Vec::new())
        };
        let again = enter_tower(&mut harness, retry);

        assert_eq!(kept, BTreeSet::from([MONOLITH]));
        let fresh = run(&harness, again);
        assert!(!fresh.hurt && fresh.hurt_gadgets.is_empty());
    }

    #[test]
    fn outcome_carries_the_hurt_marks_and_the_fight_statistic() {
        let mut harness = Harness::new();
        let scene = enter_tower(&mut harness, plan(TOWER, Vec::new()));
        let player = harness.player(OWNER);
        beaten(&mut harness, scene, OWNER);
        gadget_hurt(&mut harness, scene, MONOLITH);
        let keqing = open_shen_types::AvatarId(10000042);
        let mut fight = harness
            .world
            .get_mut::<DungeonFightStatistic>(scene)
            .unwrap();
        fight.kills.insert(keqing, 3);

        surrender(&mut harness.world, player).unwrap();
        harness.settle();
        gadget_hurt(&mut harness, scene, GadgetId(70_350_036));

        let settled = outcome(&harness.world, scene).unwrap();
        assert!(settled.hurt);
        assert_eq!(settled.hurt_gadgets, BTreeSet::from([MONOLITH]));
        assert_eq!(settled.fight.kills, BTreeMap::from([(keqing, 3)]));
    }

    #[test]
    fn set_up_team_restarts_the_speed_check() {
        let mut harness = Harness::new();
        let level = TowerLevelPlan {
            teams: teams(),
            ..plan(TOWER, Vec::new())
        };
        let scene = enter_tower(&mut harness, level);
        let player = harness.player(OWNER);
        harness
            .world
            .entity_mut(player)
            .insert(SpeedSamples::default());

        set_up(&mut harness, scene, 2).unwrap();

        assert!(harness.world.get::<SpeedSamples>(player).is_none());
    }
}
