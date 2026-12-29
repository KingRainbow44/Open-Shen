use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ActionReasonType, AddNoGachaAvatarCardNotify, AddNoGachaAvatarCardTransferItem, AvatarAddNotify,
};
use open_shen_resources::{
    AvatarRow, AvatarTables, ProfilePictureUnlockType, QualityType, ResourcePack,
};
use open_shen_types::{AvatarId, Guid, ItemCount, ItemId, SkillDepotId};
use tracing::{error, warn};

use super::level::raise_to_level;
use super::{
    AvatarCore, AvatarDepots, AvatarFetter, Roster, avatar_info, by_id, info, props, shooter,
};
use crate::basic::guid::next_guid;
use crate::basic::profile;
use crate::event::{PlayerEventKind, emit_player};
use crate::item::{EquipInit, grant, grant_equipment};
use crate::team;

const FIRST_LEVEL: u32 = 1;
const RARE_GROWTH_PARAM: &str = "CONST_VALUE_RARE_GROWTH_PARAM";

#[derive(Debug, PartialEq, Eq)]
pub enum ObtainOutcome {
    Created {
        guid: Guid,
    },
    /// A duplicate, empty when neither the card change table nor 7.2's rule gives anything.
    Converted {
        items: Vec<ItemCount>,
    },
    /// No avatar row for the id, or the shooter's, which only `shooter::give` gives.
    Unknown,
    /// No guid left for this player, the guid is taken, or the initial weapon was not granted.
    Failed,
}

/// Whether the notify is sent: the born avatar reaches the client in the login burst instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddNotify {
    Send,
    Skip,
}

pub fn obtain(
    world: &mut World,
    player: Entity,
    avatar_id: AvatarId,
    reason: ActionReasonType,
    notify: AddNotify,
) -> ObtainOutcome {
    obtain_by_card(world, player, avatar_id, None, reason, notify)
}

fn obtain_by_card(
    world: &mut World,
    player: Entity,
    avatar_id: AvatarId,
    card: Option<ItemId>,
    reason: ActionReasonType,
    notify: AddNotify,
) -> ObtainOutcome {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.avatar().avatars.get(avatar_id) else {
        warn!(
            "avatar {} is not in the pack; nothing obtained",
            avatar_id.0
        );
        return ObtainOutcome::Unknown;
    };

    if shooter::is_shooter_id(&data, avatar_id) {
        warn!("avatar {} is only a quest's to give", avatar_id.0);
        return ObtainOutcome::Unknown;
    }

    if by_id(world, player, avatar_id).is_some() {
        return convert_duplicate(world, player, avatar_id, card, reason);
    }

    let Some((avatar, guid)) = create(world, player, row, FIRST_LEVEL) else {
        return ObtainOutcome::Failed;
    };

    register_avatar(world, player, avatar, avatar_id);

    if notify == AddNotify::Send {
        announce_added(world, player, avatar, guid);
    }

    emit_player(
        world,
        player,
        PlayerEventKind::AvatarObtained { guid, avatar_id, reason },
    );

    ObtainOutcome::Created { guid }
}

/// Spawns an avatar at `level` in its initial weapon, in no roster yet.
///
/// Fails without that weapon.
pub(super) fn create(
    world: &mut World,
    player: Entity,
    row: &AvatarRow,
    level: u32,
) -> Option<(Entity, Guid)> {
    let guid = next_guid(world, player)?;
    let avatar = spawn_avatar(world, player, guid, row.id)?;

    let data = world.resource::<GameData>().0.clone();
    let born = world.resource::<WallClock>().now();
    world.entity_mut(avatar).insert((
        Avatar { avatar_id: row.id },
        AvatarCore { level, exp: 0, promote_level: 0, born },
        fresh_depots(&data, row.skill_depot_id),
        AvatarFetter::default(),
    ));
    let Some(weapon) = grant_initial_weapon(world, player, row.initial_weapon) else {
        error!(
            "avatar {} not obtained without its initial weapon",
            row.id.0
        );
        world.despawn(avatar);

        return None;
    };

    wear_initial_weapon(world, avatar, weapon);

    Some((avatar, guid))
}

/// Spawns the avatar object, logging the failure.
fn spawn_avatar(
    world: &mut World,
    player: Entity,
    guid: Guid,
    avatar_id: AvatarId,
) -> Option<Entity> {
    match spawn_object(world, player, guid) {
        Ok(avatar) => Some(avatar),
        Err(error) => {
            error!("avatar {} not spawned: {error}", avatar_id.0);
            None
        }
    }
}

/// The depot at promote level 0, with its skills and talents opened.
fn fresh_depots(data: &ResourcePack, depot: SkillDepotId) -> AvatarDepots {
    let mut depots = AvatarDepots { current: depot, depots: BTreeMap::new() };
    depots.open_current(data.avatar(), 0);

    depots
}

