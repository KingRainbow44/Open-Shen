//! Home requests that need the requester's player side, run in the home world.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_feature_home::HomeSnapshot;
use open_shen_feature_home::blueprint::{self, CreateHome, FriendCopyOption, PreviewHome};
use open_shen_feature_home::companion;
use open_shen_feature_home::make::{self, MakeSlotsChanged};
use open_shen_feature_home::snapshot::{self, LayoutChange};
use open_shen_feature_home::unlock::{self, HomeModuleId, unlocks};
use open_shen_feature_home::watchers;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::{self, ActionReason, Cost};
use open_shen_player_core::{avatar, basic};
use open_shen_player_quest::api::is_quest_finished;
use open_shen_player_quest::coop::check_picture;
use open_shen_player_watcher::{Step, WatcherConfig, report_with};
use open_shen_proto::game::{
    ActionReasonType, FurnitureMakeHelpReq, HomeChangeModuleReq, HomeChangeModuleRsp,
    HomeCreateBlueprintReq, HomeEditCustomFurnitureReq, HomeEditCustomFurnitureRsp,
    HomeFishFarmingInfo, HomeLimitedShop, HomeLimitedShopBuyGoodsReq, HomeLimitedShopBuyGoodsRsp,
    HomeLimitedShopGoodsListReq, HomeLimitedShopGoodsListRsp, HomePictureFrameInfoNotify,
    HomePlantSeedReq, HomePlantSeedRsp, HomePreviewBlueprintReq, HomeSceneInitFinishReq,
    HomeSceneInitFinishRsp, HomeScenePointFishFarmingInfo, HomeUpdateArrangementInfoReq,
    HomeUpdateArrangementInfoRsp, HomeUpdateFishFarmingInfoReq, HomeUpdateFishFarmingInfoRsp,
    HomeUpdatePictureFrameInfoReq, HomeUpdatePictureFrameInfoRsp,
    HomeUpdateScenePointFishFarmingInfoReq, HomeUpdateScenePointFishFarmingInfoRsp, Retcode,
};
use open_shen_resources::WatcherTriggerType;
use open_shen_types::{AvatarId, ItemCount, ItemId, QuestId, SceneId, Uid};
use open_shen_world_home::arrangement::{self, SceneArrangement};
use open_shen_world_home::defaults::default_grant;
use open_shen_world_home::edit::{EditMode, EditState, check_update};
use open_shen_world_home::frames::{
    apply_custom_edit, check_custom_edit, custom_edit_items, frame_list, update_frame,
};
use open_shen_world_home::marks::{current_mark_points, send_mark_points};
use open_shen_world_home::module::{
    HomeModules, change_companion_costume, change_module, choose_first_module, current_module,
};
use open_shen_world_home::root::{HomeLevel, HomeOwnerCard, HomeUnlocks};
use open_shen_world_home::shop::{self, BuyPlan};
use open_shen_world_home::summon;
use open_shen_world_home::validate::furniture_needed;
use open_shen_world_home::{
    HomeLevelChanged, HomePlantGathered, comfort, fish, home_root, notify_after_init,
    notify_basic_info, notify_field, plant,
};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::events::EnteredScene;
use open_shen_world_scene::kind::SceneKind;
use tracing::warn;

use super::txn::{Rejected, transact};

pub(super) fn register(r: &mut Registrar) {
    r.on_event(entered_home_scene);
    r.on_event(owner_entered_scene);
    r.on_event(entered_home_room);
    r.on_event(level_unlocked_blocks);
    r.on_event(layout_saved);
    r.on_event(plant_gathered);
    r.on_event(make_slots_changed);
    r.on_request(on_update_arrangement);
    r.on_request(on_change_module);
    r.on_request(on_plant_seed);
    r.on_request(on_edit_custom_furniture);
    r.on_request(on_update_picture_frame);
    r.on_request(on_update_fish);
    r.on_request(on_update_scene_point_fish);
    r.on_request(on_scene_init_finish);
    r.on_request(on_goods_list);
    r.on_request(on_buy_goods);
    r.on_notify(on_create_blueprint);
    r.on_notify(on_preview_blueprint);
    r.on_notify(on_make_help);
    r.on_player(PlayerPhase::Leaving, owner_leaving_home);
    r.on_event(companion_costume_changed);
}

fn retcode(result: Result<(), Rejected>) -> i32 {
    result
        .err()
        .map_or(Retcode::SUCC.0, |Rejected(code)| code.0)
}

/// 052 answers with the types crate's retcode, the player side with the protocol's.
fn home_refusal(code: open_shen_types::Retcode) -> Rejected {
    Rejected(Retcode(code.0))
}

fn lines(pairs: &[(ItemId, u32)]) -> Vec<ItemCount> {
    let lines = pairs.iter().map(|&(item, count)| ItemCount { item, count });
    lines.collect()
}

/// On a player told the home's data on their first home scene of this world.
#[derive(Component)]
struct EntryNotified;

