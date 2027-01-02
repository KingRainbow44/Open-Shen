//! Group challenges: conditions, inputs and notifies.

pub mod cond;
pub(crate) mod count;
pub mod father;
pub(crate) mod interrupt;
pub mod kind;
pub mod mark;
pub mod record;
mod team_ability;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_proto::game::dungeon_challenge_finish_notify::Detail as FinishDetail;
use open_shen_proto::game::{
    ChallengeDataNotify, ChallengeFinishType, DungeonChallengeBeginNotify,
    DungeonChallengeFinishNotify, StrengthenPointData,
};
use open_shen_resources::{AbilityState, DungeonChallengeRow, ResourcePack};
use open_shen_types::{ConfigId, EntityCategory, EntityId, GroupId, LifeState, SceneId, Uid};
use open_shen_world_ability::{AbilityStateChanged, StateChange};
use open_shen_world_combat::{
    CreatureDamaged, ElementReactionTriggered, FightProps, HpRatioChanged, LifeStateChanged,
    ShieldAbsorbed, all_avatars_dead,
};
use open_shen_world_scene::enter::Entering;
use open_shen_world_scene::entity::EntityKind;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::scene::{is_retired, scene_entity};
use tracing::{debug, warn};

use crate::challenge::cond::{Cond, Effect, FatherProperty, InitCx, RelaxKind};
use crate::challenge::kind::{ChallengeType, ComposeError, CondKind, CondSpec, compose};
use crate::challenge::mark::MarkedBy;
use crate::challenge::team_ability::Change;
use crate::consts::EventType;
use crate::error::GroupError;
use crate::event::{GroupEvent, GroupTarget, raise_now};
use crate::group::{FromGroup, Group, GroupIndex, GroupKey, GroupViewers, MemberKind};

/// Every condition's `onTimer` runs this often.
const TIMER_INTERVAL: Duration = Duration::from_millis(200);

/// The script's challenge index, unique in its group.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ChallengeIndex(pub u32);

/// A `DungeonChallengeConfigData` id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ChallengeId(pub u32);

/// On a dungeon scene: the dungeon row's `type` (`DUNGEON_EFFIGY`, ...).
///
/// World-dungeon puts it on.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct SceneDungeonType(pub Arc<str>);

const KEPT_ON_EXIT_VIEW: [&str; 2] = ["DUNGEON_EFFIGY", "DUNGEON_CHAR_AMUSEMENT"];

/// On a group root: its challenges by index and the 200 ms timer while any exists.
#[derive(Component, Default)]
pub struct ChallengeSlots {
    challenges: BTreeMap<ChallengeIndex, Challenge>,
    timer: Option<TimerId>,
}

impl ChallengeSlots {
    pub fn get(&self, index: ChallengeIndex) -> Option<&Challenge> {
        self.challenges.get(&index)
    }
}

#[derive(Clone, Debug)]
pub struct Challenge {
    pub index: ChallengeIndex,
    pub id: ChallengeId,
    pub kind: ChallengeType,
    /// 0 for a plain challenge, its own index on a father, the father's on a child.
    pub father_index: u32,
    pub conds: Vec<Cond>,
    /// The padded script params.
    ///
    /// A child keeps them until its father starts it.
    pub params: Vec<u32>,
    /// `DungeonChallengeBeginNotify.param_list`.
    pub display: Vec<u32>,
    /// Scene-clock begin.
    ///
    /// `None` until it starts.
    pub start_ms: Option<u64>,
    /// `AttachChildChallenge`'s uid list.
    ///
    /// Empty shows it to every viewer.
    pub uid_set: BTreeSet<Uid>,
    /// Viewers it is shown to, kept in step with the group's view.
    pub viewers: BTreeSet<Uid>,
    pub trans_no: String,
    pub succ_points: u32,
    pub fail_points: u32,
    pub fail_on_wipe: bool,
    pub children: BTreeSet<ChallengeIndex>,
    pub event_mark: u32,
    pub record_type: u32,
    pub settle_on_related_exit: bool,
    pub hide_unrelated: bool,
    /// 7.2 `isSuccessWhenNotSettled`, read as: still running when its father ends is a success.
    pub success_when_not_settled: bool,
    pub team_ability_groups: Arc<[String]>,
}

impl Challenge {
    pub fn is_father(&self) -> bool {
        self.father_index == self.index.0
    }

    pub fn is_child(&self) -> bool {
        self.father_index != 0 && !self.is_father()
    }

    fn shown_to(&self, uid: Uid) -> bool {
        self.uid_set.is_empty() || self.uid_set.contains(&uid)
    }
}

/// `Script` finishes never set a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FinishReason {
    None,
    Script,
    ExitView,
}

/// The stat reason of a finish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FinishStat {
    Succ,
    Fail,
    /// The client interrupts it (`DungeonInterruptChallengeReq`): a fail with its event.
    ClientInterrupt,
    Timeout,
    ExitSight,
    /// A child still running when its father ends: no script event or `ChallengeFinished`.
    Stop,
    Pause,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChallengeResult {
    Success,
    Fail,
    Pause,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChallengeStarted {
    pub scene_id: SceneId,
    pub group_id: GroupId,
    pub index: ChallengeIndex,
    pub challenge_id: ChallengeId,
    pub trans_no: String,
    pub uids: Vec<Uid>,
}

impl Event for ChallengeStarted {}

/// Feeds the pass conditions, quests and watchers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChallengeFinished {
    pub scene_id: SceneId,
    pub group_id: GroupId,
    pub index: ChallengeIndex,
    pub challenge_id: ChallengeId,
    pub trans_no: String,
    pub result: ChallengeResult,
    pub time_cost_s: u32,
    /// 0 when no condition keeps a time limit.
    pub left_time_s: u32,
    pub uids: Vec<Uid>,
}

impl Event for ChallengeFinished {}

/// What a settle hook reads off a finishing challenge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChallengeSettle {
    pub scene: Entity,
    pub group: Entity,
    pub index: ChallengeIndex,
    pub success: bool,
}

/// One viewer's detail for its copy of `DungeonChallengeFinishNotify`.
pub type ChallengeSettleFill = fn(&mut World, &ChallengeSettle, Uid) -> Option<FinishDetail>;

/// Runs when a dungeon challenge settles.
///
/// The game seam sets it.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct ChallengeSettleHook(pub Option<ChallengeSettleFill>);

/// The strengthen points for a player in a scene.
///
/// Empty outside a dungeon.
pub type StrengthenAdvice = fn(&World, Entity, Uid) -> BTreeMap<u32, StrengthenPointData>;

/// Set by the game seam, which alone reaches the player's avatars.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct StrengthenAdviceHook(pub Option<StrengthenAdvice>);

/// The hook's map, empty while no hook is set.
pub fn strengthen_advice(
    world: &World,
    scene: Entity,
    uid: Uid,
) -> BTreeMap<u32, StrengthenPointData> {
    let hook = world
        .get_resource::<StrengthenAdviceHook>()
        .and_then(|hook| hook.0);
    hook.map(|advice| advice(world, scene, uid))
        .unwrap_or_default()
}