/// Tells the client about the new avatar, and puts it in the team when there is room.
fn announce_added(world: &mut World, player: Entity, avatar: Entity, guid: Guid) {
    let in_team = team::takes_new_avatar(world, player);
    send_add_notify(world, player, avatar, in_team);
    if in_team {
        team::append_to_current(world, player, guid);
    }
}

/// Builds the props and scene info, joins the roster and unlocks the avatar's pictures.
fn register_avatar(world: &mut World, player: Entity, avatar: Entity, avatar_id: AvatarId) {
    let data = world.resource::<GameData>().0.clone();
    super::open_depots(world, avatar, data.avatar());
    props::rebuild_base(world, avatar);
    props::rebuild_equip(world, avatar);
    props::rebuild_talent(world, avatar);
    props::rebuild_depot(world, avatar);
    info::write_scene_info(world, avatar);

    let mut player_entity = world.entity_mut(player);
    let mut roster = player_entity.entry::<Roster>().or_default().into_mut();
    roster.0.insert(avatar_id, avatar);

    let by_avatar = ProfilePictureUnlockType::ByAvatar;
    profile::unlock_pictures(world, player, by_avatar, avatar_id.0);
}

/// The avatar id, then its initial level, 1 when blank.
pub(crate) fn gain_from_card(
    world: &mut World,
    player: Entity,
    card: ItemId,
    params: &[String],
    reason: ActionReasonType,
) {
    let Some(avatar_id) = params.first().and_then(|id| id.parse().ok()).map(AvatarId) else {
        warn!("card {card} names no avatar; nothing obtained");
        return;
    };

    let initial_level = params
        .get(1)
        .and_then(|level| level.parse().ok())
        .unwrap_or(1);

    let outcome = obtain_by_card(
        world,
        player,
        avatar_id,
        Some(card),
        reason,
        AddNotify::Send,
    );
    if !matches!(outcome, ObtainOutcome::Created { .. }) {
        return;
    }

    if let Some(avatar) = by_id(world, player, avatar_id) {
        raise_to_level(world, avatar, initial_level);
    }

    let notify = AddNoGachaAvatarCardNotify {
        item_id: card.0,
        avatar_id: avatar_id.0,
        initial_level,
        initial_promote_level: 0,
        is_transfer_to_item: false,
        reason: reason.0 as u32,
        ..Default::default()
    };

    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        send(world, Recipient::Player(uid), notify);
    }
}

fn grant_initial_weapon(world: &mut World, player: Entity, item_id: ItemId) -> Option<Entity> {
    let report = grant_equipment(world, player, item_id, EquipInit::NEW_WEAPON);
    let guid = report.obtained.first()?.guid?;

    world.resource::<GuidIndex>().get(guid)
}

/// The avatar is not in the roster yet, so none of the wear checks apply.
fn wear_initial_weapon(world: &mut World, avatar: Entity, weapon: Entity) {
    let equipment = Equipment { weapon: Some(weapon), ..Default::default() };
    world.entity_mut(avatar).insert(equipment);
    world.entity_mut(weapon).insert(EquippedBy(avatar));
}

pub(super) fn send_add_notify(world: &mut World, player: Entity, avatar: Entity, is_in_team: bool) {
    let (Some(uid), Some(info)) = (
        world.get::<PlayerUid>(player).map(|uid| uid.0),
        avatar_info(world, avatar),
    ) else {
        return;
    };
    let notify = AvatarAddNotify {
        avatar: Some(info),
        is_in_team,
        ..Default::default()
    };
    send(world, Recipient::Player(uid), notify);
}

/// `mainCostItemId` of the first talent of the avatar's depot.
pub fn constellation_item(tables: &AvatarTables, avatar_id: AvatarId) -> Option<ItemId> {
    let depot = tables.avatars.get(avatar_id)?.skill_depot_id;
    let first = tables
        .skill_depots
        .get(depot)?
        .talents
        .iter()
        .find(|id| **id != 0)?;
    let item = tables.talents.get(*first)?.main_cost_item_id;

    (item.0 != 0).then_some(item)
}

/// 7.2 `ITEM_USE_GAIN_AVATAR_TALENT_MATERIAL`, which 3.4 lacks: `count` of its constellation item.
pub fn add_talent_material(
    world: &mut World,
    player: Entity,
    avatar_id: AvatarId,
    count: u32,
    reason: ActionReasonType,
) {
    let data = world.resource::<GameData>().0.clone();
    let Some(item) = constellation_item(data.avatar(), avatar_id) else {
        warn!(
            "avatar {} has no constellation item; {count} talent material lost",
            avatar_id.0
        );
        return;
    };

    let line = ItemCount { item, count };
    grant(world, player, &[line], reason.into());
}

