//! Limited-time activities: the calendar copy, records, conds, watchers, scores and kinds.

pub mod ability_group;
mod activity_coin;
pub mod activity_drop;
pub mod arena_challenge;
pub mod assist;
pub mod aster;
mod avatar_selection;
pub mod bartender;
mod blessing;
mod bonus;
pub mod bounce_conjuring;
pub mod buoyant_combat;
pub mod calendar;
mod channeller_slab;
pub mod char_amusement;
pub mod chess;
pub mod coin_collect;
pub mod cond;
mod cond_exec;
pub mod crucible;
pub mod crystal_link;
mod delivery;
pub mod dig;
pub mod dungeon_context;
pub mod echo_shell;
mod effigy;
pub mod effigy_v2;
pub mod electrohercules;
pub mod event;
pub mod exhibition;
pub mod expedition;
pub mod expedition_path;
pub mod find_hilichurl;
pub mod fleur_fair;
pub mod fungus_fighter;
pub mod fungus_training;
pub mod gacha_activity;
pub mod gcg_festival;
pub mod gcg_pve;
pub mod gear;
pub mod graven_innocence;
pub mod group_bundle;
mod h5_activity;
mod handlers;
pub mod hide_and_seek;
pub mod ids;
pub mod index;
mod info;
pub mod instable_spray;
pub mod irodori;
pub mod irodori_master;
pub mod kind;
pub mod lantern_rite;
pub mod ley_line;
pub mod lifecycle;
pub mod luminance;
pub mod mechanicus;
pub mod mist_trial;
pub mod mp_play;
mod music_game;
mod op;
mod photo;
pub mod play;
pub mod play_level;
pub mod proto;
pub mod push_tips;
pub mod quest_content;
pub mod record;
mod red_point;
pub mod region_search;
mod retired_page;
pub mod rogue_diary;
pub mod rogue_diary_run;
pub mod roguelike;
pub mod roguelike_card;
pub mod roguelike_cell;
pub mod roguelike_gadget;
pub mod roguelike_run;
mod sale;
mod salesman;
mod salesman_mp;
mod save;
pub mod score;
mod sign_in;
pub mod slab_buff;
mod slab_loop;
mod spice;
mod stubs;
pub mod summer_time;
mod sumo;
#[cfg(test)]
mod testing;
mod transfer_point;
pub mod treasure_hunt_v4;
pub mod treasure_map;
pub mod treasure_seelie;
pub mod trial_avatar;
pub mod vintage;
pub mod vintage_booth;
mod vintage_camp;
pub mod vintage_hunting;
mod vintage_market;
mod vintage_store;
mod vintage_store_effect;
mod watcher;
mod water_spirit;
pub mod winter_camp;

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
use open_shen_types::SceneId;

pub use ability_group::{AbilityGroupChange, ChangeActivityAbilityGroups};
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
pub use op::{OpBonus, OpBonusSource, over_double_limit, pick_op_bonus, use_op_bonus};
pub use play::{PlayOutcome, PlaySettle, PlaySource, StartGallery, on_play_settled};
pub use record::CondActive;
pub use save::ACTIVITIES;
pub use vintage_booth::{BoothDecoration, decorate_booth};
pub use vintage_market::{SendVintageDividend, receive_dividend};

use crate::index::ActivityIndex;

/// `[game.activity]`, inserted by the game; a world without it runs the default.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActivityRules {
    /// 7.2 compatibility, looser than official: the server reports plots behind retired pages.
    pub retired_page_stand_in: bool,
    /// Stricter than official: a bonus activity opens only in its `BonusActivitySchedule` window.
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

pub const PLUGIN: Plugin = Plugin {
    name: "feature-activity",
    api: 1,
    build,
};

/// Official `getDefaultWorldMainSceneId`, the big world.
pub(crate) const MAIN_WORLD_SCENE: SceneId = SceneId(3);

/// The game's burst rank; a test pins it to its table.
const RANK_ACTIVITY: LoginRank = LoginRank(2300);

