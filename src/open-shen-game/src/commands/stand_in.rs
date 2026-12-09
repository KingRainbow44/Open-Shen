//! Stand-ins until the pack-backed lookup lands: no names resolve, only local players are known.

use std::sync::Arc;

use open_shen_commands::{Candidate, Lookup, LookupCx, LookupKey, OnlinePlayer, Players, Resolved};
use open_shen_types::Uid;

use crate::login::LoginService;

pub(crate) struct NoNames;

impl Lookup for NoNames {
    fn resolve(&self, _: LookupKey, _: &str, _: &LookupCx<'_>) -> Resolved {
        Resolved::None { closest: Vec::new() }
    }

    fn suggest(&self, _: LookupKey, _: &str, _: &LookupCx<'_>) -> Vec<Candidate> {
        Vec::new()
    }
}

/// The players online on this game; nicknames wait for node's online table.
pub(crate) struct LocalPlayers(pub Arc<LoginService>);

impl Players for LocalPlayers {
    fn online(&self, _: &str) -> Vec<OnlinePlayer> {
        Vec::new()
    }

    fn known(&self, uid: Uid) -> bool {
        self.0.locator.get(uid).is_some()
    }
}
