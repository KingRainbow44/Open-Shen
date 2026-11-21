//! The home root, the trust rank and the restore of the home aggregate.

use std::collections::BTreeSet;

use open_shen_ecs::persist::restore_into;
use open_shen_ecs::prelude::*;
use open_shen_resources::{HomeLevelRow, Table};
use open_shen_types::Uid;
use tracing::{debug, warn};

use crate::comfort::module_comfort;
use crate::edit::EditState;
use crate::events::{HomeComfortChanged, HomeLevelChanged, ModuleComfort};
use crate::frames::HomePictureFrames;
use crate::module::HomeModules;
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

/// Called by `init_world` for a home world; `restore_home` loads the saved aggregate into it.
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
            HomePictureFrames::default(),
            EditState::default(),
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
    if after == before {
        return Some(change);
    }

    world.entity_mut(root).insert(after);
    if after.level != before.level {
        on_level_change(world, root, change);
    }
    let owner = owner_of_root(world);
    emit(
        world,
        HomeLevelChanged {
            owner,
            level: after.level,
            exp: after.exp,
        },
    );

    Some(change)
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
    if let Err(error) = crate::scenes::spawn_live(world) {
        debug!(
            "home of {} restored without live scenes: {error}",
            owner_of_root(world)
        );
    }
    Ok(root)
}

pub(crate) fn owner_of_root(world: &World) -> Uid {
    world.resource::<WorldOwner>().uid
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{CHAIR, EXTERIOR, drain_events, piece, tables, world};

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
}
