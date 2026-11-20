fn main() -> std::process::ExitCode {
    open_shen_bootstrap::main(
        open_shen_transport::ServiceKind::Admin,
        open_shen_admin::load_config,
        open_shen_admin::run,
    )
}
