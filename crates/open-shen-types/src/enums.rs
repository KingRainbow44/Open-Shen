code_enum! {
    pub enum ElementType: u32 {
        None = 0 => "None",
        Fire = 1 => "Fire",
        Water = 2 => "Water",
        Grass = 3 => "Grass",
        Electric = 4 => "Electric",
        Ice = 5 => "Ice",
        Frozen = 6 => "Frozen",
        Wind = 7 => "Wind",
        Rock = 8 => "Rock",
        AntiFire = 9 => "AntiFire",
    }
}

code_enum! {
    pub enum WeaponType: u32 {
        None = 0 => "WEAPON_NONE",
        SwordOneHand = 1 => "WEAPON_SWORD_ONE_HAND",
        Crossbow = 2 => "WEAPON_CROSSBOW",
        Staff = 3 => "WEAPON_STAFF",
        DoubleDagger = 4 => "WEAPON_DOUBLE_DAGGER",
        Katana = 5 => "WEAPON_KATANA",
        Shuriken = 6 => "WEAPON_SHURIKEN",
        Stick = 7 => "WEAPON_STICK",
        Spear = 8 => "WEAPON_SPEAR",
        ShieldSmall = 9 => "WEAPON_SHIELD_SMALL",
        Catalyst = 10 => "WEAPON_CATALYST",
        Claymore = 11 => "WEAPON_CLAYMORE",
        Bow = 12 => "WEAPON_BOW",
        Pole = 13 => "WEAPON_POLE",
    }
}

code_enum! {
    pub enum ItemType: u32 {
        None = 0 => "ITEM_NONE",
        Virtual = 1 => "ITEM_VIRTUAL",
        Material = 2 => "ITEM_MATERIAL",
        Reliquary = 3 => "ITEM_RELIQUARY",
        Weapon = 4 => "ITEM_WEAPON",
        Display = 5 => "ITEM_DISPLAY",
        Furniture = 6 => "ITEM_FURNITURE",
    }
}

code_enum! {
    pub enum EquipType: u32 {
        None = 0 => "EQUIP_NONE",
        Bracer = 1 => "EQUIP_BRACER",
        Necklace = 2 => "EQUIP_NECKLACE",
        Shoes = 3 => "EQUIP_SHOES",
        Ring = 4 => "EQUIP_RING",
        Dress = 5 => "EQUIP_DRESS",
        Weapon = 6 => "EQUIP_WEAPON",
    }
}

code_enum! {
    pub enum SceneType: u32 {
        None = 0 => "SCENE_NONE",
        World = 1 => "SCENE_WORLD",
        Dungeon = 2 => "SCENE_DUNGEON",
        Room = 3 => "SCENE_ROOM",
        HomeWorld = 4 => "SCENE_HOME_WORLD",
        HomeRoom = 5 => "SCENE_HOME_ROOM",
        Activity = 6 => "SCENE_ACTIVITY",
    }
}

code_enum! {
    pub enum LifeState: u32 {
        None = 0 => "LIFE_NONE",
        Alive = 1 => "LIFE_ALIVE",
        Dead = 2 => "LIFE_DEAD",
        Revive = 3 => "LIFE_REVIVE",
    }
}

code_enum! {
    pub enum PlayerDieType: u32 {
        None = 0 => "PLAYER_DIE_NONE",
        KillByMonster = 1 => "PLAYER_DIE_KILL_BY_MONSTER",
        KillByGear = 2 => "PLAYER_DIE_KILL_BY_GEAR",
        Fall = 3 => "PLAYER_DIE_FALL",
        Drawn = 4 => "PLAYER_DIE_DRAWN",
        Abyss = 5 => "PLAYER_DIE_ABYSS",
        Gm = 6 => "PLAYER_DIE_GM",
        ClimateCold = 7 => "PLAYER_DIE_CLIMATE_COLD",
        StormLighting = 8 => "PLAYER_DIE_STORM_LIGHTING",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    macro_rules! for_each_enum {
        ($check:ident) => {
            $check!(ElementType);
            $check!(WeaponType);
            $check!(ItemType);
            $check!(EquipType);
            $check!(SceneType);
            $check!(LifeState);
            $check!(PlayerDieType);
        };
    }

    #[test]
    fn every_known_variant_round_trips_through_its_code() {
        macro_rules! check {
            ($name:ident) => {
                for &variant in $name::ALL {
                    assert_eq!($name::from_code(variant.code()), Some(variant));
                }
            };
        }

        for_each_enum!(check);
    }

    #[test]
    fn every_known_variant_round_trips_through_its_excel_name() {
        macro_rules! check {
            ($name:ident) => {
                for &variant in $name::ALL {
                    assert_eq!($name::from_excel_name(variant.excel_name()), variant);
                }
            };
        }

        for_each_enum!(check);
    }

    #[test]
    fn unknown_excel_name_becomes_unknown() {
        macro_rules! check {
            ($name:ident) => {
                assert_eq!($name::from_excel_name("UNKNOWN"), $name::Unknown);
                assert_eq!($name::from_excel_name(""), $name::Unknown);
            };
        }

        for_each_enum!(check);

        assert_eq!(
            ItemType::from_excel_name("ITEM_BEYOND_MATERIAL"),
            ItemType::Unknown
        );
        assert_eq!(
            SceneType::from_excel_name("SCENE_HALL_WORLD"),
            SceneType::Unknown
        );
        assert_eq!(
            PlayerDieType::from_excel_name("PLAYER_DIE_LIQUID_PHLOGISTON"),
            PlayerDieType::Unknown
        );
    }

    #[test]
    fn unknown_encodes_as_the_zero_code() {
        macro_rules! check {
            ($name:ident) => {
                assert_eq!($name::Unknown.code(), 0);
                assert_eq!($name::from_code(0), Some($name::default()));
            };
        }

        for_each_enum!(check);
    }

    #[test]
    fn from_code_never_returns_unknown() {
        macro_rules! check {
            ($name:ident) => {
                for code in (0..=255).chain([u32::MAX]) {
                    assert_ne!($name::from_code(code), Some($name::Unknown));
                }
            };
        }

        for_each_enum!(check);
    }

    #[test]
    fn player_die_type_codes_match_the_protocol() {
        assert_eq!(PlayerDieType::Drawn.code(), 4);
        assert_eq!(PlayerDieType::Abyss.code(), 5);
        assert_eq!(PlayerDieType::StormLighting.code(), 8);
    }
}