/// Official `Home::notifyAllDataToPlayer` from `playerEnter`; a scene jump resends the basic info.
fn entered_home_scene(world: &mut World, event: &EnteredScene) {
    if home_root(world).is_none() {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    if world.get::<EntryNotified>(player).is_some() {
        // The 7.2 client asks for the new scene's arrangement only on this notify.
        notify_basic_info(world, Recipient::Player(event.uid));
        return;
    }

    world.entity_mut(player).insert(EntryNotified);
    let own = event.uid == world.resource::<WorldOwner>().uid;
    if own {
        sync_owner_facts(world, player);
    }
    notify_basic_info(world, Recipient::Player(event.uid));
    let comfort = comfort::info_notify(world);
    send(world, Recipient::Player(event.uid), comfort);
    if own {
        watchers::self_home_entered(world, player);
    }
}

/// Official `Home::onOwnerPlayerLeave`'s kept realm map, before extraction drops the player.
fn owner_leaving_home(world: &mut World, player: Entity) {
    let owner = world.resource::<WorldOwner>().uid;
    let is_owner = world.get::<PlayerUid>(player) == Some(&PlayerUid(owner));
    if !is_owner || home_root(world).is_none() {
        return;
    }
    let marks = current_mark_points(world).unwrap_or_default();
    snapshot::on_owner_left(world, player, marks);
}

/// Official `onAvatarCosumeChangeEvent`: a placed companion's, with its player in a home world.
fn companion_costume_changed(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::CostumeChanged { guid } = event.kind else {
        return;
    };
    if home_root(world).is_none() {
        return;
    }
    let player = event.player;
    let Some(avatar) = avatar::by_guid(world, player, guid) else {
        return;
    };
    let Some(avatar_id) = world.get::<Avatar>(avatar).map(|avatar| avatar.avatar_id) else {
        return;
    };
    let snapshot = world.get::<HomeSnapshot>(player);
    if !snapshot.is_some_and(|snapshot| snapshot.deployed.contains(&avatar_id)) {
        return;
    }

    let fashion = world.get::<avatar::AvatarFashion>(avatar);
    let costume = fashion.and_then(|fashion| fashion.costume);
    let costume_id = costume.map_or(0, |costume| costume.0);
    if event.uid == world.resource::<WorldOwner>().uid {
        change_companion_costume(world, avatar_id, costume_id);
    } else {
        snapshot::on_companion_costume(world, player, avatar_id, costume_id);
    }
}

/// Official `updateAllHomeAvatarCostumeInfo`: the current module's companions dressed as worn.
fn dress_companions(world: &mut World, player: Entity) {
    let Some(module) = current_module(world) else {
        return;
    };
    let placed = module.placed_avatars();
    let worn = worn_costumes(world, player, placed);
    open_shen_world_home::module::dress_companions(world, &worn);
}

/// Each avatar's worn costume, 0 for none; avatars `player` lacks are left out, as official.
fn worn_costumes(
    world: &World,
    player: Entity,
    avatars: impl IntoIterator<Item = AvatarId>,
) -> BTreeMap<AvatarId, u32> {
    let mut worn = BTreeMap::new();
    for avatar_id in avatars {
        let Some(avatar) = avatar::by_id(world, player, avatar_id) else {
            continue;
        };
        let fashion = world.get::<avatar::AvatarFashion>(avatar);
        let costume = fashion.and_then(|fashion| fashion.costume);
        worn.insert(avatar_id, costume.map_or(0, |costume| costume.0));
    }

    worn
}

/// Official `onEnterSelfHomeScene`: the owner's every entry grants what the scene still owes.
fn owner_entered_scene(world: &mut World, event: &EnteredScene) {
    if home_root(world).is_none() || event.uid != world.resource::<WorldOwner>().uid {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let Some(module) = current_module(world).map(|module| module.module_id) else {
        return;
    };
    grant_default_furniture(world, player, module, event.scene_id);
}

/// Official `onHomeLevelChange`: newly unlocked blocks of every scene the owner entered.
fn level_unlocked_blocks(world: &mut World, event: &HomeLevelChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.owner) else {
        return;
    };
    let entered: Vec<_> = unlocks(world, player).scenes.into_keys().collect();
    for (module, scene) in entered {
        grant_default_furniture(world, player, module.0, scene);
    }
}

/// 052's `default_grant` for one scene of the owner's home, recorded on 075's side.
fn grant_default_furniture(world: &mut World, player: Entity, module_id: u32, scene_id: SceneId) {
    let module = HomeModuleId(module_id);
    let Some(root) = home_root(world) else {
        return;
    };
    let modules = world.get::<HomeModules>(root);
    let scenes = modules.and_then(|modules| modules.modules.get(&module_id));
    let Some(scene) = scenes.and_then(|module| module.scenes.get(&scene_id)) else {
        return;
    };
    let granted = unlocks(world, player).scenes.remove(&(module, scene_id));
    let grant = default_grant(scene, granted.as_ref());
    if granted.is_some() && grant.blocks.is_empty() {
        return;
    }

    let items: Vec<(ItemId, u32)> = grant.items.into_iter().collect();
    let reason = ActionReason::new(ActionReasonType::HOME_DEFAULT_FURNITURE);
    item::grant(world, player, &lines(&items), reason);
    unlock::record_granted(world, player, module, scene_id, &grant.blocks);
}

/// Official `triggerEnterSceneEvent`: each entry into any home's room, a friend's included.
fn entered_home_room(world: &mut World, event: &EnteredScene) {
    if event.kind != SceneKind::HomeRoom {
        return;
    }
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    watchers::home_room_entered(world, player);
}

/// Official `triggerHomeFieldGather` on the harvester, the owner since guests cannot pick crops.
fn plant_gathered(world: &mut World, event: &HomePlantGathered) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    watchers::plant_gathered(world, player, event.furniture_id, event.home_gather_id);
}

/// Official `onFurnitureMakeHelpReq`: the helper reads the owner's slots off this home's root.
fn on_make_help(world: &mut World, ctx: &HandlerCtx, _: FurnitureMakeHelpReq) {
    let root = home_root(world);
    make::help_owner(world, ctx, root);
}

/// Official `syncHomeCompData`: the owner's slots copied onto its home for a visitor's help.
fn make_slots_changed(world: &mut World, event: &MakeSlotsChanged) {
    let Some(root) = home_root(world) else {
        return;
    };
    if event.owner != world.resource::<WorldOwner>().uid {
        return;
    }
    make::store_copy(world, root, event.slots.clone());
}

/// Emitted after 052 applied a save or a realm change, so it queues behind 052's facts.
#[derive(Clone, Debug, PartialEq, Eq)]
struct LayoutSaved {
    uid: Uid,
    change: LayoutChange,
}

impl Event for LayoutSaved {}

fn layout_saved(world: &mut World, event: &LayoutSaved) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    snapshot::on_layout(world, player, event.change.clone());
}

/// Official `Home::onOwnerPlayerEnter`; the owner's facts win over the home's copies.
fn sync_owner_facts(world: &mut World, player: Entity) {
    basic::open_state::set(world, player, open_shen_feature_home::OPEN_STATE, 1);
    let facts = owner_facts(world, player);
    apply_owner_facts(world, &facts);

    // A home saved before the copy existed gets it here; official copies only on a craft change.
    let slots = make::making(world, player).slots;
    if let Some(root) = home_root(world) {
        make::store_copy(world, root, slots);
    }
}

/// What the owner's player side tells its home, read where the owner stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct OwnerFacts {
    /// The current realm, else the first one chosen.
    pub module: Option<u32>,
    /// `None` until the owner's snapshot has seen a trust rank.
    pub level: Option<HomeLevel>,
    pub unlocks: HomeUnlocks,
    pub nickname: String,
    pub enter_option: u32,
    pub blueprint_option: FriendCopyOption,
}

