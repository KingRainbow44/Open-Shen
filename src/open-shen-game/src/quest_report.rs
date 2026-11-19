//! `quest-report --pack <dir> [--json] [--main <id>]`: the quest gate over a pack, offline.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use open_shen_player_quest::report::{
    describe, render_json, render_main_json, render_text, report,
};
use open_shen_player_quest::{Startability, startability};
use open_shen_resources::{Area, ResourcePack, ResourcesConfig};
use open_shen_types::MainQuestId;

pub const SUBCOMMAND: &str = "quest-report";

const USAGE: &str = "usage: quest-report --pack <dir or zip> [--json] [--main <id>]";

#[derive(Debug, PartialEq, Eq)]
pub struct ReportArgs {
    pub pack: PathBuf,
    pub json: bool,
    pub main: Option<MainQuestId>,
}

/// The arguments after the subcommand name.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<ReportArgs, String> {
    let mut args = args.into_iter();
    let (mut pack, mut json, mut main) = (None, false, None);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--pack") => pack = Some(PathBuf::from(args.next().ok_or("--pack needs a path")?)),
            Some("--json") => json = true,
            Some("--main") => {
                let id = args.next().and_then(|id| id.to_str()?.parse().ok());
                main = Some(MainQuestId(id.ok_or("--main needs a main quest id")?));
            }
            _ => return Err(format!("unknown argument {}", arg.to_string_lossy())),
        }
    }

    let pack = pack.ok_or("--pack is required")?;
    Ok(ReportArgs { pack, json, main })
}

/// Exits 2 on bad arguments or an unknown `--main`, 1 when the pack load fails.
pub fn run(args: impl IntoIterator<Item = OsString>) -> ExitCode {
    let args = match parse(args) {
        Ok(args) => args,
        Err(error) => {
            eprintln!("{error}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let config = ResourcesConfig { path: args.pack };
    let data = match ResourcePack::load(&config, &[Area::Quest]) {
        Ok(data) => data,
        Err(error) => {
            eprintln!("pack: {error}");
            return ExitCode::FAILURE;
        }
    };
    let plugins = match crate::builder::GameBuilder::stock().assemble() {
        Ok(built) => built.registry.plugins().to_vec(),
        Err(error) => {
            eprintln!("plugins: {error}");
            return ExitCode::FAILURE;
        }
    };

    let text = match args.main {
        Some(main) => match one_main(&data, main, &plugins, args.json) {
            Ok(text) => text,
            Err(error) => {
                eprintln!("{error}");
                return ExitCode::from(2);
            }
        },
        None if args.json => render_json(&report(&data, &plugins)),
        None => {
            let mut text = String::new();
            render_text(&report(&data, &plugins), &mut text);
            text
        }
    };
    println!("{}", text.trim_end());
    ExitCode::SUCCESS
}

fn one_main(
    data: &ResourcePack,
    main: MainQuestId,
    plugins: &[&str],
    json: bool,
) -> Result<String, String> {
    if data.quest().mains.get(main).is_none() {
        return Err(format!("main {main} is not in MainQuestExcelConfigData"));
    }

    let startability = startability(data.quest(), main, plugins);
    if json {
        return Ok(render_main_json(main, &startability));
    }

    Ok(match startability {
        Startability::Startable => format!("main {main}: startable"),
        Startability::Blocked(reasons) => {
            let reasons: Vec<String> = reasons.iter().map(describe).collect();
            format!("main {main}: {}", reasons.join(", "))
        }
    })
}

#[cfg(test)]
mod tests {
    use open_shen_resources::QuestTables;

    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn the_arguments_read_the_pack_json_and_main_flags() {
        let parsed = parse(args(&["--pack", "packs/7.2.0", "--json", "--main", "351"]));

        assert_eq!(
            parsed,
            Ok(ReportArgs {
                pack: PathBuf::from("packs/7.2.0"),
                json: true,
                main: Some(MainQuestId(351)),
            })
        );
    }

    #[test]
    fn a_main_missing_from_the_pack_is_refused() {
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_quest(QuestTables::default());

        assert!(one_main(&pack, MainQuestId(351), &[], false).is_err());
        assert!(one_main(&pack, MainQuestId(351), &[], true).is_err());
    }

    #[test]
    fn a_missing_pack_or_a_stray_argument_is_refused() {
        assert!(parse(args(&["--json"])).is_err());
        assert!(parse(args(&["--pack", "p", "--main", "x"])).is_err());
        assert!(parse(args(&["--pack", "p", "--live"])).is_err());
    }
}
