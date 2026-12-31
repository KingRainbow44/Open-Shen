//! Exploration glue: explore points from the world, where the handbook's enemies are.

pub(crate) mod fishing;
pub(super) mod hunting;
pub(super) mod magnet;
pub(super) mod material_hint;
pub(super) mod pari;
pub(super) mod snezhnaya;

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use open_shen_ecs::prelude::*;
#[cfg(feature = "feature-activity")]
use open_shen_feature_activity::activities::winter_camp::{
    WinterCampReads, battle_challenge_succeeded, opening_winter_camp,
};
#[cfg(feature = "feature-activity")]
use open_shen_feature_activity::world::group_bundle::{
    ActivateGroupBundle, BundleTold, GroupBundleReads, RegisterGroupBundle, ShowGroupBundleMark,
    UnregisterActivityBundles, UnregisterGroupBundle,
};
#[cfg(feature = "feature-activity")]
use open_shen_feature_activity::world::region_search::{
    CloseRegionSearch, OpenRegionSearch, RegionSearchFinishReads,
};
#[cfg(feature = "feature-activity")]
use open_shen_feature_activity::{ActivityCondChanged, ActivitySettled};
use open_shen_feature_exploration::city::explore::PaidOnce;
use open_shen_feature_exploration::city::reputation::request;
use open_shen_feature_exploration::events::groups::GroupRequest;
use open_shen_feature_exploration::events::{
    AbilityChange, AranaraStateChanged, CityActionRequested, CityLevelChanged, DropBundleReward,
    GrantBlossomBagReward, IntelligenceChanged, NotifyOfferingGroup, NotifyTransPointGroup,
    RegionSearchAbilityGroup,
};
#[cfg(feature = "feature-activity")]
use open_shen_feature_exploration::events::{GroupBundleFinished, RegionSearchFinished};
use open_shen_feature_exploration::intelligence;
use open_shen_feature_exploration::investigation::{self, MonsterListing, TrackedMonster};
use open_shen_feature_exploration::open_world::blossom::{self, BagReward, BlossomReads};
use open_shen_feature_exploration::open_world::group_link::{self, GroupLinkReads};
use open_shen_feature_exploration::open_world::hunting::{HuntingReads, OngoingHunt};
#[cfg(feature = "feature-activity")]
use open_shen_feature_exploration::open_world::region_search;
use open_shen_feature_exploration::open_world::region_search::RegionSearchReads;
use open_shen_feature_exploration::open_world::regional_play::{
    self, GroupHolder, PlayGroups, PlayStatus, RegionalPlayHooks, death_zone, death_zone_play,
    michiae,
};
use open_shen_feature_exploration::{
    CityId, aranara,
    city::{self, explore},
    open_world::routine,
};
#[cfg(feature = "feature-widget")]
use open_shen_feature_widget::kind::is_water_sprite;
#[cfg(feature = "feature-widget")]
use open_shen_feature_widget::slot::WidgetSlots;
use open_shen_lua::{BossChestConfig, GroupScript, MonsterScript, ScriptEvent};
use open_shen_player_core::dungeon_records::{
    WeeklyBossRules, boss_chest_takes, discount_info, is_weekly_boss_chest,
};
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::{
    ActionReason, flush_item_notifies, grant_with_stack_limit, roll_drop,
};
use open_shen_player_core::scene_progress::is_area_unlocked;
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_player_quest::daily;
use open_shen_player_quest::intent::{RefreshGroupSuite, SetAranaraCollection};
use open_shen_player_quest::{QuestTrigger, WorldReads, trigger};
use open_shen_proto::game::{
    ActionReasonType, GadgetBornType, GetInvestigationMonsterReq, GetInvestigationMonsterRsp,
    InvestigationMonster, InvestigationMonsterBasicInfo, InvestigationMonsterInfo,
    InvestigationMonsterUpdateNotify, PlayerDeathZoneNotify, Vector, WeeklyBossResinDiscountInfo,
};
#[cfg(feature = "feature-widget")]
use open_shen_resources::RegionalPlayType;
use open_shen_resources::{
    ExplorationTables, HuntingPointType, InvestigationMonsterRow, RegionalPlayVarType,
};
use open_shen_types::{ConfigId, EntityId, GadgetId, GroupId, MonsterId, SceneId, Uid, Vec3};
use open_shen_world_ability::values::set_server_global_value;
use open_shen_world_ability::{
    AbilityGroups, GroupTarget as AbilityTarget, RegionalPlayVarHooks, attach_ability_groups,
    detach_ability_groups,
};
use open_shen_world_combat::props::init::adjust_monster_level;
use open_shen_world_dungeon::{DungeonScene, dungeon_of};
use open_shen_world_gadget::Gadget;
use open_shen_world_gadget::MonsterDied;
use open_shen_world_gadget::chest::ChestOpened;
use open_shen_world_gadget::chest::blossom::BlossomChestOpened;
use open_shen_world_gadget::gather::Gathered;
use open_shen_world_gadget::interact::{GadgetInteracted, InteractKind};
use open_shen_world_gadget::loot::trifle::{
    DropOrigin, Landed, bag_items, drop_origin, landing, spawn_world_drops,
};
use open_shen_world_gadget::spawn::amber_wind::CityLevelRead;
#[cfg(feature = "feature-activity")]
use open_shen_world_group::api::find_or_load_group;
use open_shen_world_group::api::{
    can_register_groups, find_group, notify_lua, remove_by_config, spawn_by_config,
};
use open_shen_world_group::challenge::{ChallengeFinished, ChallengeResult};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupTarget, GroupsReplaced};
use open_shen_world_group::group::dynamic::{
    Unload, register_dynamic_group, unregister_dynamic_group,
};
use open_shen_world_group::group::{Group, GroupIndex, GroupMembers, MemberKind};
use open_shen_world_group::load;
use open_shen_world_group::scripts::SceneScripts;
use open_shen_world_group::spawn::RemoveMode;
use open_shen_world_group::world_boss::reload_interval;
use open_shen_world_scene::area::play::{
    LastRegionalPlayType, RegionalPlayStatus, on_regional_play_status,
};
use open_shen_world_scene::enter::{Entering, ScenePresence};
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::events::{
    LeftScene, SceneInitFinished, SceneTagChanged, TransferFinished,
};
use open_shen_world_scene::ids::SceneTagId;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::movement::location::PlayerLocation;
use open_shen_world_scene::scene::tags::active_scene_tags;
use open_shen_world_scene::scene::{SceneRoot, scene_entity};
use open_shen_world_scene::team::current_avatar;
use open_shen_world_scene::team::entities::team_entity;
use open_shen_world_scene::weather::{PlayerWeather, next_check};
use open_shen_world_scene::world::WorldState;
use open_shen_world_scene::world::time::{MINUTES_PER_DAY, game_minutes};
use tracing::{debug, warn};

use crate::coop::PlayerJoinedWorld;
use crate::login::{LoginInfo, LoginKind};

/// Slot 0: how far from a `TO_BAG` camp's group a current avatar still takes the roll.
const BAG_REWARD_RADIUS: &str = "CONST_VALUE_BLOSSOM_BAG_REWARD_RADIUS";

pub(super) fn register(r: &mut Registrar) {
    r.on_event(chest_opened);
    r.on_event(gathered);
    r.on_event(gadget_interacted);
    r.on_event(dungeon_items_obtained);
    r.on_event(tracked_monster_died);
    r.on_event(tracked_groups_replaced);
    r.on_event(daily_investigation_on_entry);
    r.on_event(michiae_on_entry);
    r.on_request(on_get_investigation_monster);
    r.on_intent(notify_offering_group);
    r.on_intent(notify_trans_point_group);
    r.on_intent(city_action_requested);
    r.on_intent(group_request);
    r.on_intent(bundle_reward_drop);
    r.on_event(player_joined_world);
    r.on_event(owner_scene_init_finished);
    r.on_player(PlayerPhase::Login, forget_owner_data);
    r.on_event(death_zones_on_scene_init_finished);
    r.on_event(regional_plays_on_scene_init_finished);
    r.on_event(regional_plays_on_left_scene);
    r.on_player(PlayerPhase::Leaving, end_regional_plays);
    r.init_world(|world, _| world.insert_resource(REGIONAL_PLAY_VARS));
    r.init_world(|world, _| world.insert_resource(REGIONAL_PLAY_HOOKS));
    r.init_world(|world, _| {
        world.insert_resource(LastRegionalPlayType(regional_play::last_play_type));
    });

    r.on_player(PlayerPhase::Spawned, start_polygon_check);
    r.on_event(monster_died);
    r.on_event(world_gathered);
    r.on_event(challenge_finished);
    r.on_event(clue_gadget_interacted);
    r.on_event(blossom_scene_tag_changed);
    r.on_event(blossom_groups_replaced);
    r.on_event(blossom_chest_opened);
    r.on_intent(blossom_bag_reward);
    r.init_world(|world, _| world.insert_resource(blossom_reads()));
    r.init_world(|world, _| world.insert_resource(group_link_reads()));
    r.init_world(|world, _| world.insert_resource(region_search_reads()));
    r.on_intent(region_search_ability_group);
    #[cfg(feature = "feature-widget")]
    if r.has(open_shen_feature_widget::PLUGIN.name) {
        r.init_world(|world, _| {
            world.resource_mut::<RegionSearchReads>().water_sprite_pos = water_sprite_pos;
        });
    }

    r.init_world(|world, _| world.insert_resource(hunting_reads()));
    r.init_world(|world, _| world.insert_resource(CityLevelRead(owner_city_level)));
    #[cfg(feature = "feature-activity")]
    if r.has(open_shen_feature_activity::PLUGIN.name) {
        r.init_world(|world, _| {
            world.resource_mut::<GroupLinkReads>().open_schedule = activity_schedule;
            world.resource_mut::<BlossomReads>().activity_cond = activity_cond;
            world.resource_mut::<RegionSearchReads>().activity_cond = activity_cond;
            world.insert_resource(group_bundle_reads());
            world.insert_resource(region_search_finish_reads());
            world.insert_resource(winter_camp_reads());
        });

        r.on_event(activity_settled);
        r.on_event(blossom_activity_cond_changed);
        r.on_intent(register_group_bundle);
        r.on_intent(unregister_group_bundle);
        r.on_intent(unregister_activity_bundles);
        r.on_intent(show_group_bundle_mark);
        r.on_intent(activate_group_bundle);
        r.on_intent(open_region_search);
        r.on_intent(close_region_search);
        r.on_event(group_bundle_finished);
        r.on_event(region_search_finished);
        r.on_event(winter_camp_challenge_finished);
    }
}

/// The quest crossing: city levels and Aranara states, the Aranara exec and the quest's reads.
pub(super) fn register_quest(r: &mut Registrar) {
    r.on_event(city_level_changed);
    r.on_event(aranara_state_changed);
    r.on_event(intelligence_changed);
    r.on_intent(set_aranara_collection);
    r.init_world(|world, _| install_quest_reads(world));
}

/// Runs after `quest::register` installed `WorldReads`, whose leaf reads it fills in.
fn install_quest_reads(world: &mut World) {
    let mut reads = WorldReads::of(world);
    reads.city_level = |world, player, city_id| city::level(world, player, CityId(city_id));
    reads.reputation_request = request::is_accepted_by_request;
    reads.aranara_state = |world, player, kind, id| {
        aranara::is_valid(world, kind, id).then(|| aranara::state(world, player, kind, id))
    };

    reads.intelligence_bought = intelligence::has_bought;
    reads.intelligence_scanned_by = intelligence::scanned_by;

    world.insert_resource(reads);
}

/// Names the level before the step, since a city levels up one level at a time.
fn city_level_trigger(event: &CityLevelChanged) -> QuestTrigger {
    QuestTrigger::CityLevelUp {
        city_id: event.city_id.0,
        last_level: event.level.saturating_sub(1),
        level: event.level,
    }
}

fn city_level_changed(world: &mut World, event: &CityLevelChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    trigger(world, player, city_level_trigger(event));
}

fn aranara_state_changed(world: &mut World, event: &AranaraStateChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    trigger(world, player, QuestTrigger::AranaraState);
}

fn intelligence_changed(world: &mut World, event: &IntelligenceChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    trigger(world, player, QuestTrigger::Intelligence);
}

/// A refused collection state change only logs.
fn set_aranara_collection(world: &mut World, intent: SetAranaraCollection) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };

    let SetAranaraCollection { collection_type, id, state, .. } = intent;
    if !aranara::set_state(world, player, collection_type, id, state) {
        debug!("{intent:?} refused: no such collection, or a bad state");
    }
}

fn blossom_reads() -> BlossomReads {
    BlossomReads {
        group_place,
        can_register,
        show_level,
        scene_tag,
        ..BlossomReads::default()
    }
}

/// Whether the tag is active in its row's scene.
///
/// A tag with no row is off.
fn scene_tag(world: &World, _: Entity, tag: u32) -> bool {
    let data = &world.resource::<GameData>().0;
    let Some(row) = data.scene().scene_tags.get(tag) else {
        return false;
    };

    active_scene_tags(world, row.scene_id).contains(&SceneTagId(tag))
}

/// The owner's camps read the tag conds, so they hear a tag change.
fn blossom_scene_tag_changed(world: &mut World, _: &SceneTagChanged) {
    let Some(owner) = scene_owner(world) else {
        return;
    };
    blossom::on_scene_tag_changed(world, owner);
}

/// The scene owner's camps hear replaced groups.
fn blossom_groups_replaced(world: &mut World, event: &GroupsReplaced) {
    let Some(owner) = scene_owner(world) else {
        return;
    };
    blossom::on_groups_replaced(world, owner, &event.old);
}

/// The claimer hears the blossom chest opening.
fn blossom_chest_opened(world: &mut World, event: &BlossomChestOpened) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    blossom::on_chest_opened(world, player, event.refresh_type);
}

/// Each player whose current avatar is near the group takes a roll.
fn blossom_bag_reward(world: &mut World, intent: GrantBlossomBagReward) {
    let Some((_, center)) = group_place(world, intent.group_id) else {
        debug!("{intent:?}: the group has no place, nothing paid");
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let consts = &data.item().const_values;
    let radius = consts.u32_at(BAG_REWARD_RADIUS, 0).unwrap_or(0) as f32;

    let players: Vec<Entity> = world
        .resource::<PlayerIndex>()
        .iter()
        .map(|(_, player)| player)
        .collect();
    for player in players {
        let pos = current_avatar(world, player)
            .and_then(|avatar| world.get::<Transform>(avatar))
            .map(|transform| transform.pos);
        if pos.is_some_and(|pos| pos.xz().distance(center.xz()) <= radius) {
            grant_bag_roll(world, player, intent.reward);
        }
    }
}

/// Rolls the drop once, then adds it up to the stack limit.
fn grant_bag_roll(world: &mut World, player: Entity, reward: BagReward) {
    let level = world.get::<PlayerLevel>(player).map_or(1, |level| level.0);
    let reason = ActionReason::new(reward.reason);
    let rolled = roll_drop(world, player, reward.drop_id, 1, level, reason.item_limit);
    let items = match rolled {
        Ok(items) => items,
        Err(error) => {
            debug!("blossom bag reward {reward:?} not rolled: {error}");
            return;
        }
    };

    grant_with_stack_limit(world, player, &items, reason);
    flush_item_notifies(world, player);
}

fn group_link_reads() -> GroupLinkReads {
    GroupLinkReads {
        group_place,
        is_relogin,
        ..GroupLinkReads::default()
    }
}

fn region_search_reads() -> RegionSearchReads {
    RegionSearchReads {
        group_place,
        avatar_pos,
        is_relogin,
        ..RegionSearchReads::default()
    }
}

/// The avatar's position when a water sprite is the quick use widget in a big world scene.
#[cfg(feature = "feature-widget")]
fn water_sprite_pos(world: &World, player: Entity) -> Option<Vec3> {
    let material = world.get::<WidgetSlots>(player)?.quick_use?;
    let data = &world.resource::<GameData>().0;
    let row = data.widget().widgets.get(&material)?;
    if !is_water_sprite(row) {
        return None;
    }

    let kind = world.get::<ScenePresence>(player)?.kind;
    if kind != SceneKind::BigWorld {
        return None;
    }

    world
        .get::<PlayerLocation>(player)
        .map(|location| location.pos)
}

/// Attaches or detaches the ability group on every avatar, only when that changes anything.
fn region_search_ability_group(world: &mut World, intent: RegionSearchAbilityGroup) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        debug!("{intent:?} names no player of this world, ignored");
        return;
    };

    let held = world.get::<AbilityGroups>(player).is_some_and(|groups| {
        groups
            .held(AbilityTarget::Avatars)
            .contains(&intent.ability_group)
    });

    let names = [intent.ability_group.as_str()];
    match intent.change {
        AbilityChange::Attach if !held => {
            attach_ability_groups(world, player, AbilityTarget::Avatars, names);
        }
        AbilityChange::Detach if held => {
            detach_ability_groups(world, player, AbilityTarget::Avatars, names);
        }
        AbilityChange::Attach | AbilityChange::Detach => {}
    }
}

