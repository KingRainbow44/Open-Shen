use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AbilitySyncStateInfo, AvatarDataNotify, AvatarExpeditionState, AvatarFetterInfo, AvatarInfo,
    AvatarPriorityListNotify, AvatarPropNotify, AvatarSatiationData, AvatarSatiationDataNotify,
    AvatarSkillInfo, AvatarSkillInfoNotify, AvatarType, EntityRendererChangedInfo, PropPair,
    PropValue, SceneAvatarInfo, SceneReliquaryInfo, SceneWeaponInfo, prop_value,
};
use open_shen_resources::ProudSkillRow;
use open_shen_types::{EntityId, LifeState, SkillDepotId, SkillId};

use super::{AvatarCore, AvatarDepots, DepotState, Roster, TrialAvatar, props};
use crate::team;

/// The avatar `PropType` numbers of `AvatarInfo.prop_map`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
enum AvatarProp {
    Exp = 1001,
    BreakLevel = 1002,
    SatiationVal = 1003,
    SatiationPenaltyTime = 1004,
    Level = 4001,
}

/// What an avatar without friendship, a trial one, shows.
const FIRST_FETTER_LEVEL: u32 = 1;

/// Set by the game seam, so player-core carries world-owned fields without naming world crates.
#[derive(Resource, Clone, Copy, Default)]
pub struct WorldAvatarView {
    pub entity_id: Option<fn(&World, Entity) -> Option<EntityId>>,
    pub fill_info: Option<fn(&World, Entity, &mut AvatarInfo)>,
    /// The scene entity the avatar stands in.
    pub scene: Option<fn(&World, Entity) -> Option<Entity>>,
    pub life_state: Option<fn(&World, Entity) -> Option<LifeState>>,
    pub satiation_data: Option<fn(&World, Entity) -> Option<AvatarSatiationData>>,
    pub in_combat: Option<fn(&World, Entity) -> bool>,
}

/// 0 when off field or when no game registered a view.
pub(crate) fn entity_id(world: &World, avatar: Entity) -> u32 {
    world
        .get_resource::<WorldAvatarView>()
        .and_then(|view| view.entity_id)
        .and_then(|read| read(world, avatar))
        .map_or(0, EntityId::raw)
}

/// `None` when off field or when no game registered a view.
pub(crate) fn scene_of(world: &World, avatar: Entity) -> Option<Entity> {
    let read = world.get_resource::<WorldAvatarView>()?.scene?;
    read(world, avatar)
}

/// Alive when no game registered a view or the world holds no state for the avatar.
pub fn life_state(world: &World, avatar: Entity) -> LifeState {
    world
        .get_resource::<WorldAvatarView>()
        .and_then(|view| view.life_state)
        .and_then(|read| read(world, avatar))
        .unwrap_or(LifeState::Alive)
}

/// False when no game registered a view.
pub(crate) fn in_combat(world: &World, avatar: Entity) -> bool {
    world
        .get_resource::<WorldAvatarView>()
        .and_then(|view| view.in_combat)
        .is_some_and(|read| read(world, avatar))
}

