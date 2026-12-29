//! Wearing and taking off weapons and artifacts.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{AvatarEquipChangeNotify, Retcode};
use open_shen_types::{EquipType, Guid};

use crate::avatar::{ShooterAvatar, by_guid, props, scene_relic, scene_weapon, write_scene_info};
use crate::event::{PlayerEventKind, emit_player};
use crate::item::{Reliquary, Weapon};

/// The client's `EquipType`, so the numbers go on the wire unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u32)]
pub enum EquipSlot {
    Bracer = 1,
    Necklace = 2,
    Shoes = 3,
    Ring = 4,
    Dress = 5,
    Weapon = 6,
}

impl EquipSlot {
    pub const fn code(self) -> u32 {
        self as u32
    }

    pub const fn from_code(code: u32) -> Option<Self> {
        match code {
            1 => Some(Self::Bracer),
            2 => Some(Self::Necklace),
            3 => Some(Self::Shoes),
            4 => Some(Self::Ring),
            5 => Some(Self::Dress),
            6 => Some(Self::Weapon),
            _ => None,
        }
    }

    pub const fn from_equip_type(equip_type: EquipType) -> Option<Self> {
        Self::from_code(equip_type.code())
    }

    /// The index into `Equipment::relics`.
    pub const fn relic_index(self) -> Option<usize> {
        match self {
            Self::Weapon => None,
            relic => Some(relic as usize - 1),
        }
    }
}

/// Whether the event is a wear.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EquipChange {
    Worn,
    TakenOff,
}

/// Built only by `check_wear`.
#[derive(Debug)]
pub struct WearPlan {
    avatar: Entity,
    item: Entity,
    slot: EquipSlot,
    previous: Option<Entity>,
    other_avatar: Option<Entity>,
}

impl WearPlan {
    pub fn slot(&self) -> EquipSlot {
        self.slot
    }
}

/// Built only by `check_takeoff`.
#[derive(Debug)]
pub struct TakeoffPlan {
    avatar: Entity,
    slot: EquipSlot,
}

/// On-field and switch checks are the world's.
pub fn check_wear(
    world: &World,
    player: Entity,
    avatar_guid: Guid,
    equip_guid: Guid,
) -> Result<WearPlan, Retcode> {
    let avatar = by_guid(world, player, avatar_guid).ok_or(Retcode::CAN_NOT_FIND_AVATAR)?;
    let item = owned_item(world, player, equip_guid).ok_or(Retcode::ITEM_NOT_EXIST)?;
    let slot = item_slot(world, item).ok_or(Retcode::FAIL)?;
    let equipment = world.get::<Equipment>(avatar).copied().unwrap_or_default();
    let previous = slot_item(&equipment, slot);
    if previous == Some(item) {
        return Err(Retcode::FAIL);
    }

    if slot == EquipSlot::Weapon && !fits_weapon(world, avatar, item) {
        return Err(Retcode::FAIL);
    }

    let other_avatar = world
        .get::<EquippedBy>(item)
        .map(|by| by.0)
        .filter(|wearer| *wearer != avatar);
    if slot == EquipSlot::Weapon && other_avatar.is_some() && previous.is_none() {
        return Err(Retcode::FAIL);
    }

    // Its weapon is a common sword, and a swap would arm the shooter with the player's.
    let shooter = world.get::<ShooterAvatar>(player).map(|shooter| shooter.0);
    if other_avatar.is_some() && other_avatar == shooter {
        return Err(Retcode::FAIL);
    }

    Ok(WearPlan { avatar, item, slot, previous, other_avatar })
}

