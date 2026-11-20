use open_shen_ecs::prelude::*;
use open_shen_resources::ConfigMixin;
use tracing::debug;

use crate::exec::mixins::MixinSlot;
use crate::exec::{ExecCtx, ExecError, MixinHooks};

/// Official `AbilityDebugMixin`: a log line on add and on remove.
pub(super) const HOOKS: MixinHooks = MixinHooks {
    on_invoke: None,
    on_added: Some(added),
    on_removed: Some(removed),
    on_owner_killed: None,
};

fn added(_: &mut World, ctx: &ExecCtx, _: &ConfigMixin, slot: MixinSlot) -> Result<(), ExecError> {
    debug!("[DEBUG_MIXIN] added on {} at {slot:?}", ctx.entity);
    Ok(())
}

fn removed(
    _: &mut World,
    ctx: &ExecCtx,
    _: &ConfigMixin,
    slot: MixinSlot,
) -> Result<(), ExecError> {
    debug!("[DEBUG_MIXIN] removed from {} at {slot:?}", ctx.entity);
    Ok(())
}