fn is_relogin(world: &World, player: Entity) -> bool {
    world
        .get::<LoginInfo>(player)
        .is_some_and(|info| info.kind == LoginKind::Relogin)
}

/// Tells a joining player the owner's commissions, routines, blossoms, bundles and death zones.
fn player_joined_world(world: &mut World, event: &PlayerJoinedWorld) {
    let Some(host) = world.resource::<PlayerIndex>().get(event.host) else {
        return;
    };

    if world.resource::<WorldOwner>().kind == WorldKind::Big {
        send_big_world_data(world, host, event.uid);
    }

    let notify = group_link::world_notify(world, host);
    send(world, Recipient::Player(event.uid), notify);
    let zones = death_zone::world_notify(world, host);
    send(world, Recipient::Player(event.uid), zones);
}

/// Each scene entry hears the owner's death zones.
fn death_zones_on_scene_init_finished(world: &mut World, event: &SceneInitFinished) {
    let owner = world.resource::<WorldOwner>().uid;
    let Some(host) = world.resource::<PlayerIndex>().get(owner) else {
        return;
    };

    let notify = death_zone::world_notify(world, host);
    send(world, Recipient::Player(event.uid), notify);
}

/// Checks the death zone on entry, then starts the bound regional play and resumes the zone play.
fn regional_plays_on_scene_init_finished(world: &mut World, event: &SceneInitFinished) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    let last = world
        .get::<PolygonCheck>(player)
        .map_or(0, |check| check.zone);
    let pos = world.get::<PlayerLocation>(player).map(|at| at.pos);
    let zone = pos.map_or(last, |pos| {
        recheck_polygon(world, player, event.scene_id, pos, pos)
    });

    if zone != last {
        notify_death_zone(world, player, zone);
    }

    let attach = |world: &mut World, groups: PlayGroups| attach_play_groups(world, player, groups);
    regional_play::enter_scene(world, player, event.scene_id, attach);

    let kind = world.get::<ScenePresence>(player).map(|at| at.kind);
    if !matches!(kind, Some(SceneKind::BigWorld | SceneKind::Room)) {
        return;
    }

    if zone != last {
        let detach =
            |world: &mut World, groups: PlayGroups| detach_play_groups(world, player, groups);
        let level = death_zone_play::on_change_polygon(world, player, zone, attach, detach);
        set_erosion_level(world, player, event.scene_id, level);
    }

    let level = death_zone_play::resume(world, player, zone, attach);
    set_erosion_level(world, player, event.scene_id, level);
}

/// Ends the regional plays on leaving a scene.
///
/// A same-scene transfer leaves nothing.
fn regional_plays_on_left_scene(world: &mut World, event: &LeftScene) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    end_regional_plays(world, player);
}

/// Also a `Leaving` hook: a logout or going home despawns the player before `LeftScene` drains.
fn end_regional_plays(world: &mut World, player: Entity) {
    let detach = |world: &mut World, groups: PlayGroups| detach_play_groups(world, player, groups);
    regional_play::leave_scene(world, player, detach);
}

fn attach_play_groups(world: &mut World, player: Entity, groups: PlayGroups) {
    let names = groups.names.iter().map(String::as_str);
    attach_ability_groups(world, player, ability_target(groups.holder), names);
}

fn detach_play_groups(world: &mut World, player: Entity, groups: PlayGroups) {
    let names = groups.names.iter().map(String::as_str);
    detach_ability_groups(world, player, ability_target(groups.holder), names);
}

const REGIONAL_PLAY_HOOKS: RegionalPlayHooks = RegionalPlayHooks {
    status: regional_play_status,
    team_value: set_team_value,
};

/// Sets a server global value on the player's team entity in their scene.
fn set_team_value(world: &mut World, player: Entity, key: &str, value: f32) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let scene = world.get::<ScenePresence>(player).map(|at| at.scene_id);
    let scene = scene.and_then(|scene| scene_entity(world, scene));
    let Some(team) = scene.and_then(|scene| team_entity(world, uid, scene)) else {
        return debug!("{uid} has no team entity for the regional play value {key}");
    };

    set_server_global_value(world, team, key, value);
}

/// Tells the light stone play and the scene when a regional play's status changes.
fn regional_play_status(world: &mut World, player: Entity, status: PlayStatus) {
    #[cfg(feature = "feature-widget")]
    if status.play_type == RegionalPlayType::LightStone {
        super::widget::light_stone_play_status_changed(world, player, status.enabled);
    }

    let status = RegionalPlayStatus {
        enabled: status.enabled,
        in_region: status.in_region,
        is_last: status.is_last,
    };

    on_regional_play_status(world, player, status);
}

const REGIONAL_PLAY_VARS: RegionalPlayVarHooks = RegionalPlayVarHooks {
    set: set_regional_play_var,
    add: add_regional_play_var,
};

/// A refused ability change of a regional play var only logs.
fn set_regional_play_var(world: &mut World, player: Entity, var: RegionalPlayVarType, value: f32) {
    if let Err(refused) = regional_play::set_var(world, player, var, value) {
        debug!("ability set of regional play var {var:?} to {value} refused: {refused:?}");
    }
}

fn add_regional_play_var(world: &mut World, player: Entity, var: RegionalPlayVarType, amount: f32) {
    if let Err(refused) = regional_play::add_var(world, player, var, amount) {
        debug!("ability add of {amount} to regional play var {var:?} refused: {refused:?}");
    }
}

fn ability_target(holder: GroupHolder) -> AbilityTarget {
    match holder {
        GroupHolder::Team => AbilityTarget::Team,
        GroupHolder::Avatars => AbilityTarget::Avatars,
    }
}

/// How often the position is checked, on the player's game clock so it waits while paused.
const POLYGON_CHECK: Duration = Duration::from_secs(1);

/// The position last checked and the death zone the player stood in, runtime only.
#[derive(Component, Clone, Copy, Default)]
struct PolygonCheck {
    pos: Option<Vec3>,
    zone: u32,
}

fn start_polygon_check(world: &mut World, player: Entity) {
    let spec = TimerSpec {
        clock: Clock::Game(player),
        delay: POLYGON_CHECK,
        repeat: Repeat::Every(POLYGON_CHECK),
        owner: player,
        callback: check_polygon,
        payload: 0,
    };
    if let Err(error) = schedule(world, spec) {
        warn!("polygon check for {player} not scheduled: {error}");
    }
}

/// Moves the death zone with the player, then runs the regional play check.
fn check_polygon(world: &mut World, fired: Fired) {
    let player = fired.owner;
    if world.get::<Entering>(player).is_some() {
        return;
    }

    let Some(scene) = world.get::<ScenePresence>(player).map(|at| at.scene_id) else {
        return;
    };

    let Some(pos) = world.get::<PlayerLocation>(player).map(|at| at.pos) else {
        return;
    };

    let last = world
        .get::<PolygonCheck>(player)
        .copied()
        .unwrap_or_default();
    let zone = match next_check(last.pos, pos) {
        Some(moved) => recheck_polygon(world, player, scene, moved, pos),
        None => last.zone,
    };

    if zone != last.zone {
        notify_death_zone(world, player, zone);
    }

    run_death_zone_play(world, player, scene, zone);
    regional_play::on_timer(world, player);
}

fn notify_death_zone(world: &mut World, player: Entity, zone: u32) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let notify = PlayerDeathZoneNotify {
        cur_death_zone_id: zone,
        ..PlayerDeathZoneNotify::default()
    };

    send(world, Recipient::Player(uid), notify);
}

fn recheck_polygon(
    world: &mut World,
    player: Entity,
    scene: SceneId,
    moved: Vec3,
    pos: Vec3,
) -> u32 {
    let zone = zone_at(world, scene, pos);
    let check = PolygonCheck { pos: Some(moved), zone };
    world.entity_mut(player).insert(check);

    zone
}

fn zone_at(world: &World, scene: SceneId, pos: Vec3) -> u32 {
    let data = world.resource::<GameData>().0.clone();
    let polygons = data.scene().common_polygons.get(&scene);
    let polygon = polygons.map_or(0, |polygons| death_zone::polygon_at(polygons, pos));

    death_zone::zone_of_polygon(world, polygon)
}

/// The death zone play's one second timer rides the polygon check's.
fn run_death_zone_play(world: &mut World, player: Entity, scene: SceneId, zone: u32) {
    let attach = |world: &mut World, groups: PlayGroups| attach_play_groups(world, player, groups);
    let detach = |world: &mut World, groups: PlayGroups| detach_play_groups(world, player, groups);
    let level = death_zone_play::on_check(world, player, zone, attach, detach);
    set_erosion_level(world, player, scene, level);
}

/// Runs before the revive transfer of a reborn team.
pub(super) fn death_zone_on_reborn_team(world: &mut World, player: Entity) {
    let Some(scene) = world.get::<ScenePresence>(player).map(|at| at.scene_id) else {
        return;
    };

    let detach = |world: &mut World, groups: PlayGroups| detach_play_groups(world, player, groups);
    let level = death_zone_play::on_reborn_team(world, player, detach);
    set_erosion_level(world, player, scene, level);
}

fn set_erosion_level(world: &mut World, player: Entity, scene: SceneId, level: Option<f32>) {
    let Some(level) = level else {
        return;
    };

    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let team = scene_entity(world, scene).and_then(|scene| team_entity(world, uid, scene));
    let Some(team) = team else {
        debug!("{uid} has no team entity for the death zone erosion level");
        return;
    };

    set_server_global_value(world, team, death_zone_play::EROSION_LEVEL_SGV, level);
}

/// On the owner once told their own world's commissions, routines and blossoms.
#[derive(Component)]
struct OwnerDataNotified;

/// Tells the owner on the first scene entry.
///
/// Later scene changes send nothing until a relogin.
fn owner_scene_init_finished(world: &mut World, event: &SceneInitFinished) {
    let owner = *world.resource::<WorldOwner>();
    if event.uid != owner.uid || owner.kind != WorldKind::Big {
        return;
    }

    let Some(player) = world.resource::<PlayerIndex>().get(owner.uid) else {
        return;
    };

    if world.get::<OwnerDataNotified>(player).is_some() {
        return;
    }

    world.entity_mut(player).insert(OwnerDataNotified);
    send_big_world_data(world, player, owner.uid);

    // The 7.2 client drops the marks of bundles it hears before it knows the world's owner.
    let bundles = group_link::world_notify(world, player);
    send(world, Recipient::Player(owner.uid), bundles);
}

/// Sends the host's commissions, routines and blossoms.
fn send_big_world_data(world: &mut World, host: Entity, uid: Uid) {
    if let Some(commissions) = daily::world_notify(world, host) {
        send(world, Recipient::Player(uid), commissions);
    }

    let routines = routine::world_notify(world, host);
    send(world, Recipient::Player(uid), routines);
    let blossoms = blossom::world_notify(world, host);
    send(world, Recipient::Player(uid), blossoms);
}

/// A relogin tells the owner the world's owner data again.
fn forget_owner_data(world: &mut World, player: Entity) {
    world.entity_mut(player).remove::<OwnerDataNotified>();
}

fn hunting_reads() -> HuntingReads {
    HuntingReads {
        avatar_pos,
        group_pos: |world, group_id| group_place(world, group_id).map(|(_, pos)| pos),
        game_hour,
        weather: |world, player| {
            let weather = world.get::<PlayerWeather>(player);
            weather.map(|weather| weather.climate.0)
        },
    }
}

/// The world clock's hour of the day.
fn game_hour(world: &World, _: Entity) -> Option<u32> {
    let minute_of_day = game_minutes(world) % u64::from(MINUTES_PER_DAY);
    u32::try_from(minute_of_day / 60).ok()
}

/// The avatar's position in the owner's main scene, else none.
///
/// A chase ends on any scene leave and resumes only there.
pub(super) fn avatar_pos(world: &World, player: Entity) -> Option<Vec3> {
    let facts = WorldFacts::of(world, player);
    let main_scene = world.get_resource::<WorldState>()?.main_scene;
    if !facts.in_own_world || main_scene != Some(facts.scene_id) {
        return None;
    }

    world
        .get::<PlayerLocation>(player)
        .map(|location| location.pos)
}

/// What a world event did inside a hunting group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClueAct {
    Killed(ConfigId),
    Gathered(ConfigId),
    Interacted,
}

/// Whether the act finishes the clue: the loaded group's point type decides, then its clue row.
fn finishes_clue(
    tables: &ExplorationTables,
    hunt: &OngoingHunt,
    group: GroupId,
    act: ClueAct,
) -> bool {
    if hunt.loaded_group != Some(group) {
        return false;
    }
    let Some(row) = tables.hunting_groups.get(group) else {
        return false;
    };

    match (row.point_type, act) {
        (HuntingPointType::Interact, ClueAct::Interacted) => true,
        (HuntingPointType::Monster, ClueAct::Killed(config_id)) => tables
            .hunting_clue_monsters
            .get(config_id.0)
            .is_some_and(|clue| clue.is_clue_monster && clue.monster_group_id == hunt.ref_index),
        (HuntingPointType::Gather, ClueAct::Gathered(config_id)) => tables
            .hunting_clue_gathers
            .get(config_id.0)
            .is_some_and(|clue| clue.is_clue_gather && clue.gather_group_id == hunt.ref_index),
        _ => false,
    }
}

fn report_clue(world: &mut World, player: Entity, group: GroupId, act: ClueAct) {
    let tables = world.resource::<GameData>().0.exploration();
    let finishes = world
        .get::<OngoingHunt>(player)
        .is_some_and(|hunt| finishes_clue(tables, hunt, group, act));
    if finishes {
        open_shen_feature_exploration::open_world::hunting::on_clue_finished(world, player, group);
    }
}

/// Kills, world gathers and challenges reach the scene's owner.
fn scene_owner(world: &World) -> Option<Entity> {
    let owner = world.resource::<WorldOwner>().uid;
    world.resource::<PlayerIndex>().get(owner)
}

fn monster_died(world: &mut World, event: &MonsterDied) {
    let Some(owner) = scene_owner(world) else {
        return;
    };

    let (group, config_id) = (event.group_id, event.config_id);

    report_clue(world, owner, group, ClueAct::Killed(config_id));
    open_shen_feature_exploration::open_world::hunting::on_monster_died(
        world,
        owner,
        group,
        config_id.0,
    );
    routine::on_monster_died(world, owner, group);
}

