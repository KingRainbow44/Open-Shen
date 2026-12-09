//! Completion at a cursor: what may replace the word under it.

use std::ops::Range;

use crate::arg::{ArgType, strip_prefix};
use crate::lookup::{Candidate, LookupCx};
use crate::parse::{Context, State, Walk};
use crate::player::Caller;
use crate::reader::{Word, quote, read_partial};
use crate::registry::{CommandRegistry, Found};
use crate::tree::{CommandTree, NodeKind};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Suggestions {
    /// The byte range of the line an inserted suggestion replaces.
    pub range: Range<usize>,
    pub items: Vec<Suggestion>,
    /// Shapes with nothing to insert: `<count> (1 to 1,000,000)`.
    pub hints: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub insert: String,
    /// What a menu shows; differs from `insert` when an id stands in for a shared name.
    pub label: String,
}

pub fn suggest<H>(
    registry: &CommandRegistry<H>,
    line: &str,
    cursor: usize,
    cx: &Context<'_>,
) -> Suggestions {
    let Some(head) = line.get(..cursor) else {
        return Suggestions::default();
    };

    let read = read_partial(head);
    let mut words = read.words;
    let typing =
        read.open_quote.is_some() || words.last().is_some_and(|word| word.span.end == cursor);
    let partial = match typing {
        true => words.pop().expect("a word ends at the cursor"),
        false => Word {
            text: String::new(),
            span: cursor..cursor,
            quoted: false,
        },
    };

    let mut found = Suggestions {
        range: partial.span.clone(),
        ..Suggestions::default()
    };
    match words.first() {
        None => commands(registry, &partial, cx, &mut found),
        Some(first) => match registry.find(first.text.trim_start_matches(['/', '!'])) {
            Some(Found::Builtin(tree)) => in_tree(tree, &words, &partial, cx, &mut found),
            Some(Found::Command(tree)) => in_tree(tree, &words, &partial, cx, &mut found),
            None => {}
        },
    }

    found
}

fn commands<H>(
    registry: &CommandRegistry<H>,
    partial: &Word,
    cx: &Context<'_>,
    found: &mut Suggestions,
) {
    let typed = partial.text.trim_start_matches(['/', '!']);
    let slash = &partial.text[..partial.text.len() - typed.len()];
    let builtins = registry.builtins().iter().map(CommandTree::name);
    let commands = registry
        .commands()
        .iter()
        .filter(|tree| tree.allows_any(cx.permissions))
        .map(CommandTree::name);

    let mut names: Vec<&str> = builtins
        .chain(commands)
        .filter(|name| starts_with(name, typed))
        .collect();
    names.sort_unstable();

    for name in names {
        push(found, format!("{slash}{name}"), name.to_owned());
    }
}

fn in_tree<H>(
    tree: &CommandTree<H>,
    words: &[Word],
    partial: &Word,
    cx: &Context<'_>,
    found: &mut Suggestions,
) {
    let walk = Walk::new(
        tree,
        words,
        words.last().map_or(0, |word| word.span.end),
        cx,
    );
    let mut states = Vec::new();
    walk.frontier(State::start(CommandTree::<H>::ROOT), &mut states);

    for (state, named_only) in states {
        if !named_only {
            children(tree, &walk, &state, partial, cx, found);
        }

        if tree.node(state.node).run.is_some() {
            named(tree, &state, partial, found);
        }
    }
}

fn children<H>(
    tree: &CommandTree<H>,
    walk: &Walk<'_, H>,
    state: &State,
    partial: &Word,
    cx: &Context<'_>,
    found: &mut Suggestions,
) {
    for (id, child) in tree.children(state.node) {
        match &child.kind {
            NodeKind::Literal { name, .. } => {
                let mut path = state.path.clone();
                path.push(id);
                if !partial.quoted
                    && starts_with(name, &partial.text)
                    && tree.allows_path(&path, cx.permissions)
                {
                    push(found, name.to_lowercase(), name.to_string());
                }
            }
            NodeKind::Argument { ty: ArgType::Player, .. } => {
                players(partial, cx, found);
                if let Some(skipped) = walk.skip_state(state, id) {
                    children(tree, walk, &skipped, partial, cx, found);
                }
            }
            NodeKind::Argument { name, ty } => argument(name, ty, state, partial, cx, found),
        }
    }
}

fn argument(
    name: &str,
    ty: &ArgType,
    state: &State,
    partial: &Word,
    cx: &Context<'_>,
    found: &mut Suggestions,
) {
    match ty {
        ArgType::Choice { names, prefix } => {
            for choice in names {
                let bare = strip_prefix(choice, prefix.as_deref());
                if starts_with(bare, &partial.text) || starts_with(choice, &partial.text) {
                    push(found, quote(bare, false), choice.to_string());
                }
            }
        }
        ArgType::Lookup { key, .. } => {
            let cx_lookup = LookupCx { target: state.target.as_ref(), parsed: &state.args };
            let candidates = cx.lookup.suggest(*key, &partial.text, &cx_lookup);
            names(&candidates, found);
        }
        ArgType::Repeat { element, .. } => argument(name, element, state, partial, cx, found),
        _ => found.hints.push(ty.hint(name)),
    }
}

/// A unique name goes in quoted as needed; a shared one goes in as its id, the name as label.
fn names(candidates: &[Candidate], found: &mut Suggestions) {
    for candidate in candidates {
        let shared = candidates
            .iter()
            .filter(|other| other.name.eq_ignore_ascii_case(&candidate.name))
            .count()
            > 1;

        match shared {
            true => push(found, candidate.id.to_string(), candidate.label()),
            false => push(
                found,
                quote(&candidate.name, false),
                candidate.name.to_string(),
            ),
        }
    }
}

