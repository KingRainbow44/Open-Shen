fn main() -> std::process::ExitCode {
    open_shen_bootstrap::main_with(
        open_shen_transport::ServiceKind::Sdk,
        PREPARE,
        open_shen_sdk::load_config,
        open_shen_sdk::run,
    )
}

#[cfg(feature = "plugins")]
const PREPARE: Option<open_shen_bootstrap::Prepare> = Some(open_shen_plugin_host::admit);
#[cfg(not(feature = "plugins"))]
const PREPARE: Option<open_shen_bootstrap::Prepare> = None;
