//! Trial avatars: lent by a quest or an activity, rebuilt from the rows on load, never in a preset.

use std::collections::BTreeMap;

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AvatarAddNotify, AvatarDelNotify, AvatarInfo, AvatarTeamUpdateNotify, Retcode,
    TrialAvatarGrantRecord, TrialAvatarInfo,
};
use open_shen_resources::{AvatarTables, ResourcePack, TrialAvatarRow, TrialAvatarTemplateRow};
use open_shen_types::{AvatarId, Guid, ItemId, MainQuestId, QuestId, SkillDepotId};
use tracing::{debug, warn};

use super::force::{FORCE_PARAM, ForceParams, weighted_force};
use super::skill::first_level;
use super::{
    AvatarCore, AvatarDepots, AvatarFashion, CostumeId, TalentId, avatar_info, info, props,
};
use crate::basic::guid::next_guid;
use crate::basic::props::{PlayerProp, prop};
use crate::equip::EquipSlot;
use crate::item::{ItemError, Reliquary, TrialGear, Weapon, item_proto, spawn_trial_equip};
use crate::team;

const WORLD_LEVEL_FORMULA: &str = "CONST_VALUE_WORLD_LEVEL_FORMULA";

/// A `TrialAvatarExcelConfigData` id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TrialId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrialGrant {
    /// `quest` is the granting sub quest, which the wire record leaves out.
    Quest { main: MainQuestId, quest: QuestId },
    /// The char amusement dungeon's lending, never saved because the dungeon keeps it.
    Activity,
    /// The mist trial dungeon's lending, never saved and recalled on leaving the dungeon.
    MistTrial,
    /// The trial avatar activity dungeon's lending, never saved and recalled on leaving it.
    TrialAvatarActivity,
    /// An element trial dungeon's lending, never saved and recalled on leaving it.
    ElementTrial,
    /// An Imaginarium Theater act's guest, never saved and recalled on leaving the act.
    RoleCombat,
    /// The crystal link dungeon's lending, never saved and recalled on leaving the dungeon.
    CrystalLink,
    /// A Vintage hunting gallery's traveller, never saved and recalled when the gallery stops.
    VintageHunting,
    /// An Irodori master gallery's traveller, never saved and recalled when the gallery stops.
    IrodoriMaster,
    /// The instable spray dungeon's lending, never saved and recalled on leaving the dungeon.
    InstableSpray,
    /// An Envisaged Echoes stage's companion, never saved and recalled on leaving the stage.
    CharMaster,
}

impl TrialGrant {
    const BY_QUEST: u32 = 1;
    /// The reason the char amusement multistage play writes.
    const BY_ACTIVITY: u32 = 13;
    const BY_MIST_TRIAL: u32 = 4;
    const BY_TRIAL_AVATAR_ACTIVITY: u32 = 2;
    const BY_ELEMENT_TRIAL: u32 = 3;
    /// Not recovered from the 7.2 client, so the Theater's guests claim no reason.
    const BY_ROLE_COMBAT: u32 = 0;
    /// The reason the crystal link activity writes.
    const BY_CRYSTAL_LINK: u32 = 7;
    /// The reason the vintage hunting gallery writes.
    const BY_VINTAGE_HUNTING: u32 = 12;
    /// The reason the irodori master gallery writes.
    const BY_IRODORI_MASTER: u32 = 8;
    /// The reason the instable spray activity writes.
    const BY_INSTABLE_SPRAY: u32 = 10;
    /// Not recovered from the 7.3 client, so its companions claim no reason.
    const BY_CHAR_MASTER: u32 = 0;

    /// `(grant_reason, from_parent_quest_id)`, as on the wire and in the save.
    pub const fn record(self) -> (u32, u32) {
        match self {
            Self::Quest { main, .. } => (Self::BY_QUEST, main.0),
            Self::Activity => (Self::BY_ACTIVITY, 0),
            Self::MistTrial => (Self::BY_MIST_TRIAL, 0),
            Self::TrialAvatarActivity => (Self::BY_TRIAL_AVATAR_ACTIVITY, 0),
            Self::ElementTrial => (Self::BY_ELEMENT_TRIAL, 0),
            Self::RoleCombat => (Self::BY_ROLE_COMBAT, 0),
            Self::CrystalLink => (Self::BY_CRYSTAL_LINK, 0),
            Self::VintageHunting => (Self::BY_VINTAGE_HUNTING, 0),
            Self::IrodoriMaster => (Self::BY_IRODORI_MASTER, 0),
            Self::InstableSpray => (Self::BY_INSTABLE_SPRAY, 0),
            Self::CharMaster => (Self::BY_CHAR_MASTER, 0),
        }
    }

    pub const fn from_record(reason: u32, id: u32, quest: QuestId) -> Option<Self> {
        match reason {
            Self::BY_QUEST => Some(Self::Quest { main: MainQuestId(id), quest }),
            _ => None,
        }
    }

    pub const fn quest(self) -> Option<QuestId> {
        match self {
            Self::Quest { quest, .. } => Some(quest),
            Self::Activity
            | Self::MistTrial
            | Self::TrialAvatarActivity
            | Self::ElementTrial
            | Self::RoleCombat
            | Self::CrystalLink
            | Self::VintageHunting
            | Self::IrodoriMaster
            | Self::InstableSpray
            | Self::CharMaster => None,
        }
    }
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrialAvatar {
    pub trial_id: TrialId,
    pub grant: TrialGrant,
}

/// `Force` skips the combat force comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrantMode {
    Compare,
    Force,
}

/// Whether the notify is sent: the login cleanup sends nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DelNotify {
    Send,
    Skip,
}

/// Off the team at once.
///
/// Despawned in `Phase::Player`, after the scene has taken it off the field.
#[derive(Component, Clone, Copy, Debug)]
pub(super) struct Removing(DelNotify);

/// Everything a trial avatar is built from, checked whole before a guid is taken.
#[derive(Debug)]
struct Loadout {
    avatar_id: AvatarId,
    level: u32,
    promote_level: u32,
    depots: AvatarDepots,
    weapon: Weapon,
    relics: Vec<(usize, Reliquary)>,
    costume: Option<CostumeId>,
}

/// This player's trial avatars in guid order, so in grant order, those being removed left out.
pub fn trial_avatars(world: &World, player: Entity) -> Vec<(Guid, Entity)> {
    if !holds_trial(world, player) {
        return Vec::new();
    }

    let Some(children) = world.get::<Children>(player) else {
        return Vec::new();
    };

    let mut found: Vec<(Guid, Entity)> = children
        .iter()
        .copied()
        .filter(|child| world.get::<TrialAvatar>(*child).is_some())
        .filter(|child| world.get::<Removing>(*child).is_none())
        .filter_map(|child| Some((world.get::<ObjectGuid>(child)?.0, child)))
        .collect();
    found.sort_unstable_by_key(|(guid, _)| *guid);

    found
}

/// Scans the few trial avatars.
///
/// The player's children hold its weapons and artifacts too.
fn holds_trial(world: &World, player: Entity) -> bool {
    let Some(mut trials) = world.try_query_filtered::<&ChildOf, With<TrialAvatar>>() else {
        return false;
    };
    trials.iter(world).any(|parent| parent.parent() == player)
}

/// The `temp_avatar_guid_list` every team notify carries.
pub(crate) fn temp_guid_list(world: &World, player: Entity) -> Vec<u64> {
    trial_avatars(world, player)
        .into_iter()
        .map(|(guid, _)| guid.0)
        .collect()
}

pub fn by_guid(world: &World, player: Entity, guid: Guid) -> Option<Entity> {
    trial_avatars(world, player)
        .into_iter()
        .find(|(trial, _)| *trial == guid)
        .map(|(_, avatar)| avatar)
}

