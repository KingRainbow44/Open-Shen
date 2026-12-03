//! Facts this crate publishes; world-side subscribers register directly.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::MotionState;
use open_shen_types::{Guid, LifeState, SceneId, SkillId, Uid, Vec3};

#[derive(Clone, Debug, PartialEq)]
pub struct LifeStateChanged {
    pub entity: Entity,
    pub from: LifeState,
    pub to: LifeState,
    pub killer: Option<Entity>,
}

impl Event for LifeStateChanged {}

/// Non-avatar creatures only, for HP threshold triggers; official `onChangeHp` gets `old_hp`.
#[derive(Clone, Debug, PartialEq)]
pub struct HpRatioChanged {
    pub entity: Entity,
    pub ratio: f32,
    pub old_hp: f32,
    pub cur_hp: f32,
    pub max_hp: f32,
    /// The change's `HpChange::ban_hp_percentage_drop`.
    pub ban_hp_percentage_drop: bool,
}

impl Event for HpRatioChanged {}

/// Avatars only, so player-side watchers get a cheap fact.
#[derive(Clone, Debug, PartialEq)]
pub struct AvatarHpChanged {
    pub avatar: Guid,
    pub uid: Uid,
    pub cur_hp: f32,
    pub max_hp: f32,
}

impl Event for AvatarHpChanged {}

/// Official `SkillEvent`: the sender's `EvtDoSkillSuccNotify` for an avatar caster.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SkillSucceeded {
    pub uid: Uid,
    pub caster: Entity,
    pub skill_id: SkillId,
}

impl Event for SkillSucceeded {}

/// Official `Avatar::setMotionState` past its accept check, on an avatar its sender owns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AvatarMotionChanged {
    pub player: Entity,
    pub avatar: Entity,
    /// What the client sent; `from` and `to` are the kept states, equal for a transient one.
    pub sent: MotionState,
    pub from: MotionState,
    pub to: MotionState,
    pub in_dash: bool,
    /// How long `from` was kept on the client's scene clock; `None` if kept or the clock ran back.
    pub held: Option<Duration>,
}

impl Event for AvatarMotionChanged {}

/// A landing that took HP from an avatar its sender owns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AvatarFellHurt {
    pub player: Entity,
    pub avatar: Entity,
}

impl Event for AvatarFellHurt {}

/// Official `FullSatiationEvent`: an add left one of `player`'s avatars penalised or over the bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AvatarSatiationFull {
    pub player: Entity,
}

impl Event for AvatarSatiationFull {}

/// Official `triggerSitDown`: the sit-down notify's position, in its sender's scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AvatarSatDown {
    pub player: Entity,
    pub scene_id: SceneId,
    pub pos: Vec3,
}

impl Event for AvatarSatDown {}

/// Official `UseElementEnergyItemEvent`: once per team energy gain of a used or picked item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ElementEnergyItemUsed {
    pub player: Entity,
}

impl Event for ElementEnergyItemUsed {}
