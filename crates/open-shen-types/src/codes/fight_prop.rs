code_enum! {
    /// Fight property.
    ///
    /// Codes match the client's `FightPropType`.
    pub enum FightProp: u32 {
        None = 0 => "FIGHT_PROP_NONE",
        BaseHp = 1 => "FIGHT_PROP_BASE_HP",
        Hp = 2 => "FIGHT_PROP_HP",
        HpPercent = 3 => "FIGHT_PROP_HP_PERCENT",
        BaseAttack = 4 => "FIGHT_PROP_BASE_ATTACK",
        Attack = 5 => "FIGHT_PROP_ATTACK",
        AttackPercent = 6 => "FIGHT_PROP_ATTACK_PERCENT",
        BaseDefense = 7 => "FIGHT_PROP_BASE_DEFENSE",
        Defense = 8 => "FIGHT_PROP_DEFENSE",
        DefensePercent = 9 => "FIGHT_PROP_DEFENSE_PERCENT",
        BaseSpeed = 10 => "FIGHT_PROP_BASE_SPEED",
        SpeedPercent = 11 => "FIGHT_PROP_SPEED_PERCENT",
        HpMpPercent = 12 => "FIGHT_PROP_HP_MP_PERCENT",
        AttackMpPercent = 13 => "FIGHT_PROP_ATTACK_MP_PERCENT",
        Critical = 20 => "FIGHT_PROP_CRITICAL",
        AntiCritical = 21 => "FIGHT_PROP_ANTI_CRITICAL",
        CriticalHurt = 22 => "FIGHT_PROP_CRITICAL_HURT",
        ChargeEfficiency = 23 => "FIGHT_PROP_CHARGE_EFFICIENCY",
        AddHurt = 24 => "FIGHT_PROP_ADD_HURT",
        SubHurt = 25 => "FIGHT_PROP_SUB_HURT",
        HealAdd = 26 => "FIGHT_PROP_HEAL_ADD",
        HealedAdd = 27 => "FIGHT_PROP_HEALED_ADD",
        ElementMastery = 28 => "FIGHT_PROP_ELEMENT_MASTERY",
        PhysicalSubHurt = 29 => "FIGHT_PROP_PHYSICAL_SUB_HURT",
        PhysicalAddHurt = 30 => "FIGHT_PROP_PHYSICAL_ADD_HURT",
        DefenceIgnoreRatio = 31 => "FIGHT_PROP_DEFENCE_IGNORE_RATIO",
        DefenceIgnoreDelta = 32 => "FIGHT_PROP_DEFENCE_IGNORE_DELTA",
        FireAddHurt = 40 => "FIGHT_PROP_FIRE_ADD_HURT",
        ElecAddHurt = 41 => "FIGHT_PROP_ELEC_ADD_HURT",
        WaterAddHurt = 42 => "FIGHT_PROP_WATER_ADD_HURT",
        GrassAddHurt = 43 => "FIGHT_PROP_GRASS_ADD_HURT",
        WindAddHurt = 44 => "FIGHT_PROP_WIND_ADD_HURT",
        RockAddHurt = 45 => "FIGHT_PROP_ROCK_ADD_HURT",
        IceAddHurt = 46 => "FIGHT_PROP_ICE_ADD_HURT",
        HitHeadAddHurt = 47 => "FIGHT_PROP_HIT_HEAD_ADD_HURT",
        FireSubHurt = 50 => "FIGHT_PROP_FIRE_SUB_HURT",
        ElecSubHurt = 51 => "FIGHT_PROP_ELEC_SUB_HURT",
        WaterSubHurt = 52 => "FIGHT_PROP_WATER_SUB_HURT",
        GrassSubHurt = 53 => "FIGHT_PROP_GRASS_SUB_HURT",
        WindSubHurt = 54 => "FIGHT_PROP_WIND_SUB_HURT",
        RockSubHurt = 55 => "FIGHT_PROP_ROCK_SUB_HURT",
        IceSubHurt = 56 => "FIGHT_PROP_ICE_SUB_HURT",
        EffectHit = 60 => "FIGHT_PROP_EFFECT_HIT",
        EffectResist = 61 => "FIGHT_PROP_EFFECT_RESIST",
        FreezeResist = 62 => "FIGHT_PROP_FREEZE_RESIST",
        TorporResist = 63 => "FIGHT_PROP_TORPOR_RESIST",
        DizzyResist = 64 => "FIGHT_PROP_DIZZY_RESIST",
        FreezeShorten = 65 => "FIGHT_PROP_FREEZE_SHORTEN",
        TorporShorten = 66 => "FIGHT_PROP_TORPOR_SHORTEN",
        DizzyShorten = 67 => "FIGHT_PROP_DIZZY_SHORTEN",
        MaxFireEnergy = 70 => "FIGHT_PROP_MAX_FIRE_ENERGY",
        MaxElecEnergy = 71 => "FIGHT_PROP_MAX_ELEC_ENERGY",
        MaxWaterEnergy = 72 => "FIGHT_PROP_MAX_WATER_ENERGY",
        MaxGrassEnergy = 73 => "FIGHT_PROP_MAX_GRASS_ENERGY",
        MaxWindEnergy = 74 => "FIGHT_PROP_MAX_WIND_ENERGY",
        MaxIceEnergy = 75 => "FIGHT_PROP_MAX_ICE_ENERGY",
        MaxRockEnergy = 76 => "FIGHT_PROP_MAX_ROCK_ENERGY",
        // Newer than the 3.x code lists.
        MaxSpecialEnergy = 77 => "FIGHT_PROP_MAX_SPECIAL_ENERGY",
        StartSpecialEnergy = 78 => "FIGHT_PROP_START_SPECIAL_ENERGY",
        SkillCdMinusRatio = 80 => "FIGHT_PROP_SKILL_CD_MINUS_RATIO",
        ShieldCostMinusRatio = 81 => "FIGHT_PROP_SHIELD_COST_MINUS_RATIO",
        CurFireEnergy = 1000 => "FIGHT_PROP_CUR_FIRE_ENERGY",
        CurElecEnergy = 1001 => "FIGHT_PROP_CUR_ELEC_ENERGY",
        CurWaterEnergy = 1002 => "FIGHT_PROP_CUR_WATER_ENERGY",
        CurGrassEnergy = 1003 => "FIGHT_PROP_CUR_GRASS_ENERGY",
        CurWindEnergy = 1004 => "FIGHT_PROP_CUR_WIND_ENERGY",
        CurIceEnergy = 1005 => "FIGHT_PROP_CUR_ICE_ENERGY",
        CurRockEnergy = 1006 => "FIGHT_PROP_CUR_ROCK_ENERGY",
        CurSpecialEnergy = 1007 => "FIGHT_PROP_CUR_SPECIAL_ENERGY",
        CurHp = 1010 => "FIGHT_PROP_CUR_HP",
        MaxHp = 2000 => "FIGHT_PROP_MAX_HP",
        CurAttack = 2001 => "FIGHT_PROP_CUR_ATTACK",
        CurDefense = 2002 => "FIGHT_PROP_CUR_DEFENSE",
        CurSpeed = 2003 => "FIGHT_PROP_CUR_SPEED",
        // Newer than the 3.x code lists.
        CurHpDebts = 2004 => "FIGHT_PROP_CUR_HP_DEBTS",
        CurHpPaidDebts = 2005 => "FIGHT_PROP_CUR_HP_PAID_DEBTS",
        NonextraAttack = 3000 => "FIGHT_PROP_NONEXTRA_ATTACK",
        NonextraDefense = 3001 => "FIGHT_PROP_NONEXTRA_DEFENSE",
        NonextraCritical = 3002 => "FIGHT_PROP_NONEXTRA_CRITICAL",
        NonextraAntiCritical = 3003 => "FIGHT_PROP_NONEXTRA_ANTI_CRITICAL",
        NonextraCriticalHurt = 3004 => "FIGHT_PROP_NONEXTRA_CRITICAL_HURT",
        NonextraChargeEfficiency = 3005 => "FIGHT_PROP_NONEXTRA_CHARGE_EFFICIENCY",
        NonextraElementMastery = 3006 => "FIGHT_PROP_NONEXTRA_ELEMENT_MASTERY",
        NonextraPhysicalSubHurt = 3007 => "FIGHT_PROP_NONEXTRA_PHYSICAL_SUB_HURT",
        NonextraFireAddHurt = 3008 => "FIGHT_PROP_NONEXTRA_FIRE_ADD_HURT",
        NonextraElecAddHurt = 3009 => "FIGHT_PROP_NONEXTRA_ELEC_ADD_HURT",
        NonextraWaterAddHurt = 3010 => "FIGHT_PROP_NONEXTRA_WATER_ADD_HURT",
        NonextraGrassAddHurt = 3011 => "FIGHT_PROP_NONEXTRA_GRASS_ADD_HURT",
        NonextraWindAddHurt = 3012 => "FIGHT_PROP_NONEXTRA_WIND_ADD_HURT",
        NonextraRockAddHurt = 3013 => "FIGHT_PROP_NONEXTRA_ROCK_ADD_HURT",
        NonextraIceAddHurt = 3014 => "FIGHT_PROP_NONEXTRA_ICE_ADD_HURT",
        NonextraFireSubHurt = 3015 => "FIGHT_PROP_NONEXTRA_FIRE_SUB_HURT",
        NonextraElecSubHurt = 3016 => "FIGHT_PROP_NONEXTRA_ELEC_SUB_HURT",
        NonextraWaterSubHurt = 3017 => "FIGHT_PROP_NONEXTRA_WATER_SUB_HURT",
        NonextraGrassSubHurt = 3018 => "FIGHT_PROP_NONEXTRA_GRASS_SUB_HURT",
        NonextraWindSubHurt = 3019 => "FIGHT_PROP_NONEXTRA_WIND_SUB_HURT",
        NonextraRockSubHurt = 3020 => "FIGHT_PROP_NONEXTRA_ROCK_SUB_HURT",
        NonextraIceSubHurt = 3021 => "FIGHT_PROP_NONEXTRA_ICE_SUB_HURT",
        NonextraSkillCdMinusRatio = 3022 => "FIGHT_PROP_NONEXTRA_SKILL_CD_MINUS_RATIO",
        NonextraShieldCostMinusRatio = 3023 => "FIGHT_PROP_NONEXTRA_SHIELD_COST_MINUS_RATIO",
        NonextraPhysicalAddHurt = 3024 => "FIGHT_PROP_NONEXTRA_PHYSICAL_ADD_HURT",
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_known_variant_round_trips_through_its_code() {
        for &prop in FightProp::ALL {
            assert_eq!(FightProp::from_code(prop.code()), Some(prop));
        }
    }

    #[test]
    fn every_known_variant_round_trips_through_its_excel_name() {
        for &prop in FightProp::ALL {
            assert_eq!(FightProp::from_excel_name(prop.excel_name()), prop);
        }
    }

    #[test]
    fn all_is_in_code_order() {
        assert!(
            FightProp::ALL
                .windows(2)
                .all(|pair| pair[0].code() < pair[1].code())
        );
    }

    #[test]
    fn every_known_variant_is_found_by_name_with_or_without_its_prefix() {
        for &prop in FightProp::ALL {
            let full = prop.excel_name();
            let short = full
                .strip_prefix("FIGHT_PROP_")
                .expect("every name has the prefix");
            assert_eq!(FightProp::from_name(full), Some(prop));
            assert_eq!(FightProp::from_name(&short.to_lowercase()), Some(prop));
        }
        assert_eq!(FightProp::from_name("cur_hp"), Some(FightProp::CurHp));
        assert_eq!(FightProp::from_name("PROP_CUR_HP"), None);
        assert_eq!(
            FightProp::from_name("HpPercent"),
            Some(FightProp::HpPercent)
        );
    }

    #[test]
    fn short_name_drops_the_fight_prop_prefix() {
        assert_eq!(FightProp::Hp.short_name(), "HP");
        assert_eq!(FightProp::CurHp.short_name(), "CUR_HP");
    }

    #[test]
    fn unknown_excel_name_becomes_unknown() {
        assert_eq!(
            FightProp::from_excel_name("FIGHT_PROP_HP_PERCENT_A"),
            FightProp::Unknown
        );
        assert_eq!(FightProp::from_excel_name("UNKNOWN"), FightProp::Unknown);
        assert_eq!(FightProp::from_excel_name(""), FightProp::Unknown);
    }

    #[test]
    fn unknown_encodes_as_the_zero_code() {
        assert_eq!(FightProp::Unknown.code(), 0);
        assert_eq!(FightProp::Unknown.excel_name(), "UNKNOWN");
    }

    #[test]
    fn from_code_never_returns_unknown() {
        for code in (0..=4000).chain([u32::MAX]) {
            assert_ne!(FightProp::from_code(code), Some(FightProp::Unknown));
        }
        assert_eq!(FightProp::from_code(0), Some(FightProp::None));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn excel_enums_serialize_as_their_excel_name() {
        use crate::WeaponType;

        assert_eq!(
            serde_json::to_string(&FightProp::BaseHp).unwrap(),
            r#""FIGHT_PROP_BASE_HP""#
        );
        assert_eq!(
            serde_json::to_string(&FightProp::Unknown).unwrap(),
            r#""UNKNOWN""#
        );

        let parsed: Vec<WeaponType> =
            serde_json::from_str(r#"["WEAPON_POLE", "WEAPON_SOMETHING_NEW"]"#).unwrap();
        assert_eq!(parsed, [WeaponType::Pole, WeaponType::Unknown]);

        assert!(serde_json::from_str::<FightProp>("1").is_err());
    }

    #[test]
    fn fight_prop_codes_match_grasscutter_for_hp_and_energy() {
        assert_eq!(FightProp::BaseHp.code(), 1);
        assert_eq!(FightProp::CurFireEnergy.code(), 1000);
        assert_eq!(FightProp::CurHp.code(), 1010);
        assert_eq!(FightProp::MaxHp.code(), 2000);
        assert_eq!(FightProp::CurHpDebts.code(), 2004);
        assert_eq!(FightProp::CurHpPaidDebts.code(), 2005);
    }

    #[test]
    fn special_energy_codes_match_starlight() {
        assert_eq!(FightProp::MaxSpecialEnergy.code(), 77);
        assert_eq!(FightProp::StartSpecialEnergy.code(), 78);
        assert_eq!(FightProp::CurSpecialEnergy.code(), 1007);
        assert_eq!(
            FightProp::from_excel_name("FIGHT_PROP_CUR_SPECIAL_ENERGY"),
            FightProp::CurSpecialEnergy
        );
    }
}
