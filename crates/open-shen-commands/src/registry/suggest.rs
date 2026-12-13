//! Completion at a cursor: what may replace the word under it.

use std::ops::Range;

use open_shen_types::PermissionNode;

use crate::arg::lookup::{Candidate, LookupCx, LookupKey};
use crate::arg::player::{self, Caller, OnlinePlayer};
use crate::arg::position::{AXES, Position, Reading, axis_of};
use crate::arg::{ArgType, strip_prefix};
use crate::parse::named;
use crate::parse::{Context, State, TargetSource, Walk, drop_command_mark};
use crate::reader::{Word, quote, read_partial};
use crate::registry::{Builtin, CommandRegistry, Found};
use crate::tree::grant::{SELECTOR_MANY, others};
use crate::tree::{CommandTree, NamedParam, Node, NodeId, NodeKind};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Suggestions {
    /// From the word's start to the cursor, the bytes an insert replaces, as rustyline does.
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
        // The parser never takes a quoted command word.
        if words.first().is_some_and(|first| first.quoted) {
            return found;
        }

        match words.first().map(|first| self.find(&first.text)) {
            None => self.suggest_commands(&partial, cx, &mut found),
            Some(Some(Found::Builtin(tree))) if tree.is_help() => {
                self.suggest_help(&words, &partial, cx, &mut found)
            }
            Some(Some(Found::Builtin(tree))) => in_tree(tree, &words, &partial, cx, &mut found),
            Some(Some(Found::Command(tree))) => in_tree(tree, &words, &partial, cx, &mut found),
            Some(None) => {}
        }

        found
    }

    fn suggest_commands(&self, partial: &Word, cx: &Context<'_>, found: &mut Suggestions) {
        if partial.quoted {
            return;
        }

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
            found.push(format!("{mark}{name}"), name.to_owned());
        }
    }

    /// `help` takes the commands the caller may run, then the subcommands they may.
    fn suggest_help(
        &self,
        words: &[Word],
        partial: &Word,
        cx: &Context<'_>,
        found: &mut Suggestions,
    ) {
        let Some(command) = words.get(1) else {
            return self.suggest_commands(partial, cx, found);
        };

        let Some(Found::Command(tree)) = self.find(&command.text) else {
            return;
        };

        let allowed = tree.allowed_nodes(cx.permissions);
        let mut node = CommandTree::<H>::ROOT;
        for word in &words[2..] {
            match tree.subcommand(node, &word.text, &allowed) {
                Ok(next) => node = next,
                Err(_) => return,
            }
        }

        if !allowed[node.0 as usize] || partial.quoted {
            return;
        }

        for (id, child) in tree.children(node) {
            if let NodeKind::Literal { name, .. } = &child.kind
                && allowed[id.0 as usize]
                && starts_with(name, &partial.text)
            {
                found.push(name.to_lowercase(), name.to_string());
            }
        }
    }
}

impl CommandTree<Builtin> {
    fn is_help(&self) -> bool {
        let root = self.node(Self::ROOT);
        root.run.is_some_and(|run| *self.run(run) == Builtin::Help)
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
    let line_end = words.last().map_or(0, |word| word.span.end);
    let walk = Walk::new(tree, words, line_end, cx);
    let allowed = &walk.allowed;
    if !allowed[CommandTree::<H>::ROOT.0 as usize] {
        return;
    }

    let mut states = Vec::new();
    walk.frontier(State::start(CommandTree::<H>::ROOT), &mut states);

    let at = Here { tree, walk: &walk, allowed, partial, cx };
    for (state, reach) in states {
        if !allowed[state.node.0 as usize] {
            continue;
        }

        let node = tree.node(state.node);
        match reach {
            Reach::Axes(typed) => {
                at.axes(typed, found);
                continue;
            }
            Reach::Open => {
                at.children(&state, found);
                at.inside(node, &state, found);
            }
            Reach::Named => {}
        }

        if node.run.is_some() {
            at.named(&state, found);
        }
    }
}

/// How far a reading of the line got.
pub(crate) enum Reach {
    /// On its node, the next word free.
    Open,
    /// Past named parameters, so only more of them follow.
    Named,
    /// Inside a position, after this many of its axes.
    Axes(usize),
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
    /// What the argument the reading stands on still takes: a repeat's next element, a scene.
    fn inside(&self, node: &Node, state: &State, found: &mut Suggestions) {
        let NodeKind::Argument { name, ty } = &node.kind else {
            return;
        };

        match ty {
            // A repeat has no children; what follows one element is another.
            ArgType::Repeat { .. } => self.argument(name, ty, state, found),
            ArgType::Location => self.scenes(name, state, found),
            _ => {}
        }
    }

