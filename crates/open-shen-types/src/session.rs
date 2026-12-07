/// The client's `client_sequence_id`.
///
/// A response echoes its request's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ClientSeq(pub u32);

impl ClientSeq {
    pub const NONE: Self = Self(0);
}

/// Disconnect reasons the client understands, numbered as its `ENET_*` values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum CloseReason {
    Timeout = 0,
    ClientClose = 1,
    ClientRebindFail = 2,
    ClientShutdown = 3,
    ServerRelogin = 4,
    ServerKick = 5,
    ServerShutdown = 6,
    NotFoundSession = 7,
    LoginUnfinished = 8,
    PacketFreqTooHigh = 9,
    PingTimeout = 10,
    TransferFailed = 11,
    ServerKillClient = 12,
    CheckMoveSpeed = 13,
    AccountPasswordChange = 14,
    SecurityKick = 15,
    LuaShellTimeout = 16,
    SdkFailKick = 17,
    PacketCostTime = 18,
    PacketUnionFreq = 19,
    WaitSndMax = 20,
    AccountTypeBlockLogin = 21,
}

impl CloseReason {
    pub const fn code(self) -> u32 {
        self as u32
    }

    pub const fn from_code(code: u32) -> Option<Self> {
        Some(match code {
            0 => Self::Timeout,
            1 => Self::ClientClose,
            2 => Self::ClientRebindFail,
            3 => Self::ClientShutdown,
            4 => Self::ServerRelogin,
            5 => Self::ServerKick,
            6 => Self::ServerShutdown,
            7 => Self::NotFoundSession,
            8 => Self::LoginUnfinished,
            9 => Self::PacketFreqTooHigh,
            10 => Self::PingTimeout,
            11 => Self::TransferFailed,
            12 => Self::ServerKillClient,
            13 => Self::CheckMoveSpeed,
            14 => Self::AccountPasswordChange,
            15 => Self::SecurityKick,
            16 => Self::LuaShellTimeout,
            17 => Self::SdkFailKick,
            18 => Self::PacketCostTime,
            19 => Self::PacketUnionFreq,
            20 => Self::WaitSndMax,
            21 => Self::AccountTypeBlockLogin,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_reason_codes_match_the_official_numbers() {
        use CloseReason::*;

        let expected = [
            (Timeout, 0),
            (ClientClose, 1),
            (ClientRebindFail, 2),
            (ClientShutdown, 3),
            (ServerRelogin, 4),
            (ServerKick, 5),
            (ServerShutdown, 6),
            (NotFoundSession, 7),
            (LoginUnfinished, 8),
            (PacketFreqTooHigh, 9),
            (PingTimeout, 10),
            (TransferFailed, 11),
            (ServerKillClient, 12),
            (CheckMoveSpeed, 13),
            (AccountPasswordChange, 14),
            (SecurityKick, 15),
            (LuaShellTimeout, 16),
            (SdkFailKick, 17),
            (PacketCostTime, 18),
            (PacketUnionFreq, 19),
            (WaitSndMax, 20),
            (AccountTypeBlockLogin, 21),
        ];
        for (reason, code) in expected {
            assert_eq!(reason.code(), code);
            assert_eq!(CloseReason::from_code(code), Some(reason));
        }
    }

    #[test]
    fn unknown_close_code_is_none() {
        assert_eq!(CloseReason::from_code(22), None);
        assert_eq!(CloseReason::from_code(u32::MAX), None);
    }

    #[test]
    fn client_seq_default_is_none() {
        assert_eq!(ClientSeq::default(), ClientSeq::NONE);
    }
}
