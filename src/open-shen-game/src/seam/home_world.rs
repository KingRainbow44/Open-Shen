//! Home requests that need the requester's player side, run in the home world.

use open_shen_ecs::prelude::*;
use open_shen_feature_home::companion;
use open_shen_feature_home::unlock::unlocks;
use open_shen_player_core::item::{self, ActionReason, Cost};
use open_shen_player_core::{avatar, basic};
use open_shen_player_quest::api::is_quest_finished;
use open_shen_player_watcher::{Step, WatcherConfig, report_with};
use open_shen_proto::game::{
    ActionReasonType, HomeBasicInfo, HomeBasicInfoNotify, HomeChangeModuleReq, HomeChangeModuleRsp,
    HomeLimitedShop, HomeLimitedShopBuyGoodsReq, HomeLimitedShopBuyGoodsRsp,
    HomeLimitedShopGoodsListReq, HomeLimitedShopGoodsListRsp, HomePlantSeedReq, HomePlantSeedRsp,
    HomeSceneInitFinishReq, HomeSceneInitFinishRsp, HomeUpdateArrangementInfoReq,
    HomeUpdateArrangementInfoRsp, Retcode,
};
use open_shen_resources::WatcherTriggerType;
use open_shen_types::{ItemCount, ItemId, QuestId, SceneId, Uid};
use open_shen_world_home::arrangement::{self, SceneArrangement};
use open_shen_world_home::edit::{EditMode, EditState, check_update};
use open_shen_world_home::module::{change_module, choose_first_module, current_module};
use open_shen_world_home::root::{HomeLevel, HomeOwnerCard, HomeUnlocks};
use open_shen_world_home::shop::{self, BuyPlan};
use open_shen_world_home::validate::furniture_needed;
use open_shen_world_home::{comfort, home_root, notify_after_init, notify_field, plant};
use open_shen_world_scene::events::EnteredScene;
use tracing::warn;

use super::txn::{Rejected, transact};

