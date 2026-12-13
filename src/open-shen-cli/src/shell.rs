//! `shell`: command lines typed against the admin API, completed on Tab.

use std::borrow::Cow;
use std::cell::RefCell;
use std::io::{self, Write};
use std::process::ExitCode;
use std::time::Duration;

use open_shen_admin_api::v1;
use open_shen_commands::error::closest;
use open_shen_commands::reader::read;
use open_shen_commands::registry::help::paged;
use open_shen_commands::render::{ColorDepth, ansi};
use open_shen_commands::tree::localized;
use open_shen_commands::{
    ErrorKind, Expectation, HelpLayout, Reply as Styled, Status as ReplyStatus, Text,
};
use rustyline::completion::{Completer, Pair};
use rustyline::error::ReadlineError;
use rustyline::highlight::Highlighter;
use rustyline::hint::{Hint, Hinter};
use rustyline::history::MemHistory;
use rustyline::validate::Validator;
use rustyline::{CompletionType, Config, Editor, Helper};
use tokio::runtime::Runtime;
use tonic::{Response, Status};

use crate::{Client, error_line, locale, message, output};

/// Tab blocks the editor while it waits, and raw mode swallows Ctrl-C.
const SUGGEST_DEADLINE: Duration = Duration::from_secs(2);

/// What the shell does with a typed line; `help` and `target` never reach the server.
#[derive(Debug, PartialEq, Eq)]
enum Input {
    Nothing,
    Exit,
    /// The words after `help`: none, a page, or a command and its subcommands.
    Help(Vec<String>),
    ShowTarget,
    Aim(u32),
    ForgetTarget,
    /// What `target` was given instead of a uid or `off`.
    BadTarget(String),
    Run,
}

/// The editor's helper: the admin API calls and the line's remembered target.
struct Shell<'r> {
    runtime: &'r Runtime,
    client: Client,
    region: String,
    target: Option<u32>,
    color: Option<ColorDepth>,
    /// The argument shape the last Tab found, for the line and cursor it was pressed at.
    shape: RefCell<Option<(String, usize, String)>>,
}

/// Shown after the cursor only; the Right arrow must not type it into the line.
struct Shape(String);

/// Reads lines until Ctrl-D or `exit`, each run on the region with the remembered target.
pub fn run(runtime: &Runtime, client: Client, region: String, target: Option<u32>) -> ExitCode {
    let config = Config::builder()
        .completion_type(CompletionType::List)
        .auto_add_history(true)
        .build();
    let mut editor = match Editor::with_history(config, MemHistory::new()) {
        Ok(editor) => editor,
        Err(error) => {
            let failed = message(
                "operator-cli-editor-failed",
                &[("error", error.to_string().into())],
            );
            eprintln!("{}", error_line(&failed));
            return ExitCode::FAILURE;
        }
    };

    let color = output::color(&io::stdout());
    let shape = RefCell::new(None);
    editor.set_helper(Some(Shell {
        runtime,
        client,
        region,
        target,
        color,
        shape,
    }));

    loop {
        let shell = editor.helper().expect("the editor was given the shell");
        let prompt = prompt(shell.target);
        let line = match editor.readline(&prompt) {
            Ok(line) => line,
            Err(ReadlineError::Interrupted) => continue,
            Err(ReadlineError::Eof) => return ExitCode::SUCCESS,
            Err(error) => {
                let failed = message(
                    "operator-cli-line-unread",
                    &[("error", error.to_string().into())],
                );
                eprintln!("{}", error_line(&failed));
                return ExitCode::FAILURE;
            }
        };

        if input(&line) == Input::Exit {
            return ExitCode::SUCCESS;
        }

        let shell = editor.helper_mut().expect("the editor was given the shell");

        // A closed stdout ends the shell, as nobody is left to read the replies.
        for printed in shell.answer(&line) {
            if writeln!(io::stdout(), "{printed}").is_err() {
                return ExitCode::FAILURE;
            }
        }
    }
}

