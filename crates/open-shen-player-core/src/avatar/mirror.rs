//! Mirror avatars: frozen copies of a formal avatar that an activity lends to a team.

use std::collections::BTreeMap;

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_proto::game::{AvatarAddNotify, AvatarDelNotify, Retcode, TrialAvatarInfo};
use open_shen_types::{Guid, Uid};
use tracing::warn;

use super::{
    AvatarCore, AvatarDepots, AvatarExtraProps, AvatarFashion, AvatarFetter, avatar_info,
    extra_prop, info, is_formal, props,
};
use crate::basic::guid::next_guid;
use crate::equip::EquipSlot;
use crate::item::{Reliquary, TrialGear, Weapon, item_proto, spawn_trial_equip};
use crate::team;

/// The snapshot kinds: 3.4 names three, 7.2 ones are recovered as their users are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SnapshotKind(pub u32);

impl SnapshotKind {
    /// Shared with the instable spray's copies.
    pub const CRYSTAL_LINK: Self = Self(0);
    /// Same value as `CRYSTAL_LINK`: removing either kind removes both kinds' copies.
    pub const INSTABLE_SPRAY: Self = Self(0);
    pub const ROGUE_ACTIVITY: Self = Self(1);
    pub const MIST_TRIAL_ACTIVITY: Self = Self(2);
    pub const TEAM_CHAIN_ACTIVITY: Self = Self(3);
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct MirrorAvatar {
    pub kind: SnapshotKind,
    pub source: Guid,
}

/// Loaded gear that `Spawned` dresses the mirror in under fresh guids.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct PendingGear(pub(super) Vec<TrialGear>);

/// Off the team at once and despawned in `Phase::Player`, after the scene has let it go.
#[derive(Component, Clone, Copy, Debug)]
pub(super) struct Removing;

/// This player's mirrors in guid order, those being removed left out.
pub fn mirrors(world: &World, player: Entity) -> Vec<(Guid, Entity)> {
    let Some(children) = world.get::<Children>(player) else {
        return Vec::new();
    };

    let mut found: Vec<(Guid, Entity)> = children
        .iter()
        .copied()
        .filter(|child| world.get::<MirrorAvatar>(*child).is_some())
        .filter(|child| world.get::<Removing>(*child).is_none())
        .filter_map(|child| Some((world.get::<ObjectGuid>(child)?.0, child)))
        .collect();
    found.sort_unstable_by_key(|(guid, _)| *guid);

    found
}

fn of_kind(
    world: &World,
    player: Entity,
    wanted: impl Fn(&MirrorAvatar) -> bool,
) -> Vec<(Guid, Entity)> {
    mirrors(world, player)
        .into_iter()
        .filter(|(_, avatar)| world.get::<MirrorAvatar>(*avatar).is_some_and(&wanted))
        .collect()
}

pub fn by_guid(world: &World, player: Entity, guid: Guid) -> Option<Entity> {
    mirrors(world, player)
        .into_iter()
        .find(|(mirror, _)| *mirror == guid)
        .map(|(_, avatar)| avatar)
}

/// The snapshot of `source` for `kind`, if one was taken.
pub fn mirror_of(world: &World, player: Entity, source: Guid, kind: SnapshotKind) -> Option<Guid> {
    let wanted = MirrorAvatar { kind, source };
    of_kind(world, player, |mirror| *mirror == wanted)
        .first()
        .map(|(guid, _)| *guid)
}

/// Replaces an earlier snapshot of the same source and kind.
pub fn snapshot(
    world: &mut World,
    player: Entity,
    source: Guid,
    kind: SnapshotKind,
) -> Result<Guid, Retcode> {
    let from = super::by_guid(world, player, source)
        .filter(|avatar| is_formal(world, *avatar))
        .ok_or(Retcode::FAIL)?;
    let (Some(avatar), Some(core), Some(depots)) = (
        world.get::<Avatar>(from).copied(),
        world.get::<AvatarCore>(from).copied(),
        world.get::<AvatarDepots>(from),
    ) else {
        return Err(Retcode::FAIL);
    };

    let depots = current_depot_only(depots);
    let fashion = world.get::<AvatarFashion>(from).copied();
    let fetter = world.get::<AvatarFetter>(from).cloned();
    let extra = world.get::<AvatarExtraProps>(from).cloned();
    let gear = info::worn(world, from)
        .filter_map(|item| gear_of(world, item))
        .collect();

    let stale = of_kind(world, player, |mirror| {
        *mirror == MirrorAvatar { kind, source }
    });

    let guid = next_guid(world, player).ok_or(Retcode::FAIL)?;
    let copy = spawn_object(world, player, guid).map_err(|_| Retcode::FAIL)?;
    take_off(world, player, &stale);

    let mut entity = world.entity_mut(copy);
    entity.insert((avatar, core, depots, MirrorAvatar { kind, source }));
    if let Some(fashion) = fashion {
        entity.insert(fashion);
    }

    if let Some(fetter) = fetter {
        entity.insert(fetter);
    }

    if let Some(extra) = extra {
        entity.insert(extra);
    }

    dress(world, player, copy, gear);

    notify_added(world, player, copy);

    Ok(guid)
}

/// The depots cut down to the current one.
fn current_depot_only(depots: &AvatarDepots) -> AvatarDepots {
    AvatarDepots {
        current: depots.current,
        depots: depots
            .current_state()
            .map(|state| BTreeMap::from([(depots.current, state.clone())]))
            .unwrap_or_default(),
    }
}

/// Tells the online owner about the copy as a new avatar.
fn notify_added(world: &mut World, player: Entity, copy: Entity) {
    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        let add = AvatarAddNotify {
            avatar: avatar_info(world, copy),
            is_in_team: false,
            ..Default::default()
        };
        send(world, Recipient::Player(uid), add);
    }
}