pub(super) fn register(r: &mut Registrar) {
    r.on_event(entered_home_scene);
    r.on_request(on_update_arrangement);
    r.on_request(on_change_module);
    r.on_request(on_plant_seed);
    r.on_request(on_scene_init_finish);
    r.on_request(on_goods_list);
    r.on_request(on_buy_goods);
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

/// Official `Home::notifyAllDataToPlayer` from `playerEnter`, so a scene jump sends nothing.
fn entered_home_scene(world: &mut World, event: &EnteredScene) {
    let Some(root) = home_root(world) else {
        return;
    };
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    if world.get::<EntryNotified>(player).is_some() {
        return;
    }

    world.entity_mut(player).insert(EntryNotified);
    if event.uid == world.resource::<WorldOwner>().uid {
        sync_owner_facts(world, root, player);
    }
    let Some(info) = basic_info(world) else {
        return;
    };
    let notify = HomeBasicInfoNotify {
        basic_info: Some(info),
        ..HomeBasicInfoNotify::default()
    };
    send(world, Recipient::Player(event.uid), notify);
    let comfort = comfort::info_notify(world);
    send(world, Recipient::Player(event.uid), comfort);
}

/// The owner's own facts win over the copies, which a restored home may lack.
fn sync_owner_facts(world: &mut World, root: Entity, player: Entity) {
    let unlock = unlocks(world, player);
    let copied = HomeUnlocks {
        modules: unlock.modules.iter().map(|module| module.0).collect(),
        suites: unlock.suites,
        bgms: unlock.bgms,
    };
    let mut entity = world.entity_mut(root);
    entity.insert(copied);
    if let Some(mut card) = entity.get_mut::<HomeOwnerCard>() {
        card.enter_option = unlock.friend_option.0 as u32;
    }

    // `HomeCreated` is sent once, and a restart drops it if the home was not loaded.
    if let Some(first) = unlock.first_module
        && current_module(world).is_none()
        && let Err(error) = choose_first_module(world, first.0)
    {
        warn!("first home module {} refused on entry: {error}", first.0);
    }
}

/// 052's part of `HomeBasicInfo` with its `HomeLevel`; `None` outside a home world.
pub(crate) fn basic_info(world: &World) -> Option<HomeBasicInfo> {
    let root = home_root(world)?;
    let level = world.get::<HomeLevel>(root).copied().unwrap_or_default();
    let card = world
        .get::<HomeOwnerCard>(root)
        .cloned()
        .unwrap_or_default();
    let editing = world.get::<EditState>(root);
    let module = current_module(world);

    Some(HomeBasicInfo {
        owner_nick_name: card.nickname,
        limited_shop_info: Some(shop::shop_info(world)),
        cur_module_id: module.map_or(0, |module| module.module_id),
        is_in_edit_mode: editing.is_some_and(|state| state.mode != EditMode::Normal),
        exp: level.exp,
        home_owner_uid: world.resource::<WorldOwner>().uid.0,
        cur_room_scene_id: module.map_or(0, |module| module.room_scene.0),
        level: level.level,
        ..HomeBasicInfo::default()
    })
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
    let current = module.and_then(|module| module.scenes.get(&proposed.scene_id));
    let needed = match (module, current) {
        (Some(module), Some(current)) => furniture_needed(data.home(), module, current, proposed),
        _ => Default::default(),
    };
    let owned = needed
        .into_keys()
        .map(|id| (id, item::count(world, player, id)));
    let level = home_root(world).and_then(|root| world.get::<HomeLevel>(root));

    open_shen_world_home::ArrangementFacts {
        owned_furniture: owned.collect(),
        owned_avatars: avatar::ids(world, player).into_iter().collect(),
        unlocked_suites: unlocks(world, player).suites,
        home_level: level.map_or(1, |level| level.level),
        home_avatar_open: basic::is_open(world, player, open_shen_feature_home::OPEN_STATE_AVATAR),
    }
}

/// `HomeUpdateArrangementInfoReq` as a transaction: 052's check with 075's facts, then apply.
pub(crate) fn update_arrangement(
    world: &mut World,
    player: Entity,
    uid: Uid,
    proposed: SceneArrangement,
) -> Result<(), Rejected> {
    let check = |world: &mut World| {
        let facts = layout_facts(world, player, &proposed);
        check_update(world, uid, &proposed, &facts).map_err(home_refusal)?;
        Ok(proposed)
    };
    transact(world, check, |world, proposed| {
        if let Err(error) = arrangement::apply(world, proposed) {
            warn!("checked home arrangement of {uid} not applied: {error}");
        }
    })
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
    if result.is_ok()
        && current_room(world) != room
        && let Some(info) = basic_info(world)
    {
        let notify = HomeBasicInfoNotify {
            basic_info: Some(info),
            ..HomeBasicInfoNotify::default()
        };
        send(world, Recipient::World { except: None }, notify);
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
    });
    HomePlantSeedRsp {
        retcode: retcode(result),
        ..HomePlantSeedRsp::default()
    }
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
        companion::notify_event_data(world, ctx.player);
    }
    notify_after_init(world, ctx.uid);
    HomeSceneInitFinishRsp::default()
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
    use open_shen_feature_home::unlock::{HomeModuleId, HomeUnlock};
    use open_shen_player_watcher::{WatcherId, WatcherKind, add, progress};
    use open_shen_resources::{
        Area, ConstValueRow, ConstValues, HomeLimitShopRow, HomeTables, ItemTables, MaterialRow,
        PackDir, ResourcePack, ResourcesConfig, Table, TypeName,
    };
    use open_shen_types::{ItemType, UnixMillis};
    use open_shen_world_home::shop::HomeLimitedShop;
    use open_shen_world_scene::kind::SceneKind;

    use super::*;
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
        }
    }

    fn basic_infos_sent(world: &mut World) -> usize {
        let sent = world.resource_mut::<Outbox>().take();
        let infos = sent
            .into_iter()
            .filter(|outbound| HomeBasicInfoNotify::try_from(outbound.packet.clone()).is_ok());
        infos.count()
    }

    #[test]
    fn a_move_between_home_scenes_sends_no_second_basic_info() {
        let (mut world, _) = home(shop_pack(), SATURDAY, &[OWNER]);

        entered_home_scene(&mut world, &entered(OWNER));
        let first = basic_infos_sent(&mut world);
        entered_home_scene(&mut world, &entered(OWNER));
        let second = basic_infos_sent(&mut world);

        assert_eq!((first, second), (1, 0));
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
    fn home_basic_info_takes_level_and_exp_from_home_level() {
        let (mut world, _) = home(shop_pack(), SATURDAY, &[]);
        let root = home_root(&world).unwrap();
        world
            .entity_mut(root)
            .insert(HomeLevel { level: 3, exp: 120 });

        let info = basic_info(&world).unwrap();

        assert_eq!((info.level, info.exp), (3, 120));
        assert_eq!(info.home_owner_uid, OWNER.0);
        assert!(!info.is_in_edit_mode);
        assert_eq!(info.limited_shop_info.unwrap().uid, OWNER.0);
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

    #[test]
    fn an_arrangement_update_needs_the_owners_furniture_then_applies() {
        let Some(pack) = real_pack() else {
            return;
        };
        let top = pack.home().max_level();
        let (mut world, players) = home(pack, MONDAY, &[OWNER]);
        let owner = players[0];
        let root = home_root(&world).unwrap();
        world
            .entity_mut(root)
            .insert(HomeLevel { level: top, exp: 0 });
        open_shen_world_home::module::choose_first_module(&mut world, 1).unwrap();
        open_shen_world_home::edit::change_edit_mode(&mut world, OWNER, true).unwrap();
        open_shen_world_home::edit::enter_finish(&mut world, OWNER).unwrap();
        let module = current_module(&world).unwrap().clone();
        let exterior = module.scenes[&module.exterior].clone();
        let data = world.resource::<GameData>().0.clone();
        let needed = furniture_needed(data.home(), &module, &exterior, &exterior);

        let refused = update_arrangement(&mut world, owner, OWNER, exterior.clone());
        for (&furniture, &count) in &needed {
            give(&mut world, owner, furniture, count);
        }
        let refused_stamp = world.get::<EditState>(root).unwrap().last_update;
        let applied = update_arrangement(&mut world, owner, OWNER, exterior);

        assert_eq!(
            refused,
            Err(Rejected(Retcode::HOME_FURNITURE_COUNT_NOT_ENOUGH))
        );
        assert_eq!(refused_stamp, None);
        assert_eq!(applied, Ok(()));
        assert!(world.get::<EditState>(root).unwrap().last_update.is_some());
    }
}
