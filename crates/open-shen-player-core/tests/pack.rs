use open_shen_player_core::avatar::props::depot_abilities;
use open_shen_player_core::item::{AppliedVirtual, Currency, ItemClass, classify};
use open_shen_player_core::scene_progress::element_trial_points;
use open_shen_resources::formula::drop::reachable_items;
use open_shen_resources::{
    Area, FetterCond, FetterCondType, ItemUseOp, MaterialType, QuestCondType, ResourcePack,
    ResourcesConfig,
};
use open_shen_types::{AbilityHash, AvatarId, ItemId, ItemType, PointId, SkillDepotId};

/// The common Mondstadt puzzle chest, whose drops include 1 to 3 star artifacts.
const MONDSTADT_COMMON_CHEST: &str = "解谜低级蒙德";

/// Coins of activities no kind runs yet (117: the mechanicus comp's), refused.
const ACTIVITY_OWNED: [u32; 19] = [
    111, 112, 113, 116, 117, 118, 120, 124, 125, 126, 131, 135, 136, 140, 141, 143, 144, 145, 153,
];

/// Virtual items the 3.4 grant refuses too.
const REFUSED_BY_3_4: [u32; 5] = [108, 123, 142, 155, 156];

/// Post-3.4, with no storage built.
const POST_3_4_UNKNOWN: [(u32, u32); 7] = [
    (157, 167),
    (169, 189),
    (191, 200),
    (231, 231),
    (233, 233),
    (235, 246),
    (401, 408),
];

#[test]
fn every_item_a_common_mondstadt_chest_can_drop_classifies() {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    let config = ResourcesConfig { path: pack.into() };
    let data = ResourcePack::load(&config, &[Area::Item, Area::Weapon, Area::Drop]).unwrap();

    let chests = &data.drops().chest_drops;
    let top_level = chests
        .find(MONDSTADT_COMMON_CHEST, u32::MAX)
        .unwrap()
        .min_level;

    let mut artifacts = 0;
    let mut unclassified: Vec<(u32, ItemId)> = Vec::new();
    for level in 1..=top_level {
        let chest = chests.find(MONDSTADT_COMMON_CHEST, level).unwrap();
        for item in reachable_items(&data, chest.drop_id) {
            match classify(&data, item) {
                Some(ItemClass::Reliquary) => artifacts += 1,
                Some(_) => {}
                None => unclassified.push((level, item)),
            }
        }
    }

    assert!(artifacts > 0);
    assert!(unclassified.is_empty(), "{unclassified:?}");
}

#[test]
fn every_hexenzirkel_avatar_waits_on_a_quest_for_the_passive_that_counts_it() {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    let config = ResourcesConfig { path: pack.into() };
    let data = ResourcePack::load(&config, &[Area::Avatar, Area::Scene]).unwrap();

    let tables = data.avatar();
    let topics = &data.scene().hexenzirkel_topics;
    for topic in topics.iter() {
        let avatar = tables.avatars.get(topic.avatar_id).unwrap();
        let depot = tables.skill_depots.get(avatar.skill_depot_id).unwrap();
        let passive = tables.proud_skills.get(topic.skill_id).unwrap();
        let opened = depot
            .special_proud_skill_opens
            .iter()
            .any(|open| open.proud_skill_group_id == passive.proud_skill_group_id);

        assert_eq!(passive.level, 1, "{}", topic.avatar_id);
        assert!(opened, "{}", topic.avatar_id);
    }

    assert_eq!(topics.len(), 12);
}

#[test]
fn the_elementless_travelers_get_their_normal_attack_ability() {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    let config = ResourcesConfig { path: pack.into() };
    let data = ResourcePack::load(&config, &[Area::Avatar]).unwrap();

    let aether = depot_abilities(data.avatar(), SkillDepotId(501));
    assert_eq!(
        aether,
        [AbilityHash::of("Avatar_PlayerBoy_ExtraAttack_Common")]
    );
    let lumine = depot_abilities(data.avatar(), SkillDepotId(701));
    assert_eq!(
        lumine,
        [AbilityHash::of("Avatar_PlayerGirl_ExtraAttack_Common")]
    );
}