#[derive(Debug, thiserror::Error)]
pub enum ChallengeError {
    #[error(transparent)]
    Group(#[from] GroupError),
    #[error("the world owner is not in the world")]
    NoOwner,
    #[error("challenge id {0:?} is not in DungeonChallengeConfigData")]
    UnknownId(ChallengeId),
    #[error("challenge type {0:?} cannot be begun here")]
    Unsupported(ChallengeType),
    #[error("challenge {0:?}: a condition reads past its params")]
    MissingParams(ChallengeIndex),
    #[error("challenge {0:?}: a condition refused its params")]
    BadParams(ChallengeIndex),
    #[error("challenge index {0:?} is already in this group")]
    AlreadyExists(ChallengeIndex),
    #[error("challenge index {0:?} is not running in this group")]
    NotRunning(ChallengeIndex),
    #[error("challenge index {0:?} is not a father")]
    NotFather(ChallengeIndex),
}

/// Begins a challenge, behind `ActiveChallenge` and `StartChallenge`.
pub fn begin(
    world: &mut World,
    group: Entity,
    index: ChallengeIndex,
    id: ChallengeId,
    params: Vec<u32>,
) -> Result<(), ChallengeError> {
    owner_present(world)?;
    if slots(world, group).is_some_and(|slots| slots.challenges.contains_key(&index)) {
        return Err(ChallengeError::AlreadyExists(index));
    }

    let mut challenge = new_challenge(world, index, id, 0)?;
    if challenge.kind == ChallengeType::FatherSuccInTime {
        return Err(ChallengeError::Unsupported(challenge.kind));
    }

    build_conds(world, group, &mut challenge, params)?;
    challenge.trans_no = next_trans_no(world)?;
    challenge.start_ms = Some(scene_ms(world, group));
    insert(world, group, challenge);
    start_timer(world, group)?;
    on_challenge_begin(world, group, index);

    Ok(())
}

/// Fails what the group's viewers see.
pub fn finish_players_challenges(
    world: &mut World,
    group: Entity,
    exclude_father: Option<ChallengeIndex>,
) {
    for uid in group_viewers(world, group) {
        for seen in groups_in_sight(world, uid) {
            fail_all_but_father(world, seen, exclude_father);
        }
    }
}

/// Fails every challenge with the exit sight stat, sparing `father`'s family.
fn fail_all_but_father(world: &mut World, group: Entity, father: Option<ChallengeIndex>) {
    for index in all_indices(world, group) {
        let spared = slots(world, group)
            .and_then(|slots| slots.get(index))
            .is_none_or(|challenge| {
                father.is_some_and(|father| challenge.father_index == father.0)
            });
        if !spared {
            let (result, reason) = (ChallengeResult::Fail, FinishReason::None);
            let _ = finish(world, group, index, result, reason, FinishStat::ExitSight);
        }
    }
}

/// Stops the challenge with `StopChallenge`, and `EndFatherChallenge` with `false`.
pub fn stop(
    world: &mut World,
    group: Entity,
    index: ChallengeIndex,
    success: bool,
) -> Result<(), ChallengeError> {
    running(world, group, index)?;
    let stat = if success {
        FinishStat::Succ
    } else {
        FinishStat::Fail
    };
    let result = if success {
        ChallengeResult::Success
    } else {
        ChallengeResult::Fail
    };

    finish(world, group, index, result, FinishReason::Script, stat)
}

/// A finish of type `PAUSE`.
///
/// Nothing resumes it.
pub fn pause(
    world: &mut World,
    group: Entity,
    index: ChallengeIndex,
) -> Result<(), ChallengeError> {
    running(world, group, index)?;
    let (result, reason) = (ChallengeResult::Pause, FinishReason::Script);

    finish(world, group, index, result, reason, FinishStat::Pause)
}

/// Adds to the `Lua` condition's counter.
pub fn add_progress(
    world: &mut World,
    group: Entity,
    index: ChallengeIndex,
    count: u32,
) -> Result<(), ChallengeError> {
    running(world, group, index)?;
    for_conds(world, group, &[index], |cond, _| {
        cond.on_add_progress(count)
    });

    Ok(())
}

/// A positive delta past the limit needs `can_exceed`.
pub fn add_duration(
    world: &mut World,
    group: Entity,
    index: ChallengeIndex,
    delta_s: i32,
    can_exceed: bool,
) -> Result<(), ChallengeError> {
    running(world, group, index)?;
    let property = FatherProperty::Duration;
    for_conds(world, group, &[index], |cond, now| {
        cond.on_modify(property, delta_s, can_exceed, now)
    });

    Ok(())
}

/// Sets the duration so `left_s` seconds are left after it.
pub fn set_duration(
    world: &mut World,
    group: Entity,
    index: ChallengeIndex,
    left_s: u32,
) -> Result<(), ChallengeError> {
    running(world, group, index)?;
    for_conds(world, group, &[index], |cond, now| {
        cond.on_set_duration(left_s, now)
    });

    Ok(())
}

/// A gather mark raises its marked event at once.
pub fn set_event_mark(
    world: &mut World,
    group: Entity,
    index: ChallengeIndex,
    mark: u32,
) -> Result<(), ChallengeError> {
    let challenge = world
        .get_mut::<ChallengeSlots>(group)
        .and_then(|slots| slots.into_inner().challenges.get_mut(&index))
        .ok_or(ChallengeError::NotRunning(index))?;
    challenge.event_mark = mark;

    let challenge = challenge.clone();
    mark::raise(world, group, &challenge, MarkedBy::Init);

    Ok(())
}

/// Whether the challenge is present and started.
pub fn is_running(world: &World, group: Entity, index: ChallengeIndex) -> bool {
    slots(world, group)
        .and_then(|slots| slots.get(index))
        .is_some_and(|challenge| challenge.start_ms.is_some())
}

/// Whether the challenge runs in any group of the scene.
pub fn is_running_in_scene(world: &World, scene: Entity, id: ChallengeId) -> bool {
    let groups = world.resource::<GroupIndex>().of_scene(scene);
    groups.into_iter().any(|(_, group)| {
        slots(world, group).is_some_and(|slots| {
            slots
                .challenges
                .values()
                .any(|challenge| challenge.id == id && challenge.start_ms.is_some())
        })
    })
}

/// The scene's groups with a challenge `uid` views.
pub fn groups_seen_by(world: &mut World, scene: Entity, uid: Uid) -> Vec<(GroupId, Entity)> {
    let groups = groups_watching(world, uid);
    groups
        .into_iter()
        .filter_map(|group| {
            let key = world.get::<Group>(group)?.key;
            (key.scene == scene).then_some((key.group, group))
        })
        .collect()
}

pub fn transaction(world: &World, group: Entity, index: ChallengeIndex) -> Option<String> {
    slots(world, group)
        .and_then(|slots| slots.get(index))
        .map(|challenge| challenge.trans_no.clone())
}

/// Counts a kill, ahead of the monster's despawn.
pub fn on_monster_died(world: &mut World, from: FromGroup) {
    if from.kind != MemberKind::Monster {
        return;
    }

    let (group, own, config) = (from.group, from.group_id.0, from.config_id.0);
    let indices = all_indices(world, group);
    for_conds(world, group, &indices, |cond, now| {
        cond.on_monster_die(own, config, own, now)
    });
}

/// Fires after a trigger's action and before its count moves.
pub(crate) fn on_trigger_fired(world: &mut World, group: Entity, event: i64, tag: &str) {
    let indices = all_indices(world, group);
    if indices.is_empty() {
        return;
    }

    let events = [u32::try_from(event).unwrap_or(0)];
    for_conds(world, group, &indices, |cond, _| {
        cond.on_trigger(&events, tag)
    });
}

pub(crate) fn trans_nos(world: &World, group: Entity) -> Vec<String> {
    slots(world, group).map_or_else(Vec::new, |slots| {
        let challenges = slots.challenges.values();
        challenges
            .map(|challenge| challenge.trans_no.clone())
            .collect()
    })
}

/// The group's challenges that are none of `earlier`, by `trans_no`.
pub(crate) fn begun_since(world: &World, group: Entity, earlier: &[String]) -> Vec<ChallengeIndex> {
    slots(world, group).map_or_else(Vec::new, |slots| {
        let challenges = slots.challenges.values();
        challenges
            .filter(|challenge| !earlier.contains(&challenge.trans_no))
            .map(|challenge| challenge.index)
            .collect()
    })
}

/// Handles a player leaving the group's view, where `viewers` still counts `uid`.
///
/// The challenges in `spared` run on.
pub(crate) fn on_group_exit_player_view(
    world: &mut World,
    group: Entity,
    uid: Uid,
    viewers: usize,
    spared: &[ChallengeIndex],
) {
    if all_indices(world, group).is_empty() {
        return;
    }

    if viewers == 1 {
        if !keeps_on_exit_view(world, group, uid) {
            clear_but(world, group, FinishReason::ExitView, spared);
        }
        notify_guest_exit(world, group, uid);
        return;
    }

    let settling: Vec<ChallengeIndex> = slots(world, group)
        .map(|slots| {
            slots
                .challenges
                .values()
                .filter(|challenge| {
                    challenge.is_child()
                        && challenge.start_ms.is_some()
                        && challenge.settle_on_related_exit
                        && !spared.contains(&challenge.index)
                        && is_last_related_viewer(world, group, challenge, uid)
                })
                .map(|challenge| challenge.index)
                .collect()
        })
        .unwrap_or_default();
    for index in settling {
        let (result, reason) = (ChallengeResult::Fail, FinishReason::None);
        let _ = finish(world, group, index, result, reason, FinishStat::ExitSight);
    }

    notify_guest_exit(world, group, uid);
}

/// Whether the challenge keeps running on a view exit.
///
/// Effigy and amusement dungeons do unless the viewer is off to another scene.
fn keeps_on_exit_view(world: &World, group: Entity, uid: Uid) -> bool {
    let Some(scene_id) = world.get::<Group>(group).map(|group| group.scene_id) else {
        return false;
    };

    let kept = scene_entity(world, scene_id)
        .and_then(|scene| world.get::<SceneDungeonType>(scene))
        .is_some_and(|kind| KEPT_ON_EXIT_VIEW.contains(&&*kind.0));
    if !kept {
        return false;
    }

    let dest = world
        .resource::<PlayerIndex>()
        .get(uid)
        .and_then(|player| world.get::<Entering>(player))
        .map(|entering| entering.dest.scene_id);

    dest.is_none_or(|dest| dest == scene_id)
}

/// A player's first sight of the group.
pub(crate) fn on_group_enter_player_view(world: &mut World, group: Entity, uid: Uid) {
    show_running(world, group, uid);
    record::notify_records(world, group, uid, None);
}

/// Shows the player the running challenges not shown to them yet.
pub(crate) fn show_running(world: &mut World, group: Entity, uid: Uid) {
    let Some(group_id) = group_id(world, group) else {
        return;
    };

    let shown: Vec<Challenge> = slots(world, group)
        .map(|slots| {
            slots
                .challenges
                .values()
                .filter(|challenge| challenge.start_ms.is_some() && challenge.shown_to(uid))
                .filter(|challenge| !challenge.viewers.contains(&uid))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    for challenge in shown {
        send(
            world,
            Recipient::Player(uid),
            begin_notify(&challenge, group_id),
        );
        for notify in initial_data(world, group, &challenge) {
            send(world, Recipient::Player(uid), notify);
        }

        if let Some(mut slots) = world.get_mut::<ChallengeSlots>(group)
            && let Some(held) = slots.challenges.get_mut(&challenge.index)
        {
            held.viewers.insert(uid);
        }

        team_ability::change(world, group, &challenge, &[uid], Change::Grant);
    }
}

/// Clears the group: every challenge fails with its events, then the timer goes.
pub(crate) fn clear(world: &mut World, group: Entity, reason: FinishReason) {
    clear_but(world, group, reason, &[]);
}

/// `clear`, but the challenges in `spared` run on.
fn clear_but(world: &mut World, group: Entity, reason: FinishReason, spared: &[ChallengeIndex]) {
    for index in all_indices(world, group) {
        if spared.contains(&index) {
            continue;
        }

        if slots(world, group).is_some_and(|slots| slots.challenges.contains_key(&index)) {
            let _ = finish(
                world,
                group,
                index,
                ChallengeResult::Fail,
                reason,
                FinishStat::ExitSight,
            );
        }
    }

    if let Some(mut slots) = world.get_mut::<ChallengeSlots>(group) {
        slots.challenges.retain(|index, _| spared.contains(index));
    }

    if all_indices(world, group).is_empty() {
        stop_timer(world, group);
    }
}

pub(crate) fn on_life_state_changed(world: &mut World, changed: &LifeStateChanged) {
    if changed.to != LifeState::Dead {
        return;
    }

    if world.get::<Avatar>(changed.entity).is_some() {
        on_avatar_died(world, changed.entity);
        return;
    }

    if let Some(from) = world.get::<FromGroup>(changed.entity).copied()
        && from.kind == MemberKind::Gadget
    {
        on_gadget_hp(world, from, true, 0.0);
    }
}

/// Forwards the hit to the hurt monster's own group, for an avatar's hit only.
pub(crate) fn on_creature_damaged(world: &mut World, damaged: &CreatureDamaged) {
    let Some(from) = world.get::<FromGroup>(damaged.target).copied() else {
        return;
    };

    let by_avatar = damaged.attacker.is_some_and(|attacker| {
        world.get::<EntityKind>(attacker) == Some(&EntityKind(EntityCategory::Avatar))
    });

    if from.kind != MemberKind::Monster || !by_avatar {
        return;
    }

    let indices = all_indices(world, from.group);
    for_conds(world, from.group, &indices, |cond, _| {
        cond.on_creature_hurt(damaged.amount)
    });
}

/// Whether a challenge of the monster's own group counts what shields absorb from it.
pub(crate) fn counts_absorbs(world: &World, attacker: Entity) -> bool {
    let Some(from) = world.get::<FromGroup>(attacker) else {
        return false;
    };

    slots(world, from.group).is_some_and(|slots| {
        let kind = ChallengeType::SheildAbsorbDamageCount;
        slots
            .challenges
            .values()
            .any(|challenge| challenge.kind == kind && challenge.start_ms.is_some())
    })
}

/// Forwards the absorb to the attacking monster's own group.
pub(crate) fn on_shield_absorbed(world: &mut World, absorbed: &ShieldAbsorbed) {
    let Some(from) = world.get::<FromGroup>(absorbed.attacker).copied() else {
        return;
    };

    let on_avatar =
        world.get::<EntityKind>(absorbed.defender) == Some(&EntityKind(EntityCategory::Avatar));
    if from.kind != MemberKind::Monster || !on_avatar {
        return;
    }

    let indices = all_indices(world, from.group);
    for_conds(world, from.group, &indices, |cond, _| {
        cond.on_shield_absorb(absorbed.amount)
    });
}

/// Forwards the reaction to the reacting monster's own group only.
pub(crate) fn on_element_reaction(world: &mut World, triggered: &ElementReactionTriggered) {
    let Some(from) = world.get::<FromGroup>(triggered.target).copied() else {
        return;
    };

    let (reaction, by_avatar) = (triggered.reaction, triggered.by_avatar);

    let indices = all_indices(world, from.group);
    for_conds(world, from.group, &indices, |cond, now| {
        cond.on_element_reaction(reaction, by_avatar, now)
    });
}

pub(crate) fn on_hp_ratio_changed(world: &mut World, changed: &HpRatioChanged) {
    if let Some(from) = world.get::<FromGroup>(changed.entity).copied()
        && from.kind == MemberKind::Gadget
    {
        on_gadget_hp(world, from, false, changed.ratio * 100.0);
    }
}

pub(crate) fn on_ability_state_changed(world: &mut World, changed: &AbilityStateChanged) {
    let frozen =
        changed.state == AbilityState::ElementFrozen && changed.change == StateChange::Added;
    if frozen && world.get::<Avatar>(changed.entity).is_some() {
        on_avatar_frozen(world, changed.entity);
    }
}

/// An avatar froze.
fn on_avatar_frozen(world: &mut World, avatar: Entity) {
    let Some((_, uid)) = owner_of(world, avatar) else {
        return;
    };

    for group in groups_in_sight(world, uid) {
        let indices = all_indices(world, group);
        for_conds(world, group, &indices, |cond, _| cond.on_avatar_frozen());
    }
}

/// The groups whose challenges saw the player begin.
fn on_avatar_died(world: &mut World, avatar: Entity) {
    let Some((player, uid)) = owner_of(world, avatar) else {
        return;
    };

    let all_dead = all_avatars_dead(world, player);
    for group in groups_watching(world, uid) {
        let indices = all_indices(world, group);
        for_conds(world, group, &indices, |cond, _| {
            cond.on_avatar_die(all_dead)
        });
    }
}

/// The gadget's own group.
fn on_gadget_hp(world: &mut World, from: FromGroup, died: bool, percent: f32) {
    let indices = all_indices(world, from.group);
    let (group_id, config) = (from.group_id.0, from.config_id.0);
    for_conds(world, from.group, &indices, |cond, _| {
        cond.on_gadget_hp(group_id, config, died, percent)
    });
}

/// The groups the player sees a member of.
fn groups_in_sight(world: &mut World, uid: Uid) -> Vec<Entity> {
    let mut query = world.query::<(Entity, &GroupViewers)>();
    let groups: Vec<Entity> = query
        .iter(world)
        .filter(|(_, viewers)| viewers.0.contains_key(&uid))
        .map(|(group, _)| group)
        .collect();

    by_group_id(world, groups)
}

fn groups_watching(world: &mut World, uid: Uid) -> Vec<Entity> {
    let mut query = world.query::<(Entity, &ChallengeSlots)>();
    let groups: Vec<Entity> = query
        .iter(world)
        .filter(|(_, slots)| {
            slots
                .challenges
                .values()
                .any(|challenge| challenge.viewers.contains(&uid))
        })
        .map(|(group, _)| group)
        .collect();

    by_group_id(world, groups)
}

/// Each group's challenges run in this order, so it can't be the query's.
fn by_group_id(world: &World, mut groups: Vec<Entity>) -> Vec<Entity> {
    groups.sort_unstable_by_key(|group| {
        let held = world.get::<Group>(*group);
        (held.map(|held| (held.scene_id, held.key.group)), *group)
    });

    groups
}

/// The slot goes first, so a trigger on the event cannot see it.
pub(crate) fn finish(
    world: &mut World,
    group: Entity,
    index: ChallengeIndex,
    result: ChallengeResult,
    reason: FinishReason,
    stat: FinishStat,
) -> Result<(), ChallengeError> {
    let challenge = world
        .get_mut::<ChallengeSlots>(group)
        .and_then(|mut slots| slots.challenges.remove(&index))
        .ok_or(ChallengeError::NotRunning(index))?;
    let Some(start_ms) = challenge.start_ms else {
        return Ok(());
    };

    let now = scene_ms(world, group);
    let success = result == ChallengeResult::Success;
    let mut notify = finish_notify(index, result, start_ms, now);
    if success && reason != FinishReason::Script && challenge.record_type != 0 {
        record::record_finish(world, group, &challenge, now, &mut notify);
    }

    let left_s = left_time_s(world, group, &challenge, now);

    notify_finish(world, group, index, &challenge, &mut notify);

    if stat != FinishStat::Stop {
        raise_finish_event(world, group, &challenge, result, left_s);
    }

    debug!(
        "challenge {} of group {group} finished: {result:?}",
        index.0
    );
    if stat != FinishStat::Stop
        && let Some((scene_id, group_id)) = keys(world, group)
    {
        let finished = ChallengeFinished {
            scene_id,
            group_id,
            index,
            challenge_id: challenge.id,
            trans_no: challenge.trans_no.clone(),
            result,
            time_cost_s: notify.time_cost,
            left_time_s: left_s,
            uids: challenge.viewers.iter().copied().collect(),
        };
        emit(world, finished);
        let by = MarkedBy::Finish { success, reason };
        mark::raise(world, group, &challenge, by);
    }

    settle_family(world, group, index, &challenge, success);

    Ok(())
}

/// The finish notify, before a record or the strengthen advice is added.
fn finish_notify(
    index: ChallengeIndex,
    result: ChallengeResult,
    start_ms: u64,
    now: u64,
) -> DungeonChallengeFinishNotify {
    DungeonChallengeFinishNotify {
        challenge_index: index.0,
        is_success: result == ChallengeResult::Success,
        finish_type: match result {
            ChallengeResult::Success => ChallengeFinishType::SUCC,
            ChallengeResult::Fail => ChallengeFinishType::FAIL,
            ChallengeResult::Pause => ChallengeFinishType::PAUSE,
        },
        time_cost: u32::try_from(now.saturating_sub(start_ms).div_ceil(1000)).unwrap_or(u32::MAX),
        ..DungeonChallengeFinishNotify::default()
    }
}

/// Adds the strengthen advice to a fail, takes the team abilities and tells the viewers.
fn notify_finish(
    world: &mut World,
    group: Entity,
    index: ChallengeIndex,
    challenge: &Challenge,
    notify: &mut DungeonChallengeFinishNotify,
) {
    let scene = world
        .get::<Group>(group)
        .map_or(group, |held| held.key.scene);
    if !notify.is_success {
        let owner = world.resource::<WorldOwner>().uid;
        notify.strengthen_point_data_map = strengthen_advice(world, scene, owner);
    }

    let viewers = group_viewers(world, group);
    team_ability::change(world, group, challenge, &viewers, Change::Take);
    if !viewers.is_empty() {
        let settle = ChallengeSettle { scene, group, index, success: notify.is_success };
        send_finish(world, &settle, &viewers, notify);
    }
}

/// Settles the children of a father, tells a father of its child and stops an idle timer.
fn settle_family(
    world: &mut World,
    group: Entity,
    index: ChallengeIndex,
    challenge: &Challenge,
    success: bool,
) {
    if challenge.is_child() {
        father::on_child_settle(world, group, challenge, success);
    }

    if challenge.is_father() {
        for child in &challenge.children {
            settle_unsettled_child(world, group, index, *child);
        }
    }

    if all_indices(world, group).is_empty() {
        stop_timer(world, group);
    }
}

/// Sends the finish notify to the viewers.
///
/// Each viewer gets its own copy when the hook fills a detail, otherwise all share one.
fn send_finish(
    world: &mut World,
    settle: &ChallengeSettle,
    viewers: &[Uid],
    notify: &DungeonChallengeFinishNotify,
) {
    let hook = world
        .get_resource::<ChallengeSettleHook>()
        .and_then(|hook| hook.0);
    let mut details = Vec::new();
    if let Some(fill) = hook {
        for uid in viewers {
            details.push((*uid, fill(world, settle, *uid)));
        }
    }

    if details.iter().all(|(_, detail)| detail.is_none()) {
        send(world, Recipient::Players(viewers.to_vec()), notify.clone());
        return;
    }

    for (uid, detail) in details {
        let own = DungeonChallengeFinishNotify { detail, ..notify.clone() };
        send(world, Recipient::Player(uid), own);
    }
}

/// Drops a child still running at its father's end, or finishes it as a success if flagged.
fn settle_unsettled_child(
    world: &mut World,
    group: Entity,
    father: ChallengeIndex,
    child: ChallengeIndex,
) {
    let Some(flagged) = slots(world, group)
        .and_then(|slots| slots.get(child))
        .filter(|held| held.is_child() && held.father_index == father.0)
        .map(|held| held.success_when_not_settled)
    else {
        return;
    };

    if flagged {
        let (result, reason) = (ChallengeResult::Success, FinishReason::None);
        let _ = finish(world, group, child, result, reason, FinishStat::Stop);
        return;
    }

    let dropped = world
        .get_mut::<ChallengeSlots>(group)
        .and_then(|mut slots| slots.challenges.remove(&child));
    if let Some(dropped) = dropped {
        let viewers = group_viewers(world, group);
        team_ability::change(world, group, &dropped, &viewers, Change::Take);
    }
}

/// Raises the finish event now, so a trigger can stop the father first.
fn raise_finish_event(
    world: &mut World,
    group: Entity,
    challenge: &Challenge,
    result: ChallengeResult,
    left_s: u32,
) {
    let kind = match result {
        ChallengeResult::Success => EventType::ChallengeSuccess,
        ChallengeResult::Fail => EventType::ChallengeFail,
        ChallengeResult::Pause => EventType::ChallengePause,
    };
    let evt = ScriptEvent {
        source_name: challenge.index.0.to_string(),
        param1: challenge.id.0.into(),
        param2: left_s.into(),
        param_str1: challenge.trans_no.clone(),
        source_eid: owner_avatar(world),
        ..ScriptEvent::default()
    };
    raise_now(world, GroupEvent::new(kind, GroupTarget::Group(group), evt));
}

/// Notifies, then viewers, then the conditions' begin checks.
fn on_challenge_begin(world: &mut World, group: Entity, index: ChallengeIndex) {
    let Some(group_id) = group_id(world, group) else {
        return;
    };

    let Some(challenge) = slots(world, group)
        .and_then(|slots| slots.get(index))
        .cloned()
    else {
        return;
    };

    // A player whose exit is queued sees it with the group's next member instead.
    let shown: Vec<Uid> = group_viewers(world, group)
        .into_iter()
        .filter(|uid| challenge.shown_to(*uid) && sees_member(world, group, *uid))
        .collect();
    if !shown.is_empty() {
        let begin = begin_notify(&challenge, group_id);
        send(world, Recipient::Players(shown.clone()), begin);
        for notify in initial_data(world, group, &challenge) {
            send(world, Recipient::Players(shown.clone()), notify);
        }
    }

    if let Some(mut slots) = world.get_mut::<ChallengeSlots>(group)
        && let Some(held) = slots.challenges.get_mut(&index)
    {
        held.viewers = shown.iter().copied().collect();
    }

    if let Some((scene_id, group_id)) = keys(world, group) {
        let started = ChallengeStarted {
            scene_id,
            group_id,
            index,
            challenge_id: challenge.id,
            trans_no: challenge.trans_no.clone(),
            uids: shown.clone(),
        };
        emit(world, started);
    }

    team_ability::change(world, group, &challenge, &shown, Change::Grant);
    for_conds(world, group, &[index], |cond, _| cond.on_begin());
}

/// The begin notify of a challenge.
fn begin_notify(challenge: &Challenge, group_id: GroupId) -> DungeonChallengeBeginNotify {
    DungeonChallengeBeginNotify {
        challenge_id: challenge.id.0,
        challenge_index: challenge.index.0,
        group_id: group_id.0,
        uid_list: challenge.uid_set.iter().map(|uid| uid.0).collect(),
        param_list: challenge.display.clone(),
        father_index: challenge.father_index,
        ..DungeonChallengeBeginNotify::default()
    }
}

/// Each condition's opening data notify.
///
/// An inherited time sends the father's deadline.
fn initial_data(world: &World, group: Entity, challenge: &Challenge) -> Vec<ChallengeDataNotify> {
    let father = father_window(world, group, challenge);
    challenge
        .conds
        .iter()
        .filter(|cond| cond.param_index != 0)
        .filter_map(|cond| {
            let value = if cond.inherits_time() {
                father.map(|window| window.deadline_s())
            } else {
                cond.notify_value()
            }?;
            Some(ChallengeDataNotify {
                challenge_index: challenge.index.0,
                param_index: cond.param_index,
                value,
                ..ChallengeDataNotify::default()
            })
        })
        .collect()
}

/// The leaving player's banners of this group go.
fn notify_guest_exit(world: &mut World, group: Entity, uid: Uid) {
    let shown: Vec<Challenge> = slots(world, group)
        .map(|slots| {
            slots
                .challenges
                .values()
                .filter(|challenge| challenge.start_ms.is_some())
                .filter(|challenge| challenge.viewers.contains(&uid))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    for challenge in shown {
        team_ability::change(world, group, &challenge, &[uid], Change::Take);
        let index = challenge.index;
        let notify = DungeonChallengeFinishNotify {
            challenge_index: index.0,
            is_success: false,
            ..DungeonChallengeFinishNotify::default()
        };

        send(world, Recipient::Player(uid), notify);
        if let Some(mut slots) = world.get_mut::<ChallengeSlots>(group)
            && let Some(held) = slots.challenges.get_mut(&index)
        {
            held.viewers.remove(&uid);
        }
    }
}

/// Whether `uid` is the last viewer related to the challenge.
fn is_last_related_viewer(world: &World, group: Entity, challenge: &Challenge, uid: Uid) -> bool {
    if !challenge.uid_set.contains(&uid) {
        return false;
    }
    let Some(viewers) = world.get::<GroupViewers>(group) else {
        return true;
    };

    !viewers
        .uids()
        .any(|viewer| viewer != uid && challenge.uid_set.contains(&viewer))
}

/// Runs `indices`' unfinished conditions, applying each result.
fn for_conds(
    world: &mut World,
    group: Entity,
    indices: &[ChallengeIndex],
    mut step: impl FnMut(&mut Cond, u64) -> Vec<Effect>,
) {
    for index in indices {
        let Some((trans_no, count)) = slots(world, group)
            .and_then(|slots| slots.get(*index))
            .filter(|challenge| challenge.start_ms.is_some())
            .map(|challenge| (challenge.trans_no.clone(), challenge.conds.len()))
        else {
            continue;
        };

        for position in 0..count {
            let now = scene_ms(world, group);
            let run = (*index, trans_no.as_str());
            let Some(effects) = with_cond(world, group, run, position, |cond| step(cond, now))
            else {
                break;
            };

            apply(world, group, run, position, effects);
        }
    }
}

/// Runs `step` on an unfinished condition.
///
/// `None` once the run (index and `trans_no`) is gone.
fn with_cond(
    world: &mut World,
    group: Entity,
    (index, trans_no): (ChallengeIndex, &str),
    position: usize,
    step: impl FnOnce(&mut Cond) -> Vec<Effect>,
) -> Option<Vec<Effect>> {
    let mut slots = world.get_mut::<ChallengeSlots>(group)?;
    let challenge = slots
        .challenges
        .get_mut(&index)
        .filter(|challenge| challenge.trans_no == trans_no)?;
    let cond = challenge.conds.get_mut(position)?;
    if cond.is_finished() {
        return Some(Vec::new());
    }

    Some(step(cond))
}

/// Stops once the run is gone, so a challenge begun at its index gets none of its effects.
fn apply(
    world: &mut World,
    group: Entity,
    (index, trans_no): (ChallengeIndex, &str),
    position: usize,
    effects: Vec<Effect>,
) {
    for effect in effects {
        let Some(challenge) = slots(world, group)
            .and_then(|slots| slots.get(index))
            .filter(|challenge| challenge.trans_no == trans_no)
            .cloned()
        else {
            return;
        };

        match effect {
            Effect::Notify(value) => {
                let param_index = challenge.conds[position].param_index;
                notify_data(world, group, &challenge, param_index, value);
            }
            Effect::Relax { seconds, kind } => relax(world, group, index, seconds, kind),
            Effect::Met => {
                if challenge.conds.iter().all(Cond::is_meet) {
                    let (result, reason) = (ChallengeResult::Success, FinishReason::None);
                    let _ = finish(world, group, index, result, reason, FinishStat::Succ);
                }
            }
            Effect::Broken { timeout } => {
                let stat = if timeout {
                    FinishStat::Timeout
                } else {
                    FinishStat::Fail
                };
                let (result, reason) = (ChallengeResult::Fail, FinishReason::None);
                let _ = finish(world, group, index, result, reason, stat);
            }
            Effect::Marked => mark::raise(world, group, &challenge, MarkedBy::Trigger),
        }
    }
}

/// Relaxes every unfinished condition of the challenge.
fn relax(world: &mut World, group: Entity, index: ChallengeIndex, seconds: u32, kind: RelaxKind) {
    for_conds(world, group, &[index], |cond, now| {
        cond.relax(seconds, kind, true, now)
    });
}

/// Builds one data notify, nothing for `param_index` 0.
fn notify_data(
    world: &mut World,
    group: Entity,
    challenge: &Challenge,
    param_index: u32,
    value: u32,
) {
    if param_index == 0 {
        return;
    }

    let shown: Vec<Uid> = group_viewers(world, group)
        .into_iter()
        .filter(|uid| challenge.shown_to(*uid))
        .collect();
    if shown.is_empty() {
        return;
    }

    let notify = ChallengeDataNotify {
        challenge_index: challenge.index.0,
        param_index,
        value,
        ..ChallengeDataNotify::default()
    };

    send(world, Recipient::Players(shown), notify);
}

/// The first condition keeping a time limit.
fn left_time_s(world: &World, group: Entity, challenge: &Challenge, now: u64) -> u32 {
    let father = father_window(world, group, challenge);
    challenge
        .conds
        .iter()
        .find_map(|cond| {
            let mut cond = cond.clone();
            cond.inherit(father);

            cond.left_time_s(now)
        })
        .unwrap_or(0)
}

fn father_challenge<'a>(
    world: &'a World,
    group: Entity,
    child: &Challenge,
) -> Option<&'a Challenge> {
    slots(world, group)?.get(ChallengeIndex(child.father_index))
}

fn father_window(world: &World, group: Entity, child: &Challenge) -> Option<cond::Window> {
    father_challenge(world, group, child)?
        .conds
        .iter()
        .find_map(Cond::window)
}

/// Runs the timer, children first, then fathers and plain challenges.
fn on_timer(world: &mut World, fired: Fired) {
    let group = fired.owner;
    let Some(slots) = slots(world, group) else {
        return;
    };

    let started = || {
        slots
            .challenges
            .values()
            .filter(|challenge| challenge.start_ms.is_some())
    };

    let mut indices: Vec<ChallengeIndex> = started()
        .filter(|challenge| challenge.is_child())
        .map(|challenge| challenge.index)
        .collect();
    indices.extend(
        started()
            .filter(|challenge| !challenge.is_child())
            .map(|challenge| challenge.index),
    );
    for index in indices {
        let father = world
            .get::<ChallengeSlots>(group)
            .and_then(|slots| slots.get(index))
            .and_then(|challenge| father_window(world, group, challenge));
        for_conds(world, group, &[index], |cond, now| {
            cond.inherit(father);
            cond.on_timer(now)
        });
    }
}

fn start_timer(world: &mut World, group: Entity) -> Result<(), ChallengeError> {
    if slots(world, group).is_some_and(|slots| slots.timer.is_some()) {
        return Ok(());
    }

    let scene = world
        .get::<Group>(group)
        .ok_or(GroupError::NotAGroup(group))?
        .key
        .scene;
    let spec = TimerSpec {
        clock: Clock::Game(scene),
        delay: TIMER_INTERVAL,
        repeat: Repeat::Every(TIMER_INTERVAL),
        owner: group,
        callback: on_timer,
        payload: 0,
    };

    match schedule(world, spec) {
        Ok(timer) => {
            if let Some(mut slots) = world.get_mut::<ChallengeSlots>(group) {
                slots.timer = Some(timer);
            }
        }
        Err(error) => warn!("challenge timer of group {group} not scheduled: {error}"),
    }

    Ok(())
}

fn stop_timer(world: &mut World, group: Entity) {
    let timer = world
        .get_mut::<ChallengeSlots>(group)
        .and_then(|mut slots| slots.timer.take());
    if let Some(timer) = timer {
        cancel(world, timer);
    }
}

/// A challenge from its excel row, not yet started and without conditions.
fn new_challenge(
    world: &World,
    index: ChallengeIndex,
    id: ChallengeId,
    father_index: u32,
) -> Result<Challenge, ChallengeError> {
    let data = world.resource::<GameData>().0.clone();
    let row = challenge_row(&data, id).ok_or(ChallengeError::UnknownId(id))?;
    let kind =
        ChallengeType::from_name(&row.challenge_type).ok_or(ChallengeError::UnknownId(id))?;
    let record_type = u32::from(row.record_type == "CHALLENGE_RECORD_TYPE_IN_TIME");

    Ok(Challenge {
        index,
        id,
        kind,
        father_index,
        conds: Vec::new(),
        params: Vec::new(),
        display: Vec::new(),
        start_ms: None,
        uid_set: BTreeSet::new(),
        viewers: BTreeSet::new(),
        trans_no: String::new(),
        succ_points: 0,
        fail_points: 0,
        fail_on_wipe: false,
        children: BTreeSet::new(),
        event_mark: 0,
        record_type,
        settle_on_related_exit: row.is_settle_when_all_related_player_exit_sight_as_child,
        hide_unrelated: row.is_hide_unrelated_player_as_father,
        success_when_not_settled: row.is_success_when_not_settled,
        team_ability_groups: row.team_ability_group_list.clone().into(),
    })
}

fn challenge_row(data: &ResourcePack, id: ChallengeId) -> Option<&DungeonChallengeRow> {
    data.dungeon().challenges.get(id.0)
}

/// Builds the conditions at the scene's current time.
fn build_conds(
    world: &World,
    group: Entity,
    challenge: &mut Challenge,
    params: Vec<u32>,
) -> Result<(), ChallengeError> {
    let own = group_id(world, group).ok_or(GroupError::NotAGroup(group))?;
    let built = compose(challenge.kind, &params, own.0).map_err(|error| match error {
        ComposeError::Unsupported => ChallengeError::Unsupported(challenge.kind),
        ComposeError::MissingParams => ChallengeError::MissingParams(challenge.index),
    })?;

    let now_ms = scene_ms(world, group);
    let mut conds = Vec::with_capacity(built.conds.len());
    for spec in &built.conds {
        let cx = InitCx {
            now_ms,
            is_child: challenge.is_child(),
            guarded_hp: guarded_hp(world, group, spec),
        };
        conds.push(Cond::new(spec, cx).ok_or(ChallengeError::BadParams(challenge.index))?);
    }

    challenge.conds = conds;
    challenge.params = built.params;
    challenge.display = built.display;

    Ok(())
}

/// Finds `GuardHp`'s gadget, by group id in the challenge's scene.
fn guarded_hp(world: &World, group: Entity, spec: &CondSpec) -> Option<f32> {
    if spec.kind != CondKind::GuardHp {
        return None;
    }

    let scene = world.get::<Group>(group)?.key.scene;
    let key = GroupKey { scene, group: GroupId(*spec.params.first()?) };
    let guarded = world.resource::<GroupIndex>().get(key)?;
    let config = ConfigId(*spec.params.get(1)?);
    let gadget = crate::api::member(world, guarded, MemberKind::Gadget, config)?;
    let props = world.get::<FightProps>(gadget)?;
    let max = props.max_hp();

    Some(if max.abs() > f32::EPSILON {
        100.0 * props.cur_hp() / max
    } else {
        0.0
    })
}

fn insert(world: &mut World, group: Entity, challenge: Challenge) {
    let mut entity = world.entity_mut(group);
    if !entity.contains::<ChallengeSlots>() {
        entity.insert(ChallengeSlots::default());
    }

    if let Some(mut slots) = entity.get_mut::<ChallengeSlots>() {
        slots.challenges.insert(challenge.index, challenge);
    }
}

fn running(world: &World, group: Entity, index: ChallengeIndex) -> Result<(), ChallengeError> {
    if is_running(world, group, index) {
        Ok(())
    } else {
        Err(ChallengeError::NotRunning(index))
    }
}

fn slots(world: &World, group: Entity) -> Option<&ChallengeSlots> {
    world.get::<ChallengeSlots>(group)
}

fn all_indices(world: &World, group: Entity) -> Vec<ChallengeIndex> {
    slots(world, group).map_or_else(Vec::new, |slots| slots.challenges.keys().copied().collect())
}

fn group_id(world: &World, group: Entity) -> Option<GroupId> {
    world.get::<Group>(group).map(|held| held.key.group)
}

/// None on a retired scene: its id finds the fresh instance, which its events are not about.
fn keys(world: &World, group: Entity) -> Option<(SceneId, GroupId)> {
    let held = world.get::<Group>(group)?;
    (!is_retired(world, held.key.scene)).then_some((held.scene_id, held.key.group))
}

fn group_viewers(world: &World, group: Entity) -> Vec<Uid> {
    world
        .get::<GroupViewers>(group)
        .map(|viewers| viewers.uids().collect())
        .unwrap_or_default()
}

fn sees_member(world: &World, group: Entity, uid: Uid) -> bool {
    world
        .get::<GroupViewers>(group)
        .and_then(|viewers| viewers.0.get(&uid))
        .is_some_and(|seen| *seen != 0)
}

fn scene_ms(world: &World, group: Entity) -> u64 {
    world
        .get::<Group>(group)
        .and_then(|held| world.get::<PausableClock>(held.key.scene))
        .map_or(0, PausableClock::now_ms)
}

/// The group owner's current avatar, the `source_entity_id` on the finish events.
fn owner_avatar(world: &World) -> Option<EntityId> {
    let owner = world.resource::<WorldOwner>().uid;
    let player = world.resource::<PlayerIndex>().get(owner)?;
    let current = world.get::<ActiveTeam>(player)?.current;

    world.get::<InScene>(current).map(|placed| placed.id)
}

/// Checks the owner: every begin and father call fails without one.
fn owner_present(world: &World) -> Result<(), ChallengeError> {
    let owner = world.resource::<WorldOwner>().uid;
    match world.resource::<PlayerIndex>().get(owner) {
        Some(_) => Ok(()),
        None => Err(ChallengeError::NoOwner),
    }
}

/// The owner's next transaction number: uid, wall second and a counter.
fn next_trans_no(world: &mut World) -> Result<String, ChallengeError> {
    owner_present(world)?;
    let owner = world.resource::<WorldOwner>().uid;
    let now_s = world.resource::<WallClock>().now().0 / 1000;
    let mut count = world.get_resource_or_init::<TransNoCount>();
    count.0 += 1;

    Ok(format!("{}-{now_s}-{}", owner.0, count.0))
}

#[derive(Resource, Default)]
struct TransNoCount(u64);

#[cfg(test)]
mod tests {
    use open_shen_ecs::persist::WorldRole;
    use open_shen_proto::game::{
        ChallengeRecordNotify, DungeonInterruptChallengeReq, DungeonInterruptChallengeRsp,
        EffigyChallengeDungeonResultInfo,
    };
    use open_shen_types::{Guid, Retcode, Vec3};
    use open_shen_world_ability::{AbilityGroups, GroupTarget};
    use open_shen_world_combat::{
        DamageHooks, Life, ReactionReport, ReactionType, record_reaction,
    };
    use open_shen_world_scene::entity::despawn_entities;
    use open_shen_world_scene::scene::SceneRoot;

    use super::father::{ChildPoints, attach_child, create_father, modify_father, start_father};
    use super::mark::{ChallengeMarked, EventMark};
    use super::*;
    use crate::challenge::cond::CondState;
    use crate::challenge::record::ChallengeRecords;
    use crate::event::raise;
    use crate::event::trigger::TriggerTable;
    use crate::load::{UnloadReason, unload_group};
    use crate::spawn::MISS;
    use crate::suite::{ChestRecords, add_extra_suite};
    use crate::testing::{
        DUNGEON, Harness, OWNER, Setup, TEAM_GROUP, TEAM_GROUP_ABILITY, TestOwner,
    };

    const GUEST: Uid = Uid(2);
    const SPOT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    const GROUP: &str = r#"
monsters = {
    { config_id = 1, monster_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1 },
    { config_id = 2, monster_id = 1, pos = { x = 151, y = 0, z = 150 }, level = 1 },
}
gadgets = { { config_id = 3, gadget_id = 1, pos = { x = 152, y = 0, z = 150 }, level = 1 } }
triggers = {
    { config_id = 11, name = "won", event = EventType.EVENT_CHALLENGE_SUCCESS, source = "", action = "action_won", trigger_count = 0 },
    { config_id = 12, name = "lost", event = EventType.EVENT_CHALLENGE_FAIL, source = "", action = "action_lost", trigger_count = 0 },
    { config_id = 13, name = "paused", event = EventType.EVENT_CHALLENGE_PAUSE, source = "", action = "action_paused", trigger_count = 0 },
    { config_id = 14, name = "tagged", event = EventType.EVENT_TIMER_EVENT, source = "", action = "action_tagged", trigger_count = 0, tag = "5" },
}
init_config = { suite = 1 }
suites = {
    { monsters = { 1, 2 }, gadgets = { 3 }, triggers = { "won", "lost", "paused", "tagged" }, rand_weight = 100 },
    { gadgets = { 3 }, rand_weight = 100 },
}
function action_won(context, evt) Record(context, "won " .. evt.source_name .. " " .. evt.param1 .. " " .. evt.param2) return 0 end
function action_lost(context, evt) Record(context, "lost " .. evt.source_name .. " " .. evt.param1) return 0 end
function action_paused(context, evt) Record(context, "paused " .. evt.source_name) return 0 end
function action_tagged(context, evt) return 0 end
"#;

    struct World7 {
        harness: Harness,
        scene: Entity,
        group: Entity,
        avatar: Entity,
    }

    fn world() -> World7 {
        world_of(GROUP)
    }

    fn world_of(script: &str) -> World7 {
        let setup = Setup { groups: &[(7, SPOT, script)], ..Setup::default() };
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, SPOT);
        let avatar = harness.avatar(OWNER, scene, SPOT);
        harness.tick();
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        harness.log();

        World7 { harness, scene, group, avatar }
    }

    impl World7 {
        fn begin(&mut self, index: u32, id: u32, params: &[u32]) -> Result<(), ChallengeError> {
            let (index, id) = (ChallengeIndex(index), ChallengeId(id));
            let begun = begin(
                &mut self.harness.world,
                self.group,
                index,
                id,
                params.to_vec(),
            );
            self.harness.settle();

            begun
        }

        fn kill(&mut self, config: u32) {
            let monster = self.harness.member(self.group, MemberKind::Monster, config);
            self.harness.kill(monster.unwrap());
        }

        fn hurt(&mut self, target: Entity, attacker: Entity, amount: f32) {
            let damaged = CreatureDamaged {
                target,
                attacker: Some(attacker),
                attacker_uid: None,
                amount,
                element: open_shen_types::ElementType::None,
                critical: false,
                ability: None,
            };
            emit(&mut self.harness.world, damaged);
            self.harness.settle();
        }

        fn absorb(&mut self, defender: Entity, attacker: Entity, amount: f32) {
            let absorbed = ShieldAbsorbed { defender, attacker, amount };
            emit(&mut self.harness.world, absorbed);
            self.harness.settle();
        }

        fn react(&mut self, target: Entity, trigger: Entity, reaction: ReactionType) {
            self.report_reaction(target, trigger, reaction);
            self.harness.settle();
        }

        /// World-combat's report, left queued until the next settle.
        fn report_reaction(&mut self, target: Entity, trigger: Entity, reaction: ReactionType) {
            let trigger = self.harness.world.get::<InScene>(trigger).unwrap().id;
            let report = ReactionReport { target, trigger, reaction };
            record_reaction(&mut self.harness.world, report);
        }

        fn die(&mut self, entity: Entity) {
            if let Some(mut life) = self.harness.world.get_mut::<Life>(entity) {
                life.state = LifeState::Dead;
            }

            let died = LifeStateChanged {
                entity,
                from: LifeState::Alive,
                to: LifeState::Dead,
                killer: None,
            };

            emit(&mut self.harness.world, died);
            self.harness.settle();
        }

        fn ability_state(&mut self, entity: Entity, state: AbilityState, change: StateChange) {
            let changed = AbilityStateChanged { entity, state, change };
            emit(&mut self.harness.world, changed);
            self.harness.settle();
        }

        fn hp_ratio(&mut self, entity: Entity, ratio: f32) {
            let changed = HpRatioChanged {
                entity,
                ratio,
                old_hp: 100.0,
                cur_hp: ratio * 100.0,
                max_hp: 100.0,
                ban_hp_percentage_drop: false,
            };
            emit(&mut self.harness.world, changed);
            self.harness.settle();
        }

        fn bench(&mut self, uid: Uid) -> Entity {
            let player = self.harness.player(uid);
            let guid = Guid::new(uid, 2);

            spawn_object(&mut self.harness.world, player, guid).unwrap()
        }

        fn running(&self, index: u32) -> bool {
            is_running(&self.harness.world, self.group, ChallengeIndex(index))
        }

        fn finishes(&mut self) -> Vec<(Recipient, DungeonChallengeFinishNotify)> {
            self.harness.sent::<DungeonChallengeFinishNotify>()
        }

        fn data_by_challenge(&mut self) -> Vec<(u32, u32)> {
            self.harness
                .sent::<ChallengeDataNotify>()
                .into_iter()
                .map(|(_, notify)| (notify.challenge_index, notify.value))
                .collect()
        }

        fn data(&mut self) -> Vec<(u32, u32)> {
            self.harness
                .sent::<ChallengeDataNotify>()
                .into_iter()
                .map(|(_, notify)| (notify.param_index, notify.value))
                .collect()
        }
    }

    #[test]
    fn a_timed_kill_challenge_succeeds_on_its_last_kill() {
        let mut world = world();
        world.begin(1, 1, &[60, 7, 2, 0]).unwrap();
        let begun = world.harness.sent::<DungeonChallengeBeginNotify>();
        assert_eq!(begun.len(), 1);
        assert_eq!(begun[0].0, Recipient::Players(vec![OWNER]));
        assert_eq!(begun[0].1.param_list, [2, 60]);
        assert_eq!(begun[0].1.group_id, 7);
        let deadline = begun_deadline(&world);
        assert_eq!(world.data(), [(2, deadline), (1, 0)]);

        world.kill(1);
        assert_eq!(world.data(), [(1, 1)]);
        assert!(world.running(1));
        world.kill(2);
        assert_eq!(world.data(), [(1, 2)]);
        let finished = world.finishes();
        assert_eq!(finished.len(), 1);
        assert!(finished[0].1.is_success);
        assert_eq!(finished[0].1.finish_type, ChallengeFinishType::SUCC);
        assert_eq!(world.harness.log(), ["7 won 1 1 60"]);
        assert!(!world.running(1));
    }

    #[test]
    fn a_run_names_its_trans_no_on_its_start_and_finish_events() {
        let mut world = world();
        world.begin(1, 1, &[60, 7, 2, 0]).unwrap();
        let slots = world
            .harness
            .world
            .get::<ChallengeSlots>(world.group)
            .unwrap();
        let trans_no = slots.get(ChallengeIndex(1)).unwrap().trans_no.clone();

        world.kill(1);
        world.kill(2);

        assert!(!trans_no.is_empty());
        let started = world.harness.events::<ChallengeStarted>();
        assert_eq!(started[0].trans_no, trans_no);
        let finished = world.harness.events::<ChallengeFinished>();
        assert_eq!(finished[0].trans_no, trans_no);
    }

    fn begun_deadline(world: &World7) -> u32 {
        let now = scene_ms(&world.harness.world, world.group);
        u32::try_from((now + 60_000) / 1000).unwrap()
    }

    #[test]
    fn a_challenge_fails_once_when_its_time_runs_out() {
        let mut world = world();
        world.begin(1, 1, &[3, 7, 2, 0]).unwrap();
        world.harness.advance(Duration::from_secs(5));

        let finished = world.finishes();
        assert_eq!(finished.len(), 1);
        assert!(!finished[0].1.is_success);
        assert_eq!(world.harness.log(), ["7 lost 1 1"]);

        world.kill(1);
        world.kill(2);
        assert!(world.finishes().is_empty());
        assert!(world.harness.log().is_empty());
    }

    #[test]
    fn starting_an_index_already_in_the_group_is_refused() {
        let mut world = world();
        world.begin(1, 2, &[7, 2, 0, 0]).unwrap();
        let again = world.begin(1, 2, &[7, 2, 0, 0]);
        assert!(matches!(again, Err(ChallengeError::AlreadyExists(_))));
    }

    #[test]
    fn unknown_ids_and_unsupported_types_are_refused() {
        let mut world = world();
        let unknown = world.begin(1, 99, &[1, 2, 3, 4]);
        assert!(matches!(unknown, Err(ChallengeError::UnknownId(_))));
        let trial = world.begin(1, 7, &[1, 2, 3, 4]);
        assert!(matches!(trial, Err(ChallengeError::Unsupported(_))));
        let father = world.begin(1, 4, &[1, 2, 3, 4]);
        assert!(matches!(father, Err(ChallengeError::Unsupported(_))));
    }

    #[test]
    fn a_better_time_updates_the_record() {
        let mut world = world();
        let run = |world: &mut World7, seconds: u64| {
            world.begin(1, 1, &[60, 7, 2, 0]).unwrap();
            world.harness.advance(Duration::from_secs(seconds));
            world.kill(1);
            world.kill(2);
            let finished = world.finishes().pop().unwrap().1;
            crate::suite::set_suite(&mut world.harness.world, world.group, 1, ChestRecords::Keep)
                .unwrap();
            world.harness.settle();

            finished
        };

        let first = run(&mut world, 5);
        assert!(first.is_new_record);
        assert_eq!(first.challenge_record_type, 1);
        let second = run(&mut world, 2);
        assert!(second.is_new_record);
        let third = run(&mut world, 4);
        assert!(!third.is_new_record);
        let records = world
            .harness
            .world
            .get::<ChallengeRecords>(world.group)
            .unwrap();
        let best = records.0[&ChallengeIndex(1)].best_value;
        assert_eq!(best, second.current_value);
        assert!(best < first.current_value);
    }

    #[test]
    fn a_script_stop_raises_its_event_but_sets_no_record() {
        let mut world = world();
        world.begin(1, 1, &[60, 7, 2, 0]).unwrap();

        stop(
            &mut world.harness.world,
            world.group,
            ChallengeIndex(1),
            true,
        )
        .unwrap();
        world.harness.settle();

        let finished = world.finishes().pop().unwrap().1;
        assert!(finished.is_success);
        assert!(!finished.is_new_record);
        assert_eq!(world.harness.log(), ["7 won 1 1 60"]);

        let again = stop(
            &mut world.harness.world,
            world.group,
            ChallengeIndex(1),
            true,
        );
        assert!(again.is_err());
    }

    #[test]
    fn pause_finishes_with_a_pause_banner_and_event() {
        let mut world = world();
        world.begin(1, 2, &[7, 2, 0, 0]).unwrap();
        pause(&mut world.harness.world, world.group, ChallengeIndex(1)).unwrap();
        world.harness.settle();
        let finished = world.finishes().pop().unwrap().1;
        assert_eq!(finished.finish_type, ChallengeFinishType::PAUSE);
        assert_eq!(world.harness.log(), ["7 paused 1"]);
        assert!(!world.running(1));
    }

    #[test]
    fn a_trigger_count_challenge_counts_its_tagged_trigger() {
        let mut world = world();
        world.begin(3, 3, &[0, 5, 2]).unwrap();
        let fire = |world: &mut World7| {
            let evt = ScriptEvent::default();
            world.harness.raise(world.group, EventType::TimerEvent, evt);
        };

        fire(&mut world);
        assert!(world.running(3));
        fire(&mut world);
        assert!(!world.running(3));
        assert_eq!(world.harness.log(), ["7 won 3 3 0"]);
    }

    #[test]
    fn an_avoid_trigger_challenge_meeting_its_goal_waits_for_its_script_to_win() {
        let mut world = world();
        world.begin(2, 25, &[0, 9, 1, 0, 5, 1]).unwrap();
        let evt = ScriptEvent::default();
        world.harness.raise(world.group, EventType::TimerEvent, evt);

        let states: Vec<CondState> = slots(&world.harness.world, world.group)
            .and_then(|slots| slots.get(ChallengeIndex(2)))
            .map(|challenge| challenge.conds.iter().map(|cond| cond.state).collect())
            .unwrap();
        assert_eq!(states, [CondState::None, CondState::MeetFinished]);
        assert!(world.running(2));
        assert!(world.finishes().is_empty());

        stop(
            &mut world.harness.world,
            world.group,
            ChallengeIndex(2),
            true,
        )
        .unwrap();
        world.harness.settle();
        assert!(world.finishes().pop().unwrap().1.is_success);
    }

    #[test]
    fn an_avoid_trigger_challenge_fails_when_its_avoid_trigger_reaches_its_limit() {
        let mut world = world();
        world.begin(2, 25, &[0, 5, 2, 0, 9, 1]).unwrap();
        let fire = |world: &mut World7| {
            let evt = ScriptEvent::default();
            world.harness.raise(world.group, EventType::TimerEvent, evt);
        };

        fire(&mut world);
        assert!(world.running(2));

        fire(&mut world);
        assert!(!world.running(2));
        assert!(!world.finishes().pop().unwrap().1.is_success);
    }

    #[test]
    fn lua_progress_completes_a_lua_count_challenge() {
        let mut world = world();
        world.begin(5, 5, &[3]).unwrap();
        let index = ChallengeIndex(5);
        add_progress(&mut world.harness.world, world.group, index, 2).unwrap();
        assert!(world.running(5));
        add_progress(&mut world.harness.world, world.group, index, 1).unwrap();
        world.harness.settle();
        assert_eq!(world.harness.log(), ["7 won 5 5 0"]);
        assert!(add_progress(&mut world.harness.world, world.group, index, 1).is_err());
    }

    #[test]
    fn add_duration_moves_the_deadline_and_set_duration_replaces_it() {
        let mut world = world();
        world.begin(1, 1, &[60, 7, 2, 0]).unwrap();

        let deadline = begun_deadline(&world);
        world.data();
        let index = ChallengeIndex(1);

        add_duration(&mut world.harness.world, world.group, index, 10, true).unwrap();
        assert_eq!(world.data(), [(2, deadline + 10)]);
        set_duration(&mut world.harness.world, world.group, index, 5).unwrap();
        assert_eq!(world.data(), [(2, deadline - 55)]);

        world.harness.advance(Duration::from_secs(6));
        assert_eq!(world.harness.log(), ["7 lost 1 1"]);
    }

    #[test]
    fn the_last_viewer_leaving_fails_the_challenge() {
        let mut world = world();
        world.begin(1, 2, &[7, 2, 0, 0]).unwrap();
        world
            .harness
            .walk(world.avatar, Vec3::new(1900.0, 0.0, 1900.0));
        let finished = world.finishes();
        assert_eq!(finished.len(), 1);
        assert_eq!(finished[0].0, Recipient::Players(vec![OWNER]));
        assert_eq!(world.harness.log(), ["7 lost 1 2"]);
        assert!(!world.running(1));
    }

    fn with_guest(world: &mut World7) -> Entity {
        let registry = world.harness.registry().clone();
        registry
            .restore_player(
                &mut world.harness.world,
                GUEST,
                &SaveEnvelope::default(),
                WorldRole::Guest,
            )
            .unwrap();
        world.harness.enter(GUEST, world.scene, SPOT);
        let avatar = world.harness.avatar(GUEST, world.scene, SPOT);
        world.harness.tick();

        avatar
    }

    /// A race down to its last orb, whose starter is out of sight already.
    const RACE: &str = r#"
gadgets = {
    { config_id = 3, gadget_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1 },
    { config_id = 4, gadget_id = 1, pos = { x = 151, y = 0, z = 150 }, level = 1 },
}
triggers = {
    { config_id = 11, name = "won", event = EventType.EVENT_CHALLENGE_SUCCESS, source = "", action = "action_won", trigger_count = 0 },
    { config_id = 12, name = "lost", event = EventType.EVENT_CHALLENGE_FAIL, source = "", action = "action_lost", trigger_count = 0 },
    { config_id = 13, name = "orb", event = EventType.EVENT_ANY_GADGET_DIE, source = "", action = "", trigger_count = 0, tag = "5" },
}
init_config = { suite = 1 }
suites = {
    { gadgets = { 3 }, triggers = { "won", "lost", "orb" }, rand_weight = 100 },
    { gadgets = { 4 }, rand_weight = 100 },
}
function action_won(context, evt) Record(context, "won") return 0 end
function action_lost(context, evt) Record(context, "lost") return 0 end
"#;

    impl World7 {
        /// A death as world-gadget runs it: the orb leaves with its event still queued.
        fn orb_dies(&mut self) {
            let orb = self.harness.member(self.group, MemberKind::Gadget, 3);
            let target = crate::event::GroupTarget::Group(self.group);
            let died = GroupEvent::new(EventType::AnyGadgetDie, target, ScriptEvent::default());
            raise(&mut self.harness.world, died);
            despawn_entities(&mut self.harness.world, &[orb.unwrap()], MISS);
        }

        fn viewers(&self) -> Vec<Uid> {
            group_viewers(&self.harness.world, self.group)
        }
    }

    #[test]
    fn a_race_is_won_for_all_its_viewers_by_the_last_orb_they_see() {
        let mut world = world_of(RACE);
        with_guest(&mut world);
        world.begin(3, 3, &[0, 5, 1]).unwrap();
        world.finishes();

        world.orb_dies();
        world.harness.settle();

        assert_eq!(world.harness.log(), ["7 won"]);
        let finished = world.finishes();
        assert_eq!(finished.len(), 1);
        assert_eq!(finished[0].0, Recipient::Players(vec![OWNER, GUEST]));
        assert!(finished[0].1.is_success);
        assert!(world.viewers().is_empty());
    }

    #[test]
    fn a_race_short_of_its_goal_is_lost_with_the_last_orb_in_sight() {
        let mut world = world_of(RACE);
        with_guest(&mut world);
        world.begin(3, 3, &[0, 5, 2]).unwrap();

        world.orb_dies();
        world.harness.settle();

        assert_eq!(world.harness.log(), ["7 lost"]);
        assert!(!world.running(3));
        assert!(world.viewers().is_empty());
    }

    #[test]
    fn an_orb_that_appears_as_the_last_one_dies_keeps_the_race_until_its_viewer_leaves() {
        let mut world = world_of(RACE);
        world.begin(3, 3, &[0, 5, 2]).unwrap();
        world.harness.sent::<DungeonChallengeBeginNotify>();

        world.orb_dies();
        add_extra_suite(&mut world.harness.world, world.group, 2).unwrap();
        world.harness.settle();

        assert!(world.running(3));
        assert_eq!(world.viewers(), [OWNER]);
        let begun = world.harness.sent::<DungeonChallengeBeginNotify>();
        assert!(begun.is_empty(), "the race never left sight");

        world.harness.log();
        world
            .harness
            .walk(world.avatar, Vec3::new(1900.0, 0.0, 1900.0));
        assert_eq!(world.harness.log(), ["7 lost"]);
    }

    /// What the action of the orb's death does, with the exit of its viewer already queued.
    fn begin_next_race_as_the_orb_dies(world: &mut World7) {
        world.begin(3, 3, &[0, 5, 2]).unwrap();
        world.harness.sent::<DungeonChallengeBeginNotify>();
        world.orb_dies();
        let (index, id) = (ChallengeIndex(4), ChallengeId(3));
        let next = vec![0, 5, 2];
        begin(&mut world.harness.world, world.group, index, id, next).unwrap();
    }

    fn begun(world: &mut World7) -> Vec<u32> {
        let begun = world.harness.sent::<DungeonChallengeBeginNotify>();
        let index = |(_, notify): (_, DungeonChallengeBeginNotify)| notify.challenge_index;

        begun.into_iter().map(index).collect()
    }

    #[test]
    fn a_challenge_begun_by_the_last_death_runs_on_and_shows_with_the_next_member() {
        let mut world = world_of(RACE);
        begin_next_race_as_the_orb_dies(&mut world);
        world.harness.settle();

        assert_eq!(world.harness.log(), ["7 lost"]);
        assert_eq!((world.running(3), world.running(4)), (false, true));
        assert_eq!(world.finishes().len(), 1);
        assert!(world.viewers().is_empty());
        assert!(begun(&mut world).is_empty(), "nobody sees the group yet");

        add_extra_suite(&mut world.harness.world, world.group, 2).unwrap();
        world.harness.settle();
        assert_eq!(begun(&mut world), [4]);
    }

    #[test]
    fn a_challenge_begun_by_the_last_death_shows_at_once_with_a_member_of_the_same_action() {
        let mut world = world_of(RACE);
        begin_next_race_as_the_orb_dies(&mut world);
        add_extra_suite(&mut world.harness.world, world.group, 2).unwrap();
        world.harness.settle();

        assert_eq!((world.running(3), world.running(4)), (true, true));
        assert_eq!(begun(&mut world), [4]);
    }

    #[test]
    fn a_spared_challenge_leaves_the_client_of_who_lost_sight_of_the_group_again() {
        let mut world = world_of(RACE);
        begin_next_race_as_the_orb_dies(&mut world);
        add_extra_suite(&mut world.harness.world, world.group, 2).unwrap();
        let next = world.harness.member(world.group, MemberKind::Gadget, 4);
        despawn_entities(&mut world.harness.world, &[next.unwrap()], MISS);
        world.harness.settle();

        assert_eq!((world.running(3), world.running(4)), (false, true));
        let finished = world.finishes();
        let left: Vec<u32> = finished.iter().map(|(_, it)| it.challenge_index).collect();
        assert_eq!(left, [3, 4]);
    }

    #[test]
    fn a_race_whose_exit_a_queue_clear_dropped_is_still_lost() {
        let mut world = world_of(RACE);
        world.begin(3, 3, &[0, 5, 1]).unwrap();

        world.orb_dies();
        world.harness.world.resource_mut::<SignalQueue>().clear();
        world.harness.settle();

        assert_eq!(world.harness.log(), ["7 lost"]);
        assert!(!world.running(3));
        assert!(world.viewers().is_empty());
    }

    #[test]
    fn a_group_that_unloads_in_sight_takes_its_race_down() {
        let mut world = world_of(RACE);
        world.begin(3, 3, &[0, 5, 1]).unwrap();
        world.finishes();

        unload_group(
            &mut world.harness.world,
            world.group,
            UnloadReason::Replaced,
        );
        world.harness.settle();

        let finished = world.finishes();
        assert_eq!(finished.len(), 1);
        assert_eq!(finished[0].0, Recipient::Players(vec![OWNER]));
        assert!(!finished[0].1.is_success);
    }

    #[test]
    fn a_guest_leaving_view_keeps_the_challenge_and_gets_a_finish_notify() {
        let mut world = world();
        let guest = with_guest(&mut world);

        world.begin(1, 2, &[7, 2, 0, 0]).unwrap();
        world.finishes();
        world.harness.walk(guest, Vec3::new(1900.0, 0.0, 1900.0));

        let finished = world.finishes();
        assert_eq!(finished.len(), 1);
        assert_eq!(finished[0].0, Recipient::Player(GUEST));
        assert!(!finished[0].1.is_success);
        assert!(world.running(1));
        assert!(world.harness.log().is_empty());

        let slots = world.harness.world.get::<ChallengeSlots>(world.group);
        let viewers = &slots.unwrap().get(ChallengeIndex(1)).unwrap().viewers;
        assert!(!viewers.contains(&GUEST));
    }

    #[test]
    fn the_groups_seen_by_a_player_are_those_of_challenges_it_views() {
        let mut world = world();
        assert!(groups_seen_by(&mut world.harness.world, world.scene, OWNER).is_empty());

        world.begin(1, 2, &[7, 2, 0, 0]).unwrap();

        let seen = groups_seen_by(&mut world.harness.world, world.scene, OWNER);
        assert_eq!(seen, [(GroupId(7), world.group)]);
        assert!(groups_seen_by(&mut world.harness.world, world.scene, GUEST).is_empty());
    }

    /// Fills the guest's copy alone, as a dungeon whose activity only the guest has open.
    fn guest_detail(_: &mut World, settle: &ChallengeSettle, uid: Uid) -> Option<FinishDetail> {
        let result = EffigyChallengeDungeonResultInfo {
            challenge_id: settle.index.0,
            is_success: settle.success,
            ..EffigyChallengeDungeonResultInfo::default()
        };
        (uid == GUEST).then_some(FinishDetail::EffigyChallengeDungeonResultInfo(result))
    }

    fn no_detail(_: &mut World, _: &ChallengeSettle, _: Uid) -> Option<FinishDetail> {
        None
    }

    fn finish_with_guest(hook: ChallengeSettleFill) -> Vec<(Recipient, bool)> {
        let mut world = world();
        let settle_hook = ChallengeSettleHook(Some(hook));
        world.harness.world.insert_resource(settle_hook);
        with_guest(&mut world);
        world.begin(1, 2, &[7, 2, 0, 0]).unwrap();
        world.kill(1);
        world.kill(2);

        let finished = world.finishes().into_iter();
        let filled = |(to, notify): (Recipient, DungeonChallengeFinishNotify)| {
            let detail = notify.detail.is_some_and(|detail| match detail {
                FinishDetail::EffigyChallengeDungeonResultInfo(result) => {
                    result.is_success && result.challenge_id == 1
                }
                _ => false,
            });
            (to, detail)
        };

        finished.map(filled).collect()
    }

    #[test]
    fn a_settle_hook_fills_each_viewers_own_finish_notify() {
        let mut sent = finish_with_guest(guest_detail);
        sent.sort_by_key(|(to, _)| format!("{to:?}"));
        let expected = [
            (Recipient::Player(OWNER), false),
            (Recipient::Player(GUEST), true),
        ];
        assert_eq!(sent, expected);
    }

    #[test]
    fn a_settle_hook_filling_no_viewer_keeps_one_notify_to_all() {
        let sent = finish_with_guest(no_detail);

        let [(Recipient::Players(mut uids), false)] = <[_; 1]>::try_from(sent).unwrap() else {
            panic!("one notify without a detail");
        };

        uids.sort();
        assert_eq!(uids, [OWNER, GUEST]);
    }

    /// One bar naming the scene and the player it was asked for.
    fn scene_advice(world: &World, scene: Entity, uid: Uid) -> BTreeMap<u32, StrengthenPointData> {
        let point = StrengthenPointData {
            base_point: world.get::<SceneRoot>(scene).map_or(0, |root| root.id.0),
            cur_point: uid.0,
            ..StrengthenPointData::default()
        };
        [(4, point)].into()
    }

    #[test]
    fn only_a_failed_challenge_carries_the_owners_strengthen_advice() {
        let mut world = world();
        let hook = StrengthenAdviceHook(Some(scene_advice));
        world.harness.world.insert_resource(hook);

        world.begin(1, 1, &[3, 7, 2, 0]).unwrap();
        world.harness.advance(Duration::from_secs(5));
        world.begin(2, 1, &[60, 7, 2, 0]).unwrap();
        world.kill(1);
        world.kill(2);

        let scene_id = world
            .harness
            .world
            .get::<SceneRoot>(world.scene)
            .unwrap()
            .id;
        let advice: Vec<Vec<_>> = world
            .finishes()
            .into_iter()
            .map(|(_, notify)| {
                let map = notify.strengthen_point_data_map.into_iter();
                map.map(|(kind, point)| (kind, point.base_point, point.cur_point))
                    .collect()
            })
            .collect();
        assert_eq!(advice, [vec![(4, scene_id.0, OWNER.0)], vec![]]);
    }

    fn effigy_dungeon(world: &mut World7) {
        let effigy = SceneDungeonType(Arc::from("DUNGEON_EFFIGY"));
        world.harness.world.entity_mut(world.scene).insert(effigy);
        world.begin(1, 2, &[7, 2, 0, 0]).unwrap();
        world.finishes();
    }

    #[test]
    fn an_effigy_dungeon_keeps_its_challenge_when_the_last_viewer_looks_away() {
        let mut world = world();
        effigy_dungeon(&mut world);

        world
            .harness
            .walk(world.avatar, Vec3::new(1900.0, 0.0, 1900.0));

        assert!(world.running(1));
        let finished = world.finishes();
        assert_eq!(finished.len(), 1);
        assert_eq!(finished[0].0, Recipient::Player(OWNER));
        assert!(world.harness.log().is_empty());
    }

    #[test]
    fn an_effigy_dungeon_fails_its_challenge_when_the_last_viewer_leaves_the_scene() {
        use open_shen_world_scene::enter::{TransferDest, TransferReason, begin_transfer};

        let mut world = world();
        effigy_dungeon(&mut world);
        let owner = world.harness.player(OWNER);
        let away = TransferDest::Born { scene_id: DUNGEON };
        begin_transfer(
            &mut world.harness.world,
            owner,
            away,
            TransferReason::DungeonEnter,
        )
        .unwrap();

        world
            .harness
            .walk(world.avatar, Vec3::new(1900.0, 0.0, 1900.0));

        assert!(!world.running(1));
        assert_eq!(world.harness.log(), ["7 lost 1 2"]);
    }

    #[test]
    fn a_suite_change_fails_the_running_challenges_while_events_are_muted() {
        let mut world = world();
        world.begin(1, 2, &[7, 2, 0, 0]).unwrap();
        let chest = ChestRecords::Keep;
        crate::suite::set_suite(&mut world.harness.world, world.group, 2, chest).unwrap();
        world.harness.settle();
        assert!(!world.running(1));
        assert!(!world.finishes()[0].1.is_success);
        assert!(!world.harness.log().iter().any(|line| line.contains("lost")));
    }

    #[test]
    fn a_challenge_only_counts_deaths_of_its_own_group() {
        let mut world = world();
        world.begin(1, 2, &[8, 1, 0, 0]).unwrap();
        world.data();
        world.kill(1);
        assert!(world.running(1));
        assert!(world.data().is_empty());
    }

    #[test]
    fn an_avatar_hitting_a_group_monster_counts_toward_its_damage_challenge() {
        let mut world = world();
        world.begin(8, 8, &[100]).unwrap();
        let begun = world.harness.sent::<DungeonChallengeBeginNotify>();
        assert_eq!(begun[0].1.param_list, [100]);
        assert_eq!(world.data(), [(1, 0)]);
        let monster = world.harness.member(world.group, MemberKind::Monster, 1);
        let monster = monster.unwrap();

        world.hurt(monster, world.avatar, 60.5);
        assert_eq!(world.data(), [(1, 60)]);
        world.hurt(monster, world.avatar, 40.0);
        assert_eq!(world.data(), [(1, 100)]);
        assert_eq!(world.harness.log(), ["7 won 8 8 0"]);
    }

    #[test]
    fn a_group_monster_hit_an_avatar_shield_absorbs_counts_toward_its_shield_challenge() {
        let mut world = world();
        world.begin(21, 21, &[100]).unwrap();
        let begun = world.harness.sent::<DungeonChallengeBeginNotify>();
        assert_eq!(begun[0].1.param_list, [100]);
        assert_eq!(world.data(), [(1, 0)]);
        let monster = world.harness.member(world.group, MemberKind::Monster, 1);
        let monster = monster.unwrap();

        world.absorb(world.avatar, monster, 60.5);
        assert_eq!(world.data(), [(1, 60)]);
        world.absorb(monster, world.avatar, 50.0);
        assert!(world.data().is_empty());
        world.absorb(monster, monster, 50.0);
        assert!(world.data().is_empty());
        world.absorb(world.avatar, monster, 40.0);
        assert_eq!(world.data(), [(1, 100)]);
        assert_eq!(world.harness.log(), ["7 won 21 21 0"]);
    }

    #[test]
    fn absorbs_are_counted_for_a_group_s_monsters_only_while_its_shield_challenge_runs() {
        let mut world = world();
        let counts = world.harness.world.resource::<DamageHooks>().counts_absorbs;
        let counts = counts.expect("set at world init");
        let monster = world.harness.member(world.group, MemberKind::Monster, 1);
        let monster = monster.unwrap();

        world.begin(17, 17, &[8, 2]).unwrap();
        let other_kind = counts(&world.harness.world, monster);
        world.begin(21, 21, &[100]).unwrap();
        let running = counts(&world.harness.world, monster);
        let outsider = counts(&world.harness.world, world.avatar);
        world.absorb(world.avatar, monster, 100.0);
        let won = counts(&world.harness.world, monster);

        assert!(!other_kind);
        assert!(running);
        assert!(!outsider);
        assert!(!won);
    }

    #[test]
    fn an_avatar_reaction_on_a_group_monster_counts_toward_its_reaction_challenge() {
        let mut world = world();
        world.begin(17, 17, &[8, 2]).unwrap();
        let begun = world.harness.sent::<DungeonChallengeBeginNotify>();
        assert_eq!(begun[0].1.param_list, [2]);
        assert_eq!(world.data(), [(1, 0)]);
        let monster = world.harness.member(world.group, MemberKind::Monster, 1);
        let monster = monster.unwrap();

        world.react(monster, world.avatar, ReactionType::FREEZE);
        assert_eq!(world.data(), [(1, 1)]);
        world.react(monster, world.avatar, ReactionType::MELT);
        assert!(world.data().is_empty());
        world.react(monster, world.avatar, ReactionType::FREEZE);
        assert_eq!(world.data(), [(1, 2)]);
        assert_eq!(world.harness.log(), ["7 won 17 17 0"]);
    }

    #[test]
    fn reaction_challenges_ignore_monster_triggers_and_other_groups_but_swirl_takes_any() {
        let setup = Setup {
            groups: &[(7, SPOT, GROUP), (8, SPOT, GROUP)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, SPOT);
        let avatar = harness.avatar(OWNER, scene, SPOT);
        harness.tick();
        let (own, other) = (
            harness.group(scene, 7).unwrap(),
            harness.group(scene, 8).unwrap(),
        );
        for (index, params) in [(17, vec![8, 5]), (20, vec![1, 0, 0, 0, 5])] {
            let (index, id) = (ChallengeIndex(index), ChallengeId(index));
            begin(&mut harness.world, own, index, id, params).unwrap();
        }

        harness.settle();
        harness.sent::<ChallengeDataNotify>();
        let mut world = World7 { harness, scene, group: own, avatar };
        let mine = world.harness.member(own, MemberKind::Monster, 1).unwrap();
        let theirs = world.harness.member(other, MemberKind::Monster, 1).unwrap();

        world.react(mine, theirs, ReactionType::FREEZE);
        world.react(theirs, avatar, ReactionType::FREEZE);
        world.react(theirs, avatar, ReactionType::SWIRL_FIRE);
        assert!(world.data_by_challenge().is_empty());

        world.react(mine, theirs, ReactionType::SWIRL_FIRE);
        assert_eq!(world.data_by_challenge(), [(20, 1)]);
        world.react(mine, avatar, ReactionType::FREEZE);
        assert_eq!(world.data_by_challenge(), [(17, 1)]);
    }

    #[test]
    fn a_crystal_challenge_counts_an_avatar_s_crystallize_but_not_a_monster_s() {
        let mut world = world();
        world.begin(19, 19, &[1, 0, 0, 0, 2]).unwrap();
        world.data();
        let monster = world.harness.member(world.group, MemberKind::Monster, 1);
        let monster = monster.unwrap();
        let other = world.harness.member(world.group, MemberKind::Monster, 2);
        let other = other.unwrap();

        world.react(monster, other, ReactionType::CRYSTALLIZE_FIRE);
        assert!(world.data().is_empty());
        world.react(monster, world.avatar, ReactionType::CRYSTALLIZE_FIRE);
        assert_eq!(world.data(), [(1, 1)]);
    }

    #[test]
    fn an_avatar_s_gadget_counts_its_reaction_even_once_the_gadget_is_gone() {
        let mut world = world();
        world.begin(17, 17, &[8, 2]).unwrap();
        world.data();
        let monster = world.harness.member(world.group, MemberKind::Monster, 1);
        let monster = monster.unwrap();
        let gadget = world.harness.member(world.group, MemberKind::Gadget, 3);
        let gadget = gadget.unwrap();
        let owner = TestOwner(world.avatar);
        world.harness.world.entity_mut(gadget).insert(owner);

        world.report_reaction(monster, gadget, ReactionType::FREEZE);
        open_shen_world_scene::entity::despawn_entities(&mut world.harness.world, &[gadget], MISS);
        world.harness.settle();

        assert_eq!(world.data(), [(1, 1)]);
    }

    #[test]
    fn freezes_spread_past_the_window_do_not_win_the_freeze_challenge() {
        let mut world = world();
        world.begin(18, 18, &[2, 2]).unwrap();
        let begun = world.harness.sent::<DungeonChallengeBeginNotify>();
        assert!(begun[0].1.param_list.is_empty());
        assert!(world.data().is_empty());
        let monster = world.harness.member(world.group, MemberKind::Monster, 1);
        let monster = monster.unwrap();

        world.react(monster, world.avatar, ReactionType::FREEZE);
        world.harness.advance(Duration::from_secs(3));
        world.react(monster, world.avatar, ReactionType::FREEZE);
        assert!(world.running(18));
        world.harness.advance(Duration::from_secs(1));
        world.react(monster, world.avatar, ReactionType::FREEZE);
        assert!(!world.running(18));
        assert!(world.data().is_empty());
        assert_eq!(world.harness.log(), ["7 won 18 18 0"]);
    }

    #[test]
    fn a_damage_challenge_ignores_monster_hits_avatar_hurts_and_other_groups() {
        let setup = Setup {
            groups: &[(7, SPOT, GROUP), (8, SPOT, GROUP)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, SPOT);
        let avatar = harness.avatar(OWNER, scene, SPOT);
        harness.tick();
        let (own, other) = (
            harness.group(scene, 7).unwrap(),
            harness.group(scene, 8).unwrap(),
        );
        let index = ChallengeIndex(8);
        begin(&mut harness.world, own, index, ChallengeId(8), vec![10]).unwrap();
        harness.settle();
        harness.sent::<ChallengeDataNotify>();
        let mut world = World7 { harness, scene, group: own, avatar };
        let mine = world.harness.member(own, MemberKind::Monster, 1).unwrap();
        let theirs = world.harness.member(other, MemberKind::Monster, 1).unwrap();

        world.hurt(mine, theirs, 50.0);
        world.hurt(avatar, mine, 50.0);
        world.hurt(theirs, avatar, 50.0);
        assert!(world.data().is_empty());
        assert!(world.running(8));
    }

    #[test]
    fn a_survive_challenge_fails_only_once_the_whole_team_is_dead() {
        let mut world = world();
        let bench = world.bench(OWNER);
        world.harness.team(OWNER, &[world.avatar, bench]);
        world.begin(1, 9, &[60, 5]).unwrap();

        world.die(world.avatar);
        assert!(world.running(1));
        world.die(bench);
        assert!(!world.running(1));
        assert_eq!(world.harness.log(), ["7 lost 1 9"]);
    }

    #[test]
    fn a_survive_challenge_counts_an_avatar_neither_alive_nor_dead_as_dead() {
        let mut world = world();
        let bench = world.bench(OWNER);
        world.harness.team(OWNER, &[world.avatar, bench]);
        world.harness.world.get_mut::<Life>(bench).unwrap().state = LifeState::Revive;
        world.begin(1, 9, &[60, 5]).unwrap();

        world.die(world.avatar);
        assert!(!world.running(1));
        assert_eq!(world.harness.log(), ["7 lost 1 9"]);
    }

    #[test]
    fn each_death_counts_toward_die_less_and_one_past_its_limit_fails() {
        let mut world = world();
        let bench = world.bench(OWNER);
        world.harness.team(OWNER, &[world.avatar, bench]);
        world.begin(1, 10, &[60, 1]).unwrap();
        world.data();

        world.die(world.avatar);
        assert_eq!(world.data(), [(2, 1)]);
        assert!(world.running(1));
        world.die(bench);
        assert_eq!(world.data(), [(2, 2)]);
        assert_eq!(world.harness.log(), ["7 lost 1 10"]);
    }

    #[test]
    fn only_an_avatar_turning_frozen_counts_toward_frozen_less() {
        let mut world = world();
        world.harness.team(OWNER, &[world.avatar]);
        world.begin(1, 11, &[7, 2, 2]).unwrap();
        world.data();
        let monster = world.harness.member(world.group, MemberKind::Monster, 1);
        let (monster, avatar) = (monster.unwrap(), world.avatar);

        world.ability_state(monster, AbilityState::ElementFrozen, StateChange::Added);
        world.ability_state(avatar, AbilityState::ElementFrozen, StateChange::Removed);
        world.ability_state(avatar, AbilityState::Invincible, StateChange::Added);
        assert!(world.data().is_empty());
        world.ability_state(avatar, AbilityState::ElementFrozen, StateChange::Added);
        assert_eq!(world.data(), [(2, 1)]);
        assert!(world.running(1));
        world.ability_state(avatar, AbilityState::ElementFrozen, StateChange::Added);
        assert_eq!(world.data(), [(2, 2)]);
        assert_eq!(world.harness.log(), ["7 lost 1 11"]);
    }

    #[test]
    fn a_player_away_from_the_group_neither_dies_nor_freezes_into_its_challenges() {
        let mut world = world();
        let (guest, avatar) = (with_guest(&mut world), world.avatar);
        world.harness.team(GUEST, &[guest]);
        world.harness.team(OWNER, &[avatar]);
        world.harness.walk(guest, Vec3::new(1900.0, 0.0, 1900.0));
        world.begin(1, 10, &[60, 5]).unwrap();
        world.begin(2, 11, &[7, 2, 5]).unwrap();
        world.data();

        world.ability_state(guest, AbilityState::ElementFrozen, StateChange::Added);
        world.die(guest);
        assert!(world.data().is_empty());
        world.ability_state(avatar, AbilityState::ElementFrozen, StateChange::Added);
        world.die(avatar);
        assert_eq!(world.data(), [(2, 1), (2, 1)]);
    }

    #[test]
    fn a_guest_near_the_group_dies_and_freezes_into_its_challenges() {
        let mut world = world();
        let guest = with_guest(&mut world);
        world.harness.team(GUEST, &[guest]);
        world.begin(1, 10, &[60, 5]).unwrap();
        world.begin(2, 11, &[7, 2, 5]).unwrap();
        world.data();

        world.ability_state(guest, AbilityState::ElementFrozen, StateChange::Added);
        world.die(guest);
        assert_eq!(world.data(), [(2, 1), (2, 1)]);
    }

    #[test]
    fn a_wipe_fails_a_fail_on_wipe_father_before_its_survive_child() {
        let mut world = world();
        let bench = world.bench(OWNER);
        world.harness.team(OWNER, &[world.avatar, bench]);
        let (father, child) = (ChallengeIndex(100), ChallengeIndex(101));
        let points = ChildPoints { success: 10, fail: 5 };
        let ecs = &mut world.harness.world;
        create_father(ecs, world.group, father, ChallengeId(4), 30, points, true).unwrap();
        start_father(ecs, world.group, father).unwrap();
        attach_child(
            ecs,
            world.group,
            father,
            child,
            ChallengeId(13),
            vec![30],
            vec![],
            points,
        )
        .unwrap();
        world.harness.settle();

        world.die(world.avatar);
        assert!(world.running(100) && world.running(101));
        world.die(bench);
        assert_eq!(world.harness.log(), ["7 lost 100 4"]);
        assert!(!world.running(101));
    }

    #[test]
    fn a_guarded_gadget_falling_below_its_limit_fails_the_challenge() {
        let mut world = world();
        let gadget = world.harness.member(world.group, MemberKind::Gadget, 3);
        let gadget = gadget.unwrap();
        world.harness.give_hp(gadget, 1000.0);
        world.begin(1, 12, &[60, 7, 3, 50]).unwrap();
        world.data();

        world.hp_ratio(gadget, 0.6);
        assert_eq!(world.data(), [(1, 60)]);
        assert!(world.running(1));
        world.hp_ratio(gadget, 0.4);
        assert_eq!(world.data(), [(1, 40)]);
        assert_eq!(world.harness.log(), ["7 lost 1 12"]);
    }

    #[test]
    fn a_guarded_gadget_dying_fails_the_challenge() {
        let mut world = world();
        let gadget = world.harness.member(world.group, MemberKind::Gadget, 3);
        let gadget = gadget.unwrap();
        world.harness.give_hp(gadget, 1000.0);
        world.begin(1, 12, &[60, 7, 3, 50]).unwrap();

        let revived = LifeStateChanged {
            entity: gadget,
            from: LifeState::Dead,
            to: LifeState::Alive,
            killer: None,
        };

        emit(&mut world.harness.world, revived);
        world.harness.settle();
        assert!(world.running(1));
        world.die(gadget);
        assert!(!world.running(1));
        assert_eq!(world.harness.log(), ["7 lost 1 12"]);
    }

    #[test]
    fn records_round_trip_with_their_group() {
        let mut world = world();

        world.begin(1, 1, &[60, 7, 2, 0]).unwrap();
        world.kill(1);
        world.kill(2);

        let saved = world
            .harness
            .world
            .get::<ChallengeRecords>(world.group)
            .cloned();
        assert!(saved.is_some());

        unload_group(
            &mut world.harness.world,
            world.group,
            UnloadReason::OutOfRange,
        );
        world.harness.settle();

        let group = world.harness.load(world.scene, 7);
        let loaded = world.harness.world.get::<ChallengeRecords>(group).cloned();
        assert_eq!(loaded, saved);
    }

    #[test]
    fn children_start_with_their_father() {
        let mut world = world();
        let (father, child) = (ChallengeIndex(100), ChallengeIndex(101));
        let points = ChildPoints { success: 1, fail: 1 };

        let ecs = &mut world.harness.world;
        create_father(ecs, world.group, father, ChallengeId(4), 60, points, false).unwrap();
        attach_child(
            ecs,
            world.group,
            father,
            child,
            ChallengeId(2),
            vec![7, 2],
            vec![],
            points,
        )
        .unwrap();

        assert!(!is_running(ecs, world.group, child));
        start_father(ecs, world.group, father).unwrap();
        world.harness.settle();
        assert!(world.running(100) && world.running(101));

        let begun: Vec<(u32, u32)> = world
            .harness
            .sent::<DungeonChallengeBeginNotify>()
            .into_iter()
            .map(|(_, notify)| (notify.challenge_index, notify.father_index))
            .collect();
        assert_eq!(begun, [(100, 100), (101, 100)]);
    }

    #[test]
    fn enough_child_successes_complete_the_father() {
        let mut world = world();
        let (father, child) = (ChallengeIndex(100), ChallengeIndex(101));
        let points = ChildPoints { success: 1, fail: 1 };

        let ecs = &mut world.harness.world;
        create_father(ecs, world.group, father, ChallengeId(4), 60, points, false).unwrap();
        start_father(ecs, world.group, father).unwrap();
        attach_child(
            ecs,
            world.group,
            father,
            child,
            ChallengeId(2),
            vec![7, 1],
            vec![],
            points,
        )
        .unwrap();

        world.harness.settle();
        world.kill(1);

        assert_eq!(world.harness.log(), ["7 won 101 2 0", "7 won 100 4 60"]);
        assert!(!world.running(100));
    }

    #[test]
    fn cur_succ_completes_a_father_and_drops_its_children() {
        let mut world = world();
        let (father, child) = (ChallengeIndex(100), ChallengeIndex(101));
        let points = ChildPoints { success: 2, fail: 1 };

        let ecs = &mut world.harness.world;
        create_father(ecs, world.group, father, ChallengeId(4), 60, points, false).unwrap();
        attach_child(
            ecs,
            world.group,
            father,
            child,
            ChallengeId(2),
            vec![7, 2],
            vec![],
            points,
        )
        .unwrap();

        start_father(ecs, world.group, father).unwrap();
        modify_father(ecs, world.group, father, FatherProperty::CurSucc, 100).unwrap();
        world.harness.settle();

        assert_eq!(world.harness.log(), ["7 won 100 4 60"]);
        assert!(!world.running(101));
    }

    #[test]
    fn a_flagged_child_still_running_when_its_father_ends_settles_as_success() {
        let mut world = world();
        let father = ChallengeIndex(100);
        let points = ChildPoints { success: 2, fail: 1 };
        let ecs = &mut world.harness.world;
        create_father(ecs, world.group, father, ChallengeId(4), 60, points, false).unwrap();
        for (index, id) in [(101, 14), (102, 2)] {
            let (index, id) = (ChallengeIndex(index), ChallengeId(id));
            let params = vec![7, 2];
            attach_child(ecs, world.group, father, index, id, params, vec![], points).unwrap();
        }

        start_father(ecs, world.group, father).unwrap();
        modify_father(ecs, world.group, father, FatherProperty::CurSucc, 100).unwrap();
        world.harness.settle();

        assert_eq!(world.harness.log(), ["7 won 100 4 60"]);
        let finished: Vec<(u32, bool)> = world
            .finishes()
            .into_iter()
            .map(|(_, notify)| (notify.challenge_index, notify.is_success))
            .collect();
        assert_eq!(finished, [(100, true), (101, true)]);
        let settled: Vec<(u32, ChallengeResult)> = world
            .harness
            .events::<ChallengeFinished>()
            .into_iter()
            .map(|finished| (finished.index.0, finished.result))
            .collect();
        assert_eq!(settled, [(100, ChallengeResult::Success)]);
        assert!(!world.running(101) && !world.running(102));
    }

    const DODGE: &str = r#"
gadgets = { { config_id = 3, gadget_id = 1, pos = { x = 152, y = 0, z = 150 }, level = 1 } }
triggers = {
    { config_id = 11, name = "won", event = EventType.EVENT_CHALLENGE_SUCCESS, source = "", action = "action_won", trigger_count = 0 },
    { config_id = 12, name = "lost", event = EventType.EVENT_CHALLENGE_FAIL, source = "", action = "action_lost", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { gadgets = { 3 }, triggers = { "won", "lost" }, rand_weight = 100 } }
function action_won(context, evt) Record(context, "won " .. evt.source_name) return 0 end
function action_lost(context, evt)
    Record(context, "lost " .. evt.source_name)
    if evt.param1 == 13 then StopChallenge(context, 666, 1) end
    return 0
end
"#;

    #[test]
    fn a_child_fail_trigger_stopping_its_father_wins_before_the_fail_points_count() {
        let setup = Setup { groups: &[(9, SPOT, DODGE)], ..Setup::default() };
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, SPOT);
        harness.avatar(OWNER, scene, SPOT);
        harness.tick();
        let group = harness.group(scene, 9).expect("loaded around the anchor");
        let father = ChallengeIndex(666);
        let points = ChildPoints { success: 10, fail: 5 };

        let ecs = &mut harness.world;
        create_father(ecs, group, father, ChallengeId(4), 30, points, true).unwrap();
        start_father(ecs, group, father).unwrap();
        for (index, id, params) in [(668, 14, vec![9, 5]), (667, 13, vec![30])] {
            let (index, id) = (ChallengeIndex(index), ChallengeId(id));
            attach_child(ecs, group, father, index, id, params, vec![], points).unwrap();
        }

        harness.settle();
        harness.log();

        harness.advance(Duration::from_secs(31));

        assert_eq!(harness.log(), ["9 lost 667", "9 won 666"]);
        let finished: Vec<(u32, bool)> = harness
            .sent::<DungeonChallengeFinishNotify>()
            .into_iter()
            .map(|(_, notify)| (notify.challenge_index, notify.is_success))
            .collect();
        assert_eq!(finished, [(667, false), (666, true), (668, true)]);
    }

    const RESTART: &str = r#"
monsters = { { config_id = 1, monster_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1 } }
gadgets = { { config_id = 3, gadget_id = 1, pos = { x = 152, y = 0, z = 150 }, level = 1 } }
triggers = {
    { config_id = 11, name = "won", event = EventType.EVENT_CHALLENGE_SUCCESS, source = "", action = "action_won", trigger_count = 0 },
    { config_id = 12, name = "a_tagged", event = EventType.EVENT_TIMER_EVENT, source = "", action = "action_tagged", trigger_count = 0, tag = "5" },
    { config_id = 13, name = "b_after", event = EventType.EVENT_TIMER_EVENT, source = "", action = "action_after", trigger_count = 0 },
}
init_config = { suite = 1 }
suites = { { monsters = { 1 }, gadgets = { 3 }, triggers = { "won", "a_tagged", "b_after" }, rand_weight = 100 } }
function action_won(context, evt)
    Record(context, "won " .. evt.source_name)
    if evt.param1 == 11 then
        Record(context, "began " .. tostring(BeginChallenge(context, 1, 1, { 60, 7, 2, 0 })))
    end
    return 0
end
function action_tagged(context, evt) Record(context, "tagged") return 0 end
function action_after(context, evt) Record(context, "after") return 0 end
"#;

    fn restart_group() -> (Harness, Entity) {
        let setup = Setup { groups: &[(7, SPOT, RESTART)], ..Setup::default() };
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, SPOT);
        harness.avatar(OWNER, scene, SPOT);
        harness.tick();
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        harness.log();

        (harness, group)
    }

    #[test]
    fn a_finish_inside_a_trigger_loop_waits_for_the_loop_to_end() {
        let (mut harness, group) = restart_group();
        let (index, id) = (ChallengeIndex(3), ChallengeId(3));
        begin(&mut harness.world, group, index, id, vec![0, 5, 1]).unwrap();
        harness.settle();

        harness.raise(group, EventType::TimerEvent, ScriptEvent::default());

        assert_eq!(harness.log(), ["7 tagged", "7 after", "7 won 3"]);
        let table = harness.world.get::<TriggerTable>(group);
        let table = table.unwrap();
        assert_eq!(table.slot("a_tagged").unwrap().count, 1);
    }

    #[test]
    fn a_challenge_restarted_by_its_finish_trigger_misses_the_old_run_s_kill() {
        let (mut harness, group) = restart_group();
        let (index, id) = (ChallengeIndex(1), ChallengeId(11));
        begin(&mut harness.world, group, index, id, vec![7, 1, 5]).unwrap();
        harness.settle();

        let monster = harness.member(group, MemberKind::Monster, 1).unwrap();
        harness.kill(monster);

        let script: Vec<String> = harness
            .log()
            .into_iter()
            .filter(|line| line.contains("won") || line.contains("began"))
            .collect();
        assert_eq!(script, ["7 won 1", "7 began true"]);
        let restarted = slots(&harness.world, group)
            .and_then(|slots| slots.get(index))
            .unwrap();
        assert_eq!(restarted.id, ChallengeId(1));
        assert_eq!(restarted.conds[1].notify_value(), Some(0));
    }

    #[test]
    fn a_father_end_leaves_a_challenge_begun_at_its_settled_child_index() {
        let mut world = world();
        let (father, child) = (ChallengeIndex(100), ChallengeIndex(101));
        let needed = ChildPoints { success: 2, fail: 1 };
        let points = ChildPoints { success: 1, fail: 1 };
        let ecs = &mut world.harness.world;
        create_father(ecs, world.group, father, ChallengeId(4), 60, needed, false).unwrap();
        let (id, params) = (ChallengeId(2), vec![7, 1]);
        attach_child(ecs, world.group, father, child, id, params, vec![], points).unwrap();
        start_father(ecs, world.group, father).unwrap();
        world.harness.settle();
        world.kill(1);
        world.begin(101, 14, &[7, 2]).unwrap();
        world.finishes();

        stop(&mut world.harness.world, world.group, father, false).unwrap();
        world.harness.settle();

        let finished: Vec<u32> = world
            .finishes()
            .into_iter()
            .map(|(_, notify)| notify.challenge_index)
            .collect();
        assert_eq!(finished, [100]);
        assert!(world.running(101));
    }

    #[test]
    fn a_flagged_child_fails_when_its_last_related_player_leaves() {
        let mut world = world();
        let guest = with_guest(&mut world);
        let (father, child) = (ChallengeIndex(100), ChallengeIndex(101));
        let limits = ChildPoints { success: 2, fail: 2 };
        let points = ChildPoints { success: 1, fail: 1 };

        let ecs = &mut world.harness.world;
        create_father(ecs, world.group, father, ChallengeId(4), 60, limits, false).unwrap();
        attach_child(
            ecs,
            world.group,
            father,
            child,
            ChallengeId(6),
            vec![7, 2],
            vec![GUEST],
            points,
        )
        .unwrap();
        start_father(ecs, world.group, father).unwrap();

        world.harness.settle();
        world.harness.walk(guest, Vec3::new(1900.0, 0.0, 1900.0));

        assert_eq!(world.harness.log(), ["7 lost 101 6"]);
        assert!(world.running(100));
        assert!(!world.running(101));
    }

    #[test]
    fn a_child_begun_for_the_owner_leaves_a_viewing_guest_out() {
        let mut world = world();
        with_guest(&mut world);

        let (father, child) = (ChallengeIndex(100), ChallengeIndex(101));
        let points = ChildPoints { success: 1, fail: 1 };

        let ecs = &mut world.harness.world;
        create_father(ecs, world.group, father, ChallengeId(4), 60, points, false).unwrap();
        attach_child(
            ecs,
            world.group,
            father,
            child,
            ChallengeId(6),
            vec![7, 2],
            vec![OWNER],
            points,
        )
        .unwrap();
        start_father(ecs, world.group, father).unwrap();
        world.harness.settle();

        let slots = world.harness.world.get::<ChallengeSlots>(world.group);
        let viewers = &slots.unwrap().get(child).unwrap().viewers;
        assert_eq!(viewers.iter().copied().collect::<Vec<_>>(), [OWNER]);
    }

    #[test]
    fn an_inherited_child_times_out_before_its_father() {
        let mut world = world();
        let (father, child) = (ChallengeIndex(100), ChallengeIndex(101));
        let points = ChildPoints { success: 1, fail: 1 };

        let ecs = &mut world.harness.world;
        create_father(ecs, world.group, father, ChallengeId(4), 60, points, false).unwrap();
        attach_child(
            ecs,
            world.group,
            father,
            child,
            ChallengeId(1),
            vec![0, 7, 2, 0],
            vec![],
            points,
        )
        .unwrap();

        start_father(ecs, world.group, father).unwrap();
        world.harness.settle();
        world.harness.advance(Duration::from_secs(61));

        assert_eq!(world.harness.log(), ["7 lost 101 1", "7 lost 100 4"]);
        let finished: Vec<u32> = world
            .finishes()
            .into_iter()
            .map(|(_, notify)| notify.challenge_index)
            .collect();
        assert_eq!(finished, [101, 100]);
    }

    #[test]
    fn a_guest_walking_into_a_running_challenge_gets_its_banner_each_time() {
        let mut world = world();
        world.begin(1, 2, &[7, 2, 0, 0]).unwrap();
        world.harness.sent::<DungeonChallengeBeginNotify>();
        world.data();
        let guest = with_guest(&mut world);
        let begun = world.harness.sent::<DungeonChallengeBeginNotify>();
        assert_eq!(begun.len(), 1);
        assert_eq!(begun[0].0, Recipient::Player(GUEST));
        assert_eq!(begun[0].1.challenge_index, 1);
        let data = world.harness.sent::<ChallengeDataNotify>();
        assert_eq!(data.len(), 1);
        assert_eq!(data[0].0, Recipient::Player(GUEST));
        let viewers = |world: &World7| {
            let slots = world.harness.world.get::<ChallengeSlots>(world.group);
            slots
                .unwrap()
                .get(ChallengeIndex(1))
                .unwrap()
                .viewers
                .clone()
        };

        assert!(viewers(&world).contains(&GUEST));

        world.harness.walk(guest, Vec3::new(1900.0, 0.0, 1900.0));
        assert!(!viewers(&world).contains(&GUEST));
        world.harness.walk(guest, SPOT);
        let again = world.harness.sent::<DungeonChallengeBeginNotify>();
        assert_eq!(again.len(), 1);
        assert_eq!(again[0].0, Recipient::Player(GUEST));
    }

    #[test]
    fn a_new_record_goes_to_the_owner_alone_and_a_guest_gets_them_all_on_sight() {
        let mut world = world();
        let run = |world: &mut World7, index: u32| {
            world.begin(index, 1, &[60, 7, 2, 0]).unwrap();
            world.kill(1);
            world.kill(2);
            crate::suite::set_suite(&mut world.harness.world, world.group, 1, ChestRecords::Keep)
                .unwrap();
            world.harness.settle();

            world.harness.sent::<ChallengeRecordNotify>()
        };

        let indices = |notify: &ChallengeRecordNotify| -> Vec<u32> {
            notify
                .challenge_record_list
                .iter()
                .map(|record| record.challenge_index)
                .collect()
        };

        let first = run(&mut world, 1);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].0, Recipient::Player(OWNER));
        let second = run(&mut world, 2);
        assert_eq!(second.len(), 1);
        assert_eq!(indices(&second[0].1), [2]);

        with_guest(&mut world);
        let seen = world.harness.sent::<ChallengeRecordNotify>();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0, Recipient::Player(GUEST));
        assert_eq!(indices(&seen[0].1), [1, 2]);
    }

