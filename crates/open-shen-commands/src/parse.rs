//! The walk: a line through one command's tree to a handler and its `Args`.

use open_shen_types::PermissionSet;

use crate::arg::{ArgType, ArgValue, parse_word};
use crate::args::Args;
use crate::error::{ErrorKind, Expectation, ParseError, closest};
use crate::lookup::{Lookup, LookupCx};
use crate::named;
use crate::player::{self, Caller, PlayerSpec, Players};
use crate::reader::{self, Word};
use crate::tree::{CommandTree, NamedParam, NodeId, NodeKind, RunId, TargetRule};

/// Who is asking and what the frontend can resolve for them.
pub struct Context<'a> {
    pub caller: Caller,
    /// The console operator passes `PermissionSet::all()`.
    pub permissions: &'a PermissionSet,
    pub target: TargetSource,
    pub lookup: &'a dyn Lookup,
    pub players: &'a dyn Players,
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
}

impl Parsed {
    /// Ids, lowercase literals and `name=value`, target left out: it travels as the uid.
    pub fn canonical_args(&self) -> String {
        self.canonical.join(" ")
    }
}

/// Parses `line`, whose first word names `tree`'s command, in any case or by alias.
pub fn parse<H>(tree: &CommandTree<H>, line: &str, cx: &Context<'_>) -> Result<Parsed, ParseError> {
    let words = command_words(line)?;
    parse_words(tree, &words, line.len(), cx)
}

