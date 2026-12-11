//! Node's command trees: the shape check of a `run` line and the commands a token may run.

use open_shen_admin_api::v1;
use open_shen_commands::parse::command_name;
use open_shen_commands::reader::read;
use open_shen_commands::{
    Caller, Candidate, CommandRegistry, CommandTree, Context, Found, HelpLayout, LineOutcome,
    Lookup, LookupCx, LookupKey, OnlinePlayer, PlayerSpec, Players, Reply, Resolved, TargetSource,
    Text,
};
use open_shen_i18n::Locale;
use open_shen_transport::proto::{CommandInfo, RegisteredCommand};
use open_shen_types::{PermissionSet, Uid};
use tracing::debug;

/// Never routed: the uid every nickname reads as while only the line's shape is checked.
const STAND_IN: Uid = Uid(1);

/// Takes every word as a name, as only a game holds the pack to check it.
struct AnyName;

/// Knows no player, so a bare number or a nickname never reads as one.
struct Nobody;

/// Takes every number as a known uid and every word as an online nickname.
struct Anyone;

impl Lookup for AnyName {
    fn resolve(&self, key: LookupKey, word: &str, _: &LookupCx<'_>) -> Resolved {
        match word.parse() {
            Ok(id) => Resolved::One(id),
            // A location keeps its scene as an id, so a scene name stands in as one.
            Err(_) if key == LookupKey::Scene => Resolved::One(0),
            Err(_) => Resolved::Word(word.into()),
        }
    }

    fn suggest(&self, _: LookupKey, _: &str, _: &LookupCx<'_>) -> Vec<Candidate> {
        Vec::new()
    }
}

impl Players for Nobody {
    fn online(&self, _: &str) -> Vec<OnlinePlayer> {
        Vec::new()
    }

    fn known(&self, _: Uid) -> bool {
        false
    }
}

impl Players for Anyone {
    fn online(&self, prefix: &str) -> Vec<OnlinePlayer> {
        vec![OnlinePlayer { uid: STAND_IN, nickname: prefix.into() }]
    }

    fn known(&self, _: Uid) -> bool {
        true
    }
}

/// Node's commands as trees with nothing to run, read as a game's dispatcher reads them.
///
/// A row no tree reads from is left out, logged at debug as every call rebuilds it.
pub(super) fn node_registry<'a>(
    table: impl IntoIterator<Item = &'a CommandInfo>,
) -> CommandRegistry<()> {
    let mut trees = Vec::new();
    for info in table {
        match info.row_tree() {
            Ok(Some(row)) => trees.push(row.tree),
            Ok(None) => {}
            Err(error) => debug!(
                "node's command {} left out of the line check: {error}",
                info.name
            ),
        }
    }

    let mut registry = CommandRegistry::new(Vec::new()).expect("the builtins alone always build");
    for rejected in registry.replace_remote(trees, |_| ()) {
        debug!("node's command table: {rejected}");
    }

    registry
}

/// The rows of node's table.
pub(super) fn every(rows: &[RegisteredCommand]) -> impl Iterator<Item = &CommandInfo> {
    rows.iter().filter_map(|row| row.info.as_ref())
}

/// The rows every game that registered them sent alike, as the router may pick any of them.
pub(super) fn agreed(rows: &[RegisteredCommand]) -> impl Iterator<Item = &CommandInfo> {
    rows.iter()
        .filter(|row| !row.differs)
        .filter_map(|row| row.info.as_ref())
}

/// Refuses a line of a known command `held` may run that no set of online players could parse.
///
/// Names and players are the game's to check, so any word passes for either.
pub(super) fn check_line(
    registry: &CommandRegistry<()>,
    line: &str,
    remembered: Option<Uid>,
    held: &PermissionSet,
    locale: Locale,
) -> Result<(), Reply> {
    let target = remembered.map_or(TargetSource::None, |uid| {
        TargetSource::Remembered(PlayerSpec::Uid(uid))
    });

    // Only the game knows its players, so we try both, refusing as if it knew them all.
    let mut refused = None;
    for players in [&Anyone as &dyn Players, &Nobody] {
        let cx = Context {
            caller: Caller::Operator,
            permissions: held,
            target,
            lookup: &AnyName,
            players,
            help: HelpLayout::Terminal,
            locale,
        };
        match registry.run_line(line, &cx) {
            LineOutcome::Invalid(reply) => {
                refused.get_or_insert(reply);
            }
            _ => return Ok(()),
        }
    }

    let refused = refused.expect("a line both readings let through has returned");
    match refused_alike(registry, line, held) {
        true => Err(refused),
        false => Ok(()),
    }
}

/// Whether every game refuses the line alike: an open quote, or a listed command `held` may run.
///
/// Any other name goes on, so the game or the router answers with what is missing.
fn refused_alike(registry: &CommandRegistry<()>, line: &str, held: &PermissionSet) -> bool {
    if read(line).is_err() {
        return true;
    }

    let Some(name) = command_name(line) else {
        return false;
    };

    matches!(registry.find(&name), Some(Found::Command(tree)) if tree.allows_any(held))
}

