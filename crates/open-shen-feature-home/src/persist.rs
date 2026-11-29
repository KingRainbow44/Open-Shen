//! The `feature-home/home` save part and the home root's `feature-home/make-copy`.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::FriendEnterHomeOption;
use open_shen_protobuf::Message;
use open_shen_types::{AvatarId, ItemId, SceneId, Uid, UnixMillis};

use crate::blueprint::{
    BlueprintSlot, BlueprintSlotId, Blueprints, CopyOption, FriendCopyOption, Placement, SlotOrigin,
};
use crate::companion::{Companions, RewardEvent};
use crate::make::{FurnitureMaking, HelpRecord, HomeMakeCopy, MakeSlot};
use crate::proto::{
    AccrualBin, BlueprintSlotBin, CompanionBin, DjinnSpotBin, HelpRecordBin, HomeCompBin,
    HomeMakeCopyBin, HomeSnapshotBin, LimitedShopInfoBin, MakeSlotBin, PlayerHomeSceneBin,
    RewardEventBin, SceneSuitesBin, SuiteBin, WoodExchangeBin,
};
use crate::resource::{Accrual, RealmResources};
use crate::shop::{DjinnSpot, LimitedShopInfo};
use crate::snapshot::HomeSnapshot;
use crate::trust::TrustRewards;
use crate::unlock::{HomeModuleId, HomeUnlock};
use crate::wood::{WoodExchanges, WoodRecord};

pub const HOME: PersistEntry = PersistEntry {
    tag: "feature-home/home",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| {
        changed_on_root::<HomeUnlock>(cx)
            || changed_on_root::<TrustRewards>(cx)
            || changed_on_root::<RealmResources>(cx)
            || changed_on_root::<FurnitureMaking>(cx)
            || changed_on_root::<LimitedShopInfo>(cx)
            || changed_on_root::<Companions>(cx)
            || changed_on_root::<HomeSnapshot>(cx)
            || changed_on_root::<Blueprints>(cx)
            || changed_on_root::<WoodExchanges>(cx)
    },
    save,
    load,
};

pub const MAKE_COPY: PersistEntry = PersistEntry {
    tag: "feature-home/make-copy",
    scope: PersistScope::Home,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<HomeMakeCopy>(cx),
    save: save_copy,
    load: load_copy,
};

/// Every component of the part, in one value for the conversions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct HomeParts {
    unlock: HomeUnlock,
    rewards: TrustRewards,
    resources: RealmResources,
    making: FurnitureMaking,
    shop: LimitedShopInfo,
    companions: Companions,
    snapshot: HomeSnapshot,
    blueprints: Blueprints,
    woods: WoodExchanges,
}

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let root = cx.root();
    let parts = HomeParts {
        unlock: root.get::<HomeUnlock>().cloned().unwrap_or_default(),
        rewards: root.get::<TrustRewards>().cloned().unwrap_or_default(),
        resources: root.get::<RealmResources>().copied().unwrap_or_default(),
        making: root.get::<FurnitureMaking>().cloned().unwrap_or_default(),
        shop: root.get::<LimitedShopInfo>().cloned().unwrap_or_default(),
        companions: root.get::<Companions>().cloned().unwrap_or_default(),
        snapshot: root.get::<HomeSnapshot>().cloned().unwrap_or_default(),
        blueprints: root.get::<Blueprints>().cloned().unwrap_or_default(),
        woods: root.get::<WoodExchanges>().cloned().unwrap_or_default(),
    };
    to_bin(&parts).encode(out);
    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let parts = from_bin(HomeCompBin::decode(bytes)?);
    cx.world().entity_mut(root).insert((
        parts.unlock,
        parts.rewards,
        parts.resources,
        parts.making,
        parts.shop,
        parts.companions,
        parts.snapshot,
        parts.blueprints,
        parts.woods,
    ));
    Ok(())
}