fn gear_of(world: &World, item: Entity) -> Option<TrialGear> {
    if let Some(weapon) = world.get::<Weapon>(item) {
        return Some(TrialGear::Weapon(*weapon));
    }
    world
        .get::<Reliquary>(item)
        .map(|relic| TrialGear::Reliquary(relic.clone()))
}

/// Spawns the gear under fresh guids and rebuilds what the avatar is made of, sending nothing.
fn dress(world: &mut World, player: Entity, avatar: Entity, gear: Vec<TrialGear>) {
    let data = world.resource::<GameData>().0.clone();
    let mut equipment = Equipment::default();
    for piece in gear {
        let slot = match &piece {
            TrialGear::Weapon(_) => Some(EquipSlot::Weapon),
            TrialGear::Reliquary(relic) => data
                .item()
                .reliquaries
                .get(relic.item_id)
                .and_then(|row| EquipSlot::from_equip_type(row.equip_type)),
        };
        let spawned = spawn_trial_equip(world, player, avatar, piece);

        match (slot, spawned) {
            (Some(EquipSlot::Weapon), Ok(item)) => equipment.weapon = Some(item),
            (Some(slot), Ok(item)) => equipment.relics[slot.code() as usize - 1] = Some(item),
            (None, Ok(item)) => {
                warn!("mirror {avatar} drops gear with no slot");
                world.despawn(item);
            }
            (_, Err(error)) => warn!("mirror {avatar} drops gear: {error}"),
        }
    }

    world.entity_mut(avatar).insert(equipment);

    props::rebuild_base(world, avatar);
    props::rebuild_equip(world, avatar);
    props::rebuild_talent(world, avatar);
    props::rebuild_depot(world, avatar);
    extra_prop::rebuild_extra(world, avatar);
    info::write_scene_info(world, avatar);
}

/// Despawns every mirror of `kind` off the team with its gear, returning how many.
pub fn remove_kind(world: &mut World, player: Entity, kind: SnapshotKind) -> u32 {
    let found = of_kind(world, player, |mirror| mirror.kind == kind);
    take_off(world, player, &found);

    u32::try_from(found.len()).unwrap_or(u32::MAX)
}

fn take_off(world: &mut World, player: Entity, found: &[(Guid, Entity)]) {
    if found.is_empty() {
        return;
    }

    for (_, avatar) in found {
        world.entity_mut(*avatar).insert(Removing);
    }

    let gone: Vec<Guid> = found.iter().map(|(guid, _)| *guid).collect();
    team::write_active_without(world, player, &gone);
}

/// Lists its gear as a trial avatar's.
pub(super) fn gear_info(world: &World, avatar: Entity) -> Option<TrialAvatarInfo> {
    world.get::<MirrorAvatar>(avatar)?;
    Some(TrialAvatarInfo {
        trial_equip_list: info::worn(world, avatar)
            .filter_map(|gear| item_proto(world, gear))
            .collect(),
        ..Default::default()
    })
}

