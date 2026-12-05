//! Realms, furniture formulas, suites and music, the first realm choice and the friend option.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::basic;
use open_shen_player_core::item::claim_use_op;
use open_shen_proto::game::{
    FriendEnterHomeOption, GetPlayerHomeCompInfoReq, HomeAllUnlockedBgmIdListNotify,
    HomeChooseModuleReq, HomeChooseModuleRsp, HomeModuleSeenReq, HomeModuleSeenRsp,
    HomeModuleUnlockNotify, HomeNewUnlockedBgmIdListNotify, PlayerHomeCompInfo,
    PlayerHomeCompInfoNotify, Retcode, SetFriendEnterHomeOptionReq, SetFriendEnterHomeOptionRsp,
    UnlockedFurnitureFormulaDataNotify, UnlockedFurnitureSuiteDataNotify,
};
use open_shen_resources::ItemUseOp;
use open_shen_types::{ItemId, SceneId, Uid};
use tracing::{debug, warn};

use crate::snapshot::HomeSnapshot;
use crate::trust::TrustRewards;
use crate::{OPEN_STATE_ENTER, send_to, watchers};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HomeModuleId(pub u32);

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct HomeUnlock {
    /// Official `init_home_module_id_`: set by the first realm choice, the home exists from then.
    pub first_module: Option<HomeModuleId>,
    pub modules: BTreeSet<HomeModuleId>,
    pub seen_modules: BTreeSet<HomeModuleId>,
    /// Furniture item ids, as the formula items name them.
    pub formulas: BTreeSet<ItemId>,
    pub suites: BTreeSet<u32>,
    pub bgms: BTreeSet<u32>,
    pub friend_option: FriendEnterHomeOption,
    /// Official `PlayerHomeModule` scenes: each scene entered, with the blocks granted (052).
    pub scenes: BTreeMap<(HomeModuleId, SceneId), BTreeSet<u32>>,
}

/// The first realm is chosen; the game builds the home aggregate from its default save.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HomeCreated {
    pub uid: Uid,
    pub module: HomeModuleId,
}

impl Event for HomeCreated {}

/// Copied into the home aggregate, so a visitor's entry check works with the owner offline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FriendEnterHomeOptionChanged {
    pub owner: Uid,
    pub option: FriendEnterHomeOption,
}

impl Event for FriendEnterHomeOptionChanged {}

/// The full sets after a change, for 052's module, suite and bgm checks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HomeUnlocksChanged {
    pub uid: Uid,
    pub modules: BTreeSet<u32>,
    pub suites: BTreeSet<u32>,
    pub bgms: BTreeSet<u32>,
}

impl Event for HomeUnlocksChanged {}

const OPS: [ItemUseOp; 4] = [
    ItemUseOp::UnlockHomeModule,
    ItemUseOp::UnlockFurnitureFormula,
    ItemUseOp::UnlockFurnitureSuite,
    ItemUseOp::UnlockHomeBgm,
];

pub(crate) fn claim_ops(world: &mut World, _: &WorldInit) {
    for op in OPS {
        claim_use_op(world, op);
    }
}

pub fn unlocks(world: &World, player: Entity) -> HomeUnlock {
    world.get::<HomeUnlock>(player).cloned().unwrap_or_default()
}

fn unlocks_mut(world: &mut World, player: Entity) -> Mut<'_, HomeUnlock> {
    crate::part_mut(world, player)
}

/// 052's default furniture: `scene` of `module` entered and `blocks` granted.
pub fn record_granted(
    world: &mut World,
    player: Entity,
    module: HomeModuleId,
    scene: SceneId,
    blocks: &BTreeSet<u32>,
) {
    let mut unlock = unlocks_mut(world, player);
    unlock
        .scenes
        .entry((module, scene))
        .or_default()
        .extend(blocks);
}

