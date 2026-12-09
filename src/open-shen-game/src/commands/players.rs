//! The players this game hosts, as the `player` argument resolves and completes them.

use std::collections::HashMap;
use std::time::Duration;

use open_shen_commands::{OnlinePlayer, Players};
use open_shen_ecs::prelude::PlayerIndex;
use open_shen_player_core::basic::profile::Profile;
use open_shen_types::Uid;
use tokio::task::JoinSet;
use tokio::time::timeout;
use tracing::debug;

use crate::runtime::{RuntimeEnv, WorldCx, WorldHandle};

/// A world busy past this leaves its players out, so one slow world stalls no other line.
const WORLD_DEADLINE: Duration = Duration::from_millis(500);

/// A snapshot: a player who logs in after it was taken isn't in it.
pub struct LocalPlayers(Vec<OnlinePlayer>);

impl LocalPlayers {
    pub fn new(players: Vec<OnlinePlayer>) -> Self {
        Self(players)
    }

    /// Reads each hosted player's nickname from its world, every world at once.
    pub async fn gather(env: &RuntimeEnv) -> Self {
        let mut worlds: HashMap<_, WorldHandle> = HashMap::new();
        for uid in env.login.locator.uids() {
            if let Some(world) = env.login.locator.world_of(uid) {
                worlds.entry(world.id()).or_insert(world);
            }
        }

        let mut calls = JoinSet::new();
        for world in worlds.into_values() {
            calls.spawn(async move {
                match timeout(WORLD_DEADLINE, world.run(nicknames)).await {
                    Ok(Ok(found)) => found,
                    Ok(Err(error)) => {
                        debug!("listing the players of a world failed: {error}");
                        Vec::new()
                    }
                    Err(_) => {
                        debug!("a world took too long to list its players");
                        Vec::new()
                    }
                }
            });
        }

        let mut players: Vec<OnlinePlayer> = calls.join_all().await.concat();
        players.sort_by_key(|player| player.uid);

        Self(players)
    }
}

impl Players for LocalPlayers {
    fn online(&self, prefix: &str) -> Vec<OnlinePlayer> {
        let prefix = prefix.to_lowercase();
        self.0
            .iter()
            .filter(|player| player.nickname.to_lowercase().starts_with(&prefix))
            .cloned()
            .collect()
    }

    /// Hosted here only: another game's player needs `@<uid>`.
    fn known(&self, uid: Uid) -> bool {
        self.0.iter().any(|player| player.uid == uid)
    }
}

/// A player still logging in has no `Profile` yet, so no nickname to complete.
fn nicknames(cx: &mut WorldCx<'_>) -> Vec<OnlinePlayer> {
    let world = &*cx.world;
    let index = world.resource::<PlayerIndex>();

    index
        .iter()
        .filter_map(|(uid, player)| {
            let profile = world.get::<Profile>(player)?;
            Some(OnlinePlayer { uid, nickname: profile.nickname.as_str().into() })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(uid: u32, nickname: &str) -> OnlinePlayer {
        OnlinePlayer { uid: Uid(uid), nickname: nickname.into() }
    }

    #[test]
    fn online_players_match_a_nickname_prefix_in_any_case() {
        let players = LocalPlayers::new(vec![player(1, "Lumine"), player(2, "Paimon")]);

        assert_eq!(players.online("LU"), [player(1, "Lumine")]);
        assert_eq!(players.online("").len(), 2);
        assert!(players.online("x").is_empty());
    }

    #[test]
    fn only_a_hosted_uid_is_known() {
        let players = LocalPlayers::new(vec![player(1, "Lumine")]);

        assert!(players.known(Uid(1)));
        assert!(!players.known(Uid(2)));
    }
}
