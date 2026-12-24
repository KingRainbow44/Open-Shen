pub(super) mod entity;
pub(super) mod item;

id!(
    /// Player id, allocated by dbgate from `first_uid`.
    Uid(u32)
);
id!(AccountId(u32));
id!(
    /// Owned object id, `uid << 32 | seq`.
    Guid(u64)
);
id!(
    /// Co-op seat in one world, 1 to 4.
    PeerId(u32)
);
id!(AvatarId(u32));
id!(
    /// Any item, weapons and relics included.
    ItemId(u32)
);
id!(MonsterId(u32));
id!(GadgetId(u32));
id!(NpcId(u32));
id!(SceneId(u32));
id!(BlockId(u32));
id!(GroupId(u32));
id!(DungeonId(u32));
id!(
    /// Unique inside one group only.
    ConfigId(u32)
);
id!(
    /// Unique inside one scene only.
    PointId(u32)
);
id!(QuestId(u32));
id!(MainQuestId(u32));
id!(
    /// Quest chapter.
    ChapterId(u32)
);
id!(TalkId(u32));
id!(SkillDepotId(u32));
id!(SkillId(u32));
id!(DropId(u32));
id!(RewardId(u32));
id!(
    /// Hash of an ability or modifier name.
    AbilityHash(u32)
);
id!(
    /// The code a `Server/ChestDrop` row's `sourceType` carries.
    ItemLimitType(u32)
);
id!(
    /// A calendar entry's id. A new one for the same activity starts it over.
    ActivityScheduleId(u32)
);

impl Guid {
    pub const fn new(owner: Uid, seq: u32) -> Self {
        Self((owner.0 as u64) << 32 | seq as u64)
    }

    pub const fn owner(self) -> Uid {
        Uid((self.0 >> 32) as u32)
    }

    pub const fn seq(self) -> u32 {
        self.0 as u32
    }
}

macro_rules! item_limit_types {
    ($($name:ident = $code:literal,)*) => {
        impl ItemLimitType {
            $(pub const $name: Self = Self($code);)*

            /// Every named code by its client name, `NONE` included.
            pub const NAMED: &[(&str, Self)] = &[$((stringify!($name), Self::$name),)*];
        }
    };
}

impl ItemLimitType {
    /// Whether a drop row of this source type may roll under `limit`.
    pub fn admits(self, limit: Self) -> bool {
        [Self::NONE, Self::GM, self].contains(&limit) || self == Self::NONE
    }
}

// The 3.4 codes, unchanged in the 7.2 client's enum, plus four offering types 3.4 lacks.
item_limit_types! {
    NONE = 0,
    UNLIMITED = 1,
    GM = 2,
    QUEST = 3,
    CITY_UPGRADE = 4,
    UNLOCK_TRANS_POINT = 5,
    UNLOCK_DUNGEON = 6,
    INVESTIGATION = 7,
    PLAYER_LEVEL_UPGRADE = 8,
    PUSH_TIPS_REWARD = 9,
    BATTLE_PASS_PAID_REWARD = 13,
    ONEOFF_BIG_WORLD_DROP = 14,
    GAMEPLAY_NICHE = 15,
    ONEOFF_DUNGEON_DROP = 16,
    ONEOFF_PLUNDER_DROP = 17,
    BIG_WORLD_CHEST = 19,
    GACHA_TOKEN_DROP = 20,
    DAILY_BIG_WORLD_DROP = 22,
    DAILY_DUNGEON_DROP = 23,
    DAILY_PLUNDER_DROP = 24,
    NORMAL_DUNGEON = 27,
    DAILY_TASK = 28,
    DAILY_TASK_SCORE = 29,
    RAND_TASK_DROP = 30,
    EXPEDITION = 31,
    SMALL_MONSTER_DIE = 32,
    ELITE_MONSTER_DIE = 33,
    BOSS_MONSTER_DIE = 34,
    BIG_BOSS_MONSTER_DIE = 35,
    SMALL_ENV_ANIMAL_DIE = 36,
    MONSTER_EXCEL_DROP = 37,
    REPEATABLE_QUEST_REWARD = 38,
    ENV_ANIMAL = 39,
    GATHER = 40,
    QUEST_ADD_ITEM = 42,
    BONUS_ACTIVITY = 43,
    TOWER_MONTHLY = 44,
    BATTLE_PASS_LEVEL_REWARD = 45,
    SIGN_IN = 46,
    RANDOM_CHEST = 53,
    USE_ITEM = 54,
    USE_ITEM_REWARD = 55,
    BLOSSOM_CHEST_DROP = 56,
    MP_PLAY_DROP = 57,
    FORGE_DROP = 58,
    MP_PLAY_CRUCIBLE_DROP = 59,
    ACTIVITY_TRIAL_AVATAR = 62,
    MONTH_CARD = 65,
    BIRTHDAY_BENEFIT = 67,
    ACHIEVEMENT_REWARD = 68,
    ACHIEVEMENT_GOAL_REWARD = 69,
    DESTROY_RETURN_MATERIAL = 70,
    TOWER_REWARD = 71,
    FETTER_LEVEL_REWARD = 73,
    DUNGEON_FIRST_PASS_REWARD = 74,
    CITY_REPUTATION_LEVEL = 77,
    CITY_REPUTATION_QUEST = 78,
    UPGRADE_WEAPON_RETURN_MATERIAL = 79,
    CITY_REPUTATION_REQUEST = 80,
    HUNTING_REWARD = 81,
    CITY_REPUTATION_EXPLORE = 82,
    ACTIVITY_ASTER_DROP = 85,
    ACTIVITY_DRAGON_SPINE_DROP = 87,
    SNOW_MOUNTAIN_TREE_TASK = 88,
    SNOW_MOUNTAIN_TREE_LEVEL = 89,
    ACTIVITY_EFFIGY_REWARD = 91,
    REUNION_REWARD = 92,
    AVATAR_PROMOTE_REWARD = 93,
    ACTIVITY_TREASURE_MAP_REWARD = 95,
    MIRACLE_RING_REWARD = 98,
    ACTIVITY_EXPEDITION_REWARD = 99,
    COOP_TASK_REWARD = 1403,
    WATER_SPIRIT_DROP = 1406,
    HIT_TREE_DROP = 1501,
    ACTIVITY_CHANNELLER_SLAB = 1503,
    FURNITURE_MAKE_CANCEL = 1506,
    HOME_LEVELUP_REWARD = 1507,
    FURNITURE_MAKE = 1508,
    ACTIVITY_CONDITION_MAIL_REWARD = 1509,
    BATTLE_PASS_NOTIFY_MAIL_REWARD = 1510,
    HOME_RESOURCE = 1512,
    ACTIVITY_SUMMER_TIME_REWARD = 1601,
    RELIQUARY_DECOMPOSE = 1603,
    HOME_EVENT_REWARD = 1605,
    EXPLORATION_LINE_LEVEL_REWARD = 2002,
    HOME_FURNITURE_MAKE_RETURN = 2008,
    FISH_REWARD = 2102,
    ACTIVITY_ROGUELIKE_DUNGEON = 2200,
    CAPTURE_REWARD = 2300,
    WINTER_CAMP_DROP = 2302,
    CAPTURE_NONE_DROP = 2303,
    ACTIVITY_MICHIAE_MATSURI = 2500,
    LUMEN_STONE_LEVEL = 2600,
    ACTIVITY_GACHA = 2700,
    GIVING_TAKE_BACK = 2800,
    WOOD_EXCHANGE = 3002,
    ACTIVITY_VINTAGE = 3102,
    AVATAR_RENAME = 3301,
    GCG_LEVEL_REWARD = 3302,
    GCG_CHALLENGE_REWARD = 3303,
    GCG_REPEATABLE_CHALLENGE_REWARD = 3304,
    COMPOUND_DROP = 3402,
    OFFERING_PARI_LEVEL = 3602,
    SILONG = 4400,
    FIRMAMENTMNEMO_OFFERING_REWARD = 6506,
    ALTAR_OFFERING_REWARD = 7012,
}

