use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    Retcode, SetIsAutoUnlockSpecificEquipReq, SetIsAutoUnlockSpecificEquipRsp,
};
use open_shen_resources::WeaponRow;
use open_shen_types::{FightProp, Guid, ItemId, PointId};
use tracing::warn;

use super::notify::queue_change;
use super::pay::owned_equipment;
use super::relic;
use super::relic::guarantee::{self, MainPropGuarantees};
use super::weapon::tps::{self, TpsWeapon};
use crate::basic::guid::next_guid;
use crate::basic::props::{PlayerProp, prop, set_prop_and_notify};

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Weapon {
    pub item_id: ItemId,
    pub level: u32,
    pub exp: u32,
    pub promote_level: u32,
    /// 0 to 4, shown as rank 1 to 5.
    pub refinement: u32,
}

/// The statues that enhanced the Exaiphanes Blade. Absent on every other weapon.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct EnhancedAt(pub Vec<PointId>);

impl EnhancedAt {
    pub(super) fn ids(&self) -> Vec<u32> {
        self.0.iter().map(|point| point.0).collect()
    }
}

#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct Reliquary {
    pub item_id: ItemId,
    /// Starts at 1, shown as +0.
    pub level: u32,
    pub exp: u32,
    pub main_prop: u32,
    /// Affix ids, where a sub stat levelled up repeats its group.
    pub append_props: Vec<u32>,
}

/// The sub stats picked when the artifact was defined. Absent on every other artifact.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct ChosenProps(pub Vec<FightProp>);

/// Reshaped sub stats waiting for the player to keep them or the old ones.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct PendingReshape {
    pub append_props: Vec<u32>,
    pub chosen: Vec<FightProp>,
}