/// Official `chooseModuleByClient`: a free realm, up to the trust rank's free realm count.
pub fn choose_module(
    world: &mut World,
    player: Entity,
    module: HomeModuleId,
) -> Result<(), Retcode> {
    let unlock = unlocks(world, player);
    if unlock.modules.contains(&module) {
        return Ok(());
    }
    if !basic::is_open(world, player, OPEN_STATE_ENTER) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }
    let data = world.resource::<GameData>().0.clone();
    let tables = data.home();
    if !tables.modules.get(module.0).is_some_and(|row| row.is_free) {
        return Err(Retcode::FAIL);
    }
    if !unlock.modules.is_empty() {
        let level = HomeSnapshot::of(world, player).level();
        let allowed = tables
            .levels
            .get(level)
            .map_or(1, |row| row.free_unlock_module_count);
        let free = unlock.modules.iter().filter(|held| {
            let row = tables.modules.get(held.0);
            row.is_some_and(|row| row.is_free)
        });
        if free.count() as u32 >= allowed {
            return Err(Retcode::FAIL);
        }
    }

    unlock_module(world, player, module, false);
    Ok(())
}

/// Official `unlockModule`, the first realm when none is; the item path also sends the notify.
pub fn unlock_module(world: &mut World, player: Entity, module: HomeModuleId, notify: bool) {
    let mut unlock = unlocks_mut(world, player);
    let first = unlock.first_module.is_none();
    unlock.first_module.get_or_insert(module);
    if !unlock.modules.insert(module) && !first {
        return debug!("home module {} already unlocked", module.0);
    }
    notify_comp_info(world, player);
    if notify {
        let unlocked = HomeModuleUnlockNotify {
            module_id: module.0,
            ..HomeModuleUnlockNotify::default()
        };
        send_to(world, player, unlocked);
    }
    unlocks_changed(world, player);
    if first && let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) {
        emit(world, HomeCreated { uid, module });
    }
}

/// The item is already used, so a bad param or a known id only logs, as official.
pub(crate) fn on_item_used(world: &mut World, player: Entity, item: ItemId) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.item().materials.get(item) else {
        return;
    };
    for item_use in &row.item_use {
        if !OPS.contains(&item_use.use_op) {
            continue;
        }
        let param = item_use.use_param.first();
        let Some(id) = param.and_then(|param| param.trim().parse::<u32>().ok()) else {
            warn!("item {item} names no home unlock id: {param:?}");
            continue;
        };
        match item_use.use_op {
            ItemUseOp::UnlockHomeModule => unlock_module(world, player, HomeModuleId(id), true),
            ItemUseOp::UnlockFurnitureFormula => unlock_formula(world, player, ItemId(id)),
            ItemUseOp::UnlockFurnitureSuite => unlock_suite(world, player, id),
            _ => unlock_bgm(world, player, id),
        }
    }
}

fn unlock_formula(world: &mut World, player: Entity, furniture: ItemId) {
    if !unlocks_mut(world, player).formulas.insert(furniture) {
        return debug!("furniture formula {furniture} already unlocked");
    }
    let notify = UnlockedFurnitureFormulaDataNotify {
        furniture_id_list: vec![furniture.0],
        is_all: false,
        ..UnlockedFurnitureFormulaDataNotify::default()
    };
    send_to(world, player, notify);
    let count = unlocks(world, player).formulas.len() as u32;
    watchers::formulas_unlocked(world, player, count);
}

fn unlock_suite(world: &mut World, player: Entity, suite: u32) {
    if !unlocks_mut(world, player).suites.insert(suite) {
        return debug!("furniture suite {suite} already unlocked");
    }
    let notify = UnlockedFurnitureSuiteDataNotify {
        furniture_suite_id_list: vec![suite],
        is_all: false,
        ..UnlockedFurnitureSuiteDataNotify::default()
    };
    send_to(world, player, notify);
    unlocks_changed(world, player);
}

fn unlock_bgm(world: &mut World, player: Entity, bgm: u32) {
    if !unlocks_mut(world, player).bgms.insert(bgm) {
        return debug!("home bgm {bgm} already unlocked");
    }
    let notify = HomeNewUnlockedBgmIdListNotify {
        new_unlocked_bgm_id_list: vec![bgm],
        ..HomeNewUnlockedBgmIdListNotify::default()
    };
    send_to(world, player, notify);
    unlocks_changed(world, player);
    let count = unlocks(world, player).bgms.len() as u32;
    watchers::bgms_unlocked(world, player, count);
}

fn unlocks_changed(world: &mut World, player: Entity) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };
    let unlock = unlocks(world, player);
    let changed = HomeUnlocksChanged {
        uid,
        modules: unlock.modules.iter().map(|module| module.0).collect(),
        suites: unlock.suites,
        bgms: unlock.bgms,
    };
    emit(world, changed);
}

