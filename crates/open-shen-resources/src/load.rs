use std::collections::BTreeMap;
use std::panic;
use std::thread::{self, ScopedJoinHandle};
use std::time::Instant;

use tracing::{info, warn};

use crate::area::{
    AchievementTables, Area, AvatarTables, CraftTables, DropTables, DungeonTables,
    ExplorationTables, GachaTables, GadgetTables, ItemTables, MonsterTables, NpcTables,
    RoleCombatTables, SceneTables, TowerTables, WatcherTables, WeaponTables, WorldSpawnTables,
};
use crate::binout::ability::AbilityTables;
use crate::binout::widget::WidgetTables;
use crate::config::ResourcesConfig;
use crate::error::{LoadError, PackError};
use crate::excel::activity::ActivityTables;
use crate::excel::gcg::GcgTables;
use crate::excel::home::HomeTables;
use crate::excel::shop::ShopTables;
use crate::formula::drop;
use crate::index::PathHashIndex;
use crate::index::names::NameIndex;
use crate::pack::PackDir;
use crate::pack::manifest::ClientCodec;
use crate::quest::QuestTables;
use crate::server::drop::fish::check_fish_drop_items;

#[derive(Debug)]
pub struct ResourcePack {
    client_version: String,
    codec: ClientCodec,
    path_hashes: PathHashIndex,
    avatar: Option<AvatarTables>,
    weapon: Option<WeaponTables>,
    item: Option<ItemTables>,
    scene: Option<SceneTables>,
    gadget: Option<GadgetTables>,
    monster: Option<MonsterTables>,
    npc: Option<NpcTables>,
    dungeon: Option<DungeonTables>,
    tower: Option<TowerTables>,
    shop: Option<ShopTables>,
    gacha: Option<GachaTables>,
    ability: Option<AbilityTables>,
    drop: Option<DropTables>,
    quest: Option<QuestTables>,
    names: Option<NameIndex>,
    craft: Option<CraftTables>,
    watcher: Option<WatcherTables>,
    achievement: Option<AchievementTables>,
    activity: Option<ActivityTables>,
    home: Option<HomeTables>,
    gcg: Option<GcgTables>,
    widget: Option<WidgetTables>,
    exploration: Option<ExplorationTables>,
    role_combat: Option<RoleCombatTables>,
    world_spawns: Option<WorldSpawnTables>,
}

type AreaResult<T> = Option<Result<T, Vec<PackError>>>;

impl ResourcePack {
    /// Loads the pack from disk. Blocking: call from `spawn_blocking` in async code.
    pub fn load(config: &ResourcesConfig, areas: &[Area]) -> Result<Self, LoadError> {
        let pack = PackDir::open(config).map_err(|error| LoadError(vec![error]))?;
        Self::load_from(&pack, areas)
    }

    /// [`Self::load`] over an open pack, so `read_scripts` needs no second open.
    pub fn load_from(pack: &PackDir, areas: &[Area]) -> Result<Self, LoadError> {
        let started = Instant::now();

        let resources = Self::load_tables(pack, areas)?;
        resources.check_references(areas)?;
        resources.log_loaded(started);

        Ok(resources)
    }

