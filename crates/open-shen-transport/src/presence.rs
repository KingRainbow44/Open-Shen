use crate::proto::ServerStatus;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Load {
    /// Online players plus pending logins, as the game counts them.
    pub current: u32,
    /// 0 is no limit.
    pub max: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ServerState {
    #[default]
    Live,
    /// Node chooses no new logins or homes here.
    Draining,
}

impl ServerState {
    pub const fn status(self) -> ServerStatus {
        match self {
            Self::Live => ServerStatus::LIVE,
            Self::Draining => ServerStatus::DRAINING,
        }
    }

    /// Anything but `DRAINING` reads as live, so an unset status never stops logins.
    pub fn from_status(status: ServerStatus) -> Self {
        match status {
            ServerStatus::DRAINING => Self::Draining,
            _ => Self::Live,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LoadReport {
    pub load: Load,
    pub state: ServerState,
}