/// Official `setSeenModuleId`: an unlocked realm, once.
pub fn set_seen(world: &mut World, player: Entity, module: HomeModuleId) -> Result<(), Retcode> {
    let mut unlock = unlocks_mut(world, player);
    if !unlock.modules.contains(&module) || !unlock.seen_modules.insert(module) {
        return Err(Retcode::FAIL);
    }
    Ok(())
}

/// Official `onSetFriendEnterHomeOptionReq`.
pub fn set_friend_option(
    world: &mut World,
    player: Entity,
    option: FriendEnterHomeOption,
) -> Result<(), Retcode> {
    if !basic::is_open(world, player, crate::OPEN_STATE) {
        return Err(Retcode::HOME_STATE_NOT_OPEN);
    }
    if !(0..=2).contains(&option.0) {
        return Err(Retcode::FAIL);
    }
    if unlocks(world, player).friend_option == option {
        return Ok(());
    }
    unlocks_mut(world, player).friend_option = option;
    notify_comp_info(world, player);
    if let Some(&PlayerUid(owner)) = world.get::<PlayerUid>(player) {
        emit(world, FriendEnterHomeOptionChanged { owner, option });
    }
    Ok(())
}

/// Official `sendHomeCompInfoNotify`.
pub(crate) fn notify_comp_info(world: &mut World, player: Entity) {
    let unlock = unlocks(world, player);
    let taken = world
        .get::<TrustRewards>(player)
        .map(|rewards| rewards.taken.iter().copied().collect())
        .unwrap_or_default();
    let comp_info = PlayerHomeCompInfo {
        seen_module_id_list: unlock.seen_modules.iter().map(|module| module.0).collect(),
        unlocked_module_id_list: unlock.modules.iter().map(|module| module.0).collect(),
        levelup_reward_got_level_list: taken,
        friend_enter_home_option: unlock.friend_option,
        ..PlayerHomeCompInfo::default()
    };
    let notify = PlayerHomeCompInfoNotify {
        comp_info: Some(comp_info),
        ..PlayerHomeCompInfoNotify::default()
    };
    send_to(world, player, notify);
}

pub(crate) fn notify_all_formulas(world: &mut World, player: Entity) {
    let unlock = unlocks(world, player);
    let notify = UnlockedFurnitureFormulaDataNotify {
        furniture_id_list: unlock.formulas.iter().map(|item| item.0).collect(),
        is_all: true,
        ..UnlockedFurnitureFormulaDataNotify::default()
    };
    send_to(world, player, notify);
}

pub(crate) fn notify_all_suites(world: &mut World, player: Entity) {
    let unlock = unlocks(world, player);
    let notify = UnlockedFurnitureSuiteDataNotify {
        furniture_suite_id_list: unlock.suites.into_iter().collect(),
        is_all: true,
        ..UnlockedFurnitureSuiteDataNotify::default()
    };
    send_to(world, player, notify);
}

/// Official `sendAllUnlockedBgmIdListNotify`: every bgm row unlocked by default or by item.
pub(crate) fn notify_all_bgms(world: &mut World, player: Entity) {
    let notify = HomeAllUnlockedBgmIdListNotify {
        all_unlocked_bgm_id_list: all_unlocked_bgms(world, player),
        ..HomeAllUnlockedBgmIdListNotify::default()
    };
    send_to(world, player, notify);
}

fn all_unlocked_bgms(world: &World, player: Entity) -> Vec<u32> {
    let data = world.resource::<GameData>().0.clone();
    let unlocked = unlocks(world, player).bgms;
    let rows = data.home().bgms.iter();
    let rows = rows.filter(|row| row.is_default_unlock || unlocked.contains(&row.bgm_id));
    rows.map(|row| row.bgm_id).collect()
}

/// No response type exists; official answers with the notify alone.
pub(crate) fn on_get_comp_info(world: &mut World, ctx: &HandlerCtx, _: GetPlayerHomeCompInfoReq) {
    notify_comp_info(world, ctx.player);
}

pub(crate) fn on_choose_module(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomeChooseModuleReq,
) -> HomeChooseModuleRsp {
    let retcode = choose_module(world, ctx.player, HomeModuleId(req.module_id))
        .err()
        .unwrap_or(Retcode::SUCC);
    HomeChooseModuleRsp {
        module_id: req.module_id,
        retcode: retcode.0,
        ..HomeChooseModuleRsp::default()
    }
}