    /// Loads each wanted area on its own thread, failing with every error they hit.
    fn load_tables(pack: &PackDir, areas: &[Area]) -> Result<Self, LoadError> {
        let client_version = pack.manifest().client_version.clone();
        let codec = ClientCodec::of(&client_version).map_err(|error| LoadError(vec![error]))?;

        let wants = |area| areas.contains(&area);
        let needs_path_hashes = areas.iter().any(|area| area.reads_path_hashes());

        let (
            path_hashes,
            avatar,
            weapon,
            item,
            scene,
            gadget,
            monster,
            npc,
            dungeon,
            tower,
            shop,
            gacha,
            ability,
            drop,
            quest,
            names,
            craft,
            watcher,
            achievement,
            activity,
            home,
            gcg,
            widget,
            exploration,
            role_combat,
            world_spawns,
        ) = thread::scope(|scope| {
            let path_hashes = needs_path_hashes
                .then(|| scope.spawn(|| PathHashIndex::load(pack).map_err(|error| vec![error])));
            let avatar = wants(Area::Avatar).then(|| scope.spawn(|| AvatarTables::load(pack)));
            let weapon = wants(Area::Weapon).then(|| scope.spawn(|| WeaponTables::load(pack)));
            let item = wants(Area::Item).then(|| scope.spawn(|| ItemTables::load(pack)));
            let scene = wants(Area::Scene).then(|| scope.spawn(|| SceneTables::load(pack)));
            let gadget = wants(Area::Gadget).then(|| scope.spawn(|| GadgetTables::load(pack)));
            let monster = wants(Area::Monster).then(|| scope.spawn(|| MonsterTables::load(pack)));
            let npc = wants(Area::Npc).then(|| scope.spawn(|| NpcTables::load(pack)));
            let dungeon = wants(Area::Dungeon).then(|| scope.spawn(|| DungeonTables::load(pack)));
            let tower = wants(Area::Tower).then(|| scope.spawn(|| TowerTables::load(pack)));
            let shop = wants(Area::Shop).then(|| scope.spawn(|| ShopTables::load(pack)));
            let gacha = wants(Area::Gacha).then(|| scope.spawn(|| GachaTables::load(pack)));
            let ability = wants(Area::Ability).then(|| scope.spawn(|| AbilityTables::load(pack)));
            let drop = wants(Area::Drop).then(|| scope.spawn(|| DropTables::load(pack)));
            let quest = wants(Area::Quest).then(|| scope.spawn(|| QuestTables::load(pack)));
            let names = wants(Area::Names).then(|| scope.spawn(|| NameIndex::load(pack)));
            let craft = wants(Area::Craft).then(|| scope.spawn(|| CraftTables::load(pack)));
            let watcher = wants(Area::Watcher).then(|| scope.spawn(|| WatcherTables::load(pack)));
            let achievement =
                wants(Area::Achievement).then(|| scope.spawn(|| AchievementTables::load(pack)));
            let activity =
                wants(Area::Activity).then(|| scope.spawn(|| ActivityTables::load(pack)));
            let home = wants(Area::Home).then(|| scope.spawn(|| HomeTables::load(pack)));
            let gcg = wants(Area::Gcg).then(|| scope.spawn(|| GcgTables::load(pack)));
            let widget = wants(Area::Widget).then(|| scope.spawn(|| WidgetTables::load(pack)));
            let exploration =
                wants(Area::Exploration).then(|| scope.spawn(|| ExplorationTables::load(pack)));
            let role_combat =
                wants(Area::RoleCombat).then(|| scope.spawn(|| RoleCombatTables::load(pack)));
            let world_spawns =
                wants(Area::WorldSpawns).then(|| scope.spawn(|| WorldSpawnTables::load(pack)));

            (
                join(path_hashes),
                join(avatar),
                join(weapon),
                join(item),
                join(scene),
                join(gadget),
                join(monster),
                join(npc),
                join(dungeon),
                join(tower),
                join(shop),
                join(gacha),
                join(ability),
                join(drop),
                join(quest),
                join(names),
                join(craft),
                join(watcher),
                join(achievement),
                join(activity),
                join(home),
                join(gcg),
                join(widget),
                join(exploration),
                join(role_combat),
                join(world_spawns),
            )
        });

        let mut errors = Vec::new();
        let resources = Self {
            client_version,
            codec,
            avatar: collect(avatar, &mut errors),
            weapon: collect(weapon, &mut errors),
            item: collect(item, &mut errors),
            scene: collect(scene, &mut errors),
            gadget: collect(gadget, &mut errors),
            monster: collect(monster, &mut errors),
            npc: collect(npc, &mut errors),
            dungeon: collect(dungeon, &mut errors),
            tower: collect(tower, &mut errors),
            shop: collect(shop, &mut errors),
            gacha: collect(gacha, &mut errors),
            ability: collect(ability, &mut errors),
            drop: collect(drop, &mut errors),
            quest: collect(quest, &mut errors),
            names: collect(names, &mut errors),
            craft: collect(craft, &mut errors),
            watcher: collect(watcher, &mut errors),
            achievement: collect(achievement, &mut errors),
            activity: collect(activity, &mut errors),
            home: collect(home, &mut errors),
            gcg: collect(gcg, &mut errors),
            widget: collect(widget, &mut errors),
            exploration: collect(exploration, &mut errors),
            role_combat: collect(role_combat, &mut errors),
            world_spawns: collect(world_spawns, &mut errors),
            path_hashes: collect(path_hashes, &mut errors).unwrap_or_default(),
        };

        if errors.is_empty() {
            Ok(resources)
        } else {
            Err(LoadError(errors))
        }
    }

