use std::collections::BTreeMap;
use std::sync::Arc;

use super::SchemaVersion;
use crate::prelude::*;

/// One root's parts, keyed by tag string.
///
/// Mapped to `PlayerData` and back.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SaveEnvelope {
    pub components: BTreeMap<String, StoredBlob>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StoredBlob {
    pub schema: SchemaVersion,
    pub data: Arc<[u8]>,
}

/// Blobs this server does not decode: unknown tags, and `WorldOwner` tags while a guest.
#[derive(Component, Clone, Debug, Default)]
pub struct PreservedComponents(pub BTreeMap<String, StoredBlob>);
