//! The server global value keys the configs name, for a client that sends only their hash.

use std::collections::HashSet;

use crate::binout::ability::{
    ABILITY_DIR, AbilityKey, GADGET_CONFIG_DIR, MONSTER_CONFIG_DIR, key_hash,
};
use crate::error::PackError;
use crate::pack::{Depth, PackDir, join};

const QUOTED_PREFIX: &str = "\"SGV_";

/// Every `SGV_` string of the ability, gadget and monster configs, keys or not.
pub(super) fn load(pack: &PackDir) -> Result<HashSet<AbilityKey>, PackError> {
    let mut keys = HashSet::new();
    for dir in [ABILITY_DIR, GADGET_CONFIG_DIR, MONSTER_CONFIG_DIR] {
        if !pack.exists(dir) {
            continue;
        }

        let names = pack.list(dir, ".json", Depth::All)?;
        let read = pack.side_by_side(&names, |name| {
            let bytes = pack.read(&join(dir, name))?;
            let mut keys = HashSet::new();
            collect(&String::from_utf8_lossy(&bytes), &mut keys);
            Ok::<_, PackError>(keys)
        });
        for found in read {
            keys.extend(found?);
        }
    }

    Ok(keys)
}

fn collect(json: &str, keys: &mut HashSet<AbilityKey>) {
    for (start, _) in json.match_indices(QUOTED_PREFIX) {
        let name = &json[start + 1..];
        if let Some(end) = name.find('"') {
            keys.insert(key_hash(&name[..end]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_quoted_server_key_is_collected_and_no_other_string() {
        let json = r#"{ "key": "SGV_Charge", "SGV_Count": { "value": "GV_SGV_No" } }"#;
        let mut keys = HashSet::new();

        collect(json, &mut keys);

        assert_eq!(
            keys,
            HashSet::from(["SGV_Charge", "SGV_Count"].map(key_hash))
        );
    }
}
