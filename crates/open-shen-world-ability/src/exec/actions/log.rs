use open_shen_ecs::prelude::*;
use open_shen_resources::ConfigAction;
use tracing::trace;

use crate::exec::{ExecCtx, ExecError};

/// `DebugLog` and `ServerMonsterLog`: official logs the config, nothing else.
pub(super) fn log(_: &mut World, ctx: &ExecCtx, action: &ConfigAction) -> Result<(), ExecError> {
    trace!("{} on {} from {}", action.type_name, ctx.target, ctx.entity);
    Ok(())
}
