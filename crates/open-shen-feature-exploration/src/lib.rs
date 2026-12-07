//! Open-world exploration, player side: statues, blossoms, offerings, reputation, the handbook.

pub mod aranara;
pub mod blossom;
pub mod city;
mod conds;
mod daily;
pub mod death_zone;
pub mod death_zone_play;
pub mod events;
pub mod explore;
pub mod fishing;
pub mod group_link;
pub mod groups;
pub mod hunting;
pub mod investigation;
pub mod michiae_play;
pub mod natlan_bounty;
pub mod natlan_donation;
pub mod offering;
mod open_state;
pub mod pari;
mod persist;
pub mod proto;
pub mod region_search;
pub mod regional_play;
pub mod reputation;
pub mod request;
mod reward;
pub mod routine;
#[cfg(test)]
mod testing;
pub mod tribal;
mod watchers;

use open_shen_ecs::prelude::*;
use open_shen_player_core::event::PlayerEvent;
use open_shen_player_quest::event::ParentQuestStateChanged;
use open_shen_player_watcher::WatcherProgressed;
use open_shen_proto::Command;

use crate::events::{
    BlossomProgressFinished, CityLevelChanged, HuntingSettled, OfferingLevelChanged,
    ReputationRequestFinished, RoutineFinished,
};

/// The game's burst ranks.
///
/// A test pins them to its table.
const RANK_INVESTIGATION: LoginRank = LoginRank(2200);
const RANK_BLOSSOM: LoginRank = LoginRank(2900);
const RANK_HUNTING: LoginRank = LoginRank(3700);
const RANK_REPUTATION: LoginRank = LoginRank(3900);
const RANK_OFFERING: LoginRank = LoginRank(4400);
const RANK_ROUTINE: LoginRank = LoginRank(4600);
const RANK_REGION_SEARCH: LoginRank = LoginRank(5200);
const RANK_GROUP_LINK: LoginRank = LoginRank(5800);
const RANK_FISHING: LoginRank = LoginRank(5900);
const RANK_ARANARA_COLLECTION: LoginRank = LoginRank(6700);
const RANK_TRIBE: LoginRank = LoginRank(6900);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CityId(pub u32);

pub const PLUGIN: Plugin = Plugin { name: "feature-exploration", api: 1, build };