impl Shell<'_> {
    fn answer(&mut self, line: &str) -> Vec<String> {
        let reply = match input(line) {
            Input::Nothing | Input::Exit => return Vec::new(),
            Input::Run => return self.run_line(line),
            Input::Help(words) => match self.commands() {
                Ok(commands) => help(&commands, &words),
                Err(status) => refusal(&status),
            },
            Input::ShowTarget => aimed(self.target),
            Input::Aim(uid) => {
                self.target = Some(uid);
                Styled::success(message(
                    "operator-cli-target-set",
                    &[("uid", uid.to_string().into())],
                ))
            }
            Input::ForgetTarget => {
                self.target = None;
                Styled::success(locale().text("operator-cli-target-cleared"))
            }
            Input::BadTarget(word) => Styled::error(message(
                "operator-cli-target-invalid",
                &[("word", word.into())],
            )),
        };

        output::styled(&reply, self.color)
    }

    fn run_line(&self, line: &str) -> Vec<String> {
        let request = v1::RunCommandRequest {
            region: self.region.clone(),
            target_uid: self.target.unwrap_or_default(),
            line: line.to_owned(),
        };
        let mut client = self.client.clone();

        match self.wait(client.run_command(request)) {
            Ok(reply) => output::op_lines(&reply, self.color),
            Err(status) => output::styled(&refusal(&status), self.color),
        }
    }

    fn commands(&self) -> Result<Vec<v1::CommandEntry>, Status> {
        let request = v1::ListCommandsRequest { region: self.region.clone() };
        let mut client = self.client.clone();

        Ok(self.wait(client.list_commands(request))?.commands)
    }

    /// The call's answer, or a refusal on Ctrl-C, which would otherwise end the whole shell.
    fn wait<T>(
        &self,
        call: impl Future<Output = Result<Response<T>, Status>>,
    ) -> Result<T, Status> {
        self.runtime.block_on(async {
            tokio::select! {
                answered = call => answered.map(Response::into_inner),
                Ok(()) = tokio::signal::ctrl_c() => Err(Status::cancelled(
                    locale().text("operator-cli-wait-stopped"),
                )),
            }
        })
    }

    /// `None` when the server refuses or doesn't answer in time.
    fn suggest(&self, line: &str, pos: usize) -> Option<v1::SuggestCommandReply> {
        let request = v1::SuggestCommandRequest {
            region: self.region.clone(),
            target_uid: self.target.unwrap_or_default(),
            line: line.to_owned(),
            cursor: u32::try_from(pos).ok()?,
        };

        let mut client = self.client.clone();

        // Built inside `block_on`, as a timer made outside the runtime panics.
        let call =
            async { tokio::time::timeout(SUGGEST_DEADLINE, client.suggest_command(request)).await };
        let answered = self.runtime.block_on(call).ok()?;

        answered.ok().map(Response::into_inner)
    }
}

impl Completer for Shell<'_> {
    type Candidate = Pair;

    // A failed call completes nothing: printing its error would tear the line being typed.
    fn complete(
        &self,
        line: &str,
        pos: usize,
        _: &rustyline::Context<'_>,
    ) -> rustyline::Result<(usize, Vec<Pair>)> {
        if let Some(found) = line.get(..pos).and_then(target_candidates) {
            return Ok(found);
        }

        let Some(reply) = self.suggest(line, pos) else {
            return Ok((pos, Vec::new()));
        };

        if let Some(shape) = shape(line, pos, &reply) {
            self.shape.replace(Some((line.to_owned(), pos, shape)));

            // One blank candidate makes rustyline repaint the line, which asks `hint` for it.
            let blank = Pair { display: String::new(), replacement: String::new() };
            return Ok((pos, vec![blank]));
        }

        Ok(candidates(line, pos, reply))
    }
}

impl Hinter for Shell<'_> {
    type Hint = Shape;

    fn hint(&self, line: &str, pos: usize, _: &rustyline::Context<'_>) -> Option<Shape> {
        let shown = self.shape.borrow();
        let (at_line, at_pos, shape) = shown.as_ref()?;

        (at_line == line && *at_pos == pos).then(|| Shape(shape.clone()))
    }
}

impl Hint for Shape {
    fn display(&self) -> &str {
        &self.0
    }