pub(crate) fn owner_facts(world: &World, player: Entity) -> OwnerFacts {
    let unlock = unlocks(world, player);
    let snapshot = HomeSnapshot::of(world, player);
    let level = (snapshot.trust_level > 0).then_some(HomeLevel {
        level: snapshot.trust_level,
        exp: snapshot.exp,
    });
    OwnerFacts {
        module: snapshot
            .cur_module
            .or(unlock.first_module)
            .map(|module| module.0),
        level,
        unlocks: HomeUnlocks {
            modules: unlock.modules.iter().map(|module| module.0).collect(),
            suites: unlock.suites,
            bgms: unlock.bgms,
        },
        nickname: basic::summary(world, player).nickname,
        enter_option: unlock.friend_option.0 as u32,
        blueprint_option: blueprint::blueprints(world, player).friend_copy,
    }
}

/// A home with no realm yet takes the owner's at the owner's trust rank, from its default save.
pub(crate) fn apply_owner_facts(world: &mut World, facts: &OwnerFacts) {
    let Some(root) = home_root(world) else {
        return;
    };
    let mut entity = world.entity_mut(root);
    entity.insert(facts.unlocks.clone());
    if let Some(mut card) = entity.get_mut::<HomeOwnerCard>() {
        card.enter_option = facts.enter_option;
        card.nickname = facts.nickname.clone();
    }
    blueprint::keep_home_option(world, facts.blueprint_option);
    if current_module(world).is_some() {
        return;
    }

    // A home with no realm yet starts from the owner's copy of its realm.
    let Some(module) = facts.module else {
        return;
    };
    if let Some(level) = facts.level {
        world.entity_mut(root).insert(level);
    }
    if let Err(error) = choose_first_module(world, module) {
        warn!("home module {module} refused for the owner's facts: {error}");
    }
}

fn current_room(world: &World) -> Option<SceneId> {
    current_module(world).map(|module| module.room_scene)
}

/// The owner's player side as 052's `validate` reads it.
fn layout_facts(
    world: &World,
    player: Entity,
    proposed: &SceneArrangement,
) -> open_shen_world_home::ArrangementFacts {
    let data = world.resource::<GameData>().0.clone();
    let module = current_module(world);
    let entered = entered_scenes(world, player, module.map_or(0, |module| module.module_id));
    let needed = match module {
        Some(module) => furniture_needed(data.home(), module, proposed, &entered),
        None => Default::default(),
    };
    let owned = needed
        .into_keys()
        .map(|id| (id, item::count(world, player, id)));
    let level = home_root(world).and_then(|root| world.get::<HomeLevel>(root));
    let unlock = unlocks(world, player);

    open_shen_world_home::ArrangementFacts {
        owned_furniture: owned.collect(),
        owned_avatars: avatar::ids(world, player).into_iter().collect(),
        unlocked_suites: unlock.suites,
        unlocked_bgms: unlock.bgms,
        home_level: level.map_or(1, |level| level.level),
        home_avatar_open: basic::is_open(world, player, open_shen_feature_home::OPEN_STATE_AVATAR),
        entered_scenes: entered,
    }
}

/// 075's entered scenes of `module`, with their granted blocks.
fn entered_scenes(world: &World, player: Entity, module: u32) -> BTreeMap<SceneId, BTreeSet<u32>> {
    let scenes = unlocks(world, player).scenes.into_iter();
    let ours = scenes.filter(|((entered, _), _)| entered.0 == module);
    ours.map(|((_, scene), blocks)| (scene, blocks)).collect()
}

/// `HomeUpdateArrangementInfoReq` as a transaction: 052's check with 075's facts, then apply.
pub(crate) fn update_arrangement(
    world: &mut World,
    player: Entity,
    uid: Uid,
    mut proposed: SceneArrangement,
) -> Result<(), Rejected> {
    let module = current_module(world);
    if let Some(current) = module.and_then(|module| module.scenes.get(&proposed.scene_id)) {
        proposed.keep_unsent_blocks(current);
    }

    let check = |world: &mut World| {
        let facts = layout_facts(world, player, &proposed);
        check_update(world, uid, &proposed, &facts).map_err(home_refusal)?;
        Ok(proposed)
    };
    transact(world, check, |world, proposed| {
        let suites = suite_ids(&proposed);
        if let Err(error) = arrangement::apply(world, proposed) {
            return warn!("checked home arrangement of {uid} not applied: {error}");
        }
        dress_companions(world, player);
        summon::clear_all(world);

        let change = LayoutChange::Arranged { suites };
        emit(world, LayoutSaved { uid, change });
        send_mark_points(world, Recipient::Player(uid));
    })
}

/// Official `updateArrangementFurnitureSuite` reads every suite of the request's blocks.
fn suite_ids(proposed: &SceneArrangement) -> Vec<u32> {
    let suites = proposed.blocks.values().flat_map(|block| &block.suites);
    suites.map(|suite| suite.suite_id).collect()
}

fn on_update_arrangement(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomeUpdateArrangementInfoReq,
) -> HomeUpdateArrangementInfoRsp {
    let info = req.scene_arrangement_info.unwrap_or_default();
    let proposed = SceneArrangement::from_client(&info);
    let room = current_room(world);
    let result = update_arrangement(world, ctx.player, ctx.uid, proposed);
    if result.is_ok() && current_room(world) != room {
        notify_basic_info(world, Recipient::World { except: None });
    }
    HomeUpdateArrangementInfoRsp {
        retcode: retcode(result),
        ..HomeUpdateArrangementInfoRsp::default()
    }
}

fn on_change_module(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomeChangeModuleReq,
) -> HomeChangeModuleRsp {
    let result = change_module(world, ctx.uid, req.target_module_id);
    if result.is_ok() {
        dress_companions(world, ctx.player);
        summon::clear_all(world);
        let change = LayoutChange::ModuleChanged;
        emit(
            world,
            LayoutSaved {
                uid: ctx.uid,
                change,
            },
        );
    }

    HomeChangeModuleRsp {
        target_module_id: req.target_module_id,
        retcode: result
            .err()
            .map_or(Retcode::SUCC.0, |error| error.retcode().0),
        ..HomeChangeModuleRsp::default()
    }
}