#[test]
fn the_act_one_avatar_cards_classify_and_name_their_avatars() {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    let config = ResourcesConfig { path: pack.into() };
    let data = ResourcePack::load(&config, &[Area::Item, Area::Weapon, Area::Avatar]).unwrap();

    // Amber, Kaeya and Lisa.
    for (card, avatar) in [(1021, 10_000_021), (1015, 10_000_015), (1006, 10_000_006)] {
        let card = ItemId(card);
        assert_eq!(classify(&data, card), Some(ItemClass::UsedOnGain), "{card}");
        let row = data.item().materials.get(card).unwrap();
        assert_eq!(row.material_type, MaterialType::Avatar, "{card}");
        let uses = &row.item_use;
        assert_eq!(uses.len(), 1);
        assert_eq!(uses[0].use_op, ItemUseOp::GainAvatar);
        assert_eq!(uses[0].use_param[0], avatar.to_string());
        assert!(data.avatar().avatars.get(AvatarId(avatar)).is_some());
    }
}

#[test]
fn every_7_2_weapon_skin_item_classifies_and_names_known_skins() {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    let config = ResourcesConfig { path: pack.into() };
    let data = ResourcePack::load(&config, &[Area::Item, Area::Weapon, Area::Avatar]).unwrap();

    let mut items = 0;
    for row in data.item().materials.iter() {
        let Some(skins) = row
            .item_use
            .iter()
            .find(|item_use| item_use.use_op == ItemUseOp::AddWeaponSkin)
        else {
            continue;
        };

        items += 1;
        assert_eq!(
            classify(&data, row.id),
            Some(ItemClass::UsedOnGain),
            "{}",
            row.id.0
        );
        for skin in skins.use_param[0].split(',') {
            let skin: u32 = skin.parse().unwrap();
            assert!(data.avatar().weapon_skins.contains(skin), "{skin}");
        }
    }

    assert_eq!(items, 8);
}

#[test]
fn every_7_2_trace_effect_item_classifies_and_unlocks_its_own_trace_effect() {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    let config = ResourcesConfig { path: pack.into() };
    let data = ResourcePack::load(&config, &[Area::Item, Area::Weapon, Area::Avatar]).unwrap();

    let mut items = 0;
    for row in data.item().materials.iter() {
        let Some(trace) = row
            .item_use
            .iter()
            .find(|item_use| item_use.use_op == ItemUseOp::UnlockAvatarTrace)
        else {
            continue;
        };

        items += 1;
        assert_eq!(
            classify(&data, row.id),
            Some(ItemClass::UsedOnGain),
            "{}",
            row.id.0
        );
        assert_eq!(trace.use_param[0], row.id.0.to_string());
        assert!(data.avatar().trace_effects.contains(row.id), "{}", row.id.0);
    }

    assert_eq!(items, 25);
}

#[test]
fn every_7_2_photograph_pose_item_classifies_and_names_its_pose_entry() {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    let config = ResourcesConfig { path: pack.into() };
    let data = ResourcePack::load(&config, &[Area::Item, Area::Weapon, Area::Avatar]).unwrap();
    let pose_entries: Vec<u32> = data
        .avatar()
        .fetters
        .iter()
        .filter(|row| {
            let pose = |cond: &FetterCond| cond.cond_type == FetterCondType::UnlockPhotographPose;
            row.open_conds.iter().any(pose)
        })
        .map(|row| row.fetter_id)
        .collect();

    let mut items = 0;
    for row in data.item().materials.iter() {
        let Some(pose) = row
            .item_use
            .iter()
            .find(|item_use| item_use.use_op == ItemUseOp::UnlockPhotographPose)
        else {
            continue;
        };

        items += 1;
        assert_eq!(
            classify(&data, row.id),
            Some(ItemClass::UsedOnGain),
            "{}",
            row.id.0
        );
        let fetter: u32 = pose.use_param[0].parse().unwrap();
        assert!(pose_entries.contains(&fetter), "{}", row.id.0);
    }

    assert_eq!(items, by_client(&data, 212, 220));
}