/// `Spawned`: each loaded mirror gets its gear back.
pub(super) fn rebuild_loaded(world: &mut World, player: Entity) {
    for (_, avatar) in mirrors(world, player) {
        let gear = world
            .entity_mut(avatar)
            .take::<PendingGear>()
            .unwrap_or_default();
        dress(world, player, avatar, gear.0);
    }
}

/// React schedule, `Phase::Player`: one `AvatarDelNotify` per player for every removed mirror.
pub(super) fn despawn_removed(
    world: &mut World,
    removing: &mut QueryState<(Entity, &ObjectGuid), With<Removing>>,
) {
    let removed: Vec<(Entity, Guid)> = removing
        .iter(world)
        .map(|(avatar, guid)| (avatar, guid.0))
        .collect();
    let mut by_owner: BTreeMap<Uid, Vec<u64>> = BTreeMap::new();
    for (avatar, guid) in removed {
        if let Some((_, uid)) = owner_of(world, avatar) {
            by_owner.entry(uid).or_default().push(guid.0);
        }
        world.despawn(avatar);
    }

    for (uid, mut avatar_guid_list) in by_owner {
        avatar_guid_list.sort_unstable();
        let notify = AvatarDelNotify { avatar_guid_list, ..Default::default() };
        send(world, Recipient::Player(uid), notify);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{ActionReasonType, AvatarType};
    use open_shen_types::{ElementType, FightProp};

    use super::*;
    use crate::avatar::expedition::check_start;
    use crate::avatar::extra_prop::add_extra_prop;
    use crate::avatar::{
        AddNotify, AvatarExtraProps, ObtainOutcome, add_exp, by_guid_with_trials, by_id,
        change_element, check_change_element_to, check_promote, check_upgrade, obtain,
    };
    use crate::basic::born::set_born_data;
    use crate::basic::guid::GuidSeq;
    use crate::basic::testing::{
        AETHER, AETHER_WIND_DEPOT, DULL_BLADE, EXTRA_PROP, HEROS_WIT, Harness, LUMINE,
        OTHER_AVATAR, RELIC_NECKLACE,
    };
    use crate::equip::{check_wear, wear};
    use crate::item::{EquipInit, TrialEquip, grant_equipment};
    use crate::team::specified::set_scene_team;

    fn obtained(harness: &mut Harness, avatar_id: open_shen_types::AvatarId) -> (Entity, Guid) {
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        let outcome = obtain(
            &mut harness.world,
            player,
            avatar_id,
            reason,
            AddNotify::Skip,
        );
        let ObtainOutcome::Created { guid } = outcome else {
            panic!("no avatar: {outcome:?}");
        };

        harness.sent();

        (by_id(&harness.world, player, avatar_id).unwrap(), guid)
    }

    fn dressed(harness: &mut Harness) -> (Entity, Guid) {
        let player = harness.player;
        let (avatar, guid) = obtained(harness, OTHER_AVATAR);
        let init = EquipInit::NEW_RELIQUARY;
        let report = grant_equipment(&mut harness.world, player, RELIC_NECKLACE, init);
        let necklace = report.obtained[0].guid.unwrap();
        let plan = check_wear(&harness.world, player, guid, necklace).unwrap();
        wear(&mut harness.world, plan);
        harness.settle();
        harness.sent();

        (avatar, guid)
    }

    fn mirror(harness: &Harness, guid: Guid) -> Entity {
        harness.world.resource::<GuidIndex>().get(guid).unwrap()
    }

    #[test]
    fn a_snapshot_keeps_the_source_stats_after_the_source_levels() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let (source, guid) = obtained(&mut harness, OTHER_AVATAR);
        let before = *harness.world.get::<AvatarCore>(source).unwrap();

        let kind = SnapshotKind::ROGUE_ACTIVITY;
        let copy = snapshot(&mut harness.world, player, guid, kind).unwrap();
        add_exp(&mut harness.world, source, 5000);

        let copied = mirror(&harness, copy);
        assert_ne!(copy, guid);
        assert_eq!(harness.world.get::<AvatarCore>(copied), Some(&before));
        assert!(harness.world.get::<AvatarCore>(source).unwrap().level > before.level);
        assert_eq!(mirror_of(&harness.world, player, guid, kind), Some(copy));
        let other_kind = SnapshotKind::MIST_TRIAL_ACTIVITY;
        assert_eq!(mirror_of(&harness.world, player, guid, other_kind), None);
        let info = avatar_info(&harness.world, copied).unwrap();
        assert_eq!(info.avatar_type, AvatarType::MIRROR.0 as u32);
        assert_eq!(info.guid, copy.0);
        let sent = harness.sent();
        let add = AvatarAddNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!(add.avatar.unwrap().guid, copy.0);
        assert!(!add.is_in_team);
    }

    #[test]
    fn a_snapshot_keeps_only_the_current_depot() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        set_born_data(&mut harness.world, player, AETHER, "Aether").unwrap();
        harness.settle();
        let aether = by_id(&harness.world, player, AETHER).unwrap();
        let guid = harness.world.get::<ObjectGuid>(aether).unwrap().0;
        let plan = check_change_element_to(&harness.world, player, ElementType::Wind).unwrap();
        change_element(&mut harness.world, plan);

        let kind = SnapshotKind::TEAM_CHAIN_ACTIVITY;
        let copy = snapshot(&mut harness.world, player, guid, kind).unwrap();

        let depots = harness
            .world
            .get::<AvatarDepots>(mirror(&harness, copy))
            .unwrap();
        assert_eq!(depots.current, AETHER_WIND_DEPOT);
        let kept: Vec<_> = depots.depots.keys().copied().collect();
        assert_eq!(kept, [AETHER_WIND_DEPOT]);
        let source = harness.world.get::<AvatarDepots>(aether).unwrap();
        assert_eq!(source.depots.len(), 2);
    }

    #[test]
    fn a_snapshot_carries_the_source_s_extra_props() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        set_born_data(&mut harness.world, player, AETHER, "Aether").unwrap();
        let aether = by_id(&harness.world, player, AETHER).unwrap();
        let guid = harness.world.get::<ObjectGuid>(aether).unwrap().0;
        add_extra_prop(&mut harness.world, aether, EXTRA_PROP, 1);

        let kind = SnapshotKind::ROGUE_ACTIVITY;
        let copy = snapshot(&mut harness.world, player, guid, kind).unwrap();

        let copied = mirror(&harness, copy);
        let extra = harness.world.get::<AvatarExtraProps>(copied).unwrap();
        assert_eq!(extra.0, [(EXTRA_PROP, 1)].into());
        let sources = harness.world.get::<PropSources>(copied).unwrap();
        let props = &sources.get(PropSource::Extra).unwrap().0;
        assert_eq!(props, &[(FightProp::BaseAttack, 3.0)]);
    }

    #[test]
    fn snapshot_gear_is_outside_the_bag() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let (source, guid) = dressed(&mut harness);
        let kind = SnapshotKind::ROGUE_ACTIVITY;

        let copy = snapshot(&mut harness.world, player, guid, kind).unwrap();

        let copied = mirror(&harness, copy);
        let world = &harness.world;
        let theirs = *world.get::<Equipment>(source).unwrap();
        let ours = *world.get::<Equipment>(copied).unwrap();
        let weapon = ours.weapon.unwrap();
        let necklace = ours.relics[1].unwrap();
        for (gear, original) in [(weapon, theirs.weapon), (necklace, theirs.relics[1])] {
            assert!(world.get::<TrialEquip>(gear).is_some());
            assert_eq!(
                world.get::<ChildOf>(gear).map(ChildOf::parent),
                Some(copied)
            );
            assert_eq!(world.get::<EquippedBy>(gear), Some(&EquippedBy(copied)));
            let original = world.get::<ObjectGuid>(original.unwrap()).unwrap().0;
            assert_ne!(world.get::<ObjectGuid>(gear).unwrap().0, original);
        }

        assert_eq!(world.get::<Weapon>(weapon).unwrap().item_id, DULL_BLADE);
        let relic = world.get::<Reliquary>(necklace).unwrap();
        let original = world.get::<Reliquary>(theirs.relics[1].unwrap()).unwrap();
        assert_eq!(relic, original);
        let info = avatar_info(world, copied).unwrap();
        let listed = info.trial_avatar_info.unwrap().trial_equip_list;
        assert_eq!(listed.len(), 2);
        assert_eq!(
            world.get::<EquippedBy>(theirs.weapon.unwrap()),
            Some(&EquippedBy(source))
        );
    }

    #[test]
    fn a_mirror_refuses_upgrades() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let (_, guid) = obtained(&mut harness, OTHER_AVATAR);
        let kind = SnapshotKind::ROGUE_ACTIVITY;
        let copy = snapshot(&mut harness.world, player, guid, kind).unwrap();
        let world = &harness.world;

        assert!(check_upgrade(world, player, copy, HEROS_WIT, 1).is_err());
        assert!(check_promote(world, player, copy).is_err());
        assert!(check_start(world, player, copy, 101, 4).is_err());
        assert!(!is_formal(world, mirror(&harness, copy)));
        assert_eq!(
            snapshot(&mut harness.world, player, copy, kind),
            Err(Retcode::FAIL)
        );
    }

    #[test]
    fn a_second_snapshot_of_a_source_and_kind_replaces_the_first() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let (_, guid) = obtained(&mut harness, OTHER_AVATAR);
        let kind = SnapshotKind::ROGUE_ACTIVITY;
        let first = snapshot(&mut harness.world, player, guid, kind).unwrap();

        let second = snapshot(&mut harness.world, player, guid, kind).unwrap();
        harness.settle();

        assert_eq!(mirror_of(&harness.world, player, guid, kind), Some(second));
        assert!(harness.world.resource::<GuidIndex>().get(first).is_none());
        assert_eq!(mirrors(&harness.world, player).len(), 1);
    }

    #[test]
    fn a_snapshot_that_fails_keeps_the_earlier_mirror() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let (_, guid) = obtained(&mut harness, OTHER_AVATAR);
        let kind = SnapshotKind::ROGUE_ACTIVITY;
        let first = snapshot(&mut harness.world, player, guid, kind).unwrap();
        harness.world.entity_mut(player).insert(GuidSeq(u32::MAX));

        let failed = snapshot(&mut harness.world, player, guid, kind);
        harness.settle();

        assert_eq!(failed, Err(Retcode::FAIL));
        assert_eq!(mirror_of(&harness.world, player, guid, kind), Some(first));
        assert!(harness.world.resource::<GuidIndex>().get(first).is_some());
    }

    #[test]
    fn remove_kind_despawns_mirrors_and_their_gear() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let (_, other) = dressed(&mut harness);
        let (_, lumine) = obtained(&mut harness, LUMINE);
        let rogue = SnapshotKind::ROGUE_ACTIVITY;
        let mist = SnapshotKind::MIST_TRIAL_ACTIVITY;
        let first = snapshot(&mut harness.world, player, other, rogue).unwrap();
        let second = snapshot(&mut harness.world, player, lumine, rogue).unwrap();
        let kept = snapshot(&mut harness.world, player, other, mist).unwrap();
        let gear = harness
            .world
            .get::<Equipment>(mirror(&harness, first))
            .unwrap()
            .weapon
            .unwrap();
        harness.sent();

        assert_eq!(remove_kind(&mut harness.world, player, rogue), 2);
        harness.settle();

        let index = harness.world.resource::<GuidIndex>();
        assert!(index.get(first).is_none() && index.get(second).is_none());
        assert!(harness.world.get_entity(gear).is_err());
        assert_eq!(mirror_of(&harness.world, player, other, mist), Some(kept));
        let dels: Vec<_> = harness
            .sent()
            .into_iter()
            .filter_map(|packet| AvatarDelNotify::try_from(packet).ok())
            .collect();
        assert_eq!(dels.len(), 1);
        assert_eq!(dels[0].avatar_guid_list, [first.0, second.0]);
        assert_eq!(remove_kind(&mut harness.world, player, rogue), 0);
    }

    #[test]
    fn a_mirror_on_the_scene_team_is_fielded() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let (_, other) = obtained(&mut harness, OTHER_AVATAR);
        let kind = SnapshotKind::MIST_TRIAL_ACTIVITY;
        let copy = snapshot(&mut harness.world, player, other, kind).unwrap();

        set_scene_team(&mut harness.world, player, &[copy]);

        let copied = mirror(&harness, copy);
        let team = harness.world.get::<ActiveTeam>(player).unwrap();
        assert_eq!((team.avatars.clone(), team.current), (vec![copied], copied));
        let found = by_guid_with_trials(&harness.world, player, copy);
        assert_eq!(found, Some(copied));
    }
}