/// `None` when `avatar` is not an avatar.
pub fn avatar_info(world: &World, avatar: Entity) -> Option<AvatarInfo> {
    let avatar_id = world.get::<Avatar>(avatar)?.avatar_id;
    let core = world.get::<AvatarCore>(avatar)?;
    let guid = world.get::<ObjectGuid>(avatar)?.0;
    let depots = world.get::<AvatarDepots>(avatar);
    let depot = depots.and_then(AvatarDepots::current_state);
    let data = world.get_resource::<GameData>();
    let is_special = |proud: &u32| {
        data.and_then(|data| data.0.avatar().proud_skills.get(*proud))
            .is_some_and(ProudSkillRow::is_special)
    };
    let (special_proud_skill_list, inherent_proud_skill_list) =
        super::inherent_proud(world, avatar)
            .into_iter()
            .partition(is_special);

    let mut info = AvatarInfo {
        avatar_id: avatar_id.0,
        guid: guid.0,
        prop_map: prop_map(core),
        life_state: LifeState::Alive.code(),
        fight_prop_map: world
            .get::<PropSources>(avatar)
            .map(props::fight_prop_map)
            .unwrap_or_default(),
        skill_depot_id: depots.map_or(0, |depots| depots.current.0),
        skill_level_map: depot
            .into_iter()
            .flat_map(|depot| &depot.skill_levels)
            .map(|(skill, level)| (skill.0, *level))
            .collect(),
        inherent_proud_skill_list,
        special_proud_skill_list,
        talent_id_list: depot
            .into_iter()
            .flat_map(|depot| &depot.talents)
            .map(|talent| talent.0)
            .collect(),
        core_proud_skill_level: depot.map_or(0, |depot| depot.talents.len() as u32),
        skill_map: depots
            .zip(depot)
            .map(|(depots, depot)| skill_map(world, avatar, depots.current, depot))
            .unwrap_or_default(),
        proud_skill_extra_level_map: super::skill::extra_levels_of(world, avatar)
            .into_iter()
            .collect(),
        unlocked_skill_depot_id_list: depots
            .map(|depots| depots.depots.keys().map(|depot| depot.0).collect())
            .unwrap_or_default(),
        equip_guid_list: equip_guids(world, avatar),
        fetter_info: super::fetter::fetter_info(world, avatar).or(Some(AvatarFetterInfo {
            exp_level: FIRST_FETTER_LEVEL,
            ..Default::default()
        })),
        avatar_type: avatar_type(world, avatar).0 as u32,
        expedition_state: world
            .get::<super::expedition::AvatarExpedition>(avatar)
            .map(|expedition| AvatarExpeditionState(expedition.state as i32))
            .unwrap_or_default(),
        trial_avatar_info: super::trial::trial_info(world, avatar)
            .or_else(|| super::mirror::gear_info(world, avatar)),
        wearing_flycloak_id: super::worn_flycloak(world, avatar),
        born_time: born_secs(core),
        pending_promote_reward_list: super::level::pending_promote_rewards(world, avatar),
        costume_id: super::worn_costume(world, avatar),
        trace_effect_id: super::skin::worn_trace_effect(world, avatar),
        weapon_skin_id: super::skin::worn_weapon_skin(world, avatar),
        is_focus: super::focus::is_focus(world, avatar),
        anim_hash: super::anim::anim_hash(world, avatar),
        team_resonance_list: world
            .get::<team::resonance::TeamResonances>(avatar)
            .map(|ids| ids.0.clone())
            .unwrap_or_default(),
        tps_weapon_list: super::shooter::info_guns(world, avatar),
        ..Default::default()
    };

    apply_world_fill(world, avatar, &mut info);

    Some(info)
}

/// The level, exp, break level and satiation props of the avatar.
fn prop_map(core: &AvatarCore) -> BTreeMap<u32, PropValue> {
    let props = [
        (AvatarProp::Level, core.level),
        (AvatarProp::Exp, core.exp),
        (AvatarProp::BreakLevel, core.promote_level),
        (AvatarProp::SatiationVal, 0),
        (AvatarProp::SatiationPenaltyTime, 0),
    ];

    props
        .into_iter()
        .map(|(prop, value)| (prop as u32, avatar_prop(prop, value)))
        .collect()
}

/// The guids of the worn gear that has an `EquipSummary`.
fn equip_guids(world: &World, avatar: Entity) -> Vec<u64> {
    worn(world, avatar)
        .filter(|item| world.get::<EquipSummary>(*item).is_some())
        .filter_map(|item| world.get::<ObjectGuid>(item))
        .map(|guid| guid.0.0)
        .collect()
}

/// Lets the registered view add the fields only the world knows.
fn apply_world_fill(world: &World, avatar: Entity, info: &mut AvatarInfo) {
    if let Some(fill) = world
        .get_resource::<WorldAvatarView>()
        .and_then(|view| view.fill_info)
    {
        fill(world, avatar, info);
    }
}

fn avatar_type(world: &World, avatar: Entity) -> AvatarType {
    if world.get::<TrialAvatar>(avatar).is_some() {
        AvatarType::TRIAL
    } else if world.get::<super::mirror::MirrorAvatar>(avatar).is_some() {
        AvatarType::MIRROR
    } else {
        AvatarType::FORMAL
    }
}