/// The line's words with a leading `/` or `!` dropped, as chat users type them.
pub(crate) fn command_words(line: &str) -> Result<Vec<Word>, ParseError> {
    let mut words = reader::read(line).map_err(|unclosed| ParseError {
        kind: ErrorKind::UnclosedQuote,
        span: unclosed.at..line.len(),
        node: None,
    })?;

    let Some(first) = words.first_mut() else {
        return Ok(words);
    };

    if !first.quoted && first.text.starts_with(['/', '!']) {
        first.text.remove(0);
        first.span.start += 1;
        if first.text.is_empty() {
            words.remove(0);
        }
    }

    Ok(words)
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

    Ok(Parsed {
        run,
        args: done.args,
        target: done.target,
        path: done.path,
        canonical: done.canonical,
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
        }
    }

    fn enter(&self, node: NodeId, pos: usize) -> Self {
        let mut next = self.clone();
        next.node = node;
        next.pos = pos;
        next.path.push(node);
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
    /// Never merged: two readings both parse.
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
    tree: &'a CommandTree<H>,
    words: &'a [Word],
    line_end: usize,
    cx: &'a Context<'a>,
    every_param: Vec<&'a NamedParam>,
}

impl<'a, H> Walk<'a, H> {
    pub(crate) fn new(
        tree: &'a CommandTree<H>,
        words: &'a [Word],
        line_end: usize,
        cx: &'a Context<'a>,
    ) -> Self {
        let every_param = tree.nodes().iter().flat_map(|node| &node.named).collect();
        Self { tree, words, line_end, cx, every_param }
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
        !word.quoted && named::split(&word.text, &self.every_param).is_some()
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
            if named {
                match self
                    .skip_target(&state, id)
                    .filter(|_| *ty == ArgType::Player)
                {
                    Some(Ok(done)) => return Ok(done),
                    Some(Err(fail)) => fails.push(fail),
                    None => {}
                }
                fails.push(Fail::expected(
                    state.pos,
                    state.node,
                    vec![expectation(name, ty)],
                ));
                continue;
            }

            match self.argument(&state, id, name, ty) {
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
            .filter(|(_, child)| matches!(child.kind, NodeKind::Literal { .. }))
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

    fn argument(&self, state: &State, id: NodeId, name: &str, ty: &ArgType) -> Result<State, Fail> {
        match ty {
            ArgType::Player => self.player(state, id),
            ArgType::Greedy { max_chars } => self.greedy(state, id, name, *max_chars),
            ArgType::Repeat { min, .. } => self.repeat(state, id, name, ty, *min),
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

    fn parse_value(
        &self,
        ty: &ArgType,
        name: &str,
        word: &Word,
        state: &State,
    ) -> Result<ArgValue, ErrorKind> {
        let cx = LookupCx { target: state.target.as_ref(), parsed: &state.args };
        parse_word(ty, name, word, self.cx.lookup, &cx)
    }

    /// Both readings of a target slot: typed, and left out for the remembered target.
    fn player(&self, state: &State, id: NodeId) -> Result<State, Fail> {
        if let TargetSource::Supplied(_) = self.cx.target
            && let Some(supplied) = self.skip_target(state, id)
        {
            return supplied;
        }

        let word = &self.words[state.pos];
        let typed = match player::parse(word, self.cx.caller, self.cx.players) {
            Ok(spec) => {
                let mut next = state.enter(id, state.pos + 1);
                next.target = Some(spec);
                self.walk(next)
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
            (Some(Err(left_out)), Err(typed)) => Err(Fail::furthest(vec![left_out, typed])),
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

        self.walk(next).map_err(|fail| match stopped {
            Some(stopped) => Fail::furthest(vec![fail, stopped]),
            None => fail,
        })
    }

    /// Every word from here on must be a named parameter in scope, each at most once.
    fn named(&self, mut state: State) -> Result<State, Fail> {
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
            } else if !named {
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
        let explicit = !word.quoted && word.text.starts_with('@');
        if let Some(skipped) = self.skip_state(state, id).filter(|_| !explicit) {
            self.frontier(skipped, out);
        }

        if named || matches!(self.cx.target, TargetSource::Supplied(_)) {
            return;
        }

        if let Ok(spec) = player::parse(word, self.cx.caller, self.cx.players) {
            let mut next = state.enter(id, state.pos + 1);
            next.target = Some(spec);
            self.frontier(next, out);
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

    /// Standing on the target slot with the remembered target, no word taken.
    pub(crate) fn skip_state(&self, state: &State, id: NodeId) -> Option<State> {
        let target = match self.cx.target {
            TargetSource::None => return None,
            TargetSource::Remembered(target) | TargetSource::Supplied(target) => target,
        };

        if self.tree.target() == TargetRule::None {
            return None;
        }

        let mut next = state.enter(id, state.pos);
        next.target = Some(target);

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
    use crate::testing::{self, Handler, LUMINE, ME, MORA, Online, Pack};
    use crate::tree::CommandDef;

    struct Run {
        tree: CommandTree<Handler>,
        parsed: Result<Parsed, ParseError>,
    }

    impl Run {
        fn handler(&self) -> Handler {
            *self.tree.run(self.parsed.as_ref().unwrap().run)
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
        let parsed = parse(&tree, line, &testing::context(&held, target));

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
    fn a_typed_target_still_wins_when_only_it_parses() {
        let run = remembered(testing::give(), "give paimon mora");

        assert!(run.parsed.is_err(), "Paimon is two players");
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
        };

        let error = parse(&tree, "heal @s", &cx).unwrap_err();

        assert_eq!(error.kind, ErrorKind::SelfNeedsPlayer);
        assert_eq!(
            parse(&tree, "heal @7", &cx).unwrap().target,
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
        let cases: [(fn() -> CommandDef<Handler>, &str); 6] = [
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
        ];

        for (def, line) in cases {
            let first = typed(def(), line);
            let parsed = first.parsed.as_ref().unwrap();
            let name = first.tree.name();
            let canonical = format!("{name} {}", parsed.canonical_args());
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
    fn the_canonical_line_writes_ids_lowercase_literals_and_full_names() {
        let run = typed(testing::spawn(), "spawn MONSTER @s 21010101 FIRE LV90 x=5");

        assert_eq!(
            run.parsed.unwrap().canonical_args(),
            "monster 21010101 1 level=90 count=5"
        );
    }
}