fn build(registrar: &mut Registrar) {
    registrar.add(open_shen_player_core::PLUGIN);
    registrar.add(open_shen_player_watcher::PLUGIN);
    registrar.persist(persist::BLOSSOM);
    registrar.persist(persist::CITY);
    registrar.persist(persist::EXPLORE);
    registrar.persist(persist::OFFERING);
    registrar.persist(persist::REPUTATION);
    registrar.persist(persist::INVESTIGATION);
    registrar.persist(persist::TRIBAL);
    registrar.persist(persist::HUNTING);
    registrar.persist(persist::NATLAN_BOUNTY);
    registrar.persist(persist::NATLAN_DONATION);
    registrar.persist(persist::ARANARA);
    registrar.persist(persist::FISHING);
    registrar.persist(persist::ROUTINE);
    registrar.persist(persist::GROUP_LINK);
    registrar.persist(persist::REGION_SEARCH);
    registrar.persist(persist::REGION_SEARCH_PENDING);
    registrar.persist(persist::DEATH_ZONE);
    registrar.persist(persist::REGIONAL_PLAY);
    registrar.init_world(|world, _| {
        conds::register(world);
        watchers::install_refreshes(world);
        tribal::warn_unresolved(world);
    });

    registrar.init_world(regional_play::claim_item_use);
    registrar.on_player(PlayerPhase::Spawned, investigation::on_spawned);
    registrar.on_player(PlayerPhase::Login, city::on_login);
    registrar.on_player(PlayerPhase::Login, offering::on_login);
    registrar.on_player(PlayerPhase::Login, blossom::on_login);
    registrar.on_player(PlayerPhase::Login, reputation::on_login);
    registrar.on_player(PlayerPhase::Login, investigation::on_login);
    registrar.on_player(PlayerPhase::Login, tribal::on_login);
    registrar.on_player(PlayerPhase::Login, hunting::on_login);
    registrar.on_player(PlayerPhase::Login, natlan_bounty::on_login);
    registrar.on_player(PlayerPhase::Login, routine::on_login);
    registrar.on_player(PlayerPhase::Login, group_link::on_login);
    registrar.on_player(PlayerPhase::Login, region_search::on_login);
    registrar.on_player(PlayerPhase::Login, death_zone::on_login);
    registrar.on_player(PlayerPhase::Leaving, hunting::on_leaving);
    registrar.on_player(PlayerPhase::Leaving, natlan_bounty::on_leaving);
    registrar.on_event::<PlayerEvent>(investigation::on_player_event);
    registrar.on_event::<PlayerEvent>(blossom::on_player_event);
    registrar.on_event::<PlayerEvent>(tribal::on_player_event);
    registrar.on_event::<PlayerEvent>(reputation::on_player_event);
    registrar.on_event::<PlayerEvent>(hunting::on_player_event);
    registrar.on_event::<PlayerEvent>(natlan_bounty::on_player_event);
    registrar.on_event::<WallClockRewound>(hunting::on_clock_rewound);
    registrar.on_event::<PlayerEvent>(routine::on_player_event);
    registrar.on_event::<PlayerEvent>(explore::on_player_event);
    registrar.on_event::<PlayerEvent>(offering::on_player_event);
    registrar.on_event::<PlayerEvent>(region_search::on_player_event);
    registrar.on_event::<PlayerEvent>(regional_play::on_player_event);
    registrar.on_event::<ParentQuestStateChanged>(request::on_parent_quest_state_changed);
    registrar.on_event::<WatcherProgressed>(investigation::on_watcher_progressed);
    registrar.on_event::<CityLevelChanged>(watchers::on_city_level_changed);
    registrar.on_event::<OfferingLevelChanged>(watchers::on_offering_level_changed);
    registrar.on_event::<OfferingLevelChanged>(regional_play::on_offering_level_changed);
    registrar.on_event::<BlossomProgressFinished>(watchers::on_blossom_progress_finished);
    registrar.on_event::<RoutineFinished>(watchers::on_routine_finished);
    registrar.on_event::<HuntingSettled>(watchers::on_hunting_settled);
    registrar.on_event::<ReputationRequestFinished>(watchers::on_reputation_request_finished);
    registrar.on_request(blossom::on_get_brief_info_list);
    registrar.on_request(city::on_levelup);
    registrar.on_request(offering::on_offering);
    registrar.on_request(offering::on_take_level_reward);
    registrar.on_request(offering::on_interact);
    registrar.on_request(explore::on_get_area_explore_point);
    registrar.on_request(explore::on_get_multi_area_explore_percent);
    registrar.on_request(reputation::on_get_info);
    registrar.on_request(reputation::on_get_map_info);
    registrar.on_request(reputation::on_take_level_reward);
    registrar.on_request(reputation::on_take_explore_reward);
    registrar.on_request(reputation::on_take_parent_quest_reward);
    registrar.on_request(request::on_accept);
    registrar.on_request(request::on_cancel);
    registrar.on_request(hunting::on_get_offer);
    registrar.on_request(hunting::on_take_offer);
    registrar.on_request(hunting::on_get_reward);
    registrar.on_request(hunting::on_give_up);
    registrar.on_request(natlan_bounty::on_get_offer);
    registrar.on_request(natlan_bounty::on_take_offer);
    registrar.on_request(natlan_bounty::on_give_up);
    registrar.on_request(natlan_bounty::on_select_difficulty);
    registrar.on_request(natlan_donation::on_get_info);
    registrar.on_request(natlan_donation::on_donate);
    registrar.on_request(tribal::on_get_info);
    registrar.on_request(tribal::on_take_level_reward);
    registrar.on_request(tribal::on_take_explore_reward);
    registrar.on_request(tribal::on_take_parent_quest_reward);
    registrar.on_request(tribal::on_get_city_info);
    registrar.on_request(tribal::on_take_total_reward);
    registrar.on_request(investigation::on_take_reward);
    registrar.on_request(investigation::on_take_target_reward);
    registrar.on_request(region_search::on_take_reward);
    registrar.on_notify(blossom::on_open_guide);
    registrar.on_notify(investigation::on_mark_target_monster);
    registrar.on_notify(investigation::on_read_daily_notify);
    registrar.on_notify(region_search::on_change_region);
    registrar.on_notify(region_search::on_get);
    registrar.login_notify(RANK_INVESTIGATION, investigation::notify_all);
    registrar.login_notify(RANK_BLOSSOM, blossom::notify_all);
    registrar.login_notify(RANK_HUNTING, hunting::notify_ongoing);
    registrar.login_notify(RANK_REPUTATION, reputation::notify_all);
    registrar.login_notify(RANK_OFFERING, offering::notify_all);
    registrar.login_notify(RANK_ROUTINE, routine::notify_all);
    registrar.login_notify(RANK_REGION_SEARCH, region_search::notify_all);
    registrar.login_notify(RANK_GROUP_LINK, group_link::notify_all);
    registrar.login_notify(RANK_FISHING, fishing::notify_all);
    registrar.login_notify(RANK_ARANARA_COLLECTION, aranara::notify_all);
    registrar.login_notify(RANK_TRIBE, tribal::notify_all);
}

pub(crate) fn send_to<M: Command>(world: &mut World, player: Entity, message: M) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    send(world, Recipient::Player(uid), message);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_burst_ranks_match_the_game_table() {
        let burst = include_str!("../../../src/open-shen-game/src/login/burst.rs");

        for (name, rank) in [
            ("RANK_INVESTIGATION", RANK_INVESTIGATION),
            ("RANK_BLOSSOM", RANK_BLOSSOM),
            ("RANK_HUNTING", RANK_HUNTING),
            ("RANK_REPUTATION", RANK_REPUTATION),
            ("RANK_OFFERING", RANK_OFFERING),
            ("RANK_ROUTINE", RANK_ROUTINE),
            ("RANK_REGION_SEARCH", RANK_REGION_SEARCH),
            ("RANK_GROUP_LINK", RANK_GROUP_LINK),
            ("RANK_FISHING", RANK_FISHING),
            ("RANK_ARANARA_COLLECTION", RANK_ARANARA_COLLECTION),
            ("RANK_TRIBE", RANK_TRIBE),
        ] {
            let line = format!("pub const {name}: LoginRank = LoginRank({});", rank.0);
            assert!(burst.contains(&line), "{line}");
        }
    }
}