/// The scene owner hears a gather, whoever gathered.
fn world_gathered(world: &mut World, event: &Gathered) {
    let Some(owner) = scene_owner(world) else {
        return;
    };
    report_clue(
        world,
        owner,
        event.group_id,
        ClueAct::Gathered(event.config_id),
    );
    routine::on_gathered(world, owner, event.group_id);
}

fn challenge_finished(world: &mut World, event: &ChallengeFinished) {
    let Some(owner) = scene_owner(world) else {
        return;
    };
    let success = event.result == ChallengeResult::Success;
    routine::on_challenge_finished(world, owner, event.group_id, success);
}

/// An interact reaches only the gadget's user, so only their chase moves.
fn clue_gadget_interacted(world: &mut World, event: &GadgetInteracted) {
    if event.kind != InteractKind::QuestGadget {
        return;
    }

    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };

    report_clue(world, player, event.group_id, ClueAct::Interacted);
}

/// The schedule of an opening activity.
///
/// A record past its end but not yet settled is shut.
#[cfg(feature = "feature-activity")]
fn activity_schedule(world: &World, player: Entity, activity_id: u32) -> Option<u32> {
    use open_shen_feature_activity::{ActivityId, record::Activities};
    let record = world
        .get::<Activities>(player)?
        .get(ActivityId(activity_id))?;
    let now = world.resource::<WallClock>().now();

    record.is_opening(now).then_some(record.schedule_id.0)
}

/// Whether the activity is opening and its cond met.
#[cfg(feature = "feature-activity")]
fn activity_cond(world: &World, player: Entity, activity_id: u32, cond_id: u32) -> bool {
    use open_shen_feature_activity::record::{Activities, CondState};
    use open_shen_feature_activity::{ActivityCondId, ActivityId};
    let Some(record) = world
        .get::<Activities>(player)
        .and_then(|activities| activities.get(ActivityId(activity_id)))
    else {
        return false;
    };

    let now = world.resource::<WallClock>().now();

    record.is_opening(now) && record.conds.get(&ActivityCondId(cond_id)) == Some(&CondState::Met)
}

/// The player's own blossoms hear a cond met or expire.
#[cfg(feature = "feature-activity")]
fn blossom_activity_cond_changed(world: &mut World, event: &ActivityCondChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    blossom::on_activity_cond_changed(world, player, event.cond_id.0);
}

#[cfg(feature = "feature-activity")]
fn activity_settled(world: &mut World, event: &ActivitySettled) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let (activity_id, schedule_id) = (event.activity_id.0, event.schedule_id.0);
    group_link::on_activity_settled(world, player, activity_id, schedule_id);
}

#[cfg(feature = "feature-activity")]
fn group_bundle_reads() -> GroupBundleReads {
    GroupBundleReads {
        is_registered: group_link::is_registered_current,
        is_finished: group_link::is_finished_current,
        is_relogin,
        hint_pos: bundle_hint_pos,
        player_pos: |world, player| Some(bundle_measure_pos(world, player)),
        hint_group_var: bundle_hint_var,
        unregister_now: |world, player, bundle_id| {
            group_link::unregister(world, player, bundle_id, true);
        },
    }
}

/// The player's position in a big world scene, else the saved position in the main scene.
#[cfg(feature = "feature-activity")]
fn bundle_measure_pos(world: &World, player: Entity) -> Vec3 {
    let presence = world.get::<ScenePresence>(player);
    if presence.is_some_and(|presence| presence.kind == SceneKind::BigWorld)
        && let Some(location) = world.get::<PlayerLocation>(player)
    {
        return location.pos;
    }

    let state = world.resource::<WorldState>();
    let is_owner = world.get::<PlayerUid>(player) == Some(&PlayerUid(state.owner));
    let owned = open_shen_world_scene::world::owned_world(world).filter(|_| is_owner);
    let saved = state
        .main_scene
        .zip(owned)
        .and_then(|(scene, owned)| owned.scenes.get(&scene)?.owner_location);

    saved.map_or(Vec3::ZERO, |location| location.pos)
}

/// The position of the bundle row's hint group, placed by its block.
#[cfg(feature = "feature-activity")]
fn bundle_hint_pos(world: &World, bundle_id: u32) -> Option<Vec3> {
    let data = &world.resource::<GameData>().0;
    let row = data.exploration().group_link_bundles.get(bundle_id)?;

    group_place(world, row.hint_group).map(|(_, pos)| pos)
}

/// Reads a variable of the hint group in the owner's main world scene.
///
/// A guest has none.
#[cfg(feature = "feature-activity")]
fn bundle_hint_var(world: &mut World, player: Entity, bundle_id: u32, name: &str) -> Option<i64> {
    let state = world.resource::<WorldState>();
    if world.get::<PlayerUid>(player) != Some(&PlayerUid(state.owner)) {
        return None;
    }

    let data = &world.resource::<GameData>().0;
    let hint_group = data
        .exploration()
        .group_link_bundles
        .get(bundle_id)?
        .hint_group;
    let scene = scene_entity(world, state.main_scene?)?;
    let group = find_or_load_group(world, scene, hint_group)?;

    let value = open_shen_world_group::group::variable::variable(world, group, name);

    Some(value.unwrap_or(0))
}

#[cfg(feature = "feature-activity")]
fn activate_group_bundle(world: &mut World, intent: ActivateGroupBundle) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };

    if intent.activated {
        group_link::activate(world, player, intent.bundle_id);
    } else {
        group_link::deactivate(world, player, intent.bundle_id);
    }
}

#[cfg(feature = "feature-activity")]
fn show_group_bundle_mark(world: &mut World, intent: ShowGroupBundleMark) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };
    group_link::set_mark_shown(world, player, intent.bundle_id, intent.shown);
}

/// Tells the player about a taken registration.
///
/// A refused one only logs.
#[cfg(feature = "feature-activity")]
fn register_group_bundle(world: &mut World, intent: RegisterGroupBundle) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };
    if !group_link::register(world, player, intent.bundle_id, intent.activity_id) {
        return debug!("{intent:?} refused");
    }

    tell_registered(world, &intent);
}

#[cfg(feature = "feature-activity")]
fn tell_registered(world: &mut World, intent: &RegisterGroupBundle) {
    use open_shen_proto::game::VintageCampGroupBundleRegisterNotify;

    match intent.told {
        BundleTold::Nobody => {}
        BundleTold::VintageCamp => {
            let told = VintageCampGroupBundleRegisterNotify {
                group_bundle_id: intent.bundle_id,
                ..VintageCampGroupBundleRegisterNotify::default()
            };
            send(world, Recipient::Player(intent.uid), told);
        }
    }
}

#[cfg(feature = "feature-activity")]
fn unregister_group_bundle(world: &mut World, intent: UnregisterGroupBundle) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };
    if !group_link::unregister(world, player, intent.bundle_id, intent.force) {
        debug!("{intent:?} refused");
    }
}

#[cfg(feature = "feature-activity")]
fn unregister_activity_bundles(world: &mut World, intent: UnregisterActivityBundles) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };
    let (activity_id, schedule_id) = (intent.activity_id, intent.schedule_id);
    group_link::unregister_by_activity(world, player, activity_id, schedule_id, intent.force);
}

/// Opens the play on the activity's player.
///
/// A guest's waits for its own world.
#[cfg(feature = "feature-activity")]
fn open_region_search(world: &mut World, intent: OpenRegionSearch) {
    let change = region_search::PlayChange::Open {
        play_id: intent.play_id,
        activity_id: intent.activity_id,
        schedule_id: intent.schedule_id,
        replaces: intent.replaces,
    };
    change_region_search(world, intent.uid, change);
}

#[cfg(feature = "feature-activity")]
fn close_region_search(world: &mut World, intent: CloseRegionSearch) {
    let change = region_search::PlayChange::Close { play_id: intent.play_id };
    change_region_search(world, intent.uid, change);
}

#[cfg(feature = "feature-activity")]
fn change_region_search(world: &mut World, uid: Uid, change: region_search::PlayChange) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    if !region_search::change(world, player, change) {
        debug!("region search {change:?} of {uid} refused");
    }
}

#[cfg(feature = "feature-activity")]
fn region_search_finish_reads() -> RegionSearchFinishReads {
    RegionSearchFinishReads {
        play: region_search::play_finished,
        search: region_search::search_finished,
    }
}

#[cfg(feature = "feature-activity")]
fn region_search_finished(world: &mut World, event: &RegionSearchFinished) {
    open_shen_feature_activity::calendar::lifecycle::on_region_search_finished(world, event.uid);
}

/// Counts a group's gadgets from its script, loaded or not.
#[cfg(feature = "feature-activity")]
fn winter_camp_reads() -> WinterCampReads {
    WinterCampReads {
        group_gadgets: |world, group| {
            let script = load::block_group_script(world, group)?;
            u32::try_from(script.gadgets.len()).ok()
        },
    }
}

/// A won challenge reaches the scene owner's winter camp battle stage.
#[cfg(feature = "feature-activity")]
fn winter_camp_challenge_finished(world: &mut World, event: &ChallengeFinished) {
    if event.result != ChallengeResult::Success {
        return;
    }

    let Some(owner) = scene_owner(world) else {
        return;
    };

    let Some(activity) = opening_winter_camp(world, owner) else {
        return;
    };

    let tables = world.resource::<GameData>().0.clone();
    let bundle = group_link::bundle_of_group(tables.exploration(), event.group_id);
    battle_challenge_succeeded(world, owner, activity, bundle.unwrap_or(0), event.index.0);
}

#[cfg(feature = "feature-activity")]
fn group_bundle_finished(world: &mut World, event: &GroupBundleFinished) {
    open_shen_feature_activity::calendar::lifecycle::on_group_bundle_finished(
        world,
        event.uid,
        event.bundle_id,
    );
}