/// Gear of a trial avatar, `ChildOf` it: outside the bag and its checks, never saved.
#[derive(Component, Clone, Copy, Debug)]
pub struct TrialEquip;

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EquipLock {
    #[default]
    Unlocked,
    Locked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EquipInit {
    Weapon {
        level: u32,
        promote_level: u32,
        refinement: u32,
    },
    /// Main and sub stats rolled from the row's depots.
    Reliquary { level: u32 },
}

impl EquipInit {
    /// For a weapon.
    pub const NEW_WEAPON: Self = Self::Weapon { level: 1, promote_level: 0, refinement: 0 };

    /// On first create.
    pub const NEW_RELIQUARY: Self = Self::Reliquary { level: 1 };

    /// Level and promote level.
    ///
    /// An artifact has no promote level, so 0.
    pub const fn levels(self) -> (u32, u32) {
        match self {
            Self::Weapon { level, promote_level, .. } => (level, promote_level),
            Self::Reliquary { level } => (level, 0),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ItemError {
    #[error("item {0} has no weapon or artifact row")]
    Unknown(ItemId),
    #[error("artifact {0} cannot roll its stats from the pack's weights")]
    Unrollable(ItemId),
    #[error("no guid left")]
    NoGuid,
    #[error(transparent)]
    Id(#[from] IdError),
}

// Initial lock states a new equip is created with.
const LOCKED_AT_CREATE: u32 = 1;
const LOCKED_UNLESS_AUTO_UNLOCK: u32 = 2;

pub(super) fn spawn_equipment(
    world: &mut World,
    player: Entity,
    item_id: ItemId,
    init: EquipInit,
) -> Result<Entity, ItemError> {
    match init {
        EquipInit::Weapon { level, promote_level, refinement } => {
            let weapon = Weapon { item_id, level, exp: 0, promote_level, refinement };
            spawn_weapon(world, player, weapon)
        }
        EquipInit::Reliquary { level } => spawn_reliquary(world, player, item_id, level),
    }
}

fn spawn_weapon(world: &mut World, player: Entity, weapon: Weapon) -> Result<Entity, ItemError> {
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .weapon()
        .weapons
        .get(weapon.item_id)
        .ok_or(ItemError::Unknown(weapon.item_id))?;
    let guid = next_guid(world, player).ok_or(ItemError::NoGuid)?;
    let entity = spawn_object(world, player, guid)?;
    let locked = match row.initial_lock_state {
        LOCKED_AT_CREATE => true,
        LOCKED_UNLESS_AUTO_UNLOCK => {
            prop(world, player, PlayerProp::IsAutoUnlockSpecificEquip) == 0
        }
        _ => false,
    };

    let lock = if locked {
        EquipLock::Locked
    } else {
        EquipLock::Unlocked
    };

    world
        .entity_mut(entity)
        .insert((weapon, lock, summary(row, &weapon)));

    Ok(entity)
}

/// Rolled before the guid is taken, so a failed roll spawns nothing.
///
/// 7.2 rows have no lock state.
fn spawn_reliquary(
    world: &mut World,
    player: Entity,
    item_id: ItemId,
    level: u32,
) -> Result<Entity, ItemError> {
    let data = world.resource::<GameData>().0.clone();
    let row = data
        .item()
        .reliquaries
        .get(item_id)
        .ok_or(ItemError::Unknown(item_id))?;
    let mut guarantees = world
        .get::<MainPropGuarantees>(player)
        .cloned()
        .unwrap_or_default();
    let mut rng = world.resource_mut::<WorldRng>();
    let mut below = |bound| rng.below(bound);
    let (main_prop, append_props) = relic::roll_new(&data, row, &mut guarantees, &mut below)
        .ok_or(ItemError::Unrollable(item_id))?;
    let relic = Reliquary { item_id, level, exp: 0, main_prop, append_props };
    let entity = place_reliquary(world, player, relic)?;
    if guarantee::guarantee_depot(data.item(), row).is_some() {
        world.entity_mut(player).insert(guarantees);
    }

    Ok(entity)
}

/// Puts an artifact whose stats are already picked in the bag, locked if lock assistance says so.
pub(super) fn place_reliquary(
    world: &mut World,
    player: Entity,
    relic: Reliquary,
) -> Result<Entity, ItemError> {
    let guid = next_guid(world, player).ok_or(ItemError::NoGuid)?;
    let entity = spawn_object(world, player, guid)?;
    let summary = relic_summary(&relic);
    let lock = relic::lock::lock_at_create(world, player, &relic);
    world.entity_mut(entity).insert((relic, lock, summary));

    Ok(entity)
}

pub(super) fn chosen_props(world: &World, relic: Entity) -> Vec<FightProp> {
    world
        .get::<ChosenProps>(relic)
        .map(|chosen| chosen.0.clone())
        .unwrap_or_default()
}

/// Gear the trial avatar `avatar` wears.
///
/// An id the pack lacks spawns nothing.
pub(crate) fn spawn_trial_equip(
    world: &mut World,
    player: Entity,
    avatar: Entity,
    gear: TrialGear,
) -> Result<Entity, ItemError> {
    let data = world.resource::<GameData>().0.clone();
    let summary = match &gear {
        TrialGear::Weapon(weapon) => {
            let row = data
                .weapon()
                .weapons
                .get(weapon.item_id)
                .ok_or(ItemError::Unknown(weapon.item_id))?;
            summary(row, weapon)
        }
        TrialGear::Reliquary(relic) => {
            if !data.item().reliquaries.contains(relic.item_id) {
                return Err(ItemError::Unknown(relic.item_id));
            }
            relic_summary(relic)
        }
    };

    let guid = next_guid(world, player).ok_or(ItemError::NoGuid)?;
    let entity = spawn_object(world, player, guid)?;
    let mut spawned = world.entity_mut(entity);
    spawned.insert((ChildOf(avatar), TrialEquip, EquippedBy(avatar), summary));
    match gear {
        TrialGear::Weapon(weapon) => spawned.insert(weapon),
        TrialGear::Reliquary(relic) => spawned.insert(relic),
    };

    Ok(entity)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TrialGear {
    Weapon(Weapon),
    Reliquary(Reliquary),
}

/// `affixes` maps each non-zero `skillAffix` to the refinement.
pub(super) fn summary(row: &WeaponRow, weapon: &Weapon) -> EquipSummary {
    EquipSummary {
        item_id: weapon.item_id,
        level: weapon.level,
        promote_level: weapon.promote_level,
        refinement: weapon.refinement,
        affixes: row
            .skill_affix
            .iter()
            .filter(|affix| **affix != 0)
            .map(|affix| (*affix, weapon.refinement))
            .collect(),
    }
}

/// Artifacts have no promote level or affixes.
pub(crate) fn relic_summary(relic: &Reliquary) -> EquipSummary {
    EquipSummary {
        item_id: relic.item_id,
        level: relic.level,
        promote_level: 0,
        refinement: 0,
        affixes: Vec::new(),
    }
}

/// Called by the avatars' `Spawned` hook, which reads it. Ids the pack lacks get no summary.
pub(crate) fn write_summaries(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let Some(children) = world.get::<Children>(player) else {
        return;
    };

    let children: Vec<Entity> = children.iter().copied().collect();
    let mut missing = BTreeSet::new();
    for child in children {
        let summary = if let Some(weapon) = world.get::<Weapon>(child) {
            match data.weapon().weapons.get(weapon.item_id) {
                Some(row) => summary(row, weapon),
                None => {
                    missing.insert(weapon.item_id);
                    continue;
                }
            }
        } else if let Some(relic) = world.get::<Reliquary>(child) {
            if !data.item().reliquaries.contains(relic.item_id) {
                missing.insert(relic.item_id);
                continue;
            }
            relic_summary(relic)
        } else if let Some(gun) = world.get::<TpsWeapon>(child) {
            let Some(summary) = tps::summary(&data, gun) else {
                missing.insert(gun.item_id);
                continue;
            };
            summary
        } else {
            continue;
        };

        world.entity_mut(child).insert(summary);
    }

    for item_id in missing {
        warn!("equipment id {item_id} is not in the pack; kept and not shown");
    }
}

/// Locking a locked one again changes and sends nothing.
pub fn set_lock(
    world: &mut World,
    player: Entity,
    guid: Guid,
    lock: EquipLock,
) -> Result<(), Retcode> {
    let entity = owned_equipment(world, player, guid).ok_or(Retcode::ITEM_NOT_EXIST)?;
    if world.get::<EquipLock>(entity) == Some(&lock) {
        return Ok(());
    }

    world.entity_mut(entity).insert(lock);
    queue_change(world, player, entity);

    Ok(())
}

/// The 7.2 batch lock.
///
/// No 3.4 counterpart, so a missing guid changes none of them.
pub fn set_locks(
    world: &mut World,
    player: Entity,
    guids: &[Guid],
    lock: EquipLock,
) -> Result<(), Retcode> {
    if guids
        .iter()
        .any(|guid| owned_equipment(world, player, *guid).is_none())
    {
        return Err(Retcode::ITEM_NOT_EXIST);
    }

    for guid in guids {
        set_lock(world, player, *guid, lock)?;
    }

    Ok(())
}

/// Prop 10044 goes out even unchanged, then `SUCC`.
pub fn on_set_is_auto_unlock_specific_equip(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SetIsAutoUnlockSpecificEquipReq,
) -> SetIsAutoUnlockSpecificEquipRsp {
    let value = i64::from(req.is_auto_unlock_specific_equip);
    set_prop_and_notify(
        world,
        ctx.player,
        PlayerProp::IsAutoUnlockSpecificEquip,
        value,
    );

    SetIsAutoUnlockSpecificEquipRsp::default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::props::set_prop;
    use crate::basic::testing::{
        AQUILA_FAVONIA, DULL_BLADE, FAVONIUS_SWORD, Harness, RELIC, UID, UNWEIGHTED_RELIC,
    };
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::{PlayerPropNotify, StoreItemChangeNotify};
    use open_shen_types::FightProp;

    use crate::item::grant_equipment;

    #[test]
    fn a_new_weapon_has_level_one_and_the_next_guid() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let entity = spawn_equipment(
            &mut harness.world,
            player,
            DULL_BLADE,
            EquipInit::NEW_WEAPON,
        )
        .unwrap();
        let world = &harness.world;
        let weapon = Weapon {
            item_id: DULL_BLADE,
            level: 1,
            exp: 0,
            promote_level: 0,
            refinement: 0,
        };

        assert_eq!(world.get::<Weapon>(entity), Some(&weapon));
        assert_eq!(world.get::<EquipLock>(entity), Some(&EquipLock::Unlocked));
        let guid = world.get::<ObjectGuid>(entity).unwrap().0;
        assert_eq!(guid, Guid::new(UID, 1));
        assert_eq!(world.get::<ChildOf>(entity).unwrap().parent(), player);
        let summary = world.get::<EquipSummary>(entity).unwrap();
        assert_eq!((summary.item_id, summary.level), (DULL_BLADE, 1));
        assert!(summary.affixes.is_empty());
    }

    #[test]
    fn a_weapon_whose_row_says_so_starts_locked() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let init = EquipInit::NEW_WEAPON;
        let entity = spawn_equipment(&mut harness.world, player, AQUILA_FAVONIA, init).unwrap();
        let lock = harness.world.get::<EquipLock>(entity);
        assert_eq!(lock, Some(&EquipLock::Locked));
    }

    #[test]
    fn a_lock_state_two_weapon_starts_locked_unless_the_player_auto_unlocks() {
        for (auto_unlock, lock) in [(0, EquipLock::Locked), (1, EquipLock::Unlocked)] {
            let mut harness = Harness::spawned();
            let player = harness.player;
            let prop = PlayerProp::IsAutoUnlockSpecificEquip;
            set_prop(&mut harness.world, player, prop, auto_unlock);
            let init = EquipInit::NEW_WEAPON;
            let entity = spawn_equipment(&mut harness.world, player, FAVONIUS_SWORD, init).unwrap();
            assert_eq!(harness.world.get::<EquipLock>(entity), Some(&lock));
        }
    }

    #[test]
    fn summary_maps_each_skill_affix_to_the_refinement() {
        let row = WeaponRow {
            id: AQUILA_FAVONIA,
            skill_affix: vec![111_501, 0],
            ..WeaponRow::default()
        };

        let weapon = Weapon {
            item_id: AQUILA_FAVONIA,
            level: 20,
            exp: 5,
            promote_level: 1,
            refinement: 2,
        };

        let summary = summary(&row, &weapon);
        assert_eq!(summary.affixes, [(111_501, 2)]);
        assert_eq!(
            (summary.level, summary.promote_level, summary.refinement),
            (20, 1, 2)
        );
    }

    #[test]
    fn a_new_artifact_has_level_one_a_rolled_main_prop_and_its_sub_stat_count() {
        for seed in 0..16 {
            let mut harness = Harness::spawned();
            harness.world.insert_resource(WorldRng::from_seed(seed));
            let player = harness.player;
            let init = EquipInit::NEW_RELIQUARY;
            let entity = spawn_equipment(&mut harness.world, player, RELIC, init).unwrap();
            let world = &harness.world;
            let relic = world.get::<Reliquary>(entity).unwrap();
            assert_eq!((relic.item_id, relic.level, relic.exp), (RELIC, 1, 0));
            let main_prop = match relic.main_prop {
                90001 => FightProp::HpPercent,
                90002 => FightProp::AttackPercent,
                other => panic!("main prop {other} is not in the depot"),
            };

            let data = world.resource::<GameData>().0.clone();
            let affix = |id| data.item().reliquary_affixes.get(id).unwrap();
            let appends: Vec<_> = relic.append_props.iter().map(|id| affix(*id)).collect();
            assert_eq!(appends.len(), 2, "seed {seed}");
            assert_ne!(appends[0].group_id, appends[1].group_id, "seed {seed}");
            assert!(appends.iter().all(|row| row.prop_type != main_prop));
            assert_eq!(world.get::<EquipLock>(entity), Some(&EquipLock::Unlocked));
            assert_eq!(
                world.get::<ObjectGuid>(entity).unwrap().0,
                Guid::new(UID, 1)
            );
            assert_eq!(world.get::<ChildOf>(entity).unwrap().parent(), player);
            let summary = world.get::<EquipSummary>(entity).unwrap();
            assert_eq!((summary.item_id, summary.level), (RELIC, 1));
        }
    }

    #[test]
    fn a_loaded_artifact_gets_its_summary_and_one_the_pack_lacks_none() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let init = EquipInit::NEW_RELIQUARY;
        let kept = spawn_equipment(&mut harness.world, player, RELIC, init).unwrap();
        let lost = spawn_equipment(&mut harness.world, player, RELIC, init).unwrap();
        let mut unknown = harness.world.get::<Reliquary>(lost).unwrap().clone();
        unknown.item_id = ItemId(42);
        harness.world.entity_mut(lost).insert(unknown);
        harness.world.entity_mut(kept).remove::<EquipSummary>();
        harness.world.entity_mut(lost).remove::<EquipSummary>();

        write_summaries(&mut harness.world, player);
        let summary = harness.world.get::<EquipSummary>(kept).unwrap();
        assert_eq!((summary.item_id, summary.level), (RELIC, 1));
        assert_eq!(harness.world.get::<EquipSummary>(lost), None);
    }

    #[test]
    fn trial_gear_hangs_off_its_avatar_outside_the_bag() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let holder = spawn_object(&mut harness.world, player, Guid::new(UID, 7)).unwrap();
        let weapon = Weapon {
            item_id: DULL_BLADE,
            level: 20,
            exp: 0,
            promote_level: 1,
            refinement: 0,
        };

        let relic = Reliquary {
            item_id: RELIC,
            level: 5,
            exp: 0,
            main_prop: 90001,
            append_props: vec![901021],
        };

        let worn = spawn_trial_equip(
            &mut harness.world,
            player,
            holder,
            TrialGear::Weapon(weapon),
        );
        let worn = worn.unwrap();
        let relic = TrialGear::Reliquary(relic);
        let relic = spawn_trial_equip(&mut harness.world, player, holder, relic).unwrap();
        let unknown = Weapon { item_id: ItemId(42), ..weapon };
        let unknown = spawn_trial_equip(
            &mut harness.world,
            player,
            holder,
            TrialGear::Weapon(unknown),
        );

        let world = &harness.world;
        assert!(matches!(unknown, Err(ItemError::Unknown(ItemId(42)))));
        for gear in [worn, relic] {
            assert_eq!(
                world.get::<ChildOf>(gear).map(ChildOf::parent),
                Some(holder)
            );
            assert_eq!(world.get::<EquippedBy>(gear), Some(&EquippedBy(holder)));
            assert!(world.get::<TrialEquip>(gear).is_some());
            let guid = world.get::<ObjectGuid>(gear).unwrap().0;
            assert!(owned_equipment(world, player, guid).is_none());
        }

        let summary = world.get::<EquipSummary>(worn).unwrap();
        assert_eq!(
            (summary.item_id, summary.level, summary.promote_level),
            (DULL_BLADE, 20, 1)
        );
        assert_eq!(world.get::<EquipSummary>(relic).unwrap().level, 5);
        assert_eq!(super::super::limits::weapon_count(world, player), 0);
        assert_eq!(super::super::limits::relic_count(world, player), 0);
    }

    #[test]
    fn an_artifact_of_a_set_without_a_guarantee_depot_saves_no_guarantee_counts() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let init = EquipInit::NEW_RELIQUARY;

        spawn_equipment(&mut harness.world, player, RELIC, init).unwrap();

        assert!(harness.world.get::<MainPropGuarantees>(player).is_none());
    }

    #[test]
    fn an_artifact_with_no_main_prop_weight_spawns_nothing_and_takes_no_guid() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let init = EquipInit::NEW_RELIQUARY;
        let error = spawn_equipment(&mut harness.world, player, UNWEIGHTED_RELIC, init);
        assert!(matches!(
            error,
            Err(ItemError::Unrollable(UNWEIGHTED_RELIC))
        ));
        let weapon = EquipInit::NEW_WEAPON;
        let entity = spawn_equipment(&mut harness.world, player, DULL_BLADE, weapon).unwrap();
        let guid = harness.world.get::<ObjectGuid>(entity).unwrap().0;
        assert_eq!(guid, Guid::new(UID, 1));
    }

    #[test]
    fn an_id_with_no_weapon_row_spawns_nothing() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let init = EquipInit::NEW_WEAPON;
        let error = spawn_equipment(&mut harness.world, player, ItemId(42), init).unwrap_err();
        assert!(matches!(error, ItemError::Unknown(ItemId(42))));
        let weapons = harness
            .world
            .query::<&Weapon>()
            .iter(&harness.world)
            .count();
        assert_eq!(weapons, 0);
    }

    fn store_changes(harness: &mut Harness) -> Vec<StoreItemChangeNotify> {
        harness
            .sent()
            .into_iter()
            .filter(|packet| packet.kind() == MessageKind::StoreItemChangeNotify)
            .map(|packet| StoreItemChangeNotify::try_from(packet).unwrap())
            .collect()
    }

    #[test]
    fn locking_a_weapon_sends_it_locked_and_locking_it_again_sends_nothing() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let report = grant_equipment(
            &mut harness.world,
            player,
            DULL_BLADE,
            EquipInit::NEW_WEAPON,
        );
        let guid = report.obtained[0].guid.unwrap();
        let entity = harness.world.resource::<GuidIndex>().get(guid).unwrap();
        harness.settle();
        harness.sent();

        set_lock(&mut harness.world, player, guid, EquipLock::Locked).unwrap();
        harness.settle();
        assert_eq!(
            harness.world.get::<EquipLock>(entity),
            Some(&EquipLock::Locked)
        );
        let changes = store_changes(&mut harness);
        let locked: Vec<_> = changes
            .iter()
            .flat_map(|change| &change.item_list)
            .filter(|item| item.guid == guid.0)
            .collect();
        assert_eq!(locked.len(), 1);

        set_lock(&mut harness.world, player, guid, EquipLock::Locked).unwrap();
        harness.settle();
        assert!(store_changes(&mut harness).is_empty());

        let nobody = Guid(guid.0 + 1000);
        let missing = set_lock(&mut harness.world, player, nobody, EquipLock::Locked);
        assert_eq!(missing.unwrap_err(), Retcode::ITEM_NOT_EXIST);
    }

    #[test]
    fn a_batch_unlock_unlocks_every_weapon_and_a_missing_one_unlocks_none() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let mut guids = Vec::new();
        for _ in 0..2 {
            let report = grant_equipment(
                &mut harness.world,
                player,
                DULL_BLADE,
                EquipInit::NEW_WEAPON,
            );
            let guid = report.obtained[0].guid.unwrap();
            set_lock(&mut harness.world, player, guid, EquipLock::Locked).unwrap();
            guids.push(guid);
        }

        let lock_of = |harness: &Harness, guid| {
            let entity = harness.world.resource::<GuidIndex>().get(guid).unwrap();
            harness.world.get::<EquipLock>(entity).copied()
        };

        let with_missing = [guids[0], Guid(guids[1].0 + 1000)];
        let missing = set_locks(
            &mut harness.world,
            player,
            &with_missing,
            EquipLock::Unlocked,
        );
        assert_eq!(missing.unwrap_err(), Retcode::ITEM_NOT_EXIST);
        assert_eq!(lock_of(&harness, guids[0]), Some(EquipLock::Locked));

        set_locks(&mut harness.world, player, &guids, EquipLock::Unlocked).unwrap();
        assert_eq!(lock_of(&harness, guids[0]), Some(EquipLock::Unlocked));
        assert_eq!(lock_of(&harness, guids[1]), Some(EquipLock::Unlocked));
    }

    fn set_auto_unlock(harness: &mut Harness, on: bool) -> SetIsAutoUnlockSpecificEquipRsp {
        let req = SetIsAutoUnlockSpecificEquipReq {
            is_auto_unlock_specific_equip: on,
            ..SetIsAutoUnlockSpecificEquipReq::default()
        };
        let ctx = harness.ctx();

        on_set_is_auto_unlock_specific_equip(&mut harness.world, &ctx, req)
    }

    fn sent_auto_unlock_values(harness: &mut Harness) -> Vec<i64> {
        let prop_id = PlayerProp::IsAutoUnlockSpecificEquip.id();
        harness
            .sent()
            .into_iter()
            .filter(|packet| packet.kind() == MessageKind::PlayerPropNotify)
            .map(|packet| PlayerPropNotify::try_from(packet).unwrap().prop_map)
            .filter_map(|props| props.get(&prop_id).map(|value| value.val))
            .collect()
    }

    #[test]
    fn the_auto_unlock_toggle_saves_the_flag_and_sends_it_even_unchanged() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        harness.sent();

        for (on, value) in [(true, 1), (true, 1), (false, 0), (false, 0)] {
            let rsp = set_auto_unlock(&mut harness, on);

            assert_eq!(rsp, SetIsAutoUnlockSpecificEquipRsp::default());
            let saved = prop(
                &harness.world,
                player,
                PlayerProp::IsAutoUnlockSpecificEquip,
            );
            assert_eq!(saved, value);
            assert_eq!(sent_auto_unlock_values(&mut harness), [value]);
        }
    }

    #[test]
    fn a_lock_state_two_weapon_obtained_after_the_toggle_arrives_unlocked() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        set_auto_unlock(&mut harness, true);

        let init = EquipInit::NEW_WEAPON;
        let entity = spawn_equipment(&mut harness.world, player, FAVONIUS_SWORD, init).unwrap();

        let lock = harness.world.get::<EquipLock>(entity);
        assert_eq!(lock, Some(&EquipLock::Unlocked));
    }
}