    #[test]
    fn a_view_reset_fails_the_challenges_of_the_last_viewer() {
        let mut world = world();
        world.begin(1, 2, &[7, 2, 0, 0]).unwrap();
        let player = world.harness.player(OWNER);
        open_shen_world_scene::aoi::reset_view(&mut world.harness.world, player);
        world.harness.settle();
        assert_eq!(world.harness.log(), ["7 lost 1 2"]);
        assert!(!world.running(1));
    }

    fn interrupt(
        world: &mut World7,
        uid: Uid,
        req: (u32, u32, u32),
    ) -> DungeonInterruptChallengeRsp {
        let ctx = HandlerCtx {
            uid,
            player: world.harness.player(uid),
            client_seq: Default::default(),
            sent_ms: None,
        };

        let (group_id, challenge_index, challenge_id) = req;
        let req = DungeonInterruptChallengeReq {
            group_id,
            challenge_index,
            challenge_id,
            ..DungeonInterruptChallengeReq::default()
        };

        let rsp = interrupt::on_interrupt(&mut world.harness.world, &ctx, req);
        world.harness.settle();

        rsp
    }

    fn team_groups(world: &World7, uid: Uid) -> Vec<String> {
        world
            .harness
            .world
            .get::<AbilityGroups>(world.harness.player(uid))
            .map(|groups| groups.held(GroupTarget::Team).iter().cloned().collect())
            .unwrap_or_default()
    }

