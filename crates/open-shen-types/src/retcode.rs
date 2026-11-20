/// Client-visible result code; numbers come from `retcode.proto` in `open-shen-proto`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct Retcode(pub i32);

impl Retcode {
    pub const fn is_success(self) -> bool {
        self.0 == Self::SUCC.0
    }
}

macro_rules! retcodes {
    ($($name:ident = $code:literal),* $(,)?) => {
        impl Retcode {
            $(pub const $name: Self = Self($code);)*

            pub const KNOWN: &'static [(&'static str, Retcode)] =
                &[$((stringify!($name), Self::$name)),*];
        }
    };
}

// Proto names minus `RETCODE_`, typos included (`ACCOUNT_VEIRFY_ERROR`).
retcodes! {
    SUCC = 0,
    FAIL = -1,
    SVR_ERROR = 1,
    UNKNOWN_ERROR = 2,
    FREQUENT = 3,
    NOT_FOUND_CONFIG = 5,
    SYSTEM_BUSY = 6,
    FORBIDDEN = 8,
    STOP_REGISTER = 10,
    STOP_SERVER = 11,
    ACCOUNT_VEIRFY_ERROR = 12,
    ACCOUNT_FREEZE = 13,
    REPEAT_LOGIN = 14,
    CLIENT_VERSION_ERROR = 15,
    TOKEN_ERROR = 16,
    ACCOUNT_NOT_EXIST = 17,
    WAIT_OTHER_LOGIN = 18,
    ANOTHER_LOGIN = 19,
    CLIENT_FORCE_UPDATE = 20,
    BLACK_UID = 21,
    LOGIN_DB_FAIL = 22,
    LOGIN_INIT_FAIL = 23,
    TOKEN_PARAM_ERROR = 35,
    AVATAR_NOT_ON_SCENE = 103,
    CAN_NOT_FIND_AVATAR = 104,
    DUPLICATE_AVATAR = 106,
    PLAYER_LEVEL_LESS_THAN = 117,
    PLAYER_NOT_ONLINE = 140,
    OPEN_STATE_NOT_OPEN = 141,
    FEATURE_CLOSED = 142,
    IN_TRANSFER = 170,
    QUEST_NOT_EXIST = 401,
    BARGAIN_NOT_ACTIVATED = 404,
    BARGAIN_FINISHED = 405,
    INFERENCE_ASSOCIATE_WORD_ERROR = 406,
    INFERENCE_SUBMIT_WORD_NO_CONCLUSION = 407,
    POINT_TOO_FAR = 502,
    ENTER_SCENE_TOKEN_INVALID = 521,
    CUR_SCENE_IS_NULL = 555,
    AREA_NOT_IN_SCENE = 559,
    INVALID_SCENE_ID = 561,
    ITEM_IN_COOLDOWN = 608,
    ITEM_COUNT_NOT_ENOUGH = 609,
    RECIPE_LOCKED = 612,
    MAIL_ITEM_NOT_GET = 616,
    ITEM_EXCEED_LIMIT = 617,
    MAIL_EXPIRED = 628,
    GIVING_ITEM_WRONG = 631,
    GIVING_IS_FINISHED = 632,
    GIVING_NOT_ACTIVED = 633,
    FORGE_POINT_NOT_ENOUGH = 674,
    DUNGEON_CANNOT_KICK = 1121,
    MP_NOT_IN_MY_WORLD = 1201,
    MP_IN_MP_MODE = 1202,
    MP_PLAYER_NOT_ENTERABLE = 1205,
    MP_WORLD_IS_FULL = 1208,
    MP_PLAYER_NOT_ALLOW_ENTER = 1209,
    MP_OWNER_NOT_ENTER = 1212,
    MP_ALLOW_ENTER_PLAYER_FULL = 1213,
    MP_TARGET_PLAYER_IN_TRANSFER = 1214,
    MP_TARGET_ENTERING_OTHER = 1215,
    MP_OTHER_ENTERING = 1216,
    MP_OPEN_STATE_FAIL = 1223,
    MP_PLAYER_IN_BLACKLIST = 1224,
    MP_QUIT_MP_INVALID = 1230,
    MP_PLAYER_IN_DUNGEON = 1236,
    MP_MATCH_FULL = 1237,
    MP_MATCH_PLAY_NOT_OPEN = 1241,
    MAIL_ITEM_NUM_EXCEED = 1303,
    MAIL_TITLE_LEN_EXCEED = 1304,
    MAIL_CONTENT_LEN_EXCEED = 1305,
    MAIL_SENDER_LEN_EXCEED = 1306,
    MAIL_SPACE_OR_REST_NUM_NOT_ENOUGH = 1318,
    DAILY_TASK_NOT_FINISH = 1330,
    DAILY_TAKS_HAS_TAKEN = 1331,
    DAILY_TASK_FILTER_CITY_NOT_OPEN = 1333,
    TOWER_NOT_OPEN = 1521,
    TOWER_TEAM_NUM_ERROR = 1525,
    TOWER_FLOOR_NOT_OPEN = 1526,
    TOWER_NO_FLOOR_STAR_RECORD = 1527,
    NOT_IN_TOWER_LEVEL = 1530,
    TOWER_PREV_FLOOR_NOT_FINISH = 1532,
    TOWER_STAR_NOT_ENOUGH = 1533,
    MATCH_ALREADY_IN_MATCH = 1562,
    MATCH_NOT_IN_MATCH = 1563,
    OFFLINE_OP_FULL_LENGTH = 2013,
    FRIEND_COUNT_EXCEEDED = 7001,
    PLAYER_NOT_EXIST = 7002,
    ALREADY_SENT_ADD_REQUEST = 7003,
    ASK_FRIEND_LIST_FULL = 7004,
    PLAYER_ALREADY_IS_FRIEND = 7005,
    PLAYER_NOT_ASK_FRIEND = 7006,
    TARGET_FRIEND_COUNT_EXCEED = 7007,
    NOT_FRIEND = 7008,
    CANNOT_ADD_SELF_FRIEND = 7010,
    NAME_CARD_NOT_UNLOCKED = 7014,
    ALREADY_IN_BLACKLIST = 7015,
    PLAYER_BLACKLIST_FULL = 7017,
    BLACKLIST_PLAYER_CANNOT_ADD_FRIEND = 7019,
    IN_TARGET_BLACKLIST = 7020,
    CANNOT_ADD_TARGET_FRIEND = 7021,
    REMARK_TOO_LONG = 7029,
    SOCIAL_UPDATE_SHOW_LIST_REPEAT_ID = 7035,
    LEGENDARY_KEY_NOT_ENOUGH = 8001,
    LEGENDARY_KEY_EXCEED_LIMIT = 8002,
    DAILY_TASK_NOT_ENOUGH_TO_REDEEM = 8003,
    PERSONAL_LINE_OPEN_STATE_OFF = 8004,
    PERSONAL_LINE_LEVEL_NOT_ENOUGH = 8005,
    PERSONAL_LINE_NOT_OPEN = 8006,
    PERSONAL_LINE_PRE_QUEST_NOT_FINISH = 8007,
    RPIVATE_CHAT_INVALID_CONTENT_TYPE = 8901,
    PRIVATE_CHAT_TARGET_IS_NOT_FRIEND = 8902,
    PRIVATE_CHAT_CONTENT_NOT_SUPPORTED = 8903,
    PRIVATE_CHAT_CONTENT_TOO_LONG = 8904,
    PRIVATE_CHAT_READ_NOT_FRIEND = 8907,
    COOP_CHAPTER_NOT_OPEN = 9601,
    COOP_COND_NOT_MEET = 9602,
    COOP_POINT_LOCKED = 9603,
    COOP_REWARD_HAS_TAKEN = 9605,
    HOME_TARGE_PLAYER_HAS_NO_HOME = 9703,
    HOME_HOME_REFUSE_GUEST_ENTER = 9717,
    HOME_OWNER_OFFLINE = 9719,
    HOME_BLUEPRINT_NOT_EXIST = 9803,
    HOME_BLUEPRINT_GEN_SHARE_CODE_FAIL = 9812,
    UGC_NOT_OPEN = 11158,
    GCG_MATCH_IN_PUNISH = 12115,
    GCG_BAN_MATCH = 12147,
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn known_retcode_names_are_unique() {
        let names: HashSet<_> = Retcode::KNOWN.iter().map(|(name, _)| name).collect();
        assert_eq!(names.len(), Retcode::KNOWN.len());
        assert!(Retcode::KNOWN.contains(&("SUCC", Retcode::SUCC)));
        assert!(Retcode::KNOWN.contains(&("GCG_BAN_MATCH", Retcode(12147))));
    }

    #[test]
    fn known_retcodes_have_distinct_numbers() {
        let codes: HashSet<_> = Retcode::KNOWN.iter().map(|(_, code)| code).collect();
        assert_eq!(codes.len(), Retcode::KNOWN.len());
    }
}