/// The commands `held` may run, by name, with only the usage lines it may run.
pub(super) fn listed(
    registry: &CommandRegistry<()>,
    held: &PermissionSet,
    locale: Locale,
) -> Vec<v1::CommandEntry> {
    let mut listed: Vec<v1::CommandEntry> = registry
        .remote()
        .iter()
        .filter(|tree| tree.allows_any(held))
        .map(|tree| entry(tree, held, locale))
        .collect();
    listed.sort_by(|left, right| left.name.cmp(&right.name));

    listed
}

fn entry(tree: &CommandTree<()>, held: &PermissionSet, locale: Locale) -> v1::CommandEntry {
    let usage = tree.usage_under(CommandTree::<()>::ROOT, held);

    v1::CommandEntry {
        name: tree.name().to_owned(),
        aliases: tree.aliases().iter().map(ToString::to_string).collect(),
        summary: tree.summary_in(locale).into_owned(),
        usage: usage.iter().map(Text::to_plain).collect(),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_commands::render::plain;
    use open_shen_commands::{
        ArgType, CommandDef, LookupKey, TargetRule, arg, command, literal, player,
    };

    use super::*;

    const ME: Uid = Uid(100_000_001);

    fn give() -> CommandDef<()> {
        command("give", "command.give")
            .alias("g")
            .summary("Give an item to a player.")
            .target(TargetRule::Player)
            .then(
                player().then(
                    arg("item", ArgType::lookup(LookupKey::Item))
                        .optional(arg("count", ArgType::int(1, 1_000_000)))
                        .runs(()),
                ),
            )
    }

    fn quest() -> CommandDef<()> {
        let quest = |verb: &str| {
            literal(verb)
                .then(player().then(arg("quest", ArgType::lookup(LookupKey::Quest)).runs(())))
        };

        command("quest", "command.quest")
            .target(TargetRule::Online)
            .then(quest("accept"))
            .then(quest("finish"))
    }

    /// How node lists a command a game reported with its tree.
    fn info(def: CommandDef<()>) -> CommandInfo {
        let registry = CommandRegistry::new(vec![def]).unwrap();
        let flat = registry.commands()[0].flatten();

        CommandInfo::default().with_tree(&flat)
    }

    /// `rain` from an older game with no tree, and the `help` builtin's stock row.
    fn table() -> Vec<CommandInfo> {
        let rain = CommandInfo {
            name: "rain".to_owned(),
            node: "command.rain".to_owned(),
            target: TargetRule::Player.into(),
            ..CommandInfo::default()
        };
        let help = CommandInfo {
            name: "help".to_owned(),
            stock: true,
            ..CommandInfo::default()
        };

        vec![info(give()), info(quest()), rain, help]
    }

    fn check(line: &str, remembered: Option<Uid>) -> Result<(), Vec<String>> {
        check_holding(line, remembered, &PermissionSet::all())
    }

    fn check_holding(
        line: &str,
        remembered: Option<Uid>,
        held: &PermissionSet,
    ) -> Result<(), Vec<String>> {
        let registry = node_registry(&table());

        check_line(&registry, line, remembered, held, Locale::EnUs).map_err(|reply| plain(&reply))
    }

    #[test]
    fn node_rows_become_trees_and_a_row_without_one_a_legacy_command() {
        let registry = node_registry(&table());

        let names: Vec<&str> = registry.remote().iter().map(|tree| tree.name()).collect();

        assert_eq!(names, ["give", "quest", "rain"]);
        assert!(registry.find("g").is_some());
    }

    #[test]
    fn a_well_formed_line_passes() {
        assert_eq!(check("give @100000001 mora 10", None), Ok(()));
        assert_eq!(check("/quest accept @100000001 35104", None), Ok(()));
    }

    #[test]
    fn a_line_that_does_not_parse_is_refused_with_its_bad_word() {
        let refused = check("give @100000001 mora ten", None).unwrap_err();

        assert!(refused[0].starts_with("Error: "), "{refused:?}");
        assert!(
            refused.iter().any(|line| line.contains("^^^")),
            "{refused:?}"
        );
        assert!(refused.iter().any(|line| line.starts_with("Usage: give")));
    }

    #[test]
    fn any_name_passes_for_the_game_to_check() {
        assert_eq!(check(r#"give @100000001 "no such item" 10"#, None), Ok(()));
    }

    #[test]
    fn a_location_by_scene_name_tilde_or_player_passes_for_the_game_to_check() {
        let tp = command("tp", "command.tp")
            .target(TargetRule::Online)
            .then(player().then(arg("location", ArgType::Location).runs(())));
        let registry = node_registry(&[info(tp)]);
        let lines = [
            "tp @100000001 1 2 3 teyvat",
            "tp @100000001 ~ ~10 ~",
            "tp @100000001 Lumine",
        ];

        for line in lines {
            let checked = check_line(&registry, line, None, &PermissionSet::all(), Locale::EnUs);

            assert_eq!(checked.map_err(|reply| plain(&reply)), Ok(()), "{line}");
        }
    }

    #[test]
    fn a_bare_uid_or_a_nickname_passes_as_a_player() {
        assert_eq!(check("give 100000002 mora 10", None), Ok(()));
        assert_eq!(check("give Lumine mora 10", None), Ok(()));
    }

    #[test]
    fn a_bare_uid_or_a_nickname_before_a_bad_word_is_refused_at_the_bad_word() {
        for line in ["give 100000002 mora ten", "give Lumine mora ten"] {
            let refused = check(line, None).unwrap_err();

            let carets = refused.iter().find(|line| line.contains('^')).unwrap();
            assert_eq!(carets.trim_start().len(), "ten".len(), "{refused:?}");
            assert_eq!(carets.len(), line.len(), "{refused:?}");
        }
    }

    #[test]
    fn a_line_leaving_out_the_remembered_target_passes() {
        assert_eq!(check("give 202 10", Some(ME)), Ok(()));
        assert_eq!(check("quest accept 35104", Some(ME)), Ok(()));
    }

    #[test]
    fn a_line_needing_a_target_it_neither_types_nor_remembers_is_refused() {
        assert!(check("quest accept", None).is_err());
    }

    #[test]
    fn a_command_node_does_not_list_goes_on_to_the_router() {
        assert_eq!(check("snow 30", None), Ok(()));
        assert_eq!(check("rain whatever words", None), Ok(()));
    }

    #[test]
    fn a_quoted_mark_names_no_listed_command_and_goes_on() {
        assert_eq!(check(r#""/give" @100000001 mora ten"#, None), Ok(()));
    }

    #[test]
    fn a_command_the_token_holds_no_node_of_goes_on_for_the_game_to_deny() {
        let held = PermissionSet::parse("command.quest.*").unwrap();

        assert_eq!(
            check_holding("give @100000001 mora ten", None, &held),
            Ok(())
        );
        assert!(check_holding("quest accept", None, &held).is_err());
    }

    #[test]
    fn a_command_games_list_with_different_trees_goes_on() {
        let give = |differs| RegisteredCommand {
            info: Some(info(give())),
            server_ids: vec![2, 3],
            differs,
            ..RegisteredCommand::default()
        };
        let line = "give @100000001 mora ten";
        let checked = |row| {
            let rows = [row];
            check_line(
                &node_registry(agreed(&rows)),
                line,
                None,
                &PermissionSet::all(),
                Locale::EnUs,
            )
        };

        assert!(checked(give(false)).is_err());
        assert!(checked(give(true)).is_ok());
    }

    #[test]
    fn an_unclosed_quote_is_refused() {
        assert!(check(r#"give @100000001 "mora"#, None).is_err());
    }

    #[test]
    fn the_list_holds_what_the_token_may_run_by_name() {
        let registry = node_registry(&table());
        let held = PermissionSet::parse("command.give,command.rain").unwrap();

        let listed = listed(&registry, &held, Locale::EnUs);

        let names: Vec<&str> = listed.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, ["give", "rain"]);
        assert_eq!(listed[0].aliases, ["g"]);
        assert_eq!(listed[0].summary, "Give an item to a player.");
        assert_eq!(listed[0].usage, ["give <player> <item> [count]"]);
    }

    #[test]
    fn a_row_installs_the_tree_a_games_dispatcher_installs_for_it() {
        let mut unread = info(give());
        unread.tree[2].kind = None;
        let mut refused = info(quest());
        refused.tree[0].permission = String::new();
        let unhashed = CommandInfo {
            tree_hash: 0,
            ..info(command("hail", "command.hail").runs(()))
        };
        let rows = [unread, refused, unhashed];

        let registry = node_registry(&rows);

        let installed: Vec<_> = registry.remote().iter().map(CommandTree::flatten).collect();
        let read: Vec<_> = rows
            .iter()
            .map(|info| info.row_tree().unwrap().unwrap().tree)
            .collect();
        assert_eq!(installed, read);
        assert!(
            installed.iter().all(|tree| tree.nodes.len() == 2),
            "{installed:?}"
        );
    }

    #[test]
    fn a_row_with_no_tree_lists_its_usage_and_a_taken_alias_costs_only_the_alias() {
        let rain = CommandInfo {
            name: "rain".to_owned(),
            aliases: vec!["g".to_owned(), "drizzle".to_owned()],
            usage: "rain <seconds>".to_owned(),
            node: "command.rain".to_owned(),
            target: TargetRule::Player.into(),
            ..CommandInfo::default()
        };
        let registry = node_registry(&[info(give()), rain]);

        let listed = listed(&registry, &PermissionSet::all(), Locale::EnUs);

        let rain = listed.iter().find(|entry| entry.name == "rain").unwrap();
        assert_eq!(rain.summary, "rain <seconds>");
        assert_eq!(rain.aliases, ["drizzle"]);
    }
}
