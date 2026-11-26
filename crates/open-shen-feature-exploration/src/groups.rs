//! Dynamic groups this crate asks the owner's world to hold or refresh, run by the seam.

use open_shen_ecs::prelude::*;
use open_shen_types::{GroupId, Uid};

/// Official `registerGroups` and `unregisterGroups` on the owner's own scene of each group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupRequest {
    Register {
        uid: Uid,
        groups: Vec<GroupId>,
        revise_level: u32,
    },
    /// `force` unloads a loaded group at once; otherwise it goes once out of range.
    Unregister {
        uid: Uid,
        groups: Vec<GroupId>,
        force: bool,
    },
    /// Official `execRefreshGroupSuite` in the group's own scene; suite 0 lets the group pick.
    Refresh {
        uid: Uid,
        group: GroupId,
        suite: u32,
    },
}

impl Intent for GroupRequest {}
