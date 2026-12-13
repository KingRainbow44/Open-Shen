//! The command tree, and the builder command files write it with.

pub mod grant;
mod usage;
pub(crate) mod wire;

use std::borrow::Cow;

use open_shen_i18n::Locale;
use open_shen_types::PermissionNode;
use serde::{Deserialize, Serialize};

use crate::arg::ArgType;
use crate::registry::RegistryError;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub u32);

/// Indexes a tree's handlers; in a tree from the wire it only means "route it".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RunId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetRule {
    /// Server-wide: list, announce.
    None,
    /// Any existing player, with offline targets going through the offline queue.
    Player,
    /// The target must be online somewhere in the region.
    Online,
}

impl TargetRule {
    pub const ALL: [Self; 3] = [Self::None, Self::Player, Self::Online];

    /// The serde name, which the tree hash reads too.
    pub const fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Player => "player",
            Self::Online => "online",
        }
    }
}

/// One command: node 0 is its literal, and every child sits after its parent.
#[derive(Clone, Debug, PartialEq)]
pub struct CommandTree<H> {
    nodes: Vec<Node>,
    runs: Vec<H>,
    target: TargetRule,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub kind: NodeKind,
    pub children: Vec<NodeId>,
    /// Set when a line may end here.
    pub run: Option<RunId>,
    /// The grant a line through here needs; the deepest one on the path replaces the others.
    pub permission: Option<PermissionNode>,
    /// A grant needed on top of the path's own, such as `command.quest.force`.
    pub requires: Option<PermissionNode>,
    /// In scope here and in every descendant, after the positional words.
    pub named: Vec<NamedParam>,
    pub summary: Box<str>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NodeKind {
    Literal {
        name: Box<str>,
        aliases: Vec<Box<str>>,
    },
    Argument {
        name: Box<str>,
        #[serde(rename = "type")]
        ty: ArgType,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NamedParam {
    /// `lv` in `lv90`.
    pub prefix: Box<str>,
    /// `level` in `level=90`, and the name `Args` reads it by.
    pub name: Box<str>,
    #[serde(rename = "type")]
    pub ty: ArgType,
    /// A grant needed on top of the path's own when the line gives this parameter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires: Option<PermissionNode>,
    #[serde(default, skip_serializing_if = "str::is_empty")]
    pub summary: Box<str>,
}

/// A summary that is a message id, read in `locale`.
///
/// English text not yet moved to a `.ftl` file stays as is.
pub fn localized(summary: &str, locale: Locale) -> Cow<'_, str> {
    let id = !summary.is_empty() && !summary.contains(' ');
    match id.then(|| locale.lookup(summary, &[])).flatten() {
        Some(text) => Cow::Owned(text),
        None => Cow::Borrowed(summary),
    }
}

impl NamedParam {
    pub fn summary_in(&self, locale: Locale) -> Cow<'_, str> {
        localized(&self.summary, locale)
    }
}

impl NodeKind {
    pub fn name(&self) -> &str {
        match self {
            Self::Literal { name, .. } | Self::Argument { name, .. } => name,
        }
    }

    /// Whether `word` names this literal or one of its aliases, in any case.
    pub fn matches_literal(&self, word: &str) -> bool {
        match self {
            Self::Literal { name, aliases } => std::iter::once(name)
                .chain(aliases)
                .any(|name| name.eq_ignore_ascii_case(word)),
            Self::Argument { .. } => false,
        }
    }
}

impl<H> CommandTree<H> {
    pub(crate) fn from_parts(nodes: Vec<Node>, runs: Vec<H>, target: TargetRule) -> Self {
        Self { nodes, runs, target }
    }

