//! The walk: a line through one command's tree to a handler and its `Args`.

use std::cmp::Ordering;

use open_shen_types::{PermissionSet, Uid};

use crate::arg::{ArgType, ArgValue};
use crate::args::Args;
use crate::error::{ErrorKind, Expectation, ParseError, closest};
use crate::help::HelpLayout;
use crate::lookup::{Lookup, LookupCx, LookupKey};
use crate::named;
use crate::player::{self, Caller, PlayerSpec, Players};
use crate::position::{AXES, Axis, Position};
use crate::reader::{self, Word, quote};
use crate::tree::{CommandTree, NamedParam, NodeId, NodeKind, RunId, TargetRule};

/// Who is asking and what the frontend can resolve for them.
pub struct Context<'a> {
    pub caller: Caller,
    /// The console operator passes `PermissionSet::all()`.
    pub permissions: &'a PermissionSet,
    pub target: TargetSource,
    pub lookup: &'a dyn Lookup,
    pub players: &'a dyn Players,
    pub help: HelpLayout,
}

/// Where a target comes from when the line does not type one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetSource {
    /// Nowhere: a targeted line must type it.
    None,
    /// Set by `target`; a line may leave its slot out, and one that reads both ways is refused.
    Remembered(PlayerSpec),
    /// A target game re-parsing canonical args: the slot is always filled from here.
    Supplied(PlayerSpec),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Parsed {
    pub run: RunId,
    pub args: Args,
    /// As typed, or the remembered one when the line left it out.
    pub target: Option<PlayerSpec>,
    /// Every node the line passed, the command's literal first.
    pub path: Vec<NodeId>,
    canonical: Vec<String>,
    /// The target slot's index in `canonical`, typed or not; past an unknown argument, the end.
    target_at: Option<usize>,
    target_left_out: bool,
    raw: Vec<String>,
}

impl Parsed {
    /// Did the remembered target fill a slot the line left out?
    pub fn target_left_out(&self) -> bool {
        self.target_left_out
    }

    /// Ids, lowercase literals and `name=value`, target left out: it travels as the uid.
    pub fn canonical_args(&self) -> String {
        self.canonical.join(" ")
    }

    /// `canonical_args` word by word, each written so the reader gives it back.
    pub fn canonical_words(&self) -> &[String] {
        &self.canonical
    }

    /// The line's words after the command's name as typed, quotes kept, a typed target left out.
    pub fn raw_words(&self) -> &[String] {
        &self.raw
    }

    /// The command's name, then its canonical args.
    pub fn canonical_line<H>(&self, tree: &CommandTree<H>) -> String {
        let words = std::iter::once(tree.name()).chain(self.canonical.iter().map(String::as_str));

        words.collect::<Vec<_>>().join(" ")
    }

    /// The canonical line with the target in its slot, last when an unknown argument hides it.
    pub fn canonical_line_with_target<H>(&self, tree: &CommandTree<H>) -> String {
        let mut words = self.canonical.clone();
        if let (Some(at), Some(target)) = (self.target_at, self.target) {
            words.insert(at, target.to_string());
        }

        std::iter::once(tree.name().to_owned())
            .chain(words)
            .collect::<Vec<_>>()
            .join(" ")
    }
}

impl<H> CommandTree<H> {
    /// Parses `line`, whose first word names this command, in any case or by alias.
    pub fn parse(&self, line: &str, cx: &Context<'_>) -> Result<Parsed, ParseError> {
        let words = command_words(line)?;
        parse_words(self, &words, line.len(), cx)
    }
}

/// The line's words with a leading `/` or `!` dropped, as chat users type them.
pub(crate) fn command_words(line: &str) -> Result<Vec<Word>, ParseError> {
    let mut words = reader::read(line).map_err(|unclosed| ParseError {
        kind: ErrorKind::UnclosedQuote,
        span: unclosed.at..line.len(),
        node: None,
    })?;

    drop_command_mark(&mut words);

    Ok(words)
}

/// The command a line names, as `run_line` finds it; `None` for an empty or unreadable line.
pub fn command_name(line: &str) -> Option<String> {
    let words = command_words(line).ok()?;

    words.into_iter().next().map(|word| word.text)
}

/// One leading `/` or `!` off the first word, and the word with it when nothing else is left.
pub(crate) fn drop_command_mark(words: &mut Vec<Word>) {
    let Some(first) = words.first_mut() else {
        return;
    };

    if !first.quoted && first.text.starts_with(['/', '!']) {
        first.text.remove(0);
        first.span.start += 1;
        if first.text.is_empty() {
            words.remove(0);
        }
    }
}

pub(crate) fn parse_words<H>(
    tree: &CommandTree<H>,
    words: &[Word],
    line_end: usize,
    cx: &Context<'_>,
) -> Result<Parsed, ParseError> {
    let walk = Walk::new(tree, words, line_end, cx);
    let root = CommandTree::<H>::ROOT;
    let named = words
        .first()
        .is_some_and(|word| !word.quoted && tree.node(root).kind.matches_literal(&word.text));
    if !named {
        let expected = vec![Expectation::Literal(tree.name().into())];
        return Err(walk.error(Fail::expected(0, root, expected)));
    }

    let state = State::start(root);

    let done = walk.walk(state).map_err(|fail| walk.error(fail))?;
    let run = tree
        .node(done.node)
        .run
        .expect("the walk ends only on a runnable node");
    let raw = words.iter().enumerate().skip(1);
    let raw = raw.filter(|(at, _)| Some(*at) != done.target_word);

    Ok(Parsed {
        run,
        args: done.args,
        target: done.target,
        path: done.path,
        canonical: done.canonical,
        target_at: done.target_at,
        target_left_out: done.target_left_out,
        raw: raw.map(|(_, word)| word.typed()).collect(),
    })
}

#[derive(Clone)]
pub(crate) struct State {
    pub(crate) node: NodeId,
    pub(crate) pos: usize,
    pub(crate) args: Args,
    pub(crate) target: Option<PlayerSpec>,
    pub(crate) path: Vec<NodeId>,
    canonical: Vec<String>,
    target_at: Option<usize>,
    target_left_out: bool,
    /// Which of the line's words the typed target was.
    target_word: Option<usize>,
}

impl State {
    /// On the command's literal, its word taken.
    pub(crate) fn start(root: NodeId) -> Self {
        Self {
            node: root,
            pos: 1,
            args: Args::default(),
            target: None,
            path: vec![root],
            canonical: Vec::new(),
            target_at: None,
            target_left_out: false,
            target_word: None,
        }
    }

    pub(crate) fn enter(&self, node: NodeId, pos: usize) -> Self {
        let mut next = self.clone();
        next.node = node;
        next.pos = pos;
        next.path.push(node);

        next
    }

    /// On the target slot, holding `target` whether typed or not.
    pub(crate) fn aim(&self, slot: NodeId, pos: usize, target: PlayerSpec) -> Self {
        let mut next = self.enter(slot, pos);
        next.target = Some(target);
        next.target_at = Some(next.canonical.len());

        next
    }

    /// Named parameters in scope here: those on every node of the path.
    pub(crate) fn scope<'t, H>(&self, tree: &'t CommandTree<H>) -> Vec<&'t NamedParam> {
        self.path
            .iter()
            .flat_map(|node| &tree.node(*node).named)
            .collect()
    }
}

/// Why one reading of the line stopped, at which word.
#[derive(Debug)]
pub(crate) struct Fail {
    pos: usize,
    node: NodeId,
    kind: FailKind,
}

#[derive(Debug)]
enum FailKind {
    /// One alternative's own error; merged with others at the same word, it becomes `expected`.
    Specific(ErrorKind, Expectation),
    Expected(Vec<Expectation>, Vec<Box<str>>),
    /// A word past the end of the command; any other error at the same word wins.
    Weak(ErrorKind),
    /// Never merged: two readings both parse, or the target lies where the walk can't read.
    Final(ErrorKind),
}

impl Fail {
    fn expected(pos: usize, node: NodeId, expected: Vec<Expectation>) -> Self {
        Self {
            pos,
            node,
            kind: FailKind::Expected(expected, Vec::new()),
        }
    }

