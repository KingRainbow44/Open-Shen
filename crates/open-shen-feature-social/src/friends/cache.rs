//! The friend, asker and blacklist uids multi holds for this player, kept for local checks.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_types::Uid;

use crate::call::{FriendRecord, SocialCall, SocialRequest};
use crate::chat::contact::is_contact;

/// Runtime only: refetched from multi on every spawn and every friend list request.
#[derive(Component, Debug, Default)]
pub struct SocialCache {
    pub(crate) state: CacheState,
    /// Bumped by each local edit and push, so a record fetched at an older one is stale.
    pub(crate) generation: u64,
    pub(crate) friends: BTreeSet<Uid>,
    /// Players whose request this one has not dealt with yet.
    pub(crate) asks: BTreeSet<Uid>,
    pub(crate) blacklist: BTreeSet<Uid>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CacheState {
    #[default]
    Empty,
    Loading,
    Ready,
    Failed,
}

impl SocialCache {
    pub fn state(&self) -> CacheState {
        self.state
    }

    pub(crate) fn fill(&mut self, record: FriendRecord) {
        self.friends = record.friends.into_iter().collect();
        self.asks = record.asks.into_iter().collect();
        self.blacklist = record.blacklist.into_iter().collect();
        self.state = CacheState::Ready;
    }
}

/// The contact counts.
///
/// Anyone else only once the cache is filled.
pub fn is_friend(world: &World, player: Entity, other: Uid) -> bool {
    let cached = world.get::<SocialCache>(player);
    is_contact(world, other) || cached.is_some_and(|cache| cache.friends.contains(&other))
}

pub fn is_blocked(world: &World, player: Entity, other: Uid) -> bool {
    let cached = world.get::<SocialCache>(player);
    cached.is_some_and(|cache| cache.blacklist.contains(&other))
}

/// Read by the game to hand the match service the blacklist.
///
/// Empty until the cache is `Ready`.
pub fn blacklist(world: &World, player: Entity) -> Vec<Uid> {
    ready(world, player).map_or_else(Vec::new, |cache| cache.blacklist.iter().copied().collect())
}

/// The cache when it may refuse a request locally, else multi checks alone.
pub(crate) fn ready(world: &World, player: Entity) -> Option<&SocialCache> {
    let cache = world.get::<SocialCache>(player)?;
    (cache.state == CacheState::Ready).then_some(cache)
}

/// Runtime only, so a co-op transfer starts from an empty cache too.
pub(crate) fn on_spawned(world: &mut World, player: Entity) {
    world.entity_mut(player).insert(SocialCache::default());
    fetch(world, player, None);
}

/// A `Ready` cache stays `Ready` while the record is fetched, so local checks keep working.
pub(crate) fn fetch(world: &mut World, player: Entity, ctx: Option<HandlerCtx>) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };

    let mut cache = cache_mut(world, player);
    if cache.state != CacheState::Ready {
        cache.state = CacheState::Loading;
    }

    let request = SocialRequest::FetchRecord { generation: cache.generation };
    open_shen_ecs::prelude::request(world, SocialCall { uid, ctx, request });
}

/// A cache whose last fetch failed is fetched again on the player's next social request.
pub(crate) fn retry(world: &mut World, player: Entity) {
    let failed = world.get::<SocialCache>(player);
    if failed.is_some_and(|cache| cache.state == CacheState::Failed) {
        fetch(world, player, None);
    }
}

/// For a local edit or a push, so a record fetched before it is dropped as stale.
pub(crate) fn edit(world: &mut World, player: Entity) -> Mut<'_, SocialCache> {
    let mut cache = cache_mut(world, player);
    cache.generation += 1;

    cache
}

pub(crate) fn cache_mut(world: &mut World, player: Entity) -> Mut<'_, SocialCache> {
    if world.get::<SocialCache>(player).is_none() {
        world.entity_mut(player).insert(SocialCache::default());
    }
    world
        .get_mut::<SocialCache>(player)
        .expect("inserted above")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call::{SocialReply, on_social_reply};
    use crate::chat::contact::SERVER_CONTACT_UID;
    use crate::chat::contact::tests::{UID, world_with_player};
    use crate::testing::{calls, ctx};

    #[test]
    fn spawning_fetches_the_record_and_the_reply_fills_the_cache() {
        let (mut world, player) = world_with_player();

        on_spawned(&mut world, player);
        let [call] = calls(&mut world).try_into().unwrap();
        let record = FriendRecord {
            friends: vec![Uid(100_000_002)],
            asks: vec![Uid(100_000_003)],
            blacklist: vec![Uid(100_000_004)],
        };

        let reply = Ok(SocialReply::Record(record));
        on_social_reply(&mut world, player, None, call.request.clone(), reply);

        assert_eq!((call.uid, call.ctx.is_none()), (UID, true));
        assert_eq!(call.request, SocialRequest::FetchRecord { generation: 0 });
        let cache = world.get::<SocialCache>(player).unwrap();
        assert_eq!(cache.state(), CacheState::Ready);
        assert!(is_friend(&world, player, Uid(100_000_002)));
        assert!(cache.asks.contains(&Uid(100_000_003)));
        assert_eq!(blacklist(&world, player), [Uid(100_000_004)]);
        assert!(world.resource_mut::<Outbox>().take().is_empty());
    }

    #[test]
    fn the_contact_is_a_friend_and_a_failed_cache_blocks_nobody() {
        let (mut world, player) = world_with_player();
        on_spawned(&mut world, player);
        calls(&mut world);

        let failed = Err(open_shen_types::Retcode::SVR_ERROR);
        let fetch = SocialRequest::FetchRecord { generation: 0 };
        on_social_reply(&mut world, player, None, fetch, failed);

        assert_eq!(
            world.get::<SocialCache>(player).unwrap().state(),
            CacheState::Failed
        );
        assert!(is_friend(&world, player, SERVER_CONTACT_UID));
        assert!(!is_friend(&world, player, Uid(100_000_002)));
        assert!(blacklist(&world, player).is_empty());
        assert!(ready(&world, player).is_none());
    }

    #[test]
    fn a_failed_spawn_fetch_is_retried_on_the_next_social_request() {
        let (mut world, player) = world_with_player();
        on_spawned(&mut world, player);
        let [spawn] = calls(&mut world).try_into().unwrap();
        let failed = Err(open_shen_types::Retcode::SVR_ERROR);
        on_social_reply(&mut world, player, None, spawn.request.clone(), failed);

        let other = Uid(100_000_002);
        crate::call::call(&mut world, &ctx(player), SocialRequest::Unblock { other });
        let [retry, unblock] = calls(&mut world).try_into().unwrap();

        assert_eq!(retry.request, SocialRequest::FetchRecord { generation: 0 });
        assert!(retry.ctx.is_none());
        assert_eq!(unblock.request, SocialRequest::Unblock { other });
        let cache = world.get::<SocialCache>(player).unwrap();
        assert_eq!(cache.state(), CacheState::Loading);
    }
}