fn save_copy(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let copy = cx.root().get::<HomeMakeCopy>().cloned().unwrap_or_default();
    let bin = HomeMakeCopyBin {
        slots: copy.slots.iter().map(slot_bin).collect(),
        ..HomeMakeCopyBin::default()
    };
    bin.encode(out);
    Ok(())
}

fn load_copy(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let root = cx.root();
    let bin = HomeMakeCopyBin::decode(bytes)?;
    let copy = HomeMakeCopy {
        slots: bin.slots.into_iter().map(make_slot).collect(),
    };
    cx.world().entity_mut(root).insert(copy);

    Ok(())
}

fn slot_bin(slot: &MakeSlot) -> MakeSlotBin {
    MakeSlotBin {
        make_id: slot.make_id,
        avatar_id: slot.avatar_id.0,
        begin_secs: slot.begin_secs,
        duration_secs: slot.duration_secs,
        accelerated_secs: slot.accelerated_secs,
        ..MakeSlotBin::default()
    }
}

fn make_slot(bin: MakeSlotBin) -> MakeSlot {
    MakeSlot {
        make_id: bin.make_id,
        avatar_id: AvatarId(bin.avatar_id),
        begin_secs: bin.begin_secs,
        duration_secs: bin.duration_secs,
        accelerated_secs: bin.accelerated_secs,
    }
}

fn ids(modules: &BTreeSet<HomeModuleId>) -> Vec<u32> {
    modules.iter().map(|module| module.0).collect()
}

fn accrual_bin(acc: Accrual) -> Option<AccrualBin> {
    acc.started.then(|| AccrualBin {
        stored: acc.stored,
        last_secs: acc.last_secs,
        started: true,
        ..AccrualBin::default()
    })
}

fn accrual(bin: Option<AccrualBin>) -> Accrual {
    bin.map_or_else(Accrual::default, |bin| Accrual {
        stored: bin.stored,
        last_secs: bin.last_secs,
        started: bin.started,
    })
}

fn suite_pairs(suites: Vec<SuiteBin>) -> Vec<(u32, u32)> {
    let pairs = suites.into_iter().map(|suite| (suite.suite_id, suite.guid));
    pairs.collect()
}

