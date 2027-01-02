use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use open_shen_resources::formula::accept_cycle;
use open_shen_resources::{
    AbilityState, AbilityTables, ActionKind, ActionParams, ActionTarget, AnimalCodexCountType,
    AnimalEntity, Area, AvatarIdentityType, BaseProps, BlossomRefreshType, BlossomRewardType,
    BuffStackType, ChestDropFixRow, CombatProperty, CombineUnlockMethod, ConfigPredicate,
    CookFoodType, CountRange, DailyAttendanceConfig, DailyTaskActionType, DailyTaskConditionType,
    DestroyRule, DropEntry, DropRow, DungeonEntryRow, DynamicFloat, ExhibitionSeriesType,
    ExpeditionOpenCondType, ExpireRule, ForgeUnlockMethod, GivingMethod, GroupVarOp,
    HideAndSeekCamp, HideAndSeekSlot, HuntingDifficulty, HuntingPointType, ItemLimitKey,
    ItemLimitRefresh, ItemUseOp, ItemUseTarget, Lang, LimitHpDebtsParams, LocalId, LocalTime,
    LogicType, MaterialType, MistTrialStatType, MixinKind, MixinParams, MonsterCategory, NameKind,
    NameMatch, OfferingActionType, Op, OpenStateCondType, OverlaySource, PackDir, PackError,
    PathHash, PlayMode, PredicateKind, PredicateParams, Presence, ProudSkillRow, QualityType,
    QuestCondType, QuestContentType, QuestExecType, QuestTables, REACTION_DAMAGE_SUFFIX,
    RandomQuestFilterType, RecipeType, RefreshType, ResourcePack, ResourcesConfig,
    RoleCombatLevelRow, RoleCombatTables, RoutineType, SceneMpType, ScenePointKind, SceneRouteType,
    ServerBuffType, Site, SpecialFurnitureType, StateListMode, StrengthenPointType,
    SubfieldEntityType, TalentMixin, TalentType, Token, TypeName, VintageEventKind,
    VintageMarketEffectType, VintageTraderDemand, WatcherPredicateType, WatcherTriggerType,
    WorldAreaAction, WorldAreaType, ZONE_AMBUSH_MONSTER, ZONE_ANIMAL, key_hash, monster_base_props,
    read_rows,
};
use open_shen_types::{
    AbilityHash, AvatarId, ChapterId, ConfigId, DropId, DungeonId, ElementType, EquipType,
    FightProp, GadgetId, GroupId, ItemCount, ItemId, ItemLimitType, ItemType, MainQuestId,
    MonsterId, NpcId, PointId, QuestId, RewardId, SceneId, SceneType, SkillDepotId, SkillId,
    TalkId, UnixMillis, Vec3, WeaponType,
};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/pack-minimal");
/// The real pack's known accept cycles, one line of sub quest ids each.
///
/// `#` lines are notes.
const ACCEPT_CYCLES: &str = include_str!("fixtures/accept-cycles.txt");

/// A drop row's random type that keeps each entry on its own weight.
const EACH_ENTRY_ROLLS: u32 = 1;

/// A copy of the fixture pack with some files replaced (`Some`) or removed (`None`).
struct TempPack {
    root: PathBuf,
}

impl TempPack {
    fn new(name: &str, changes: &[(&str, Option<&str>)]) -> Self {
        let root = std::env::temp_dir().join(format!(
            "open-shen-resources-load-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        copy_dir(Path::new(FIXTURE), &root);
        for (relative, contents) in changes {
            let path = root.join(relative);
            match contents {
                Some(contents) => {
                    fs::create_dir_all(path.parent().unwrap()).unwrap();
                    fs::write(path, contents).unwrap();
                }
                None => fs::remove_file(path).unwrap(),
            }
        }

        Self { root }
    }

    fn load(&self) -> Result<ResourcePack, Vec<PackError>> {
        self.load_areas(&Area::ALL)
    }

    fn load_areas(&self, areas: &[Area]) -> Result<ResourcePack, Vec<PackError>> {
        let config = ResourcesConfig { path: self.root.clone() };
        ResourcePack::load(&config, areas).map_err(|error| error.0)
    }
}

impl Drop for TempPack {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// The fixture pack zipped under `prefix` (`""` or one folder), removed on drop.
struct TempZip(PathBuf);

impl TempZip {
    fn new(name: &str, prefix: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "open-shen-resources-load-{}-{name}.zip",
            std::process::id()
        ));
        let mut writer = ZipWriter::new(File::create(&path).unwrap());
        zip_dir(&mut writer, Path::new(FIXTURE), prefix);
        writer.finish().unwrap();

        Self(path)
    }
}

impl Drop for TempZip {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn zip_dir(writer: &mut ZipWriter<File>, from: &Path, prefix: &str) {
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let name = format!("{prefix}{}", entry.file_name().to_str().unwrap());
        if entry.file_type().unwrap().is_dir() {
            zip_dir(writer, &entry.path(), &format!("{name}/"));
        } else {
            writer
                .start_file(name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(&fs::read(entry.path()).unwrap()).unwrap();
        }
    }
}

fn error_path(error: &PackError) -> &str {
    match error {
        PackError::Io { path, .. }
        | PackError::Json { path, .. }
        | PackError::DuplicateKey { path, .. }
        | PackError::Invalid { path, .. }
        | PackError::Manifest { path, .. } => path,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_missing_pack_directory_names_the_configured_path() {
    let path = PathBuf::from("packs/does-not-exist/7.2");

    let Err(error) = PackDir::open(&ResourcesConfig { path: path.clone() }) else {
        panic!("opened a pack that does not exist");
    };

    assert!(
        matches!(&error, PackError::Missing(missing) if *missing == path),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "resource pack not found at packs/does-not-exist/7.2 (resources.path)"
    );
}

#[test]
fn a_pack_path_naming_a_file_is_not_reported_missing() {
    let path = PathBuf::from("tests/fixtures/pack-minimal/pack.toml");

    let Err(error) = PackDir::open(&ResourcesConfig { path }) else {
        panic!("opened a file as a pack");
    };

    let PackError::Io { path, source } = &error else {
        panic!("{error:?}");
    };

    assert_eq!(path, "tests/fixtures/pack-minimal/pack.toml");
    assert_eq!(source.kind(), ErrorKind::NotADirectory);
}

#[test]
fn the_minimal_fixture_pack_loads_every_area() {
    let config = ResourcesConfig { path: PathBuf::from(FIXTURE) };

    let resources = ResourcePack::load(&config, &Area::ALL).unwrap();

    assert_fixture_tables(&resources);
}

#[test]
fn the_minimal_fixture_pack_loads_every_area_from_a_zip() {
    for (name, prefix) in [("root", ""), ("folder", "7.2.0/")] {
        let zip = TempZip::new(name, prefix);
        let config = ResourcesConfig { path: zip.0.clone() };

        let resources = ResourcePack::load(&config, &Area::ALL).unwrap();

        assert_fixture_tables(&resources);
    }
}

fn assert_fixture_tables(resources: &ResourcePack) {
    assert_eq!(resources.client_version(), "7.2.0");
    assert!(resources.avatar().avatars.contains(AvatarId(10000901)));
    assert_eq!(resources.avatar().promotes.get(901).len(), 2);

    let trial = resources.avatar().trials.get(1).unwrap();
    assert_eq!((trial.avatar_id(), trial.level()), (AvatarId(10000901), 5));

    let template = resources.avatar().trial_template(5).unwrap();
    assert_eq!(template.trial_reliquary_list, [1]);

    let relic = resources.avatar().trial_reliquaries.get(1).unwrap();
    assert_eq!(relic.reliquary_id, ItemId(90001));
    assert!(resources.weapon().weapons.contains(ItemId(11901)));

    let const_values = &resources.item().const_values;
    assert_eq!(const_values.u32("CONST_VALUE_GAME_TIME_PER_DAY"), Some(24));
    assert_eq!(resources.scene().scenes.len(), 2);
    assert_eq!(resources.scene().refresh_policies.len(), 2);
    assert_eq!(resources.scene().cities.get(1).unwrap().area_id_vec, [1, 2]);

    let points = &resources.scene().points[&SceneId(3)];
    assert_eq!(
        points.get(PointId(1)).unwrap().kind,
        ScenePointKind::SceneTransPoint
    );
    assert_eq!(
        resources.names().lookup(
            NameKind::Avatar,
            open_shen_resources::Lang::En,
            "fixture traveller"
        ),
        NameMatch::One(10000901)
    );
    assert_eq!(resources.path_hashes().len(), 2);
    assert_eq!(
        resources.craft().recipes.get(901).unwrap().max_proficiency,
        3
    );
    assert_eq!(resources.craft().forge_updates.len(), 2);

    let strongbox = resources.craft().reliquary_decomposes.get(1).unwrap();
    assert_eq!(strongbox.drop_id, DropId(23100000));

    let watcher = resources.watcher();
    assert_eq!(watcher.globals.get(901).unwrap().progress, 3);
    assert!(watcher.globals.get(902).unwrap().is_disuse);
    assert_eq!(watcher.push_tips.get(91).unwrap().watcher_id, 901);
    assert_eq!(watcher.worlds.get(100001001).unwrap().reward_id, 221001);
    assert!(watcher.worlds.get(100302003).unwrap().is_disuse);

    assert_fixture_achievement_rows(resources);
    assert_fixture_gcg_rows(resources);
    assert_fixture_tower_rows(resources);
    assert_fixture_role_combat_rows(resources);
    assert_fixture_player_rows(resources);
    assert_fixture_scene_rows(resources);
    assert_fixture_avatar_rows(resources);
    assert_fixture_fetter_and_expedition_rows(resources);
    assert_fixture_weapon_rows(resources);
    assert_fixture_monster_rows(resources);
    assert_fixture_item_and_drop_rows(resources);
    assert_fixture_gadget_rows(resources);
    assert_fixture_quest_rows(resources);

    let bundle = resources
        .exploration()
        .group_link_bundles
        .get(20160112)
        .unwrap();
    assert_eq!(bundle.group_list, [GroupId(133001184)]);

    let reward = resources
        .exploration()
        .group_link_rewards
        .get(200719)
        .unwrap();
    assert_eq!(reward.drop_id, DropId(21600002));

    let cond_group = resources.activity().cond_groups.get(504901).unwrap();
    assert_eq!(cond_group.cond_ids, [50490401, 50490402]);
}

fn assert_fixture_gcg_rows(resources: &ResourcePack) {
    let gcg = resources.gcg();
    assert_eq!(gcg.characters.get(901).unwrap().skill_list, [9011]);
    assert_eq!(
        gcg.skills.get(9011).unwrap().skill_json,
        "Effect_Damage_Physic_1"
    );
    assert_eq!(gcg.rules.get(1).unwrap().hand_card_limit, 10);
    assert_eq!(gcg.limits.round_limit, 15);
}

fn assert_fixture_gadget_rows(resources: &ResourcePack) {
    let gadget = resources.gadget();
    let leaves = gadget.gadgets.get(GadgetId(70220001)).unwrap();
    assert_eq!(leaves.json_name, "Fixture_Leaves");

    let prop = gadget.props.get(GadgetId(70220001)).unwrap();
    assert_eq!((prop.hp, prop.attack, prop.defense), (100.0, 0.0, 500.0));
    assert_eq!(gadget.curves.len(), 2);

    let hp = gadget.curves.get(2).unwrap().info("GROW_CURVE_HP").unwrap();
    assert_eq!((hp.arith.as_str(), hp.value), ("ARITH_MULTI", 3.0));
    assert_eq!(gadget.configs.len(), 2);

    let chest = gadget.configs.property("Fixture_Chest").unwrap();
    assert!(chest.is_lock_hp && chest.hp == 99999.0);
    assert!(gadget.configs.property("Fixture_Plain").is_none());

    let chain = gadget.chains.get(100004).unwrap();
    assert!(chain.is_allow_lua_revise && chain.max_level == 5);

    assert_eq!(gadget.chains.get(100001).unwrap().init_level, 2);
}

fn assert_fixture_quest_rows(resources: &ResourcePack) {
    let quest = resources.quest();
    assert_eq!(quest.sub_sceneries.get(10100101).unwrap().primary, 101001);

    let regions = &quest.holy_soil_regions;
    assert!(regions.get(1001).unwrap().enabled_by_default);
    assert!(!regions.get(1003).unwrap().enabled_by_default);

    let main = quest.mains.get(MainQuestId(901)).unwrap();
    assert_eq!(main.active_mode, PlayMode::Single);
    assert_eq!(quest.inference.pages_of(MainQuestId(901)), [9011]);
    assert_eq!(quest.inference.words_of(9011), [901101, 901102, 901103]);
    assert_eq!(quest.inference.conclusion_of(901103), Some(901101));

    let word = quest.inference.words.get(901101).unwrap();
    assert_eq!(word.associate_words, [901102]);
    assert_eq!(word.associate_action.len(), 1);
    assert_eq!(main.reward_id_list, [RewardId(900901)]);
    assert_eq!(
        quest.subs_of(MainQuestId(901)),
        [QuestId(90101), QuestId(90102)]
    );

    let accept = quest
        .subs
        .get(QuestId(90101))
        .unwrap()
        .accept
        .as_ref()
        .unwrap();
    assert_eq!(accept.source, OverlaySource::FanSeed);
    assert_eq!(
        quest.accept_candidates(QuestCondType::PlayerLevelEqualGreater, 1),
        [QuestId(90101)]
    );
    assert_eq!(quest.post_quests(QuestId(90101)), [QuestId(90102)]);
    assert_eq!(
        quest.chapter_begun_by(MainQuestId(901)),
        Some(ChapterId(9001))
    );
    assert_eq!(
        quest.chapter_ended_by(QuestId(90102)),
        Some(ChapterId(9001))
    );
    assert_eq!(
        quest.tribal_chapters.get(1).unwrap().chapter_id,
        ChapterId(9001)
    );
    assert_eq!(quest.global_vars.get(9002).unwrap().default_value, 1);

    let later = &quest.subs.get(QuestId(90201)).unwrap().finish_cond[0].kind;
    assert_eq!(
        later,
        &TypeName::Unknown("QUEST_CONTENT_FROM_A_LATER_CLIENT".into())
    );

    assert!(quest.subs.get(QuestId(90201)).unwrap().accept.is_none());

    let finish = &quest.subs.get(QuestId(90102)).unwrap().finish_exec;
    let values: Vec<&str> = finish.iter().map(|exec| &*exec.params[1]).collect();
    assert_eq!(values, ["1", "2"]);
    assert_eq!(quest.talk.talks_of(MainQuestId(901)), [TalkId(90101)]);
    assert_eq!(quest.talk.talks.len(), 2);

    let giving = quest.giving.givings.get(9011).unwrap();
    assert_eq!(giving.giving_method, GivingMethod::Exact);
    assert_eq!(quest.giving.groups.get(90111).unwrap().item_ids.len(), 2);
    assert_eq!(quest.bargains.get(1).unwrap().space, 6000);
    assert_eq!(quest.daily.tasks.len(), 2);
    assert_eq!(
        quest.daily.task_reward(9101, 6).unwrap().drop_id,
        DropId(9102)
    );
    assert_eq!(quest.daily.city(1).unwrap().backup_vec, [9101, 9102]);

    let weighted = quest.daily.pool.get(9101).unwrap();
    assert_eq!((weighted.weight, weighted.related_tag), (30, 1));
    assert_eq!(
        weighted.satisfied_cond[0].cond_type,
        DailyTaskConditionType::PlayerLevelGtEq
    );
    assert_eq!(quest.daily.pool.get(9102).unwrap().weight, 10);

    let finish = quest.daily.finish_execs.get(9101).unwrap();
    assert_eq!(finish.cycle_count, 2);
    assert_eq!(
        finish.finish_exec[0].action_type,
        DailyTaskActionType::AddSurePool
    );
    assert_eq!(finish.finish_exec[0].param(0), 9102);
    assert_eq!(
        quest.daily.score_level(1).unwrap().score_drop_id,
        DropId(9100)
    );
    assert_eq!(quest.rand_task.drop_id(1, 0), Some(DropId(9201)));
    assert_eq!(quest.coop.end_count(9301), 1);
    assert_eq!(quest.coop.chapters.get(9301).unwrap().unlock_cond.len(), 1);

    let config = &quest.coop.configs[&9301];
    assert_eq!((config.default_confidence, config.max_confidence), (3, 3));
    assert_eq!(config.save_points.get(&101), Some(&true));
    assert_eq!(
        quest.coop.rewards.get(930101).unwrap().reward_id,
        RewardId(90001)
    );
    assert_eq!(
        quest.personal_lines.get(1).unwrap().start_quest_id,
        QuestId(90201)
    );

    let templates: Vec<_> = quest
        .random_entrances
        .get(1)
        .iter()
        .map(|row| row.template_id)
        .collect();
    assert_eq!(templates, [1, 2]);

    let level = &quest.random_entrances.get(1)[1].filter_list[0];
    assert_eq!(level.filter_type, RandomQuestFilterType::PlayerLevel);

    let template = MainQuestId(30000);
    let random_main = quest.random_mains.get(template).unwrap();
    assert_eq!(random_main.active_mode, PlayMode::Single);

    let steps: Vec<QuestId> = quest
        .random_subs_of(template)
        .iter()
        .map(|row| row.id)
        .collect();
    assert_eq!(steps, [QuestId(3000001), QuestId(3000002)]);

    let elems = &quest.random_templates.get(template).unwrap().elem_list;
    assert_eq!(elems.len(), 2);

    let pool: Vec<u32> = quest
        .elem_pool(3000102)
        .iter()
        .map(|row| row.weight)
        .collect();
    assert_eq!(pool, [100, 50]);
}

fn assert_fixture_monster_rows(resources: &ResourcePack) {
    let monster = resources.monster();
    let hili = monster.monsters.get(MonsterId(21010101)).unwrap();
    assert_eq!(hili.monster_type, "MONSTER_ORDINARY");
    assert_eq!(hili.equips, [GadgetId(50004025), GadgetId(0)]);
    assert_eq!(hili.hp_drops.len(), 1);
    assert_eq!(
        monster.curves.get(1).unwrap().value("GROW_CURVE_HP"),
        Some(5.0)
    );
    assert_eq!(
        monster.describes.get(hili.describe_id).unwrap().title_id,
        1001
    );
    assert_eq!(
        monster.affixes.get(9009).unwrap().ability_name,
        ["MonsterAffix_Fixture"]
    );
    assert_eq!(monster.multi_players.len(), 1);
    assert_eq!(monster.special_names.get(1001)[0].special_name_id, 100101);
    assert!(monster.animal_describes.contains(28010201));

    let lizard = monster
        .env_animal_gathers
        .get((AnimalEntity::Monster, 28010201))
        .unwrap();
    assert_eq!(lizard.gather_items[0].item, ItemId(100083));

    let [firefly] = monster.env_animal_weights.as_slice() else {
        panic!("one env animal weight row");
    };

    assert_eq!(firefly.env_type, "ENVIRONMENT_FIREFLY");
    assert_eq!(firefly.weights[0].animal_id, 70590008);

    let lizard_tags = monster.capture_tags(MonsterId(28010201));
    assert_eq!(lizard_tags.into_iter().collect::<Vec<_>>(), [1001, 1002]);

    assert!(monster.capture_tags(MonsterId(21010101)).is_empty());

    let none_drop = monster.capture_tag_configs.get(1002).unwrap();
    assert_eq!(none_drop.item_limit_type, ItemLimitType::CAPTURE_NONE_DROP);

    assert!(resources.npc().npcs.contains(NpcId(1)));

    let challenge = resources.dungeon().challenges.get(1).unwrap();
    assert_eq!(challenge.challenge_type, "CHALLENGE_KILL_COUNT");

    let dungeon = resources.dungeon().dungeons.get(DungeonId(1)).unwrap();
    assert_eq!(dungeon.scene_id, SceneId(1001));
    assert_eq!(dungeon.pass_cond, 1);

    let pass = resources.dungeon().passes.get(1).unwrap();
    assert_eq!(pass.conds[0].param, [1001001, 0, 0]);

    let entry = resources.dungeon().entries.get(1).unwrap();
    assert_eq!(entry.cooldown_tips_dungeon_id, [DungeonId(1)]);
    assert_eq!(resources.dungeon().serials.get(1003).unwrap().take_cost, 60);

    let roster = resources.dungeon().rosters.get(1).unwrap();
    assert_eq!(
        roster.roster_pool[0].dungeon_list,
        [DungeonId(110), DungeonId(111)]
    );

    let daily = resources.dungeon().dailies.get(17).unwrap();
    assert_eq!(daily.on(6), [DungeonId(5262)]);
    assert_eq!(
        resources.scene().world_levels.get(9).unwrap().monster_level,
        100
    );
    assert_eq!(resources.scene().team_resonances.len(), 2);

    let hexenzirkel = &resources.scene().hexenzirkel_topics;
    let venti = hexenzirkel.get(AvatarId(10000022)).unwrap();
    assert_eq!(venti.skill_id, 225101);
}

fn assert_fixture_item_and_drop_rows(resources: &ResourcePack) {
    let reward = resources.drops().rewards.get(RewardId(100351)).unwrap();
    assert_eq!(
        reward.reward_item_list,
        [ItemCount { item: ItemId(202), count: 500 }]
    );

    let item = resources.item();
    assert_eq!(item.materials.len(), 3);

    let mora = item.materials.get(ItemId(202)).unwrap();
    assert_eq!((mora.item_type, mora.stack_limit), (ItemType::Virtual, 0));
    assert_eq!(mora.gadget_id, GadgetId(70590011));
    assert_eq!(mora.auto_enter_bag, None);

    let split = item.materials.get(ItemId(900001)).unwrap();
    assert_eq!(split.stack_limit, 9999);
    assert!(split.is_split_drop);
    assert_eq!(split.auto_enter_bag, Some(true));

    assert!(item.materials.get(ItemId(900002)).unwrap().use_on_gain);

    let relic = item.reliquaries.get(ItemId(90001)).unwrap();
    assert_eq!(
        (
            relic.main_prop_depot_id,
            relic.append_prop_depot_id,
            relic.append_prop_num
        ),
        (9000, 901, 1)
    );
    assert_eq!(
        (relic.equip_type, relic.rank_level, relic.set_id),
        (EquipType::Bracer, 1, 90001)
    );
    assert_eq!(item.furniture.get(ItemId(80001)).unwrap().stack_limit, 999);

    let avatar_buff = item.buffs.get(90001).unwrap();
    assert_eq!((avatar_buff.time_s, avatar_buff.group_id), (31.0, 10));
    assert_eq!(
        item.buffs.get(90002).unwrap().stack_type,
        BuffStackType::Stack
    );

    let share_cd = item.share_cds.get(90001).unwrap();
    assert_eq!(
        (share_cd.cool_down_list.len(), share_cd.max_charge_num),
        (2, 2)
    );

    assert!(item.share_cds.get(90002).unwrap().is_use_real_time);

    let level_2 = item.reliquary_levels.get((1, 2)).unwrap();
    assert_eq!(level_2.add_props[0].value, 178.0);
    assert_eq!(
        item.reliquary_levels.get((1, 1)).unwrap().add_props.len(),
        1
    );

    let set = item.reliquary_sets.get(90001).unwrap();
    assert_eq!(
        (set.set_need_num.as_slice(), set.equip_affix_id),
        ([2, 4].as_slice(), 290001)
    );

    let refine = item.equip_affixes.get(1190110).unwrap();
    assert_eq!((refine.id, refine.level), (119011, 0));
    assert_eq!(refine.add_props[0].prop_type, FightProp::AttackPercent);
    assert_eq!(refine.open_config, "Fixture_Weapon_Refine");
    assert_eq!(item.equip_affixes.get(2900010).unwrap().add_props.len(), 1);

    let main_weights: Vec<_> = item
        .reliquary_main_props
        .iter()
        .map(|prop| (prop.id, prop.weight))
        .collect();
    assert_eq!(main_weights, [(90001, 0), (90002, 7)]);

    let affix_weights: Vec<_> = item
        .reliquary_affixes
        .iter()
        .map(|affix| (affix.id, affix.group_id, affix.weight, affix.upgrade_weight))
        .collect();
    assert_eq!(affix_weights, [(901021, 2, 0, 0), (901051, 5, 3, 4)]);
    assert_eq!(item.reliquary_affixes.get(901021).unwrap().prop_value, 10.0);

    let powerups: Vec<_> = item
        .reliquary_powerups
        .iter()
        .map(|row| (row.powerup_multiple, row.weight))
        .collect();
    assert_eq!(powerups, [(1, 90), (2, 9), (5, 1)]);

    let drops = &resources.drops().drops;
    assert_eq!(drops.len(), 2);
    assert_eq!(drops.get(DropId(9000000)).unwrap().entries.len(), 2);

    let sub = drops.get(DropId(9000100)).unwrap();
    assert_eq!(sub.random_type, 0);
    assert_eq!(
        sub.entries[0].count,
        CountRange::Fractional { floor: 1, up_weight: 5000 }
    );

    let chest_drops = &resources.drops().chest_drops;
    assert_eq!(chest_drops.len(), 2);

    let at_level_5 = chest_drops.find("puzzle low", 5).unwrap();
    assert_eq!(
        (at_level_5.drop_id, at_level_5.drop_count),
        (DropId(9000000), 1)
    );

    let at_level_6 = chest_drops.find("puzzle low", 6).unwrap();
    assert_eq!(
        (at_level_6.drop_id, at_level_6.drop_count),
        (DropId(9000100), 2)
    );

    let monster_tags = &resources.drops().monster_drop_tags;
    assert_eq!(monster_tags.len(), 2);

    let at_level_4 = monster_tags.find("hilichurl", 4).unwrap();
    assert_eq!(at_level_4.drop_id, DropId(9000000));

    let at_level_90 = monster_tags.find("hilichurl", 90).unwrap();
    assert_eq!(
        (at_level_90.drop_id, at_level_90.drop_count),
        (DropId(9000100), 2)
    );

    let subfields = &resources.drops().subfields;
    let ore = subfields
        .entity(SubfieldEntityType::Gadget, 70520001)
        .unwrap();
    assert_eq!(ore.max_count, 1);

    let ore_dig = ore.subfield("Ore_Dig").unwrap();
    let untyped = ItemLimitType::NONE;
    assert_eq!(
        subfields.drop_id(ore_dig, 40),
        Some((DropId(9000000), untyped))
    );
    assert_eq!(
        subfields.drop_id(ore_dig, 41),
        Some((DropId(9000100), untyped))
    );
}

fn assert_fixture_fetter_and_expedition_rows(resources: &ResourcePack) {
    let avatar = resources.avatar();
    let fixture = AvatarId(10000901);
    assert_eq!(avatar.fetter_levels.get(2).unwrap().need_exp, 1550);

    let cards: Vec<_> = avatar
        .fetter_cards
        .get(fixture)
        .iter()
        .map(|card| (card.fetter_level, card.reward_id))
        .collect();
    assert_eq!(cards, [(10, RewardId(990010)), (6, RewardId(990006))]);

    let mut fetters: Vec<u32> = avatar
        .fetters
        .get(fixture)
        .iter()
        .map(|row| row.fetter_id)
        .collect();
    fetters.sort_unstable();
    assert_eq!(fetters, [99001, 99101, 99201, 99301, 99401]);

    let expedition = avatar.expeditions.get(101).unwrap();
    assert_eq!(expedition.open_condition_vec.len(), 3);

    let hours: Vec<u32> = expedition
        .time_reward_vec
        .iter()
        .map(|reward| reward.htime)
        .collect();
    assert_eq!(hours, [4, 8]);
}

fn assert_fixture_avatar_rows(resources: &ResourcePack) {
    let avatar = resources.avatar();
    let traveller = avatar.avatars.get(AvatarId(10000901)).unwrap();
    assert_eq!(traveller.quality_type, QualityType::Orange);
    assert_eq!(traveller.cand_skill_depot_ids, [SkillDepotId(901)]);
    assert_eq!(traveller.charge_efficiency, 1.0);
    assert_eq!(traveller.avatar_promote_reward_level_list, [1, 3]);
    assert_eq!(
        traveller.avatar_promote_reward_id_list,
        [RewardId(990011), RewardId(990013)]
    );

    let depot = avatar.skill_depots.get(SkillDepotId(901)).unwrap();
    assert_eq!(
        depot.skills,
        [SkillId(90101), SkillId(90102), SkillId(0), SkillId(0)]
    );
    assert_eq!(depot.sub_skills, [SkillId(90103)]);
    assert_eq!(depot.energy_skill, SkillId(90104));
    assert_eq!(depot.talents, [9011, 9012, 0, 0, 0, 0]);
    assert_eq!(depot.inherent_proud_skill_opens.len(), 1);
    assert_eq!(
        depot.inherent_proud_skill_opens[0].proud_skill_group_id,
        9921
    );
    assert!(depot.extra_abilities.is_empty());
    assert_eq!(depot.leader_talent, 9911);
    assert_eq!(depot.skill_depot_ability_group, "Fixture_AbilityGroup");

    let sword_skin = avatar.weapon_skins.get(990001).unwrap();
    assert_eq!(sword_skin.weapon_type, WeaponType::SwordOneHand);

    let bow_skin = avatar.weapon_skins.get(990005).unwrap();
    assert_eq!(
        (bow_skin.item_id, bow_skin.weapon_type),
        (ItemId(9915), WeaponType::Bow)
    );

    let first_step = avatar.extra_levels.get(40).unwrap();
    assert_eq!(first_step.to_level, 45);
    assert_eq!(
        first_step.cost_items,
        [ItemCount { item: ItemId(104300), count: 1 }]
    );
    assert_eq!(avatar.extra_levels.get(45).unwrap().to_level, 50);

    let skill = avatar.skills.get(SkillId(90102)).unwrap();
    assert_eq!(skill.proud_skill_group_id, 9902);
    assert_eq!(skill.ability_name, "Fixture_ElementalArt");
    assert_eq!(skill.max_charge_num, 2);
    assert_eq!(skill.cost_elem_val, 0.0);

    let burst = avatar.skills.get(SkillId(90104)).unwrap();
    assert_eq!(burst.cost_elem_type, ElementType::Wind);
    assert_eq!(burst.cost_elem_val, 60.0);
    assert_eq!(burst.max_charge_num, 1);
    assert_eq!(avatar.skills.get(SkillId(90101)).unwrap().max_charge_num, 0);

    let costume = avatar.costumes.get(290101).unwrap();
    assert_eq!(costume.character_id, AvatarId(10000901));
    assert_eq!(costume.item_id, ItemId(349001));
    assert!(!costume.is_default);
    assert!(costume.is_default_unlock);
    assert!(avatar.costumes.get(290100).unwrap().is_default);
    assert_eq!(avatar.flycloaks.len(), 2);
    assert!(avatar.flycloaks.contains(140002));

    let first = avatar.proud_skills.get(990201).unwrap();
    assert!(first.cost_items.is_empty() && first.add_props.is_empty());

    let second = avatar.proud_skills.get(990202).unwrap();
    assert_eq!((second.proud_skill_group_id, second.level), (9902, 2));
    assert_eq!(second.break_level, 1);
    assert_eq!(second.coin_cost, 1500);
    assert_eq!(
        second.cost_items,
        [ItemCount { item: ItemId(104301), count: 2 }]
    );
    assert_eq!(second.add_props[0].prop_type, FightProp::AttackPercent);
    assert_eq!(second.open_config, "Fixture_SkillUpgrade");
    assert_eq!(second.param_list, [1.25, 0.0]);

    let exp: Vec<_> = avatar
        .levels
        .iter()
        .map(|row| (row.level, row.exp))
        .collect();
    assert_eq!(exp, [(1, 1000), (2, 1325), (3, 0)]);

    let promotes = avatar.promotes.get(901);
    let caps: Vec<_> = promotes.iter().map(|row| row.unlock_max_level).collect();
    assert_eq!(caps, [20, 40]);

    assert!(promotes[0].cost_items.is_empty());

    let first_ascension = &promotes[1];
    assert_eq!(
        (
            first_ascension.scoin_cost,
            first_ascension.required_player_level
        ),
        (20000, 15)
    );
    assert_eq!(first_ascension.cost_items.len(), 1);

    let talent = avatar.talents.get(9012).unwrap();
    assert_eq!(talent.main_cost_item_id, ItemId(1901));
    assert_eq!(talent.main_cost_item_count, 1);
    assert_eq!(talent.prev_talent, 9011);
    assert_eq!(talent.open_config, "Fixture_Constellation_2");
    assert_eq!(talent.add_props.len(), 1);
    assert_eq!(talent.add_props[0].prop_type, FightProp::ChargeEfficiency);
    assert_eq!(avatar.talents.get(9011).unwrap().param_list, [0.5, 0.0]);
}

fn assert_fixture_weapon_rows(resources: &ResourcePack) {
    let weapon = resources.weapon().weapons.get(ItemId(11901)).unwrap();
    assert_eq!(weapon.gadget_id, GadgetId(50900001));
    assert_eq!(weapon.weapon_type, WeaponType::Claymore);
    assert_eq!(weapon.rank_level, 4);
    assert_eq!(weapon.weapon_base_exp, 700);
    assert_eq!(weapon.skill_affix, [119011, 0]);
    assert_eq!(weapon.awaken_costs, [100, 200, 300, 400]);
    assert_eq!(weapon.awaken_material, ItemId(219001));
    assert_eq!(weapon.initial_lock_state, 1);
    assert_eq!(weapon.destroy_return_material, [ItemId(104011)]);
    assert_eq!(weapon.destroy_return_material_count, [2]);
}

fn assert_fixture_scene_rows(resources: &ResourcePack) {
    let scene = resources.scene();
    let dungeon = scene.scenes.get(SceneId(1001)).unwrap();
    assert_eq!(dungeon.scene_type, SceneType::Dungeon);
    assert_eq!(dungeon.subtype, "SCENE_SUB_TYPE_PERSISTENT_DUNGEON");

    let area = scene.world_areas.get(2201).unwrap();
    assert_eq!(area.scene_id, SceneId(3));
    assert_eq!(area.area_type, WorldAreaType::Level2);
    assert_eq!((area.area_id1, area.area_id2), (4, 2));
    assert_eq!(scene.scene_tags.get(101).unwrap().cond.len(), 1);

    let default_with_cond = scene.scene_tags.get(102).unwrap();
    assert!(default_with_cond.is_default_valid);
    assert!(default_with_cond.is_skip_loading);
    assert!(!scene.scene_tags.get(101).unwrap().is_skip_loading);

    assert_eq!(default_with_cond.cond.len(), 1);
    assert_eq!(default_with_cond.cond[0].param2, 1);

    let level_tag = scene.level_tags.get(5).unwrap();
    assert_eq!(level_tag.load_dynamic_group_list, [GroupId(133001001)]);
    assert_eq!(level_tag.level_tag_name, "2_4_Day");

    let series = scene.level_tag_series(6).unwrap();
    assert_eq!((series.id, series.change_cd_s), (1, 5));
    assert_eq!(series.initial_level_tag_id_list, [5]);
    assert_eq!(series.level_tag_group_list[0].level_tag_id_list, [5, 6]);

    assert!(scene.level_tag_series(7).is_none());
    assert_eq!(scene.level_tag_subgroup(6), Some((1, 0)));
    assert_eq!(scene.level_tag_subgroup(7), None);

    let fired = scene.trigger_id(SceneId(3), GroupId(133001002), "ENTER_REGION_11");
    assert_eq!(fired, Some(8));

    let other_scene = scene.trigger_id(SceneId(5), GroupId(133001001), "ENTER_REGION_11");
    assert_eq!(other_scene, None);

    let other_name = scene.trigger_id(SceneId(3), GroupId(133001001), "ENTER_REGION_12");
    assert_eq!(other_name, None);
    assert_eq!(
        scene.weathers.get(11).unwrap().gadget_id,
        GadgetId(70990001)
    );
    assert_eq!(scene.weathers.get(12).unwrap().weather_area_id, 7);
    assert_eq!(scene.weathers.get(11).unwrap().max_height, Some(120.0));
    assert_eq!(
        scene.weathers.get(12).unwrap().template_name,
        "Weather_Standard"
    );

    let after_rain = scene
        .weather_template("Weather_Standard", "CLIMATE_RAIN")
        .unwrap();
    assert_eq!(after_rain.probs(), [20.0, 20.0, 0.0, 0.0, 0.0, 0.0, 0.0]);

    assert!(
        scene
            .weather_template("Weather_Standard", "CLIMATE_SNOW")
            .is_none()
    );
    assert_eq!(scene.vision.len(), 2);

    let remote = scene.vision.get("VISION_LEVEL_REMOTE").unwrap();
    assert_eq!((remote.grid_width_m, remote.range_m), (200, 900));

    let shapes = &scene.world_area_shapes[&SceneId(3)];
    assert_eq!(shapes.level1.len(), 1);
    assert!(shapes.level1[&4].contains(Vec3::new(100.0, 0.0, 150.0)));
    assert!(!shapes.level1[&4].contains(Vec3::new(250.0, 0.0, 150.0)));

    let weather = &scene.weather_areas[&SceneId(3)];
    assert_eq!(weather.areas.keys().copied().collect::<Vec<_>>(), [7, 9]);
    assert!(weather.areas[&7].is_accurate_border);
    assert!(
        weather.areas[&7]
            .polygon
            .contains(Vec3::new(100.0, 0.0, 250.0))
    );
    assert!(
        !weather.areas[&7]
            .polygon
            .contains(Vec3::new(250.0, 0.0, 100.0))
    );
    assert!(weather.areas[&9].holds_height(400.0));
    assert!(!weather.areas[&9].holds_height(99.0));
    assert_eq!(scene.climate_areas[&SceneId(3)].areas, [(2, 1)].into());
    assert_eq!(
        (scene.climate.length, scene.climate.threshold_ratio),
        (50.0, 0.5)
    );
    assert_eq!(
        (scene.climate.damping_ms, scene.climate.fade_speed),
        (2000, 4.0)
    );
    assert_eq!(scene.climate.speeds, [(1, 2.0)].into());
    assert_eq!(scene.climate.debuffs, [(1, vec![1001, 1002])].into());
    assert_eq!(scene.climate.area_buffs, [(1, vec![1003])].into());

    let zones = &scene.environment_zones[&SceneId(3)];
    let ambush = zones.find(4, Vec3::new(100.0, 0.0, 150.0), ZONE_AMBUSH_MONSTER);
    assert_eq!(ambush.map(|zone| zone.zone_bits), Some(ZONE_AMBUSH_MONSTER));
    assert!(
        zones
            .find(5, Vec3::new(100.0, 0.0, 150.0), ZONE_AMBUSH_MONSTER)
            .is_none()
    );
}

#[test]
fn a_pack_without_world_area_shapes_loads_them_empty() {
    let pack = TempPack::new("no-world-area", &[]);
    fs::remove_dir_all(pack.root.join("BinOutput/Scene/WorldArea")).unwrap();

    let resources = pack.load_areas(&[Area::Scene]).unwrap();

    assert!(resources.scene().world_area_shapes.is_empty());
}

#[test]
fn a_pack_without_scene_scripts_loads_no_weather_areas() {
    let pack = TempPack::new("no-weather-area", &[]);
    fs::remove_dir_all(pack.root.join("Scripts")).unwrap();

    let resources = pack.load_areas(&[Area::Scene]).unwrap();

    assert!(resources.scene().weather_areas.is_empty());
}

#[test]
fn a_pack_without_point_arrays_loads_them_empty() {
    let pack = TempPack::new("no-point-array", &[]);

    let resources = pack.load_areas(&[Area::Scene]).unwrap();

    assert!(resources.scene().point_arrays.is_empty());
}

#[test]
fn a_pack_without_scene_routes_loads_them_empty() {
    let pack = TempPack::new("no-routes", &[]);

    let resources = pack.load_areas(&[Area::Scene]).unwrap();

    assert!(resources.scene().routes.is_empty());
}

#[test]
fn a_pack_without_train_curves_loads_them_empty() {
    let pack = TempPack::new("no-train-curves", &[]);

    let resources = pack.load_areas(&[Area::Gadget]).unwrap();

    assert!(resources.gadget().snezhnaya_trains.paths.is_empty());
}

#[test]
fn train_curves_load_their_scene_and_points_by_route_id() {
    let rows = r#"[
        {"id": 371200008, "sceneId": 3, "points": [
            {"x": 1.5, "y": 2.0, "z": 3.0}, {"x": 4.0, "z": 6.5}
        ]},
        {"id": 372100001, "sceneId": 3, "points": [{"x": 7.0}]}
    ]"#;
    let changes = [(
        "BinOutput/LevelDesign/SnezhnayaTrainCurves.json",
        Some(rows),
    )];
    let pack = TempPack::new("train-curves", &changes);

    let resources = pack.load_areas(&[Area::Gadget]).unwrap();

    let trains = &resources.gadget().snezhnaya_trains;
    assert_eq!(trains.paths.len(), 2);
    assert_eq!(
        trains.path_in(SceneId(3), 371200008),
        Some([Vec3::new(1.5, 2.0, 3.0), Vec3::new(4.0, 0.0, 6.5)].as_slice())
    );
}

#[test]
fn an_arc_light_is_found_by_the_gadget_it_starts_at_as_scenes_share_curve_ids() {
    let rows = r#"[
        {"id": 10001, "sceneId": 20227, "groupId": 220227003, "configId": 3009},
        {"id": 10001, "sceneId": 20228, "groupId": 220228001, "configId": 1006}
    ]"#;

    for (name, rows, held) in [("arc-lights", Some(rows), 2), ("no-arc-lights", None, 0)] {
        let changes = rows.map(|rows| ("Server/ArcLight.json", Some(rows)));
        let pack = TempPack::new(name, changes.as_slice());

        let resources = pack.load_areas(&[Area::Scene]).unwrap();

        let lights = &resources.scene().arc_lights;
        assert_eq!(lights.len(), held, "{name}");
        let light = lights.get((GroupId(220228001), ConfigId(1006)));
        assert_eq!(
            light.map(|light| (light.id, light.scene_id)),
            rows.map(|_| (10001, SceneId(20228)))
        );
    }
}

#[test]
fn a_gadget_curve_is_found_by_its_scene_and_id_and_may_lack_speeds() {
    let rows = r#"[
        {"sceneId": 2007, "curveId": 10001, "speeds": [1.0, 12.5], "points": [
            {"x": 1.5, "y": 2.0, "z": 3.0}, {"x": 4.0, "z": 6.5}
        ]},
        {"sceneId": 20274, "curveId": 10001, "points": [{"x": 7.0}]}
    ]"#;
    let changes = [("Server/GadgetCurves.json", Some(rows))];
    let pack = TempPack::new("gadget-curves", &changes);