/// Grants the trial avatar without the lock team.
///
/// `None` when the formal one stays.
pub fn grant(
    world: &mut World,
    player: Entity,
    trial_id: TrialId,
    grant: TrialGrant,
    mode: GrantMode,
) -> Result<Option<Guid>, Retcode> {
    let loadout = loadout(world, player, trial_id).ok_or(Retcode::FAIL)?;
    let avatar_id = loadout.avatar_id;
    let taken = trial_avatars(world, player)
        .iter()
        .any(|(_, trial)| avatar_id_of(world, *trial) == Some(avatar_id));
    if taken {
        return Err(Retcode::FAIL);
    }

    let guid = next_guid(world, player).ok_or(Retcode::FAIL)?;
    let avatar = spawn_object(world, player, guid).map_err(|_| Retcode::FAIL)?;

    let trial = TrialAvatar { trial_id, grant };
    if let Err(error) = build(world, player, avatar, trial, loadout) {
        warn!("trial avatar {} not granted: {error}", trial_id.0);
        world.despawn(avatar);

        return Err(Retcode::FAIL);
    }

    if mode == GrantMode::Compare && formal_outweighs(world, player, avatar, avatar_id) {
        debug!(
            "trial avatar {} not granted: the fielded formal one weighs as much",
            trial_id.0
        );
        world.despawn(avatar);

        return Ok(None);
    }

    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return Ok(Some(guid));
    };

    let add = AvatarAddNotify {
        avatar: avatar_info(world, avatar),
        is_in_team: false,
        ..Default::default()
    };

    send(world, Recipient::Player(uid), add);
    send_temp_team(world, player);
    // An activity lending only adds the avatar; its seam fields the team itself.
    if matches!(grant, TrialGrant::Quest { .. }) {
        team::lead_with(world, player, guid);
    }

    Ok(Some(guid))
}

/// The `AvatarInfo` `grant` would lend now, built and despawned again without sending anything.
pub fn preview(
    world: &mut World,
    player: Entity,
    trial_id: TrialId,
    grant: TrialGrant,
) -> Option<AvatarInfo> {
    let loadout = loadout(world, player, trial_id)?;
    let guid = next_guid(world, player)?;
    let avatar = spawn_object(world, player, guid).ok()?;

    let trial = TrialAvatar { trial_id, grant };
    let info = match build(world, player, avatar, trial, loadout) {
        Ok(()) => avatar_info(world, avatar),
        Err(error) => {
            warn!("trial avatar {} not previewed: {error}", trial_id.0);
            None
        }
    };

    world.despawn(avatar);

    info
}

/// An avatar another trial holds is refused, this lending's own is reused.
pub fn taken_by_another(
    world: &World,
    player: Entity,
    trial_id: TrialId,
    grant: TrialGrant,
) -> bool {
    let data = &world.resource::<GameData>().0;
    let Some(row) = data.avatar().trials.get(trial_id.0) else {
        return false;
    };

    let avatar_id = row.avatar_id();
    let lent = TrialAvatar { trial_id, grant };

    trial_avatars(world, player).iter().any(|(_, avatar)| {
        world.get::<TrialAvatar>(*avatar) != Some(&lent)
            && avatar_id_of(world, *avatar) == Some(avatar_id)
    })
}

/// A formal avatar of the id stays when it is fielded and the trial does not outweigh it.
fn formal_outweighs(world: &World, player: Entity, trial: Entity, avatar_id: AvatarId) -> bool {
    let Some(formal) = super::by_id(world, player, avatar_id) else {
        return false;
    };

    let fielded = world
        .get::<ActiveTeam>(player)
        .is_some_and(|team| team.avatars.contains(&formal));
    if !fielded {
        return false;
    }

    let data = world.resource::<GameData>().0.clone();
    let Some(params) = ForceParams::from_consts(&data.item().const_values) else {
        warn!("{FORCE_PARAM} is missing or malformed; the trial avatar is used");
        return false;
    };

    weighted_force(world, trial, &params) <= weighted_force(world, formal, &params)
}

/// False when this player has no trial avatar of `trial_id`.
pub fn remove(world: &mut World, player: Entity, trial_id: TrialId, notify: DelNotify) -> bool {
    let found: Vec<Entity> = trial_avatars(world, player)
        .into_iter()
        .map(|(_, avatar)| avatar)
        .filter(|avatar| {
            world
                .get::<TrialAvatar>(*avatar)
                .is_some_and(|trial| trial.trial_id == trial_id)
        })
        .collect();
    take_off(world, player, &found, notify);

    !found.is_empty()
}

/// Removes every trial avatar `grant` lent as `remove` does, returning how many.
pub fn remove_by_grant(
    world: &mut World,
    player: Entity,
    grant: TrialGrant,
    notify: DelNotify,
) -> u32 {
    let found: Vec<Entity> = trial_avatars(world, player)
        .into_iter()
        .map(|(_, avatar)| avatar)
        .filter(|avatar| {
            world
                .get::<TrialAvatar>(*avatar)
                .is_some_and(|trial| trial.grant == grant)
        })
        .collect();
    take_off(world, player, &found, notify);

    u32::try_from(found.len()).unwrap_or(u32::MAX)
}

/// The team is rewritten now, so the scene lets the avatars go before they are despawned.
fn take_off(world: &mut World, player: Entity, avatars: &[Entity], notify: DelNotify) {
    if avatars.is_empty() {
        return;
    }

    let mut gone = Vec::with_capacity(avatars.len());
    for avatar in avatars {
        world.entity_mut(*avatar).insert(Removing(notify));
        gone.extend(world.get::<ObjectGuid>(*avatar).map(|guid| guid.0));
    }

    if notify == DelNotify::Send {
        send_temp_team(world, player);
    }

    team::write_active_without(world, player, &gone);
}

/// Team 0, which no preset has, so only the temp list.
fn send_temp_team(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let notify = AvatarTeamUpdateNotify {
        temp_avatar_guid_list: temp_guid_list(world, player),
        ..Default::default()
    };
    send(world, Recipient::Player(uid), notify);
}

/// `AvatarInfo.trial_avatar_info`: `None` for a formal avatar.
pub(crate) fn trial_info(world: &World, avatar: Entity) -> Option<TrialAvatarInfo> {
    let trial = world.get::<TrialAvatar>(avatar)?;
    let (grant_reason, from_parent_quest_id) = trial.grant.record();

    Some(TrialAvatarInfo {
        trial_avatar_id: trial.trial_id.0,
        trial_equip_list: info::worn(world, avatar)
            .filter_map(|gear| item_proto(world, gear))
            .collect(),
        grant_record: Some(TrialAvatarGrantRecord {
            grant_reason,
            from_parent_quest_id,
            ..Default::default()
        }),
        ..Default::default()
    })
}

/// The adjusted level over `[min, max, city]` of the world level formula.
pub fn adjusted_level(standard: u32, monster_level: u32, formula: [i32; 3]) -> u32 {
    let [min, max, city] = formula;
    let monster_level = i32::try_from(monster_level).unwrap_or(i32::MAX);
    let divisor = monster_level.saturating_add(max).min(city) - 1;
    if divisor == 0 {
        return standard;
    }

    let step = (max - min) as f32 / divisor as f32;
    let level = step * standard.saturating_sub(1) as f32 + monster_level as f32 + min as f32 + 0.5;

    match level as i64 {
        adjusted @ 1..=10_000 => adjusted as u32,
        _ => standard,
    }
}

/// `(promote level, level)`: the first promote whose cap reaches `level`, else the last, capped.
pub fn promote_at(caps: &[(u32, u32)], level: u32) -> (u32, u32) {
    if let Some((promote, _)) = caps.iter().find(|(_, cap)| *cap >= level) {
        return (*promote, level);
    }
    caps.last()
        .map_or((0, level), |(promote, cap)| (*promote, *cap))
}

