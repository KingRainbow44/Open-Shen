//! Avatar weapon entities: the hidden `Weapon` entity behind each weapon id of a field avatar.

use std::sync::atomic::{AtomicU32, Ordering};

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_types::{EntityCategory, EntityId, GadgetId, Guid, Uid};
use open_shen_world_ability::init_gadget_abilities;
use open_shen_world_combat::init_gadget_props;
use open_shen_world_scene::aoi::Visibility;
use open_shen_world_scene::authority::AuthorityRule;
use open_shen_world_scene::entity::{
    SpawnId, SpawnSpec, Transform, despawn_entities, spawn_entities,
};
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::team::{GunIds, OnField};
use tracing::debug;

use crate::ability::MEET;
use crate::gadget::DIE;

/// A weapon or gun of a field avatar, `ChildOf(holder)`, never saved.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeaponGadget {
    pub item: Entity,
    pub gadget_id: GadgetId,
    pub holder: Entity,
}

/// A weapon entity a field avatar should have right now.
struct Wanted {
    weapon: WeaponGadget,
    scene: Entity,
    id: EntityId,
    transform: Transform,
    uid: Uid,
}

/// React system: spawns, respawns or despawns field weapons to match what each field avatar holds.
pub(crate) fn sync_field_weapons(
    world: &mut World,
    held: &mut QueryState<(Entity, &WeaponGadget)>,
    fielded: &mut QueryState<Entity, With<OnField>>,
) {
    let held: Vec<(Entity, WeaponGadget)> = held
        .iter(world)
        .map(|(entity, weapon)| (entity, *weapon))
        .collect();
    let mut kept = Vec::with_capacity(held.len());
    for (entity, weapon) in held {
        if matches_wanted(world, entity, weapon) {
            kept.push(weapon);
        } else {
            remove(world, entity);
        }
    }

    let fielded: Vec<Entity> = fielded.iter(world).collect();
    for avatar in fielded {
        for wanted in wanted(world, avatar) {
            if !kept.contains(&wanted.weapon) {
                spawn(world, wanted);
            }
        }
    }
}

/// The guns of a shooter, then the weapon every avatar has.
fn wanted(world: &World, avatar: Entity) -> Vec<Wanted> {
    let mut wanted = wanted_guns(world, avatar).unwrap_or_default();
    wanted.extend(wanted_weapon(world, avatar));

    wanted
}

/// Each gun the scene info lists, under the id reserved for it.
fn wanted_guns(world: &World, avatar: Entity) -> Option<Vec<Wanted>> {
    let ids = &world.get::<GunIds>(avatar)?.0;
    let guns = &world.get::<AvatarSceneInfo>(avatar)?.0.tps_weapon_list;
    let scene = world.get::<InScene>(avatar)?.scene;
    let (_, uid) = owner_of(world, avatar)?;

    let transform = world.get::<Transform>(avatar).copied().unwrap_or_default();
    let guids = world.resource::<GuidIndex>();
    let mut wanted = Vec::new();
    for gun in guns {
        let guid = Guid(gun.guid);
        let (Some(item), Some(id)) = (guids.get(guid), ids.get(&guid)) else {
            continue;
        };
        let gadget_id = GadgetId(gun.gadget_id);
        wanted.push(Wanted {
            weapon: WeaponGadget { item, gadget_id, holder: avatar },
            scene,
            id: *id,
            transform,
            uid,
        });
    }

    Some(wanted)
}

fn wanted_weapon(world: &World, avatar: Entity) -> Option<Wanted> {
    let field = world.get::<OnField>(avatar)?;
    let in_scene = world.get::<InScene>(avatar)?;
    let item = world.get::<Equipment>(avatar)?.weapon?;
    let summary = world.get::<EquipSummary>(item)?;
    let row = world
        .resource::<GameData>()
        .0
        .weapon()
        .weapons
        .get(summary.item_id)?;
    let (_, uid) = owner_of(world, avatar)?;

    Some(Wanted {
        weapon: WeaponGadget { item, gadget_id: row.gadget_id, holder: avatar },
        scene: in_scene.scene,
        id: field.weapon_id,
        transform: world.get::<Transform>(avatar).copied().unwrap_or_default(),
        uid,
    })
}

fn matches_wanted(world: &World, entity: Entity, weapon: WeaponGadget) -> bool {
    let in_scene = world.get::<InScene>(entity);
    let mut wanted = wanted(world, weapon.holder).into_iter();

    wanted.any(|wanted| {
        wanted.weapon == weapon
            && in_scene.is_some_and(|at| at.scene == wanted.scene && at.id == wanted.id)
    })
}

