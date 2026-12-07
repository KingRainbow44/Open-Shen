/// `ProtEntityType` numbers.
///
/// The client reads them back out of every entity id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum EntityCategory {
    Avatar = 1,
    Monster = 2,
    Npc = 3,
    Gadget = 4,
    Region = 5,
    Weapon = 6,
    Weather = 7,
    Scene = 8,
    Team = 9,
    MassiveEntity = 10,
    MpLevel = 11,
    PlayTeamEntity = 12,
    EyePoint = 13,
}

impl EntityCategory {
    pub const fn code(self) -> u8 {
        self as u8
    }

    pub const fn from_code(code: u8) -> Option<Self> {
        Some(match code {
            1 => Self::Avatar,
            2 => Self::Monster,
            3 => Self::Npc,
            4 => Self::Gadget,
            5 => Self::Region,
            6 => Self::Weapon,
            7 => Self::Weather,
            8 => Self::Scene,
            9 => Self::Team,
            10 => Self::MassiveEntity,
            11 => Self::MpLevel,
            12 => Self::PlayTeamEntity,
            13 => Self::EyePoint,
            _ => return None,
        })
    }
}

/// Version-neutral runtime id, `category << 27 | index`.
///
/// Only the gate sees a client layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct EntityId(u32);

impl EntityId {
    /// Neutral layout only.
    ///
    /// Client layouts come from the protocol repository's manifest.
    pub const NEUTRAL_SHIFT: u32 = 27;
    pub const MAX_INDEX: u32 = (1 << Self::NEUTRAL_SHIFT) - 1;

    pub const fn new(category: EntityCategory, index: u32) -> Result<Self, EntityIdError> {
        if index == 0 {
            return Err(EntityIdError::ZeroIndex);
        }

        if index > Self::MAX_INDEX {
            return Err(EntityIdError::IndexTooLarge(index));
        }

        Ok(Self(
            (category.code() as u32) << Self::NEUTRAL_SHIFT | index,
        ))
    }

    /// Neutral values as base messages carry them.
    ///
    /// `category` tells whether they make sense.
    pub const fn from_raw(raw: u32) -> Self {
        Self(raw)
    }

    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn category(self) -> Option<EntityCategory> {
        EntityCategory::from_code(self.category_code() as u8)
    }

    pub const fn index(self) -> u32 {
        self.0 & Self::MAX_INDEX
    }

    const fn category_code(self) -> u32 {
        self.0 >> Self::NEUTRAL_SHIFT
    }

    /// `category << shift | index`.
    ///
    /// None when the index or category does not fit that layout.
    #[must_use]
    pub const fn to_wire(self, shift: u32) -> Option<u32> {
        if shift >= u32::BITS || self.index() as u64 >= 1 << shift {
            return None;
        }

        let wire = (self.category_code() as u64) << shift | self.index() as u64;
        if wire > u32::MAX as u64 {
            return None;
        }

        Some(wire as u32)
    }

    /// The inverse.
    ///
    /// None when the category exceeds 31 or the index exceeds `MAX_INDEX`.
    #[must_use]
    pub const fn from_wire(wire: u32, shift: u32) -> Option<Self> {
        if shift >= u32::BITS {
            return None;
        }

        let wire = wire as u64;
        let category = wire >> shift;
        let index = wire & ((1 << shift) - 1);
        if category > 31 || index > Self::MAX_INDEX as u64 {
            return None;
        }

        Some(Self(
            (category as u32) << Self::NEUTRAL_SHIFT | index as u32,
        ))
    }

    /// `index & mark != 0`.
    ///
    /// `mark` is a version's `client_entity_mark`, an any-bit mask.
    pub const fn is_client_allocated(self, mark: u32) -> bool {
        self.index() & mark != 0
    }
}

impl From<EntityId> for i64 {
    fn from(id: EntityId) -> Self {
        Self::from(id.0)
    }
}

impl TryFrom<i64> for EntityId {
    type Error = std::num::TryFromIntError;

