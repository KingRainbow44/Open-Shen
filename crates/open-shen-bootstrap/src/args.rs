use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerArgs {
    pub config: Option<PathBuf>,
    pub mode: RunMode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunMode {
    Serve,
    Health,
    Help,
    Version,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ArgsError {
    #[error("`--config` needs a path")]
    MissingConfigPath,
    #[error("unknown argument `{0}`")]
    Unknown(String),
}

/// Takes the arguments after the program name.
pub fn parse_args(args: impl IntoIterator<Item = OsString>) -> Result<ServerArgs, ArgsError> {
    let mut parsed = ServerArgs {
        config: None,
        mode: RunMode::Serve,
    };
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--config") => {
                let path = args.next().ok_or(ArgsError::MissingConfigPath)?;
                parsed.config = Some(path.into());
            }
            Some("--health") => parsed.mode = RunMode::Health,
            Some("--help") => parsed.mode = RunMode::Help,
            Some("--version") => parsed.mode = RunMode::Version,
            _ => return Err(ArgsError::Unknown(arg.to_string_lossy().into_owned())),
        }
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<ServerArgs, ArgsError> {
        parse_args(args.iter().map(OsString::from))
    }

    #[test]
    fn args_accept_config_and_health_and_reject_anything_else() {
        assert_eq!(
            parse(&[]).unwrap(),
            ServerArgs {
                config: None,
                mode: RunMode::Serve
            }
        );
        assert_eq!(
            parse(&["--config", "a.toml", "--health"]).unwrap(),
            ServerArgs {
                config: Some("a.toml".into()),
                mode: RunMode::Health
            }
        );
        assert_eq!(parse(&["--help"]).unwrap().mode, RunMode::Help);
        assert_eq!(parse(&["--version"]).unwrap().mode, RunMode::Version);
        assert_eq!(
            parse(&["--config"]).unwrap_err(),
            ArgsError::MissingConfigPath
        );
        for unknown in ["--verbose", "serve", "--config=a.toml", "-c"] {
            assert_eq!(
                parse(&[unknown]).unwrap_err(),
                ArgsError::Unknown(unknown.into())
            );
        }
    }
}
