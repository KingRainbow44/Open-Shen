//! Facts this crate publishes; world-side subscribers register directly.

use open_shen_ecs::prelude::*;
use open_shen_types::{Guid, LifeState, Uid};

#[derive(Clone, Debug, PartialEq)]
pub struct LifeStateChanged {
    pub entity: Entity,
    pub from: LifeState,
    pub to: LifeState,
    pub killer: Option<Entity>,
}

impl Event for LifeStateChanged {}

/// Non-avatar creatures only, for HP threshold triggers.
#[derive(Clone, Debug, PartialEq)]
pub struct HpRatioChanged {
    pub entity: Entity,
    pub ratio: f32,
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
