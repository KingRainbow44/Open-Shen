//! World drop items, official `TrifleComp`: the drop split, spawning, pickup and expiry.

use std::f32::consts::TAU;
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ActionReasonType, Equip, Furniture, GadgetBornType, Item, Material, Reliquary, TrifleGadget,
    VisionType, Weapon, equip, item, scene_gadget_info,
};
use open_shen_resources::{MaterialType, ResourcePack};
use open_shen_types::{
    EntityCategory, EntityId, GadgetId, ItemCount, ItemId, ItemLimitType, LifeState, Uid, Vec3,
};
use open_shen_world_combat::Life;
use open_shen_world_scene::aoi::{SpawnRoom, Visibility, room_of};
use open_shen_world_scene::authority::AuthorityRule;
use open_shen_world_scene::entity::{SpawnId, SpawnSpec, Transform, VisionContext, spawn_entities};
use open_shen_world_scene::ids::InScene;
use tracing::warn;

use crate::consts::GadgetType;
use crate::gadget::{
    Gadget, GadgetStateComp, Interactable, StateBeginTime, leave_dead, now_s, vision_level,
};
use crate::monster::Monster;

/// `[game.world.drop]`; `max_split_count` is official `MAX_SPLIT_COUNT`, 30 in recorded drops.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DropConfig {
    pub max_split_count: u32,
}

impl Default for DropConfig {
    fn default() -> Self {
        Self {
            max_split_count: 30,
        }
    }
}

/// Official reads the gadget config's `timer.life_time`, which nothing parses yet.
pub const TRIFLE_LIFETIME: Duration = Duration::from_secs(600);

/// Avatar, adventure and fetter exp, hard-coded in official `checkIsDirectAddDropItem`.
const BAG_ITEMS: [ItemId; 3] = [ItemId(101), ItemId(102), ItemId(105)];

const DEFAULT_GADGET: &str = "CONST_VALUE_DEFAULT_MATERIAL_GADGET_ID";

