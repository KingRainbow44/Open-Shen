//! Groups against the real scene, group, gadget and script plugins with a hand-written pack.

use std::sync::Arc;

use open_shen_ecs::persist::WorldRole;
use open_shen_ecs::prelude::*;
use open_shen_game::console::combat::{KillScope, kill_monsters};
use open_shen_game::save::envelope::{open_block, seal_block};
use open_shen_lua::{SandboxSpec, ScriptCache, Vm, VmLimits};
use open_shen_resources::{
    AbilityTables, DropTables, GadgetRow, GadgetTables, ItemTables, MonsterRow, MonsterTables,
    PropGrowCurve, ResourcePack, SceneRow, SceneTables, Table,
};
use open_shen_types::{
    ConfigId, FightProp, GadgetId, GroupId, MonsterId, SceneId, SceneType, Uid, UnixMillis, Vec2,
    Vec3,
};
use open_shen_world_combat::{FightProps, HpReason, Life, refresh, set_hp_ratio};
use open_shen_world_gadget::{GadgetState, Summoned, gadget_state, kill_monster};
use open_shen_world_group::group::{GroupOrigin, MemberKind};
use open_shen_world_group::load::{GroupLoadConfig, UnloadReason, load_group, unload_group};
use open_shen_world_group::persist::{collect_dirty_blocks, insert_loaded_blocks};
use open_shen_world_group::scripts::{MemberLevels, RowLevel, SceneScripts, load_scene_scripts};
use open_shen_world_group::{ScriptInputs, member};
use open_shen_world_scene::aoi::{VisionLevel, VisionSpec, VisionTable};
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::{
    SceneLayout, SceneLayouts, despawn_scene, get_or_spawn_scene_of_kind,
};

const OWNER: Uid = Uid(1);
const BIG_WORLD: SceneId = SceneId(3);
const START: UnixMillis = UnixMillis(1_700_000_000_000);
const CAMP: u32 = 7;
const CHEST: GadgetId = GadgetId(70210101);
const HILI: MonsterId = MonsterId(21010101);
const CHEST_CONFIG: ConfigId = ConfigId(3);

const SCENE_3: &str = "
scene_config = {
    begin_pos = { x = 0.0, z = 0.0 },
    size = { x = 2000.0, z = 2000.0 },
    vision_anchor = { x = 0.0, z = 0.0 }
}
blocks = { 1 }
block_rects = { { min = { x = 0.0, z = 0.0 }, max = { x = 2000.0, z = 2000.0 } } }
";

const BLOCK_1: &str = "groups = { { id = 7, pos = { x = 150, y = 0, z = 150 } } }";

/// A camp in the shape of the 7.2 scripts: the last hilichurl's death unlocks the chest.
const CAMP_SCRIPT: &str = r#"
monsters = {
    { config_id = 1, monster_id = 21010101, pos = { x = 150, y = 0, z = 150 }, level = 1 },
    { config_id = 2, monster_id = 21010101, pos = { x = 152, y = 0, z = 150 }, level = 1 },
}
gadgets = {
    { config_id = 3, gadget_id = 70210101, pos = { x = 151, y = 0, z = 152 }, level = 1,
      state = GadgetState.ChestLocked },
}
triggers = {
    { config_id = 4, name = "ANY_MONSTER_DIE_4", event = EventType.EVENT_ANY_MONSTER_DIE,
      source = "", condition = "condition_EVENT_ANY_MONSTER_DIE_4",
      action = "action_EVENT_ANY_MONSTER_DIE_4" },
}
init_config = { suite = 1 }
suites = {
    { monsters = { 1, 2 }, gadgets = { 3 }, triggers = { "ANY_MONSTER_DIE_4" }, rand_weight = 100 },
}
function condition_EVENT_ANY_MONSTER_DIE_4(context, evt)
    return ScriptLib.GetGroupMonsterCount(context) == 0
end
function action_EVENT_ANY_MONSTER_DIE_4(context, evt)
    ScriptLib.SetGadgetStateByConfigId(context, 3, GadgetState.Default)
    return 0
end
"#;