    let resources = pack.load_areas(&[Area::Gadget]).unwrap();

    let curves = &resources.gadget().curve_paths;
    let balloon = curves.get((SceneId(2007), 10001)).unwrap();
    assert_eq!(
        balloon.points,
        [Vec3::new(1.5, 2.0, 3.0), Vec3::new(4.0, 0.0, 6.5)]
    );
    assert_eq!(balloon.speeds, [1.0, 12.5]);
    let other = curves.get((SceneId(20274), 10001)).unwrap();
    assert_eq!(other.points, [Vec3::new(7.0, 0.0, 0.0)]);
    assert!(other.speeds.is_empty());
}

#[test]
fn a_pack_without_gadget_curves_loads_them_empty() {
    let pack = TempPack::new("no-gadget-curves", &[]);

    let resources = pack.load_areas(&[Area::Gadget]).unwrap();

    assert!(resources.gadget().curve_paths.is_empty());
}

#[test]
fn a_bad_gadget_curve_row_closes_the_curves_alone() {
    let unknown = r#"[{"sceneId": 2007, "curveId": 10001, "points": [], "loop": true}]"#;
    let repeated = r#"[
        {"sceneId": 2007, "curveId": 10001, "points": []},
        {"sceneId": 2007, "curveId": 10001, "points": []}
    ]"#;

    for (name, rows) in [("curve-unknown", unknown), ("curve-repeated", repeated)] {
        let changes = [("Server/GadgetCurves.json", Some(rows))];
        let pack = TempPack::new(name, &changes);

        let resources = pack.load_areas(&[Area::Gadget]).unwrap();

        assert!(resources.gadget().curve_paths.is_empty(), "{name}");
    }
}

#[test]
fn a_train_curve_with_an_unknown_field_closes_the_train_alone() {
    let curve = r#"[{"id": 371200008, "sceneId": 3, "points": [], "groupId": 1}]"#;
    let point = r#"[{"id": 371200008, "sceneId": 3, "points": [{"x": 1.0, "w": 2.0}]}]"#;

    for (name, rows) in [("train-curve-typo", curve), ("train-point-typo", point)] {
        let changes = [(
            "BinOutput/LevelDesign/SnezhnayaTrainCurves.json",
            Some(rows),
        )];
        let pack = TempPack::new(name, &changes);

        let resources = pack.load_areas(&[Area::Gadget]).unwrap();

        let trains = &resources.gadget().snezhnaya_trains;
        assert!(trains.paths.is_empty() && trains.tracks.is_empty());
        assert!(!resources.gadget().gadgets.is_empty());
    }
}

#[test]
fn a_repeated_train_curve_keeps_the_first_and_the_load_goes_on() {
    let rows = r#"[
        {"id": 371200008, "sceneId": 3, "points": [{"x": 1.0}]},
        {"id": 371200008, "sceneId": 3, "points": [{"x": 2.0}]}
    ]"#;
    let changes = [(
        "BinOutput/LevelDesign/SnezhnayaTrainCurves.json",
        Some(rows),
    )];
    let pack = TempPack::new("train-curve-repeated", &changes);

    let resources = pack.load_areas(&[Area::Gadget]).unwrap();

    let trains = &resources.gadget().snezhnaya_trains;
    assert_eq!(
        trains.path_in(SceneId(3), 371200008),
        Some([Vec3::new(1.0, 0.0, 0.0)].as_slice())
    );
}

#[test]
fn a_pack_without_ability_files_loads_the_ability_area_empty() {
    let monster = "BinOutput/Monster/ConfigMonster_Fixture.json";
    let gadget = "BinOutput/Gadget/ConfigGadget_Fixture.json";
    let pack = TempPack::new("no-ability", &[(monster, None), (gadget, None)]);

    let resources = pack.load_areas(&[Area::Ability]).unwrap();

    let ability = resources.ability();
    assert!(ability.configs.is_empty());
    assert!(ability.entities.is_empty());
    assert!(ability.gadgets.is_empty());
    assert!(ability.defaults.default_avatar_abilities.is_empty());
    assert!(ability.props.is_empty());
}

const SWORD_ABILITIES: &str = r#"[
    { "Default": { "abilityName": "Avatar_Sword", "modifiers": { "Sword_B": {}, "Sword_A": { "state": "LockHP" } },
        "abilityMixins": [{ "$type": "ServerUpdateGlobalValueMixin", "key": "_Sword_Hits" }] } }
]"#;
const TEMP_ABILITIES: &str = r#"[
    { "Default": { "abilityName": "Avatar_Sword", "isDynamicAbility": true } },
    { "Default": { "abilityName": "Temp_Debug" }, "TestOverrideAvatar": { "abilityName": "Temp_Debug" } }
]"#;
const PLAYER_GIRL: &str = r#"{ "abilities": [
    { "abilityID": "Sword", "abilityName": "Avatar_Sword", "abilityOverride": "" }
], "combat": {} }"#;
const HILI_CONFIG: &str = r#"{ "abilities": [
    { "abilityName": "Hili_Alert", "lightWeightRemove": true }
], "combat": { "property": { "isLockHP": true } } }"#;
const BURST_GADGETS: &str = r#"{
    "Burst_Gadget": { "abilities": [{ "abilityName": "Burst_Gadget_Ability" }],
        "combat": { "property": { "isInvincible": true } }, "move": { "$type": "ConfigFollowMove" } },
    "Burst_Shard": { "hasModel": true }
}"#;
const BURST_GADGET_AGAIN: &str = r#"{ "Burst_Gadget": { "abilities": [] } }"#;
const GLOBAL_COMBAT: &str = r#"{ "defaultAbilities": {
    "defaultAvatarAbilities": ["Avatar_Default"], "defaultMPLevelAbilities": ["SceneAbility_Thunder"]
} }"#;

#[test]
fn ability_configs_entity_lists_and_defaults_load_from_the_pack() {
    let pack = TempPack::new(
        "ability",
        &[
            (
                "BinOutput/Ability/Beyond/ConfigAbility_Sword.json",
                Some(SWORD_ABILITIES),
            ),
            (
                "BinOutput/Ability/Temp/TempAbilities.json",
                Some(TEMP_ABILITIES),
            ),
            (
                "BinOutput/Avatar/ConfigAvatar_PlayerGirl.json",
                Some(PLAYER_GIRL),
            ),
            (
                "BinOutput/Common/ConfigGlobalCombat.json",
                Some(GLOBAL_COMBAT),
            ),
            (
                "BinOutput/Monster/Beyond/ConfigMonster_Hili.json",
                Some(HILI_CONFIG),
            ),
            ("BinOutput/Gadget/A_Burst.json", Some(BURST_GADGETS)),
            ("BinOutput/Gadget/B_Again.json", Some(BURST_GADGET_AGAIN)),
        ],
    );

    let resources = pack.load_areas(&[Area::Ability]).unwrap();

    let ability = resources.ability();
    let hili = &ability.entities["BinOutput/Monster/Beyond/ConfigMonster_Hili.json"];
    assert!(hili.abilities[0].light_weight_remove);
    assert!(hili.combat.property.is_lock_hp);

    let burst = &ability.gadgets["Burst_Gadget"];
    assert_eq!(
        burst.abilities.len(),
        1,
        "A_Burst sorts first, so its copy is kept"
    );
    assert!(burst.combat.property.is_invincible);
    assert_eq!(burst.movement.kind, "ConfigFollowMove");

    assert!(ability.gadgets["Burst_Shard"].abilities.is_empty());
    assert_eq!(ability.configs.len(), 2);

    let sword = ability
        .configs
        .by_hash(AbilityHash::of("Avatar_Sword"))
        .unwrap();
    assert!(
        !sword.is_dynamic,
        "Beyond sorts before Temp, so its copy is kept"
    );
    assert_eq!(sword.modifier(0).unwrap().state, Some(AbilityState::LockHP));
    assert_eq!(ability.updated_value_keys, [key_hash("_Sword_Hits")].into());

    assert!(ability.configs.get("Temp_Debug").is_some());

    let girl = &ability.entities["BinOutput/Avatar/ConfigAvatar_PlayerGirl.json"];
    assert_eq!(girl.abilities[0].ability_name, "Avatar_Sword");
    assert_eq!(
        ability.defaults.default_avatar_abilities,
        ["Avatar_Default"]
    );
    assert_eq!(
        ability.defaults.default_mp_level_abilities,
        ["SceneAbility_Thunder"]
    );
}

const DVALIN_LEVELS: &str = r#"{
    "Level_Dvalin_S00": { "$type": "KODHCNPMHAG",
        "KNNDIKNGIJP": [{ "EJPDMBBCLBC": "", "FNKFMMKPGBP": "Dvalin_S01_AirGun", "GADMKFHCDGB": "" }] },
    "Level_Dvalin_S04": { "avatarAbilities": [{ "abilityName": "Dvalin_S04_AvatarFlyingCamera" }] }
}"#;
const DVALIN_LEVELS_AGAIN: &str = r#"{ "Level_Dvalin_S00": { "avatarAbilities": [] } }"#;

#[test]
fn level_entity_configs_load_by_name_with_the_ability_area() {
    let pack = TempPack::new(
        "level-entity",
        &[
            (
                "BinOutput/LevelEntity/ConfigLevelEntity_Dvalin.json",
                Some(DVALIN_LEVELS),
            ),
            (
                "BinOutput/LevelEntity/Hashed/123.json",
                Some(DVALIN_LEVELS_AGAIN),
            ),
        ],
    );

    let resources = pack.load_areas(&[Area::Ability]).unwrap();

    let levels = &resources.ability().level_entities;
    let names = |name: &str| -> Vec<String> {
        levels[name]
            .avatar_abilities
            .iter()
            .map(|ability| ability.ability_name.clone())
            .collect()
    };

    assert_eq!(
        names("Level_Dvalin_S00"),
        ["Dvalin_S01_AirGun"],
        "the file sorting first is kept"
    );
    assert_eq!(names("Level_Dvalin_S04"), ["Dvalin_S04_AvatarFlyingCamera"]);
}

#[test]
fn ability_prop_rows_load_with_the_ability_area() {
    let rows = r#"[
        { "propName": "Actor_CriticalDelta", "overallMin": -3.0, "overallMax": 3.0 },
        { "propName": "Actor_MaxHPRatio", "overallMin": -0.9, "overallMax": 9999.0 }
    ]"#;
    let pack = TempPack::new(
        "ability-props",
        &[("ExcelBinOutput/AbilityPropExcelConfigData.json", Some(rows))],
    );

    let resources = pack.load_areas(&[Area::Ability]).unwrap();

    let props = &resources.ability().props;
    assert_eq!(props.len(), 2);
    assert_eq!(props.get("Actor_CriticalDelta").unwrap().overall_max, 3.0);
}

#[test]
fn a_repeated_ability_prop_name_fails_the_load_naming_the_table() {
    let path = "ExcelBinOutput/AbilityPropExcelConfigData.json";
    let rows = r#"[
        { "propName": "Actor_MaxHPRatio", "overallMin": -0.9, "overallMax": 9999.0 },
        { "propName": "Actor_MaxHPRatio", "overallMin": -0.5, "overallMax": 1.0 }
    ]"#;
    let pack = TempPack::new("ability-props-repeated", &[(path, Some(rows))]);

    let errors = pack.load_areas(&[Area::Ability]).unwrap_err();

    assert_eq!(errors.len(), 1);
    assert_eq!(error_path(&errors[0]), path);
}

#[test]
fn a_broken_ability_file_fails_the_load_naming_it() {
    let path = "BinOutput/Ability/Temp/Broken.json";
    let pack = TempPack::new("broken-ability", &[(path, Some("[{"))]);

    let errors = pack.load_areas(&[Area::Ability]).unwrap_err();

    assert_eq!(errors.len(), 1);
    assert_eq!(error_path(&errors[0]), path);
}

#[test]
fn a_pack_without_the_vision_overlay_loads_it_empty() {
    let pack = TempPack::new("no-vision", &[("Server/VisionLevel.json", None)]);

    let resources = pack.load_areas(&[Area::Scene]).unwrap();

    assert!(resources.scene().vision.is_empty());
}

#[test]
fn a_pack_without_the_drop_overlays_loads_them_empty() {
    let pack = TempPack::new(
        "no-drops",
        &[
            ("Server/DropTable.json", None),
            ("Server/DropSubTable.json", None),
            ("Server/ChestDrop.json", None),
            ("Server/MonsterDropTag.json", None),
            ("Server/DropSubfield.json", None),
            ("Server/EntityDropSubfield.json", None),
        ],
    );

    let resources = pack.load_areas(&[Area::Drop]).unwrap();

    assert!(resources.drops().drops.is_empty());
    assert!(resources.drops().chest_drops.is_empty());
    assert!(resources.drops().chest_drop_fixes.is_empty());
    assert!(resources.drops().monster_drop_tags.is_empty());
    assert!(resources.drops().subfields.is_empty());
}

#[test]
fn a_pack_without_gadget_configs_loads_them_empty() {
    let pack = TempPack::new(
        "no-gadget-configs",
        &[("BinOutput/Gadget/ConfigGadget_Fixture.json", None)],
    );

    let resources = pack.load_areas(&[Area::Gadget]).unwrap();

    assert!(resources.gadget().configs.is_empty());
    assert_eq!(resources.gadget().props.len(), 1);
}

#[test]
fn a_pack_without_the_quest_accept_overlay_loads_quests_without_accept_data() {
    let pack = TempPack::new("no-accept", &[("Server/QuestAccept.json", None)]);

    let resources = pack.load_areas(&[Area::Quest]).unwrap();

    let quest = resources.quest();
    assert_eq!(quest.subs.len(), 3);
    assert!(quest.subs.iter().all(|sub| sub.accept.is_none()));
    assert!(quest.post_quests(QuestId(90101)).is_empty());
}

#[test]
fn a_pack_without_the_daily_attendance_config_loads_the_defaults() {
    let pack = TempPack::new("no-attendance", &[]);

    let resources = pack.load_areas(&[Area::Quest]).unwrap();

    let config = resources.quest().daily.attendance;
    assert_eq!(config, DailyAttendanceConfig::default());
}

#[test]
fn a_pack_without_the_daily_task_pool_loads_it_empty() {
    let pack = TempPack::new("no-daily-pool", &[("Server/DailyTaskPool.json", None)]);

    let resources = pack.load_areas(&[Area::Quest]).unwrap();

    assert!(resources.quest().daily.pool.is_empty());
}

#[test]
fn a_pack_without_group_var_writers_loads_them_empty() {
    let pack = TempPack::new("no-group-var-writer", &[]);

    let resources = pack.load_areas(&[Area::Quest]).unwrap();

    assert!(resources.quest().group_var_writers.is_empty());
}

#[test]
fn group_var_writers_load_by_group() {
    let rows = r#"[
        {"groupId": 610301006, "event": "gadget_state", "configId": 6001, "param": 201,
         "varId": 7006702, "op": "set", "value": 1},
        {"groupId": 133604092, "event": "monster_die", "configId": 92001, "param": 0,
         "varId": 7609101, "op": "set", "value": 1},
        {"groupId": 251327003, "event": "gadget_state", "configId": 3021, "param": 201,
         "varId": 90700002, "op": "add", "value": 1}
    ]"#;
    let changes = [("Server/GroupQuestVarWriter.json", Some(rows))];
    let pack = TempPack::new("group-var-writer", &changes);

    let resources = pack.load_areas(&[Area::Quest]).unwrap();

    let writers = &resources.quest().group_var_writers;
    assert_eq!(writers.len(), 3);

    let added = &writers.get(GroupId(251327003))[0];
    assert_eq!((added.var_id, added.op), (90700002, GroupVarOp::Add));
    assert_eq!(writers.get(GroupId(133604092))[0].var_id, 7609101);
}

#[test]
fn a_group_var_writer_with_an_unknown_field_fails_the_load() {
    let rows = r#"[{"groupId": 1, "event": "group_load", "configId": 0, "param": 0,
        "varId": 2, "op": "set", "value": 1, "suite": 1}]"#;
    let changes = [("Server/GroupQuestVarWriter.json", Some(rows))];
    let pack = TempPack::new("group-var-writer-typo", &changes);

    let errors = pack.load_areas(&[Area::Quest]).unwrap_err();

    assert_eq!(errors.len(), 1);
    assert!(
        matches!(&errors[0], PackError::Json { path, .. } if path == "Server/GroupQuestVarWriter.json"),
        "{:?}",
        errors[0]
    );
}

#[test]
fn a_pack_without_the_daily_task_finish_execs_loads_them_empty() {
    let pack = TempPack::new(
        "no-daily-finish-exec",
        &[("Server/DailyTaskFinishExec.json", None)],
    );

    let resources = pack.load_areas(&[Area::Quest]).unwrap();

    assert!(resources.quest().daily.finish_execs.is_empty());
}

#[test]
fn a_daily_task_finish_exec_row_with_an_unknown_column_fails_the_load() {
    let rows = r#"[{"id": 9101, "cycleCount": 1, "weight": 30}]"#;
    let pack = TempPack::new(
        "bad-daily-finish-exec",
        &[("Server/DailyTaskFinishExec.json", Some(rows))],
    );

    let errors = pack.load_areas(&[Area::Quest]).unwrap_err();

    assert!(
        errors
            .iter()
            .any(|error| error.to_string().contains("DailyTaskFinishExec.json")),
        "{errors:?}"
    );
}

#[test]
fn a_daily_task_pool_row_with_an_unknown_column_fails_the_load() {
    let pool = r#"[{"id": 9101, "weight": 30, "poolId": 91}]"#;
    let pack = TempPack::new(
        "bad-daily-pool",
        &[("Server/DailyTaskPool.json", Some(pool))],
    );

    let errors = pack.load_areas(&[Area::Quest]).unwrap_err();

    assert!(
        errors
            .iter()
            .any(|error| error.to_string().contains("DailyTaskPool.json")),
        "{errors:?}"
    );
}

#[test]
fn the_daily_attendance_config_overrides_the_keys_it_names() {
    let overlay = r#"{"dailyMaxPoint": 2000, "resinPerStage": 40}"#;
    let changes = [("Server/DailyAttendanceConfig.json", Some(overlay))];
    let pack = TempPack::new("attendance", &changes);

    let resources = pack.load_areas(&[Area::Quest]).unwrap();

    let config = resources.quest().daily.attendance;
    let expected = DailyAttendanceConfig {
        daily_max_point: 2000,
        resin_per_stage: 40,
        ..DailyAttendanceConfig::default()
    };

    assert_eq!(config, expected);
}

#[test]
fn a_drop_id_in_both_overlays_fails_the_load() {
    let twice = r#"[{"id": 9000000, "randomType": 1, "dropVec": []}]"#;
    let pack = TempPack::new("drop-twice", &[("Server/DropSubTable.json", Some(twice))]);

    let errors = pack.load_areas(&[Area::Drop]).unwrap_err();

    assert_eq!(errors.len(), 1);
    assert!(
        matches!(errors[0], PackError::DuplicateKey { .. }),
        "{:?}",
        errors[0]
    );
}

#[test]
fn a_vision_overlay_with_a_typo_fails_the_load() {
    let typo = r#"[{"level": "VISION_LEVEL_NORMAL", "gridWidht": 25, "range": 75}]"#;
    let pack = TempPack::new("vision-typo", &[("Server/VisionLevel.json", Some(typo))]);

    let errors = pack.load_areas(&[Area::Scene]).unwrap_err();

    assert_eq!(errors.len(), 1);
    assert_eq!(error_path(&errors[0]), "Server/VisionLevel.json");
}

const GROUP_FURNITURE: &str = r#"[
    {"id": 376101, "specialFurnitureType": "GroupFurnitrue", "jsonName": "HomeworldGroup_0001"},
    {"id": 376102, "specialFurnitureType": "VirtualFurnitrue"},
    {"id": 376111, "specialFurnitureType": "GroupFurnitrue", "jsonName": "HomeworldGroup_0002"}]"#;

#[test]
fn home_group_configs_load_by_json_name_and_a_piece_without_a_file_has_none() {
    let group = r#"{"sceneGroupMap": {"2001": 420010001},
        "groupUnits": [{"furnitureID": 376102, "groupConfigID": 1001}]}"#;
    let pack = TempPack::new(
        "home-groups",
        &[
            (
                "ExcelBinOutput/HomeWorldFurnitureExcelConfigData.json",
                Some(GROUP_FURNITURE),
            ),
            (
                "Server/HomeworldGroup/HomeworldGroup_0001.json",
                Some(group),
            ),
        ],
    );

    let resources = pack.load_areas(&[Area::Home]).unwrap();

    let groups = &resources.home().furniture_groups;
    assert_eq!(groups.len(), 1);

    let config = &groups[&ItemId(376101)];
    assert_eq!(config.scene_groups[&SceneId(2001)], GroupId(420010001));
    assert_eq!(config.units[&ItemId(376102)], 1001);
    assert_eq!((config.radius, config.height), (None, None));
}

#[test]
fn a_home_group_config_with_a_typo_fails_the_load_naming_its_file() {
    let typo = r#"{"sceneGroupMap": {}, "groupUnit": []}"#;
    let pack = TempPack::new(
        "home-group-typo",
        &[
            (
                "ExcelBinOutput/HomeWorldFurnitureExcelConfigData.json",
                Some(GROUP_FURNITURE),
            ),
            ("Server/HomeworldGroup/HomeworldGroup_0002.json", Some(typo)),
        ],
    );

    let errors = pack.load_areas(&[Area::Home]).unwrap_err();

    assert_eq!(errors.len(), 1);
    assert_eq!(
        error_path(&errors[0]),
        "Server/HomeworldGroup/HomeworldGroup_0002.json"
    );
}