/// Unlocked constellations plus constellation items still held, as the duplicate rule counts them.
pub fn constellation_count(world: &World, player: Entity, avatar_id: AvatarId) -> u32 {
    let data = &world.resource::<GameData>().0;
    let item = constellation_item(data.avatar(), avatar_id);
    let held = item.map_or(0, |item| crate::item::count(world, player, item));
    let owned = by_id(world, player, avatar_id);
    let unlocked = owned.map_or(0, |avatar| super::talent_count(world, avatar));

    unlocked.saturating_add(held)
}

/// The 3.4 card change award for the repeat this copy makes, then 7.2's Stella Fortuna rule.
pub fn duplicate_items(pack: &ResourcePack, avatar_id: AvatarId, talents: u32) -> Vec<ItemCount> {
    let growth = RareGrowth::read(pack);
    let mut items: Vec<ItemCount> = growth
        .as_ref()
        .and_then(|growth| growth.stella_fortuna(pack.avatar(), avatar_id, talents))
        .into_iter()
        .collect();

    // The constellation count stands in for the stored repeat count, so this copy is one past it.
    let repeat = talents.saturating_add(1);
    match card_change_award(pack.avatar(), avatar_id, repeat) {
        Some(award) => items.extend(award),
        None => items.extend(growth.and_then(|growth| {
            let below = talents < growth.constellations;
            let item = constellation_item(pack.avatar(), avatar_id).filter(|_| below)?;

            Some(ItemCount { item, count: 1 })
        })),
    }

    items
}

/// `CONST_VALUE_RARE_GROWTH_PARAM`, 7.2's `[5, 225, 104300, 7016, 6]`.
///
/// The values 225 and 7016 are unread.
struct RareGrowth {
    stars: u32,
    item: ItemId,
    constellations: u32,
}

impl RareGrowth {
    fn read(pack: &ResourcePack) -> Option<Self> {
        let param: Vec<u32> = pack
            .item()
            .const_values
            .get(RARE_GROWTH_PARAM)?
            .iter()
            .map(|value| value.parse().unwrap_or(0))
            .collect();
        let &[stars, _, item, _, constellations, ..] = param.as_slice() else {
            return None;
        };

        Some(Self { stars, item: ItemId(item), constellations })
    }

    /// The item's tutorial: a five-star character already at six constellations gives one.
    fn stella_fortuna(
        &self,
        tables: &AvatarTables,
        avatar_id: AvatarId,
        talents: u32,
    ) -> Option<ItemCount> {
        let maxed = talents >= self.constellations && self.stars == 5 && self.item.0 != 0;
        let five_star = is_five_star(tables, avatar_id)?;

        (maxed && five_star).then_some(ItemCount { item: self.item, count: 1 })
    }
}

fn is_five_star(tables: &AvatarTables, avatar_id: AvatarId) -> Option<bool> {
    let quality = tables.avatars.get(avatar_id)?.quality_type;
    Some(matches!(
        quality,
        QualityType::Orange | QualityType::OrangeSp
    ))
}

/// The avatar's row, else the lowest row of its rarity with that avatar's item swapped for its own.
fn card_change_award(
    tables: &AvatarTables,
    avatar_id: AvatarId,
    repeat: u32,
) -> Option<Vec<ItemCount>> {
    if let Some(row) = tables.card_changes.get(avatar_id) {
        return row.repeat_award(repeat).map(<[ItemCount]>::to_vec);
    }

    let five_star = is_five_star(tables, avatar_id)?;
    let mut rows = tables.card_changes.iter();
    let template = rows.find(|row| is_five_star(tables, row.avatar_id) == Some(five_star))?;
    let theirs = constellation_item(tables, template.avatar_id)?;
    let ours = constellation_item(tables, avatar_id)?;
    let swap = |line: &ItemCount| ItemCount {
        item: if line.item == theirs { ours } else { line.item },
        ..*line
    };

    Some(template.repeat_award(repeat)?.iter().map(swap).collect())
}