fn build(r: &mut Registrar) {
    r.add(open_shen_player_watcher::PLUGIN);
    r.persist(ACTIVITIES);
    r.persist(exhibition::EXHIBITIONS);
    r.persist(ley_line::LEY_LINE_CLEARS);
    r.init_world(init);
    r.on_player(PlayerPhase::Spawned, lifecycle::on_spawned);
    r.on_player(PlayerPhase::Spawned, ley_line::migrate_clears);
    r.on_player(PlayerPhase::Spawned, ley_line::watch_season);
    r.on_player(PlayerPhase::Login, lifecycle::on_login);
    r.on_player(PlayerPhase::Leaving, ley_line::on_leaving);
    r.on_event::<PlayerEvent>(lifecycle::on_player_event);
    r.on_event::<PlayerEvent>(vintage_booth::on_player_event);
    r.on_event::<PlayerEvent>(vintage_market::on_player_event);
    r.on_event::<PlayerEvent>(treasure_map::on_player_event);
    r.on_event::<PlayerEvent>(chess::on_player_event);
    r.on_event::<PlayerEvent>(slab_loop::on_player_event);
    r.on_event::<PlayerEvent>(fleur_fair::on_player_event);
    r.on_event::<PlayerEvent>(aster::on_player_event);
    r.on_event::<PlayerEvent>(activity_coin::on_player_event);
    r.on_event::<QuestStateChanged>(lifecycle::on_quest_state_changed);
    r.react(|schedule| {
        schedule.add_systems(lifecycle::recheck_after_quests.in_set(Phase::Feature));
    });
    r.on_event::<QuestGlobalVarChanged>(lifecycle::on_quest_global_var_changed);
    r.on_event(watcher::on_progressed);
    r.on_event(delivery::on_progressed);
    r.on_event(water_spirit::on_scene_play_opened);
    r.on_event::<TalkFinished>(aster::on_talk_finished);
    r.on_event::<TalkFinished>(retired_page::on_talk_finished);
    r.on_event::<TalkFinished>(salesman_mp::on_talk_finished);
    r.on_event::<TalkFinished>(vintage_market::on_talk_finished);
    r.on_event::<QuestStateChanged>(bartender::on_quest_state_changed);
    r.on_event::<QuestStateChanged>(delivery::on_quest_state_changed);
    r.on_event::<BargainFinished>(vintage_market::on_bargain_finished);
    r.on_event::<ParentQuestStateChanged>(bartender::on_parent_quest);
    r.on_event::<ParentQuestStateChanged>(vintage_market::on_parent_quest);
    r.on_event::<ParentQuestStateChanged>(delivery::on_parent_quest);
    r.on_event::<WallClockShifted>(ley_line::on_clock_shifted);
    r.on_notify(handlers::on_get_activity_info);
    r.on_request(handlers::on_get_activity_schedule);
    r.on_request(handlers::on_take_watcher_reward);
    r.on_request(handlers::on_take_watcher_reward_batch);
    r.on_request(handlers::on_take_score_reward);
    r.on_request(handlers::on_take_all_score_reward);
    r.on_request(handlers::on_banner_clear);
    r.on_request(handlers::on_select_avatar_card);
    r.on_request(ley_line::on_set_reliquary);
    r.on_request(rogue_diary::on_start_play);
    r.on_request(roguelike::on_equip_rune);
    r.on_request(roguelike::on_upgrade_shikigami);
    r.on_request(fungus_fighter::on_cultivate);
    r.on_request(fungus_fighter::on_rename);
    r.on_request(bartender::on_cancel_order);
    r.on_request(bartender::on_complete_order);
    r.on_request(bartender::on_get_formula);
    r.on_request(blessing::on_accept_give_pic);
    r.on_request(echo_shell::on_take_reward);
    r.on_request(effigy::on_select_condition);
    r.on_request(effigy::on_take_first_pass_reward);
    r.on_request(effigy_v2::on_choose_skill);
    r.on_request(fleur_fair::on_music_game_settle);
    r.on_request(gacha_activity::on_take_reward);
    r.on_request(gear::on_finish_play_picture);
    r.on_request(lantern_rite::on_do_fireworks_reform);
    r.on_request(lantern_rite::on_update_bundle_mark);
    r.on_intent(graven_innocence::mark_photo_stage);
    r.on_intent(lantern_rite::mark_opened_stage);
    r.on_request(salesman::on_take_reward);
    r.on_request(salesman_mp::on_deliver_item);
    r.on_request(salesman_mp::on_get_auth_info);
    r.on_request(salesman_mp::on_take_special_reward);
    r.on_request(spice::on_finish_make_spice);
    r.on_request(vintage_market::on_deliver);
    r.on_request(vintage_store::on_start_store_play);
    r.on_request(vintage_store::on_finish_store_play);
    r.on_request(vintage_store::on_unlock_slot);
    r.on_request(vintage_store::on_choose_strategy);
    r.on_request(vintage_store::on_view_strategy);
    r.on_request(slab_loop::on_select_condition);
    r.on_request(slab_loop::on_take_first_pass_reward);
    r.on_request(slab_loop::on_take_score_reward);
    r.on_request(slab_buff::on_wear);
    r.on_request(slab_buff::on_takeoff);
    r.on_notify(slab_buff::on_save_assist);
    r.on_notify(expedition_path::on_start_req);
    r.on_request(expedition_path::on_recall_req);
    r.on_request(expedition_path::on_take_reward_req);
    r.on_request(expedition_path::on_assist_list_req);
    r.on_notify(gear::on_finish_play_gear);
    r.on_notify(handlers::on_play_open_anim);
    h5_activity::register(r);
    red_point::register(r);
    bonus::register(r);
    op::register(r);
    sign_in::register(r);
    stubs::register_stubs(r);
    r.login_notify(RANK_ACTIVITY, handlers::notify_schedule);
    r.login_notify(RANK_ACTIVITY, ley_line::notify_page_lists);
    r.login_notify(RANK_ACTIVITY, lifecycle::notify_login_banners);
}

