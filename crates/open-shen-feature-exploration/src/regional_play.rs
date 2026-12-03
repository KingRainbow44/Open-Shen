//! Regional plays, the play half of official `PlayerRegionalPlayComp`: scene plays and their vars.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_player_core::item::claim_use_op;
use open_shen_proto::game::{RegionalPlayInfoNotify, RegionalPlayVar as VarProto};
use open_shen_resources::{
    ItemUse, ItemUseOp, RegionalPlayConfig, RegionalPlayType, RegionalPlayVarType,
};
use open_shen_types::SceneId;
use tracing::{debug, warn};

use crate::events::OfferingLevelChanged;
use crate::{death_zone, death_zone_play, michiae_play, offering, send_to};

/// Official `getDarkPressureAccumulateMaxLimit`; both slots hold 100 in 3.4 and 7.2.
pub const DARK_PRESSURE_MAX: &str = "CONST_VALUE_MICHIAE_MATSURI_ACTIVITY_DARK_PRESURE_MAX_PARAMS";

/// Slot 0 taken as the erosion cap, our pick after the death zone's 100/10 pair.
pub const DIRTY_WATER_PARAM: &str = "CONST_VALUE_DIRTY_WATER_PARAM";

/// No 7.2 table holds it; the client's fatigue abilities treat 100 as full.
const MOON_FATIGUE_MAX: f32 = 100.0;

/// The light stone's energy cap while it sits on the action panel, read from feature-widget.
#[derive(Resource, Clone, Copy)]
pub struct LightStoneLimit(pub fn(&World, Entity) -> Option<f32>);

/// Official `WidgetLightStone::getLightStoneLevel`, read from feature-widget.
#[derive(Resource, Clone, Copy)]
pub struct LightStoneLevel(pub fn(&World, Entity) -> u32);

/// What the plays tell the rest of the server, filled by the seam; without it nothing goes out.
#[derive(Resource, Clone, Copy)]
pub struct RegionalPlayHooks {
    /// Official `RegionalPlayStatusChangeEvent`, heard at once as official's observers hear it.
    pub status: fn(&mut World, Entity, PlayStatus),
    /// Official `setServerGlobalValue` on the player's team entity.
    pub team_value: fn(&mut World, Entity, &str, f32),
}

/// Official `RegionalPlayStatusChangeEvent`; `is_last` compares the play with the last one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayStatus {
    pub play_type: RegionalPlayType,
    pub enabled: bool,
    pub in_region: bool,
    pub is_last: bool,
}

/// The plays a player holds, each with its dark pressure level, and the var values.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct RegionalPlays {
    pub(crate) plays: BTreeMap<String, u32>,
    pub(crate) vars: BTreeMap<RegionalPlayVarType, f32>,
    /// Official `mp_var_map_`: a guest's vars while in another player's world.
    pub(crate) guest_vars: BTreeMap<RegionalPlayVarType, f32>,
    /// Saved var ids this build has no type for, written back as read, as official keeps any id.
    pub(crate) unknown_vars: BTreeMap<u32, f32>,
    pub(crate) last_play: Option<String>,
}

