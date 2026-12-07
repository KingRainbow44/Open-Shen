//! The home root, the trust rank and the restore of the home aggregate.

use std::collections::BTreeSet;

use open_shen_ecs::persist::restore_into;
use open_shen_ecs::prelude::*;
use open_shen_proto::game::{HomeBasicInfo, HomeBasicInfoNotify};
use open_shen_resources::{HomeLevelRow, Table};
use open_shen_types::Uid;
use tracing::{debug, warn};

use crate::comfort::module_comfort;
use crate::edit::{EditMode, EditState};
use crate::events::{HomeComfortChanged, HomeLevelChanged, ModuleComfort};
use crate::frames::{HomeCustomFurniture, HomePictureFrames};
use crate::module::{HomeModules, current_module};
use crate::plant::HomeFields;
use crate::scenes::respawn_live;
use crate::shop::HomeLimitedShop;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HomeRoot {
    pub owner: Uid,
}

/// The home root of this world, set once by `spawn_root`.
#[derive(Resource, Clone, Copy, Debug)]
pub struct HomeRootEntity(pub Entity);

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct HomeOwnerCard {
    pub nickname: String,
    pub enter_option: u32,
}

/// The trust rank, as the official `HomeBasicComp` level and exp.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HomeLevel {
    pub level: u32,
    pub exp: u64,
}

impl Default for HomeLevel {
    fn default() -> Self {
        Self { level: 1, exp: 0 }
    }
}

/// 075's unlocked modules, suites and bgms, cached for checks.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct HomeUnlocks {
    pub modules: BTreeSet<u32>,
    pub suites: BTreeSet<u32>,
    pub bgms: BTreeSet<u32>,
}

/// The home's game time is the `PausableClock` beside this on the root.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HomeClock {
    pub total_home_time_s: u32,
}

/// The two official `HomeBasicComp::addExp` callers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomeExpReason {
    FurnitureMake,
    Gm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LevelChange {
    pub before: HomeLevel,
    pub after: HomeLevel,
}

pub fn home_root(world: &World) -> Option<Entity> {
    world.get_resource::<HomeRootEntity>().map(|root| root.0)
}

/// Called by `init_world` for a home world.
/// `restore_home` loads the saved aggregate into it.
pub fn spawn_root(world: &mut World, owner: Uid) -> Entity {
    let now = world.resource::<WallClock>().now();
    let root = world
        .spawn((
            HomeRoot { owner },
            HomeOwnerCard::default(),
            HomeLevel::default(),
            HomeUnlocks::default(),
            HomeClock::default(),
            PausableClock::new(0, now),
            HomeModules::default(),
            HomeLimitedShop::default(),
            HomeFields::default(),
            crate::fish::HomeFish::default(),
            HomePictureFrames::default(),
            HomeCustomFurniture::default(),
            EditState::default(),
            crate::crops::HomeCrops::default(),
            (
                crate::summon::HomeSummons::default(),
                crate::records::HomeGroupRecords::default(),
            ),
        ))
        .id();
    world.insert_resource(HomeRootEntity(root));

    root
}

/// Official `addExp`: levels up through each row's `exp`; exp past the last level is dropped.
pub fn level_up(
    levels: &Table<HomeLevelRow>,
    max_level: u32,
    level: HomeLevel,
    add: u64,
) -> HomeLevel {
    let mut next = HomeLevel {
        level: level.level,
        exp: level.exp + add,
    };
    while next.level < max_level {
        let Some(row) = levels.get(next.level) else {
            break;
        };
        if next.exp < u64::from(row.exp) {
            return next;
        }
        next.exp -= u64::from(row.exp);
        next.level += 1;
    }
    if next.level >= max_level {
        next.exp = 0;
    }
    next
}

/// A home that is not loaded drops the exp with a warning, as official `findMyHome` failing.
pub fn add_home_exp(world: &mut World, exp: u64, reason: HomeExpReason) -> Option<LevelChange> {
    let Some(root) = home_root(world) else {
        warn!("home exp {exp} ({reason:?}) dropped: no home loaded");
        return None;
    };
    let data = world.resource::<GameData>().0.clone();
    let tables = data.home();
    let before = world.get::<HomeLevel>(root).copied().unwrap_or_default();
    let after = level_up(&tables.levels, tables.max_level(), before, exp);
    let change = LevelChange { before, after };
    if after != before {
        apply_level(world, root, change);
    }

    Some(change)
}

/// Official `HomeBasicComp::setLevelByGm`: a level with a row, the exp kept.
pub fn set_level_by_gm(world: &mut World, level: u32) -> Option<LevelChange> {
    let root = home_root(world)?;
    let data = world.resource::<GameData>().0.clone();
    data.home().levels.get(level)?;
    let before = world.get::<HomeLevel>(root).copied().unwrap_or_default();
    let change = LevelChange {
        before,
        after: HomeLevel { level, ..before },
    };

    apply_level(world, root, change);
    Some(change)
}

