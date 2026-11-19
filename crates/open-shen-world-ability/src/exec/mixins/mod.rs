//! Stage 1 mixins the server runs on their invokes.

mod stamina;

use open_shen_resources::MixinKind;

use crate::exec::Executors;

pub(super) fn register(executors: &mut Executors) {
    executors
        .mixin(MixinKind::CostStamina, stamina::cost_stamina)
        .expect("one executor per ability mixin kind");
}