#[test]
fn day_execs_and_fleur_fair_sections_load_with_the_activity_area() {
    let activity = r#"[{"activityId": 2003, "activityType": "NEW_ACTIVITY_FLEUR_FAIR"}]"#;
    let execs = r#"[{"activityId": 2003, "openDay": 4,
        "type": "NEW_ACTIVITY_ACTION_FLEUR_FAIR_OPEN_DUNGEON_SECTION", "param": ["2"]}]"#;
    let sections = r#"[{"activityId": 2003, "id": 20032, "sectionId": 2,
        "energyGradeList": [100], "galleryWeights": [{"6003": 1}], "abilityGroups": [[13]]}]"#;
    let pack = TempPack::new(
        "day-execs",
        &[
            (
                "ExcelBinOutput/NewActivityExcelConfigData.json",
                Some(activity),
            ),
            ("Server/NewActivityExec.json", Some(execs)),
            (
                "ExcelBinOutput/FleurFairDungeonExcelConfigData.json",
                Some(sections),
            ),
        ],
    );

    let resources = pack.load_areas(&[Area::Activity]).unwrap();

    let activity = resources.activity();
    let exec = &activity.day_execs.get(2003)[0];
    assert_eq!(exec.open_day, 4);
    assert_eq!(exec.param, ["2"]);

    let section = activity.fleur_fair_dungeons.get(20032).unwrap();
    assert_eq!((section.section_id, section.ability_groups.len()), (2, 1));
}

#[test]
fn a_pack_without_the_cond_group_table_loads_it_empty() {
    let pack = TempPack::new(
        "no-cond-groups",
        &[("Server/NewActivityCondGroupExcelConfigData.json", None)],
    );

    let resources = pack.load_areas(&[Area::Activity]).unwrap();

    assert!(resources.activity().cond_groups.is_empty());
}

#[test]
fn a_cond_group_row_with_an_unknown_field_fails_the_load() {
    let groups = r#"[{"condGroupId": 504901, "condIds": [50490402], "defaultState": 1}]"#;
    let pack = TempPack::new(
        "bad-cond-groups",
        &[(
            "Server/NewActivityCondGroupExcelConfigData.json",
            Some(groups),
        )],
    );

    let errors = pack.load_areas(&[Area::Activity]).unwrap_err();

    assert_eq!(errors.len(), 1);
    assert_eq!(
        error_path(&errors[0]),
        "Server/NewActivityCondGroupExcelConfigData.json"
    );
}

fn assert_fixture_achievement_rows(resources: &ResourcePack) {
    let tables = resources.achievement();
    let achievement = tables.achievements.get(901).unwrap();
    assert_eq!((achievement.goal_id, achievement.progress), (1, 2));
    assert!(achievement.is_delete_watcher_after_finish);
    assert!(tables.achievements.get(902).unwrap().is_disuse);
    assert_eq!(tables.goals.get(0).unwrap().finish_reward_id, RewardId(0));
    assert_eq!(tables.goals.get(1).unwrap().finish_reward_id, RewardId(1));

    let seen = tables.animal_codex.get(902).unwrap();
    assert_eq!(seen.count_type, AnimalCodexCountType::Capture);
    assert!(seen.is_seen_active);

    assert_eq!(
        tables.weapon_codex.get(901).unwrap().weapon_id,
        ItemId(11101)
    );
    assert_eq!(
        tables.material_codex.get(901).unwrap().material_id,
        ItemId(901)
    );
    assert!(tables.quest_codex.get(901).unwrap().is_disuse);
    assert_eq!(tables.view_codex.get(901).unwrap().scene_id, SceneId(3));
    assert_eq!(tables.push_tips_codex.get(901).unwrap().push_tip_id, 91);
    assert!(tables.books_codex.get(902).unwrap().is_disuse);

    let set = tables.reliquary_codex.get(901).unwrap();
    assert_eq!((set.suit_id, set.level), (90001, 1));
}

fn assert_fixture_role_combat_rewards(role_combat: &RoleCombatTables) {
    let rewards = (
        role_combat.rewards.get((4, 10, 0)).unwrap().reward_id,
        role_combat.rewards.get((4, 10, 1)).unwrap().reward_id,
    );

    assert_eq!(rewards, (700174, 700175));

    let medal = role_combat.medal_rewards.get((2, 3)).unwrap().reward_id;
    let first_round = role_combat.one_off_rewards.get(1).unwrap().reward_id;
    let first_tarot = role_combat.one_off_tarot_rewards.get(1).unwrap().reward_id;
    assert_eq!(
        (medal, first_round, first_tarot),
        (705_001, 700_001, 700_015)
    );
}

fn assert_fixture_role_combat_events(role_combat: &RoleCombatTables) {
    let chance = role_combat.chances.get(3101).unwrap();
    assert!(chance.takes_one);
    let effect = role_combat
        .chance_effects
        .get(chance.effect_ids[0])
        .unwrap();
    assert_eq!(
        (effect.effect_type.as_str(), effect.params[0].as_str()),
        ("AFTER_SELECT_CARD_ADD_COIN", "20")
    );
}

fn assert_fixture_role_combat_blessings(role_combat: &RoleCombatTables) {
    let step = role_combat.build_tags.get(4).unwrap();
    assert_eq!((step.group, step.step, step.cost), (1, 4, 60));
    assert_eq!(
        (&step.build_ids[..], &step.needed_build_ids[..]),
        (&[5, 6][..], &[2][..])
    );

    let build = role_combat.builds.get(5).unwrap();
    let values = [
        ("SGV_RoleCombat_Blessing_Stream_Lv1_A".to_owned(), 0.0),
        ("SGV_RoleCombat_Blessing_Stream_Lv2_A_01".to_owned(), 1.0),
    ];
    assert_eq!(build.team_values, values);
    assert!(!build.strengthens_all);
}

fn assert_fixture_role_combat_rows(resources: &ResourcePack) {
    let role_combat = resources.role_combat();
    let schedule = role_combat.schedules.get(1).unwrap();
    let begin = LocalTime::parse("2030-01-01 04:00:00").unwrap();
    let end = LocalTime::parse("2030-02-01 03:59:59").unwrap();
    assert_eq!((schedule.begin_time, schedule.end_time), (begin, end));
    assert_eq!(schedule.difficulty_ids, [1, 2]);
    assert_eq!(schedule.avatar_config_id, 1);
    assert_eq!(role_combat.avatar_configs.get(1).unwrap().trial_ids, [1001]);

    assert_eq!((schedule.reward_group, schedule.medal_group), (4, 2));
    let config = role_combat.avatar_configs.get(1).unwrap();
    assert_eq!(config.opening_avatar_ids, [10000003]);
    assert_eq!(config.special_guest_ids, [10000002]);

    let difficulty = role_combat.difficulties.get(2).unwrap();
    assert_eq!(
        (difficulty.round_count, difficulty.alternate_count),
        (10, 22)
    );
    assert_eq!(
        (difficulty.opening_coin, difficulty.tarot_pool_id),
        (160, 10015)
    );
    assert_eq!((difficulty.fight_count, difficulty.event_count), (3, 2));
    assert_eq!(difficulty.build_groups, [1, 12, 18]);
    assert_eq!(difficulty.extra_alternate_levels, 2);

    let rule = role_combat.fight_rules.get(931).unwrap();
    assert_eq!(
        (rule.pool_id, rule.round, rule.monster_level),
        (2295, 1, 84)
    );
    assert_eq!(
        (rule.entries[0].tag_list[0], rule.entries[0].weight),
        (12, 9999)
    );

    let level = role_combat.levels.get(901).unwrap();
    assert_eq!((level.tag, level.level_type, level.coin), (12, 1, 80));
    assert_eq!(level.target_ids, [108]);

    assert_fixture_role_combat_rewards(role_combat);
    assert_fixture_role_combat_events(role_combat);
    assert_fixture_role_combat_blessings(role_combat);

    let fight = role_combat
        .fights
        .get((level.preview_id, level.level_type))
        .unwrap();
    assert_eq!(fight.waves[0][0].monster_id, MonsterId(21010101));
    let round = role_combat.rounds.get((2, 1, 0)).unwrap();
    assert_eq!(
        (round.dungeon_id, round.group_id),
        (DungeonId(149), GroupId(248001001))
    );

    let target = role_combat.targets.get(50).unwrap();
    assert_eq!(target.kind, "TRIGGER_ELEMENT_REACTION");
    assert_eq!(target.params, ["{1,3,10}", "20", "", ""]);
    assert_eq!(target.coin, 20);
}

/// The Theater's tables as the packs before Open Shen 0.1.9 hold them.
///
/// They have no act fights, and the client's own scrambled column names.
const OLDER_THEATER: [(&str, Option<&str>); 4] = [
    ("Server/RoleCombatLevelFight.json", None),
    ("Server/RoleCombatRound.json", None),
    (
        "ExcelBinOutput/RoleCombatRewardExcelConfigData.json",
        Some(
            r#"[{"CMCEJEONCPF": 1, "CHOCNFJGEBN": 1, "MNHJKDBNKKI": 700161},
                {"CMCEJEONCPF": 1, "CHOCNFJGEBN": 2, "MNHJKDBNKKI": 700162}]"#,
        ),
    ),
    (
        "ExcelBinOutput/RoleCombatFightRuleExcelConfigData.json",
        Some(r#"[{"GKGCNFBEHBM": 931}, {"GKGCNFBEHBM": 932}]"#),
    ),
];

#[test]
fn a_pack_from_before_the_theater_acts_loads_every_area_with_the_theater_closed() {
    let pack = TempPack::new("older-theater", &OLDER_THEATER);

    let resources = pack.load_areas(&Area::ALL).unwrap();

    let theater = resources.role_combat();
    assert!(theater.schedules.is_empty() && theater.rounds.is_empty());
}

#[test]
fn a_table_of_an_optional_mode_in_another_shape_closes_that_mode_alone() {
    let twice = r#"[{"renamed": 1}, {"id": 5}, {"id": 5}]"#;
    let misshapen = r#"[{"id": "five", "levelId": "five", "Id": "five"}]"#;
    let modes = [
        "ReliquaryOfferPurchase",
        "TrueIceResource",
        "DeshretObeliskArgument",
        "LocalLegend",
        "LocalLegendGroupReward",
        "CharMasterLevel",
        "CharMasterKey",
        "MarionetteTeaTimeQuest",
        "QuestEventArchive",
        "QuestScheduleEvent",
        "WidgetNewSeeker",
    ];

    for (index, table) in modes.into_iter().enumerate() {
        let path = format!("ExcelBinOutput/{table}ExcelConfigData.json");
        for (shape, rows) in [("twice", twice), ("misshapen", misshapen)] {
            let changes = [(path.as_str(), Some(rows))];
            let pack = TempPack::new(&format!("mode-{index}-{shape}"), &changes);

            let loaded = pack.load_areas(&Area::ALL);

            assert!(loaded.is_ok(), "{table} {shape}: {:?}", loaded.err());
        }
    }
}

#[test]
fn the_fixture_ley_line_overlays_load() {
    let resources = TempPack::new("ley-line-overlays", &[])
        .load_areas(&[Area::Activity])
        .unwrap();

    let ley_line = &resources.activity().ley_line;
    let fights: Vec<_> = ley_line
        .fights
        .iter()
        .map(|fight| fight.level_config_id)
        .collect();
    assert_eq!(fights, [1, 2]);

    let fight = ley_line.fights.get((1, 1, 1)).unwrap();
    assert_eq!(fight.dungeon_id, Some(DungeonId(20001)));
    assert_eq!(fight.monsters[0].monster_id, MonsterId(21010101));
    assert_eq!(fight.challenges[0].challenge_id, 2010);
    assert_eq!((fight.monsters[0].round, fight.challenges[0].round), (1, 2));
    assert_eq!(ley_line.fights.get((1, 1, 2)).unwrap().dungeon_id, None);

    let popular = &ley_line.popular_avatars.get(1).unwrap().avatar_ids;
    assert_eq!(popular, &[AvatarId(10000089), AvatarId(10000096)]);

    let drop = ley_line.reliquary_drops.get((1, 1)).unwrap();
    assert_eq!((drop.dungeon_id, drop.claims), (DungeonId(5205), 2));
    assert_eq!(drop.items[0].item_id, ItemId(81653));
}

#[test]
fn the_ley_line_overlays_are_optional() {
    let changes = [
        ("Server/LeyLineFight.json", None),
        ("Server/LeyLinePopularAvatar.json", None),
        ("Server/LeyLineReliquaryDrop.json", None),
    ];
    let pack = TempPack::new("no-ley-line-overlays", &changes);

    let resources = pack.load_areas(&[Area::Activity]).unwrap();

    let ley_line = &resources.activity().ley_line;
    assert!(ley_line.fights.is_empty());
    assert!(ley_line.popular_avatars.is_empty() && ley_line.reliquary_drops.is_empty());
}

#[test]
fn a_ley_line_overlay_with_a_repeated_key_or_an_unknown_field_fails_the_load() {
    let popular = r#"{"scheduleId": 1, "avatarIds": []}"#;
    let popular = format!("[{popular}, {popular}]");
    let drop = r#"[{"reliquaryId": 1, "dungeonId": 5205, "costType": 1, "claims": 2,
        "items": [], "rank": 5}]"#;
    let changes = [
        ("Server/LeyLinePopularAvatar.json", Some(popular.as_str())),
        ("Server/LeyLineReliquaryDrop.json", Some(drop)),
    ];
    let pack = TempPack::new("ley-line-overlay-errors", &changes);

    let errors = pack.load_areas(&[Area::Activity]).unwrap_err();

    let failed: Vec<_> = errors.iter().map(failed_file).collect();
    let expected = [
        ("duplicate", "Server/LeyLinePopularAvatar.json"),
        ("json", "Server/LeyLineReliquaryDrop.json"),
    ];
    assert_eq!(failed, expected, "{errors:?}");
}

fn failed_file(error: &PackError) -> (&'static str, &str) {
    match error {
        PackError::DuplicateKey { path, .. } => ("duplicate", path),
        PackError::Json { path, .. } => ("json", path),
        _ => ("other", ""),
    }
}

fn assert_fixture_tower_rows(resources: &ResourcePack) {
    let tower = resources.tower();
    let schedule = tower.schedules.get(1).unwrap();
    assert_eq!(schedule.entrance_floor_id, [901, 902]);
    assert_eq!(schedule.schedules.len(), 1);
    assert_eq!(
        schedule.schedules[0].open_time,
        LocalTime::parse("2030-01-01 04:00:00").unwrap()
    );
    assert_eq!(tower.floors.get(909).unwrap().team_num, 2);
    assert_eq!(tower.levels.get(9101).unwrap().level_group_id, 91);
    assert_eq!(
        tower.rewards.get((1, 1)).unwrap().reward_id_3_stars,
        RewardId(1)
    );
    assert_eq!(tower.buffs.get(1).unwrap().buff_id, 9001);
    assert_eq!(tower.skip_floors.get(11).unwrap().cur_level_index, 9);

    let pinned = tower.overrides.get(1).unwrap();
    assert_eq!(pinned.schedule_id, 1);
    assert_eq!(pinned.start, UnixMillis(1_925_006_400_000));
}

#[test]
fn a_tower_override_naming_an_unknown_schedule_fails_the_load() {
    let unknown = r#"[{"id": 1, "scheduleId": 7, "start": "2031-01-01T04:00:00Z",
        "end": "2031-02-01T04:00:00Z"}]"#;
    let backwards = r#"[{"id": 1, "scheduleId": 1, "start": "2031-02-01T04:00:00Z",
        "end": "2031-01-01T04:00:00Z"}]"#;

    for (name, overlay) in [("unknown", unknown), ("backwards", backwards)] {
        let changes = [("Server/TowerScheduleOverride.json", Some(overlay))];
        let pack = TempPack::new(&format!("tower-override-{name}"), &changes);

        let errors = pack.load_areas(&[Area::Tower]).unwrap_err();

        assert_eq!(errors.len(), 1, "{name}");
        assert!(
            matches!(&errors[0], PackError::Invalid { path, row: 0, .. }
                if path == "Server/TowerScheduleOverride.json"),
            "{name}: {:?}",
            errors[0]
        );
    }
}

#[test]
fn the_tower_override_is_optional() {
    let pack = TempPack::new(
        "no-tower-override",
        &[("Server/TowerScheduleOverride.json", None)],
    );

    let resources = pack.load_areas(&[Area::Tower]).unwrap();

    assert!(resources.tower().overrides.is_empty());
}

#[test]
fn the_challenge_count_table_is_optional() {
    let rows = r#"[{"challengeId": 202, "counts": [
        {"event": "GADGET_DIE", "param": 70220005, "paramIndex": 2}]}]"#;
    let absent = TempPack::new("no-challenge-counts", &[]);
    let present = TempPack::new(
        "challenge-counts",
        &[("Server/ChallengeCount.json", Some(rows))],
    );

    let without = absent.load_areas(&[Area::Dungeon]).unwrap();
    let with = present.load_areas(&[Area::Dungeon]).unwrap();

    assert!(without.dungeon().challenge_counts.is_empty());

    let row = with.dungeon().challenge_counts.get(202).unwrap();
    assert_eq!(row.counts[0].param, 70220005);
}

fn assert_fixture_player_rows(resources: &ResourcePack) {
    let avatar = resources.avatar();
    assert_eq!(
        avatar.player_levels.get(2).unwrap().reward_id,
        RewardId(200002)
    );
    assert_eq!(avatar.player_levels.get(2).unwrap().unlock_world_level, 1);
    assert_eq!(avatar.player_levels.get(3).unwrap().expedition_limit_add, 1);

    let opened = avatar.open_states.get(1).unwrap();
    assert!(opened.default_state && opened.cond.is_empty());

    let by_level = avatar.open_states.get(2).unwrap();
    assert!(by_level.allow_client_open);
    assert_eq!(by_level.cond.len(), 1);
    assert_eq!(by_level.cond[0].cond_type, OpenStateCondType::PlayerLevel);
    assert_eq!(
        avatar.level_locks.get(0).unwrap().player_level_upper_limit,
        2
    );
    assert_eq!(
        avatar.level_locks.get(2).unwrap().unlock_main_quest_id,
        MainQuestId(901)
    );
    assert_eq!(
        avatar.profile_pictures.get(1).unwrap().unlock_param,
        10000901
    );

    let overflow = avatar.overflow_transforms.get(ItemId(105)).unwrap();
    assert_eq!(overflow.transform_base_count, 2);
    assert_eq!(
        overflow.transform_results,
        [ItemCount { item: ItemId(205), count: 3 }]
    );

    assert!(avatar.hero_entities.contains(AvatarId(10000901)));
}

#[test]
fn the_pack_load_reads_the_path_hash_index_only_for_an_area_that_needs_it() {
    let config = ResourcesConfig { path: PathBuf::from(FIXTURE) };

    let monster = ResourcePack::load(&config, &[Area::Monster]).unwrap();
    let avatar = ResourcePack::load(&config, &[Area::Avatar]).unwrap();
    let gcg_and_item = ResourcePack::load(&config, &[Area::Gcg, Area::Item]).unwrap();

    assert_eq!(
        monster
            .path_hashes()
            .path(PathHash(2_499_878_023_253_964_449)),
        Some("BinOutput/Monster/ConfigMonster_Fixture.json")
    );
    assert_eq!(avatar.path_hashes().len(), 2);
    assert!(gcg_and_item.path_hashes().is_empty());
}

#[test]
fn a_missing_path_hash_index_fails_only_a_load_whose_areas_need_it() {
    let temp = TempPack::new("no-path-index", &[("Index/PathHash.json", None)]);

    let errors = temp.load_areas(&[Area::Item, Area::Monster]).unwrap_err();

    let paths: Vec<&str> = errors.iter().map(error_path).collect();
    assert_eq!(paths, ["Index/PathHash.json"]);

    assert!(temp.load_areas(&[Area::Gcg, Area::Item]).is_ok());
    assert!(temp.load_areas(&[]).is_ok());
}

#[test]
fn the_card_limit_overlay_loads_by_card_id_and_refuses_a_repeated_card() {
    let limits = r#"[{"cardId": 1101, "limit": 1}, {"cardId": 311101, "limit": 2}]"#;
    let repeated = r#"[{"cardId": 1101, "limit": 1}, {"cardId": 1101, "limit": 2}]"#;
    let good = TempPack::new(
        "card-limits",
        &[("Server/Gcg/CardLimit.json", Some(limits))],
    );
    let bad = TempPack::new(
        "card-limits-repeated",
        &[("Server/Gcg/CardLimit.json", Some(repeated))],
    );

    let resources = good.load_areas(&[Area::Gcg]).unwrap();
    let errors = bad.load_areas(&[Area::Gcg]).unwrap_err();

    let limit = resources.gcg().card_limits.get(311101).map(|row| row.limit);
    assert_eq!(limit, Some(2));
    assert_eq!(error_path(&errors[0]), "Server/Gcg/CardLimit.json");
}

#[test]
fn the_match_name_overlay_loads_its_names_and_a_pack_without_it_loads_none() {
    let names = r#"[{"isInternalServer": true, "name": "a"}, {"name": "b"}]"#;
    let named = TempPack::new("match-names", &[("Server/Gcg/MatchName.json", Some(names))]);
    let bare = TempPack::new("match-names-absent", &[]);

    let resources = named.load_areas(&[Area::Gcg]).unwrap();
    let bare = bare.load_areas(&[Area::Gcg]).unwrap();

    let read: Vec<_> = resources
        .gcg()
        .match_names
        .iter()
        .map(|row| (row.is_internal_server, row.name.as_str()))
        .collect();
    assert_eq!(read, [(true, "a"), (false, "b")]);

    assert!(bare.gcg().match_names.is_empty());
}

#[test]
fn the_home_wood_overlay_sets_its_woods_limit_and_the_rest_keep_the_seed() {
    let woods = r#"[{"woodId": 101301, "materialList": [[101001, 3, 1]]},
                    {"woodId": 101334, "materialList": [[101001, 3, 1]]}]"#;
    let overlay = r#"[{"woodId": 101301, "exchangeLimit": 40,
                       "refreshType": "HOME_WORLD_WOOD_REFRESH_WEEKLY"}]"#;
    let temp = TempPack::new(
        "home-wood",
        &[
            (
                "ExcelBinOutput/HomeWorldWoodExcelConfigData.json",
                Some(woods),
            ),
            ("Server/HomeWorldWood.json", Some(overlay)),
        ],
    );

    let resources = temp.load_areas(&[Area::Home]).unwrap();

    let limit = |id| {
        resources
            .home()
            .woods
            .get(ItemId(id))
            .map(|row| row.exchange_limit)
    };

    assert_eq!((limit(101301), limit(101334)), (Some(40), Some(50)));
}

#[test]
fn the_coop_point_end_overlay_gives_the_graph_its_end_quest_and_ending() {
    let overlay = r#"[{"id": 930101, "endQuestList": [93010101]},
                       {"id": 930102, "endMainCoop": [9301, 101]}]"#;
    let temp = TempPack::new(
        "coop-point-end",
        &[("Server/CoopPointEnd.json", Some(overlay))],
    );
    let without = TempPack::new("coop-point-end-without", &[]);

    let resources = temp.load_areas(&[Area::Quest]).unwrap();
    let bare = without.load_areas(&[Area::Quest]).unwrap();

    let coop = &resources.quest().coop;
    assert_eq!(coop.point_of_end_quest(QuestId(93010101)), Some(930101));
    assert_eq!(coop.end_point(9301, 101), Some(930102));
    assert_eq!(bare.quest().coop.end_point(9301, 101), None);
}

#[test]
fn the_quest_coop_point_overlay_gives_each_quest_its_points() {
    let overlay = r#"[{"subId": 93010101, "coopPointList": [930101, 930102]}]"#;
    let temp = TempPack::new(
        "quest-coop-point",
        &[("Server/QuestCoopPoint.json", Some(overlay))],
    );
    let without = TempPack::new("quest-coop-point-without", &[]);

    let resources = temp.load_areas(&[Area::Quest]).unwrap();
    let bare = without.load_areas(&[Area::Quest]).unwrap();

    let coop = &resources.quest().coop;
    assert_eq!(
        coop.quest_points.get(&QuestId(93010101)),
        Some(&vec![930101, 930102])
    );
    assert_eq!(coop.quests_of_point(930102), [QuestId(93010101)]);
    assert!(bare.quest().coop.quest_points.is_empty());
}

#[test]
fn errors_from_every_area_are_collected_before_failing() {
    let temp = TempPack::new(
        "every-area",
        &[
            (
                "ExcelBinOutput/AvatarExcelConfigData.json",
                Some("[{\"id\" 1}]"),
            ),
            ("ExcelBinOutput/WeaponCurveExcelConfigData.json", None),
            (
                "ExcelBinOutput/ConstValueExcelConfigData.json",
                Some(r#"[{"name": "A"}, {"name": "A"}]"#),
            ),
            ("BinOutput/Scene/Point/scene3_point.json", Some("{")),
            (
                "Index/Names/EN.json",
                Some(r#"[{"kind": "ITEM", "id": "x"}]"#),
            ),
            ("Index/Names/DE.json", Some("[")),
        ],
    );

    let errors = temp.load().unwrap_err();

    let paths: Vec<&str> = errors.iter().map(error_path).collect();
    assert_eq!(
        paths,
        [
            "ExcelBinOutput/AvatarExcelConfigData.json",
            "ExcelBinOutput/WeaponCurveExcelConfigData.json",
            "ExcelBinOutput/ConstValueExcelConfigData.json",
            "BinOutput/Scene/Point/scene3_point.json",
            "Index/Names/DE.json",
            "Index/Names/EN.json",
            "ExcelBinOutput/ConstValueExcelConfigData.json",
        ]
    );
}

#[test]
fn a_duplicate_row_key_reports_the_file_row_and_key() {
    let temp = TempPack::new(
        "duplicate",
        &[(
            "ExcelBinOutput/WeaponExcelConfigData.json",
            Some(r#"[{"id": 11901}, {"id": 11902}, {"id": 11901}]"#),
        )],
    );

    let errors = temp.load().unwrap_err();

    let messages: Vec<String> = errors.iter().map(ToString::to_string).collect();
    assert_eq!(
        messages,
        ["ExcelBinOutput/WeaponExcelConfigData.json: row 2: duplicate key ItemId(11901)"]
    );
}

#[test]
fn a_dangling_reference_does_not_fail_the_load() {
    let temp = TempPack::new(
        "dangling",
        &[(
            "ExcelBinOutput/AvatarExcelConfigData.json",
            Some(r#"[{"id": 10000901, "skillDepotId": 999, "initialWeapon": 11999}]"#),
        )],
    );

    let resources = temp.load().unwrap();

    let avatar = resources.avatar().avatars.get(AvatarId(10000901)).unwrap();
    assert!(
        !resources
            .avatar()
            .skill_depots
            .contains(avatar.skill_depot_id)
    );
    assert!(!resources.weapon().weapons.contains(avatar.initial_weapon));
}

/// `OPEN_SHEN_TEST_PACK` as a config.
///
/// Unset, the calling test passes without running.
fn real_pack() -> Option<ResourcesConfig> {
    let Some(path) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        let test = std::thread::current();
        let name = test.name().unwrap_or("?");
        eprintln!("{name}: skipped, OPEN_SHEN_TEST_PACK is unset");

        return None;
    };

    Some(ResourcesConfig { path: path.into() })
}

/// Picks the expected value for the pack's client, since each version adds rows.
fn by_client<T>(resources: &ResourcePack, v72: T, v73: T) -> T {
    match resources.codec().name {
        "v72" => v72,
        "v73" => v73,
        other => panic!("no expected rows for the {other} client"),
    }
}

#[test]
fn the_real_pack_loads_without_errors() {
    let Some(config) = real_pack() else {
        return;
    };

    let started = Instant::now();

    let pack = PackDir::open(&config).unwrap();
    let result = ResourcePack::load_from(&pack, &Area::ALL);

    println!("loaded in {:?}", started.elapsed());

    let started = Instant::now();
    let scripts = pack.read_scripts().unwrap();
    let bytes: usize = scripts.iter().map(|(_, source)| source.len()).sum();
    println!(
        "read {} scripts ({bytes} bytes) in {:?}",
        scripts.len(),
        started.elapsed()
    );

    let resources = match result {
        Ok(resources) => resources,
        Err(error) => panic!("{error}: {:#?}", error.0),
    };

    assert!(!resources.avatar().avatars.is_empty());
    assert!(!resources.avatar().player_levels.is_empty());
    assert!(!resources.weapon().weapons.is_empty());
    assert!(!resources.item().const_values.is_empty());
    assert!(!resources.item().materials.is_empty());
    assert!(!resources.item().reliquaries.is_empty());
    assert!(!resources.scene().scenes.is_empty());
    assert!(!resources.scene().points.is_empty());
    assert!(!resources.gcg().characters.is_empty());
    assert!(resources.names().has(Lang::En));
    assert_eq!(
        resources
            .path_hashes()
            .path(PathHash(15_882_421_641_119_660_365)),
        Some("BinOutput/Avatar/ConfigAvatar_Ayaka.json")
    );
    assert_eq!(
        resources
            .path_hashes()
            .path(PathHash(14_486_177_466_284_261_522)),
        Some("BinOutput/_unknown/14486177466284261522.json")
    );
    assert_eq!(
        resources
            .path_hashes()
            .path(PathHash(16_475_856_077_945_900_244)),
        Some("BinOutput/Quest/7022.json")
    );

    assert!(!scripts.is_empty());
}

#[test]
fn the_real_pack_marks_the_bartender_room_single_player() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Scene]).unwrap();

    let scenes = &resources.scene().scenes;
    let room = scenes.get(SceneId(1068)).unwrap();
    assert_eq!(room.mp_type, SceneMpType::SinglePlayerSingleMode);

    let teyvat = scenes.get(SceneId(3)).unwrap();
    assert_eq!(teyvat.mp_type, SceneMpType::Default);
}

#[test]
fn the_real_pack_lists_the_snezhnaya_area_ability_groups() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Scene]).unwrap();

    let row = resources
        .scene()
        .world_areas
        .iter()
        .find(|row| row.area_type == WorldAreaType::Level1 && row.area_id1 == 55)
        .unwrap();
    assert_eq!(row.scene_id, SceneId(3));
    assert!(!row.team_ability_group_list.is_empty());
    // The column is obfuscated in 7.2, so a renamed alias reads empty with no load error.
    assert!(!row.avatar_ability_group_list.is_empty());
}

#[test]
fn the_real_pack_names_the_player_train_and_every_station_trains_route_lines() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Gadget]).unwrap();

    let trains = &resources.gadget().snezhnaya_trains;
    assert_eq!(trains.player_train(), Some(GadgetId(73094085)));
    assert!(!trains.tracks.is_empty());
    for track in trains.tracks.iter() {
        let lines = trains.route_lines(track).unwrap();
        assert!(
            lines.iter().all(|line| !line.is_empty()),
            "track {}",
            track.id
        );
    }

    let station = trains.track_of(SceneId(3), GadgetId(73094006));
    assert_eq!(station.map(|track| track.speed), Some(16.0));

    let central = trains.station_on(SceneId(3), 371200072).unwrap();
    assert_eq!((central.id, central.siding), (3, 0));
    let parked = trains.station_on(SceneId(3), 371200115).unwrap();
    assert_eq!((parked.id, parked.siding), (5, 371200115));
}

#[test]
fn the_real_pack_dungeon_level_entity_configs_load_by_id() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Dungeon]).unwrap();

    let dungeon = resources.dungeon();
    let names = |id: u32| -> Vec<&str> {
        let rows = dungeon.level_entities.get(id);
        rows.iter()
            .map(|row| row.level_config_name.as_str())
            .collect()
    };

    assert_eq!(names(1), ["Level_Avatar_DefenseDown"]);
    // 7.2 hides the name's key on some rows.
    assert_eq!(names(2036), ["LevelBuff_TowerBuff_TestFor53_3"]);

    let weights = &dungeon.dungeons.get(DungeonId(2)).unwrap().level_config_map;
    assert_eq!(
        weights.keys().copied().collect::<Vec<_>>(),
        [1000, 1001, 1002]
    );
}

