//! The shooter: the Traveler with a gun, an avatar beside the roster that only a quest fields.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AbilitySyncStateInfo, AbilityTpsAmmunitionChange, AvatarTpsWeapon, EntityRendererChangedInfo,
    Retcode, SceneWeaponInfo, TpsAmmunition, TpsAmmunitionChange, TpsAmmunitionChangeNotify,
    TpsAmmunitionDataNotify,
};
use open_shen_resources::ResourcePack;
use open_shen_types::{AvatarId, Guid, ItemId};
use tracing::error;

use super::obtain::{create, send_add_notify};
use super::{born_male, info, props};
use crate::event::{PlayerEventKind, emit_player};
use crate::item::{
    TpsWeapon, carried_weapons, carry, check_carry, flush_item_notifies, grant_tps_weapon,
    tps_weapons, unlock_accessory,
};

const MALE_ID: &str = "CONST_VALUE_TPS_AVATAR_CONFIG_ID_MALE";
const FEMALE_ID: &str = "CONST_VALUE_TPS_AVATAR_CONFIG_ID_FEMALE";
const FIRST_GUN: &str = "CONST_VALUE_INIT_TPS_WEAPON_ID";
const FIRST_LEVEL: &str = "CONST_VALUE_TPS_AVATAR_INIT_LEVEL";

/// These codecs lack the avatar's row or the gun's fields.
const CLIENTS_WITHOUT: [&str; 3] = ["v65", "v66", "v70"];

/// The player's shooter, on the player.
///
/// Never in `Roster`, so no team, count or expedition can take it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShooterAvatar(pub(crate) Entity);

/// The rounds the player's client holds by kind, the loaded ones too. Not saved.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
struct AmmunitionStock(BTreeMap<u32, u32>);

impl AmmunitionStock {
    /// Adds rounds up to `most` or takes them down to 0, and answers how many it gained.
    fn change(&mut self, ammunition_id: u32, delta: i32, most: u32) -> u32 {
        let Some(held) = self.0.get_mut(&ammunition_id) else {
            return 0;
        };

        let before = *held;
        // What the client loads by itself can lift it past the most.
        *held = before.saturating_add_signed(delta).min(most.max(before));

        held.saturating_sub(before)
    }
}

/// The pack's constants, `None` on a pack before the shooter.
struct Rules {
    male: AvatarId,
    female: AvatarId,
    first_gun: ItemId,
    first_level: u32,
}

impl Rules {
    fn read(pack: &ResourcePack) -> Option<Self> {
        let consts = &pack.item().const_values;
        Some(Self {
            male: AvatarId(consts.u32(MALE_ID)?),
            female: AvatarId(consts.u32(FEMALE_ID)?),
            first_gun: ItemId(consts.u32(FIRST_GUN)?),
            first_level: consts.u32(FIRST_LEVEL)?,
        })
    }
}

/// The gun that comes with the shooter.
pub(crate) fn first_gun(pack: &ResourcePack) -> Option<ItemId> {
    Rules::read(pack).map(|rules| rules.first_gun)
}

pub(super) fn is_shooter_id(pack: &ResourcePack, avatar_id: AvatarId) -> bool {
    Rules::read(pack).is_some_and(|rules| [rules.male, rules.female].contains(&avatar_id))
}

/// Keeps the loaded shooter the player was born as, or the first when no born one is there.
///
/// An older server's `avatar add` could leave both in a save.
pub(super) fn keep_own(world: &mut World, player: Entity, loaded: &[(AvatarId, Entity)]) {
    let rules = Rules::read(&world.resource::<GameData>().0);
    let own = rules
        .zip(born_male(world, player))
        .map(|(rules, male)| if male { rules.male } else { rules.female });
    let born_as = loaded.iter().find(|(avatar_id, _)| Some(*avatar_id) == own);
    if let Some((_, avatar)) = born_as.or(loaded.first()) {
        world.entity_mut(player).insert(ShooterAvatar(*avatar));
        // The load built it as any avatar, before it was known to carry guns.
        build(world, *avatar);
    }
}

/// Whether the player's client can show the shooter, an unnamed session's too.
pub fn client_knows(world: &World, player: Entity) -> bool {
    let client = world.get::<ProtocolVersion>(player);
    !client.is_some_and(|client| CLIENTS_WITHOUT.contains(&client.0.as_str()))
}

/// Gives the shooter and its first gun, each only to a player who lacks it.
///
/// `None` on a pack without them, for a client that doesn't know them or before the born screen.
pub fn give(world: &mut World, player: Entity) -> Option<Guid> {
    if !client_knows(world, player) {
        return None;
    }

    let data = world.resource::<GameData>().0.clone();
    let rules = Rules::read(&data)?;
    let male = born_male(world, player)?;
    if !owns_gun(world, player, rules.first_gun)
        && let Err(error) = grant_tps_weapon(world, player, rules.first_gun)
    {
        error!("no gun for the shooter of {player}: {error}");
        return None;
    }

    if let Some(ShooterAvatar(avatar)) = world.get::<ShooterAvatar>(player).copied() {
        build(world, avatar);
        flush_item_notifies(world, player);

        return world.get::<ObjectGuid>(avatar).map(|guid| guid.0);
    }

    let avatar_id = if male { rules.male } else { rules.female };
    let row = data.avatar().avatars.get(avatar_id)?;
    let (avatar, guid) = create(world, player, row, rules.first_level)?;
    world.entity_mut(player).insert(ShooterAvatar(avatar));
    build(world, avatar);
    // The client looks the worn gun up in the bag as the avatar arrives.
    flush_item_notifies(world, player);
    send_add_notify(world, player, avatar, true);

    Some(guid)
}