impl AbilityHash {
    /// The client's name hash: `h = h * 131 + byte`, wrapping, over the UTF-8 bytes.
    pub const fn of(name: &str) -> Self {
        let bytes = name.as_bytes();
        let mut hash = 0u32;
        let mut i = 0;
        while i < bytes.len() {
            hash = hash.wrapping_mul(131).wrapping_add(bytes[i] as u32);
            i += 1;
        }

        Self(hash)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guid_packs_the_owner_uid_into_the_high_word() {
        assert_eq!(Guid::new(Uid(10001), 7).0, 0x0000_2711_0000_0007);
    }

    #[test]
    fn guid_round_trips_owner_and_seq() {
        let guid = Guid::new(Uid(u32::MAX), u32::MAX - 1);
        assert_eq!(guid.owner(), Uid(u32::MAX));
        assert_eq!(guid.seq(), u32::MAX - 1);
    }

    #[test]
    fn every_named_item_limit_type_has_its_own_name_and_code() {
        let mut names: Vec<&str> = ItemLimitType::NAMED.iter().map(|(name, _)| *name).collect();
        let mut codes: Vec<u32> = ItemLimitType::NAMED
            .iter()
            .map(|(_, code)| code.0)
            .collect();
        names.sort_unstable();
        names.dedup();
        codes.sort_unstable();
        codes.dedup();

        assert_eq!(names.len(), ItemLimitType::NAMED.len());
        assert_eq!(codes.len(), ItemLimitType::NAMED.len());
        assert!(ItemLimitType::NAMED.contains(&("GM", ItemLimitType::GM)));
    }

    #[test]
    fn ability_hash_of_the_empty_name_is_zero() {
        assert_eq!(AbilityHash::of(""), AbilityHash(0));
    }

    #[test]
    fn ability_hash_matches_the_grasscutter_formula_on_known_names() {
        assert_eq!(
            AbilityHash::of("Avatar_DefaultAbility_VisionReplaceDieInvincible"),
            AbilityHash(2306062007)
        );
        assert_eq!(
            AbilityHash::of("Avatar_HDMesh_Controller"),
            AbilityHash(3531639848)
        );
    }

    #[cfg(feature = "serde")]
    #[test]
    fn ids_serialize_as_bare_numbers() {
        use crate::{EntityId, Retcode, UnixMillis};

        assert_eq!(serde_json::to_string(&Uid(10001)).unwrap(), "10001");
        assert_eq!(serde_json::from_str::<Uid>("10001").unwrap(), Uid(10001));

        let guid = Guid::new(Uid(1), 2);
        assert_eq!(serde_json::to_string(&guid).unwrap(), "4294967298");
        assert_eq!(
            serde_json::to_string(&EntityId::from_raw(0x0800_0001)).unwrap(),
            "134217729"
        );
        assert_eq!(serde_json::to_string(&UnixMillis(1500)).unwrap(), "1500");
        assert_eq!(serde_json::to_string(&Retcode::FAIL).unwrap(), "-1");
    }
}
