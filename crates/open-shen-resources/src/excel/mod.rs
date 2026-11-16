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
