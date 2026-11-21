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

/// Weapon banners clear the wish when their schedule changes.
pub(crate) fn is_weapon_banner(gacha_type: GachaType) -> bool {
    matches!(
        gacha_type,
        GachaType::StandardWeapon | GachaType::ActivityWeapon
    )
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
}