/// A direct-add line goes in up to its stack room, the rest drops.
fn bundle_reward_drop(world: &mut World, intent: DropBundleReward) {
    let Some(player) = world.resource::<PlayerIndex>().get(intent.uid) else {
        return;
    };

    let Some(origin) = bundle_reward_origin(world, player, &intent) else {
        warn!("{intent:?} lost: no current avatar and no loaded scene for the hint group");
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let landed: Vec<Landed> = intent
        .items
        .iter()
        .map(|&item| Landed { item, landing: landing(&data, item.item) })
        .collect();
    grant_with_stack_limit(world, player, &bag_items(&landed), intent.reason);
    flush_item_notifies(world, player);
    spawn_world_drops(world, &origin, &landed);
}

/// Where the reward drops: at the current avatar, else at the hint group's place.
fn bundle_reward_origin(
    world: &World,
    player: Entity,
    intent: &DropBundleReward,
) -> Option<DropOrigin> {
    let ActionReason { reason_type, item_limit, .. } = intent.reason;
    let avatar = current_avatar(world, player);
    let at_avatar = avatar.and_then(|avatar| drop_origin(world, avatar, intent.uid, reason_type));
    if let Some(origin) = at_avatar {
        return Some(DropOrigin { item_limit, ..origin });
    }

    let (scene_id, pos) = group_place(world, intent.hint_group)?;

    Some(DropOrigin {
        scene: scene_entity(world, scene_id)?,
        pos,
        rot: Vec3::ZERO,
        source: EntityId::from_raw(0),
        born: GadgetBornType::NONE,
        owner: intent.uid,
        reason: reason_type,
        item_limit,
        room: 0,
    })
}

/// The group's position from its scene's block list.
fn group_place(world: &World, group_id: GroupId) -> Option<(SceneId, Vec3)> {
    let scene_id = super::quest::group_scene(world, group_id)?;
    let scripts = world.get_resource::<SceneScripts>()?;
    let (_, entry) = scripts.0.get(&scene_id)?.entries.get(&group_id)?;

    Some((scene_id, entry.pos))
}

/// Asks each scene holding the groups.
///
/// A scene that is not up passes.
fn can_register(world: &World, _: Uid, groups: &[GroupId]) -> bool {
    let mut by_scene: BTreeMap<SceneId, Vec<GroupId>> = BTreeMap::new();
    for group in groups {
        if let Some(scene_id) = super::quest::group_scene(world, *group) {
            by_scene.entry(scene_id).or_default().push(*group);
        }
    }

    by_scene.iter().all(|(scene_id, groups)| {
        scene_entity(world, *scene_id).is_none_or(|scene| can_register_groups(world, scene, groups))
    })
}

/// The adjusted monster level, capped by the monster curve.
pub(super) fn show_level(world: &World, base_level: u32, world_level: u32) -> u32 {
    let data = &world.resource::<GameData>().0;
    let level = adjust_monster_level(data, world_level, base_level);
    let top = data.monster().curves.iter().map(|row| row.level).max();

    top.map_or(level, |top| level.min(top))
}

/// Applies the request to each group, in the owner's own scene that holds it.
fn group_request(world: &mut World, intent: GroupRequest) {
    let (uid, groups) = match &intent {
        GroupRequest::Register { uid, groups, .. }
        | GroupRequest::Unregister { uid, groups, .. } => (*uid, groups.clone()),
        GroupRequest::Refresh { uid, group, .. } => (*uid, vec![*group]),
    };

    if uid != world.resource::<WorldOwner>().uid {
        debug!("{intent:?} outside the owner's world, ignored");
        return;
    }

    for group in groups {
        let Some(scene) = super::quest::group_scene(world, group) else {
            debug!("group {} has no scene script, not requested", group.0);
            continue;
        };

        match intent {
            GroupRequest::Register { revise_level, .. } => {
                if let Err(error) = register_dynamic_group(world, uid, scene, group, revise_level) {
                    debug!("group {} not registered: {error}", group.0);
                }
            }
            GroupRequest::Unregister { force, .. } => {
                let unload = if force {
                    Unload::Now
                } else {
                    Unload::WhenOutOfRange
                };
                unregister_dynamic_group(world, uid, scene, group, unload);
            }
            GroupRequest::Refresh { suite, .. } => {
                let refresh = RefreshGroupSuite { uid, scene_id: scene, group_id: group, suite };
                request(world, refresh);
            }
        }
    }
}

fn chest_opened(world: &mut World, event: &ChestOpened) {
    let source = ExploreSource::Chest;
    add_explore_points(world, event.uid, event.group_id, event.config_id, source);
}

fn gathered(world: &mut World, event: &Gathered) {
    let source = ExploreSource::Gather;
    add_explore_points(world, event.uid, event.group_id, event.config_id, source);
}

/// Pays temple explore points.
///
/// Chests and gathers pay in their own handlers.
fn gadget_interacted(world: &mut World, event: &GadgetInteracted) {
    if event.kind != InteractKind::Consume || event.group_id.0 == 0 {
        return;
    }

    let source = ExploreSource::Temple;
    add_explore_points(world, event.uid, event.group_id, event.config_id, source);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExploreSource {
    /// Chests and temple interacts skip pattern groups, gathers do not.
    Chest,
    Gather,
    /// A gadget its interact row drives, paid once per area.
    Temple,
}

/// Pays the explore points of a chest open, a gather or a temple interact.
fn add_explore_points(
    world: &mut World,
    uid: Uid,
    group_id: GroupId,
    config_id: ConfigId,
    source: ExploreSource,
) {
    if uid != world.resource::<WorldOwner>().uid {
        return;
    }
    let Some(owner) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    let Some(pay) = explore_pay(world, owner, group_id, config_id, source) else {
        return;
    };

    let ExplorePay { area_id, points, is_temple } = pay;
    match source {
        ExploreSource::Temple if is_temple => {
            let once = PaidOnce::Temple(group_id, config_id);
            explore::add_points_once(world, owner, area_id, points, once);
        }
        ExploreSource::Temple => {}
        ExploreSource::Chest | ExploreSource::Gather => {
            explore::add_points(world, owner, area_id, points);
        }
    }
}

/// What exploring a gadget pays: its area, its points and whether its interact row drives it.
struct ExplorePay {
    area_id: u32,
    points: u32,
    is_temple: bool,
}

/// The pay of a gadget in a big world group, or none when it explores nothing.
fn explore_pay(
    world: &World,
    owner: Entity,
    group_id: GroupId,
    config_id: ConfigId,
    source: ExploreSource,
) -> Option<ExplorePay> {
    let scene_id = WorldFacts::of(world, owner).scene_id;
    let group = scene_entity(world, scene_id)
        .and_then(|scene| find_group(world, scene, group_id))
        .and_then(|group| world.get::<Group>(group))?;
    if group.scene_kind != SceneKind::BigWorld {
        return None;
    }
    if source != ExploreSource::Gather && group.origin.is_pattern() {
        return None;
    }

    let gadget = group
        .script
        .gadgets
        .iter()
        .find(|gadget| gadget.config_id == config_id)?;
    let (Some(explore), Some(area_id)) = (&gadget.explore, gadget.area_id) else {
        return None;
    };

    Some(ExplorePay {
        area_id,
        points: explore.exp,
        is_temple: gadget.interact_id.is_some(),
    })
}

/// In a domain the owner made, obtained items pay its map area.
fn dungeon_items_obtained(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::ItemsObtained { items, reason } = &event.kind else {
        return;
    };

    let owner = world.resource::<WorldOwner>().uid;
    if *reason == ActionReasonType::ADD_AVATAR || event.uid != owner {
        return;
    }

    let Some(scene) = dungeon_of(world, event.player) else {
        return;
    };

    let owned = world
        .get::<SceneRoot>(scene)
        .is_some_and(|root| root.owner == event.uid);
    let dungeon = world.get::<DungeonScene>(scene).filter(|_| owned);
    let Some(dungeon_id) = dungeon.map(|dungeon| dungeon.def.id) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.exploration().dungeon_map_areas.get(dungeon_id) else {
        return;
    };

    for item in items {
        explore::add_item_points(world, event.player, row.area_id, item.item_id);
    }
}

/// The group must be loaded in its own scene.
fn notify_offering_group(world: &mut World, intent: NotifyOfferingGroup) {
    let Some(group) = super::quest::group_scene(world, intent.group_id)
        .and_then(|scene_id| scene_entity(world, scene_id))
        .and_then(|scene| find_group(world, scene, intent.group_id))
    else {
        debug!("{intent:?} names no loaded group, ignored");
        return;
    };

    let event = ScriptEvent {
        event_type: i64::from(EventType::OfferingLevelup.code()),
        param1: i64::from(intent.offering_id),
        param2: i64::from(intent.level),
        ..ScriptEvent::default()
    };

    notify_lua(world, GroupTarget::Group(group), event);
}

/// A group that is not loaded hears nothing.
fn notify_trans_point_group(world: &mut World, intent: NotifyTransPointGroup) {
    let Some(group) = scene_entity(world, intent.scene_id)
        .and_then(|scene| find_group(world, scene, intent.group_id))
    else {
        debug!("{intent:?} names no loaded group, ignored");
        return;
    };

    let event = ScriptEvent {
        event_type: i64::from(EventType::UnlockTransPoint.code()),
        param1: i64::from(intent.scene_id.0),
        param2: i64::from(intent.point_id.0),
        uid: Some(intent.uid),
        source_name: intent.point_id.0.to_string(),
        ..ScriptEvent::default()
    };

    notify_lua(world, GroupTarget::Group(group), event);
}

/// Removes every gadget of the old id in the city, then remakes each from its config.
fn city_action_requested(world: &mut World, intent: CityActionRequested) {
    if intent.uid != world.resource::<WorldOwner>().uid {
        debug!("{intent:?} outside the owner's world, ignored");
        return;
    }

    let Some(scene) = scene_entity(world, intent.scene_id) else {
        debug!("{intent:?} names no live scene, nothing loaded to swap");
        return;
    };

    let old_gadget_id = GadgetId(intent.old_gadget_id);
    let found = city_gadgets(world, scene, intent.city_id, old_gadget_id);
    debug!("{intent:?}: {} gadgets of the old id", found.len());

    for &(group, config) in &found {
        remove_by_config(world, group, MemberKind::Gadget, config, RemoveMode::Silent);
    }

    for &(group, config) in &found {
        if let Err(error) = spawn_by_config(world, group, MemberKind::Gadget, config) {
            warn!("{intent:?} left a gadget unmade: {error}");
        }
    }
}

/// The owner's city level, for world-gadget's `AmberWind` ids.
fn owner_city_level(world: &World, city_id: u32) -> Option<u32> {
    let owner = world
        .resource::<PlayerIndex>()
        .get(world.resource::<WorldOwner>().uid)?;
    city::level(world, owner, CityId(city_id))
}

/// The old gadgets of loaded block groups whose `area` lies in the city.
fn city_gadgets(
    world: &World,
    scene: Entity,
    city_id: CityId,
    gadget_id: GadgetId,
) -> Vec<(Entity, ConfigId)> {
    let data = &world.resource::<GameData>().0;
    let is_old = |gadget: Entity| {
        world
            .get::<Gadget>(gadget)
            .is_some_and(|held| held.gadget_id == gadget_id)
    };

    let mut found = Vec::new();
    for (_, group) in world.resource::<GroupIndex>().of_scene(scene) {
        let area = world.get::<Group>(group).and_then(|held| held.entry.area);
        if area.and_then(|area| city::city_of_area(data, area)) != Some(city_id) {
            continue;
        }

        let Some(members) = world.get::<GroupMembers>(group) else {
            continue;
        };

        let matches = members
            .of_kind(MemberKind::Gadget)
            .filter(|&(_, gadget)| is_old(gadget));
        found.extend(matches.map(|(config, _)| (group, config)));
    }

    found
}

/// One place an enemy of the handbook stands.
#[derive(Clone, Debug, PartialEq)]
struct Candidate {
    scene_id: SceneId,
    group_id: GroupId,
    monster_id: MonsterId,
    pos: Vec3,
    level: u32,
    is_alive: bool,
    is_area_locked: bool,
    /// 0 without a refresh policy.
    next_refresh_secs: u32,
    /// 0 without a refresh policy.
    refresh_interval_secs: u32,
    /// Its boss chest's original resin, 0 without one.
    resin: u32,
    /// The week's takes of its boss chest, 0 without one.
    boss_chest_num: u32,
    /// Its boss chest's `take_num`, 0 without one.
    max_boss_chest_num: u32,
    /// World weekly bosses only.
    weekly_boss_resin_discount_info: Option<WeeklyBossResinDiscountInfo>,
}

/// Sorts alive first, then unlocked, then in this scene, then nearest.
fn best_first(candidates: &mut [Candidate], scene_id: SceneId, pos: Vec3) {
    candidates.sort_by(|a, b| {
        let key = |candidate: &Candidate| {
            (
                Reverse(candidate.is_alive),
                candidate.is_area_locked,
                candidate.scene_id != scene_id,
            )
        };
        let distance = |candidate: &Candidate| candidate.pos.distance_squared(pos);
        key(a)
            .cmp(&key(b))
            .then(distance(a).total_cmp(&distance(b)))
    });
}

fn vector(at: Vec3) -> Vector {
    Vector { x: at.x, y: at.y, z: at.z, ..Vector::default() }
}

fn group_script(
    world: &mut World,
    scene_id: SceneId,
    group_id: GroupId,
) -> Option<Arc<GroupScript>> {
    let loaded = scene_entity(world, scene_id)
        .and_then(|scene| find_group(world, scene, group_id))
        .and_then(|group| world.get::<Group>(group))
        .map(|group| group.script.clone());
    if loaded.is_some() {
        return loaded;
    }

    load::group_script(world, scene_id, group_id).ok()
}

/// The next refresh time and interval from the last refresh, 0 if never loaded.
fn group_next_refresh(
    world: &World,
    scene_id: SceneId,
    group_id: GroupId,
    script: &GroupScript,
    refresh_id: Option<u32>,
) -> Option<(i64, u32)> {
    let last = load::last_refresh(world, scene_id, group_id).as_secs();
    if let Some(interval) = reload_interval(world, script) {
        let interval = interval.as_secs();
        let next = i64::try_from(last.saturating_add(interval)).ok()?;
        return Some((next, u32::try_from(interval).ok()?));
    }

    let data = &world.resource::<GameData>().0;
    let policy = data.scene().refresh_policies.get(refresh_id?)?;
    let zone = world
        .get_resource::<load::RefreshZone>()
        .copied()
        .unwrap_or_default();

    let last = i64::try_from(last).unwrap_or(i64::MAX);
    let next = policy.next_refresh(last, zone.timezone)?;
    let interval = policy.refresh_interval(last, zone.timezone)?;

    Some((next, interval))
}

/// Whether the monster is alive, counting one-off kills that never respawn here.
fn is_alive(world: &World, scene_id: SceneId, group_id: GroupId, config: ConfigId) -> bool {
    let loaded = scene_entity(world, scene_id).and_then(|scene| find_group(world, scene, group_id));
    if loaded.is_none() && load::is_dead(world, scene_id, group_id) {
        return false;
    }

    !load::is_monster_dead(world, scene_id, group_id, config)
}

/// Only a world or room scene with a row is a player scene.
fn is_player_scene(world: &World, scene_id: SceneId) -> bool {
    let data = &world.resource::<GameData>().0;
    let Some(row) = data.scene().scenes.get(scene_id) else {
        return false;
    };

    SceneKind::from_type(scene_id, row.scene_type).is_ok_and(SceneKind::is_player_scene)
}

fn candidates(world: &mut World, player: Entity, row: &InvestigationMonsterRow) -> Vec<Candidate> {
    let scripts = world.resource::<SceneScripts>().0.clone();
    let weekly_bosses = WeeklyBossRules::from_pack(&world.resource::<GameData>().0);
    let now = world.resource::<WallClock>().now().as_secs();
    let now_secs = i64::try_from(now).unwrap_or(i64::MAX);

    let mut found = Vec::new();
    for &group_id in &row.group_id_list {
        let Some((&scene_id, groups)) = scripts
            .iter()
            .find(|(_, groups)| groups.entries.contains_key(&group_id))
        else {
            continue;
        };

        if !is_player_scene(world, scene_id) {
            debug!(
                "group {} of enemy {} is in scene {}, neither world nor room; skipped",
                group_id.0, row.id, scene_id.0
            );
            continue;
        }

        let Some(script) = group_script(world, scene_id, group_id) else {
            continue;
        };

        let entry = &groups.entries[&group_id].1;
        let source = CandidateGroup {
            scene_id,
            group_id,
            area: entry.area,
            refresh: group_refresh(
                world,
                (scene_id, group_id),
                &script,
                entry.refresh_id,
                now_secs,
            ),
        };

        let monsters = script
            .monsters
            .iter()
            .filter(|monster| row.monster_id_list.contains(&monster.monster_id));
        for monster in monsters {
            found.push(monster_candidate(
                world,
                player,
                &weekly_bosses,
                &source,
                &script,
                monster,
            ));
        }
    }

    found
}

/// The refresh state of a group as the handbook lists it.
#[derive(Clone, Copy)]
struct GroupRefresh {
    is_due: bool,
    next_secs: u32,
    interval_secs: u32,
}

fn group_refresh(
    world: &World,
    (scene_id, group_id): (SceneId, GroupId),
    script: &GroupScript,
    refresh_id: Option<u32>,
    now_secs: i64,
) -> GroupRefresh {
    let next_refresh = group_next_refresh(world, scene_id, group_id, script, refresh_id);
    GroupRefresh {
        is_due: next_refresh.is_some_and(|(next, _)| now_secs > next),
        // 0 without a policy: u32::MAX counts down as ~694000 hours in the 7.2 client.
        next_secs: next_refresh.map_or(0, |(next, _)| u32::try_from(next).unwrap_or(0)),
        interval_secs: next_refresh.map_or(0, |(_, interval)| interval),
    }
}

/// A group of an enemy's script and where it stands.
struct CandidateGroup {
    scene_id: SceneId,
    group_id: GroupId,
    area: Option<u32>,
    refresh: GroupRefresh,
}

fn monster_candidate(
    world: &World,
    player: Entity,
    weekly_bosses: &WeeklyBossRules,
    source: &CandidateGroup,
    script: &GroupScript,
    monster: &MonsterScript,
) -> Candidate {
    let CandidateGroup { scene_id, group_id, area, refresh } = *source;
    let area = monster.area_id.or(area);
    let is_area_locked = area.is_some_and(|area| !is_area_unlocked(world, player, scene_id, area));
    let chest = boss_chest(script, monster.config_id);
    let resin = chest.map_or(0, |(_, chest)| chest.resin);
    let max_boss_chest_num = chest.map_or(0, |(_, chest)| chest.take_num);
    let boss_chest_num = chest.map_or(0, |(config, _)| {
        boss_chest_takes(world, player, scene_id, group_id, config)
    });
    let weekly = is_weekly_boss_chest(weekly_bosses, None, scene_id, group_id);
    let discount = weekly.then(|| discount_info(world, player, weekly_bosses, resin));

    Candidate {
        scene_id,
        group_id,
        monster_id: monster.monster_id,
        pos: monster.pos,
        level: monster.level,
        is_alive: refresh.is_due || is_alive(world, scene_id, group_id, monster.config_id),
        is_area_locked,
        next_refresh_secs: refresh.next_secs,
        refresh_interval_secs: refresh.interval_secs,
        resin,
        boss_chest_num,
        max_boss_chest_num,
        weekly_boss_resin_discount_info: discount,
    }
}

/// The boss chest naming the monster in the group script.
fn boss_chest(script: &GroupScript, monster: ConfigId) -> Option<(ConfigId, BossChestConfig)> {
    let mut chests = script
        .gadgets
        .iter()
        .filter_map(|gadget| Some((gadget.config_id, gadget.boss_chest?)));
    chests.find(|(_, chest)| chest.monster_config_id == monster)
}

fn info(candidate: &Candidate) -> InvestigationMonsterInfo {
    InvestigationMonsterInfo {
        is_alive: candidate.is_alive,
        level: candidate.level,
        pos: Some(vector(candidate.pos)),
        is_area_locked: candidate.is_area_locked,
        next_refresh_time: candidate.next_refresh_secs,
        refresh_interval: candidate.refresh_interval_secs,
        resin: candidate.resin,
        boss_chest_num: candidate.boss_chest_num,
        max_boss_chest_num: candidate.max_boss_chest_num,
        weekly_boss_resin_discount_info: candidate.weekly_boss_resin_discount_info.clone(),
        monster_basic_info: Some(InvestigationMonsterBasicInfo {
            group_id: candidate.group_id.0,
            scene_id: candidate.scene_id.0,
            monster_id: candidate.monster_id.0,
            ..InvestigationMonsterBasicInfo::default()
        }),
        ..InvestigationMonsterInfo::default()
    }
}

/// The 7.2 client reads only `investigation_monster_list`, so every candidate goes in, best first.
fn monster(
    world: &World,
    player: Entity,
    row: &InvestigationMonsterRow,
    mut found: Vec<Candidate>,
) -> InvestigationMonster {
    let scene_id = WorldFacts::of(world, player).scene_id;
    let pos = world
        .get::<PlayerLocation>(player)
        .map_or(Vec3::default(), |location| location.pos);
    best_first(&mut found, scene_id, pos);

    let mut monster = InvestigationMonster {
        id: row.id,
        city_id: row.city_id,
        investigation_monster_list: found.iter().map(info).collect(),
        ..InvestigationMonster::default()
    };
    if let Some(best) = found.first() {
        monster.level = best.level;
        monster.is_alive = best.is_alive;
        monster.pos = Some(vector(best.pos));
        monster.is_area_locked = best.is_area_locked;
        monster.next_refresh_time = best.next_refresh_secs;
        monster.scene_id = best.scene_id.0;
        monster.group_id = best.group_id.0;
        monster.monster_id = best.monster_id.0;
    }

    monster
}

/// The enemy's listing: hidden, locked or open with its candidates.
///
/// `None` leaves it out.
fn status(
    world: &mut World,
    player: Entity,
    row: &InvestigationMonsterRow,
    is_for_mark: bool,
) -> Option<InvestigationMonster> {
    match investigation::monster_listing(world, player, row, is_for_mark) {
        MonsterListing::Hidden => None,
        MonsterListing::Locked(lock_state) => Some(InvestigationMonster {
            id: row.id,
            city_id: row.city_id,
            lock_state,
            ..InvestigationMonster::default()
        }),
        MonsterListing::Open => {
            let found = candidates(world, player, row);
            if found.is_empty() {
                debug!(
                    "enemy {} has no monster in its group scripts; left out",
                    row.id
                );
                return None;
            }

            Some(monster(world, player, row, found))
        }
    }
}

/// Lists each enemy of the requested cities.
fn on_get_investigation_monster(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetInvestigationMonsterReq,
) -> GetInvestigationMonsterRsp {
    let data = world.resource::<GameData>().0.clone();
    let rows = data
        .exploration()
        .investigation_monsters
        .iter()
        .filter(|row| req.city_id_list.contains(&row.city_id));

    let mut monster_list = Vec::new();
    for row in rows {
        monster_list.extend(status(world, ctx.player, row, req.is_for_mark));
    }

    GetInvestigationMonsterRsp {
        monster_list,
        is_for_mark: req.is_for_mark,
        ..GetInvestigationMonsterRsp::default()
    }
}

/// Refreshes whoever tracks this monster and stands in its scene.
fn tracked_monster_died(world: &mut World, event: &MonsterDied) {
    let Some(scene_id) = world.get::<SceneRoot>(event.scene).map(|root| root.id) else {
        return;
    };

    let killed = (scene_id, event.group_id, event.monster_id);
    refresh_trackers(world, |world, player, tracked| {
        let here = WorldFacts::of(world, player).scene_id == tracked.scene_id;
        here && (tracked.scene_id, tracked.group_id, tracked.monster_id) == killed
    });
}

fn daily_investigation_on_entry(world: &mut World, event: &TransferFinished) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    investigation::on_entered_scene(world, player);
}

fn michiae_on_entry(world: &mut World, event: &TransferFinished) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    michiae::post_enter_scene(world, player, event.scene_id);
}