    pub const ROOT: NodeId = NodeId(0);

    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id.0 as usize]
    }

    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    pub fn run(&self, id: RunId) -> &H {
        &self.runs[id.0 as usize]
    }

    pub fn target(&self) -> TargetRule {
        self.target
    }

    pub fn name(&self) -> &str {
        self.node(Self::ROOT).kind.name()
    }

    pub fn aliases(&self) -> &[Box<str>] {
        match &self.node(Self::ROOT).kind {
            NodeKind::Literal { aliases, .. } => aliases,
            NodeKind::Argument { .. } => &[],
        }
    }

    pub(crate) fn retain_aliases(&mut self, keep: impl FnMut(&Box<str>) -> bool) {
        if let NodeKind::Literal { aliases, .. } = &mut self.nodes[Self::ROOT.0 as usize].kind {
            aliases.retain(keep);
        }
    }

    pub fn summary(&self) -> &str {
        &self.node(Self::ROOT).summary
    }

    pub fn summary_in(&self, locale: Locale) -> Cow<'_, str> {
        localized(self.summary(), locale)
    }

    /// The command's own grant, which `.others` hangs off; `None` only for a builtin.
    pub fn permission(&self) -> Option<&PermissionNode> {
        self.node(Self::ROOT).permission.as_ref()
    }

    pub fn children(&self, id: NodeId) -> impl Iterator<Item = (NodeId, &Node)> {
        self.node(id)
            .children
            .iter()
            .map(|child| (*child, self.node(*child)))
    }

    /// The same tree with each handler mapped, as a remote tree gets its routing handler.
    pub fn map_runs<G>(self, f: impl FnMut(H) -> G) -> CommandTree<G> {
        CommandTree {
            nodes: self.nodes,
            runs: self.runs.into_iter().map(f).collect(),
            target: self.target,
        }
    }

    /// `legacy`'s shape: the literal runs, and its one child takes the raw words.
    pub(crate) fn is_legacy(&self) -> bool {
        let root = self.node(Self::ROOT);
        let [child] = root.children.as_slice() else {
            return false;
        };

        root.run.is_some()
            && matches!(&self.node(*child).kind, NodeKind::Argument { name, .. } if name.as_ref() == RAW_WORDS)
    }
}

/// A command as its file declares it; the registry checks and compiles it.
#[derive(Clone)]
pub struct CommandDef<H> {
    root: NodeDef<H>,
    permission: Option<Box<str>>,
    target: TargetRule,
}

#[derive(Clone)]
pub struct NodeDef<H> {
    kind: NodeKind,
    children: Vec<NodeDef<H>>,
    optional: Option<Box<NodeDef<H>>>,
    run: Option<H>,
    value: bool,
    /// The path's node from here: a `grant` at any depth, or what `compile` implies.
    sub: Option<Box<str>>,
    requires: Option<Box<str>>,
    named: Vec<ParamDef>,
    summary: Box<str>,
}

/// A named parameter as a command file declares it.
#[derive(Clone)]
pub struct ParamDef {
    prefix: Box<str>,
    name: Box<str>,
    ty: ArgType,
    requires: Option<Box<str>>,
    summary: Box<str>,
}

/// A command guarded by `permission`, such as `command("give", "command.give")`.
pub fn command<H>(name: &str, permission: &str) -> CommandDef<H> {
    CommandDef {
        root: literal(name),
        permission: Some(permission.into()),
        target: TargetRule::None,
    }
}

pub(crate) fn builtin<H>(name: &str) -> CommandDef<H> {
    CommandDef {
        root: literal(name),
        permission: None,
        target: TargetRule::None,
    }
}

pub fn literal<H>(name: &str) -> NodeDef<H> {
    NodeDef::new(NodeKind::Literal { name: name.into(), aliases: Vec::new() })
}

pub fn arg<H>(name: &str, ty: ArgType) -> NodeDef<H> {
    NodeDef::new(NodeKind::Argument { name: name.into(), ty })
}

/// The name a `legacy` command's words are read by: `args.strs(RAW_WORDS)`.
pub const RAW_WORDS: &str = "words";

/// Builds a tree-less peer's command row, kept for one release; its words arrive as typed.
pub fn legacy<H: Clone>(
    name: &str,
    permission: &str,
    target: TargetRule,
    handler: H,
) -> CommandDef<H> {
    let words = arg(RAW_WORDS, ArgType::repeat(ArgType::word("<words>"), 1));

    command(name, permission)
        .target(target)
        .runs(handler)
        .optional(words)
}

