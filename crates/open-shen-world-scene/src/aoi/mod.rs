//! Sight: vision levels, the per-scene grid or room index, player views and load anchors.

mod anchor;
mod batch;
mod cell;
mod sight;
mod system;
mod view;
mod vision;

pub use anchor::{LoadAnchor, set_anchor};
pub use batch::{ViewChangeFn, ViewHooks};
pub use cell::{Cell, CellRect, cell_of};
pub use sight::{Eye, Placement, SceneSight, SightMode, Slot};
pub use system::{
    AoiStats, activate_view, move_room, reset_view, set_visibility, update_sight, viewers_of,
};
pub use view::{PlayerView, ViewDiff, ViewState, Viewer, can_see, diff_views};
pub use vision::{ActiveParentQuests, AoiError, Visibility, VisionLevel, VisionSpec, VisionTable};

pub(crate) use system::{on_entity_move_room, place_spawned, remove_despawned};

#[cfg(test)]
pub(crate) use vision::tests::seed_table;
