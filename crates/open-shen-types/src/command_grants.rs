use std::collections::BTreeSet;

use crate::{PermissionNode, PermissionSet};

/// A command whose subcommand literals each gained a node, `<node>.<subcommand>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplitCommand {
    pub node: &'static str,
    /// With `-` mapped to `_`: `finish_parent`.
    pub subcommands: &'static [&'static str],
    /// Nodes below `node` beside `.others` that predate subcommand nodes: `force`.
    pub extra: &'static [&'static str],
    /// Should a target other than the caller need `<node>.others`?
    pub others: bool,
}

/// Editing subcommands is harmless; a new command or extra node after release needs a data step.
pub const SPLIT_COMMANDS: &[SplitCommand] = &[
    server_wide("admin.account.permissions", &["replace", "set"]),
    // `proto`'s subcommands are gated by the admin API's proto nodes, older than the command.
    SplitCommand {
        node: "admin.proto",
        subcommands: &[],
        extra: &["remap", "schema"],
        others: false,
    },
    split("command.abysswar", &["start"]),
    split(
        "command.actdungeon",
        &[
            "amusement",
            "chess",
            "effigy",
            "effigy2",
            "fungus",
            "fungusplot",
            "irodori",
            "slab",
        ],
    ),
    split("command.activity", &["score", "setscorelimit"]),
    split("command.avatar", &["add", "level"]),
    split("command.chess", &["clearmap", "finishmap", "level"]),
    split("command.daily", &["refresh"]),
    split("command.dailytask", &["claim", "resetvar", "set"]),
    split("command.dynamicgroup", &["reg"]),
    split("command.expedition", &["recall", "reward", "start"]),
    split("command.fishing", &["cast"]),
    split("command.fungus", &["capture", "cultivate"]),
    split("command.fungustrain", &["backup", "clear", "select"]),
    server_wide("command.gacha", &["reload"]),
    split("command.gallery", &["start", "stop"]),
    split(
        "command.gcg",
        &["deck", "dice", "duel", "hand", "hp", "level", "week"],
    ),
    split(
        "command.group",
        &["droptag", "event", "reload", "setvar", "suite"],
    ),
    split(
        "command.grouplink",
        &["activate", "clear", "finish", "register", "unregister"],
    ),
    split(
        "command.hideandseek",
        &["end", "endstage", "match", "start"],
    ),
    split("command.home", &["level", "unlock_module"]),
    split("command.irodori", &["flowerfinish"]),
    split("command.mpplay", &["clear", "close", "match", "open"]),
    SplitCommand {
        node: "command.quest",
        subcommands: &[
            "accept",
            "clear",
            "fail",
            "finish",
            "finish_parent",
            "global",
            "rollback",
            "var",
        ],
        extra: &["force"],
        others: true,
    },
    server_wide("command.questreport", &["live"]),
    split("command.rankedmatch", &["finish"]),
    split("command.rolecombat", &["reset", "win"]),
    split("command.sceneplay", &["battle", "close", "open"]),
    split("command.serverbuff", &["add", "del"]),
    split("command.spawn", &["gadget", "monster"]),
    split("command.talent", &["unlock"]),
    split("command.talk", &["finish"]),
    split("command.team", &["set"]),
    server_wide("command.time", &["reset", "set", "shift"]),
    split("command.train", &["call"]),
    split("command.vintage", &["booth", "hunt"]),
    split("command.widget", &["catch", "clearcd", "net"]),
    split("command.wintercamp", &["snowman"]),
];

