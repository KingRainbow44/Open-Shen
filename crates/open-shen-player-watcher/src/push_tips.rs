//! Push tips: the tutorial tips a finished global watcher starts.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{PushTipsAllDataNotify, PushTipsChangeNotify, PushTipsData};

use crate::api::is_announced;
use crate::event::PushTipsChanged;

/// Saved by code: never renumber.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PushTipsState {
    None = 0,
    Start = 1,
    Read = 2,
    Finish = 3,
}

impl PushTipsState {
    pub const fn code(self) -> u32 {
        self as u32
    }

    pub const fn from_code(code: u32) -> Option<Self> {
        Some(match code {
            0 => Self::None,
            1 => Self::Start,
            2 => Self::Read,
            3 => Self::Finish,
            _ => return None,
        })
    }
}

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct PushTips(pub(crate) BTreeMap<u32, PushTipsState>);

impl PushTips {
    pub fn state(&self, push_tips_id: u32) -> PushTipsState {
        self.0
            .get(&push_tips_id)
            .copied()
            .unwrap_or(PushTipsState::None)
    }
}

/// Official `internalAddPushTips` for each, then one `PushTipsChangeNotify` naming them all.
pub(crate) fn start(world: &mut World, player: Entity, tips: &[u32]) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let mut started = Vec::new();
    let mut entity = world.entity_mut(player);
    let mut held = entity.entry::<PushTips>().or_default().into_mut();
    for &tip in tips {
        if let Entry::Vacant(slot) = held.0.entry(tip) {
            slot.insert(PushTipsState::Start);
            started.push(tip);
        }
    }
    let states: Vec<PushTipsData> = tips
        .iter()
        .map(|&tip| tip_data(tip, held.state(tip)))
        .collect();

    for push_tips_id in started {
        let state = PushTipsState::Start;
        emit(
            world,
            PushTipsChanged {
                uid,
                push_tips_id,
                state,
            },
        );
    }
    if !states.is_empty() && is_announced(world, player) {
        let notify = PushTipsChangeNotify {
            push_tips_list: states,
            ..Default::default()
        };
        send(world, Recipient::Player(uid), notify);
    }
}

pub(crate) fn all_data(world: &World, player: Entity) -> PushTipsAllDataNotify {
    let push_tips_list = world
        .get::<PushTips>(player)
        .map(|tips| {
            tips.0
                .iter()
                .map(|(&tip, &state)| tip_data(tip, state))
                .collect()
        })
        .unwrap_or_default();
    PushTipsAllDataNotify {
        push_tips_list,
        ..Default::default()
    }
}

fn tip_data(push_tips_id: u32, state: PushTipsState) -> PushTipsData {
    PushTipsData {
        push_tips_id,
        state: state.code(),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_code_round_trips() {
        for code in 0..4 {
            assert_eq!(PushTipsState::from_code(code).unwrap().code(), code);
        }
        assert_eq!(PushTipsState::from_code(4), None);
    }
}