    /// Fails on a fish drop naming a missing item, and warns about other loose references.
    fn check_references(&self, areas: &[Area]) -> Result<(), LoadError> {
        let wants = |area| areas.contains(&area);

        let fish_drop_areas = [Area::Gadget, Area::Drop, Area::Item, Area::Weapon];
        if fish_drop_areas.into_iter().all(wants) {
            check_fish_drop_items(self).map_err(|error| LoadError(vec![error]))?;
        }

        let dangling: usize = self.dangling_references().values().sum();
        if dangling > 0 {
            warn!("resources: {dangling} references to rows that do not exist");
        }

        let cycles = match (&self.drop, &self.item) {
            (Some(drop), Some(item)) => drop::cycles(&drop.drops, &item.materials).len(),
            _ => 0,
        };
        if cycles > 0 {
            warn!(
                "resources: {cycles} drop or chest material ids close a cycle, which official refuses to load"
            );
        }

        Ok(())
    }

    fn log_loaded(&self, started: Instant) {
        let counts = self.row_counts();
        info!(
            "resources {} loaded in {:?}: {} tables, {} rows",
            self.client_version,
            started.elapsed(),
            counts.len(),
            counts.iter().sum::<usize>()
        );
    }

    /// Empty areas, for tests that set exactly the tables they need.
    pub fn for_tests(client_version: &str) -> Self {
        Self {
            client_version: client_version.to_owned(),
            codec: ClientCodec::of(client_version).expect("a test pack names a known client"),
            path_hashes: PathHashIndex::default(),
            avatar: None,
            weapon: None,
            item: None,
            scene: None,
            gadget: None,
            monster: None,
            npc: None,
            dungeon: None,
            tower: None,
            shop: None,
            gacha: None,
            ability: None,
            drop: None,
            quest: None,
            names: None,
            craft: None,
            watcher: None,
            achievement: None,
            activity: None,
            home: None,
            gcg: None,
            widget: None,
            exploration: None,
            role_combat: None,
            world_spawns: None,
        }
    }

    pub fn set_path_hashes(&mut self, index: PathHashIndex) {
        self.path_hashes = index;
    }

    pub fn set_avatar(&mut self, tables: AvatarTables) {
        self.avatar = Some(tables);
    }

    pub fn set_weapon(&mut self, tables: WeaponTables) {
        self.weapon = Some(tables);
    }

    pub fn set_item(&mut self, tables: ItemTables) {
        self.item = Some(tables);
    }

    pub fn set_scene(&mut self, tables: SceneTables) {
        self.scene = Some(tables);
    }

    pub fn set_gadget(&mut self, tables: GadgetTables) {
        self.gadget = Some(tables);
    }

    pub fn set_monster(&mut self, tables: MonsterTables) {
        self.monster = Some(tables);
    }

    pub fn set_npc(&mut self, tables: NpcTables) {
        self.npc = Some(tables);
    }

    pub fn set_dungeon(&mut self, tables: DungeonTables) {
        self.dungeon = Some(tables);
    }

    pub fn set_tower(&mut self, tables: TowerTables) {
        self.tower = Some(tables);
    }

    pub fn set_shop(&mut self, tables: ShopTables) {
        self.shop = Some(tables);
    }

    pub fn set_gacha(&mut self, tables: GachaTables) {
        self.gacha = Some(tables);
    }

    pub fn set_ability(&mut self, tables: AbilityTables) {
        self.ability = Some(tables);
    }

    pub fn set_drops(&mut self, tables: DropTables) {
        self.drop = Some(tables);
    }

    pub fn set_quest(&mut self, tables: QuestTables) {
        self.quest = Some(tables);
    }

    pub fn set_craft(&mut self, tables: CraftTables) {
        self.craft = Some(tables);
    }

    pub fn set_watcher(&mut self, tables: WatcherTables) {
        self.watcher = Some(tables);
    }

    pub fn set_achievement(&mut self, tables: AchievementTables) {
        self.achievement = Some(tables);
    }