/// Swaps with the item's wearer.
///
/// Returns the avatars whose slot changed, the wearer first.
pub fn wear(world: &mut World, plan: WearPlan) -> Vec<Entity> {
    let WearPlan { avatar, item, slot, previous, other_avatar } = plan;
    set_slot(world, avatar, slot, Some(item));
    world.entity_mut(item).insert(EquippedBy(avatar));
    if let Some(other) = other_avatar {
        set_slot(world, other, slot, previous);
    }

    if let Some(previous) = previous {
        let mut previous = world.entity_mut(previous);
        match other_avatar {
            Some(other) => previous.insert(EquippedBy(other)),
            None => previous.remove::<EquippedBy>(),
        };
    }

    let changed: Vec<Entity> = std::iter::once(avatar).chain(other_avatar).collect();
    for avatar in &changed {
        refresh(world, *avatar);
    }

    // Both take-offs, then both wears.
    let steps = [
        other_avatar.map(|other| (other, item, EquipChange::TakenOff)),
        previous.map(|previous| (avatar, previous, EquipChange::TakenOff)),
        Some((avatar, item, EquipChange::Worn)),
        other_avatar
            .zip(previous)
            .map(|(other, previous)| (other, previous, EquipChange::Worn)),
    ];
    for (wearer, equip, change) in steps.into_iter().flatten() {
        emit_change(world, wearer, slot, equip, change);
    }

    changed
}

fn owned_item(world: &World, player: Entity, guid: Guid) -> Option<Entity> {
    let item = world.get_resource::<GuidIndex>()?.get(guid)?;
    let owned = world
        .get::<ChildOf>(item)
        .is_some_and(|parent| parent.parent() == player);
    let equipment = world.get::<Weapon>(item).is_some() || world.get::<Reliquary>(item).is_some();
    let known = world.get::<EquipSummary>(item).is_some();

    (owned && equipment && known).then_some(item)
}

fn item_slot(world: &World, item: Entity) -> Option<EquipSlot> {
    if world.get::<Weapon>(item).is_some() {
        return Some(EquipSlot::Weapon);
    }

    let relic = world.get::<Reliquary>(item)?;
    let data = &world.resource::<GameData>().0;
    let row = data.item().reliquaries.get(relic.item_id)?;

    EquipSlot::from_equip_type(row.equip_type)
}

/// The weapon row's type must match the avatar row's.
fn fits_weapon(world: &World, avatar: Entity, item: Entity) -> bool {
    let data = &world.resource::<GameData>().0;
    let avatar_type = world
        .get::<Avatar>(avatar)
        .and_then(|avatar| data.avatar().avatars.get(avatar.avatar_id))
        .map(|row| row.weapon_type);
    let weapon_type = world
        .get::<Weapon>(item)
        .and_then(|weapon| data.weapon().weapons.get(weapon.item_id))
        .map(|row| row.weapon_type);

    avatar_type.is_some() && avatar_type == weapon_type
}

fn slot_item(equipment: &Equipment, slot: EquipSlot) -> Option<Entity> {
    match slot.relic_index() {
        Some(index) => equipment.relics[index],
        None => equipment.weapon,
    }
}

fn set_slot(world: &mut World, avatar: Entity, slot: EquipSlot, item: Option<Entity>) {
    let mut equipment = world.get::<Equipment>(avatar).copied().unwrap_or_default();
    match slot.relic_index() {
        Some(index) => equipment.relics[index] = item,
        None => equipment.weapon = item,
    }
    world.entity_mut(avatar).insert(equipment);
}

fn refresh(world: &mut World, avatar: Entity) {
    props::rebuild_equip(world, avatar);
    write_scene_info(world, avatar);
}

/// A wear and a take-off each raise one.
fn emit_change(
    world: &mut World,
    avatar: Entity,
    slot: EquipSlot,
    equip: Entity,
    change: EquipChange,
) {
    let (Some((player, _)), Some(guid), Some(summary)) = (
        owner_of(world, avatar),
        world.get::<ObjectGuid>(avatar).map(|guid| guid.0),
        world.get::<EquipSummary>(equip),
    ) else {
        return;
    };
    let kind = PlayerEventKind::EquipChanged { avatar: guid, slot, item: summary.item_id, change };
    emit_player(world, player, kind);
}

pub fn check_takeoff(
    world: &World,
    player: Entity,
    avatar_guid: Guid,
    slot: u32,
) -> Result<TakeoffPlan, Retcode> {
    let avatar = by_guid(world, player, avatar_guid).ok_or(Retcode::CAN_NOT_FIND_AVATAR)?;
    let slot = EquipSlot::from_code(slot).ok_or(Retcode::FAIL)?;
    if slot == EquipSlot::Weapon {
        return Err(Retcode::EQUIP_CAN_NOT_WAKE_OFF_WEAPON);
    }

    let equipment = world.get::<Equipment>(avatar).copied().unwrap_or_default();
    if slot_item(&equipment, slot).is_none() {
        return Err(Retcode::FAIL);
    }

    Ok(TakeoffPlan { avatar, slot })
}