/// `HomePlantSeedReq` as a transaction: 052's field check, the seeds as the player's cost.
fn on_plant_seed(world: &mut World, ctx: &HandlerCtx, req: HomePlantSeedReq) -> HomePlantSeedRsp {
    let seeds: Vec<ItemId> = req.seed_id_list.iter().copied().map(ItemId).collect();
    let field_guid = req.field_guid;
    let check = |world: &mut World| {
        let plan = plant::check_sow(world, ctx.uid, field_guid, req.index, &seeds)
            .map_err(home_refusal)?;
        let cost = Cost(lines(&plan.cost));
        let reason = ActionReasonType::HOME_PLANT_SEED;
        let paid = item::check_cost(world, ctx.player, &cost, reason)?;
        Ok((plan, paid))
    };
    let result = transact(world, check, |world, (plan, paid)| {
        item::pay(world, paid);
        plant::apply_sow(world, &plan);
        notify_field(world, field_guid);
        watchers::plant_sown(world, ctx.player);
    });
    HomePlantSeedRsp {
        retcode: retcode(result),
        ..HomePlantSeedRsp::default()
    }
}

/// Official `onHomeEditCustomFurnitureReq`: 052's check, then its repair with the owner's items.
fn on_edit_custom_furniture(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomeEditCustomFurnitureReq,
) -> HomeEditCustomFurnitureRsp {
    let info = req.custom_furniture_info.unwrap_or_default();
    let result = check_custom_edit(world, ctx.uid, &info).map(|edit| {
        let owned: BTreeMap<ItemId, u32> = custom_edit_items(world, &edit)
            .into_iter()
            .map(|id| (id, item::count(world, ctx.player, id)))
            .collect();
        apply_custom_edit(world, edit, &owned);
    });

    HomeEditCustomFurnitureRsp {
        retcode: retcode(result.map_err(home_refusal)),
        ..HomeEditCustomFurnitureRsp::default()
    }
}

/// Official `onHomeUpdatePictureFrameInfoReq`: the frame, then the picture against the owner.
fn on_update_picture_frame(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomeUpdatePictureFrameInfoReq,
) -> HomeUpdatePictureFrameInfoRsp {
    let info = req.picture_frame_info.unwrap_or_default();
    let check = |world: &World| check_picture(world, ctx.player, info.picture_id);
    let result = update_frame(world, ctx.uid, &info, check);
    if result.is_ok() {
        let notify = HomePictureFrameInfoNotify {
            picture_frame_info_list: frame_list(world),
            ..HomePictureFrameInfoNotify::default()
        };
        send(world, Recipient::World { except: None }, notify);
    }

    HomeUpdatePictureFrameInfoRsp {
        picture_frame_info: Some(info),
        retcode: retcode(result.map_err(home_refusal)),
        ..HomeUpdatePictureFrameInfoRsp::default()
    }
}

/// Official `onHomeUpdateFishFarmingInfoReq`.
fn on_update_fish(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomeUpdateFishFarmingInfoReq,
) -> HomeUpdateFishFarmingInfoRsp {
    let info = req.fish_farming_info.unwrap_or_default();
    let result = check_fish(world, ctx, &info).map(|plan| {
        fish::apply_update(world, plan);
        let notify = fish::info_notify(world);
        send(world, Recipient::Player(ctx.uid), notify);
    });

    HomeUpdateFishFarmingInfoRsp {
        retcode: retcode(result),
        ..HomeUpdateFishFarmingInfoRsp::default()
    }
}

/// 052's check, then its fish against the owner's bag.
fn check_fish(
    world: &World,
    ctx: &HandlerCtx,
    info: &HomeFishFarmingInfo,
) -> Result<fish::FishPlan, Rejected> {
    let plan = fish::check_update(world, ctx.uid, info).map_err(home_refusal)?;
    require_fish(world, ctx.player, &plan.needed)?;
    Ok(plan)
}

/// Official `onHomeUpdateScenePointFishFarmingInfoReq`.
fn on_update_scene_point_fish(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomeUpdateScenePointFishFarmingInfoReq,
) -> HomeUpdateScenePointFishFarmingInfoRsp {
    let info = req.fish_farming_info.unwrap_or_default();
    let result = check_point_fish(world, ctx, &info).map(|plan| {
        fish::apply_point_update(world, plan);
        let notify = fish::point_info_notify(world);
        send(world, Recipient::Player(ctx.uid), notify);
    });

    HomeUpdateScenePointFishFarmingInfoRsp {
        retcode: retcode(result),
        ..HomeUpdateScenePointFishFarmingInfoRsp::default()
    }
}

fn check_point_fish(
    world: &World,
    ctx: &HandlerCtx,
    info: &HomeScenePointFishFarmingInfo,
) -> Result<fish::PointFishPlan, Rejected> {
    let plan = fish::check_point_update(world, ctx.player, ctx.uid, info).map_err(home_refusal)?;
    require_fish(world, ctx.player, &plan.needed)?;
    Ok(plan)
}

/// Fish are held, not spent: the owner needs every pond's and scene point's fish in the bag.
fn require_fish(
    world: &World,
    player: Entity,
    needed: &BTreeMap<ItemId, u32>,
) -> Result<(), Rejected> {
    let mut needed = needed.iter();
    if needed.any(|(&id, &count)| item::count(world, player, id) < count) {
        return Err(Rejected(Retcode::HOME_FISH_COUNT_NOT_ENOUGH));
    }
    Ok(())
}

/// Official `notifyHomeDataAftereSceneInitFinish`: the owner's reward events, then 052's part.
fn on_scene_init_finish(
    world: &mut World,
    ctx: &HandlerCtx,
    _: HomeSceneInitFinishReq,
) -> HomeSceneInitFinishRsp {
    if home_root(world).is_none() {
        return HomeSceneInitFinishRsp {
            retcode: Retcode::HOME_PLAYER_NOT_IN_HOME_WORLD.0,
            ..HomeSceneInitFinishRsp::default()
        };
    }
    if world.resource::<WorldOwner>().uid == ctx.uid {
        dress_companions(world, ctx.player);
        companion::notify_event_data(world, ctx.player);
    }
    notify_after_init(world, ctx.uid);
    blueprint::notify_info(world, ctx.player);
    HomeSceneInitFinishRsp::default()
}

fn on_create_blueprint(world: &mut World, ctx: &HandlerCtx, req: HomeCreateBlueprintReq) {
    let home = create_home(world);
    blueprint::on_create(world, ctx, req, &home);
}

/// Official reads a create's realm off the home, so the owner may be elsewhere.
fn create_home(world: &World) -> CreateHome {
    let module = current_module(world);
    CreateHome {
        module: module.map(|module| HomeModuleId(module.module_id)),
        room: module.map_or(SceneId(0), |module| module.room_scene),
    }
}

fn on_preview_blueprint(world: &mut World, ctx: &HandlerCtx, req: HomePreviewBlueprintReq) {
    let home = preview_home(world, ctx.player);
    blueprint::preview(world, ctx, req, &home);
}

