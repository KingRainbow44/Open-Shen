//! Limited-time activities, player side.

pub mod activities;
pub mod activity_drop;
pub mod avatar;
pub mod calendar;
pub mod commands;
pub mod cond;
pub mod dungeon_context;
pub mod event;
mod handlers;
pub mod ids;
pub mod index;
pub mod info;
pub mod kind;
pub mod play;
pub mod progress;
pub mod proto;
pub mod quest;
pub mod record;
mod sale;
mod save;
#[cfg(test)]
mod testing;
pub mod world;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::avatar::expedition::ExpeditionPathAvatars;
use open_shen_player_core::basic::cond::{CondKind, register_cond};
use open_shen_player_core::event::PlayerEvent;
use open_shen_player_core::item::{
    AsterCurrencyCheck, AsterCurrencySpend, RoguelikeCoinGrant, RoguelikeCoinSpend, SlabTokenCheck,
    SlabTokenSpend, VintageCoinCheck, WeaponSaleRatio,
};
use open_shen_player_quest::event::{
    BargainFinished, ParentQuestStateChanged, QuestGlobalVarChanged, QuestStateChanged,
    TalkFinished,
};
use open_shen_proto::Command;
use open_shen_proto::game::Retcode;
use open_shen_types::SceneId;

pub use activities::op::{OpBonus, OpBonusSource, over_double_limit, pick_op_bonus, use_op_bonus};
pub use activities::vintage::booth::{BoothDecoration, decorate_booth};
pub use activities::vintage::market::{SendVintageDividend, receive_dividend};
pub use calendar::{
    ActivityCalendar, ActivityEntry, RawActivityEntry, apply_calendar, schedule_day_index,
};
pub use cond::set_cond_state;
pub use dungeon_context::{ActivityDungeon, DungeonStart};
pub use event::{
    ActivityCondChanged, ActivityPlaySettled, ActivitySettled, ActivityStarted,
    ActivityTriggerFailed, ActivityTriggerUpdated, ExhibitionAccumulated,
    IrodoriFlowerThemeFinished, IrodoriPoetryFilled, IrodoriPoetryMinReached,
};
pub use ids::{ActivityCondId, ActivityId, ActivityScheduleId, ExhibitionId, ExhibitionSeriesId};
pub use kind::{ActivityKind, ActivityKinds};
pub use play::{PlayOutcome, PlaySettle, PlaySource, StartGallery, on_play_settled};
pub use record::CondActive;
pub use save::ACTIVITIES;
pub use world::ability_group::{AbilityGroupChange, ChangeActivityAbilityGroups};

use crate::index::ActivityIndex;

/// `[game.activity]`, inserted by the game.
///
/// A world without it runs the default.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActivityRules {
    /// 7.2 compatibility, looser than the data: the server reports plots behind retired pages.
    pub retired_page_stand_in: bool,
    /// A bonus activity opens only in its `BonusActivitySchedule` window.
    pub bonus_activity_windows: bool,
}

/// On: the 7.2 client cannot open those pages, so their quests stall without the stand-in.
impl Default for ActivityRules {
    fn default() -> Self {
        Self {
            retired_page_stand_in: true,
            bonus_activity_windows: false,
        }
    }
}

pub const PLUGIN: Plugin = Plugin { name: "feature-activity", api: 1, build };

/// The default world main scene id, the big world.
pub(crate) const MAIN_WORLD_SCENE: SceneId = SceneId(3);

/// Login burst rank, pinned to the rank table by a test.
const RANK_ACTIVITY: LoginRank = LoginRank(2300);

