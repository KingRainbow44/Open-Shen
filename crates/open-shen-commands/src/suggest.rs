//! Completion at a cursor: what may replace the word under it.

use std::ops::Range;

use open_shen_types::PermissionNode;

use crate::arg::{ArgType, strip_prefix};
use crate::grant::SELECTOR_MANY;
use crate::lookup::{Candidate, LookupCx};
use crate::parse::{Context, State, TargetSource, Walk, drop_command_mark};
use crate::player::{self, Caller};
use crate::reader::{Word, quote, read_partial};
use crate::registry::{CommandRegistry, Found};
use crate::tree::{CommandTree, NamedParam, NodeId, NodeKind};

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
    /// What a menu shows; differs from `insert` when an id stands in for a name.
    pub label: String,
}

impl<H> CommandRegistry<H> {
    /// What `cx`'s caller may type at `cursor`, a byte offset into `line`.
    pub fn suggest(&self, line: &str, cursor: usize, cx: &Context<'_>) -> Suggestions {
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

        drop_command_mark(&mut words);

        let mut found = Suggestions {
            range: partial.span.clone(),
            ..Suggestions::default()
        };
        match words.first().map(|first| self.find(&first.text)) {
            None => self.suggest_commands(&partial, cx, &mut found),
            Some(Some(Found::Builtin(tree))) => in_tree(tree, &words, &partial, cx, &mut found),
            Some(Some(Found::Command(tree))) => in_tree(tree, &words, &partial, cx, &mut found),
            Some(None) => {}
        }

        found
    }

    fn suggest_commands(&self, partial: &Word, cx: &Context<'_>, found: &mut Suggestions) {
        let typed = partial
            .text
            .strip_prefix(['/', '!'])
            .unwrap_or(&partial.text);
        let mark = &partial.text[..partial.text.len() - typed.len()];
        let builtins = self.builtins().iter().map(CommandTree::name);
        let commands = self
            .every_command()
            .filter(|tree| tree.allows_any(cx.permissions))
            .map(CommandTree::name);

        let mut names: Vec<&str> = builtins
            .chain(commands)
            .filter(|name| starts_with(name, typed))
            .collect();
        names.sort_unstable();

        for name in names {
            push(found, format!("{mark}{name}"), name.to_owned());
        }
    }
}

/// Only what the caller may run: nothing for a command they lack, no child off their paths.
fn in_tree<H>(
    tree: &CommandTree<H>,
    words: &[Word],
    partial: &Word,
    cx: &Context<'_>,
    found: &mut Suggestions,
) {
    let allowed = tree.allowed_nodes(cx.permissions);
    if !allowed[CommandTree::<H>::ROOT.0 as usize] {
        return;
    }

    let line_end = words.last().map_or(0, |word| word.span.end);
    let walk = Walk::new(tree, words, line_end, cx);
    let mut states = Vec::new();
    walk.frontier(State::start(CommandTree::<H>::ROOT), &mut states);

    let at = Here { tree, walk: &walk, allowed: &allowed, partial, cx };
    for (state, named_only) in states {
        if !allowed[state.node.0 as usize] {
            continue;
        }

        if !named_only {
            at.children(&state, found);
        }

        if tree.node(state.node).run.is_some() {
            at.named(&state, found);
        }
    }
}

/// One suggestion pass over a tree: the walk, the caller's allowed nodes and the word typed.
struct Here<'a, H> {
    tree: &'a CommandTree<H>,
    walk: &'a Walk<'a, H>,
    allowed: &'a [bool],
    partial: &'a Word,
    cx: &'a Context<'a>,
}