    #[test]
    fn a_host_interrupt_fails_the_challenge_with_its_event() {
        let mut world = world();
        world.begin(1, 15, &[7, 2]).unwrap();
        world.finishes();

        let rsp = interrupt(&mut world, OWNER, (7, 1, 15));

        assert_eq!(rsp.retcode, 0);
        assert_eq!(
            (rsp.group_id, rsp.challenge_index, rsp.challenge_id),
            (7, 1, 15)
        );
        let finished = world.finishes();
        assert_eq!(finished.len(), 1);
        assert_eq!(finished[0].1.finish_type, ChallengeFinishType::FAIL);
        assert_eq!(world.harness.log(), ["7 lost 1 15"]);
        assert!(!world.running(1));
    }

    #[test]
    fn a_host_button_refuses_a_guest_and_a_row_without_one_refuses_everyone() {
        let mut world = world();
        with_guest(&mut world);
        world.begin(1, 15, &[7, 2]).unwrap();
        world.begin(2, 2, &[7, 2]).unwrap();

        let guest = interrupt(&mut world, GUEST, (7, 1, 15));
        let unbuttoned = interrupt(&mut world, OWNER, (7, 2, 2));

        assert_eq!(guest.retcode, Retcode::FAIL.0);
        assert_eq!(unbuttoned.retcode, Retcode::FAIL.0);
        assert_eq!((guest.group_id, guest.challenge_index), (0, 0));
        assert!(world.running(1) && world.running(2));
        assert!(world.harness.log().is_empty());
    }

