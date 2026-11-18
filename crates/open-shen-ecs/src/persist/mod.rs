//! Per-tag save and load functions, dirty tracking, restoring roots and moving players.

mod envelope;
mod load;
mod migrate;
mod moving;
mod save;
mod tag;
#[cfg(test)]
pub(crate) mod test_entries;

use std::collections::HashMap;

use open_shen_types::{Guid, Uid};

pub use envelope::{PreservedComponents, SaveEnvelope, StoredBlob};
pub use load::{LinkSlot, LoadCx, WorldRole, restore_into, restore_player};
pub use migrate::{MigrateError, MigrationStep, SchemaVersion, migrate};
pub use moving::extract_player;
pub(crate) use moving::player_entity;
pub(crate) use save::clamp_save_cursors;
pub use save::{
    DirtyCx, SaveCursor, SaveCx, SaveNeed, SaveOutcome, changed_on_entities, changed_on_objects,
    changed_on_root, mark_dirty, needs_save, snapshot,
};
pub use tag::{PersistScope, check_tag};

use crate::prelude::*;

#[derive(Clone, Copy)]
pub struct PersistEntry {
    /// 015's grammar, `"<crate>/<component>"`; never changes once released.
    pub tag: &'static str,
    pub scope: PersistScope,
    pub schema: SchemaVersion,
    pub steps: &'static [MigrationStep],
    /// What this entry writes changed since the last snapshot; only `changed_on_*` see removals.
    pub changed: fn(&DirtyCx) -> bool,
    pub save: fn(&SaveCx, &mut Vec<u8>) -> Result<(), PartError>,
    /// Empty bytes without a blob; may rerun on a fresh root, so it writes only under the root.
    pub load: fn(&mut LoadCx, &[u8]) -> Result<(), PartError>,
}