    fn specific(pos: usize, node: NodeId, kind: ErrorKind, expected: Expectation) -> Self {
        Self {
            pos,
            node,
            kind: FailKind::Specific(kind, expected),
        }
    }

    /// The error at the furthest word; at one word, every alternative's expectations merge.
    fn furthest(mut fails: Vec<Fail>) -> Fail {
        let pos = fails
            .iter()
            .map(|fail| fail.pos)
            .max()
            .expect("at least one fail");
        fails.retain(|fail| fail.pos == pos);

        if let Some(at) = fails
            .iter()
            .position(|fail| matches!(fail.kind, FailKind::Final(_)))
        {
            return fails.swap_remove(at);
        }

        if fails
            .iter()
            .any(|fail| !matches!(fail.kind, FailKind::Weak(_)))
        {
            fails.retain(|fail| !matches!(fail.kind, FailKind::Weak(_)));
        }

        if fails.len() == 1 {
            return fails.remove(0);
        }

        let node = fails[0].node;
        let (mut expected, mut close) = (Vec::new(), Vec::new());
        for fail in fails {
            match fail.kind {
                FailKind::Specific(_, expectation) => expected.push(expectation),
                FailKind::Expected(more, closest) => {
                    expected.extend(more);
                    close.extend(closest);
                }
                FailKind::Weak(_) | FailKind::Final(_) => {}
            }
        }

        dedup_in_order(&mut expected);
        dedup_in_order(&mut close);

        Fail {
            pos,
            node,
            kind: FailKind::Expected(expected, close),
        }
    }

    /// The two readings of a target slot: furthest first, then a word that was meant as a player.
    fn either_reading(left_out: Fail, typed: Fail) -> Fail {
        let meant_as_player = matches!(
            &typed.kind,
            FailKind::Specific(
                ErrorKind::AmbiguousPlayer { .. } | ErrorKind::BadUid { .. },
                Expectation::Target,
            )
        );

        match left_out.pos.cmp(&typed.pos) {
            Ordering::Greater => left_out,
            Ordering::Less => typed,
            Ordering::Equal if meant_as_player => typed,
            Ordering::Equal => left_out,
        }
    }
}

fn dedup_in_order<T: PartialEq>(items: &mut Vec<T>) {
    let mut kept: Vec<T> = Vec::new();
    for item in items.drain(..) {
        if !kept.contains(&item) {
            kept.push(item);
        }
    }

    *items = kept;
}

pub(crate) struct Walk<'a, H> {
    pub(crate) tree: &'a CommandTree<H>,
    pub(crate) words: &'a [Word],
    line_end: usize,
    pub(crate) cx: &'a Context<'a>,
    every_param: Vec<&'a NamedParam>,
    /// The caller's `allowed_nodes`, so an error names no subcommand they lack.
    pub(crate) allowed: Vec<bool>,
}

impl<'a, H> Walk<'a, H> {
    pub(crate) fn new(
        tree: &'a CommandTree<H>,
        words: &'a [Word],
        line_end: usize,
        cx: &'a Context<'a>,
    ) -> Self {
        let every_param = tree.nodes().iter().flat_map(|node| &node.named).collect();
        let allowed = tree.allowed_nodes(cx.permissions);
        Self { tree, words, line_end, cx, every_param, allowed }
    }

    fn error(&self, fail: Fail) -> ParseError {
        let got = self.words.get(fail.pos);
        let span = got.map_or(self.line_end..self.line_end, |word| word.span.clone());
        let kind = match fail.kind {
            FailKind::Expected(expected, _)
                if got.is_none() && expected == [Expectation::Target] =>
            {
                ErrorKind::MissingTarget
            }
            FailKind::Expected(expected, closest) => ErrorKind::Expected {
                expected,
                got: got.map(|word| word.text.as_str().into()),
                closest,
            },
            FailKind::Specific(kind, _) | FailKind::Weak(kind) | FailKind::Final(kind) => kind,
        };

        ParseError { kind, span, node: Some(fail.node) }
    }

    /// Unquoted and shaped like one of the command's parameters, so no positional takes it.
    pub(crate) fn looks_named(&self, word: &Word) -> bool {
        !word.quoted && self.is_parameter(&word.text)
    }

    pub(crate) fn is_parameter(&self, text: &str) -> bool {
        named::split(text, &self.every_param).is_some()
    }

    fn walk(&self, state: State) -> Result<State, Fail> {
        let node = self.tree.node(state.node);
        let Some(word) = self.words.get(state.pos) else {
            return match node.run {
                Some(_) => Ok(state),
                None => self.at_end(state),
            };
        };

        let literal = self
            .tree
            .children(state.node)
            .find(|(_, child)| !word.quoted && child.kind.matches_literal(&word.text));
        if let Some((id, child)) = literal {
            let mut next = state.enter(id, state.pos + 1);
            next.args.insert_literal(child.kind.name());
            next.canonical.push(child.kind.name().to_owned());
            return self.walk(next);
        }

        let mut fails = self.literal_fails(&state, word);
        let named = self.looks_named(word);
        let mut positional = false;
        for (id, child) in self.tree.children(state.node) {
            let NodeKind::Argument { name, ty } = &child.kind else {
                continue;
            };

            positional = true;
            let read = match named && *ty != ArgType::Unknown {
                true => self.parameter_shaped(&state, id, name, ty),
                false => self.argument(&state, id, name, ty),
            };

            match read {
                Ok(done) => return Ok(done),
                Err(fail) => fails.push(fail),
            }
        }

        if node.run.is_some() {
            match self.named(state.clone()) {
                Ok(done) => return Ok(done),
                Err(fail) if named || !positional => fails.push(fail),
                Err(_) => {}
            }
        }

        if fails.is_empty() {
            fails.push(self.unexpected(&state, word));
        }

        Err(Fail::furthest(fails))
    }

    fn unexpected(&self, state: &State, word: &Word) -> Fail {
        let kind = ErrorKind::Unexpected { got: word.text.as_str().into() };
        Fail {
            pos: state.pos,
            node: state.node,
            kind: FailKind::Weak(kind),
        }
    }

    fn literal_fails(&self, state: &State, word: &Word) -> Vec<Fail> {
        let literals: Vec<&str> = self
            .tree
            .children(state.node)
            .filter(|(id, child)| {
                self.allowed[id.0 as usize] && matches!(child.kind, NodeKind::Literal { .. })
            })
            .map(|(_, child)| child.kind.name())
            .collect();
        if literals.is_empty() {
            return Vec::new();
        }

        let expected = literals
            .iter()
            .map(|name| Expectation::Literal((*name).into()))
            .collect();
        let close = closest(&word.text, literals);

        vec![Fail {
            pos: state.pos,
            node: state.node,
            kind: FailKind::Expected(expected, close),
        }]
    }

    /// The line ended on a node that cannot run; a remembered target may still fill its slot.
    fn at_end(&self, state: State) -> Result<State, Fail> {
        let mut fails = Vec::new();
        for (id, child) in self.tree.children(state.node) {
            let (name, ty) = match &child.kind {
                NodeKind::Literal { .. } if !self.allowed[id.0 as usize] => continue,
                NodeKind::Literal { name, .. } => {
                    fails.push(Fail::expected(
                        state.pos,
                        state.node,
                        vec![Expectation::Literal(name.clone())],
                    ));
                    continue;
                }
                NodeKind::Argument { name, ty } => (name, ty),
            };

            if *ty == ArgType::Unknown {
                match self.unchecked(&state, id, name) {
                    Ok(done) => return Ok(done),
                    Err(fail) => fails.push(fail),
                }
                continue;
            }

            if *ty == ArgType::Player
                && let Some(skipped) = self.skip_target(&state, id)
            {
                match skipped {
                    Ok(done) => return Ok(done),
                    Err(fail) => fails.push(fail),
                }
                continue;
            }

            fails.push(Fail::expected(
                state.pos,
                state.node,
                vec![expectation(name, ty)],
            ));
        }

        if fails.is_empty() {
            let kind = FailKind::Weak(ErrorKind::Incomplete);
            fails.push(Fail { pos: state.pos, node: state.node, kind });
        }

        Err(Fail::furthest(fails))
    }

