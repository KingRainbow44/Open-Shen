use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_types::{QuestId, Uid};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum VisionLevel {
    Normal = 0,
    LittleRemote = 1,
    Remote = 2,
    Super = 3,
    Nearby = 4,
    SuperNearby = 5,
    /// Post-3.4; the 7.2 client knows only its code.
    HalfRemote = 6,
}

pub(crate) const LEVELS: usize = VisionLevel::ALL.len();

impl VisionLevel {
    pub const ALL: [Self; 7] = [
        Self::Normal,
        Self::LittleRemote,
        Self::Remote,
        Self::Super,
        Self::Nearby,
        Self::SuperNearby,
        Self::HalfRemote,
    ];

    /// Script and config names, `VISION_LEVEL_NORMAL` and so on.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "VISION_LEVEL_NORMAL" => Some(Self::Normal),
            "VISION_LEVEL_LITTLE_REMOTE" => Some(Self::LittleRemote),
            "VISION_LEVEL_REMOTE" => Some(Self::Remote),
            "VISION_LEVEL_SUPER" => Some(Self::Super),
            "VISION_LEVEL_NEARBY" => Some(Self::Nearby),
            "VISION_LEVEL_SUPER_NEARBY" => Some(Self::SuperNearby),
            "VISION_LEVEL_HALF_REMOTE" => Some(Self::HalfRemote),
            _ => None,
        }
    }

    pub const fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Normal),
            1 => Some(Self::LittleRemote),
            2 => Some(Self::Remote),
            3 => Some(Self::Super),
            4 => Some(Self::Nearby),
            5 => Some(Self::SuperNearby),
            6 => Some(Self::HalfRemote),
            _ => None,
        }
    }

    pub(crate) const fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisionSpec {
    pub grid_width_m: u32,
    pub range_m: u32,
}

impl VisionSpec {
    /// Cells on each side of the eye cell; never below 1 (official `isInSightRange`).
    pub const fn radius_cells(self) -> i32 {
        match self.range_m.checked_div(self.grid_width_m) {
            Some(0) | None => 1,
            Some(radius) if radius > i32::MAX as u32 => i32::MAX,
            Some(radius) => radius as i32,
        }
    }
}

/// Recorded from official appears and disappears; no pack row carries it yet.
pub(crate) const RECORDED_HALF_REMOTE: VisionSpec = VisionSpec {
    grid_width_m: 100,
    range_m: 400,
};

/// Inserted by the game from the pack's vision overlay; without it nothing ranged is seen.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisionTable([VisionSpec; LEVELS]);

impl VisionTable {
    /// Rejects a missing level or a zero width, as official; half remote has a recorded default.
    pub fn from_rows(rows: &[(VisionLevel, VisionSpec)]) -> Result<Self, AoiError> {
        let mut specs = [None; LEVELS];
        specs[VisionLevel::HalfRemote.index()] = Some(RECORDED_HALF_REMOTE);
        for (level, spec) in rows {
            if spec.grid_width_m == 0 {
                return Err(AoiError::ZeroWidth(*level));
            }
            specs[level.index()] = Some(*spec);
        }

        let mut table = [RECORDED_HALF_REMOTE; LEVELS];
        for level in VisionLevel::ALL {
            table[level.index()] = specs[level.index()].ok_or(AoiError::MissingVision(level))?;
        }
        Ok(Self(table))
    }

