use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::{AffixCooldown, AffixCooldowns};
use open_shen_protobuf::Message;
use open_shen_types::{AvatarId, Guid, ItemId, QuestId, SkillDepotId, SkillId, UnixMillis};
use tracing::warn;

use super::expedition::{AvatarExpedition, ExpeditionState};
use super::extra_prop::AvatarExtraProps;
use super::focus::AvatarFocus;
use super::mirror::{MirrorAvatar, PendingGear, Removing, SnapshotKind};
use super::rename::{AvatarRename, AvatarRenames, RenameAudit};
use super::rename_audit::RenameCooldown;
use super::{
    AvatarCore, AvatarDepots, AvatarFashion, AvatarFetter, ChooseAvatar, CostumeId, DepotState,
    FlycloakId, PhotographPoseId, ProudSkillId, TakenPromoteRewards, TalentId, TraceEffectId,
    TrialAvatar, TrialGrant, TrialId, Wardrobe, WeaponSkinId,
};
use crate::equip::EquipSlot;
use crate::item::{Reliquary, TrialGear, Weapon};
use crate::proto::{
    AvatarBin, AvatarCompBin, AvatarRenameAuditBin, AvatarRenameBin, DepotBin, EquipAffixCdBin,
    ExpeditionBin, FetterBin, MirrorBin, ReliquaryBin, RenameCooldownBin, SkillCdBin,
    TrialAvatarBin, WeaponBin,
};

const SKILL_CD_MIN_PRESERVE_TIME: &str = "CONST_VALUE_SKILL_CD_MIN_PRESERVE_TIME";

/// The `[game.player] official_cooldown_restore` setting.
///
/// Off, a login brings every saved cooldown back.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CooldownRestore {
    /// Only a `needStore` skill takes its saved cooldown back.
    pub need_store_only: bool,
}

pub const AVATARS: PersistEntry = PersistEntry {
    tag: "player-core/avatars",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed,
    save,
    load,
};

fn changed(cx: &DirtyCx) -> bool {
    changed_on_objects::<AvatarCore>(cx)
        || changed_on_objects::<AvatarDepots>(cx)
        || changed_on_objects::<Equipment>(cx)
        || changed_on_objects::<AvatarFashion>(cx)
        || changed_on_objects::<AvatarFocus>(cx)
        || changed_on_objects::<AvatarExtraProps>(cx)
        || changed_on_root::<Wardrobe>(cx)
        || changed_on_root::<ChooseAvatar>(cx)
        || changed_on_root::<AvatarRenames>(cx)
        || changed_on_root::<RenameCooldown>(cx)
        || changed_on_objects::<TrialAvatar>(cx)
        || changed_on_objects::<TakenPromoteRewards>(cx)
        || changed_on_objects::<AvatarFetter>(cx)
        || changed_on_objects::<AvatarExpedition>(cx)
        || changed_on_objects::<MirrorAvatar>(cx)
        || changed_on_objects::<SkillCooldowns>(cx)
        || changed_on_objects::<AffixCooldowns>(cx)
        || cooldown_running(cx)
}

/// A saved cooldown is settled at encode time, so one still running is never cached.
fn cooldown_running(cx: &DirtyCx) -> bool {
    let save = cx.save_cx();
    let now = player_now(save);

    save.objects().any(|(_, object)| {
        object
            .get::<SkillCooldowns>()
            .is_some_and(|cooldowns| cooldowns.0.values().any(|cooling| cooling.left_ms(now) > 0))
    })
}

fn player_now(cx: &SaveCx) -> u64 {
    cx.root()
        .get::<PausableClock>()
        .map_or(0, PausableClock::now_ms)
}

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let avatars = cx
        .objects()
        .filter_map(|(guid, object)| avatar_to_bin(cx, guid, object))
        .collect();
    let trials = cx
        .objects()
        .filter_map(|(guid, object)| trial_to_bin(guid, object))
        .collect();
    let choose = cx
        .root()
        .get::<ChooseAvatar>()
        .map_or(0, |choose| choose.0.0);
    let wardrobe = cx.root().get::<Wardrobe>();
    let costumes = wardrobe
        .into_iter()
        .flat_map(|wardrobe| &wardrobe.costumes)
        .map(|costume| costume.0)
        .collect();
    let trace_effects = wardrobe
        .into_iter()
        .flat_map(|wardrobe| &wardrobe.trace_effects)
        .map(|trace| trace.0)
        .collect();
    let weapon_skins = wardrobe
        .into_iter()
        .flat_map(|wardrobe| &wardrobe.weapon_skins)
        .map(|skin| skin.0)
        .collect();
    let flycloaks = wardrobe
        .into_iter()
        .flat_map(|wardrobe| &wardrobe.flycloaks)
        .map(|flycloak| flycloak.0)
        .collect();
    let photograph_poses = wardrobe
        .into_iter()
        .flat_map(|wardrobe| &wardrobe.photograph_poses)
        .map(|pose| pose.0)
        .collect();
    let renames = cx
        .root()
        .get::<AvatarRenames>()
        .into_iter()
        .flat_map(|renames| &renames.0)
        .map(|(avatar, rename)| rename_to_bin(*avatar, rename))
        .collect();
    let rename_cooldown = cx.root().get::<RenameCooldown>().map(cooldown_to_bin);
    AvatarCompBin {
        avatars,
        costumes,
        flycloaks,
        trials,
        trace_effects,
        weapon_skins,
        choose_avatar_guid: choose,
        renames,
        rename_cooldown,
        photograph_poses,
        ..Default::default()
    }
    .encode(out);

    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let bin = AvatarCompBin::decode(bytes)?;
    for avatar in bin.avatars {
        load_avatar(cx, avatar)?;
    }

    for trial in bin.trials {
        load_trial(cx, &trial)?;
    }

    let wardrobe = Wardrobe {
        costumes: bin.costumes.into_iter().map(CostumeId).collect(),
        trace_effects: bin.trace_effects.into_iter().map(TraceEffectId).collect(),
        weapon_skins: bin.weapon_skins.into_iter().map(WeaponSkinId).collect(),
        flycloaks: bin.flycloaks.into_iter().map(FlycloakId).collect(),
        photograph_poses: bin
            .photograph_poses
            .into_iter()
            .map(PhotographPoseId)
            .collect(),
    };

    if wardrobe != Wardrobe::default() {
        let root = cx.root();
        cx.world().entity_mut(root).insert(wardrobe);
    }

    if bin.choose_avatar_guid != 0 {
        let root = cx.root();
        let choose = ChooseAvatar(Guid(bin.choose_avatar_guid));
        cx.world().entity_mut(root).insert(choose);
    }

    if !bin.renames.is_empty() {
        let root = cx.root();
        let renames = bin.renames.into_iter().map(rename_from_bin).collect();
        cx.world().entity_mut(root).insert(AvatarRenames(renames));
    }

    if let Some(cooldown) = bin.rename_cooldown {
        let root = cx.root();
        let cooldown = RenameCooldown {
            count: cooldown.count,
            window_end: UnixMillis(cooldown.window_end_ms),
            next_rename: UnixMillis(cooldown.next_rename_ms),
        };
        cx.world().entity_mut(root).insert(cooldown);
    }

    Ok(())
}