/// Rebuilds the props, abilities and scene info of the shooter.
pub(super) fn build(world: &mut World, avatar: Entity) {
    props::rebuild_base(world, avatar);
    props::rebuild_equip(world, avatar);
    props::rebuild_talent(world, avatar);
    props::rebuild_depot(world, avatar);
    info::write_scene_info(world, avatar);
}

pub(super) fn by_guid(world: &World, player: Entity, guid: Guid) -> Option<Entity> {
    let shooter = world.get::<ShooterAvatar>(player)?.0;
    (world.get::<ObjectGuid>(shooter)?.0 == guid).then_some(shooter)
}

/// The shooter, unless the player's client doesn't know it.
pub(super) fn shown(world: &World, player: Entity) -> Option<Entity> {
    let shooter = world.get::<ShooterAvatar>(player)?.0;
    client_knows(world, player).then_some(shooter)
}

/// Whether the bag item is the shooter's and the player's client doesn't know the shooter.
pub(crate) fn hides(world: &World, player: Entity, item: Entity) -> bool {
    if client_knows(world, player) {
        return false;
    }

    let shooter = world.get::<ShooterAvatar>(player).map(|shooter| shooter.0);
    let wearer = world.get::<EquippedBy>(item).map(|worn| worn.0);

    world.get::<TpsWeapon>(item).is_some() || (wearer.is_some() && wearer == shooter)
}

/// Whether the player has that gun, in hand or in the bag.
pub(crate) fn owns_gun(world: &World, player: Entity, item_id: ItemId) -> bool {
    let owned = tps_weapons(world, player).into_iter();
    owned
        .filter_map(|weapon| world.get::<TpsWeapon>(weapon))
        .any(|weapon| weapon.item_id == item_id)
}

/// Gives the shooter `avatar` exactly these weapons, in this order.
pub fn wear_guns(
    world: &mut World,
    player: Entity,
    avatar: Guid,
    guns: &[Guid],
) -> Result<(), Retcode> {
    by_guid(world, player, avatar).ok_or(Retcode::TPS_FORMAL_AVATAR_NOT_FOUND)?;
    let weapons = check_carry(world, player, guns)?;
    carry(world, player, &weapons);
    guns_changed(world, player);

    Ok(())
}

/// Unlocks a gun's accessory for its material, and names the shooter if it carries the gun.
pub fn unlock_gun_accessory(
    world: &mut World,
    player: Entity,
    gun: Guid,
    accessory_id: u32,
) -> Result<Option<Guid>, Retcode> {
    let gun = unlock_accessory(world, player, gun, accessory_id)?;
    if !carried_weapons(world, player).contains(&gun) {
        return Ok(None);
    }

    Ok(guns_changed(world, player))
}

/// Refreshes the shooter for its guns as they are now, once the player has one.
pub(crate) fn guns_changed(world: &mut World, player: Entity) -> Option<Guid> {
    let avatar = world.get::<ShooterAvatar>(player)?.0;
    let guid = world.get::<ObjectGuid>(avatar)?.0;
    props::rebuild_equip(world, avatar);
    info::write_scene_info(world, avatar);
    emit_player(world, player, PlayerEventKind::ShooterGunsChanged { guid });

    Some(guid)
}

/// The guns `avatar` carries, none unless it is a shooter.
pub(super) fn guns(world: &World, avatar: Entity) -> Vec<Entity> {
    let Some((player, _)) = owner_of(world, avatar) else {
        return Vec::new();
    };
    if world.get::<ShooterAvatar>(player) != Some(&ShooterAvatar(avatar)) {
        return Vec::new();
    }

    carried_weapons(world, player)
}

/// World-scene sets the entity ids.
pub(super) fn scene_guns(world: &World, avatar: Entity) -> Vec<SceneWeaponInfo> {
    let guns = guns(world, avatar);
    guns.into_iter()
        .filter_map(|gun| scene_gun(world, gun))
        .collect()
}

fn scene_gun(world: &World, gun: Entity) -> Option<SceneWeaponInfo> {
    let summary = world.get::<EquipSummary>(gun)?;
    let data = &world.resource::<GameData>().0;
    let row = data.weapon().tps_weapons.get(summary.item_id)?;

    Some(SceneWeaponInfo {
        gadget_id: row.gadget_id.0,
        item_id: summary.item_id.0,
        guid: world.get::<ObjectGuid>(gun)?.0.0,
        level: summary.level,
        promote_level: summary.promote_level,
        affix_map: summary.affixes.iter().copied().collect(),
        ability_info: Some(AbilitySyncStateInfo::default()),
        renderer_changed_info: Some(EntityRendererChangedInfo::default()),
        ..Default::default()
    })
}