    pub fn set_activity(&mut self, tables: ActivityTables) {
        self.activity = Some(tables);
    }

    pub fn set_home(&mut self, tables: HomeTables) {
        self.home = Some(tables);
    }

    pub fn set_gcg(&mut self, tables: GcgTables) {
        self.gcg = Some(tables);
    }

    pub fn set_widget(&mut self, tables: WidgetTables) {
        self.widget = Some(tables);
    }

    pub fn set_exploration(&mut self, tables: ExplorationTables) {
        self.exploration = Some(tables);
    }

    pub fn set_role_combat(&mut self, tables: RoleCombatTables) {
        self.role_combat = Some(tables);
    }

    pub fn set_world_spawns(&mut self, tables: WorldSpawnTables) {
        self.world_spawns = Some(tables);
    }

    pub fn set_names(&mut self, names: NameIndex) {
        self.names = Some(names);
    }

    pub fn client_version(&self) -> &str {
        &self.client_version
    }

    /// Checked at load, so a pack with no known codec doesn't start.
    pub fn codec(&self) -> ClientCodec {
        self.codec
    }

    /// Empty unless a requested area reads `Index/PathHash.json`, or `set_path_hashes` filled it.
    pub fn path_hashes(&self) -> &PathHashIndex {
        &self.path_hashes
    }

    pub fn avatar(&self) -> &AvatarTables {
        self.avatar
            .as_ref()
            .expect("avatar tables requested at startup")
    }

    pub fn weapon(&self) -> &WeaponTables {
        self.weapon
            .as_ref()
            .expect("weapon tables requested at startup")
    }

    pub fn item(&self) -> &ItemTables {
        self.item
            .as_ref()
            .expect("item tables requested at startup")
    }

    pub fn scene(&self) -> &SceneTables {
        self.scene
            .as_ref()
            .expect("scene tables requested at startup")
    }

    pub fn gadget(&self) -> &GadgetTables {
        self.gadget
            .as_ref()
            .expect("gadget tables requested at startup")
    }

    /// `None` only in a test pack built without them, as startup always requests them.
    pub fn try_gadget(&self) -> Option<&GadgetTables> {
        self.gadget.as_ref()
    }

    pub fn monster(&self) -> &MonsterTables {
        self.monster
            .as_ref()
            .expect("monster tables requested at startup")
    }

    pub fn npc(&self) -> &NpcTables {
        self.npc.as_ref().expect("npc tables requested at startup")
    }

    pub fn craft(&self) -> &CraftTables {
        self.craft
            .as_ref()
            .expect("craft tables requested at startup")
    }

    pub fn dungeon(&self) -> &DungeonTables {
        self.dungeon
            .as_ref()
            .expect("dungeon tables requested at startup")
    }

    /// `None` when the load left out `Area::Dungeon`, as a test pack or a check tool may.
    pub fn try_dungeon(&self) -> Option<&DungeonTables> {
        self.dungeon.as_ref()
    }

    pub fn tower(&self) -> &TowerTables {
        self.tower
            .as_ref()
            .expect("tower tables requested at startup")
    }

    pub fn shop(&self) -> &ShopTables {
        self.shop
            .as_ref()
            .expect("shop tables requested at startup")
    }

    pub fn gacha(&self) -> &GachaTables {
        self.gacha
            .as_ref()
            .expect("gacha tables requested at startup")
    }

    pub fn ability(&self) -> &AbilityTables {
        self.ability
            .as_ref()
            .expect("ability tables requested at startup")
    }

    /// `None` only in a test pack built without them, as startup always requests them.
    pub fn try_ability(&self) -> Option<&AbilityTables> {
        self.ability.as_ref()
    }

    /// Not `drop`: through an `Arc` that name resolves to `Drop::drop`.
    pub fn drops(&self) -> &DropTables {
        self.drop
            .as_ref()
            .expect("drop tables requested at startup")
    }

    pub fn quest(&self) -> &QuestTables {
        self.quest
            .as_ref()
            .expect("quest tables requested at startup")
    }

    pub fn watcher(&self) -> &WatcherTables {
        self.watcher
            .as_ref()
            .expect("watcher tables requested at startup")
    }

    pub fn achievement(&self) -> &AchievementTables {
        self.achievement
            .as_ref()
            .expect("achievement tables requested at startup")
    }