/// A play's ability groups a scene change puts on or takes off, for the seam to apply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayGroups {
    pub holder: GroupHolder,
    pub names: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupHolder {
    Team,
    /// Official `addNoneFilterAbilityGroup`: every avatar of the player.
    Avatars,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VarRefused {
    /// No held play owns the var.
    NoPlay,
    /// Official `isVarCanBeModified`: the light stone's energy needs it on the action panel.
    Locked,
    /// The play's minimum is not below its maximum.
    NoRange,
    Zero,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LevelRefused {
    NotMichiae,
    NoErosionArea,
}

/// Official `onEnterScene`: the bound play starts unless held, through `attach` before any notify.
pub fn enter_scene(
    world: &mut World,
    player: Entity,
    scene: SceneId,
    attach: impl FnOnce(&mut World, PlayGroups),
) {
    let data = world.resource::<GameData>().0.clone();
    let Some(play) = data.exploration().regional_plays.of_scene(scene) else {
        return;
    };
    if is_held(world, player, play) {
        return;
    }

    enable(world, player, play, true, attach);
    send_info(world, player, play);
}

/// Official `enable` up to its notify: the owner's vars start at their `initValue`.
pub(crate) fn enable(
    world: &mut World,
    player: Entity,
    play: &RegionalPlayConfig,
    in_region: bool,
    attach: impl FnOnce(&mut World, PlayGroups),
) {
    let own_world = in_own_world(world, player);
    let mut plays = world
        .get::<RegionalPlays>(player)
        .cloned()
        .unwrap_or_default();
    if own_world {
        for row in &play.var_list {
            plays.vars.entry(row.var_type).or_insert(row.init_value);
        }
    }
    plays.plays.insert(play.name.clone(), 0);
    if in_region {
        plays.last_play = Some(play.name.clone());
    }
    world.entity_mut(player).insert(plays);

    if let Some(groups) = play_groups(play) {
        attach(world, groups);
    }
    update_play_status_sgv(world, player, play, in_region);
    if !own_world {
        reset_guest_vars(world, player, play);
    }
    if play.play_type == RegionalPlayType::LightStone {
        update_light_stone_sgvs(world, player, play);
    }
    report_status(world, player, play, in_region);
}

/// Official `disable` of one play, as a polygon change ends it.
pub(crate) fn disable(
    world: &mut World,
    player: Entity,
    play: &RegionalPlayConfig,
    detach: impl FnOnce(&mut World, PlayGroups),
) {
    if let Some(mut plays) = world.get_mut::<RegionalPlays>(player) {
        plays.plays.remove(&play.name);
    }
    report_status(world, player, play, false);

    if let Some(groups) = play_groups(play) {
        detach(world, groups);
    }
    send_info(world, player, play);
}

/// Official `onIsInRegionChange` of a held play: an entry into the region makes it the last.
pub(crate) fn region_changed(
    world: &mut World,
    player: Entity,
    play: &RegionalPlayConfig,
    in_region: bool,
) {
    update_play_status_sgv(world, player, play, in_region);

    let mut plays = world.get_mut::<RegionalPlays>(player);
    if let Some(plays) = plays.as_mut().filter(|_| in_region) {
        plays.last_play = Some(play.name.clone());
    }

    report_status(world, player, play, in_region);
}

/// Official's status event carries the play's `is_in_region_`, which a disable leaves as it was.
fn report_status(world: &mut World, player: Entity, play: &RegionalPlayConfig, in_region: bool) {
    let Some(hooks) = world.get_resource::<RegionalPlayHooks>().copied() else {
        return;
    };
    let plays = world.get::<RegionalPlays>(player);
    let status = PlayStatus {
        play_type: play.play_type,
        enabled: plays.is_some_and(|plays| plays.plays.contains_key(&play.name)),
        in_region,
        is_last: plays.is_some_and(|plays| plays.last_play.as_ref() == Some(&play.name)),
    };

    (hooks.status)(world, player, status);
}

pub(crate) fn is_held(world: &World, player: Entity, play: &RegionalPlayConfig) -> bool {
    let plays = world.get::<RegionalPlays>(player);
    plays.is_some_and(|plays| plays.plays.contains_key(&play.name))
}

/// Writes a var as official's plays do internally: no range check and no notify.
pub(crate) fn store_var(world: &mut World, player: Entity, var: RegionalPlayVarType, value: f32) {
    let own_world = in_own_world(world, player);
    let Some(mut plays) = world.get_mut::<RegionalPlays>(player) else {
        return;
    };

    let vars = match own_world {
        true => &mut plays.vars,
        false => &mut plays.guest_vars,
    };
    vars.insert(var, value);
}

pub(crate) fn send_info(world: &mut World, player: Entity, play: &RegionalPlayConfig) {
    let notify = info_notify(world, player, play);
    send_to(world, player, notify);
}

/// Official `onLeaveScene`: every held play ends, each through `detach` before its notify.
pub fn leave_scene(
    world: &mut World,
    player: Entity,
    mut detach: impl FnMut(&mut World, PlayGroups),
) {
    let plays = world.get::<RegionalPlays>(player);
    if plays.is_none_or(|plays| plays.plays.is_empty()) {
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    let held = world
        .get_mut::<RegionalPlays>(player)
        .map(|mut plays| std::mem::take(&mut plays.plays));
    let outside = world.get::<death_zone_play::Outside>(player).is_some();
    world
        .entity_mut(player)
        .remove::<death_zone_play::Outside>();

    for name in held.unwrap_or_default().keys() {
        let Some(play) = data.exploration().regional_plays.get(name) else {
            continue;
        };
        let in_region = !(outside && play.play_type == RegionalPlayType::DeathZone);
        report_status(world, player, play, in_region);
        if let Some(groups) = play_groups(play) {
            detach(world, groups);
        }
        let notify = info_notify(world, player, play);
        send_to(world, player, notify);
    }
}

/// Official `onTimer` of each held play but the death zone's, which `death_zone_play` runs.
pub fn on_timer(world: &mut World, player: Entity) {
    let data = world.resource::<GameData>().0.clone();
    let held = held_plays(world, player);
    let plays = held
        .iter()
        .filter_map(|name| data.exploration().regional_plays.get(name));

    for play in plays.filter(|play| play.play_type != RegionalPlayType::DeathZone) {
        if play.play_type == RegionalPlayType::MichiaeMatsuri {
            michiae_play::tick(world, player, play);
        }
        send_info(world, player, play);
    }
}

/// The held plays' offering levelup observers: Michiae's own offering, the light stone's any.
pub(crate) fn on_offering_level_changed(world: &mut World, event: &OfferingLevelChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let held = held_plays(world, player);
    let plays = held
        .iter()
        .filter_map(|name| data.exploration().regional_plays.get(name));

    for play in plays {
        match play.play_type {
            RegionalPlayType::MichiaeMatsuri if play.offering_id == event.offering_id => {
                michiae_play::offering_levelup(world, player, play);
            }
            RegionalPlayType::LightStone => update_light_stone_sgvs(world, player, play),
            _ => {}
        }
    }
}

/// Official `WidgetLightStone` slot change: whether the last held play is the light stone's.
pub fn light_stone_slot_changed(world: &mut World, player: Entity, slotted: bool) -> bool {
    let data = world.resource::<GameData>().0.clone();
    let last = world
        .get::<RegionalPlays>(player)
        .and_then(RegionalPlays::last_held);
    let play = last.and_then(|name| data.exploration().regional_plays.get(&name));
    let Some(play) = play.filter(|play| play.play_type == RegionalPlayType::LightStone) else {
        return false;
    };

    if slotted {
        update_light_stone_sgvs(world, player, play);
    }
    true
}

/// Official `checkUpdateRelatedTeamEntitySgv`: energy and level, while held and on the panel.
fn update_light_stone_sgvs(world: &mut World, player: Entity, play: &RegionalPlayConfig) {
    if !is_held(world, player, play) || light_stone_limit(world, player).is_none() {
        return;
    }

    let energy = var_value(world, player, RegionalPlayVarType::LightStoneEnergy);
    let level = world.get_resource::<LightStoneLevel>().copied();
    let level = level.map_or(0, |read| (read.0)(world, player));
    set_team_value(world, player, &play.sgvs.energy, energy);
    set_team_value(world, player, &play.sgvs.level, level as f32);
}

/// Official `updatePlayStatusSgv`: 1 in the region, 0 out, for a play naming the SGV.
fn update_play_status_sgv(
    world: &mut World,
    player: Entity,
    play: &RegionalPlayConfig,
    in_region: bool,
) {
    let value = match in_region {
        true => 1.0,
        false => 0.0,
    };
    set_team_value(world, player, &play.sgvs.play_status, value);
}

/// Official `setServerGlobalValue` on the team; an empty name sets nothing.
pub(crate) fn set_team_value(world: &mut World, player: Entity, name: &str, value: f32) {
    if name.is_empty() {
        return;
    }
    let Some(hooks) = world.get_resource::<RegionalPlayHooks>().copied() else {
        return;
    };

    (hooks.team_value)(world, player, name, value);
}

fn held_plays(world: &World, player: Entity) -> Vec<String> {
    let plays = world.get::<RegionalPlays>(player);
    plays.map_or_else(Vec::new, |plays| plays.plays.keys().cloned().collect())
}

/// Official `getLastPlayType`: the last play's type even once it ended, 0 without one.
pub fn last_play_type(world: &World, player: Entity) -> u32 {
    let last = world
        .get::<RegionalPlays>(player)
        .and_then(|plays| plays.last_play.clone());
    let data = &world.resource::<GameData>().0;
    let play = last.and_then(|name| data.exploration().regional_plays.get(&name));

    play.map_or(0, |play| wire_type(play.play_type))
}

/// Official `getVarValue`: 0 for a var never set.
pub fn var_value(world: &World, player: Entity, var: RegionalPlayVarType) -> f32 {
    let Some(plays) = world.get::<RegionalPlays>(player) else {
        return 0.0;
    };
    let vars = match in_own_world(world, player) {
        true => &plays.vars,
        false => &plays.guest_vars,
    };

    vars.get(&var).copied().unwrap_or(0.0)
}

/// Official `setVarValue`: clamped into the owning play's range, which must be held.
pub fn set_var(
    world: &mut World,
    player: Entity,
    var: RegionalPlayVarType,
    value: f32,
) -> Result<(), VarRefused> {
    let play = write_var(world, player, var, value)?;
    send_info(world, player, &play);

    Ok(())
}

/// `set_var` up to the play's `onVarChanged` SGVs; the notify is the caller's.
pub(crate) fn write_var(
    world: &mut World,
    player: Entity,
    var: RegionalPlayVarType,
    value: f32,
) -> Result<RegionalPlayConfig, VarRefused> {
    let data = world.resource::<GameData>().0.clone();
    let Some((play, _)) = data.exploration().regional_plays.of_var(var) else {
        return Err(VarRefused::NoPlay);
    };
    let plays = world.get::<RegionalPlays>(player);
    if !plays.is_some_and(|plays| plays.plays.contains_key(&play.name)) {
        return Err(VarRefused::NoPlay);
    }
    let light_stone = var == RegionalPlayVarType::LightStoneEnergy;
    if light_stone && light_stone_limit(world, player).is_none() {
        return Err(VarRefused::Locked);
    }
    let max = max_value(world, player, play, var);
    if max <= 0.0 {
        return Err(VarRefused::NoRange);
    }

    let own_world = in_own_world(world, player);
    if let Some(mut plays) = world.get_mut::<RegionalPlays>(player) {
        let vars = match own_world {
            true => &mut plays.vars,
            false => &mut plays.guest_vars,
        };
        vars.insert(var, value.clamp(0.0, max));
    }
    debug!("regional play var {var:?} set to {value} within 0 to {max}");
    on_var_changed(world, player, play, var);

    Ok(play.clone())
}

/// Official `onVarChanged` of the plays with team SGVs.
fn on_var_changed(
    world: &mut World,
    player: Entity,
    play: &RegionalPlayConfig,
    var: RegionalPlayVarType,
) {
    match var {
        RegionalPlayVarType::MichiaeMatsuriDarkPressure => {
            michiae_play::update_dark_pressure_sgv(world, player, play);
        }
        RegionalPlayVarType::MichiaeMatsuriCrystalEnergy => {
            michiae_play::update_crystal_energy_sgv(world, player, play);
        }
        RegionalPlayVarType::LightStoneEnergy => {
            let energy = var_value(world, player, var);
            set_team_value(world, player, &play.sgvs.energy, energy);
        }
        _ => {}
    }
}

/// Official `addVarValue`, or `subVarValue` for a negative amount; 0 is refused.
pub fn add_var(
    world: &mut World,
    player: Entity,
    var: RegionalPlayVarType,
    amount: f32,
) -> Result<(), VarRefused> {
    if amount == 0.0 {
        return Err(VarRefused::Zero);
    }

    let value = var_value(world, player, var) + amount;
    set_var(world, player, var, value)
}

pub(crate) fn claim_item_use(world: &mut World, _: &WorldInit) {
    claim_use_op(world, ItemUseOp::AddRegionalPlayVar);
}

/// Official `ITEM_USE_ADD_REGIONAL_PLAY_VAR` use: the item is already gone, so a bad param logs.
pub(crate) fn on_player_event(world: &mut World, event: &PlayerEvent) {
    let PlayerEventKind::ItemUsed { item, count } = event.kind else {
        return;
    };
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.item().materials.get(item) else {
        return;
    };

    let uses = row.item_use.iter();
    for item_use in uses.filter(|item_use| item_use.use_op == ItemUseOp::AddRegionalPlayVar) {
        let Some((var, amount)) = var_change(item_use, count) else {
            warn!(
                "item {item} names no var and amount: {:?}",
                item_use.use_param
            );
            continue;
        };
        if let Err(refused) = add_var(world, event.player, var, amount) {
            debug!("item {item} added {amount} to no var {var:?}: {refused:?}");
        }
    }
}

/// `["LightStoneEnergy", "1"]`: the var, then the amount each use adds.
fn var_change(item_use: &ItemUse, count: u32) -> Option<(RegionalPlayVarType, f32)> {
    let [name, amount, ..] = &item_use.use_param[..] else {
        return None;
    };
    let var = RegionalPlayVarType::from_name(name)?;
    let amount = amount
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|amount| amount.is_finite())?;
    Some((var, amount * count as f32))
}

/// Official `MichiaeMatsuriRegionalPlay::setDarkPressureLevel` on the player's last play.
pub fn set_dark_pressure_level(
    world: &mut World,
    player: Entity,
    level: u32,
) -> Result<(), LevelRefused> {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.exploration();
    let last = world
        .get::<RegionalPlays>(player)
        .and_then(RegionalPlays::last_held);
    let play = last.and_then(|name| tables.regional_plays.get(&name));
    let Some(play) = play.filter(|play| play.play_type == RegionalPlayType::MichiaeMatsuri) else {
        return Err(LevelRefused::NotMichiae);
    };
    if !tables.michiae_erosion_areas.contains(level) {
        return Err(LevelRefused::NoErosionArea);
    }

    if let Some(mut plays) = world.get_mut::<RegionalPlays>(player) {
        plays.plays.insert(play.name.clone(), level);
    }
    michiae_play::update_dark_pressure_sgv(world, player, play);
    let notify = info_notify(world, player, play);
    send_to(world, player, notify);

    Ok(())
}

impl RegionalPlays {
    /// Official `getLastRegionalPlayPtr`: the last play enabled, while it is still held.
    fn last_held(&self) -> Option<String> {
        let last = self.last_play.as_ref()?;
        self.plays.contains_key(last).then(|| last.clone())
    }
}

/// Official guest `onEnabled`: Michiae's `refreshVarToDefault`, the light stone's own energy.
fn reset_guest_vars(world: &mut World, player: Entity, play: &RegionalPlayConfig) {
    let defaults = match play.play_type {
        RegionalPlayType::MichiaeMatsuri => {
            let crystal = RegionalPlayVarType::MichiaeMatsuriCrystalEnergy;
            let full = max_value(world, player, play, crystal);
            vec![
                (RegionalPlayVarType::MichiaeMatsuriDarkPressure, 0.0),
                (crystal, full),
            ]
        }
        RegionalPlayType::LightStone => {
            let energy = RegionalPlayVarType::LightStoneEnergy;
            let plays = world.get::<RegionalPlays>(player);
            let own = plays.and_then(|plays| plays.vars.get(&energy).copied());
            vec![(energy, own.unwrap_or(0.0))]
        }
        RegionalPlayType::DeathZone
        | RegionalPlayType::DirtyWater
        | RegionalPlayType::MoonFatigue => Vec::new(),
    };

    for (var, value) in defaults {
        if let Err(refused) = set_var(world, player, var, value) {
            debug!("guest var {var:?} not reset: {refused:?}");
        }
    }
}

/// `None` without the resource or with the light stone off the action panel.
fn light_stone_limit(world: &World, player: Entity) -> Option<f32> {
    let read = world.get_resource::<LightStoneLimit>()?;
    (read.0)(world, player)
}

/// Official `getMaxVarValue`; the minimum is 0 for every play.
pub(crate) fn max_value(
    world: &World,
    player: Entity,
    play: &RegionalPlayConfig,
    var: RegionalPlayVarType,
) -> f32 {
    let data = world.resource::<GameData>().0.clone();
    match var {
        RegionalPlayVarType::MichiaeMatsuriDarkPressure => {
            let limit = data.item().const_values.u32_at(DARK_PRESSURE_MAX, 0);
            limit.unwrap_or(0) as f32
        }
        RegionalPlayVarType::MichiaeMatsuriCrystalEnergy => {
            let level = offering::level(world, player, play.offering_id);
            let row = data.exploration().michiae_anti_erosions.get(level);
            row.map_or(0.0, |row| row.crystal_energy_max_limit)
        }
        RegionalPlayVarType::LightStoneEnergy => light_stone_limit(world, player).unwrap_or(0.0),
        RegionalPlayVarType::DeathZoneBaseErosion | RegionalPlayVarType::DeathZoneExtraErosion => {
            let limit = data
                .item()
                .const_values
                .u32_at(death_zone::EROSION_LIMIT, 0);
            let base = var_value(world, player, RegionalPlayVarType::DeathZoneBaseErosion);
            death_zone::erosion_var_max(var.id(), base, limit.unwrap_or(0) as f32)
        }
        RegionalPlayVarType::DirtyWaterErosion => {
            let limit = data.item().const_values.u32_at(DIRTY_WATER_PARAM, 0);
            limit.unwrap_or(0) as f32
        }
        RegionalPlayVarType::MoonFatigueValue => MOON_FATIGUE_MAX,
    }
}

/// Official `enable` and `disable`: `isTeam` groups go on the team, the rest on every avatar.
fn play_groups(play: &RegionalPlayConfig) -> Option<PlayGroups> {
    if play.ability_group_name_list.is_empty() {
        return None;
    }

    let holder = match play.is_team {
        true => GroupHolder::Team,
        false => GroupHolder::Avatars,
    };
    Some(PlayGroups {
        holder,
        names: play.ability_group_name_list.clone(),
    })
}

fn in_own_world(world: &World, player: Entity) -> bool {
    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);
    uid == Some(world.resource::<WorldOwner>().uid)
}

/// Official `getBaseVarValue`: only Michiae's dark pressure has a base, the rest read 0.
fn base_value(
    world: &World,
    player: Entity,
    play: &RegionalPlayConfig,
    var: RegionalPlayVarType,
) -> f32 {
    match var {
        RegionalPlayVarType::MichiaeMatsuriDarkPressure => {
            michiae_play::base_dark_pressure(world, player, play)
        }
        _ => 0.0,
    }
}

/// Official `sendRegionalPlayInfoNotify` and `fillVarList`.
fn info_notify(world: &World, player: Entity, play: &RegionalPlayConfig) -> RegionalPlayInfoNotify {
    let plays = world.get::<RegionalPlays>(player);
    let is_enabled = plays.is_some_and(|plays| plays.plays.contains_key(&play.name));
    let outside = play.play_type == RegionalPlayType::DeathZone
        && world.get::<death_zone_play::Outside>(player).is_some();
    let var = |row: &open_shen_resources::RegionalPlayVar| VarProto {
        r#type: row.var_type.id(),
        base_value: base_value(world, player, play, row.var_type),
        value: var_value(world, player, row.var_type),
        max_value: max_value(world, player, play, row.var_type),
        ..VarProto::default()
    };

    RegionalPlayInfoNotify {
        var_list: play.var_list.iter().map(var).collect(),
        play_name: play.name.clone(),
        is_enabled,
        is_in_region: is_enabled && !outside,
        play_type: wire_type(play.play_type),
        ..RegionalPlayInfoNotify::default()
    }
}

/// The type official's play constructors pass, the first var id of the play.
const fn wire_type(play_type: RegionalPlayType) -> u32 {
    let first = match play_type {
        RegionalPlayType::MichiaeMatsuri => RegionalPlayVarType::MichiaeMatsuriDarkPressure,
        RegionalPlayType::LightStone => RegionalPlayVarType::LightStoneEnergy,
        RegionalPlayType::DeathZone => RegionalPlayVarType::DeathZoneBaseErosion,
        RegionalPlayType::DirtyWater => RegionalPlayVarType::DirtyWaterErosion,
        RegionalPlayType::MoonFatigue => RegionalPlayVarType::MoonFatigueValue,
    };
    first.id()
}

#[cfg(test)]
mod tests {
    use open_shen_types::Uid;

    use super::*;
    use crate::testing::{
        CRYSTAL_DRAIN_ITEM, Harness, LIGHT_STONE_ENERGY_ITEM, LIGHT_STONE_ENERGY_SGV,
        LIGHT_STONE_LEVEL_SGV, LIGHT_STONE_SCENE, MICHIAE_OFFERING, MICHIAE_SCENE,
        MOON_FATIGUE_ITEM, NO_AMOUNT_ITEM, UID, UNKNOWN_VAR_ITEM,
    };

    const DARK_PRESSURE: RegionalPlayVarType = RegionalPlayVarType::MichiaeMatsuriDarkPressure;
    const CRYSTAL: RegionalPlayVarType = RegionalPlayVarType::MichiaeMatsuriCrystalEnergy;
    const ENERGY: RegionalPlayVarType = RegionalPlayVarType::LightStoneEnergy;
    const DIRTY_WATER: RegionalPlayVarType = RegionalPlayVarType::DirtyWaterErosion;
    const MOON_FATIGUE: RegionalPlayVarType = RegionalPlayVarType::MoonFatigueValue;
    const BASE_EROSION: RegionalPlayVarType = RegionalPlayVarType::DeathZoneBaseErosion;
    const EXTRA_EROSION: RegionalPlayVarType = RegionalPlayVarType::DeathZoneExtraErosion;

    fn enter_as(world: &mut World, player: Entity, scene: SceneId) -> Option<PlayGroups> {
        let mut attached = None;
        enter_scene(world, player, scene, |_, groups| attached = Some(groups));
        attached
    }

    fn enter(harness: &mut Harness, scene: SceneId) -> Option<PlayGroups> {
        enter_as(&mut harness.world, harness.player, scene)
    }

    fn leave(world: &mut World, player: Entity) -> Vec<PlayGroups> {
        let mut detached = Vec::new();
        leave_scene(world, player, |_, groups| detached.push(groups));
        detached
    }

    fn var_list(notify: &RegionalPlayInfoNotify) -> Vec<(u32, f32)> {
        let vars = notify.var_list.iter();
        vars.map(|var| (var.r#type, var.value)).collect()
    }

    fn groups(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn entering_the_bound_scene_starts_its_play_with_its_ability_group() {
        let mut harness = Harness::new();

        let groups_on = enter(&mut harness, MICHIAE_SCENE);
        harness.sent();
        let groups_off = leave(&mut harness.world, harness.player);

        let pressure = PlayGroups {
            holder: GroupHolder::Team,
            names: groups(&["DynamicAbility_MichiaeMatsuri_Pressure"]),
        };
        assert_eq!(groups_on, Some(pressure.clone()));
        assert_eq!(groups_off, [pressure]);
        let notifies = harness.sent_of::<RegionalPlayInfoNotify>();
        let [ended] = &notifies[..] else {
            panic!("one notify expected, got {notifies:?}");
        };
        assert!(!ended.is_enabled);
        let held = harness.world.get::<RegionalPlays>(harness.player).unwrap();
        assert!(held.plays.is_empty());
    }

    fn status(play_type: RegionalPlayType, enabled: bool, in_region: bool) -> PlayStatus {
        PlayStatus {
            play_type,
            enabled,
            in_region,
            is_last: true,
        }
    }

    #[test]
    fn entering_and_leaving_a_play_reports_its_status_in_region() {
        let mut harness = Harness::new();
        harness.hear_plays();

        enter(&mut harness, MICHIAE_SCENE);
        leave(&mut harness.world, harness.player);

        let michiae = RegionalPlayType::MichiaeMatsuri;
        assert_eq!(
            harness.heard_statuses(),
            [status(michiae, true, true), status(michiae, false, true)]
        );
    }

    #[test]
    fn the_last_play_type_outlives_the_play_and_is_0_before_any() {
        let mut harness = Harness::new();

        let before = last_play_type(&harness.world, harness.player);
        enter(&mut harness, LIGHT_STONE_SCENE);
        leave(&mut harness.world, harness.player);

        assert_eq!(before, 0);
        assert_eq!(last_play_type(&harness.world, harness.player), 2600);
    }

    /// Hearing the plays, with a level 2 light stone on the action panel.
    fn slot_light_stone(harness: &mut Harness) {
        harness.hear_plays();
        harness
            .world
            .insert_resource(LightStoneLimit(|_, _| Some(5.0)));
        harness.world.insert_resource(LightStoneLevel(|_, _| 2));
    }

    fn sgv(name: &str, value: f32) -> (String, f32) {
        (name.to_owned(), value)
    }

    #[test]
    fn a_slotted_light_stone_sets_its_sgvs_as_its_play_starts_and_its_energy_on_a_change() {
        let mut harness = Harness::new();
        slot_light_stone(&mut harness);

        enter(&mut harness, LIGHT_STONE_SCENE);
        let started = harness.take_team_values();
        set_var(&mut harness.world, harness.player, ENERGY, 3.0).unwrap();
        let changed = harness.take_team_values();
        let last = light_stone_slot_changed(&mut harness.world, harness.player, true);

        assert_eq!(
            started,
            [
                sgv(LIGHT_STONE_ENERGY_SGV, 0.0),
                sgv(LIGHT_STONE_LEVEL_SGV, 2.0)
            ]
        );
        assert_eq!(changed, [sgv(LIGHT_STONE_ENERGY_SGV, 3.0)]);
        assert!(last);
        assert_eq!(
            harness.take_team_values(),
            [
                sgv(LIGHT_STONE_ENERGY_SGV, 3.0),
                sgv(LIGHT_STONE_LEVEL_SGV, 2.0)
            ]
        );
    }

    #[test]
    fn the_light_stone_sgvs_wait_for_both_the_panel_and_the_play() {
        let mut harness = Harness::new();
        harness.hear_plays();
        harness.world.insert_resource(LightStoneLimit(|_, _| None));

        let before = light_stone_slot_changed(&mut harness.world, harness.player, true);
        enter(&mut harness, LIGHT_STONE_SCENE);
        let cleared = light_stone_slot_changed(&mut harness.world, harness.player, false);

        assert!(!before);
        assert!(cleared);
        assert!(harness.take_team_values().is_empty());
    }

    #[test]
    fn any_offering_levelling_up_sets_the_light_stone_sgvs_again() {
        let mut harness = Harness::new();
        slot_light_stone(&mut harness);
        enter(&mut harness, LIGHT_STONE_SCENE);
        harness.take_team_values();

        let levelup = OfferingLevelChanged {
            uid: UID,
            offering_id: MICHIAE_OFFERING,
            level: 1,
        };
        on_offering_level_changed(&mut harness.world, &levelup);

        assert_eq!(
            harness.take_team_values(),
            [
                sgv(LIGHT_STONE_ENERGY_SGV, 0.0),
                sgv(LIGHT_STONE_LEVEL_SGV, 2.0)
            ]
        );
    }

    #[test]
    fn each_second_notifies_every_held_play_but_the_death_zone() {
        let mut harness = Harness::new();
        let data = harness.world.resource::<GameData>().0.clone();
        let death_zone = data.exploration().regional_plays.get("DeathZone").unwrap();
        enable(
            &mut harness.world,
            harness.player,
            death_zone,
            true,
            |_, _| {},
        );
        enter(&mut harness, LIGHT_STONE_SCENE);
        harness.sent();

        on_timer(&mut harness.world, harness.player);

        let notifies = harness.sent_of::<RegionalPlayInfoNotify>();
        let names: Vec<_> = notifies
            .iter()
            .map(|notify| notify.play_name.as_str())
            .collect();
        assert_eq!(names, ["LightStone"]);
    }

    #[test]
    fn a_same_scene_reentry_leaves_the_held_play_alone() {
        let mut harness = Harness::new();
        let guest = harness.add_guest(Uid(2));
        enter_as(&mut harness.world, guest, MICHIAE_SCENE);
        add_var(&mut harness.world, guest, DARK_PRESSURE, 5.0).unwrap();
        harness.sent();

        let groups = enter_as(&mut harness.world, guest, MICHIAE_SCENE);

        assert_eq!(groups, None);
        assert!(harness.sent_of::<RegionalPlayInfoNotify>().is_empty());
        assert_eq!(var_value(&harness.world, guest, DARK_PRESSURE), 5.0);
    }

    #[test]
    fn leaving_with_no_play_held_leaves_the_saved_part_unchanged() {
        let mut harness = Harness::new();
        enter(&mut harness, MICHIAE_SCENE);
        leave(&mut harness.world, harness.player);
        harness.world.clear_trackers();

        leave(&mut harness.world, harness.player);

        let plays = harness
            .world
            .entity(harness.player)
            .get_ref::<RegionalPlays>();
        assert!(!plays.unwrap().is_changed());
    }

    #[test]
    fn a_plays_groups_go_on_and_come_off_before_its_notifies() {
        let mut harness = Harness::new();
        let guest = harness.add_guest(Uid(2));
        harness.sent();
        let unsent = |world: &mut World| world.resource_mut::<Outbox>().take().len();
        let mut sent_before = Vec::new();

        let attach = |world: &mut World, _: PlayGroups| sent_before.push(unsent(world));
        enter_scene(&mut harness.world, guest, MICHIAE_SCENE, attach);
        let entered = harness.sent_of::<RegionalPlayInfoNotify>().len();
        let detach = |world: &mut World, _: PlayGroups| sent_before.push(unsent(world));
        leave_scene(&mut harness.world, guest, detach);
        let left = harness.sent_of::<RegionalPlayInfoNotify>().len();

        assert_eq!(sent_before, [0, 0]);
        assert_eq!((entered, left), (3, 1));
    }

    #[test]
    fn a_team_plays_groups_go_on_the_team_and_the_others_on_every_avatar() {
        let play = |is_team| RegionalPlayConfig {
            name: "LightStone".into(),
            play_type: RegionalPlayType::LightStone,
            bind_scene: LIGHT_STONE_SCENE,
            ability_group_name_list: groups(&["DynamicAbility_LightStone_TriggerLine"]),
            is_team,
            var_list: Vec::new(),
            offering_id: 0,
            sgvs: Default::default(),
        };
        let holder = |is_team| play_groups(&play(is_team)).map(|groups| groups.holder);
        let none = RegionalPlayConfig {
            ability_group_name_list: Vec::new(),
            ..play(true)
        };

        assert_eq!(holder(true), Some(GroupHolder::Team));
        assert_eq!(holder(false), Some(GroupHolder::Avatars));
        assert_eq!(play_groups(&none), None);
    }

    #[test]
    fn the_owner_starts_michiae_at_its_init_values_with_one_notify() {
        let mut harness = Harness::new();
        harness.set_offering_level(harness.player, MICHIAE_OFFERING, 3);

        enter(&mut harness, MICHIAE_SCENE);

        let notifies = harness.sent_of::<RegionalPlayInfoNotify>();
        let [notify] = &notifies[..] else {
            panic!("one notify expected, got {notifies:?}");
        };
        assert_eq!(notify.play_name, "MichiaeMatsuri");
        assert_eq!(notify.play_type, 2500);
        assert_eq!(var_list(notify), [(2500, 0.0), (2501, 300.0)]);
    }

    #[test]
    fn the_owner_keeps_its_michiae_vars_from_one_entry_to_the_next() {
        let mut harness = Harness::new();
        enter(&mut harness, MICHIAE_SCENE);
        let (world, player) = (&mut harness.world, harness.player);
        set_var(world, player, DARK_PRESSURE, 40.0).unwrap();
        add_var(world, player, CRYSTAL, -100.0).unwrap();

        leave(&mut harness.world, harness.player);
        enter(&mut harness, MICHIAE_SCENE);

        let (world, player) = (&harness.world, harness.player);
        assert_eq!(var_value(world, player, DARK_PRESSURE), 40.0);
        assert_eq!(var_value(world, player, CRYSTAL), 200.0);
    }

    #[test]
    fn a_var_is_clamped_into_its_plays_range() {
        let mut harness = Harness::new();
        enter(&mut harness, MICHIAE_SCENE);
        let (world, player) = (&mut harness.world, harness.player);

        set_var(world, player, DARK_PRESSURE, 140.0).unwrap();
        let over = var_value(world, player, DARK_PRESSURE);
        add_var(world, player, CRYSTAL, -500.0).unwrap();
        let under = var_value(world, player, CRYSTAL);
        add_var(world, player, CRYSTAL, 100.0).unwrap();

        assert_eq!((over, under), (100.0, 0.0));
        assert_eq!(var_value(world, player, CRYSTAL), 100.0);
        assert_eq!(add_var(world, player, CRYSTAL, 0.0), Err(VarRefused::Zero));
    }

    #[test]
    fn the_death_zone_extra_erosion_tops_out_at_what_the_base_leaves() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);
        let plays = RegionalPlays {
            plays: [("DeathZone".to_owned(), 0)].into(),
            ..RegionalPlays::default()
        };
        world.entity_mut(player).insert(plays);

        set_var(world, player, BASE_EROSION, 140.0).unwrap();
        let over = var_value(world, player, BASE_EROSION);
        set_var(world, player, BASE_EROSION, 40.0).unwrap();
        add_var(world, player, EXTRA_EROSION, 90.0).unwrap();

        assert_eq!(over, 100.0);
        assert_eq!(var_value(world, player, EXTRA_EROSION), 60.0);
    }

    #[test]
    fn a_var_without_its_play_held_or_a_locked_one_is_refused() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);

        let unheld = set_var(world, player, DARK_PRESSURE, 1.0);
        enter_as(world, player, LIGHT_STONE_SCENE);
        let locked = set_var(world, player, ENERGY, 1.0);
        let death_zone = RegionalPlayVarType::DeathZoneExtraErosion;
        let unheld_death_zone = add_var(world, player, death_zone, 1.0);

        assert_eq!(unheld, Err(VarRefused::NoPlay));
        assert_eq!(locked, Err(VarRefused::Locked));
        assert_eq!(unheld_death_zone, Err(VarRefused::NoPlay));
        assert_eq!(var_value(world, player, DARK_PRESSURE), 0.0);
    }

    #[test]
    fn the_newer_plays_store_their_vars_in_range_and_sync_them() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);
        let held = [("DirtyWater".to_owned(), 0), ("MoonFatigue".to_owned(), 0)];
        let plays = RegionalPlays {
            plays: held.into(),
            ..RegionalPlays::default()
        };
        world.entity_mut(player).insert(plays);

        add_var(world, player, DIRTY_WATER, 3.0).unwrap();
        set_var(world, player, MOON_FATIGUE, 140.0).unwrap();
        add_var(world, player, DIRTY_WATER, 120.0).unwrap();

        let notifies = harness.sent_of::<RegionalPlayInfoNotify>();
        let synced = notifies
            .iter()
            .map(|notify| (notify.play_type, var_list(notify)));
        let expected = [
            (4100, vec![(4100, 3.0)]),
            (6700, vec![(6700, 100.0)]),
            (4100, vec![(4100, 100.0)]),
        ];
        assert_eq!(synced.collect::<Vec<_>>(), expected);
    }

    #[test]
    fn the_light_stone_energy_is_locked_until_the_widget_is_slotted() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);
        enter_as(world, player, LIGHT_STONE_SCENE);
        world.insert_resource(LightStoneLimit(|_, _| None));

        let unslotted = set_var(world, player, ENERGY, 1.0);
        world.insert_resource(LightStoneLimit(|_, _| Some(0.0)));
        let level_past_the_array = set_var(world, player, ENERGY, 1.0);

        assert_eq!(unslotted, Err(VarRefused::Locked));
        assert_eq!(level_past_the_array, Err(VarRefused::NoRange));
        assert_eq!(var_value(world, player, ENERGY), 0.0);
    }

    #[test]
    fn the_light_stone_energy_is_clamped_to_the_slotted_limit() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);
        enter_as(world, player, LIGHT_STONE_SCENE);
        world.insert_resource(LightStoneLimit(|_, _| Some(3.0)));

        set_var(world, player, ENERGY, 7.0).unwrap();
        let topped = var_value(world, player, ENERGY);
        add_var(world, player, ENERGY, -1.0).unwrap();

        assert_eq!(topped, 3.0);
        assert_eq!(var_value(world, player, ENERGY), 2.0);
    }

    #[test]
    fn a_gained_light_stone_energy_item_adds_its_amount_times_the_count() {
        let mut harness = Harness::new();
        enter(&mut harness, LIGHT_STONE_SCENE);
        harness
            .world
            .insert_resource(LightStoneLimit(|_, _| Some(5.0)));

        harness.give(LIGHT_STONE_ENERGY_ITEM, 3);
        let added = var_value(&harness.world, harness.player, ENERGY);
        harness.give(LIGHT_STONE_ENERGY_ITEM, 4);

        assert_eq!(added, 3.0);
        assert_eq!(var_value(&harness.world, harness.player, ENERGY), 5.0);
        assert_eq!(harness.count(LIGHT_STONE_ENERGY_ITEM), 0);
    }

    #[test]
    fn a_negative_item_amount_takes_off_the_var() {
        let mut harness = Harness::new();
        enter(&mut harness, MICHIAE_SCENE);
        harness.give(CRYSTAL_DRAIN_ITEM, 2);
        assert_eq!(var_value(&harness.world, harness.player, CRYSTAL), 200.0);
    }

    #[test]
    fn an_item_naming_an_unknown_var_or_no_amount_changes_nothing() {
        let mut harness = Harness::new();
        enter(&mut harness, LIGHT_STONE_SCENE);
        harness
            .world
            .insert_resource(LightStoneLimit(|_, _| Some(5.0)));

        harness.give(UNKNOWN_VAR_ITEM, 1);
        harness.give(NO_AMOUNT_ITEM, 1);

        assert_eq!(var_value(&harness.world, harness.player, ENERGY), 0.0);
        assert_eq!(harness.count(NO_AMOUNT_ITEM), 0);
    }

    #[test]
    fn a_newer_var_item_adds_only_while_its_play_is_held() {
        let mut harness = Harness::new();

        harness.give(MOON_FATIGUE_ITEM, 1);
        let unheld = var_value(&harness.world, harness.player, MOON_FATIGUE);
        let plays = RegionalPlays {
            plays: [("MoonFatigue".to_owned(), 0)].into(),
            ..RegionalPlays::default()
        };
        harness.world.entity_mut(harness.player).insert(plays);
        harness.give(MOON_FATIGUE_ITEM, 1);

        assert_eq!(unheld, 0.0);
        assert_eq!(
            var_value(&harness.world, harness.player, MOON_FATIGUE),
            60.0
        );
    }

    #[test]
    fn a_non_finite_item_amount_names_no_change() {
        for amount in ["nan", "inf", "-inf"] {
            let item_use = ItemUse {
                use_op: ItemUseOp::AddRegionalPlayVar,
                use_param: vec!["LightStoneEnergy".into(), amount.into()],
            };
            assert_eq!(var_change(&item_use, 1), None, "{amount}");
        }
    }

    #[test]
    fn a_guest_starts_michiae_reset_to_its_own_crystal_limit_in_its_own_map() {
        let mut harness = Harness::new();
        let guest = harness.add_guest(Uid(2));
        harness.set_offering_level(guest, MICHIAE_OFFERING, 3);

        enter_as(&mut harness.world, guest, MICHIAE_SCENE);
        let notifies = harness.sent_of::<RegionalPlayInfoNotify>();
        add_var(&mut harness.world, guest, DARK_PRESSURE, 5.0).unwrap();

        assert_eq!(notifies.len(), 3);
        let last = notifies.last().unwrap();
        assert_eq!(var_list(last), [(2500, 0.0), (2501, 330.0)]);
        assert_eq!(var_value(&harness.world, guest, DARK_PRESSURE), 5.0);
        let plays = harness.world.get::<RegionalPlays>(guest).unwrap();
        assert!(plays.vars.is_empty());
    }

    #[test]
    fn the_dark_pressure_level_needs_michiae_last_and_an_erosion_area() {
        let mut harness = Harness::new();
        let (world, player) = (&mut harness.world, harness.player);

        let none = set_dark_pressure_level(world, player, 1);
        enter_as(world, player, MICHIAE_SCENE);
        let set = set_dark_pressure_level(world, player, 1);
        let unknown = set_dark_pressure_level(world, player, 9);
        enter_as(world, player, LIGHT_STONE_SCENE);
        let light_stone = set_dark_pressure_level(world, player, 1);

        assert_eq!(none, Err(LevelRefused::NotMichiae));
        assert_eq!(set, Ok(()));
        assert_eq!(unknown, Err(LevelRefused::NoErosionArea));
        assert_eq!(light_stone, Err(LevelRefused::NotMichiae));
    }
}
