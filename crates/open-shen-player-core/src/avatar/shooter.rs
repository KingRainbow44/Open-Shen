//! The shooter: the Traveler with a gun, an avatar beside the roster that only a quest fields.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AbilitySyncStateInfo, AvatarTpsWeapon, EntityRendererChangedInfo, SceneWeaponInfo,
    TpsAmmunition, TpsAmmunitionDataNotify,
};
use open_shen_resources::ResourcePack;
use open_shen_types::{AvatarId, Guid, ItemId};
use tracing::error;

use super::obtain::{create, send_add_notify};
use super::{born_male, info, props};
use crate::item::{TpsWeapon, flush_item_notifies, grant_tps_weapon, tps_weapons};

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
    if tps_weapons(world, player).is_empty()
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

/// The guns `avatar` carries, none unless it is a shooter.
pub(super) fn guns(world: &World, avatar: Entity) -> Vec<Entity> {
    let Some((player, _)) = owner_of(world, avatar) else {
        return Vec::new();
    };
    if world.get::<ShooterAvatar>(player) != Some(&ShooterAvatar(avatar)) {
        return Vec::new();
    }

    tps_weapons(world, player)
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
    let ammunition_list = rows
        .map(|row| TpsAmmunition {
            ammunition_id: row.id,
            count: row.max_count,
            ..Default::default()
        })
        .collect();
    let notify = TpsAmmunitionDataNotify { ammunition_list, ..Default::default() };
    send(world, Recipient::Player(uid), notify);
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

    use super::*;
    use crate::avatar::{
        AddNotify, AvatarCore, ObtainOutcome, avatar_data_notify, avatar_info, by_id, count, ids,
        obtain,
    };
    use crate::basic::set_born_data;
    use crate::basic::testing::{
        AETHER, CROSSBOW, Harness, ICE_GUN, ICE_GUN_ABILITY, LUMINE, NOW, SHOOTER, SHOOTER_TWIN,
        const_values_without, test_pack_with,
    };
    use crate::item::notify_all;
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

            let restored = Harness::restored(&harness.snapshot(), NOW, false);

            let avatar = restored.world.get::<Avatar>(shooter(&restored)).unwrap();
            assert_eq!(avatar.avatar_id, own);
            assert_eq!(count(&restored.world, restored.player), 1);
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