/// `lv90`, `lv=90` and `level=90` for `param("lv", "level", ArgType::int(1, 200))`.
pub fn param(prefix: &str, name: &str, ty: ArgType) -> ParamDef {
    ParamDef {
        prefix: prefix.into(),
        name: name.into(),
        ty,
        requires: None,
        summary: "".into(),
    }
}

/// The target slot; its command's grammar places it.
pub fn player<H>() -> NodeDef<H> {
    arg("player", ArgType::Player)
}

impl<H> CommandDef<H> {
    pub fn alias(mut self, alias: &str) -> Self {
        self.root = self.root.alias(alias);
        self
    }

    pub fn summary(mut self, summary: &str) -> Self {
        self.root = self.root.summary(summary);
        self
    }

    pub fn target(mut self, target: TargetRule) -> Self {
        self.target = target;
        self
    }

    pub fn then(mut self, child: NodeDef<H>) -> Self {
        self.root = self.root.then(child);
        self
    }

    pub fn runs(mut self, handler: H) -> Self {
        self.root = self.root.runs(handler);
        self
    }

    pub fn named(mut self, prefix: &str, name: &str, ty: ArgType) -> Self {
        self.root = self.root.named(prefix, name, ty);
        self
    }

    pub fn param(mut self, param: ParamDef) -> Self {
        self.root = self.root.param(param);
        self
    }

    pub fn optional(mut self, child: NodeDef<H>) -> Self {
        self.root = self.root.optional(child);
        self
    }

    pub fn name(&self) -> &str {
        self.root.kind.name()
    }

    /// The same command with each handler mapped, as a plugin's command joins the game's.
    pub fn map_runs<G>(self, mut f: impl FnMut(H) -> G) -> CommandDef<G> {
        CommandDef {
            root: self.root.map_runs(&mut f),
            permission: self.permission,
            target: self.target,
        }
    }
}

impl<H: Clone> CommandDef<H> {
    /// Gives each first-level literal its subcommand grant, then flattens the nodes.
    pub(crate) fn compile(self) -> Result<CommandTree<H>, RegistryError> {
        let mut nodes = Vec::new();
        let mut runs = Vec::new();
        let base = self.permission.as_deref().map(parse_node).transpose()?;

        let mut root = self.root;
        if let Some(base) = &base {
            // Only a `grant` may repeat a node; two implied ones mean two literals clash.
            let mut implied: Vec<Box<str>> = Vec::new();
            let optional = root.optional.as_deref_mut();
            for child in root.children.iter_mut().chain(optional) {
                let Some(node) = child.imply_subcommand(base) else {
                    continue;
                };

                if implied.contains(&node) {
                    let command = root.kind.name().into();
                    return Err(RegistryError::NodeCollision { command, node });
                }

                implied.push(node);
            }
        }

        compile_node(root, None, &mut nodes, &mut runs)?;
        nodes[0].permission = base;

        Ok(CommandTree::from_parts(nodes, runs, self.target))
    }
}

impl<H> NodeDef<H> {
    fn new(kind: NodeKind) -> Self {
        Self {
            kind,
            children: Vec::new(),
            optional: None,
            run: None,
            value: false,
            sub: None,
            requires: None,
            named: Vec::new(),
            summary: "".into(),
        }
    }

    /// Only for literals: another name the same literal answers to.
    pub fn alias(mut self, alias: &str) -> Self {
        if let NodeKind::Literal { aliases, .. } = &mut self.kind {
            aliases.push(alias.into());
        }

        self
    }

    pub fn summary(mut self, summary: &str) -> Self {
        self.summary = summary.into();
        self
    }

    pub fn then(mut self, child: NodeDef<H>) -> Self {
        self.children.push(child);
        self
    }

    /// `child` may follow or be left out; it runs what this node runs unless told otherwise.
    pub fn optional(mut self, child: NodeDef<H>) -> Self {
        self.optional = Some(Box::new(match self.optional.take() {
            Some(chain) => chain.optional(child),
            None => child,
        }));

        self
    }

