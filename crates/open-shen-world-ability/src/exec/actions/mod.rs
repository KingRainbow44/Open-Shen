//! Stage 1 actions the server runs itself.

mod hp;
mod log;
mod skill;
pub(crate) mod stamina;
mod values;

pub(crate) use stamina::change_avatar_stamina;

use open_shen_resources::ActionKind;

use crate::exec::{ActionFn, Executors};

pub(super) fn register(executors: &mut Executors) {
    let own: [(ActionKind, ActionFn); 9] = [
        (ActionKind::AvatarSkillStart, skill::avatar_skill_start),
        (ActionKind::DebugLog, log::log),
        (ActionKind::DeductStamina, stamina::deduct_stamina),
        (ActionKind::HealHp, hp::heal_hp),
        (ActionKind::LoseHp, hp::lose_hp),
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