    /// A word shaped like a named parameter: a one-word value still gets a try, nothing else.
    fn parameter_shaped(
        &self,
        state: &State,
        id: NodeId,
        name: &str,
        ty: &ArgType,
    ) -> Result<State, Fail> {
        if *ty == ArgType::Player {
            let missing = || {
                Err(Fail::expected(
                    state.pos,
                    state.node,
                    vec![Expectation::Target],
                ))
            };
            return self.skip_target(state, id).unwrap_or_else(missing);
        }

        let quote_it = || {
            let got = self.words[state.pos].text.as_str().into();
            let kind = ErrorKind::ParameterShaped { got, name: name.into() };
            Fail::specific(state.pos, state.node, kind, argument(name))
        };

        if !ty.is_typed_word() {
            return Err(quote_it());
        }

        self.argument(state, id, name, ty)
            .map_err(|fail| match fail.pos == state.pos {
                true => quote_it(),
                false => fail,
            })
    }

    fn argument(&self, state: &State, id: NodeId, name: &str, ty: &ArgType) -> Result<State, Fail> {
        match ty {
            ArgType::Player => self.player(state, id),
            ArgType::Greedy { max_chars } => self.greedy(state, id, name, *max_chars),
            ArgType::Repeat { min, .. } => self.repeat(state, id, name, ty, *min),
            ArgType::Position | ArgType::Location => self.position(state, id, name, ty),
            ArgType::Unknown => self.unchecked(state, id, name),
            _ => {
                let word = &self.words[state.pos];
                let value = self.parse_value(ty, name, word, state).map_err(|kind| {
                    Fail::specific(state.pos, state.node, kind, expectation(name, ty))
                })?;

                let mut next = state.enter(id, state.pos + 1);
                value.canonical(&mut next.canonical);
                next.args.insert(name, value);
                self.walk(next)
            }
        }
    }

    /// Takes the rest of the line as typed, as this build can't tell how many words the type reads.
    fn unchecked(&self, state: &State, id: NodeId, name: &str) -> Result<State, Fail> {
        let rest = &self.words[state.pos..];
        let unaimed = state.target.is_none() && self.tree.target() != TargetRule::None;
        // A player slot past this one hides in the rest, so only a left-out target can fill it.
        let mut next = match unaimed {
            true => self.left_out_past(state, id, name)?,
            false => state.enter(id, state.pos),
        };
        next.pos = self.words.len();
        next.canonical
            .extend(rest.iter().map(|word| quote(&word.text, word.quoted)));
        if unaimed {
            next.target_at = Some(next.canonical.len());
        }
        if let Some(first) = rest.first() {
            next.args
                .insert(name, ArgValue::Word(first.text.as_str().into()));
        }

        // The path stops here, so only the grants up to this node get checked before the game.
        next.node = self.runnable_from(id);

        Ok(next)
    }

    /// The left-out target for a slot past `id`, refused when there is none or one is typed.
    fn left_out_past(&self, state: &State, id: NodeId, name: &str) -> Result<State, Fail> {
        let typed = self.words[state.pos..]
            .iter()
            .position(|word| self.names_player(word));
        // A typo of a sibling literal reads as this argument, so its hint must still win.
        let missed_literal = self.tree.children(state.node).any(|(child, node)| {
            self.allowed[child.0 as usize] && matches!(node.kind, NodeKind::Literal { .. })
        });
        let refused = |pos, kind| Fail {
            pos,
            node: state.node,
            kind: match missed_literal {
                true => FailKind::Weak(kind),
                false => FailKind::Final(kind),
            },
        };

        if let Some(at) = typed {
            let word = self.words[state.pos + at].text.as_str().into();
            let kind = ErrorKind::PlayerPastUnknown { word, name: name.into() };
            let pos = match missed_literal {
                true => state.pos,
                false => state.pos + at,
            };
            return Err(refused(pos, kind));
        }

        let missing = ErrorKind::TargetPastUnknown { name: name.into() };
        self.skip_state(state, id)
            .ok_or_else(|| refused(state.pos, missing))
    }

    /// Would the player argument take this word: an `@` word, a known uid or an online nickname?
    fn names_player(&self, word: &Word) -> bool {
        if word.quoted {
            return false;
        }
        if word.text.starts_with('@') {
            return true;
        }
        // The frontend already checked these against its own players.
        if matches!(self.cx.target, TargetSource::Supplied(_)) {
            return false;
        }

        matches!(
            player::parse(word, self.cx.caller, self.cx.players),
            Ok(_) | Err(ErrorKind::AmbiguousPlayer { .. })
        )
    }

    fn runnable_from(&self, id: NodeId) -> NodeId {
        if self.tree.node(id).run.is_some() {
            return id;
        }

        let (child, _) = self
            .tree
            .children(id)
            .next()
            .expect("a node that can't run has children");
        self.runnable_from(child)
    }

    pub(crate) fn parse_value(
        &self,
        ty: &ArgType,
        name: &str,
        word: &Word,
        state: &State,
    ) -> Result<ArgValue, ErrorKind> {
        let cx = LookupCx { target: state.target.as_ref(), parsed: &state.args };
        ty.parse_word(name, word, self.cx.lookup, &cx)
    }

    /// Both readings of a target slot: typed, and left out for the remembered target.
    fn player(&self, state: &State, id: NodeId) -> Result<State, Fail> {
        if let TargetSource::Supplied(target) = self.cx.target {
            return self.walk(state.aim(id, state.pos, target));
        }

        let word = &self.words[state.pos];
        let typed = match player::parse(word, self.cx.caller, self.cx.players) {
            Ok(spec) => {
                let mut typed = state.aim(id, state.pos + 1, spec);
                typed.target_word = Some(state.pos);
                self.walk(typed)
            }
            Err(kind) => Err(Fail::specific(
                state.pos,
                state.node,
                kind,
                Expectation::Target,
            )),
        };

        let explicit = !word.quoted && word.text.starts_with('@');
        let skipped = match explicit {
            true => None,
            false => self.skip_target(state, id),
        };

        match (skipped, typed) {
            (Some(Ok(left_out)), Ok(_)) => Err(Fail {
                pos: state.pos,
                node: state.node,
                kind: FailKind::Final(ErrorKind::AmbiguousTarget {
                    word: word.text.as_str().into(),
                    argument: self.read_as(&left_out, id).into(),
                }),
            }),
            (Some(Ok(left_out)), Err(_)) => Ok(left_out),
            (_, Ok(typed)) => Ok(typed),
            (Some(Err(left_out)), Err(typed)) => Err(Fail::either_reading(left_out, typed)),
            (None, Err(typed)) => Err(typed),
        }
    }

    /// The remembered-target reading, `None` when the line cannot leave its target out.
    fn skip_target(&self, state: &State, id: NodeId) -> Option<Result<State, Fail>> {
        self.skip_state(state, id).map(|next| self.walk(next))
    }

    /// What the left-out reading took the slot's word for: the node after the slot.
    fn read_as(&self, left_out: &State, slot: NodeId) -> &str {
        let after = left_out
            .path
            .iter()
            .skip_while(|node| **node != slot)
            .nth(1);
        after.map_or("", |node| self.tree.node(*node).kind.name())
    }

    fn greedy(
        &self,
        state: &State,
        id: NodeId,
        name: &str,
        max_chars: usize,
    ) -> Result<State, Fail> {
        let taken: Vec<&str> = self.words[state.pos..]
            .iter()
            .take_while(|word| !self.looks_named(word))
            .map(|word| word.text.as_str())
            .collect();

        if taken.is_empty() {
            return Err(Fail::expected(state.pos, state.node, vec![argument(name)]));
        }

        let text = taken.join(" ");
        let chars = text.chars().count();
        if chars > max_chars {
            let kind = ErrorKind::TooLong { name: name.into(), chars, max: max_chars };
            return Err(Fail::specific(state.pos, state.node, kind, argument(name)));
        }

        let mut next = state.enter(id, state.pos + taken.len());
        let value = ArgValue::Text(text.into());
        value.canonical(&mut next.canonical);
        next.args.insert(name, value);

        self.walk(next)
    }