/// Spawns one saved avatar with the parts its bin holds.
fn load_avatar(cx: &mut LoadCx, mut avatar: AvatarBin) -> Result<(), PartError> {
    // The login fails on an avatar that will not init.
    if avatar.avatar_id == 0 || avatar.depot_id == 0 {
        return Err(PartError::Invalid("avatar or depot id 0"));
    }

    let guid = Guid(avatar.guid);
    let entity = cx.claim(guid)?;
    load_equipment(cx, entity, guid, &avatar)?;
    cx.world().entity_mut(entity).insert((
        Avatar { avatar_id: AvatarId(avatar.avatar_id) },
        AvatarCore {
            level: avatar.level,
            exp: avatar.exp,
            promote_level: avatar.promote_level,
            born: UnixMillis(avatar.born_ms),
        },
        AvatarDepots {
            current: SkillDepotId(avatar.depot_id),
            depots: std::mem::take(&mut avatar.depots)
                .into_iter()
                .map(depot_from_bin)
                .collect(),
        },
    ));
    insert_fashion(cx, entity, &avatar);
    insert_fetter(cx, entity, &mut avatar);
    insert_expedition(cx, entity, guid, &mut avatar);
    insert_mirror(cx, entity, &mut avatar);
    insert_cooldowns(cx, entity, &mut avatar);
    insert_progress(cx, entity, &mut avatar);

    Ok(())
}

fn insert_fashion(cx: &mut LoadCx, entity: Entity, avatar: &AvatarBin) {
    let fashion = AvatarFashion {
        costume: (avatar.costume_id != 0).then_some(CostumeId(avatar.costume_id)),
        trace_effect: (avatar.trace_effect_id != 0)
            .then_some(TraceEffectId(avatar.trace_effect_id)),
        weapon_skin: (avatar.weapon_skin_id != 0).then_some(WeaponSkinId(avatar.weapon_skin_id)),
        flycloak: (avatar.flycloak_id != 0).then_some(FlycloakId(avatar.flycloak_id)),
    };

    if fashion != AvatarFashion::default() {
        cx.world().entity_mut(entity).insert(fashion);
    }
}

fn insert_fetter(cx: &mut LoadCx, entity: Entity, avatar: &mut AvatarBin) {
    if let Some(fetter) = avatar.fetter.take() {
        let fetter = AvatarFetter {
            level: fetter.level,
            exp: fetter.exp,
            rewarded: fetter.rewarded_levels.into_iter().collect(),
        };
        cx.world().entity_mut(entity).insert(fetter);
    }
}

fn insert_expedition(cx: &mut LoadCx, entity: Entity, guid: Guid, avatar: &mut AvatarBin) {
    if let Some(bin) = avatar.expedition.take() {
        match ExpeditionState::from_code(bin.state) {
            Some(state) => {
                let expedition = AvatarExpedition {
                    state,
                    id: bin.exp_id,
                    hours: bin.hour_time,
                    started: UnixMillis(bin.start_ms),
                    shorten_ratio: bin.shorten_ratio,
                };
                cx.world().entity_mut(entity).insert(expedition);
            }
            None => warn!("avatar {guid} has expedition state {}", bin.state),
        }
    }
}

fn insert_mirror(cx: &mut LoadCx, entity: Entity, avatar: &mut AvatarBin) {
    if let Some(bin) = avatar.mirror.take() {
        let mirror = MirrorAvatar {
            kind: SnapshotKind(bin.kind),
            source: Guid(bin.source_guid),
        };
        cx.world()
            .entity_mut(entity)
            .insert((mirror, gear_from_bin(bin)));
    }
}

fn insert_cooldowns(cx: &mut LoadCx, entity: Entity, avatar: &mut AvatarBin) {
    let cooldowns = skill_cds_from_bin(cx.world(), std::mem::take(&mut avatar.skill_cds));
    if !cooldowns.0.is_empty() {
        cx.world().entity_mut(entity).insert(cooldowns);
    }

    if !avatar.equip_affix_cds.is_empty() {
        let cooldowns = affix_cds_from_bin(std::mem::take(&mut avatar.equip_affix_cds));
        cx.world().entity_mut(entity).insert(cooldowns);
    }
}

fn insert_progress(cx: &mut LoadCx, entity: Entity, avatar: &mut AvatarBin) {
    if avatar.is_focus {
        cx.world().entity_mut(entity).insert(AvatarFocus(true));
    }

    if !avatar.extra_props.is_empty() {
        let extra = AvatarExtraProps(
            std::mem::take(&mut avatar.extra_props)
                .into_iter()
                .collect(),
        );
        cx.world().entity_mut(entity).insert(extra);
    }

    if !avatar.taken_promote_rewards.is_empty() {
        let taken = TakenPromoteRewards(
            std::mem::take(&mut avatar.taken_promote_rewards)
                .into_iter()
                .collect(),
        );
        cx.world().entity_mut(entity).insert(taken);
    }
}