fn to_bin(parts: &HomeParts) -> HomeCompBin {
    let HomeParts {
        unlock,
        rewards,
        resources,
        making,
        shop,
        companions,
        snapshot,
        blueprints,
        woods,
    } = parts;
    let helped_by = making.helped_by.iter().map(|help| HelpRecordBin {
        uid: help.uid.0,
        name: help.name.clone(),
        icon: help.icon,
        time_secs: help.time_secs,
        ..HelpRecordBin::default()
    });
    let djinn = shop.djinn.iter().map(|spot| DjinnSpotBin {
        module: spot.module.0,
        scene: spot.scene.0,
        block: spot.block,
        index: spot.index,
        ..DjinnSpotBin::default()
    });
    let avatars: BTreeSet<AvatarId> = companions
        .talks
        .keys()
        .chain(companions.finished_events.keys())
        .copied()
        .collect();
    let companion_bins = avatars.into_iter().map(|avatar_id| {
        let listed = |map: &BTreeMap<AvatarId, BTreeSet<u32>>| {
            map.get(&avatar_id)
                .map(|ids| ids.iter().copied().collect())
                .unwrap_or_default()
        };
        CompanionBin {
            avatar_id: avatar_id.0,
            finished_talks: listed(&companions.talks),
            finished_events: listed(&companions.finished_events),
            ..CompanionBin::default()
        }
    });
    let pending_rewards = companions
        .pending
        .iter()
        .map(|(&order, event)| RewardEventBin {
            order,
            event_id: event.event_id,
            random_position: event.random_position,
            guid: event.guid,
            ..RewardEventBin::default()
        });
    let suites = snapshot
        .suites
        .iter()
        .map(|(scene, suites)| SceneSuitesBin {
            scene: scene.0,
            summon_suites: suites
                .iter()
                .map(|&(suite_id, guid)| SuiteBin {
                    suite_id,
                    guid,
                    ..SuiteBin::default()
                })
                .collect(),
            ..SceneSuitesBin::default()
        });
    let snapshot_bin = HomeSnapshotBin {
        cur_module: snapshot.cur_module.map_or(0, |module| module.0),
        module_comfort: snapshot
            .comfort
            .iter()
            .map(|(module, &comfort)| (module.0, comfort))
            .collect(),
        trust_level: snapshot.trust_level,
        deployed: snapshot.deployed.iter().map(|avatar| avatar.0).collect(),
        suites: suites.collect(),
        furniture_counts: snapshot
            .furniture_counts
            .iter()
            .map(|(item, &count)| (item.0, count))
            .collect(),
        exp: snapshot.exp,
        room_scene: snapshot.room_scene.0,
        block_comfort: snapshot.block_comfort.clone(),
        room_comfort: snapshot.room_comfort,
        arranged_suites: snapshot.arranged_suites.iter().copied().collect(),
        mark_points: snapshot.mark_points.clone(),
        ..HomeSnapshotBin::default()
    };
    HomeCompBin {
        first_module: unlock.first_module.map_or(0, |module| module.0),
        modules: ids(&unlock.modules),
        seen_modules: ids(&unlock.seen_modules),
        formulas: unlock.formulas.iter().map(|item| item.0).collect(),
        suites: unlock.suites.iter().copied().collect(),
        bgms: unlock.bgms.iter().copied().collect(),
        friend_option: unlock.friend_option.0,
        level_rewards_taken: rewards.taken.iter().copied().collect(),
        coin: accrual_bin(resources.coin),
        fetter: accrual_bin(resources.fetter),
        make_slots: making.slots.iter().map(slot_bin).collect(),
        make_times: making
            .make_times
            .iter()
            .map(|(item, &n)| (item.0, n))
            .collect(),
        helped_by: helped_by.collect(),
        unlocked_make_slots: making.unlocked_slots,
        helps_given: making
            .helps_given
            .iter()
            .map(|(owner, &n)| (owner.0, n))
            .collect(),
        shop: Some(LimitedShopInfoBin {
            last_refresh_ms: shop.last_refresh.0,
            djinn: djinn.collect(),
            ..LimitedShopInfoBin::default()
        }),
        companions: companion_bins.collect(),
        pending_rewards: pending_rewards.collect(),
        snapshot: Some(snapshot_bin),
        entered_scenes: unlock.scenes.iter().map(scene_bin).collect(),
        blueprint_slots: blueprints.slots.iter().map(blueprint_bin).collect(),
        allow_friend_copy: blueprints.friend_copy.allow_copy,
        need_owner_confirm: blueprints.friend_copy.owner_confirms,
        wood_exchanges: woods.0.iter().map(wood_bin).collect(),
        ..HomeCompBin::default()
    }
}

fn scene_bin(
    ((module, scene), blocks): (&(HomeModuleId, SceneId), &BTreeSet<u32>),
) -> PlayerHomeSceneBin {
    PlayerHomeSceneBin {
        module: module.0,
        scene: scene.0,
        granted_blocks: blocks.iter().copied().collect(),
        ..PlayerHomeSceneBin::default()
    }
}

fn blueprint_bin((slot, filled): (&BlueprintSlotId, &BlueprintSlot)) -> BlueprintSlotBin {
    BlueprintSlotBin {
        slot_id: slot.0,
        share_code: filled.share_code.clone(),
        module: filled.placement.module.0,
        scene: filled.placement.scene.0,
        block: filled.placement.block,
        created_secs: filled.created_secs,
        deny_copy: !filled.copy.allowed(),
        saved_from_other: filled.origin == SlotOrigin::SavedFromOther,
        ..BlueprintSlotBin::default()
    }
}

fn wood_bin((wood, record): (&ItemId, &WoodRecord)) -> WoodExchangeBin {
    WoodExchangeBin {
        wood_id: wood.0,
        exchanged: record.exchanged,
        last_refresh_secs: record.last_refresh_secs,
        ..WoodExchangeBin::default()
    }
}

