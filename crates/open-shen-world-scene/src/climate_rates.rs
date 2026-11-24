//! The climate meter's rates and buffs: the one place to swap for a pack-loaded `ConfigClimate`.

use std::collections::BTreeMap;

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

/// Official `ConfigClimate`'s server half, keyed by `JsonClimateType` code.
#[derive(Clone, Debug, PartialEq)]
pub struct ClimateRates {
    /// The meter's ceiling, official `common.length`.
    pub length: f32,
    pub threshold_ratio: f32,
    pub damping_ms: u64,
    /// Meter lost per tick once the damping ran out.
    pub fade_speed: f32,
    /// Meter gained per tick in an area of the type; a type absent here holds its meter.
    pub speeds: BTreeMap<u32, f32>,
    /// Team buff ids: the first while the type holds, the second from the threshold on.
    pub debuffs: BTreeMap<u32, Vec<u32>>,
    pub area_buffs: BTreeMap<u32, Vec<u32>>,
}

/// The 7.2 client's `BinOutput/Climate/ConfigClimate.json`, copied until the pack carries it.
pub fn climate_rates() -> ClimateRates {
    let codes = |rows: &[(JsonClimateType, f32)]| -> BTreeMap<u32, f32> {
        rows.iter()
            .map(|&(climate, value)| (climate.code(), value))
            .collect()
    };
    let buffs = |rows: Vec<(JsonClimateType, Vec<u32>)>| -> BTreeMap<u32, Vec<u32>> {
        rows.into_iter()
            .map(|(climate, ids)| (climate.code(), ids))
            .collect()
    };

    ClimateRates {
        length: 100.0,
        threshold_ratio: 1.0,
        damping_ms: 1000,
        fade_speed: 5.0,
        speeds: codes(&[
            (JsonClimateType::Cold, 1.0),
            (JsonClimateType::ColdMonster, 3.0),
            (JsonClimateType::HotMonster, 3.0),
            (JsonClimateType::TatariRegion, 50.0),
            (JsonClimateType::TransClimate, 25.0),
            (JsonClimateType::SeiraiStorm, 50.0),
            (JsonClimateType::TsurumiMist, 30.0),
            (JsonClimateType::TsurumiThunder, 50.0),
            (JsonClimateType::TsurumiRegionalMist, 5.0),
        ]),
        debuffs: buffs(vec![
            (JsonClimateType::Cold, vec![300001, 300002]),
            (JsonClimateType::ColdMonster, vec![300015, 300004]),
            (JsonClimateType::HotMonster, vec![300009, 300010]),
            (JsonClimateType::TatariRegion, vec![300008, 300007]),
            (JsonClimateType::SeiraiStorm, vec![300012, 300013]),
            (JsonClimateType::TsurumiThunder, vec![300008, 300007]),
        ]),
        area_buffs: buffs(vec![
            (JsonClimateType::Cold, vec![300003]),
            (JsonClimateType::ColdMonster, vec![300005]),
            (JsonClimateType::HotMonster, vec![300011]),
            (JsonClimateType::TatariRegion, vec![300006]),
            (JsonClimateType::SeiraiStorm, vec![300014]),
            (JsonClimateType::TsurumiThunder, vec![300006]),
            (JsonClimateType::TsurumiRegionalMist, vec![300017]),
        ]),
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
