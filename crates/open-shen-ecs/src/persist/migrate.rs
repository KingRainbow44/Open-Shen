use std::borrow::Cow;

use super::{PartError, PersistEntry};

/// A part's payload version; the first is 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SchemaVersion(pub u16);

/// Upgrades a payload from `from` to `from + 1`.
#[derive(Clone, Copy)]
pub struct MigrationStep {
    pub from: SchemaVersion,
    pub run: fn(&[u8]) -> Result<Vec<u8>, PartError>,
}

#[derive(Debug, thiserror::Error)]
pub enum MigrateError {
    #[error("{tag}: stored schema {stored:?} is newer than {current:?}")]
    Newer {
        tag: &'static str,
        stored: SchemaVersion,
        current: SchemaVersion,
    },
    #[error("{tag}: schema {current:?} needs {expected} steps, has {found}")]
    StepCount {
        tag: &'static str,
        current: SchemaVersion,
        expected: usize,
        found: usize,
    },
    #[error("{tag}: step {expected:?} upgrades from {found:?}")]
    StepOrder {
        tag: &'static str,
        expected: SchemaVersion,
        found: SchemaVersion,
    },
    #[error("{tag}: schema version 0 is reserved")]
    ZeroVersion { tag: &'static str },
    #[error("{tag}: step from {from:?}: {source}")]
    Step {
        tag: &'static str,
        from: SchemaVersion,
        source: PartError,
    },
}

/// Runs `entry.steps` from `stored` up to `entry.schema`.
pub fn migrate<'a>(
    entry: &PersistEntry,
    stored: SchemaVersion,
    bytes: &'a [u8],
) -> Result<Cow<'a, [u8]>, MigrateError> {
    check_steps(entry)?;

    let tag = entry.tag;
    if stored.0 == 0 {
        return Err(MigrateError::ZeroVersion { tag });
    }

    if stored > entry.schema {
        return Err(MigrateError::Newer {
            tag,
            stored,
            current: entry.schema,
        });
    }

    let pending = &entry.steps[usize::from(stored.0 - 1)..];
    let mut bytes = Cow::Borrowed(bytes);
    for step in pending {
        let upgraded = (step.run)(&bytes).map_err(|source| MigrateError::Step {
            tag,
            from: step.from,
            source,
        })?;
        bytes = Cow::Owned(upgraded);
    }

    Ok(bytes)
}

/// `steps` must hold exactly `schema - 1` entries, upgrading from 1, 2, ... in order.
pub(super) fn check_steps(entry: &PersistEntry) -> Result<(), MigrateError> {
    let Some(expected) = entry.schema.0.checked_sub(1) else {
        return Err(MigrateError::ZeroVersion { tag: entry.tag });
    };
    let expected = usize::from(expected);
    if entry.steps.len() != expected {
        return Err(MigrateError::StepCount {
            tag: entry.tag,
            current: entry.schema,
            expected,
            found: entry.steps.len(),
        });
    }
    for (from, step) in (1..entry.schema.0).map(SchemaVersion).zip(entry.steps) {
        if step.from != from {
            return Err(MigrateError::StepOrder {
                tag: entry.tag,
                expected: from,
                found: step.from,
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persist::PersistScope;

    fn append(byte: u8, bytes: &[u8]) -> Vec<u8> {
        let mut upgraded = bytes.to_vec();
        upgraded.push(byte);
        upgraded
    }

    const STEPS: &[MigrationStep] = &[
        MigrationStep {
            from: SchemaVersion(1),
            run: |bytes| Ok(append(b'2', bytes)),
        },
        MigrationStep {
            from: SchemaVersion(2),
            run: |bytes| Ok(append(b'3', bytes)),
        },
    ];

    const V3: PersistEntry = PersistEntry {
        tag: "test/steps",
        scope: PersistScope::Player,
        schema: SchemaVersion(3),
        steps: STEPS,
        changed: |_| false,
        save: |_, _| Ok(()),
        load: |_, _| Ok(()),
    };

    #[test]
    fn migrate_runs_every_step_from_the_stored_version() {
        assert_eq!(&*migrate(&V3, SchemaVersion(1), b"x").unwrap(), b"x23");
        assert_eq!(&*migrate(&V3, SchemaVersion(2), b"x").unwrap(), b"x3");
    }

    #[test]
    fn migrate_borrows_when_the_stored_version_is_current() {
        let bytes = b"current";
        let migrated = migrate(&V3, SchemaVersion(3), bytes).unwrap();
        assert!(matches!(migrated, Cow::Borrowed(borrowed) if borrowed == bytes));
    }

    #[test]
    fn a_newer_stored_version_is_refused() {
        assert!(matches!(
            migrate(&V3, SchemaVersion(4), b"x"),
            Err(MigrateError::Newer {
                tag: "test/steps",
                stored: SchemaVersion(4),
                current: SchemaVersion(3),
            })
        ));
    }

    #[test]
    fn a_stored_version_zero_is_refused() {
        assert!(matches!(
            migrate(&V3, SchemaVersion(0), b"x"),
            Err(MigrateError::ZeroVersion { tag: "test/steps" })
        ));
    }

    #[test]
    fn a_failing_step_names_its_tag_and_version() {
        const FAILING: PersistEntry = PersistEntry {
            steps: &[
                STEPS[0],
                MigrationStep {
                    from: SchemaVersion(2),
                    run: |_| Err(PartError::Invalid("bad v2 payload")),
                },
            ],
            ..V3
        };
        assert!(matches!(
            migrate(&FAILING, SchemaVersion(1), b"x"),
            Err(MigrateError::Step {
                tag: "test/steps",
                from: SchemaVersion(2),
                source: PartError::Invalid("bad v2 payload"),
            })
        ));
    }
}
