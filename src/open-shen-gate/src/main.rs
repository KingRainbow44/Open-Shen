fn main() -> std::process::ExitCode {
    open_shen_bootstrap::main(
        open_shen_transport::ServiceKind::Gate,
        open_shen_gate::load_config,
        open_shen_gate::run,
    )
}