    fn completion(&self) -> Option<&str> {
        None
    }
}

impl Highlighter for Shell<'_> {
    fn highlight_hint<'h>(&self, hint: &'h str) -> Cow<'h, str> {
        let Some(depth) = self.color else {
            return Cow::Borrowed(hint);
        };

        let muted = Styled::info(Text::new().muted(hint));

        Cow::Owned(ansi(&muted, depth).concat())
    }
}

impl Validator for Shell<'_> {}

impl Helper for Shell<'_> {}

fn input(line: &str) -> Input {
    // An open quote goes on, so the server answers with where it opens.
    let Ok(words) = read(line) else {
        return Input::Run;
    };
    let Some((first, rest)) = words.split_first() else {
        return Input::Nothing;
    };
    if first.quoted {
        return Input::Run;
    }

    let name = first.text.strip_prefix(['/', '!']).unwrap_or(&first.text);
    if name.eq_ignore_ascii_case("help") {
        return Input::Help(rest.iter().map(|word| word.text.clone()).collect());
    }
    let quits = name.eq_ignore_ascii_case("exit") || name.eq_ignore_ascii_case("quit");
    if quits && rest.is_empty() {
        return Input::Exit;
    }
    if !is_target(name) {
        return Input::Run;
    }

    match rest {
        [] => Input::ShowTarget,
        [word] if word.text.eq_ignore_ascii_case("off") => Input::ForgetTarget,
        [word] => uid(&word.text).map_or_else(|| Input::BadTarget(word.text.clone()), Input::Aim),
        words => {
            let texts: Vec<&str> = words.iter().map(|word| word.text.as_str()).collect();
            Input::BadTarget(texts.join(" "))
        }
    }
}

fn is_target(name: &str) -> bool {
    name.eq_ignore_ascii_case("target") || name.eq_ignore_ascii_case("t")
}

/// `100000001` or `@100000001`; 0 is the API's "no target".
fn uid(word: &str) -> Option<u32> {
    let digits = word.strip_prefix('@').unwrap_or(word);
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }

    digits.parse().ok().filter(|uid| *uid != 0)
}

/// `target`'s word, completed here as the server would offer names `target` refuses.
fn target_candidates(before: &str) -> Option<(usize, Vec<Pair>)> {
    let (name, rest) = before.trim_start().split_once(char::is_whitespace)?;
    let name = name.strip_prefix(['/', '!']).unwrap_or(name);
    if !is_target(name) {
        return None;
    }

    let typed = rest.trim_start();
    let start = before.len() - typed.len();
    let one_word = !typed.contains(char::is_whitespace);
    let off = (one_word && "off".starts_with(&typed.to_ascii_lowercase())).then(|| Pair {
        display: "off".to_owned(),
        replacement: "off".to_owned(),
    });

    Some((start, off.into_iter().collect()))
}

fn prompt(target: Option<u32>) -> String {
    match target {
        Some(uid) => format!("@{uid} > "),
        None => "> ".to_owned(),
    }
}

fn aimed(target: Option<u32>) -> Styled {
    match target {
        Some(uid) => Styled::info(message(
            "operator-cli-target",
            &[("uid", uid.to_string().into())],
        )),
        None => Styled::info(locale().text("operator-cli-target-none")),
    }
}

/// `help [page]` over every command, or `help <command> [subcommand...]` over one.
fn help(commands: &[v1::CommandEntry], words: &[String]) -> Styled {
    let shown = match words {
        [] => listed(commands, 1),
        [page] if is_page(page) => listed(commands, page.parse().unwrap_or(u32::MAX)),
        [name, subcommands @ ..] => described(commands, name, subcommands),
    };

    shown.unwrap_or_else(|kind| Styled::error(kind.to_string()))
}

fn is_page(word: &str) -> bool {
    !word.is_empty() && word.bytes().all(|byte| byte.is_ascii_digit())
}

fn named(entry: &v1::CommandEntry, name: &str) -> bool {
    let mut names = std::iter::once(&entry.name).chain(&entry.aliases);

    names.any(|known| known.eq_ignore_ascii_case(name))
}