/// 052's part of official `onPreviewBlueprintReq`: edit mode, the realm and its open blocks.
fn preview_home(world: &World, player: Entity) -> PreviewHome {
    let root = home_root(world);
    let state = root.and_then(|root| world.get::<EditState>(root));
    let module = current_module(world);
    let exterior = module.and_then(|module| module.scenes.get(&module.exterior));
    let unlocked = exterior.into_iter().flat_map(|scene| scene.blocks.values());

    PreviewHome {
        editing: state.is_some_and(|state| state.mode != EditMode::Normal),
        scene: world
            .get::<ScenePresence>(player)
            .map_or(SceneId(0), |presence| presence.scene_id),
        module: module.map(|module| HomeModuleId(module.module_id)),
        exterior_unlocked: unlocked
            .filter(|block| block.unlocked)
            .map(|block| block.block_id)
            .collect(),
    }
}

fn on_goods_list(
    world: &mut World,
    ctx: &HandlerCtx,
    _: HomeLimitedShopGoodsListReq,
) -> HomeLimitedShopGoodsListRsp {
    let now = world.resource::<WallClock>().now();
    shop::check_refresh(world, now);
    if let Err(retcode) = shop::check_open(world, ctx.uid, now) {
        return HomeLimitedShopGoodsListRsp {
            retcode: retcode.0,
            ..HomeLimitedShopGoodsListRsp::default()
        };
    }
    HomeLimitedShopGoodsListRsp {
        shop: Some(HomeLimitedShop {
            goods_list: shop::goods_infos(world),
            ..HomeLimitedShop::default()
        }),
        ..HomeLimitedShopGoodsListRsp::default()
    }
}

/// Official `buyGoods`: 052's check, the buyer's cost and bag, then pay, count, grant, watcher.
pub(crate) fn buy(
    world: &mut World,
    player: Entity,
    uid: Uid,
    goods: u32,
    count: u32,
) -> Result<(), Rejected> {
    let now = world.resource::<WallClock>().now();
    shop::check_refresh(world, now);
    let home = world.resource::<WorldOwner>().uid;
    let reason = ActionReasonType::HOME_LIMITED_SHOP_BUY;
    let check = |world: &mut World| {
        let finished = |quest| is_quest_finished(world, player, QuestId(quest));
        let plan = shop::check_buy(world, uid, goods, count, now, &finished);
        let plan = plan.map_err(home_refusal)?;
        let paid = item::check_cost(world, player, &Cost(lines(&plan.cost)), reason)?;
        item::check_grant(
            world,
            player,
            &lines(&plan.grant),
            ActionReason::new(reason),
        )?;
        Ok((plan, paid))
    };
    transact(world, check, |world, (plan, paid): (BuyPlan, _)| {
        item::pay(world, paid);
        shop::apply_buy(world, uid, &plan);
        item::grant(
            world,
            player,
            &lines(&plan.grant),
            ActionReason::new(reason),
        );
        let input = (uid, home, plan.count);
        let kind = WatcherTriggerType::HomeLimitedShopBuy;
        report_with(world, player, kind, &input, bought_elsewhere);
    })
}

/// Official `HomeLimitedShopBuyWatcher`: only buys in another player's home count.
fn bought_elsewhere(_: &WatcherConfig, &(buyer, home, count): &(Uid, Uid, u32)) -> Option<Step> {
    (buyer != home).then_some(Step::Add(count))
}