fn build(r: &mut Registrar) {
    r.add(open_shen_player_watcher::PLUGIN);
    r.persist(ACTIVITIES);
    r.persist(progress::exhibition::EXHIBITIONS);
    r.persist(activities::ley_line::LEY_LINE_CLEARS);
    r.init_world(init);
    r.on_player(PlayerPhase::Spawned, calendar::lifecycle::on_spawned);
    r.on_player(PlayerPhase::Spawned, activities::ley_line::migrate_clears);
    r.on_player(PlayerPhase::Spawned, activities::ley_line::watch_season);
    r.on_player(PlayerPhase::Login, calendar::lifecycle::on_login);
    r.on_player(PlayerPhase::Leaving, activities::ley_line::on_leaving);
    r.on_event::<PlayerEvent>(calendar::lifecycle::on_player_event);
    r.on_event::<PlayerEvent>(activities::vintage::booth::on_player_event);
    r.on_event::<PlayerEvent>(activities::vintage::market::on_player_event);
    r.on_event::<PlayerEvent>(activities::treasure_map::on_player_event);
    r.on_event::<PlayerEvent>(activities::chess::on_player_event);
    r.on_event::<PlayerEvent>(activities::channeller_slab::loop_dungeon::on_player_event);
    r.on_event::<PlayerEvent>(activities::fleur_fair::on_player_event);
    r.on_event::<PlayerEvent>(activities::aster::on_player_event);
    r.on_event::<PlayerEvent>(info::coin::on_player_event);
    r.on_event::<QuestStateChanged>(calendar::lifecycle::on_quest_state_changed);
    r.react(|schedule| {
        schedule.add_systems(calendar::lifecycle::recheck_after_quests.in_set(Phase::Feature));
    });

    r.on_event::<QuestGlobalVarChanged>(calendar::lifecycle::on_quest_global_var_changed);
    r.on_event(progress::watcher::on_progressed);
    r.on_event(activities::delivery::on_progressed);
    r.on_event(activities::water_spirit::on_scene_play_opened);
    r.on_event::<TalkFinished>(activities::aster::on_talk_finished);
    r.on_event::<TalkFinished>(quest::retired_page::on_talk_finished);
    r.on_event::<TalkFinished>(activities::salesman_mp::on_talk_finished);
    r.on_event::<TalkFinished>(activities::vintage::market::on_talk_finished);
    r.on_event::<QuestStateChanged>(activities::bartender::on_quest_state_changed);
    r.on_event::<QuestStateChanged>(activities::delivery::on_quest_state_changed);
    r.on_event::<BargainFinished>(activities::vintage::market::on_bargain_finished);
    r.on_event::<ParentQuestStateChanged>(activities::bartender::on_parent_quest);
    r.on_event::<ParentQuestStateChanged>(activities::vintage::market::on_parent_quest);
    r.on_event::<ParentQuestStateChanged>(activities::delivery::on_parent_quest);
    r.on_event::<WallClockShifted>(activities::ley_line::on_clock_shifted);
    r.on_notify(handlers::on_get_activity_info);
    r.on_request(handlers::on_get_activity_schedule);
    r.on_request(handlers::on_take_watcher_reward);
    r.on_request(handlers::on_take_watcher_reward_batch);
    r.on_request(handlers::on_take_beyond_watcher_reward);
    r.on_request(handlers::on_take_beyond_watcher_reward_batch);
    r.on_request(handlers::on_take_score_reward);
    r.on_request(handlers::on_take_all_score_reward);
    r.on_request(handlers::on_banner_clear);
    r.on_request(handlers::on_select_avatar_card);
    r.on_request(activities::ley_line::on_set_reliquary);
    r.on_request(activities::ley_line::pages::on_resident_info);
    r.on_request(activities::ley_line::pages::on_popular_avatars);
    r.on_request(activities::ley_line::pages::on_friend_data);
    r.on_request(activities::ley_line::pages::on_available_reliquaries);
    r.on_request(activities::rogue_diary::on_start_play);
    r.on_request(activities::roguelike::on_equip_rune);
    r.on_request(activities::roguelike::on_upgrade_shikigami);
    r.on_request(activities::fungus_fighter::on_cultivate);
    r.on_request(activities::fungus_fighter::on_rename);
    r.on_request(activities::bartender::on_cancel_order);
    r.on_request(activities::bartender::on_complete_order);
    r.on_request(activities::bartender::on_get_formula);
    r.on_request(activities::blessing::on_accept_give_pic);
    r.on_request(activities::echo_shell::on_take_reward);
    r.on_request(activities::effigy::on_select_condition);
    r.on_request(activities::effigy::on_take_first_pass_reward);
    r.on_request(activities::effigy_v2::on_choose_skill);
    r.on_request(activities::fleur_fair::on_music_game_settle);
    r.on_request(activities::gacha_activity::on_take_reward);
    r.on_request(activities::gear::on_finish_play_picture);
    r.on_request(activities::lantern_rite::on_do_fireworks_reform);
    r.on_request(activities::lantern_rite::on_update_bundle_mark);
    r.on_intent(activities::graven_innocence::mark_photo_stage);
    r.on_intent(activities::lantern_rite::mark_opened_stage);
    r.on_request(activities::salesman::on_take_reward);
    r.on_request(activities::salesman_mp::on_deliver_item);
    r.on_request(activities::salesman_mp::on_get_auth_info);
    r.on_request(activities::salesman_mp::on_take_special_reward);
    r.on_request(activities::spice::on_finish_make_spice);
    r.on_request(activities::vintage::market::on_deliver);
    r.on_request(activities::vintage::store::on_start_store_play);
    r.on_request(activities::vintage::store::on_finish_store_play);
    r.on_request(activities::vintage::store::on_unlock_slot);
    r.on_request(activities::vintage::store::on_choose_strategy);
    r.on_request(activities::vintage::store::on_view_strategy);
    r.on_request(activities::channeller_slab::loop_dungeon::on_select_condition);
    r.on_request(activities::channeller_slab::loop_dungeon::on_take_first_pass_reward);
    r.on_request(activities::channeller_slab::loop_dungeon::on_take_score_reward);
    r.on_request(activities::channeller_slab::buff::on_wear);
    r.on_request(activities::channeller_slab::buff::on_takeoff);
    r.on_notify(activities::channeller_slab::buff::on_save_assist);
    r.on_notify(activities::expedition::path::on_start_req);
    r.on_request(activities::expedition::path::on_recall_req);
    r.on_request(activities::expedition::path::on_take_reward_req);
    r.on_request(activities::expedition::path::on_assist_list_req);
    r.on_notify(activities::gear::on_finish_play_gear);
    r.on_notify(handlers::on_play_open_anim);
    activities::h5_activity::register(r);
    activities::h5_activity::red_point::register(r);
    activities::op::bonus::register(r);
    r.on_notify(handlers::on_set_view_mark);
    activities::op::register(r);
    activities::op::sign_in::register(r);
    handlers::stubs::register_stubs(r);
    handlers::stubs::register_tower_defense_stubs(r);
    r.login_notify(RANK_ACTIVITY, handlers::notify_schedule);
    r.login_notify(RANK_ACTIVITY, activities::ley_line::notify_page_lists);
    r.login_notify(RANK_ACTIVITY, calendar::lifecycle::notify_login_banners);

    for command in commands::all() {
        r.command(command);
    }
}