const MEET: VisionContext = VisionContext {
    kind: VisionType::MEET,
    param: 0,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landing {
    Bag,
    Ground,
    /// In the bag, plus a fake trifle that only plays the pickup.
    ShownInBag,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Landed {
    pub item: ItemCount,
    pub landing: Landing,
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trifle {
    pub item: ItemCount,
    /// What dropped it; it may be gone already.
    pub source: EntityId,
    /// The drop's reason, which the pickup grants under.
    pub reason: ActionReasonType,
    /// The drop's item limit type, which the pickup counts under.
    pub item_limit: ItemLimitType,
    pub fake: bool,
}

/// Official `TrifleEvent`, fake trifles too; only official's gacha activity reads it, by item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TriflePicked {
    pub uid: Uid,
    pub item: ItemId,
}

impl Event for TriflePicked {}

/// Read before the source leaves the scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropOrigin {
    pub scene: Entity,
    pub pos: Vec3,
    pub rot: Vec3,
    pub source: EntityId,
    pub born: GadgetBornType,
    pub owner: Uid,
    pub reason: ActionReasonType,
    /// The item limit type the drop counts under; `drop_origin` leaves it none.
    pub item_limit: ItemLimitType,
    /// Official `Scene::dropItem` takes the source's room.
    pub room: u32,
}

/// Official `checkIsDirectAddDropItem`, plus its fake trifle for absorbates and wood.
pub fn landing(pack: &ResourcePack, item: ItemId) -> Landing {
    if BAG_ITEMS.contains(&item) {
        return Landing::Bag;
    }
    match pack.item().materials.get(item) {
        Some(row) if row.auto_enter_bag == Some(true) => match row.material_type {
            MaterialType::FakeAbsorbate | MaterialType::Wood => Landing::ShownInBag,
            _ => Landing::Bag,
        },
        _ => Landing::Ground,
    }
}

/// Official `dropAndSplitItems`, then `createItemBatch`'s one item per equipment piece, in order.
pub fn split_drops(pack: &ResourcePack, items: &[ItemCount], max_split_count: u32) -> Vec<Landed> {
    let mut lines = Vec::with_capacity(items.len());
    for line in items {
        let split = pack
            .item()
            .materials
            .get(line.item)
            .is_some_and(|row| row.is_split_drop);
        let equipment = pack.weapon().weapons.contains(line.item)
            || pack.item().reliquaries.contains(line.item);
        let piece = ItemCount {
            item: line.item,
            count: 1,
        };
        if equipment {
            lines.extend(std::iter::repeat_n(piece, line.count as usize));
        } else if split {
            let pieces = line.count.min(max_split_count);
            lines.extend(std::iter::repeat_n(piece, pieces as usize));
            if pieces < line.count {
                lines.push(ItemCount {
                    item: line.item,
                    count: line.count - pieces,
                });
            }
        } else {
            lines.push(*line);
        }
    }

    lines
        .into_iter()
        .map(|item| Landed {
            item,
            landing: landing(pack, item.item),
        })
        .collect()
}

pub fn bag_items(drops: &[Landed]) -> Vec<ItemCount> {
    drops
        .iter()
        .filter(|drop| drop.landing != Landing::Ground)
        .map(|drop| drop.item)
        .collect()
}

/// Official `getBornTypeFromSourceEntity` picks the born type; `None` off the scene.
pub fn drop_origin(
    world: &World,
    source: Entity,
    owner: Uid,
    reason: ActionReasonType,
) -> Option<DropOrigin> {
    let in_scene = world.get::<InScene>(source)?;
    let transform = world.get::<Transform>(source).copied().unwrap_or_default();
    let alive = world
        .get::<Life>(source)
        .is_some_and(|life| life.state == LifeState::Alive);
    let born = if world.get::<Monster>(source).is_some() && alive {
        GadgetBornType::MONSTER_HIT
    } else if world.get::<Monster>(source).is_some() {
        GadgetBornType::MONSTER_DIE
    } else if world.get::<Gadget>(source).is_some() {
        GadgetBornType::GADGET
    } else if world.get::<Avatar>(source).is_some() {
        GadgetBornType::PLAYER
    } else {
        GadgetBornType::NONE
    };

    Some(DropOrigin {
        scene: in_scene.scene,
        pos: transform.pos,
        rot: transform.rot,
        source: in_scene.id,
        born,
        owner,
        reason,
        item_limit: ItemLimitType::NONE,
        room: room_of(world, source),
    })
}

/// One owner-only trifle per ground or shown line; a gadget the excel lacks is skipped.
pub fn spawn_world_drops(world: &mut World, origin: &DropOrigin, drops: &[Landed]) -> Vec<Entity> {
    let mut spawned = Vec::new();
    for (index, drop) in drops.iter().enumerate() {
        if drop.landing == Landing::Bag {
            continue;
        }
        let at = DropOrigin {
            pos: scatter(world, origin.pos, index),
            ..*origin
        };
        let fake = drop.landing == Landing::ShownInBag;
        let lifetime = Some(TRIFLE_LIFETIME);
        spawned.extend(spawn_trifle(world, &at, drop.item, fake, lifetime));
    }

    spawned
}

/// Official `createTrifle` at `origin.pos`; None for an unknown gadget, kept without `lifetime`.
pub fn spawn_trifle(
    world: &mut World,
    origin: &DropOrigin,
    item: ItemCount,
    fake: bool,
    lifetime: Option<Duration>,
) -> Option<Entity> {
    let data = world.resource::<GameData>().0.clone();
    let gadget_id = gadget_of(&data, item.item);
    let Some(row) = data.gadget().gadgets.get(gadget_id) else {
        warn!(
            "item {} drops as gadget {gadget_id}, which is not in the excel",
            item.item
        );
        return None;
    };

    let level = vision_level(world, &row.vision_level);
    let gadget = Gadget {
        gadget_id,
        kind: GadgetType::from_name(&row.gadget_type),
        born: origin.born,
        owner: None,
        mark_flag: 0,
        interact_id: None,
    };
    let trifle = Trifle {
        item,
        source: origin.source,
        reason: origin.reason,
        item_limit: origin.item_limit,
        fake,
    };
    let begin = StateBeginTime(now_s(world));
    let entity = world
        .spawn((
            gadget,
            GadgetStateComp(0),
            begin,
            Interactable::Enabled,
            trifle,
            SpawnRoom(origin.room),
        ))
        .id();

    let spec = SpawnSpec {
        scene: origin.scene,
        category: EntityCategory::Gadget,
        transform: Transform {
            pos: origin.pos,
            rot: origin.rot,
        },
        visibility: Visibility::OwnerOnly {
            uid: origin.owner,
            level,
        },
        authority: AuthorityRule::Viewer,
        id: SpawnId::Allocate,
    };
    if let Err(error) = spawn_entities(world, vec![(Some(entity), spec)], MEET) {
        warn!("item {} not dropped: {error}", item.item);
        world.despawn(entity);
        return None;
    }

    if let Some(lifetime) = lifetime {
        schedule_expiry(world, entity, lifetime);
    }

    Some(entity)
}

/// Official `createTrifle`: the item's own gadget, else the default material gadget.
fn gadget_of(pack: &ResourcePack, item: ItemId) -> GadgetId {
    let own = if let Some(weapon) = pack.weapon().weapons.get(item) {
        weapon.gadget_id
    } else if let Some(relic) = pack.item().reliquaries.get(item) {
        relic.gadget_id
    } else {
        pack.item()
            .materials
            .get(item)
            .map_or(GadgetId(0), |row| row.gadget_id)
    };
    if own.0 != 0 {
        return own;
    }
    GadgetId(pack.item().const_values.u32(DEFAULT_GADGET).unwrap_or(0))
}

/// Official `randDropItemPoint`: the ring widens with the line's place in the drop.
pub fn scatter(world: &mut World, origin: Vec3, index: usize) -> Vec3 {
    let outer = 6.0 - 5.0 / (index as f32 + 1.0);
    let mut rng = world.resource_mut::<WorldRng>();
    let angle = unit(&mut rng) * TAU;
    let distance = 0.1 + unit(&mut rng) * (outer - 0.1);

    Vec3::new(
        origin.x + angle.cos() * distance,
        origin.y,
        origin.z + angle.sin() * distance,
    )
}

/// In `[0, 1)`: 24 bits, since an `f32` rounds a full `u32` ratio up to 1.
pub(crate) fn unit(rng: &mut WorldRng) -> f32 {
    (rng.next_u32() >> 8) as f32 / (1u32 << 24) as f32
}

fn schedule_expiry(world: &mut World, trifle: Entity, lifetime: Duration) {
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: lifetime,
        repeat: Repeat::Once,
        owner: trifle,
        callback: expire,
        payload: 0,
    };
    if let Err(error) = schedule(world, spec) {
        warn!("trifle {trifle} will not expire: {error}");
    }
}

