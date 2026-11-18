fn main() -> std::process::ExitCode {
    open_shen_bootstrap::main(
        open_shen_transport::ServiceKind::Sdk,
        open_shen_sdk::load_config,
        open_shen_sdk::run,
    )
}
