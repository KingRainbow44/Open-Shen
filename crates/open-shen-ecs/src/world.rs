use std::sync::Arc;

use open_shen_resources::ResourcePack;
use open_shen_types::{Uid, UnixMillis};

use crate::plugin::Registry;
use crate::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WorldKind {
    Big,
    Home,
}

#[derive(Resource, Clone, Copy, Debug)]
pub struct WorldOwner {
    pub uid: Uid,
    pub kind: WorldKind,
}

#[derive(Resource, Clone)]
pub struct GameData(pub Arc<ResourcePack>);

/// Lets world code reach the registry without a global.
#[derive(Resource, Clone)]
pub struct RegistryRef(pub Arc<Registry>);

pub struct WorldInit {
    pub owner: Uid,
    pub kind: WorldKind,
    pub seed: u64,
    pub data: Arc<ResourcePack>,
    pub now: UnixMillis,
}

pub struct WorldParts {
    pub world: World,
    pub tick: Schedule,
    pub react: Schedule,
}
