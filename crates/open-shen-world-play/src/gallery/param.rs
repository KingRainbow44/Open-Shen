//! A gallery row's `param` strings and their `"key:value"` lists.

use std::collections::BTreeMap;
use std::str::FromStr;

use open_shen_ecs::prelude::*;

use crate::gallery::Gallery;

/// The `param` strings of the gallery's row.
pub(crate) fn row_param(world: &World, gallery: Entity) -> Option<Vec<String>> {
    let id = world.get::<Gallery>(gallery)?.id;
    let data = &world.resource::<GameData>().0;

    Some(data.dungeon().galleries.get(id.0)?.param.clone())
}

/// `"1:1.2,5:1.5"` split on `separator`; blank entries are skipped, a malformed one fails it all.
pub(crate) fn split_map<K: FromStr + Ord, V: FromStr>(
    list: &str,
    separator: char,
) -> Option<BTreeMap<K, V>> {
    let mut map = BTreeMap::new();
    for entry in list
        .split(separator)
        .filter(|entry| !entry.trim().is_empty())
    {
        let (key, value) = entry.split_once(':')?;
        map.insert(key.trim().parse().ok()?, value.trim().parse().ok()?);
    }

    Some(map)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_param_map_skips_blanks_and_fails_on_a_malformed_entry() {
        let ratios = split_map::<u32, f32>("1:1.2, 5:1.5,", ',').unwrap();
        let scores = split_map::<u32, i32>("70350172:0,70350175:-50", ',').unwrap();
        let coefs = split_map::<u32, f32>("1:1;2:1.2", ';').unwrap();

        assert_eq!(ratios, BTreeMap::from([(1, 1.2), (5, 1.5)]));
        assert_eq!(scores, BTreeMap::from([(70350172, 0), (70350175, -50)]));
        assert_eq!(coefs, BTreeMap::from([(1, 1.0), (2, 1.2)]));
        assert_eq!(split_map::<u32, f32>("", ';'), Some(BTreeMap::new()));
        assert_eq!(split_map::<u32, u32>("7:1,8", ','), None);
        assert_eq!(split_map::<u32, u32>("7:x", ','), None);
    }
}