fn apply_level(world: &mut World, root: Entity, change: LevelChange) {
    let LevelChange { before, after } = change;
    world.entity_mut(root).insert(after);
    if after.level != before.level {
        on_level_change(world, root, change);
    }
    notify_basic_info(world, Recipient::World { except: None });
    let owner = owner_of_root(world);
    emit(
        world,
        HomeLevelChanged {
            owner,
            level: after.level,
            exp: after.exp,
        },
    );
}

/// The home's `HomeBasicInfo`; `None` outside a home world.
pub fn basic_info(world: &World) -> Option<HomeBasicInfo> {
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
        limited_shop_info: Some(crate::shop::shop_info(world)),
        cur_module_id: module.map_or(0, |module| module.module_id),
        is_in_edit_mode: editing.is_some_and(|state| state.mode != EditMode::Normal),
        exp: level.exp,
        home_owner_uid: owner_of_root(world).0,
        cur_room_scene_id: module.map_or(0, |module| module.room_scene.0),
        level: level.level,
        ..HomeBasicInfo::default()
    })
}

/// Official `Home::notifyHomeBasicInfo`.
pub fn notify_basic_info(world: &mut World, to: Recipient) {
    let Some(info) = basic_info(world) else {
        return;
    };
    let notify = HomeBasicInfoNotify {
        basic_info: Some(info),
        ..HomeBasicInfoNotify::default()
    };
    send(world, to, notify);
}

/// Official `onHomeLevelChange`: blocks unlock, comfort is recounted and the spirit changes.
fn on_level_change(world: &mut World, root: Entity, change: LevelChange) {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.home();
    let outdoor = tables
        .levels
        .get(change.after.level)
        .map_or(0, |row| row.outdoor_unlock_block_count);
    let Some(mut modules) = world.get_mut::<HomeModules>(root) else {
        return;
    };

    let mut moved = Vec::new();
    for module in modules.modules.values_mut() {
        let before = module_comfort(tables, module, change.before.level).total;
        module.unlock_blocks(outdoor);
        let after = module_comfort(tables, module, change.after.level).total;
        if after != before {
            moved.push(ModuleComfort {
                module_id: module.module_id,
                comfort: after,
            });
        }
    }

    if !moved.is_empty() {
        let owner = owner_of_root(world);
        emit(
            world,
            HomeComfortChanged {
                owner,
                modules: moved,
            },
        );
    }
    respawn_live(world);
}

/// Loads the home aggregate into this world's root; an empty envelope is a first visit.
pub fn restore_home(
    world: &mut World,
    registry: &PersistRegistry,
    envelope: &SaveEnvelope,
) -> Result<Entity, PersistError> {
    let root = home_root(world).expect("init_world spawns the root of a home world");
    restore_into(world, registry, root, PersistScope::Home, envelope)?;
    follow_houses(world, root);
    crate::frames::init_custom(world);
    if let Err(error) = crate::scenes::spawn_live(world) {
        debug!(
            "home of {} restored without live scenes: {error}",
            owner_of_root(world)
        );
    }
    Ok(root)
}

/// A realm saved while its room was the module row's default moves to its main house's room.
fn follow_houses(world: &mut World, root: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.home();
    let level = world.get::<HomeLevel>(root).copied().unwrap_or_default();
    let outdoor = tables
        .levels
        .get(level.level)
        .map_or(0, |row| row.outdoor_unlock_block_count);
    let Some(mut modules) = world.get_mut::<HomeModules>(root) else {
        return;
    };

    for module in modules.modules.values_mut() {
        if let Err(error) = module.follow_house(tables, outdoor) {
            warn!("home module {} kept its room: {error}", module.module_id);
        }
    }
}