/// A skill is listed only with a cooldown left or a charge delta.
fn skill_map(
    world: &World,
    avatar: Entity,
    depot_id: SkillDepotId,
    depot: &DepotState,
) -> BTreeMap<u32, AvatarSkillInfo> {
    let tables = world.resource::<GameData>().0.avatar();
    let team = props::team_granted(world, avatar);
    let deltas = props::charge_deltas(tables, depot_id, depot, &team);
    let mut cooling = cooling(world, avatar);
    let listed: BTreeSet<SkillId> = deltas
        .iter()
        .filter(|(_, delta)| **delta != 0)
        .map(|(skill, _)| *skill)
        .chain(cooling.keys().copied())
        .collect();

    let mut map = BTreeMap::new();
    for skill in listed {
        let Some(row) = tables.skills.get(skill) else {
            continue;
        };

        let delta = deltas.get(&skill).copied().unwrap_or(0);
        let (pass_cd_time, full_cd_time_list) = cooling.remove(&skill).unwrap_or_default();
        let info = AvatarSkillInfo {
            pass_cd_time,
            full_cd_time_list,
            max_charge_count: super::skill::max_charge_count(row.max_charge_num, delta),
            ..Default::default()
        };

        map.insert(skill.0, info);
    }

    map
}

/// Each skill still cooling at the player clock: its passed time and queued charges.
fn cooling(world: &World, avatar: Entity) -> BTreeMap<SkillId, (u32, Vec<u32>)> {
    let Some(cooldowns) = world.get::<SkillCooldowns>(avatar) else {
        return BTreeMap::new();
    };

    let now = owner_of(world, avatar)
        .and_then(|(player, _)| world.get::<PausableClock>(player))
        .map_or(0, PausableClock::now_ms);

    let mut cooling = BTreeMap::new();
    for (skill, cooldown) in &cooldowns.0 {
        let mut settled = cooldown.clone();
        settled.settle(now);
        if settled.left_ms(now) == 0 {
            continue;
        }

        let passed = settled.passed_ms(now);
        cooling.insert(*skill, (passed, settled.full_cd_ms.into_iter().collect()));
    }

    cooling
}

/// To the avatar's own player, only when a skill is listed.
pub fn notify_skill_info(world: &mut World, avatar: Entity) {
    let Some((_, uid)) = owner_of(world, avatar) else {
        return;
    };
    if let Some(notify) = skill_info_notify(world, avatar) {
        send(world, Recipient::Player(uid), notify);
    }
}

/// `None` with nothing to list.
pub fn skill_info_notify(world: &World, avatar: Entity) -> Option<AvatarSkillInfoNotify> {
    let guid = world.get::<ObjectGuid>(avatar)?.0;
    let depots = world.get::<AvatarDepots>(avatar)?;
    let skill_map = skill_map(world, avatar, depots.current, depots.current_state()?);
    if skill_map.is_empty() {
        return None;
    }

    Some(AvatarSkillInfoNotify { guid: guid.0, skill_map, ..Default::default() })
}

fn all_avatars(world: &World, player: Entity) -> Vec<Entity> {
    let trials = super::trial::trial_avatars(world, player);
    let mirrors = super::mirror::mirrors(world, player);

    world
        .get::<Roster>(player)
        .into_iter()
        .flat_map(|roster| roster.0.values().copied())
        .chain(trials.iter().map(|(_, avatar)| *avatar))
        .chain(mirrors.iter().map(|(_, avatar)| *avatar))
        .chain(super::shooter::shown(world, player))
        .collect()
}

pub fn avatar_data_notify(world: &World, player: Entity) -> AvatarDataNotify {
    let avatar_list = all_avatars(world, player)
        .into_iter()
        .filter_map(|avatar| avatar_info(world, avatar))
        .collect();
    let mut notify = AvatarDataNotify {
        avatar_list,
        owned_costume_list: super::owned_costumes(world, player),
        owned_flycloak_list: super::owned_flycloaks(world, player),
        owned_trails_list: super::skin::owned_trace_effects(world, player),
        avatar_rename_list: super::rename::rename_list(world, player),
        ..Default::default()
    };
    team::fill_avatar_data(world, player, &mut notify);

    notify
}

/// One entry per avatar `AvatarDataNotify` lists, `None` without a view.
fn satiation_data_notify(world: &World, player: Entity) -> Option<AvatarSatiationDataNotify> {
    let read = world.get_resource::<WorldAvatarView>()?.satiation_data?;
    let satiation_data_list = all_avatars(world, player)
        .into_iter()
        .filter(|avatar| avatar_info(world, *avatar).is_some())
        .filter_map(|avatar| read(world, avatar))
        .collect();

    Some(AvatarSatiationDataNotify { satiation_data_list, ..Default::default() })
}