    #[test]
    fn an_interrupt_needs_a_known_row_a_loaded_group_and_a_running_index() {
        let mut world = world();
        world.begin(1, 15, &[7, 2]).unwrap();

        let unknown_row = interrupt(&mut world, OWNER, (7, 1, 99));
        let unknown_group = interrupt(&mut world, OWNER, (8, 1, 15));
        let unknown_index = interrupt(&mut world, OWNER, (7, 2, 15));

        assert_eq!(unknown_row.retcode, Retcode::FAIL.0);
        assert_eq!(unknown_group.retcode, Retcode::FAIL.0);
        assert_eq!(unknown_index.retcode, Retcode::FAIL.0);
        assert!(world.running(1));
    }

    #[test]
    fn a_trans_back_row_moves_the_interrupter_to_the_group_entry() {
        use open_shen_world_scene::enter::TransferReason;

        let mut world = world();
        world
            .harness
            .walk(world.avatar, Vec3::new(160.0, 0.0, 150.0));
        world.begin(1, 16, &[7, 2]).unwrap();

        let rsp = interrupt(&mut world, OWNER, (7, 1, 16));

        assert_eq!(rsp.retcode, 0);
        let owner = world.harness.player(OWNER);
        let entering = world.harness.world.get::<Entering>(owner).unwrap();
        assert_eq!(entering.reason, TransferReason::ChallengeInterruptBack);
        assert_eq!(entering.dest.pos, SPOT);
    }