/// A page of every command, alphabetical, by its shortest usage and summary.
fn listed(commands: &[v1::CommandEntry], page: u32) -> Result<Styled, ErrorKind> {
    if commands.is_empty() {
        return Ok(Styled::info(locale().text("operator-cli-no-commands")));
    }

    let mut sorted: Vec<&v1::CommandEntry> = commands.iter().collect();
    sorted.sort_by(|a, b| a.name.cmp(&b.name));
    let lines = sorted.into_iter().map(summary_line).collect();

    paged(lines, Vec::new(), HelpLayout::Terminal, page)
}

fn summary_line(entry: &v1::CommandEntry) -> Text {
    let shortest = entry.usage.iter().min_by_key(|usage| usage.len());
    let line = usage_line(shortest.unwrap_or(&entry.name));

    match entry.summary.is_empty() {
        true => line,
        false => line.plain("  ").muted(localized(&entry.summary, locale())),
    }
}

/// One command's usage lines, narrowed to those whose fixed words start with `subcommands`.
fn described(
    commands: &[v1::CommandEntry],
    name: &str,
    subcommands: &[String],
) -> Result<Styled, ErrorKind> {
    let Some(entry) = commands.iter().find(|entry| named(entry, name)) else {
        let names = commands
            .iter()
            .flat_map(|entry| std::iter::once(&entry.name).chain(&entry.aliases));
        let closest = closest(name, names.map(String::as_str));
        return Err(ErrorKind::UnknownCommand { name: name.into(), closest });
    };

    let mut usage: Vec<&str> = entry.usage.iter().map(String::as_str).collect();
    for (depth, word) in subcommands.iter().enumerate() {
        let is_word = |line: &&str| {
            literal(line, depth).is_some_and(|fixed| fixed.eq_ignore_ascii_case(word))
        };
        if !usage.iter().any(is_word) {
            return Err(unknown_subcommand(&usage, depth, word));
        }

        usage.retain(is_word);
    }

    let mut lines = Vec::new();
    if !entry.summary.is_empty() {
        lines.push(Text::from(localized(&entry.summary, locale()).as_ref()));
    }

    lines.extend(usage.iter().map(|usage| usage_line(usage)));
    if !entry.aliases.is_empty() {
        let aliases = [("aliases", entry.aliases.join(", ").into())];
        lines.push(Text::new().muted(message("operator-cli-aliases", &aliases)));
    }

    Ok(Styled {
        status: ReplyStatus::Info,
        lines,
        breaks: Vec::new(),
    })
}

/// The `depth`th fixed word after the command name, past `<argument>` and `[optional]` words.
fn literal(usage: &str, depth: usize) -> Option<&str> {
    let mut fixed = usage
        .split(' ')
        .skip(1)
        .filter(|word| !word.starts_with(['<', '[']));

    fixed.nth(depth)
}

fn unknown_subcommand(usage: &[&str], depth: usize, word: &str) -> ErrorKind {
    let mut literals: Vec<&str> = usage
        .iter()
        .filter_map(|usage| literal(usage, depth))
        .collect();
    literals.sort_unstable();
    literals.dedup();

    if literals.is_empty() {
        return ErrorKind::Unexpected { got: word.into() };
    }

    ErrorKind::Expected {
        expected: literals
            .iter()
            .map(|literal| Expectation::Literal((*literal).into()))
            .collect(),
        got: Some(word.into()),
        closest: closest(word, literals.iter().copied()),
    }
}

/// `quest list <player>`: the command name, then the rest in the argument style.
fn usage_line(usage: &str) -> Text {
    let (name, rest) = usage.split_at(usage.find(' ').unwrap_or(usage.len()));

    Text::new().command(name).argument(rest)
}

/// A refused line as an error: the server's message, then its echoed line, carets and usage.
pub(crate) fn refusal(status: &Status) -> Styled {
    let mut lines = status.message().lines();
    let mut reply = Styled::error(lines.next().unwrap_or_default());
    for line in lines {
        reply = reply.line(line);
    }

    reply
}