#[test]
fn the_real_pack_carries_3_4_strengthen_points() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Dungeon]).unwrap();

    let dungeon = resources.dungeon();
    // The 3.4 rows; server-only dungeons newer than 3.4 append to them.
    assert!(dungeon.strengthen_bases.len() >= 369);
    assert_eq!(dungeon.strengthen_points.len(), 620);

    let base = dungeon.strengthen_bases.get(DungeonId(103)).unwrap();
    assert_eq!(
        base.base_scores[0].strengthen_point_type,
        StrengthenPointType::Avatar
    );
    assert_eq!(base.base_scores[0].base_score, 55548);

    let point = dungeon.strengthen_point(StrengthenPointType::Talent, 0, 2);
    assert_eq!(point, 1605);
}

#[test]
fn the_real_pack_waypoint_and_domain_entrance_unlock_rewards_load() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Scene, Area::Dungeon]).unwrap();

    let rewards = &resources.scene().trans_point_rewards;
    assert!(!rewards.is_empty());

    let waypoint = rewards.get((SceneId(3), PointId(6))).unwrap();
    assert_eq!(waypoint.reward_id, RewardId(220310));

    let area_door = rewards.get((SceneId(3), PointId(241))).unwrap();
    assert_eq!(area_door.unlock_area_id_vec, [16]);
    assert!(area_door.group_id_vec.is_empty());

    let entrance = resources.dungeon().entries.get(1).unwrap();
    assert_eq!(entrance.reward_data_id, RewardId(220404));
}

#[test]
fn the_real_pack_offers_a_quick_challenge_of_thirteen_weekly_bosses_from_rank_40() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Dungeon]).unwrap();

    let entries = resources.dungeon().entries.iter();
    let ranks: Vec<u32> = entries
        .map(|row| row.quick_open_level)
        .filter(|rank| *rank != 0)
        .collect();
    assert_eq!(ranks, vec![40; by_client(&resources, 0, 13)]);
}

#[test]
fn the_real_pack_carries_the_pond_and_scene_point_fish_born_points() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Scene, Area::Home]).unwrap();

    let ponds = &resources.home().fishponds;
    assert_eq!(ponds[&ItemId(373601)].fish_born_pos_list.len(), 10);
    assert_eq!(ponds[&ItemId(373603)].fish_born_pos_list.len(), 10);

    let points = &resources.scene().fishpond_points;
    let sumeru = &points[&(SceneId(2006), 5)];
    assert_eq!(sumeru.max_fish_count, 5);
    assert_eq!(sumeru.fish_born_pos_list[0].rotation.y, 315.0);
    assert_eq!(points[&(SceneId(2005), 2)].fish_born_pos_list.len(), 5);
    assert_eq!(points.len(), 2);
}

#[test]
fn the_real_pack_carries_the_tank_fish_born_map() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Home]).unwrap();

    let tanks = &resources.home().fishtanks;
    let tank = &tanks[&ItemId(373602)];
    assert_eq!(tank.water_height, 3.2);
    assert_eq!(tank.fish_scale, 0.8);
    assert_eq!(tank.initial_pose, 201);

    let levels: Vec<u32> = tank.fish_born_pos_map.keys().copied().collect();
    assert_eq!(levels, [1, 2, 3]);
    assert_eq!(tank.fish_born_pos_map[&2][0].rotation.y, 180.0);
    assert!(tanks[&ItemId(373604)].fish_born_pos_map.is_empty());
}

#[test]
fn the_real_pack_names_the_stormterror_scenes_avatar_ability() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Scene, Area::Ability]).unwrap();

    let scene = resources.scene().scenes.get(SceneId(20020)).unwrap();
    assert_eq!(scene.level_entity_config, "Level_Dvalin_S00");

    let ability = resources.ability();
    let level = &ability.level_entities["Level_Dvalin_S00"];
    let names: Vec<&str> = level
        .avatar_abilities
        .iter()
        .map(|entry| entry.ability_name.as_str())
        .collect();
    assert_eq!(names, ["Dvalin_S01_AirGun"]);
    assert!(ability.configs.get("Dvalin_S01_AirGun").is_some());

    assert_eq!(level.abilities[0].ability_name, "Dvalin_S00_ResetSkyBox");

    let big_world = &ability.level_entities["Level_BigWorld"];
    assert_eq!(
        big_world.avatar_abilities[0].ability_name,
        "GrapplingHookSkill_Ability"
    );
}

#[test]
fn the_real_pack_names_the_first_mist_trial_scenes_team_ability() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Scene, Area::Ability]).unwrap();

    let scene = resources.scene().scenes.get(SceneId(47201)).unwrap();
    let ability = resources.ability();
    let level = &ability.level_entities[&scene.level_entity_config];
    let names: Vec<&str> = level
        .team_abilities
        .iter()
        .map(|entry| entry.ability_name.as_str())
        .collect();
    assert_eq!(names, ["ActivityAbility_MistTrialV3_Team_47201"]);
    assert!(ability.configs.get(names[0]).is_some());
}

#[test]
fn the_real_pack_keeps_the_cryo_mages_fail_branch_cicins_apart_from_her() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Ability]).unwrap();

    let ability = resources.ability();
    let config = ability
        .configs
        .get("Monster_Fatuus_Mage_Ice_SummonCicin")
        .unwrap();
    let mut alive_by_owner = Vec::new();
    for (_, site) in config.sites.iter() {
        if let Site::Action(action) = site
            && let ActionParams::Summon(summon) = &action.params
        {
            alive_by_owner.push(summon.alive_by_owner);
        }
    }

    alive_by_owner.sort_unstable();
    assert_eq!(alive_by_owner, [false, false, false, true, true, true]);
}

#[test]
fn the_real_pack_gives_the_stormterror_scene_the_two_travelers_alone() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Scene]).unwrap();

    let scenes = &resources.scene().scenes;
    let scene = scenes.get(SceneId(20020)).unwrap();
    let travelers = [AvatarId(10_000_005), AvatarId(10_000_007)];
    assert_eq!(scene.specified_avatar_list, travelers);
    assert_eq!(scene.max_specified_avatar_num, 1);

    let teyvat = scenes.get(SceneId(3)).unwrap();
    assert!(teyvat.specified_avatar_list.is_empty());
}

#[test]
fn the_real_pack_renames_the_wanderer_by_quest_303202() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Avatar]).unwrap();

    let avatar = resources.avatar();
    let wanderer = avatar.renames.get(1).unwrap();
    assert_eq!(wanderer.related_avatar_id, AvatarId(10_000_075));
    assert_eq!(wanderer.rename_quest_id.0, 303_202);
    assert_eq!(avatar.renames.get(3).unwrap().rename_quest_id.0, 0);
    assert!(avatar.is_inappropriate_name(1, "Venti"));
    assert!(!avatar.is_inappropriate_name(2, "Venti"));
}

#[test]
fn the_real_pack_names_the_little_one_by_quest_7500007() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Avatar]).unwrap();

    let little_one = resources.avatar().misc_renames.get(2).unwrap();
    assert_eq!(little_one.rename_quest_id.0, 7_500_007);
}

#[test]
fn the_real_pack_checks_19182_against_15_with_one_bonus() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Quest]).unwrap();

    let quest = resources.quest();
    let check = quest.checks.get(1005).unwrap();
    assert_eq!(check.parent_quest_id.0, 19182);
    assert_eq!((check.target_point, check.dice_faces), (15, 20));

    let bonus = quest.check_bonuses.get(check.bonus_list[0]).unwrap();
    assert_eq!((bonus.point, bonus.cond_list.len()), (5, 1));
}

#[test]
fn the_real_pack_ability_tables_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let started = Instant::now();

    let resources = ResourcePack::load(&config, &[Area::Ability]).unwrap();

    println!("ability area loaded in {:?}", started.elapsed());

    let ability = resources.ability();
    assert_eq!(ability.configs.len(), by_client(&resources, 30_297, 30_790));

    let shield = ability
        .configs
        .get("Avatar_DefaultAbility_VisionReplaceDieInvincible")
        .unwrap();
    assert_eq!(shield.hash, AbilityHash(2_306_062_007));

    let girl = &ability.entities["BinOutput/Avatar/ConfigAvatar_PlayerGirl.json"];
    let names: Vec<&str> = girl
        .abilities
        .iter()
        .map(|entry| entry.ability_name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "Avatar_Girl_Sword_PlayerGirl_AniEvent_Camera",
            "Avatar_PlayerGirl_NormalAttack_DamageHandler",
            "Avatar_Player_FlyingBomber",
            "Avatar_Player_CamCtrl",
            "Avatar_PlayerGirl_FallingAnthem"
        ]
    );

    let defaults = &ability.defaults;
    assert_eq!(defaults.default_avatar_abilities.len(), 13);
    assert_eq!(defaults.default_mp_level_abilities.len(), 3);
    assert_eq!(defaults.level_element_abilities.len(), 49);
    assert_eq!(defaults.evaluate_global_value_abilities.len(), 12);
    assert_eq!(
        defaults.evaluate_global_value_abilities[0],
        "ElementAbility_OverGrow_Mushroom"
    );
    assert_eq!(defaults.level_default_abilities.len(), 10);
    assert_eq!(defaults.level_item_abilities.len(), 3);
    assert_eq!(defaults.level_sbuff_abilities.len(), 57);
    assert_eq!(defaults.monster_elite_ability_name, "MonsterEliteAbility");
    assert_eq!(
        defaults.non_humanoid_move_abilities.as_deref(),
        Some(&["Unique_AbilityCrash".to_owned()][..])
    );
    assert_eq!(defaults.default_team_abilities.len(), 6);
    assert!(
        defaults
            .default_team_abilities
            .iter()
            .all(|name| name.starts_with("TeamAbility_"))
    );

    let hili = &ability.entities["BinOutput/Monster/ConfigMonster_Hili_None_01.json"];
    assert_eq!(hili.abilities.len(), 37);
    assert!(hili.abilities[0].light_weight_remove);
    assert!(!hili.combat.property.is_lock_hp);

    let slime = &ability.entities["BinOutput/Monster/ConfigMonster_Abyss_Ice_01_SlimeBallV2.json"];
    assert!(slime.combat.property.is_lock_hp);

    let mitya = &ability.gadgets["Avatar_Mitya_ElementalBurst_Gadget"];
    assert_eq!(
        mitya.combat.property,
        CombatProperty { is_lock_hp: true, is_invincible: true }
    );
    assert_eq!(ability.props.len(), 63);

    let crit = ability.props.get("Actor_CriticalDelta").unwrap();
    assert_eq!((crit.overall_min, crit.overall_max), (-3.0, 3.0));

    let warm_field = ability
        .configs
        .get("Avatar_Bennett_ElementalBurst_Gadget")
        .unwrap();
    let attack_up = warm_field
        .modifiers
        .iter()
        .find(|modifier| modifier.name == "UNIQUE_WarmField_AttackUp")
        .unwrap();
    assert!(attack_up.is_limited_properties);
    assert_eq!(attack_up.duration, Some(DynamicFloat::Const(2.1)));

    let ratio = [
        Token::Key(key_hash("AttackUpRatio")),
        Token::Key(key_hash("Bennett_WarmField_BaseAttack")),
        Token::Op(Op::Mul),
    ];
    assert_eq!(
        attack_up.properties,
        [(
            "Actor_AttackExtraDelta".to_owned(),
            DynamicFloat::Expr(Box::from(ratio))
        )]
    );

    let mut kinds: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut debt_limits = Vec::new();
    let mut total = 0;
    for config in ability.configs.iter() {
        for (_, site) in config.sites.iter() {
            total += 1;

            if let Site::Mixin(mixin) = site
                && let MixinParams::LimitHpDebts(limit) = &mixin.params
            {
                debt_limits.push(limit.clone());
            }

            let (name, invalid) = match site {
                Site::Action(action) if action.kind != ActionKind::Other => (
                    action.kind.type_name(),
                    action.params == ActionParams::Invalid,
                ),
                Site::Mixin(mixin) if mixin.kind != MixinKind::Other => {
                    (mixin.kind.type_name(), mixin.params == MixinParams::Invalid)
                }
                _ => continue,
            };

            let entry = kinds.entry(name.to_owned()).or_default();
            entry.0 += 1;
            entry.1 += usize::from(invalid);
        }
    }

    println!("{total} sites, server kinds (sites, invalid): {kinds:?}");
    assert_eq!(total, by_client(&resources, 383_718, 393_179));

    let expected = [
        ("AbsorbThrowGadgetMixin", (4, 0)),
        ("AbsorbThrowMixin", (2, 0)),
        ("AddClimateMeter", (36, 0)),
        ("AddHPDebts", (22, 0)),
        ("AddRegionalPlayVarValue", (20, 0)),
        ("AreaLevelOverrideMixin", (1, 0)),
        ("AttachAbilityStateResistance", (790, 0)),
        ("AttackByEnergy", (19, 0)),
        ("AvatarCombatMixin", (46, 0)),
        ("AvatarShareCDSkillStart", (52, 0)),
        ("AvatarSkillStart", (843, 0)),
        ("AvatarSteerByCameraMixin", (75, 0)),
        ("CallPlayerSnezhnayaTrain", (1, 0)),
        ("CaptureAnimalByAvatar", (2, 0)),
        ("ChangeAvatarByQuest", (9, 0)),
        ("ChangeEnviroWeather", (33, 0)),
        ("ChangeGadgetState", (2_114, 0)),
        ("ChangeMagnetPower", (4, 0)),
        ("ChangePhlogiston", (212, 0)),
        ("ChangePhlogistonMixin", (43, 0)),
        ("ChangeSnezhnayaFrigidVarMixin", (19, 0)),
        ("ChangeTag", (1_062, 0)),
        ("ClearShareCD", (3, 0)),
        ("ClampDamageReceivedMixin", (2, 0)),
        ("CopyGlobalValue", (2_094, 0)),
        ("CostStaminaMixin", (46, 0)),
        ("CreateGadget", (4_422, 0)),
        ("CreateMovingPlatform", (2, 0)),
        ("DamageByAttackValue", (1_652, 0)),
        ("DamseletteMoonPhaseAreaMixin", (1, 0)),
        ("DebugLog", (5_603, 0)),
        ("DebugMixin", (1, 0)),
        ("DeductStamina", (11, 0)),
        ("DrawPlaySyncMixin", (11, 0)),
        ("DropSubfield", (35, 0)),
        ("ElementShieldMixin", (249, 0)),
        ("EliteShieldMixin", (11, 0)),
        ("EquipAffixStart", (50, 0)),
        ("ExecuteGadgetLua", (963, 0)),
        ("FieldEntityCountChangeMixin", (80, 0)),
        ("ForceCancelAbsorbThrow", (1, 0)),
        ("ForceCancelAbsorbThrowGadget", (5, 0)),
        ("ForceCancelTeamAbsorbThrow", (1, 0)),
        ("GadgetReborn", (12, 0)),
        ("GenerateElemBall", (422, 0)),
        ("GetFightProperty", (299, 0)),
        ("GetTeamTotalMaxEnergyToOverridemap", (3, 0)),
        ("GlobalMainShieldMixin", (50, 0)),
        ("GlobalSubShieldMixin", (45, 0)),
        ("HealHP", (749, 0)),
        ("HumanDragonCollabPickPhlogistonBallMixin", (2, 0)),
        ("KillSelf", (5_409, 0)),
        ("KillServerGadget", (158, 0)),
        ("KillTrueIceGadget", (6, 0)),
        ("LevelBankAddStuff", (22, 0)),
        ("LevelBankClearZone", (13, 0)),
        ("LevelBankRemoveStuff", (23, 0)),
        ("LimitHpDebtsByTagMixin", (1, 0)),
        ("LoseHP", (534, 0)),
        ("LunarisLinkManagerMixin", (1, 0)),
        ("MixedMagnetMixin", (1, 0)),
        ("ManipulateDiveStamina", (4, 0)),
        ("ModifyAvatarSkillCD", (145, 0)),
        ("ModifyBeHitDamageMixin", (28, 0)),
        ("ModifyDamageCountMixin", (48, 0)),
        ("ModifyDamageMixin", (1_694, 0)),
        ("ModifySkillCDByModifierCountMixin", (3, 0)),
        ("MonsterDefendMixin", (68, 0)),
        ("MoveStateMixin", (1, 0)),
        ("OperateEntityMixin", (8, 0)),
        ("PartMoveMixin", (134, 0)),
        ("PluginMoveAbsorberGadgetMixin", (6, 0)),
        ("ReduceHPDebts", (1, 0)),
        ("RefreshCycleDropSubfield", (2, 0)),
        ("RemoveServerBuff", (40, 0)),
        ("RequestEscoffierFood", (1, 0)),
        ("ResistClimateMixin", (48, 0)),
        ("ResistSnezhnayaFrigidMixin", (16, 0)),
        ("ReviveAvatar", (14, 0)),
        ("ReviveDeadAvatar", (27, 0)),
        ("ReviveElemEnergy", (341, 0)),
        ("ReviveElemEnergyMixin", (16, 0)),
        ("ReviveStamina", (76, 0)),
        ("ScenePropSyncMixin", (31, 0)),
        ("ServerCreateGadgetOnKillMixin", (102, 0)),
        ("ServerFinishWatcherMixin", (115, 0)),
        ("ServerLuaCall", (3_074, 0)),
        ("ServerLuaTriggerEvent", (883, 0)),
        ("ServerMonsterLog", (743, 0)),
        ("ServerUpdateGlobalValueMixin", (692, 0)),
        ("SetCrashDamage", (1, 0)),
        ("SetCrystalShieldHpToOverrideMap", (4, 0)),
        ("SetGlobalValueByTargetDistance", (81, 0)),
        ("SetGlobalValueToOverrideMap", (1_884, 0)),
        ("SetGlobalValueV2", (15_029, 0)),
        ("SetLunarisLevel", (12, 0)),
        ("SetOvergrowDamgeToGlobalValue", (6, 0)),
        ("SetOverrideMapValue", (2_377, 0)),
        ("SetRandomOverrideMapValue", (425, 0)),
        ("SetRegionalPlayVarValue", (1, 0)),
        ("SetSystemValueToOverrideMap", (933, 0)),
        ("SetTeamFightPropertyToOverrideMapKey", (2, 0)),
        ("ShieldBarMixin", (236, 0)),
        ("SingleMagnetMixin", (114, 0)),
        ("SnezhnayaFrigidMixin", (1, 0)),
        ("SpectacleBuildRecreateGadget", (4, 0)),
        ("Summon", (265, 0)),
        ("SwitchHealToHPDebtsMixin", (2, 0)),
        ("TriggerAttackEvent", (6_913, 0)),
        ("TriggerAttackTargetMapEvent", (17, 0)),
        ("TriggerCreateGadgetToEquipPart", (24, 0)),
        ("TriggerDropEquipParts", (6, 0)),
        ("TriggerSingleMagnet", (1, 0)),
        ("TriggerThrowEquipPart", (18, 0)),
        ("UseItem", (4, 0)),
        ("VoxelRockIceExcavationMixin", (1, 0)),
    ];
    let grown: &[(&str, (usize, usize))] = by_client(&resources, &[], &V73_GROWN_KINDS);
    let expected: BTreeMap<String, (usize, usize)> = expected
        .into_iter()
        .chain(grown.iter().copied())
        .map(|(name, counts)| (name.to_owned(), counts))
        .collect();
    assert_eq!(kinds, expected);
    assert_eq!(reaction_damage_copies(ability), [ActionTarget::Applier; 2]);

    let arlecchino = LimitHpDebtsParams {
        max_hp_debt_ratio: Some(DynamicFloat::Key(key_hash("Max_Mark_HpDebts_Ratio"))),
        hp_debt_tags: vec!["Arlecchino_HpDebtsMark".to_owned()],
    };

    assert_eq!(debt_limits, [arlecchino]);

    assert_eq!(ability.level_suppress.len(), 601);
    assert_eq!(
        ability
            .level_suppress
            .get(0)
            .unwrap()
            .level_suppress_damage_co,
        1.0
    );

    let level_90 = ability.element_coeffs.get(90).unwrap();
    assert_eq!(level_90.element_level_co, 1202.8137);

    assert!(ability.element_coeffs.get(0).is_some());
    assert_eq!(ability.attenuations.damage("Hutao_ExtraAttack", 1), 0.0);
    assert_eq!(ability.reactions.by_attack_tag["BurningDamage"], "Burning");
    assert_eq!(ability.reactions.amplify["Melt"]["Fire"], 1.0);
}

/// The kinds whose site count 7.3 raised, at their 7.3 counts.
const V73_GROWN_KINDS: [(&str, (usize, usize)); 45] = [
    ("AttachAbilityStateResistance", (800, 0)),
    ("AvatarCombatMixin", (47, 0)),
    ("AvatarSkillStart", (855, 0)),
    ("AvatarSteerByCameraMixin", (77, 0)),
    ("ChangeAvatarByQuest", (13, 0)),
    ("ChangeGadgetState", (2_127, 0)),
    ("ChangeTag", (1_104, 0)),
    ("CopyGlobalValue", (2_127, 0)),
    ("CostStaminaMixin", (47, 0)),
    ("CreateGadget", (4_550, 0)),
    ("DamageByAttackValue", (1_683, 0)),
    ("DebugLog", (5_646, 0)),
    ("ElementShieldMixin", (257, 0)),
    ("EquipAffixStart", (51, 0)),
    ("FieldEntityCountChangeMixin", (82, 0)),
    ("GenerateElemBall", (427, 0)),
    ("GetFightProperty", (305, 0)),
    ("GlobalMainShieldMixin", (51, 0)),
    ("GlobalSubShieldMixin", (46, 0)),
    ("HealHP", (763, 0)),
    ("KillSelf", (5_573, 0)),
    ("KillServerGadget", (161, 0)),
    ("LoseHP", (578, 0)),
    ("ModifyAvatarSkillCD", (150, 0)),
    ("ModifyDamageCountMixin", (50, 0)),
    ("ModifyDamageMixin", (1_715, 0)),
    ("MonsterDefendMixin", (69, 0)),
    ("PartMoveMixin", (139, 0)),
    ("ReviveDeadAvatar", (31, 0)),
    ("ReviveElemEnergy", (367, 0)),
    ("ReviveStamina", (78, 0)),
    ("ServerFinishWatcherMixin", (117, 0)),
    ("ServerLuaCall", (3_159, 0)),
    ("ServerLuaTriggerEvent", (914, 0)),
    ("ServerMonsterLog", (768, 0)),
    ("ServerUpdateGlobalValueMixin", (696, 0)),
    ("SetGlobalValueByTargetDistance", (87, 0)),
    ("SetGlobalValueToOverrideMap", (1_920, 0)),
    ("SetGlobalValueV2", (15_590, 0)),
    ("SetOverrideMapValue", (2_393, 0)),
    ("SetRandomOverrideMapValue", (442, 0)),
    ("SetSystemValueToOverrideMap", (950, 0)),
    ("Summon", (277, 0)),
    ("SwitchTrialPlayerElement", (24, 0)),
    ("TriggerAttackEvent", (7_089, 0)),
];

/// The source of each `CopyGlobalValue` into a reaction damage key, the only copies that run.
fn reaction_damage_copies(ability: &AbilityTables) -> Vec<ActionTarget> {
    let mut sources = Vec::new();
    for config in ability.configs.iter() {
        for (_, site) in config.sites.iter() {
            if let Site::Action(action) = site
                && let ActionParams::CopyGlobalValue(copy) = &action.params
                && copy.dst_key.ends_with(REACTION_DAMAGE_SUFFIX)
            {
                sources.push(copy.src_target);
            }
        }
    }

    sources
}

#[test]
fn the_real_pack_heal_tags_and_revive_switch_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Ability]).unwrap();

    let mut heal_tags: BTreeMap<String, usize> = BTreeMap::new();
    let mut tag_lists = Vec::new();
    let mut revive_others = Vec::new();
    for config in resources.ability().configs.iter() {
        for (_, site) in config.sites.iter() {
            let predicates = match site {
                Site::Action(action) => {
                    match &action.params {
                        ActionParams::HealHp(heal) if action.kind == ActionKind::HealHp => {
                            *heal_tags.entry(heal.heal_tag.clone()).or_default() += 1;
                        }
                        ActionParams::ReviveDead(revive)
                            if revive.is_revive_other_player_avatar =>
                        {
                            revive_others.push(revive.range);
                        }
                        _ => {}
                    }

                    &action.predicates
                }
                Site::Mixin(mixin) => &mixin.predicates,
            };

            heal_tag_lists(predicates, &mut tag_lists);
        }
    }

    println!("heal tags {heal_tags:?}, tag checks {tag_lists:?}");

    assert_eq!(revive_others, [40.0]);
    assert_eq!(heal_tags.get("Clorinde_ElementalArt_Heal"), Some(&2));

    tag_lists.sort();

    let expected = [
        "Arlecchino_ElementalBurst_Heal",
        "Charlotte_ElementalBurst_Heal",
        "Clorinde_ElementalArt_Heal",
        "Clorinde_ElementalArt_Heal",
    ]
    .map(|tag| vec![tag.to_owned()]);
    assert_eq!(tag_lists, expected);
    for list in &tag_lists {
        assert!(
            list.iter().all(|tag| heal_tags.contains_key(tag)),
            "{list:?}"
        );
    }
}

#[test]
fn every_state_change_of_the_real_pack_but_the_stove_s_names_the_mode_of_its_list() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Ability]).unwrap();

    let mut lists = 0;
    let mut without_mode = Vec::new();
    for config in resources.ability().configs.iter() {
        for (_, site) in config.sites.iter() {
            let Site::Action(action) = site else {
                continue;
            };
            let ActionParams::GadgetState(change) = &action.params else {
                continue;
            };
            if change.from_states.is_empty() {
                continue;
            }

            lists += 1;
            if change.from_states_mode == StateListMode::None {
                without_mode.push(config.name.clone());
            }
        }
    }

    assert!(lists > 0, "no state change lists its states");
    assert_eq!(without_mode.len(), 1, "{without_mode:?}");
    assert!(without_mode[0].contains("Campingstove"), "{without_mode:?}");
}

/// Every heal tag check's list in `predicates`, nested lists included.
fn heal_tag_lists(predicates: &[ConfigPredicate], lists: &mut Vec<Vec<String>>) {
    for predicate in predicates {
        match &predicate.params {
            PredicateParams::Nested(children) => heal_tag_lists(children, lists),
            PredicateParams::Names(names) if predicate.kind == PredicateKind::HealTag => {
                lists.push(names.clone());
            }
            _ => {}
        }
    }
}

#[test]
fn the_anemo_traveler_skill_sites_match_the_7_2_client_invokes() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Ability]).unwrap();

    let configs = &resources.ability().configs;
    let skill = configs.get("Avatar_Player_UziExplode").unwrap();
    let Some(Site::Action(tap)) = skill.sites.get(131_603) else {
        panic!("no action at 131603");
    };

    assert_eq!(tap.kind, ActionKind::AvatarSkillStart);

    let ActionParams::SkillStart(start) = &tap.params else {
        panic!("{:?}", tap.params);
    };

    assert_eq!(start.skill_id, 10_067);
    assert_eq!(start.cd_ratio, DynamicFloat::Const(1.0));

    let strike = configs.get("Avatar_Player_UziExplode_Strike_01").unwrap();
    let drop_ball = LocalId::ModifierAction { modifier: 0, config: 0, action: 1 };
    let Some(Site::Action(ball)) = strike.sites.get(drop_ball.encode()) else {
        panic!("no action at {drop_ball:?}");
    };

    let ActionParams::ElemBall(params) = &ball.params else {
        panic!("{:?}", ball.params);
    };

    assert_eq!((params.config_id, params.base_energy), (ItemId(2021), 6.0));
}

#[test]
fn the_arlecchino_bond_of_life_sites_match_the_7_2_client_invokes() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Ability]).unwrap();

    let configs = &resources.ability().configs;
    let debts = configs.get("Avatar_Arlecchino_HealToHpDebts").unwrap();
    let type_at = |local_id| match debts.sites.get(local_id) {
        Some(Site::Action(action)) => action.type_name.0.to_string(),
        other => panic!("{local_id}: {other:?}"),
    };

    assert_eq!(type_at(34_306), "SetOverrideMapValue");
    assert_eq!(type_at(165_378), "SetGlobalValueToOverrideMap");
}

#[test]
fn the_columbina_moon_timer_combat_exit_site_matches_the_7_2_client_invoke() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Ability]).unwrap();

    let skill = resources
        .ability()
        .configs
        .get("Avatar_Columbina_ElementalArt")
        .unwrap();
    let at = |config, action| LocalId::ModifierMixin { modifier: 7, mixin: 2, config, action };
    let type_at = |local_id: LocalId| match skill.sites.get(local_id.encode()) {
        Some(Site::Action(action)) => action.type_name.0.to_string(),
        Some(Site::Mixin(mixin)) => mixin.type_name.0.to_string(),
        other => panic!("{local_id:?}: {other:?}"),
    };

    assert_eq!(LocalId::decode(1084), Some(at(0, 0)));
    assert_eq!(LocalId::decode(4_228_156), Some(at(1, 2)));
    assert_eq!(type_at(at(0, 0)), "AvatarCombatMixin");
    assert_eq!(type_at(at(0, 1)), "SendEffectTrigger");
    assert_eq!(type_at(at(1, 2)), "SendEffectTrigger");
}

#[test]
fn the_hookwalker_hold_charge_lists_take_the_3_4_member_order() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Ability]).unwrap();

    let configs = &resources.ability().configs;
    let type_at = |ability: &str, modifier, config, action| {
        let local_id = LocalId::ModifierMixin { modifier, mixin: 1, config, action };
        match configs.get(ability).unwrap().sites.get(local_id.encode()) {
            Some(Site::Action(action)) => action.type_name.0.to_string(),
            other => panic!("{ability} {local_id:?}: {other:?}"),
        }
    };

    let free = "Vehicle_Natsaurus_Hookwalker_ElementalArt_Free";
    let held = "Vehicle_Natsaurus_Hookwalker_ElementalArt_01";
    assert_eq!(type_at(free, 3, 0, 1), "ApplyModifier");
    assert_eq!(type_at(held, 6, 0, 1), "SetGlobalValue");
    assert_eq!(type_at(held, 6, 4, 7), "RemoveUniqueModifier");
}

#[test]
fn the_waverider_repair_heal_site_matches_the_7_2_client_invoke() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Ability]).unwrap();

    let configs = &resources.ability().configs;
    let handler = configs
        .get("Vehicle_Skiff_Normal_ServerBuff_Handler")
        .unwrap();
    let Some(Site::Action(heal)) = handler.sites.get(32_827) else {
        panic!("no action at 32827");
    };

    assert_eq!(heal.kind, ActionKind::HealHp);

    let ActionParams::HealHp(params) = &heal.params else {
        panic!("{:?}", heal.params);
    };

    assert_eq!(
        params.amount_by_target_max_hp_ratio,
        DynamicFloat::Const(0.5)
    );
}

#[test]
fn the_real_pack_mains_with_several_spots_in_one_dungeon_count_their_progress() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Quest]).unwrap();

    let quest = resources.quest();
    for (main, var) in [(3022, 3022), (5028, 502_801), (7037, 703_703)] {
        assert_eq!(quest.progress_var(MainQuestId(main)), Some(var), "{main}");
    }
}

