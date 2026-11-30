//! `MatchFacts`: the world facts the match checks read, written only by the seam.

use open_shen_ecs::prelude::*;
use open_shen_types::Uid;

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct MatchFacts {
    /// `None` while in no world.
    pub world_host: Option<Uid>,
    /// Host first.
    pub world_members: Vec<Uid>,
    pub in_dungeon: bool,
    /// The owner and play of every enabled scene play battle in this world.
    pub scene_play_battles: Vec<(Uid, u32)>,
}

impl MatchFacts {
    pub fn hosts(&self, uid: Uid) -> bool {
        self.world_host == Some(uid)
    }

    /// The members but the host, in order.
    pub fn guests(&self) -> impl Iterator<Item = Uid> + '_ {
        let host = self.world_host;
        self.world_members
            .iter()
            .copied()
            .filter(move |uid| Some(*uid) != host)
    }
}