fn vision_table() -> VisionTable {
    let spec = |grid_width_m, range_m| VisionSpec {
        grid_width_m,
        range_m,
    };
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

fn pack() -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_ability(AbilityTables::default());
    let scene = SceneRow {
        id: BIG_WORLD,
        scene_type: SceneType::World,
        ..SceneRow::default()
    };
    pack.set_scene(SceneTables {
        scenes: Table::from_rows("SceneExcelConfigData.json", vec![scene]).unwrap(),
        ..SceneTables::default()
    });
    pack.set_item(ItemTables::default());
    pack.set_drops(DropTables::default());

    let chest = GadgetRow {
        id: CHEST,
        gadget_type: "Chest".to_owned(),
        ..GadgetRow::default()
    };
    pack.set_gadget(GadgetTables {
        gadgets: Table::from_rows("GadgetExcelConfigData.json", vec![chest]).unwrap(),
        ..GadgetTables::default()
    });

    let hili = MonsterRow {
        id: HILI,
        monster_type: "MONSTER_ORDINARY".to_owned(),
        prop_grow_curves: vec![PropGrowCurve {
            prop_type: FightProp::BaseHp,
            grow_curve: "GROW_CURVE_HP".to_owned(),
        }],
        ..MonsterRow::default()
    };
    pack.set_monster(MonsterTables {
        monsters: Table::from_rows("MonsterExcelConfigData.json", vec![hili]).unwrap(),
        ..MonsterTables::default()
    });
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
    levels
        .gadgets
        .insert(CHEST, RowLevel::Level(VisionLevel::Normal));
    levels
        .monsters
        .insert(HILI, RowLevel::Level(VisionLevel::Normal));
    let config = GroupLoadConfig::default();

    load_scene_scripts(
        &mut startup,
        &[BIG_WORLD],
        &levels,
        &vision_table(),
        &config,
    )
}

/// One owner's world: a fresh one stands for the world task after a logout.
struct OwnerWorld {
    world: World,
    registry: Arc<Registry>,
    react: Schedule,
    scene: Entity,
    kind: SceneKind,
}

impl OwnerWorld {
    /// A `Room` kind spawns scene 3 as a room, as world-group's own harness does with 1001.
    fn new(kind: SceneKind) -> Self {
        let cache = script_cache();
        let scripts = scene_scripts(&cache);
        let inputs = ScriptInputs {
            cache,
            limits: VmLimits::default(),
        };

        let mut registrar = Registrar::new();
        registrar.add(open_shen_script_world_gadget::PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Big,
            seed: 7,
            data: Arc::new(pack()),
            now: START,
        };
        let layout = SceneLayout {
            begin: Vec2::new(0.0, 0.0),
            size: Vec2::new(2000.0, 2000.0),
            born_pos: Vec3::ZERO,
            born_rot: Vec3::ZERO,
            die_y: -500.0,
        };
        let parts = registry.new_world(&init, &|world| {
            world.insert_resource(vision_table());
            world.insert_resource(inputs.clone());
            world.insert_resource(scripts.clone());
            world.insert_resource(GroupLoadConfig::default());
            world.insert_resource(SceneLayouts(Arc::new([(BIG_WORLD, layout)].into())));
        });

        let mut world = parts.world;
        registry
            .restore_player(
                &mut world,
                OWNER,
                &SaveEnvelope::default(),
                WorldRole::Owner,
            )
            .unwrap();
        let scene = get_or_spawn_scene_of_kind(&mut world, BIG_WORLD, kind).unwrap();

        Self {
            world,
            registry,
            react: parts.react,
            scene,
            kind,
        }
    }

    fn respawn_scene(&mut self) {
        despawn_scene(&mut self.world, self.scene);
        self.settle();
        self.scene = get_or_spawn_scene_of_kind(&mut self.world, BIG_WORLD, self.kind).unwrap();
    }

    fn load_camp(&mut self) -> Entity {
        let group = load_group(
            &mut self.world,
            self.scene,
            GroupId(CAMP),
            GroupOrigin::Block,
        );
        let group = group.unwrap();
        self.settle();
        group
    }

    fn kill(&mut self, group: Entity, config: u32) {
        let monster = member(&self.world, group, MemberKind::Monster, ConfigId(config)).unwrap();
        kill_monster(&mut self.world, monster, Some(OWNER));
        self.settle();
    }

    /// The test pack has no level curves, so its monsters spawn without HP or `Life`.
    fn give_hp(&mut self, group: Entity) {
        for config in [1, 2] {
            let monster =
                member(&self.world, group, MemberKind::Monster, ConfigId(config)).unwrap();
            let mut entity = self.world.entity_mut(monster);
            let mut sources = entity.entry::<PropSources>().or_default().into_mut();
            PropSources::set(
                &mut sources,
                PropSource::Base,
                PropMap(vec![(FightProp::BaseHp, 100.0)]),
            );
            let mut props = FightProps::default();
            refresh(&mut props, &sources);
            entity.insert((props, Life::ALIVE));
            set_hp_ratio(&mut self.world, monster, 1.0);
        }
    }

    fn chest_state(&self, group: Entity) -> Option<u32> {
        let chest = member(&self.world, group, MemberKind::Gadget, CHEST_CONFIG)?;
        gadget_state(&self.world, chest)
    }

    fn monster_count(&self, group: Entity) -> usize {
        [1, 2]
            .into_iter()
            .filter(|config| {
                member(&self.world, group, MemberKind::Monster, ConfigId(*config)).is_some()
            })
            .count()
    }

    fn settle(&mut self) {
        settle(
            &mut self.world,
            self.registry.routes(),
            &mut self.react,
            SettleLimits::default(),
        );
    }
}

