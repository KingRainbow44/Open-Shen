//! Each player's plugin bytes, saved as part `plugin/data`, and the caps on them.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::{
    Component, PersistEntry, PersistScope, SchemaVersion, World, changed_on_root,
};
use open_shen_plugin_host::wit::types::HostError;
use open_shen_protobuf::{DecodeError, Message};

use super::reads::{player_of, with_world};
use super::world::plugin_id;
use crate::proto::{PluginDataBin, PluginEntryBin};

/// Per plugin per player.
const PLUGIN_BYTES: usize = 64 * 1024;
/// Per player, every plugin's bytes together, those of plugins not loaded included.
const PLAYER_BYTES: usize = 256 * 1024;

/// By plugin id, entries of plugins this server didn't load kept as they came.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct PluginData(BTreeMap<String, Vec<u8>>);

impl PluginData {
    fn get(&self, plugin: &str) -> Option<&[u8]> {
        self.0.get(plugin).map(Vec::as_slice)
    }

    /// Refused past either cap, keeping the bytes it had.
    fn set(&mut self, plugin: &str, data: Option<Vec<u8>>) -> Result<(), HostError> {
        let Some(data) = data else {
            self.0.remove(plugin);
            return Ok(());
        };
        if data.len() > PLUGIN_BYTES {
            return Err(HostError::LimitReached(
                "bytes per plugin per player".into(),
            ));
        }

        let others = self.0.iter().filter(|(id, _)| id.as_str() != plugin);
        let others: usize = others.map(|(_, bytes)| bytes.len()).sum();
        if others + data.len() > PLAYER_BYTES {
            return Err(HostError::LimitReached("plugin bytes per player".into()));
        }

        self.0.insert(plugin.to_owned(), data);

        Ok(())
    }

    fn encode(&self, out: &mut Vec<u8>) {
        let entries = self.0.iter().map(|(plugin, data)| PluginEntryBin {
            plugin: plugin.clone(),
            data: data.clone(),
            ..PluginEntryBin::default()
        });

        PluginDataBin {
            entries: entries.collect(),
            ..PluginDataBin::default()
        }
        .encode(out);
    }

    fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        let entries = PluginDataBin::decode(bytes)?.entries.into_iter();

        Ok(Self(
            entries.map(|entry| (entry.plugin, entry.data)).collect(),
        ))
    }
}

pub(crate) const PLUGIN_DATA: PersistEntry = PersistEntry {
    tag: "plugin/data",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: changed_on_root::<PluginData>,
    save: |cx, out| {
        match cx.root().get::<PluginData>() {
            Some(data) => data.encode(out),
            None => PluginData::default().encode(out),
        }

        Ok(())
    },
    load: |cx, bytes| {
        let data = PluginData::decode(bytes)?;
        if !data.0.is_empty() {
            let root = cx.root();
            cx.world().entity_mut(root).insert(data);
        }

        Ok(())
    },
};

pub(super) fn player_data(uid: u32) -> Result<Option<Vec<u8>>, HostError> {
    with_world(|world, plugin| {
        let player = player_of(world, uid)?;
        let id = plugin_id(world, plugin);
        let data = world
            .get::<PluginData>(player)
            .and_then(|data| data.get(&id));

        Ok(data.map(<[u8]>::to_vec))
    })
}

pub(super) fn set_player_data(uid: u32, data: Option<Vec<u8>>) -> Result<(), HostError> {
    with_world(|world, plugin| set(world, plugin, uid, data))
}

fn set(world: &mut World, plugin: usize, uid: u32, data: Option<Vec<u8>>) -> Result<(), HostError> {
    let player = player_of(world, uid)?;
    let id = plugin_id(world, plugin);
    let mut player = world.entity_mut(player);
    if let Some(mut saved) = player.get_mut::<PluginData>() {
        return saved.set(&id, data);
    }

    let mut saved = PluginData::default();
    saved.set(&id, data)?;
    player.insert(saved);

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::spawn_player;
    use open_shen_types::Uid;

    use super::*;
    use crate::plugin::reads::scoped;
    use crate::plugin::testing::{Fixtures, NOTHING, world};

    const UID: u32 = 10_001;

    fn saved(entries: &[(&str, &[u8])]) -> PluginData {
        let entries = entries
            .iter()
            .map(|(id, data)| ((*id).to_owned(), data.to_vec()));

        PluginData(entries.collect())
    }

    fn round_trip(data: &PluginData) -> PluginData {
        let mut bytes = Vec::new();
        data.encode(&mut bytes);

        PluginData::decode(&bytes).unwrap()
    }

    #[test]
    fn the_part_round_trips_and_keeps_entries_of_plugins_not_loaded() {
        let mut data = round_trip(&saved(&[("gone", b"kept"), ("item_gift", b"old")]));

        data.set("item_gift", Some(b"new".to_vec())).unwrap();

        assert_eq!(
            round_trip(&data),
            saved(&[("gone", b"kept"), ("item_gift", b"new")])
        );
    }

    #[test]
    fn a_none_removes_only_that_plugins_entry() {
        let mut data = saved(&[("gone", b"kept"), ("item_gift", b"old")]);

        data.set("item_gift", None).unwrap();

        assert_eq!(data, saved(&[("gone", b"kept")]));
    }

    #[test]
    fn a_plugin_past_its_cap_is_refused_and_keeps_its_bytes() {
        let mut data = saved(&[("item_gift", b"old")]);

        let refused = data.set("item_gift", Some(vec![0; PLUGIN_BYTES + 1]));

        assert!(matches!(refused, Err(HostError::LimitReached(_))));
        assert_eq!(data.get("item_gift"), Some(b"old".as_slice()));
        assert!(data.set("item_gift", Some(vec![0; PLUGIN_BYTES])).is_ok());
    }

    #[test]
    fn a_player_past_the_cap_of_all_plugins_is_refused() {
        let full = vec![0; PLUGIN_BYTES];
        let mut data = saved(&[("a", &full), ("b", &full), ("c", &full), ("gone", &full)]);

        let refused = data.set("item_gift", Some(vec![0]));
        let replaced = data.set("a", Some(vec![1; PLUGIN_BYTES - 1]));

        assert!(matches!(refused, Err(HostError::LimitReached(_))));
        assert!(replaced.is_ok());
        assert!(data.set("item_gift", Some(vec![0])).is_ok());
    }

    #[test]
    fn a_plugin_reads_and_writes_only_its_own_entry() {
        let fixtures = Fixtures::new("player-data")
            .add("first", "noop", &[], 0)
            .add("second", "noop", &[], 0);
        let (mut world, _) = world(&fixtures.load(), NOTHING);
        spawn_player(&mut world, Uid(UID)).unwrap();

        scoped(&mut world, 0, || {
            set_player_data(UID, Some(b"one".to_vec()))
        })
        .unwrap();
        let first = scoped(&mut world, 0, || player_data(UID)).unwrap();
        let second = scoped(&mut world, 1, || player_data(UID)).unwrap();

        assert_eq!(first, Some(b"one".to_vec()));
        assert_eq!(second, None);
        assert!(matches!(
            scoped(&mut world, 0, || player_data(UID + 1)),
            Err(HostError::NotFound)
        ));
    }
}