    fn try_from(value: i64) -> Result<Self, Self::Error> {
        u32::try_from(value).map(Self::from_raw)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EntityIdError {
    #[error("entity index 0 is reserved")]
    ZeroIndex,
    #[error("entity index {0} exceeds {max}", max = EntityId::MAX_INDEX)]
    IndexTooLarge(u32),
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAYOUT_SHIFTS: [u32; 3] = [21, 24, 27];

    fn every_category() -> impl Iterator<Item = EntityCategory> {
        (0..=u8::MAX).filter_map(EntityCategory::from_code)
    }

    fn avatar(index: u32) -> EntityId {
        EntityId::new(EntityCategory::Avatar, index).unwrap()
    }

    #[test]
    fn entity_id_packs_the_category_at_bit_27() {
        assert_eq!(avatar(1).raw(), 0x0800_0001);
        assert_eq!(
            EntityId::new(EntityCategory::Gadget, 9).unwrap().raw(),
            4 << 27 | 9
        );
    }

    #[test]
    fn entity_id_round_trips_every_category() {
        assert_eq!(every_category().count(), 13);
        for category in every_category() {
            let id = EntityId::new(category, EntityId::MAX_INDEX).unwrap();
            assert_eq!(id.category(), Some(category));
            assert_eq!(id.index(), EntityId::MAX_INDEX);
        }
    }

    #[test]
    fn entity_index_zero_is_rejected() {
        assert_eq!(
            EntityId::new(EntityCategory::Monster, 0),
            Err(EntityIdError::ZeroIndex)
        );
    }

    #[test]
    fn entity_index_above_the_mask_is_rejected() {
        let too_large = EntityId::MAX_INDEX + 1;
        assert_eq!(
            EntityId::new(EntityCategory::Monster, too_large),
            Err(EntityIdError::IndexTooLarge(too_large))
        );
    }

    #[test]
    fn raw_id_with_an_unknown_category_reports_none() {
        assert_eq!(EntityId::from_raw(1).category(), None);
        assert_eq!(EntityId::from_raw(14 << 27 | 1).category(), None);
        assert_eq!(EntityId::from_raw(31 << 27 | 1).index(), 1);
    }

    #[test]
    fn category_codes_match_prot_entity_type() {
        use EntityCategory::*;

        let expected = [
            (Avatar, 1),
            (Monster, 2),
            (Npc, 3),
            (Gadget, 4),
            (Region, 5),
            (Weapon, 6),
            (Weather, 7),
            (Scene, 8),
            (Team, 9),
            (MassiveEntity, 10),
            (MpLevel, 11),
            (PlayTeamEntity, 12),
            (EyePoint, 13),
        ];
        for (category, code) in expected {
            assert_eq!(category.code(), code);
            assert_eq!(EntityCategory::from_code(code), Some(category));
        }

        assert_eq!(EntityCategory::from_code(0), None);
        assert_eq!(EntityCategory::from_code(14), None);
    }

    #[test]
    fn to_wire_matches_the_golden_values_at_shift_27_and_21() {
        assert_eq!(avatar(1).to_wire(27), Some(0x0800_0001));
        assert_eq!(avatar(1).to_wire(21), Some(0x0020_0001));
        assert_eq!(EntityId::from_raw(0).to_wire(21), Some(0));
    }

    #[test]
    fn to_wire_refuses_an_index_the_layout_cannot_hold() {
        assert_eq!(avatar(1 << 21).to_wire(21), None);
        assert_eq!(
            avatar((1 << 21) - 1).to_wire(21),
            Some(1 << 21 | ((1 << 21) - 1))
        );

        let eye_point = EntityId::new(EntityCategory::EyePoint, 1).unwrap();
        assert_eq!(eye_point.to_wire(29), None);
        assert_eq!(EntityId::from_raw(1).to_wire(32), None);
    }

    #[test]
    fn from_wire_inverts_to_wire_for_every_category() {
        for shift in LAYOUT_SHIFTS {
            let widest = ((1 << shift) - 1).min(EntityId::MAX_INDEX);
            for category in every_category() {
                for index in [1, widest] {
                    let id = EntityId::new(category, index).unwrap();
                    let wire = id.to_wire(shift).unwrap();
                    assert_eq!(EntityId::from_wire(wire, shift), Some(id), "shift {shift}");
                }
            }
        }
    }

    #[test]
    fn from_wire_refuses_a_category_above_31() {
        assert_eq!(EntityId::from_wire(32 << 21 | 1, 21), None);
        assert_eq!(
            EntityId::from_wire(31 << 21 | 1, 21),
            Some(EntityId::from_raw(31 << 27 | 1))
        );
    }

    #[test]
    fn from_wire_refuses_an_index_above_max_index() {
        assert_eq!(EntityId::from_wire(1 << 27, 28), None);
        assert_eq!(EntityId::from_wire(1, 32), None);
    }

    #[test]
    fn client_allocated_needs_any_mark_bit_in_the_index() {
        let mark = 0b1100;
        assert!(avatar(0b1100).is_client_allocated(mark));
        assert!(avatar(0b0100).is_client_allocated(mark));
        assert!(avatar(0b1001).is_client_allocated(mark));
        assert!(!avatar(0b0011).is_client_allocated(mark));
        assert!(!EntityId::from_raw(0b1100 << 27 | 1).is_client_allocated(mark << 27));
    }

    #[test]
    fn every_7_2_peer_is_client_allocated_and_no_server_index_is() {
        let peer_field = 0x7E0_0000;
        for peer in 1..=63 {
            for category in [EntityCategory::Gadget.code() as u32, 20] {
                let networked = category << 27 | peer << 21 | 0x10_0000 | 0x444;
                let local = networked & !0x10_0000;
                for wire in [networked, local] {
                    let id = EntityId::from_wire(wire, 27).unwrap();
                    assert!(id.is_client_allocated(peer_field), "{wire:#x}");
                }
            }
        }

        let peerless = EntityId::from_wire(4 << 27 | 0x10_0444, 27).unwrap();
        assert!(!peerless.is_client_allocated(peer_field));
        for index in [1, 0x10_0000, (1 << 21) - 1] {
            assert!(!avatar(index).is_client_allocated(peer_field), "{index:#x}");
        }
    }

    #[test]
    fn mark_zero_marks_nothing() {
        assert!(!avatar(EntityId::MAX_INDEX).is_client_allocated(0));
    }

    #[test]
    fn entity_id_round_trips_through_i64() {
        for raw in [0, 0x0800_0001, u32::MAX] {
            let id = EntityId::from_raw(raw);
            assert_eq!(i64::from(id), i64::from(raw));
            assert_eq!(EntityId::try_from(i64::from(id)), Ok(id));
        }
    }

    #[test]
    fn i64_outside_u32_is_refused() {
        assert!(EntityId::try_from(-1).is_err());
        assert!(EntityId::try_from(i64::from(u32::MAX) + 1).is_err());
    }
}