/// Removes the weapon, hidden so no viewer hears of it.
fn remove(world: &mut World, weapon: Entity) {
    if world.get::<InScene>(weapon).is_some() {
        despawn_entities(world, &[weapon], DIE);
    } else {
        world.despawn(weapon);
    }
}

/// Spawns the weapon hidden, under the id reserved with the avatar.
fn spawn(world: &mut World, wanted: Wanted) {
    static REFUSED: AtomicU32 = AtomicU32::new(0);

    let weapon = world
        .spawn((wanted.weapon, ChildOf(wanted.weapon.holder)))
        .id();
    init_weapon(world, weapon, wanted.weapon.gadget_id, wanted.weapon.holder);
    let spec = SpawnSpec {
        scene: wanted.scene,
        category: EntityCategory::Weapon,
        transform: wanted.transform,
        visibility: Visibility::Hidden,
        authority: AuthorityRule::Owner(wanted.uid),
        id: SpawnId::Reserved(wanted.id),
    };

    if let Err(error) = spawn_entities(world, vec![(Some(weapon), spec)], MEET) {
        world.despawn(weapon);
        let count = REFUSED.fetch_add(1, Ordering::Relaxed) + 1;
        if count == 1 || count.is_power_of_two() {
            debug!("weapon of {} refused ({count} so far): {error}", wanted.uid);
        }
    }
}

/// A creature's level until something sets one, and nothing sets a weapon's.
const WEAPON_LEVEL: u32 = 1;

/// Initialises every weapon.
///
/// Props first, so ability modifiers act on them.
pub(crate) fn init_weapon(world: &mut World, weapon: Entity, gadget_id: GadgetId, owner: Entity) {
    init_weapon_props(world, weapon, gadget_id, owner);
    init_gadget_abilities(world, weapon, gadget_id);
}