#[derive(Debug, thiserror::Error)]
pub enum PartError {
    #[error("decode: {0}")]
    Decode(#[from] open_shen_proto::DecodeError),
    #[error("guid {0} is not owned by this root")]
    ForeignObject(Guid),
    #[error("{0} has no saved identity")]
    Unsaved(Entity),
    #[error("invalid: {0}")]
    Invalid(&'static str),
}

#[derive(Debug, thiserror::Error)]
pub enum PersistRegistryError {
    #[error("{0} is registered twice")]
    DuplicateTag(&'static str),
    #[error("{0} is not <crate>/<component> (015)")]
    BadTag(&'static str),
    #[error(transparent)]
    Migrations(#[from] MigrateError),
}

#[derive(Debug, thiserror::Error)]
pub enum PersistError {
    #[error("uid {0} is already in this world")]
    AlreadyOnline(Uid),
    #[error("no player {0} in this world")]
    NoSuchPlayer(Uid),
    #[error(transparent)]
    Migrate(#[from] MigrateError),
    #[error("{tag}: {source}")]
    Part {
        tag: &'static str,
        source: PartError,
    },
    #[error("{0:?} has no SaveCursor; it was never restored")]
    NoCursor(Entity),
    #[error("{0:?} roots are restored with restore_player")]
    PlayerScope(PersistScope),
    #[error("{0:?} already has a SaveCursor")]
    AlreadyRestored(Entity),
    #[error(transparent)]
    Id(#[from] IdError),
    #[error("{player:?} stays in the world after its Leaving hooks: {source}")]
    LeaveAborted {
        player: Entity,
        source: Box<PersistError>,
    },
}

/// Every registered entry, sorted by tag.
#[derive(Default)]
pub struct PersistRegistry {
    entries: Vec<PersistEntry>,
    by_tag: HashMap<&'static str, usize>,
}

impl PersistRegistry {
    /// Checks every tag's grammar and uniqueness and every entry's migration steps.
    pub(crate) fn new(mut entries: Vec<PersistEntry>) -> Result<Self, PersistRegistryError> {
        entries.sort_by_key(|entry| entry.tag);
        let mut by_tag = HashMap::with_capacity(entries.len());
        for (index, entry) in entries.iter().enumerate() {
            if !check_tag(entry.tag) {
                return Err(PersistRegistryError::BadTag(entry.tag));
            }
            if by_tag.insert(entry.tag, index).is_some() {
                return Err(PersistRegistryError::DuplicateTag(entry.tag));
            }
            migrate::check_steps(entry)?;
        }
        Ok(Self { entries, by_tag })
    }

    pub fn get(&self, tag: &str) -> Option<&PersistEntry> {
        self.by_tag.get(tag).map(|index| &self.entries[*index])
    }

    /// Entries of `scope` in byte order of the tag string.
    pub fn in_scope(&self, scope: PersistScope) -> impl Iterator<Item = &PersistEntry> {
        self.entries
            .iter()
            .filter(move |entry| entry.scope == scope)
    }

    fn in_scopes<'a>(
        &'a self,
        scopes: &'a [PersistScope],
    ) -> impl Iterator<Item = &'a PersistEntry> {
        self.entries
            .iter()
            .filter(|entry| scopes.contains(&entry.scope))
    }
}

#[cfg(test)]
mod tests {
    use super::test_entries::{BAG, LEVEL};
    use super::*;
    use crate::plugin::{Registrar, RegistryError};

    fn finish(entries: &[PersistEntry]) -> Result<(), RegistryError> {
        let mut registrar = Registrar::new();
        for entry in entries {
            registrar.persist(*entry);
        }
        registrar.finish().map(|_| ())
    }

    fn tagged(tag: &'static str, scope: PersistScope) -> PersistEntry {
        PersistEntry {
            tag,
            scope,
            ..LEVEL
        }
    }

    #[test]
    fn registering_a_tag_twice_fails_finish() {
        assert!(matches!(
            finish(&[LEVEL, BAG, LEVEL]),
            Err(RegistryError::Persist(PersistRegistryError::DuplicateTag(
                "test/level"
            )))
        ));
    }

    #[test]
    fn finish_reports_a_step_count_mismatch() {
        let v2_without_steps = PersistEntry {
            schema: SchemaVersion(2),
            ..LEVEL
        };
        assert!(matches!(
            finish(&[v2_without_steps]),
            Err(RegistryError::Persist(PersistRegistryError::Migrations(
                MigrateError::StepCount {
                    tag: "test/level",
                    expected: 1,
                    found: 0,
                    ..
                }
            )))
        ));

        let v0 = PersistEntry {
            schema: SchemaVersion(0),
            ..LEVEL
        };
        assert!(matches!(
            finish(&[v0]),
            Err(RegistryError::Persist(PersistRegistryError::Migrations(
                MigrateError::ZeroVersion { tag: "test/level" }
            )))
        ));
    }

    #[test]
    fn finish_rejects_steps_out_of_order() {
        const fn step(from: u16) -> MigrationStep {
            MigrationStep {
                from: SchemaVersion(from),
                run: |bytes| Ok(bytes.to_vec()),
            }
        }
        const SWAPPED: PersistEntry = PersistEntry {
            schema: SchemaVersion(3),
            steps: &[step(2), step(1)],
            ..LEVEL
        };
        assert!(matches!(
            finish(&[SWAPPED]),
            Err(RegistryError::Persist(PersistRegistryError::Migrations(
                MigrateError::StepOrder {
                    tag: "test/level",
                    expected: SchemaVersion(1),
                    found: SchemaVersion(2),
                }
            )))
        ));
    }

    #[test]
    fn finish_rejects_a_tag_outside_the_grammar() {
        for tag in [
            "player-core",
            "player-core/",
            "/avatars",
            "Player-core/avatars",
            "player_core/avatars",
            "player-core/avatars/extra",
            "player--core/avatars",
            "-player/avatars",
            "player-core/avatars-",
            "player-core/scene progress",
            "",
        ] {
            assert!(
                matches!(
                    finish(&[tagged(tag, PersistScope::Player)]),
                    Err(RegistryError::Persist(PersistRegistryError::BadTag(bad))) if bad == tag
                ),
                "{tag:?} passed the grammar"
            );
        }
        for tag in [
            "player-core/avatars",
            "game/offline-op-cursor",
            "feature-gcg/decks",
        ] {
            assert!(check_tag(tag), "{tag:?} failed the grammar");
        }
    }

    #[test]
    fn entries_in_scope_come_in_tag_byte_order() {
        let registry = PersistRegistry::new(vec![
            tagged("player/b", PersistScope::Player),
            tagged("player/a-x", PersistScope::Player),
            tagged("player/a", PersistScope::WorldOwner),
            tagged("player-core/z", PersistScope::Player),
            tagged("player/a-a", PersistScope::Player),
        ])
        .unwrap();
        let tags: Vec<_> = registry
            .in_scope(PersistScope::Player)
            .map(|entry| entry.tag)
            .collect();
        assert_eq!(
            tags,
            ["player-core/z", "player/a-a", "player/a-x", "player/b"]
        );
        assert_eq!(
            registry.get("player/a").map(|entry| entry.scope),
            Some(PersistScope::WorldOwner)
        );
        assert!(registry.get("player/c").is_none());
    }
}