/// `Spawned`: a loaded trial avatar gets its level, depot and gear again.
pub(super) fn rebuild_loaded(world: &mut World, player: Entity) {
    for (guid, avatar) in trial_avatars(world, player) {
        let trial = *world
            .get::<TrialAvatar>(avatar)
            .expect("listed as a trial avatar");
        let built = loadout(world, player, trial.trial_id)
            .ok_or_else(|| "its rows are gone".to_owned())
            .and_then(|loadout| {
                build(world, player, avatar, trial, loadout).map_err(|error| error.to_string())
            });
        if let Err(error) = built {
            warn!(
                "trial avatar {guid} ({}) dropped: {error}",
                trial.trial_id.0
            );
            world.despawn(avatar);
        }
    }
}

/// React schedule, `Phase::Player`: removed trial avatars go, with their gear.
pub(super) fn despawn_removed(
    world: &mut World,
    removing: &mut QueryState<(Entity, &Removing, &ObjectGuid)>,
) {
    let mut removed: Vec<(Entity, DelNotify, Guid)> = removing
        .iter(world)
        .map(|(avatar, removing, guid)| (avatar, removing.0, guid.0))
        .collect();
    removed.sort_unstable_by_key(|(_, _, guid)| *guid);
    for (avatar, notify, guid) in removed {
        let uid = owner_of(world, avatar).map(|(_, uid)| uid);
        world.despawn(avatar);
        if let (DelNotify::Send, Some(uid)) = (notify, uid) {
            let notify = AvatarDelNotify {
                avatar_guid_list: vec![guid.0],
                ..Default::default()
            };
            send(world, Recipient::Player(uid), notify);
        }
    }
}

fn avatar_id_of(world: &World, avatar: Entity) -> Option<AvatarId> {
    world.get::<Avatar>(avatar).map(|avatar| avatar.avatar_id)
}

/// What is read per list: the row's server column or the template's.
struct TrialSpec<'a> {
    /// `None`: the avatar row's initial weapon at the trial level, as before the seed.
    weapon: Option<(ItemId, u32)>,
    relics: &'a [u32],
    talents: &'a [u32],
    inherent_proud: &'a [u32],
    skill_level: u32,
}

impl<'a> TrialSpec<'a> {
    /// A row without the seeded weapon has none of the server columns, so it takes the template.
    fn of(row: &'a TrialAvatarRow, template: &'a TrialAvatarTemplateRow) -> Self {
        let Some(weapon) = row.weapon() else {
            return Self {
                weapon: None,
                relics: &template.trial_reliquary_list,
                talents: &template.trial_talent_list,
                inherent_proud: &[],
                skill_level: template.trial_avatar_skill_level,
            };
        };
        let pick = |use_template: bool, template_list: &'a [u32], own: &'a [u32]| {
            if use_template { template_list } else { own }
        };

        Self {
            weapon: Some(weapon),
            relics: pick(
                row.is_trial_reliquary_list_use_template,
                &template.trial_reliquary_list,
                &row.trial_reliquary_list,
            ),
            talents: pick(
                row.is_trial_talent_list_use_template,
                &template.trial_talent_list,
                &row.trial_talent_list,
            ),
            // The 7.2 templates carry no inherent proud skill list.
            inherent_proud: pick(
                row.is_trial_inherent_proud_skill_list_use_template,
                &[],
                &row.trial_inherent_proud_skill_list,
            ),
            skill_level: if row.is_trial_avatar_skill_level_use_template {
                template.trial_avatar_skill_level
            } else {
                row.trial_avatar_skill_level
            },
        }
    }
}

/// Built from the row's columns and the level template.
fn loadout(world: &World, player: Entity, trial_id: TrialId) -> Option<Loadout> {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.avatar();
    let row = tables.trials.get(trial_id.0)?;
    let avatar_id = row.avatar_id();
    let avatar_row = tables.avatars.get(avatar_id)?;
    let world_level = u32::try_from(prop(world, player, PlayerProp::WorldLevel)).unwrap_or(0);

    let promote_caps: Vec<(u32, u32)> = tables
        .promotes
        .get(avatar_row.avatar_promote_id)
        .iter()
        .map(|promote| (promote.promote_level, promote.unlock_max_level))
        .collect();
    let trial_level = dynamic_level(&data, row, world_level, row.level());
    let (promote_level, level) = promote_at(&promote_caps, trial_level);
    let template = tables.trial_template(level)?;
    let spec = TrialSpec::of(row, template);

    let depot = match row.trial_skill_depot_id {
        0 => avatar_row.skill_depot_id,
        id if id == avatar_id.0 => traveler_depot(world, player)?,
        id => numbered_depot(&avatar_row.cand_skill_depot_ids, id).unwrap_or(SkillDepotId(id)),
    };

    let depots = open_depot(tables, depot, promote_level, &spec)?;

    let (weapon_id, weapon_level) = match spec.weapon {
        Some((weapon_id, base)) => (weapon_id, dynamic_level(&data, row, world_level, base)),
        None => (avatar_row.initial_weapon, level),
    };
    let weapon = trial_weapon(&data, weapon_id, weapon_level)?;

    let mut relics = Vec::new();
    for id in spec.relics {
        relics.push(trial_relic(&data, *id)?);
    }

    let costume = trial_costume(tables, row, avatar_id);

    Some(Loadout {
        avatar_id,
        level,
        promote_level,
        depots,
        weapon,
        relics,
        costume,
    })
}

/// The depot opened at the promote level, with the trial's skill levels, talents and proud skills.
fn open_depot(
    tables: &AvatarTables,
    depot: SkillDepotId,
    promote_level: u32,
    spec: &TrialSpec,
) -> Option<AvatarDepots> {
    let depot_row = tables.skill_depots.get(depot)?;
    let mut depots = AvatarDepots { current: depot, depots: BTreeMap::new() };
    depots.open_current(tables, promote_level);
    let state = depots.depots.get_mut(&depot).expect("opened above");
    if spec.skill_level != 0 {
        state
            .skill_levels
            .values_mut()
            .for_each(|skill| *skill = spec.skill_level);
    }

    let talents = spec
        .talents
        .iter()
        .filter_map(|position| depot_row.talents.get(position.checked_sub(1)? as usize))
        .filter(|talent| **talent != 0)
        .map(|talent| TalentId(*talent));
    state.talents.extend(talents);
    for position in spec.inherent_proud {
        let open = position
            .checked_sub(1)
            .and_then(|index| depot_row.inherent_proud_skill_opens.get(index as usize));
        if let Some(proud) = open.and_then(|open| first_level(tables, open.proud_skill_group_id)) {
            state.inherent_proud.insert(proud);
        }
    }

    Some(depots)
}

/// The costume the row names, else the avatar's replace costume, else none.
fn trial_costume(
    tables: &AvatarTables,
    row: &TrialAvatarRow,
    avatar_id: AvatarId,
) -> Option<CostumeId> {
    let replace = tables.replace_costumes.get(avatar_id);

    match (row.specified_costume_id, replace) {
        (0, Some(replace)) => Some(CostumeId(replace.replace_costume_id)),
        (0, None) => None,
        (specified, _) => Some(CostumeId(specified)),
    }
}

fn trial_weapon(data: &ResourcePack, weapon_id: ItemId, level: u32) -> Option<Weapon> {
    let weapon_row = data.weapon().weapons.get(weapon_id)?;
    let caps: Vec<(u32, u32)> = data
        .weapon()
        .promotes
        .get(weapon_row.weapon_promote_id)
        .iter()
        .map(|promote| (promote.promote_level, promote.unlock_max_level))
        .collect();
    let (promote_level, level) = promote_at(&caps, level);

    Some(Weapon {
        item_id: weapon_id,
        level,
        exp: 0,
        promote_level,
        refinement: 0,
    })
}

/// World level 0, or a pack without the formula, keeps it.
fn dynamic_level(data: &ResourcePack, row: &TrialAvatarRow, world_level: u32, base: u32) -> u32 {
    if !row.is_dynamic_level || world_level == 0 {
        return base;
    }
    let formula: Option<Vec<i32>> =
        data.item()
            .const_values
            .get(WORLD_LEVEL_FORMULA)
            .and_then(|values| {
                values
                    .iter()
                    .take(3)
                    .map(|value| value.parse().ok())
                    .collect()
            });
    let monster_level = data
        .scene()
        .world_levels
        .get(world_level)
        .map(|row| row.monster_level);

    match (formula.as_deref(), monster_level) {
        (Some(&[min, max, city]), Some(monster_level)) => {
            adjusted_level(base, monster_level, [min, max, city])
        }
        _ => base,
    }
}

