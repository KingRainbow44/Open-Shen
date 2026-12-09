//! `quest-report live`: which main quests the gate blocks, as this game sees them.

use open_shen_commands::{
    ArgType, Args, CommandDef, Failure, LookupKey, Reply, Status, Text, command, literal,
};
use open_shen_player_quest::gate::report::{QuestReport, render_json, render_text, report_live};
use open_shen_types::MainQuestId;

use super::handler::Handler;
use crate::runtime::RuntimeEnv;

/// The offline report is the game binary's `quest-report` subcommand, so this one is `live`.
pub(super) fn quest_report() -> CommandDef<Handler> {
    command("quest-report", "command.questreport")
        .alias("questreport")
        .summary("Report which main quests the quest gate blocks, with this game's failed execs.")
        .then(
            literal("live")
                .summary("Report on this game's pack and plugins; json prints it as JSON.")
                .runs(Handler::Local(live))
                .optional(literal("json").value())
                .named("m", "main", ArgType::lookup(LookupKey::MainQuest)),
        )
}

fn live(env: &RuntimeEnv, args: Args) -> Result<Reply, Failure> {
    let main = args.get("main").map(|_| args.id("main")).transpose()?;
    let lines = live_report(env, args.has("json"), main.map(MainQuestId))?;

    Ok(Reply {
        status: Status::Info,
        lines: lines.into_iter().map(Text::from).collect(),
        breaks: Vec::new(),
    })
}

/// This process's view: each game counts its own failed execs.
pub(crate) fn live_report(
    env: &RuntimeEnv,
    json: bool,
    main: Option<MainQuestId>,
) -> Result<Vec<String>, Failure> {
    let failures = env.preset.quest_exec_failures();
    let mut report = report_live(&env.data, env.registry.plugins(), failures);
    if let Some(main) = main {
        if env.data.quest().mains.get(main).is_none() {
            return Err(Failure::not_found(format!(
                "No main quest has the id {main}."
            )));
        }
        report = only(report, main);
    }

    if json {
        return Ok(vec![render_json(&report)]);
    }

    let mut text = String::new();
    render_text(&report, &mut text);

    Ok(text.lines().map(str::to_owned).collect())
}

fn only(mut report: QuestReport, main: MainQuestId) -> QuestReport {
    report.blocked.retain(|(id, _)| *id == main);
    report.recovered.retain(|(id, _)| *id == main);
    if let Some(failed) = &mut report.failed_execs {
        failed.retain(|(id, _), _| *id == main);
    }

    report.mains = 1;
    report.startable = u32::from(report.blocked.is_empty());
    let reasons = report.blocked.iter().flat_map(|(_, reasons)| reasons);
    report.by_reason = reasons.map(|reason| (reason.kind(), 1)).collect();

    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::testing::{Ran, refused, run};

    fn local(line: &str) -> Args {
        match run(quest_report(), line) {
            Ran::Local(args) => args,
            Ran::Refused(lines) => panic!("{line} was refused: {lines:?}"),
            _ => panic!("{line} ran elsewhere"),
        }
    }

    #[test]
    fn quest_report_takes_live_then_an_optional_json_and_main() {
        let plain = local("quest-report live");
        let json = local("questreport LIVE json m35104");

        assert!(!plain.has("json") && plain.get("main").is_none());
        assert!(json.has("json"));
        assert_eq!(json.id("main"), Ok(35104));
        assert_eq!(local("quest-report live main=351").id("main"), Ok(351));
    }

    #[test]
    fn quest_report_refuses_the_retired_flags() {
        for line in [
            "quest-report",
            "quest-report --live",
            "quest-report live --json",
            "quest-report live --main 351",
        ] {
            assert!(
                refused(quest_report(), line).starts_with("Error: "),
                "{line}"
            );
        }
    }
}