/// Official `TrifleComp::onUpdateTimer`.
fn expire(world: &mut World, fired: Fired) {
    leave_dead(world, fired.owner);
}

pub(crate) fn picked(world: &mut World, trifle: Entity, uid: Uid) {
    if let Some(held) = world.get::<Trifle>(trifle) {
        let item = held.item.item;
        emit(world, TriflePicked { uid, item });
    }
}

/// Official `TrifleComp::interact` ends in `changeLifeState(LIFE_DEAD)` and `VISION_DIE`.
pub(crate) fn pick_up(world: &mut World, trifle: Entity) {
    leave_dead(world, trifle);
}

/// Guid 0 and a level 1 piece: official sends the created item's guid and rolled stats.
pub(crate) fn content(pack: &ResourcePack, trifle: &Trifle) -> scene_gadget_info::Content {
    let ItemCount { item, count } = trifle.item;
    let equip = |detail| {
        item::Detail::Equip(Equip {
            detail: Some(detail),
            ..Equip::default()
        })
    };
    let detail = if pack.weapon().weapons.contains(item) {
        equip(equip::Detail::Weapon(Weapon {
            level: 1,
            ..Weapon::default()
        }))
    } else if pack.item().reliquaries.contains(item) {
        equip(equip::Detail::Reliquary(Reliquary {
            level: 1,
            ..Reliquary::default()
        }))
    } else if pack.item().furniture.contains(item) {
        item::Detail::Furniture(Furniture {
            count,
            ..Furniture::default()
        })
    } else {
        item::Detail::Material(Material {
            count,
            ..Material::default()
        })
    };
    scene_gadget_info::Content::TrifleGadget(TrifleGadget {
        item: Some(Item {
            item_id: item.0,
            detail: Some(detail),
            ..Item::default()
        }),
        ..TrifleGadget::default()
    })
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        SceneEntityAppearNotify, TrifleGadget, VisionType, equip, item, scene_entity_info,
    };
    use open_shen_resources::{ItemTables, MaterialRow, Table as ResourceTable};
    use open_shen_world_scene::aoi::{PlayerView, Visibility};
    use open_shen_world_scene::entity::Transform;
    use open_shen_world_scene::ids::InScene;

    use super::*;
    use crate::gadget::{Gadget, Interactable};
    use crate::gather::Gather;
    use crate::interact::{
        InteractEffect, InteractKind, InteractLogRecord, InteractOp, InteractReward, apply, plan,
    };
    use crate::testing::{
        COIN, DEFAULT_DROP, FAKE, FAKE_DROP, GUEST, Harness, LOST, MORA, MORA_DROP, ORE, ORE_DROP,
        OWNER, PARTICLE, RELIC, RELIC_DROP, SIGIL, SWORD, SWORD_DROP, pack,
    };

    const AT: Vec3 = Vec3::new(150.0, 7.0, 150.0);
    const SOURCE: EntityId = EntityId::from_raw(0x0800_0123);
    const REASON: ActionReasonType = ActionReasonType::OPEN_CHEST;
    const LIMIT: ItemLimitType = ItemLimitType::BOSS_MONSTER_DIE;

    fn count(item: ItemId, count: u32) -> ItemCount {
        ItemCount { item, count }
    }

    fn ground(item: ItemId, n: u32) -> Landed {
        Landed {
            item: count(item, n),
            landing: Landing::Ground,
        }
    }

    #[test]
    fn items_101_102_and_105_and_auto_enter_bag_materials_land_in_the_bag() {
        let pack = pack();
        for item in [ItemId(101), ItemId(102), ItemId(105), SIGIL] {
            assert_eq!(landing(&pack, item), Landing::Bag, "{item}");
        }
    }

    #[test]
    fn a_material_whose_column_says_no_auto_enter_bag_lands_on_the_ground() {
        let row = MaterialRow {
            id: SIGIL,
            auto_enter_bag: Some(false),
            ..MaterialRow::default()
        };
        let materials = ResourceTable::from_rows("MaterialExcelConfigData.json", vec![row]);
        let mut pack = pack();
        pack.set_item(ItemTables {
            materials: materials.unwrap(),
            ..ItemTables::default()
        });

        assert_eq!(landing(&pack, SIGIL), Landing::Ground);
    }

    #[test]
    fn a_fake_absorbate_or_wood_bag_item_is_shown_in_the_bag() {
        assert_eq!(landing(&pack(), FAKE), Landing::ShownInBag);
    }

    #[test]
    fn weapons_artifacts_and_plain_materials_land_on_the_ground() {
        let pack = pack();
        for item in [MORA, ORE, PARTICLE, COIN, SWORD, RELIC, ItemId(999)] {
            assert_eq!(landing(&pack, item), Landing::Ground, "{item}");
        }
    }

    #[test]
    fn a_split_drop_material_becomes_single_count_lines_up_to_the_cap_then_the_rest() {
        let pack = pack();
        let split = split_drops(&pack, &[count(ORE, 5)], 3);
        let ore = |n| ground(ORE, n);
        assert_eq!(split, [ore(1), ore(1), ore(1), ore(2)]);

        let under = split_drops(&pack, &[count(ORE, 2)], 3);
        assert_eq!(under, [ore(1), ore(1)]);
    }

    #[test]
    fn the_default_split_cap_lands_35_pieces_as_31_trifles_as_recorded() {
        let cap = DropConfig::default().max_split_count;

        let split = split_drops(&pack(), &[count(ORE, 35)], cap);

        assert_eq!(split.len(), 31);
        assert_eq!(split[30], ground(ORE, 5));
    }

    #[test]
    fn weapons_and_artifacts_drop_one_line_per_piece_and_other_lines_stay_whole() {
        let items = [count(MORA, 300), count(SWORD, 2), count(RELIC, 2)];
        let split = split_drops(&pack(), &items, 1);
        let pieces = [
            ground(SWORD, 1),
            ground(SWORD, 1),
            ground(RELIC, 1),
            ground(RELIC, 1),
        ];
        assert_eq!(split[0], ground(MORA, 300));
        assert_eq!(split[1..], pieces);
    }

    #[test]
    fn bag_items_keep_bag_and_shown_lines_in_order() {
        let drops = split_drops(
            &pack(),
            &[
                count(SIGIL, 2),
                count(MORA, 5),
                count(FAKE, 1),
                count(ItemId(102), 3),
            ],
            10,
        );
        assert_eq!(
            bag_items(&drops),
            [count(SIGIL, 2), count(FAKE, 1), count(ItemId(102), 3)]
        );
    }

    struct Fixture {
        harness: Harness,
        scene: Entity,
    }

    fn fixture() -> Fixture {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        harness.sent::<SceneEntityAppearNotify>();

        Fixture { harness, scene }
    }

    impl Fixture {
        fn origin(&self) -> DropOrigin {
            DropOrigin {
                scene: self.scene,
                pos: AT,
                rot: Vec3::new(0.0, 90.0, 0.0),
                source: SOURCE,
                born: GadgetBornType::GADGET,
                owner: OWNER,
                reason: REASON,
                item_limit: LIMIT,
                room: 0,
            }
        }

        fn drop(&mut self, drops: &[Landed]) -> Vec<Entity> {
            let origin = self.origin();
            let spawned = spawn_world_drops(&mut self.harness.world, &origin, drops);
            self.harness.settle();
            spawned
        }

        fn sees(&self, uid: Uid, entity: Entity) -> bool {
            let player = self.harness.player(uid);
            let view = self.harness.world.get::<PlayerView>(player).unwrap();
            view.visible.contains_key(&entity)
        }
    }

    #[test]
    fn a_monster_drops_born_from_its_death_or_while_alive_from_a_hit() {
        let mut fixture = fixture();
        let monster = Monster {
            monster_id: crate::testing::HILI,
            kind: crate::monster::MonsterKind::Ordinary,
            born: open_shen_proto::game::MonsterBornType::DEFAULT,
            level: 1,
            pose_id: 0,
            init_pose_id: 0,
            affixes: Vec::new(),
            is_elite: false,
            title_id: 0,
            special_name_id: 0,
            ai_config_id: 0,
            drop: None,
            drop_tag: None,
            drop_limit: ItemLimitType::NONE,
            weapons: Vec::new(),
        };
        let in_scene = InScene {
            scene: fixture.scene,
            id: SOURCE,
        };
        let world = &mut fixture.harness.world;
        let source = world.spawn((monster, in_scene)).id();

        let origin = drop_origin(world, source, OWNER, REASON).unwrap();
        assert_eq!(origin.born, GadgetBornType::MONSTER_DIE);

        world
            .entity_mut(source)
            .insert(open_shen_world_combat::Life::ALIVE);
        let origin = drop_origin(world, source, OWNER, REASON).unwrap();
        assert_eq!(origin.born, GadgetBornType::MONSTER_HIT);
    }

    #[test]
    fn each_ground_line_spawns_a_trifle_only_its_owner_sees() {
        let mut fixture = fixture();
        fixture.harness.add_guest();
        let scene = fixture.scene;
        fixture.harness.enter(GUEST, scene, AT);

        let spawned = fixture.drop(&[ground(MORA, 5), ground(ORE, 1)]);

        assert_eq!(spawned.len(), 2);
        for trifle in &spawned {
            assert!(fixture.sees(OWNER, *trifle));
            assert!(!fixture.sees(GUEST, *trifle));
            let world = &fixture.harness.world;
            assert!(matches!(
                world.get::<Visibility>(*trifle),
                Some(Visibility::OwnerOnly { uid: OWNER, .. })
            ));
            assert_eq!(
                world.get::<Interactable>(*trifle),
                Some(&Interactable::Enabled)
            );
        }
        let trifle = fixture.harness.world.get::<Trifle>(spawned[0]).unwrap();
        assert_eq!(
            *trifle,
            Trifle {
                item: count(MORA, 5),
                source: SOURCE,
                reason: REASON,
                item_limit: LIMIT,
                fake: false,
            }
        );
    }

    #[test]
    fn a_trifle_takes_its_items_gadget_or_the_default_material_gadget() {
        let mut fixture = fixture();
        let spawned = fixture.drop(&[
            ground(MORA, 1),
            ground(SWORD, 1),
            ground(RELIC, 1),
            ground(COIN, 1),
            ground(ItemId(999), 1),
        ]);
        let gadgets: Vec<_> = spawned
            .iter()
            .map(|trifle| {
                fixture
                    .harness
                    .world
                    .get::<Gadget>(*trifle)
                    .unwrap()
                    .gadget_id
            })
            .collect();
        assert_eq!(
            gadgets,
            [
                MORA_DROP,
                SWORD_DROP,
                RELIC_DROP,
                DEFAULT_DROP,
                DEFAULT_DROP
            ]
        );
    }

    #[test]
    fn a_trifle_lands_inside_the_official_scatter_ring() {
        let mut fixture = fixture();
        let lines: Vec<Landed> = (0..12).map(|_| ground(MORA, 1)).collect();
        let spawned = fixture.drop(&lines);
        for (index, trifle) in spawned.iter().enumerate() {
            let transform = fixture.harness.world.get::<Transform>(*trifle).unwrap();
            let flat = Vec3::new(transform.pos.x, AT.y, transform.pos.z);
            let distance = flat.distance(AT);
            let outer = 6.0 - 5.0 / (index as f32 + 1.0);
            assert_eq!(transform.pos.y, AT.y);
            assert!(
                (0.1 - 1e-4..outer + 1e-4).contains(&distance),
                "{index}: {distance}"
            );
            assert_eq!(transform.rot, Vec3::new(0.0, 90.0, 0.0));
        }
    }

    #[test]
    fn a_trifle_appears_with_its_item_and_source_in_the_gadget_info() {
        let mut fixture = fixture();
        fixture.drop(&[ground(ORE, 1), ground(SWORD, 1)]);
        let appeared = fixture.harness.sent::<SceneEntityAppearNotify>();
        assert_eq!(appeared.len(), 2, "one enter scene per trifle, as official");
        let mut gadgets = Vec::new();
        for (to, notify) in appeared {
            assert_eq!(to, Recipient::Player(OWNER));
            assert_eq!(notify.appear_type, VisionType::MEET);
            let [info] = notify.entity_list.as_slice() else {
                panic!("one entity per notify: {notify:?}");
            };
            let Some(scene_entity_info::Entity::Gadget(gadget)) = &info.entity else {
                panic!("not a gadget: {info:?}");
            };
            gadgets.push(gadget.clone());
        }
        assert_eq!(gadgets[0].gadget_id, ORE_DROP.0);
        assert_eq!(gadgets[0].owner_entity_id, SOURCE.raw());
        assert_eq!(gadgets[0].born_type, GadgetBornType::GADGET);
        assert!(gadgets[0].is_enable_interact);
        let Some(scene_gadget_info::Content::TrifleGadget(TrifleGadget {
            item: Some(ore), ..
        })) = &gadgets[0].content
        else {
            panic!("no trifle content: {:?}", gadgets[0].content);
        };
        assert_eq!(ore.item_id, ORE.0);
        let Some(item::Detail::Material(material)) = &ore.detail else {
            panic!("not a material: {ore:?}");
        };
        assert_eq!(material.count, 1);
        let Some(scene_gadget_info::Content::TrifleGadget(TrifleGadget {
            item: Some(sword), ..
        })) = &gadgets[1].content
        else {
            panic!("no trifle content");
        };
        let Some(item::Detail::Equip(equip)) = &sword.detail else {
            panic!("not equipment: {sword:?}");
        };
        let Some(equip::Detail::Weapon(weapon)) = &equip.detail else {
            panic!("not a weapon: {equip:?}");
        };
        assert_eq!(weapon.level, 1);
    }

    #[test]
    fn a_trifle_has_no_kind_component_whatever_its_gadget_type() {
        let mut fixture = fixture();
        let spawned = fixture.drop(&[ground(ORE, 1)]);
        assert!(fixture.harness.world.get::<Gather>(spawned[0]).is_none());
    }

    #[test]
    fn a_trifle_starts_its_state_clock_at_the_spawn() {
        let mut fixture = fixture();
        fixture.harness.advance(Duration::from_secs(5));
        let spawned = fixture.drop(&[ground(MORA, 1)]);

        let world = &fixture.harness.world;
        let begin = crate::state::state_begin_time(world, spawned[0]);
        assert_eq!(begin, Some(crate::gadget::now_s(world)));
    }

    #[test]
    fn a_trifle_whose_gadget_the_excel_lacks_is_skipped() {
        let mut fixture = fixture();
        let spawned = fixture.drop(&[ground(LOST, 1), ground(MORA, 1)]);
        assert_eq!(spawned.len(), 1);
        let trifle = fixture.harness.world.get::<Trifle>(spawned[0]).unwrap();
        assert_eq!(trifle.item.item, MORA);
    }

    #[test]
    fn a_bag_line_spawns_nothing_and_a_shown_line_spawns_a_fake_trifle() {
        let mut fixture = fixture();
        let drops = split_drops(&pack(), &[count(SIGIL, 1), count(FAKE, 1)], 10);
        let spawned = fixture.drop(&drops);
        assert_eq!(spawned.len(), 1);
        let world = &fixture.harness.world;
        assert_eq!(
            world.get::<Gadget>(spawned[0]).unwrap().gadget_id,
            FAKE_DROP
        );
        assert!(world.get::<Trifle>(spawned[0]).unwrap().fake);
    }

    fn pick(fixture: &Fixture, trifle: Entity, op: InteractOp) -> crate::interact::InteractPlan {
        let player = fixture.harness.player(OWNER);
        let id = fixture.harness.entity_id(trifle);
        plan(&fixture.harness.world, player, id, op).unwrap()
    }

    #[test]
    fn a_trifle_far_away_plans_its_pickup_without_a_distance_check() {
        let mut fixture = fixture();
        let trifle = fixture.drop(&[ground(ORE, 1)])[0];
        let far = Vec3::new(AT.x + 120.0, AT.y, AT.z);
        fixture
            .harness
            .world
            .get_mut::<Transform>(trifle)
            .unwrap()
            .pos = far;

        let planned = pick(&fixture, trifle, InteractOp::Finish);

        assert_eq!(planned.kind, InteractKind::PickItem);
        assert_eq!(planned.effect, InteractEffect::PickUp);
        let items = vec![count(ORE, 1)];
        let limit = crate::interact::ItemLimit::Trifle(LIMIT);
        assert_eq!(planned.reward, InteractReward::Items { items, limit });
    }

    #[test]
    fn a_trifle_far_away_folds_no_distance_log() {
        let mut fixture = fixture();
        let trifle = fixture.drop(&[ground(ORE, 1)])[0];
        let far = Vec3::new(AT.x + 120.0, AT.y, AT.z);
        fixture
            .harness
            .world
            .get_mut::<Transform>(trifle)
            .unwrap()
            .pos = far;
        let player = fixture.harness.player(OWNER);
        let id = fixture.harness.entity_id(trifle);

        crate::interact::record_distance(&mut fixture.harness.world, player, id);

        let record = fixture.harness.world.get::<InteractLogRecord>(player);
        assert!(record.is_none());
    }

    #[test]
    fn picking_up_a_trifle_kills_it_for_its_owner() {
        let mut fixture = fixture();
        let trifle = fixture.drop(&[ground(ORE, 1)])[0];
        let id = fixture.harness.entity_id(trifle);
        fixture.harness.sent::<SceneEntityAppearNotify>();

        let planned = pick(&fixture, trifle, InteractOp::Finish);
        apply(&mut fixture.harness.world, planned);
        fixture.harness.settle();

        fixture.harness.assert_died_then_left(id);
        assert!(fixture.harness.world.get_entity(trifle).is_err());
    }

    #[test]
    fn picking_up_a_trifle_or_a_fake_one_tells_the_picker_its_item() {
        let mut fixture = fixture();
        let fake = Landed {
            item: count(FAKE, 1),
            landing: Landing::ShownInBag,
        };
        let trifles = fixture.drop(&[ground(ORE, 1), fake]);

        for trifle in trifles {
            let planned = pick(&fixture, trifle, InteractOp::Finish);
            apply(&mut fixture.harness.world, planned);
        }
        fixture.harness.settle();

        let picked = [
            TriflePicked {
                uid: OWNER,
                item: ORE,
            },
            TriflePicked {
                uid: OWNER,
                item: FAKE,
            },
        ];
        assert_eq!(fixture.harness.events::<TriflePicked>(), picked);
    }

    #[test]
    fn a_fake_trifle_plans_no_reward() {
        let mut fixture = fixture();
        let trifle = fixture.drop(&[Landed {
            item: count(FAKE, 1),
            landing: Landing::ShownInBag,
        }])[0];
        let planned = pick(&fixture, trifle, InteractOp::Finish);
        assert_eq!(planned.reward, InteractReward::None);
        assert_eq!(planned.effect, InteractEffect::PickUp);
    }

    #[test]
    fn a_trifle_dies_and_leaves_once_its_lifetime_ends() {
        let mut fixture = fixture();
        let trifle = fixture.drop(&[ground(MORA, 1)])[0];
        let id = fixture.harness.entity_id(trifle);
        fixture.harness.sent::<SceneEntityAppearNotify>();

        fixture
            .harness
            .advance(TRIFLE_LIFETIME - Duration::from_secs(1));
        assert!(fixture.harness.world.get::<InScene>(trifle).is_some());

        fixture.harness.advance(Duration::from_secs(1));
        fixture.harness.assert_died_then_left(id);
    }

    #[test]
    fn a_trifle_without_a_lifetime_outlives_the_default_one() {
        let mut fixture = fixture();
        let origin = fixture.origin();
        let one = count(MORA, 1);
        let trifle = spawn_trifle(&mut fixture.harness.world, &origin, one, false, None).unwrap();
        fixture.harness.settle();

        fixture
            .harness
            .advance(TRIFLE_LIFETIME + Duration::from_secs(1));
        assert!(fixture.harness.world.get::<InScene>(trifle).is_some());
    }

    #[test]
    fn a_drop_takes_the_room_of_its_source() {
        use open_shen_world_scene::aoi::move_room;

        use crate::consts::GadgetState;
        use crate::gadget::{GadgetSpawn, spawn_gadget};
        use crate::testing::PLAIN;

        let mut harness = Harness::new(&[]);
        let room = harness.room();
        harness.enter(OWNER, room, AT);
        let spawn = GadgetSpawn {
            entity: None,
            scene: room,
            gadget_id: PLAIN,
            pos: AT,
            rot: Vec3::ZERO,
            born: GadgetBornType::NONE,
            state: GadgetState::DEFAULT,
            interact: Interactable::Enabled,
            owner: None,
            script: None,
            level: 1,
        };
        let source = spawn_gadget(&mut harness.world, spawn).unwrap();
        move_room(&mut harness.world, source, 2);

        let origin = drop_origin(&harness.world, source, OWNER, REASON).unwrap();
        let dropped = spawn_world_drops(&mut harness.world, &origin, &[ground(ORE, 1)]);

        assert_eq!(origin.room, 2);
        assert_eq!(room_of(&harness.world, dropped[0]), 2);
    }
}
