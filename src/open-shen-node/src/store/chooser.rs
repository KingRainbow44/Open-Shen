use open_shen_transport::{ServerId, ServerState};

use crate::store::registry::ServerRegistry;

/// Least `current + optimistic` among live games under their max, ties to the lowest id.
pub(crate) fn choose(servers: &ServerRegistry) -> Option<ServerId> {
    servers
        .games()
        .filter(|game| game.state == ServerState::Live)
        .map(|game| (game.load.current.saturating_add(game.optimistic), game))
        .filter(|(load, game)| game.load.max == 0 || *load < game.load.max)
        .min_by_key(|(load, game)| (*load, game.identity.id))
        .map(|(_, game)| game.identity.id)
}

#[cfg(test)]
mod tests {
    use open_shen_transport::{Load, ServerState, ServiceKind};
    use open_shen_types::Uid;
    use tokio::time::Instant;

    use super::*;
    use crate::store::NodeStore;
    use crate::store::online::LoginIntent;
    use crate::store::testing::*;

    fn game(store: &mut NodeStore, id: u32, load: Load, state: ServerState) {
        let now = Instant::now();
        let game = add_game(store, id, now);
        store.heartbeat(&sender(&game), load, state, now);
    }

    fn load(current: u32, max: u32) -> Load {
        Load { current, max }
    }

    #[test]
    fn chooser_picks_the_least_loaded_game_server() {
        let mut store = serving(Instant::now());
        game(&mut store, 1, load(30, 0), ServerState::Live);
        game(&mut store, 2, load(10, 0), ServerState::Live);
        game(&mut store, 3, load(20, 0), ServerState::Live);

        assert_eq!(choose(&store.servers), Some(sid(2)));
    }

    #[test]
    fn optimistic_load_spreads_a_login_burst_across_servers() {
        let now = Instant::now();
        let mut store = serving(now);
        game(&mut store, 1, load(5, 0), ServerState::Live);
        game(&mut store, 2, load(5, 0), ServerState::Live);

        let games: Vec<ServerId> = (1..=4)
            .map(|uid| {
                let intent = LoginIntent::Fresh;
                store
                    .login_begin(GATE, uid, Uid(uid), intent, now)
                    .unwrap()
                    .game
            })
            .collect();

        assert_eq!(games, [sid(1), sid(2), sid(1), sid(2)]);
    }

    #[test]
    fn heartbeat_resets_the_optimistic_load() {
        let now = Instant::now();
        let mut store = serving(now);
        let first = add_game(&mut store, 1, now);
        game(&mut store, 2, load(1, 0), ServerState::Live);
        store.servers.add_optimistic(sid(1), 5);
        assert_eq!(choose(&store.servers), Some(sid(2)));

        store.heartbeat(&sender(&first), load(0, 0), ServerState::Live, now);

        assert_eq!(choose(&store.servers), Some(sid(1)));
    }

    #[test]
    fn draining_server_is_never_chosen() {
        let mut store = serving(Instant::now());
        game(&mut store, 1, load(0, 0), ServerState::Draining);
        game(&mut store, 2, load(50, 0), ServerState::Live);

        assert_eq!(choose(&store.servers), Some(sid(2)));
    }

    #[test]
    fn server_at_its_max_load_is_never_chosen() {
        let mut store = serving(Instant::now());
        game(&mut store, 1, load(10, 10), ServerState::Live);
        game(&mut store, 2, load(9, 10), ServerState::Live);
        assert_eq!(choose(&store.servers), Some(sid(2)));

        store.servers.add_optimistic(sid(2), 1);

        assert_eq!(choose(&store.servers), None);
    }

    #[test]
    fn ties_go_to_the_lowest_server_id() {
        let mut store = serving(Instant::now());
        game(&mut store, 3, load(4, 0), ServerState::Live);
        game(&mut store, 1, load(4, 0), ServerState::Live);
        game(&mut store, 2, load(4, 0), ServerState::Live);

        assert_eq!(choose(&store.servers), Some(sid(1)));
    }

    #[test]
    fn no_live_game_server_means_no_choice() {
        let now = Instant::now();
        let mut store = serving(now);
        assert_eq!(choose(&store.servers), None);
        let gate = identity(ServiceKind::Gate, 1);
        store.register(gate, Vec::new(), Vec::new(), now);
        game(&mut store, 2, load(0, 0), ServerState::Draining);

        assert_eq!(choose(&store.servers), None);
    }
}