    pub fn activity(&self) -> &ActivityTables {
        self.activity
            .as_ref()
            .expect("activity tables requested at startup")
    }

    /// `None` only in a test pack built without them, as startup always requests them.
    pub fn try_activity(&self) -> Option<&ActivityTables> {
        self.activity.as_ref()
    }

    pub fn home(&self) -> &HomeTables {
        self.home
            .as_ref()
            .expect("home tables requested at startup")
    }

    pub fn gcg(&self) -> &GcgTables {
        self.gcg.as_ref().expect("gcg tables requested at startup")
    }

    /// `None` in a test pack or a server that loads no card game tables.
    pub fn try_gcg(&self) -> Option<&GcgTables> {
        self.gcg.as_ref()
    }

    pub fn widget(&self) -> &WidgetTables {
        self.widget
            .as_ref()
            .expect("widget tables requested at startup")
    }

    pub fn exploration(&self) -> &ExplorationTables {
        self.exploration
            .as_ref()
            .expect("exploration tables requested at startup")
    }

    pub fn role_combat(&self) -> &RoleCombatTables {
        self.role_combat
            .as_ref()
            .expect("role combat tables requested at startup")
    }

    /// `None` only in a test pack built without them, as startup always requests them.
    pub fn try_exploration(&self) -> Option<&ExplorationTables> {
        self.exploration.as_ref()
    }

    pub fn world_spawns(&self) -> &WorldSpawnTables {
        self.world_spawns
            .as_ref()
            .expect("world spawn tables requested at startup")
    }

    pub fn names(&self) -> &NameIndex {
        self.names
            .as_ref()
            .expect("names tables requested at startup")
    }

    /// References to rows that do not exist, by `<Table>.<field>`.
    ///
    /// The client's own data has them.
    pub fn dangling_references(&self) -> BTreeMap<&'static str, usize> {
        let mut dangling = BTreeMap::new();
        let Some(avatar) = &self.avatar else {
            return dangling;
        };

        let mut total = 0;
        let mut report = |field: &'static str, what: String| {
            *dangling.entry(field).or_default() += 1;
            total += 1;
            if total == 1 || u32::try_from(total).is_ok_and(u32::is_power_of_two) {
                warn!("{what} ({total} dangling so far)");
            }
        };

        for row in avatar.avatars.iter() {
            let depot = row.skill_depot_id;
            if depot.0 != 0 && !avatar.skill_depots.contains(depot) {
                report(
                    "AvatarExcelConfigData.skillDepotId",
                    format!("avatar {}: skill depot {depot} does not exist", row.id),
                );
            }

            let weapon = row.initial_weapon;
            if let Some(weapons) = &self.weapon
                && weapon.0 != 0
                && !weapons.weapons.contains(weapon)
            {
                report(
                    "AvatarExcelConfigData.initialWeapon",
                    format!("avatar {}: initial weapon {weapon} does not exist", row.id),
                );
            }
        }

        dangling
    }

    fn row_counts(&self) -> Vec<usize> {
        let mut counts = Vec::new();
        if let Some(avatar) = &self.avatar {
            counts.extend(avatar.row_counts());
        }

        if let Some(weapon) = &self.weapon {
            counts.extend(weapon.row_counts());
        }

        if let Some(item) = &self.item {
            counts.extend(item.row_counts());
        }

        if let Some(scene) = &self.scene {
            counts.extend(scene.row_counts());
        }

        if let Some(gadget) = &self.gadget {
            counts.extend(gadget.row_counts());
        }

        if let Some(monster) = &self.monster {
            counts.extend(monster.row_counts());
        }

        if let Some(npc) = &self.npc {
            counts.extend(npc.row_counts());
        }

        if let Some(dungeon) = &self.dungeon {
            counts.extend(dungeon.row_counts());
        }

        if let Some(tower) = &self.tower {
            counts.extend(tower.row_counts());
        }

        if let Some(shop) = &self.shop {
            counts.extend(shop.row_counts());
        }

        if let Some(gacha) = &self.gacha {
            counts.extend(gacha.row_counts());
        }

        if let Some(ability) = &self.ability {
            counts.extend(ability.row_counts());
        }

        if let Some(drop) = &self.drop {
            counts.extend(drop.row_counts());
        }

        if let Some(quest) = &self.quest {
            counts.extend(quest.row_counts());
        }

        if let Some(names) = &self.names {
            counts.push(names.len());
        }

        if let Some(craft) = &self.craft {
            counts.extend(craft.row_counts());
        }

        if let Some(watcher) = &self.watcher {
            counts.extend(watcher.row_counts());
        }

        if let Some(achievement) = &self.achievement {
            counts.extend(achievement.row_counts());
        }

        if let Some(activity) = &self.activity {
            counts.extend(activity.row_counts());
        }

        if let Some(home) = &self.home {
            counts.extend(home.row_counts());
        }

        if let Some(gcg) = &self.gcg {
            counts.extend(gcg.row_counts());
        }

        if let Some(widget) = &self.widget {
            counts.extend(widget.row_counts());
        }

        if let Some(exploration) = &self.exploration {
            counts.extend(exploration.row_counts());
        }

        if let Some(role_combat) = &self.role_combat {
            counts.extend(role_combat.row_counts());
        }

        if let Some(world_spawns) = &self.world_spawns {
            counts.extend(world_spawns.row_counts());
        }

        counts
    }
}