#[test]
fn the_real_pack_quest_rows_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Quest]).unwrap();

    let quest = resources.quest();
    assert_eq!(quest.mains.len(), by_client(&resources, 4543, 4572));
    assert_eq!(quest.subs.len(), by_client(&resources, 34249, 34553));
    assert_eq!(quest.chapters.len(), by_client(&resources, 436, 447));
    assert_eq!(quest.tribal_chapters.len(), 18);
    assert_eq!(
        quest.tribal_chapters.get(4).unwrap().chapter_id,
        ChapterId(2055)
    );
    assert_eq!(quest.global_vars.len(), by_client(&resources, 1510, 1534));
    assert_eq!(quest.global_vars.get(7006702).unwrap().groups, [610301006]);
    assert_eq!(quest.inference.pages.len(), 55);
    assert_eq!(quest.inference.words.len(), 296);
    assert_eq!(quest.inference.conclusions.len(), 55);
    assert_eq!(quest.talk.talks.len(), by_client(&resources, 45699, 46168));
    assert_eq!(quest.giving.givings.len(), 815);
    assert_eq!(quest.giving.groups.len(), 652);
    assert_eq!(quest.bargains.len(), 11);
    assert_eq!(quest.daily.tasks.len(), 692);
    assert_eq!(quest.daily.levels.len(), 12);
    assert_eq!(quest.daily.rewards.len(), 3);
    assert_eq!(
        quest.daily.city(1).unwrap().backup_vec,
        [10100, 10201, 10500, 10300]
    );
    assert_eq!(quest.daily.group_revise_level(8), 4);
    assert_eq!(quest.rand_task.tasks.len(), 34);
    assert_eq!(quest.coop.mains.len(), 19);
    assert_eq!(quest.coop.chapters.len(), 19);
    assert_eq!(quest.coop.points.len(), 415);
    assert_eq!(quest.coop.rewards.len(), 102);
    assert_eq!(quest.coop.configs.len(), 19);

    let hangout = &quest.coop.configs[&101401];
    assert_eq!(
        (hangout.default_confidence, hangout.save_points.len()),
        (5, 41)
    );
    assert_eq!(quest.personal_lines.len(), 49);
    assert_eq!(quest.res_collections.len(), by_client(&resources, 187, 189));
    assert_eq!(quest.anecdotes.len(), 161);
    assert!(quest.anecdotes.get(100001).is_some());
    assert_eq!(quest.anecdote_areas.len(), 8);
    assert_eq!(quest.mains_of_res_collection(1001).len(), 12);
    assert_eq!(quest.mains_of_res_collection(1001)[0], MainQuestId(306));

    let pre_open = quest.chapters.get(ChapterId(2009)).unwrap();
    assert_eq!(
        (pre_open.activity_id, pre_open.in_activity_need_player_level),
        (2005, 21)
    );

    let in_activity = quest.chapters.iter();
    assert_eq!(
        in_activity
            .filter(|chapter| chapter.in_activity_need_player_level > 0)
            .count(),
        5
    );

    let prioritised = quest.random_subs.iter();
    assert_eq!(
        prioritised
            .filter(|step| step.exclusive_npc_priority > 0)
            .count(),
        46
    );
    assert_eq!(
        quest.mains.get(MainQuestId(351)).unwrap().active_mode,
        PlayMode::Single
    );
    assert_eq!(quest.subs_of(MainQuestId(351))[0], QuestId(35104));

    let first = quest.subs.get(QuestId(35100)).unwrap();
    assert!(first.is_rewind);
    assert_eq!(
        first.finish_cond[0].kind,
        TypeName::Known(QuestContentType::FinishPlot)
    );
    assert_eq!(
        quest.chapter_begun_by(MainQuestId(363)),
        Some(ChapterId(1001))
    );
    assert_eq!(
        quest.chapter_ended_by(QuestId(31101)),
        Some(ChapterId(1001))
    );
    assert_the_seeded_quest_accept_rows(quest);
    assert_the_hand_written_statue_rows(quest);

    let format_minor = PackDir::open(&config).unwrap().manifest().format_minor;
    assert_the_seeded_gain_items(quest, format_minor);
}

fn assert_the_seeded_quest_accept_rows(quest: &QuestTables) {
    let accepted = quest.subs.iter().filter(|sub| sub.accept.is_some());
    assert!(accepted.count() >= 28_288);

    let accept = |id| quest.subs.get(QuestId(id)).unwrap().accept.as_ref();

    let first = accept(35104).unwrap();
    assert!(first.conds.is_empty());
    assert_eq!(
        first.begin_exec[0].kind,
        TypeName::Known(QuestExecType::SetIsGameTimeLocked)
    );
    assert_eq!(first.source, OverlaySource::FanSeed);

    let native = &accept(35101).unwrap().conds[0];
    assert_eq!(native.kind, TypeName::Known(QuestCondType::StateEqual));
    assert_eq!(native.params, [35100, 3, 0, 0, 0]);
    assert_eq!(accept(37003).unwrap().conds[0].params, [37005, 2, 0, 0, 0]);
    assert_eq!(accept(35102).unwrap().cond_comb, LogicType::Or);
    assert!(accept(4009047).is_none());

    let sub = |id| quest.subs.get(QuestId(id)).unwrap();
    assert_eq!(sub(35100).finish_cond_comb, LogicType::Or);
    assert_eq!(sub(37602).fail_cond_comb, LogicType::Or);
    assert_eq!(sub(35104).finish_cond_comb, LogicType::None);
}

/// Main 303's steps are the Statues of The Seven.
///
/// Each waits on Act I's first statue alone.
fn assert_the_hand_written_statue_rows(quest: &QuestTables) {
    let steps = quest.subs_of(MainQuestId(303));
    assert_eq!(steps.len(), 63);
    for &step in steps {
        let accept = quest.subs.get(step).unwrap().accept.as_ref().unwrap();
        let seen_in_game = [QuestId(30302), QuestId(30303)].contains(&step);
        let source = if seen_in_game {
            OverlaySource::Curated
        } else {
            OverlaySource::Inferred
        };

        assert_eq!(accept.source, source, "step {step}");
        assert_eq!(accept.cond_comb, LogicType::None);

        let [cond] = &accept.conds[..] else {
            panic!("step {step}: {:?}", accept.conds);
        };

        assert_eq!(cond.kind, TypeName::Known(QuestCondType::StateEqual));
        assert_eq!(cond.params, [35205, 3, 0, 0, 0], "step {step}");
    }
}

#[test]
fn the_real_pack_has_no_accept_cycle_the_fixture_does_not_list() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Quest]).unwrap();

    let known: Vec<BTreeSet<QuestId>> = ACCEPT_CYCLES
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| {
            line.split(' ')
                .map(|id| QuestId(id.parse().unwrap()))
                .collect()
        })
        .collect();
    let mut unlisted = Vec::new();
    for cycle in accept_cycle::cycles(resources.quest()) {
        let quests: BTreeSet<QuestId> = cycle.iter().map(|event| event.quest()).collect();
        if !known.iter().any(|line| quests.is_subset(line)) {
            let ids: Vec<String> = quests.iter().map(ToString::to_string).collect();
            unlisted.push(ids.join(" "));
        }
    }

    assert!(
        unlisted.is_empty(),
        "accept cycles missing from tests/fixtures/accept-cycles.txt:\n{}",
        unlisted.join("\n")
    );
}

/// Pack format 2.2 added `gainItems`.
///
/// 35402's Amber card is the one avatar among them.
fn assert_the_seeded_gain_items(quest: &QuestTables, format_minor: u32) {
    let gaining = quest.subs.iter().filter(|sub| !sub.gain_items.is_empty());
    if format_minor < 2 {
        assert_eq!(gaining.count(), 0);
        return;
    }

    assert!(gaining.count() >= 29);

    let amber = ItemCount { item: ItemId(1021), count: 1 };
    assert_eq!(quest.subs.get(QuestId(35402)).unwrap().gain_items, [amber]);
}

#[test]
fn the_real_pack_player_rows_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Avatar]).unwrap();

    let avatar = resources.avatar();
    assert_eq!(avatar.player_levels.len(), 60);
    assert_eq!(
        avatar.player_levels.get(59).unwrap().reward_id,
        RewardId(200059)
    );
    assert_eq!(avatar.player_levels.get(1).unwrap().reward_id, RewardId(0));

    let world_level_unlocks: Vec<(u32, u32)> = avatar
        .player_levels
        .iter()
        .filter(|row| row.unlock_world_level != 0)
        .map(|row| (row.level, row.unlock_world_level))
        .collect();
    assert_eq!(
        world_level_unlocks,
        [
            (20, 1),
            (25, 2),
            (30, 3),
            (35, 4),
            (40, 5),
            (45, 6),
            (50, 7),
            (55, 8),
            (58, 9)
        ]
    );

    let expedition_levels: Vec<u32> = avatar
        .player_levels
        .iter()
        .filter(|row| row.expedition_limit_add == 1)
        .map(|row| row.level)
        .collect();
    assert_eq!(expedition_levels, [26, 31, 36]);
    assert_eq!(avatar.open_states.len(), by_client(&resources, 710, 718));

    let with_conds = avatar.open_states.iter().filter(|row| !row.cond.is_empty());
    assert_eq!(with_conds.count(), by_client(&resources, 154, 155));

    assert!(avatar.open_states.get(3).unwrap().default_state);

    let quest_gated = avatar.open_states.get(31).unwrap();
    assert_eq!(quest_gated.cond.len(), 1);
    assert_eq!(quest_gated.cond[0].cond_type, OpenStateCondType::Quest);
    assert_eq!(quest_gated.cond[0].param, 2010001);

    assert!(avatar.open_states.get(1).unwrap().allow_client_open);
    assert_eq!(avatar.level_locks.len(), 10);
    assert_eq!(
        avatar.level_locks.get(0).unwrap().player_level_upper_limit,
        20
    );

    let world_level_7 = avatar.level_locks.get(7).unwrap();
    assert_eq!(world_level_7.player_level_upper_limit, 55);
    assert_eq!(world_level_7.unlock_player_level, 50);
    assert_eq!(world_level_7.unlock_main_quest_id, MainQuestId(25011));
    assert_eq!(
        avatar.profile_pictures.len(),
        by_client(&resources, 191, 193)
    );
    assert_eq!(
        avatar.profile_pictures.get(11).unwrap().unlock_param,
        200501
    );

    let mut unlock_types = BTreeMap::new();
    for row in avatar.profile_pictures.iter() {
        *unlock_types
            .entry(format!("{:?}", row.unlock_type))
            .or_insert(0) += 1;
    }

    let unlock_types: Vec<(&str, u32)> = unlock_types
        .iter()
        .map(|(kind, count)| (kind.as_str(), *count))
        .collect();
    assert_eq!(
        unlock_types,
        by_client(
            &resources,
            [
                ("ByAvatar", 126),
                ("ByCostume", 30),
                ("ByDefault", 2),
                ("ByItem", 3),
                ("ByParentQuest", 30)
            ],
            [
                ("ByAvatar", 128),
                ("ByCostume", 30),
                ("ByDefault", 2),
                ("ByItem", 3),
                ("ByParentQuest", 30)
            ]
        )
    );

    let overflow = avatar.overflow_transforms.get(ItemId(102)).unwrap();
    assert_eq!(overflow.transform_base_count, 1);
    assert_eq!(
        overflow.transform_results,
        [ItemCount { item: ItemId(202), count: 10 }]
    );

    let heroes: Vec<AvatarId> = avatar
        .hero_entities
        .iter()
        .map(|row| row.avatar_id)
        .collect();
    assert_eq!(heroes, [AvatarId(10000005), AvatarId(10000007)]);
}

#[test]
fn the_real_pack_level_layout_reads_its_area_levels() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Scene]).unwrap();

    let Some(teyvat) = resources.scene().level_layouts.get(&SceneId(3)) else {
        eprintln!("the pack has no scene 3 level layout");
        return;
    };

    assert_eq!(teyvat.area_level(Vec3::new(1800.0, 0.0, -1300.0)), Some(5));
    assert_eq!(teyvat.area_level(Vec3::new(1200.0, 0.0, -900.0)), Some(30));
}

#[test]
fn the_real_pack_scene_rows_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Scene]).unwrap();

    let scene = resources.scene();
    assert_eq!(scene.scenes.len(), by_client(&resources, 2431, 2488));
    assert_eq!(
        scene.scenes.get(SceneId(3)).unwrap().scene_type,
        SceneType::World
    );

    let unknown = scene
        .scenes
        .iter()
        .filter(|row| row.scene_type == SceneType::Unknown);
    assert_eq!(unknown.count(), by_client(&resources, 37, 40));

    let with_subtype = scene.scenes.iter().filter(|row| !row.subtype.is_empty());
    assert_eq!(with_subtype.count(), 36);
    assert_eq!(scene.world_areas.len(), 597);

    let mondstadt = scene.world_areas.get(1100).unwrap();
    assert_eq!(mondstadt.scene_id, SceneId(3));
    assert_eq!(mondstadt.area_type, WorldAreaType::Level1);
    assert_eq!(mondstadt.area_id1, 1);
    assert_eq!(scene.scene_tags.len(), by_client(&resources, 1236, 1253));

    let with_conds = scene.scene_tags.iter().filter(|row| !row.cond.is_empty());
    assert_eq!(with_conds.count(), 8);

    let skipping = scene.scene_tags.iter().filter(|row| row.is_skip_loading);
    assert_eq!(skipping.count(), by_client(&resources, 905, 920));

    assert!(scene.scene_tags.get(1179).unwrap().is_skip_loading);
    assert!(!scene.scene_tags.get(1101).unwrap().is_skip_loading);
    assert_eq!(
        scene.scene_tags.get(101).unwrap().cond[0].cond_type,
        "SCENE_TAG_COND_TYPE_SPECIFIC_ACTIVITY_OPEN"
    );
    assert_eq!(scene.level_tags.len(), 352);
    assert_eq!(scene.triggers.len(), 184);

    let fired = scene.trigger_id(SceneId(3), GroupId(133103904), "ENTER_REGION_904001");
    assert_eq!(fired, Some(1160));

    let level_tag = scene.level_tags.get(5).unwrap();
    assert_eq!(level_tag.scene_id, SceneId(9));
    assert_eq!(level_tag.add_scene_tag_id_list, [1021, 1026, 1082]);
    assert_eq!(level_tag.load_dynamic_group_list, [GroupId(199004045)]);
    assert_eq!(level_tag.level_tag_name, "2_8_BuDing_MDLY");
    assert_eq!(scene.level_tag_groups.len(), 54);

    let series = scene.level_tag_series(14).unwrap();
    assert_eq!((series.id, series.change_cd_s), (3, 5));
    assert_eq!(series.initial_level_tag_id_list, [14]);
    assert_eq!(series.level_tag_group_list.len(), 3);
    assert_eq!(series.level_tag_group_list[0].level_tag_id_list.len(), 10);
    assert_eq!(scene.level_tag_subgroup(39), Some((12, 0)));

    let cooldowns = scene.level_tag_groups.iter().map(|row| row.change_cd_s);
    assert_eq!(cooldowns.filter(|&cd| cd == 3).count(), 12);
    assert_eq!(scene.weathers.len(), by_client(&resources, 1961, 1981));

    let sunny = scene.weathers.get(1).unwrap();
    assert_eq!(sunny.weather_area_id, 1);
    assert_eq!(sunny.scene_id, SceneId(3));
    assert_eq!(sunny.gadget_id, GadgetId(70020001));
    assert_eq!(sunny.default_climate, "CLIMATE_SUNNY");
    assert!(sunny.is_default_valid);
    assert_eq!(sunny.priority, 100);
    assert!(sunny.is_use_default);

    let fixed = scene.weathers.iter().filter(|row| row.is_use_default);
    assert_eq!(fixed.count(), by_client(&resources, 1276, 1277));
    assert_eq!(scene.world_area_shapes.len(), by_client(&resources, 16, 20));

    let teyvat = &scene.world_area_shapes[&SceneId(3)];
    assert_eq!(teyvat.level1.len(), by_client(&resources, 49, 67));

    let area1 = &teyvat.level1[&1];
    assert_eq!(area1.road_points.len(), 74);
    assert!(area1.contains(Vec3::new(2500.0, 0.0, -1500.0)));
    // Inside area 1's bounding box, outside its polygon.
    assert!(!area1.contains(Vec3::new(2400.0, 0.0, -2550.0)));
    assert!(scene.world_area_shapes[&SceneId(1)].level1.is_empty());
    assert_eq!(scene.weather_areas.len(), 85);
    assert_eq!(scene.environment_zones.len(), 3);
    assert_eq!(scene.climate_areas.len(), 35);
    assert_eq!(scene.climate_areas[&SceneId(20114)].areas, [(1, 3)].into());
    assert_eq!(scene.climate_areas[&SceneId(3)].areas.len(), 15);
    assert_eq!(
        (scene.climate.length, scene.climate.threshold_ratio),
        (100.0, 1.0)
    );
    assert_eq!(
        (scene.climate.damping_ms, scene.climate.fade_speed),
        (1000, 5.0)
    );
    assert_eq!(scene.climate.speeds.len(), 11);
    assert_eq!(scene.climate.speeds[&9], 25.0);
    assert_eq!(scene.climate.debuffs.len(), 6);
    assert_eq!(scene.climate.area_buffs[&13], [300017]);

    let teyvat_zones = &scene.environment_zones[&SceneId(3)];
    let ambush = teyvat_zones
        .zones
        .iter()
        .filter(|zone| zone.zone_bits & ZONE_AMBUSH_MONSTER != 0);
    assert_eq!(ambush.count(), 10);

    let animals = teyvat_zones
        .zones
        .iter()
        .filter(|zone| zone.zone_bits & ZONE_ANIMAL != 0);
    assert_eq!(animals.count(), 366);

    // Zones 79 and 90 say areas 4 and 5; the 7.2 level-1 polygons around them are 3 and 9.
    let meadow = Vec3::new(2154.0, 282.0, -282.0);
    let beach = Vec3::new(434.0, 201.0, -343.0);
    assert!(teyvat.level1[&3].contains(meadow) && teyvat.level1[&9].contains(beach));

    let meadow = teyvat_zones.find(3, meadow, ZONE_ANIMAL).unwrap();
    assert_eq!(meadow.env_type, "ENVIRONMENT_BUTTERFLY");
    assert_eq!((meadow.animal_max_num, meadow.refresh_time_s), (2, 120));

    let crabs = teyvat_zones.find(9, beach, ZONE_ANIMAL).unwrap();
    assert_eq!(crabs.env_type, "ENVIRONMENT_CRAB");

    // The points the scene env animal checks stand on, `tp -358 202 -695 3` and
    // `tp -2785 199 -4618 3`, at least 40 m inside their zone and level-1 polygon.
    let butterflies = Vec3::new(-358.0, 202.0, -695.0);
    let inazuma_crabs = Vec3::new(-2785.0, 199.0, -4618.0);
    assert!(teyvat.level1[&7].contains(butterflies));
    assert!(teyvat.level1[&11].contains(inazuma_crabs));

    let found = teyvat_zones.find(7, butterflies, ZONE_ANIMAL).unwrap();
    assert_eq!(found.env_type, "ENVIRONMENT_BUTTERFLY");
    assert_eq!((found.animal_max_num, found.refresh_time_s), (5, 600));

    let found = teyvat_zones.find(11, inazuma_crabs, ZONE_ANIMAL).unwrap();
    assert_eq!(found.env_type, "ENVIRONMENT_CRAB_INAZUMA");

    let moved = teyvat_zones.zones.iter().filter(|zone| zone.area_id == 9);
    assert_eq!(
        moved
            .filter(|zone| zone.zone_bits & ZONE_ANIMAL != 0)
            .count(),
        33
    );

    let teyvat = &scene.weather_areas[&SceneId(3)];
    assert_eq!(teyvat.areas.len(), 348);

    let area1001 = &teyvat.areas[&1001];
    assert_eq!(area1001.polygon.road_points.len(), 9);
    assert!(!area1001.is_accurate_border);
    assert!(area1001.polygon.contains(Vec3::new(2600.0, 0.0, -1400.0)));

    let accurate = teyvat.areas.values().filter(|area| area.is_accurate_border);
    assert_eq!(accurate.count(), 151);

    let capped = scene.weathers.get(2007).unwrap();
    assert_eq!(
        (capped.weather_area_id, capped.max_height),
        (2007, Some(250.0))
    );
    assert_eq!(scene.weathers.get(2207).unwrap().max_height, None);
    assert_eq!(scene.point_arrays.len(), by_client(&resources, 1550, 2878));

    let seelie = scene.point_arrays.get(SceneId(3), 300200001).unwrap();
    assert!(!seelie.platform_point_list.is_empty());

    assert_eq!(scene.routes.len(), by_client(&resources, 11636, 14322));

    // The seelie route of group 131061695, which the region enter sets.
    let route = scene.routes.get(SceneId(3), 310600152).unwrap();
    assert_eq!(route.route_type, SceneRouteType::OneWay);
    assert_eq!(route.points.len(), 11);

    let stops: Vec<usize> = route
        .points
        .iter()
        .enumerate()
        .filter(|(_, point)| point.reach_stop)
        .map(|(index, _)| index)
        .collect();
    assert_eq!(stops, [2, 4, 6, 10]);

    assert!(route.points[10].has_reach_event);
    assert_eq!(route.points[0].target_velocity, 4.5);

    // In a block file the dump names only by hash.
    assert!(scene.routes.get(SceneId(3), 310600153).is_some());
}

#[test]
fn the_real_pack_gadget_rows_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Gadget]).unwrap();

    let gadget = resources.gadget();
    assert_eq!(gadget.gadgets.len(), by_client(&resources, 31682, 32646));
    assert_eq!(gadget.chains.len(), 11);
    assert!(gadget.chains.get(100005).unwrap().is_allow_lua_revise);
    assert_eq!(
        gadget.gadgets.get(GadgetId(70210101)).unwrap().gadget_type,
        "Chest"
    );
    assert_eq!(
        gadget.gadgets.get(GadgetId(70210101)).unwrap().json_name,
        "SearchPoint"
    );
    assert!(gadget.gadgets.get(GadgetId(40000003)).unwrap().has_move);

    let half_remote = gadget
        .gadgets
        .iter()
        .filter(|row| row.vision_level == "VISION_LEVEL_HALF_REMOTE");
    assert_eq!(half_remote.count(), 64);
    assert_eq!(gadget.gathers.len(), 763);

    let flower = gadget.gathers.get(1001).unwrap();
    assert_eq!(flower.gadget_id, GadgetId(70520001));
    assert!(flower.init_disable_interact);
    assert_eq!(flower.area_id, 998);
    assert_eq!(gadget.interacts.len(), 370);
    assert_eq!(
        gadget.interacts.get(1).unwrap().action_list[0].param,
        [201, 0]
    );
    assert_eq!(gadget.props.len(), by_client(&resources, 327, 341));

    let leaves = gadget.props.get(GadgetId(70220001)).unwrap();
    assert_eq!(
        (leaves.hp, leaves.hp_curve.as_str()),
        (1358.4, "GROW_CURVE_HP")
    );
    assert_eq!(gadget.curves.len(), 200);

    let level_1 = gadget.curves.get(1).unwrap().info("GROW_CURVE_HP").unwrap();
    assert_eq!(
        (level_1.arith.as_str(), level_1.value),
        ("ARITH_MULTI", 5.367859)
    );
    assert_eq!(gadget.configs.len(), by_client(&resources, 12396, 12958));

    let ore = gadget.gadgets.get(GadgetId(70520001)).unwrap();
    assert_eq!(ore.json_name, "SceneObj_Gather_Default_Ore");

    let ore = gadget.configs.property(&ore.json_name).unwrap();
    assert_eq!(ore.hp, 99999.0);
    assert!(!ore.is_lock_hp && !ore.use_creator_property);
}

#[test]
fn every_real_pack_monster_weapon_carries_an_attach_point() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Monster, Area::Gadget]).unwrap();

    let gadget = resources.gadget();
    let mut weapons: Vec<GadgetId> = resources
        .monster()
        .monsters
        .iter()
        .flat_map(|row| row.equips.iter().copied())
        .filter(|id| id.0 != 0)
        .collect();
    weapons.sort();
    weapons.dedup();
    assert_eq!(weapons.len(), by_client(&resources, 170, 171));

    let pointless: Vec<GadgetId> = weapons
        .into_iter()
        .filter(|id| {
            let row = gadget.gadgets.get(*id).unwrap();
            gadget.configs.attach_point(&row.json_name).is_none()
        })
        .collect();
    assert_eq!(pointless, []);
}

#[test]
fn the_real_pack_reads_poly_drops_widget_actives_and_first_meetings() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Monster, Area::Widget, Area::Npc]).unwrap();

    let monster = resources.monster();
    let activated = monster.poly_drop_tag(MonsterId(26090101), |_| Some(1.0));
    assert_eq!(activated, Some("异化蕈兽"));
    assert_eq!(
        monster.drop_tag_limits.get("异化蕈兽"),
        ItemLimitType::ELITE_MONSTER_DIE
    );

    let camera = resources.widget().active(ItemId(220063)).unwrap();
    assert!(camera.guest_can_activate);
    assert_eq!(camera.cities, BTreeSet::from([4]));
    assert_eq!(resources.widget().actives.len(), 8);

    let amber = resources.npc().npcs.get(NpcId(1002)).unwrap();
    assert_eq!(amber.first_met_id, 21);
}

#[test]
fn the_real_pack_story_dvalin_keeps_its_flat_bases_at_any_level() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Monster]).unwrap();

    let monster = resources.monster();
    let curveless: Vec<_> = monster
        .monsters
        .iter()
        .filter(|row| {
            row.prop_grow_curves
                .iter()
                .all(|grow| grow.grow_curve.is_empty())
        })
        .map(|row| row.id.0)
        .collect();
    assert_eq!(curveless, [29010101, 29010103]);

    let flat = Some(BaseProps { hp: 200.0, attack: 100.0, defense: 0.0 });
    assert_eq!(monster_base_props(monster, MonsterId(29010103), 10), flat);
    assert_eq!(monster_base_props(monster, MonsterId(29010103), 90), flat);
}

#[test]
fn every_real_pack_monster_has_base_props_at_the_world_levels() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Monster]).unwrap();
    let monster = resources.monster();
    let without: Vec<_> = monster
        .monsters
        .iter()
        .filter(|row| {
            [1, 68, 90]
                .map(|level| monster_base_props(monster, row.id, level))
                .contains(&None)
        })
        .map(|row| row.id.0)
        .collect();
    assert_eq!(without, [0; 0]);

    // The wigeon ally of the Oceanid grows on the gadgets' GROW_CURVE_DEFENDING.
    let ally = monster_base_props(monster, MonsterId(30050601), 90).unwrap();
    assert!(ally.hp > 2260.8, "{}", ally.hp);
}

#[test]
fn the_real_pack_finds_every_monsters_mp_prop_among_the_entity_multi_player_rows() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(
        &config,
        &[Area::Monster, Area::Npc, Area::Scene, Area::Dungeon],
    )
    .unwrap();

    let monster = resources.monster();
    assert_eq!(monster.multi_players.len(), 15);

    let unscaled: Vec<MonsterId> = monster
        .monsters
        .iter()
        .filter(|row| row.mp_prop_id != 0 && !monster.multi_players.contains(row.mp_prop_id))
        .map(|row| row.id)
        .collect();
    assert_eq!(unscaled, []);

    let centaur = monster.monsters.get(MonsterId(26140105)).unwrap();
    assert_eq!(centaur.mp_prop_id, 106);

    let percents: Vec<(FightProp, &[f32])> = monster
        .multi_players
        .get(106)
        .unwrap()
        .prop_per
        .iter()
        .map(|prop| (prop.prop_type, prop.prop_value.as_slice()))
        .collect();
    assert_eq!(
        percents,
        [
            (FightProp::HpMpPercent, &[0.7, 1.35, 1.95][..]),
            (FightProp::AttackMpPercent, &[0.15, 0.3, 0.45][..]),
        ]
    );
}

#[test]
fn the_real_pack_monster_rows_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(
        &config,
        &[Area::Monster, Area::Npc, Area::Scene, Area::Dungeon],
    )
    .unwrap();

    let monster = resources.monster();
    assert_eq!(monster.monsters.len(), by_client(&resources, 3518, 3574));

    let hili = monster.monsters.get(MonsterId(21010101)).unwrap();
    assert_eq!(hili.monster_name, "Hili_None_01");
    assert_eq!(hili.monster_type, "MONSTER_ORDINARY");
    assert_eq!(hili.kill_drop_id, DropId(22010010));
    assert_eq!(hili.hp_drops.len(), 1);
    assert_eq!(hili.describe_id, 10101);

    let slippie = monster.monsters.get(MonsterId(25010105)).unwrap();
    assert_eq!(slippie.equips, [GadgetId(50004025), GadgetId(0)]);
    assert_eq!(slippie.affix, [5152]);

    let with_level = monster
        .monsters
        .iter()
        .filter(|row| !row.vision_level.is_empty());
    assert_eq!(with_level.count(), by_client(&resources, 768, 811));
    assert_eq!(monster.curves.len(), 200);

    let describe = monster.describes.get(10101).unwrap();
    assert_eq!(
        (describe.title_id, describe.special_name_lab_id),
        (3001, 3001)
    );
    assert_eq!(monster.animal_describes.len(), 482);

    let eye_of_the_storm = monster.type_describe(MonsterId(20020101)).unwrap();
    assert_eq!(
        (
            eye_of_the_storm.title_id,
            eye_of_the_storm.special_name_lab_id
        ),
        (1201, 1201)
    );

    let lab = monster.special_names.get(1201);
    assert_eq!(lab.len(), 1);
    assert_eq!(lab[0].special_name_id, 2120101);

    let describe_id = |id| monster.creature_describe_id(MonsterId(id));
    assert_eq!(describe_id(28020307), Some(28020307));
    assert_eq!(describe_id(21010101), Some(10101));
    assert_eq!(monster.affixes.len(), by_client(&resources, 1795, 1801));
    assert_eq!(
        monster.affixes.get(1001).unwrap().ability_name,
        ["MonsterAffix_Bash"]
    );
    assert!(!monster.affixes.get(1001).unwrap().pre_add);
    assert!(monster.affixes.get(1006).unwrap().pre_add);
    assert_eq!(monster.env_animal_gathers.len(), 64);

    let lizard = monster
        .env_animal_gathers
        .get((AnimalEntity::Monster, 28010201))
        .unwrap();
    let tail = ItemCount { item: ItemId(100083), count: 1 };
    assert_eq!(lizard.gather_items, [tail]);

    let butterfly = (AnimalEntity::Gadget, 70590006);
    assert!(monster.env_animal_gathers.contains(butterfly));

    let excluded = &monster
        .env_animal_gathers
        .get(butterfly)
        .unwrap()
        .exclude_weathers;
    assert_eq!(excluded, "雨,雷雨,雪");
    assert_eq!(monster.env_animal_weights.len(), 15);
    assert_eq!(monster.captures.len(), 151);

    let crab_tags = monster.capture_tags(MonsterId(28030301));
    assert_eq!(
        crab_tags.into_iter().collect::<Vec<_>>(),
        [1001, 1002, 1003]
    );

    let tag_limit = |tag| {
        monster
            .capture_tag_configs
            .get(tag)
            .unwrap()
            .item_limit_type
    };

    assert_eq!(tag_limit(1001), ItemLimitType::CAPTURE_REWARD);
    assert_eq!(tag_limit(1003), ItemLimitType::CAPTURE_NONE_DROP);

    let grass = monster
        .env_animal_weights
        .iter()
        .find(|row| row.env_type == "ENVIRONMENT_GRASS")
        .unwrap();
    assert_eq!(grass.weights[0].animal_id, 70590008);
    assert_eq!(grass.weights[0].alive_hours.get(&18), Some(&24));
    assert_eq!(
        resources.npc().npcs.len(),
        by_client(&resources, 15494, 15696)
    );
    assert_eq!(resources.dungeon().challenges.len(), 963);

    let dungeon = resources.dungeon();
    assert_eq!(dungeon.dungeons.len(), by_client(&resources, 2426, 2478));
    assert_eq!(dungeon.passes.len(), by_client(&resources, 405, 407));

    let roster = dungeon.rosters.get(1).unwrap();
    assert_eq!((dungeon.rosters.len(), roster.roster_pool.len()), (1, 7));

    let fight = dungeon.dungeons.get(DungeonId(6)).unwrap();
    assert_eq!(fight.scene_id, SceneId(20007));
    assert_eq!(fight.involve_type, "INVOLVE_ONLY_SINGLE");
    assert_eq!(fight.revive_max_count, 5);
    assert_eq!(fight.settle_shows[0], "SETTLE_SHOW_TIME_COST");

    let dynamic = dungeon.dungeons.iter().filter(|row| row.is_dynamic_level);
    assert_eq!(dynamic.count(), by_client(&resources, 401, 415));

    let first_passes = dungeon
        .dungeons
        .iter()
        .filter(|row| row.first_pass_reward_preview_id.0 != 0);
    assert_eq!(first_passes.count(), 36);
    for theater in [149, 150, 151, 156] {
        let row = dungeon.dungeons.get(DungeonId(theater)).unwrap();
        assert_eq!(
            row.forbid_mp_type, "DUNGEON_FORBID_MP_ACTIVITY",
            "{theater}"
        );
    }

    assert_eq!(dungeon.entries.len(), by_client(&resources, 151, 153));

    let trials = dungeon
        .entries
        .iter()
        .filter(|row| row.entry_type == DungeonEntryRow::TRIAL);
    assert_eq!(trials.count(), by_client(&resources, 13, 14));

    let handbook = dungeon
        .entries
        .iter()
        .filter(|row| row.is_show_in_adv_handbook);
    assert_eq!(handbook.count(), by_client(&resources, 51, 53));

    let kill_type = dungeon.passes.get(4).unwrap();
    assert_eq!(
        kill_type.conds[0].cond_type,
        "DUNGEON_COND_KILL_TYPE_MONSTER"
    );
    assert_eq!(kill_type.conds[0].param, [2, 2, 0]);

    let world_levels = &resources.scene().world_levels;
    assert_eq!(world_levels.len(), 9);
    assert_eq!(world_levels.get(1).unwrap().monster_level, 26);
    assert_eq!(world_levels.get(9).unwrap().monster_level, 100);

    let refresh_policies = &resources.scene().refresh_policies;
    // 7.3's pack adds the two weekly ones of the Tsarist assignments.
    assert_eq!(refresh_policies.len(), by_client(&resources, 20, 22));

    let daily = refresh_policies.get(1002).unwrap();
    assert_eq!(
        (daily.refresh_type, &daily.time[..]),
        (RefreshType::Daily, &[14400][..])
    );
}