/// `scene_guns` as `AvatarInfo` carries them.
pub(super) fn info_guns(world: &World, avatar: Entity) -> Vec<AvatarTpsWeapon> {
    let guns = scene_guns(world, avatar).into_iter();
    guns.map(|gun| AvatarTpsWeapon {
        gadget_id: gun.gadget_id,
        item_id: gun.item_id,
        guid: gun.guid,
        level: gun.level,
        promote_level: gun.promote_level,
        affix_map: gun.affix_map,
        ..Default::default()
    })
    .collect()
}

/// Sends the most of every ammunition as the player's stock.
///
/// Without a stock the client loads no round. It counts its shots itself, we only refill.
pub fn send_ammunition(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let rows = data.weapon().tps_ammunition.iter();
    let stock: BTreeMap<u32, u32> = rows.map(|row| (row.id, row.max_count)).collect();
    let ammunition_list = stock
        .iter()
        .map(|(id, count)| TpsAmmunition {
            ammunition_id: *id,
            count: *count,
            ..Default::default()
        })
        .collect();

    world.entity_mut(player).insert(AmmunitionStock(stock));
    let notify = TpsAmmunitionDataNotify { ammunition_list, ..Default::default() };
    send(world, Recipient::Player(uid), notify);
}

/// Follows what the shooter `avatar` shot, and answers a supply with the rounds it gave.
///
/// The client takes its own shots off, but adds a box's rounds only once this says so.
pub fn change_ammunition(
    world: &mut World,
    player: Entity,
    avatar: Entity,
    changes: &[AbilityTpsAmmunitionChange],
    is_supply: bool,
) {
    let is_own = world.get::<ShooterAvatar>(player) == Some(&ShooterAvatar(avatar));
    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);
    let (true, Some(uid)) = (is_own, uid) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let rows = &data.weapon().tps_ammunition;
    let Some(mut stock) = world.get_mut::<AmmunitionStock>(player) else {
        return;
    };

    let mut given = Vec::new();
    for change in changes {
        let Some(row) = rows.get(change.ammunition_id) else {
            continue;
        };
        // The client already counted a shot, or rounds put straight into the magazine.
        if !is_supply {
            stock.change(row.id, change.delta, u32::MAX);
            continue;
        }

        // A box that takes rounds is made up.
        let gained = stock.change(row.id, change.delta.max(0), row.max_count);
        if gained > 0 {
            given.push(TpsAmmunitionChange {
                ammunition_id: row.id,
                delta: gained.cast_signed(),
                ..Default::default()
            });
        }
    }

    if !given.is_empty() {
        let notify = TpsAmmunitionChangeNotify { change_list: given, ..Default::default() };
        send(world, Recipient::Player(uid), notify);
    }
}