const fn split(node: &'static str, subcommands: &'static [&'static str]) -> SplitCommand {
    SplitCommand { node, subcommands, extra: &[], others: true }
}

const fn server_wide(node: &'static str, subcommands: &'static [&'static str]) -> SplitCommand {
    SplitCommand { node, subcommands, extra: &[], others: false }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GrantMigration {
    Unchanged,
    Rewritten(PermissionSet),
    /// The rewrite would hold this many nodes, over the cap, so the set stays as it is.
    OverCap(usize),
}

impl PermissionSet {
    /// Rewrites a set stored before `SPLIT_COMMANDS` gained subcommand nodes, so no grant widens.
    ///
    /// The exact node stays beside its new wildcard, so an older binary still reads it.
    /// Running it again on its own output changes nothing.
    pub fn migrate_command_grants(&self) -> GrantMigration {
        let mut removed = BTreeSet::new();
        let mut added = BTreeSet::new();
        for command in SPLIT_COMMANDS {
            let (dropped, gained) = self.split_command(command);
            removed.extend(dropped);
            added.extend(gained);
        }

        let nodes: BTreeSet<PermissionNode> = self
            .iter()
            .filter(|node| !removed.contains(*node))
            .cloned()
            .chain(added)
            .collect();
        if nodes.iter().eq(self.iter()) {
            return GrantMigration::Unchanged;
        }

        let mut migrated = PermissionSet::empty();
        for node in &nodes {
            if migrated.insert(node.clone()).is_err() {
                return GrantMigration::OverCap(nodes.len());
            }
        }

        GrantMigration::Rewritten(migrated)
    }

    /// The nodes one command's rewrite drops and adds, drops applied first.
    fn split_command(&self, command: &SplitCommand) -> (Vec<PermissionNode>, Vec<PermissionNode>) {
        let exact = node(command.node);
        let wildcard = node(&format!("{}.*", command.node));
        let denied_wildcard = negated(&wildcard);
        let below = command.nodes_below();
        let (mut dropped, mut added) = (Vec::new(), Vec::new());

        // It used to deny only `.others` and the extras, never the subcommands it now would.
        if self.holds(&denied_wildcard) {
            dropped.push(denied_wildcard);
            added.extend(below.iter().map(negated));
        }

        if self.allows(&exact) {
            if self.holds(&exact) {
                added.push(wildcard);
                added.extend(below.iter().filter(|node| !self.allows(node)).map(negated));
            }
        } else if !self.denies(&exact) {
            // Without the command these granted only the nodes below it, never a subcommand.
            if self.holds(&wildcard) {
                added.extend(below.iter().filter(|node| self.allows(node)).cloned());
            }
            dropped.extend(
                self.iter()
                    .filter(|held| *held == &wildcard || command.is_subcommand(held))
                    .cloned(),
            );
        }

        (dropped, added)
    }

    /// One warning per exact command node in the set that nothing in it lets reach a subcommand.
    ///
    /// None when the set denies every subcommand, since the wildcard would grant nothing.
    pub fn exact_command_warnings(&self) -> Vec<String> {
        self.exact_command_gaps()
            .into_iter()
            .map(|(node, grant)| {
                format!(
                    "The node {node} grants none of its subcommands. Add {grant} to grant them \
                     and nothing more."
                )
            })
            .collect()
    }

    /// Each node `exact_command_warnings` warns about, with the grant it suggests.
    pub fn exact_command_gaps(&self) -> Vec<(&'static str, String)> {
        SPLIT_COMMANDS
            .iter()
            .filter(|command| self.holds(&node(command.node)))
            .filter(|command| {
                let subcommands = command.subcommand_nodes();
                !subcommands.iter().any(|sub| self.allows(sub))
                    && subcommands.iter().any(|sub| !self.denies(sub))
            })
            .map(|command| (command.node, self.subcommand_grant(command)))
            .collect()
    }

    /// The wildcard plus a denial of each node below the command this set doesn't allow yet.
    fn subcommand_grant(&self, command: &SplitCommand) -> String {
        let denials = command
            .nodes_below()
            .into_iter()
            .filter(|below| !self.allows(below))
            .map(|below| negated(&below).as_str().to_owned());

        std::iter::once(format!("{}.*", command.node))
            .chain(denials)
            .collect::<Vec<_>>()
            .join(",")
    }

    fn holds(&self, node: &PermissionNode) -> bool {
        self.iter().any(|held| held == node)
    }
}

impl SplitCommand {
    /// `.others` and the extra nodes: what an exact grant of the command never held.
    fn nodes_below(&self) -> Vec<PermissionNode> {
        self.others
            .then_some(&"others")
            .into_iter()
            .chain(self.extra)
            .map(|below| node(&format!("{}.{below}", self.node)))
            .collect()
    }

    fn subcommand_nodes(&self) -> Vec<PermissionNode> {
        self.subcommands
            .iter()
            .map(|subcommand| node(&format!("{}.{subcommand}", self.node)))
            .collect()
    }

    fn is_subcommand(&self, held: &PermissionNode) -> bool {
        held.as_str()
            .strip_prefix(self.node)
            .and_then(|rest| rest.strip_prefix('.'))
            .is_some_and(|subcommand| self.subcommands.contains(&subcommand))
    }
}

fn node(text: &str) -> PermissionNode {
    PermissionNode::parse(text).expect("split command nodes leave room for their suffixes")
}

fn negated(granted: &PermissionNode) -> PermissionNode {
    node(&format!("-{}", granted.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(text: &str) -> PermissionSet {
        PermissionSet::parse(text).unwrap()
    }

    fn migrated(text: &str) -> GrantMigration {
        set(text).migrate_command_grants()
    }

    struct Case {
        stored: &'static str,
        /// `None` when the set stays as stored.
        migrated: Option<&'static str>,
    }

    const CASES: &[Case] = &[
        Case {
            stored: "command.quest",
            migrated: Some(
                "command.quest,command.quest.*,-command.quest.others,-command.quest.force",
            ),
        },
        Case {
            stored: "command.quest,command.quest.others",
            migrated: Some(
                "command.quest,command.quest.*,command.quest.others,-command.quest.force",
            ),
        },
        Case {
            stored: "command.quest,command.quest.others,command.quest.force",
            migrated: Some(
                "command.quest,command.quest.*,command.quest.others,command.quest.force",
            ),
        },
        Case {
            stored: "command.spawn,command.time",
            migrated: Some(
                "command.spawn,command.spawn.*,-command.spawn.others,command.time,command.time.*",
            ),
        },
        Case {
            stored: "command.gacha,command.questreport",
            migrated: Some(
                "command.gacha,command.gacha.*,command.questreport,command.questreport.*",
            ),
        },
        Case {
            stored: "admin.account.permissions",
            migrated: Some("admin.account.permissions,admin.account.permissions.*"),
        },
        Case {
            stored: "command.quest.*",
            migrated: Some("command.quest.others,command.quest.force"),
        },
        Case {
            stored: "command.quest.others,command.quest.*",
            migrated: Some("command.quest.others,command.quest.force"),
        },
        Case { stored: "command.quest.accept", migrated: Some("") },
        Case {
            stored: "command.quest.accept,command.quest.others,command.give",
            migrated: Some("command.quest.others,command.give"),
        },
        Case {
            stored: "command.quest.*,-command.quest.*",
            migrated: Some("-command.quest.others,-command.quest.force"),
        },
        Case {
            stored: "admin.account.permissions.*",
            migrated: Some(""),
        },
        Case {
            stored: "command.quest,command.quest.*,-command.quest",
            migrated: None,
        },
        Case {
            stored: "command.quest,-command.quest",
            migrated: None,
        },
        Case {
            stored: "command.*,-command.quest,command.quest.accept",
            migrated: None,
        },
        Case {
            stored: "command.*,command.quest",
            migrated: Some("command.*,command.quest,command.quest.*"),
        },
        Case {
            stored: "command.*,-command.quest.*",
            migrated: Some("command.*,-command.quest.others,-command.quest.force"),
        },
        Case {
            stored: "command.quest,-command.quest.*",
            migrated: Some(
                "command.quest,command.quest.*,-command.quest.others,-command.quest.force",
            ),
        },
        Case { stored: "", migrated: None },
        Case { stored: "*", migrated: None },
        Case { stored: "command.*", migrated: None },
        Case { stored: "command.give", migrated: None },
        Case {
            stored: "command.give,command.give.others",
            migrated: None,
        },
        Case { stored: "command.*,-command.quest", migrated: None },
        Case {
            stored: "command.*,-command.give.*",
            migrated: None,
        },
        Case {
            stored: "command.*,command.quest.*",
            migrated: None,
        },
        Case {
            stored: "command.kill,command.recharge",
            migrated: None,
        },
        Case {
            stored: "testing.widget.ignore_cd,admin.run",
            migrated: None,
        },
        Case {
            stored: "admin.proto.remap,admin.proto.schema",
            migrated: None,
        },
    ];

    #[test]
    fn stored_sets_migrate_as_the_table_says() {
        for case in CASES {
            let expected = match case.migrated {
                Some(text) => GrantMigration::Rewritten(set(text)),
                None => GrantMigration::Unchanged,
            };
            assert_eq!(migrated(case.stored), expected, "{:?}", case.stored);
        }
    }

    #[test]
    fn a_migrated_set_migrates_to_itself() {
        for case in CASES {
            let Some(text) = case.migrated else {
                continue;
            };
            assert_eq!(migrated(text), GrantMigration::Unchanged, "{text:?}");
        }
    }

    #[test]
    fn a_migrated_set_allows_the_old_nodes_it_allowed_before() {
        for case in CASES {
            let (before, after) = (set(case.stored), set(case.migrated.unwrap_or(case.stored)));
            for command in SPLIT_COMMANDS {
                for old in std::iter::once(node(command.node)).chain(command.nodes_below()) {
                    assert_eq!(
                        after.allows(&old),
                        before.allows(&old),
                        "{:?} on {}",
                        case.stored,
                        old.as_str()
                    );
                }
            }
        }
    }

    #[test]
    fn a_migrated_set_allows_each_subcommand_exactly_when_it_allowed_the_command() {
        for case in CASES {
            let (before, after) = (set(case.stored), set(case.migrated.unwrap_or(case.stored)));
            for command in SPLIT_COMMANDS {
                let allowed = before.allows(&node(command.node));
                for subcommand in command.subcommands {
                    let required = node(&format!("{}.{subcommand}", command.node));
                    assert_eq!(after.allows(&required), allowed, "{:?}", case.stored);
                }
            }
        }
    }

    #[test]
    fn a_rewrite_past_64_nodes_leaves_the_set_as_stored() {
        let mut nodes: Vec<String> = (0..62).map(|index| format!("node{index}")).collect();
        nodes.push("command.quest".to_owned());

        assert_eq!(migrated(&nodes.join(",")), GrantMigration::OverCap(66));
    }

    #[test]
    fn an_exact_node_warning_names_the_grant_that_adds_only_the_subcommands() {
        assert_eq!(
            set("command.give,command.quest").exact_command_warnings(),
            [
                "The node command.quest grants none of its subcommands. Add \
                 command.quest.*,-command.quest.others,-command.quest.force to grant them and \
                 nothing more."
            ]
        );
        assert_eq!(
            set("command.quest,command.quest.others,command.time").exact_command_warnings(),
            [
                "The node command.quest grants none of its subcommands. Add \
                 command.quest.*,-command.quest.force to grant them and nothing more.",
                "The node command.time grants none of its subcommands. Add command.time.* to \
                 grant them and nothing more."
            ]
        );
    }

    #[test]
    fn exact_nodes_warn_as_the_table_says() {
        let cases: &[(&str, &[&str])] = &[
            (
                "command.quest,command.spawn",
                &["command.quest", "command.spawn"],
            ),
            ("command.quest,-command.quest.accept", &["command.quest"]),
            ("command.quest,-command.quest.*", &[]),
            ("*,command.quest,-command.quest.*", &[]),
            ("command.quest,-command.quest", &[]),
            ("admin.account.permissions", &["admin.account.permissions"]),
            ("command.quest,command.quest.*", &[]),
            ("command.quest,command.quest.accept", &[]),
            ("command.*,command.quest", &[]),
            ("*,command.quest", &[]),
            ("command.give,-command.quest", &[]),
            ("command.quest.*", &[]),
            ("command.quest.accept", &[]),
            ("command.give,command.kill", &[]),
            ("", &[]),
        ];

        for (text, warned) in cases {
            let warnings = set(text).exact_command_warnings();
            let named: Vec<_> = warnings
                .iter()
                .filter_map(|warning| warning.strip_prefix("The node "))
                .filter_map(|rest| rest.split_once(' ').map(|(node, _)| node))
                .collect();
            assert_eq!(named, *warned, "{text:?}");
        }
    }

    #[test]
    fn split_commands_are_sorted_and_unique() {
        for pair in SPLIT_COMMANDS.windows(2) {
            assert!(pair[0].node < pair[1].node, "{}", pair[1].node);
        }
        for command in SPLIT_COMMANDS {
            for pair in command.subcommands.windows(2) {
                assert!(pair[0] < pair[1], "{} {}", command.node, pair[1]);
            }
        }
    }

    #[test]
    fn split_command_nodes_leave_room_for_every_suffix() {
        for command in SPLIT_COMMANDS {
            assert_ne!(command.node, "command.selector");
            for suffix in ["*", "others"].iter().chain(command.extra) {
                assert!(PermissionNode::parse(&format!("-{}.{suffix}", command.node)).is_ok());
            }
            for subcommand in command.subcommands {
                assert!(*subcommand != "others" && !command.extra.contains(subcommand));
                let text = format!("-{}.{subcommand}.others", command.node);
                assert!(PermissionNode::parse(&text).is_ok(), "{text}");
            }
        }
    }
}