pub fn takeoff(world: &mut World, plan: TakeoffPlan) {
    let TakeoffPlan { avatar, slot } = plan;
    let equipment = world.get::<Equipment>(avatar).copied().unwrap_or_default();
    let Some(item) = slot_item(&equipment, slot) else {
        return;
    };

    world.entity_mut(item).remove::<EquippedBy>();
    set_slot(world, avatar, slot, None);
    refresh(world, avatar);
    emit_change(world, avatar, slot, item, EquipChange::TakenOff);
}

/// The world sets the weapon's entity id.
pub fn equip_change_notify(
    world: &World,
    avatar: Entity,
    slot: EquipSlot,
) -> Option<AvatarEquipChangeNotify> {
    let guid = world.get::<ObjectGuid>(avatar)?.0;
    let mut notify = AvatarEquipChangeNotify {
        avatar_guid: guid.0,
        equip_type: slot.code(),
        ..Default::default()
    };

    let equipment = world.get::<Equipment>(avatar).copied().unwrap_or_default();
    let Some(item) = slot_item(&equipment, slot) else {
        return Some(notify);
    };

    if let Some(summary) = world.get::<EquipSummary>(item) {
        notify.item_id = summary.item_id.0;
    }

    notify.equip_guid = world.get::<ObjectGuid>(item).map_or(0, |guid| guid.0.0);
    match slot {
        EquipSlot::Weapon => notify.weapon = scene_weapon(world, avatar),
        _ => notify.reliquary = scene_relic(world, item),
    }

    Some(notify)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActionReasonType;
    use open_shen_types::{AbilityHash, FightProp, ItemId};

    use super::*;
    use crate::avatar::mirror::{SnapshotKind, snapshot};
    use crate::avatar::{AddNotify, ChooseAvatar, by_guid_with_trials, by_id, obtain, shooter};
    use crate::basic::LoginPlatform;
    use crate::basic::testing::{
        AETHER, AQUILA_AFFIX, AQUILA_FAVONIA, DULL_BLADE, HUNTERS_BOW, Harness, OTHER_AVATAR,
        PC_PLATFORM, PS5_PLATFORM, PSN_SWORD, RELIC, RELIC_NECKLACE, SET_BONUS_2, UID,
    };
    use crate::item::{EquipInit, grant_equipment};

    struct Party {
        harness: Harness,
        first: Entity,
        second: Entity,
    }

    impl Party {
        fn new() -> Self {
            let mut harness = Harness::spawned();
            let player = harness.player;
            let reason = ActionReasonType::ADD_AVATAR;
            for avatar_id in [OTHER_AVATAR, AETHER] {
                obtain(
                    &mut harness.world,
                    player,
                    avatar_id,
                    reason,
                    AddNotify::Skip,
                );
            }

            let first = by_id(&harness.world, player, OTHER_AVATAR).unwrap();
            let second = by_id(&harness.world, player, AETHER).unwrap();
            harness.settle();
            harness.sent();

            Self { harness, first, second }
        }

        fn grant(&mut self, item_id: ItemId) -> (Entity, Guid) {
            let init = if item_id == RELIC || item_id == RELIC_NECKLACE {
                EquipInit::NEW_RELIQUARY
            } else {
                EquipInit::NEW_WEAPON
            };

            let player = self.harness.player;
            let report = grant_equipment(&mut self.harness.world, player, item_id, init);
            let guid = report.obtained[0].guid.unwrap();
            let entity = self
                .harness
                .world
                .resource::<GuidIndex>()
                .get(guid)
                .unwrap();

            (entity, guid)
        }

        fn guid(&self, entity: Entity) -> Guid {
            self.harness.world.get::<ObjectGuid>(entity).unwrap().0
        }

        fn equipment(&self, avatar: Entity) -> Equipment {
            *self.harness.world.get::<Equipment>(avatar).unwrap()
        }

        fn wear(&mut self, avatar: Entity, item: Guid) -> Result<Vec<Entity>, Retcode> {
            let player = self.harness.player;
            let avatar_guid = self.guid(avatar);
            let plan = check_wear(&self.harness.world, player, avatar_guid, item)?;

            Ok(wear(&mut self.harness.world, plan))
        }

        fn worn_by(&self, item: Entity) -> Option<Entity> {
            self.harness.world.get::<EquippedBy>(item).map(|by| by.0)
        }

        fn changes(&self) -> Vec<PlayerEventKind> {
            let events = self.harness.events().into_iter();
            events
                .filter(|kind| matches!(kind, PlayerEventKind::EquipChanged { .. }))
                .collect()
        }
    }

    fn equip_prop(world: &World, avatar: Entity, prop: FightProp) -> f32 {
        let sources = world.get::<PropSources>(avatar).unwrap();
        let equip = sources.get(PropSource::Equip).unwrap();

        equip
            .0
            .iter()
            .filter(|(found, _)| *found == prop)
            .map(|(_, value)| value)
            .sum()
    }

    #[test]
    fn slots_carry_the_client_equip_type_numbers() {
        assert_eq!(EquipSlot::from_code(1), Some(EquipSlot::Bracer));
        assert_eq!(EquipSlot::Weapon.code(), 6);
        assert_eq!(EquipSlot::from_code(0), None);
        assert_eq!(EquipSlot::from_code(7), None);
        assert_eq!(EquipSlot::Dress.relic_index(), Some(4));
        assert_eq!(EquipSlot::Bracer.relic_index(), Some(0));
        assert_eq!(EquipSlot::Weapon.relic_index(), None);
        let ring = EquipSlot::from_equip_type(EquipType::Ring);
        assert_eq!(ring, Some(EquipSlot::Ring));
        assert_eq!(EquipSlot::from_equip_type(EquipType::None), None);
    }

    #[test]
    fn wear_updates_equipment_equipped_by_and_the_equip_prop_source() {
        let mut party = Party::new();
        let first = party.first;
        let old_blade = party.equipment(first).weapon.unwrap();
        let (aquila, aquila_guid) = party.grant(AQUILA_FAVONIA);
        let changed = party.wear(first, aquila_guid).unwrap();
        assert_eq!(changed, [first]);
        assert_eq!(party.equipment(first).weapon, Some(aquila));
        assert_eq!(party.worn_by(aquila), Some(first));
        assert_eq!(party.worn_by(old_blade), None);
        let world = &party.harness.world;
        let percent = equip_prop(world, first, FightProp::AttackPercent);
        assert!((percent - 0.2).abs() < 1e-6, "{percent}");
        let scene = &world.get::<AvatarSceneInfo>(first).unwrap().0;
        assert_eq!(scene.weapon.as_ref().unwrap().item_id, AQUILA_FAVONIA.0);
        assert_eq!(scene.equip_id_list, [AQUILA_FAVONIA.0]);

        party.harness.settle();
        let first_guid = party.guid(first);
        let changed = |item, change| PlayerEventKind::EquipChanged {
            avatar: first_guid,
            slot: EquipSlot::Weapon,
            item,
            change,
        };

        assert_eq!(
            party.changes(),
            [
                changed(DULL_BLADE, EquipChange::TakenOff),
                changed(AQUILA_FAVONIA, EquipChange::Worn)
            ]
        );
    }

    #[test]
    fn a_swap_raises_the_take_offs_then_the_wears() {
        let mut party = Party::new();
        let (first, second) = (party.first, party.second);
        let (_, aquila) = party.grant(AQUILA_FAVONIA);
        party.wear(first, aquila).unwrap();
        let second_blade = party.equipment(second).weapon.unwrap();
        let second_blade = party
            .harness
            .world
            .get::<Weapon>(second_blade)
            .unwrap()
            .item_id;
        party.harness.settle();
        let before = party.changes().len();

        party.wear(second, aquila).unwrap();
        party.harness.settle();
        let changed = |avatar, item, change| PlayerEventKind::EquipChanged {
            avatar,
            slot: EquipSlot::Weapon,
            item,
            change,
        };

        let (first, second) = (party.guid(first), party.guid(second));
        assert_eq!(
            party.changes()[before..],
            [
                changed(first, AQUILA_FAVONIA, EquipChange::TakenOff),
                changed(second, second_blade, EquipChange::TakenOff),
                changed(second, AQUILA_FAVONIA, EquipChange::Worn),
                changed(first, second_blade, EquipChange::Worn),
            ]
        );
    }

    #[test]
    fn wearing_a_weapon_worn_by_another_avatar_swaps_both() {
        let mut party = Party::new();
        let (first, second) = (party.first, party.second);
        let first_blade = party.equipment(first).weapon.unwrap();
        let second_blade = party.equipment(second).weapon.unwrap();
        let second_blade_guid = party.guid(second_blade);
        let changed = party.wear(first, second_blade_guid).unwrap();
        assert_eq!(changed, [first, second]);
        assert_eq!(party.equipment(first).weapon, Some(second_blade));
        assert_eq!(party.equipment(second).weapon, Some(first_blade));
        assert_eq!(party.worn_by(second_blade), Some(first));
        assert_eq!(party.worn_by(first_blade), Some(second));
    }

    #[test]
    fn wearing_an_artifact_from_another_avatar_leaves_its_slot_empty_when_ours_was_empty() {
        let mut party = Party::new();
        let (first, second) = (party.first, party.second);
        let (relic, relic_guid) = party.grant(RELIC);
        party.wear(second, relic_guid).unwrap();
        assert_eq!(party.equipment(second).relics[0], Some(relic));

        let changed = party.wear(first, relic_guid).unwrap();
        assert_eq!(changed, [first, second]);
        assert_eq!(party.equipment(first).relics[0], Some(relic));
        assert_eq!(party.equipment(second).relics[0], None);
        assert_eq!(party.worn_by(relic), Some(first));
        let world = &party.harness.world;
        assert_eq!(equip_prop(world, second, FightProp::Hp), 0.0);
        let scene = &world.get::<AvatarSceneInfo>(first).unwrap().0;
        let shown: Vec<_> = scene
            .reliquary_list
            .iter()
            .map(|relic| relic.item_id)
            .collect();
        assert_eq!(shown, [RELIC.0]);
        assert_eq!(scene.equip_id_list, [RELIC.0, DULL_BLADE.0]);
    }

    #[test]
    fn a_bow_cannot_go_on_a_sword_user() {
        let mut party = Party::new();
        let (_, bow) = party.grant(HUNTERS_BOW);
        assert_eq!(party.wear(party.first, bow).unwrap_err(), Retcode::FAIL);
    }

    #[test]
    fn wearing_what_the_avatar_already_wears_fails() {
        let mut party = Party::new();
        let blade = party.equipment(party.first).weapon.unwrap();
        let blade = party.guid(blade);
        assert_eq!(party.wear(party.first, blade).unwrap_err(), Retcode::FAIL);
    }

    #[test]
    fn the_shooter_s_own_weapon_is_kept_from_every_other_avatar() {
        let mut party = Party::new();
        let player = party.harness.player;
        let born = ChooseAvatar(party.guid(party.second));
        let world = &mut party.harness.world;
        world.entity_mut(player).insert(born);
        let shooter = shooter::give(world, player).unwrap();
        party.harness.settle();
        let shooter = by_guid_with_trials(&party.harness.world, player, shooter).unwrap();
        let own = party.equipment(shooter).weapon.unwrap();
        let blade = party.equipment(party.first).weapon.unwrap();

        let own_guid = party.guid(own);
        let refused = party.wear(party.first, own_guid);

        assert_eq!(refused.unwrap_err(), Retcode::FAIL);
        assert_eq!(party.equipment(shooter).weapon, Some(own));
        assert_eq!(party.equipment(party.first).weapon, Some(blade));
    }

    #[test]
    fn an_unknown_avatar_or_item_is_refused() {
        let mut party = Party::new();
        let (_, relic) = party.grant(RELIC);
        let player = party.harness.player;
        let world = &party.harness.world;
        let stranger = Guid::new(UID, 999);
        let no_avatar = check_wear(world, player, stranger, relic).unwrap_err();
        assert_eq!(no_avatar, Retcode::CAN_NOT_FIND_AVATAR);
        let first = party.guid(party.first);
        let no_item = check_wear(world, player, first, stranger).unwrap_err();
        assert_eq!(no_item, Retcode::ITEM_NOT_EXIST);
        let avatar_as_item = check_wear(world, player, first, party.guid(party.second));
        assert_eq!(avatar_as_item.unwrap_err(), Retcode::ITEM_NOT_EXIST);
    }

    #[test]
    fn a_weapon_cannot_be_taken_off_and_an_empty_slot_fails() {
        let party = Party::new();
        let player = party.harness.player;
        let first = party.guid(party.first);
        let world = &party.harness.world;
        let weapon = check_takeoff(world, player, first, EquipSlot::Weapon.code());
        assert_eq!(weapon.unwrap_err(), Retcode::EQUIP_CAN_NOT_WAKE_OFF_WEAPON);
        let empty = check_takeoff(world, player, first, EquipSlot::Ring.code());
        assert_eq!(empty.unwrap_err(), Retcode::FAIL);
        let bad_slot = check_takeoff(world, player, first, 9);
        assert_eq!(bad_slot.unwrap_err(), Retcode::FAIL);
        let stranger = check_takeoff(world, player, Guid::new(UID, 999), 1);
        assert_eq!(stranger.unwrap_err(), Retcode::CAN_NOT_FIND_AVATAR);
    }

    #[test]
    fn taking_off_an_artifact_empties_its_slot_and_its_props() {
        let mut party = Party::new();
        let first = party.first;
        let (relic, relic_guid) = party.grant(RELIC);
        party.wear(first, relic_guid).unwrap();
        let player = party.harness.player;
        let first_guid = party.guid(first);
        let plan = check_takeoff(&party.harness.world, player, first_guid, 1).unwrap();
        takeoff(&mut party.harness.world, plan);
        assert_eq!(party.equipment(first).relics[0], None);
        assert_eq!(party.worn_by(relic), None);
        let world = &party.harness.world;
        assert_eq!(equip_prop(world, first, FightProp::Hp), 0.0);
        let scene = &world.get::<AvatarSceneInfo>(first).unwrap().0;
        assert!(scene.reliquary_list.is_empty());

        party.harness.settle();
        let taken_off = PlayerEventKind::EquipChanged {
            avatar: first_guid,
            slot: EquipSlot::Bracer,
            item: RELIC,
            change: EquipChange::TakenOff,
        };

        assert_eq!(party.changes().last(), Some(&taken_off));
    }

    fn affix_configs(world: &World, avatar: Entity) -> Vec<String> {
        let talents = world.get::<GrantedTalents>(avatar).unwrap();
        talents
            .iter()
            .filter(|(source, _)| *source == AbilitySource::EquipAffix)
            .map(|(_, talent)| talent.open_config.clone())
            .collect()
    }

    fn has_ability(world: &World, avatar: Entity, name: &str) -> bool {
        let granted = world.get::<GrantedAbilities>(avatar).unwrap();
        granted
            .all()
            .any(|ability| ability == AbilityHash::of(name))
    }

    #[test]
    fn a_worn_weapon_grants_its_affix_and_a_swap_moves_it() {
        let mut party = Party::new();
        let (first, second) = (party.first, party.second);
        assert!(affix_configs(&party.harness.world, first).is_empty());
        let (_, aquila_guid) = party.grant(AQUILA_FAVONIA);

        party.wear(first, aquila_guid).unwrap();
        let world = &party.harness.world;
        assert_eq!(affix_configs(world, first), [AQUILA_AFFIX]);
        assert!(has_ability(world, first, AQUILA_AFFIX));

        party.wear(second, aquila_guid).unwrap();
        let world = &party.harness.world;
        assert!(affix_configs(world, first).is_empty());
        assert!(!has_ability(world, first, AQUILA_AFFIX));
        assert_eq!(affix_configs(world, second), [AQUILA_AFFIX]);
    }

    #[test]
    fn a_login_from_another_platform_refreshes_a_playstation_weapon_s_passive() {
        let mut party = Party::new();
        let first = party.first;
        let (_, sword_guid) = party.grant(PSN_SWORD);
        party.wear(first, sword_guid).unwrap();
        let unset = affix_configs(&party.harness.world, first);

        let mut login_on = |platform_type| {
            let player = party.harness.player;
            let world = &mut party.harness.world;
            world
                .entity_mut(player)
                .insert(LoginPlatform(platform_type));
            party.harness.login();
            let world = &party.harness.world;
            let percent = equip_prop(world, first, FightProp::AttackPercent);

            (affix_configs(world, first), percent)
        };

        let ps5 = login_on(PS5_PLATFORM);
        let pc = login_on(PC_PLATFORM);

        assert!(unset.is_empty());
        assert_eq!(ps5, (vec![AQUILA_AFFIX.to_owned()], 0.2));
        assert_eq!(pc, (Vec::new(), 0.0));
    }

    #[test]
    fn a_playstation_login_restores_a_mirror_s_playstation_passive() {
        let mut party = Party::new();
        let player = party.harness.player;
        let first = party.first;
        let (_, sword_guid) = party.grant(PSN_SWORD);
        party.wear(first, sword_guid).unwrap();
        let kind = SnapshotKind::ROGUE_ACTIVITY;
        let source = party.guid(first);
        let copy = snapshot(&mut party.harness.world, player, source, kind).unwrap();
        let world = &party.harness.world;
        let mirror = world.resource::<GuidIndex>().get(copy).unwrap();
        let unset = affix_configs(world, mirror);

        let world = &mut party.harness.world;
        world.entity_mut(player).insert(LoginPlatform(PS5_PLATFORM));
        party.harness.login();

        assert!(unset.is_empty());
        let world = &party.harness.world;
        assert_eq!(affix_configs(world, mirror), [AQUILA_AFFIX]);
        assert_eq!(equip_prop(world, mirror, FightProp::AttackPercent), 0.2);
    }

    #[test]
    fn a_set_bonus_applies_at_two_pieces_and_drops_when_one_comes_off() {
        let mut party = Party::new();
        let first = party.first;
        let (_, bracer_guid) = party.grant(RELIC);
        let (_, necklace_guid) = party.grant(RELIC_NECKLACE);
        party.wear(first, bracer_guid).unwrap();
        assert!(affix_configs(&party.harness.world, first).is_empty());

        party.wear(first, necklace_guid).unwrap();
        let world = &party.harness.world;
        assert_eq!(affix_configs(world, first), [SET_BONUS_2]);
        assert!(has_ability(world, first, SET_BONUS_2));

        let player = party.harness.player;
        let first_guid = party.guid(first);
        let necklace = EquipSlot::Necklace.code();
        let plan = check_takeoff(&party.harness.world, player, first_guid, necklace).unwrap();
        takeoff(&mut party.harness.world, plan);
        let world = &party.harness.world;
        assert!(affix_configs(world, first).is_empty());
        assert!(!has_ability(world, first, SET_BONUS_2));
    }

    #[test]
    fn the_equip_change_notify_carries_the_worn_weapon_or_artifact() {
        let mut party = Party::new();
        let first = party.first;
        let (_, relic_guid) = party.grant(RELIC);
        party.wear(first, relic_guid).unwrap();
        let world = &party.harness.world;
        let notify = equip_change_notify(world, first, EquipSlot::Bracer).unwrap();
        assert_eq!(notify.avatar_guid, party.guid(first).0);
        assert_eq!(notify.equip_type, 1);
        assert_eq!((notify.equip_guid, notify.item_id), (relic_guid.0, RELIC.0));
        let shown = notify.reliquary.unwrap();
        assert_eq!(
            (shown.item_id, shown.guid, shown.level),
            (RELIC.0, relic_guid.0, 1)
        );
        assert_eq!(notify.weapon, None);

        let weapon = equip_change_notify(world, first, EquipSlot::Weapon).unwrap();
        assert_eq!(weapon.item_id, DULL_BLADE.0);
        assert_eq!(weapon.weapon.unwrap().item_id, DULL_BLADE.0);
        let empty = equip_change_notify(world, first, EquipSlot::Ring).unwrap();
        assert_eq!((empty.equip_guid, empty.item_id), (0, 0));
        assert_eq!(empty.reliquary, None);
    }
}