/// What rustyline swaps in from `start`, minus anything that would write to the terminal.
fn candidates(line: &str, pos: usize, reply: v1::SuggestCommandReply) -> (usize, Vec<Pair>) {
    let start = usize::try_from(reply.start).unwrap_or(usize::MAX);
    if start > pos || !line.is_char_boundary(start) {
        return (pos, Vec::new());
    }

    let printable = |item: &v1::Suggestion| {
        let mut text = item.label.chars().chain(item.insert.chars());
        !text.any(char::is_control)
    };
    let pairs = reply
        .items
        .into_iter()
        .filter(printable)
        .map(|item| Pair { display: item.label, replacement: item.insert });

    (start, pairs.collect())
}

/// The next argument's shape, when the server has nothing to insert before a word is typed.
fn shape(line: &str, pos: usize, reply: &v1::SuggestCommandReply) -> Option<String> {
    let start = usize::try_from(reply.start).ok()?;
    let typed = line.get(start..pos)?;
    let shape = reply.hints.first()?;
    let shown = reply.items.is_empty() && typed.is_empty() && !shape.chars().any(char::is_control);

    shown.then(|| shape.clone())
}

#[cfg(test)]
mod tests {
    use open_shen_commands::Style;
    use open_shen_commands::render::plain;
    use tonic::Code;

    use super::*;

    fn entry(name: &str, aliases: &[&str], summary: &str, usage: &[&str]) -> v1::CommandEntry {
        v1::CommandEntry {
            name: name.to_owned(),
            aliases: aliases.iter().map(|alias| (*alias).to_owned()).collect(),
            summary: summary.to_owned(),
            usage: usage.iter().map(|line| (*line).to_owned()).collect(),
        }
    }

    fn commands() -> Vec<v1::CommandEntry> {
        vec![
            entry(
                "give",
                &["g"],
                "Give an item to a player.",
                &["give <player> <item> [count]"],
            ),
            entry(
                "quest",
                &[],
                "Change a player's quests.",
                &["quest accept <player> <quest>", "quest list <player>"],
            ),
        ]
    }

    fn suggestion(insert: &str, label: &str) -> v1::Suggestion {
        v1::Suggestion { insert: insert.to_owned(), label: label.to_owned() }
    }

