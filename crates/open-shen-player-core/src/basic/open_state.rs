use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::OpenStateChangeNotify;

use crate::event::{PlayerEventKind, emit_player};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OpenStateId(pub u32);

/// Open state id to value; a state is open while its value is non-zero.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct OpenStates(pub(crate) BTreeMap<OpenStateId, u32>);

impl OpenStates {
    pub fn is_open(&self, id: OpenStateId) -> bool {
        self.get(id) != 0
    }

    pub fn get(&self, id: OpenStateId) -> u32 {
        self.0.get(&id).copied().unwrap_or(0)
    }

    pub fn iter(&self) -> impl Iterator<Item = (OpenStateId, u32)> + '_ {
        self.0.iter().map(|(id, value)| (*id, *value))
    }
}

/// For item use `ITEM_USE_SET_OPEN_STATE` and admin commands; the only way to close a state.
pub fn set(world: &mut World, player: Entity, id: OpenStateId, value: u32) {
    let Some(mut states) = world.get_mut::<OpenStates>(player) else {
        return;
    };
    if states.get(id) == value {
        return;
    }
    states.0.insert(id, value);
    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        send(
            world,
            Recipient::Player(uid),
            OpenStateChangeNotify {
                open_state_map: BTreeMap::from([(id.0, value)]),
                ..Default::default()
            },
        );
    }
    emit_player(
        world,
        player,
        PlayerEventKind::OpenStateChanged { id, value },
    );
}