    /// A location's scene, offered only right after its `x y z`.
    fn scenes(&self, name: &str, state: &State, found: &mut Suggestions) {
        let Ok(Position::Axes { scene: None, .. }) = state.args.position(name) else {
            return;
        };

        let lookup_cx = LookupCx { target: state.target.as_ref(), parsed: &state.args };
        let candidates = self
            .cx
            .lookup
            .suggest(LookupKey::Scene, &self.partial.text, &lookup_cx);
        self.names(LookupKey::Scene, &lookup_cx, &candidates, "", found);
    }

    /// `~` and the axes still to come, after `typed` of them.
    fn axes(&self, typed: usize, found: &mut Suggestions) {
        self.tilde(found);

        let rest: Vec<String> = AXES[typed..]
            .iter()
            .map(|axis| format!("<{axis}>"))
            .collect();
        found.hints.push(rest.join(" "));
    }

    /// The first word of a position: online players by nickname, and `~`.
    fn destinations(&self, ty: &ArgType, found: &mut Suggestions) {
        let online = self.cx.players.online(&self.partial.text);
        for player in &online {
            self.nickname(player, &online, found);
        }

        self.tilde(found);
        found.hints.push(ty.hint("", self.cx.locale));
    }

    /// Only for a player: the console, the CLI and the admin API stand nowhere `~` could read.
    fn tilde(&self, found: &mut Suggestions) {
        let stands = matches!(self.cx.caller, Caller::Player(_));
        if stands && !self.partial.quoted && starts_with("~", &self.partial.text) {
            found.push("~".to_owned(), "~".to_owned());
        }
    }

    /// A nickname goes in as typed when it reads back to this player alone, else as `@<uid>`.
    fn nickname(&self, player: &OnlinePlayer, online: &[OnlinePlayer], found: &mut Suggestions) {
        let nickname = &player.nickname;
        let label = format!("{nickname} ({})", player.uid);
        match player.reads_back(online, |word| self.walk.is_parameter(word)) {
            true => found.push(quote(nickname, false), label),
            false => found.push(format!("@{}", player.uid), label),
        }
    }

    fn children(&self, state: &State, found: &mut Suggestions) {
        let partial = self.partial;
        for (id, child) in self.tree.children(state.node) {
            if !self.allowed[id.0 as usize] {
                continue;
            }

            match &child.kind {
                NodeKind::Literal { name, .. } => {
                    if !partial.quoted && starts_with(name, &partial.text) {
                        found.push(name.to_lowercase(), name.to_string());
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
                        found.push(quote(bare, false), choice.to_string());
                    }
                }
            }
            ArgType::Lookup { key, .. } => {
                let lookup_cx = LookupCx { target: state.target.as_ref(), parsed: &state.args };
                let candidates = self.cx.lookup.suggest(*key, partial, &lookup_cx);
                self.names(*key, &lookup_cx, &candidates, "", found);
            }
            ArgType::Repeat { element, .. } => self.argument(name, element, state, found),
            ArgType::Position | ArgType::Location => self.destinations(ty, found),
            _ => found.hints.push(ty.hint(name, self.cx.locale)),
        }
    }