    fn repeat(
        &self,
        state: &State,
        id: NodeId,
        name: &str,
        ty: &ArgType,
        min: usize,
    ) -> Result<State, Fail> {
        let mut values = Vec::new();
        let mut stopped = None;
        for (pos, word) in self.words.iter().enumerate().skip(state.pos) {
            if self.looks_named(word) {
                break;
            }

            match self.parse_value(ty, name, word, state) {
                Ok(value) => values.push(value),
                Err(kind) => {
                    stopped = Some(Fail::specific(pos, state.node, kind, argument(name)));
                    break;
                }
            }
        }

        let got = values.len();
        let pos = state.pos + got;
        if got < min {
            return Err(match (stopped, got) {
                (Some(stopped), _) => stopped,
                (None, 0) => Fail::expected(pos, state.node, vec![argument(name)]),
                (None, got) => {
                    let kind = ErrorKind::TooFew { name: name.into(), min, got };
                    Fail::specific(pos, state.node, kind, argument(name))
                }
            });
        }

        let mut next = state.enter(id, pos);
        let value = ArgValue::List(values);
        value.canonical(&mut next.canonical);
        next.args.insert(name, value);

        // Past a repeat only named parameters follow, so the element's own error says more.
        self.walk(next).map_err(|fail| match stopped {
            Some(stopped) if stopped.pos >= fail.pos => stopped,
            _ => fail,
        })
    }

    /// A player or `x y z`; a location may add a scene after `x y z` only.
    fn position(&self, state: &State, id: NodeId, name: &str, ty: &ArgType) -> Result<State, Fail> {
        let reading = self
            .read_position(state)
            .map_err(|(pos, kind)| Fail::specific(pos, state.node, kind, argument(name)))?;

        match reading {
            Reading::Player(uid) => {
                let next = self.take_position(state, id, name, Position::Player(uid));
                match self.walk(next) {
                    Err(stopped) if *ty == ArgType::Location => {
                        Err(self.scene_after_player(stopped, state.pos + 1))
                    }
                    walked => walked,
                }
            }
            Reading::Axes(axes) if *ty == ArgType::Location => {
                self.location_axes(state, id, name, axes)
            }
            Reading::Axes(axes) => {
                let position = Position::Axes { axes, scene: None };
                self.walk(self.take_position(state, id, name, position))
            }
        }
    }

    /// Three words that all read as axes, else one word as a player; the error's word on a miss.
    pub(crate) fn read_position(&self, state: &State) -> Result<Reading, (usize, ErrorKind)> {
        let rest = &self.words[state.pos..];
        let words = &rest[..rest.len().min(AXES.len())];
        let axes: Vec<Option<Axis>> = words.iter().map(|word| Axis::parse(&word.text)).collect();
        if let [Some(x), Some(y), Some(z)] = axes[..] {
            return Ok(Reading::Axes([x, y, z]));
        }

        let Some(first) = words.first() else {
            return Err((state.pos, ErrorKind::Incomplete));
        };
        let meant_axes = first.text.starts_with('~') || first.text.parse::<f32>().is_ok();

        match player::one(first, self.cx.caller, self.cx.players) {
            Ok(uid) => Ok(Reading::Player(uid)),
            Err(kind) if !meant_axes => Err((state.pos, kind)),
            Err(_) => match axes.iter().position(Option::is_none) {
                Some(at) => {
                    let got = words[at].text.as_str().into();
                    Err((
                        state.pos + at,
                        ErrorKind::NotACoordinate { axis: AXES[at], got },
                    ))
                }
                None => Err((
                    state.pos + axes.len(),
                    ErrorKind::ShortPosition { got: axes.len() },
                )),
            },
        }
    }

    /// `x y z`, then a scene when the next word reads as one, else none.
    fn location_axes(
        &self,
        state: &State,
        id: NodeId,
        name: &str,
        axes: [Axis; 3],
    ) -> Result<State, Fail> {
        let mut fails = Vec::new();
        let at = state.pos + AXES.len();
        if let Some(word) = self.words.get(at).filter(|word| !self.looks_named(word)) {
            match self.scene(word, state) {
                Ok(scene) => {
                    let position = Position::Axes { axes, scene: Some(scene) };
                    match self.walk(self.take_position(state, id, name, position)) {
                        Ok(done) => return Ok(done),
                        Err(fail) => fails.push(fail),
                    }
                }
                Err(kind) => fails.push(Fail::specific(at, state.node, kind, argument("scene"))),
            }
        }

        let position = Position::Axes { axes, scene: None };
        match self.walk(self.take_position(state, id, name, position)) {
            Ok(done) => Ok(done),
            Err(fail) => {
                fails.push(fail);
                Err(Fail::furthest(fails))
            }
        }
    }

    /// A scene id or name, through the same lookup a `scene` argument uses.
    pub(crate) fn scene(&self, word: &Word, state: &State) -> Result<u32, ErrorKind> {
        let scene = ArgType::lookup(LookupKey::Scene);

        match self.parse_value(&scene, "scene", word, state)? {
            ArgValue::Id(id) => Ok(id),
            _ => Err(ErrorKind::BadId {
                noun: LookupKey::Scene.noun(),
                got: word.text.as_str().into(),
            }),
        }
    }

    /// The word past a player was nothing the tree takes, so it was meant as a scene.
    fn scene_after_player(&self, stopped: Fail, at: usize) -> Fail {
        let unread = matches!(stopped.kind, FailKind::Weak(_)) && stopped.pos == at;
        match self.words.get(at) {
            Some(word) if unread => {
                let kind = ErrorKind::SceneAfterPlayer { got: word.text.as_str().into() };
                Fail::specific(at, stopped.node, kind, argument("scene"))
            }
            _ => stopped,
        }
    }

    /// On the position's node, past the one, three or four words `position` was read from.
    pub(crate) fn take_position(
        &self,
        state: &State,
        id: NodeId,
        name: &str,
        position: Position,
    ) -> State {
        let words = match &position {
            Position::Player(_) => 1,
            Position::Axes { scene, .. } => AXES.len() + usize::from(scene.is_some()),
        };

        let mut next = state.enter(id, state.pos + words);
        let value = ArgValue::Position(position);
        value.canonical(&mut next.canonical);
        next.args.insert(name, value);

        next
    }

    /// Every word from here on must be a named parameter in scope, each at most once.
    pub(crate) fn named(&self, mut state: State) -> Result<State, Fail> {
        let scope = state.scope(self.tree);
        let mut given: Vec<(&str, &str)> = Vec::new();
        while let Some(word) = self.words.get(state.pos) {
            let found = match word.quoted {
                true => None,
                false => named::split(&word.text, &scope),
            };

            let Some((param, value)) = found else {
                return Err(self.not_a_parameter(&state, word, &scope));
            };

            if let Some((_, first)) = given.iter().find(|(name, _)| *name == param.name.as_ref()) {
                let kind = ErrorKind::RepeatedParameter {
                    name: param.name.clone(),
                    first: (*first).into(),
                    second: word.text.as_str().into(),
                };
                return Err(Fail::specific(
                    state.pos,
                    state.node,
                    kind,
                    Expectation::Parameter,
                ));
            }

            let value_word = Word {
                text: value.to_owned(),
                span: word.span.clone(),
                quoted: false,
            };
            let parsed = self
                .parse_value(&param.ty, &param.name, &value_word, &state)
                .and_then(|parsed| {
                    // A value after `=` can't be quoted, so the canonical line couldn't carry it.
                    let spaced = parsed
                        .canonical_bare()
                        .contains(|c: char| c.is_ascii_whitespace());
                    match spaced {
                        true => Err(ErrorKind::NotOneWord { name: param.name.clone() }),
                        false => Ok(parsed),
                    }
                })
                .map_err(|kind| {
                    Fail::specific(state.pos, state.node, kind, Expectation::Parameter)
                })?;

            state
                .canonical
                .push(format!("{}={}", param.name, parsed.canonical_bare()));
            state.args.insert(&param.name, parsed);
            given.push((&param.name, &word.text));
            state.pos += 1;
        }

        Ok(state)
    }

