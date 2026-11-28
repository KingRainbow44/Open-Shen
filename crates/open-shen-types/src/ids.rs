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
    /// Official `ItemLimitType`, the code a `Server/ChestDrop` row's `sourceType` carries.
    ItemLimitType(u32)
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

/// The 3.4 codes; the 7.2 client names the same types, numbers unrecovered.
impl ItemLimitType {
    pub const NONE: Self = Self(0);
    pub const UNLIMITED: Self = Self(1);
    pub const GM: Self = Self(2);
    pub const ENV_ANIMAL: Self = Self(39);
    pub const GATHER: Self = Self(40);
    pub const BLOSSOM_CHEST_DROP: Self = Self(56);
    pub const ACTIVITY_DRAGON_SPINE_DROP: Self = Self(87);
    pub const HOME_RESOURCE: Self = Self(1512);
    pub const ACTIVITY_SUMMER_TIME_REWARD: Self = Self(1601);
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