/// Refreshes whoever tracks a monster of a replaced group.
fn tracked_groups_replaced(world: &mut World, event: &GroupsReplaced) {
    refresh_trackers(world, |_, _, tracked| event.old.contains(&tracked.group_id));
}

fn refresh_trackers(world: &mut World, affected: impl Fn(&World, Entity, &TrackedMonster) -> bool) {
    let players: Vec<Entity> = world
        .resource::<PlayerIndex>()
        .iter()
        .map(|(_, player)| player)
        .collect();
    for player in players {
        let Some(tracked) = investigation::tracked(world, player) else {
            continue;
        };
        if affected(world, player, &tracked) {
            refresh_tracking(world, player, tracked.id);
        }
    }
}

/// The tracker hears the enemy's status, even when it died.
fn refresh_tracking(world: &mut World, player: Entity, enemy: u32) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.exploration().investigation_monsters.get(enemy) else {
        return;
    };

    let Some(monster) = status(world, player, row, false) else {
        debug!("tracked enemy {enemy} has no status; nothing sent");
        return;
    };

    investigation::retrack(world, player, &monster);
    let notify = InvestigationMonsterUpdateNotify {
        investigation_monster: Some(monster),
        ..InvestigationMonsterUpdateNotify::default()
    };

    send(world, Recipient::Player(uid), notify);
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use open_shen_ecs::persist::WorldRole;
    use open_shen_ecs::world::WorldInit;
    use open_shen_feature_exploration::city::{Cities, CityRecord};
    use open_shen_feature_exploration::material_hint::TrackedSpecialty;
    use open_shen_feature_exploration::open_world::group_link::{GroupLinks, LinkedBundle};
    use open_shen_feature_exploration::open_world::regional_play::death_zone::DeathZones;
    use open_shen_lua::{SandboxSpec, ScriptCache, Vm, VmLimits};
    use open_shen_player_core::dungeon_records::count_boss_chest_take;
    use open_shen_player_quest::daily::DailyTasks;
    use open_shen_proto::game::{
        DeathZoneInfoNotify, GroupLinkAllNotify, InvestigationQuestDailyNotify, MaterialHintNotify,
        MaterialHintReq, RegionalPlayInfoNotify, WorldAllRoutineTypeNotify,
        WorldOwnerBlossomBriefInfoNotify, WorldOwnerDailyTaskNotify,
    };
    use open_shen_resources::{
        AbilityTables, AnimalEntity, AreaPolygon, AvatarTables, CityLevelupAction, CityLevelupRow,
        CityRow, CommonPolygon, CommonPolygons, DeathZoneConfig, DropTables, DungeonTables,
        EnvAnimalGatherRow, ExplorationTables, GadgetRow, GadgetTables, GatherRow,
        GroupLinksBundleRow, HuntingClueGatherRow, HuntingClueMonsterRow, HuntingGroupRow,
        ItemTables, MonsterRow, MonsterTables, PolygonKind, QuestTables, RefreshPolicyRow,
        RefreshType, RegionalPlayConfig, RegionalPlayConfigs, RegionalPlayType, ResourcePack,
        SceneRow, SceneTables, Table, WatcherTables, WeaponTables, WidgetTables, WorldAreaAction,
    };
    use open_shen_types::{ClientSeq, ItemCount, ItemId, SceneType, UnixMillis, Vec2};
    use open_shen_world_combat::HpReason;
    use open_shen_world_gadget::gadget::death::die_by_script;
    use open_shen_world_gadget::interact::EnvAnimalCaught;
    use open_shen_world_gadget::kill_monster;
    use open_shen_world_group::api::member;
    use open_shen_world_group::group::GroupOrigin;
    use open_shen_world_group::load::{GroupLoadConfig, UnloadReason, load_group, unload_group};
    use open_shen_world_group::scripts::vm::ScriptInputs;
    use open_shen_world_group::scripts::{MemberLevels, RowLevel, load_scene_scripts};
    use open_shen_world_scene::aoi::{VisionLevel, VisionSpec, VisionTable};
    use open_shen_world_scene::enter::TransferReason;
    use open_shen_world_scene::scene::{
        SceneLayout, SceneLayouts, despawn_scene, get_or_spawn_scene_of_kind,
    };
    #[cfg(feature = "feature-activity")]
    use open_shen_world_scene::world::{OwnedWorld, SceneLocation};

    use super::*;
    use crate::preset::sought_members;

    const OWNER: Uid = Uid(1);
    const GUEST: Uid = Uid(2);
    const BIG_WORLD: SceneId = SceneId(3);
    const CAMP: GroupId = GroupId(7);
    /// In no block, so no script names it.
    const UNSCRIPTED: GroupId = GroupId(8);
    const CHEST: GadgetId = GadgetId(70210101);
    const CHEST_CONFIG: ConfigId = ConfigId(3);
    /// 7.2's one `ACTIVATE_ITEM` old id, Mondstadt level 2's inactive wind current.
    const INACTIVE_WIND: GadgetId = GadgetId(70220012);
    const ACTIVE_WIND: GadgetId = GadgetId(70220011);
    const WIND_CONFIG: ConfigId = ConfigId(5);
    /// Holds the camp's block `area`.
    const CAMP_CITY: CityId = CityId(1);
    const HILI: MonsterId = MonsterId(21010101);
    /// What the pack's animal row has a catch of `HILI` give.
    const ANIMAL_ITEM: ItemId = ItemId(101225);
    const ORE: GadgetId = GadgetId(70520009);
    const ORE_CONFIG: ConfigId = ConfigId(7);
    const ORE_ITEM: ItemId = ItemId(100016);
    /// The ore's in `CAMP_SCRIPT`.
    const ORE_POINT_TYPE: u32 = 2001;
    /// In the camp's second suite, which the first load leaves unspawned.
    const LATE_HILI: ConfigId = ConfigId(2);
    const AREA: u32 = 1;
    const CHEST_EXP: u32 = 5;
    /// A gadget its interact row drives, in the camp's unspawned second suite.
    const TEMPLE_CONFIG: ConfigId = ConfigId(4);
    const TEMPLE_EXP: u32 = 14;
    /// The camp's `refresh_id = 1`, an interval policy.
    const REFRESH_SECS: u32 = 300;
    const ENEMY_IN_CAMP: u32 = 1;
    const ENEMY_NOWHERE: u32 = 2;
    const CAMP_BUNDLE: u32 = 20160112;

    const SCENE_3: &str = "
scene_config = {
    begin_pos = { x = 0.0, z = 0.0 },
    size = { x = 2000.0, z = 2000.0 },
    vision_anchor = { x = 0.0, z = 0.0 }
}
blocks = { 1 }
block_rects = { { min = { x = 0.0, z = 0.0 }, max = { x = 2000.0, z = 2000.0 } } }
";

    const BLOCK_1: &str =
        "groups = { { id = 7, area = 1, refresh_id = 1, pos = { x = 150, y = 0, z = 150 } } }";

    const CAMP_SCRIPT: &str = r#"