/// The avatar part of the login burst.
pub fn notify_all(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let data = avatar_data_notify(world, player);
    send(world, Recipient::Player(uid), data);
    if super::shooter::shown(world, player).is_some() {
        super::shooter::send_ammunition(world, player);
    }

    let skins = super::skin::weapon_skin_data(world, player);
    send(world, Recipient::Player(uid), skins);
    if let Some(expeditions) = super::expedition::all_data_notify(world, player) {
        send(world, Recipient::Player(uid), expeditions);
    }

    if let Some(satiation) = satiation_data_notify(world, player) {
        send(world, Recipient::Player(uid), satiation);
    }

    // The 7.2 crafting bench page stops in its set-up until this notify has created its lists.
    send(
        world,
        Recipient::Player(uid),
        AvatarPriorityListNotify::default(),
    );

    if let Some(plans) = super::training::plans_notify(world, player) {
        send(world, Recipient::Player(uid), plans);
    }
}

/// `AvatarSceneInfo` from the player-owned avatar components.
pub(crate) fn write_scene_info(world: &mut World, avatar: Entity) {
    let Some(info) = avatar_info(world, avatar) else {
        return;
    };

    let uid = owner_of(world, avatar).map_or(0, |(_, uid)| uid.0);
    let scene = SceneAvatarInfo {
        uid,
        avatar_id: info.avatar_id,
        guid: info.guid,
        equip_id_list: worn(world, avatar)
            .filter_map(|item| world.get::<EquipSummary>(item))
            .map(|summary| summary.item_id.0)
            .collect(),
        skill_depot_id: info.skill_depot_id,
        weapon: scene_weapon(world, avatar),
        reliquary_list: worn_relics(world, avatar),
        talent_id_list: info.talent_id_list,
        core_proud_skill_level: info.core_proud_skill_level,
        inherent_proud_skill_list: info.inherent_proud_skill_list,
        special_proud_skill_list: info.special_proud_skill_list,
        skill_level_map: info.skill_level_map,
        proud_skill_extra_level_map: info.proud_skill_extra_level_map,
        unlocked_skill_depot_id_list: info.unlocked_skill_depot_id_list,
        team_resonance_list: info.team_resonance_list,
        costume_id: info.costume_id,
        trace_effect_id: info.trace_effect_id,
        weapon_skin_id: info.weapon_skin_id,
        anim_hash: info.anim_hash,
        wearing_flycloak_id: info.wearing_flycloak_id,
        born_time: info.born_time,
        tps_weapon_list: super::shooter::scene_guns(world, avatar),
        ..Default::default()
    };

    let mut entity = world.entity_mut(avatar);
    if entity.get::<AvatarSceneInfo>().map(|current| &current.0) != Some(&scene) {
        entity.insert(AvatarSceneInfo(scene));
    }
}

/// By `EquipType`: the five relic slots, then the weapon.
pub(super) fn worn(world: &World, avatar: Entity) -> impl Iterator<Item = Entity> {
    let equipment = world.get::<Equipment>(avatar).copied().unwrap_or_default();
    equipment
        .relics
        .into_iter()
        .chain([equipment.weapon])
        .flatten()
}

fn worn_relics(world: &World, avatar: Entity) -> Vec<SceneReliquaryInfo> {
    let equipment = world.get::<Equipment>(avatar).copied().unwrap_or_default();
    equipment
        .relics
        .into_iter()
        .flatten()
        .filter_map(|relic| scene_relic(world, relic))
        .collect()
}

/// `None` for an artifact the pack lacks.
pub(crate) fn scene_relic(world: &World, relic: Entity) -> Option<SceneReliquaryInfo> {
    let summary = world.get::<EquipSummary>(relic)?;
    Some(SceneReliquaryInfo {
        item_id: summary.item_id.0,
        guid: world.get::<ObjectGuid>(relic)?.0.0,
        level: summary.level,
        promote_level: summary.promote_level,
        ..Default::default()
    })
}