#[test]
fn a_chest_group_unlocks_after_its_monsters_die() {
    let mut owner = OwnerWorld::new(SceneKind::BigWorld);
    let camp = owner.load_camp();
    assert_eq!(owner.chest_state(camp), Some(GadgetState::CHEST_LOCKED));

    owner.kill(camp, 1);
    assert_eq!(owner.chest_state(camp), Some(GadgetState::CHEST_LOCKED));

    owner.kill(camp, 2);
    assert_eq!(owner.chest_state(camp), Some(GadgetState::DEFAULT));
}

#[test]
fn killall_unlocks_the_camp_chest_through_the_death_pipeline() {
    let mut owner = OwnerWorld::new(SceneKind::BigWorld);
    let camp = owner.load_camp();
    owner.give_hp(camp);

    let other_group = kill_monsters(
        &mut owner.world,
        owner.scene,
        KillScope::Group(GroupId(CAMP + 1)),
        None,
        HpReason::SubGm,
    );
    let killed = kill_monsters(
        &mut owner.world,
        owner.scene,
        KillScope::Scene,
        None,
        HpReason::SubGm,
    );
    owner.settle();

    assert_eq!((other_group, killed), (0, 2));
    assert_eq!(owner.monster_count(camp), 0);
    assert_eq!(owner.chest_state(camp), Some(GadgetState::DEFAULT));
}

#[test]
fn killall_runs_the_pipeline_for_monsters_spawned_without_hp() {
    let mut owner = OwnerWorld::new(SceneKind::BigWorld);
    let camp = owner.load_camp();

    let killed = kill_monsters(
        &mut owner.world,
        owner.scene,
        KillScope::Scene,
        None,
        HpReason::SubGm,
    );
    owner.settle();

    assert_eq!(killed, 2);
    assert_eq!(owner.monster_count(camp), 0);
    assert_eq!(owner.chest_state(camp), Some(GadgetState::DEFAULT));
}

#[test]
fn killall_skips_a_summon_that_left_with_its_summoner() {
    let mut owner = OwnerWorld::new(SceneKind::BigWorld);
    let camp = owner.load_camp();
    let mut monsters = [1, 2].map(|config| {
        let monster = member(&owner.world, camp, MemberKind::Monster, ConfigId(config)).unwrap();
        (owner.world.get::<InScene>(monster).unwrap().id, monster)
    });
    monsters.sort_unstable();
    let [(master, summoner), (_, summon)] = monsters;
    owner.world.entity_mut(summon).insert(Summoned {
        summoner,
        alive_by_owner: true,
        tag: 0,
        master,
        born_slot_index: 0,
    });

    let killed = kill_monsters(
        &mut owner.world,
        owner.scene,
        KillScope::Scene,
        None,
        HpReason::SubGm,
    );
    owner.settle();

    assert_eq!(killed, 1);
    assert!(owner.world.get_entity(summon).is_err());
}

#[test]
fn a_group_reloaded_after_logout_keeps_its_state() {
    let mut before = OwnerWorld::new(SceneKind::BigWorld);
    let camp = before.load_camp();
    before.kill(camp, 1);
    before.kill(camp, 2);

    let dirty = collect_dirty_blocks(&mut before.world).unwrap();
    let saved: Vec<_> = dirty
        .into_iter()
        .map(|block| {
            let blob = seal_block(&block.groups).unwrap();
            (block.block, open_block(OWNER, &blob).unwrap())
        })
        .collect();
    assert_eq!(saved.len(), 1);
    drop(before);

    let mut after = OwnerWorld::new(SceneKind::BigWorld);
    insert_loaded_blocks(&mut after.world, saved);
    let camp = after.load_camp();
    assert_eq!(after.chest_state(camp), Some(GadgetState::DEFAULT));
    assert_eq!(after.monster_count(camp), 0);
}

#[test]
fn a_room_group_keeps_its_chest_state_after_the_room_despawns() {
    let mut owner = OwnerWorld::new(SceneKind::Room);
    let camp = owner.load_camp();
    owner.kill(camp, 1);
    owner.kill(camp, 2);

    owner.respawn_scene();
    let camp = owner.load_camp();
    assert_eq!(owner.chest_state(camp), Some(GadgetState::DEFAULT));
    assert_eq!(owner.monster_count(camp), 0);
}

#[test]
fn a_room_group_unloading_when_the_room_despawns_keeps_its_chest_state() {
    let mut owner = OwnerWorld::new(SceneKind::Room);
    let camp = owner.load_camp();
    owner.kill(camp, 1);
    owner.kill(camp, 2);
    unload_group(&mut owner.world, camp, UnloadReason::OutOfRange);

    owner.respawn_scene();
    let camp = owner.load_camp();
    assert_eq!(owner.chest_state(camp), Some(GadgetState::DEFAULT));
}