fn players(partial: &Word, cx: &Context<'_>, found: &mut Suggestions) {
    let selectors = match cx.caller {
        Caller::Player(_) => ["@s", "@a", "@w"].as_slice(),
        Caller::Operator => ["@a", "@w"].as_slice(),
    };

    for selector in selectors {
        if !partial.quoted && starts_with(selector, &partial.text) {
            push(found, (*selector).to_owned(), (*selector).to_owned());
        }
    }

    for player in cx.players.online(&partial.text) {
        let label = format!("{} ({})", player.nickname, player.uid);
        push(found, quote(&player.nickname, false), label);
    }
}

/// Parameters in scope that the line has not given yet, inserted as `name=`.
fn named<H>(tree: &CommandTree<H>, state: &State, partial: &Word, found: &mut Suggestions) {
    if partial.quoted {
        return;
    }

    for param in state.scope(tree) {
        let given = state.args.get(&param.name).is_some();
        let typed =
            starts_with(&param.name, &partial.text) || starts_with(&param.prefix, &partial.text);
        if !given && typed {
            push(
                found,
                format!("{}=", param.name),
                format!("{} ({})", param.name, param.prefix),
            );
        }
    }
}

fn push(found: &mut Suggestions, insert: String, label: String) {
    if !found.items.iter().any(|item| item.insert == insert) {
        found.items.push(Suggestion { insert, label });
    }
}

fn starts_with(name: &str, typed: &str) -> bool {
    name.to_lowercase().starts_with(&typed.to_lowercase())
}

#[cfg(test)]
mod tests {
    use open_shen_types::PermissionSet;

    use super::*;
    use crate::parse::TargetSource;
    use crate::player::PlayerSpec;
    use crate::testing;

    fn at(held: &str, line: &str) -> Suggestions {
        let held = PermissionSet::parse(held).unwrap();
        let cx = testing::context(&held, TargetSource::None);

        suggest(&testing::registry(), line, line.len(), &cx)
    }

    fn inserts(found: &Suggestions) -> Vec<&str> {
        found
            .items
            .iter()
            .map(|item| item.insert.as_str())
            .collect()
    }

    #[test]
    fn the_first_word_offers_the_commands_the_caller_may_run() {
        assert_eq!(inserts(&at("*", "/g")), ["/give"]);
        assert_eq!(inserts(&at("command.heal", "")), ["heal", "help", "target"]);
    }

    #[test]
    fn the_range_covers_the_word_under_the_cursor() {
        assert_eq!(at("*", "quest acc").range, 6..9);
        assert_eq!(at("*", "quest ").range, 6..6);
        assert_eq!(at("*", r#"give @s "myst"#).range, 8..13);
    }

    #[test]
    fn literals_are_offered_lowercase_and_only_when_allowed() {
        assert_eq!(inserts(&at("*", "quest FIN")), ["finish", "finish-parent"]);
        assert_eq!(
            inserts(&at("command.quest.*,-command.quest.clear", "quest ")),
            ["accept", "finish", "finish-parent"]
        );
    }

    #[test]
    fn a_player_slot_offers_selectors_and_nicknames() {
        assert_eq!(
            inserts(&at("*", "give ")),
            ["@s", "@a", "@w", "Lumine", "Paimon", "paimon"]
        );
        assert_eq!(inserts(&at("*", "give @")), ["@s", "@a", "@w"]);
    }

    #[test]
    fn a_remembered_target_also_offers_what_follows_the_slot() {
        let held = PermissionSet::all();
        let cx = testing::context(&held, TargetSource::Remembered(PlayerSpec::Caller));

        let found = suggest(&testing::registry(), "give m", 6, &cx);

        assert_eq!(inserts(&found), ["Mora", "\"Mystic Enhancement Ore\""]);
    }

    #[test]
    fn a_unique_name_goes_in_quoted_and_a_shared_one_as_its_id() {
        let items = at("*", "give @s m");
        let avatars = {
            let held = PermissionSet::all();
            let cx = testing::context(&held, TargetSource::None);
            let registry = CommandRegistry::new(vec![
                crate::tree::command("avatar", "command.avatar").then(
                    crate::tree::arg("avatar", ArgType::lookup(crate::lookup::LookupKey::Avatar))
                        .runs("avatar"),
                ),
            ])
            .unwrap();
            suggest(&registry, "avatar tra", 10, &cx)
        };

        assert_eq!(inserts(&items), ["Mora", "\"Mystic Enhancement Ore\""]);
        assert_eq!(
            inserts(&avatars),
            ["10000005", "10000007", "10000117", "10000118"]
        );
        assert_eq!(avatars.items[0].label, "Traveler (10000005)");
    }

    #[test]
    fn inside_quotes_only_names_are_offered() {
        assert_eq!(
            inserts(&at("*", r#"give @s "m"#)),
            ["Mora", "\"Mystic Enhancement Ore\""]
        );
        assert_eq!(inserts(&at("*", r#"quest "acc"#)), Vec::<&str>::new());
    }

    #[test]
    fn named_parameters_not_yet_given_are_offered_as_name_equals() {
        assert_eq!(
            inserts(&at("*", "spawn monster @s 2010 lv=5 ")),
            ["count=", "ahead="]
        );
        assert_eq!(inserts(&at("*", "spawn monster @s 2010 a")), ["ahead="]);
    }

    #[test]
    fn a_number_slot_gives_a_hint_instead() {
        let found = at("*", "give @s mora ");

        assert!(found.items.is_empty());
        assert_eq!(found.hints, ["<count> (1 to 1,000,000)"]);
    }
}