    #[test]
    fn a_running_challenge_holds_its_team_ability_groups_until_it_ends() {
        let mut world = world();
        world.begin(1, 15, &[7, 2]).unwrap();
        assert_eq!(team_groups(&world, OWNER), [TEAM_GROUP]);

        stop(
            &mut world.harness.world,
            world.group,
            ChallengeIndex(1),
            false,
        )
        .unwrap();
        world.harness.settle();

        assert!(team_groups(&world, OWNER).is_empty());
    }

    #[test]
    fn a_challenges_team_groups_take_its_group_as_their_abilities_source() {
        use open_shen_types::AbilityHash;
        use open_shen_world_ability::ability_source_group;
        use open_shen_world_scene::team::entities::TeamEntity;

        let mut world = world();
        world.begin(1, 15, &[7, 2]).unwrap();
        let team = TeamEntity { owner: OWNER };
        let team = world.harness.world.spawn(team).id();

        let ability = AbilityHash::of(TEAM_GROUP_ABILITY);
        let source = ability_source_group(&world.harness.world, team, ability);
        assert_eq!(source, Some(GroupId(7)));
    }

    #[test]
    fn a_guest_gets_the_team_ability_groups_on_sight_and_loses_them_out_of_view() {
        let mut world = world();
        let guest = with_guest(&mut world);
        world.begin(1, 15, &[7, 2]).unwrap();
        assert_eq!(team_groups(&world, GUEST), [TEAM_GROUP]);

        world.harness.walk(guest, Vec3::new(1900.0, 0.0, 1900.0));
        assert!(team_groups(&world, GUEST).is_empty());
        assert_eq!(team_groups(&world, OWNER), [TEAM_GROUP]);

        world.harness.walk(guest, SPOT);
        assert_eq!(team_groups(&world, GUEST), [TEAM_GROUP]);
    }

