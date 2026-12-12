use std::process::ExitCode;

use open_shen_node::{load_config, run};
use open_shen_transport::ServiceKind;

fn main() -> ExitCode {
    open_shen_bootstrap::main_with(ServiceKind::Node, PREPARE, load_config, run)
}

#[cfg(feature = "plugins")]
const PREPARE: Option<open_shen_bootstrap::Prepare> = Some(open_shen_plugin_host::admit);
#[cfg(not(feature = "plugins"))]
const PREPARE: Option<open_shen_bootstrap::Prepare> = None;