/// No entry opens until the game applies the calendar.
fn init(world: &mut World, init: &WorldInit) {
    world.insert_resource(ActivityIndex::build(&init.data));

    let timer_owner = world.spawn_empty().id();
    world.insert_resource(ActivityCalendar::new(timer_owner));
    world.insert_resource(WeaponSaleRatio(sale::weapon_upgrade_ratio));
    world.insert_resource(ExpeditionPathAvatars(
        activities::expedition::path::holds_avatar,
    ));
    world.insert_resource(SlabTokenCheck(|world, player, count| {
        let checked = activities::channeller_slab::loop_dungeon::check_tokens(world, player, count);
        checked.map_err(|code| Retcode(code.0))
    }));

    world.insert_resource(SlabTokenSpend {
        check: |world, player, count| {
            let checked =
                activities::channeller_slab::loop_dungeon::check_spend(world, player, count);
            checked.map_err(|code| Retcode(code.0))
        },
        pay: activities::channeller_slab::loop_dungeon::spend_tokens,
    });

    world.insert_resource(VintageCoinCheck(activities::vintage::market::check_coins));
    world.insert_resource(AsterCurrencyCheck(|world, player, item, count| {
        let checked = activities::aster::check_currency(world, player, item, count);
        checked.map_err(|code| Retcode(code.0))
    }));

    world.insert_resource(AsterCurrencySpend {
        check: |world, player, item, count| {
            let checked = activities::aster::check_spend(world, player, item, count);
            checked.map_err(|code| Retcode(code.0))
        },
        pay: activities::aster::spend,
    });

    world.insert_resource(RoguelikeCoinSpend {
        check: |world, player, coin, count| {
            let checked = activities::roguelike::check_coin(world, player, coin, count);
            checked.map_err(|code| Retcode(code.0))
        },
        pay: activities::roguelike::spend_coin,
    });

    world.insert_resource(RoguelikeCoinGrant {
        held: activities::roguelike::held_coin,
        add: activities::roguelike::add_coin,
    });

    world.init_resource::<progress::exhibition::ExhibitionReads>();
    if !world.contains_resource::<activities::treasure_map::TreasureReads>() {
        world.insert_resource(activities::treasure_map::TreasureReads::default());
    }

    register_cond(
        world,
        CondKind::TreasureHuntV4RegionDone,
        activities::treasure_hunt_v4::region_done,
    );

    progress::watcher::install_refreshes(world);
    activities::bounce_conjuring::install_refresh(world);
    activities::irodori::install_refresh(world);
    activities::winter_camp::install_refresh(world);
}

pub(crate) fn send_to<M: Command>(world: &mut World, player: Entity, message: M) {
    // A login hook's send is truncated on a fresh login and precedes `PlayerDataNotify` on a relog.
    if world
        .get::<calendar::lifecycle::LoggingIn>(player)
        .is_some()
    {
        return;
    }

    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    send(world, Recipient::Player(uid), message);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_burst_rank_matches_the_game_table() {
        let burst = include_str!("../../../src/open-shen-game/src/login/burst.rs");
        let line = format!(
            "pub const RANK_ACTIVITY: LoginRank = LoginRank({});",
            RANK_ACTIVITY.0
        );
        assert!(burst.contains(&line), "{line}");
    }
}