    pub fn runs(mut self, handler: H) -> Self {
        self.run = Some(handler);
        self
    }

    /// A value-like literal (`on`, `all`, `force`) gets no subcommand grant of its own.
    pub fn value(mut self) -> Self {
        self.value = true;
        self
    }

    /// A grant needed on top of the path's own when the line passes here.
    pub fn requires(mut self, permission: &str) -> Self {
        self.requires = Some(permission.into());
        self
    }

    /// The path's node from here, even on a `value()`, over `<command>.<word>` and outer nodes.
    pub fn grant(mut self, permission: &str) -> Self {
        self.sub = Some(permission.into());
        self
    }

    pub fn named(self, prefix: &str, name: &str, ty: ArgType) -> Self {
        self.param(param(prefix, name, ty))
    }

    pub fn param(mut self, param: ParamDef) -> Self {
        self.named.push(param);
        self
    }

    fn map_runs<G>(self, f: &mut impl FnMut(H) -> G) -> NodeDef<G> {
        NodeDef {
            kind: self.kind,
            children: self
                .children
                .into_iter()
                .map(|child| child.map_runs(f))
                .collect(),
            optional: self.optional.map(|chain| Box::new(chain.map_runs(f))),
            run: self.run.map(&mut *f),
            value: self.value,
            sub: self.sub,
            requires: self.requires,
            named: self.named,
            summary: self.summary,
        }
    }

    /// The node this literal now implies, unless it is a value or names its own.
    fn imply_subcommand(&mut self, base: &PermissionNode) -> Option<Box<str>> {
        let NodeKind::Literal { name, .. } = &self.kind else {
            return None;
        };

        if self.value || self.sub.is_some() {
            return None;
        }

        let node: Box<str> = implied_node(base, name).into();
        self.sub = Some(node.clone());

        Some(node)
    }
}

/// `command.quest.finish_parent`, the node `finish-parent` under `command.quest` implies.
pub(crate) fn implied_node(base: &PermissionNode, word: &str) -> String {
    format!("{}.{}", base.as_str(), word.replace('-', "_"))
}

fn compile_node<H: Clone>(
    def: NodeDef<H>,
    inherited: Option<&H>,
    nodes: &mut Vec<Node>,
    runs: &mut Vec<H>,
) -> Result<NodeId, RegistryError> {
    let id = NodeId(nodes.len() as u32);
    let handler = def.run.or_else(|| inherited.cloned());
    let run = handler.clone().map(|handler| {
        runs.push(handler);
        RunId(runs.len() as u32 - 1)
    });

    nodes.push(Node {
        kind: def.kind,
        children: Vec::new(),
        run,
        permission: def.sub.as_deref().map(parse_node).transpose()?,
        requires: def.requires.as_deref().map(parse_node).transpose()?,
        named: def
            .named
            .into_iter()
            .map(ParamDef::compile)
            .collect::<Result<_, _>>()?,
        summary: def.summary,
    });

    let mut children = Vec::new();
    for child in def.children {
        children.push(compile_node(child, None, nodes, runs)?);
    }

    if let Some(chain) = def.optional {
        children.push(compile_node(*chain, handler.as_ref(), nodes, runs)?);
    }

    nodes[id.0 as usize].children = children;

    Ok(id)
}

impl ParamDef {
    pub fn summary(mut self, summary: &str) -> Self {
        self.summary = summary.into();
        self
    }

    /// A grant needed on top of the path's own when the line gives this parameter.
    pub fn requires(mut self, permission: &str) -> Self {
        self.requires = Some(permission.into());
        self
    }

    fn compile(self) -> Result<NamedParam, RegistryError> {
        Ok(NamedParam {
            prefix: self.prefix,
            name: self.name,
            ty: self.ty,
            requires: self.requires.as_deref().map(parse_node).transpose()?,
            summary: self.summary,
        })
    }
}