    fn words(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn help_and_target_stay_in_the_shell_in_any_case_and_after_a_mark() {
        assert_eq!(input("help"), Input::Help(Vec::new()));
        assert_eq!(
            input("/HELP quest accept"),
            Input::Help(words(&["quest", "accept"]))
        );
        assert_eq!(input("Target"), Input::ShowTarget);
        assert_eq!(input("!target @100000001"), Input::Aim(100_000_001));
        assert_eq!(input("target 100000001"), Input::Aim(100_000_001));
        assert_eq!(input("target OFF"), Input::ForgetTarget);
        assert_eq!(input("t 100000001"), Input::Aim(100_000_001));
        assert_eq!(input("T off"), Input::ForgetTarget);
    }

    #[test]
    fn target_takes_only_one_nonzero_uid_or_off() {
        assert_eq!(input("target @s"), Input::BadTarget("@s".to_owned()));
        assert_eq!(input("target 0"), Input::BadTarget("0".to_owned()));
        assert_eq!(input("target +5"), Input::BadTarget("+5".to_owned()));
        assert_eq!(
            input("target Lumine"),
            Input::BadTarget("Lumine".to_owned())
        );
        assert_eq!(input("target 1 2"), Input::BadTarget("1 2".to_owned()));
    }

    #[test]
    fn exit_or_quit_alone_closes_the_shell() {
        assert_eq!(input("exit"), Input::Exit);
        assert_eq!(input("/QUIT"), Input::Exit);
        assert_eq!(input("exit now"), Input::Run);
        assert_eq!(input(r#""quit""#), Input::Run);
    }

    #[test]
    fn every_other_line_goes_to_the_server() {
        assert_eq!(input("   "), Input::Nothing);
        assert_eq!(input("give 202 10"), Input::Run);
        assert_eq!(input(r#""help""#), Input::Run);
        assert_eq!(input(r#"give "Mystic"#), Input::Run);
    }

    #[test]
    fn the_prompt_shows_the_remembered_target() {
        assert_eq!(prompt(None), "> ");
        assert_eq!(prompt(Some(100_000_001)), "@100000001 > ");
    }

    #[test]
    fn target_alone_says_where_commands_aim() {
        assert_eq!(
            plain(&aimed(Some(100_000_001))),
            ["Commands aim at @100000001."]
        );
        assert_eq!(
            plain(&aimed(None)),
            ["Commands aim at no remembered player. Type target <uid> to remember one."]
        );
    }

    #[test]
    fn help_lists_each_command_by_its_shortest_usage_and_summary() {
        let listed = help(&commands(), &[]);

        assert_eq!(
            plain(&listed),
            [
                "Commands (page 1 of 1)",
                "give <player> <item> [count]  Give an item to a player.",
                "quest list <player>  Change a player's quests.",
                "Type help <command> for details.",
            ]
        );
        assert_eq!(listed.lines[1].spans()[0].text, "give");
        assert_eq!(listed.lines[1].spans()[0].style, Style::Command);
    }

    #[test]
    fn help_pages_the_commands_15_at_a_time_in_alphabetical_order() {
        let names: Vec<String> = (1..=20).rev().map(|n| format!("c{n:02}")).collect();
        let many: Vec<_> = names.iter().map(|name| entry(name, &[], "", &[])).collect();

        let first = plain(&help(&many, &words(&[])));
        let second = plain(&help(&many, &words(&["2"])));

        assert_eq!(first.len(), 17);
        assert_eq!(first[0], "Commands (page 1 of 2)");
        assert_eq!(first[1], "c01");
        assert_eq!(
            first[16],
            "Type help 2 for the next page, or help <command> for details."
        );
        assert_eq!(second[0], "Commands (page 2 of 2)");
        assert_eq!(second[1..6], ["c16", "c17", "c18", "c19", "c20"]);
        assert_eq!(
            plain(&help(&many, &words(&["3"]))),
            ["Error: There is no page 3. Type help 2 for the last page."]
        );
    }

    #[test]
    fn help_for_a_command_or_its_alias_shows_every_usage() {
        let quest = help(&commands(), &words(&["QUEST"]));
        let give = help(&commands(), &words(&["g"]));

        assert_eq!(
            plain(&quest),
            [
                "Change a player's quests.",
                "quest accept <player> <quest>",
                "quest list <player>",
            ]
        );
        assert_eq!(
            plain(&give),
            [
                "Give an item to a player.",
                "give <player> <item> [count]",
                "Aliases: g.",
            ]
        );
    }

    #[test]
    fn help_for_a_subcommand_shows_only_its_usage() {
        let accept = help(&commands(), &words(&["quest", "ACCEPT"]));
        let bogus = help(&commands(), &words(&["quest", "acept"]));
        let past = help(&commands(), &words(&["give", "202"]));

        assert_eq!(
            plain(&accept),
            ["Change a player's quests.", "quest accept <player> <quest>"]
        );
        assert_eq!(
            plain(&bogus),
            ["Error: Expected accept or list, but got \"acept\". Did you mean accept?"]
        );
        assert_eq!(plain(&past), ["Error: The command ends before \"202\"."]);
    }

    #[test]
    fn help_for_an_unknown_command_offers_the_closest_names_or_says_nothing_is_allowed() {
        assert_eq!(
            plain(&help(&commands(), &words(&["gvie"]))),
            ["Error: There is no command called \"gvie\". Did you mean give?"]
        );
        assert_eq!(
            plain(&help(&[], &[])),
            ["This token may run no commands in this region."]
        );
    }

    #[test]
    fn a_refused_lines_message_keeps_its_caret_and_usage_lines() {
        let message = "Expected a whole number for count, but got \"ten\".\n\
                       give @s mora ten\n             ^^^\n\
                       Usage: give <player> <item> [count]";
        let status = Status::new(Code::InvalidArgument, message);

        assert_eq!(
            plain(&refusal(&status)),
            [
                "Error: Expected a whole number for count, but got \"ten\".",
                "give @s mora ten",
                "             ^^^",
                "Usage: give <player> <item> [count]",
            ]
        );
    }

    #[test]
    fn candidates_replace_from_the_suggested_start() {
        let reply = v1::SuggestCommandReply {
            start: 5,
            end: 8,
            items: vec![suggestion("mora", "Mora"), suggestion("202", "Mora (202)")],
            hints: Vec::new(),
        };

        let (start, pairs) = candidates("give mor", 8, reply);
        let shown: Vec<_> = pairs
            .iter()
            .map(|pair| (pair.display.as_str(), pair.replacement.as_str()))
            .collect();

        assert_eq!(start, 5);
        assert_eq!(shown, [("Mora", "mora"), ("Mora (202)", "202")]);
    }

    #[test]
    fn a_start_past_the_cursor_or_inside_a_character_completes_nothing() {
        let reply = |start| v1::SuggestCommandReply {
            start,
            end: start,
            items: vec![suggestion("x", "x")],
            hints: Vec::new(),
        };

        let (past, past_pairs) = candidates("give", 4, reply(9));
        let (inside, inside_pairs) = candidates("give é", 7, reply(6));

        assert_eq!((past, past_pairs.len()), (4, 0));
        assert_eq!((inside, inside_pairs.len()), (7, 0));
    }

    #[test]
    fn target_completes_only_off_here_and_leaves_its_own_name_to_the_server() {
        let shown = |before: &str| {
            target_candidates(before).map(|(start, pairs)| {
                let pairs: Vec<String> = pairs.into_iter().map(|pair| pair.replacement).collect();
                (start, pairs)
            })
        };

        assert_eq!(shown("target "), Some((7, vec!["off".to_owned()])));
        assert_eq!(shown("t "), Some((2, vec!["off".to_owned()])));
        assert_eq!(shown("/TARGET O"), Some((8, vec!["off".to_owned()])));
        assert_eq!(shown("target Lu"), Some((7, Vec::new())));
        assert_eq!(shown("target off x"), Some((7, Vec::new())));
        assert_eq!(shown("targ"), None);
        assert_eq!(shown("give "), None);
    }

    #[test]
    fn an_argument_shape_shows_when_nothing_is_typed_or_offered() {
        let reply = |items: Vec<v1::Suggestion>| v1::SuggestCommandReply {
            start: 13,
            end: 13,
            items,
            hints: vec!["<count> (1 to 1,000,000)".to_owned()],
        };

        assert_eq!(
            shape("give @1 mora ", 13, &reply(Vec::new())).as_deref(),
            Some("<count> (1 to 1,000,000)")
        );
        assert_eq!(shape("give @1 mora 1", 14, &reply(Vec::new())), None);
        assert_eq!(
            shape("give @1 mora ", 13, &reply(vec![suggestion("1", "1")])),
            None
        );
    }

    #[test]
    fn a_suggestion_with_a_control_character_is_dropped() {
        let reply = v1::SuggestCommandReply {
            start: 5,
            end: 5,
            items: vec![
                suggestion("Lumine", "Lumine\x1b[2J"),
                suggestion("Aether", "Aether"),
            ],
            hints: Vec::new(),
        };

        let (_, pairs) = candidates("give ", 5, reply);

        assert_eq!(pairs.len(), 1);
        assert_eq!(pairs[0].replacement, "Aether");
    }

    #[test]
    fn tab_outside_a_tokio_context_completes_nothing_when_no_server_answers() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a current-thread runtime builds");

        // The lazy channel spawns its worker, so only it is built inside the runtime.
        let channel = {
            let _inside = runtime.enter();
            tonic::transport::Endpoint::from_static("http://127.0.0.1:1").connect_lazy()
        };
        let token = crate::Bearer(
            tonic::metadata::MetadataValue::from_static("Bearer t"),
            None,
        );
        let shell = Shell {
            runtime: &runtime,
            client: v1::admin_service_client::AdminServiceClient::with_interceptor(channel, token),
            region: String::new(),
            target: None,
            color: None,
            shape: RefCell::new(None),
        };

        assert_eq!(shell.suggest("give ", 5), None);
    }
}