fn on_buy_goods(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomeLimitedShopBuyGoodsReq,
) -> HomeLimitedShopBuyGoodsRsp {
    let goods = req.goods.as_ref().map_or(0, |goods| goods.goods_id);
    let result = buy(world, ctx.player, ctx.uid, goods, req.buy_count);
    let goods_list = shop::goods_infos(world);
    let bought = goods_list
        .iter()
        .find(|line| line.goods_id == goods)
        .cloned();
    HomeLimitedShopBuyGoodsRsp {
        goods_list,
        goods: bought,
        buy_count: req.buy_count,
        retcode: retcode(result),
        ..HomeLimitedShopBuyGoodsRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_ecs::world::WorldInit;
    use open_shen_feature_home::OPEN_STATE;
    use open_shen_feature_home::unlock::HomeUnlock;
    use open_shen_player_core::avatar::{AddNotify, AvatarFashion, CostumeId, by_id, obtain};
    use open_shen_player_core::basic::open_state::OpenStates;
    use open_shen_player_core::basic::profile::Profile;
    use open_shen_player_watcher::{WatcherId, WatcherKind, add, progress};
    use open_shen_proto::Packet;
    use open_shen_proto::game::home_mark_point_furniture_data::Extra;
    use open_shen_proto::game::{
        EnterType, HomeAvatarCostumeChangeNotify, HomeBasicInfoNotify, HomeComfortInfoNotify,
        HomeMarkPointFurnitureData, HomeMarkPointNPCData, HomeMarkPointNotify,
        HomeMarkPointSceneData,
    };
    use open_shen_resources::{
        Area, ConstValueRow, ConstValues, HomeLimitShopRow, HomeTables, ItemTables, MaterialRow,
        PackDir, ResourcePack, ResourcesConfig, Table, TypeName,
    };
    use open_shen_types::{ItemType, UnixMillis};
    use open_shen_world_home::edit::EditState;
    use open_shen_world_home::shop::HomeLimitedShop;

    use super::*;
    use crate::login::born::tests::HERO;
    use crate::runtime::testing::{LEVEL, fixture_pack};

    const OWNER: Uid = Uid(20001);
    const GUEST: Uid = Uid(30001);
    /// 2023-11-20 00:00 UTC, a Monday.
    const MONDAY: UnixMillis = UnixMillis(1_700_438_400_000);
    const SATURDAY: UnixMillis = UnixMillis(MONDAY.0 + (5 * 24 + 5) * 3_600_000);
    const COST: ItemId = ItemId(101001);
    const WARES: ItemId = ItemId(101002);
    const GOODS: u32 = 5;
    const BUY_LIMIT: u32 = 2;
    const PRICE: u32 = 10;

    fn registry() -> Arc<Registry> {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(open_shen_world_home::PLUGIN);
        registrar.add(open_shen_feature_home::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);
        Arc::new(registrar.finish().unwrap())
    }

    fn shop_pack() -> ResourcePack {
        let mut pack = fixture_pack();
        let material = |id| MaterialRow {
            id,
            item_type: ItemType::Material,
            stack_limit: 9999,
            ..MaterialRow::default()
        };
        let djinn = ConstValueRow {
            name: "CONST_VALUE_HOME_WEEKEND_DJINN_PARAM".to_owned(),
            value: ["77015005", "360000", "14400", "446400"]
                .map(str::to_owned)
                .into(),
        };
        pack.set_item(ItemTables {
            const_values: ConstValues::from_rows("constants", vec![djinn]).unwrap(),
            materials: Table::from_rows("materials", vec![material(COST), material(WARES)])
                .unwrap(),
            ..ItemTables::default()
        });
        let goods = HomeLimitShopRow {
            goods_id: GOODS,
            item_id: WARES,
            pool_id: 1,
            weight: 1,
            buy_limit: BUY_LIMIT,
            cost_items: vec![ItemCount {
                item: COST,
                count: PRICE,
            }],
            cond: Vec::new(),
        };
        pack.set_home(HomeTables {
            limit_shop: Table::from_rows("limit shop", vec![goods]).unwrap(),
            ..HomeTables::default()
        });
        pack
    }

    /// `OWNER`'s home over `pack` at `now`, with `players` restored in it.
    fn home(pack: ResourcePack, now: UnixMillis, players: &[Uid]) -> (World, Vec<Entity>) {
        let registry = registry();
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Home,
            seed: 1,
            data: Arc::new(pack),
            now,
        };
        let mut world = registry.new_world(&init, &|_| {}).world;
        let restored = players.iter().map(|&uid| {
            let role = if uid == OWNER {
                WorldRole::Owner
            } else {
                WorldRole::Guest
            };
            let envelope = SaveEnvelope::default();
            registry
                .restore_player(&mut world, uid, &envelope, role)
                .unwrap()
        });
        let players = restored.collect();
        (world, players)
    }

    fn stocked(world: &mut World) {
        let root = home_root(world).unwrap();
        let mut shop = world.get_mut::<HomeLimitedShop>(root).unwrap();
        shop.last_refresh = MONDAY;
        shop.goods.insert(GOODS, 0);
    }

    fn give(world: &mut World, player: Entity, item: ItemId, count: u32) {
        let line = [ItemCount { item, count }];
        item::grant(
            world,
            player,
            &line,
            ActionReason::new(ActionReasonType::GM),
        );
    }

    fn entered(uid: Uid) -> EnteredScene {
        EnteredScene {
            uid,
            scene_id: SceneId(2001),
            kind: SceneKind::HomeWorld,
            owner_uid: OWNER,
            enter_type: EnterType::ENTER_SELF_HOME,
        }
    }

    /// The basic info and comfort notifies in the outbox, emptying it.
    fn entry_notifies_sent(world: &mut World) -> (usize, usize) {
        let sent = world.resource_mut::<Outbox>().take();
        let count = |is: fn(&Outbound) -> bool| sent.iter().filter(|out| is(out)).count();
        let basic = count(|out| HomeBasicInfoNotify::try_from(out.packet.clone()).is_ok());
        let comfort = count(|out| HomeComfortInfoNotify::try_from(out.packet.clone()).is_ok());
        (basic, comfort)
    }

    #[test]
    fn the_layout_facts_carry_the_owners_item_unlocked_bgms() {
        let (mut world, players) = home(shop_pack(), MONDAY, &[OWNER]);
        let unlock = HomeUnlock {
            bgms: BTreeSet::from([101, 102]),
            ..HomeUnlock::default()
        };
        world.entity_mut(players[0]).insert(unlock);

        let facts = layout_facts(&world, players[0], &SceneArrangement::default());

        assert_eq!(facts.unlocked_bgms, BTreeSet::from([101, 102]));
    }

    #[test]
    fn a_move_between_home_scenes_resends_only_the_basic_info() {
        let (mut world, _) = home(shop_pack(), SATURDAY, &[OWNER]);
        let room = EnteredScene {
            scene_id: SceneId(2202),
            kind: SceneKind::HomeRoom,
            ..entered(OWNER)
        };

        entered_home_scene(&mut world, &entered(OWNER));
        let first = entry_notifies_sent(&mut world);
        entered_home_scene(&mut world, &room);
        let second = entry_notifies_sent(&mut world);

        assert_eq!((first, second), ((1, 1), (1, 0)));
    }

    #[test]
    fn the_owner_entering_its_home_names_it_after_its_nickname() {
        let (mut world, players) = home(shop_pack(), MONDAY, &[OWNER]);
        let profile = Profile {
            nickname: "Traveler".to_owned(),
            ..Profile::default()
        };
        world.entity_mut(players[0]).insert(profile);

        entered_home_scene(&mut world, &entered(OWNER));

        let root = home_root(&world).unwrap();
        let card = world.get::<HomeOwnerCard>(root).unwrap();
        assert_eq!(card.nickname, "Traveler");
    }

    #[test]
    fn the_owner_entering_its_home_opens_the_home_state() {
        let (mut world, players) = home(shop_pack(), MONDAY, &[OWNER]);
        let stored = |world: &World| world.get::<OpenStates>(players[0]).cloned();
        let open = |world: &World| stored(world).is_some_and(|states| states.is_open(OPEN_STATE));
        assert!(!open(&world));

        entered_home_scene(&mut world, &entered(OWNER));

        assert!(open(&world));
    }

    #[test]
    fn the_owner_entering_a_home_without_a_realm_gets_the_first_one() {
        let Some(pack) = real_pack() else {
            return;
        };
        let (mut world, players) = home(pack, MONDAY, &[OWNER]);
        let first = HomeUnlock {
            first_module: Some(HomeModuleId(1)),
            ..HomeUnlock::default()
        };
        world.entity_mut(players[0]).insert(first);

        entered_home_scene(&mut world, &entered(OWNER));

        let module = current_module(&world).map(|module| module.module_id);
        assert_eq!(module, Some(1));
    }

    #[test]
    fn the_owners_facts_name_the_current_realm_over_the_first_one() {
        let (mut world, players) = home(shop_pack(), MONDAY, &[OWNER]);
        let first = HomeUnlock {
            first_module: Some(HomeModuleId(1)),
            ..HomeUnlock::default()
        };
        let snapshot = HomeSnapshot {
            cur_module: Some(HomeModuleId(3)),
            trust_level: 4,
            exp: 120,
            ..HomeSnapshot::default()
        };
        world.entity_mut(players[0]).insert((first, snapshot));

        let facts = owner_facts(&world, players[0]);

        assert_eq!(facts.module, Some(3));
        assert_eq!(facts.level, Some(HomeLevel { level: 4, exp: 120 }));
    }

    #[test]
    fn a_home_without_a_realm_takes_the_owners_realm_and_trust_rank() {
        let Some(pack) = real_pack() else {
            return;
        };
        let (mut world, _) = home(pack, MONDAY, &[]);
        let facts = OwnerFacts {
            module: Some(2),
            level: Some(HomeLevel { level: 5, exp: 30 }),
            nickname: "Traveler".to_owned(),
            ..OwnerFacts::default()
        };

        apply_owner_facts(&mut world, &facts);

        let root = home_root(&world).unwrap();
        let module = current_module(&world).map(|module| module.module_id);
        assert_eq!(module, Some(2));
        assert_eq!(
            world.get::<HomeLevel>(root),
            Some(&HomeLevel { level: 5, exp: 30 })
        );
        assert_eq!(
            world.get::<HomeOwnerCard>(root).unwrap().nickname,
            "Traveler"
        );
    }

    #[test]
    fn a_home_with_a_realm_keeps_it_and_its_trust_rank() {
        let Some(pack) = real_pack() else {
            return;
        };
        let (mut world, _) = home(pack, MONDAY, &[]);
        choose_first_module(&mut world, 1).unwrap();
        let facts = OwnerFacts {
            module: Some(2),
            level: Some(HomeLevel { level: 5, exp: 30 }),
            ..OwnerFacts::default()
        };

        apply_owner_facts(&mut world, &facts);

        let root = home_root(&world).unwrap();
        let module = current_module(&world).map(|module| module.module_id);
        assert_eq!(module, Some(1));
        assert_eq!(world.get::<HomeLevel>(root), Some(&HomeLevel::default()));
    }

    #[test]
    fn a_limited_shop_buy_past_the_buy_limit_is_refused_and_charges_nothing() {
        let (mut world, players) = home(shop_pack(), SATURDAY, &[OWNER]);
        stocked(&mut world);
        give(&mut world, players[0], COST, 100);

        let result = buy(&mut world, players[0], OWNER, GOODS, BUY_LIMIT + 1);

        assert_eq!(result, Err(Rejected(Retcode::FAIL)));
        assert_eq!(item::count(&world, players[0], COST), 100);
        assert_eq!(item::count(&world, players[0], WARES), 0);
        assert_eq!(shop::goods_list(&world), [(GOODS, 0)]);
    }

    #[test]
    fn a_limited_shop_buy_reports_the_watcher_for_the_buyer() {
        let (mut world, players) = home(shop_pack(), SATURDAY, &[OWNER, GUEST]);
        stocked(&mut world);
        let guest = players[1];
        give(&mut world, guest, COST, 100);
        let config = WatcherConfig {
            trigger: TypeName::Known(WatcherTriggerType::HomeLimitedShopBuy),
            params: ["", "", "", "", ""].map(Box::from),
            progress: 10,
        };
        let id = WatcherId::new(WatcherKind::Achievement, 1);
        add(&mut world, guest, id, &config);
        add(&mut world, players[0], id, &config);

        buy(&mut world, guest, GUEST, GOODS, 2).unwrap();

        assert_eq!(item::count(&world, guest, COST), 100 - 2 * PRICE);
        assert_eq!(item::count(&world, guest, WARES), 2);
        assert_eq!(progress(&world, guest, id).unwrap().cur, 2);
        assert_eq!(progress(&world, players[0], id).unwrap().cur, 0);
        assert_eq!(shop::goods_list(&world), [(GOODS, 2)]);
    }

    fn real_pack() -> Option<ResourcePack> {
        let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
            return None;
        };
        let dir = PackDir::open(&ResourcesConfig { path: path.into() }).unwrap();
        Some(ResourcePack::load_from(&dir, &Area::ALL).unwrap())
    }

    /// Furniture 371201, a courtyard wall the 7.2 default saves never place.
    const WALL_PIECE: ItemId = ItemId(371201);

    /// `OWNER`'s home at the top trust rank in realm 1, in edit mode, the owner inside.
    fn editing_home(pack: ResourcePack) -> (World, Entity) {
        let top = pack.home().max_level();
        let (mut world, players) = home(pack, MONDAY, &[OWNER]);
        let root = home_root(&world).unwrap();
        world
            .entity_mut(root)
            .insert(HomeLevel { level: top, exp: 0 });
        open_shen_world_home::module::choose_first_module(&mut world, 1).unwrap();
        open_shen_world_home::edit::change_edit_mode(&mut world, OWNER, true).unwrap();
        open_shen_world_home::edit::enter_finish(&mut world, OWNER).unwrap();
        (world, players[0])
    }

    fn exterior(world: &World) -> SceneArrangement {
        let module = current_module(world).unwrap();
        module.scenes[&module.exterior].clone()
    }

    #[test]
    fn the_owners_first_entry_grants_the_realms_default_furniture_once() {
        let Some(pack) = real_pack() else {
            return;
        };
        let (mut world, owner) = editing_home(pack);
        let house = exterior(&world).main_house.unwrap().furniture_id;

        owner_entered_scene(&mut world, &entered(OWNER));
        owner_entered_scene(&mut world, &entered(OWNER));

        assert_eq!(item::count(&world, owner, house), 1);
    }

    #[test]
    fn an_arrangement_update_needs_the_owners_furniture_then_applies() {
        let Some(pack) = real_pack() else {
            return;
        };
        let (mut world, owner) = editing_home(pack);
        owner_entered_scene(&mut world, &entered(OWNER));
        let mut proposed = exterior(&world);
        let block = proposed.blocks.get_mut(&1).unwrap();
        let mut wall = block.deployed[0];
        wall.furniture_id = WALL_PIECE;
        wall.guid = 900_000;
        block.deployed.push(wall);
        let root = home_root(&world).unwrap();

        let refused = update_arrangement(&mut world, owner, OWNER, proposed.clone());
        let refused_stamp = world.get::<EditState>(root).unwrap().last_update;
        give(&mut world, owner, WALL_PIECE, 1);
        let refused_sent = world.resource_mut::<Outbox>().take();
        let applied = update_arrangement(&mut world, owner, OWNER, proposed);
        let applied_sent = world.resource_mut::<Outbox>().take();

        assert_eq!(
            refused,
            Err(Rejected(Retcode::HOME_FURNITURE_COUNT_NOT_ENOUGH))
        );
        assert_eq!(refused_stamp, None);
        assert_eq!(applied, Ok(()));
        assert!(world.get::<EditState>(root).unwrap().last_update.is_some());
        let marks = |sent: &[Outbound]| {
            let marked = sent.iter().filter(|out| out.to == Recipient::Player(OWNER));
            let marked =
                marked.filter(|out| HomeMarkPointNotify::try_from(out.packet.clone()).is_ok());
            marked.count()
        };
        assert_eq!((marks(&refused_sent), marks(&applied_sent)), (0, 1));
    }

    #[test]
    fn only_the_owner_leaving_its_home_keeps_and_sends_the_realm_map() {
        let (mut world, players) = home(shop_pack(), MONDAY, &[OWNER, GUEST]);
        let stale = HomeMarkPointNotify {
            mark_point_data_list: vec![HomeMarkPointSceneData::default()],
            ..HomeMarkPointNotify::default()
        };
        snapshot::on_owner_left(&mut world, players[0], stale.clone());
        world.resource_mut::<Outbox>().take();

        owner_leaving_home(&mut world, players[1]);
        let guest_left = world.resource_mut::<Outbox>().take();
        let kept_after_guest = snapshot::mark_points(&world, players[0]);
        owner_leaving_home(&mut world, players[0]);
        let owner_left = world.resource_mut::<Outbox>().take();

        let marks = |sent: &[Outbound]| {
            let sent = sent.iter().filter(|out| out.to == Recipient::Player(OWNER));
            let sent =
                sent.filter_map(|out| HomeMarkPointNotify::try_from(out.packet.clone()).ok());
            sent.collect::<Vec<_>>()
        };
        assert!(guest_left.is_empty());
        assert_eq!(kept_after_guest, stale);
        assert_eq!(marks(&owner_left), [HomeMarkPointNotify::default()]);
        assert_eq!(
            snapshot::mark_points(&world, players[0]),
            HomeMarkPointNotify::default()
        );
    }

    /// The fixture hero's `isDefaultUnlock` costume.
    const HERO_COSTUME: u32 = 290_101;

    /// `player`'s hero wearing `HERO_COSTUME`, placed in its realm when `placed`; its change event.
    fn dressed_hero(world: &mut World, uid: Uid, player: Entity, placed: bool) -> PlayerEvent {
        let reason = ActionReasonType::ADD_AVATAR;
        obtain(world, player, AvatarId(HERO), reason, AddNotify::Skip);
        let hero = by_id(world, player, AvatarId(HERO)).unwrap();
        let fashion = AvatarFashion {
            costume: Some(CostumeId(HERO_COSTUME)),
            ..AvatarFashion::default()
        };
        world.entity_mut(hero).insert(fashion);
        let deployed = if placed { vec![AvatarId(HERO)] } else { vec![] };
        world.entity_mut(player).insert(HomeSnapshot {
            deployed,
            ..HomeSnapshot::default()
        });

        let guid = world.get::<ObjectGuid>(hero).unwrap().0;
        PlayerEvent {
            uid,
            player,
            kind: PlayerEventKind::CostumeChanged { guid },
        }
    }

    fn hero_marks(costume_id: u32) -> HomeMarkPointNotify {
        let npc = HomeMarkPointNPCData {
            avatar_id: HERO,
            costume_id,
            ..HomeMarkPointNPCData::default()
        };
        let mark = HomeMarkPointFurnitureData {
            extra: Some(Extra::NpcData(npc)),
            ..HomeMarkPointFurnitureData::default()
        };
        let scene = HomeMarkPointSceneData {
            furniture_list: vec![mark],
            ..HomeMarkPointSceneData::default()
        };
        HomeMarkPointNotify {
            mark_point_data_list: vec![scene],
            ..HomeMarkPointNotify::default()
        }
    }

    fn decoded<M: TryFrom<Packet>>(sent: &[Outbound]) -> Vec<(Recipient, M)> {
        let decode = |out: &Outbound| Some((out.to.clone(), M::try_from(out.packet.clone()).ok()?));
        sent.iter().filter_map(decode).collect()
    }

    #[test]
    fn a_placed_companions_costume_reaches_the_owners_home_and_a_visitors_kept_map() {
        let (mut world, players) = home(fixture_pack(), MONDAY, &[OWNER, GUEST]);
        let owner_changed = dressed_hero(&mut world, OWNER, players[0], true);
        let guest_changed = dressed_hero(&mut world, GUEST, players[1], true);
        snapshot::on_owner_left(&mut world, players[1], hero_marks(0));
        world.resource_mut::<Outbox>().take();

        companion_costume_changed(&mut world, &owner_changed);
        let owner_sent = world.resource_mut::<Outbox>().take();
        companion_costume_changed(&mut world, &guest_changed);
        let guest_sent = world.resource_mut::<Outbox>().take();

        let [(to, told)] = decoded::<HomeAvatarCostumeChangeNotify>(&owner_sent)
            .try_into()
            .unwrap();
        assert_eq!(to, Recipient::World { except: None });
        assert_eq!((told.avatar_id, told.costume_id), (HERO, HERO_COSTUME));
        assert!(decoded::<HomeAvatarCostumeChangeNotify>(&guest_sent).is_empty());
        let to_guest = (Recipient::Player(GUEST), hero_marks(HERO_COSTUME));
        assert_eq!(decoded::<HomeMarkPointNotify>(&guest_sent), [to_guest]);
        assert_eq!(
            snapshot::mark_points(&world, players[1]),
            hero_marks(HERO_COSTUME)
        );
    }

    #[test]
    fn the_worn_costumes_leave_out_an_avatar_the_owner_lacks() {
        let (mut world, players) = home(fixture_pack(), MONDAY, &[OWNER]);
        dressed_hero(&mut world, OWNER, players[0], true);

        let worn = worn_costumes(&world, players[0], [AvatarId(HERO), AvatarId(10_000_099)]);

        assert_eq!(worn, BTreeMap::from([(AvatarId(HERO), HERO_COSTUME)]));
    }

    #[test]
    fn a_costume_change_of_an_avatar_not_placed_in_the_realm_sends_nothing() {
        let (mut world, players) = home(fixture_pack(), MONDAY, &[OWNER, GUEST]);
        let owner_changed = dressed_hero(&mut world, OWNER, players[0], false);
        let guest_changed = dressed_hero(&mut world, GUEST, players[1], false);
        world.resource_mut::<Outbox>().take();

        companion_costume_changed(&mut world, &owner_changed);
        companion_costume_changed(&mut world, &guest_changed);

        assert!(world.resource::<Outbox>().is_empty());
    }
}
