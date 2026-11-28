//! Official `JsonClimateType`, the climate meter's type codes.

/// Official `JsonClimateType`, the codes 017's climate areas carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum JsonClimateType {
    Normal = 0,
    Cold = 1,
    Hot = 2,
    ColdMonster = 3,
    HotMonster = 4,
    SeaMist = 5,
    HeroCourse = 6,
    SeaMistSurrounding = 7,
    TatariRegion = 8,
    TransClimate = 9,
    SeiraiStorm = 10,
    TsurumiMist = 11,
    TsurumiThunder = 12,
    TsurumiRegionalMist = 13,
    ColdHideAndSeek = 14,
}

impl JsonClimateType {
    pub const ALL: [Self; 15] = [
        Self::Normal,
        Self::Cold,
        Self::Hot,
        Self::ColdMonster,
        Self::HotMonster,
        Self::SeaMist,
        Self::HeroCourse,
        Self::SeaMistSurrounding,
        Self::TatariRegion,
        Self::TransClimate,
        Self::SeiraiStorm,
        Self::TsurumiMist,
        Self::TsurumiThunder,
        Self::TsurumiRegionalMist,
        Self::ColdHideAndSeek,
    ];

    pub const fn code(self) -> u32 {
        self as u32
    }

    /// Official `isTransClimate`: the types whose full meter moves the player out.
    pub const fn is_trans(code: u32) -> bool {
        code == Self::TransClimate.code()
            || code == Self::TsurumiMist.code()
            || code == Self::TsurumiRegionalMist.code()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::json_climate_type_code;

    use super::*;

    #[test]
    fn climate_codes_match_the_climate_area_reader() {
        for climate in JsonClimateType::ALL {
            let name = format!("{climate:?}");

            assert_eq!(
                json_climate_type_code(&name),
                Some(climate.code()),
                "{name}"
            );
        }
    }
}