pub(crate) fn owner_of_root(world: &World) -> Uid {
    world.resource::<WorldOwner>().uid
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::HomeBasicInfoNotify;

    use super::*;
    use crate::testing::{CHAIR, EXTERIOR, OWNER, drain_events, piece, tables, world};

    fn level(level: u32, exp: u64) -> HomeLevel {
        HomeLevel { level, exp }
    }

    #[test]
    fn home_exp_levels_up_through_the_level_table() {
        let tables = tables();

        assert_eq!(level_up(&tables.levels, 3, level(1, 0), 299), level(1, 299));
        assert_eq!(level_up(&tables.levels, 3, level(1, 0), 300), level(2, 0));
        assert_eq!(level_up(&tables.levels, 3, level(1, 100), 900), level(3, 0));
        assert_eq!(
            level_up(&tables.levels, 3, level(1, 100), 500),
            level(2, 300)
        );
    }

    #[test]
    fn home_exp_stops_at_the_last_level() {
        let tables = tables();

        assert_eq!(level_up(&tables.levels, 3, level(2, 0), 5_000), level(3, 0));
        assert_eq!(level_up(&tables.levels, 3, level(3, 0), 5_000), level(3, 0));
    }

    #[test]
    fn exp_for_an_unloaded_home_is_dropped_with_a_warning() {
        let mut world = World::new();

        assert_eq!(
            add_home_exp(&mut world, 100, HomeExpReason::FurnitureMake),
            None
        );
    }

    #[test]
    fn exp_that_changes_nothing_emits_no_level_event() {
        let mut world = world();
        add_home_exp(&mut world, 900, HomeExpReason::Gm);
        drain_events::<HomeLevelChanged>(&mut world);

        add_home_exp(&mut world, 100, HomeExpReason::Gm);

        assert!(drain_events::<HomeLevelChanged>(&mut world).is_empty());
    }

    #[test]
    fn added_exp_tells_everyone_in_the_home_the_new_basic_info() {
        let mut world = world();

        add_home_exp(&mut world, 120, HomeExpReason::Gm);

        let sent = world.resource_mut::<Outbox>().take();
        let [out] = sent.try_into().unwrap();
        assert_eq!(out.to, Recipient::World { except: None });
        let info = HomeBasicInfoNotify::try_from(out.packet)
            .unwrap()
            .basic_info
            .unwrap();
        assert_eq!((info.level, info.exp), (1, 120));
        assert_eq!(info.home_owner_uid, OWNER.0);
    }

    #[test]
    fn home_basic_info_takes_level_and_exp_from_home_level() {
        let mut world = world();
        let root = home_root(&world).unwrap();
        world.entity_mut(root).insert(level(3, 120));

        let info = basic_info(&world).unwrap();

        assert_eq!((info.level, info.exp), (3, 120));
        assert_eq!(info.home_owner_uid, OWNER.0);
        assert!(!info.is_in_edit_mode);
        assert_eq!(info.limited_shop_info.unwrap().uid, OWNER.0);
    }

    #[test]
    fn a_level_up_reports_each_module_whose_comfort_moved() {
        let mut world = world();
        crate::module::choose_first_module(&mut world, 1).unwrap();
        drain_events::<HomeComfortChanged>(&mut world);
        let root = home_root(&world).unwrap();
        let mut modules = world.get_mut::<HomeModules>(root).unwrap();
        let exterior = modules
            .modules
            .get_mut(&1)
            .unwrap()
            .scenes
            .get_mut(&EXTERIOR)
            .unwrap();
        exterior.blocks.get_mut(&1).unwrap().deployed = vec![piece(CHAIR, 50); 5];

        add_home_exp(&mut world, 300, HomeExpReason::Gm);

        let changed = drain_events::<HomeComfortChanged>(&mut world);
        let comfort = ModuleComfort {
            module_id: 1,
            comfort: 1_000 + 10 + 20 + 50 + 60,
        };
        assert_eq!(changed[0].modules, [comfort]);
    }

    #[test]
    fn added_exp_updates_the_root_and_unlocks_exterior_blocks_of_the_new_level() {
        let mut world = world();
        crate::module::choose_first_module(&mut world, 1).unwrap();

        let change = add_home_exp(&mut world, 300, HomeExpReason::Gm).unwrap();

        assert_eq!(change.after, level(2, 0));
        let root = home_root(&world).unwrap();
        assert_eq!(*world.get::<HomeLevel>(root).unwrap(), level(2, 0));
        let modules = world.get::<HomeModules>(root).unwrap();
        let exterior = &modules.modules[&1].scenes[&crate::testing::EXTERIOR];
        assert_eq!(exterior.unlocked_blocks(), [1, 2]);
    }

    #[test]
    fn a_gm_level_keeps_the_exp_and_moves_everything_a_level_up_does() {
        let mut world = world();
        crate::module::choose_first_module(&mut world, 1).unwrap();
        add_home_exp(&mut world, 120, HomeExpReason::Gm);
        drain_events::<HomeLevelChanged>(&mut world);
        world.resource_mut::<Outbox>().take();

        let change = set_level_by_gm(&mut world, 3).unwrap();

        assert_eq!(change.after, level(3, 120));
        let root = home_root(&world).unwrap();
        assert_eq!(*world.get::<HomeLevel>(root).unwrap(), level(3, 120));
        let modules = world.get::<HomeModules>(root).unwrap();
        let exterior = &modules.modules[&1].scenes[&crate::testing::EXTERIOR];
        assert_eq!(exterior.unlocked_blocks(), [1, 2]);
        let [changed] = drain_events::<HomeLevelChanged>(&mut world)
            .try_into()
            .unwrap();
        assert_eq!((changed.level, changed.exp), (3, 120));
        assert_eq!(world.resource_mut::<Outbox>().take().len(), 1);
    }

    #[test]
    fn a_gm_level_without_a_row_changes_nothing() {
        let mut world = world();

        assert_eq!(set_level_by_gm(&mut world, 4), None);

        let root = home_root(&world).unwrap();
        assert_eq!(
            world.get::<HomeLevel>(root).copied().unwrap_or_default(),
            level(1, 0)
        );
        assert!(drain_events::<HomeLevelChanged>(&mut world).is_empty());
    }
}
