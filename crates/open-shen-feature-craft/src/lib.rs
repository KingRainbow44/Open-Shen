//! Crafting: cooking, the cooking pot's compound queues, forging with forge points, combine.

pub mod combine;
pub mod cook;
pub mod forge;
pub mod life;
mod persist;
pub mod proto;
mod roll;
#[cfg(test)]
mod testing;
mod unlock;
mod watchers;

use open_shen_ecs::prelude::*;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};

/// The game's burst ranks, which a test pins to its table.
const RANK_COOK: LoginRank = LoginRank(1300);
const RANK_FORGE: LoginRank = LoginRank(2100);
const RANK_COMBINE: LoginRank = LoginRank(4300);

pub const PLUGIN: Plugin = Plugin { name: "feature-craft", api: 1, build };

fn build(r: &mut Registrar) {
    r.add(open_shen_player_core::PLUGIN);
    r.add(open_shen_player_watcher::PLUGIN);
    r.persist(persist::COOK);
    r.persist(persist::FORGE);
    r.persist(persist::COMBINE);
    r.init_world(unlock::claim_ops);
    r.init_world(|world, _| {
        world.init_resource::<cook::CookRules>();
    });

    r.init_world(|world, _| watchers::install_refreshes(world));
    r.on_player(PlayerPhase::Spawned, forge::on_spawned);
    r.on_event::<PlayerEvent>(on_player_event);
    r.on_event::<WallClockRewound>(forge::on_clock_rewound);
    r.on_event::<WallClockRewound>(cook::compound::on_clock_rewound);
    r.on_request(cook::on_player_cook);
    r.on_request(cook::on_player_cook_args);
    r.on_request(cook::on_escoffier_cook);
    r.on_request(cook::compound::on_get_compound_data);
    r.on_request(cook::compound::on_compound_material);
    r.on_request(cook::compound::on_take_compound_output);
    r.on_request(cook::compound::on_compound_boost);
    r.on_request(combine::on_combine);
    r.on_request(forge::on_forge_start);
    r.on_request(forge::on_forge_get_queue_data);
    r.on_request(forge::on_forge_queue_manipulate);
    r.on_request(forge::on_take_all_forge_output);
    r.login_notify(RANK_COOK, notify_cook);
    r.login_notify(RANK_FORGE, forge::notify_all);
    r.login_notify(RANK_COMBINE, combine::notify_all);
}

/// Cook data, compound data, then Escoffier's week.
fn notify_cook(world: &mut World, player: Entity) {
    cook::notify_all(world, player);
    cook::compound::notify_all(world, player);
    cook::notify_week_cooks(world, player);
}

fn on_player_event(world: &mut World, event: &PlayerEvent) {
    match event.kind {
        PlayerEventKind::DailyRefresh { .. } => {
            forge::try_refresh_points(world, event.player);
            cook::on_daily_refresh(world, event.player);
        }
        PlayerEventKind::OpenStateChanged { id, .. } if id == forge::OPEN_STATE => {
            forge::try_refresh_points(world, event.player);
        }
        PlayerEventKind::ItemUsed { item, .. } => unlock::on_item_used(world, event.player, item),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn burst_ranks_match_the_game_table() {
        let burst = include_str!("../../../src/open-shen-game/src/login/burst.rs");

        for (name, rank) in [
            ("RANK_COOK", RANK_COOK),
            ("RANK_FORGE", RANK_FORGE),
            ("RANK_COMBINE", RANK_COMBINE),
        ] {
            let line = format!("pub const {name}: LoginRank = LoginRank({});", rank.0);
            assert!(burst.contains(&line), "{line}");
        }
    }
}