impl<H> Here<'_, H> {
    fn children(&self, state: &State, found: &mut Suggestions) {
        let partial = self.partial;
        for (id, child) in self.tree.children(state.node) {
            if !self.allowed[id.0 as usize] {
                continue;
            }

            match &child.kind {
                NodeKind::Literal { name, .. } => {
                    if !partial.quoted && starts_with(name, &partial.text) {
                        push(found, name.to_lowercase(), name.to_string());
                    }
                }
                NodeKind::Argument { ty: ArgType::Player, .. } => {
                    self.players(found);
                    if let Some(skipped) = self.walk.skip_state(state, id) {
                        self.children(&skipped, found);
                    }
                }
                NodeKind::Argument { name, ty } => self.argument(name, ty, state, found),
            }
        }
    }

    fn argument(&self, name: &str, ty: &ArgType, state: &State, found: &mut Suggestions) {
        let partial = &self.partial.text;
        match ty {
            ArgType::Choice { names, prefix } => {
                for choice in names {
                    let bare = strip_prefix(choice, prefix.as_deref());
                    if starts_with(bare, partial) || starts_with(choice, partial) {
                        push(found, quote(bare, false), choice.to_string());
                    }
                }
            }
            ArgType::Lookup { key, .. } => {
                let lookup_cx = LookupCx { target: state.target.as_ref(), parsed: &state.args };
                let candidates = self.cx.lookup.suggest(*key, partial, &lookup_cx);
                names(&candidates, found);
            }
            ArgType::Repeat { element, .. } => self.argument(name, element, state, found),
            _ => found.hints.push(ty.hint(name)),
        }
    }

    fn players(&self, found: &mut Suggestions) {
        let partial = self.partial;
        let many = PermissionNode::parse(SELECTOR_MANY).expect("the selector node is valid");
        let mut selectors = Vec::new();
        if let Caller::Player(_) = self.cx.caller {
            selectors.push("@s");
        }

        if self.cx.permissions.allows(&many) {
            selectors.extend(["@a", "@w"]);
        }

        for selector in selectors {
            if !partial.quoted && starts_with(selector, &partial.text) {
                push(found, selector.to_owned(), selector.to_owned());
            }
        }

        for player in self.cx.players.online(&partial.text) {
            let label = format!("{} ({})", player.nickname, player.uid);
            push(found, quote(&player.nickname, false), label);
        }
    }

    /// Parameters in scope not given yet as `name=`, or the values of the one being typed.
    fn named(&self, state: &State, found: &mut Suggestions) {
        if self.partial.quoted {
            return;
        }

        let params: Vec<&NamedParam> = state
            .scope(self.tree)
            .into_iter()
            .filter(|param| {
                let held = self.cx.permissions;
                param.requires.as_ref().is_none_or(|node| held.allows(node))
            })
            .collect();

        let partial = &self.partial.text;
        if let Some((key, value)) = partial.split_once('=') {
            let typed = params.iter().find(|param| {
                param.name.eq_ignore_ascii_case(key) || param.prefix.eq_ignore_ascii_case(key)
            });
            if let Some(param) = typed {
                self.param_value(param, key, value, state, found);
            }
            return;
        }

        for param in params {
            let given = state.args.get(&param.name).is_some();
            let typed = starts_with(&param.name, partial) || starts_with(&param.prefix, partial);
            if !given && typed {
                let label = format!("{} ({})", param.name, param.prefix);
                push(found, format!("{}=", param.name), label);
            }
        }
    }

    /// After `key=`, which may open no quote: a name needing one goes in as its id.
    fn param_value(
        &self,
        param: &NamedParam,
        key: &str,
        value: &str,
        state: &State,
        found: &mut Suggestions,
    ) {
        match &param.ty {
            ArgType::Choice { names, prefix } => {
                for choice in names {
                    let bare = strip_prefix(choice, prefix.as_deref());
                    if starts_with(bare, value) || starts_with(choice, value) {
                        push(found, format!("{key}={bare}"), choice.to_string());
                    }
                }
            }
            ArgType::Lookup { key: table, .. } => {
                let lookup_cx = LookupCx { target: state.target.as_ref(), parsed: &state.args };
                for candidate in self.cx.lookup.suggest(*table, value, &lookup_cx) {
                    let bare = quote(&candidate.name, false) == candidate.name.as_ref();
                    let word = match bare {
                        true => candidate.name.to_string(),
                        false => candidate.id.to_string(),
                    };
                    push(found, format!("{key}={word}"), candidate.label());
                }
            }
            ty => found.hints.push(ty.hint(&param.name)),
        }
    }
}

