fn main() -> std::process::ExitCode {
    open_shen_bootstrap::main(
        open_shen_transport::ServiceKind::Dispatch,
        open_shen_dispatch::load_config,
        open_shen_dispatch::run,
    )
}
