use serde::Deserialize;

use crate::error::PackError;
use crate::excel::group_link::GroupLinksBundleRow;
use crate::server::reliquary_weight::slots;

/// `{"bundleId": 50910102, "isDefaultActivate": false}`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct GroupLinkDefaultRow {
    bundle_id: u32,
    is_default_activate: bool,
}

/// Overwrites each listed bundle's `isDefaultActivate`; an unknown or repeated bundle fails.
pub(crate) fn set_default_activate(
    path: &str,
    bundles: &mut [GroupLinksBundleRow],
    rows: Vec<GroupLinkDefaultRow>,
) -> Result<(), PackError> {
    let ids = rows.iter().map(|row| row.bundle_id);
    let slots = slots(path, bundles.iter().map(|bundle| bundle.id), ids)?;
    for (slot, row) in slots.into_iter().zip(rows) {
        bundles[slot].is_default_activate = row.is_default_activate;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "Server/GroupLinksBundleDefault.json";

    fn bundles() -> Vec<GroupLinksBundleRow> {
        [20070102, 50910102]
            .map(|id| GroupLinksBundleRow {
                id,
                ..GroupLinksBundleRow::default()
            })
            .into()
    }

    fn defaults(json: &str) -> Result<Vec<bool>, PackError> {
        let mut bundles = bundles();
        bundles[1].is_default_activate = true;
        set_default_activate(PATH, &mut bundles, serde_json::from_str(json).unwrap())?;
        Ok(bundles
            .iter()
            .map(|bundle| bundle.is_default_activate)
            .collect())
    }

    #[test]
    fn a_row_sets_its_bundle_either_way_and_the_rest_keep_theirs() {
        let on = defaults(r#"[{"bundleId": 20070102, "isDefaultActivate": true}]"#);
        let off = defaults(r#"[{"bundleId": 50910102, "isDefaultActivate": false}]"#);
        assert_eq!(on.unwrap(), [true, true]);
        assert_eq!(off.unwrap(), [false, false]);
    }

    #[test]
    fn a_bundle_listed_twice_names_file_and_row() {
        let error = defaults(
            r#"[{"bundleId": 20070102, "isDefaultActivate": true},
                {"bundleId": 20070102, "isDefaultActivate": false}]"#,
        )
        .unwrap_err();
        assert_eq!(
            error.to_string(),
            "Server/GroupLinksBundleDefault.json: row 1: duplicate key 20070102"
        );
    }

    #[test]
    fn a_bundle_the_excel_lacks_fails_the_load() {
        let error = defaults(r#"[{"bundleId": 1, "isDefaultActivate": true}]"#).unwrap_err();
        assert_eq!(
            error.to_string(),
            "Server/GroupLinksBundleDefault.json: row 0: id 1 has no excel row"
        );
    }

    #[test]
    fn a_row_without_its_flag_or_with_another_field_is_refused() {
        let bare = r#"[{"bundleId": 20070102}]"#;
        let extra = r#"[{"bundleId": 20070102, "isDefaultActivate": true, "groupId": 7}]"#;
        assert!(serde_json::from_str::<Vec<GroupLinkDefaultRow>>(bare).is_err());
        assert!(serde_json::from_str::<Vec<GroupLinkDefaultRow>>(extra).is_err());
    }
}