impl<H> Walk<'_, H> {
    /// Readings that take every word; flagged ones ended in named parameters, so only more follow.
    pub(crate) fn frontier(&self, state: State, out: &mut Vec<(State, bool)>) {
        let Some(word) = self.words.get(state.pos) else {
            out.push((state, false));
            return;
        };

        let literal = self
            .tree
            .children(state.node)
            .find(|(_, child)| !word.quoted && child.kind.matches_literal(&word.text));
        if let Some((id, child)) = literal {
            let mut next = state.enter(id, state.pos + 1);
            next.args.insert_literal(child.kind.name());
            return self.frontier(next, out);
        }

        let named = self.looks_named(word);
        for (id, child) in self.tree.children(state.node) {
            let NodeKind::Argument { name, ty } = &child.kind else {
                continue;
            };

            if *ty == ArgType::Player {
                self.frontier_player(&state, id, word, named, out);
            } else if !named || ty.is_typed_word() {
                self.frontier_argument(&state, id, name, ty, out);
            }
        }

        if self.tree.node(state.node).run.is_some()
            && let Ok(done) = self.named(state)
        {
            out.push((done, true));
        }
    }

    fn frontier_player(
        &self,
        state: &State,
        id: NodeId,
        word: &Word,
        named: bool,
        out: &mut Vec<(State, bool)>,
    ) {
        let supplied = matches!(self.cx.target, TargetSource::Supplied(_));
        let explicit = !word.quoted && word.text.starts_with('@');
        if let Some(skipped) = self.skip_state(state, id).filter(|_| supplied || !explicit) {
            self.frontier(skipped, out);
        }

        if named || supplied {
            return;
        }

        if let Ok(spec) = player::parse(word, self.cx.caller, self.cx.players) {
            self.frontier(state.aim(id, state.pos + 1, spec), out);
        }
    }

    fn frontier_argument(
        &self,
        state: &State,
        id: NodeId,
        name: &str,
        ty: &ArgType,
        out: &mut Vec<(State, bool)>,
    ) {
        let rest = &self.words[state.pos..];
        let taken = rest.iter().take_while(|word| !self.looks_named(word));
        match ty {
            ArgType::Greedy { .. } => {
                let count = taken.count();
                self.frontier(state.enter(id, state.pos + count), out);
            }
            ArgType::Repeat { min, .. } => {
                let parsed =
                    taken.take_while(|word| self.parse_value(ty, name, word, state).is_ok());
                for count in (*min).max(1)..=parsed.count() {
                    self.frontier(state.enter(id, state.pos + count), out);
                }
            }
            _ => {
                if let Ok(value) = self.parse_value(ty, name, &rest[0], state) {
                    let mut next = state.enter(id, state.pos + 1);
                    next.args.insert(name, value);
                    self.frontier(next, out);
                }
            }
        }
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
    use crate::lookup::LookupKey;
    use crate::parse::TargetSource;
    use crate::player::PlayerSpec;
    use crate::testing;
    use crate::tree::{arg, command};

    fn at(held: &str, line: &str) -> Suggestions {
        let held = PermissionSet::parse(held).unwrap();
        let cx = testing::context(&held, TargetSource::None);

        testing::registry().suggest(line, line.len(), &cx)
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
    fn one_command_mark_is_dropped_like_the_parser_does() {
        assert_eq!(inserts(&at("*", "!gi")), ["!give"]);
        assert!(inserts(&at("*", "//gi")).is_empty());
        assert_eq!(inserts(&at("*", "/ quest acc")), ["accept"]);
        assert_eq!(inserts(&at("*", "/quest acc")), ["accept"]);
    }

    #[test]
    fn a_command_the_caller_may_not_run_suggests_nothing() {
        let found = at("command.give", "quest ");

        assert!(found.items.is_empty() && found.hints.is_empty());
        assert!(inserts(&at("command.give", "spawn monster @s 2010 ")).is_empty());
    }

    #[test]
    fn a_branch_the_caller_lacks_suggests_neither_players_nor_names() {
        let held = "command.quest.*,-command.quest.clear";

        assert!(inserts(&at(held, "quest clear ")).is_empty());
        assert_eq!(inserts(&at(held, "quest accept @")), ["@s"]);
    }

    #[test]
    fn many_player_selectors_need_their_grant() {
        assert_eq!(inserts(&at("command.give", "give @")), ["@s"]);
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

        let found = testing::registry().suggest("give m", 6, &cx);

        assert_eq!(inserts(&found), ["Mora", "\"Mystic Enhancement Ore\""]);
    }

    #[test]
    fn a_unique_name_goes_in_quoted_and_a_shared_one_as_its_id() {
        let items = at("*", "give @s m");
        let avatars = {
            let held = PermissionSet::all();
            let cx = testing::context(&held, TargetSource::None);
            let registry = CommandRegistry::new(vec![
                command("avatar", "command.avatar")
                    .then(arg("avatar", ArgType::lookup(LookupKey::Avatar)).runs("avatar")),
            ])
            .unwrap();
            registry.suggest("avatar tra", 10, &cx)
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
    fn a_named_parameter_completes_its_values() {
        assert_eq!(
            inserts(&at("*", "quest-report live m=")),
            ["m=Prologue", "m=35200"]
        );
        assert_eq!(
            inserts(&at("*", "quest-report live main=pro")),
            ["main=Prologue"]
        );
    }

    #[test]
    fn a_parameter_the_caller_lacks_is_not_offered() {
        let registry = CommandRegistry::new(vec![
            command("drop", "command.drop").then(
                arg("item", ArgType::lookup(LookupKey::Item))
                    .named("x", "count", ArgType::int(1, 9))
                    .param(
                        crate::tree::param("r", "rare", ArgType::int(1, 9))
                            .requires("command.drop.rare"),
                    )
                    .runs("drop"),
            ),
        ])
        .unwrap();
        let held = PermissionSet::parse("command.drop").unwrap();
        let cx = testing::context(&held, TargetSource::None);

        assert_eq!(
            inserts(&registry.suggest("drop mora ", 10, &cx)),
            ["count="]
        );
    }

    #[test]
    fn a_number_slot_gives_a_hint_instead() {
        let found = at("*", "give @s mora ");

        assert!(found.items.is_empty());
        assert_eq!(found.hints, ["<count> (1 to 1,000,000)"]);
    }
}
