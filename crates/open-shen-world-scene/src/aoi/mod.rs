//! Sight: vision levels, the per-scene grid or room index, player views and load anchors.

mod anchor;
mod batch;
mod cell;
mod eye;
mod sight;
mod system;
mod view;
mod vision;

pub use anchor::{LoadAnchor, set_anchor};
pub use batch::{ViewChangeFn, ViewHooks};
pub use cell::{Cell, CellRect, cell_of};
pub use eye::{
    EyePointSpec, EyeRegion, EyeStream, PlayerEyePoint, clear_eye_point, eye_point, set_eye_point,
};
pub use sight::{Eye, LOBBY_ROOM, Placement, SceneSight, SightMode, Slot, SpawnRoom};
pub use system::{
    AoiStats, activate_view, move_room, refilter_vision_types, reset_view, room_of, set_visibility,
    update_sight, viewers_of,
};
pub use view::{PlayerView, ViewDiff, ViewState, Viewer, can_see, diff_views};
pub use vision::group::{
    GroupVisionType, GroupVisionTypes, VisionTypeMutex, add_group_vision_types,
    add_region_group_vision_types, del_group_vision_types, del_region_group_vision_types,
    holds_group_vision_type, reset_group_vision_types, set_group_vision_types,
    set_region_group_vision,
};
pub use vision::{ActiveParentQuests, AoiError, Visibility, VisionLevel, VisionSpec, VisionTable};

pub(crate) use system::{on_entity_move_room, place_spawned, remove_despawned, show_again};

#[cfg(test)]
pub(crate) use vision::tests::seed_table;