fn join<T>(handle: Option<ScopedJoinHandle<'_, T>>) -> Option<T> {
    handle.map(|handle| {
        handle
            .join()
            .unwrap_or_else(|payload| panic::resume_unwind(payload))
    })
}

fn collect<T>(result: AreaResult<T>, errors: &mut Vec<PackError>) -> Option<T> {
    match result? {
        Ok(tables) => Some(tables),
        Err(area_errors) => {
            errors.extend(area_errors);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use std::panic::AssertUnwindSafe;

    use open_shen_types::{AvatarId, ItemId, SkillDepotId};

    use super::*;
    use crate::excel::avatar::{AvatarRow, AvatarSkillDepotRow};
    use crate::excel::item::weapon::WeaponRow;
    use crate::table::Table;

    fn avatar(id: u32, skill_depot: u32, weapon: u32) -> AvatarRow {
        AvatarRow {
            id: AvatarId(id),
            skill_depot_id: SkillDepotId(skill_depot),
            initial_weapon: ItemId(weapon),
            ..AvatarRow::default()
        }
    }

    #[test]
    fn resources_for_tests_builds_only_the_areas_set() {
        let mut resources = ResourcePack::for_tests("7.2.0");
        resources.set_avatar(AvatarTables {
            avatars: Table::from_rows("test", vec![avatar(10000901, 0, 0)]).unwrap(),
            ..AvatarTables::default()
        });

        assert_eq!(resources.client_version(), "7.2.0");
        assert!(resources.avatar().avatars.contains(AvatarId(10000901)));

        let missing = panic::catch_unwind(AssertUnwindSafe(|| resources.weapon().weapons.len()));
        let message = *missing.unwrap_err().downcast::<String>().unwrap();
        assert_eq!(message, "weapon tables requested at startup");
    }

    #[test]
    fn a_dangling_reference_is_counted() {
        let mut resources = ResourcePack::for_tests("7.2.0");
        let avatars = vec![
            avatar(10000901, 901, 11101),
            avatar(10000902, 902, 11199),
            avatar(10000903, 999, 0),
        ];
        resources.set_avatar(AvatarTables {
            avatars: Table::from_rows("test", avatars).unwrap(),
            skill_depots: Table::from_rows(
                "test",
                [901, 902]
                    .map(|id| AvatarSkillDepotRow {
                        id: SkillDepotId(id),
                        ..AvatarSkillDepotRow::default()
                    })
                    .into(),
            )
            .unwrap(),
            ..AvatarTables::default()
        });

        assert_eq!(
            resources.dangling_references(),
            BTreeMap::from([("AvatarExcelConfigData.skillDepotId", 1)])
        );

        let weapon = WeaponRow { id: ItemId(11101), ..WeaponRow::default() };
        resources.set_weapon(WeaponTables {
            weapons: Table::from_rows("test", vec![weapon]).unwrap(),
            ..WeaponTables::default()
        });

        assert_eq!(
            resources.dangling_references(),
            BTreeMap::from([
                ("AvatarExcelConfigData.initialWeapon", 1),
                ("AvatarExcelConfigData.skillDepotId", 1),
            ])
        );
    }
}
