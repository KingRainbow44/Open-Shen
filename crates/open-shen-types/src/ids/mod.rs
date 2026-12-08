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

/// The 3.4 codes, unchanged in the 7.2 client's enum, plus four offering types 3.4 lacks.
impl ItemLimitType {
    pub const NONE: Self = Self(0);
    pub const UNLIMITED: Self = Self(1);
    pub const GM: Self = Self(2);
    pub const QUEST: Self = Self(3);
    pub const CITY_UPGRADE: Self = Self(4);
    pub const UNLOCK_TRANS_POINT: Self = Self(5);
    pub const UNLOCK_DUNGEON: Self = Self(6);
    pub const INVESTIGATION: Self = Self(7);
    pub const PLAYER_LEVEL_UPGRADE: Self = Self(8);
    pub const PUSH_TIPS_REWARD: Self = Self(9);
    pub const BATTLE_PASS_PAID_REWARD: Self = Self(13);
    pub const ONEOFF_BIG_WORLD_DROP: Self = Self(14);
    pub const ONEOFF_DUNGEON_DROP: Self = Self(16);
    pub const GACHA_TOKEN_DROP: Self = Self(20);
    pub const DAILY_BIG_WORLD_DROP: Self = Self(22);
    pub const DAILY_DUNGEON_DROP: Self = Self(23);
    pub const NORMAL_DUNGEON: Self = Self(27);
    pub const DAILY_TASK: Self = Self(28);
    pub const DAILY_TASK_SCORE: Self = Self(29);
    pub const RAND_TASK_DROP: Self = Self(30);
    pub const EXPEDITION: Self = Self(31);
    pub const SMALL_MONSTER_DIE: Self = Self(32);
    pub const ELITE_MONSTER_DIE: Self = Self(33);
    pub const BOSS_MONSTER_DIE: Self = Self(34);
    pub const BIG_BOSS_MONSTER_DIE: Self = Self(35);
    pub const SMALL_ENV_ANIMAL_DIE: Self = Self(36);
    pub const MONSTER_EXCEL_DROP: Self = Self(37);
    pub const REPEATABLE_QUEST_REWARD: Self = Self(38);
    pub const ENV_ANIMAL: Self = Self(39);
    pub const GATHER: Self = Self(40);
    pub const QUEST_ADD_ITEM: Self = Self(42);
    pub const BONUS_ACTIVITY: Self = Self(43);
    pub const TOWER_MONTHLY: Self = Self(44);
    pub const BATTLE_PASS_LEVEL_REWARD: Self = Self(45);
    pub const SIGN_IN: Self = Self(46);
    pub const RANDOM_CHEST: Self = Self(53);
    pub const USE_ITEM: Self = Self(54);
    pub const USE_ITEM_REWARD: Self = Self(55);
    pub const BLOSSOM_CHEST_DROP: Self = Self(56);
    pub const MP_PLAY_DROP: Self = Self(57);
    pub const FORGE_DROP: Self = Self(58);
    pub const MP_PLAY_CRUCIBLE_DROP: Self = Self(59);
    pub const ACTIVITY_TRIAL_AVATAR: Self = Self(62);
    pub const MONTH_CARD: Self = Self(65);
    pub const BIRTHDAY_BENEFIT: Self = Self(67);
    pub const ACHIEVEMENT_REWARD: Self = Self(68);
    pub const ACHIEVEMENT_GOAL_REWARD: Self = Self(69);
    pub const DESTROY_RETURN_MATERIAL: Self = Self(70);
    pub const TOWER_REWARD: Self = Self(71);
    pub const FETTER_LEVEL_REWARD: Self = Self(73);
    pub const DUNGEON_FIRST_PASS_REWARD: Self = Self(74);
    pub const CITY_REPUTATION_LEVEL: Self = Self(77);
    pub const CITY_REPUTATION_QUEST: Self = Self(78);
    pub const UPGRADE_WEAPON_RETURN_MATERIAL: Self = Self(79);
    pub const CITY_REPUTATION_REQUEST: Self = Self(80);
    pub const HUNTING_REWARD: Self = Self(81);
    pub const CITY_REPUTATION_EXPLORE: Self = Self(82);
    pub const ACTIVITY_ASTER_DROP: Self = Self(85);
    pub const ACTIVITY_DRAGON_SPINE_DROP: Self = Self(87);
    pub const SNOW_MOUNTAIN_TREE_TASK: Self = Self(88);
    pub const SNOW_MOUNTAIN_TREE_LEVEL: Self = Self(89);
    pub const ACTIVITY_EFFIGY_REWARD: Self = Self(91);
    pub const REUNION_REWARD: Self = Self(92);
    pub const AVATAR_PROMOTE_REWARD: Self = Self(93);
    pub const ACTIVITY_TREASURE_MAP_REWARD: Self = Self(95);
    pub const MIRACLE_RING_REWARD: Self = Self(98);
    pub const ACTIVITY_EXPEDITION_REWARD: Self = Self(99);
    pub const COOP_TASK_REWARD: Self = Self(1403);
    pub const WATER_SPIRIT_DROP: Self = Self(1406);
    pub const HIT_TREE_DROP: Self = Self(1501);
    pub const ACTIVITY_CHANNELLER_SLAB: Self = Self(1503);
    pub const FURNITURE_MAKE_CANCEL: Self = Self(1506);
    pub const HOME_LEVELUP_REWARD: Self = Self(1507);
    pub const FURNITURE_MAKE: Self = Self(1508);
    pub const ACTIVITY_CONDITION_MAIL_REWARD: Self = Self(1509);
    pub const BATTLE_PASS_NOTIFY_MAIL_REWARD: Self = Self(1510);
    pub const HOME_RESOURCE: Self = Self(1512);
    pub const ACTIVITY_SUMMER_TIME_REWARD: Self = Self(1601);
    pub const RELIQUARY_DECOMPOSE: Self = Self(1603);
    pub const HOME_EVENT_REWARD: Self = Self(1605);
    pub const EXPLORATION_LINE_LEVEL_REWARD: Self = Self(2002);
    pub const HOME_FURNITURE_MAKE_RETURN: Self = Self(2008);
    pub const FISH_REWARD: Self = Self(2102);
    pub const ACTIVITY_ROGUELIKE_DUNGEON: Self = Self(2200);
    pub const CAPTURE_REWARD: Self = Self(2300);
    pub const WINTER_CAMP_DROP: Self = Self(2302);
    pub const CAPTURE_NONE_DROP: Self = Self(2303);
    pub const ACTIVITY_MICHIAE_MATSURI: Self = Self(2500);
    pub const LUMEN_STONE_LEVEL: Self = Self(2600);
    pub const ACTIVITY_GACHA: Self = Self(2700);
    pub const GIVING_TAKE_BACK: Self = Self(2800);
    pub const WOOD_EXCHANGE: Self = Self(3002);
    pub const ACTIVITY_VINTAGE: Self = Self(3102);
    pub const AVATAR_RENAME: Self = Self(3301);
    pub const GCG_LEVEL_REWARD: Self = Self(3302);
    pub const GCG_CHALLENGE_REWARD: Self = Self(3303);
    pub const GCG_REPEATABLE_CHALLENGE_REWARD: Self = Self(3304);
    pub const COMPOUND_DROP: Self = Self(3402);
    pub const OFFERING_PARI_LEVEL: Self = Self(3602);
    pub const SILONG: Self = Self(4400);
    pub const FIRMAMENTMNEMO_OFFERING_REWARD: Self = Self(6506);
    pub const ALTAR_OFFERING_REWARD: Self = Self(7012);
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