/// World-scene sets the entity id.
///
/// The ability and renderer blocks are always sent.
pub(crate) fn scene_weapon(world: &World, avatar: Entity) -> Option<SceneWeaponInfo> {
    let weapon = world.get::<Equipment>(avatar)?.weapon?;
    let summary = world.get::<EquipSummary>(weapon)?;
    let data = &world.resource::<GameData>().0;
    let row = data.weapon().weapons.get(summary.item_id)?;

    Some(SceneWeaponInfo {
        gadget_id: row.gadget_id.0,
        item_id: summary.item_id.0,
        guid: world.get::<ObjectGuid>(weapon)?.0.0,
        level: summary.level,
        promote_level: summary.promote_level,
        affix_map: summary.affixes.iter().copied().collect(),
        ability_info: Some(AbilitySyncStateInfo::default()),
        renderer_changed_info: Some(EntityRendererChangedInfo::default()),
        weapon_skin_id: super::skin::worn_weapon_skin(world, avatar),
        ..Default::default()
    })
}

/// `AvatarPropNotify` with the level, exp and promote level that differ from `before`.
pub(super) fn send_changed_props(world: &mut World, avatar: Entity, before: &AvatarCore) {
    let (Some((_, uid)), Some(guid), Some(core)) = (
        owner_of(world, avatar),
        world.get::<ObjectGuid>(avatar).map(|guid| guid.0),
        world.get::<AvatarCore>(avatar).copied(),
    ) else {
        return;
    };

    let pairs = [
        (AvatarProp::Exp, before.exp, core.exp),
        (
            AvatarProp::BreakLevel,
            before.promote_level,
            core.promote_level,
        ),
        (AvatarProp::Level, before.level, core.level),
    ];
    let prop_map: BTreeMap<u32, i64> = pairs
        .into_iter()
        .filter(|(_, old, new)| old != new)
        .map(|(prop, _, new)| (prop as u32, i64::from(new)))
        .collect();
    if prop_map.is_empty() {
        return;
    }

    let notify = AvatarPropNotify {
        prop_map,
        avatar_guid: guid.0,
        ..Default::default()
    };

    send(world, Recipient::Player(uid), notify);
}

/// The one pair that goes into `SceneEntityInfo.prop_list`.
pub fn level_prop_pair(core: &AvatarCore) -> PropPair {
    PropPair {
        r#type: AvatarProp::Level as u32,
        prop_value: Some(avatar_prop(AvatarProp::Level, core.level)),
        ..Default::default()
    }
}

fn avatar_prop(prop: AvatarProp, value: u32) -> PropValue {
    PropValue {
        r#type: prop as u32,
        val: i64::from(value),
        value: Some(prop_value::Value::Ival(i64::from(value))),
        ..Default::default()
    }
}

