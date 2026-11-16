use std::process::ExitCode;

use open_shen_node::{load_config, run};
use open_shen_transport::ServiceKind;

fn main() -> ExitCode {
    open_shen_bootstrap::main(ServiceKind::Node, load_config, run)
}