fn parse_node(text: &str) -> Result<PermissionNode, RegistryError> {
    PermissionNode::parse(text).map_err(|_| RegistryError::BadNode(text.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, Handler};

    fn node_named<'t, H>(tree: &'t CommandTree<H>, name: &str) -> &'t Node {
        tree.nodes()
            .iter()
            .find(|node| node.kind.name() == name)
            .expect("the fixture has the node")
    }

    fn permission(tree: &CommandTree<Handler>, name: &str) -> Option<String> {
        let node = node_named(tree, name);
        node.permission
            .as_ref()
            .map(|node| node.as_str().to_owned())
    }

    #[test]
    fn each_subcommand_gets_the_command_node_and_its_literal() {
        let quest = testing::quest().compile().unwrap();
        let report = testing::quest_report().compile().unwrap();

        assert_eq!(
            permission(&quest, "quest").as_deref(),
            Some("command.quest")
        );
        assert_eq!(
            permission(&quest, "accept").as_deref(),
            Some("command.quest.accept")
        );
        assert_eq!(
            permission(&quest, "finish-parent").as_deref(),
            Some("command.quest.finish_parent")
        );
        assert_eq!(
            permission(&report, "live").as_deref(),
            Some("command.questreport.live")
        );
    }

    #[test]
    fn value_literals_and_deeper_literals_get_no_node() {
        let quest = testing::quest().compile().unwrap();
        let kill = testing::kill().compile().unwrap();

        assert_eq!(permission(&quest, "force"), None);
        assert_eq!(
            node_named(&quest, "force")
                .requires
                .as_ref()
                .map(PermissionNode::as_str),
            Some("command.quest.force")
        );
        assert_eq!(permission(&kill, "self"), None);
    }

    #[test]
    fn a_granted_literal_takes_its_grant_in_place_of_the_implied_node() {
        let def = command::<Handler>("proto", "admin.proto")
            .then(literal("remap").runs("remap"))
            .then(literal("clear").grant("admin.proto.remap").runs("clear"));
        let proto = def.compile().unwrap();

        assert_eq!(
            permission(&proto, "clear").as_deref(),
            Some("admin.proto.remap")
        );
        assert_eq!(
            permission(&proto, "remap").as_deref(),
            Some("admin.proto.remap")
        );
    }

    #[test]
    fn an_optional_chain_runs_what_its_parent_runs() {
        let give = testing::give().compile().unwrap();
        let item = node_named(&give, "item");
        let count = node_named(&give, "count");

        assert_eq!(give.run(item.run.unwrap()), &"give");
        assert_eq!(give.run(count.run.unwrap()), &"give");
        assert!(item.children.contains(&NodeId(3)));
    }

    #[test]
    fn a_first_level_literal_behind_optional_gets_its_subcommand_node() {
        let def = command::<Handler>("chess", "command.chess")
            .runs("chess")
            .optional(literal("clearmap").runs("clear"));
        let chess = def.compile().unwrap();

        assert_eq!(
            permission(&chess, "clearmap").as_deref(),
            Some("command.chess.clearmap")
        );
    }

    #[test]
    fn mapping_the_runs_keeps_the_nodes() {
        let give = testing::give().compile().unwrap();
        let mapped = give.clone().map_runs(|handler| handler.len());

        assert_eq!(mapped.nodes(), give.nodes());
        assert_eq!(mapped.run(RunId(0)), &4);
    }

    #[test]
    fn mapping_a_definition_maps_every_handler_and_keeps_the_nodes() {
        let quest = testing::quest().compile().unwrap();
        let mapped = testing::quest()
            .map_runs(|handler| handler.len())
            .compile()
            .unwrap();

        assert_eq!(mapped.nodes(), quest.nodes());
        let force = node_named(&mapped, "force").run.unwrap();
        assert_eq!(mapped.run(force), &"accept".len());
    }

    #[test]
    fn every_target_rule_is_named_as_serde_writes_it() {
        for rule in TargetRule::ALL {
            assert_eq!(serde_json::to_value(rule).unwrap(), rule.name());
        }
    }

    #[test]
    fn every_child_sits_after_its_parent() {
        let spawn = testing::spawn().compile().unwrap();
        for (index, node) in spawn.nodes().iter().enumerate() {
            assert!(node.children.iter().all(|child| child.0 as usize > index));
        }
    }
}
