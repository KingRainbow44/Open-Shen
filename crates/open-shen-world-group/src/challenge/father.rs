//! Father and child challenges: official `createFatherChallenge` and its family.

use open_shen_ecs::prelude::*;
use open_shen_types::Uid;

use crate::challenge::cond::{Cond, FatherProperty, InitCx};
use crate::challenge::kind::{ChallengeType, CondKind, CondSpec};
use crate::challenge::{
    Challenge, ChallengeError, ChallengeId, ChallengeIndex, ChallengeSlots, build_conds,
    finish_players_challenges, for_conds, insert, new_challenge, next_trans_no, on_challenge_begin,
    owner_present, scene_ms, slots, start_timer,
};

/// What `CreateFatherChallenge` and `AttachChildChallenge` read from their points table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChildPoints {
    pub success: u32,
    pub fail: u32,
}

/// Official `createFatherChallenge`: the father waits for `start_father`.
pub fn create_father(
    world: &mut World,
    group: Entity,
    index: ChallengeIndex,
    id: ChallengeId,
    duration_s: u32,
    points: ChildPoints,
    fail_on_wipe: bool,
) -> Result<(), ChallengeError> {
    owner_present(world)?;
    if slots(world, group).is_some_and(|slots| slots.get(index).is_some()) {
        return Err(ChallengeError::AlreadyExists(index));
    }
    let mut father = new_challenge(world, index, id, index.0)?;
    if father.kind != ChallengeType::FatherSuccInTime {
        return Err(ChallengeError::Unsupported(father.kind));
    }
    father.trans_no = next_trans_no(world)?;
    father.display = vec![points.success, points.fail, duration_s];
    father.fail_on_wipe = fail_on_wipe;
    insert(world, group, father);
    Ok(())
}

/// Official `attachChildChallenge`; a child of a running father begins at once.
#[allow(clippy::too_many_arguments)] // official's own argument list, one per script argument
pub fn attach_child(
    world: &mut World,
    group: Entity,
    father: ChallengeIndex,
    index: ChallengeIndex,
    id: ChallengeId,
    params: Vec<u32>,
    uids: Vec<Uid>,
    points: ChildPoints,
) -> Result<(), ChallengeError> {
    let held = slots(world, group)
        .and_then(|slots| slots.get(father))
        .ok_or(ChallengeError::NotRunning(father))?;
    if !held.is_father() {
        return Err(ChallengeError::NotFather(father));
    }
    let (father_started, hide_unrelated) = (held.start_ms.is_some(), held.hide_unrelated);
    if slots(world, group).is_some_and(|slots| slots.get(index).is_some()) {
        return Err(ChallengeError::AlreadyExists(index));
    }
    owner_present(world)?;
    let mut child = new_challenge(world, index, id, father.0)?;
    if child.kind == ChallengeType::FatherSuccInTime {
        return Err(ChallengeError::Unsupported(child.kind));
    }
    build_conds(world, group, &mut child, params)?;
    child.trans_no = next_trans_no(world)?;
    child.uid_set = uids.iter().copied().collect();
    child.succ_points = points.success;
    child.fail_points = points.fail;
    if father_started {
        child.start_ms = Some(scene_ms(world, group));
    } else {
        child.display.clear();
        child.conds.clear();
    }
    insert(world, group, child);
    if let Some(mut slots) = world.get_mut::<ChallengeSlots>(group)
        && let Some(father) = slots.challenges.get_mut(&father)
    {
        father.children.insert(index);
        if hide_unrelated {
            father.uid_set.extend(uids);
        }
    }
    if father_started {
        on_challenge_begin(world, group, index);
    }
    Ok(())
}

/// Official `startFatherChallenge`: the father's conditions, then every attached child.
pub fn start_father(
    world: &mut World,
    group: Entity,
    index: ChallengeIndex,
) -> Result<(), ChallengeError> {
    owner_present(world)?;
    let father = slots(world, group)
        .and_then(|slots| slots.get(index))
        .filter(|father| father.start_ms.is_none())
        .ok_or(ChallengeError::NotRunning(index))?;
    let [success, fail, duration_s] = father.display[..] else {
        return Err(ChallengeError::BadParams(index));
    };
    let fail_on_wipe = father.fail_on_wipe;
    let now_ms = scene_ms(world, group);
    let mut specs = vec![
        spec(CondKind::ChildSucc, 1, vec![success]),
        spec(CondKind::ChildFail, 2, vec![fail]),
    ];
    if duration_s != 0 {
        specs.push(spec(CondKind::InTime, 3, vec![duration_s]));
    }
    if fail_on_wipe {
        specs.push(spec(CondKind::Survive, 0, Vec::new()));
    }
    let cx = InitCx {
        now_ms,
        is_child: false,
        guarded_hp: None,
    };
    let conds: Option<Vec<Cond>> = specs.iter().map(|spec| Cond::new(spec, cx)).collect();
    let conds = conds.ok_or(ChallengeError::BadParams(index))?;
    finish_players_challenges(world, group, Some(index));
    start_timer(world, group)?;
    let children = {
        let mut slots = world
            .get_mut::<ChallengeSlots>(group)
            .ok_or(ChallengeError::NotRunning(index))?;
        let father = slots
            .challenges
            .get_mut(&index)
            .ok_or(ChallengeError::NotRunning(index))?;
        father.conds = conds;
        father.start_ms = Some(now_ms);
        father.children.clone()
    };
    on_challenge_begin(world, group, index);
    for child in children {
        start_child(world, group, index, child);
    }
    Ok(())
}

/// Official `modifyFatherChallengeProperty`, on the father's own conditions.
pub fn modify_father(
    world: &mut World,
    group: Entity,
    index: ChallengeIndex,
    property: FatherProperty,
    value: i32,
) -> Result<(), ChallengeError> {
    let father = slots(world, group)
        .and_then(|slots| slots.get(index))
        .ok_or(ChallengeError::NotRunning(index))?;
    if !father.is_father() {
        return Err(ChallengeError::NotFather(index));
    }
    if father.start_ms.is_none() {
        return Err(ChallengeError::NotRunning(index));
    }
    for_conds(world, group, &[index], |cond, now| {
        cond.on_modify(property, value, true, now)
    });
    Ok(())
}

/// Official `onChildSettle`: the father's `ChildSucc` and `ChildFail` count the child's points.
pub(crate) fn on_child_settle(world: &mut World, group: Entity, child: &Challenge, success: bool) {
    let father = ChallengeIndex(child.father_index);
    let (succ_points, fail_points) = (child.succ_points, child.fail_points);
    for_conds(world, group, &[father], |cond, _| {
        cond.on_child_settle(success, succ_points, fail_points)
    });
}

/// Official `startAllChildren` for one child: rebuilt from its kept params, then begun.
fn start_child(world: &mut World, group: Entity, father: ChallengeIndex, index: ChallengeIndex) {
    let Some(mut child) = slots(world, group)
        .and_then(|slots| slots.get(index))
        .filter(|child| child.father_index == father.0 && child.start_ms.is_none())
        .cloned()
    else {
        return;
    };
    let params = child.params.clone();
    if let Err(error) = build_conds(world, group, &mut child, params) {
        tracing::warn!(
            "child challenge {} of {} not started: {error}",
            index.0,
            father.0
        );
        return;
    }
    child.start_ms = Some(scene_ms(world, group));
    insert(world, group, child);
    on_challenge_begin(world, group, index);
}

fn spec(kind: CondKind, param_index: u32, params: Vec<u32>) -> CondSpec {
    CondSpec {
        kind,
        param_index,
        params,
    }
}