    /// Without `.others` the caller may only aim at themselves, so nobody else is listed.
    fn players(&self, found: &mut Suggestions) {
        let partial = self.partial;
        let held = self.cx.permissions;
        let many = PermissionNode::parse(SELECTOR_MANY).expect("the selector node is valid");
        let others_too = self
            .tree
            .permission()
            .is_none_or(|base| held.allows(&others(base)));

        let mut selectors = Vec::new();
        if let Caller::Player(_) = self.cx.caller {
            selectors.push("@s");
        }

        if others_too && held.allows(&many) {
            selectors.extend(["@a", "@w"]);
        }

        for selector in selectors {
            if !partial.quoted && starts_with(selector, &partial.text) {
                found.push(selector.to_owned(), selector.to_owned());
            }
        }

        // Any twin of a nickname starts with the same prefix, so it's in this list too.
        let online = self.cx.players.online(&partial.text);
        for player in &online {
            if !others_too && self.cx.caller.uid() != Some(player.uid) {
                continue;
            }

            self.nickname(player, &online, found);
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
        let given = |param: &NamedParam| state.args.get(&param.name).is_some();
        if let Some((param, value)) = named::split(partial, &params) {
            let head = &partial[..partial.len() - value.len()];
            match (given(param), head.ends_with('=')) {
                (true, _) => {}
                (false, true) => self.param_value(param, head, value, state, found),
                // The bare prefix form takes a digit first, which no name completes.
                (false, false) => found.hints.push(param.ty.hint(&param.name, self.cx.locale)),
            }
            return;
        }

        for param in params {
            let typed = starts_with(&param.name, partial) || starts_with(&param.prefix, partial);
            if !given(param) && typed {
                let label = format!("{} ({})", param.name, param.prefix);
                found.push(format!("{}=", param.name), label);
            }
        }
    }

    /// The values after `head`, the typed `key=`.
    fn param_value(
        &self,
        param: &NamedParam,
        head: &str,
        value: &str,
        state: &State,
        found: &mut Suggestions,
    ) {
        match &param.ty {
            ArgType::Choice { names, prefix } => {
                for choice in names {
                    let bare = strip_prefix(choice, prefix.as_deref());
                    if starts_with(bare, value) || starts_with(choice, value) {
                        found.push(format!("{head}{bare}"), choice.to_string());
                    }
                }
            }
            ArgType::Lookup { key, .. } => {
                let lookup_cx = LookupCx { target: state.target.as_ref(), parsed: &state.args };
                let candidates = self.cx.lookup.suggest(*key, value, &lookup_cx);
                self.names(*key, &lookup_cx, &candidates, head, found);
            }
            ty => found.hints.push(ty.hint(&param.name, self.cx.locale)),
        }
    }

    /// A name that resolves to its own row alone goes in as typed, any other as its id.
    fn names(
        &self,
        key: LookupKey,
        lookup_cx: &LookupCx<'_>,
        candidates: &[Candidate],
        head: &str,
        found: &mut Suggestions,
    ) {
        for candidate in candidates {
            let name = &candidate.name;
            let quoted = quote(name, false);
            let lookup = self.cx.lookup;
            // After `key=` no quote may open; a bare word shaped like a parameter ends a repeat.
            let reads_back = match head.is_empty() {
                true => candidate
                    .reads_back(lookup, key, lookup_cx, |word| self.walk.is_parameter(word)),
                false => {
                    quoted == name.as_ref()
                        && candidate.reads_back(lookup, key, lookup_cx, |_| false)
                }
            };

            match reads_back {
                true => found.push(format!("{head}{quoted}"), name.to_string()),
                false => found.push(format!("{head}{}", candidate.id), candidate.label()),
            }
        }
    }
}

impl<H> Walk<'_, H> {
    /// Readings that take every word; flagged ones ended in named parameters, so only more follow.
    pub(crate) fn frontier(&self, state: State, out: &mut Vec<(State, Reach)>) {
        let Some(word) = self.words.get(state.pos) else {
            out.push((state, Reach::Open));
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
            out.push((done, Reach::Named));
        }
    }

