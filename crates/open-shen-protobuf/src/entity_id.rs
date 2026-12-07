//! Entity id layout between the version-neutral form and one client version's form.

/// Version-neutral layout: `category << NEUTRAL_SHIFT | index`.
pub const NEUTRAL_SHIFT: u32 = 27;

const NEUTRAL_INDEX_MASK: u32 = index_mask(NEUTRAL_SHIFT);
const MAX_CATEGORY: u32 = u32::MAX >> NEUTRAL_SHIFT;

/// Neutral id to a version's layout.
///
/// None when its index or category does not fit there.
pub const fn to_wire(neutral: u32, shift: u32) -> Option<u32> {
    let category = neutral >> NEUTRAL_SHIFT;
    let index = neutral & NEUTRAL_INDEX_MASK;
    if shift >= u32::BITS || index & !index_mask(shift) != 0 {
        return None;
    }

    let wire_category = category << shift;
    if wire_category >> shift != category {
        return None;
    }

    Some(wire_category | index)
}

/// A version's layout to the neutral id.
///
/// None when the category exceeds 31 or the index 27 bits.
pub const fn from_wire(wire: u32, shift: u32) -> Option<u32> {
    if shift >= u32::BITS {
        return None;
    }

    let category = wire >> shift;
    let index = wire & index_mask(shift);
    if category > MAX_CATEGORY || index > NEUTRAL_INDEX_MASK {
        return None;
    }

    Some(category << NEUTRAL_SHIFT | index)
}

const fn index_mask(shift: u32) -> u32 {
    (1 << shift) - 1
}

#[cfg(test)]
mod tests {
    use super::*;

    const AVATAR: u32 = 1;
    const EYE_POINT: u32 = 13;

    const fn neutral(category: u32, index: u32) -> u32 {
        category << NEUTRAL_SHIFT | index
    }

    #[test]
    fn neutral_id_round_trips_through_every_shift_up_to_the_neutral_one() {
        for shift in [21, 24, 27] {
            for category in [AVATAR, EYE_POINT, 31] {
                for index in [1, 2, (1 << shift) - 1] {
                    let id = neutral(category, index);
                    let wire = to_wire(id, shift).expect("fits");
                    assert_eq!(wire, category << shift | index);
                    assert_eq!(from_wire(wire, shift), Some(id), "shift {shift}");
                }
            }
        }
    }

    #[test]
    fn shift_27_is_the_identity() {
        for id in [
            1,
            neutral(AVATAR, 1),
            neutral(EYE_POINT, 0x7ff_ffff),
            u32::MAX,
        ] {
            assert_eq!(to_wire(id, 27), Some(id));
            assert_eq!(from_wire(id, 27), Some(id));
        }
    }

    #[test]
    fn avatar_index_one_is_0x0800_0001_at_shift_27_and_0x0020_0001_at_shift_21() {
        let id = neutral(AVATAR, 1);
        assert_eq!(id, 0x0800_0001);
        assert_eq!(to_wire(id, 27), Some(0x0800_0001));
        assert_eq!(to_wire(id, 21), Some(0x0020_0001));
        assert_eq!(from_wire(0x0020_0001, 21), Some(0x0800_0001));
    }

    #[test]
    fn the_7_2_scene_entity_id_is_the_one_the_6_7_and_7_0_clients_hard_code() {
        assert_eq!(to_wire(0x9810_0001, 21), Some(0x0270_0001));
        assert_eq!(from_wire(0x0270_0001, 21), Some(0x9810_0001));
    }

    #[test]
    fn to_wire_refuses_an_index_the_layout_cannot_hold() {
        assert_eq!(to_wire(neutral(AVATAR, 1 << 21), 21), None);
        assert_eq!(
            to_wire(neutral(AVATAR, (1 << 21) - 1), 21),
            Some(1 << 21 | 0x1f_ffff)
        );
        assert_eq!(to_wire(neutral(AVATAR, 1 << 24), 24), None);
    }

    #[test]
    fn wire_category_above_31_is_rejected() {
        assert_eq!(from_wire(32 << 21, 21), None);
        assert_eq!(from_wire(u32::MAX, 21), None);
        assert_eq!(from_wire(31 << 21 | 5, 21), Some(neutral(31, 5)));
        assert_eq!(from_wire(u32::MAX, 24), None);
    }

    #[test]
    fn zero_stays_zero_under_every_shift() {
        for shift in 1..=NEUTRAL_SHIFT {
            assert_eq!(to_wire(0, shift), Some(0));
            assert_eq!(from_wire(0, shift), Some(0));
        }
    }
}
