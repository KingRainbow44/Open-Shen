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

/// The game's burst ranks; a test pins them to its table.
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

pub const PLUGIN: Plugin = Plugin {
    name: "feature-exploration",
    api: 1,
    build,
};

fn build(r: &mut Registrar) {
    r.add(open_shen_player_core::PLUGIN);
    r.add(open_shen_player_watcher::PLUGIN);
    r.persist(persist::BLOSSOM);
    r.persist(persist::CITY);
    r.persist(persist::EXPLORE);
    r.persist(persist::OFFERING);
    r.persist(persist::REPUTATION);
    r.persist(persist::INVESTIGATION);
    r.persist(persist::TRIBAL);
    r.persist(persist::HUNTING);
    r.persist(persist::NATLAN_BOUNTY);
    r.persist(persist::NATLAN_DONATION);
    r.persist(persist::ARANARA);
    r.persist(persist::FISHING);
    r.persist(persist::ROUTINE);
    r.persist(persist::GROUP_LINK);
    r.persist(persist::REGION_SEARCH);
    r.persist(persist::REGION_SEARCH_PENDING);
    r.persist(persist::DEATH_ZONE);
    r.persist(persist::REGIONAL_PLAY);
    r.init_world(|world, _| {
        conds::register(world);
        watchers::install_refreshes(world);
        tribal::warn_unresolved(world);
    });
    r.init_world(regional_play::claim_item_use);
    r.on_player(PlayerPhase::Spawned, investigation::on_spawned);
    r.on_player(PlayerPhase::Login, city::on_login);
    r.on_player(PlayerPhase::Login, offering::on_login);
    r.on_player(PlayerPhase::Login, blossom::on_login);
    r.on_player(PlayerPhase::Login, reputation::on_login);
    r.on_player(PlayerPhase::Login, investigation::on_login);
    r.on_player(PlayerPhase::Login, tribal::on_login);
    r.on_player(PlayerPhase::Login, hunting::on_login);
    r.on_player(PlayerPhase::Login, natlan_bounty::on_login);
    r.on_player(PlayerPhase::Login, routine::on_login);
    r.on_player(PlayerPhase::Login, group_link::on_login);
    r.on_player(PlayerPhase::Login, region_search::on_login);
    r.on_player(PlayerPhase::Login, death_zone::on_login);
    r.on_player(PlayerPhase::Leaving, hunting::on_leaving);
    r.on_player(PlayerPhase::Leaving, natlan_bounty::on_leaving);
    r.on_event::<PlayerEvent>(investigation::on_player_event);
    r.on_event::<PlayerEvent>(blossom::on_player_event);
    r.on_event::<PlayerEvent>(tribal::on_player_event);
    r.on_event::<PlayerEvent>(reputation::on_player_event);
    r.on_event::<PlayerEvent>(hunting::on_player_event);
    r.on_event::<PlayerEvent>(natlan_bounty::on_player_event);
    r.on_event::<WallClockRewound>(hunting::on_clock_rewound);
    r.on_event::<PlayerEvent>(routine::on_player_event);
    r.on_event::<PlayerEvent>(explore::on_player_event);
    r.on_event::<PlayerEvent>(offering::on_player_event);
    r.on_event::<PlayerEvent>(region_search::on_player_event);
    r.on_event::<PlayerEvent>(regional_play::on_player_event);
    r.on_event::<ParentQuestStateChanged>(request::on_parent_quest_state_changed);
    r.on_event::<WatcherProgressed>(investigation::on_watcher_progressed);
    r.on_event::<CityLevelChanged>(watchers::on_city_level_changed);
    r.on_event::<OfferingLevelChanged>(watchers::on_offering_level_changed);
    r.on_event::<OfferingLevelChanged>(regional_play::on_offering_level_changed);
    r.on_event::<BlossomProgressFinished>(watchers::on_blossom_progress_finished);
    r.on_event::<RoutineFinished>(watchers::on_routine_finished);
    r.on_event::<HuntingSettled>(watchers::on_hunting_settled);
    r.on_event::<ReputationRequestFinished>(watchers::on_reputation_request_finished);
    r.on_request(blossom::on_get_brief_info_list);
    r.on_request(city::on_levelup);
    r.on_request(offering::on_offering);
    r.on_request(offering::on_take_level_reward);
    r.on_request(offering::on_interact);
    r.on_request(explore::on_get_area_explore_point);
    r.on_request(explore::on_get_multi_area_explore_percent);
    r.on_request(reputation::on_get_info);
    r.on_request(reputation::on_get_map_info);
    r.on_request(reputation::on_take_level_reward);
    r.on_request(reputation::on_take_explore_reward);
    r.on_request(reputation::on_take_parent_quest_reward);
    r.on_request(request::on_accept);
    r.on_request(request::on_cancel);
    r.on_request(hunting::on_get_offer);
    r.on_request(hunting::on_take_offer);
    r.on_request(hunting::on_get_reward);
    r.on_request(hunting::on_give_up);
    r.on_request(natlan_bounty::on_get_offer);
    r.on_request(natlan_bounty::on_take_offer);
    r.on_request(natlan_bounty::on_give_up);
    r.on_request(natlan_bounty::on_select_difficulty);
    r.on_request(natlan_donation::on_get_info);
    r.on_request(natlan_donation::on_donate);
    r.on_request(tribal::on_get_info);
    r.on_request(tribal::on_take_level_reward);
    r.on_request(tribal::on_take_explore_reward);
    r.on_request(tribal::on_take_parent_quest_reward);
    r.on_request(tribal::on_get_city_info);
    r.on_request(tribal::on_take_total_reward);
    r.on_request(investigation::on_take_reward);
    r.on_request(investigation::on_take_target_reward);
    r.on_request(region_search::on_take_reward);
    r.on_notify(blossom::on_open_guide);
    r.on_notify(investigation::on_mark_target_monster);
    r.on_notify(investigation::on_read_daily_notify);
    r.on_notify(region_search::on_change_region);
    r.on_notify(region_search::on_get);
    r.login_notify(RANK_INVESTIGATION, investigation::notify_all);
    r.login_notify(RANK_BLOSSOM, blossom::notify_all);
    r.login_notify(RANK_HUNTING, hunting::notify_ongoing);
    r.login_notify(RANK_REPUTATION, reputation::notify_all);
    r.login_notify(RANK_OFFERING, offering::notify_all);
    r.login_notify(RANK_ROUTINE, routine::notify_all);
    r.login_notify(RANK_REGION_SEARCH, region_search::notify_all);
    r.login_notify(RANK_GROUP_LINK, group_link::notify_all);
    r.login_notify(RANK_FISHING, fishing::notify_all);
    r.login_notify(RANK_ARANARA_COLLECTION, aranara::notify_all);
    r.login_notify(RANK_TRIBE, tribal::notify_all);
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