    fn frontier_player(
        &self,
        state: &State,
        id: NodeId,
        word: &Word,
        named: bool,
        out: &mut Vec<(State, Reach)>,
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
        out: &mut Vec<(State, Reach)>,
    ) {
        let rest = &self.words[state.pos..];
        let taken = rest.iter().take_while(|word| !self.looks_named(word));
        match ty {
            ArgType::Position | ArgType::Location => {
                self.frontier_position(state, id, name, ty, out)
            }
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

impl<H> Walk<'_, H> {
    /// Each reading of a position slot, and one inside it when the line ends among its axes.
    fn frontier_position(
        &self,
        state: &State,
        id: NodeId,
        name: &str,
        ty: &ArgType,
        out: &mut Vec<(State, Reach)>,
    ) {
        let rest = &self.words[state.pos..];
        match self.read_position(state) {
            Ok(Reading::Player(uid)) => {
                let position = Position::Player(uid);
                self.frontier(self.take_position(state, id, name, position), out);
            }
            Ok(Reading::Axes(axes)) => {
                let position = Position::Axes { axes, scene: None };
                self.frontier(self.take_position(state, id, name, position), out);

                let scene = rest
                    .get(AXES.len())
                    .filter(|word| !self.looks_named(word))
                    .and_then(|word| self.scene(word, state).ok());
                if *ty == ArgType::Location
                    && let Some(scene) = scene
                {
                    let position = Position::Axes { axes, scene: Some(scene) };
                    self.frontier(self.take_position(state, id, name, position), out);
                }
            }
            Err(_) => {}
        }

        // The line ends among the axes, so the word being typed is the next one.
        let all_axes = rest.iter().all(|word| axis_of(word).is_some());
        if rest.len() < AXES.len() && all_axes {
            out.push((state.enter(id, self.words.len()), Reach::Axes(rest.len())));
        }
    }
}

impl Suggestions {
    fn push(&mut self, insert: String, label: String) {
        if !self.items.iter().any(|item| item.insert == insert) {
            self.items.push(Suggestion { insert, label });
        }
    }
}

fn starts_with(name: &str, typed: &str) -> bool {
    name.to_lowercase().starts_with(&typed.to_lowercase())
}

#[cfg(test)]
mod tests {
    use open_shen_types::{PermissionSet, Uid};

    use super::*;
    use crate::arg::lookup::LookupKey;
    use crate::arg::player::{OnlinePlayer, PlayerSpec, Players};
    use crate::parse::TargetSource;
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
        let found = at("*", "give ");

        assert_eq!(inserts(&found), ["@s", "@a", "@w", "Lumine", "@7", "@8"]);
        assert_eq!(found.items[4].label, "Paimon (7)");
        assert_eq!(inserts(&at("*", "give @")), ["@s", "@a", "@w"]);
    }

    /// A nickname that reads as a uid, a selector or a named parameter.
    struct Misread;

    impl Players for Misread {
        fn online(&self, _: &str) -> Vec<OnlinePlayer> {
            [(9, "12345"), (10, "@a"), (11, "x5")]
                .into_iter()
                .map(|(uid, name)| OnlinePlayer { uid: Uid(uid), nickname: name.into() })
                .collect()
        }

        fn known(&self, _: Uid) -> bool {
            true
        }
    }

    #[test]
    fn a_nickname_that_would_read_as_something_else_goes_in_as_its_uid() {
        let held = PermissionSet::all();
        let cx = Context {
            players: &Misread,
            ..testing::context(&held, TargetSource::None)
        };

        let registry = CommandRegistry::new(vec![testing::drop()]).unwrap();

        let found = registry.suggest("drop ", 5, &cx);

        assert_eq!(inserts(&found), ["@s", "@a", "@w", "@9", "@10", "@11"]);
    }

    #[test]
    fn without_others_only_the_caller_is_offered() {
        assert_eq!(inserts(&at("command.give", "give ")), ["@s"]);
        assert_eq!(
            inserts(&at("command.give,command.selector.many", "give @")),
            ["@s"]
        );
        assert_eq!(
            inserts(&at("command.give,command.give.others", "give ")),
            ["@s", "Lumine", "@7", "@8"]
        );
    }

    #[test]
    fn a_repeat_offers_its_element_after_the_first() {
        let found = at("*", "mail @s Hi Body 202:10 ");

        assert_eq!(inserts(&found), ["limit_type="]);
        assert_eq!(found.hints, ["<item>:<count>"]);
    }

    #[test]
    fn a_quoted_command_word_suggests_nothing() {
        assert!(inserts(&at("*", "\"giv")).is_empty());
        assert!(inserts(&at("*", "\"give\" @")).is_empty());
    }

    #[test]
    fn help_offers_the_commands_then_their_subcommands() {
        assert_eq!(inserts(&at("*", "help qu")), ["quest", "quest-report"]);
        assert_eq!(
            inserts(&at("command.quest.*,-command.quest.clear", "help quest ")),
            ["accept", "finish", "finish-parent"]
        );
        assert!(inserts(&at("command.give", "help quest ")).is_empty());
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

    fn catch(line: &str) -> Vec<String> {
        let held = PermissionSet::all();
        let cx = testing::context(&held, TargetSource::None);
        let monster = arg("monster", ArgType::lookup(LookupKey::CatchableMonster));
        let registry = CommandRegistry::new(vec![
            command("catch", "command.catch").then(monster.runs("catch")),
        ])
        .unwrap();

        let found = registry.suggest(line, line.len(), &cx);

        inserts(&found).into_iter().map(String::from).collect()
    }

    #[test]
    fn a_name_an_offered_row_shares_with_a_left_out_one_goes_in_as_its_id() {
        assert_eq!(catch("catch f"), [testing::FOX.to_string()]);
    }

    #[test]
    fn a_name_that_resolves_to_another_row_goes_in_as_its_id() {
        assert_eq!(catch("catch c"), [testing::CRAB.to_string()]);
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
    fn a_name_shaped_like_a_parameter_goes_in_as_its_id() {
        let registry = CommandRegistry::new(vec![testing::drop()]).unwrap();
        let held = PermissionSet::all();
        let cx = testing::context(&held, TargetSource::None);

        let found = registry.suggest("drop @s x", 9, &cx);

        assert_eq!(inserts(&found), ["205"]);
        assert_eq!(found.items[0].label, "x5 (205)");
    }

    #[test]
    fn a_shared_name_after_a_parameter_key_goes_in_as_its_id() {
        let registry = CommandRegistry::new(vec![
            command("av", "command.av").then(
                arg("x", ArgType::word("<x>"))
                    .named("a", "avatar", ArgType::lookup(LookupKey::Avatar))
                    .runs("av"),
            ),
        ])
        .unwrap();
        let held = PermissionSet::all();
        let cx = testing::context(&held, TargetSource::None);

        let found = registry.suggest("av x a=tra", 10, &cx);

        assert_eq!(
            inserts(&found),
            ["a=10000005", "a=10000007", "a=10000117", "a=10000118"]
        );
    }

    #[test]
    fn the_bare_prefix_form_gets_its_value_hint() {
        let found = at("*", "spawn monster @s 2010 lv9");

        assert!(found.items.is_empty());
        assert_eq!(found.hints, ["<level> (1 to 200)"]);
        assert_eq!(
            at("*", "quest-report live m3").hints,
            ["<main> (main quest name or id)"]
        );
    }

    #[test]
    fn a_parameter_already_given_gets_no_value_hint() {
        let found = at("*", "spawn monster @s 2010 lv5 lv=");

        assert!(found.items.is_empty() && found.hints.is_empty());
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

    #[test]
    fn a_duration_slot_gives_its_hint() {
        let found = at("*", "announce ");

        assert!(found.items.is_empty());
        assert_eq!(
            found.hints,
            ["<seconds> (1 to 3,600 seconds, for example 90 or 1m30s)"]
        );
    }

    fn at_tp(line: &str) -> Suggestions {
        let held = PermissionSet::all();
        let cx = testing::context(&held, TargetSource::None);
        let registry = CommandRegistry::new(vec![testing::tp(), testing::look()]).unwrap();

        registry.suggest(line, line.len(), &cx)
    }

    #[test]
    fn a_position_offers_online_players_and_a_tilde_first() {
        let found = at_tp("tp @s ");

        assert_eq!(inserts(&found), ["Lumine", "@7", "@8", "~"]);
        assert_eq!(found.hints, ["<player|x y z [scene]>"]);
        assert_eq!(inserts(&at_tp("tp @s ~")), ["~"]);
        assert_eq!(inserts(&at_tp("tp @s lu")), ["Lumine"]);
    }

    #[test]
    fn a_caller_with_no_position_is_offered_no_tilde() {
        let held = PermissionSet::all();
        let cx = Context {
            caller: Caller::Operator,
            ..testing::context(&held, TargetSource::None)
        };
        let registry = CommandRegistry::new(vec![testing::tp()]).unwrap();
        let at = |line: &str| registry.suggest(line, line.len(), &cx);

        assert_eq!(inserts(&at("tp @7 ")), ["Lumine", "@7", "@8"]);
        assert!(at("tp @7 1 ").items.is_empty());
        assert_eq!(at("tp @7 1 ").hints, ["<y> <z>"]);
    }

    #[test]
    fn a_position_hints_the_axes_still_to_come() {
        let one = at_tp("tp @s 1 ");
        let two = at_tp("look @s ~ ~5 ");

        assert_eq!(inserts(&one), ["~"]);
        assert_eq!(one.hints, ["<y> <z>"]);
        assert_eq!(two.hints, ["<z>"]);
    }

    #[test]
    fn a_location_offers_scenes_after_three_coordinates_only() {
        let found = at_tp("tp @s 1 2 ~ ");

        assert_eq!(inserts(&found), ["Teyvat"]);
        assert!(at_tp("look @s 1 2 ~ ").items.is_empty());
        assert!(at_tp("tp @s lumine ").items.is_empty());
        assert!(at_tp("tp @s 1 2 3 teyvat ").items.is_empty());
    }
}
