//! Stage 1 actions the server runs itself.

mod debt;
mod hp;
mod log;
mod revive;
mod skill;
pub(crate) mod stamina;
mod values;

pub use debt::HpDebtHooks;
pub(crate) use stamina::change_avatar_stamina;

use open_shen_resources::ActionKind;

use crate::exec::{ActionFn, Executors};

pub(super) fn register(executors: &mut Executors) {
    let own: [(ActionKind, ActionFn); 13] = [
        (ActionKind::AddHpDebts, debt::add_hp_debts),
        (ActionKind::AvatarSkillStart, skill::avatar_skill_start),
        (ActionKind::DebugLog, log::log),
        (ActionKind::DeductStamina, stamina::deduct_stamina),
        (ActionKind::HealHp, hp::heal_hp),
        (ActionKind::LoseHp, hp::lose_hp),
        (ActionKind::ReduceHpDebts, debt::reduce_hp_debts),
        (ActionKind::ReviveAvatar, revive::revive_avatar),
        (ActionKind::ReviveDeadAvatar, revive::revive_dead_avatar),
        (ActionKind::ReviveElemEnergy, skill::revive_elem_energy),
        (ActionKind::ReviveStamina, stamina::revive_stamina),
        (ActionKind::ServerMonsterLog, log::log),
        (
            ActionKind::SetOverrideMapValue,
            values::set_override_map_value,
        ),
    ];
    for (kind, f) in own {
        executors
            .action(kind, f)
            .expect("one executor per ability action kind");
    }
}