    pub fn get(&self, level: VisionLevel) -> VisionSpec {
        self.0[level.index()]
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum AoiError {
    #[error("vision table has no row for {0:?}")]
    MissingVision(VisionLevel),
    #[error("vision level {0:?} has grid width 0")]
    ZeroWidth(VisionLevel),
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    /// Seen by players whose eye is within the level's range.
    Range(VisionLevel),
    /// Seen by every entered player of the scene: players' current avatars.
    Always,
    /// As `Range`, but only by one player (official `only_vision_uid`).
    OwnerOnly { uid: Uid, level: VisionLevel },
    /// In the scene, never in a view: team entities, the mp level entity, regions.
    Hidden,
    /// As `Range`, but only by players whose `ActiveParentQuests` holds `quest`.
    Quest { quest: QuestId, level: VisionLevel },
    /// In its owner's sight group: seen exactly while the owner is (official `EntitySightGroup`).
    WithOwner(Entity),
}

impl Visibility {
    pub(crate) const fn level(self) -> Option<VisionLevel> {
        match self {
            Self::Range(level) | Self::OwnerOnly { level, .. } | Self::Quest { level, .. } => {
                Some(level)
            }
            Self::Always | Self::Hidden | Self::WithOwner(_) => None,
        }
    }
}

/// Cached fact on the player entity, written only by the game seam's fact writer.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct ActiveParentQuests(pub BTreeSet<QuestId>);

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The fan-made seed numbers the overlay starts from: level, range, width.
    pub(crate) fn seed_table() -> VisionTable {
        let rows = [
            (VisionLevel::Normal, 80, 20),
            (VisionLevel::LittleRemote, 160, 40),
            (VisionLevel::Remote, 1000, 250),
            (VisionLevel::Super, 4000, 1000),
            (VisionLevel::Nearby, 40, 20),
            (VisionLevel::SuperNearby, 20, 20),
        ]
        .map(|(level, range_m, grid_width_m)| {
            (
                level,
                VisionSpec {
                    grid_width_m,
                    range_m,
                },
            )
        });
        VisionTable::from_rows(&rows).unwrap()
    }

    #[test]
    fn radius_cells_is_range_over_width_and_at_least_one() {
        let table = seed_table();
        let radii = VisionLevel::ALL.map(|level| table.get(level).radius_cells());
        assert_eq!(radii, [4, 4, 4, 4, 2, 1, 4]);
        let narrow = VisionSpec {
            grid_width_m: 40,
            range_m: 16,
        };
        assert_eq!(narrow.radius_cells(), 1);
        let wide = VisionSpec {
            grid_width_m: 30,
            range_m: 89,
        };
        assert_eq!(wide.radius_cells(), 2);
    }

    #[test]
    fn half_remote_takes_the_recorded_spec_unless_a_row_names_it() {
        let wider = VisionSpec {
            grid_width_m: 50,
            range_m: 300,
        };
        let mut rows: Vec<_> = VisionLevel::ALL[..6]
            .iter()
            .map(|level| (*level, wider))
            .collect();

        let recorded = VisionTable::from_rows(&rows).unwrap();
        rows.push((VisionLevel::HalfRemote, wider));
        let named = VisionTable::from_rows(&rows).unwrap();

        assert_eq!(recorded.get(VisionLevel::HalfRemote), RECORDED_HALF_REMOTE);
        assert_eq!(named.get(VisionLevel::HalfRemote), wider);
        assert_eq!(
            VisionLevel::from_name("VISION_LEVEL_HALF_REMOTE"),
            Some(VisionLevel::HalfRemote)
        );
    }

    #[test]
    fn a_vision_table_missing_a_level_is_refused() {
        let spec = VisionSpec {
            grid_width_m: 20,
            range_m: 80,
        };
        let partial: Vec<_> = VisionLevel::ALL[..5]
            .iter()
            .map(|level| (*level, spec))
            .collect();
        assert_eq!(
            VisionTable::from_rows(&partial),
            Err(AoiError::MissingVision(VisionLevel::SuperNearby))
        );
        let zero = VisionSpec {
            grid_width_m: 0,
            range_m: 80,
        };
        let mut rows: Vec<_> = VisionLevel::ALL
            .iter()
            .map(|level| (*level, spec))
            .collect();
        rows[2].1 = zero;
        assert_eq!(
            VisionTable::from_rows(&rows),
            Err(AoiError::ZeroWidth(VisionLevel::Remote))
        );
    }

    #[test]
    fn vision_level_names_parse_from_script_strings() {
        assert_eq!(
            VisionLevel::from_name("VISION_LEVEL_LITTLE_REMOTE"),
            Some(VisionLevel::LittleRemote)
        );
        assert_eq!(
            VisionLevel::from_name("VISION_LEVEL_SUPER_NEARBY"),
            Some(VisionLevel::SuperNearby)
        );
        assert_eq!(VisionLevel::from_name("VISION_LEVEL_FAR"), None);
        assert_eq!(VisionLevel::from_code(3), Some(VisionLevel::Super));
        assert_eq!(VisionLevel::from_code(6), Some(VisionLevel::HalfRemote));
        assert_eq!(VisionLevel::from_code(7), None);
    }
}
