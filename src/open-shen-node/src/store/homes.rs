use open_shen_transport::ServerId;
use open_shen_types::Uid;

use crate::store::NodeStore;
use crate::store::epoch::HomeEpoch;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HomeEntry {
    pub game: ServerId,
    pub epoch: HomeEpoch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomeClaim {
    Granted(HomeEpoch),
    HostedElsewhere(ServerId),
}

impl NodeStore {
    pub fn home_claim(&mut self, game: ServerId, owner: Uid) -> HomeClaim {
        if let Some(home) = self.homes.get(&owner)
            && home.game != game
            && self.servers.is_game(home.game)
        {
            return HomeClaim::HostedElsewhere(home.game);
        }

        // A new epoch even for the holder, so a release it sent before this claim can't match.
        let epoch = self.epochs.next_home();
        self.homes.insert(owner, HomeEntry { game, epoch });

        HomeClaim::Granted(epoch)
    }

    pub fn home_release(&mut self, game: ServerId, owner: Uid, epoch: HomeEpoch) {
        if self.homes.get(&owner) == Some(&HomeEntry { game, epoch }) {
            self.homes.remove(&owner);
        }
    }

    pub fn home_locate(&self, owner: Uid) -> Option<ServerId> {
        self.homes.get(&owner).map(|home| home.game)
    }
}

#[cfg(test)]
mod tests {
    use open_shen_transport::ServiceKind;
    use tokio::time::Instant;

    use super::*;
    use crate::store::testing::*;

    #[test]
    fn first_claim_is_granted() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);

        let claim = store.home_claim(sid(1), Uid(7));

        assert!(matches!(claim, HomeClaim::Granted(_)));
        assert_eq!(store.home_locate(Uid(7)), Some(sid(1)));
    }

    #[test]
    fn a_claim_by_the_hosting_game_is_granted_at_a_new_epoch() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        let HomeClaim::Granted(first) = store.home_claim(sid(1), Uid(7)) else {
            panic!("the first claim is granted");
        };

        let again = store.home_claim(sid(1), Uid(7));
        store.home_release(sid(1), Uid(7), first);

        let HomeClaim::Granted(again) = again else {
            panic!("expected a grant, got {again:?}");
        };
        assert!(again > first);
        assert_eq!(store.home_locate(Uid(7)), Some(sid(1)));
    }

    #[test]
    fn claim_while_hosted_elsewhere_names_the_host() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        add_game(&mut store, 2, now);
        store.home_claim(sid(1), Uid(7));

        let claim = store.home_claim(sid(2), Uid(7));

        assert_eq!(claim, HomeClaim::HostedElsewhere(sid(1)));
    }

    #[test]
    fn claim_after_the_host_died_is_granted() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        add_game(&mut store, 2, now);
        let HomeClaim::Granted(old) = store.home_claim(sid(1), Uid(7)) else {
            panic!("the first claim is granted");
        };
        store.servers.remove(ServiceKind::Game, sid(1));

        let claim = store.home_claim(sid(2), Uid(7));

        let HomeClaim::Granted(new) = claim else {
            panic!("expected a grant, got {claim:?}");
        };
        assert!(new > old);
        assert_eq!(store.home_locate(Uid(7)), Some(sid(2)));
    }

    #[test]
    fn release_with_a_stale_epoch_is_ignored() {
        let now = Instant::now();
        let mut store = serving(now);
        add_game(&mut store, 1, now);
        let HomeClaim::Granted(epoch) = store.home_claim(sid(1), Uid(7)) else {
            panic!("the first claim is granted");
        };
        let stale = HomeEpoch::new(epoch.get() - 1).unwrap();

        store.home_release(sid(1), Uid(7), stale);
        store.home_release(sid(2), Uid(7), epoch);
        assert_eq!(store.home_locate(Uid(7)), Some(sid(1)));
        store.home_release(sid(1), Uid(7), epoch);

        assert_eq!(store.home_locate(Uid(7)), None);
    }
}
