//! Scene entry: the enter-scene handshake, transfers, membership and the init burst.

pub(crate) mod handshake;
pub(crate) mod membership;
mod points;
pub mod transfer;
pub mod unexpected_pos;

pub use handshake::state::{Advanced, EnterError, EnterState, EnterStep, EnterToken, advance};
pub use membership::{ConsoleTeleport, ScenePresence, leave_world};
pub use points::{
    NearestReborn, POINT_REACH, ReviveOverride, ReviveSlot, TeamDeath, announce_point_unlock,
    check_point_reach, is_no_hurt_die, nearest_point, revive_destination,
};
pub use transfer::dest::{
    CrossWorldDest, Destination, OwnWorld, Resolved, TransferDest, TransferReason, enter_type,
    resolve,
};
pub use transfer::{
    Arrival, ArrivalFrom, Entering, LeavingWorld, LoginEnter, LoginEnterKind, Origin, Replace,
    SameScene, TransferStart, begin_arrival, begin_login_enter, begin_transfer,
    begin_transfer_anew, begin_transfer_or_queue, begin_transfer_replacing, can_change_equip,
    can_change_team, can_transfer, can_transfer_replacing, in_dungeon, in_own_main_world,
    is_entering, jump_in_place, past_enter_ready, set_return_location,
};