    /// Standing on the target slot with the remembered or supplied target, no word taken.
    pub(crate) fn skip_state(&self, state: &State, id: NodeId) -> Option<State> {
        let target = match self.cx.target {
            TargetSource::None => return None,
            TargetSource::Supplied(target) => target,
            // The `target` builtin is the one untargeted tree with a slot; it must be typed.
            TargetSource::Remembered(_) if self.tree.target() == TargetRule::None => return None,
            TargetSource::Remembered(target) => target,
        };

        let mut next = state.aim(id, state.pos, target);
        next.target_left_out = matches!(self.cx.target, TargetSource::Remembered(_));

        Some(next)
    }

    fn not_a_parameter(&self, state: &State, word: &Word, scope: &[&NamedParam]) -> Fail {
        if scope.is_empty() {
            return self.unexpected(state, word);
        }

        let got = word.text.as_str().into();
        let kind = ErrorKind::UnknownParameter { got, in_scope: named::listed(scope) };

        Fail::specific(state.pos, state.node, kind, Expectation::Parameter)
    }
}

/// What a position slot's words read as, before a location looks for its scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Reading {
    Player(Uid),
    Axes([Axis; 3]),
}

fn argument(name: &str) -> Expectation {
    Expectation::Argument(name.into())
}

fn expectation(name: &str, ty: &ArgType) -> Expectation {
    match ty {
        ArgType::Player => Expectation::Target,
        _ => argument(name),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::Uid;

    use super::*;
    use crate::lookup::LookupKey;
    use crate::testing::{self, Handler, LUMINE, ME, MORA, Online, Pack, X5};
    use crate::tree::{CommandDef, arg, command, literal, player};

    struct Run {
        tree: CommandTree<Handler>,
        parsed: Result<Parsed, ParseError>,
    }

    impl Run {
        fn handler(&self) -> Handler {
            self.tree.run(self.parsed.as_ref().unwrap().run)
        }

        fn args(&self) -> &Args {
            &self.parsed.as_ref().unwrap().args
        }

        fn target(&self) -> Option<PlayerSpec> {
            self.parsed.as_ref().unwrap().target
        }

        fn error(&self) -> String {
            self.parsed.as_ref().unwrap_err().kind.to_string()
        }
    }

    fn parse_as(def: CommandDef<Handler>, line: &str, target: TargetSource) -> Run {
        let tree = def.compile().unwrap();
        let held = PermissionSet::all();
        let parsed = tree.parse(line, &testing::context(&held, target));

        Run { tree, parsed }
    }

    fn typed(def: CommandDef<Handler>, line: &str) -> Run {
        parse_as(def, line, TargetSource::None)
    }

    fn remembered(def: CommandDef<Handler>, line: &str) -> Run {
        parse_as(def, line, TargetSource::Remembered(PlayerSpec::Uid(LUMINE)))
    }

    #[test]
    fn a_line_reads_its_target_and_values() {
        let run = typed(testing::give(), "give @s mora 10");

        assert_eq!(run.handler(), "give");
        assert_eq!(run.target(), Some(PlayerSpec::Caller));
        assert_eq!(run.args().id("item"), Ok(MORA));
        assert_eq!(run.args().u32("count"), Ok(10));
    }

    #[test]
    fn an_optional_argument_may_be_left_out() {
        let run = typed(testing::give(), "give @s mora");

        assert_eq!(run.handler(), "give");
        assert_eq!(run.args().u32_or("count", 1), Ok(1));
    }

    #[test]
    fn literals_match_in_any_case_and_by_alias() {
        for line in [
            "quest accept @s 35104",
            "Q ACCEPT @s 35104",
            "/quest Accept @s 35104",
        ] {
            assert_eq!(typed(testing::quest(), line).handler(), "accept", "{line}");
        }
    }

    #[test]
    fn a_leading_slash_on_its_own_is_dropped() {
        assert_eq!(typed(testing::heal(), "/ heal @s").handler(), "heal");
        assert_eq!(typed(testing::heal(), "!h @s").handler(), "heal");
    }

    #[test]
    fn a_lines_command_name_drops_an_unquoted_mark_only() {
        assert_eq!(command_name("/give @s 202").as_deref(), Some("give"));
        assert_eq!(command_name("! give").as_deref(), Some("give"));
        assert_eq!(command_name(r#""/give" @s 202"#).as_deref(), Some("/give"));
        assert_eq!(command_name("  "), None);
        assert_eq!(command_name(r#"give "mora"#), None);
    }

    #[test]
    fn a_matching_literal_wins_over_an_argument() {
        assert_eq!(typed(testing::kill(), "kill @s self").handler(), "self");
        assert_eq!(
            typed(testing::kill(), "kill @s CONFIG 5").handler(),
            "config"
        );
        assert_eq!(typed(testing::kill(), "kill @s 5").handler(), "entity");
    }

    #[test]
    fn alternatives_failing_at_one_word_merge_their_expectations() {
        let run = typed(testing::kill(), "kill @s bogus");

        assert_eq!(
            run.error(),
            "Expected self, config, gadget or <entity>, but got \"bogus\"."
        );
    }

    #[test]
    fn the_error_at_the_furthest_word_wins() {
        let run = typed(testing::give(), "give @s mora ten");
        let error = run.parsed.as_ref().unwrap_err();

        assert_eq!(
            run.error(),
            "Expected a whole number for count, but got \"ten\"."
        );
        assert_eq!(error.span, 13..16);
    }

    #[test]
    fn a_trailing_word_is_unexpected() {
        assert_eq!(
            typed(testing::give(), "give @s mora 10 more").error(),
            "The command ends before \"more\"."
        );
    }

    #[test]
    fn named_parameters_mix_their_three_forms_in_any_order() {
        let lines = [
            "spawn monster @s 21010101 fire lv90 x=5 ahead=3",
            "spawn monster @s 21010101 fire AH3 level=90 X5",
            "spawn monster @s 21010101 fire count=5 ah=3 LV=90",
        ];

        for line in lines {
            let run = typed(testing::spawn(), line);
            assert_eq!(run.args().u32("level"), Ok(90), "{line}");
            assert_eq!(run.args().u32("count"), Ok(5), "{line}");
            assert_eq!(run.args().u32("ahead"), Ok(3), "{line}");
            assert_eq!(run.args().ids("affixes"), Ok(vec![1]), "{line}");
        }
    }

    #[test]
    fn a_named_parameter_ends_a_repeat() {
        let run = typed(testing::spawn(), "spawn monster @s 21010101 x5");

        assert_eq!(run.args().u32("count"), Ok(5));
        assert!(run.args().get("affixes").is_none());
    }

    #[test]
    fn mail_attachments_stop_at_the_limit_parameter() {
        let run = typed(testing::mail(), "mail @s Hi Body 202:10 limit=1");

        assert_eq!(run.args().strs("attachments"), Ok(vec!["202:10"]));
        assert_eq!(run.args().u32("limit_type"), Ok(1));
    }

    #[test]
    fn a_quoted_word_is_never_a_named_parameter() {
        let run = typed(testing::mail(), r#"mail @s Hi Body "limit=1""#);

        assert_eq!(run.args().strs("attachments"), Ok(vec!["limit=1"]));
        assert!(run.args().get("limit_type").is_none());
    }

    #[test]
    fn the_bare_prefix_form_needs_a_digit() {
        let run = typed(testing::spawn(), "spawn monster @s 21010101 lvabc");

        assert_eq!(run.error(), "No monster affix is called \"lvabc\".");
    }

    #[test]
    fn a_later_repeat_element_keeps_its_own_error() {
        let run = typed(testing::spawn(), "spawn monster @s 21010101 fire lvabc");

        assert_eq!(run.error(), "No monster affix is called \"lvabc\".");
    }

    #[test]
    fn a_lookup_this_build_lacks_leaves_a_parameter_shaped_word_to_the_parameter() {
        let unknown = ArgType::Lookup { key: LookupKey::Unknown, checked: true };
        let def = command("cmd", "command.cmd").then(
            arg("a", ArgType::int(0, 9))
                .runs("cmd")
                .optional(arg("b", unknown))
                .named("x", "count", ArgType::int(1, 9)),
        );

        let run = typed(def, "cmd 1 x5");

        assert_eq!(run.args().u32("count"), Ok(5));
        assert!(run.args().get("b").is_none());
    }

    #[test]
    fn a_parameter_value_the_table_writes_with_a_space_is_refused() {
        let def = command("say", "command.say").then(
            arg("w", ArgType::word("<w>"))
                .named("t", "tag", ArgType::lookup(LookupKey::GroupVar))
                .runs("say"),
        );

        assert_eq!(
            typed(def, "say a t=b").error(),
            "The tag cannot be read from a single word."
        );
    }

    #[test]
    fn an_unknown_parameter_lists_those_in_scope() {
        assert_eq!(
            typed(testing::spawn(), "spawn gadget @s 70 hp=5").error(),
            "There is no parameter called \"hp=5\". This command takes x (count)."
        );
    }

    #[test]
    fn a_repeated_parameter_names_both_words() {
        assert_eq!(
            typed(testing::spawn(), "spawn gadget @s 70 x5 count=6").error(),
            "The parameter count is given twice, as \"x5\" and \"count=6\"."
        );
    }

    #[test]
    fn nothing_positional_follows_a_named_parameter() {
        let run = typed(testing::spawn(), "spawn monster @s 21010101 x5 fire");

        assert_eq!(
            run.error(),
            "There is no parameter called \"fire\". This command takes x (count), lv (level) \
             and ah (ahead)."
        );
    }

    #[test]
    fn a_word_shaped_like_a_parameter_is_tried_as_a_one_word_value_first() {
        let run = typed(testing::drop(), "drop @s x5");

        assert_eq!(run.args().id("item"), Ok(X5));
        assert!(run.args().get("count").is_none());
        assert_eq!(
            typed(testing::drop(), "drop @s mora x5")
                .args()
                .u32("count"),
            Ok(5)
        );
    }

    #[test]
    fn a_word_shaped_like_a_parameter_that_fails_its_slot_says_to_quote_it() {
        assert_eq!(
            typed(testing::drop(), "drop @s x6").error(),
            "\"x6\" reads as a named parameter. To use it as <item>, quote it."
        );
        assert_eq!(
            typed(testing::mail(), "mail @s Hi limit=1").error(),
            "\"limit=1\" reads as a named parameter. To use it as <body>, quote it."
        );
    }

    #[test]
    fn a_greedy_argument_takes_the_rest_of_the_line() {
        let run = typed(
            testing::announce(),
            r#"announce 60 Server  restarts "very soon""#,
        );

        assert_eq!(run.args().str("text"), Ok("Server restarts very soon"));

        let long = format!("announce 60 {}", "a".repeat(501));
        assert_eq!(
            typed(testing::announce(), &long).error(),
            "The text is 501 characters long, over the limit of 500."
        );
    }

    #[test]
    fn with_no_target_remembered_the_slot_is_required() {
        assert_eq!(
            typed(testing::heal(), "heal").error(),
            "This command needs a target. Type @s, a uid or a nickname, or remember one with \
             target."
        );
        assert_eq!(
            typed(testing::give(), "give mora 10").error(),
            "No online player is called \"mora\"."
        );
    }

    #[test]
    fn a_remembered_target_fills_a_left_out_slot() {
        let run = remembered(testing::give(), "give mora 10");

        assert_eq!(run.target(), Some(PlayerSpec::Uid(LUMINE)));
        assert_eq!(run.args().id("item"), Ok(MORA));
        assert_eq!(
            remembered(testing::heal(), "heal").target(),
            Some(PlayerSpec::Uid(LUMINE))
        );
    }

    #[test]
    fn only_a_line_that_leaves_its_target_out_says_so() {
        let left_out = remembered(testing::give(), "give mora 10");
        let typed = remembered(testing::give(), "give @s mora 10");

        assert!(left_out.parsed.unwrap().target_left_out());
        assert!(!typed.parsed.unwrap().target_left_out());
    }

    #[test]
    fn a_typed_target_still_wins_when_only_it_parses() {
        assert_eq!(
            remembered(testing::give(), "give @s mora").target(),
            Some(PlayerSpec::Caller)
        );
        assert_eq!(
            remembered(testing::kill(), "kill 100000001 5").target(),
            Some(PlayerSpec::Uid(ME))
        );
    }

    #[test]
    fn with_a_remembered_target_a_word_meant_as_a_player_keeps_its_own_error() {
        assert_eq!(
            remembered(testing::give(), "give paimon mora").error(),
            "\"paimon\" names 2 online players: 7 and 8. Type the uid instead."
        );
        assert_eq!(
            remembered(testing::give(), "give mroa").error(),
            "No item is called \"mroa\". Did you mean Mora (202)?"
        );
    }

    #[test]
    fn a_line_that_reads_both_ways_is_refused() {
        let run = remembered(testing::mail(), "mail lumine Hi Body");

        assert_eq!(
            run.error(),
            "\"lumine\" reads both as the target and as <title> for the remembered target. Write \
             the target as @<uid> or @s."
        );
        assert_eq!(
            remembered(testing::mail(), "mail @100000002 Hi Body").target(),
            Some(PlayerSpec::Uid(LUMINE))
        );
    }

    #[test]
    fn a_known_bare_uid_that_reads_both_ways_is_refused_until_written_as_a_target() {
        let mail = remembered(testing::mail(), "mail 100000002 Hello Body");
        let tp = remembered(testing::tp(), "tp 100000002 1 2 3");

        assert_eq!(
            mail.error(),
            "\"100000002\" reads both as the target and as <title> for the remembered target. \
             Write the target as @<uid> or @s."
        );
        assert_eq!(
            tp.error(),
            "\"100000002\" reads both as the target and as <location> for the remembered target. \
             Write the target as @<uid> or @s."
        );
        assert_eq!(
            remembered(testing::tp(), "tp @100000002 1 2 3").target(),
            Some(PlayerSpec::Uid(LUMINE))
        );
        assert_eq!(
            remembered(testing::tp(), "tp @s 1 2 3").target(),
            Some(PlayerSpec::Caller)
        );
    }

    #[test]
    fn a_supplied_target_is_never_typed() {
        let supplied = TargetSource::Supplied(PlayerSpec::Uid(LUMINE));
        let run = parse_as(testing::mail(), "mail lumine Hi Body", supplied);

        assert_eq!(run.target(), Some(PlayerSpec::Uid(LUMINE)));
        assert_eq!(run.args().str("title"), Ok("lumine"));
        assert_eq!(run.args().strs("attachments"), Ok(vec!["Body"]));
    }

    #[test]
    fn at_s_from_an_operator_is_refused() {
        let tree = testing::heal().compile().unwrap();
        let held = PermissionSet::all();
        let cx = Context {
            caller: Caller::Operator,
            permissions: &held,
            target: TargetSource::None,
            lookup: &Pack,
            players: &Online,
            help: HelpLayout::Unpaged,
        };

        let error = tree.parse("heal @s", &cx).unwrap_err();

        assert_eq!(error.kind, ErrorKind::SelfNeedsPlayer);
        assert_eq!(
            tree.parse("heal @7", &cx).unwrap().target,
            Some(PlayerSpec::Uid(Uid(7)))
        );
    }

    #[test]
    fn a_dependent_lookup_sees_the_target_and_the_earlier_arguments() {
        assert_eq!(
            typed(testing::point(), "point @s 3 7").args().id("talk"),
            Ok(307)
        );
        assert_eq!(
            remembered(testing::point(), "point 3 7").args().id("talk"),
            Ok(307)
        );
    }

    #[test]
    fn an_unclosed_quote_spans_to_the_end_of_the_line() {
        let run = typed(testing::give(), r#"give @s "mystic ore"#);
        let error = run.parsed.as_ref().unwrap_err();

        assert_eq!(error.kind, ErrorKind::UnclosedQuote);
        assert_eq!(error.span, 8..19);
    }

    #[test]
    fn literal_values_and_named_parameters_read_into_args() {
        let run = typed(testing::quest_report(), "quest-report LIVE JSON m35104");

        assert_eq!(run.handler(), "live");
        assert!(run.args().has("json"));
        assert_eq!(run.args().id("main"), Ok(35104));
        assert_eq!(run.target(), None);
    }

    #[test]
    fn the_canonical_line_parses_back_to_the_same_args() {
        type Case = (fn() -> CommandDef<Handler>, &'static str);
        let cases: [Case; 9] = [
            (testing::give, "g @s mora 10"),
            (testing::quest, "q ACCEPT @s 35104 Force"),
            (
                testing::spawn,
                "spawn Monster @s 21010101 fire fire lv90 x5",
            ),
            (
                testing::mail,
                r#"mail @s "Hello there" Body 202:10 limit=1"#,
            ),
            (testing::announce, r#"announce 60 Say "hi" now"#),
            (testing::quest_report, "questreport live json main=35104"),
            (testing::prop, "prop @s exp -12"),
            (testing::tp, "tp @s -1.5 2e3 0 3"),
            (testing::drop, "drop @s x5 x2"),
        ];

        for (def, line) in cases {
            let first = typed(def(), line);
            let parsed = first.parsed.as_ref().unwrap();
            let canonical = parsed.canonical_line(&first.tree);
            let target = parsed.target.unwrap_or(PlayerSpec::Caller);

            let again = parse_as(def(), &canonical, TargetSource::Supplied(target));

            assert_eq!(
                again.parsed.as_ref().unwrap().args,
                parsed.args,
                "{canonical}"
            );
            assert_eq!(again.handler(), first.handler(), "{canonical}");
        }
    }

    #[test]
    fn the_raw_words_are_the_line_as_typed_without_its_typed_target() {
        let typed_target = typed(testing::spawn(), "/spawn MONSTER @s 21010101 FIRE lv90");
        let left_out = remembered(testing::give(), r#"give mora "10""#);

        let raw = typed_target.parsed.as_ref().unwrap().raw_words();
        assert_eq!(raw, ["MONSTER", "21010101", "FIRE", "lv90"]);
        let raw = left_out.parsed.as_ref().unwrap().raw_words();
        assert_eq!(raw, ["mora", r#""10""#]);
    }

    #[test]
    fn the_raw_words_parse_again_to_the_same_args_with_the_target_supplied() {
        let lines = [
            (testing::mail(), r#"mail "x=5" body"#),
            (testing::mail(), r#"mail "rain" a"b""#),
            (testing::mail(), r#"mail d\"e body limit=2"#),
            (testing::announce(), r#"announce 60 say "x=5""#),
        ];

        for (def, line) in lines {
            let first = remembered(def.clone(), line);
            let parsed = first.parsed.as_ref().unwrap();
            let words =
                std::iter::once(first.tree.name().to_owned()).chain(parsed.raw_words().to_vec());

            let line_again = words.collect::<Vec<_>>().join(" ");
            let again = parse_as(
                def,
                &line_again,
                TargetSource::Supplied(PlayerSpec::Uid(LUMINE)),
            );

            assert_eq!(again.args(), first.args(), "{line}");
        }
    }

    #[test]
    fn the_canonical_line_writes_ids_lowercase_literals_and_full_names() {
        let run = typed(testing::spawn(), "spawn MONSTER @s 21010101 FIRE LV90 x=5");
        let parsed = run.parsed.as_ref().unwrap();

        assert_eq!(
            parsed.canonical_args(),
            "monster 21010101 1 level=90 count=5"
        );
        assert_eq!(
            parsed.canonical_line(&run.tree),
            "spawn monster 21010101 1 level=90 count=5"
        );
    }

    #[test]
    fn the_audit_line_writes_the_target_into_its_slot() {
        let typed_in = typed(testing::spawn(), "spawn monster lumine 21010101");
        let left_out = remembered(testing::kill(), "kill self");
        let untargeted = typed(testing::announce(), "announce 5 Hi");

        let audit = |run: &Run| {
            run.parsed
                .as_ref()
                .unwrap()
                .canonical_line_with_target(&run.tree)
        };

        assert_eq!(audit(&typed_in), "spawn monster @100000002 21010101");
        assert_eq!(audit(&left_out), "kill @100000002 self");
        assert_eq!(audit(&untargeted), "announce 5 \"Hi\"");
    }

    #[test]
    fn a_line_passes_unchecked_from_an_argument_of_unknown_type() {
        let later = || {
            command("later", "command.later").then(
                arg("when", ArgType::Unknown).then(arg("count", ArgType::int(1, 9)).runs("later")),
            )
        };

        let run = typed(later(), "later \"next week\" count=x 99");
        assert_eq!(run.handler(), "later");
        assert_eq!(
            run.parsed.as_ref().unwrap().canonical_args(),
            "\"next week\" count=x 99"
        );
        assert_eq!(typed(later(), "later").handler(), "later");
        assert!(typed(testing::give(), "give @s mora 10 x").parsed.is_err());
    }

    /// `later <when> <target> <count>`, its target slot hidden past an unknown argument.
    fn slot_past_unknown() -> CommandDef<Handler> {
        let count = arg("count", ArgType::int(1, 9)).runs("later");
        command("later", "command.later")
            .target(TargetRule::Online)
            .then(arg("when", ArgType::Unknown).then(player().then(count)))
    }

    #[test]
    fn a_target_slot_past_an_unknown_argument_takes_the_remembered_target_or_is_refused() {
        let supplied = TargetSource::Supplied(PlayerSpec::Uid(LUMINE));

        let left_out = remembered(slot_past_unknown(), "later \"next week\" 5");
        let parsed = left_out.parsed.as_ref().unwrap();
        assert_eq!(left_out.target(), Some(PlayerSpec::Uid(LUMINE)));
        assert!(parsed.target_left_out());
        assert_eq!(parsed.canonical_args(), "\"next week\" 5");
        assert_eq!(
            parse_as(slot_past_unknown(), "later soon 5", supplied).target(),
            Some(PlayerSpec::Uid(LUMINE))
        );
        assert_eq!(
            typed(slot_past_unknown(), "later soon 5").error(),
            "This server cannot read <when>, so it cannot find the target in this line. \
             Name the target with target, or the request's target, and leave it out of the line."
        );
    }

    #[test]
    fn a_typed_target_past_an_unknown_argument_is_refused_even_with_one_remembered() {
        let run = remembered(slot_past_unknown(), "later soon @s 5");
        assert_eq!(
            run.error(),
            "\"@s\" comes after <when>, which this server cannot read, so it cannot be the \
             target. Quote it if it is not a player, or leave it out and name the target with \
             target or the request's target."
        );
        assert_eq!(run.parsed.unwrap_err().span, 11..13);
        assert_eq!(
            remembered(slot_past_unknown(), "later soon \"@s\" 5").target(),
            Some(PlayerSpec::Uid(LUMINE))
        );
    }

    #[test]
    fn a_bare_uid_or_nickname_past_an_unknown_argument_is_refused_unless_quoted() {
        let refused = |line| match remembered(slot_past_unknown(), line).parsed {
            Err(ParseError {
                kind: ErrorKind::PlayerPastUnknown { word, .. }, ..
            }) => word,
            other => panic!("{line}: {other:?}"),
        };

        assert_eq!(&*refused("later soon 100000001 5"), "100000001");
        assert_eq!(&*refused("later soon Lumine Hello"), "Lumine");
        assert_eq!(&*refused("later soon paimon 5"), "paimon");
        assert!(
            typed(slot_past_unknown(), "later soon lumine 5")
                .parsed
                .is_err()
        );

        let quoted = remembered(slot_past_unknown(), "later soon \"Lumine\" 5");
        assert_eq!(quoted.parsed.unwrap().canonical_args(), "soon \"Lumine\" 5");
        let unknown = remembered(slot_past_unknown(), "later soon 100000009 Hello");
        assert_eq!(unknown.target(), Some(PlayerSpec::Uid(LUMINE)));
    }

    #[test]
    fn a_target_game_reads_names_past_an_unknown_argument_as_words() {
        let supplied = TargetSource::Supplied(PlayerSpec::Uid(ME));
        let run = parse_as(slot_past_unknown(), "later soon Lumine 5", supplied);

        assert_eq!(run.target(), Some(PlayerSpec::Uid(ME)));
    }

    #[test]
    fn a_refused_target_past_an_unknown_argument_keeps_the_closest_literal_hint() {
        let cmd = || {
            let set =
                literal("set").then(player().then(arg("count", ArgType::int(1, 9)).runs("set")));
            let count = arg("count", ArgType::int(1, 9)).runs("later");
            command("cmd", "command.cmd")
                .target(TargetRule::Online)
                .then(set)
                .then(arg("when", ArgType::Unknown).then(player().then(count)))
        };

        assert!(matches!(
            remembered(cmd(), "cmd sett @s 5").parsed.unwrap_err().kind,
            ErrorKind::Expected { closest, .. } if closest == [Box::from("set")]
        ));
        assert_eq!(remembered(cmd(), "cmd set @s 5").handler(), "set");
    }

    #[test]
    fn the_audit_line_puts_a_target_past_an_unknown_argument_at_the_end() {
        let audit = |target, line| {
            let run = parse_as(slot_past_unknown(), line, TargetSource::Remembered(target));
            run.parsed.unwrap().canonical_line_with_target(&run.tree)
        };

        assert_eq!(
            audit(PlayerSpec::Uid(LUMINE), "later soon 5"),
            "later soon 5 @100000002"
        );
        assert_eq!(
            audit(PlayerSpec::All, "later \"next week\" 5"),
            "later \"next week\" 5 @a"
        );
        assert_eq!(audit(PlayerSpec::World, "later"), "later @w");
        let fan_out = parse_as(
            slot_past_unknown(),
            "later soon 5",
            TargetSource::Remembered(PlayerSpec::All),
        );
        assert_eq!(fan_out.target(), Some(PlayerSpec::All));
    }

    #[test]
    fn an_unknown_argument_ending_the_line_keeps_the_target_typed_before_it() {
        let later = || {
            let when = arg("when", ArgType::Unknown).runs("later");
            command("later", "command.later")
                .target(TargetRule::Online)
                .then(player().then(when))
        };
        let audit = |run: Run| run.parsed.unwrap().canonical_line_with_target(&run.tree);

        let typed_in = typed(later(), "later @s next @a week");
        assert_eq!(typed_in.target(), Some(PlayerSpec::Caller));
        assert_eq!(audit(typed_in), "later @s next @a week");
        assert_eq!(
            audit(remembered(later(), "later next week")),
            "later @100000002 next week"
        );
    }

    #[test]
    fn the_canonical_line_writes_a_duration_as_seconds() {
        let run = typed(testing::announce(), "announce 1m30s Hi");

        let canonical = run.parsed.as_ref().unwrap().canonical_line(&run.tree);

        assert_eq!(canonical, "announce 90 \"Hi\"");
    }

    fn located(axes: [Axis; 3], scene: Option<u32>) -> Position {
        Position::Axes { axes, scene }
    }

    fn position(run: &Run, name: &str) -> Position {
        run.args().position(name).unwrap().clone()
    }

    #[test]
    fn a_position_reads_one_player_or_three_coordinates() {
        let player = typed(testing::look(), "look @s lumine");
        let axes = typed(testing::look(), "look @s 1 2.5 -3");

        assert_eq!(position(&player, "at"), Position::Player(LUMINE));
        assert_eq!(
            position(&axes, "at"),
            located([1.0, 2.5, -3.0].map(Axis::Absolute), None)
        );
    }

    #[test]
    fn each_axis_is_absolute_or_relative_on_its_own() {
        let run = typed(testing::look(), "look @s ~ 200 ~-5");

        let axes = [
            Axis::Relative(0.0),
            Axis::Absolute(200.0),
            Axis::Relative(-5.0),
        ];
        assert_eq!(position(&run, "at"), located(axes, None));
    }

    #[test]
    fn three_coordinates_win_over_a_known_uid_and_one_word_is_a_player() {
        let coordinates = typed(testing::look(), "look @s 100000002 1 2");
        let player = typed(testing::look(), "look @s 100000002");

        let axes = [100_000_002.0, 1.0, 2.0].map(Axis::Absolute);
        assert_eq!(position(&coordinates, "at"), located(axes, None));
        assert_eq!(position(&player, "at"), Position::Player(LUMINE));
    }

    #[test]
    fn at_s_is_the_callers_uid_and_many_players_are_refused() {
        let me = typed(testing::look(), "look @s @s");
        let many = typed(testing::look(), "look @s @a");

        assert_eq!(position(&me, "at"), Position::Player(ME));
        assert_eq!(
            many.error(),
            "\"@a\" names more than one player, and a position names one. Type @<uid> or a \
             nickname."
        );
    }

    #[test]
    fn two_coordinates_are_refused_as_neither_form() {
        let run = typed(testing::look(), "look @s 1 2");
        let error = run.parsed.as_ref().unwrap_err();

        assert_eq!(
            run.error(),
            "A position is one player or three coordinates, x y z, but got 2 coordinates."
        );
        assert_eq!(error.span, 11..11);
    }

    #[test]
    fn a_word_that_is_no_coordinate_is_named_with_its_axis() {
        let cases = [
            ("look @s ~abc 2 3", "x", "~abc"),
            ("look @s 1 inf 3", "y", "inf"),
            ("look @s 1 2 NaN", "z", "NaN"),
        ];

        for (line, axis, got) in cases {
            let run = typed(testing::look(), line);

            assert_eq!(
                run.parsed.as_ref().unwrap_err().kind,
                ErrorKind::NotACoordinate { axis, got: got.into() },
                "{line}"
            );
        }
    }

    #[test]
    fn a_word_neither_player_nor_coordinate_answers_as_a_player() {
        let run = typed(testing::look(), "look @s Lumi");

        assert_eq!(run.error(), "No online player is called \"Lumi\".");
    }

    #[test]
    fn a_position_takes_no_scene() {
        let run = typed(testing::look(), "look @s 1 2 3 3");

        assert_eq!(run.error(), "The command ends before \"3\".");
    }

    #[test]
    fn a_location_takes_a_scene_after_three_coordinates() {
        let run = typed(testing::tp(), "tp @s 1 ~ 3 teyvat");

        let axes = [
            Axis::Absolute(1.0),
            Axis::Relative(0.0),
            Axis::Absolute(3.0),
        ];
        assert_eq!(position(&run, "location"), located(axes, Some(3)));
        assert_eq!(
            typed(testing::tp(), "tp @s 1 2 3 99").error(),
            "No scene has the id 99."
        );
    }

    #[test]
    fn a_location_refuses_a_scene_after_a_player() {
        let run = typed(testing::tp(), "tp @s lumine 3");

        assert_eq!(
            run.error(),
            "A scene may only follow three coordinates, x y z, so \"3\" cannot follow a player."
        );
    }

    #[test]
    fn a_relative_axis_stays_relative_in_the_canonical_line() {
        let run = typed(testing::tp(), "tp @s ~ ~10 ~-2.5 3");

        let canonical = run.parsed.as_ref().unwrap().canonical_line(&run.tree);

        assert_eq!(canonical, "tp ~ ~10 ~-2.5 3");
    }

    #[test]
    fn positions_parse_back_from_their_canonical_line() {
        type Case = (fn() -> CommandDef<Handler>, &'static str);
        let cases: [Case; 5] = [
            (testing::tp, "tp @s ~ ~10 ~-2.5"),
            (testing::tp, "tp @s lumine"),
            (testing::tp, "tp @s @s"),
            (testing::tp, "tp @s 1 ~ 3 teyvat"),
            (testing::look, "look @s -1 2e3 ~0"),
        ];

        for (def, line) in cases {
            let first = typed(def(), line);
            let parsed = first.parsed.as_ref().unwrap();
            let canonical = parsed.canonical_line(&first.tree);

            let again = parse_as(
                def(),
                &canonical,
                TargetSource::Supplied(PlayerSpec::Caller),
            );

            assert_eq!(again.parsed.unwrap().args, parsed.args, "{canonical}");
        }
    }
}