/// `send_ammunition` for a shooter in the team, so none stays without a round after a fight.
pub fn refill_fielded(world: &mut World, player: Entity) {
    let shooter = world.get::<ShooterAvatar>(player).map(|shooter| shooter.0);
    let team = world.get::<ActiveTeam>(player);
    let is_fielded = shooter
        .zip(team)
        .is_some_and(|(shooter, team)| team.avatars.contains(&shooter));
    if is_fielded {
        send_ammunition(world, player);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::persist::SaveEnvelope;
    use open_shen_proto::Packet;
    use open_shen_proto::game::{ActionReasonType, item};
    use open_shen_types::ItemCount;

    use super::*;
    use crate::avatar::{
        AddNotify, AvatarCore, ChooseAvatar, ObtainOutcome, avatar_data_notify, avatar_info, by_id,
        count, ids, obtain,
    };
    use crate::basic::set_born_data;
    use crate::basic::testing::{
        AETHER, CROSSBOW, ELECTRIC_GUN, FIRE_GRENADE, Harness, ICE_GUN, ICE_GUN_ABILITY,
        ICE_MAGAZINE, ICE_MAGAZINE_ABILITY, ICE_MAGAZINE_ITEM, LAUNCHER, LUMINE, NOW, SHOOTER,
        SHOOTER_TWIN, const_values_without, test_pack_with,
    };
    use crate::item::{count as item_count, grant, notify_all};
    use crate::team::specified::specified_avatars;
    use crate::team::{TeamId, Teams, lock, set_up_team};

    fn born_as(twin: AvatarId) -> Harness {
        let mut harness = Harness::spawned();
        set_born_data(&mut harness.world, harness.player, twin, "Traveler").unwrap();
        harness.settle();
        harness.sent();

        harness
    }

    fn given(harness: &mut Harness) -> Guid {
        give(&mut harness.world, harness.player).expect("the pack has a shooter")
    }

    fn shooter(harness: &Harness) -> Entity {
        let player = harness.player;
        harness.world.get::<ShooterAvatar>(player).unwrap().0
    }

    fn first_team(harness: &Harness) -> Vec<Guid> {
        let teams = harness.world.get::<Teams>(harness.player).unwrap();
        teams.presets[&TeamId::FIRST].avatars.clone()
    }

    fn name_client(harness: &mut Harness, codec: &str) {
        let client = ProtocolVersion(codec.to_owned());
        harness.world.entity_mut(harness.player).insert(client);
    }

    #[test]
    fn the_shooter_and_its_gun_are_given_once_and_only_once() {
        let mut harness = born_as(AETHER);

        let first = given(&mut harness);
        harness.sent();
        let second = given(&mut harness);

        assert_eq!(first, second);
        assert_eq!(tps_weapons(&harness.world, harness.player).len(), 1);
        let avatar = shooter(&harness);
        assert_eq!(
            harness.world.get::<Avatar>(avatar).unwrap().avatar_id,
            SHOOTER
        );
        assert_eq!(harness.world.get::<AvatarCore>(avatar).unwrap().level, 20);
        let added = |packet: &Packet| matches!(packet, Packet::AvatarAddNotify(_));
        assert!(!harness.sent().iter().any(added));
    }

    #[test]
    fn a_player_born_as_lumine_gets_her_shooter() {
        let mut harness = born_as(LUMINE);

        given(&mut harness);

        let avatar = harness.world.get::<Avatar>(shooter(&harness)).unwrap();
        assert_eq!(avatar.avatar_id, SHOOTER_TWIN);
    }

    #[test]
    fn the_gun_reaches_the_bag_before_the_shooter_that_carries_it() {
        let mut harness = born_as(AETHER);

        let guid = given(&mut harness);

        let sent = harness.sent();
        let gun = sent.iter().position(|packet| {
            let Packet::StoreItemChangeNotify(change) = packet else {
                return false;
            };
            let mut items = change.item_list.iter();
            items.any(|item| {
                let is_gun = matches!(item.detail, Some(item::Detail::TpsWeapon(_)));
                item.item_id == ICE_GUN.0 && is_gun
            })
        });
        let added = sent.iter().position(|packet| {
            let Packet::AvatarAddNotify(added) = packet else {
                return false;
            };
            let info = added.avatar.as_ref().unwrap();
            assert_eq!(info.tps_weapon_list[0].item_id, ICE_GUN.0);

            info.guid == guid.0 && added.is_in_team
        });
        assert!(gun.unwrap() < added.unwrap());
    }

    #[test]
    fn the_shooter_carries_its_gun_and_the_gun_s_abilities() {
        let mut harness = born_as(AETHER);

        given(&mut harness);

        let (world, avatar) = (&harness.world, shooter(&harness));
        let scene = &world.get::<AvatarSceneInfo>(avatar).unwrap().0;
        let gun = &scene.tps_weapon_list[0];
        assert_eq!((gun.item_id, gun.gadget_id), (ICE_GUN.0, 50_016_001));
        assert_eq!(gun.affix_map, [(224_001, 0)].into());
        let held = tps_weapons(world, harness.player)[0];
        assert_eq!(gun.guid, world.get::<ObjectGuid>(held).unwrap().0.0);
        assert_eq!(scene.weapon.as_ref().unwrap().item_id, CROSSBOW.0);

        let ability = open_shen_types::AbilityHash::of(ICE_GUN_ABILITY);
        let granted = world.get::<GrantedAbilities>(avatar).unwrap();
        assert!(granted.all().any(|hash| hash == ability));
    }

    fn gain(harness: &mut Harness, item: ItemId) {
        let items = [ItemCount { item, count: 1 }];
        let reason = ActionReasonType::OPEN_CHEST;
        grant(&mut harness.world, harness.player, &items, reason.into());
    }

    fn owned(harness: &Harness, item: ItemId) -> Guid {
        let world = &harness.world;
        let guns = tps_weapons(world, harness.player).into_iter();
        let mut of_item = guns.filter(|gun| world.get::<TpsWeapon>(*gun).unwrap().item_id == item);
        let gun = of_item.next().expect("the player has it");

        world.get::<ObjectGuid>(gun).unwrap().0
    }

    /// The items in the shooter's hands, as its scene info lists them.
    fn in_hand(harness: &Harness) -> Vec<ItemId> {
        let avatar = shooter(harness);
        let scene = &harness.world.get::<AvatarSceneInfo>(avatar).unwrap().0;
        let guns = scene.tps_weapon_list.iter();
        guns.map(|gun| ItemId(gun.item_id)).collect()
    }

    fn wear(harness: &mut Harness, avatar: Guid, items: &[ItemId]) -> Result<(), Retcode> {
        let guns: Vec<Guid> = items.iter().map(|item| owned(harness, *item)).collect();
        wear_guns(&mut harness.world, harness.player, avatar, &guns)
    }

    #[test]
    fn a_gained_gun_goes_to_the_hands_only_where_its_row_and_the_slot_allow_it() {
        let mut harness = born_as(AETHER);
        given(&mut harness);

        gain(&mut harness, ELECTRIC_GUN);
        assert_eq!(in_hand(&harness), [ICE_GUN]);
        gain(&mut harness, FIRE_GRENADE);
        assert_eq!(in_hand(&harness), [ICE_GUN, FIRE_GRENADE]);
        gain(&mut harness, LAUNCHER);
        assert_eq!(in_hand(&harness), [ICE_GUN, LAUNCHER, FIRE_GRENADE]);
    }

    #[test]
    fn a_full_slot_leaves_a_gained_gun_in_the_bag() {
        let mut harness = born_as(AETHER);
        let avatar = given(&mut harness);
        gain(&mut harness, ELECTRIC_GUN);
        wear(&mut harness, avatar, &[ICE_GUN, ELECTRIC_GUN]).unwrap();

        gain(&mut harness, LAUNCHER);

        assert_eq!(in_hand(&harness), [ICE_GUN, ELECTRIC_GUN]);
        owned(&harness, LAUNCHER);
    }

    #[test]
    fn a_second_gun_of_a_kind_is_lost() {
        let mut harness = born_as(AETHER);
        given(&mut harness);
        let items = [ItemCount { item: LAUNCHER, count: 2 }];
        let reason = ActionReasonType::OPEN_CHEST;

        let first = grant(&mut harness.world, harness.player, &items, reason.into());
        let again = grant(&mut harness.world, harness.player, &items, reason.into());

        assert_eq!((first.obtained.len(), first.lost[0].count), (1, 1));
        assert_eq!((again.obtained.len(), again.lost[0].count), (0, 2));
        assert_eq!(tps_weapons(&harness.world, harness.player).len(), 2);
    }

    #[test]
    fn a_gun_found_before_the_shooter_stays_in_the_bag_while_it_carries_the_first() {
        let mut harness = born_as(AETHER);
        gain(&mut harness, ELECTRIC_GUN);
        harness.settle();
        let mut harness = Harness::restored(&harness.snapshot(), NOW, false);

        given(&mut harness);

        assert_eq!(in_hand(&harness), [ICE_GUN]);
        owned(&harness, ELECTRIC_GUN);
    }

    #[test]
    fn a_player_with_another_gun_still_gets_the_first_one() {
        let mut harness = born_as(AETHER);
        gain(&mut harness, FIRE_GRENADE);

        given(&mut harness);

        assert_eq!(in_hand(&harness), [ICE_GUN, FIRE_GRENADE]);
    }

    #[test]
    fn a_wear_request_puts_exactly_its_list_in_the_hands_and_saves_it() {
        let mut harness = born_as(AETHER);
        let avatar = given(&mut harness);
        for item in [ELECTRIC_GUN, LAUNCHER, FIRE_GRENADE] {
            gain(&mut harness, item);
        }

        wear(&mut harness, avatar, &[ELECTRIC_GUN, ICE_GUN]).unwrap();

        assert_eq!(in_hand(&harness), [ELECTRIC_GUN, ICE_GUN]);
        harness.settle();
        let restored = Harness::restored(&harness.snapshot(), NOW, false);
        assert_eq!(in_hand(&restored), [ELECTRIC_GUN, ICE_GUN]);
        assert_eq!(tps_weapons(&restored.world, restored.player).len(), 4);
    }

    #[test]
    fn the_gun_of_a_save_without_places_is_in_the_hands() {
        let mut harness = born_as(AETHER);
        given(&mut harness);
        let gun = tps_weapons(&harness.world, harness.player)[0];
        harness.world.get_mut::<TpsWeapon>(gun).unwrap().carried = None;
        harness.settle();

        let restored = Harness::restored(&harness.snapshot(), NOW, false);

        assert_eq!(in_hand(&restored), [ICE_GUN]);
    }

    #[test]
    fn a_wear_request_past_a_limit_changes_nothing() {
        let mut harness = born_as(AETHER);
        let avatar = given(&mut harness);
        for item in [ELECTRIC_GUN, LAUNCHER, FIRE_GRENADE] {
            gain(&mut harness, item);
        }
        let before = in_hand(&harness);

        for (items, retcode) in [
            (vec![], Retcode::TPS_WEAPON_WEAR_EMPTY),
            (vec![ICE_GUN, ICE_GUN], Retcode::TPS_WEAPON_REPEATED),
            (vec![FIRE_GRENADE], Retcode::TPS_WEAPON_SLOT_LIMIT_INVALID),
            (
                vec![ICE_GUN, ELECTRIC_GUN, LAUNCHER],
                Retcode::TPS_WEAPON_SLOT_LIMIT_INVALID,
            ),
        ] {
            assert_eq!(wear(&mut harness, avatar, &items), Err(retcode));
        }

        let (world, player) = (&mut harness.world, harness.player);
        let stranger = wear_guns(world, player, avatar, &[Guid(9)]);
        assert_eq!(stranger, Err(Retcode::ITEM_NOT_EXIST));
        let nobody = wear_guns(world, player, Guid(9), &[Guid(9)]);
        assert_eq!(nobody, Err(Retcode::TPS_FORMAL_AVATAR_NOT_FOUND));
        assert_eq!(in_hand(&harness), before);
    }

    #[test]
    fn an_accessory_costs_its_material_once_and_works_from_then_on() {
        let mut harness = born_as(AETHER);
        let avatar = given(&mut harness);
        let gun = owned(&harness, ICE_GUN);
        let player = harness.player;
        let unlock = |harness: &mut Harness| {
            unlock_gun_accessory(&mut harness.world, player, gun, ICE_MAGAZINE)
        };
        assert_eq!(unlock(&mut harness), Err(Retcode::ITEM_COUNT_NOT_ENOUGH));

        gain(&mut harness, ICE_MAGAZINE_ITEM);
        gain(&mut harness, ICE_MAGAZINE_ITEM);
        assert_eq!(unlock(&mut harness), Ok(Some(avatar)));
        assert_eq!(unlock(&mut harness), Err(Retcode::FAIL));

        assert_eq!(item_count(&harness.world, player, ICE_MAGAZINE_ITEM), 1);
        harness.settle();
        let restored = Harness::restored(&harness.snapshot(), NOW, false);
        for harness in [&harness, &restored] {
            let (world, avatar) = (&harness.world, shooter(harness));
            let scene = &world.get::<AvatarSceneInfo>(avatar).unwrap().0;
            let affixes = [(224_001, 0), (224_012, 0)].into();
            assert_eq!(scene.tps_weapon_list[0].affix_map, affixes);
            let ability = open_shen_types::AbilityHash::of(ICE_MAGAZINE_ABILITY);
            let granted = world.get::<GrantedAbilities>(avatar).unwrap();
            assert!(granted.all().any(|hash| hash == ability));
        }
    }

    #[test]
    fn an_unlocked_accessory_is_named_by_its_gun_in_the_bag() {
        let mut harness = born_as(AETHER);
        given(&mut harness);
        gain(&mut harness, ICE_MAGAZINE_ITEM);
        let gun = owned(&harness, ICE_GUN);
        harness.settle();
        harness.sent();

        unlock_gun_accessory(&mut harness.world, harness.player, gun, ICE_MAGAZINE).unwrap();
        harness.settle();

        let changed = harness.sent().into_iter().find_map(|packet| match packet {
            Packet::StoreItemChangeNotify(change) => change.item_list.into_iter().next(),
            _ => None,
        });
        let Some(item::Detail::TpsWeapon(detail)) = changed.unwrap().detail else {
            panic!("the gun's detail expected");
        };
        assert_eq!(detail.accessory_id_list, [ICE_MAGAZINE]);
    }

    #[test]
    fn an_accessory_of_another_gun_is_refused() {
        let mut harness = born_as(AETHER);
        given(&mut harness);
        gain(&mut harness, LAUNCHER);
        gain(&mut harness, ICE_MAGAZINE_ITEM);
        let launcher = owned(&harness, LAUNCHER);
        let (world, player) = (&mut harness.world, harness.player);

        let refused = unlock_gun_accessory(world, player, launcher, ICE_MAGAZINE);

        assert_eq!(refused, Err(Retcode::FAIL));
        assert_eq!(item_count(world, player, ICE_MAGAZINE_ITEM), 1);
    }

    #[test]
    fn no_other_avatar_carries_the_gun() {
        let mut harness = born_as(AETHER);
        given(&mut harness);

        let aether = by_id(&harness.world, harness.player, AETHER).unwrap();
        props::rebuild_equip(&mut harness.world, aether);
        let info = avatar_info(&harness.world, aether).unwrap();

        assert!(info.tps_weapon_list.is_empty());
        let ability = open_shen_types::AbilityHash::of(ICE_GUN_ABILITY);
        let granted = harness.world.get::<GrantedAbilities>(aether).unwrap();
        assert!(!granted.all().any(|hash| hash == ability));
    }

    #[test]
    fn the_shooter_is_in_no_count_no_team_and_no_scene_s_list() {
        let mut harness = born_as(AETHER);
        let before = first_team(&harness);

        let guid = given(&mut harness);

        let player = harness.player;
        assert_eq!(count(&harness.world, player), 1);
        assert_eq!(ids(&harness.world, player), [AETHER]);
        assert_eq!(first_team(&harness), before);
        let world = &mut harness.world;
        let refused = set_up_team(world, player, TeamId(2), &[guid], guid, |_| true);
        assert!(refused.is_err());
        let owned = |id| Some(world.get::<ObjectGuid>(by_id(world, player, id)?)?.0);
        assert!(specified_avatars(&[SHOOTER], 1, owned).is_empty());
    }

    #[test]
    fn a_quest_lock_fields_the_shooter_and_its_end_brings_the_team_back() {
        let mut harness = born_as(AETHER);
        let guid = given(&mut harness);
        let player = harness.player;
        let team = harness.world.get::<ActiveTeam>(player).cloned();

        lock::lock_guids(&mut harness.world, player, &[guid]).unwrap();
        let fielded = harness.world.get::<ActiveTeam>(player).cloned().unwrap();
        lock::unlock(&mut harness.world, player);

        assert_eq!(fielded.avatars, [shooter(&harness)]);
        assert_eq!(harness.world.get::<ActiveTeam>(player).cloned(), team);
    }

    #[test]
    fn the_shooter_and_its_gun_come_back_with_the_save() {
        let mut harness = born_as(AETHER);
        let guid = given(&mut harness);
        harness.settle();
        let envelope = harness.snapshot();

        let mut restored = Harness::restored(&envelope, NOW, false);

        assert_eq!(count(&restored.world, restored.player), 1);
        let info = avatar_info(&restored.world, shooter(&restored)).unwrap();
        assert_eq!((info.guid, info.tps_weapon_list.len()), (guid.0, 1));
        assert_eq!(given(&mut restored), guid);
        assert_eq!(tps_weapons(&restored.world, restored.player).len(), 1);
    }

    /// A server that knew no shooter kept 10000134 as any other avatar.
    fn save_with_the_shooter_in_a_team() -> SaveEnvelope {
        let pack = test_pack_with(const_values_without(MALE_ID));
        let mut harness = Harness::restored_on(pack, &SaveEnvelope::default(), NOW, true);
        let (world, player) = (&mut harness.world, harness.player);
        set_born_data(world, player, AETHER, "Aether").unwrap();
        let reason = ActionReasonType::NONE;
        let outcome = obtain(world, player, SHOOTER, reason, AddNotify::Send);
        assert!(matches!(outcome, ObtainOutcome::Created { .. }));
        assert_eq!(first_team(&harness).len(), 2);
        harness.settle();

        harness.snapshot()
    }

    #[test]
    fn a_shooter_an_older_server_put_in_a_team_leaves_it_and_gets_its_gun() {
        let mut harness = Harness::restored(&save_with_the_shooter_in_a_team(), NOW, false);
        assert_eq!(first_team(&harness).len(), 1);
        assert_eq!(count(&harness.world, harness.player), 1);

        let guid = given(&mut harness);

        let avatar = shooter(&harness);
        assert_eq!(harness.world.get::<ObjectGuid>(avatar).unwrap().0, guid);
        let info = avatar_info(&harness.world, avatar).unwrap();
        assert_eq!(info.tps_weapon_list.len(), 1);
    }

    #[test]
    fn a_save_with_both_shooters_plays_the_one_the_player_was_born_as() {
        for (born, own) in [(AETHER, SHOOTER), (LUMINE, SHOOTER_TWIN)] {
            let pack = test_pack_with(const_values_without(MALE_ID));
            let mut harness = Harness::restored_on(pack, &SaveEnvelope::default(), NOW, true);
            let (world, player) = (&mut harness.world, harness.player);
            set_born_data(world, player, born, "Traveler").unwrap();
            for shooter in [SHOOTER, SHOOTER_TWIN] {
                obtain(
                    world,
                    player,
                    shooter,
                    ActionReasonType::NONE,
                    AddNotify::Skip,
                );
            }
            harness.settle();
            let whole = harness.snapshot();
            harness.world.entity_mut(player).remove::<ChooseAvatar>();
            let without_choice = harness.snapshot();

            for save in [whole, without_choice] {
                let restored = Harness::restored(&save, NOW, false);

                let avatar = restored.world.get::<Avatar>(shooter(&restored)).unwrap();
                assert_eq!(avatar.avatar_id, own);
                assert_eq!(count(&restored.world, restored.player), 1);
            }
        }
    }

    #[test]
    fn only_a_fielded_shooter_enters_a_scene_with_new_ammunition() {
        let mut harness = born_as(AETHER);
        let guid = given(&mut harness);
        harness.sent();
        let refills = |harness: &mut Harness| {
            refill_fielded(&mut harness.world, harness.player);
            let refill = |packet: &Packet| matches!(packet, Packet::TpsAmmunitionDataNotify(_));
            harness
                .sent()
                .iter()
                .filter(|packet| refill(packet))
                .count()
        };

        assert_eq!(refills(&mut harness), 0);
        lock::lock_guids(&mut harness.world, harness.player, &[guid]).unwrap();
        assert_eq!(refills(&mut harness), 1);
    }

    fn rounds(ammunition_id: u32, delta: i32) -> AbilityTpsAmmunitionChange {
        AbilityTpsAmmunitionChange { ammunition_id, delta, ..Default::default() }
    }

    /// The rounds the client is told it got for `delta` rounds of a kind.
    fn supplied(harness: &mut Harness, ammunition_id: u32, delta: i32) -> Vec<(u32, i32)> {
        let shooter = shooter(harness);
        let (world, player) = (&mut harness.world, harness.player);
        change_ammunition(
            world,
            player,
            shooter,
            &[rounds(ammunition_id, delta)],
            true,
        );

        let sent = harness.sent();
        let notifies = sent.iter().filter_map(|packet| match packet {
            Packet::TpsAmmunitionChangeNotify(notify) => Some(&notify.change_list),
            _ => None,
        });

        notifies
            .flatten()
            .map(|change| (change.ammunition_id, change.delta))
            .collect()
    }

    #[test]
    fn a_box_gives_the_rounds_that_were_shot_and_never_more() {
        const BULLETS: u32 = 1001;
        const LASER: u32 = 1002;

        let mut harness = born_as(AETHER);
        given(&mut harness);
        send_ammunition(&mut harness.world, harness.player);
        harness.sent();
        assert_eq!(supplied(&mut harness, BULLETS, 75), []);

        let shooter = shooter(&harness);
        let (world, player) = (&mut harness.world, harness.player);
        let shots = [rounds(BULLETS, -60), rounds(BULLETS, -40), rounds(LASER, 5)];
        change_ammunition(world, player, shooter, &shots, false);

        assert_eq!(supplied(&mut harness, BULLETS, 75), [(BULLETS, 75)]);
        assert_eq!(supplied(&mut harness, BULLETS, 75), [(BULLETS, 25)]);
        assert_eq!(supplied(&mut harness, LASER, 5), []);
        assert_eq!(supplied(&mut harness, 9999, 5), []);
    }

    #[test]
    fn rounds_the_client_loads_itself_count_as_held_without_an_answer() {
        const BULLETS: u32 = 1001;

        let mut harness = born_as(AETHER);
        given(&mut harness);
        send_ammunition(&mut harness.world, harness.player);
        harness.sent();

        let shooter = shooter(&harness);
        let (world, player) = (&mut harness.world, harness.player);
        let own = [rounds(BULLETS, -60), rounds(BULLETS, 10)];
        change_ammunition(world, player, shooter, &own, false);

        assert_eq!(harness.sent(), []);
        assert_eq!(supplied(&mut harness, BULLETS, 75), [(BULLETS, 50)]);
    }

    #[test]
    fn only_the_player_s_own_shooter_is_supplied() {
        let mut harness = born_as(AETHER);
        given(&mut harness);
        send_ammunition(&mut harness.world, harness.player);
        harness.sent();
        let (world, player) = (&mut harness.world, harness.player);

        change_ammunition(world, player, player, &[rounds(1001, -60)], false);

        assert_eq!(supplied(&mut harness, 1001, 75), []);
    }

    #[test]
    fn obtaining_the_shooter_as_a_common_avatar_is_refused() {
        let mut harness = born_as(AETHER);
        let (world, player) = (&mut harness.world, harness.player);
        let reason = ActionReasonType::NONE;

        let outcome = obtain(world, player, SHOOTER, reason, AddNotify::Send);

        assert_eq!(outcome, ObtainOutcome::Unknown);
        assert_eq!(count(&harness.world, harness.player), 1);
    }

    #[test]
    fn a_client_before_7_2_is_given_nothing() {
        for codec in CLIENTS_WITHOUT {
            let mut harness = born_as(AETHER);
            name_client(&mut harness, codec);

            assert_eq!(give(&mut harness.world, harness.player), None, "{codec}");
            assert!(tps_weapons(&harness.world, harness.player).is_empty());
        }
    }

    /// Whether the login burst names the avatar, its gun and its crossbow.
    fn listed_at_login(harness: &mut Harness) -> (bool, bool, bool) {
        let (world, player) = (&mut harness.world, harness.player);
        let avatars = avatar_data_notify(world, player).avatar_list;
        notify_all(world, player);

        let store = harness.sent().into_iter().find_map(|packet| match packet {
            Packet::PlayerStoreNotify(store) => Some(store.item_list),
            _ => None,
        });
        let holds = |id: ItemId| store.iter().flatten().any(|item| item.item_id == id.0);

        (
            avatars.iter().any(|avatar| avatar.avatar_id == SHOOTER.0),
            holds(ICE_GUN),
            holds(CROSSBOW),
        )
    }

    #[test]
    fn a_shooter_earned_on_a_newer_client_is_kept_from_an_older_one() {
        let mut harness = born_as(AETHER);
        given(&mut harness);
        harness.settle();
        harness.sent();

        assert_eq!(listed_at_login(&mut harness), (true, true, true));
        name_client(&mut harness, "v72");
        assert_eq!(listed_at_login(&mut harness), (true, true, true));
        name_client(&mut harness, "v66");
        assert_eq!(listed_at_login(&mut harness), (false, false, false));
    }

    /// The stock the avatars' part of the login burst sends, ids and counts.
    fn stock_at_login(harness: &mut Harness) -> Option<Vec<(u32, u32)>> {
        crate::avatar::notify_all(&mut harness.world, harness.player);

        harness.sent().into_iter().find_map(|packet| match packet {
            Packet::TpsAmmunitionDataNotify(stock) => {
                let rows = stock.ammunition_list.iter();
                Some(rows.map(|row| (row.ammunition_id, row.count)).collect())
            }
            _ => None,
        })
    }

    #[test]
    fn only_a_player_with_the_shooter_logs_in_to_the_most_of_every_ammunition() {
        let mut harness = born_as(AETHER);
        assert_eq!(stock_at_login(&mut harness), None);

        given(&mut harness);

        let full = vec![(1001, 2000), (1002, 90)];
        assert_eq!(stock_at_login(&mut harness), Some(full));
        name_client(&mut harness, "v66");
        assert_eq!(stock_at_login(&mut harness), None);
    }
}