#[test]
fn every_7_2_book_item_is_used_on_gain() {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    let config = ResourcesConfig { path: pack.into() };
    let data = ResourcePack::load(&config, &[Area::Item, Area::Weapon]).unwrap();

    let books: Vec<_> = data
        .item()
        .materials
        .iter()
        .filter(|row| {
            let mut uses = row.item_use.iter();
            uses.any(|item_use| item_use.use_op == ItemUseOp::UnlockCodex)
        })
        .collect();

    assert_eq!(books.len(), 282);
    for row in books {
        let class = classify(&data, row.id);
        assert_eq!(class, Some(ItemClass::UsedOnGain), "{}", row.id.0);
    }
}

#[test]
fn every_7_2_card_game_gain_item_is_used_on_gain() {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    let config = ResourcesConfig { path: pack.into() };
    let data = ResourcePack::load(&config, &[Area::Item, Area::Weapon]).unwrap();
    let ops = [
        ItemUseOp::GainGcgCard,
        ItemUseOp::GainGcgCardFace,
        ItemUseOp::GainGcgCardBack,
        ItemUseOp::GainGcgCardField,
    ];

    let gains: Vec<_> = data
        .item()
        .materials
        .iter()
        .filter(|row| {
            let mut uses = row.item_use.iter();
            uses.any(|item_use| ops.contains(&item_use.use_op))
        })
        .collect();

    assert_eq!(gains.len(), by_client(&data, 1958, 1973));
    for row in gains {
        let class = classify(&data, row.id);
        assert_eq!(class, Some(ItemClass::UsedOnGain), "{}", row.id.0);
    }
}

#[test]
fn every_7_2_item_of_a_7_2_only_unlock_op_is_used_on_gain() {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    let config = ResourcesConfig { path: pack.into() };
    let data = ResourcePack::load(&config, &[Area::Item, Area::Weapon]).unwrap();
    let ops = [
        ItemUseOp::MusicGameBookUnlockTheme,
        ItemUseOp::UnlockProfileFrame,
        ItemUseOp::AddAlchemySimItem,
        ItemUseOp::UnlockIceCreatureGadget,
    ];

    let unlocks: Vec<_> = data
        .item()
        .materials
        .iter()
        .filter(|row| {
            let mut uses = row.item_use.iter();
            uses.any(|item_use| ops.contains(&item_use.use_op))
        })
        .collect();

    assert_eq!(unlocks.len(), 72);
    for row in unlocks {
        let class = classify(&data, row.id);
        assert_eq!(class, Some(ItemClass::UsedOnGain), "{}", row.id.0);
    }
}

#[test]
fn the_exaiphanes_blade_has_a_form_for_each_statue_that_enhances_it() {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    let config = ResourcesConfig { path: pack.into() };
    let areas = [Area::Item, Area::Weapon, Area::Quest];
    let data = ResourcePack::load(&config, &areas).unwrap();

    let talks = data.quest().talk.talks.iter();
    let statues: std::collections::BTreeSet<_> = talks
        .flat_map(|talk| &talk.begin_cond)
        .filter(|cond| cond.kind.known() == Some(QuestCondType::SnezhnayaQuestWeaponUpgraded))
        .filter_map(|cond| cond.number(0))
        .collect();
    assert!(statues.contains(&1758), "{statues:?}");

    let blade = data
        .item()
        .const_values
        .u32("CONST_VALUE_SNEZHNAYA_WEAPON_QUEST_PARAM");
    assert_eq!(blade, Some(11521));

    let enhances = &data.weapon().snezhnaya_enhances;
    let forms: Vec<_> = (1..=statues.len() as u32)
        .map(|count| enhances.get(count).unwrap())
        .map(|form| (form.level, form.promote_level, form.refinement))
        .collect();
    assert_eq!(
        forms,
        [
            (20, 0, 0),
            (40, 1, 1),
            (60, 3, 1),
            (80, 5, 2),
            (90, 6, 2),
            (90, 6, 3),
            (90, 6, 4),
        ]
    );
}