fn wood_entry(bin: WoodExchangeBin) -> (ItemId, WoodRecord) {
    let record = WoodRecord {
        exchanged: bin.exchanged,
        last_refresh_secs: bin.last_refresh_secs,
    };
    (ItemId(bin.wood_id), record)
}

fn blueprint_entry(bin: BlueprintSlotBin) -> (BlueprintSlotId, BlueprintSlot) {
    let placement = Placement {
        module: HomeModuleId(bin.module),
        scene: SceneId(bin.scene),
        block: bin.block,
    };
    let filled = BlueprintSlot {
        share_code: bin.share_code,
        placement,
        created_secs: bin.created_secs,
        copy: CopyOption::from_allowed(!bin.deny_copy),
        origin: SlotOrigin::from_saved(bin.saved_from_other),
    };
    (BlueprintSlotId(bin.slot_id), filled)
}

fn scene_entry(bin: PlayerHomeSceneBin) -> ((HomeModuleId, SceneId), BTreeSet<u32>) {
    let key = (HomeModuleId(bin.module), SceneId(bin.scene));
    (key, bin.granted_blocks.into_iter().collect())
}

fn from_bin(bin: HomeCompBin) -> HomeParts {
    let module = |id: u32| (id != 0).then_some(HomeModuleId(id));
    let unlock = HomeUnlock {
        first_module: module(bin.first_module),
        modules: bin.modules.into_iter().map(HomeModuleId).collect(),
        seen_modules: bin.seen_modules.into_iter().map(HomeModuleId).collect(),
        formulas: bin.formulas.into_iter().map(ItemId).collect(),
        suites: bin.suites.into_iter().collect(),
        bgms: bin.bgms.into_iter().collect(),
        friend_option: FriendEnterHomeOption(bin.friend_option),
        scenes: bin.entered_scenes.into_iter().map(scene_entry).collect(),
    };
    let helped_by = bin.helped_by.into_iter().map(|help| HelpRecord {
        uid: Uid(help.uid),
        name: help.name,
        icon: help.icon,
        time_secs: help.time_secs,
    });
    let making = FurnitureMaking {
        slots: bin.make_slots.into_iter().map(make_slot).collect(),
        make_times: bin
            .make_times
            .into_iter()
            .map(|(item, n)| (ItemId(item), n))
            .collect(),
        helped_by: helped_by.collect(),
        unlocked_slots: bin.unlocked_make_slots,
        helps_given: bin
            .helps_given
            .into_iter()
            .map(|(owner, n)| (Uid(owner), n))
            .collect(),
    };
    let shop_bin = bin.shop.unwrap_or_default();
    let djinn = shop_bin.djinn.into_iter().map(|spot| DjinnSpot {
        module: HomeModuleId(spot.module),
        scene: SceneId(spot.scene),
        block: spot.block,
        index: spot.index,
    });
    let shop = LimitedShopInfo {
        last_refresh: UnixMillis(shop_bin.last_refresh_ms),
        djinn: djinn.collect(),
    };
    let mut companions = Companions::default();
    for companion in bin.companions {
        let avatar_id = AvatarId(companion.avatar_id);
        if !companion.finished_talks.is_empty() {
            let talks = companion.finished_talks.into_iter().collect();
            companions.talks.insert(avatar_id, talks);
        }
        if !companion.finished_events.is_empty() {
            let events = companion.finished_events.into_iter().collect();
            companions.finished_events.insert(avatar_id, events);
        }
    }
    for event in bin.pending_rewards {
        let pending = RewardEvent {
            event_id: event.event_id,
            random_position: event.random_position,
            guid: event.guid,
        };
        companions.pending.insert(event.order, pending);
    }
    let snapshot_bin = bin.snapshot.unwrap_or_default();
    let suites = snapshot_bin
        .suites
        .into_iter()
        .map(|scene| (SceneId(scene.scene), suite_pairs(scene.summon_suites)));
    let snapshot = HomeSnapshot {
        cur_module: module(snapshot_bin.cur_module),
        comfort: snapshot_bin
            .module_comfort
            .into_iter()
            .map(|(module, comfort)| (HomeModuleId(module), comfort))
            .collect(),
        trust_level: snapshot_bin.trust_level,
        deployed: snapshot_bin.deployed.into_iter().map(AvatarId).collect(),
        suites: suites.collect(),
        furniture_counts: snapshot_bin
            .furniture_counts
            .into_iter()
            .map(|(item, count)| (ItemId(item), count))
            .collect(),
        exp: snapshot_bin.exp,
        room_scene: SceneId(snapshot_bin.room_scene),
        block_comfort: snapshot_bin.block_comfort,
        room_comfort: snapshot_bin.room_comfort,
        arranged_suites: snapshot_bin.arranged_suites.into_iter().collect(),
        mark_points: snapshot_bin.mark_points,
    };
    HomeParts {
        unlock,
        rewards: TrustRewards {
            taken: bin.level_rewards_taken.into_iter().collect(),
        },
        resources: RealmResources {
            coin: accrual(bin.coin),
            fetter: accrual(bin.fetter),
        },
        making,
        shop,
        companions,
        snapshot,
        blueprints: Blueprints {
            slots: bin
                .blueprint_slots
                .into_iter()
                .map(blueprint_entry)
                .collect(),
            friend_copy: FriendCopyOption {
                allow_copy: bin.allow_friend_copy,
                owner_confirms: bin.need_owner_confirm,
            },
        },
        woods: WoodExchanges(bin.wood_exchanges.into_iter().map(wood_entry).collect()),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::persist::{mark_dirty, restore_into, snapshot};

    use super::*;
    use crate::testing::Harness;

    fn filled() -> HomeParts {
        let modules = BTreeSet::from([HomeModuleId(1), HomeModuleId(4)]);
        let unlock = HomeUnlock {
            first_module: Some(HomeModuleId(1)),
            seen_modules: BTreeSet::from([HomeModuleId(1)]),
            modules,
            formulas: BTreeSet::from([ItemId(360101)]),
            suites: BTreeSet::from([31]),
            bgms: BTreeSet::from([101]),
            friend_option: FriendEnterHomeOption::DIRECT,
            scenes: BTreeMap::from([
                ((HomeModuleId(1), SceneId(2001)), BTreeSet::from([1, 2])),
                ((HomeModuleId(1), SceneId(2201)), BTreeSet::new()),
            ]),
        };
        let accrual = |stored| Accrual {
            stored,
            last_secs: 1_795_000_000,
            started: true,
        };
        let slot = MakeSlot {
            make_id: 38,
            avatar_id: AvatarId(10000003),
            begin_secs: 1_795_000_000,
            duration_secs: 50400,
            accelerated_secs: 600,
        };
        let help = HelpRecord {
            uid: Uid(10002),
            name: "Friend".to_owned(),
            icon: 1,
            time_secs: 1_795_000_100,
        };
        let spot = DjinnSpot {
            module: HomeModuleId(1),
            scene: SceneId(2001),
            block: 2,
            index: 3,
        };
        let event = RewardEvent {
            event_id: 2,
            random_position: 40,
            guid: 4411,
        };
        let companion = AvatarId(10000003);
        let wood = WoodRecord {
            exchanged: 12,
            last_refresh_secs: 1_795_000_300,
        };
        let blueprint = BlueprintSlot {
            share_code: "0000000042".to_owned(),
            placement: Placement {
                module: HomeModuleId(1),
                scene: SceneId(2001),
                block: 2,
            },
            created_secs: 1_795_000_200,
            copy: CopyOption::Denied,
            origin: SlotOrigin::SavedFromOther,
        };
        HomeParts {
            unlock,
            rewards: TrustRewards {
                taken: BTreeSet::from([2]),
            },
            resources: RealmResources {
                coin: accrual(120),
                fetter: accrual(6),
            },
            making: FurnitureMaking {
                slots: vec![
                    slot,
                    MakeSlot {
                        make_id: 39,
                        ..slot
                    },
                ],
                make_times: BTreeMap::from([(ItemId(360101), 2)]),
                helped_by: vec![help],
                unlocked_slots: 3,
                helps_given: BTreeMap::from([(Uid(10009), 1)]),
            },
            shop: LimitedShopInfo {
                last_refresh: UnixMillis(1_795_003_200_000),
                djinn: vec![spot],
            },
            companions: Companions {
                talks: BTreeMap::from([(companion, BTreeSet::from([6900301]))]),
                finished_events: BTreeMap::from([(companion, BTreeSet::from([1]))]),
                pending: BTreeMap::from([(2, event)]),
            },
            snapshot: HomeSnapshot {
                cur_module: Some(HomeModuleId(1)),
                comfort: BTreeMap::from([(HomeModuleId(1), 1200), (HomeModuleId(4), 30)]),
                trust_level: 3,
                deployed: vec![companion],
                suites: BTreeMap::from([(SceneId(2001), vec![(31, 4411)])]),
                furniture_counts: BTreeMap::from([(ItemId(360101), 3)]),
                exp: 640,
                room_scene: SceneId(2201),
                block_comfort: vec![1100, 0, 40],
                room_comfort: 60,
                arranged_suites: BTreeSet::from([31, 32]),
                mark_points: vec![0x2A, 0x00],
            },
            blueprints: Blueprints {
                slots: BTreeMap::from([(BlueprintSlotId(3), blueprint)]),
                friend_copy: FriendCopyOption {
                    allow_copy: true,
                    owner_confirms: true,
                },
            },
            woods: WoodExchanges(BTreeMap::from([(ItemId(101301), wood)])),
        }
    }

    #[test]
    fn home_state_round_trips() {
        let parts = filled();

        let mut bytes = Vec::new();
        to_bin(&parts).encode(&mut bytes);
        let loaded = from_bin(HomeCompBin::decode(&bytes[..]).unwrap());

        assert_eq!(loaded, parts);
    }

    /// A bare home root of `harness`'s world, restored from `envelope` so it has a save cursor.
    fn home_root(harness: &mut Harness, envelope: &SaveEnvelope) -> Entity {
        let root = harness.world.spawn_empty().id();
        let registry = harness.registry.clone();
        let home = PersistScope::Home;
        restore_into(&mut harness.world, registry.persist(), root, home, envelope).unwrap();

        root
    }

    #[test]
    fn the_home_craft_copy_round_trips() {
        let mut harness = Harness::in_home_of(Uid(10009));
        let root = home_root(&mut harness, &SaveEnvelope::default());
        let slot = MakeSlot {
            make_id: 38,
            avatar_id: AvatarId(10000003),
            begin_secs: 1_795_000_000,
            duration_secs: 50400,
            accelerated_secs: 600,
        };
        let copy = HomeMakeCopy {
            slots: vec![
                slot,
                MakeSlot {
                    make_id: 39,
                    ..slot
                },
            ],
        };
        harness.world.entity_mut(root).insert(copy.clone());

        mark_dirty(&mut harness.world, root);
        let registry = harness.registry.clone();
        let saved = snapshot(&mut harness.world, registry.persist(), root).unwrap();
        let mut loaded = Harness::in_home_of(Uid(10009));
        let loaded_root = home_root(&mut loaded, &saved.envelope);

        assert!(saved.envelope.components.contains_key(MAKE_COPY.tag));
        assert_eq!(loaded.world.get::<HomeMakeCopy>(loaded_root), Some(&copy));
    }

    #[test]
    fn an_empty_save_loads_as_no_home() {
        let loaded = from_bin(HomeCompBin::default());

        assert_eq!(loaded, HomeParts::default());
    }
}