/// No entry opens until the game applies the calendar.
fn init(world: &mut World, init: &WorldInit) {
    world.insert_resource(ActivityIndex::build(&init.data));
    let timer_owner = world.spawn_empty().id();
    world.insert_resource(ActivityCalendar::new(timer_owner));
    world.insert_resource(WeaponSaleRatio(sale::weapon_upgrade_ratio));
    world.insert_resource(ExpeditionPathAvatars(expedition_path::holds_avatar));
    world.insert_resource(SlabTokenCheck(|world, player, count| {
        let checked = slab_loop::check_tokens(world, player, count);
        checked.map_err(|code| open_shen_proto::game::Retcode(code.0))
    }));
    world.insert_resource(SlabTokenSpend {
        check: |world, player, count| {
            let checked = slab_loop::check_spend(world, player, count);
            checked.map_err(|code| open_shen_proto::game::Retcode(code.0))
        },
        pay: slab_loop::spend_tokens,
    });
    world.insert_resource(VintageCoinCheck(vintage_market::check_coins));
    world.insert_resource(AsterCurrencyCheck(|world, player, item, count| {
        let checked = aster::check_currency(world, player, item, count);
        checked.map_err(|code| open_shen_proto::game::Retcode(code.0))
    }));
    world.insert_resource(AsterCurrencySpend {
        check: |world, player, item, count| {
            let checked = aster::check_spend(world, player, item, count);
            checked.map_err(|code| open_shen_proto::game::Retcode(code.0))
        },
        pay: aster::spend,
    });
    world.insert_resource(RoguelikeCoinSpend {
        check: |world, player, coin, count| {
            let checked = roguelike::check_coin(world, player, coin, count);
            checked.map_err(|code| open_shen_proto::game::Retcode(code.0))
        },
        pay: roguelike::spend_coin,
    });
    world.insert_resource(RoguelikeCoinGrant {
        held: roguelike::held_coin,
        add: roguelike::add_coin,
    });
    world.init_resource::<exhibition::ExhibitionReads>();
    if !world.contains_resource::<treasure_map::TreasureReads>() {
        world.insert_resource(treasure_map::TreasureReads::default());
    }

    register_cond(
        world,
        CondKind::TreasureHuntV4RegionDone,
        treasure_hunt_v4::region_done,
    );

    watcher::install_refreshes(world);
    bounce_conjuring::install_refresh(world);
    irodori::install_refresh(world);
    winter_camp::install_refresh(world);
}

pub(crate) fn send_to<M: Command>(world: &mut World, player: Entity, message: M) {
    // A login hook's send is truncated on a fresh login and precedes `PlayerDataNotify` on a relog.
    if world.get::<lifecycle::LoggingIn>(player).is_some() {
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
