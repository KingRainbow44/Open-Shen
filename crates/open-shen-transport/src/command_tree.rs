//! A command's flat tree as node carries it in `CommandInfo`.

use open_shen_commands::{
    ArgType, CommandRegistry, FlatNode, FlatTree, Found, LookupKey, NamedParam, NodeKind,
    RegistryError, TargetRule, WireError, legacy,
};
use open_shen_types::{PermissionError, PermissionNode};

use crate::proto::{
    CommandArgType, CommandArgument, CommandChoiceArg, CommandDurationArg, CommandFloatArg,
    CommandGreedyArg, CommandInfo, CommandIntArg, CommandLiteral, CommandLocationArg,
    CommandLookupArg, CommandNamedParam, CommandPlayerArg, CommandPositionArg, CommandRepeatArg,
    CommandTargetRule, CommandTreeNode, CommandWordArg, command_arg_type, command_tree_node,
};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum CommandTreeError {
    #[error("command target rule {0} is unset or unknown")]
    TargetRule(i32),
    #[error("tree node {0} has no kind")]
    NoKind(usize),
    #[error("tree node {0} has an argument with no type")]
    NoType(usize),
    #[error("tree node {node}: {error}")]
    Permission { node: usize, error: PermissionError },
    #[error("the tree of an older game: {0}")]
    Legacy(#[from] RegistryError),
    #[error("the tree breaks a rule: {0}")]
    Refused(#[from] WireError),
}

/// A row of node's table as every reader installs it.
#[derive(Debug, PartialEq)]
pub struct RowTree {
    pub tree: FlatTree,
    /// The hash its game sent with its tree; `None` for a row with no tree or no hash.
    pub sent: Option<u64>,
    /// Why the tree its game sent reads as raw words here.
    pub unread: Option<CommandTreeError>,
}

/// Maps `None` to `SERVER`, as `CommandTargetRule::NONE` (0) is unset.
impl From<TargetRule> for CommandTargetRule {
    fn from(rule: TargetRule) -> Self {
        match rule {
            TargetRule::None => Self::SERVER,
            TargetRule::Player => Self::PLAYER,
            TargetRule::Online => Self::ONLINE,
        }
    }
}

impl TryFrom<CommandTargetRule> for TargetRule {
    type Error = CommandTreeError;

    fn try_from(rule: CommandTargetRule) -> Result<Self, Self::Error> {
        match rule {
            CommandTargetRule::SERVER => Ok(Self::None),
            CommandTargetRule::PLAYER => Ok(Self::Player),
            CommandTargetRule::ONLINE => Ok(Self::Online),
            _ => Err(CommandTreeError::TargetRule(rule.0)),
        }
    }
}

impl CommandInfo {
    /// Carries `tree` and takes the command's name, aliases, node, target and summary from it.
    pub fn with_tree(self, tree: &FlatTree) -> Self {
        let mut info = Self {
            target: tree.target.into(),
            tree: tree.nodes.iter().map(CommandTreeNode::from).collect(),
            tree_hash: tree.hash(),
            ..self
        };
        let Some(root) = tree.nodes.first() else {
            return info;
        };

        if let NodeKind::Literal { name, aliases } = &root.kind {
            info.name = name.to_string();
            info.aliases = aliases.iter().map(ToString::to_string).collect();
        }
        info.node = wire_permission(root.permission.as_ref());
        info.summary = root.summary.to_string();

        info
    }

    /// The command's tree, `None` for a builtin's row, as every registry answers those itself.
    ///
    /// An older game sends no tree, which reads as the literal and raw words.
    /// Re-flattening a tree can change its hash, so a `CustomOp` carries `tree_hash` as sent.
    pub fn flat_tree(&self) -> Result<Option<FlatTree>, CommandTreeError> {
        if is_builtin(&self.name)? {
            return Ok(None);
        }

        if self.tree.is_empty() {
            return self.legacy_tree().map(Some);
        }

        let target = TargetRule::try_from(self.target)?;

        let nodes = self
            .tree
            .iter()
            .enumerate()
            .map(|(index, node)| flat_node(node, index))
            .collect::<Result<_, _>>()?;

        Ok(Some(FlatTree { target, nodes }))
    }

    /// The tree to install for this row, `None` for a builtin's.
    ///
    /// A tree this build can't read or refuses reads as raw words, still routed by its hash.
    pub fn row_tree(&self) -> Result<Option<RowTree>, CommandTreeError> {
        if is_builtin(&self.name)? {
            return Ok(None);
        }

        let sent = (!self.tree.is_empty() && self.tree_hash != 0).then_some(self.tree_hash);
        let unread = match sent.map(|_| self.checked_tree()) {
            Some(Ok(tree)) => return Ok(Some(RowTree { tree, sent, unread: None })),
            Some(Err(error)) => Some(error),
            None => None,
        };

        Ok(Some(RowTree { tree: self.legacy_tree()?, sent, unread }))
    }

    /// The tree as sent, held to every rule a registry holds a remote tree to.
    fn checked_tree(&self) -> Result<FlatTree, CommandTreeError> {
        let tree = self
            .flat_tree()?
            .expect("only a builtin's row reads as no tree");
        tree.clone().into_tree()?;

        Ok(tree)
    }

    /// The literal and raw words, for a row with no tree or one this build can't read.
    ///
    /// An older game sends no summary, so its usage stands in.
    pub fn legacy_tree(&self) -> Result<FlatTree, CommandTreeError> {
        let target = TargetRule::try_from(self.target)?;
        let summary = match self.summary.is_empty() {
            true => &self.usage,
            false => &self.summary,
        };
        let mut command = legacy(&self.name, &self.node, target, ()).summary(summary);
        for alias in &self.aliases {
            command = command.alias(alias);
        }

        let registry = CommandRegistry::new(vec![command])?;
        let tree = registry.commands().first();

        Ok(tree
            .expect("a registry holds the command it was built with")
            .flatten())
    }
}

fn is_builtin(name: &str) -> Result<bool, CommandTreeError> {
    let builtins = CommandRegistry::<()>::new(Vec::new())?;

    Ok(matches!(builtins.find(name), Some(Found::Builtin(_))))
}

impl From<&FlatNode> for CommandTreeNode {
    fn from(node: &FlatNode) -> Self {
        let kind = match &node.kind {
            NodeKind::Literal { name, aliases } => {
                command_tree_node::Kind::Literal(CommandLiteral {
                    name: name.to_string(),
                    aliases: aliases.iter().map(ToString::to_string).collect(),
                    ..CommandLiteral::default()
                })
            }
            NodeKind::Argument { name, ty } => command_tree_node::Kind::Argument(CommandArgument {
                name: name.to_string(),
                arg_type: Some(ty.into()),
                ..CommandArgument::default()
            }),
        };

        Self {
            kind: Some(kind),
            children: node.children.clone(),
            executable: node.executable,
            permission: wire_permission(node.permission.as_ref()),
            requires: wire_permission(node.requires.as_ref()),
            named: node.named.iter().map(CommandNamedParam::from).collect(),
            summary: node.summary.to_string(),
            ..Self::default()
        }
    }
}

impl From<&NamedParam> for CommandNamedParam {
    fn from(param: &NamedParam) -> Self {
        Self {
            prefix: param.prefix.to_string(),
            name: param.name.to_string(),
            arg_type: Some((&param.ty).into()),
            requires: wire_permission(param.requires.as_ref()),
            summary: param.summary.to_string(),
            ..Self::default()
        }
    }
}

impl From<&ArgType> for CommandArgType {
    fn from(ty: &ArgType) -> Self {
        let kind = match ty {
            ArgType::Int { min, max } => command_arg_type::Kind::Int(CommandIntArg {
                min: *min,
                max: *max,
                ..CommandIntArg::default()
            }),
            ArgType::Float { min, max } => command_arg_type::Kind::Float(CommandFloatArg {
                min: *min,
                max: *max,
                ..CommandFloatArg::default()
            }),
            ArgType::Duration { min, max } => {
                command_arg_type::Kind::Duration(CommandDurationArg {
                    min_seconds: *min,
                    max_seconds: *max,
                    ..CommandDurationArg::default()
                })
            }
            ArgType::Word { hint } => command_arg_type::Kind::Word(CommandWordArg {
                hint: hint.to_string(),
                ..CommandWordArg::default()
            }),
            ArgType::Choice { names, prefix } => command_arg_type::Kind::Choice(CommandChoiceArg {
                names: names.iter().map(ToString::to_string).collect(),
                prefix: prefix.as_ref().map(ToString::to_string),
                ..CommandChoiceArg::default()
            }),
            ArgType::Lookup { key, checked } => command_arg_type::Kind::Lookup(CommandLookupArg {
                key: key.name().to_owned(),
                checked: *checked,
                ..CommandLookupArg::default()
            }),
            ArgType::Player => command_arg_type::Kind::Player(CommandPlayerArg::default()),
            ArgType::Position => command_arg_type::Kind::Position(CommandPositionArg::default()),
            ArgType::Location => command_arg_type::Kind::Location(CommandLocationArg::default()),
            ArgType::Greedy { max_chars } => command_arg_type::Kind::Greedy(CommandGreedyArg {
                max_chars: *max_chars as u64,
                ..CommandGreedyArg::default()
            }),
            ArgType::Repeat { element, min } => {
                command_arg_type::Kind::Repeat(Box::new(CommandRepeatArg {
                    element: Some(Box::new(element.as_ref().into())),
                    min: *min as u64,
                    ..CommandRepeatArg::default()
                }))
            }
            // No wire form: the receiver reads it as unset, so as `Unknown` again.
            ArgType::Unknown => return Self::default(),
        };

        Self { kind: Some(kind), ..Self::default() }
    }
}

fn wire_permission(node: Option<&PermissionNode>) -> String {
    node.map(|node| node.as_str().to_owned())
        .unwrap_or_default()
}

fn flat_node(node: &CommandTreeNode, index: usize) -> Result<FlatNode, CommandTreeError> {
    let kind = match &node.kind {
        Some(command_tree_node::Kind::Literal(literal)) => NodeKind::Literal {
            name: literal.name.as_str().into(),
            aliases: literal
                .aliases
                .iter()
                .map(|alias| alias.as_str().into())
                .collect(),
        },
        Some(command_tree_node::Kind::Argument(argument)) => NodeKind::Argument {
            name: argument.name.as_str().into(),
            ty: arg_type(argument.arg_type.as_ref()).ok_or(CommandTreeError::NoType(index))?,
        },
        None => return Err(CommandTreeError::NoKind(index)),
    };

    let named = node
        .named
        .iter()
        .map(|param| named_param(param, index))
        .collect::<Result<_, _>>()?;

    Ok(FlatNode {
        kind,
        children: node.children.clone(),
        executable: node.executable,
        permission: permission(&node.permission, index)?,
        requires: permission(&node.requires, index)?,
        named,
        summary: node.summary.as_str().into(),
    })
}

fn named_param(param: &CommandNamedParam, index: usize) -> Result<NamedParam, CommandTreeError> {
    Ok(NamedParam {
        prefix: param.prefix.as_str().into(),
        name: param.name.as_str().into(),
        ty: arg_type(param.arg_type.as_ref()).ok_or(CommandTreeError::NoType(index))?,
        requires: permission(&param.requires, index)?,
        summary: param.summary.as_str().into(),
    })
}

fn permission(text: &str, index: usize) -> Result<Option<PermissionNode>, CommandTreeError> {
    if text.is_empty() {
        return Ok(None);
    }

    PermissionNode::parse(text)
        .map(Some)
        .map_err(|error| CommandTreeError::Permission { node: index, error })
}

/// `None` when the type, or an element at any depth, is missing.
///
/// A kind this build lacks, or none, reads as `Unknown`, so it costs that argument's checks only.
fn arg_type(ty: Option<&CommandArgType>) -> Option<ArgType> {
    let Some(kind) = ty?.kind.as_ref() else {
        return Some(ArgType::Unknown);
    };

    let ty = match kind {
        command_arg_type::Kind::Int(int) => ArgType::int(int.min, int.max),
        command_arg_type::Kind::Float(float) => ArgType::float(float.min, float.max),
        command_arg_type::Kind::Duration(duration) => {
            ArgType::duration(duration.min_seconds, duration.max_seconds)
        }
        command_arg_type::Kind::Word(word) => ArgType::word(&word.hint),
        command_arg_type::Kind::Choice(choice) => ArgType::Choice {
            names: choice
                .names
                .iter()
                .map(|name| name.as_str().into())
                .collect(),
            prefix: choice.prefix.as_deref().map(Into::into),
        },
        command_arg_type::Kind::Lookup(lookup) => ArgType::Lookup {
            key: lookup_key(&lookup.key),
            checked: lookup.checked,
        },
        command_arg_type::Kind::Player(_) => ArgType::Player,
        command_arg_type::Kind::Position(_) => ArgType::Position,
        command_arg_type::Kind::Location(_) => ArgType::Location,
        command_arg_type::Kind::Greedy(greedy) => {
            ArgType::Greedy { max_chars: count(greedy.max_chars) }
        }
        command_arg_type::Kind::Repeat(repeat) => ArgType::Repeat {
            element: Box::new(arg_type(repeat.element.as_deref())?),
            min: count(repeat.min),
        },
    };

    Some(ty)
}

fn lookup_key(name: &str) -> LookupKey {
    let known = LookupKey::ALL.iter().find(|key| key.name() == name);

    known.copied().unwrap_or(LookupKey::Unknown)
}

fn count(wire: u64) -> usize {
    usize::try_from(wire).unwrap_or(usize::MAX)
}

#[cfg(test)]
mod tests {
    use open_shen_commands::{
        ArgType, CommandRegistry, FlatNode, LookupKey, NamedParam, NodeKind, RAW_WORDS,
    };
    use open_shen_protobuf::Message;
    use open_shen_types::PermissionNode;

    use super::*;
    use crate::proto::{
        CommandArgType, CommandArgument, CommandLookupArg, CommandRepeatArg, command_arg_type,
        command_tree_node,
    };

    fn permission(node: &str) -> Option<PermissionNode> {
        Some(PermissionNode::parse(node).unwrap())
    }

    fn literal(name: &str, aliases: &[&str]) -> NodeKind {
        let aliases = aliases.iter().map(|alias| (*alias).into()).collect();
        NodeKind::Literal { name: name.into(), aliases }
    }

    fn argument(name: &str, ty: ArgType) -> NodeKind {
        NodeKind::Argument { name: name.into(), ty }
    }

    fn node(kind: NodeKind, children: &[u32]) -> FlatNode {
        FlatNode {
            kind,
            children: children.to_vec(),
            executable: children.is_empty(),
            permission: None,
            requires: None,
            named: Vec::new(),
            summary: "".into(),
        }
    }

    /// One node per argument type, with no grammar, as the conversion checks none.
    fn every_shape() -> FlatTree {
        let level = NamedParam {
            prefix: "lv".into(),
            name: "level".into(),
            ty: ArgType::int(1, 200),
            requires: permission("command.spawn.level"),
            summary: "The level to spawn at.".into(),
        };

        let nodes = vec![
            FlatNode {
                permission: permission("command.spawn"),
                summary: "Spawn something.".into(),
                ..node(
                    literal("spawn", &["sp", "summon"]),
                    &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
                )
            },
            FlatNode {
                named: vec![level],
                ..node(argument("count", ArgType::int(-5, i64::MAX)), &[])
            },
            node(argument("x", ArgType::float(-1.5, 8000.25)), &[]),
            node(argument("clock", ArgType::word("<H[:M]>")), &[]),
            node(
                argument(
                    "prop",
                    ArgType::choice_prefixed(&["PROP_EXP", "PROP_LEVEL"], "PROP_"),
                ),
                &[],
            ),
            node(
                argument(
                    "monster",
                    ArgType::Lookup { key: LookupKey::Monster, checked: false },
                ),
                &[],
            ),
            node(argument("player", ArgType::Player), &[]),
            FlatNode {
                requires: permission("command.spawn.text"),
                ..node(argument("text", ArgType::Greedy { max_chars: 80 }), &[])
            },
            node(
                argument(
                    "affixes",
                    ArgType::repeat(ArgType::repeat(ArgType::choice(&["fire", "ice"]), 2), 1),
                ),
                &[],
            ),
            node(argument("for", ArgType::duration(0, 3600)), &[]),
            node(argument("at", ArgType::Position), &[]),
            node(argument("to", ArgType::Location), &[]),
        ];

        FlatTree { target: TargetRule::Online, nodes }
    }

    fn info(name: &str) -> CommandInfo {
        CommandInfo {
            name: name.to_owned(),
            node: format!("command.{name}"),
            target: CommandTargetRule::ONLINE,
            ..CommandInfo::default()
        }
    }

    #[test]
    fn a_tree_survives_the_proto_and_back() {
        let tree = every_shape();

        let info = info("spawn").with_tree(&tree);

        assert_eq!(info.flat_tree(), Ok(Some(tree)));
    }

    #[test]
    fn an_empty_choice_prefix_survives_the_proto_and_back() {
        let choice = ArgType::choice_prefixed(&["a"], "");
        let tree = FlatTree {
            target: TargetRule::None,
            nodes: vec![
                node(literal("pick", &[]), &[1]),
                node(argument("choice", choice), &[]),
            ],
        };

        let info = info("pick").with_tree(&tree);
        let back = info.flat_tree().unwrap().unwrap();

        assert_eq!(back.hash(), info.tree_hash);
        assert_eq!(back, tree);
    }

    #[test]
    fn the_info_takes_the_trees_names_node_target_summary_and_hash() {
        let tree = every_shape();

        let info = CommandInfo {
            target: CommandTargetRule::PLAYER,
            ..info("summon")
        };
        let info = info.with_tree(&tree);

        assert_eq!(info.name, "spawn");
        assert_eq!(info.aliases, ["sp", "summon"]);
        assert_eq!(info.node, "command.spawn");
        assert_eq!(info.tree_hash, tree.hash());
        assert_ne!(info.tree_hash, 0);
        assert_eq!(info.summary, "Spawn something.");
        assert_eq!(info.target, CommandTargetRule::ONLINE);
    }

    #[test]
    fn a_builtins_row_has_no_tree() {
        let rows = [("help", "?"), ("target", "t")];
        for (name, alias) in rows {
            let info = CommandInfo {
                name: name.to_owned(),
                aliases: vec![alias.to_owned()],
                target: CommandTargetRule::SERVER,
                stock: true,
                ..CommandInfo::default()
            };

            assert_eq!(info.flat_tree(), Ok(None), "{name}");
        }
    }

    #[test]
    fn a_lookup_key_this_build_lacks_reads_as_unknown() {
        let mut info = info("decorate").with_tree(&every_shape());
        let lookup = CommandLookupArg {
            key: "furniture_suite".to_owned(),
            checked: true,
            ..CommandLookupArg::default()
        };
        info.tree[5].kind = Some(command_tree_node::Kind::Argument(CommandArgument {
            name: "suite".to_owned(),
            arg_type: Some(CommandArgType {
                kind: Some(command_arg_type::Kind::Lookup(lookup)),
                ..CommandArgType::default()
            }),
            ..CommandArgument::default()
        }));

        let tree = info.flat_tree().unwrap().unwrap();

        let unknown = ArgType::Lookup { key: LookupKey::Unknown, checked: true };
        assert_eq!(tree.nodes[5].kind, argument("suite", unknown));
    }

    #[test]
    fn an_argument_type_this_build_lacks_reads_as_unknown() {
        // Field 15 of `CommandArgType`, empty: a kind some newer game added.
        let newer = CommandArgType::decode(&[0x7A, 0x00][..]).unwrap();
        let mut info = info("spawn").with_tree(&every_shape());
        let Some(command_tree_node::Kind::Argument(slot)) = &mut info.tree[2].kind else {
            panic!("node 2 is an argument");
        };
        slot.arg_type = Some(newer.clone());

        let Some(command_tree_node::Kind::Argument(slot)) = &mut info.tree[8].kind else {
            panic!("node 8 is an argument");
        };
        slot.arg_type = Some(CommandArgType {
            kind: Some(command_arg_type::Kind::Repeat(Box::new(CommandRepeatArg {
                element: Some(Box::new(newer)),
                min: 1,
                ..CommandRepeatArg::default()
            }))),
            ..CommandArgType::default()
        });

        let tree = info.flat_tree().unwrap().unwrap();

        assert_eq!(tree.nodes[2].kind, argument("x", ArgType::Unknown));
        let repeat = ArgType::repeat(ArgType::Unknown, 1);
        assert_eq!(tree.nodes[8].kind, argument("affixes", repeat));
        assert_eq!(
            tree.nodes[3].kind,
            argument("clock", ArgType::word("<H[:M]>"))
        );
    }

    #[test]
    fn positions_are_fields_an_older_build_skips_and_reads_as_unknown() {
        let position = CommandArgType::from(&ArgType::Position).encode_to_vec();
        let location = CommandArgType::from(&ArgType::Location).encode_to_vec();

        // Fields 10 and 11, empty: past field 9, the last kind a build before them reads.
        assert_eq!(position, [0x52, 0x00]);
        assert_eq!(location, [0x5A, 0x00]);
        assert_eq!(
            arg_type(Some(&CommandArgType::default())),
            Some(ArgType::Unknown)
        );
    }

    #[test]
    fn an_unknown_argument_type_survives_the_proto_and_back() {
        let tree = FlatTree {
            target: TargetRule::None,
            nodes: vec![
                node(literal("later", &[]), &[1]),
                node(argument("what", ArgType::Unknown), &[]),
            ],
        };

        let info = info("later").with_tree(&tree);

        assert_eq!(info.flat_tree(), Ok(Some(tree)));
    }

    #[test]
    fn a_game_that_sends_no_tree_reads_as_its_literal_then_raw_words() {
        let info = CommandInfo {
            aliases: vec!["r".to_owned()],
            summary: "Start rain.".to_owned(),
            ..info("rain")
        };

        let tree = info.flat_tree().unwrap().unwrap();

        assert_eq!(tree.target, TargetRule::Online);
        assert_eq!(tree.nodes.len(), 2);
        assert_eq!(tree.nodes[0].kind, literal("rain", &["r"]));
        assert_eq!(tree.nodes[0].permission, permission("command.rain"));
        assert_eq!(tree.nodes[0].summary.as_ref(), "Start rain.");
        assert!(tree.nodes[0].executable);
        let words = ArgType::repeat(ArgType::word("<words>"), 1);
        assert_eq!(tree.nodes[1].kind, argument(RAW_WORDS, words));

        let mut registry = CommandRegistry::<()>::new(Vec::new()).unwrap();
        let rejected = registry.replace_remote(vec![tree], |_| ());
        assert!(rejected.is_empty(), "{rejected:?}");
    }

    #[test]
    fn a_game_that_sends_no_summary_reads_with_its_usage_as_one() {
        let info = CommandInfo { usage: "rain <seconds>".to_owned(), ..info("rain") };

        let tree = info.legacy_tree().unwrap();

        assert_eq!(tree.nodes[0].summary.as_ref(), "rain <seconds>");
    }

    /// `rain <seconds>` as a game with its tree sends it.
    fn rain_with_tree() -> CommandInfo {
        let tree = FlatTree {
            target: TargetRule::None,
            nodes: vec![
                FlatNode {
                    permission: permission("command.rain"),
                    ..node(literal("rain", &[]), &[1])
                },
                node(argument("seconds", ArgType::int(1, 60)), &[]),
            ],
        };

        CommandInfo {
            usage: "rain <seconds>".to_owned(),
            ..info("rain").with_tree(&tree)
        }
    }

    #[test]
    fn a_row_tree_is_the_tree_its_game_sent_with_that_hash() {
        let info = rain_with_tree();

        let row = info.row_tree().unwrap().unwrap();

        assert_eq!(Some(row.tree), info.flat_tree().unwrap());
        assert_eq!(row.sent, Some(info.tree_hash));
        assert_eq!(row.unread, None);
    }

    #[test]
    fn a_row_with_no_tree_or_no_hash_reads_as_raw_words_with_no_hash() {
        let unhashed = CommandInfo { tree_hash: 0, ..rain_with_tree() };
        let treeless = CommandInfo { usage: "rain <seconds>".to_owned(), ..info("rain") };

        for info in [unhashed, treeless] {
            let row = info.row_tree().unwrap().unwrap();

            assert_eq!(row.tree, info.legacy_tree().unwrap());
            assert_eq!((row.sent, row.unread), (None, None));
        }
    }

    #[test]
    fn a_tree_unread_or_refused_here_reads_as_raw_words_with_its_hash() {
        let mut unread = rain_with_tree();
        unread.tree[1].kind = None;
        let mut refused = rain_with_tree();
        refused.tree[0].permission = String::new();

        for info in [unread, refused] {
            let row = info.row_tree().unwrap().unwrap();

            assert_eq!(row.tree, info.legacy_tree().unwrap());
            assert_eq!(row.sent, Some(info.tree_hash));
            assert!(row.unread.is_some());
        }
    }

    #[test]
    fn a_builtins_row_tree_is_none() {
        let help = CommandInfo { name: "help".to_owned(), ..rain_with_tree() };

        assert_eq!(help.row_tree(), Ok(None));
    }

    #[test]
    fn a_game_with_no_tree_and_a_bad_node_is_refused() {
        let info = CommandInfo { node: "command..rain".to_owned(), ..info("rain") };

        assert!(matches!(info.flat_tree(), Err(CommandTreeError::Legacy(_))));
    }

    #[test]
    fn a_tree_node_missing_its_kind_or_type_is_refused() {
        let mut no_kind = info("spawn").with_tree(&every_shape());
        no_kind.tree[3].kind = None;

        let mut no_type = info("spawn").with_tree(&every_shape());
        let Some(command_tree_node::Kind::Argument(argument)) = &mut no_type.tree[2].kind else {
            panic!("node 2 is an argument");
        };
        argument.arg_type = None;

        let mut no_element = info("spawn").with_tree(&every_shape());
        let Some(command_tree_node::Kind::Argument(argument)) = &mut no_element.tree[8].kind else {
            panic!("node 8 is an argument");
        };
        argument.arg_type = Some(CommandArgType {
            kind: Some(command_arg_type::Kind::Repeat(Box::default())),
            ..CommandArgType::default()
        });

        assert_eq!(no_kind.flat_tree(), Err(CommandTreeError::NoKind(3)));
        assert_eq!(no_type.flat_tree(), Err(CommandTreeError::NoType(2)));
        assert_eq!(no_element.flat_tree(), Err(CommandTreeError::NoType(8)));
    }

    #[test]
    fn a_named_parameter_missing_its_type_is_refused() {
        let mut info = info("spawn").with_tree(&every_shape());
        info.tree[1].named[0].arg_type = None;

        assert_eq!(info.flat_tree(), Err(CommandTreeError::NoType(1)));
    }

    #[test]
    fn a_bad_permission_node_is_refused() {
        let mut info = info("spawn").with_tree(&every_shape());
        info.tree[7].requires = "command..text".to_owned();

        assert!(matches!(
            info.flat_tree(),
            Err(CommandTreeError::Permission { node: 7, .. })
        ));
    }

    #[test]
    fn target_rule_none_travels_as_server() {
        let rules = [
            (TargetRule::None, CommandTargetRule::SERVER),
            (TargetRule::Player, CommandTargetRule::PLAYER),
            (TargetRule::Online, CommandTargetRule::ONLINE),
        ];
        for (rule, wire) in rules {
            assert_eq!(CommandTargetRule::from(rule), wire);
            assert_eq!(TargetRule::try_from(wire), Ok(rule));
        }

        for unknown in [CommandTargetRule::NONE, CommandTargetRule(9)] {
            assert_eq!(
                TargetRule::try_from(unknown),
                Err(CommandTreeError::TargetRule(unknown.0))
            );
        }
    }

    #[test]
    fn an_unset_target_rule_is_refused() {
        let info = CommandInfo { target: CommandTargetRule::NONE, ..info("rain") };

        assert_eq!(info.flat_tree(), Err(CommandTreeError::TargetRule(0)));
    }
}
