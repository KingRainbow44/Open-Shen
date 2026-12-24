//! Optional modes: a pack that doesn't fit one closes that mode, never the server.

use tracing::warn;

use crate::error::PackError;
use crate::pack::PackDir;

/// `tables` when their read met no error, else empty ones, which leave `mode` closed.
///
/// The server and its pack are updated apart, so either may be the older one.
pub(crate) fn mode_or_closed<T: Default>(
    pack: &PackDir,
    mode: &str,
    tables: T,
    errors: &[PackError],
) -> T {
    let Some(first) = errors.first() else {
        return tables;
    };

    let (built_at, version) = (&pack.manifest().built_at, env!("CARGO_PKG_VERSION"));
    warn!(
        "{mode} stays closed: the resource pack built {built_at} does not fit this server. Use the \
         pack released with Open Shen {version} or a newer one ({first})"
    );

    T::default()
}