#[test]
fn every_7_2_level_reward_item_classifies() {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    let config = ResourcesConfig { path: pack.into() };
    let areas = [Area::Item, Area::Weapon, Area::Avatar, Area::Drop];
    let data = ResourcePack::load(&config, &areas).unwrap();

    let mut rewarded = 0;
    let mut unclassified = Vec::new();
    for row in data.avatar().player_levels.iter() {
        if row.reward_id.0 == 0 {
            continue;
        }

        let reward = data.drops().rewards.get(row.reward_id).unwrap();
        rewarded += 1;
        for line in &reward.reward_item_list {
            if classify(&data, line.item).is_none() {
                unclassified.push((row.level, line.item));
            }
        }
    }

    assert_eq!(rewarded, 59);
    assert!(unclassified.is_empty(), "{unclassified:?}");
}

#[test]
fn the_real_pack_tips_every_element_trial_at_the_mondstadt_door() {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    let config = ResourcesConfig { path: pack.into() };
    let data = ResourcePack::load(&config, &[Area::Scene, Area::Dungeon]).unwrap();

    let points = element_trial_points(&data);

    assert_eq!(points.into_iter().collect::<Vec<_>>(), [PointId(22)]);
}

#[test]
fn every_7_2_virtual_item_classifies_or_is_listed_as_unhandled() {
    let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
        eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
        return;
    };

    let config = ResourcesConfig { path: pack.into() };
    let areas = [Area::Item, Area::Weapon, Area::Exploration];
    let data = ResourcePack::load(&config, &areas).unwrap();
    let listed = |id: u32| {
        let post_3_4 = POST_3_4_UNKNOWN
            .iter()
            .any(|&(first, last)| (first..=last).contains(&id));
        ACTIVITY_OWNED.contains(&id) || REFUSED_BY_3_4.contains(&id) || post_3_4
    };

    let mut wrong = Vec::new();
    let mut virtual_items = 0;
    for row in data.item().materials.iter() {
        if row.item_type != ItemType::Virtual {
            continue;
        }

        virtual_items += 1;
        let classified = classify(&data, row.id).is_some();
        if classified == listed(row.id.0) {
            wrong.push(row.id.0);
        }
    }

    assert_eq!(virtual_items, by_client(&data, 134, 136));
    assert!(wrong.is_empty(), "{wrong:?}");
    assert_eq!(
        classify(&data, ItemId(207)),
        Some(ItemClass::Currency(Currency::MusicGameBookCoin))
    );
    assert_eq!(
        classify(&data, ItemId(206)),
        Some(ItemClass::Currency(Currency::RoleCombatCoin))
    );
    assert_eq!(
        classify(&data, ItemId(232)),
        Some(ItemClass::Currency(Currency::BeyondCostumeGachaCoin))
    );
    assert_eq!(
        classify(&data, ItemId(234)),
        Some(ItemClass::Currency(Currency::BeyondCostumeTransCoin))
    );
    let activity_coin = AppliedVirtual::ActivityCoin(ItemId(168));
    assert_eq!(
        classify(&data, ItemId(168)),
        Some(ItemClass::Applied(activity_coin))
    );
    for id in 319..=324 {
        let tribe_exp = AppliedVirtual::TribeExp(ItemId(id));
        assert_eq!(
            classify(&data, ItemId(id)),
            Some(ItemClass::Applied(tribe_exp))
        );
    }
}

/// Picks the expected value for the pack's client, since each version adds rows.
fn by_client<T>(data: &ResourcePack, v72: T, v73: T) -> T {
    match data.codec().name {
        "v72" => v72,
        "v73" => v73,
        other => panic!("no expected rows for the {other} client"),
    }
}