/// `born_time` is seconds on the wire.
fn born_secs(core: &AvatarCore) -> u32 {
    u32::try_from(core.born.0 / 1000).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::ActionReasonType;

    use open_shen_protobuf::Message;
    use open_shen_types::{AvatarId, FightProp, Guid, ItemCount, ItemId};

    use super::*;
    use crate::avatar::trial::grant;
    use crate::avatar::{
        AddNotify, GrantMode, ObtainOutcome, TalentId, TrialGrant, by_id, check_unlock_talent,
        count, obtain, unlock_talent,
    };
    use crate::basic::testing::{
        CONSTELLATION, DULL_BLADE, Harness, NOW, OTHER_AVATAR, SPECIAL_PROUD_QUEST, TALENTS,
        TRAVELER_HP, TRIAL, UID,
    };
    use crate::item::Weapon;
    use crate::proto::AvatarCompBin;
    use crate::team::tests::born;

    fn obtain_other(harness: &mut Harness) -> Entity {
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        let outcome = obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            reason,
            AddNotify::Skip,
        );
        assert!(matches!(outcome, ObtainOutcome::Created { .. }));
        harness.sent();

        by_id(&harness.world, player, OTHER_AVATAR).unwrap()
    }

    fn unlock_every_talent(harness: &mut Harness, avatar: Entity) {
        let player = harness.player;
        let items = [ItemCount { item: CONSTELLATION, count: 3 }];
        crate::item::grant(
            &mut harness.world,
            player,
            &items,
            ActionReasonType::GM.into(),
        );
        let guid = harness.world.get::<ObjectGuid>(avatar).unwrap().0;
        for talent in TALENTS {
            let plan = check_unlock_talent(&harness.world, player, guid, TalentId(talent));
            unlock_talent(&mut harness.world, plan.unwrap());
        }

        harness.settle();
        harness.sent();
    }

    #[test]
    fn modify_skill_point_raises_max_charge_count() {
        let mut harness = Harness::spawned();
        let avatar = obtain_other(&mut harness);
        let born = avatar_info(&harness.world, avatar).unwrap();
        assert!(born.skill_map.is_empty());

        unlock_every_talent(&mut harness, avatar);

        let info = avatar_info(&harness.world, avatar).unwrap();
        let charges: Vec<_> = info
            .skill_map
            .iter()
            .map(|(skill, info)| (*skill, info.max_charge_count))
            .collect();
        assert_eq!(charges, [(90032, 2)]);
    }

    #[test]
    fn a_cooling_skill_is_listed_with_its_passed_time_and_charges() {
        let mut harness = Harness::spawned();
        let avatar = obtain_other(&mut harness);
        let player = harness.player;
        let now = harness.world.get::<PausableClock>(player).unwrap().now_ms();
        let cooling = |full_cd_ms: &[u32]| SkillCooldown {
            start_ms: now,
            full_cd_ms: full_cd_ms.iter().copied().collect(),
        };

        let cooldowns = SkillCooldowns(
            [
                (SkillId(90032), cooling(&[6_000, 6_000])),
                (SkillId(90031), cooling(&[150])),
            ]
            .into(),
        );
        harness.world.entity_mut(avatar).insert(cooldowns);

        let info = avatar_info(&harness.world, avatar).unwrap();

        let expected = AvatarSkillInfo {
            pass_cd_time: 200,
            full_cd_time_list: vec![6_000, 6_000],
            max_charge_count: 1,
            ..Default::default()
        };

        assert_eq!(info.skill_map, [(90032, expected)].into());
    }

    #[test]
    fn core_proud_level_counts_the_unlocked_constellations() {
        let mut harness = Harness::spawned();
        let avatar = obtain_other(&mut harness);
        let born = avatar_info(&harness.world, avatar).unwrap();
        assert_eq!(born.core_proud_skill_level, 0);

        unlock_every_talent(&mut harness, avatar);

        let info = avatar_info(&harness.world, avatar).unwrap();
        assert_eq!(info.core_proud_skill_level, 3);
    }

    #[test]
    fn avatar_info_carries_the_level_props_and_the_starting_glider() {
        let mut harness = Harness::spawned();
        let avatar = obtain_other(&mut harness);
        let info = avatar_info(&harness.world, avatar).unwrap();
        assert_eq!(info.avatar_id, OTHER_AVATAR.0);
        assert_eq!(info.skill_depot_id, 9003);
        let props: Vec<_> = info
            .prop_map
            .iter()
            .map(|(id, value)| (*id, value.r#type, value.val))
            .collect();
        assert_eq!(
            props,
            [
                (1001, 1001, 0),
                (1002, 1002, 0),
                (1003, 1003, 0),
                (1004, 1004, 0),
                (4001, 4001, 1)
            ]
        );
        assert_eq!(info.life_state, 1);
        let max_hp = info.fight_prop_map[&FightProp::MaxHp.code()];
        assert_eq!(max_hp, TRAVELER_HP);
        assert_eq!(info.fight_prop_map[&FightProp::CurHp.code()], max_hp);
        assert_eq!(info.avatar_type, 1);
        assert_eq!(info.wearing_flycloak_id, 140_001);
        assert_eq!(u64::from(info.born_time), NOW.0 / 1000);
        assert_eq!(info.fetter_info.unwrap().exp_level, 1);
        assert_eq!(avatar_info(&harness.world, harness.player), None);
    }

    fn hurt_and_dead(_: &World, _: Entity, info: &mut AvatarInfo) {
        info.fight_prop_map.insert(FightProp::CurHp.code(), 12.0);
        info.life_state = LifeState::Dead.code();
    }

    #[test]
    fn the_world_view_fills_the_world_owned_fields_last() {
        let mut harness = Harness::spawned();
        let avatar = obtain_other(&mut harness);
        let view = WorldAvatarView {
            fill_info: Some(hurt_and_dead),
            ..WorldAvatarView::default()
        };

        harness.world.insert_resource(view);

        let info = avatar_info(&harness.world, avatar).unwrap();

        assert_eq!(info.fight_prop_map[&FightProp::CurHp.code()], 12.0);
        assert_eq!(info.life_state, LifeState::Dead.code());
        assert_eq!(info.avatar_id, OTHER_AVATAR.0);
    }

    #[test]
    fn the_burst_sends_the_avatar_data_weapon_skins_expeditions_then_the_empty_avatar_lists() {
        let mut harness = Harness::spawned();
        obtain_other(&mut harness);
        let player = harness.player;
        notify_all(&mut harness.world, player);
        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        let burst = [
            MessageKind::AvatarDataNotify,
            MessageKind::AvatarWeaponSkinDataNotify,
            MessageKind::AvatarExpeditionDataNotify,
            MessageKind::AvatarPriorityListNotify,
        ];
        assert_eq!(kinds, burst);
        let lists = AvatarPriorityListNotify::try_from(sent[3].clone()).unwrap();
        assert_eq!(lists, AvatarPriorityListNotify::default());
        let data = AvatarDataNotify::try_from(sent[0].clone()).unwrap();
        let ids: Vec<_> = data.avatar_list.iter().map(|info| info.avatar_id).collect();
        assert_eq!(ids, [OTHER_AVATAR.0]);
        assert_eq!(data.owned_flycloak_list, [140_001]);
    }

    const LENT: TrialGrant = TrialGrant::TrialAvatarActivity;

    fn finishing_at_seven(world: &World, avatar: Entity) -> Option<AvatarSatiationData> {
        let guid = world.get::<ObjectGuid>(avatar)?.0;
        Some(AvatarSatiationData {
            avatar_guid: guid.0,
            finish_time: 7.0,
            ..Default::default()
        })
    }

    #[test]
    fn the_burst_sends_every_avatar_s_satiation_after_the_expeditions() {
        let mut harness = Harness::spawned();
        let traveler = born(&mut harness);
        let hidden = obtain_other(&mut harness);
        harness.world.entity_mut(hidden).remove::<AvatarCore>();
        let player = harness.player;
        let trial = grant(&mut harness.world, player, TRIAL, LENT, GrantMode::Compare);
        let trial = trial.unwrap().unwrap();
        harness.sent();
        let view = WorldAvatarView {
            satiation_data: Some(finishing_at_seven),
            ..WorldAvatarView::default()
        };

        harness.world.insert_resource(view);

        notify_all(&mut harness.world, player);

        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        let burst = [
            MessageKind::AvatarDataNotify,
            MessageKind::AvatarWeaponSkinDataNotify,
            MessageKind::AvatarExpeditionDataNotify,
            MessageKind::AvatarSatiationDataNotify,
            MessageKind::AvatarPriorityListNotify,
        ];
        assert_eq!(kinds, burst);
        let satiation = AvatarSatiationDataNotify::try_from(sent[3].clone()).unwrap();
        let entries: Vec<_> = satiation
            .satiation_data_list
            .iter()
            .map(|data| (data.avatar_guid, data.finish_time))
            .collect();
        assert_eq!(entries, [(traveler.0, 7.0), (trial.0, 7.0)]);
    }

    #[test]
    fn an_avatar_missing_from_the_pack_is_kept_and_hidden() {
        let mut harness = Harness::spawned();
        let avatar = obtain_other(&mut harness);
        let unknown = Avatar { avatar_id: AvatarId(42) };
        harness.world.entity_mut(avatar).insert(unknown);
        let envelope = harness.snapshot();

        let mut restored = Harness::restored(&envelope, NOW, false);
        assert_eq!(count(&restored.world, restored.player), 0);
        assert_eq!(by_id(&restored.world, restored.player, AvatarId(42)), None);
        let data = avatar_data_notify(&restored.world, restored.player);
        assert!(data.avatar_list.is_empty());

        let resaved = restored.snapshot();
        let blob = &resaved.components[crate::avatar::AVATARS.tag];
        let bin = AvatarCompBin::decode(&blob.data).unwrap();
        let ids: Vec<_> = bin.avatars.iter().map(|avatar| avatar.avatar_id).collect();
        assert_eq!(ids, [42]);
    }

    #[test]
    fn avatar_info_carries_the_depot_skills_and_the_worn_weapon() {
        let mut harness = Harness::spawned();
        let avatar = obtain_other(&mut harness);
        let info = avatar_info(&harness.world, avatar).unwrap();
        let levels: Vec<_> = info.skill_level_map.into_iter().collect();
        assert_eq!(levels, [(90031, 1), (90032, 1), (90033, 1)]);
        assert_eq!(info.inherent_proud_skill_list, [903_101]);
        assert!(info.proud_skill_extra_level_map.is_empty());
        assert!(info.talent_id_list.is_empty());
        assert_eq!(info.equip_guid_list, [Guid::new(UID, 2).0]);
        let energy = info.fight_prop_map[&FightProp::MaxWindEnergy.code()];
        assert_eq!(energy, 60.0);
        let attack = info.fight_prop_map[&FightProp::CurAttack.code()];
        assert!((attack - (17.808 + 23.245)).abs() < 1e-4, "{attack}");
    }

    #[test]
    fn a_new_avatar_lists_the_special_proud_skill_of_a_finished_quest_apart() {
        let mut harness = Harness::spawned();
        harness.finish_quest(SPECIAL_PROUD_QUEST.0);

        let avatar = obtain_other(&mut harness);
        let info = avatar_info(&harness.world, avatar).unwrap();

        assert_eq!(info.inherent_proud_skill_list, [903_101]);
        assert_eq!(info.special_proud_skill_list, [903_501]);
    }

    #[test]
    fn a_login_opens_the_special_proud_skill_of_a_quest_finished_long_ago() {
        let mut harness = Harness::spawned();
        obtain_other(&mut harness);
        let registry = harness.registry.clone();
        let envelope = registry.extract_player(&mut harness.world, UID).unwrap();

        harness.finish_quest(SPECIAL_PROUD_QUEST.0);
        let player = registry
            .restore_player(&mut harness.world, UID, &envelope, WorldRole::Owner)
            .unwrap();
        let avatar = by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        let info = avatar_info(&harness.world, avatar).unwrap();

        assert_eq!(info.special_proud_skill_list, [903_501]);
    }

    #[test]
    fn a_worn_weapon_missing_from_the_pack_is_left_out_of_both_avatar_protos() {
        let mut harness = Harness::spawned();
        let avatar = obtain_other(&mut harness);
        let weapon = harness.world.get::<Equipment>(avatar).unwrap().weapon;
        let weapon = weapon.unwrap();
        let mut unknown = *harness.world.get::<Weapon>(weapon).unwrap();
        unknown.item_id = ItemId(42);
        harness.world.entity_mut(weapon).insert(unknown);
        let envelope = harness.snapshot();

        let restored = Harness::restored(&envelope, NOW, false);
        let world = &restored.world;
        let avatar = by_id(world, restored.player, OTHER_AVATAR).unwrap();
        assert!(world.get::<Equipment>(avatar).unwrap().weapon.is_some());
        let info = avatar_info(world, avatar).unwrap();
        assert!(info.equip_guid_list.is_empty());
        let scene = &world.get::<AvatarSceneInfo>(avatar).unwrap().0;
        assert_eq!(scene.weapon, None);
        assert!(scene.equip_id_list.is_empty());
    }

    #[test]
    fn scene_info_carries_the_weapon_and_the_depot_skills() {
        let mut harness = Harness::spawned();
        let avatar = obtain_other(&mut harness);
        let scene = &harness.world.get::<AvatarSceneInfo>(avatar).unwrap().0;
        assert_eq!(scene.equip_id_list, [DULL_BLADE.0]);
        let weapon = scene.weapon.as_ref().unwrap();
        let shown = (
            weapon.gadget_id,
            weapon.item_id,
            weapon.guid,
            weapon.level,
            weapon.promote_level,
        );
        assert_eq!(shown, (50_011_101, DULL_BLADE.0, Guid::new(UID, 2).0, 1, 0));
        assert!(weapon.affix_map.is_empty());
        assert_eq!(weapon.ability_info, Some(AbilitySyncStateInfo::default()));
        let renderer = Some(EntityRendererChangedInfo::default());
        assert_eq!(weapon.renderer_changed_info, renderer);
        let levels: Vec<_> = scene
            .skill_level_map
            .iter()
            .map(|(id, level)| (*id, *level))
            .collect();
        assert_eq!(levels, [(90031, 1), (90032, 1), (90033, 1)]);
        assert_eq!(scene.inherent_proud_skill_list, [903_101]);
    }
}
