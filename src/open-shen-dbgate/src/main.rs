fn main() -> std::process::ExitCode {
    open_shen_bootstrap::main(
        open_shen_transport::ServiceKind::Dbgate,
        open_shen_dbgate::load_config,
        open_shen_dbgate::run,
    )
}
