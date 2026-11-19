fn main() -> std::process::ExitCode {
    open_shen_bootstrap::main(
        open_shen_transport::ServiceKind::Multi,
        open_shen_multi::load_config,
        open_shen_multi::run,
    )
}