    #[test]
    fn a_child_dropped_at_its_father_end_gives_back_its_team_ability_groups() {
        let mut world = world();
        let (father, child) = (ChallengeIndex(100), ChallengeIndex(101));
        let points = ChildPoints { success: 1, fail: 1 };
        let ecs = &mut world.harness.world;
        create_father(ecs, world.group, father, ChallengeId(4), 60, points, false).unwrap();
        let params = vec![7, 2];
        attach_child(
            ecs,
            world.group,
            father,
            child,
            ChallengeId(15),
            params,
            vec![],
            points,
        )
        .unwrap();
        start_father(ecs, world.group, father).unwrap();
        world.harness.settle();
        assert_eq!(team_groups(&world, OWNER), [TEAM_GROUP]);

        let cur_succ = FatherProperty::CurSucc;
        modify_father(&mut world.harness.world, world.group, father, cur_succ, 1).unwrap();
        world.harness.settle();

        assert!(!world.running(101));
        assert!(team_groups(&world, OWNER).is_empty());
    }

    fn two_groups() -> (World7, Entity) {
        let setup = Setup {
            groups: &[(7, SPOT, GROUP), (8, SPOT, GROUP)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, SPOT);
        let avatar = harness.avatar(OWNER, scene, SPOT);
        harness.tick();
        let group = harness.group(scene, 7).unwrap();
        let other = harness.group(scene, 8).unwrap();
        harness.log();
        let world = World7 { harness, scene, group, avatar };

        (world, other)
    }

    #[test]
    fn finishing_the_players_challenges_fails_every_group_its_viewers_see() {
        let (mut world, other) = two_groups();
        let ecs = &mut world.harness.world;
        begin(ecs, other, ChallengeIndex(1), ChallengeId(2), vec![7, 2]).unwrap();
        world.begin(1, 2, &[7, 2]).unwrap();
        world.harness.log();

        finish_players_challenges(&mut world.harness.world, world.group, None);
        world.harness.settle();

        let mut log = world.harness.log();
        log.sort();
        assert_eq!(log, ["7 lost 1 2", "8 lost 1 2"]);
        assert!(!is_running(&world.harness.world, other, ChallengeIndex(1)));
    }

    #[test]
    fn a_father_start_fails_the_rest_but_keeps_itself_and_its_children() {
        let mut world = world();
        world.begin(1, 2, &[7, 2]).unwrap();
        let (father, child) = (ChallengeIndex(100), ChallengeIndex(101));
        let points = ChildPoints { success: 1, fail: 1 };
        let ecs = &mut world.harness.world;
        create_father(ecs, world.group, father, ChallengeId(4), 60, points, false).unwrap();
        let params = vec![7, 2];
        attach_child(
            ecs,
            world.group,
            father,
            child,
            ChallengeId(2),
            params,
            vec![],
            points,
        )
        .unwrap();

        start_father(&mut world.harness.world, world.group, father).unwrap();
        world.harness.settle();

        assert_eq!(world.harness.log(), ["7 lost 1 2"]);
        assert!(world.running(100) && world.running(101));
    }

    fn marked(world: &World7) -> Vec<(EventMark, u32, u32, bool)> {
        world
            .harness
            .events::<ChallengeMarked>()
            .into_iter()
            .map(|event| (event.mark, event.value, event.limit, event.success))
            .collect()
    }

    #[test]
    fn a_time_mark_waits_for_the_finish_and_carries_the_seconds_left() {
        let mut world = world();
        world.begin(1, 1, &[60, 7, 2, 0]).unwrap();
        set_event_mark(&mut world.harness.world, world.group, ChallengeIndex(1), 1).unwrap();
        world.harness.settle();
        assert!(marked(&world).is_empty());

        world.kill(1);
        world.kill(2);

        assert_eq!(marked(&world), [(EventMark::FlightTime, 60, 0, true)]);
        let event = &world.harness.events::<ChallengeMarked>()[0];
        assert_eq!((event.owner, event.group_id), (OWNER, GroupId(7)));
        assert_eq!(event.reason, FinishReason::None);
    }

    #[test]
    fn a_gather_mark_is_raised_at_once_on_each_counted_trigger_and_at_the_finish() {
        let mut world = world();
        world.begin(3, 3, &[0, 5, 2]).unwrap();
        let gather = EventMark::FlightGatherPoint;
        set_event_mark(&mut world.harness.world, world.group, ChallengeIndex(3), 2).unwrap();
        world.harness.settle();
        let fire = |world: &mut World7| {
            let evt = ScriptEvent::default();
            world.harness.raise(world.group, EventType::TimerEvent, evt);
        };

        fire(&mut world);
        fire(&mut world);

        let seen = marked(&world);
        assert_eq!(seen.len(), 4);
        assert!(seen.iter().all(|(mark, ..)| *mark == gather));
        let successes: Vec<bool> = seen.iter().map(|(.., success)| *success).collect();
        assert_eq!(successes, [false, false, false, true]);
    }
}