/// Props at full HP, the owner's copied where the gadget has none.
fn init_weapon_props(world: &mut World, weapon: Entity, gadget_id: GadgetId, owner: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.gadget().gadgets.get(gadget_id) else {
        return;
    };
    init_gadget_props(world, weapon, row, WEAPON_LEVEL, Some(owner));
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_proto::game::VisionType;
    use open_shen_proto::game::{AvatarEquipChangeNotify, SceneEntityAppearNotify};
    use open_shen_resources::{
        AbilityConfigs, AbilityTables, ConfigAbility, ConfigEntity, EntityAbility, ResourcePack,
        Sites, Table, WeaponRow, WeaponTables,
    };
    use open_shen_types::{AbilityHash, EntityCategory, ItemId, LifeState, Vec3};
    use open_shen_world_ability::Abilities;
    use open_shen_world_combat::{FightProps, Life};
    use open_shen_world_scene::aoi::Visibility;
    use open_shen_world_scene::authority::AuthorityRule;
    use open_shen_world_scene::entity::{
        EntityKind, SpawnId, SpawnSpec, Transform, VisionContext, spawn_entities,
    };
    use open_shen_world_scene::ids::{EntityIdAlloc, EntityIndex, InScene, entity_by_id};
    use open_shen_world_scene::team::OnField;

    use super::*;
    use crate::testing::{Harness, OWNER, SWORD, SWORD_DROP, pack};

    const BOW: ItemId = ItemId(15101);
    const BOW_GADGET: GadgetId = GadgetId(50015101);

    fn two_weapon_pack() -> ResourcePack {
        let mut pack = pack();
        let rows = [(SWORD, SWORD_DROP), (BOW, BOW_GADGET)].map(|(id, gadget_id)| WeaponRow {
            id,
            gadget_id,
            ..WeaponRow::default()
        });
        pack.set_weapon(WeaponTables {
            weapons: Table::from_rows("WeaponExcelConfigData.json", rows.into()).unwrap(),
            ..WeaponTables::default()
        });

        pack
    }

    const SWORD_ABILITY: &str = "Weapon_Test_Sword";

    /// `two_weapon_pack` with the sword's gadget config granting `SWORD_ABILITY`.
    fn sword_ability_pack() -> ResourcePack {
        let config = ConfigAbility {
            name: SWORD_ABILITY.to_owned(),
            hash: AbilityHash::of(SWORD_ABILITY),
            is_dynamic: false,
            modifiers: Vec::new(),
            specials: BTreeMap::new(),
            sites: Sites::default(),
        };

        let gadget = ConfigEntity {
            abilities: vec![EntityAbility {
                ability_name: SWORD_ABILITY.to_owned(),
                ..EntityAbility::default()
            }],
            ..ConfigEntity::default()
        };

        let tables = AbilityTables {
            configs: AbilityConfigs::from_configs("test", [config]).unwrap(),
            gadgets: [("Weapon_Sword_Metal".to_owned(), gadget)].into(),
            ..AbilityTables::default()
        };

        let mut pack = two_weapon_pack();
        pack.set_ability(tables);

        pack
    }

    /// Mirrors `reserve_weapon_ids`.
    ///
    /// The harness's own weapon id shares the avatar's index.
    fn reserve_weapon_id(world: &mut World, scene: Entity) -> EntityId {
        let mut alloc = world.get::<EntityIdAlloc>(scene).unwrap().clone();
        let id = alloc
            .allocate(
                EntityCategory::Weapon,
                scene,
                world.resource::<EntityIndex>(),
            )
            .unwrap();
        world.entity_mut(scene).insert(alloc);

        id
    }

    struct Fixture {
        harness: Harness,
        scene: Entity,
        avatar: Entity,
    }

    impl Fixture {
        fn new() -> Self {
            Self::with_pack(two_weapon_pack())
        }

        fn with_pack(pack: ResourcePack) -> Self {
            let mut harness = Harness::with_data(&[], pack);
            let scene = harness.big_world();
            let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
            let weapon_id = reserve_weapon_id(&mut harness.world, scene);
            harness.world.get_mut::<OnField>(avatar).unwrap().weapon_id = weapon_id;
            harness.sent::<SceneEntityAppearNotify>();

            Self { harness, scene, avatar }
        }

        fn item(&mut self, item_id: ItemId) -> Entity {
            let summary = EquipSummary {
                item_id,
                level: 1,
                promote_level: 0,
                refinement: 1,
                affixes: Vec::new(),
            };
            self.harness.world.spawn(summary).id()
        }

        fn equip(&mut self, item_id: ItemId) -> Entity {
            let item = self.item(item_id);
            self.harness
                .world
                .entity_mut(self.avatar)
                .insert(Equipment { weapon: Some(item), ..Equipment::default() });
            self.harness.settle();

            item
        }

        fn weapon_id(&self) -> EntityId {
            self.harness
                .world
                .get::<OnField>(self.avatar)
                .unwrap()
                .weapon_id
        }

        fn weapons(&mut self) -> Vec<(Entity, WeaponGadget)> {
            let mut weapons = self.harness.world.query::<(Entity, &WeaponGadget)>();
            weapons
                .iter(&self.harness.world)
                .map(|(entity, weapon)| (entity, *weapon))
                .collect()
        }
    }

    #[test]
    fn a_weapon_entity_appears_with_the_id_041_allocated() {
        let mut fixture = Fixture::new();
        let item = fixture.equip(SWORD);

        let weapons = fixture.weapons();
        assert_eq!(weapons.len(), 1);
        let (weapon, gadget) = weapons[0];
        let world = &fixture.harness.world;
        assert_eq!(
            gadget,
            WeaponGadget {
                item,
                gadget_id: SWORD_DROP,
                holder: fixture.avatar,
            }
        );
        let in_scene = world.get::<InScene>(weapon).unwrap();
        assert_eq!(in_scene.scene, fixture.scene);
        assert_eq!(in_scene.id, fixture.weapon_id());
        assert_eq!(
            entity_by_id(world, fixture.scene, fixture.weapon_id()),
            Some(weapon)
        );
        assert_eq!(
            world.get::<EntityKind>(weapon),
            Some(&EntityKind(EntityCategory::Weapon))
        );
        assert_eq!(
            world.get::<ChildOf>(weapon).unwrap().parent(),
            fixture.avatar
        );
        assert_eq!(owner_of(world, weapon).map(|(_, uid)| uid), Some(OWNER));
        assert!(fixture.harness.sent::<SceneEntityAppearNotify>().is_empty());
    }

    #[test]
    fn a_field_weapon_spawns_with_its_config_props_at_full_hp() {
        let mut fixture = Fixture::new();
        fixture.equip(SWORD);

        let (weapon, _) = fixture.weapons()[0];
        let world = &fixture.harness.world;
        let props = world.get::<FightProps>(weapon).unwrap();
        assert_eq!((props.max_hp(), props.cur_hp()), (9_999_999.0, 9_999_999.0));
        let life = world.get::<Life>(weapon).unwrap();
        assert_eq!(life.state, LifeState::Alive);
    }

    #[test]
    fn a_field_weapon_holds_its_gadget_config_abilities() {
        let mut fixture = Fixture::with_pack(sword_ability_pack());
        fixture.equip(SWORD);

        let (weapon, _) = fixture.weapons()[0];
        let abilities = fixture.harness.world.get::<Abilities>(weapon).unwrap();
        let names: Vec<AbilityHash> = abilities
            .iter()
            .map(|instance| instance.config.hash)
            .collect();
        assert_eq!(names, [AbilityHash::of(SWORD_ABILITY)]);
    }

    #[test]
    fn changing_equipment_replaces_the_weapon_entity() {
        let mut fixture = Fixture::new();
        fixture.equip(SWORD);
        let old = fixture.weapons()[0].0;

        let bow = fixture.equip(BOW);

        let weapons = fixture.weapons();
        assert_eq!(weapons.len(), 1);
        let (weapon, gadget) = weapons[0];
        assert_ne!(weapon, old);
        assert!(fixture.harness.world.get_entity(old).is_err());
        assert_eq!((gadget.item, gadget.gadget_id), (bow, BOW_GADGET));
        let in_scene = fixture.harness.world.get::<InScene>(weapon).unwrap();
        assert_eq!(in_scene.id, fixture.weapon_id());
        assert!(fixture.harness.sent::<AvatarEquipChangeNotify>().is_empty());
    }

    #[test]
    fn a_shooter_s_gun_has_an_entity_with_its_gadget_s_abilities_beside_the_weapon() {
        use open_shen_proto::game::{SceneAvatarInfo, SceneWeaponInfo};
        use open_shen_types::Guid;
        use open_shen_world_scene::team::GunIds;

        const GUN: Guid = Guid(77);
        let mut fixture = Fixture::with_pack(sword_ability_pack());
        fixture.equip(BOW);
        let id = reserve_weapon_id(&mut fixture.harness.world, fixture.scene);
        let world = &mut fixture.harness.world;
        let (player, _) = owner_of(world, fixture.avatar).unwrap();
        let item = spawn_object(world, player, GUN).unwrap();
        let gun = SceneWeaponInfo {
            guid: GUN.0,
            gadget_id: SWORD_DROP.0,
            ..SceneWeaponInfo::default()
        };
        let info = SceneAvatarInfo {
            tps_weapon_list: vec![gun],
            ..SceneAvatarInfo::default()
        };
        let mut avatar = world.entity_mut(fixture.avatar);
        avatar.insert((AvatarSceneInfo(info), GunIds([(GUN, id)].into())));

        fixture.harness.settle();
        fixture.harness.settle();

        assert_eq!(fixture.weapons().len(), 2);
        let world = &fixture.harness.world;
        let gun = entity_by_id(world, fixture.scene, id).unwrap();
        assert_eq!(world.get::<WeaponGadget>(gun).unwrap().item, item);
        let abilities = world.get::<Abilities>(gun).unwrap();
        let hashes: Vec<AbilityHash> = abilities
            .iter()
            .map(|instance| instance.config.hash)
            .collect();
        assert_eq!(hashes, [AbilityHash::of(SWORD_ABILITY)]);

        let world = &mut fixture.harness.world;
        world.entity_mut(fixture.avatar).remove::<GunIds>();
        fixture.harness.settle();
        assert_eq!(fixture.weapons().len(), 1);
    }

    #[test]
    fn a_relic_change_keeps_the_weapon_entity() {
        let mut fixture = Fixture::new();
        fixture.equip(SWORD);
        let weapon = fixture.weapons()[0].0;
        let relic = fixture.item(ItemId(76544));

        fixture
            .harness
            .world
            .get_mut::<Equipment>(fixture.avatar)
            .unwrap()
            .relics[0] = Some(relic);
        fixture.harness.settle();

        assert_eq!(
            fixture
                .weapons()
                .iter()
                .map(|(entity, _)| *entity)
                .collect::<Vec<_>>(),
            [weapon]
        );
    }

    #[test]
    fn leaving_the_field_despawns_the_weapon() {
        let mut fixture = Fixture::new();
        fixture.equip(SWORD);
        let weapon_id = fixture.weapon_id();

        fixture
            .harness
            .world
            .entity_mut(fixture.avatar)
            .remove::<OnField>();
        fixture.harness.settle();

        assert!(fixture.weapons().is_empty());
        assert_eq!(
            entity_by_id(&fixture.harness.world, fixture.scene, weapon_id),
            None
        );
    }

    #[test]
    fn a_taken_weapon_id_spawns_no_weapon() {
        let mut fixture = Fixture::new();
        let spec = SpawnSpec {
            scene: fixture.scene,
            category: EntityCategory::Weapon,
            transform: Transform::default(),
            visibility: Visibility::Hidden,
            authority: AuthorityRule::Viewer,
            id: SpawnId::Reserved(fixture.weapon_id()),
        };

        let meet = VisionContext { kind: VisionType::MEET, param: 0 };

        spawn_entities(&mut fixture.harness.world, vec![(None, spec)], meet).unwrap();

        fixture.equip(SWORD);

        assert!(fixture.weapons().is_empty());
    }
}