monsters = {
    { config_id = 1, monster_id = 21010101, pos = { x = 150, y = 0, z = 150 }, level = 1 },
    { config_id = 2, monster_id = 21010101, pos = { x = 160, y = 0, z = 150 }, level = 1 },
}
gadgets = {
    { config_id = 3, gadget_id = 70210101, pos = { x = 151, y = 0, z = 152 }, level = 1,
      explore = { name = "chest", exp = 5 }, area_id = 1 },
    { config_id = 4, gadget_id = 70210101, pos = { x = 155, y = 0, z = 152 }, level = 1,
      interact_id = 2, explore = { name = "temple", exp = 14 }, area_id = 1 },
    { config_id = 5, gadget_id = 70220012, pos = { x = 157, y = 0, z = 152 }, level = 1 },
    { config_id = 6, gadget_id = 70210101, pos = { x = 158, y = 0, z = 152 }, level = 1,
      boss_chest = { monster_config_id = 1, resin = 40, life_time = 0, take_num = 1 } },
    { config_id = 7, gadget_id = 70520009, pos = { x = 150, y = 0, z = 155 }, level = 1,
      point_type = 2001 },
}
init_config = { suite = 1 }
suites = {
    { monsters = { 1 }, gadgets = { 3, 5, 7 }, rand_weight = 100 },
    { monsters = { 2 }, gadgets = { 4 }, rand_weight = 100 },
}
"#;

    fn vision_table() -> VisionTable {
        let spec = |grid_width_m, range_m| VisionSpec { grid_width_m, range_m };
        VisionTable::from_rows(&[
            (VisionLevel::Normal, spec(100, 250)),
            (VisionLevel::LittleRemote, spec(250, 500)),
            (VisionLevel::Remote, spec(500, 1000)),
            (VisionLevel::Super, spec(1000, 4000)),
            (VisionLevel::Nearby, spec(20, 40)),
            (VisionLevel::SuperNearby, spec(10, 20)),
        ])
        .unwrap()
    }

    fn enemy(id: u32, group_id: GroupId) -> InvestigationMonsterRow {
        InvestigationMonsterRow {
            id,
            city_id: 1,
            monster_id_list: vec![HILI],
            group_id_list: vec![group_id],
            ..InvestigationMonsterRow::default()
        }
    }

    fn scene_row(scene_type: SceneType) -> SceneRow {
        SceneRow { id: BIG_WORLD, scene_type, ..SceneRow::default() }
    }

    fn pack() -> ResourcePack {
        pack_with_scenes(vec![scene_row(SceneType::World)])
    }

    fn pack_with_scenes(scenes: Vec<SceneRow>) -> ResourcePack {
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_ability(AbilityTables::default());
        pack.set_avatar(AvatarTables::default());
        pack.set_weapon(WeaponTables::default());
        pack.set_item(ItemTables::default());
        pack.set_dungeon(DungeonTables::default());
        pack.set_drops(DropTables::default());
        let city = CityRow {
            city_id: CAMP_CITY.0,
            area_id_vec: vec![AREA],
            ..CityRow::default()
        };
        let interval = RefreshPolicyRow {
            id: 1,
            refresh_type: RefreshType::Interval,
            time: vec![REFRESH_SECS],
        };

        pack.set_scene(SceneTables {
            scenes: Table::from_rows("scenes", scenes).unwrap(),
            cities: Table::from_rows("cities", vec![city]).unwrap(),
            refresh_policies: Table::from_rows("refresh policies", vec![interval]).unwrap(),
            ..SceneTables::default()
        });

        let chest = GadgetRow {
            id: CHEST,
            gadget_type: "Chest".to_owned(),
            ..GadgetRow::default()
        };

        let wind = |id| GadgetRow {
            id,
            gadget_type: "AmberWind".to_owned(),
            ..GadgetRow::default()
        };

        let ore = GadgetRow {
            id: ORE,
            gadget_type: "GatherObject".to_owned(),
            ..GadgetRow::default()
        };
        let ore_point = GatherRow {
            point_type: ORE_POINT_TYPE,
            gadget_id: ORE,
            item_id: ORE_ITEM,
            ..GatherRow::default()
        };

        let gadgets = vec![chest, wind(ACTIVE_WIND), wind(INACTIVE_WIND), ore];
        pack.set_gadget(GadgetTables {
            gadgets: Table::from_rows("gadgets", gadgets).unwrap(),
            gathers: Table::from_rows("gathers", vec![ore_point]).unwrap(),
            ..GadgetTables::default()
        });

        let hili = MonsterRow {
            id: HILI,
            monster_type: "MONSTER_ORDINARY".to_owned(),
            ..MonsterRow::default()
        };

        let animal = EnvAnimalGatherRow {
            animal_id: HILI.0,
            entity_type: AnimalEntity::Monster,
            gather_items: vec![ItemCount { item: ANIMAL_ITEM, count: 1 }],
            ..EnvAnimalGatherRow::default()
        };

        pack.set_monster(MonsterTables {
            monsters: Table::from_rows("monsters", vec![hili]).unwrap(),
            env_animal_gathers: Table::from_rows("animals", vec![animal]).unwrap(),
            ..MonsterTables::default()
        });

        let enemies = vec![enemy(ENEMY_IN_CAMP, CAMP), enemy(ENEMY_NOWHERE, UNSCRIPTED)];
        let bundle = GroupLinksBundleRow {
            id: CAMP_BUNDLE,
            group_list: vec![CAMP],
            hint_group: CAMP,
            ..GroupLinksBundleRow::default()
        };

        let activate = CityLevelupAction {
            kind: WorldAreaAction::ActivateItem,
            param1_vec: vec![INACTIVE_WIND.0],
            param2_vec: vec![ACTIVE_WIND.0],
        };

        let level_2 = CityLevelupRow {
            city_id: CAMP_CITY.0,
            level: 2,
            action_vec: vec![activate],
            ..CityLevelupRow::default()
        };

        pack.set_exploration(ExplorationTables {
            investigation_monsters: Table::from_rows("enemies", enemies).unwrap(),
            group_link_bundles: Table::from_rows("bundles", vec![bundle]).unwrap(),
            city_levelups: Table::from_rows("city levels", vec![level_2]).unwrap(),
            ..ExplorationTables::default()
        });

        pack.set_watcher(WatcherTables::default());
        pack.set_widget(WidgetTables::default());
        pack.set_quest(QuestTables::default());

        pack
    }

    fn script_cache() -> Arc<ScriptCache> {
        let files = [
            ("Scene/3/scene3.lua", SCENE_3),
            ("Scene/3/scene3_block1.lua", BLOCK_1),
            ("Scene/3/scene3_group7.lua", CAMP_SCRIPT),
            ("Scene/groups_replacement.lua", "replacements = {}"),
        ];
        ScriptCache::preload(
            files
                .into_iter()
                .map(|(path, source)| (path.to_owned(), source.as_bytes().to_vec())),
        )
    }

    fn scene_scripts(cache: &Arc<ScriptCache>) -> SceneScripts {
        let sandbox = SandboxSpec {
            constants: [
                open_shen_world_group::consts::SANDBOX_TABLES,
                open_shen_world_gadget::SANDBOX_TABLES,
            ]
            .concat(),
        };

        let mut startup = Vm::new(cache.clone(), &sandbox, VmLimits::default()).unwrap();
        let mut levels = MemberLevels::default();
        let normal = RowLevel::Level(VisionLevel::Normal);
        levels.gadgets.insert(CHEST, normal);
        levels.gadgets.insert(INACTIVE_WIND, normal);
        levels.gadgets.insert(ACTIVE_WIND, normal);
        levels.gadgets.insert(ORE, normal);
        levels.monsters.insert(HILI, normal);
        levels.sought = sought_members(&pack());
        let config = GroupLoadConfig::default();

        load_scene_scripts(
            &mut startup,
            &[BIG_WORLD],
            &levels,
            &vision_table(),
            &config,
        )
    }

    /// The owner's big world with a guest in it, both in scene 3, and the camp loaded.
    struct Harness {
        world: World,
        registry: Arc<Registry>,
        react: Schedule,
        owner: Entity,
        guest: Entity,
        camp: Entity,
    }

    impl Harness {
        fn new() -> Self {
            let cache = script_cache();
            let scripts = scene_scripts(&cache);
            let inputs = ScriptInputs { cache, limits: VmLimits::default() };
            let layout = SceneLayout {
                begin: Vec2::new(0.0, 0.0),
                size: Vec2::new(2000.0, 2000.0),
                born_pos: Vec3::ZERO,
                born_rot: Vec3::ZERO,
                die_y: -500.0,
            };

            let mut registrar = Registrar::new();
            registrar.add(open_shen_script_world_gadget::PLUGIN);
            registrar.add(open_shen_feature_exploration::PLUGIN);
            material_hint::register(&mut registrar);
            let registry = Arc::new(registrar.finish().unwrap());
            let init = WorldInit {
                owner: OWNER,
                kind: WorldKind::Big,
                seed: 7,
                data: Arc::new(pack()),
                now: UnixMillis(1_700_000_000_000),
            };

            let parts = registry.new_world(&init, &|world| {
                world.insert_resource(vision_table());
                world.insert_resource(inputs.clone());
                world.insert_resource(scripts.clone());
                world.insert_resource(GroupLoadConfig::default());
                world.insert_resource(SceneLayouts(Arc::new([(BIG_WORLD, layout)].into())));
                world.insert_resource(CityLevelRead(owner_city_level));
            });

            let mut world = parts.world;
            let mut restore = |uid, role| {
                let save = SaveEnvelope::default();
                let player = registry
                    .restore_player(&mut world, uid, &save, role)
                    .unwrap();
                let facts = WorldFacts { scene_id: BIG_WORLD, ..WorldFacts::default() };
                world.entity_mut(player).insert(facts);

                player
            };

            let owner = restore(OWNER, WorldRole::Owner);
            let guest = restore(GUEST, WorldRole::Guest);
            let scene =
                get_or_spawn_scene_of_kind(&mut world, BIG_WORLD, SceneKind::BigWorld).unwrap();
            let camp = load_group(&mut world, scene, CAMP, GroupOrigin::Block).unwrap();

            let mut harness = Self {
                world,
                registry,
                react: parts.react,
                owner,
                guest,
                camp,
            };

            harness.settle();

            harness
        }

        fn settle(&mut self) {
            settle(
                &mut self.world,
                self.registry.routes(),
                &mut self.react,
                SettleLimits::default(),
            );
        }

        fn make_camp_a_pattern_group(&mut self) {
            let mut group = self.world.get_mut::<Group>(self.camp).unwrap();
            group.origin = GroupOrigin::Pattern { pattern_id: 1, parent_quest: 0 };
        }

        fn open_chest(&mut self, uid: Uid) {
            let opened = ChestOpened {
                uid,
                gadget_id: CHEST,
                group_id: CAMP,
                config_id: CHEST_CONFIG,
            };
            chest_opened(&mut self.world, &opened);
        }

        /// The owner tracks an item; answers each marked area's count.
        fn track(&mut self, item: ItemId) -> Vec<u32> {
            self.world.resource_mut::<Outbox>().take();
            let ctx = HandlerCtx {
                uid: OWNER,
                player: self.owner,
                client_seq: ClientSeq(1),
                sent_ms: None,
            };
            let req = MaterialHintReq { item_id: item.0, ..MaterialHintReq::default() };
            material_hint::on_material_hint(&mut self.world, &ctx, req);

            self.marked()
        }

        /// The areas of the one hint sent, as how many each still holds.
        fn marked(&mut self) -> Vec<u32> {
            let sent = self.world.resource_mut::<Outbox>().take();
            let mut hints = sent
                .into_iter()
                .filter_map(|sent| MaterialHintNotify::try_from(sent.packet).ok());
            let hint = hints.next().expect("a hint is sent");
            assert!(hints.next().is_none());

            hint.hints.iter().map(|area| area.collectible).collect()
        }

        fn gather(&mut self, uid: Uid) {
            let event = Gathered {
                uid,
                gadget: Entity::PLACEHOLDER,
                gadget_id: CHEST,
                group_id: CAMP,
                config_id: CHEST_CONFIG,
                item: open_shen_types::ItemId(0),
                area_id: 0,
                point_type: 0,
            };
            gathered(&mut self.world, &event);
        }

        fn camp_gadget(&self, config: ConfigId) -> Option<Entity> {
            member(&self.world, self.camp, MemberKind::Gadget, config)
        }

        fn swap_wind(&mut self, uid: Uid, city_id: CityId) {
            let intent = CityActionRequested {
                uid,
                city_id,
                scene_id: BIG_WORLD,
                old_gadget_id: INACTIVE_WIND.0,
            };
            city_action_requested(&mut self.world, intent);
        }

        fn reach_city_level(&mut self, player: Entity, level: u32) {
            let record = CityRecord { level, crystals: 0 };
            let mut cities = self.world.get_mut::<Cities>(player).unwrap();
            cities.0.insert(CAMP_CITY, record);
        }

        fn wind_id(&self) -> GadgetId {
            let wind = self.camp_gadget(WIND_CONFIG).unwrap();
            self.world.get::<Gadget>(wind).unwrap().gadget_id
        }

        fn interact(&mut self, uid: Uid, config_id: ConfigId) {
            let event = GadgetInteracted {
                uid,
                gadget_id: CHEST,
                group_id: CAMP,
                config_id,
                kind: InteractKind::Consume,
                interact_id: Some(1),
            };
            gadget_interacted(&mut self.world, &event);
        }

        /// The camp's first monster, the one the first suite spawns.
        fn first_place(&mut self) -> Candidate {
            let data = self.world.resource::<GameData>().0.clone();
            let row = data.exploration().investigation_monsters.get(ENEMY_IN_CAMP);
            let found = candidates(&mut self.world, self.owner, row.unwrap());

            found.into_iter().find(|place| place.pos.x < 155.0).unwrap()
        }

        fn owner_points(&self) -> Option<u32> {
            explore::area_points(&self.world, self.owner, AREA)
        }

        fn camp_monster_alive(&self, config: ConfigId) -> bool {
            is_alive(&self.world, BIG_WORLD, CAMP, config)
        }

        fn enemies(&mut self) -> Vec<u32> {
            let ctx = HandlerCtx {
                uid: OWNER,
                player: self.owner,
                client_seq: Default::default(),
                sent_ms: None,
            };
            let req = GetInvestigationMonsterReq {
                city_id_list: vec![1],
                ..GetInvestigationMonsterReq::default()
            };
            let rsp = on_get_investigation_monster(&mut self.world, &ctx, req);

            rsp.monster_list.iter().map(|monster| monster.id).collect()
        }

        fn join_guest(&mut self) -> Vec<Outbound> {
            self.world.resource_mut::<Outbox>().take();
            let joined = PlayerJoinedWorld { host: OWNER, uid: GUEST };
            player_joined_world(&mut self.world, &joined);

            self.world.resource_mut::<Outbox>().take()
        }

        fn routine_notifies_after_init_finish(&mut self, uid: Uid) -> usize {
            self.world.resource_mut::<Outbox>().take();
            let finished = SceneInitFinished { uid, scene_id: BIG_WORLD };
            owner_scene_init_finished(&mut self.world, &finished);

            let sent = self.world.resource_mut::<Outbox>().take();
            let notifies = sent
                .into_iter()
                .filter(|sent| WorldAllRoutineTypeNotify::try_from(sent.packet.clone()).is_ok());

            notifies.count()
        }
    }

    #[cfg(feature = "feature-activity")]
    #[test]
    fn a_bundle_mark_measures_from_the_big_world_scene_else_the_owners_main_world_place() {
        let mut harness = Harness::new();
        let (owner, guest) = (harness.owner, harness.guest);
        let saved = Vec3::new(40.0, 0.0, 30.0);
        let here = Vec3::new(5.0, 0.0, 6.0);
        let measure = |harness: &Harness, player| bundle_measure_pos(&harness.world, player);
        let presence = |kind| ScenePresence {
            scene: Entity::PLACEHOLDER,
            scene_id: BIG_WORLD,
            kind,
        };

        let nothing_saved = measure(&harness, owner);
        let mut owned = OwnedWorld::default();
        let location = SceneLocation { pos: saved, ..SceneLocation::default() };
        owned.scenes.entry(BIG_WORLD).or_default().owner_location = Some(location);
        harness.world.entity_mut(owner).insert(owned);
        let logging_in = measure(&harness, owner);
        let at = PlayerLocation { pos: here, ..PlayerLocation::default() };
        harness.world.entity_mut(owner).insert(at);
        harness.world.entity_mut(guest).insert(at);
        harness
            .world
            .entity_mut(owner)
            .insert(presence(SceneKind::Dungeon));
        let in_dungeon = measure(&harness, owner);
        let guest_away = measure(&harness, guest);
        harness
            .world
            .entity_mut(owner)
            .insert(presence(SceneKind::BigWorld));

        assert_eq!(nothing_saved, Vec3::ZERO);
        assert_eq!((logging_in, in_dungeon), (saved, saved));
        assert_eq!(guest_away, Vec3::ZERO);
        assert_eq!(measure(&harness, owner), here);
    }

    #[test]
    fn the_owner_opening_a_chest_adds_its_explore_exp_and_a_guest_adds_nothing() {
        let mut harness = Harness::new();

        harness.open_chest(GUEST);
        assert_eq!(harness.owner_points(), None);
        assert_eq!(
            explore::area_points(&harness.world, harness.guest, AREA),
            None
        );

        harness.open_chest(OWNER);
        assert_eq!(harness.owner_points(), Some(CHEST_EXP));
    }

    #[test]
    fn a_temple_pays_its_explore_exp_once_and_only_to_the_owner() {
        let mut harness = Harness::new();

        harness.interact(GUEST, TEMPLE_CONFIG);
        harness.interact(OWNER, CHEST_CONFIG);
        harness.interact(OWNER, TEMPLE_CONFIG);
        harness.interact(OWNER, TEMPLE_CONFIG);

        assert_eq!(harness.owner_points(), Some(TEMPLE_EXP));
    }

    #[test]
    fn a_tracked_enemys_group_replaced_sends_its_status_to_its_tracker_only() {
        let mut harness = Harness::new();
        let tracked = TrackedMonster {
            id: ENEMY_IN_CAMP,
            scene_id: BIG_WORLD,
            group_id: CAMP,
            monster_id: HILI,
        };

        investigation::set_tracked(&mut harness.world, harness.owner, Some(tracked));
        harness.world.resource_mut::<Outbox>().take();

        let replaced = GroupsReplaced {
            scene_id: BIG_WORLD,
            new: UNSCRIPTED,
            old: vec![CAMP],
        };

        tracked_groups_replaced(&mut harness.world, &replaced);

        let sent = harness.world.resource_mut::<Outbox>().take();
        let [notify] = sent.try_into().unwrap();
        assert_eq!(notify.to, Recipient::Player(OWNER));
        let update = InvestigationMonsterUpdateNotify::try_from(notify.packet).unwrap();
        let enemy = update.investigation_monster.unwrap();
        assert_eq!((enemy.id, enemy.is_alive), (ENEMY_IN_CAMP, true));
        assert_eq!(
            investigation::tracked(&harness.world, harness.owner),
            Some(tracked)
        );
    }

    #[test]
    fn a_killed_enemy_shows_its_groups_next_refresh_and_lives_once_it_passes() {
        let mut harness = Harness::new();
        let loaded = harness.world.resource::<WallClock>().now().as_secs();
        let first = member(
            &harness.world,
            harness.camp,
            MemberKind::Monster,
            ConfigId(1),
        );
        kill_monster(&mut harness.world, first.unwrap(), Some(OWNER));
        harness.settle();

        let killed = harness.first_place();
        let next = loaded + u64::from(REFRESH_SECS);
        let past = UnixMillis((next + 1) * 1000);
        harness.world.resource_mut::<WallClock>().set(past);
        let refreshed = harness.first_place();

        assert!(!killed.is_alive);
        assert_eq!(u64::from(killed.next_refresh_secs), next);
        assert!(refreshed.is_alive);
    }

    #[test]
    fn a_killed_enemy_stays_dead_until_its_refresh_once_its_group_unloads() {
        let mut harness = Harness::new();
        let loaded = harness.world.resource::<WallClock>().now().as_secs();
        let first = member(
            &harness.world,
            harness.camp,
            MemberKind::Monster,
            ConfigId(1),
        );
        kill_monster(&mut harness.world, first.unwrap(), Some(OWNER));
        harness.settle();

        unload_group(&mut harness.world, harness.camp, UnloadReason::OutOfRange);
        harness.settle();
        let unloaded = harness.first_place();

        assert!(!unloaded.is_alive);
        let next = loaded + u64::from(REFRESH_SECS);
        assert_eq!(u64::from(unloaded.next_refresh_secs), next);
    }

    #[test]
    fn go_to_collect_marks_an_animal_that_stands_until_its_catch() {
        let mut harness = Harness::new();
        let marked = harness.track(ANIMAL_ITEM);
        let caught = EnvAnimalCaught {
            uid: OWNER,
            animal_id: HILI.0,
            group_id: CAMP,
            config_id: ConfigId(1),
        };
        material_hint::on_animal_caught(&mut harness.world, &caught);

        assert_eq!(marked, [1]);
        assert!(harness.marked().is_empty());
    }

    #[test]
    fn go_to_collect_drops_a_killed_animal_whoever_killed_it() {
        let mut harness = Harness::new();
        let marked = harness.track(ANIMAL_ITEM);
        let animal = member(
            &harness.world,
            harness.camp,
            MemberKind::Monster,
            ConfigId(1),
        );
        kill_monster(&mut harness.world, animal.unwrap(), Some(GUEST));
        harness.settle();

        assert_eq!(marked, [1]);
        assert!(harness.marked().is_empty());
    }

    #[test]
    fn go_to_collect_drops_mined_ore() {
        let mut harness = Harness::new();
        let marked = harness.track(ORE_ITEM);
        let ore = harness.camp_gadget(ORE_CONFIG).unwrap();
        die_by_script(&mut harness.world, ore, HpReason::SubScript, 1.0);
        harness.settle();

        assert_eq!(marked, [1]);
        assert!(harness.marked().is_empty());
    }

    #[test]
    fn go_to_collect_keeps_a_mark_whose_twin_in_another_scene_was_taken() {
        let mut harness = Harness::new();
        harness.track(ORE_ITEM);
        let mut tracked = harness
            .world
            .get_mut::<TrackedSpecialty>(harness.owner)
            .unwrap();
        tracked.scene = SceneId(20206);
        let before = tracked.clone();

        let picked = Gathered {
            uid: OWNER,
            gadget: Entity::PLACEHOLDER,
            gadget_id: ORE,
            group_id: CAMP,
            config_id: ORE_CONFIG,
            item: ORE_ITEM,
            area_id: 0,
            point_type: ORE_POINT_TYPE,
        };
        emit(&mut harness.world, picked);
        harness.settle();
        let after_pick = harness
            .world
            .get::<TrackedSpecialty>(harness.owner)
            .cloned();

        let ore = harness.camp_gadget(ORE_CONFIG).unwrap();
        die_by_script(&mut harness.world, ore, HpReason::SubScript, 1.0);
        harness.settle();
        let after_death = harness.world.get::<TrackedSpecialty>(harness.owner);

        assert_eq!(after_pick.as_ref(), Some(&before));
        assert_eq!(after_death, Some(&before));
    }

    #[test]
    fn go_to_collect_marks_a_caught_animal_again_once_its_group_is_due() {
        let mut harness = Harness::new();
        let animal = member(
            &harness.world,
            harness.camp,
            MemberKind::Monster,
            ConfigId(1),
        );
        kill_monster(&mut harness.world, animal.unwrap(), Some(OWNER));
        harness.settle();
        unload_group(&mut harness.world, harness.camp, UnloadReason::OutOfRange);
        harness.settle();
        let before = harness.track(ANIMAL_ITEM);

        let mut clock = harness.world.resource_mut::<WallClock>();
        let due = clock
            .now()
            .saturating_add(Duration::from_secs(u64::from(REFRESH_SECS)));
        clock.set(due);

        assert!(before.is_empty());
        assert_eq!(harness.track(ANIMAL_ITEM), [1]);
    }

    #[test]
    fn a_same_scene_transfer_sends_the_daily_investigation_notify() {
        let mut harness = Harness::new();
        harness.world.resource_mut::<Outbox>().take();
        let finished = TransferFinished {
            uid: OWNER,
            scene_id: BIG_WORLD,
            reason: TransferReason::TransPoint,
        };

        daily_investigation_on_entry(&mut harness.world, &finished);

        let sent = harness.world.resource_mut::<Outbox>().take();
        let daily = sent
            .into_iter()
            .filter(|sent| InvestigationQuestDailyNotify::try_from(sent.packet.clone()).is_ok());
        assert_eq!(daily.count(), 1);
    }

    #[test]
    fn a_guest_joining_the_world_gets_the_owners_group_link_bundles() {
        let mut harness = Harness::new();
        harness.world.insert_resource(group_link_reads());
        let links = GroupLinks {
            bundles: [(CAMP_BUNDLE, LinkedBundle::default())].into(),
            ..GroupLinks::default()
        };

        harness.world.entity_mut(harness.owner).insert(links);

        let sent = harness.join_guest();
        assert!(sent.iter().all(|sent| sent.to == Recipient::Player(GUEST)));
        let notify = sent
            .into_iter()
            .find_map(|sent| GroupLinkAllNotify::try_from(sent.packet).ok())
            .unwrap();
        let bundle = &notify.bundle_list[0];
        assert_eq!(
            (bundle.bundle_id, bundle.scene_id),
            (CAMP_BUNDLE, BIG_WORLD.0)
        );
    }

    #[cfg(feature = "feature-activity")]
    #[test]
    fn a_vintage_camp_bundle_is_told_only_once_it_registers() {
        use open_shen_feature_activity::world::group_bundle::{BundleTold, RegisterGroupBundle};
        use open_shen_proto::game::VintageCampGroupBundleRegisterNotify;

        let mut harness = Harness::new();
        let reads = GroupLinkReads {
            open_schedule: |_, _, _| Some(1),
            ..group_link_reads()
        };

        harness.world.insert_resource(reads);
        harness.world.resource_mut::<Outbox>().take();
        let intent = |bundle_id| RegisterGroupBundle {
            uid: OWNER,
            bundle_id,
            activity_id: 1,
            told: BundleTold::VintageCamp,
        };

        let told = |sent: Vec<Outbound>| {
            let notifies = sent.into_iter().filter_map(|sent| {
                VintageCampGroupBundleRegisterNotify::try_from(sent.packet).ok()
            });
            notifies
                .map(|notify| notify.group_bundle_id)
                .collect::<Vec<_>>()
        };

        register_group_bundle(&mut harness.world, intent(CAMP_BUNDLE + 1));
        let refused = harness.world.resource_mut::<Outbox>().take();
        register_group_bundle(&mut harness.world, intent(CAMP_BUNDLE));
        let taken = harness.world.resource_mut::<Outbox>().take();

        assert!(told(refused).is_empty());
        assert_eq!(told(taken), [CAMP_BUNDLE]);
    }

    #[test]
    fn a_city_action_makes_each_old_gadget_again_and_leaves_the_others() {
        let mut harness = Harness::new();
        let wind = harness.camp_gadget(WIND_CONFIG).unwrap();
        let chest = harness.camp_gadget(CHEST_CONFIG);

        harness.swap_wind(OWNER, CAMP_CITY);

        let remade = harness.camp_gadget(WIND_CONFIG).unwrap();
        assert_ne!(remade, wind);
        assert_eq!(harness.camp_gadget(CHEST_CONFIG), chest);
    }

    #[test]
    fn a_wind_below_the_level_naming_a_new_id_keeps_its_own() {
        let harness = Harness::new();

        assert_eq!(harness.wind_id(), INACTIVE_WIND);
    }

    #[test]
    fn a_city_action_remakes_the_wind_as_the_owners_level_names() {
        let mut harness = Harness::new();
        harness.reach_city_level(harness.owner, 2);

        harness.swap_wind(OWNER, CAMP_CITY);

        assert_eq!(harness.wind_id(), ACTIVE_WIND);
    }

    #[test]
    fn a_wind_loaded_after_the_level_spawns_as_the_new_id() {
        let mut harness = Harness::new();
        harness.reach_city_level(harness.owner, 2);
        unload_group(&mut harness.world, harness.camp, UnloadReason::OutOfRange);
        harness.settle();
        let scene = scene_entity(&harness.world, BIG_WORLD).unwrap();

        harness.camp = load_group(&mut harness.world, scene, CAMP, GroupOrigin::Block).unwrap();

        assert_eq!(harness.wind_id(), ACTIVE_WIND);
    }

    #[test]
    fn a_guests_city_level_does_not_change_the_wind() {
        let mut harness = Harness::new();
        harness.reach_city_level(harness.guest, 2);

        harness.swap_wind(OWNER, CAMP_CITY);

        assert_eq!(harness.wind_id(), INACTIVE_WIND);
    }

    #[test]
    fn a_city_action_from_a_guest_or_for_another_city_changes_nothing() {
        let mut harness = Harness::new();
        let wind = harness.camp_gadget(WIND_CONFIG);

        harness.swap_wind(GUEST, CAMP_CITY);
        harness.swap_wind(OWNER, CityId(2));

        assert_eq!(harness.camp_gadget(WIND_CONFIG), wind);
    }

    #[test]
    fn a_guest_joining_the_world_hears_the_owners_routines_before_the_bundles() {
        let mut harness = Harness::new();

        let sent = harness.join_guest();

        let first = sent.first().unwrap();
        assert_eq!(first.to, Recipient::Player(GUEST));
        assert!(WorldAllRoutineTypeNotify::try_from(first.packet.clone()).is_ok());
    }

    #[test]
    fn a_guest_joining_the_world_hears_the_owners_blossoms_after_the_routines() {
        let mut harness = Harness::new();

        let sent = harness.join_guest();

        let second = sent.get(1).unwrap();
        assert_eq!(second.to, Recipient::Player(GUEST));
        assert!(WorldOwnerBlossomBriefInfoNotify::try_from(second.packet.clone()).is_ok());
    }

    #[test]
    fn a_guest_hears_the_owners_death_zones_on_joining_and_on_each_scene_init() {
        let mut harness = Harness::new();
        let zones = DeathZones(BTreeMap::from([(330101, false)]));
        harness.world.entity_mut(harness.owner).insert(zones);

        let joined = harness.join_guest();
        let finished = SceneInitFinished { uid: GUEST, scene_id: BIG_WORLD };
        death_zones_on_scene_init_finished(&mut harness.world, &finished);
        let entered = harness.world.resource_mut::<Outbox>().take();

        for sent in [joined, entered] {
            let (to, notify) = sent
                .into_iter()
                .find_map(|sent| {
                    let notify = DeathZoneInfoNotify::try_from(sent.packet).ok()?;
                    Some((sent.to, notify))
                })
                .unwrap();
            let zone = &notify.death_zone_info_list[..];
            assert_eq!(to, Recipient::Player(GUEST));
            assert_eq!(
                (zone.len(), zone[0].id, zone[0].is_open),
                (1, 330101, false)
            );
        }
    }

    #[test]
    fn the_owner_hears_the_world_routines_on_the_first_scene_init_only() {
        let mut harness = Harness::new();

        let guest = harness.routine_notifies_after_init_finish(GUEST);
        let first = harness.routine_notifies_after_init_finish(OWNER);
        let second = harness.routine_notifies_after_init_finish(OWNER);

        assert_eq!((guest, first, second), (0, 1, 0));
    }

    #[test]
    fn a_relogin_tells_the_owner_the_world_routines_again() {
        let mut harness = Harness::new();
        let first = harness.routine_notifies_after_init_finish(OWNER);

        forget_owner_data(&mut harness.world, harness.owner);
        let relogin = harness.routine_notifies_after_init_finish(OWNER);

        assert_eq!((first, relogin), (1, 1));
    }

    #[test]
    fn the_owner_hears_the_commissions_first_at_the_first_scene_init() {
        let mut harness = Harness::new();
        let commissions = DailyTasks::default();
        harness.world.entity_mut(harness.owner).insert(commissions);
        harness.world.resource_mut::<Outbox>().take();
        let finished = SceneInitFinished { uid: OWNER, scene_id: BIG_WORLD };

        owner_scene_init_finished(&mut harness.world, &finished);

        let sent = harness.world.resource_mut::<Outbox>().take();
        let first = sent.first().unwrap();
        assert_eq!(first.to, Recipient::Player(OWNER));
        assert!(WorldOwnerDailyTaskNotify::try_from(first.packet.clone()).is_ok());
    }

    #[test]
    fn a_guest_joining_the_world_hears_the_owners_commissions_first() {
        let mut harness = Harness::new();
        let commissions = DailyTasks::default();
        harness.world.entity_mut(harness.owner).insert(commissions);

        let sent = harness.join_guest();

        let first = sent.first().unwrap();
        assert_eq!(first.to, Recipient::Player(GUEST));
        assert!(WorldOwnerDailyTaskNotify::try_from(first.packet.clone()).is_ok());
    }

    #[test]
    fn the_owner_hears_its_bundles_after_the_blossoms_on_the_first_scene_init() {
        let mut harness = Harness::new();
        harness.world.resource_mut::<Outbox>().take();
        let finished = SceneInitFinished { uid: OWNER, scene_id: BIG_WORLD };

        owner_scene_init_finished(&mut harness.world, &finished);

        let sent = harness.world.resource_mut::<Outbox>().take();
        let third = sent.get(2).unwrap();
        assert_eq!(third.to, Recipient::Player(OWNER));
        assert!(GroupLinkAllNotify::try_from(third.packet.clone()).is_ok());
    }

    #[test]
    fn a_pattern_group_adds_points_for_a_gather_but_not_for_a_chest() {
        let mut harness = Harness::new();
        harness.make_camp_a_pattern_group();

        harness.open_chest(OWNER);
        assert_eq!(harness.owner_points(), None);

        harness.gather(OWNER);
        assert_eq!(harness.owner_points(), Some(CHEST_EXP));
    }

    #[test]
    fn a_loaded_groups_unspawned_monster_is_alive_and_a_killed_one_is_not() {
        let mut harness = Harness::new();
        assert!(member(&harness.world, harness.camp, MemberKind::Monster, LATE_HILI).is_none());

        assert!(harness.camp_monster_alive(LATE_HILI));

        let first = member(
            &harness.world,
            harness.camp,
            MemberKind::Monster,
            ConfigId(1),
        );
        kill_monster(&mut harness.world, first.unwrap(), Some(OWNER));
        harness.settle();

        assert!(!harness.camp_monster_alive(ConfigId(1)));
    }

    #[test]
    fn an_enemy_with_a_boss_chest_lists_its_resin_and_no_discount_outside_weekly_bosses() {
        let mut harness = Harness::new();
        let data = harness.world.resource::<GameData>().0.clone();
        let row = data.exploration().investigation_monsters.get(ENEMY_IN_CAMP);

        let found = candidates(&mut harness.world, harness.owner, row.unwrap());

        let chests: Vec<(u32, bool)> = found
            .iter()
            .map(|candidate| {
                let discount = candidate.weekly_boss_resin_discount_info.is_some();
                (candidate.resin, discount)
            })
            .collect();
        assert_eq!(chests, [(40, false), (0, false)]);
    }

    #[test]
    fn an_enemy_with_a_boss_chest_lists_the_week_s_takes_of_its_take_num() {
        let mut harness = Harness::new();
        let data = harness.world.resource::<GameData>().0.clone();
        let row = data.exploration().investigation_monsters.get(ENEMY_IN_CAMP);
        let chest = ConfigId(6);
        count_boss_chest_take(&mut harness.world, harness.owner, BIG_WORLD, CAMP, chest);

        let found = candidates(&mut harness.world, harness.owner, row.unwrap());

        let counts: Vec<(u32, u32)> = found
            .iter()
            .map(|candidate| (candidate.boss_chest_num, candidate.max_boss_chest_num))
            .collect();
        assert_eq!(counts, [(1, 1), (0, 0)]);
    }

    #[test]
    fn a_place_lists_its_group_s_refresh_interval() {
        let mut harness = Harness::new();

        assert_eq!(harness.first_place().refresh_interval_secs, REFRESH_SECS);
    }

    #[test]
    fn a_group_without_a_refresh_id_or_its_row_has_no_next_refresh() {
        let mut harness = Harness::new();
        let script = group_script(&mut harness.world, BIG_WORLD, CAMP).unwrap();
        let next =
            |refresh_id| group_next_refresh(&harness.world, BIG_WORLD, CAMP, &script, refresh_id);

        assert_eq!((next(None), next(Some(99))), (None, None));
    }

    #[test]
    fn an_enemy_with_no_place_in_any_group_script_is_left_out() {
        let mut harness = Harness::new();

        assert_eq!(harness.enemies(), [ENEMY_IN_CAMP]);
    }

    #[test]
    fn an_enemy_in_an_unloaded_group_stays_listed_after_an_eviction() {
        let mut harness = Harness::new();
        unload_group(&mut harness.world, harness.camp, UnloadReason::OutOfRange);
        harness.settle();
        let cache = harness.world.resource::<ScriptInputs>().cache.clone();
        cache.evict_idle(Duration::ZERO, Instant::now());

        assert_eq!(harness.enemies(), [ENEMY_IN_CAMP]);
    }

    #[test]
    fn an_enemy_whose_scene_has_no_row_or_is_neither_world_nor_room_is_left_out() {
        let mut harness = Harness::new();
        let mut listed = |scenes| {
            let pack = pack_with_scenes(scenes);
            harness.world.insert_resource(GameData(Arc::new(pack)));

            harness.enemies()
        };

        assert!(listed(vec![scene_row(SceneType::Dungeon)]).is_empty());
        assert!(listed(Vec::new()).is_empty());
        assert_eq!(listed(vec![scene_row(SceneType::Room)]), [ENEMY_IN_CAMP]);
    }

    #[test]
    fn a_killed_enemy_in_a_scene_not_spawned_since_keeps_its_saved_kill_and_refresh() {
        let mut harness = Harness::new();
        let loaded = harness.world.resource::<WallClock>().now().as_secs();
        let first = member(
            &harness.world,
            harness.camp,
            MemberKind::Monster,
            ConfigId(1),
        );
        kill_monster(&mut harness.world, first.unwrap(), Some(OWNER));
        harness.settle();

        unload_group(&mut harness.world, harness.camp, UnloadReason::OutOfRange);
        let scene = scene_entity(&harness.world, BIG_WORLD).unwrap();
        despawn_scene(&mut harness.world, scene);
        harness.settle();
        let place = harness.first_place();

        assert!(!place.is_alive);
        let next = loaded + u64::from(REFRESH_SECS);
        assert_eq!(u64::from(place.next_refresh_secs), next);
    }

    fn at(x: f32, scene: u32, is_alive: bool, is_area_locked: bool) -> Candidate {
        Candidate {
            scene_id: SceneId(scene),
            group_id: GroupId(1),
            monster_id: MonsterId(21010101),
            pos: Vec3 { x, y: 0.0, z: 0.0 },
            level: 1,
            is_alive,
            is_area_locked,
            next_refresh_secs: 0,
            refresh_interval_secs: 0,
            resin: 0,
            boss_chest_num: 0,
            max_boss_chest_num: 0,
            weekly_boss_resin_discount_info: None,
        }
    }

    #[test]
    fn a_place_s_info_carries_its_refresh_interval_and_boss_chest_counts() {
        let place = Candidate {
            refresh_interval_secs: REFRESH_SECS,
            boss_chest_num: 1,
            max_boss_chest_num: 3,
            ..at(0.0, 3, false, false)
        };

        let sent = info(&place);

        let counts = (sent.boss_chest_num, sent.max_boss_chest_num);
        assert_eq!(sent.refresh_interval, REFRESH_SECS);
        assert_eq!(counts, (1, 3));
    }

    fn order(mut candidates: Vec<Candidate>) -> Vec<f32> {
        best_first(&mut candidates, SceneId(3), Vec3::default());
        candidates.iter().map(|candidate| candidate.pos.x).collect()
    }

    #[test]
    fn a_live_enemy_beats_a_dead_one_wherever_it_stands() {
        let dead_here = at(1.0, 3, false, false);
        let alive_locked_away = at(900.0, 5, true, true);

        assert_eq!(order(vec![dead_here, alive_locked_away]), [900.0, 1.0]);
    }

    #[test]
    fn an_unlocked_area_then_this_scene_then_distance_break_ties() {
        let locked = at(1.0, 3, true, true);
        let elsewhere = at(2.0, 5, true, false);
        let far = at(30.0, 3, true, false);
        let near = at(20.0, 3, true, false);

        assert_eq!(
            order(vec![locked, elsewhere, far, near]),
            [20.0, 30.0, 2.0, 1.0]
        );
    }

    const MONSTER_CLUES: GroupId = GroupId(20);
    const GATHER_CLUES: GroupId = GroupId(21);
    const INTERACT_CLUES: GroupId = GroupId(22);
    /// The `refIndex` the loaded clue group drew for this chase.
    const DRAWN_SET: u32 = 5;
    const CLUE_MONSTER: ConfigId = ConfigId(101);
    const ESCORT: ConfigId = ConfigId(102);
    const OTHER_SETS_CLUE: ConfigId = ConfigId(103);
    const CLUE_GATHER: ConfigId = ConfigId(201);
    const DECOY_GATHER: ConfigId = ConfigId(202);

    fn clue_tables() -> ExplorationTables {
        let group = |group_id, point_type| HuntingGroupRow {
            group_id,
            point_type,
            ..HuntingGroupRow::default()
        };

        let monster =
            |config_id: ConfigId, monster_group_id, is_clue_monster| HuntingClueMonsterRow {
                config_id: config_id.0,
                monster_group_id,
                is_clue_monster,
                ..HuntingClueMonsterRow::default()
            };

        let gather = |config_id: ConfigId, is_clue_gather| HuntingClueGatherRow {
            config_id: config_id.0,
            gather_group_id: DRAWN_SET,
            is_clue_gather,
            ..HuntingClueGatherRow::default()
        };

        let groups = vec![
            group(MONSTER_CLUES, HuntingPointType::Monster),
            group(GATHER_CLUES, HuntingPointType::Gather),
            group(INTERACT_CLUES, HuntingPointType::Interact),
        ];
        let monsters = vec![
            monster(CLUE_MONSTER, DRAWN_SET, true),
            monster(ESCORT, DRAWN_SET, false),
            monster(OTHER_SETS_CLUE, DRAWN_SET + 1, true),
        ];
        let gathers = vec![gather(CLUE_GATHER, true), gather(DECOY_GATHER, false)];

        ExplorationTables {
            hunting_groups: Table::from_rows("groups", groups).unwrap(),
            hunting_clue_monsters: Table::from_rows("monsters", monsters).unwrap(),
            hunting_clue_gathers: Table::from_rows("gathers", gathers).unwrap(),
            ..ExplorationTables::default()
        }
    }

    fn chase_in(group: GroupId) -> OngoingHunt {
        OngoingHunt {
            started: true,
            loaded_group: Some(group),
            ref_index: DRAWN_SET,
            ..OngoingHunt::default()
        }
    }

    #[test]
    fn only_the_drawn_sets_clue_monster_finishes_a_monster_clue() {
        let (tables, hunt) = (clue_tables(), chase_in(MONSTER_CLUES));
        let finishes =
            |config_id| finishes_clue(&tables, &hunt, MONSTER_CLUES, ClueAct::Killed(config_id));

        assert!(finishes(CLUE_MONSTER));
        assert!(!finishes(ESCORT));
        assert!(!finishes(OTHER_SETS_CLUE));
    }

    #[test]
    fn the_clue_gather_and_a_quest_gadget_use_finish_only_their_own_kind_of_clue() {
        let tables = clue_tables();
        let gathers = chase_in(GATHER_CLUES);
        let interact = chase_in(INTERACT_CLUES);

        let gathered = ClueAct::Gathered;
        assert!(finishes_clue(
            &tables,
            &gathers,
            GATHER_CLUES,
            gathered(CLUE_GATHER)
        ));
        assert!(!finishes_clue(
            &tables,
            &gathers,
            GATHER_CLUES,
            gathered(DECOY_GATHER)
        ));
        assert!(!finishes_clue(
            &tables,
            &gathers,
            GATHER_CLUES,
            ClueAct::Interacted
        ));
        assert!(finishes_clue(
            &tables,
            &interact,
            INTERACT_CLUES,
            ClueAct::Interacted
        ));
        let killed = ClueAct::Killed(CLUE_MONSTER);
        assert!(!finishes_clue(&tables, &interact, INTERACT_CLUES, killed));
    }

    #[test]
    fn a_group_other_than_the_loaded_one_finishes_no_clue() {
        let (tables, hunt) = (clue_tables(), chase_in(GATHER_CLUES));
        let act = ClueAct::Interacted;
        assert!(!finishes_clue(&tables, &hunt, INTERACT_CLUES, act));
    }

    #[test]
    fn a_city_level_reaches_quests_as_a_step_up_from_the_level_before() {
        let changed = CityLevelChanged { uid: OWNER, city_id: CityId(1), level: 3 };

        let up = QuestTrigger::CityLevelUp { city_id: 1, last_level: 2, level: 3 };
        assert_eq!(city_level_trigger(&changed), up);
    }

    /// The fixture pack with Michiae Matsuri bound to the big world.
    fn regional_play_pack() -> ResourcePack {
        let play = RegionalPlayConfig {
            name: String::new(),
            play_type: RegionalPlayType::MichiaeMatsuri,
            bind_scene: BIG_WORLD,
            ability_group_name_list: Vec::new(),
            is_team: true,
            var_list: Vec::new(),
            offering_id: 0,
            sgvs: Default::default(),
        };

        let plays = BTreeMap::from([("MichiaeMatsuri".to_owned(), play)]);
        let tables = ExplorationTables {
            regional_plays: RegionalPlayConfigs::new("plays", plays).unwrap(),
            ..ExplorationTables::default()
        };

        let mut pack = crate::runtime::testing::fixture_pack();
        pack.set_exploration(tables);

        pack
    }

    #[test]
    fn leaving_the_world_ends_the_held_play_with_its_disabled_notify() {
        let mut registrar = Registrar::new();
        registrar.add(open_shen_world_gadget::PLUGIN);
        registrar.add(open_shen_feature_exploration::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let mut world = crate::coop::testing::world(&registry, OWNER);
        world.insert_resource(GameData(Arc::new(regional_play_pack())));
        crate::coop::testing::player(&mut world, &registry, OWNER, SceneKind::BigWorld);
        let entered = SceneInitFinished { uid: OWNER, scene_id: BIG_WORLD };
        regional_plays_on_scene_init_finished(&mut world, &entered);
        crate::coop::testing::sent(&mut world);

        registry.extract_player(&mut world, OWNER).unwrap();

        let sent = crate::coop::testing::sent(&mut world).into_iter();
        let notifies = sent.filter_map(|(_, packet)| RegionalPlayInfoNotify::try_from(packet).ok());
        let ended: Vec<_> = notifies
            .map(|notify| (notify.play_name, notify.is_enabled))
            .collect();
        assert_eq!(ended, [("MichiaeMatsuri".to_owned(), false)]);
    }

    const DEATH_ZONE: u32 = 330101;

    /// The fixture pack with a death zone over the big world's corner round the origin.
    fn death_zone_pack() -> ResourcePack {
        let zone = DeathZoneConfig {
            id: DEATH_ZONE,
            polygon_list: vec![DEATH_ZONE],
            ..DeathZoneConfig::default()
        };

        let corners = [(-10.0, -10.0), (10.0, -10.0), (10.0, 10.0), (-10.0, 10.0)];
        let polygon = CommonPolygon {
            id: DEATH_ZONE,
            kind: PolygonKind::DeathZone,
            shape: AreaPolygon {
                road_points: corners.map(|(x, z)| Vec3::new(x, 0.0, z)).to_vec(),
            },
            heights: None,
        };

        let polygons = CommonPolygons { polygons: vec![polygon] };

        let mut pack = crate::runtime::testing::fixture_pack();
        pack.set_exploration(ExplorationTables {
            death_zones: Table::from_rows("death zones", vec![zone]).unwrap(),
            ..ExplorationTables::default()
        });

        pack.set_scene(SceneTables {
            scenes: Table::from_rows("scenes", vec![scene_row(SceneType::World)]).unwrap(),
            common_polygons: [(BIG_WORLD, polygons)].into(),
            ..SceneTables::default()
        });

        pack
    }

    fn zones_told(world: &mut World) -> Vec<u32> {
        let sent = crate::coop::testing::sent(world).into_iter();
        let notifies = sent.filter_map(|(_, packet)| PlayerDeathZoneNotify::try_from(packet).ok());

        notifies.map(|notify| notify.cur_death_zone_id).collect()
    }

    #[test]
    fn a_scene_entry_tells_the_zone_it_lands_in_at_once_and_only_on_a_change() {
        let mut registrar = Registrar::new();
        registrar.add(open_shen_world_gadget::PLUGIN);
        registrar.add(open_shen_feature_exploration::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let mut world = crate::coop::testing::world(&registry, OWNER);
        world.insert_resource(GameData(Arc::new(death_zone_pack())));
        let player =
            crate::coop::testing::player(&mut world, &registry, OWNER, SceneKind::BigWorld);
        crate::coop::testing::sent(&mut world);
        let entered = SceneInitFinished { uid: OWNER, scene_id: BIG_WORLD };

        regional_plays_on_scene_init_finished(&mut world, &entered);
        let inside = zones_told(&mut world);
        regional_plays_on_scene_init_finished(&mut world, &entered);
        let again = zones_told(&mut world);
        let away = PlayerLocation {
            pos: Vec3::new(50.0, 0.0, 50.0),
            ..PlayerLocation::default()
        };

        world.entity_mut(player).insert(away);
        regional_plays_on_scene_init_finished(&mut world, &entered);
        let outside = zones_told(&mut world);

        assert_eq!(inside, [DEATH_ZONE]);
        assert!(again.is_empty());
        assert_eq!(outside, [0]);
    }

    #[cfg(feature = "feature-activity")]
    #[test]
    fn a_schedule_replacing_a_live_one_registers_its_bundles_afresh() {
        use open_shen_feature_activity::{RawActivityEntry, apply_calendar};
        use open_shen_resources::{
            ActivityCondRow, ActivityTables, NewActivityRow, NewActivityType, SalvageStageRow,
            SalvageTables, TypeName,
        };

        const LANTERN_RITE: u32 = 2010;
        const SALVAGE_BUNDLE: u32 = 20_104_101;
        const UNLOCK_COND: u32 = 2_010_201;
        let begin = UnixMillis(1_700_000_000_000);
        let mut pack = crate::runtime::testing::fixture_pack();
        let activity = NewActivityRow {
            activity_id: LANTERN_RITE,
            activity_type: TypeName::Known(NewActivityType::SeaLamp24),
            ..NewActivityRow::default()
        };

        let unlock = ActivityCondRow { cond_id: UNLOCK_COND, ..ActivityCondRow::default() };
        let stage = SalvageStageRow {
            stage_id: 1,
            unlock_cond_id: UNLOCK_COND,
            land_group_link_list: vec![SALVAGE_BUNDLE],
            ..SalvageStageRow::default()
        };

        pack.set_activity(ActivityTables {
            activities: Table::from_rows("activities", vec![activity]).unwrap(),
            conds: Table::from_rows("conds", vec![unlock]).unwrap(),
            salvage: SalvageTables {
                stages: Table::from_rows("stages", vec![stage]).unwrap(),
                ..SalvageTables::default()
            },
            ..ActivityTables::default()
        });

        let bundle = GroupLinksBundleRow {
            id: SALVAGE_BUNDLE,
            ..GroupLinksBundleRow::default()
        };

        pack.set_exploration(ExplorationTables {
            group_link_bundles: Table::from_rows("bundles", vec![bundle]).unwrap(),
            ..ExplorationTables::default()
        });

        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(open_shen_script_world_gadget::PLUGIN);
        registrar.add(open_shen_feature_exploration::PLUGIN);
        registrar.add(open_shen_feature_activity::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(pack),
            now: begin,
        };

        let parts = registry.new_world(&init, &|_| {});
        let (mut world, mut react) = (parts.world, parts.react);
        let envelope = SaveEnvelope::default();
        let player = registry
            .restore_player(&mut world, OWNER, &envelope, WorldRole::Owner)
            .unwrap();
        let mut schedule = |world: &mut World, revision, schedule_id| {
            let entry = RawActivityEntry {
                id: schedule_id,
                ref_id: LANTERN_RITE,
                begin,
                end: UnixMillis(begin.0 + 86_400_000),
                conditions: Vec::new(),
                payload: Vec::new(),
            };
            apply_calendar(world, revision, [entry]);
            settle(
                world,
                registry.routes(),
                &mut react,
                SettleLimits::default(),
            );
        };

        let held_under = |world: &World| {
            let links = world.get::<GroupLinks>(player);
            let bundle = links.and_then(|links| links.bundles.get(&SALVAGE_BUNDLE).copied());

            bundle.map(|bundle| bundle.schedule_id)
        };

        schedule(&mut world, 1, 2_010_001);
        let first = held_under(&world);
        schedule(&mut world, 2, 2_010_002);

        assert_eq!(first, Some(2_010_001));
        assert_eq!(held_under(&world), Some(2_010_002));
    }
}
