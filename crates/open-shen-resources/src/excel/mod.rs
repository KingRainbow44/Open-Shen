pub(crate) mod avatar;
pub(crate) mod item;
pub(crate) mod player;
pub(crate) mod scene;
pub(crate) mod weapon;

use tracing::warn;

/// Counts one field's `Unknown` enum values in a row.
pub(crate) type UnknownField<R> = (&'static str, fn(&R) -> usize);

/// One warn! per field that holds `Unknown` values; returns those fields with their counts.
pub(crate) fn warn_unknown<R>(
    path: &str,
    rows: &[R],
    fields: &[UnknownField<R>],
) -> Vec<(&'static str, usize)> {
    let mut counts = Vec::new();
    for &(field, count) in fields {
        let unknown: usize = rows.iter().map(count).sum();
        if unknown > 0 {
            warn!("{path}: {field}: {unknown} unknown values");
            counts.push((field, unknown));
        }
    }
    counts
}

#[cfg(test)]
mod tests {
    use open_shen_types::{FightProp, WeaponType};

    use super::*;
    use crate::excel::avatar::AvatarRow;

    #[test]
    fn an_unknown_enum_string_is_counted_and_warned_once_per_field() {
        let rows: Vec<AvatarRow> = serde_json::from_str(
            r#"[
                {"id": 10000901, "weaponType": "WEAPON_FROM_A_LATER_CLIENT",
                 "propGrowCurves": [{"type": "FIGHT_PROP_NEW", "growCurve": "GROW_CURVE_HP_S5"}]},
                {"id": 10000902, "weaponType": "WEAPON_BOW"},
                {"id": 10000903, "weaponType": "WEAPON_ALSO_NEW"}
            ]"#,
        )
        .unwrap();
        let fields: [UnknownField<AvatarRow>; 2] = [
            ("weaponType", |row| {
                usize::from(row.weapon_type == WeaponType::Unknown)
            }),
            ("propGrowCurves.type", |row| {
                row.prop_grow_curves
                    .iter()
                    .filter(|curve| curve.prop_type == FightProp::Unknown)
                    .count()
            }),
        ];

        let counts = warn_unknown("AvatarExcelConfigData.json", &rows, &fields);

        assert_eq!(counts, [("weaponType", 2), ("propGrowCurves.type", 1)]);
        assert!(warn_unknown("AvatarExcelConfigData.json", &rows[1..2], &fields).is_empty());
    }
}