/// Grants the transfer items, then tells the client the card turned into them.
fn convert_duplicate(
    world: &mut World,
    player: Entity,
    avatar_id: AvatarId,
    card: Option<ItemId>,
    reason: ActionReasonType,
) -> ObtainOutcome {
    let data = world.resource::<GameData>().0.clone();
    let constellations = constellation_count(world, player, avatar_id);
    let items = duplicate_items(&data, avatar_id, constellations);
    let report = grant(world, player, &items, reason.into());

    let transfer_item_list = report
        .obtained
        .iter()
        .map(|obtained| AddNoGachaAvatarCardTransferItem {
            item_id: obtained.item_id.0,
            count: obtained.count,
            is_new: obtained.new,
            ..Default::default()
        })
        .collect();
    let notify = AddNoGachaAvatarCardNotify {
        item_id: card.map_or(0, |card| card.0),
        is_transfer_to_item: !items.is_empty(),
        transfer_item_list,
        reason: reason.0 as u32,
        ..Default::default()
    };

    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        send(world, Recipient::Player(uid), notify);
    }

    ObtainOutcome::Converted { items }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{AddNoGachaAvatarCardNotify, StoreItemChangeNotify};
    use open_shen_proto::{MessageKind, Packet};
    use open_shen_types::{SkillDepotId, SkillId, Uid};

    use super::*;
    use crate::avatar::{AvatarCore, AvatarDepots, TalentId, by_id, count};
    use crate::basic::born::set_born_data;
    use crate::basic::guid::GuidSeq;
    use crate::basic::testing::{
        AETHER, CONSTELLATION, DULL_BLADE, Harness, LUMINE, NOW, OTHER_AVATAR, STELLA, UID,
        UNARMED_AVATAR,
    };
    use crate::event::PlayerEventKind;
    use crate::item::Weapon;
    use crate::team::facts::WorldFacts;
    use crate::team::lock::lock_avatar_ids;
    use crate::team::{TeamId, TeamPreset, Teams};

    fn obtain_other(harness: &mut Harness, notify: AddNotify) -> ObtainOutcome {
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;

        obtain(&mut harness.world, player, OTHER_AVATAR, reason, notify)
    }

    #[test]
    fn a_new_avatar_has_level_one_its_depot_and_its_initial_weapon_worn() {
        let mut harness = Harness::spawned();
        let outcome = obtain_other(&mut harness, AddNotify::Send);
        let guid = Guid::new(UID, 1);
        assert_eq!(outcome, ObtainOutcome::Created { guid });

        let world = &harness.world;
        let avatar = by_id(world, harness.player, OTHER_AVATAR).unwrap();
        assert_eq!(world.get::<ObjectGuid>(avatar), Some(&ObjectGuid(guid)));
        assert_eq!(world.get::<Avatar>(avatar).unwrap().avatar_id, OTHER_AVATAR);
        let core = AvatarCore { level: 1, exp: 0, promote_level: 0, born: NOW };
        assert_eq!(world.get::<AvatarCore>(avatar), Some(&core));
        let depots = world.get::<AvatarDepots>(avatar).unwrap();
        assert_eq!(depots.current, SkillDepotId(9003));
        let levels = &depots.current_state().unwrap().skill_levels;
        let skills: Vec<_> = levels.keys().map(|skill| skill.0).collect();
        assert_eq!(skills, [90031, 90032, 90033]);
        assert_eq!(levels[&SkillId(90031)], 1);
        let scene = &world.get::<AvatarSceneInfo>(avatar).unwrap().0;
        assert_eq!((scene.uid, scene.guid), (UID.0, guid.0));
        assert_eq!(scene.skill_depot_id, 9003);
        let sources = world.get::<PropSources>(avatar).unwrap();
        assert!(sources.get(PropSource::Base).is_some());

        let weapon = world.get::<Equipment>(avatar).unwrap().weapon.unwrap();
        assert_eq!(world.get::<Weapon>(weapon).unwrap().item_id, DULL_BLADE);
        assert_eq!(world.get::<EquippedBy>(weapon), Some(&EquippedBy(avatar)));
        let weapon_guid = Guid::new(UID, 2);
        assert_eq!(
            world.get::<ObjectGuid>(weapon),
            Some(&ObjectGuid(weapon_guid))
        );

        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        let expected = [
            MessageKind::StoreItemChangeNotify,
            MessageKind::AvatarAddNotify,
        ];
        assert_eq!(kinds, expected);
        let change = StoreItemChangeNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!(change.item_list[0].guid, weapon_guid.0);
        let added = AvatarAddNotify::try_from(sent[1].clone()).unwrap();
        let info = added.avatar.unwrap();
        assert_eq!(info.guid, guid.0);
        assert_eq!(info.equip_guid_list, [weapon_guid.0]);
        assert!(added.is_in_team);
        harness.settle();
        let obtained = PlayerEventKind::AvatarObtained {
            guid,
            avatar_id: OTHER_AVATAR,
            reason: ActionReasonType::ADD_AVATAR,
        };

        assert!(harness.events().contains(&obtained));
    }

    #[test]
    fn a_skipped_add_notify_sends_nothing() {
        let mut harness = Harness::spawned();
        let outcome = obtain_other(&mut harness, AddNotify::Skip);
        assert_eq!(outcome, ObtainOutcome::Created { guid: Guid::new(UID, 1) });
        let kinds: Vec<_> = harness.sent().iter().map(|packet| packet.kind()).collect();
        assert!(!kinds.contains(&MessageKind::AvatarAddNotify));
    }

    #[test]
    fn an_avatar_whose_initial_weapon_is_unknown_is_not_created() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        let notify = AddNotify::Send;
        let outcome = obtain(&mut harness.world, player, UNARMED_AVATAR, reason, notify);
        assert_eq!(outcome, ObtainOutcome::Failed);
        assert_eq!(count(&harness.world, player), 0);
        let avatars = harness
            .world
            .query::<&Avatar>()
            .iter(&harness.world)
            .count();
        assert_eq!(avatars, 0);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn an_unknown_avatar_id_creates_nothing() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        let outcome = obtain(
            &mut harness.world,
            player,
            AvatarId(42),
            reason,
            AddNotify::Send,
        );
        assert_eq!(outcome, ObtainOutcome::Unknown);
        assert_eq!(count(&harness.world, player), 0);
        assert_eq!(harness.world.get::<GuidSeq>(player), Some(&GuidSeq(0)));
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_duplicate_leaves_the_roster_as_it_was() {
        let mut harness = Harness::spawned();
        obtain_other(&mut harness, AddNotify::Skip);
        let again = obtain_other(&mut harness, AddNotify::Send);
        let items = vec![ItemCount { item: CONSTELLATION, count: 1 }];
        assert_eq!(again, ObtainOutcome::Converted { items });
        assert_eq!(count(&harness.world, harness.player), 1);
        let player = harness.player;
        // The avatar and its weapon, then the constellation material's stack.
        assert_eq!(harness.world.get::<GuidSeq>(player), Some(&GuidSeq(3)));
    }

    #[test]
    fn an_exhausted_guid_sequence_fails_without_an_avatar() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        harness.world.entity_mut(player).insert(GuidSeq(u32::MAX));
        let outcome = obtain_other(&mut harness, AddNotify::Send);
        assert_eq!(outcome, ObtainOutcome::Failed);
        assert_eq!(count(&harness.world, player), 0);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_save_with_a_stale_guid_seq_still_obtains_a_fresh_guid() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        obtain_other(&mut harness, AddNotify::Skip);
        harness.world.entity_mut(player).insert(GuidSeq(0));
        let envelope = harness.snapshot();

        let mut restored = Harness::restored(&envelope, NOW, false);
        let player = restored.player;
        let reason = ActionReasonType::ADD_AVATAR;
        let outcome = obtain(&mut restored.world, player, AETHER, reason, AddNotify::Skip);
        let guid = Guid::new(UID, 3);
        assert_eq!(outcome, ObtainOutcome::Created { guid });
    }

    #[test]
    fn rosters_of_two_players_do_not_mix() {
        let mut harness = Harness::spawned();
        let other = harness
            .registry
            .restore_player(
                &mut harness.world,
                Uid(10002),
                &SaveEnvelope::default(),
                WorldRole::Owner,
            )
            .unwrap();
        let reason = ActionReasonType::ADD_AVATAR;
        obtain(&mut harness.world, other, AETHER, reason, AddNotify::Skip);
        assert_eq!(count(&harness.world, harness.player), 0);
        assert_eq!(by_id(&harness.world, harness.player, AETHER), None);
        assert!(by_id(&harness.world, other, AETHER).is_some());
    }

    fn born_aether(harness: &mut Harness) -> Guid {
        let player = harness.player;
        set_born_data(&mut harness.world, player, AETHER, "Aether").unwrap();
        harness.sent();
        let aether = by_id(&harness.world, player, AETHER).unwrap();

        harness.world.get::<ObjectGuid>(aether).unwrap().0
    }

    fn first_team(harness: &Harness) -> TeamPreset {
        let teams = harness.world.get::<Teams>(harness.player).unwrap();
        teams.presets[&TeamId::FIRST].clone()
    }

    fn add_notify(sent: &[Packet]) -> AvatarAddNotify {
        sent.iter()
            .find_map(|packet| AvatarAddNotify::try_from(packet.clone()).ok())
            .unwrap()
    }

    #[test]
    fn a_new_avatar_joins_a_current_team_of_three_or_fewer_behind_the_lead() {
        let mut harness = Harness::spawned();
        let aether = born_aether(&mut harness);

        let ObtainOutcome::Created { guid } = obtain_other(&mut harness, AddNotify::Send) else {
            panic!("not created");
        };

        let sent = harness.sent();
        assert!(add_notify(&sent).is_in_team);
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        let added = kinds
            .iter()
            .position(|kind| *kind == MessageKind::AvatarAddNotify);
        let team = kinds
            .iter()
            .position(|kind| *kind == MessageKind::AvatarTeamUpdateNotify);
        assert!(added.unwrap() < team.unwrap());
        let first = first_team(&harness);
        assert_eq!(first.avatars, [aether, guid]);
        assert_eq!(first.last_current, Some(aether));
        let active = harness.world.get::<ActiveTeam>(harness.player).unwrap();
        assert_eq!(active.avatars.len(), 2);
    }

    #[test]
    fn a_new_avatar_joins_a_current_team_of_exactly_three() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let aether = born_aether(&mut harness);
        let reason = ActionReasonType::ADD_AVATAR;
        let ObtainOutcome::Created { guid: lumine } =
            obtain(&mut harness.world, player, LUMINE, reason, AddNotify::Skip)
        else {
            panic!("not created");
        };

        let mut teams = harness.world.get_mut::<Teams>(player).unwrap();
        let first = teams.presets.get_mut(&TeamId::FIRST).unwrap();
        first.avatars = vec![aether, lumine, aether];

        obtain_other(&mut harness, AddNotify::Send);

        assert!(add_notify(&harness.sent()).is_in_team);
    }

    #[test]
    fn a_new_avatar_stays_out_of_a_current_team_of_four() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let aether = born_aether(&mut harness);
        let reason = ActionReasonType::ADD_AVATAR;
        let ObtainOutcome::Created { guid: lumine } =
            obtain(&mut harness.world, player, LUMINE, reason, AddNotify::Skip)
        else {
            panic!("not created");
        };

        // The test pack has three obtainable avatars, so the four slots repeat two of them.
        let mut teams = harness.world.get_mut::<Teams>(player).unwrap();
        let first = teams.presets.get_mut(&TeamId::FIRST).unwrap();
        first.avatars = vec![aether, lumine, aether, lumine];

        obtain_other(&mut harness, AddNotify::Send);

        let sent = harness.sent();
        assert!(!add_notify(&sent).is_in_team);
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        assert!(!kinds.contains(&MessageKind::AvatarTeamUpdateNotify));
        assert_eq!(
            first_team(&harness).avatars,
            [aether, lumine, aether, lumine]
        );
    }

    #[test]
    fn a_new_avatar_stays_out_of_the_team_in_co_op() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let aether = born_aether(&mut harness);
        let facts = WorldFacts { players: 2, ..WorldFacts::default() };
        harness.world.entity_mut(player).insert(facts);

        obtain_other(&mut harness, AddNotify::Send);

        assert!(!add_notify(&harness.sent()).is_in_team);
        assert_eq!(first_team(&harness).avatars, [aether]);
    }

    #[test]
    fn a_new_avatar_stays_out_of_the_team_under_a_quest_lock() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let aether = born_aether(&mut harness);
        lock_avatar_ids(&mut harness.world, player, &[AETHER]).unwrap();
        harness.sent();

        obtain_other(&mut harness, AddNotify::Send);

        assert!(!add_notify(&harness.sent()).is_in_team);
        assert_eq!(first_team(&harness).avatars, [aether]);
    }

    fn set_talents(harness: &mut Harness, talents: u32) {
        let avatar = by_id(&harness.world, harness.player, OTHER_AVATAR).unwrap();
        let mut depots = harness.world.get::<AvatarDepots>(avatar).unwrap().clone();
        let current = depots.current;
        let state = depots.depots.get_mut(&current).unwrap();
        state.talents = (1..=talents).map(TalentId).collect();
        harness.world.entity_mut(avatar).insert(depots);
    }

    #[test]
    fn a_duplicate_card_becomes_the_constellation_material() {
        let mut harness = Harness::spawned();
        obtain_other(&mut harness, AddNotify::Skip);
        harness.sent();

        obtain_other(&mut harness, AddNotify::Send);

        assert_eq!(
            crate::item::count(&harness.world, harness.player, CONSTELLATION),
            1
        );
        let sent = harness.sent();
        let card = sent
            .iter()
            .find_map(|packet| AddNoGachaAvatarCardNotify::try_from(packet.clone()).ok())
            .unwrap();
        assert_eq!(card.avatar_id, 0);
        assert!(card.is_transfer_to_item);
        assert_eq!(card.reason, ActionReasonType::ADD_AVATAR.0 as u32);
        let transfer = &card.transfer_item_list[0];
        assert_eq!((transfer.item_id, transfer.count), (CONSTELLATION.0, 1));
        assert!(transfer.is_new);
    }

    #[test]
    fn a_five_star_duplicate_at_six_constellations_gives_one_masterless_stella_fortuna() {
        let mut harness = Harness::spawned();
        obtain_other(&mut harness, AddNotify::Skip);
        set_talents(&mut harness, 6);

        let again = obtain_other(&mut harness, AddNotify::Send);

        let items = vec![ItemCount { item: STELLA, count: 1 }];
        assert_eq!(again, ObtainOutcome::Converted { items });
        assert_eq!(
            crate::item::count(&harness.world, harness.player, STELLA),
            1
        );
        assert_eq!(
            crate::item::count(&harness.world, harness.player, CONSTELLATION),
            0
        );
    }

    #[test]
    fn constellation_items_still_held_count_toward_six_constellations() {
        let mut harness = Harness::spawned();
        obtain_other(&mut harness, AddNotify::Skip);
        set_talents(&mut harness, 5);
        let held = ItemCount { item: CONSTELLATION, count: 1 };
        grant(
            &mut harness.world,
            harness.player,
            &[held],
            ActionReasonType::GM.into(),
        );

        let again = obtain_other(&mut harness, AddNotify::Send);

        let items = vec![ItemCount { item: STELLA, count: 1 }];
        assert_eq!(again, ObtainOutcome::Converted { items });
        let count = constellation_count(&harness.world, harness.player, OTHER_AVATAR);
        assert_eq!(count, 6);
    }

    #[test]
    fn a_four_star_duplicate_at_six_constellations_gives_no_transfer_item() {
        use open_shen_resources::{
            AvatarRow, AvatarSkillDepotRow, AvatarTalentRow, ConstValueRow, ConstValues,
            ItemTables, QualityType, Table,
        };

        let avatar = AvatarRow {
            id: OTHER_AVATAR,
            quality_type: QualityType::Purple,
            skill_depot_id: SkillDepotId(9003),
            ..Default::default()
        };

        let depot = AvatarSkillDepotRow {
            id: SkillDepotId(9003),
            talents: vec![0, 901],
            ..Default::default()
        };

        let talent = AvatarTalentRow {
            talent_id: 901,
            main_cost_item_id: CONSTELLATION,
            main_cost_item_count: 1,
            ..Default::default()
        };

        let rare_growth = ConstValueRow {
            name: "CONST_VALUE_RARE_GROWTH_PARAM".to_owned(),
            value: ["5", "225", "104300", "7016", "6"]
                .map(str::to_owned)
                .to_vec(),
        };

        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_avatar(AvatarTables {
            avatars: Table::from_rows("avatars", vec![avatar]).unwrap(),
            skill_depots: Table::from_rows("depots", vec![depot]).unwrap(),
            talents: Table::from_rows("talents", vec![talent]).unwrap(),
            ..Default::default()
        });
        pack.set_item(ItemTables {
            const_values: ConstValues::from_rows("consts", vec![rare_growth]).unwrap(),
            ..Default::default()
        });

        assert_eq!(duplicate_items(&pack, OTHER_AVATAR, 6), []);
        let constellation = ItemCount { item: CONSTELLATION, count: 1 };
        assert_eq!(duplicate_items(&pack, OTHER_AVATAR, 5), [constellation]);
    }

    mod card_change {
        use open_shen_resources::{
            AvatarCardChangeRow, AvatarCardRepeat, AvatarRow, AvatarSkillDepotRow, AvatarTalentRow,
            ConstValueRow, ConstValues, ItemTables, QualityType, Table,
        };
        use open_shen_types::SkillDepotId;

        use super::*;

        const AYAKA: AvatarId = AvatarId(10_000_002);
        const LISA: AvatarId = AvatarId(10_000_006);
        const AYAKA_CONSTELLATION: ItemId = ItemId(1102);
        const LISA_CONSTELLATION: ItemId = ItemId(1106);
        const STARGLITTER: ItemId = ItemId(221);

        fn line(item: ItemId, count: u32) -> ItemCount {
            ItemCount { item, count }
        }

        fn repeat(min: u32, max: u32, transfer_items: Vec<ItemCount>) -> AvatarCardRepeat {
            AvatarCardRepeat {
                repeat_count_min: min,
                repeat_count_max: max,
                transfer_items,
            }
        }

        /// The 3.4 shape: 1, then 2 to 6 for the constellation item, 7 for starglitter.
        fn row(avatar_id: AvatarId, constellation: ItemId, glitter: u32) -> AvatarCardChangeRow {
            let below_six = vec![line(constellation, 1), line(STARGLITTER, glitter)];
            let maxed = vec![line(STARGLITTER, glitter * 5 / 2)];

            AvatarCardChangeRow {
                avatar_id,
                repeat_transfer_list: vec![
                    repeat(1, 1, below_six.clone()),
                    repeat(2, 6, below_six),
                    repeat(7, 7, maxed),
                ],
            }
        }

        /// `OTHER_AVATAR` of `quality`, Ayaka five-star and Lisa four-star, each its own item.
        fn pack(quality: QualityType, rows: Vec<AvatarCardChangeRow>) -> ResourcePack {
            let avatars = [
                (OTHER_AVATAR, quality, CONSTELLATION),
                (AYAKA, QualityType::Orange, AYAKA_CONSTELLATION),
                (LISA, QualityType::Purple, LISA_CONSTELLATION),
            ];
            let depot = |id: AvatarId| SkillDepotId(id.0 % 1000);
            let avatar_rows = avatars.map(|(id, quality_type, _)| AvatarRow {
                id,
                quality_type,
                skill_depot_id: depot(id),
                ..Default::default()
            });

            let depots = avatars.map(|(id, _, _)| AvatarSkillDepotRow {
                id: depot(id),
                talents: vec![id.0 % 1000],
                ..Default::default()
            });

            let talents = avatars.map(|(id, _, item)| AvatarTalentRow {
                talent_id: id.0 % 1000,
                main_cost_item_id: item,
                main_cost_item_count: 1,
                ..Default::default()
            });

            let rare_growth = ConstValueRow {
                name: "CONST_VALUE_RARE_GROWTH_PARAM".to_owned(),
                value: ["5", "225", "104300", "7016", "6"]
                    .map(str::to_owned)
                    .to_vec(),
            };

            let mut pack = ResourcePack::for_tests("7.2.0");
            pack.set_avatar(AvatarTables {
                avatars: Table::from_rows("avatars", avatar_rows.into()).unwrap(),
                skill_depots: Table::from_rows("depots", depots.into()).unwrap(),
                talents: Table::from_rows("talents", talents.into()).unwrap(),
                card_changes: Table::from_rows("card changes", rows).unwrap(),
                ..Default::default()
            });
            pack.set_item(ItemTables {
                const_values: ConstValues::from_rows("consts", vec![rare_growth]).unwrap(),
                ..Default::default()
            });

            pack
        }

        #[test]
        fn a_row_gives_its_items_for_the_repeat_this_copy_makes() {
            let row = row(OTHER_AVATAR, CONSTELLATION, 10);
            let pack = pack(QualityType::Orange, vec![row]);

            let below_six = [line(CONSTELLATION, 1), line(STARGLITTER, 10)];
            assert_eq!(duplicate_items(&pack, OTHER_AVATAR, 0), below_six);
            assert_eq!(duplicate_items(&pack, OTHER_AVATAR, 5), below_six);
        }

        #[test]
        fn a_five_star_at_six_gets_the_stella_fortuna_before_its_row_s_starglitter() {
            let row = row(OTHER_AVATAR, CONSTELLATION, 10);
            let pack = pack(QualityType::Orange, vec![row]);

            let maxed = [line(STELLA, 1), line(STARGLITTER, 25)];
            assert_eq!(duplicate_items(&pack, OTHER_AVATAR, 6), maxed);
            assert_eq!(duplicate_items(&pack, OTHER_AVATAR, 30), maxed);
        }

        #[test]
        fn a_four_star_at_six_gets_only_its_row_s_starglitter() {
            let row = row(OTHER_AVATAR, CONSTELLATION, 2);
            let pack = pack(QualityType::Purple, vec![row]);

            assert_eq!(
                duplicate_items(&pack, OTHER_AVATAR, 6),
                [line(STARGLITTER, 5)]
            );
        }

        #[test]
        fn an_avatar_without_a_row_takes_its_rarity_s_lowest_row_with_its_own_item() {
            let rows = vec![
                row(AYAKA, AYAKA_CONSTELLATION, 10),
                row(LISA, LISA_CONSTELLATION, 2),
            ];
            let five_star = pack(QualityType::OrangeSp, rows.clone());
            let four_star = pack(QualityType::Purple, rows);

            let five = [line(CONSTELLATION, 1), line(STARGLITTER, 10)];
            assert_eq!(duplicate_items(&five_star, OTHER_AVATAR, 2), five);
            let four = [line(CONSTELLATION, 1), line(STARGLITTER, 2)];
            assert_eq!(duplicate_items(&four_star, OTHER_AVATAR, 2), four);
            let maxed = [line(STELLA, 1), line(STARGLITTER, 25)];
            assert_eq!(duplicate_items(&five_star, OTHER_AVATAR, 6), maxed);
        }

        #[test]
        fn an_avatar_with_no_row_of_its_rarity_keeps_the_7_2_rule() {
            let pack = pack(QualityType::Orange, vec![row(LISA, LISA_CONSTELLATION, 2)]);

            assert_eq!(
                duplicate_items(&pack, OTHER_AVATAR, 2),
                [line(CONSTELLATION, 1)]
            );
            assert_eq!(duplicate_items(&pack, OTHER_AVATAR, 6), [line(STELLA, 1)]);
        }
    }

    #[test]
    fn constellation_item_is_the_first_talent_cost_item() {
        let harness = Harness::spawned();
        let data = harness.world.resource::<GameData>().0.clone();
        assert_eq!(
            constellation_item(data.avatar(), OTHER_AVATAR),
            Some(CONSTELLATION)
        );
        assert_eq!(constellation_item(data.avatar(), AETHER), None);
    }
}
