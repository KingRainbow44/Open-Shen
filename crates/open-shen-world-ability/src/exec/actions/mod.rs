//! Actions the server runs itself.

mod affix;
mod buff;
mod capture;
mod climate;
mod cook;
mod hp;
mod item;
mod level_bank;
mod log;
mod nod_krai;
mod phlogiston;
mod regional_play;
mod skill;
pub(crate) mod stamina;
mod tag;
mod train;
mod values;

pub use affix::{equip_affix_list, notify_affix_cooldowns};
#[cfg(test)]
pub(crate) use buff::resistance::attach_resistance;
pub(crate) use buff::resistance::{ResistanceContext, detach_resistances, state_duration_ratio};
pub use capture::AvatarCaptureRequested;
pub use cook::AbilityCookRequested;
pub use hp::debt::HpDebtHooks;
pub(crate) use hp::land_heal;
pub use item::UseItemFromAbility;
pub use nod_krai::add_magnet_power;
pub(crate) use nod_krai::seed_team_power;
pub use regional_play::RegionalPlayVarHooks;
pub use skill::AvatarSkillStarted;
pub(crate) use skill::cooldown::modify_skill_cd_by_modifier_count;
pub(crate) use stamina::change_avatar_stamina;
pub use tag::EntityTags;
pub(crate) use tag::entity_info;
pub use train::PlayerTrainCalled;
pub(crate) use values::top_owner;
pub use values::{modifier_applier, set_server_override};

use open_shen_resources::ActionKind;

use crate::exec::{ActionFn, Executors};

pub(super) fn register(executors: &mut Executors) {
    let own: [(ActionKind, ActionFn); 52] = [
        (ActionKind::AddClimateMeter, climate::add_climate_meter),
        (ActionKind::AddHpDebts, hp::debt::add_hp_debts),
        (
            ActionKind::AddRegionalPlayVarValue,
            regional_play::add_regional_play_var,
        ),
        (ActionKind::AddServerBuff, buff::add_server_buff),
        (
            ActionKind::AttachAbilityStateResistance,
            buff::resistance::attach_ability_state_resistance,
        ),
        (ActionKind::AttackByEnergy, hp::attack_by_energy),
        (
            ActionKind::AvatarShareCdSkillStart,
            skill::cooldown::avatar_share_cd_skill_start,
        ),
        (ActionKind::AvatarSkillStart, skill::avatar_skill_start),
        (
            ActionKind::CallPlayerSnezhnayaTrain,
            train::call_player_snezhnaya_train,
        ),
        (
            ActionKind::CaptureAnimalByAvatar,
            capture::capture_animal_by_avatar,
        ),
        (
            ActionKind::ChangeEnviroWeather,
            climate::change_enviro_weather,
        ),
        (ActionKind::ChangeMagnetPower, nod_krai::change_magnet_power),
        (ActionKind::ChangePhlogiston, phlogiston::change_phlogiston),
        (ActionKind::ChangeTag, tag::change_tag),
        (ActionKind::ClearShareCd, skill::cooldown::clear_share_cd),
        (ActionKind::CopyGlobalValue, values::copy_global_value),
        (ActionKind::DebugLog, log::log),
        (ActionKind::DeductStamina, stamina::deduct_stamina),
        (ActionKind::EquipAffixStart, affix::equip_affix_start),
        (
            ActionKind::ForceCancelAbsorbThrow,
            nod_krai::force_cancel_carry,
        ),
        (
            ActionKind::ForceCancelAbsorbThrowGadget,
            nod_krai::force_cancel_carry,
        ),
        (
            ActionKind::ForceCancelTeamAbsorbThrow,
            nod_krai::force_cancel_carry,
        ),
        (ActionKind::GetFightProperty, values::get_fight_property),
        (
            ActionKind::GetTeamTotalMaxEnergyToOverrideMap,
            values::get_team_total_max_energy,
        ),
        (ActionKind::HealHp, hp::heal_hp),
        (ActionKind::LevelBankAddStuff, level_bank::add_stuff),
        (ActionKind::LevelBankClearZone, level_bank::clear_zone),
        (ActionKind::LevelBankRemoveStuff, level_bank::remove_stuff),
        (ActionKind::LoseHp, hp::lose_hp),
        (
            ActionKind::ManipulateDiveStamina,
            stamina::manipulate_dive_stamina,
        ),
        (
            ActionKind::ModifyAvatarSkillCd,
            skill::cooldown::modify_avatar_skill_cd,
        ),
        (ActionKind::ReduceHpDebts, hp::debt::reduce_hp_debts),
        (ActionKind::RemoveServerBuff, buff::remove_server_buff),
        (
            ActionKind::RequestEscoffierFood,
            cook::request_escoffier_food,
        ),
        (
            ActionKind::ResetAbilitySpecial,
            values::reset_ability_special,
        ),
        (
            ActionKind::ResetClimateMeter,
            climate::reset_climate_meter_of_target,
        ),
        (ActionKind::ReviveAvatar, hp::revive::revive_avatar),
        (ActionKind::ReviveDeadAvatar, hp::revive::revive_dead_avatar),
        (ActionKind::ReviveElemEnergy, skill::revive_elem_energy),
        (ActionKind::ReviveStamina, stamina::revive_stamina),
        (ActionKind::ServerMonsterLog, log::log),
        (ActionKind::SetCrashDamage, values::set_crash_damage),
        (
            ActionKind::SetGlobalValueByTargetDistance,
            values::set_global_value_by_target_distance,
        ),
        (
            ActionKind::SetGlobalValueToOverrideMap,
            values::set_global_value_to_override_map,
        ),
        (ActionKind::SetGlobalValueV2, values::set_global_value_v2),
        (ActionKind::SetLunarisLevel, nod_krai::set_lunaris_level),
        (
            ActionKind::SetOverrideMapValue,
            values::set_override_map_value,
        ),
        (
            ActionKind::SetRandomOverrideMapValue,
            values::set_random_override_map_value,
        ),
        (
            ActionKind::SetRegionalPlayVarValue,
            regional_play::set_regional_play_var,
        ),
        (
            ActionKind::SetTeamFightPropertyToOverrideMapKey,
            values::set_team_fight_property,
        ),
        (
            ActionKind::TriggerSingleMagnet,
            nod_krai::trigger_single_magnet,
        ),
        (ActionKind::UseItem, item::use_item),
    ];
    for (kind, f) in own {
        executors
            .action(kind, f)
            .expect("one executor per ability action kind");
    }
}