#[test]
fn the_real_pack_fetter_and_expedition_rows_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Avatar]).unwrap();

    let avatar = resources.avatar();
    assert_eq!(avatar.fetter_levels.len(), 10);
    assert_eq!(avatar.fetter_levels.get(10).unwrap().need_exp, 6325);

    let amber = avatar.fetter_cards.get(AvatarId(10000021));
    let card: Vec<_> = amber
        .iter()
        .map(|card| (card.fetter_level, card.reward_id))
        .collect();
    assert_eq!(card, [(10, RewardId(241001))]);
    assert_eq!(avatar.fetter_cards.len(), by_client(&resources, 126, 128));
    assert_eq!(
        avatar.fetters.len(),
        by_client(&resources, 9330 + 126 + 990 + 590 + 372, 11632)
    );

    let masters: Vec<AvatarId> = avatar
        .avatars
        .iter()
        .filter(|row| row.avatar_identity_type == AvatarIdentityType::Master)
        .map(|row| row.id)
        .collect();
    assert_eq!(masters, [AvatarId(10000005), AvatarId(10000007)]);
    assert_eq!(avatar.expeditions.len(), 48);

    let first = avatar.expeditions.get(101).unwrap();
    let point = first.open_condition_vec[1];
    assert_eq!(point.cond_type, ExpeditionOpenCondType::Point);
    assert_eq!((point.para, point.para2), (7, 3));
    assert_eq!(first.time_reward_vec.len(), 4);
    assert_eq!(first.time_reward_vec[0].reward_drop_id, DropId(205010100));
}

#[test]
fn the_real_pack_expeditions_pay_what_their_preview_shows() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Drop]).unwrap();
    let pack = PackDir::open(&config).unwrap();
    let read = |file: &str| -> Vec<serde_json::Value> {
        read_rows(&pack, file, Presence::Required).unwrap()
    };

    let previews = read("ExcelBinOutput/RewardPreviewExcelConfigData.json");
    let shown = |id: &serde_json::Value| {
        let preview = previews.iter().find(|row| row["id"] == *id).unwrap();
        preview_entries(preview)
    };

    let mut lengths = 0;
    let mut wrong = Vec::new();
    for expedition in read("ExcelBinOutput/ExpeditionDataExcelConfigData.json") {
        for reward in expedition["timeRewardVec"].as_array().unwrap() {
            let drop: DropId = serde_json::from_value(reward["rewardDropId"].clone()).unwrap();
            let row = resources.drops().drops.get(drop);
            let paid = row.filter(|row| row.random_type == EACH_ENTRY_ROLLS);
            lengths += 1;
            if paid.is_none_or(|row| row.entries != shown(&reward["rewardPreview"])) {
                wrong.push(drop);
            }
        }
    }

    assert_eq!(lengths, 48 * 4);
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// The drop entries that always pay what a reward preview shows.
fn preview_entries(preview: &serde_json::Value) -> Vec<DropEntry> {
    let slots = preview["previewItems"].as_array().unwrap();
    let filled = slots.iter().filter(|slot| slot.get("id").is_some());

    filled
        .map(|slot| DropEntry {
            id: serde_json::from_value(slot["id"].clone()).unwrap(),
            count: CountRange::parse(slot["count"].as_str().unwrap()).unwrap(),
            weight: 10000,
        })
        .collect()
}

#[test]
fn the_real_pack_card_change_rows_lead_with_each_avatar_s_constellation_item() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Avatar]).unwrap();

    let avatar = resources.avatar();
    if avatar.card_changes.is_empty() {
        return eprintln!("the pack has no Server/AvatarCardChange.json");
    }

    // 3.4's rows and 4.0's Baizhu.
    assert_eq!(avatar.card_changes.len(), 61);

    let constellation_item = |avatar_id| {
        let depot = avatar
            .skill_depots
            .get(avatar.avatars.get(avatar_id)?.skill_depot_id)?;
        let first = depot.talents.iter().find(|id| **id != 0)?;

        Some(avatar.talents.get(*first)?.main_cost_item_id)
    };

    for row in avatar.card_changes.iter() {
        // The travelers' default depots have no talents.
        let Some(item) = constellation_item(row.avatar_id) else {
            continue;
        };

        let first = row.repeat_award(1).unwrap()[0];
        assert_eq!((row.avatar_id, first.item), (row.avatar_id, item));
        assert_eq!(row.repeat_award(7).unwrap()[0].item, ItemId(221));
    }
}

#[test]
fn the_real_pack_avatar_rows_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Avatar]).unwrap();

    let avatar = resources.avatar();
    let five_star = avatar.avatars.iter().filter(|row| {
        matches!(
            row.quality_type,
            QualityType::Orange | QualityType::OrangeSp
        )
    });

    assert_eq!(five_star.count(), by_client(&resources, 89, 91));

    let extra_prop = avatar.extra_props.get(1001).unwrap();
    let extra_props: Vec<_> = extra_prop
        .extra_props
        .iter()
        .map(|prop| (prop.prop_type, prop.prop_value))
        .collect();
    assert_eq!(extra_props, [(FightProp::BaseAttack, 3.0)]);
    assert_eq!(extra_prop.max_count, 1);

    let replace = avatar.replace_costumes.get(AvatarId(10000021)).unwrap();
    assert_eq!(replace.replace_costume_id, 202101);

    let ayaka = avatar.avatars.get(AvatarId(10000002)).unwrap();
    assert_eq!(ayaka.quality_type, QualityType::Orange);
    assert_eq!(ayaka.charge_efficiency, 1.0);

    let model_hashes = [
        ayaka.prefab_path_hash,
        ayaka.prefab_path_remote_hash,
        ayaka.controller_path_hash,
        ayaka.controller_path_remote_hash,
    ];
    assert_eq!(
        model_hashes,
        [
            PathHash(1_787_006_895_397_287_563),
            PathHash(10_940_151_137_162_753_784),
            PathHash(1_451_633_198_469_743_150),
            PathHash(2_117_062_833_748_252_501),
        ]
    );
    assert_eq!(ayaka.avatar_promote_reward_level_list, [1, 3, 5]);
    assert_eq!(
        ayaka.avatar_promote_reward_id_list,
        [RewardId(900021), RewardId(900023), RewardId(900025)]
    );

    let ayaka_promotes = avatar.promotes.get(ayaka.avatar_promote_id);
    let caps: Vec<_> = ayaka_promotes
        .iter()
        .map(|row| row.unlock_max_level)
        .collect();
    assert_eq!(caps, [20, 40, 50, 60, 70, 80, 90]);

    let first = &ayaka_promotes[1];
    assert_eq!((first.scoin_cost, first.required_player_level), (20000, 15));

    let costs: Vec<_> = first
        .cost_items
        .iter()
        .map(|cost| (cost.item.0, cost.count))
        .collect();
    assert_eq!(costs, [(104161, 1), (101202, 3), (112044, 3)]);
    assert_eq!(avatar.levels.len(), 90);
    assert_eq!(avatar.levels.get(1).unwrap().exp, 1000);
    assert_eq!(avatar.levels.get(90).unwrap().exp, 613950);

    let traveller = avatar.avatars.get(AvatarId(10000005)).unwrap();
    assert_eq!(traveller.cand_skill_depot_ids.len(), 8);
    assert_eq!(traveller.cand_skill_depot_ids[3], SkillDepotId(504));
    assert_eq!(avatar.skill_depots.len(), by_client(&resources, 171, 173));

    let depot = avatar.skill_depots.get(SkillDepotId(201)).unwrap();
    assert_eq!(
        depot.skills,
        [SkillId(10024), SkillId(10018), SkillId(10013), SkillId(0)]
    );
    assert_eq!(depot.sub_skills.len(), 7);
    assert_eq!(depot.energy_skill, SkillId(10019));
    assert_eq!(depot.talents, [21, 22, 23, 24, 25, 26]);

    let opens: Vec<(u32, u32)> = depot
        .inherent_proud_skill_opens
        .iter()
        .map(|open| (open.proud_skill_group_id, open.need_avatar_promote_level))
        .collect();
    assert_eq!(opens, [(221, 1), (222, 4), (223, 0)]);
    assert_eq!(depot.leader_talent, 211);

    let third = avatar.open_configs.get("Ayaka_Constellation_3");
    let extra = TalentMixin::AddTalentExtraLevel {
        talent_type: TalentType::AvatarSkill,
        talent_index: 9,
        extra_level: 3,
    };

    assert_eq!(third, [extra]);

    let passive = TalentMixin::ModifySkillCd {
        skill_id: SkillId(10322),
        cd_delta: -1.0,
        cd_ratio: 0.0,
    };

    assert_eq!(
        avatar.open_configs.get("Bennett_PermanentSkill_1"),
        [passive]
    );
    assert_eq!(avatar.trace_effects.len(), 25);
    assert_eq!(avatar.weapon_skins.len(), 26);

    let skin = avatar.weapon_skins.get(310001).unwrap();
    assert_eq!(
        (skin.item_id, skin.weapon_type),
        (ItemId(341101), WeaponType::SwordOneHand)
    );

    let steps: Vec<_> = avatar
        .extra_levels
        .iter()
        .map(|row| (row.from_level, row.to_level, row.cost_items.clone()))
        .collect();
    let stella = |count| vec![ItemCount { item: ItemId(104300), count }];
    assert_eq!(steps, [(90, 95, stella(1)), (95, 100, stella(2))]);

    let jean_trace = avatar.trace_effects.get(ItemId(215001)).unwrap();
    assert_eq!(jean_trace.avatar_id, AvatarId(10000003));

    let opens: usize = avatar
        .skill_depots
        .iter()
        .map(|row| row.inherent_proud_skill_opens.len())
        .sum();
    assert_eq!(opens, by_client(&resources, 477, 485));

    let guide = avatar.training_guide.get(1).unwrap();
    assert_eq!(guide.max_plans, 4);

    let special: Vec<_> = avatar
        .skill_depots
        .iter()
        .flat_map(|row| &row.special_proud_skill_opens)
        .collect();
    assert_eq!(special.len(), 33);
    for open in special {
        let first = avatar
            .proud_skills
            .iter()
            .find(|row| row.proud_skill_group_id == open.proud_skill_group_id);
        assert!(first.is_some_and(ProudSkillRow::is_special), "{open:?}");
    }

    assert!(
        avatar
            .skill_depots
            .iter()
            .all(|row| row.extra_abilities.is_empty())
    );
    assert_eq!(
        avatar
            .skill_depots
            .get(SkillDepotId(504))
            .unwrap()
            .skill_depot_ability_group,
        "Avatar_Player_AbilityGroup_Boy_Wind"
    );

    let lumine = avatar.skill_depots.get(SkillDepotId(701)).unwrap();
    let group = avatar
        .ability_groups
        .get(&lumine.skill_depot_ability_group)
        .unwrap();
    let targets: Vec<_> = group
        .target_abilities
        .iter()
        .map(|ability| ability.ability_name.as_str())
        .collect();
    assert_eq!(targets, ["Avatar_PlayerGirl_ExtraAttack_Common"]);

    // The 7.2 client's 748 groups, plus any server-only ones the pack adds.
    assert!(avatar.ability_groups.len() >= 748);
    assert_eq!(
        avatar.skill_depots.get(SkillDepotId(10501)).unwrap().skills,
        [SkillId(30501), SkillId(30502), SkillId(0), SkillId(30506)]
    );
    assert_eq!(
        avatar
            .skills
            .get(SkillId(10018))
            .unwrap()
            .proud_skill_group_id,
        232
    );

    let burst = avatar.skills.get(SkillId(10019)).unwrap();
    assert_eq!(burst.cost_elem_type, ElementType::Ice);
    assert_eq!(burst.proud_skill_group_id, 239);
    assert_eq!(burst.cost_elem_val, 80.0);
    assert_eq!(burst.max_charge_num, 1);
    assert_eq!(burst.cd_time_s, 20.0);

    let cooling = avatar.skills.iter().filter(|row| row.cd_time_s > 0.0);
    assert_eq!(cooling.count(), by_client(&resources, 641, 647));

    let ignoring = avatar.skills.iter().filter(|row| row.ignore_cd_minus_ratio);
    assert_eq!(ignoring.count(), by_client(&resources, 324, 325));

    let slotted = avatar.skills.iter().filter(|row| row.cd_slot != 0);
    assert_eq!(slotted.count(), by_client(&resources, 29, 31));

    let shared: Vec<u32> = avatar
        .skills
        .iter()
        .map(|row| row.share_cd_id)
        .filter(|id| *id != 0)
        .collect();
    assert_eq!(shared.len(), 20);
    assert_eq!(
        avatar.skills.get(SkillId(20050)).unwrap().share_cd_id,
        20050
    );

    let with_element = avatar
        .skills
        .iter()
        .filter(|row| row.cost_elem_type != ElementType::None);
    assert_eq!(with_element.count(), by_client(&resources, 158, 161));
    assert_eq!(avatar.costumes.len(), by_client(&resources, 164, 166));
    assert_eq!(
        avatar.costumes.iter().filter(|row| row.is_default).count(),
        by_client(&resources, 134, 136)
    );

    let fruhling = avatar.costumes.get(200201).unwrap();
    assert_eq!(fruhling.character_id, AvatarId(10000002));
    assert_eq!(fruhling.item_id, ItemId(340010));

    assert!(avatar.costumes.get(200200).unwrap().is_default);

    let default_unlock: Vec<u32> = avatar
        .costumes
        .iter()
        .filter(|row| row.is_default_unlock)
        .map(|row| row.skin_id)
        .collect();
    assert_eq!(default_unlock, [200302, 202101, 204101, 204501]);
    assert_eq!(avatar.flycloaks.len(), 19);
    assert!(avatar.flycloaks.contains(140001) && avatar.flycloaks.contains(140019));
    assert_eq!(avatar.proud_skills.len(), by_client(&resources, 6371, 6469));

    let upgrade = avatar.proud_skills.get(23202).unwrap();
    assert_eq!((upgrade.proud_skill_group_id, upgrade.level), (232, 2));
    assert_eq!(upgrade.break_level, 2);
    assert_eq!(upgrade.coin_cost, 12500);
    assert_eq!(
        upgrade.cost_items,
        [
            ItemCount { item: ItemId(104323), count: 3 },
            ItemCount { item: ItemId(112044), count: 6 }
        ]
    );
    assert!(upgrade.add_props.is_empty());
    assert_eq!(upgrade.open_config, "Ayaka_SkillUpgrade_2");
    assert_eq!(upgrade.param_list[..2], [2.5714, 10.0]);

    let passive = avatar.proud_skills.get(252201).unwrap();
    assert_eq!(passive.add_props.len(), 1);
    assert_eq!(passive.add_props[0].prop_type, FightProp::WaterAddHurt);
    assert_eq!(passive.add_props[0].value, 0.2);
    assert_eq!(avatar.talents.len(), by_client(&resources, 774, 786));

    let talent = avatar.talents.get(22).unwrap();
    assert_eq!(talent.main_cost_item_id, ItemId(1102));
    assert_eq!(talent.main_cost_item_count, 1);
    assert_eq!(talent.prev_talent, 21);
    assert_eq!(talent.open_config, "Ayaka_Constellation_2");
    assert!(talent.add_props.is_empty());

    let anemo = avatar.talents.get(72).unwrap();
    assert_eq!(anemo.add_props.len(), 1);
    assert_eq!(anemo.add_props[0].prop_type, FightProp::ChargeEfficiency);
    assert_eq!(anemo.add_props[0].value, 0.16);
    assert_eq!(
        avatar.talents.get(21).unwrap().param_list[..3],
        [0.5, 0.3, 0.1]
    );
}

#[test]
fn the_real_pack_weapon_rows_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Weapon]).unwrap();

    let weapons = &resources.weapon().weapons;
    assert_eq!(
        weapons.iter().filter(|row| row.rank_level == 5).count(),
        by_client(&resources, 91, 93)
    );

    let dull = weapons.get(ItemId(11101)).unwrap();
    assert_eq!(dull.gadget_id, GadgetId(50011101));
    assert_eq!(dull.weapon_type, WeaponType::SwordOneHand);
    assert_eq!(dull.rank_level, 1);
    assert_eq!(dull.weapon_base_exp, 600);
    assert_eq!(dull.skill_affix, [0, 0]);
    assert!(dull.awaken_costs.is_empty());
    assert_eq!(dull.destroy_return_material, [ItemId(104011)]);
    assert_eq!(dull.destroy_return_material_count, [1]);

    let five_star = weapons.get(ItemId(11509)).unwrap();
    assert_eq!(five_star.gadget_id, GadgetId(50011509));
    assert_eq!(five_star.skill_affix, [111509, 0]);
    assert_eq!(five_star.awaken_costs, [2000, 4000, 8000, 16000]);
    assert_eq!(five_star.initial_lock_state, 1);
    assert_eq!(
        weapons.get(ItemId(11413)).unwrap().awaken_material,
        ItemId(200103)
    );
    assert_eq!(weapons.get(ItemId(11413)).unwrap().enhance_rule, 1);
    assert_eq!(dull.enhance_rule, 0);
    assert_eq!(
        weapons.iter().filter(|row| row.enhance_rule != 0).count(),
        by_client(&resources, 34, 35)
    );

    let levels = &resources.weapon().levels;
    assert_eq!(levels.len(), 90);
    assert_eq!(
        levels.get(1).unwrap().required_exps,
        [125, 175, 275, 400, 600]
    );

    let promotes = resources.weapon().promotes.get(11501);
    let first = promotes.iter().find(|row| row.promote_level == 1).unwrap();
    assert_eq!((first.coin_cost, first.unlock_max_level), (10000, 40));
    assert_eq!(first.required_player_level, 15);
    assert_eq!(first.cost_items.len(), 3);
}

#[test]
fn the_real_pack_destroy_rules_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Item, Area::Weapon]).unwrap();

    let returns = |rule: DestroyRule| rule == DestroyRule::ReturnMaterial;
    let item = resources.item();
    let materials = item
        .materials
        .iter()
        .filter(|row| returns(row.destroy_rule));
    assert_eq!(materials.count(), 526);
    assert!(
        item.materials
            .iter()
            .all(|row| row.destroy_return_material.is_empty())
    );

    let weapons = resources.weapon().weapons.iter();
    assert_eq!(weapons.filter(|row| returns(row.destroy_rule)).count(), 38);
    assert!(returns(
        resources
            .weapon()
            .weapons
            .get(ItemId(11101))
            .unwrap()
            .destroy_rule
    ));

    let relics = item.reliquaries.iter();
    assert_eq!(
        relics.filter(|row| returns(row.destroy_rule)).count(),
        by_client(&resources, 2525, 2545)
    );

    let relic = item.reliquaries.get(ItemId(51110)).unwrap();
    assert!(returns(relic.destroy_rule));
    assert_eq!(relic.destroy_return_material, [ItemId(202)]);
    assert_eq!(relic.destroy_return_material_count, [420]);
}

#[test]
fn the_real_pack_craft_rows_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Craft]).unwrap();

    let craft = resources.craft();
    let sweet_madame = craft.recipes.get(1003).unwrap();
    assert_eq!(sweet_madame.food_type, CookFoodType::Heal);
    assert_eq!(sweet_madame.quality_output_vec.len(), 3);
    assert_eq!(
        craft
            .recipes
            .iter()
            .filter(|row| row.is_default_unlocked)
            .count(),
        9
    );

    let bonus = craft.bonuses.get((AvatarId(10000021), 1004)).unwrap();
    assert_eq!(bonus.complex_param_vec, [10, 15, 20]);
    assert_eq!(craft.compounds.get(1001).unwrap().cost_time_secs, 60);

    let ore = craft.forges.get(11001).unwrap();
    assert_eq!(ore.forge_point, 400);
    assert_eq!(ore.result_item_id, ItemId(104011));
    assert_eq!(
        craft
            .forges
            .iter()
            .filter(|row| row.forge_point > 0)
            .count(),
        7
    );
    assert_eq!(craft.forge_updates.get(15).unwrap().forge_queue_num, 4);

    let convert = craft.combines.get(51001).unwrap();
    assert_eq!(convert.recipe_type, RecipeType::Convert);
    assert_eq!(convert.drop_id, DropId(22005000));

    // The seeded column: 3.4's own rows, then a post-3.4 row a formula item names.
    let formula_forges = craft
        .forges
        .iter()
        .filter(|row| row.unlock_method == Some(ForgeUnlockMethod::Formula));
    assert_eq!(formula_forges.count(), 43);
    for (id, method) in [
        (11001, ForgeUnlockMethod::None),
        (13011, ForgeUnlockMethod::Formula),
        (17001, ForgeUnlockMethod::Formula),
        (11006, ForgeUnlockMethod::None),
    ] {
        assert_eq!(
            craft.forges.get(id).unwrap().unlock_method,
            Some(method),
            "{id}"
        );
    }

    let quest = craft.combines.get(16003).unwrap();
    assert_eq!(quest.unlock_method, Some(CombineUnlockMethod::Quest));
    assert_eq!(quest.unlock_param, ["101210", "101215"]);
    for (id, method) in [
        (11001, CombineUnlockMethod::None),
        (22001, CombineUnlockMethod::Formula),
        (22038, CombineUnlockMethod::Formula),
        (16008, CombineUnlockMethod::None),
    ] {
        let row = craft.combines.get(id).unwrap();
        assert_eq!(row.unlock_method, Some(method), "{id}");
    }
}

#[test]
fn the_real_pack_seeds_the_3_4_strongbox_drops_and_the_known_7_2_ones() {
    let Some(config) = real_pack() else {
        return;
    };

    let seeded_7_2 = [
        15, 18, 19, 21, 23, 24, 30, 31, 32, 33, 35, 36, 37, 38, 39, 40,
    ];
    let seeded_drop = |id: u32| DropId(23100000 + 10 * (id - 1));

    let resources = ResourcePack::load(&config, &[Area::Craft, Area::Drop]).unwrap();

    let recipes = &resources.craft().reliquary_decomposes;
    assert_eq!(recipes.len(), by_client(&resources, 40, 42));
    if recipes.iter().all(|recipe| recipe.drop_id == DropId(0)) {
        eprintln!("skipped: the pack predates the seeded strongbox `dropId`");
        return;
    }

    for id in 1..=14 {
        let recipe = recipes.get(id).unwrap();
        assert_eq!(recipe.drop_id, seeded_drop(id), "{id}");
        assert!(resources.drops().drops.contains(recipe.drop_id), "{id}");
    }

    if recipes.get(15).unwrap().drop_id == DropId(0) {
        eprintln!("skipped: the pack predates the seeded 7.2 strongbox drops");
    } else {
        for id in seeded_7_2 {
            let recipe = recipes.get(id).unwrap();
            assert_eq!(recipe.drop_id, seeded_drop(id), "{id}");
            assert!(resources.drops().drops.contains(recipe.drop_id), "{id}");
        }
    }

    for id in (15..=40).filter(|id| !seeded_7_2.contains(id)) {
        assert_eq!(recipes.get(id).unwrap().drop_id, DropId(0), "{id}");
    }
}

#[test]
fn the_real_pack_item_rows_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Item, Area::Drop]).unwrap();

    let item = resources.item();
    assert_eq!(item.materials.len(), by_client(&resources, 10679, 10781));

    let virtual_rows = item
        .materials
        .iter()
        .filter(|row| row.item_type == ItemType::Virtual);
    assert_eq!(virtual_rows.count(), by_client(&resources, 134, 136));

    let on_gain = item.materials.iter().filter(|row| row.use_on_gain);
    assert_eq!(on_gain.count(), by_client(&resources, 3378, 3410));
    // Phlogiston (`ITEM_USE_ADD_PHLOGISTON`) and a codex book page are used on gain, ore is not.
    for (id, use_on_gain) in [(120961, true), (100178, true), (104013, false)] {
        let row = item.materials.get(ItemId(id)).unwrap();
        assert_eq!(row.use_on_gain, use_on_gain, "{id}");
    }

    let skins = item.materials.get(ItemId(341001)).unwrap();
    assert_eq!(skins.item_use[0].use_op, ItemUseOp::AddWeaponSkin);
    assert!(skins.item_use[0].use_param[0].starts_with("310001,320001,"));

    let ore = item.materials.get(ItemId(104013)).unwrap();
    assert_eq!(
        (ore.item_type, ore.stack_limit),
        (ItemType::Material, 99999)
    );

    let mora = item.materials.get(ItemId(202)).unwrap();
    assert_eq!(mora.item_type, ItemType::Virtual);
    assert_eq!(mora.gadget_id, GadgetId(70590011));

    let split = item.materials.iter().filter(|row| row.is_split_drop);
    assert_eq!(split.count(), 287);

    let auto_enter_bag = item
        .materials
        .iter()
        .filter(|row| row.auto_enter_bag == Some(true));
    assert_eq!(auto_enter_bag.count(), by_client(&resources, 1949, 2279));
    // The seeded column: a 3.4 food `autoPick` lacks enters the bag, a post-3.4 material does not.
    for (id, auto_enter_bag) in [
        (305, true),
        (108475, true),
        (110001, false),
        (101259, false),
    ] {
        let row = item.materials.get(ItemId(id)).unwrap();
        assert_eq!(row.auto_enter_bag, Some(auto_enter_bag), "{id}");
    }

    let stamina_food = item.materials.get(ItemId(108034)).unwrap();
    assert_eq!(stamina_food.item_use[0].use_op, ItemUseOp::AddCurStamina);
    assert_eq!(stamina_food.use_target, ItemUseTarget::CurTeam);
    assert_eq!(stamina_food.max_use_count, 1);
    assert_eq!((stamina_food.cd_group, stamina_food.cd_time_s), (98, 300));

    let use_level = item.materials.iter().filter(|row| row.use_level > 0);
    assert_eq!(use_level.count(), 10);

    let revive_dish = item.materials.get(ItemId(108005)).unwrap();
    let ops: Vec<_> = revive_dish
        .item_use
        .iter()
        .map(|item_use| item_use.use_op)
        .collect();
    assert_eq!(ops, [ItemUseOp::ReliveAvatar, ItemUseOp::AddServerBuff]);
    assert_eq!(item.buffs.len(), 309);

    let team = item
        .buffs
        .iter()
        .filter(|row| row.server_buff_type == ServerBuffType::Team);
    assert_eq!(team.count(), 233);

    let revive_buff = item.buffs.get(200102).unwrap();
    assert_eq!((revive_buff.time_s, revive_buff.group_id), (1.0, 20));

    let stacked = item
        .buffs
        .iter()
        .filter(|row| row.stack_type == BuffStackType::Stack);
    assert_eq!(stacked.count(), 37);
    assert_eq!(item.share_cds.len(), 28);

    let real_time = item.share_cds.iter().filter(|row| row.is_use_real_time);
    let real_time: Vec<u32> = real_time.map(|row| row.id).collect();
    assert_eq!(real_time, [20081]);
    assert_eq!(item.share_cds.get(20050).unwrap().max_charge_num, 2);

    let satiation = item.materials.iter();
    assert_eq!(
        satiation
            .filter(|row| !row.satiation_params.is_empty())
            .count(),
        by_client(&resources, 357, 362)
    );

    let fake = item.materials.get(ItemId(145)).unwrap();
    assert_eq!(fake.material_type, MaterialType::FakeAbsorbate);
    assert_eq!(
        item.const_values
            .u32("CONST_VALUE_DEFAULT_MATERIAL_GADGET_ID"),
        Some(70600065)
    );

    let heros_wit = item.materials.get(ItemId(104003)).unwrap();
    assert_eq!(heros_wit.material_type, MaterialType::ExpFruit);
    assert_eq!(heros_wit.item_use.len(), 1);
    assert_eq!(heros_wit.item_use[0].use_op, ItemUseOp::AddExp);
    assert_eq!(heros_wit.item_use[0].use_param[0], "20000");

    let name_card = item.materials.get(ItemId(210001)).unwrap();
    assert!(name_card.use_on_gain);
    assert_eq!(name_card.item_use[0].use_op, ItemUseOp::GainNameCard);

    let picture = item.materials.get(ItemId(320001)).unwrap();
    assert!(picture.use_on_gain);
    assert_eq!(picture.item_use[0].use_op, ItemUseOp::UnlockProfilePicture);
    assert_eq!(picture.item_use[0].use_param[0], "99999");

    let ring = item.reliquaries.get(ItemId(51110)).unwrap();
    assert_eq!(
        (ring.equip_type, ring.rank_level, ring.set_id),
        (EquipType::Ring, 1, 10001)
    );
    assert_eq!((ring.max_level, ring.base_conv_exp), (5, 420));
    assert_eq!(ring.add_prop_levels, [5, 9, 13, 17, 21]);

    let main_hp = item.reliquary_levels.get((5, 21)).unwrap();
    assert_eq!(main_hp.add_props[0].prop_type, FightProp::Hp);
    assert_eq!(main_hp.add_props[0].value, 4780.0);

    let set = item.reliquary_sets.get(10001).unwrap();
    assert_eq!(
        (set.set_need_num.as_slice(), set.equip_affix_id),
        ([2, 4].as_slice(), 210001)
    );

    let falcon = item.equip_affixes.get(1115010).unwrap();
    assert_eq!(falcon.add_props[0].prop_type, FightProp::AttackPercent);
    assert_eq!(falcon.add_props[0].value, 0.2);
    assert_eq!(item.reliquary_affixes.get(101021).unwrap().prop_value, 23.9);
    assert_eq!(item.reliquaries.len(), by_client(&resources, 4352, 4412));
    // A 5-star bracer of one set comes as a 3 and a 4 sub stat id.
    for (id, append_prop_num) in [(81543, 3), (81544, 4)] {
        let relic = item.reliquaries.get(ItemId(id)).unwrap();
        let depots = (relic.main_prop_depot_id, relic.append_prop_depot_id);
        assert_eq!(
            (depots, relic.append_prop_num),
            ((4000, 501), append_prop_num)
        );
    }

    assert_eq!(
        item.reliquaries.get(ItemId(20002)).unwrap().append_prop_num,
        0
    );
    assert_eq!(item.furniture.len(), by_client(&resources, 2541, 2577));
    assert_eq!(
        item.furniture.get(ItemId(369101)).unwrap().stack_limit,
        9999
    );

    let virtual_kinds = item
        .furniture
        .iter()
        .filter(|row| row.special_furniture_type == SpecialFurnitureType::Virtual)
        .count();
    assert_eq!(virtual_kinds, 46);

    let virtual_furniture = item.furniture.get(ItemId(376102)).unwrap();
    assert_eq!(
        (
            virtual_furniture.special_furniture_type,
            virtual_furniture.stack_limit
        ),
        (SpecialFurnitureType::Virtual, 0)
    );
    assert_eq!(item.reliquary_main_props.len(), 66);

    let hp_percent = item.reliquary_main_props.get(10002).unwrap();
    assert_eq!(
        (hp_percent.prop_depot_id, hp_percent.prop_type),
        (1000, FightProp::HpPercent)
    );
    assert_eq!(item.main_prop_guarantees.len(), 26);

    let recharge = item.main_prop_guarantees.get(10007).unwrap();
    assert_eq!(
        (
            recharge.main_prop_depot_id,
            recharge.guarantee_counts.clone()
        ),
        (1000, 50..=100)
    );
    assert_eq!(item.reliquary_affixes.len(), 350);

    let multiples: Vec<_> = item
        .reliquary_powerups
        .iter()
        .map(|row| row.powerup_multiple)
        .collect();
    assert_eq!(multiples, [1, 2, 5]);

    let affix = item.reliquary_affixes.get(501024).unwrap();
    assert_eq!(
        (affix.depot_id, affix.group_id, affix.prop_type),
        (501, 2, FightProp::Hp)
    );

    let drops = &resources.drops().drops;
    for row in drops.iter() {
        assert!(matches!(row.random_type, 0 | 1), "drop {}", row.id);
    }
}

