//! `watcher-report --pack <dir> [--json]`: the global watchers' trigger types over a pack, offline.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use open_shen_player_watcher::report::{render_json, render_text, report};
use open_shen_resources::{Area, ResourcePack, ResourcesConfig};

pub const SUBCOMMAND: &str = "watcher-report";

const USAGE: &str = "usage: watcher-report --pack <dir or zip> [--json]";

#[derive(Debug, PartialEq, Eq)]
pub struct ReportArgs {
    pub pack: PathBuf,
    pub json: bool,
}

/// The arguments after the subcommand name.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<ReportArgs, String> {
    let mut args = args.into_iter();
    let (mut pack, mut json) = (None, false);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--pack") => pack = Some(PathBuf::from(args.next().ok_or("--pack needs a path")?)),
            Some("--json") => json = true,
            _ => return Err(format!("unknown argument {}", arg.to_string_lossy())),
        }
    }

    let pack = pack.ok_or("--pack is required")?;
    Ok(ReportArgs { pack, json })
}

/// Exits 2 on bad arguments, 1 when the pack load fails.
pub fn run(args: impl IntoIterator<Item = OsString>) -> ExitCode {
    let args = match parse(args) {
        Ok(args) => args,
        Err(error) => {
            eprintln!("{error}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let config = ResourcesConfig { path: args.pack };
    let data = match ResourcePack::load(&config, &[Area::Watcher]) {
        Ok(data) => data,
        Err(error) => {
            eprintln!("pack: {error}");
            return ExitCode::FAILURE;
        }
    };

    let lines = report(&data);
    let text = if args.json {
        render_json(data.client_version(), &lines)
    } else {
        let mut text = String::new();
        render_text(data.client_version(), &lines, &mut text);
        text
    };
    println!("{}", text.trim_end());
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn the_arguments_read_the_pack_and_json_flags() {
        let parsed = parse(args(&["--pack", "packs/7.2.0", "--json"]));

        assert_eq!(
            parsed,
            Ok(ReportArgs {
                pack: PathBuf::from("packs/7.2.0"),
                json: true,
            })
        );
    }

    #[test]
    fn a_missing_pack_or_a_stray_argument_is_refused() {
        assert!(parse(args(&["--json"])).is_err());
        assert!(parse(args(&["--pack"])).is_err());
        assert!(parse(args(&["--pack", "p", "--main", "351"])).is_err());
    }
}