/// A small number is the n-th of the avatar's own depots, which only travelers' rows use.
fn numbered_depot(own: &[SkillDepotId], number: u32) -> Option<SkillDepotId> {
    let index = usize::try_from(number).ok()?.checked_sub(1)?;

    own.get(index).copied()
}

/// A depot id equal to the avatar id means the traveler's current depot.
fn traveler_depot(world: &World, player: Entity) -> Option<SkillDepotId> {
    let guid = super::choose_avatar(world, player)?;
    let traveler = super::by_guid(world, player, guid)?;

    Some(world.get::<AvatarDepots>(traveler)?.current)
}

fn trial_relic(data: &ResourcePack, id: u32) -> Option<(usize, Reliquary)> {
    let row = data.avatar().trial_reliquaries.get(id)?;
    let equip_type = data.item().reliquaries.get(row.reliquary_id)?.equip_type;
    let slot = EquipSlot::from_equip_type(equip_type)?.relic_index()?;
    let relic = Reliquary {
        item_id: row.reliquary_id,
        level: row.level,
        exp: 0,
        main_prop: row.main_prop_id,
        append_props: row.append_prop_list.clone(),
    };

    Some((slot, relic))
}

/// Spawns the gear and writes everything the avatar is made of, sending nothing.
fn build(
    world: &mut World,
    player: Entity,
    avatar: Entity,
    trial: TrialAvatar,
    loadout: Loadout,
) -> Result<(), ItemError> {
    let born = world.resource::<WallClock>().now();
    let core = AvatarCore {
        level: loadout.level,
        exp: 0,
        promote_level: loadout.promote_level,
        born,
    };

    let avatar_id = Avatar { avatar_id: loadout.avatar_id };
    let fashion = AvatarFashion {
        costume: loadout.costume,
        ..AvatarFashion::default()
    };

    world
        .entity_mut(avatar)
        .insert((avatar_id, core, loadout.depots, trial, fashion));

    let weapon = spawn_trial_equip(world, player, avatar, TrialGear::Weapon(loadout.weapon))?;
    let mut equipment = Equipment { weapon: Some(weapon), ..Default::default() };
    for (slot, relic) in loadout.relics {
        let relic = spawn_trial_equip(world, player, avatar, TrialGear::Reliquary(relic))?;
        equipment.relics[slot] = Some(relic);
    }

    world.entity_mut(avatar).insert(equipment);

    props::rebuild_base(world, avatar);
    props::rebuild_equip(world, avatar);
    props::rebuild_talent(world, avatar);
    props::rebuild_depot(world, avatar);
    info::write_scene_info(world, avatar);

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::{ActionReasonType, AvatarType, PlayerStoreNotify};

    use super::*;
    use crate::avatar::{
        AVATARS, AddNotify, ObtainOutcome, avatar_data_notify, by_guid_with_trials, by_id, obtain,
        worn_costume,
    };
    use crate::basic::props::set_prop;
    use crate::basic::testing::{
        AETHER, AETHER_TRIAL, AETHER_WIND_DEPOT, DULL_BLADE, DYNAMIC_SEEDED_TRIAL, FAVONIUS_SWORD,
        Harness, LUMINE, LUMINE_REPLACE_COSTUME, LUMINE_TRIAL, NOW, OTHER_AVATAR, OTHER_COSTUME,
        RELIC, ROWLESS_TRIAL, SEEDED_TRIAL, TALENTS, TEMPLATED_TRIAL, TRAVELER_DEPOT_TRIAL,
        TRAVELER_ELEMENT_TRIAL, TRIAL, UID,
    };
    use crate::equip::check_wear;
    use crate::proto::AvatarCompBin;
    use crate::team::specified::set_entry_team;
    use crate::team::tests::born;
    use crate::team::{Teams, change_avatar, lock};
    use open_shen_protobuf::Message;
    use open_shen_resources::{Area, ResourcesConfig};

    const LENT: TrialGrant = TrialGrant::TrialAvatarActivity;
    const MAIN: MainQuestId = MainQuestId(306);
    const GRANT: TrialGrant = TrialGrant::Quest { main: MAIN, quest: QuestId(30602) };
    const OTHER_GRANT: TrialGrant =
        TrialGrant::Quest { main: MainQuestId(307), quest: QuestId(30702) };

    fn granted(harness: &mut Harness) -> (Guid, Entity) {
        let player = harness.player;
        let guid = grant(&mut harness.world, player, TRIAL, GRANT, GrantMode::Compare)
            .unwrap()
            .unwrap();
        harness.settle();

        (guid, by_guid(&harness.world, player, guid).unwrap())
    }

    #[test]
    fn adjusted_level_follows_the_world_level_formula() {
        let formula = [-15, 15, 60];
        assert_eq!(adjusted_level(5, 30, formula), 18);
        assert_eq!(adjusted_level(1, 30, formula), 15);
        assert_eq!(adjusted_level(45, 30, formula), 45);
        assert_eq!(adjusted_level(5, 50, formula), 37);
        assert_eq!(adjusted_level(5, 0, [0, 1, 60]), 5);
    }

    #[test]
    fn promote_at_takes_the_first_cap_that_reaches_the_level() {
        let caps = [(0, 20), (1, 40), (2, 50)];
        assert_eq!(promote_at(&caps, 5), (0, 5));
        assert_eq!(promote_at(&caps, 20), (0, 20));
        assert_eq!(promote_at(&caps, 25), (1, 25));
        assert_eq!(promote_at(&caps, 70), (2, 50));
        assert_eq!(promote_at(&[], 7), (0, 7));
    }

    fn lent(harness: &mut Harness, trial: TrialId) -> Entity {
        let player = harness.player;
        let guid = grant(&mut harness.world, player, trial, LENT, GrantMode::Force)
            .unwrap()
            .unwrap();
        harness.settle();

        by_guid(&harness.world, player, guid).unwrap()
    }

    #[test]
    fn a_seeded_trial_takes_its_own_weapon_artifacts_talents_proud_skills_and_skill_level() {
        let mut harness = Harness::spawned();
        born(&mut harness);

        let avatar = lent(&mut harness, SEEDED_TRIAL);

        let world = &harness.world;
        let equipment = world.get::<Equipment>(avatar).copied().unwrap();
        let weapon = world.get::<Weapon>(equipment.weapon.unwrap()).unwrap();
        assert_eq!((weapon.item_id, weapon.level), (FAVONIUS_SWORD, 5));
        let relic = world.get::<Reliquary>(equipment.relics[0].unwrap());
        assert_eq!(relic.map(|relic| relic.item_id), Some(RELIC));
        let state = world
            .get::<AvatarDepots>(avatar)
            .unwrap()
            .current_state()
            .unwrap();
        assert!(state.skill_levels.values().all(|level| *level == 4));
        let talents = [TalentId(TALENTS[0]), TalentId(TALENTS[1])];
        assert_eq!(state.talents, talents.into());
        let proud: Vec<u32> = state.inherent_proud.iter().map(|proud| proud.0).collect();
        assert_eq!(proud, [903_101, 903_201]);
    }

    #[test]
    fn a_seeded_trial_flagged_for_the_template_takes_it_but_keeps_its_weapon() {
        let mut harness = Harness::spawned();
        born(&mut harness);

        let avatar = lent(&mut harness, TEMPLATED_TRIAL);

        let world = &harness.world;
        let equipment = world.get::<Equipment>(avatar).copied().unwrap();
        let weapon = world.get::<Weapon>(equipment.weapon.unwrap()).unwrap();
        assert_eq!((weapon.item_id, weapon.level), (FAVONIUS_SWORD, 5));
        let relic = world.get::<Reliquary>(equipment.relics[0].unwrap());
        assert_eq!(relic.map(|relic| relic.item_id), Some(RELIC));
        let state = world
            .get::<AvatarDepots>(avatar)
            .unwrap()
            .current_state()
            .unwrap();
        assert!(state.skill_levels.values().all(|level| *level == 2));
        assert_eq!(state.talents, [TalentId(TALENTS[0])].into());
        let proud: Vec<u32> = state.inherent_proud.iter().map(|proud| proud.0).collect();
        assert_eq!(proud, [903_101]);
    }

    #[test]
    fn a_dynamic_seeded_trial_raises_its_weapon_from_the_weapons_own_level() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let player = harness.player;
        set_prop(&mut harness.world, player, PlayerProp::WorldLevel, 1);

        let avatar = lent(&mut harness, DYNAMIC_SEEDED_TRIAL);

        let world = &harness.world;
        let core = world.get::<AvatarCore>(avatar).unwrap();
        assert_eq!(core.level, adjusted_level(5, 26, [-15, 15, 60]));
        let equipment = world.get::<Equipment>(avatar).copied().unwrap();
        let weapon = world.get::<Weapon>(equipment.weapon.unwrap()).unwrap();
        assert_eq!(weapon.level, adjusted_level(10, 26, [-15, 15, 60]));
        assert_eq!((core.level, weapon.level), (14, 18));
    }

    #[test]
    fn a_trial_wears_its_rows_costume_else_its_avatars_replace_costume_else_the_default() {
        let worn = |trial| {
            let mut harness = Harness::spawned();
            born(&mut harness);
            let avatar = lent(&mut harness, trial);

            worn_costume(&harness.world, avatar)
        };

        assert_eq!(worn(SEEDED_TRIAL), OTHER_COSTUME.0);
        assert_eq!(worn(LUMINE_TRIAL), LUMINE_REPLACE_COSTUME.0);
        assert_eq!(worn(TRIAL), 0);
    }

    #[test]
    fn a_granted_trial_avatar_joins_the_team_and_leads_it() {
        let mut harness = Harness::spawned();
        let traveler = born(&mut harness);
        let player = harness.player;

        let guid = grant(&mut harness.world, player, TRIAL, GRANT, GrantMode::Compare)
            .unwrap()
            .unwrap();
        let sent = harness.sent();
        harness.settle();

        let world = &harness.world;
        let avatar = by_guid(world, player, guid).unwrap();
        let core = world.get::<AvatarCore>(avatar).unwrap();
        assert_eq!((core.level, core.promote_level), (25, 1));
        let depots = world.get::<AvatarDepots>(avatar).unwrap();
        let state = depots.current_state().unwrap();
        assert_eq!(depots.current, SkillDepotId(9003));
        assert!(state.skill_levels.values().all(|level| *level == 2));
        assert_eq!(state.talents, [TalentId(TALENTS[0])].into());
        let equipment = world.get::<Equipment>(avatar).copied().unwrap();
        let weapon = world.get::<Weapon>(equipment.weapon.unwrap()).unwrap();
        assert_eq!(
            (weapon.item_id, weapon.level, weapon.promote_level),
            (DULL_BLADE, 20, 0)
        );
        let relic = world
            .get::<Reliquary>(equipment.relics[0].unwrap())
            .unwrap();
        assert_eq!(
            (relic.item_id, relic.level, relic.main_prop),
            (RELIC, 5, 90001)
        );
        assert_eq!(relic.append_props, [901021]);
        assert!(by_id(world, player, OTHER_AVATAR).is_none());

        let traveler = crate::avatar::by_guid(world, player, traveler).unwrap();
        let team = world.get::<ActiveTeam>(player).unwrap();
        assert_eq!(team.avatars, [traveler, avatar]);
        assert_eq!(team.current, avatar);
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        assert_eq!(
            kinds,
            [
                MessageKind::AvatarAddNotify,
                MessageKind::AvatarTeamUpdateNotify
            ]
        );
        let add = AvatarAddNotify::try_from(sent[0].clone()).unwrap();
        assert!(!add.is_in_team);
        assert_eq!(add.avatar.unwrap().guid, guid.0);
        let update = AvatarTeamUpdateNotify::try_from(sent[1].clone()).unwrap();
        assert!(update.avatar_team_map.is_empty());
        assert_eq!(update.temp_avatar_guid_list, [guid.0]);
    }

    #[test]
    fn a_trial_avatar_s_info_names_its_type_gear_and_grant() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let (guid, avatar) = granted(&mut harness);

        let info = avatar_info(&harness.world, avatar).unwrap();
        assert_eq!(info.avatar_type, AvatarType::TRIAL.0 as u32);
        let trial = info.trial_avatar_info.unwrap();
        assert_eq!(trial.trial_avatar_id, TRIAL.0);
        let gear: Vec<u32> = trial
            .trial_equip_list
            .iter()
            .map(|item| item.item_id)
            .collect();
        assert_eq!(gear, [RELIC.0, DULL_BLADE.0]);
        let record = trial.grant_record.unwrap();
        assert_eq!(
            (record.grant_reason, record.from_parent_quest_id),
            (1, MAIN.0)
        );
        assert_eq!(info.equip_guid_list.len(), 2);
        let data = avatar_data_notify(&harness.world, harness.player);
        assert!(data.avatar_list.iter().any(|info| info.guid == guid.0));
        assert_eq!(data.temp_avatar_guid_list, [guid.0]);
    }

    #[test]
    fn trial_gear_stays_out_of_the_bag_and_off_other_avatars() {
        let mut harness = Harness::spawned();
        let traveler = born(&mut harness);
        let (_, avatar) = granted(&mut harness);
        let player = harness.player;

        let world = &harness.world;
        let weapon = world.get::<Equipment>(avatar).unwrap().weapon.unwrap();
        let weapon = world.get::<ObjectGuid>(weapon).unwrap().0;
        let trial = world.get::<ObjectGuid>(avatar).unwrap().0;
        assert_eq!(
            check_wear(world, player, traveler, weapon).err(),
            Some(Retcode::ITEM_NOT_EXIST)
        );
        assert!(check_wear(world, player, trial, weapon).is_err());
        crate::item::notify_all(&mut harness.world, player);
        let store = harness
            .sent()
            .into_iter()
            .find_map(|packet| PlayerStoreNotify::try_from(packet).ok())
            .unwrap();
        let ids: Vec<u32> = store.item_list.iter().map(|item| item.item_id).collect();
        assert_eq!(ids, [DULL_BLADE.0]);
    }

    #[test]
    fn a_second_grant_of_the_same_avatar_and_unknown_rows_are_refused() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        granted(&mut harness);
        harness.sent();
        let player = harness.player;
        let quest = GRANT;

        let again = grant(&mut harness.world, player, TRIAL, quest, GrantMode::Compare);
        let unknown = grant(
            &mut harness.world,
            player,
            TrialId(42),
            quest,
            GrantMode::Compare,
        );
        let rowless = grant(
            &mut harness.world,
            player,
            ROWLESS_TRIAL,
            quest,
            GrantMode::Compare,
        );

        assert_eq!(again, Err(Retcode::FAIL));
        assert_eq!(unknown, Err(Retcode::FAIL));
        assert_eq!(rowless, Err(Retcode::FAIL));
        assert_eq!(trial_avatars(&harness.world, player).len(), 1);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_trial_avatar_stands_in_for_the_formal_one_of_the_same_id() {
        let mut harness = Harness::spawned();
        let traveler = born(&mut harness);
        let player = harness.player;
        let quest = GRANT;

        let guid = grant(
            &mut harness.world,
            player,
            AETHER_TRIAL,
            quest,
            GrantMode::Compare,
        )
        .unwrap()
        .unwrap();
        harness.settle();

        let world = &harness.world;
        let trial = by_guid(world, player, guid).unwrap();
        let formal = crate::avatar::by_guid(world, player, traveler).unwrap();
        assert_eq!(by_id(world, player, AETHER), Some(formal));
        let core = world.get::<AvatarCore>(trial).unwrap();
        assert_eq!((core.level, core.promote_level), (5, 0));
        let team = world.get::<ActiveTeam>(player).unwrap();
        assert_eq!(team.avatars, [trial]);
        assert_eq!(team.current, trial);
    }

    fn level_up(harness: &mut Harness, guid: Guid, level: u32) {
        let avatar = crate::avatar::by_guid(&harness.world, harness.player, guid).unwrap();
        harness.world.get_mut::<AvatarCore>(avatar).unwrap().level = level;
        props::rebuild_base(&mut harness.world, avatar);
    }

    #[test]
    fn a_fielded_formal_avatar_that_outweighs_the_trial_keeps_its_place() {
        let mut harness = Harness::spawned();
        let traveler = born(&mut harness);
        level_up(&mut harness, traveler, 20);
        let player = harness.player;
        let quest = GRANT;

        let kept = grant(
            &mut harness.world,
            player,
            AETHER_TRIAL,
            quest,
            GrantMode::Compare,
        );
        harness.settle();

        assert_eq!(kept, Ok(None));
        let world = &harness.world;
        assert!(trial_avatars(world, player).is_empty());
        let formal = crate::avatar::by_guid(world, player, traveler).unwrap();
        let team = world.get::<ActiveTeam>(player).unwrap();
        assert_eq!(
            (team.avatars.as_slice(), team.current),
            ([formal].as_slice(), formal)
        );
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_forced_grant_skips_the_combat_force_comparison() {
        let mut harness = Harness::spawned();
        let traveler = born(&mut harness);
        level_up(&mut harness, traveler, 20);
        let player = harness.player;
        let quest = GRANT;

        let guid = grant(
            &mut harness.world,
            player,
            AETHER_TRIAL,
            quest,
            GrantMode::Force,
        );
        harness.settle();

        let guid = guid.unwrap().unwrap();
        let trial = by_guid(&harness.world, player, guid).unwrap();
        let team = harness.world.get::<ActiveTeam>(player).unwrap();
        assert_eq!(
            (team.avatars.as_slice(), team.current),
            ([trial].as_slice(), trial)
        );
    }

    #[test]
    fn a_stronger_traveler_comes_back_unchanged_with_its_gear_after_a_forced_loan() {
        let mut harness = Harness::spawned();
        let traveler = born(&mut harness);
        level_up(&mut harness, traveler, 20);
        harness.settle();
        let player = harness.player;
        let formal = crate::avatar::by_guid(&harness.world, player, traveler).unwrap();
        let before = avatar_info(&harness.world, formal).unwrap();
        let gear = *harness.world.get::<Equipment>(formal).unwrap();
        assert!(gear.weapon.is_some());

        let world = &mut harness.world;
        let lent = grant(world, player, AETHER_TRIAL, GRANT, GrantMode::Force);
        let lent = lent.unwrap().unwrap();
        lock::lock_guids(world, player, &[lent]).unwrap();
        harness.settle();
        remove(&mut harness.world, player, AETHER_TRIAL, DelNotify::Send);
        lock::unlock(&mut harness.world, player);
        harness.settle();

        let world = &harness.world;
        let team = world.get::<ActiveTeam>(player).unwrap();
        assert_eq!(
            (team.avatars.as_slice(), team.current),
            ([formal].as_slice(), formal)
        );
        assert_eq!(avatar_info(world, formal).unwrap(), before);
        assert_eq!(world.get::<Equipment>(formal), Some(&gear));
    }

    #[test]
    fn a_formal_avatar_off_the_field_is_not_weighed() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        let outcome = obtain(&mut harness.world, player, LUMINE, reason, AddNotify::Skip);
        let ObtainOutcome::Created { guid: formal } = outcome else {
            panic!("no avatar: {outcome:?}");
        };

        level_up(&mut harness, formal, 20);
        let quest = GRANT;

        let granted = grant(
            &mut harness.world,
            player,
            LUMINE_TRIAL,
            quest,
            GrantMode::Compare,
        );

        assert!(granted.unwrap().is_some());
    }

    #[test]
    fn the_player_can_switch_between_the_trial_avatar_and_the_team() {
        let mut harness = Harness::spawned();
        let traveler = born(&mut harness);
        let (guid, avatar) = granted(&mut harness);
        let player = harness.player;
        let later = NOW.saturating_add(std::time::Duration::from_secs(5));
        harness.set_now(later);

        change_avatar(&mut harness.world, player, traveler, |_| true).unwrap();
        let formal = crate::avatar::by_guid(&harness.world, player, traveler).unwrap();
        assert_eq!(
            harness.world.get::<ActiveTeam>(player).unwrap().current,
            formal
        );
        harness.set_now(later.saturating_add(std::time::Duration::from_secs(5)));
        change_avatar(&mut harness.world, player, guid, |_| true).unwrap();
        assert_eq!(
            harness.world.get::<ActiveTeam>(player).unwrap().current,
            avatar
        );
        assert_eq!(
            by_guid_with_trials(&harness.world, player, guid),
            Some(avatar)
        );
    }

    #[test]
    fn removing_a_trial_avatar_takes_it_and_its_gear_off_the_team() {
        let mut harness = Harness::spawned();
        let traveler = born(&mut harness);
        let (guid, avatar) = granted(&mut harness);
        let player = harness.player;
        let weapon = harness
            .world
            .get::<Equipment>(avatar)
            .unwrap()
            .weapon
            .unwrap();
        harness.sent();

        assert!(remove(&mut harness.world, player, TRIAL, DelNotify::Send));
        let formal = crate::avatar::by_guid(&harness.world, player, traveler).unwrap();
        let team = harness.world.get::<ActiveTeam>(player).unwrap();
        assert_eq!(team.avatars, [formal]);
        assert_eq!(team.current, formal);
        harness.settle();

        let world = &harness.world;
        assert!(world.get_entity(avatar).is_err());
        assert!(world.get_entity(weapon).is_err());
        assert_eq!(world.resource::<GuidIndex>().get(guid), None);
        assert!(!remove(&mut harness.world, player, TRIAL, DelNotify::Send));
        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        assert_eq!(
            kinds,
            [
                MessageKind::AvatarTeamUpdateNotify,
                MessageKind::AvatarDelNotify
            ]
        );
        let update = AvatarTeamUpdateNotify::try_from(sent[0].clone()).unwrap();
        assert!(update.temp_avatar_guid_list.is_empty());
        let deleted = AvatarDelNotify::try_from(sent[1].clone()).unwrap();
        assert_eq!(deleted.avatar_guid_list, [guid.0]);
    }

    #[test]
    fn a_removed_leading_trial_avatar_hands_the_lead_to_the_first_formal_one() {
        let mut harness = Harness::spawned();
        let traveler = born(&mut harness);
        let (guid, _) = granted(&mut harness);
        let player = harness.player;

        remove(&mut harness.world, player, TRIAL, DelNotify::Send);

        let teams = harness.world.get::<Teams>(player).unwrap();
        let preset = &teams.presets[&teams.current];
        assert_eq!(preset.last_current, Some(traveler));
        assert_ne!(preset.last_current, Some(guid));
    }

    #[test]
    fn an_activity_grant_leaves_the_team_and_its_lead_alone() {
        let mut harness = Harness::spawned();
        let traveler = born(&mut harness);
        let player = harness.player;

        let mode = GrantMode::Force;
        let granted = grant(
            &mut harness.world,
            player,
            TRIAL,
            TrialGrant::Activity,
            mode,
        );
        harness.settle();

        let guid = granted.unwrap().unwrap();
        let teams = harness.world.get::<Teams>(player).unwrap();
        let preset = &teams.presets[&teams.current];
        assert_eq!(preset.last_current, Some(traveler));
        assert!(!preset.avatars.contains(&guid));
    }

    #[test]
    fn leading_with_a_dungeon_lent_trial_keeps_the_preset_lead_for_the_recall() {
        let mut harness = Harness::spawned();
        let traveler = born(&mut harness);
        let player = harness.player;
        let mut lend = |trial_id| {
            let mode = GrantMode::Force;
            let lent = grant(&mut harness.world, player, trial_id, LENT, mode);

            lent.unwrap().unwrap()
        };

        let first = lend(TRIAL);
        let second = lend(LUMINE_TRIAL);
        set_entry_team(&mut harness.world, player, &[first, second]);
        harness.set_now(NOW.saturating_add(std::time::Duration::from_secs(5)));

        change_avatar(&mut harness.world, player, second, |_| true).unwrap();
        let teams = harness.world.get::<Teams>(player).unwrap();
        let lead = teams.presets[&teams.current].last_current;
        let led = harness.world.get::<ActiveTeam>(player).unwrap().current;

        assert_eq!(lead, Some(traveler));
        assert_eq!(Some(led), by_guid(&harness.world, player, second));
    }

    #[test]
    fn an_avatar_another_trial_holds_is_taken_but_the_same_lending_is_not() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        granted(&mut harness);
        let player = harness.player;
        let lent = grant(
            &mut harness.world,
            player,
            LUMINE_TRIAL,
            LENT,
            GrantMode::Force,
        );
        lent.unwrap().unwrap();

        let world = &harness.world;
        assert!(taken_by_another(world, player, TRIAL, LENT));
        assert!(!taken_by_another(world, player, LUMINE_TRIAL, LENT));
        assert!(taken_by_another(world, player, LUMINE_TRIAL, GRANT));
        assert!(!taken_by_another(world, player, AETHER_TRIAL, LENT));
        assert!(!taken_by_another(world, player, TrialId(42), LENT));
    }

    #[test]
    fn remove_by_grant_takes_every_trial_of_that_quest_and_no_other() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let player = harness.player;
        let first = GRANT;
        let other = OTHER_GRANT;
        grant(&mut harness.world, player, TRIAL, first, GrantMode::Compare)
            .unwrap()
            .unwrap();
        grant(
            &mut harness.world,
            player,
            LUMINE_TRIAL,
            first,
            GrantMode::Compare,
        )
        .unwrap()
        .unwrap();
        let kept = grant(
            &mut harness.world,
            player,
            AETHER_TRIAL,
            other,
            GrantMode::Compare,
        )
        .unwrap()
        .unwrap();
        harness.settle();
        harness.sent();

        let removed = remove_by_grant(&mut harness.world, player, first, DelNotify::Skip);
        harness.settle();

        assert_eq!(removed, 2);
        let left: Vec<Guid> = trial_avatars(&harness.world, player)
            .into_iter()
            .map(|(guid, _)| guid)
            .collect();
        assert_eq!(left, [kept]);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_trial_depot_naming_its_avatar_takes_the_traveler_s_current_depot() {
        let mut harness = Harness::spawned();
        let traveler = born(&mut harness);
        let player = harness.player;
        let formal = crate::avatar::by_guid(&harness.world, player, traveler).unwrap();
        let mut depots = harness.world.get_mut::<AvatarDepots>(formal).unwrap();
        depots.current = AETHER_WIND_DEPOT;
        let quest = GRANT;

        let guid = grant(
            &mut harness.world,
            player,
            TRAVELER_DEPOT_TRIAL,
            quest,
            GrantMode::Compare,
        )
        .unwrap()
        .unwrap();

        let avatar = by_guid(&harness.world, player, guid).unwrap();
        let depots = harness.world.get::<AvatarDepots>(avatar).unwrap();
        assert_eq!(depots.current, AETHER_WIND_DEPOT);
    }

    /// 7.3's `10040` lends the Traveler with depot 3, which is no depot id.
    #[test]
    fn a_small_trial_depot_is_the_nth_of_the_traveler_s_own() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let player = harness.player;

        let guid = grant(
            &mut harness.world,
            player,
            TRAVELER_ELEMENT_TRIAL,
            GRANT,
            GrantMode::Compare,
        )
        .unwrap()
        .unwrap();

        let avatar = by_guid(&harness.world, player, guid).unwrap();
        let depots = harness.world.get::<AvatarDepots>(avatar).unwrap();
        assert_eq!(depots.current, AETHER_WIND_DEPOT);
    }

    #[test]
    fn a_dynamic_trial_level_follows_the_world_level() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let player = harness.player;
        set_prop(&mut harness.world, player, PlayerProp::WorldLevel, 1);
        let quest = GRANT;

        let guid = grant(
            &mut harness.world,
            player,
            AETHER_TRIAL,
            quest,
            GrantMode::Compare,
        )
        .unwrap()
        .unwrap();

        let avatar = by_guid(&harness.world, player, guid).unwrap();
        let core = harness.world.get::<AvatarCore>(avatar).unwrap();
        assert_eq!(core.level, adjusted_level(5, 26, [-15, 15, 60]));
        assert_eq!(core.level, 14);
    }

    #[test]
    fn a_saved_trial_avatar_is_rebuilt_on_load_with_fresh_gear() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let (guid, avatar) = granted(&mut harness);
        let weapon = harness
            .world
            .get::<Equipment>(avatar)
            .unwrap()
            .weapon
            .unwrap();
        let weapon = harness.world.get::<ObjectGuid>(weapon).unwrap().0;
        let envelope = harness.snapshot();

        let bin = AvatarCompBin::decode(&envelope.components[AVATARS.tag].data).unwrap();
        assert_eq!(bin.avatars.len(), 1);
        assert_eq!(bin.trials.len(), 1);
        assert_eq!(
            (bin.trials[0].guid, bin.trials[0].trial_id),
            (guid.0, TRIAL.0)
        );
        let restored = Harness::restored(&envelope, NOW, false);
        let world = &restored.world;
        let player = restored.player;
        let avatar = by_guid(world, player, guid).unwrap();
        let trial = world.get::<TrialAvatar>(avatar).unwrap();
        assert_eq!(trial.grant, GRANT);
        assert_eq!(world.get::<AvatarCore>(avatar).unwrap().level, 25);
        let rebuilt = world.get::<Equipment>(avatar).unwrap().weapon.unwrap();
        assert_ne!(world.get::<ObjectGuid>(rebuilt).unwrap().0, weapon);
        let team = world.get::<ActiveTeam>(player).unwrap();
        assert_eq!(team.avatars.last(), Some(&avatar));
        let teams = world.get::<Teams>(player).unwrap();
        assert!(
            teams
                .presets
                .values()
                .all(|preset| preset.last_current != Some(guid))
        );
    }

    #[test]
    fn an_activity_trial_avatar_records_reason_13_and_is_never_saved() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let player = harness.player;
        let mode = GrantMode::Force;
        let lent = grant(
            &mut harness.world,
            player,
            TRIAL,
            TrialGrant::Activity,
            mode,
        );
        let guid = lent.unwrap().unwrap();
        harness.settle();

        let avatar = by_guid(&harness.world, player, guid).unwrap();
        let info = avatar_info(&harness.world, avatar).unwrap();
        let record = info.trial_avatar_info.unwrap().grant_record.unwrap();
        assert_eq!((record.grant_reason, record.from_parent_quest_id), (13, 0));
        let envelope = harness.snapshot();
        let bin = AvatarCompBin::decode(&envelope.components[AVATARS.tag].data).unwrap();
        assert!(bin.trials.is_empty());
    }

    #[test]
    fn a_mist_trial_grant_is_reason_4_and_never_saved() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let player = harness.player;
        let mode = GrantMode::Force;
        let lent = grant(
            &mut harness.world,
            player,
            TRIAL,
            TrialGrant::MistTrial,
            mode,
        );
        let guid = lent.unwrap().unwrap();
        harness.settle();

        let avatar = by_guid(&harness.world, player, guid).unwrap();
        let info = avatar_info(&harness.world, avatar).unwrap();
        let record = info.trial_avatar_info.unwrap().grant_record.unwrap();
        assert_eq!((record.grant_reason, record.from_parent_quest_id), (4, 0));
        let envelope = harness.snapshot();
        let bin = AvatarCompBin::decode(&envelope.components[AVATARS.tag].data).unwrap();
        assert!(bin.trials.is_empty());
    }

    #[test]
    fn a_role_combat_grant_claims_no_reason_and_is_never_saved() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let player = harness.player;
        let mode = GrantMode::Force;
        let lent = grant(
            &mut harness.world,
            player,
            TRIAL,
            TrialGrant::RoleCombat,
            mode,
        );
        let guid = lent.unwrap().unwrap();
        harness.settle();

        let avatar = by_guid(&harness.world, player, guid).unwrap();
        let info = avatar_info(&harness.world, avatar).unwrap();
        let record = info.trial_avatar_info.unwrap().grant_record.unwrap();
        assert_eq!((record.grant_reason, record.from_parent_quest_id), (0, 0));
        let envelope = harness.snapshot();
        let bin = AvatarCompBin::decode(&envelope.components[AVATARS.tag].data).unwrap();
        assert!(bin.trials.is_empty());
    }

    #[test]
    fn a_vintage_hunting_grant_claims_reason_12_and_is_never_saved() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let player = harness.player;
        let lending = TrialGrant::VintageHunting;
        let lent = grant(&mut harness.world, player, TRIAL, lending, GrantMode::Force);
        let guid = lent.unwrap().unwrap();
        harness.settle();

        let avatar = by_guid(&harness.world, player, guid).unwrap();
        let info = avatar_info(&harness.world, avatar).unwrap();
        let record = info.trial_avatar_info.unwrap().grant_record.unwrap();
        assert_eq!((record.grant_reason, record.from_parent_quest_id), (12, 0));
        let envelope = harness.snapshot();
        let bin = AvatarCompBin::decode(&envelope.components[AVATARS.tag].data).unwrap();
        assert!(bin.trials.is_empty());
    }

    #[test]
    fn a_previewed_trial_avatar_is_described_as_lent_but_never_lent() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        harness.sent();
        let player = harness.player;
        let lending = TrialGrant::RoleCombat;

        let info = preview(&mut harness.world, player, TRIAL, lending).unwrap();
        let unknown = preview(&mut harness.world, player, TrialId(42), lending);
        harness.settle();

        assert_eq!(info.avatar_id, OTHER_AVATAR.0);
        let trial = info.trial_avatar_info.unwrap();
        assert_eq!(trial.trial_avatar_id, TRIAL.0);
        let gear: Vec<u32> = trial
            .trial_equip_list
            .iter()
            .map(|item| item.item_id)
            .collect();
        assert_eq!(gear, [RELIC.0, DULL_BLADE.0]);
        assert_eq!(unknown, None);
        let index = harness.world.resource::<GuidIndex>();
        let mut guids = info.equip_guid_list.iter().chain([&info.guid]);
        assert!(guids.all(|guid| index.get(Guid(*guid)).is_none()));
        assert!(trial_avatars(&harness.world, player).is_empty());
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_trial_avatar_activity_grant_is_reason_2_and_never_saved() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let player = harness.player;
        let grant_reason = TrialGrant::TrialAvatarActivity;
        let lent = grant(
            &mut harness.world,
            player,
            TRIAL,
            grant_reason,
            GrantMode::Force,
        );
        let guid = lent.unwrap().unwrap();
        harness.settle();

        let avatar = by_guid(&harness.world, player, guid).unwrap();
        let info = avatar_info(&harness.world, avatar).unwrap();
        let record = info.trial_avatar_info.unwrap().grant_record.unwrap();
        assert_eq!((record.grant_reason, record.from_parent_quest_id), (2, 0));
        let envelope = harness.snapshot();
        let bin = AvatarCompBin::decode(&envelope.components[AVATARS.tag].data).unwrap();
        assert!(bin.trials.is_empty());
    }

    #[test]
    fn an_element_trial_grant_is_reason_3_and_never_saved() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let player = harness.player;
        let grant_reason = TrialGrant::ElementTrial;
        let lent = grant(
            &mut harness.world,
            player,
            TRIAL,
            grant_reason,
            GrantMode::Force,
        );
        let guid = lent.unwrap().unwrap();
        harness.settle();

        let avatar = by_guid(&harness.world, player, guid).unwrap();
        let info = avatar_info(&harness.world, avatar).unwrap();
        let record = info.trial_avatar_info.unwrap().grant_record.unwrap();
        assert_eq!((record.grant_reason, record.from_parent_quest_id), (3, 0));
        let envelope = harness.snapshot();
        let bin = AvatarCompBin::decode(&envelope.components[AVATARS.tag].data).unwrap();
        assert!(bin.trials.is_empty());
    }

    #[test]
    fn a_saved_trial_the_pack_lacks_is_dropped_on_load() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let (guid, avatar) = granted(&mut harness);
        let missing = TrialAvatar { trial_id: TrialId(42), grant: GRANT };
        harness.world.entity_mut(avatar).insert(missing);
        let envelope = harness.snapshot();

        let restored = Harness::restored(&envelope, NOW, false);
        assert!(trial_avatars(&restored.world, restored.player).is_empty());
        let index = restored.world.resource::<GuidIndex>();
        assert_eq!(index.get(guid), None);
    }

    #[test]
    fn a_saved_trial_avatar_activity_grant_is_dropped_on_load() {
        let mut harness = Harness::spawned();
        born(&mut harness);
        let (guid, _) = granted(&mut harness);
        let mut envelope = harness.snapshot();
        let blob = envelope.components.get_mut(AVATARS.tag).unwrap();
        let mut bin = AvatarCompBin::decode(&blob.data[..]).unwrap();
        bin.trials[0].grant_reason = TrialGrant::BY_TRIAL_AVATAR_ACTIVITY;
        blob.data = bin.encode_to_vec().into();

        let restored = Harness::restored(&envelope, NOW, false);

        assert!(trial_avatars(&restored.world, restored.player).is_empty());
        let index = restored.world.resource::<GuidIndex>();
        assert_eq!(index.get(guid), None);
    }

    #[test]
    fn an_obtained_formal_avatar_is_not_a_trial_one() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        let outcome = obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            reason,
            AddNotify::Skip,
        );
        let ObtainOutcome::Created { guid } = outcome else {
            panic!("no avatar: {outcome:?}");
        };

        assert!(trial_avatars(&harness.world, player).is_empty());
        assert_eq!(by_guid(&harness.world, player, guid), None);
        assert_eq!(Guid::new(UID, 1), guid);
    }

    #[test]
    fn the_7_2_story_trials_are_granted_with_their_gear() {
        let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
            return;
        };

        let config = ResourcesConfig { path: pack.into() };
        let data = ResourcePack::load(&config, &Area::ALL).unwrap();
        let envelope = SaveEnvelope::default();
        let mut harness = Harness::restored_on(data, &envelope, NOW, true);
        let player = harness.player;
        let trials = [
            (1, 10000021),
            (2, 10000015),
            (3, 10000006),
            (5, 10000022),
            (11, 10000016),
        ];

        for (trial, avatar_id) in trials {
            let quest = GRANT;
            let guid = grant(
                &mut harness.world,
                player,
                TrialId(trial),
                quest,
                GrantMode::Compare,
            );
            let guid = guid.unwrap_or_else(|retcode| panic!("trial {trial}: {retcode:?}"));
            let guid = guid.expect("no formal avatar to weigh");
            harness.settle();

            let world = &harness.world;
            let avatar = by_guid(world, player, guid).unwrap();
            assert_eq!(avatar_id_of(world, avatar), Some(AvatarId(avatar_id)));
            let equipment = world.get::<Equipment>(avatar).unwrap();
            assert!(equipment.weapon.is_some(), "trial {trial}");
            assert!(remove(
                &mut harness.world,
                player,
                TrialId(trial),
                DelNotify::Send
            ));
            harness.settle();
        }

        assert!(trial_avatars(&harness.world, player).is_empty());
    }
}
