//! A command's flat tree as node carries it in `CommandInfo`.

use open_shen_commands::{
    ArgType, CommandRegistry, FlatNode, FlatTree, Found, LookupKey, NamedParam, NodeKind,
    RegistryError, TargetRule, legacy,
};
use open_shen_types::{PermissionError, PermissionNode};

use crate::proto::{
    CommandArgType, CommandArgument, CommandChoiceArg, CommandFloatArg, CommandGreedyArg,
    CommandInfo, CommandIntArg, CommandLiteral, CommandLookupArg, CommandNamedParam,
    CommandPlayerArg, CommandRepeatArg, CommandTargetRule, CommandTreeNode, CommandWordArg,
    command_arg_type, command_tree_node,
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
        let builtins = CommandRegistry::<()>::new(Vec::new())?;
        if let Some(Found::Builtin(_)) = builtins.find(&self.name) {
            return Ok(None);
        }

        let target = TargetRule::try_from(self.target)?;
        if self.tree.is_empty() {
            return self.legacy_tree(target).map(Some);
        }

        let nodes = self
            .tree
            .iter()
            .enumerate()
            .map(|(index, node)| flat_node(node, index))
            .collect::<Result<_, _>>()?;

        Ok(Some(FlatTree { target, nodes }))
    }

    fn legacy_tree(&self, target: TargetRule) -> Result<FlatTree, CommandTreeError> {
        let mut command = legacy(&self.name, &self.node, target, ()).summary(&self.summary);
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
            // No wire form: the receiver reads it as unset, same as a newer game's type.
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

/// `None` when the type, or an element at any depth, is unset or from a newer game.
fn arg_type(ty: Option<&CommandArgType>) -> Option<ArgType> {
    let ty = match ty?.kind.as_ref()? {
        command_arg_type::Kind::Int(int) => ArgType::int(int.min, int.max),
        command_arg_type::Kind::Float(float) => ArgType::float(float.min, float.max),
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
    use open_shen_types::PermissionNode;

    use super::*;
    use crate::proto::{
        CommandArgType, CommandArgument, CommandLookupArg, command_arg_type, command_tree_node,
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
                    &[1, 2, 3, 4, 5, 6, 7, 8],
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