/// The rows that give a gun of the shooter. A pack may have none yet.
fn gun_drops(resources: &ResourcePack) -> Vec<&DropRow> {
    let guns = &resources.weapon().tps_weapons;
    let is_gun = |entry: &DropEntry| guns.get(ItemId(entry.id)).is_some();

    resources
        .drops()
        .drops
        .iter()
        .filter(|row| row.entries.iter().any(is_gun))
        .collect()
}

/// A retried dungeon closes its chests again, and a row past its limit would keep them closed.
#[test]
fn a_gun_drop_of_the_real_pack_has_no_count_limit() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Drop, Area::Weapon]).unwrap();

    let limited: Vec<DropId> = gun_drops(&resources)
        .into_iter()
        .filter(|row| !row.count_limits.is_unlimited())
        .map(|row| row.id)
        .collect();
    assert!(limited.is_empty(), "{limited:?}");
}

#[test]
fn the_real_pack_drop_overlays_match_the_seed() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Drop, Area::Weapon]).unwrap();

    let drops = resources.drops();
    // Then strongbox recipes, post-3.4 chests, 29 enemy families by level, gate keys, Snezhnaya ice.
    let seeded = 13823 + 1885 + 1252 + 16 + 92 + 29 * 25 + 72 + 2;
    let guns = gun_drops(&resources).len();
    // Then 39 bosses, 68 families at world level 9, a domain, 8 animals, a dish, 353 finds, Rye.
    let found = 8052 + 68 + 58 + 8 + 1 + 353 + 1;
    // Then the rewards of 20 expeditions by length.
    assert_eq!(drops.drops.len(), seeded + found + 20 * 4 + guns);
    assert!(drops.drops.get(DropId(1000100)).unwrap().entries.is_empty());

    let empty = drops.drops.iter().filter(|row| row.entries.is_empty());
    assert_eq!(empty.count(), 1464 + 39 * 8 + 1);

    // A row the seed leaves empty, filled from a later drop snapshot.
    let filled = drops.drops.get(DropId(382000000)).unwrap();
    assert_eq!(
        filled.entries,
        [DropEntry {
            id: 100061,
            count: CountRange::Fixed(2),
            weight: 10000
        }]
    );
    // Then 52 inferred chest tags, 73 of chests with a gate key and 25 levels of 39 boss chests.
    assert_eq!(drops.chest_drops.len(), 1797 + 52 + 73 + 39 * 25);

    // A Mondstadt common puzzle chest at script level 25 takes its `minLevel` 21 row.
    let puzzle = drops.chest_drops.find("解谜低级蒙德", 25).unwrap();
    assert_eq!((puzzle.drop_id, puzzle.drop_count), (DropId(52010400), 1));
    assert!(drops.drops.get(puzzle.drop_id).is_some());

    let pack = PackDir::open(&config).unwrap();
    let fixes: Vec<ChestDropFixRow> =
        read_rows(&pack, "Server/ChestDropFix.json", Presence::Optional).unwrap();
    assert_eq!(drops.chest_drop_fixes.len(), fixes.len());
    for fix in &fixes {
        let tag = fix.drop_tag.as_deref();
        let tag_drops = tag.is_none_or(|tag| drops.chest_drops.find(tag, u32::MAX).is_some());
        let drop = fix
            .chest_drop_id
            .is_none_or(|id| drops.drops.get(id).is_some());
        assert!(tag_drops && drop, "{fix:?}");
    }

    // Then the 25 level bands of 29 post-3.4 enemy families, and 68 bands for world level 9.
    assert_eq!(drops.monster_drop_tags.len(), 1150 + 29 * 25 + 68);

    let hilichurl = drops.monster_drop_tags.find("丘丘人", 1).unwrap();
    assert_eq!(
        (hilichurl.drop_id, hilichurl.drop_count),
        (DropId(304000000), 1)
    );
    assert!(drops.drops.get(hilichurl.drop_id).is_some());

    // Server-only rewards added after the seed append to its rows.
    assert!(drops.rewards.len() >= 15645);

    let archon = open_shen_resources::reward::items(&resources, RewardId(100351)).unwrap();
    let line = |item, count| ItemCount { item: ItemId(item), count };
    assert_eq!(archon, [line(101, 500), line(102, 225), line(202, 975)]);

    // `playerExp` and `scoin` are columns of the row, not entries of its list.
    let main_467 = open_shen_resources::reward::items(&resources, RewardId(100467)).unwrap();
    assert_eq!(
        main_467,
        [
            line(102, 125),
            line(202, 2500),
            line(100011, 5),
            line(100017, 5),
            line(100062, 5),
            line(100064, 10)
        ]
    );
}

#[test]
fn the_real_pack_vision_rows_match_the_pack() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Scene]).unwrap();

    let vision = &resources.scene().vision;
    let rows = [
        ("VISION_LEVEL_NORMAL", 20, 80),
        ("VISION_LEVEL_LITTLE_REMOTE", 40, 160),
        ("VISION_LEVEL_REMOTE", 250, 1000),
        ("VISION_LEVEL_SUPER", 400, 4400),
        ("VISION_LEVEL_NEARBY", 20, 40),
        ("VISION_LEVEL_SUPER_NEARBY", 20, 20),
    ];
    for (level, grid_width_m, range_m) in rows {
        let row = vision.get(level).unwrap();
        assert_eq!(
            (row.grid_width_m, row.range_m),
            (grid_width_m, range_m),
            "{level}"
        );
    }
}

#[test]
fn the_real_pack_world_spawn_seed_loads_its_monster_spawns() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::WorldSpawns]).unwrap();

    let spawns = &resources.world_spawns().spawns;
    assert_eq!(spawns.len(), 3194);

    let camp = spawns.get((SceneId(1), GroupId(111101012))).unwrap();
    assert_eq!(camp.spawns[0].monster_id, Some(MonsterId(21010101)));
}

#[test]
fn the_real_pack_watcher_rows_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Watcher]).unwrap();

    let watcher = resources.watcher();
    assert_eq!(watcher.globals.len(), by_client(&resources, 973, 975));
    assert_eq!(
        watcher.globals.iter().filter(|row| row.is_disuse).count(),
        120
    );

    let first = watcher.globals.get(1001).unwrap();
    assert_eq!(
        first.trigger_config.trigger,
        TypeName::Known(WatcherTriggerType::CombatConfigCommon)
    );
    assert_eq!(
        first.predicate_configs[0].kind,
        WatcherPredicateType::QuestFinish
    );
    assert_eq!(first.predicate_configs[0].params, [35101, 0]);
    assert_eq!(watcher.push_tips.len(), by_client(&resources, 1826, 1868));

    let tip = watcher.push_tips.get(1001).unwrap();
    assert_eq!((tip.watcher_id, tip.reward_id), (1001, 300001));

    let unknown = watcher
        .globals
        .iter()
        .filter(|row| row.trigger_config.trigger.known().is_none())
        .count();
    assert_eq!(unknown, 0);
}

#[test]
fn the_real_pack_world_watcher_rows_load() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Watcher]).unwrap();

    let worlds = &resources.watcher().worlds;
    assert_eq!(worlds.len(), by_client(&resources, 147, 152));
    assert_eq!(worlds.iter().filter(|row| row.is_disuse).count(), 3);

    let offering = worlds.get(100001001).unwrap();
    assert_eq!(
        offering.trigger_config.trigger,
        TypeName::Known(WatcherTriggerType::FinishQuestAnd)
    );
    assert_eq!(&*offering.trigger_config.params[0], "7600341");
    assert_eq!((offering.progress, offering.reward_id), (1, 221001));

    let unknown = worlds
        .iter()
        .filter(|row| row.trigger_config.trigger.known().is_none())
        .count();
    assert_eq!(unknown, 0);
}

#[test]
fn the_real_pack_achievement_and_codex_rows_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Achievement]).unwrap();

    let tables = resources.achievement();
    let counts = (
        tables.achievements.len(),
        tables.goals.len(),
        tables.animal_codex.len(),
        tables.weapon_codex.len(),
        tables.material_codex.len(),
        tables.quest_codex.len(),
        tables.view_codex.len(),
        tables.push_tips_codex.len(),
        tables.books_codex.len(),
        tables.reliquary_codex.len(),
    );
    assert_eq!(
        counts,
        by_client(
            &resources,
            (2073, 75, 591, 256, 1192, 507, 279, 807, 298, 129),
            (2087, 75, 593, 259, 1205, 512, 279, 809, 298, 133)
        )
    );

    let disused = tables.achievements.iter().filter(|row| row.is_disuse);
    assert_eq!(disused.count(), 163);

    assert!(tables.goals.contains(0));
    assert_eq!(tables.goals.get(17).unwrap().finish_reward_id, RewardId(0));
    assert_eq!(tables.achievements.get(80001).unwrap().goal_id, 1);

    let slime = tables.animal_codex.get(20011201).unwrap();
    assert_eq!(
        (slime.describe_id, slime.count_type),
        (112, AnimalCodexCountType::Kill)
    );
}

#[test]
fn the_real_pack_tower_rows_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Tower]).unwrap();

    let tower = resources.tower();
    let counts = (
        tower.schedules.len(),
        tower.floors.len(),
        tower.levels.len(),
        tower.rewards.len(),
        tower.buffs.len(),
    );
    assert_eq!(
        counts,
        by_client(
            &resources,
            (126, 145, 435, 180, 36),
            (127, 147, 441, 192, 36)
        )
    );

    assert!(tower.overrides.is_empty());

    let schedule = tower.schedules.get(125).unwrap();
    assert_eq!(
        schedule.entrance_floor_id,
        (1001..=1008).collect::<Vec<_>>()
    );
    assert_eq!(schedule.schedules.len(), 1);
    assert_eq!(schedule.schedules[0].floor_list, [1134, 1135, 1142, 1143]);

    let open = LocalTime::parse("2026-11-16 04:00:00").unwrap();
    assert_eq!(schedule.schedules[0].open_time, open);

    let close = LocalTime::parse("2026-12-16 03:59:59").unwrap();
    assert_eq!(schedule.close_time, close);
    assert_eq!(schedule.reward_group, 15);

    let floor = tower.floors.get(1008).unwrap();
    assert_eq!((floor.floor_index, floor.team_num), (8, 2));

    assert!(tower.floors.iter().all(|row| row.unlock_star_count == 6));

    let level = tower.levels.get(1).unwrap();
    assert_eq!((level.level_group_id, level.level_index), (1, 1));
    assert_eq!(level.first_pass_reward_id, RewardId(621001));
    assert_eq!(level.conds.len(), 3);

    let reward = tower.rewards.get((15, 9)).unwrap();
    assert_eq!(reward.reward_id_9_stars, RewardId(610053));
    assert_eq!(reward.reward_id_room.len(), 3);
}

#[test]
fn the_real_pack_role_combat_rows_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::RoleCombat]).unwrap();

    let role_combat = resources.role_combat();
    let counts = (
        role_combat.schedules.len(),
        role_combat.avatar_configs.len(),
    );
    assert_eq!(counts, by_client(&resources, (33, 31), (34, 32)));

    let schedule = role_combat.schedules.get(31).unwrap();
    let begin = LocalTime::parse("2026-11-01 04:00:00").unwrap();
    let end = LocalTime::parse("2026-12-01 03:59:59").unwrap();
    assert_eq!((schedule.begin_time, schedule.end_time), (begin, end));
    assert_eq!(schedule.difficulty_ids, [125, 126, 127, 128, 129]);
    assert_eq!(schedule.avatar_config_id, 29);

    let paying = role_combat.schedules.iter();
    for season in paying.filter(|season| season.medal_group != 0) {
        let first = role_combat.medal_rewards.get((season.medal_group, 3));
        assert!(first.is_some(), "season {}", season.schedule_id);
    }
    assert_eq!(schedule.medal_group, 2);

    let config = role_combat.avatar_configs.get(101).unwrap();
    assert_eq!(config.trial_ids, [6062, 6076, 6006, 6008, 6079, 6004]);
}

#[test]
fn every_act_of_every_theater_difficulty_has_a_fight_in_the_real_pack() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::RoleCombat]).unwrap();

    let role_combat = resources.role_combat();
    let mut missing = Vec::new();
    for difficulty in role_combat.difficulties.iter() {
        let pools = [difficulty.fight_pool_id, difficulty.tarot_pool_id];
        let rules = role_combat.fight_rules.iter();
        for rule in rules.filter(|rule| rule.pool_id != 0 && pools.contains(&rule.pool_id)) {
            let tags: Vec<u32> = rule
                .entries
                .iter()
                .flat_map(|e| e.tag_list.clone())
                .collect();
            let levels: Vec<_> = role_combat
                .levels
                .iter()
                .filter(|level| tags.contains(&level.tag))
                .collect();
            let fought = |level: &&RoleCombatLevelRow| {
                let key = (level.preview_id, level.level_type);
                role_combat.fights.get(key).is_some()
            };

            if levels.is_empty() || !levels.iter().all(fought) {
                missing.push((difficulty.difficulty_id, rule.rule_id));
            }
        }

        let staged = |round| {
            role_combat
                .rounds
                .get((difficulty.difficulty_id, round, 0))
                .is_some()
        };
        if !(1..=difficulty.round_count).all(staged) {
            missing.push((difficulty.difficulty_id, 0));
        }
    }

    assert_eq!(missing, []);
}

#[test]
fn every_blessing_a_theater_difficulty_offers_has_its_steps_and_ability_groups_in_the_real_pack() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::RoleCombat, Area::Avatar]).unwrap();

    let role_combat = resources.role_combat();
    let ability_groups = &resources.avatar().ability_groups;
    let offered = role_combat.difficulties.iter().map(|row| &row.build_groups);
    let groups: BTreeSet<u32> = offered.flatten().copied().collect();
    assert!(!groups.is_empty());

    for group in groups {
        let steps = role_combat
            .build_tags
            .iter()
            .filter(|tag| tag.group == group);
        let steps: Vec<_> = steps.collect();
        let numbers: BTreeSet<u32> = steps.iter().map(|tag| tag.step).collect();
        assert_eq!(numbers, BTreeSet::from([1, 2, 3, 4]), "group {group}");

        for id in steps.iter().flat_map(|tag| &tag.build_ids) {
            let build = role_combat.builds.get(*id).unwrap();
            assert!(
                ability_groups.get(&build.ability_group).is_some(),
                "build {id}"
            );
            assert!(
                build.strengthens_all || !build.team_values.is_empty(),
                "build {id}"
            );
        }
    }
}

#[test]
fn the_real_pack_exploration_rows_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Exploration]).unwrap();

    let tables = resources.exploration();
    let counts = (
        tables.explore_totals.len(),
        tables.reputation_cities.len(),
        tables.reputation_levels.len(),
        tables.reputation_explores.len(),
        tables.reputation_quests.len(),
        tables.reputation_entrances.len(),
    );
    assert_eq!(counts, (73, 5, 46, 15, 213, 20));

    let handbook = (
        tables.investigations.len(),
        tables.investigation_targets.len(),
        tables.investigation_monsters.len(),
    );
    assert_eq!(
        handbook,
        by_client(&resources, (22, 254, 105), (22, 256, 106))
    );

    let fatui = tables.monster_category(MonsterId(23040101));
    assert_eq!(fatui.map(MonsterCategory::code), Some(2));
    assert_eq!(tables.explore_totals.get(1).unwrap().total_exp, 273);
    assert_eq!(
        tables.explore_totals.get(11).unwrap().reputation_ratio,
        0.23
    );

    let mondstadt = tables.reputation_cities.get(1).unwrap();
    assert_eq!(mondstadt.explore_area_vec, [1, 2, 3, 4]);
    assert_eq!(mondstadt.virtual_item_id, ItemId(315));
    assert_eq!(
        tables.reputation_levels.get((1, 1)).unwrap().next_level_exp,
        400
    );
    assert_eq!(
        tables.reputation_levels.get((1, 8)).unwrap().next_level_exp,
        0
    );

    let target = tables.investigation_targets.get(60001).unwrap();
    assert_eq!(target.quest_id, QuestId(6000001));
    assert_eq!(tables.explore_materials.get(ItemId(107001)).unwrap().exp, 3);

    let domain = tables.dungeon_map_areas.get(DungeonId(1003)).unwrap();
    assert_eq!(domain.area_id, 2);
    assert_eq!(
        target.trigger_config.trigger,
        TypeName::Known(WatcherTriggerType::UnlockArea)
    );

    let stage_1 = (
        tables.city_levelups.len(),
        tables.offering_levels.len(),
        tables.offering_versions.len(),
        tables.offering_open_states.len(),
    );
    assert_eq!(stage_1, (80, 360, 18, 24));

    let statue = tables.city_levelups.get((1, 2)).unwrap();
    assert_eq!(statue.consume_item.item_id, ItemId(107001));
    assert_eq!(statue.reward_id, RewardId(210312));
    assert_eq!(statue.action_vec.len(), 3);
    assert_eq!(statue.action_vec[0].kind, WorldAreaAction::ImproveStamina);
    assert_eq!(statue.action_vec[0].param1_vec, [7]);

    let tree = tables.offering_levels.get((1, 2)).unwrap();
    let fruit = ItemCount { item: ItemId(107010), count: 10 };
    assert_eq!(tree.consume_item_config_vec, [fruit]);
    assert_eq!(
        tree.action_vec[0].action_type,
        OfferingActionType::NotifyGroup
    );
    assert_eq!(tree.action_vec[0].param, "133008191");

    assert!(
        tables
            .offering_open_states
            .get(2)
            .unwrap()
            .is_continuous_level_up
    );

    let blossoms = (
        tables.blossom_refreshes.len(),
        tables.blossom_camps.len(),
        tables.blossom_opens.len(),
        tables.blossom_section_orders.len(),
        tables.blossom_chests.len(),
        tables.revise_level_grows.len(),
    );
    assert_eq!(blossoms, (55, 684, 11, 46, 6, 49));

    let wealth = tables.blossom_refreshes.get(1).unwrap();
    assert_eq!(wealth.refresh_type, BlossomRefreshType::Scoin);
    assert_eq!(wealth.refresh_time, 4 * 3600);
    assert_eq!(wealth.drop_vec.len(), 9);

    let island = tables.blossom_refreshes.get(17).unwrap();
    assert_eq!(island.reward_type, BlossomRewardType::ToBag);

    let limit = |id| tables.blossom_refreshes.get(id).unwrap().item_limit_type;
    assert_eq!(limit(1), ItemLimitType::NONE);
    assert_eq!(limit(13), ItemLimitType::ACTIVITY_DRAGON_SPINE_DROP);
    assert_eq!(limit(17), ItemLimitType::ACTIVITY_SUMMER_TIME_REWARD);

    let camp = tables.blossom_camps.get(101001001).unwrap();
    assert_eq!(camp.new_group_vec, [GroupId(133001374)]);
    assert_eq!(camp.refresh_type_vec, [1, 3]);

    let chest = |id| tables.blossom_chests.get(id).unwrap();
    assert_eq!(chest(1).resin, 20);
    assert_eq!(chest(1).chest_gadget_id, GadgetId(70210109));
    assert_eq!(chest(3).chest_gadget_id, GadgetId(70210113));
    assert_eq!(tables.revise_level_grows.get(1).unwrap().grade.len(), 10);

    assert_eq!(tables.reputation_requests.len(), 141);

    let request = tables.reputation_requests.get(1001).unwrap();
    assert_eq!((request.group_id, request.npc_id), (1, 1521));
    assert_eq!(request.quest_id, QuestId(7070101));

    let mondstadt_1 = tables.reputation_levels.get((1, 1)).unwrap();
    let counts = (
        mondstadt_1.request_group_id,
        mondstadt_1.request_num,
        mondstadt_1.request_accept_num,
    );
    assert_eq!(counts, (5, 3, 3));

    let bounties = (
        tables.hunting_refreshes.len(),
        tables.hunting_monsters.len(),
        tables.hunting_regions.len(),
        tables.hunting_groups.len(),
    );
    assert_eq!(bounties, (78, 137, 26, 513));

    let hard = tables.hunting_refreshes.get(78).unwrap();
    assert_eq!((hard.city_id, hard.region_id), (5, 506));
    assert_eq!(hard.difficulty, HuntingDifficulty::Hard);

    let monster = tables.hunting_monsters.get(10001).unwrap();
    assert_eq!((monster.limit_time, monster.search_point_num), (600, 3));

    let region = tables.hunting_regions.get(506).unwrap();
    assert_eq!(region.certain_final_monster_id.len(), 4);

    let final_group = tables.hunting_groups.get(GroupId(133003613)).unwrap();
    assert_eq!(final_group.point_type, HuntingPointType::Final);

    let clues = (
        tables.hunting_clue_monsters.len(),
        tables.hunting_clue_gathers.len(),
    );
    assert_eq!(clues, (14, 4));

    let clue = tables.hunting_clue_monsters.get(10002).unwrap();
    assert!(clue.is_clue_monster);

    assert_eq!(
        tables.hunting_clue_gathers.get(10000).unwrap().gather_id,
        9130
    );

    let stilts = tables.hunting_monsters.get(35003).unwrap();
    assert_eq!(
        (stilts.suite_id.as_slice(), stilts.initial_pose),
        (&[2][..], 4)
    );

    assert_eq!(tables.aranara_collections.len(), 15);

    let catalog = tables.aranara_collections.get(15).unwrap();
    assert_eq!(catalog.kind.code(), Some(1));

    let snow_mountain = tables.routine_types.get(RoutineType::SnowMountain).unwrap();
    assert_eq!(
        (snow_mountain.refresh_num, snow_mountain.reward_limit_num),
        (5, 5)
    );
    assert_eq!(snow_mountain.refresh_id, 800001);
    assert_eq!(tables.routine_details.len(), 28);

    let backups = tables.routine_details.iter().filter(|row| row.is_backup);
    assert_eq!(backups.count(), 6);

    let special = tables.routine_details.iter().filter(|row| row.tag == 209);
    assert_eq!(special.count(), 10);
}

#[test]
fn the_real_pack_group_link_bundles_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Exploration]).unwrap();

    let tables = resources.exploration();
    let counts = (
        tables.group_link_bundles.len(),
        tables.group_link_rewards.len(),
    );
    assert_eq!(counts, (564, 43));

    let camp = tables.group_link_bundles.get(20160112).unwrap();
    assert_eq!(camp.group_list, [GroupId(133001184)]);
    assert_eq!(
        (camp.hint_group, camp.revise_level),
        (GroupId(133001184), 27)
    );
    assert!(camp.is_default_show_mark);
    assert!(camp.is_default_activate);

    let defaults = tables.group_link_bundles.iter();
    let on = defaults.filter(|row| row.is_default_activate).count();
    let pack = PackDir::open(&config).unwrap();
    let file = "Server/GroupLinksBundleDefault.json";
    let rows: Vec<serde_json::Value> = read_rows(&pack, file, Presence::Required).unwrap();
    let off = rows.iter().filter(|row| row["isDefaultActivate"] == false);
    let off = off.count();
    // The seed's rows, some of them off; server-only bundles append to them.
    assert!(rows.len() >= 209);

    assert_eq!(off, 56);
    assert_eq!(on, rows.len() - off);

    let paid = tables.group_link_rewards.iter();
    assert_eq!(paid.filter(|row| row.drop_id.0 != 0).count(), 6);
}

#[test]
fn the_obfuscated_tribe_field_groups_the_tribe_rows() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Exploration]).unwrap();

    let tables = resources.exploration();
    let counts = (
        tables.tribes.len(),
        tables.tribe_levels.len(),
        tables.tribe_explores.len(),
        tables.tribe_quests.len(),
    );
    assert_eq!(counts, (6, 30, 18, 29));
    for tribe in tables.tribes.iter() {
        assert_eq!(tribe.city_id, 6);
        let levels: Vec<u32> = tables
            .tribe_levels
            .iter()
            .filter(|row| row.tribe_id == tribe.tribe_id)
            .map(|row| row.level)
            .collect();
        assert_eq!(levels, [0, 1, 2, 3, 4], "tribe {}", tribe.tribe_id);
    }

    let hookwalker = tables.tribes.get(1).unwrap();
    assert_eq!(hookwalker.virtual_item_id, ItemId(319));
    assert_eq!(
        hookwalker.open_state,
        "OPEN_STATE_TRIBAL_REPUTATION_HOOKWALKER"
    );
    assert_eq!(tables.tribe_levels.get((1, 0)).unwrap().next_level_exp, 500);
    assert_eq!(tables.tribe_levels.get((6, 4)).unwrap().next_level_exp, 0);
}

#[test]
fn the_real_pack_sale_8_raises_weapon_13419_upgrades_by_half() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Activity]).unwrap();

    let sales = &resources.activity().sales;
    let sale = sales.get(8).unwrap().weapon_upgrade().unwrap();
    assert_eq!((sale.weapon, sale.ratio), (ItemId(13_419), 1.5));
    assert_eq!(sales.len(), by_client(&resources, 23, 24));
}

#[test]
fn the_real_pack_time_group_and_avatar_selection_rows_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Activity]).unwrap();

    let activity = resources.activity();
    let counts = [activity.time_groups.len(), activity.avatar_selections.len()];
    assert_eq!(counts, [7, 32]);

    let night = activity.time_groups.get(5_024_005).unwrap();
    assert_eq!(night.duration, [18, 24]);
    assert_eq!(night.group_id_list, [GroupId(133_103_654)]);

    let priced = activity.avatar_selections.get(2_008_001).unwrap();
    assert_eq!(priced.avatar_reward_list, [RewardId(3_025_001)]);
    assert_eq!(priced.cost_item_id_list, [ItemId(134)]);
    assert_eq!(priced.watcher_id_list, [2_008_018]);

    let watched = activity.avatar_selections.get(2_012_001).unwrap();
    assert!(watched.is_free());
    assert_eq!(watched.watcher_id_list.len(), 4);
}

#[test]
fn the_real_pack_effigy_and_slab_rows_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Activity]).unwrap();

    let activity = resources.activity();
    let (effigy, slab) = (&activity.effigy, &activity.slab);
    assert_eq!(
        [
            effigy.challenges.len(),
            effigy.difficulties.len(),
            effigy.conditions.len(),
            effigy.v2_levels.len(),
            effigy.v2_difficulties.len(),
            effigy.v2_skills.len(),
            effigy.v2_overall.len(),
        ],
        [7, 28, 134, 4, 5, 14, 1]
    );
    assert_eq!(
        [
            slab.loop_dungeons.len(),
            slab.loop_difficulties.len(),
            slab.loop_conditions.len(),
            slab.camps.len(),
            slab.oneoff_dungeons.len(),
            slab.chapters.len(),
            slab.previews.len(),
            slab.loop_previews.len(),
            slab.buffs.len(),
            slab.buff_energies.len(),
            slab.buff_costs.len(),
            slab.loop_rewards.len(),
        ],
        [7, 12, 85, 9, 3, 4, 2, 2, 22, 7, 4, 12]
    );
    assert_eq!(
        effigy.challenges.get(1).unwrap().dungeon_id,
        DungeonId(4030)
    );
    assert_eq!(effigy.difficulty(1, 4).unwrap().monster_level, 89);
    assert_eq!(effigy.conditions.get(21).unwrap().condition_param1, 300);
    assert_eq!(effigy.v2_highest_difficulty(), 4);

    let level = effigy
        .v2_level_of_challenge_dungeon(DungeonId(4050))
        .unwrap();
    assert_eq!(level.normal_dungeon_id, DungeonId(4054));
    assert_eq!(
        slab.loop_difficulty(5, 1).unwrap().dungeon_id,
        DungeonId(7223)
    );

    let camp = slab.camp_of_group(GroupId(133103293)).unwrap();
    assert_eq!(camp.reward_id, RewardId(3031008));
    assert_eq!((camp.stage_id, camp.wave_id), (2, 1));
    assert_eq!(slab.chapters.get(2).unwrap().open_day, 3);
}

#[test]
fn the_real_pack_char_amusement_rows_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Activity]).unwrap();

    let tables = &resources.activity().char_amusement;
    let counts = [
        tables.levels.len(),
        tables.stages.len(),
        tables.overall.len(),
    ];
    assert_eq!(counts, [52, 14, 3]);

    let level = tables.level_of_gallery(28009).unwrap();
    assert_eq!(
        (level.level_id, level.single_target, level.mp_target),
        (9, 35, 75)
    );
    assert_eq!(level.trial_avatar_list, [6003, 6044]);
    assert_eq!(tables.stages.get(1).unwrap().level_list, [9, 11, 13]);
    assert!(tables.stages.get(5).unwrap().level_list.is_empty());
    assert!(tables.overall.get(5099001).is_some());
}

#[test]
fn the_real_pack_crystal_link_rows_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Activity]).unwrap();

    let tables = &resources.activity().crystal_link;
    let counts = [
        tables.levels.len(),
        tables.difficulties.len(),
        tables.cond_buffs.len(),
        tables.effect_buffs.len(),
    ];
    assert_eq!(counts, [18, 9, 54, 54]);

    let level = tables.levels.get(13).unwrap();
    assert_eq!((level.schedule_id, level.dungeon_id), (5189001, 8606));
    assert_eq!(level.trial_avatar_list, [6058, 6000, 6050, 6059]);
    assert_eq!(tables.schedule_levels(5067001).count(), 6);

    let hard = tables.difficulty(5189001, 3).unwrap();
    assert_eq!((hard.dungeon_level, hard.score_ratio), (89, 10.0));

    let first = tables.difficulty(5067001, 1).unwrap();
    assert_eq!((first.dungeon_level, first.score_ratio), (39, 1.0));

    let effect = tables.effect_buffs.get(1).unwrap();
    assert_eq!(
        effect.ability_group_name,
        "ActivityAbility_CrystalLink_Action_UltimateSkillDamageUp"
    );

    // 5189001's V3 buffs name an ability config but no group of the pack.
    let resources = ResourcePack::load(&config, &[Area::Activity, Area::Avatar]).unwrap();
    let v3 = resources
        .activity()
        .crystal_link
        .effect_buffs
        .get(54)
        .unwrap();
    assert_eq!(
        v3.ability_name,
        "ActivityAbility_CrystalLink_V3_Buff_Stage_06_03"
    );
    assert!(
        resources
            .avatar()
            .ability_groups
            .get(&v3.ability_name)
            .is_none()
    );
}

#[test]
fn the_real_pack_fungus_fighter_rows_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Activity, Area::Exploration]).unwrap();

    let fungus = &resources.activity().fungus;
    assert_eq!(
        [
            fungus.fungus.len(),
            fungus.camps.len(),
            fungus.cultivates.len(),
            fungus.bases.len(),
            fungus.training_dungeons.len(),
            fungus.plot_dungeons.len(),
        ],
        [10, 5, 10, 1, 10, 6]
    );

    let cultivate = fungus.cultivates.get(1).unwrap();
    assert_eq!((cultivate.fungus_id, cultivate.task_id), (1, 4008120));

    let captured = fungus.by_capture_monster(MonsterId(26090491)).unwrap();
    assert_eq!((captured.id, captured.camp_id), (4, 5));

    let camp = fungus.camps.get(5).unwrap();
    assert_eq!((camp.unlock_day, camp.group_link_id), (4, 20170105));

    let bundles = &resources.exploration().group_link_bundles;
    let bundle = bundles.get(camp.group_link_id).unwrap();
    assert_eq!(bundle.group_list, [GroupId(133301512)]);
    assert_eq!(fungus.bases.get(2017).unwrap().fungus_fighter_team_num, 4);

    let training = fungus.training_dungeons.get(DungeonId(8101)).unwrap();
    assert_eq!(training.unlock_day, 1);
    assert_eq!(training.valid_fungus_id_list, [1, 5, 9, 10]);

    let plot = fungus.plot_dungeons.get(DungeonId(8116)).unwrap();
    assert_eq!(plot.locked_fungus_id_list, [1, 3, 4]);
}

