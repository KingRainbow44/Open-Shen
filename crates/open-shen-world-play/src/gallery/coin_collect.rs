//! Official `CoinCollectGallery`'s skill choices; the rest of the class is not built.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_types::{Retcode, Uid};

use crate::gallery::kinds::{GalleryKind, GalleryKindDef};

pub(crate) const DEF: GalleryKindDef = GalleryKindDef {
    kind: GalleryKind::CoinCollect,
    init,
    can_start: None,
    on_start: None,
    on_stop: None,
    on_player_enter: None,
    fill_info: None,
    settle_detail: None,
    update_score: None,
    on_avatar_died: None,
};

/// Official `uid_2_choose_skill_no_map_`; empty, as no 7.2 id routes `CoinCollectChooseSkillReq`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct CoinCollectSkills(pub BTreeMap<Uid, u32>);

fn init(world: &mut World, gallery: Entity) -> Result<(), Retcode> {
    world
        .entity_mut(gallery)
        .insert(CoinCollectSkills::default());
    Ok(())
}