/// Official stops at the first refused id, answering the ones before it.
pub(crate) fn on_module_seen(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HomeModuleSeenReq,
) -> HomeModuleSeenRsp {
    let mut rsp = HomeModuleSeenRsp::default();
    for module_id in req.seen_module_id_list {
        if let Err(retcode) = set_seen(world, ctx.player, HomeModuleId(module_id)) {
            rsp.retcode = retcode.0;
            break;
        }
        rsp.seen_module_id_list.push(module_id);
    }
    rsp
}

pub(crate) fn on_set_friend_option(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SetFriendEnterHomeOptionReq,
) -> SetFriendEnterHomeOptionRsp {
    let retcode = set_friend_option(world, ctx.player, req.option)
        .err()
        .unwrap_or(Retcode::SUCC);
    SetFriendEnterHomeOptionRsp {
        retcode: retcode.0,
        ..SetFriendEnterHomeOptionRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::item::{self, ItemStacks, UseTargets};

    use super::*;
    use crate::testing::*;

    fn use_item(harness: &mut Harness, item_id: ItemId) {
        harness.give(item_id, 1);
        let guid = harness
            .world
            .get::<ItemStacks>(harness.player)
            .and_then(|stacks| stacks.stack(item_id))
            .unwrap()
            .guid;
        let targets = UseTargets::default();
        let plan = item::check_use(
            &mut harness.world,
            harness.player,
            guid,
            1,
            0,
            &targets,
            Ok(()),
        )
        .unwrap();
        item::consume(&mut harness.world, plan);
        harness.settle();
    }

    #[test]
    fn choosing_a_non_free_module_first_is_refused() {
        let mut harness = Harness::new();
        harness.open(crate::OPEN_STATE_ENTER);

        let paid = choose_module(
            &mut harness.world,
            harness.player,
            HomeModuleId(PAID_MODULE),
        );

        assert_eq!(paid, Err(Retcode::FAIL));
        assert!(unlocks(&harness.world, harness.player).modules.is_empty());
    }

    #[test]
    fn choosing_the_first_module_creates_the_home_once() {
        let mut harness = Harness::new();
        harness.open(crate::OPEN_STATE_ENTER);
        let free = HomeModuleId(FREE_MODULE);

        choose_module(&mut harness.world, harness.player, free).unwrap();
        choose_module(&mut harness.world, harness.player, free).unwrap();
        harness.settle();

        let unlock = unlocks(&harness.world, harness.player);
        assert_eq!(unlock.first_module, Some(free));
        assert_eq!(
            harness.recorded::<HomeCreated>(),
            [HomeCreated {
                uid: UID,
                module: free
            }]
        );
    }

    #[test]
    fn a_second_free_module_needs_a_trust_rank_with_room_for_it() {
        let mut harness = Harness::new();
        harness.open(crate::OPEN_STATE_ENTER);
        let other = HomeModuleId(OTHER_FREE_MODULE);
        choose_module(
            &mut harness.world,
            harness.player,
            HomeModuleId(FREE_MODULE),
        )
        .unwrap();

        let at_level_1 = choose_module(&mut harness.world, harness.player, other);
        crate::snapshot::on_level(&mut harness.world, harness.player, 2, 0);
        let at_level_2 = choose_module(&mut harness.world, harness.player, other);

        assert_eq!(at_level_1, Err(Retcode::FAIL));
        assert_eq!(at_level_2, Ok(()));
        let first = unlocks(&harness.world, harness.player).first_module;
        assert_eq!(first, Some(HomeModuleId(FREE_MODULE)));
    }

    #[test]
    fn choosing_before_the_entry_open_state_is_refused() {
        let mut harness = Harness::new();

        let result = choose_module(
            &mut harness.world,
            harness.player,
            HomeModuleId(FREE_MODULE),
        );

        assert_eq!(result, Err(Retcode::OPEN_STATE_NOT_OPEN));
    }

    #[test]
    fn a_module_unlock_item_adds_the_module() {
        let mut harness = Harness::new();

        use_item(&mut harness, MODULE_SCROLL);

        let unlock = unlocks(&harness.world, harness.player);
        assert!(unlock.modules.contains(&HomeModuleId(PAID_MODULE)));
        let [notify] = harness
            .sent_of::<HomeModuleUnlockNotify>()
            .try_into()
            .unwrap();
        assert_eq!(notify.module_id, PAID_MODULE);
        let [changed] = harness.recorded::<HomeUnlocksChanged>().try_into().unwrap();
        assert_eq!(changed.modules, BTreeSet::from([PAID_MODULE]));
    }

    #[test]
    fn unlocking_a_module_without_a_realm_makes_it_the_first_and_creates_the_home() {
        let mut harness = Harness::new();
        let (paid, free) = (HomeModuleId(PAID_MODULE), HomeModuleId(FREE_MODULE));

        unlock_module(&mut harness.world, harness.player, paid, false);
        unlock_module(&mut harness.world, harness.player, free, false);
        harness.settle();

        let unlock = unlocks(&harness.world, harness.player);
        assert_eq!(unlock.first_module, Some(paid));
        assert_eq!(unlock.modules, BTreeSet::from([free, paid]));
        assert_eq!(
            harness.recorded::<HomeCreated>(),
            [HomeCreated {
                uid: UID,
                module: paid
            }]
        );
        let sent = harness.sent();
        let infos: Vec<PlayerHomeCompInfoNotify> = sent
            .iter()
            .filter_map(|packet| packet.clone().try_into().ok())
            .collect();
        let last = infos
            .last()
            .and_then(|info| info.comp_info.clone())
            .unwrap();
        assert_eq!(last.unlocked_module_id_list, [FREE_MODULE, PAID_MODULE]);
        let unlocked = sent
            .into_iter()
            .filter_map(|packet| HomeModuleUnlockNotify::try_from(packet).ok());
        assert_eq!(unlocked.count(), 0);
    }

    #[test]
    fn formula_suite_and_bgm_items_unlock_by_their_param() {
        let mut harness = Harness::new();

        use_item(&mut harness, CHAIR_FORMULA);
        use_item(&mut harness, SUITE_SCROLL);
        use_item(&mut harness, BGM_SCROLL);

        let unlock = unlocks(&harness.world, harness.player);
        assert_eq!(unlock.formulas, BTreeSet::from([CHAIR]));
        assert_eq!(unlock.suites, BTreeSet::from([SUITE]));
        assert_eq!(unlock.bgms, BTreeSet::from([BGM]));
    }

    #[test]
    fn the_all_unlocked_bgm_list_adds_every_default_row_and_drops_unknown_ids() {
        let mut harness = Harness::new();
        use_item(&mut harness, BGM_SCROLL);
        let mut unlock = harness.world.get_mut::<HomeUnlock>(harness.player).unwrap();
        unlock.bgms.insert(999);
        harness.sent();

        notify_all_bgms(&mut harness.world, harness.player);

        let [notify] = harness
            .sent_of::<HomeAllUnlockedBgmIdListNotify>()
            .try_into()
            .unwrap();
        assert_eq!(notify.all_unlocked_bgm_id_list, [BGM, DEFAULT_BGM]);
    }

    #[test]
    fn a_module_is_seen_once_and_only_when_unlocked() {
        let mut harness = Harness::new();
        let module = HomeModuleId(PAID_MODULE);

        let locked = set_seen(&mut harness.world, harness.player, module);
        unlock_module(&mut harness.world, harness.player, module, false);
        let first = set_seen(&mut harness.world, harness.player, module);
        let again = set_seen(&mut harness.world, harness.player, module);

        assert_eq!(
            (locked, first, again),
            (Err(Retcode::FAIL), Ok(()), Err(Retcode::FAIL))
        );
    }

    #[test]
    fn the_friend_option_needs_the_home_and_announces_a_change() {
        let mut harness = Harness::new();
        let direct = FriendEnterHomeOption::DIRECT;

        let closed = set_friend_option(&mut harness.world, harness.player, direct);
        harness.open(crate::OPEN_STATE);
        let bad = set_friend_option(&mut harness.world, harness.player, FriendEnterHomeOption(7));
        set_friend_option(&mut harness.world, harness.player, direct).unwrap();
        harness.settle();

        assert_eq!(closed, Err(Retcode::HOME_STATE_NOT_OPEN));
        assert_eq!(bad, Err(Retcode::FAIL));
        assert_eq!(
            harness.recorded::<FriendEnterHomeOptionChanged>(),
            [FriendEnterHomeOptionChanged {
                owner: UID,
                option: direct
            }]
        );
    }
}