#[test]
fn the_real_pack_treasure_map_winter_camp_and_find_hilichurl_rows_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Activity]).unwrap();

    let tables = resources.activity();
    let treasure = &tables.treasure_map;
    assert_eq!(
        [
            treasure.maps.len(),
            treasure.regions.len(),
            treasure.bonus_regions.len(),
            treasure.bonus_solutions.len(),
        ],
        [2, 14, 2, 4]
    );

    let map = treasure.maps.get(5011).unwrap();
    assert_eq!(
        (map.spot_revise_level_id, map.unit_token_drop_id),
        (8, 200020003)
    );

    let region = treasure.regions.get(1).unwrap();
    assert_eq!(region.group_list.len(), 31);
    assert_eq!(region.token_num_list, [20, 8, 4]);

    let bonus = treasure.bonus_regions.get(1).unwrap();
    assert_eq!(bonus.group_id, GroupId(133220387));

    let solution = treasure.bonus_solutions.get(1).unwrap();
    assert_eq!(solution.solution, [1, 0, 0, 1, 1, 0, 1, 0, 1]);

    let camp = &tables.winter_camp;
    assert_eq!([camp.explores.len(), camp.battles.len()], [8, 8]);

    let explore = camp.explores.get(1).unwrap();
    assert_eq!(
        (explore.group_id, explore.group_link_id),
        (GroupId(133001061), 20090102)
    );
    assert_eq!(explore.drop_groups.len(), 5);
    assert_eq!(camp.battles.get(1).unwrap().group_link_id, 20090201);

    let snowman = camp.snowmen.get(2009001).unwrap();
    assert_eq!(snowman.group_id_list.len(), 4);
    assert_eq!(snowman.item_id_list.len(), 20);

    let hilichurl = tables.find_hilichurls.get(5024).unwrap();
    assert_eq!(hilichurl.level_ids.len(), 7);

    let level = tables.find_hilichurl_levels.get(5024002).unwrap();
    assert_eq!((level.day_index, level.group_id), (2, GroupId(133107170)));
}

#[test]
fn the_real_pack_hide_and_seek_rows_match_the_7_2_data_and_the_seeded_3_4_indexes() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Activity]).unwrap();

    let tables = &resources.activity().hide_and_seek;
    let counts = [tables.maps.len(), tables.skills.len(), tables.basics.len()];
    assert_eq!(counts, [27, 14, 2]);

    let map = tables.maps.get(1001039).unwrap();
    assert_eq!(
        (map.gallery_id, map.group_id, map.scene_id),
        (7055, GroupId(133002118), SceneId(3))
    );
    assert_eq!(map.duration_list, [10, 70, 40, 240, 20]);
    assert_eq!(map.transport_point_list, [118077, 118078, 118079, 118080]);

    let defaults =
        |camp| HideAndSeekSlot::PERSONAL.map(|slot| tables.default_skill(5111, camp, slot));
    assert_eq!(
        defaults(HideAndSeekCamp::Hunter),
        [Some(11), Some(3), Some(5)]
    );
    assert_eq!(
        defaults(HideAndSeekCamp::Prey),
        [Some(7), Some(9), Some(10)]
    );
    assert_eq!(tables.skills.get(11).unwrap().skill_id, 20524);

    let seeded = [
        (1, 1),
        (2, 2),
        (3, 0),
        (4, 3),
        (5, 4),
        (6, 5),
        (7, 7),
        (8, 8),
        (9, 6),
        (10, 9),
        (11, 10),
        (12, 11),
        (13, 12),
        (14, 0),
    ];
    let any_seeded = tables
        .skills
        .iter()
        .any(|skill| skill.gallery_ability_group_index.is_some());
    for (id, index) in seeded {
        let found = tables.skills.get(id).unwrap().gallery_ability_group_index;
        assert_eq!(found, any_seeded.then_some(index), "skill {id}");
    }
}

#[test]
fn the_real_pack_exhibition_rows_are_3_4s() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Activity]).unwrap();

    let tables = &resources.activity().exhibition;
    // Ours count an item's gains, 3.4's never do.
    let ours = |id| tables.gained_item(id).is_some();
    let counts = [
        tables
            .exhibitions
            .iter()
            .filter(|row| !ours(row.id))
            .count(),
        tables.series.len(),
        tables.lua_storage.len(),
        tables.displays.len(),
    ];
    assert_eq!(counts, [362, 27, 237, 332]);
    assert_eq!(
        tables.lua_key_exhibitions("is_hunter"),
        [10101036, 10102036]
    );

    let nursery = tables.series.get(11601).unwrap();
    assert_eq!(nursery.series_type, ExhibitionSeriesType::Permanent);

    let blitz = tables.series.get(10401).unwrap();
    assert_eq!(
        (blitz.series_type, blitz.open_param),
        (ExhibitionSeriesType::Dungeon, 7301)
    );

    assert!(tables.series_exhibitions(10301).contains(&10201041));

    let level = "Permanent_SumeruNurseryPlay_LevelCount";
    assert!(tables.lua_writable(level, GroupId(133301110), &[]));
    assert!(!tables.lua_writable(level, GroupId(133002118), &[3]));

    let shortest = open_shen_resources::ExhibitionServerTrigger::MistTrialShortestSuccessTime;
    assert_eq!(tables.server_key_exhibitions(7106, shortest), [10701001]);

    let success = open_shen_resources::ExhibitionServerTrigger::MistTrialSuccess;
    assert_eq!(
        tables.server_key_exhibitions(8307, success),
        [11801028, 11801035]
    );

    let reactions = tables.reaction_set(10701012).unwrap();
    assert_eq!(reactions.iter().copied().collect::<Vec<_>>(), [2, 7]);
}

#[test]
fn the_real_pack_coin_collect_skills_and_instable_spray_buffs_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Activity]).unwrap();

    let tables = resources.activity();
    let flags: Vec<(u32, bool)> = tables
        .coin_collect_skills
        .iter()
        .map(|row| (row.id, row.collect_range_bigger))
        .collect();
    let expected = [
        (1, false),
        (2, false),
        (3, true),
        (4, true),
        (5, true),
        (6, false),
    ];
    assert_eq!(flags, expected);
    assert_eq!(tables.coin_collect_levels.len(), 5);

    let first = tables.coin_collect_levels.get(1).unwrap();
    assert_eq!((first.gallery_id, first.total_balloons_num), (33001, 40));
    assert_eq!(tables.instable_spray_buffs.len(), 23);
    assert_eq!(
        tables.instable_spray_buffs.get(22).unwrap().sgv,
        "SGV_ELEC_BUFF"
    );

    let level = tables.instable_spray_levels.get(101).unwrap();
    assert_eq!((level.gallery_id, level.buff_id_list.len()), (46001, 4));

    let stages: Vec<(u32, u32)> = tables
        .instable_spray_gacha
        .iter()
        .map(|row| (row.stage, row.stage_end_time))
        .collect();
    assert_eq!(stages, [(1, 40), (2, 80), (3, 120)]);

    let spray_stage = tables.instable_spray_stages.get(1).unwrap();
    assert_eq!(spray_stage.dungeon_id, 9102);
    assert_eq!(spray_stage.level_id_list, [107, 108, 109]);
    assert_eq!(tables.instable_spray_stages.len(), 4);

    let difficulty = tables.instable_spray_difficulties.get(2).unwrap();
    assert_eq!(difficulty.initial_dungeon_level, 69);
    assert_eq!(level.trail_avatar_list, [6053, 6047]);
    assert_eq!(tables.mechanicus_map_points.len(), 34);
    assert_eq!(tables.mechanicus_difficulties.len(), 9);
    assert_eq!(tables.mechanicus_difficult_level(7009), 3);

    let teach_level = tables
        .mechanicus
        .get(1)
        .map(|row| row.teach_difficult_level);
    assert_eq!(teach_level, Some(9999));

    let irodori = &tables.irodori_chess;
    assert_eq!(irodori.map_of_dungeon(7500).map(|map| map.map_id), Some(1));
    assert_eq!(
        irodori.levels.get(1).map(|level| level.hard_map_id),
        Some(5)
    );
    assert!(irodori.is_tower_gadget(70350413));

    let section = tables.fleur_fair_dungeons.get(20031).unwrap();
    assert_eq!((section.initial_energy, section.energy_limit), (100, 500));

    let group = tables.ability_groups.get(13).map(|row| row.activity_id);
    assert_eq!(group, Some(2003));
}

#[test]
fn the_real_pack_expedition_challenges_unlock_a_day_apart() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Activity]).unwrap();

    let challenges = &resources.activity().expedition_challenges;
    assert_eq!(challenges.len(), 7);

    let first = challenges.get(1).unwrap();
    assert_eq!(
        (first.group_id, first.unlock_time, first.reward_id),
        (GroupId(133209058), 0, RewardId(3007401))
    );
    assert_eq!(challenges.get(7).unwrap().unlock_time, 144);
}

#[test]
fn the_real_pack_vintage_presents_and_luminance_stages_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Activity]).unwrap();

    let tables = resources.activity();
    assert_eq!(
        (tables.vintage_presents.len(), tables.luminance_stages.len()),
        (24, 5)
    );

    let present = tables.vintage_presents.get(1).unwrap();
    assert_eq!(present.group_id_list, [GroupId(133002168)]);
    assert_eq!(
        (present.open_order, present.open_day, present.reward_id),
        (1, 3, RewardId(3057304))
    );

    let stage = tables.luminance_stages.get(1).unwrap();
    assert_eq!((stage.bundle_id, stage.day_index), (50790101, 1));

    let overall = tables.luminance_overalls.get(1).unwrap();
    assert_eq!(
        (overall.activity_id, overall.final_gallery_id),
        (5079, 19001)
    );
}

#[test]
fn the_real_pack_treasure_regions_and_float_signals_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Activity]).unwrap();

    let tables = resources.activity();
    let region = tables.treasure_seelie_regions.get(1).unwrap();
    assert_eq!(
        (region.schedule_id, region.open_day, region.chest_group_id),
        (5091001, 1, GroupId(133315072))
    );

    let hunt = &tables.treasure_hunt_v4_regions;
    assert_eq!(hunt.len(), 6);

    let last = hunt.get(6).unwrap();
    assert_eq!(
        (last.open_day, last.chest_group_id),
        (6, GroupId(133412190))
    );
    assert_eq!(last.chest_config_id_list, [ConfigId(190019)]);

    let signals = &tables.summer_time_float_signals;
    assert_eq!(signals.len(), 60);
    assert_eq!(signals.get(1).unwrap().group_id, GroupId(144004071));
    if signals.iter().all(|signal| signal.relative_order == 0) {
        return eprintln!("the pack carries no float signal order");
    }

    let mut orders = BTreeSet::new();
    for signal in signals.iter() {
        let order = (signal.mist_zone_id, signal.relative_order);
        assert!(order.1 != 0 && orders.insert(order), "{}", signal.id);
    }

    assert_eq!(signals.get(1).unwrap().relative_order, 2);
    assert!(signals.get(31).unwrap().is_transfer_anchor);
}

#[test]
fn the_real_pack_vintage_camps_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Activity]).unwrap();

    let camps = &resources.activity().vintage_camps;
    assert_eq!(camps.len(), 15);

    let camp = camps.get(6).unwrap();
    assert_eq!((camp.group_bundle_id, camp.open_day), (20160112, 4));
    assert_eq!((camp.open_stage_id, camp.open_order), (2, 1));
}

#[test]
fn the_real_pack_vintage_deco_row_matches_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Activity]).unwrap();

    let decos = &resources.activity().vintage_decos;
    assert_eq!(decos.len(), 1);

    let booth = &decos.get(2_016_001).unwrap().furniture_ids;
    assert_eq!(booth.len(), 14);
    assert_eq!((booth[0], booth[13]), (ItemId(374_702), ItemId(374_715)));

    let edit_groups = &decos.get(2_016_001).unwrap().edit_group_id_list;
    assert_eq!(edit_groups, &[GroupId(133_002_149)]);
}

#[test]
fn the_real_pack_vintage_hunting_rows_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Activity]).unwrap();

    let hunts = &resources.activity().vintage_hunts;
    let stages: Vec<_> = hunts
        .iter()
        .map(|row| {
            (
                row.id,
                row.gallery_id,
                row.group_id,
                row.point_id,
                row.quest_trigger_id,
                row.open_day,
            )
        })
        .collect();
    let expected = [
        (1, 27_001, GroupId(133_002_075), PointId(75_028), 101, 1),
        (2, 27_002, GroupId(133_002_081), PointId(81_020), 102, 4),
        (3, 27_003, GroupId(133_002_068), PointId(68_106), 103, 7),
    ];
    assert_eq!(stages, expected);

    let first = hunts.get(1).unwrap();
    assert_eq!(first.trial_avatar_id_list, [10_002, 10_003]);
    assert_eq!(first.group_bundle_id_list, [20_160_101]);
    assert_eq!(first.boar_score_list, [50, 100, 300]);
    assert_eq!(first.watcher_ids, [12_016_006, 12_016_007, 12_016_008]);

    let second = hunts.get(2).unwrap();
    assert_eq!(second.group_bundle_id_list.len(), 3);
    assert!(second.boar_score_list.is_empty());

    let monsters = &resources.activity().vintage_hunting_monsters;
    assert_eq!(monsters.len(), 4);

    let boars = &monsters.get(2).unwrap().monster_id_list;
    assert_eq!(boars, &[MonsterId(28_020_310), MonsterId(28_020_311)]);
}

#[test]
fn the_real_pack_custom_slot_rows_read_their_init_part() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Home]).unwrap();

    let slots = &resources.home().custom_slots;
    assert_eq!(slots.get(41).unwrap().init_parts_id, 10_092);
    assert_eq!(slots.get(1000).unwrap().init_parts_id, 373_702);

    let without = slots.iter().filter(|slot| slot.init_parts_id == 0).count();
    assert_eq!(without, slots.len() - 5);
}

#[test]
fn the_real_pack_vintage_market_rows_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Activity]).unwrap();

    let activity = resources.activity();
    assert_eq!(
        (
            activity.vintage_bargains.len(),
            activity.vintage_deals.len()
        ),
        (3, 11)
    );

    let bargain = activity.vintage_bargains.get(9).unwrap();
    assert_eq!(
        (
            bargain.quest_id,
            bargain.quest_item_id,
            bargain.fail_coin_num
        ),
        (MainQuestId(70523), ItemId(120051), 6000)
    );

    let deal = &activity
        .vintage_deals
        .get(ItemId(100016))
        .unwrap()
        .trader_config;
    let demand = VintageTraderDemand { id: 30236, num: 5, price: 140 };
    assert_eq!(deal, &[demand]);
}

#[test]
fn the_real_pack_vintage_market_store_tables_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Activity]).unwrap();

    let market = &resources.activity().vintage_market;
    assert_eq!(market.max_round(), 45);
    assert_eq!(
        market.stores.get(2).unwrap().attr_list[1].default_value,
        200
    );
    assert_eq!(market.round_store(45, 1).unwrap().fixed_income, 60_000);
    assert_eq!(market.round_store(1, 3).unwrap().random_template_id, 301);
    assert_eq!(market.attr_cost(1, 0, 5), Some(400));
    assert_eq!(market.attr_factor(500), 35.0);
    assert_eq!(market.template_pool(999).len(), 1);
    assert_eq!(market.round_events(12, VintageEventKind::Npc), [304]);
    assert_eq!(market.round_events(17, VintageEventKind::Env), [204]);
    assert_eq!(
        market.talk_event(TalkId(4_008_834)),
        Some((303, RewardId(3_057_411)))
    );

    let strategy = &market.skills.get(114).unwrap().effect_list[0];
    let prob = VintageMarketEffectType::ProbReturnCostWhenAttrGeAim;
    assert_eq!(
        (strategy.effect_type.known(), &strategy.params[..]),
        (Some(prob), &[1, 20, 5][..])
    );
    assert_eq!(market.help_skills.len(), 3);
    assert_eq!(market.consts.get(2016).unwrap().help_reward_count_limit, 10);
}

#[test]
fn the_real_pack_salvage_rows_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Activity]).unwrap();

    let salvage = &resources.activity().salvage;
    assert_eq!((salvage.stages.len(), salvage.challenges.len()), (3, 5));

    let stage = salvage.stages.get(2).unwrap();
    assert_eq!((stage.start_day, stage.unlock_cond_id), (3, 2010403));
    assert_eq!(stage.land_group_link_list, [20104104, 20104105, 20104106]);
    assert_eq!(stage.sea_group_link_list.len(), 8);
    assert_eq!(stage.salvage_challenge_id_list, [3, 4]);

    let boss = salvage.challenges.get(5).unwrap();
    assert_eq!((boss.play_type.code(), boss.group_link_id), (5, 20104501));
}

#[test]
fn the_real_pack_region_search_rows_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Exploration]).unwrap();

    let tables = resources.exploration();
    assert_eq!(
        tables.region_searches.get(1001).unwrap().search_group_id,
        100101
    );

    let conds = tables.region_search_conds.iter();
    let regions: Vec<(u32, &[u32])> = conds
        .map(|row| (row.group_id, &row.region_list[..]))
        .collect();
    assert_eq!(regions.len(), 5);
    assert!(regions.contains(&(100101, &[3102001][..])));
}

#[test]
fn the_real_pack_gallery_ability_lists_and_mist_trial_levels_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Dungeon, Area::Activity]).unwrap();

    let room = resources.dungeon().galleries.get(7007).unwrap();
    assert_eq!(room.selectable_ability_groups.len(), 6);
    assert_eq!(
        room.selectable_ability_groups[1],
        "ActivityAbility_SuperTrial_RandomRoomAttackUp"
    );

    let v3 = resources.dungeon().galleries.get(31001).unwrap();
    assert_eq!(
        v3.team_ability_group_list,
        [
            "ActivityAbility_MistTrialV3_Level_1",
            "ActivityAbility_SuperTrial_RandomRoomRevive_V3"
        ]
    );

    let levels = &resources.activity().mist_trial_levels;
    assert_eq!(levels.len(), 27);

    let level = levels.get(16).unwrap();
    assert_eq!(
        (level.schedule_id, level.dungeon_id),
        (5_114_001, DungeonId(8303))
    );
    assert_eq!(level.server_global_value_key, "SGV_ABILITY_Mist_Level");
    assert_eq!(level.open_day, 3);
    assert_eq!(
        levels.get(21).unwrap().trial_avatar_id_list,
        [62, 63, 69, 64, 65, 87]
    );

    let avatar = resources.activity().mist_trial_avatars.get(62).unwrap();
    assert_eq!(avatar.schedule_id, 5_167_001);
    assert_eq!(level.statistics_id_list, [27]);

    let stats = &resources.activity().mist_trial_stats;
    assert_eq!(stats.len(), 38);

    let reaction = stats.get(29).unwrap();
    assert_eq!(
        reaction.stat_name.known(),
        Some(MistTrialStatType::ElementReactionCount)
    );
    assert_eq!(reaction.param[0], "33,34,35,6,36,37");
}

#[test]
fn the_real_pack_trial_avatar_activity_rows_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Activity]).unwrap();

    let tables = &resources.activity().trial_avatar;
    assert_eq!(
        (tables.schedules.len(), tables.trials.len()),
        by_client(&resources, (15, 122), (15, 124))
    );

    let schedule = tables.schedules.get(5_002_003).unwrap();
    assert_eq!(schedule.avatar_index_id_list, [7, 12, 9, 13, 0]);
    assert_eq!(tables.reward(5_002_003, 13), Some(RewardId(480_004)));

    let trial = tables.trials.get(1).unwrap();
    assert_eq!(
        (trial.dungeon_id, trial.trial_avatar_id),
        (DungeonId(6131), 1022)
    );
    assert_eq!(trial.battle_avatars(), Some(vec![1022, 1123, 1076, 1032]));
    assert_eq!(tables.index_of_dungeon(DungeonId(6145)), Some(122));
}

#[test]
fn the_real_pack_aster_mid_difficulties_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Activity]).unwrap();

    let difficulties = &resources.activity().aster_mid_difficulties;
    assert_eq!(difficulties.len(), 9);

    let first = difficulties.get(1).unwrap();
    assert_eq!(first.drop_id, DropId(210_010_000));
    assert_eq!((first.reward_id, first.resin), (RewardId(9101), 20));
    assert_eq!(
        (first.monster_level, first.world_level_vec.as_slice()),
        (14, &[1][..])
    );
}

#[test]
fn the_real_pack_aster_mid_tables_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Activity]).unwrap();

    let aster = &resources.activity().aster;
    assert_eq!((aster.mids.len(), aster.mid_groups.len()), (15, 60));
    assert_eq!(
        aster.mids.get(1).unwrap().camp_vec,
        [1011, 1012, 1013, 1014]
    );
    assert_eq!(aster.camp_of_group(302_001_020), Some(1011));
    assert_eq!(aster.camp_of_group(302_001_058), Some(1011));
    assert_eq!(aster.phase_open_day(2001, 2), 3);
    assert_eq!(aster.previews.get(2001).unwrap().activity_stay_time, 14);

    let preview = aster.previews.get(2001).unwrap();
    assert_eq!(preview.special_reward_id, 3_000_000);
    assert_eq!(preview.watcher_list, [1_200_130, 1_200_131, 1_200_132]);
    assert_eq!(aster.first_little_stage(), Some(1));
    assert_eq!(aster.next_little_stage(1), 2);
    assert!(aster.is_last_little_stage(2));
    assert_eq!(
        aster.little_stage_watchers(1),
        [1_200_101, 1_200_102, 1_200_103]
    );
    assert_eq!(aster.phase_watchers(2).len(), 6);
}

#[test]
fn the_real_pack_arena_challenge_levels_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Activity]).unwrap();

    let levels = &resources.activity().arena_challenges;
    assert_eq!(levels.len(), 125);

    let extra = levels.get(25).unwrap();
    let level = (
        extra.schedule_id,
        extra.arena_challenge_id,
        extra.arena_challenge_level,
    );
    assert_eq!(level, (5_034_001, 1, 4));
    assert_eq!((extra.gallery_id, extra.watcher_id), (5013, 1_503_404));
    assert!(extra.is_extra_level);
    assert!(!levels.get(22).unwrap().is_extra_level);

    let previews = &resources.activity().arena_challenge_previews;
    let center = previews.get(5_034_001).and_then(|row| row.center());
    assert_eq!(center, Some(Vec3::new(-2188.0, 200.4, -3479.0)));
}

#[test]
fn the_real_pack_activity_shop_sheets_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Shop]).unwrap();

    let shop = resources.shop();
    assert_eq!(shop.activity_shop_overalls.len(), 25);

    let aster = shop.activity_shop_overalls.get(2_001_001).unwrap();
    assert_eq!(
        (aster.shop_type, aster.sheet_list.as_slice()),
        (1037, &[1, 2][..])
    );
    assert_eq!(shop.activity_shop_sheets.len(), 43);

    let open_days = [1, 2].map(|sheet| shop.activity_shop_sheets.get(sheet).unwrap().open_day());
    assert_eq!(open_days, [1, 8]);

    let previews = [1, 22].map(|sheet| {
        shop.activity_shop_sheets
            .get(sheet)
            .unwrap()
            .is_ahead_preview
    });

    assert_eq!(previews, [true, false]);
}

#[test]
fn the_real_pack_random_entrances_read_their_filters() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Quest]).unwrap();

    let entrances = &resources.quest().random_entrances;
    assert_eq!(entrances.len(), 32);
    assert_eq!(entrances.get(101).len(), 9);

    let filtered = entrances.iter().filter(|row| {
        row.filter_list
            .iter()
            .any(|filter| filter.filter_type != RandomQuestFilterType::None)
    });

    assert_eq!(filtered.count(), 31);

    let ring = &entrances.get(102)[0].filter_list[0];
    assert_eq!(ring.filter_type, RandomQuestFilterType::PlayerPosRing);
    assert_eq!(
        (
            ring.filter_factor.as_str(),
            ring.filter_param_list.as_slice()
        ),
        ("{QuestRescuePos}", &[40, 100][..])
    );
    assert_eq!(entrances.get(102)[0].filter_logic_type, LogicType::And);
}

#[test]
fn the_real_pack_random_templates_read_their_steps_and_pools() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Quest]).unwrap();

    let quest = resources.quest();
    assert_eq!(quest.random_mains.len(), 26);
    assert_eq!(quest.random_subs.len(), 98);
    assert_eq!(quest.random_templates.len(), 26);
    assert_eq!(quest.random_elems.len(), 682);

    let template = MainQuestId(30000);
    assert_eq!(quest.random_subs_of(template).len(), 4);

    let elems = &quest.random_templates.get(template).unwrap().elem_list;
    assert_eq!(elems.len(), 5);

    let pattern = quest.elem_pool(3000105);
    assert_eq!(&*pattern[0].sample_list[0].content, "1");
}

#[test]
fn the_real_pack_deletes_map_marks_on_scenes_4_7_and_9() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Scene]).unwrap();

    let scenes = &resources.scene().scenes;
    let deleting = |id| scenes.get(SceneId(id)).unwrap().is_delete_map_mark_point;
    assert!(deleting(4) && deleting(7) && deleting(9));
    assert!(!deleting(3));

    let flagged = scenes.iter().filter(|row| row.is_delete_map_mark_point);
    assert_eq!(flagged.count(), by_client(&resources, 77, 86));
}

#[test]
fn the_real_pack_s_element_trials_all_enter_at_scene_3_point_22() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Scene, Area::Dungeon]).unwrap();

    let trials = &resources.dungeon().element_trials;
    let entrances = &resources.scene().dungeon_entrances;
    let ids: Vec<u32> = trials.iter().map(|row| row.dungeon_id.0).collect();
    assert_eq!(ids, (4022..=4029).collect::<Vec<_>>());
    for row in trials.iter() {
        assert_eq!(entrances.get(&row.dungeon_id), Some(&PointId(22)));
    }
}

#[test]
fn the_real_pack_plays_pinball_level_1001_in_the_quest_s_dungeon_alone() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Dungeon]).unwrap();

    let dungeons = resources.dungeon();
    assert_eq!(dungeons.only_pinball_level(DungeonId(10811)), Some(1001));
    assert_eq!(dungeons.only_pinball_level(DungeonId(10810)), None);
}

#[test]
fn the_real_pack_places_every_map_layer_in_one_world_scene() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Scene]).unwrap();

    let scene = resources.scene();
    let place = |layer| scene.map_layer_scene(layer).map(|scene| scene.0);
    assert_eq!(place(3701), Some(3));
    assert_eq!(place(606), Some(103));
    assert_eq!(place(1029000202), Some(102));

    assert!(scene.map_layers.len() > 400);

    let unplaced = scene
        .map_layers
        .iter()
        .filter(|row| scene.map_layer_scene(row.id).is_none());
    assert_eq!(unplaced.count(), 0);
}

#[test]
fn the_real_pack_names_a_known_city_on_each_nations_map_tag() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Scene]).unwrap();

    let scene = resources.scene();
    let nations: Vec<(u32, u32)> = scene
        .map_tags
        .iter()
        .filter(|tag| tag.city_id != 0)
        .map(|tag| (tag.city_id, tag.id))
        .collect();

    assert!(nations.contains(&(1, 4)));
    assert!(nations.contains(&(7, 22)));
    assert!(
        nations
            .iter()
            .all(|&(city, _)| scene.cities.get(city).is_some())
    );
}

#[test]
fn the_real_pack_s_obelisk_rows_name_chest_gadgets() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Gadget]).unwrap();

    let tables = resources.gadget();
    let is_chest = |id| {
        let row = tables.gadgets.get(id);
        row.is_some_and(|row| row.gadget_type == "Chest")
    };
    assert!(!tables.deshret_obelisks.is_empty());
    for row in tables.deshret_obelisks.iter() {
        assert!(!row.group_id_list.is_empty(), "{row:?}");
        assert!(row.gadget_id_list.iter().all(|&id| is_chest(id)), "{row:?}");
    }
}

#[test]
fn the_real_pack_material_delete_rows_load_from_the_seed() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Item]).unwrap();

    let deletes = &resources.item().material_deletes;
    let pack = PackDir::open(&config).unwrap();
    let file = "Server/MaterialDelete.json";
    let rows: Vec<serde_json::Value> = read_rows(&pack, file, Presence::Required).unwrap();
    assert_eq!(deletes.len(), rows.len());
    // Server-only deletes append to the seed's rows.
    assert!(deletes.len() >= 98);

    let resin = deletes.get(ItemId(107012)).unwrap();
    assert_eq!(
        resin.rule,
        ExpireRule::DelayWeekCountDown { weeks: 1, secs: 604_800 }
    );

    let event = deletes.get(ItemId(101582)).unwrap();
    let at = LocalTime::parse("2021-11-15 04:00:00").unwrap();
    assert_eq!(event.rule, ExpireRule::DateTime { at });

    let dated = deletes
        .iter()
        .filter(|row| matches!(row.rule, ExpireRule::DateTime { .. }));
    assert!(dated.count() >= 97);
    assert!(deletes.iter().all(|row| row.returns.is_empty()));
}

#[test]
fn the_real_pack_item_limits_cap_realm_currency_from_the_realm_by_the_day() {
    let Some(config) = real_pack() else {
        return;
    };

    let resources = ResourcePack::load(&config, &[Area::Item]).unwrap();

    let limits = &resources.item().item_limits;
    assert_eq!(limits.0.len(), 193);

    let realm = limits.get(ItemLimitType::HOME_RESOURCE).unwrap();
    let realm_currency = ItemLimitKey { item_type: ItemType::Virtual, index: 204 };
    assert_eq!(realm.refresh, ItemLimitRefresh::Daily);
    assert_eq!(realm.caps[&realm_currency], 10_000);
    assert!(realm.forbiddable.contains(&realm_currency));

    let primogem = ItemLimitKey { item_type: ItemType::Virtual, index: 201 };
    assert_eq!(realm.caps[&primogem], 0);
    assert!(!realm.forbiddable.contains(&primogem));

    let caps: usize = limits.0.values().map(|limit| limit.caps.len()).sum();
    assert_eq!(caps, 25_299);
}

#[test]
fn the_real_pack_world_home_and_play_table_readers_match_the_7_2_data() {
    let Some(config) = real_pack() else {
        return;
    };

    let areas = [Area::Quest, Area::Home, Area::Dungeon, Area::Exploration];
    let resources = ResourcePack::load(&config, &areas).unwrap();

    let coop = &resources.quest().coop;
    let cg = coop.cgs.get(10140101).unwrap();
    assert_eq!(coop.cgs.len(), 204);
    assert_eq!((cg.chapter_id, cg.unlock_point_id), (101401, 10140191));
    assert_eq!(cg.unlock_cond[0].args, [10140103, 0]);

    let home = resources.home();
    let server = home.server_gadgets.get(ItemId(371118)).unwrap();
    assert_eq!(home.server_gadgets.len(), 1);
    assert_eq!(server.server_gadget_id, GadgetId(77309001));
    assert_eq!(home.suites.len(), by_client(&resources, 111, 120));

    let dungeon = resources.dungeon();
    let types: Vec<_> = dungeon
        .multistages
        .iter()
        .map(|row| &row.play_type[..])
        .collect();
    assert_eq!(types.len(), 4);
    assert_eq!(types[0], "MULTISTAGE_PLAY_TYPE_HIDE_AND_SEEK");

    assert!(
        dungeon
            .multistages
            .iter()
            .all(|row| !row.is_main_group_can_unload)
    );

    let mp_prepared = dungeon
        .galleries
        .iter()
        .filter(|row| row.is_enable_mp_prepare);
    assert_eq!(mp_prepared.count(), 93);
    assert_eq!(dungeon.galleries.get(20001).unwrap().mp_prepare_secs, 3);

    let levels = &resources.exploration().death_region_levels;
    let read = |level| {
        levels
            .get(level)
            .map(|row| (row.base_erosion, row.erosion_rate))
    };

    assert_eq!(levels.len(), 4);
    assert_eq!(read(0), Some((0.0, -30.0)));
    assert_eq!(read(3), Some((40.0, 1.0)));
}
