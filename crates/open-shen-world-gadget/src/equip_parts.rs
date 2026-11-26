//! Monster equip parts: official `Monster::weapon_gadget_map_` as the ability actions change it.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::TriggerCreateGadgetToEquipPartNotify;
use open_shen_resources::{ActionParams, ConfigAction};
use open_shen_types::EntityCategory;
use open_shen_world_ability::{ExecCtx, ExecError};
use open_shen_world_scene::aoi::{Visibility, viewers_of};
use open_shen_world_scene::authority::AuthorityRule;
use open_shen_world_scene::entity::{SpawnId, SpawnSpec, Transform, spawn_entities};
use open_shen_world_scene::ids::InScene;
use tracing::debug;

use crate::ability::MEET;
use crate::monster::{Monster, MonsterWeapon};
use crate::weapon::init_weapon;

/// The part an ability attached a weapon to; a spawned weapon's is its config's attach point.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct EquipPart(pub String);

/// Official `triggerDropEquipPartsHandler`; a dropped weapon stays in the scene, as official.
pub(crate) fn drop_equip_parts(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::DropEquipParts(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let Some(mut monster) = world.get_mut::<Monster>(ctx.target) else {
        return Ok(());
    };

    if params.drop_all {
        let dropped = std::mem::take(&mut monster.weapons);
        for weapon in dropped {
            stop_following(world, weapon);
        }
        return Ok(());
    }
    for part in &params.equip_parts {
        take_part(world, ctx.target, part);
    }

    Ok(())
}

/// Official `triggerThrowEquipPartHandler`: the one part leaves the monster.
pub(crate) fn throw_equip_part(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::EquipPart(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    if world.get::<Monster>(ctx.target).is_some() {
        take_part(world, ctx.target, &params.equip_part);
    }
    Ok(())
}

/// Official `triggerCreateGadgetToEquipPartHandler` through `Monster::addWeaponGadget`.
pub(crate) fn create_gadget_to_equip_part(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::EquipPart(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let monster = ctx.target;
    let (Some(_), Some(at)) = (world.get::<Monster>(monster), world.get::<InScene>(monster)) else {
        return Ok(());
    };
    let scene = at.scene;

    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.gadget().gadgets.get(params.gadget_id) else {
        debug!("{monster}: no equip gadget {}", params.gadget_id.0);
        return Ok(());
    };
    let part = match params.equip_part.as_str() {
        "" => data.gadget().configs.attach_point(&row.json_name),
        part => Some(part),
    };
    let Some(part) = part else {
        debug!(
            "{monster}: equip gadget {} has no attach point",
            params.gadget_id.0
        );
        return Ok(());
    };
    if part_index(world, monster, part).is_some() {
        debug!("{monster}: equip part {part} is already held");
        return Ok(());
    }

    let weapon = MonsterWeapon {
        gadget_id: params.gadget_id,
        monster,
    };
    let weapon = world.spawn((weapon, EquipPart(part.to_owned()))).id();
    init_weapon(world, weapon, params.gadget_id, monster);
    let spec = SpawnSpec {
        scene,
        category: EntityCategory::Weapon,
        transform: world.get::<Transform>(monster).copied().unwrap_or_default(),
        visibility: Visibility::Hidden,
        authority: AuthorityRule::Follow(monster),
        id: SpawnId::Allocate,
    };
    if let Err(error) = spawn_entities(world, vec![(Some(weapon), spec)], MEET) {
        world.despawn(weapon);
        debug!(
            "{monster}: equip gadget {} failed: {error}",
            params.gadget_id.0
        );
        return Ok(());
    }

    if let Some(mut held) = world.get_mut::<Monster>(monster) {
        held.weapons.push(weapon);
    }

    notify_created(world, monster, weapon, params.gadget_id.0, part);

    Ok(())
}

fn notify_created(world: &mut World, monster: Entity, weapon: Entity, gadget_id: u32, part: &str) {
    let id = |entity: Entity| world.get::<InScene>(entity).map_or(0, |at| at.id.raw());
    let notify = TriggerCreateGadgetToEquipPartNotify {
        entity_id: id(monster),
        gadget_entity_id: id(weapon),
        gadget_id,
        equip_part: part.to_owned(),
        ..TriggerCreateGadgetToEquipPartNotify::default()
    };
    let viewers = viewers_of(world, monster);
    if !viewers.is_empty() {
        send(world, Recipient::Players(viewers), notify);
    }
}

/// Official `Monster::delWeaponGadget` without `is_clear_entity`: the entity is kept.
fn take_part(world: &mut World, monster: Entity, part: &str) {
    let Some(index) = part_index(world, monster, part) else {
        debug!("{monster}: no equip part {part} to drop");
        return;
    };
    let Some(mut held) = world.get_mut::<Monster>(monster) else {
        return;
    };
    let dropped = held.weapons.remove(index);
    stop_following(world, dropped);
}

/// Official moves only the weapons still in `weapon_gadget_map_`; a dropped one stays put.
fn stop_following(world: &mut World, weapon: Entity) {
    world.entity_mut(weapon).insert(AuthorityRule::Viewer);
}

fn part_index(world: &World, monster: Entity, part: &str) -> Option<usize> {
    let weapons = &world.get::<Monster>(monster)?.weapons;
    weapons
        .iter()
        .position(|weapon| part_of(world, *weapon).as_deref() == Some(part))
}

/// An ability-attached weapon's `EquipPart`, else its gadget config's attach point.
fn part_of(world: &World, weapon: Entity) -> Option<String> {
    if let Some(part) = world.get::<EquipPart>(weapon) {
        return Some(part.0.clone());
    }

    let gadget_id = world.get::<MonsterWeapon>(weapon)?.gadget_id;
    let data = &world.resource::<GameData>().0;
    let row = data.gadget().gadgets.get(gadget_id)?;
    data.gadget()
        .configs
        .attach_point(&row.json_name)
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_proto::game::{SceneEntityInfo, SceneMonsterInfo, scene_entity_info};
    use open_shen_resources::{
        ActionKind, ActionTarget, ConfigTypeName, DropEquipPartsParams, EquipPartParams,
        ResourcePack,
    };
    use open_shen_types::{AbilityHash, AvatarId, EntityId, GadgetId, LifeState, PeerId, Vec3};
    use open_shen_world_ability::{Abilities, InstancedAbilityId};
    use open_shen_world_combat::{FightProps, Life};
    use open_shen_world_scene::authority::{Authority, force_authority};
    use open_shen_world_scene::enter::leave_world;
    use open_shen_world_scene::peer::peer_of;

    use super::*;
    use crate::monster::scene_monster_info;
    use crate::testing::{
        GUEST, Harness, MONSTER_SPEAR, MONSTER_WEAPON, OWNER, PLAIN, WEAPON_ABILITY, WEAPON_HILI,
        weapon_ability_pack,
    };

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    struct Camp {
        harness: Harness,
        avatar: Entity,
        monster: Entity,
    }

    fn camp() -> Camp {
        camp_with(crate::testing::pack())
    }

    fn camp_with(pack: ResourcePack) -> Camp {
        let source = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {WEAPON_HILI}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::with_data(&[(7, AT, source.as_str())], pack);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let monster = harness.monster(group, 1).expect("spawned by the builder");
        harness.settle();
        Camp {
            harness,
            avatar,
            monster,
        }
    }

    fn action(kind: ActionKind, params: ActionParams) -> ConfigAction {
        ConfigAction {
            kind,
            type_name: ConfigTypeName(format!("{kind:?}").into()),
            target: ActionTarget::SelfEntity,
            predicates: Vec::new(),
            params,
        }
    }

    fn drop_parts(drop_all: bool, parts: &[&str]) -> ConfigAction {
        let params = DropEquipPartsParams {
            drop_all,
            equip_parts: parts.iter().map(|part| (*part).to_owned()).collect(),
        };
        action(
            ActionKind::TriggerDropEquipParts,
            ActionParams::DropEquipParts(params),
        )
    }

    fn equip_part(kind: ActionKind, part: &str, gadget_id: GadgetId) -> ConfigAction {
        let params = EquipPartParams {
            equip_part: part.to_owned(),
            gadget_id,
        };
        action(kind, ActionParams::EquipPart(params))
    }

    impl Camp {
        fn run(
            &mut self,
            run: fn(&mut World, &ExecCtx, &ConfigAction) -> Result<(), ExecError>,
            target: Entity,
            action: &ConfigAction,
        ) {
            let payload = AbilityData::default();
            let ctx = ExecCtx {
                entity: target,
                caster: target,
                target,
                ability: InstancedAbilityId(1),
                modifier: None,
                payload: &payload,
                sender: None,
            };
            run(&mut self.harness.world, &ctx, action).unwrap();
            self.harness.settle();
        }

        fn weapons(&self) -> Vec<Entity> {
            self.harness
                .world
                .get::<Monster>(self.monster)
                .unwrap()
                .weapons
                .clone()
        }

        fn info(&self) -> SceneMonsterInfo {
            let mut info = SceneEntityInfo::default();
            scene_monster_info(&self.harness.world, self.monster, &mut info);
            let Some(scene_entity_info::Entity::Monster(monster)) = info.entity else {
                panic!("no monster member");
            };
            monster
        }
    }

    #[test]
    fn drop_equip_parts_takes_the_named_parts_out_of_the_monster_info() {
        let mut camp = camp();
        let monster = camp.monster;
        let club = camp.weapons()[0];
        assert_eq!(camp.info().weapon_list.len(), 1);

        camp.run(drop_equip_parts, monster, &drop_parts(false, &["equip01"]));

        assert!(camp.weapons().is_empty());
        assert!(camp.info().weapon_list.is_empty());
        let still_there = camp.harness.world.get::<InScene>(club);
        assert!(still_there.is_some(), "official never clears the entity");
    }

    #[test]
    fn drop_all_equip_parts_empties_the_monster_weapons() {
        let mut camp = camp();
        let monster = camp.monster;
        let spear = equip_part(
            ActionKind::TriggerCreateGadgetToEquipPart,
            "equip03",
            MONSTER_SPEAR,
        );
        camp.run(create_gadget_to_equip_part, monster, &spear);
        assert_eq!(camp.weapons().len(), 2);

        camp.run(drop_equip_parts, monster, &drop_parts(true, &[]));

        assert!(camp.weapons().is_empty());
    }

    #[test]
    fn throw_equip_part_takes_that_part_out() {
        let mut camp = camp();
        let monster = camp.monster;
        let spear = equip_part(
            ActionKind::TriggerCreateGadgetToEquipPart,
            "equip03",
            MONSTER_SPEAR,
        );
        camp.run(create_gadget_to_equip_part, monster, &spear);
        let club = camp.weapons()[0];

        let throw = equip_part(ActionKind::TriggerThrowEquipPart, "equip03", GadgetId(0));
        camp.run(throw_equip_part, monster, &throw);

        assert_eq!(camp.weapons(), [club]);
        assert_eq!(camp.info().weapon_list[0].gadget_id, MONSTER_WEAPON.0);
    }

    #[test]
    fn an_unknown_part_or_a_non_monster_target_changes_nothing() {
        let mut camp = camp();
        let (monster, avatar) = (camp.monster, camp.avatar);
        let before = camp.weapons();

        camp.run(drop_equip_parts, monster, &drop_parts(false, &["equip09"]));
        let throw = equip_part(ActionKind::TriggerThrowEquipPart, "equip09", GadgetId(0));
        camp.run(throw_equip_part, monster, &throw);
        camp.run(drop_equip_parts, avatar, &drop_parts(true, &[]));
        let spear = equip_part(
            ActionKind::TriggerCreateGadgetToEquipPart,
            "equip03",
            MONSTER_SPEAR,
        );
        camp.run(create_gadget_to_equip_part, avatar, &spear);

        assert_eq!(camp.weapons(), before);
        assert!(
            camp.harness
                .sent::<TriggerCreateGadgetToEquipPartNotify>()
                .is_empty()
        );
    }

    /// A guest at the camp, holding the monster; its avatar is a real one, so it can leave.
    fn guest_holds_the_monster(camp: &mut Camp) -> (Entity, PeerId) {
        camp.harness.add_guest();
        let scene = camp.harness.big_world();
        let guest_avatar = camp.harness.enter(GUEST, scene, AT);
        let world = &mut camp.harness.world;
        let real_avatar = Avatar {
            avatar_id: AvatarId(10000007),
        };
        world.entity_mut(guest_avatar).insert(real_avatar);
        let guest_peer = peer_of(world, GUEST).unwrap();
        assert!(force_authority(world, camp.monster, guest_peer));
        camp.harness.tick();

        (camp.harness.player(GUEST), guest_peer)
    }

    fn holder(camp: &Camp, entity: Entity) -> Option<PeerId> {
        camp.harness
            .world
            .get::<Authority>(entity)
            .map(|held| held.0)
    }

    fn hp(camp: &Camp, weapon: Entity) -> (f32, f32) {
        let props = camp.harness.world.get::<FightProps>(weapon).unwrap();
        (props.max_hp(), props.cur_hp())
    }

    #[test]
    fn monster_weapons_spawn_with_their_config_props_at_full_hp() {
        let mut camp = camp();
        let monster = camp.monster;

        let spear = equip_part(
            ActionKind::TriggerCreateGadgetToEquipPart,
            "",
            MONSTER_SPEAR,
        );
        camp.run(create_gadget_to_equip_part, monster, &spear);

        let weapons = camp.weapons();
        assert_eq!(weapons.len(), 2);
        for weapon in weapons {
            assert_eq!(hp(&camp, weapon), (10.0, 10.0));
            let life = camp.harness.world.get::<Life>(weapon).unwrap();
            assert_eq!(life.state, LifeState::Alive);
        }
    }

    #[test]
    fn a_created_equip_part_weapon_holds_its_gadget_config_abilities() {
        let mut camp = camp_with(weapon_ability_pack(&["MonEquip_Spear"]));
        let monster = camp.monster;

        let spear = equip_part(
            ActionKind::TriggerCreateGadgetToEquipPart,
            "",
            MONSTER_SPEAR,
        );
        camp.run(create_gadget_to_equip_part, monster, &spear);

        let added = camp.weapons()[1];
        let abilities = camp.harness.world.get::<Abilities>(added).unwrap();
        let names: Vec<AbilityHash> = abilities
            .iter()
            .map(|instance| instance.config.hash)
            .collect();
        assert_eq!(names, [AbilityHash::of(WEAPON_ABILITY)]);
    }

    #[test]
    fn a_spawned_monster_weapon_follows_its_monster_to_another_holder() {
        let mut camp = camp();
        let (monster, club) = (camp.monster, camp.weapons()[0]);

        let (guest, guest_peer) = guest_holds_the_monster(&mut camp);
        assert_eq!(holder(&camp, club), Some(guest_peer));

        leave_world(&mut camp.harness.world, guest);
        camp.harness.tick();

        let host_peer = peer_of(&camp.harness.world, OWNER);
        assert_eq!(holder(&camp, monster), host_peer);
        assert_eq!(holder(&camp, club), host_peer);
    }

    #[test]
    fn a_dropped_weapon_stops_following_its_monster() {
        let mut camp = camp();
        let (monster, club) = (camp.monster, camp.weapons()[0]);
        let (_, guest_peer) = guest_holds_the_monster(&mut camp);

        camp.run(drop_equip_parts, monster, &drop_parts(true, &[]));
        let world = &mut camp.harness.world;
        let host_peer = peer_of(world, OWNER).unwrap();
        assert!(force_authority(world, monster, host_peer));
        camp.harness.tick();

        assert_eq!(holder(&camp, club), Some(guest_peer));
        let rule = camp.harness.world.get::<AuthorityRule>(club);
        assert_eq!(rule, Some(&AuthorityRule::Viewer));
    }

    #[test]
    fn a_created_equip_weapon_starts_on_the_monsters_holder_and_outlives_its_leaving() {
        let mut camp = camp();
        let monster = camp.monster;
        camp.harness.add_guest();
        let scene = camp.harness.big_world();
        let guest_avatar = camp.harness.enter(GUEST, scene, AT);
        let world = &mut camp.harness.world;
        let guest_peer = peer_of(world, GUEST).unwrap();
        assert!(force_authority(world, monster, guest_peer));

        let spear = equip_part(
            ActionKind::TriggerCreateGadgetToEquipPart,
            "",
            MONSTER_SPEAR,
        );
        camp.run(create_gadget_to_equip_part, monster, &spear);
        let added = camp.weapons()[1];
        camp.harness.tick();
        let held = camp.harness.world.get::<Authority>(added).copied();
        assert_eq!(held, Some(Authority(guest_peer)));

        let guest = camp.harness.player(GUEST);
        let world = &mut camp.harness.world;
        let real_avatar = Avatar {
            avatar_id: AvatarId(10000007),
        };
        world.entity_mut(guest_avatar).insert(real_avatar);
        leave_world(world, guest);
        camp.harness.tick();

        let host_peer = peer_of(&camp.harness.world, OWNER).unwrap();
        let held = camp.harness.world.get::<Authority>(added).copied();
        assert_eq!(held, Some(Authority(host_peer)));
    }

    #[test]
    fn create_gadget_to_equip_part_adds_a_weapon_and_tells_the_viewers() {
        let mut camp = camp();
        let monster = camp.monster;

        let spear = equip_part(
            ActionKind::TriggerCreateGadgetToEquipPart,
            "",
            MONSTER_SPEAR,
        );
        camp.run(create_gadget_to_equip_part, monster, &spear);

        let weapons = camp.weapons();
        assert_eq!(weapons.len(), 2);
        let added = weapons[1];
        let world = &camp.harness.world;
        assert_eq!(
            world.get::<EquipPart>(added),
            Some(&EquipPart("equip03".to_owned()))
        );
        assert_eq!(world.get::<Visibility>(added), Some(&Visibility::Hidden));
        let id: EntityId = camp.harness.entity_id(added);
        assert_eq!(id.category(), Some(EntityCategory::Weapon));
        let listed: Vec<u32> = camp
            .info()
            .weapon_list
            .iter()
            .map(|w| w.gadget_id)
            .collect();
        assert_eq!(listed, [MONSTER_WEAPON.0, MONSTER_SPEAR.0]);
        let sent = camp.harness.sent::<TriggerCreateGadgetToEquipPartNotify>();
        assert_eq!(sent.len(), 1);
        let (to, notify) = &sent[0];
        assert_eq!(*to, Recipient::Players(vec![OWNER]));
        let expected = TriggerCreateGadgetToEquipPartNotify {
            entity_id: camp.harness.entity_id(monster).raw(),
            gadget_entity_id: id.raw(),
            gadget_id: MONSTER_SPEAR.0,
            equip_part: "equip03".to_owned(),
            ..TriggerCreateGadgetToEquipPartNotify::default()
        };
        assert_eq!(*notify, expected);
    }

    #[test]
    fn create_gadget_to_equip_part_on_a_held_part_adds_nothing() {
        let mut camp = camp();
        let monster = camp.monster;
        let before = camp.weapons();

        let club = equip_part(
            ActionKind::TriggerCreateGadgetToEquipPart,
            "equip01",
            MONSTER_SPEAR,
        );
        camp.run(create_gadget_to_equip_part, monster, &club);
        let pointless = equip_part(ActionKind::TriggerCreateGadgetToEquipPart, "", PLAIN);
        camp.run(create_gadget_to_equip_part, monster, &pointless);

        assert_eq!(camp.weapons(), before);
        assert!(
            camp.harness
                .sent::<TriggerCreateGadgetToEquipPartNotify>()
                .is_empty()
        );
    }
}