fn rename_to_bin(avatar: AvatarId, rename: &AvatarRename) -> AvatarRenameBin {
    AvatarRenameBin {
        avatar_id: avatar.0,
        name: rename.name.clone(),
        by_quest: rename.by_quest,
        audit: rename.audit.as_ref().map(|audit| AvatarRenameAuditBin {
            name: audit.name.clone(),
            submit_time_ms: audit.submitted.0,
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn rename_from_bin(bin: AvatarRenameBin) -> (AvatarId, AvatarRename) {
    let audit = bin.audit.map(|audit| RenameAudit {
        name: audit.name,
        submitted: UnixMillis(audit.submit_time_ms),
    });
    let rename = AvatarRename { name: bin.name, by_quest: bin.by_quest, audit };

    (AvatarId(bin.avatar_id), rename)
}

fn cooldown_to_bin(cooldown: &RenameCooldown) -> RenameCooldownBin {
    RenameCooldownBin {
        count: cooldown.count,
        window_end_ms: cooldown.window_end.0,
        next_rename_ms: cooldown.next_rename.0,
        ..Default::default()
    }
}

/// The rest of the trial avatar is rebuilt from its rows on `Spawned`.
fn load_trial(cx: &mut LoadCx, bin: &TrialAvatarBin) -> Result<(), PartError> {
    let quest = QuestId(bin.grant_quest);
    let Some(grant) = TrialGrant::from_record(bin.grant_reason, bin.grant_id, quest) else {
        warn!(
            "trial avatar {} has grant reason {}, which is not built; dropped",
            bin.guid, bin.grant_reason
        );
        return Ok(());
    };

    let entity = cx.claim(Guid(bin.guid))?;
    let trial = TrialAvatar { trial_id: TrialId(bin.trial_id), grant };
    cx.world().entity_mut(entity).insert(trial);

    Ok(())
}

fn trial_to_bin(guid: Guid, object: EntityRef) -> Option<TrialAvatarBin> {
    let trial = object.get::<TrialAvatar>()?;
    let lent_by_a_dungeon = matches!(
        trial.grant,
        TrialGrant::Activity
            | TrialGrant::MistTrial
            | TrialGrant::TrialAvatarActivity
            | TrialGrant::RoleCombat
            | TrialGrant::CrystalLink
            | TrialGrant::VintageHunting
            | TrialGrant::IrodoriMaster
            | TrialGrant::InstableSpray
    );
    if lent_by_a_dungeon {
        return None;
    }

    let (grant_reason, grant_id) = trial.grant.record();

    Some(TrialAvatarBin {
        guid: guid.0,
        trial_id: trial.trial_id.0,
        grant_reason,
        grant_id,
        grant_quest: trial.grant.quest().map_or(0, |quest| quest.0),
        ..Default::default()
    })
}

const RELIC_SLOTS: [EquipSlot; 5] = [
    EquipSlot::Bracer,
    EquipSlot::Necklace,
    EquipSlot::Shoes,
    EquipSlot::Ring,
    EquipSlot::Dress,
];

fn load_equipment(
    cx: &mut LoadCx,
    avatar: Entity,
    guid: Guid,
    bin: &AvatarBin,
) -> Result<(), PartError> {
    let mut equipment = Equipment {
        weapon: link_equip(cx, guid, EquipSlot::Weapon, bin.weapon_guid)?,
        ..Default::default()
    };

    for (index, (relic, slot)) in bin.relic_guids.iter().zip(RELIC_SLOTS).enumerate() {
        equipment.relics[index] = link_equip(cx, guid, slot, *relic)?;
    }

    if equipment == Equipment::default() {
        return Ok(());
    }

    let worn = equipment.relics.into_iter().chain([equipment.weapon]);
    for item in worn.flatten() {
        cx.world().entity_mut(item).insert(EquippedBy(avatar));
    }

    cx.world().entity_mut(avatar).insert(equipment);

    Ok(())
}

/// `None` for an empty slot.
///
/// The slot index is the client's `EquipType`.
fn link_equip(
    cx: &mut LoadCx,
    owner: Guid,
    slot: EquipSlot,
    item: u64,
) -> Result<Option<Entity>, PartError> {
    if item == 0 {
        return Ok(None);
    }
    let slot = LinkSlot { owner: Some(owner), index: slot.code() };

    cx.link(slot, Guid(item))
}

fn avatar_to_bin(cx: &SaveCx, guid: Guid, object: EntityRef) -> Option<AvatarBin> {
    let avatar = object
        .get::<Avatar>()
        .filter(|_| !object.contains::<TrialAvatar>() && !object.contains::<Removing>())?;
    let core = object.get::<AvatarCore>()?;
    let depots = object.get::<AvatarDepots>();
    let mirror = object.get::<MirrorAvatar>();
    let mut equipment = object.get::<Equipment>().copied().unwrap_or_default();
    let mirror = mirror.map(|mirror| mirror_to_bin(cx, mirror, &equipment));
    if mirror.is_some() {
        equipment = Equipment::default();
    }

    let fashion = object.get::<AvatarFashion>();
    let item_guid = |item: Option<Entity>| {
        item.and_then(|item| cx.guid_of(item).ok())
            .map_or(0, |item| item.0)
    };

    let mut relic_guids: Vec<u64> = equipment.relics.into_iter().map(item_guid).collect();
    while relic_guids.last() == Some(&0) {
        relic_guids.pop();
    }

    Some(AvatarBin {
        guid: guid.0,
        avatar_id: avatar.avatar_id.0,
        level: core.level,
        exp: core.exp,
        promote_level: core.promote_level,
        born_ms: core.born.0,
        depot_id: depots.map_or(0, |depots| depots.current.0),
        depots: depots
            .into_iter()
            .flat_map(|depots| &depots.depots)
            .map(|(id, state)| depot_to_bin(*id, state))
            .collect(),
        weapon_guid: item_guid(equipment.weapon),
        relic_guids,
        costume_id: fashion
            .and_then(|fashion| fashion.costume)
            .map_or(0, |costume| costume.0),
        flycloak_id: fashion
            .and_then(|fashion| fashion.flycloak)
            .map_or(0, |flycloak| flycloak.0),
        trace_effect_id: fashion
            .and_then(|fashion| fashion.trace_effect)
            .map_or(0, |trace| trace.0),
        weapon_skin_id: fashion
            .and_then(|fashion| fashion.weapon_skin)
            .map_or(0, |skin| skin.0),
        fetter: object.get::<AvatarFetter>().map(|fetter| FetterBin {
            level: fetter.level,
            exp: fetter.exp,
            rewarded_levels: fetter.rewarded.iter().copied().collect(),
            ..Default::default()
        }),
        expedition: object
            .get::<AvatarExpedition>()
            .map(|expedition| ExpeditionBin {
                state: expedition.state as u32,
                exp_id: expedition.id,
                hour_time: expedition.hours,
                start_ms: expedition.started.0,
                shorten_ratio: expedition.shorten_ratio,
                ..Default::default()
            }),
        taken_promote_rewards: object
            .get::<TakenPromoteRewards>()
            .map(|taken| taken.0.iter().copied().collect())
            .unwrap_or_default(),
        mirror,
        skill_cds: object
            .get::<SkillCooldowns>()
            .map(|cooldowns| skill_cds_to_bin(cx, cooldowns))
            .unwrap_or_default(),
        equip_affix_cds: object
            .get::<AffixCooldowns>()
            .map(|cooldowns| affix_cds_to_bin(cx, cooldowns))
            .unwrap_or_default(),
        is_focus: object.get::<AvatarFocus>().is_some_and(|focus| focus.0),
        extra_props: object
            .get::<AvatarExtraProps>()
            .map(|extra| extra.0.clone().into_iter().collect())
            .unwrap_or_default(),
        ..Default::default()
    })
}

/// Keeping only the affixes still cooling.
fn affix_cds_to_bin(cx: &SaveCx, cooldowns: &AffixCooldowns) -> Vec<EquipAffixCdBin> {
    let now = player_now(cx);
    cooldowns
        .0
        .iter()
        .filter(|(_, cooling)| now < cooling.end_ms())
        .map(|(&id, cooling)| EquipAffixCdBin {
            id,
            cd_ms: cooling.cd_ms,
            cd_start_ms: cooling.start_ms,
            ..Default::default()
        })
        .collect()
}

fn affix_cds_from_bin(bins: Vec<EquipAffixCdBin>) -> AffixCooldowns {
    let cooldowns = bins.into_iter().map(|bin| {
        let cooling = AffixCooldown { start_ms: bin.cd_start_ms, cd_ms: bin.cd_ms };
        (bin.id, cooling)
    });
    AffixCooldowns(cooldowns.collect())
}

/// Only a skill with the preserve time or more left, settled.
fn skill_cds_to_bin(cx: &SaveCx, cooldowns: &SkillCooldowns) -> BTreeMap<u32, SkillCdBin> {
    let now = player_now(cx);
    let preserve_ms = cx
        .world()
        .get_resource::<GameData>()
        .and_then(|data| data.0.item().const_values.u32(SKILL_CD_MIN_PRESERVE_TIME))
        .map_or(0, |seconds| seconds.saturating_mul(1000));

    let mut bins = BTreeMap::new();
    for (skill, cooldown) in &cooldowns.0 {
        let mut settled = cooldown.clone();
        settled.settle(now);
        let left = settled.left_ms(now);
        if left == 0 || left < preserve_ms {
            continue;
        }

        let bin = SkillCdBin {
            cd_start_ms: settled.start_ms,
            full_cd_time_list: settled.full_cd_ms.into_iter().collect(),
            ..Default::default()
        };

        bins.insert(skill.0, bin);
    }

    bins
}

fn skill_cds_from_bin(world: &World, bins: BTreeMap<u32, SkillCdBin>) -> SkillCooldowns {
    let need_store_only = world
        .get_resource::<CooldownRestore>()
        .is_some_and(|restore| restore.need_store_only);
    let data = world.get_resource::<GameData>().map(|data| data.0.clone());
    let restored = |skill: SkillId| {
        !need_store_only
            || data
                .as_ref()
                .and_then(|data| data.avatar().skills.get(skill))
                .is_some_and(|row| row.need_store)
    };

    let mut cooldowns = SkillCooldowns::default();
    for (skill, bin) in bins {
        let skill = SkillId(skill);
        if !restored(skill) {
            continue;
        }
        let cooling = SkillCooldown {
            start_ms: bin.cd_start_ms,
            full_cd_ms: bin.full_cd_time_list.into_iter().collect(),
        };
        cooldowns.0.insert(skill, cooling);
    }

    cooldowns
}

/// The gear is saved by value, so a load dresses the mirror under fresh guids.
fn mirror_to_bin(cx: &SaveCx, mirror: &MirrorAvatar, equipment: &Equipment) -> MirrorBin {
    let world = cx.world();
    let weapon = equipment
        .weapon
        .and_then(|item| world.get::<Weapon>(item))
        .map(|weapon| WeaponBin {
            item_id: weapon.item_id.0,
            level: weapon.level,
            exp: weapon.exp,
            promote_level: weapon.promote_level,
            refinement: weapon.refinement,
            ..Default::default()
        });
    let relics = equipment
        .relics
        .iter()
        .flatten()
        .filter_map(|item| world.get::<Reliquary>(*item))
        .map(|relic| ReliquaryBin {
            item_id: relic.item_id.0,
            level: relic.level,
            exp: relic.exp,
            main_prop_id: relic.main_prop,
            append_prop_ids: relic.append_props.clone(),
            ..Default::default()
        })
        .collect();

    MirrorBin {
        kind: mirror.kind.0,
        source_guid: mirror.source.0,
        weapon,
        relics,
        ..Default::default()
    }
}

fn gear_from_bin(bin: MirrorBin) -> PendingGear {
    let weapon = bin.weapon.map(|weapon| {
        TrialGear::Weapon(Weapon {
            item_id: ItemId(weapon.item_id),
            level: weapon.level,
            exp: weapon.exp,
            promote_level: weapon.promote_level,
            refinement: weapon.refinement,
        })
    });
    let relics = bin.relics.into_iter().map(|relic| {
        TrialGear::Reliquary(Reliquary {
            item_id: ItemId(relic.item_id),
            level: relic.level,
            exp: relic.exp,
            main_prop: relic.main_prop_id,
            append_props: relic.append_prop_ids,
        })
    });

    PendingGear(weapon.into_iter().chain(relics).collect())
}

fn depot_to_bin(id: SkillDepotId, state: &DepotState) -> DepotBin {
    DepotBin {
        depot_id: id.0,
        skill_levels: state
            .skill_levels
            .iter()
            .map(|(skill, level)| (skill.0, *level))
            .collect(),
        talents: state.talents.iter().map(|talent| talent.0).collect(),
        inherent_proud: state.inherent_proud.iter().map(|proud| proud.0).collect(),
        ..Default::default()
    }
}

fn depot_from_bin(bin: DepotBin) -> (SkillDepotId, DepotState) {
    let state = DepotState {
        skill_levels: bin
            .skill_levels
            .into_iter()
            .map(|(skill, level)| (SkillId(skill), level))
            .collect(),
        talents: bin.talents.into_iter().map(TalentId).collect(),
        inherent_proud: bin.inherent_proud.into_iter().map(ProudSkillId).collect(),
    };
    (SkillDepotId(bin.depot_id), state)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ActionReasonType;

    use open_shen_types::{ElementType, FightProp, SkillId};

    use super::*;
    use crate::avatar::anim::AnimHash;
    use crate::avatar::mirror::{SnapshotKind, mirror_of, remove_kind, snapshot};
    use crate::avatar::{
        AddNotify, AvatarExtraProps, by_id, change_element, check_change_element_to, obtain,
    };
    use crate::basic::born::set_born_data;
    use crate::basic::testing::{
        AETHER, AETHER_COSTUME, AETHER_TRACE, AETHER_WIND_DEPOT, BOW_SKIN, DULL_BLADE, EXTRA_PROP,
        Harness, NOW, OTHER_AVATAR, OTHER_COSTUME, OTHER_TRACE, RELIC_NECKLACE, STARLIT,
        SWORD_SKIN, UID,
    };
    use crate::equip::{check_wear, wear};
    use crate::item::{EquipInit, Reliquary, TrialEquip, Weapon, grant_equipment};

    #[test]
    fn avatar_comp_bin_encodes_to_the_golden_bytes() {
        let bytes = [
            b"\x0a\x2e".as_slice(),
            b"\x09\x01\x00\x00\x00\x11\x27\x00\x00",
            b"\x10\x85\xad\xe2\x04",
            b"\x18\x01",
            b"\x38\xa9\x46",
            b"\x42\x10\x08\xa9\x46\x12\x06\x08\x9b\xbf\x05\x10\x01\x22\x03\xbd\x8f\x37",
            b"\x49\x02\x00\x00\x00\x11\x27\x00\x00",
        ]
        .concat();
        let bin = AvatarCompBin::decode(&bytes).unwrap();
        let expected = AvatarCompBin {
            avatars: vec![AvatarBin {
                guid: Guid::new(UID, 1).0,
                avatar_id: AETHER.0,
                level: 1,
                depot_id: 9001,
                depots: vec![DepotBin {
                    depot_id: 9001,
                    skill_levels: [(90011, 1)].into_iter().collect(),
                    inherent_proud: vec![903_101],
                    ..Default::default()
                }],
                weapon_guid: Guid::new(UID, 2).0,
                ..Default::default()
            }],
            ..Default::default()
        };

        assert_eq!(bin, expected);
        assert_eq!(bin.encode_to_vec(), bytes);
    }

    #[test]
    fn the_roster_round_trips_and_is_rebuilt_on_spawn() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        for avatar_id in [AETHER, OTHER_AVATAR] {
            obtain(
                &mut harness.world,
                player,
                avatar_id,
                reason,
                AddNotify::Skip,
            );
        }

        let aether = by_id(&harness.world, player, AETHER).unwrap();
        let core = AvatarCore { level: 20, exp: 300, promote_level: 1, born: NOW };
        harness.world.entity_mut(aether).insert(core);
        let mut saved_depots = harness.world.get::<AvatarDepots>(aether).unwrap().clone();
        let skill = saved_depots.depots.get_mut(&SkillDepotId(9001)).unwrap();
        skill.skill_levels.insert(SkillId(90011), 4);
        harness
            .world
            .entity_mut(aether)
            .insert(saved_depots.clone());
        let choose = ChooseAvatar(Guid::new(UID, 1));
        harness.world.entity_mut(player).insert(choose);

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);
        let world = &restored.world;
        let aether = by_id(world, restored.player, AETHER).unwrap();
        assert_eq!(world.get::<AvatarCore>(aether), Some(&core));
        assert_eq!(
            world.get::<ObjectGuid>(aether),
            Some(&ObjectGuid(Guid::new(UID, 1)))
        );
        let depots = world.get::<AvatarDepots>(aether).unwrap();
        assert_eq!(depots, &saved_depots);
        let scene = &world.get::<AvatarSceneInfo>(aether).unwrap().0;
        assert_eq!(scene.avatar_id, AETHER.0);
        let scene_weapon = scene.weapon.as_ref().unwrap();
        let shown = (scene_weapon.item_id, scene_weapon.guid);
        assert_eq!(shown, (DULL_BLADE.0, Guid::new(UID, 2).0));
        assert_eq!(scene.equip_id_list, [DULL_BLADE.0]);
        let weapon = world.get::<Equipment>(aether).unwrap().weapon.unwrap();
        assert_eq!(world.get::<EquippedBy>(weapon), Some(&EquippedBy(aether)));
        assert_eq!(world.get::<Weapon>(weapon).unwrap().item_id, DULL_BLADE);
        assert_eq!(
            world.get::<ObjectGuid>(weapon),
            Some(&ObjectGuid(Guid::new(UID, 2)))
        );
        let other = by_id(world, restored.player, OTHER_AVATAR).unwrap();
        assert_eq!(
            world.get::<ObjectGuid>(other),
            Some(&ObjectGuid(Guid::new(UID, 3)))
        );
        let choose = world.get::<ChooseAvatar>(restored.player);
        assert_eq!(choose, Some(&ChooseAvatar(Guid::new(UID, 1))));
    }

    #[test]
    fn worn_artifacts_round_trip_in_their_slots_with_their_props() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        obtain(&mut harness.world, player, AETHER, reason, AddNotify::Skip);
        let aether = by_id(&harness.world, player, AETHER).unwrap();
        let init = EquipInit::NEW_RELIQUARY;
        let report = grant_equipment(&mut harness.world, player, RELIC_NECKLACE, init);
        let necklace = report.obtained[0].guid.unwrap();
        let avatar_guid = Guid::new(UID, 1);
        let plan = check_wear(&harness.world, player, avatar_guid, necklace).unwrap();
        wear(&mut harness.world, plan);
        let worn_props = harness
            .world
            .get::<PropSources>(aether)
            .and_then(|sources| sources.get(PropSource::Equip).cloned())
            .unwrap();

        let envelope = harness.snapshot();
        let blob = &envelope.components[AVATARS.tag];
        let bin = AvatarCompBin::decode(&blob.data).unwrap();
        assert_eq!(bin.avatars[0].relic_guids, [0, necklace.0]);

        let restored = Harness::restored(&envelope, NOW, false);
        let world = &restored.world;
        let aether = by_id(world, restored.player, AETHER).unwrap();
        let relic = world.get::<Equipment>(aether).unwrap().relics[1].unwrap();
        assert_eq!(world.get::<ObjectGuid>(relic), Some(&ObjectGuid(necklace)));
        assert_eq!(world.get::<EquippedBy>(relic), Some(&EquippedBy(aether)));
        assert_eq!(world.get::<Equipment>(aether).unwrap().relics[0], None);
        let sources = world.get::<PropSources>(aether).unwrap();
        assert_eq!(sources.get(PropSource::Equip), Some(&worn_props));
        let scene = &world.get::<AvatarSceneInfo>(aether).unwrap().0;
        assert_eq!(scene.reliquary_list.len(), 1);
    }

    #[test]
    fn an_avatar_or_depot_id_of_zero_refuses_the_load() {
        for (avatar_id, depot_id) in [(0, 9001), (AETHER.0, 0)] {
            let mut harness = Harness::empty(NOW);
            let bin = AvatarCompBin {
                avatars: vec![AvatarBin {
                    guid: Guid::new(UID, 1).0,
                    avatar_id,
                    level: 1,
                    depot_id,
                    ..Default::default()
                }],
                ..Default::default()
            };

            let mut envelope = SaveEnvelope::default();
            let blob = StoredBlob {
                schema: SchemaVersion(1),
                data: bin.encode_to_vec().into(),
            };

            envelope.components.insert(AVATARS.tag.to_owned(), blob);
            let restored = harness.registry.restore_player(
                &mut harness.world,
                UID,
                &envelope,
                WorldRole::Owner,
            );
            assert!(restored.is_err(), "{avatar_id} {depot_id}");
        }
    }

    #[test]
    fn skill_cooldowns_with_the_preserve_time_left_round_trip_and_shorter_ones_drop() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            reason,
            AddNotify::Skip,
        );
        let avatar = by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        let now = harness.world.get::<PausableClock>(player).unwrap().now_ms();
        let cooling = |full_cd_ms: &[u32]| SkillCooldown {
            start_ms: now,
            full_cd_ms: full_cd_ms.iter().copied().collect(),
        };

        let cooldowns = SkillCooldowns(
            [
                (SkillId(90032), cooling(&[5_200, 6_000])),
                (SkillId(90033), cooling(&[5_100])),
            ]
            .into(),
        );
        harness.world.entity_mut(avatar).insert(cooldowns);

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);

        let avatar = by_id(&restored.world, restored.player, OTHER_AVATAR).unwrap();
        let expected = SkillCooldowns([(SkillId(90032), cooling(&[5_200, 6_000]))].into());
        assert_eq!(
            restored.world.get::<SkillCooldowns>(avatar),
            Some(&expected)
        );
    }

    #[test]
    fn official_cooldown_restore_brings_a_saved_cooldown_back_only_on_a_need_store_skill() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            reason,
            AddNotify::Skip,
        );
        let avatar = by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        let now = harness.world.get::<PausableClock>(player).unwrap().now_ms();
        let cooling = SkillCooldown { start_ms: now, full_cd_ms: [60_000].into() };
        let every = SkillCooldowns(
            [
                (SkillId(90031), cooling.clone()),
                (SkillId(90032), cooling.clone()),
            ]
            .into(),
        );
        harness.world.entity_mut(avatar).insert(every.clone());
        let envelope = harness.snapshot();

        let need_store = SkillCooldowns([(SkillId(90032), cooling)].into());
        for (need_store_only, expected) in [(false, every), (true, need_store)] {
            let mut restored = Harness::empty(NOW);
            restored
                .world
                .insert_resource(CooldownRestore { need_store_only });
            let player = restored
                .registry
                .restore_player(&mut restored.world, UID, &envelope, WorldRole::Owner)
                .unwrap();

            let avatar = by_id(&restored.world, player, OTHER_AVATAR).unwrap();
            let cooldowns = restored.world.get::<SkillCooldowns>(avatar);
            assert_eq!(cooldowns, Some(&expected), "{need_store_only}");
        }
    }

    #[test]
    fn cooling_equip_affixes_round_trip_and_finished_ones_drop() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            reason,
            AddNotify::Skip,
        );
        let avatar = by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        let wall = harness.world.resource::<WallClock>().now();
        let clock = PausableClock::new(10_000, wall);
        harness.world.entity_mut(player).insert(clock);
        let cooling = AffixCooldown { start_ms: 6_000, cd_ms: 15_000 };
        let over = AffixCooldown { start_ms: 6_000, cd_ms: 3_000 };
        let cooldowns = AffixCooldowns([(111_401, cooling), (115_402, over)].into());
        harness.world.entity_mut(avatar).insert(cooldowns);

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);

        let avatar = by_id(&restored.world, restored.player, OTHER_AVATAR).unwrap();
        let expected = AffixCooldowns([(111_401, cooling)].into());
        assert_eq!(
            restored.world.get::<AffixCooldowns>(avatar),
            Some(&expected)
        );
    }

    #[test]
    fn unlocked_talents_round_trip_in_their_depot() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            reason,
            AddNotify::Skip,
        );
        let avatar = by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        let mut saved = harness.world.get::<AvatarDepots>(avatar).unwrap().clone();
        let depot = saved.depots.get_mut(&SkillDepotId(9003)).unwrap();
        depot.talents.extend([TalentId(901), TalentId(902)]);
        harness.world.entity_mut(avatar).insert(saved.clone());

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);

        let avatar = by_id(&restored.world, restored.player, OTHER_AVATAR).unwrap();
        assert_eq!(restored.world.get::<AvatarDepots>(avatar), Some(&saved));
    }

    #[test]
    fn owned_and_worn_trace_effects_round_trip() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            reason,
            AddNotify::Skip,
        );
        let avatar = by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        let wardrobe = Wardrobe {
            trace_effects: [OTHER_TRACE, AETHER_TRACE].into_iter().collect(),
            ..Wardrobe::default()
        };

        harness.world.entity_mut(player).insert(wardrobe.clone());
        let fashion = AvatarFashion {
            trace_effect: Some(OTHER_TRACE),
            ..AvatarFashion::default()
        };

        harness.world.entity_mut(avatar).insert(fashion);

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);

        let world = &restored.world;
        assert_eq!(world.get::<Wardrobe>(restored.player), Some(&wardrobe));
        let avatar = by_id(world, restored.player, OTHER_AVATAR).unwrap();
        assert_eq!(world.get::<AvatarFashion>(avatar), Some(&fashion));
    }

    #[test]
    fn owned_and_worn_flycloaks_round_trip() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            reason,
            AddNotify::Skip,
        );
        let avatar = by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        let wardrobe = Wardrobe { flycloaks: [STARLIT].into(), ..Wardrobe::default() };
        harness.world.entity_mut(player).insert(wardrobe.clone());
        let fashion = AvatarFashion {
            flycloak: Some(STARLIT),
            ..AvatarFashion::default()
        };

        harness.world.entity_mut(avatar).insert(fashion);

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);

        let world = &restored.world;
        assert_eq!(world.get::<Wardrobe>(restored.player), Some(&wardrobe));
        let avatar = by_id(world, restored.player, OTHER_AVATAR).unwrap();
        assert_eq!(world.get::<AvatarFashion>(avatar), Some(&fashion));
    }

    #[test]
    fn owned_and_worn_weapon_skins_and_owned_poses_round_trip() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            reason,
            AddNotify::Skip,
        );
        let avatar = by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        let wardrobe = Wardrobe {
            weapon_skins: [SWORD_SKIN, BOW_SKIN].into_iter().collect(),
            photograph_poses: [PhotographPoseId(10304)].into_iter().collect(),
            ..Wardrobe::default()
        };

        harness.world.entity_mut(player).insert(wardrobe.clone());
        let fashion = AvatarFashion {
            weapon_skin: Some(SWORD_SKIN),
            ..AvatarFashion::default()
        };

        harness.world.entity_mut(avatar).insert(fashion);

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);

        let world = &restored.world;
        assert_eq!(world.get::<Wardrobe>(restored.player), Some(&wardrobe));
        let avatar = by_id(world, restored.player, OTHER_AVATAR).unwrap();
        assert_eq!(world.get::<AvatarFashion>(avatar), Some(&fashion));
        let scene = &world.get::<AvatarSceneInfo>(avatar).unwrap().0;
        assert_eq!(scene.weapon_skin_id, SWORD_SKIN.0);
    }

    #[test]
    fn extra_props_round_trip_and_rebuild_the_extra_source() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        obtain(
            &mut harness.world,
            player,
            AETHER,
            ActionReasonType::ADD_AVATAR,
            AddNotify::Skip,
        );
        let aether = by_id(&harness.world, player, AETHER).unwrap();
        let extra = AvatarExtraProps([(EXTRA_PROP, 1)].into());
        harness.world.entity_mut(aether).insert(extra.clone());

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);

        let world = &restored.world;
        let aether = by_id(world, restored.player, AETHER).unwrap();
        assert_eq!(world.get::<AvatarExtraProps>(aether), Some(&extra));
        let sources = world.get::<PropSources>(aether).unwrap();
        let props = &sources.get(PropSource::Extra).unwrap().0;
        assert_eq!(props, &[(FightProp::BaseAttack, 3.0)]);
    }

    #[test]
    fn the_focus_mark_round_trips_and_the_anim_hash_does_not() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        for avatar_id in [AETHER, OTHER_AVATAR] {
            obtain(
                &mut harness.world,
                player,
                avatar_id,
                reason,
                AddNotify::Skip,
            );
        }

        let focused = by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        harness.world.entity_mut(focused).insert(AvatarFocus(true));
        harness.world.entity_mut(focused).insert(AnimHash(7));

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);

        let world = &restored.world;
        let focused = by_id(world, restored.player, OTHER_AVATAR).unwrap();
        let other = by_id(world, restored.player, AETHER).unwrap();
        assert_eq!(world.get::<AvatarFocus>(focused), Some(&AvatarFocus(true)));
        assert_eq!(world.get::<AvatarFocus>(other), None);
        assert_eq!(world.get::<AnimHash>(focused), None);
    }

    #[test]
    fn owned_and_worn_costumes_round_trip() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            reason,
            AddNotify::Skip,
        );
        let avatar = by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        let wardrobe = Wardrobe {
            costumes: [OTHER_COSTUME, AETHER_COSTUME].into_iter().collect(),
            ..Wardrobe::default()
        };

        harness.world.entity_mut(player).insert(wardrobe.clone());
        let fashion = AvatarFashion {
            costume: Some(OTHER_COSTUME),
            ..AvatarFashion::default()
        };

        harness.world.entity_mut(avatar).insert(fashion);

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);

        let world = &restored.world;
        assert_eq!(world.get::<Wardrobe>(restored.player), Some(&wardrobe));
        let avatar = by_id(world, restored.player, OTHER_AVATAR).unwrap();
        assert_eq!(world.get::<AvatarFashion>(avatar), Some(&fashion));
        let scene = &world.get::<AvatarSceneInfo>(avatar).unwrap().0;
        assert_eq!(scene.costume_id, OTHER_COSTUME.0);
    }

    #[test]
    fn equipment_links_survive_a_load_in_either_tag_order() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        obtain(&mut harness.world, player, AETHER, reason, AddNotify::Skip);
        let init = EquipInit::NEW_RELIQUARY;
        let report = grant_equipment(&mut harness.world, player, RELIC_NECKLACE, init);
        let necklace = report.obtained[0].guid.unwrap();
        let plan = check_wear(&harness.world, player, Guid::new(UID, 1), necklace).unwrap();
        wear(&mut harness.world, plan);
        let mut envelope = harness.snapshot();
        let avatars = envelope.components[AVATARS.tag].clone();
        // Tags load in byte order, so this one loads after the item part.
        let late = PersistEntry { tag: "player-core/zz-avatars", ..AVATARS };
        envelope.components.insert(late.tag.to_owned(), avatars);

        for avatars in [AVATARS, late] {
            let mut registrar = Registrar::new();
            registrar.persist(avatars);
            registrar.persist(crate::item::ITEMS);
            let registry = registrar.finish().unwrap();
            let mut world = Harness::empty(NOW).world;
            let role = WorldRole::Owner;
            let player = registry
                .restore_player(&mut world, UID, &envelope, role)
                .unwrap();

            let aether = world
                .resource::<GuidIndex>()
                .get(Guid::new(UID, 1))
                .unwrap();
            let equipment = world.get::<Equipment>(aether).unwrap();
            let weapon = equipment.weapon.unwrap();
            let relic = equipment.relics[1].unwrap();
            assert_eq!(world.get::<ObjectGuid>(relic), Some(&ObjectGuid(necklace)));
            assert_eq!(world.get::<EquippedBy>(relic), Some(&EquippedBy(aether)));
            assert_eq!(world.get::<EquippedBy>(weapon), Some(&EquippedBy(aether)));
            assert_eq!(world.get::<Weapon>(weapon).unwrap().item_id, DULL_BLADE);
            assert_eq!(
                owner_of(&world, relic).map(|(owner, _)| owner),
                Some(player)
            );
        }
    }

    #[test]
    fn a_round_trip_keeps_every_depot_of_a_traveler() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        set_born_data(&mut harness.world, player, AETHER, "Aether").unwrap();
        harness.settle();
        let aether = by_id(&harness.world, player, AETHER).unwrap();
        let plan = check_change_element_to(&harness.world, player, ElementType::Wind).unwrap();
        change_element(&mut harness.world, plan);
        let mut saved = harness.world.get::<AvatarDepots>(aether).unwrap().clone();
        let wind = saved.depots.get_mut(&AETHER_WIND_DEPOT).unwrap();
        wind.talents.insert(TalentId(901));
        harness.world.entity_mut(aether).insert(saved.clone());
        assert_eq!(saved.depots.len(), 2);

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);

        let aether = by_id(&restored.world, restored.player, AETHER).unwrap();
        let depots = restored.world.get::<AvatarDepots>(aether).unwrap();
        assert_eq!(depots, &saved);
        assert_eq!(depots.current, AETHER_WIND_DEPOT);
    }

    #[test]
    fn a_mirror_round_trips_with_its_kind_and_gear() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        obtain(&mut harness.world, player, AETHER, reason, AddNotify::Skip);
        let source = Guid::new(UID, 1);
        let init = EquipInit::NEW_RELIQUARY;
        let report = grant_equipment(&mut harness.world, player, RELIC_NECKLACE, init);
        let necklace = report.obtained[0].guid.unwrap();
        let plan = check_wear(&harness.world, player, source, necklace).unwrap();
        wear(&mut harness.world, plan);
        let kind = SnapshotKind::TEAM_CHAIN_ACTIVITY;
        let copy = snapshot(&mut harness.world, player, source, kind).unwrap();
        let copied = harness.world.resource::<GuidIndex>().get(copy).unwrap();
        let core = *harness.world.get::<AvatarCore>(copied).unwrap();
        let relic = harness.world.get::<Equipment>(copied).unwrap().relics[1].unwrap();
        let relic = harness.world.get::<Reliquary>(relic).unwrap().clone();

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);

        let world = &restored.world;
        let player = restored.player;
        assert_eq!(mirror_of(world, player, source, kind), Some(copy));
        let copied = world.resource::<GuidIndex>().get(copy).unwrap();
        assert_eq!(world.get::<AvatarCore>(copied), Some(&core));
        let gear = *world.get::<Equipment>(copied).unwrap();
        let weapon = gear.weapon.unwrap();
        assert_eq!(world.get::<Weapon>(weapon).unwrap().item_id, DULL_BLADE);
        assert!(world.get::<TrialEquip>(weapon).is_some());
        let necklace_copy = gear.relics[1].unwrap();
        assert_eq!(world.get::<Reliquary>(necklace_copy), Some(&relic));
        assert_eq!(
            world.get::<EquippedBy>(necklace_copy),
            Some(&EquippedBy(copied))
        );
        assert_eq!(
            by_id(world, player, AETHER),
            world.resource::<GuidIndex>().get(source)
        );
        let scene = &world.get::<AvatarSceneInfo>(copied).unwrap().0;
        assert_eq!(scene.reliquary_list.len(), 1);
    }

    #[test]
    fn a_mirror_being_recalled_is_not_saved() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        obtain(&mut harness.world, player, AETHER, reason, AddNotify::Skip);
        let source = Guid::new(UID, 1);
        let kind = SnapshotKind::MIST_TRIAL_ACTIVITY;
        snapshot(&mut harness.world, player, source, kind).unwrap();
        remove_kind(&mut harness.world, player, kind);

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);

        let world = &restored.world;
        assert_eq!(mirror_of(world, restored.player, source, kind), None);
        assert!(by_id(world, restored.player, AETHER).is_some());
    }
}
