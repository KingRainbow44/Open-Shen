pub use open_shen_resources::{GachaItemParentType as Rarity, GachaItemType, GachaType};

/// Banners of one key share pity; official `findAvatarGachaRecordBySpecial` folds 400 into 301.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PityKey(pub GachaType);

impl PityKey {
    pub fn of(gacha_type: GachaType) -> Self {
        match gacha_type {
            GachaType::SpecialActivityAvatar => Self(GachaType::ActivityAvatar),
            other => Self(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn special_activity_avatar_shares_pity_with_activity_avatar() {
        let special = PityKey::of(GachaType::SpecialActivityAvatar);

        assert_eq!(special, PityKey::of(GachaType::ActivityAvatar));
        assert_ne!(special, PityKey::of(GachaType::ActivityWeapon));
        assert_eq!(PityKey::of(GachaType::Standard).0, GachaType::Standard);
    }

    #[test]
    fn the_chronicled_wish_code_is_the_7_2_client_s() {
        let codes = open_shen_proto::client_codes("v72").iter();
        let mut gacha_types = codes.filter(|code| code.family == "gacha_type");
        let chronicled = gacha_types.find(|code| code.name == "GACHA_TYPE_ACTIVITY_CITY");

        assert_eq!(
            chronicled.map(|code| code.code),
            Some(GachaType::ActivityCity.code())
        );
    }
}
