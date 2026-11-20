use open_shen_types::{PermissionNode, PermissionSet, Uid};

use super::{AdminError, Caller, admin_op};

/// The nodes of the admin methods that are not ops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdminNode {
    AccountCreate,
    AccountPermissions,
    AccountRead,
    PlayerFind,
    PlayerStatus,
    ServerList,
    Run,
}

impl AdminNode {
    pub const ALL: [Self; 7] = [
        Self::AccountCreate,
        Self::AccountPermissions,
        Self::AccountRead,
        Self::PlayerFind,
        Self::PlayerStatus,
        Self::ServerList,
        Self::Run,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AccountCreate => "admin.account.create",
            Self::AccountPermissions => "admin.account.permissions",
            Self::AccountRead => "admin.account.read",
            Self::PlayerFind => "admin.player.find",
            Self::PlayerStatus => "admin.player.status",
            Self::ServerList => "admin.server.list",
            Self::Run => "admin.run",
        }
    }

    pub fn node(self) -> PermissionNode {
        PermissionNode::parse(self.as_str()).expect("admin nodes are valid nodes")
    }
}

/// The node an op needs, shared with the game's commands; `None` for a custom op.
pub fn op_node(op: &admin_op::Op) -> Option<&'static str> {
    let node = match op {
        admin_op::Op::GrantItems(_) => "command.give",
        admin_op::Op::Teleport(_) => "command.tp",
        admin_op::Op::Spawn(_) => "command.spawn",
        admin_op::Op::SetProp(_) => "command.setprop",
        admin_op::Op::Quest(_) => "command.quest",
        admin_op::Op::Heal(_) => "command.heal",
        admin_op::Op::Kick(_) => "command.kick",
        admin_op::Op::OnlineCount(_) => "command.list",
        admin_op::Op::Announce(_) => "command.announce",
        admin_op::Op::SendMail(_) => "command.mail",
        admin_op::Op::Godmode(_) => "command.godmode",
        // The game checks the registered spec's node when it parses the line.
        admin_op::Op::Custom(_) => return None,
    };
    Some(node)
}

/// The node a flag of the op adds on top of the op's own: a forced quest accept's.
pub fn flag_node(op: &admin_op::Op) -> Option<&'static str> {
    match op {
        admin_op::Op::Quest(quest) if quest.force => Some("command.quest.force"),
        _ => None,
    }
}

/// The op's node, plus `<node>.others` when it acts on a uid other than the caller's own.
pub fn required_nodes(
    caller: &Caller,
    op: &admin_op::Op,
    target: Option<Uid>,
) -> Vec<PermissionNode> {
    let Some(node) = op_node(op) else {
        return Vec::new();
    };
    let own = matches!(caller, Caller::Player(uid) if Some(*uid) == target);
    let untargeted = matches!(op, admin_op::Op::OnlineCount(_) | admin_op::Op::Announce(_));
    let node = PermissionNode::parse(node).expect("op nodes are valid nodes");
    let mut nodes = vec![node.clone()];
    if target.is_some() && !own && !untargeted {
        let others = format!("{}.others", node.as_str());
        nodes.push(PermissionNode::parse(&others).expect("op nodes leave room for .others"));
    }
    if let Some(flag) = flag_node(op) {
        nodes.push(PermissionNode::parse(flag).expect("flag nodes are valid nodes"));
    }

    nodes
}

/// The grant guard: `held` covers both the set handed out and the set it replaces.
pub fn check_grant(
    held: &PermissionSet,
    granted: &PermissionSet,
    current: &PermissionSet,
) -> Result<(), AdminError> {
    let uncovered = granted
        .iter()
        .chain(current.iter())
        .find(|node| !held.covers(&single(node)));
    match uncovered {
        Some(node) => Err(AdminError::PermissionDenied(node.as_str().to_owned())),
        None => Ok(()),
    }
}

fn single(node: &PermissionNode) -> PermissionSet {
    let mut set = PermissionSet::empty();
    set.insert(node.clone())
        .expect("an empty set takes one node");
    set
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::admin::{
        AnnounceOp, CustomOp, GodmodeOp, GrantItemsOp, HealOp, KickOp, OnlineCountOp, QuestAction,
        QuestOp, SendMailOp, SetPropOp, SpawnOp, TeleportOp,
    };
    use crate::identity::ServerId;

    const OWN: Uid = Uid(100_000_001);
    const OTHER: Uid = Uid(100_000_002);

    fn set(text: &str) -> PermissionSet {
        PermissionSet::parse(text).unwrap()
    }

    fn texts(nodes: &[PermissionNode]) -> Vec<&str> {
        nodes.iter().map(PermissionNode::as_str).collect()
    }

    fn targeted_ops() -> Vec<(admin_op::Op, &'static str)> {
        vec![
            (
                admin_op::Op::GrantItems(GrantItemsOp::default()),
                "command.give",
            ),
            (admin_op::Op::Teleport(TeleportOp::default()), "command.tp"),
            (admin_op::Op::Spawn(SpawnOp::default()), "command.spawn"),
            (
                admin_op::Op::SetProp(SetPropOp::default()),
                "command.setprop",
            ),
            (admin_op::Op::Kick(KickOp::default()), "command.kick"),
            (
                admin_op::Op::SendMail(SendMailOp::default()),
                "command.mail",
            ),
            (
                admin_op::Op::Godmode(GodmodeOp::default()),
                "command.godmode",
            ),
            (admin_op::Op::Quest(QuestOp::default()), "command.quest"),
            (admin_op::Op::Heal(HealOp::default()), "command.heal"),
        ]
    }

    fn untargeted_ops() -> Vec<(admin_op::Op, &'static str)> {
        vec![
            (
                admin_op::Op::OnlineCount(OnlineCountOp::default()),
                "command.list",
            ),
            (
                admin_op::Op::Announce(AnnounceOp::default()),
                "command.announce",
            ),
        ]
    }

    fn holds_all(held: &PermissionSet, nodes: &[PermissionNode]) -> bool {
        nodes.iter().all(|node| held.allows(node))
    }

    #[test]
    fn each_op_needs_its_command_node() {
        for (op, node) in targeted_ops().into_iter().chain(untargeted_ops()) {
            assert_eq!(op_node(&op), Some(node), "{op:?}");
        }
        let custom = admin_op::Op::Custom(CustomOp::default());
        assert_eq!(op_node(&custom), None);
    }

    #[test]
    fn targeting_another_player_also_needs_the_others_node() {
        let player = Caller::Player(OWN);
        for (op, node) in targeted_ops() {
            let own = required_nodes(&player, &op, Some(OWN));
            let other = required_nodes(&player, &op, Some(OTHER));
            assert_eq!(texts(&own), [node]);
            assert_eq!(texts(&other), [node.to_owned(), format!("{node}.others")]);
        }
    }

    #[test]
    fn a_forced_quest_accept_also_needs_the_force_node() {
        let player = Caller::Player(OWN);
        let accept = |force| {
            admin_op::Op::Quest(QuestOp {
                action: QuestAction::ACCEPT,
                quest_id: 35501,
                force,
                ..QuestOp::default()
            })
        };

        assert_eq!(flag_node(&accept(false)), None);
        assert_eq!(flag_node(&accept(true)), Some("command.quest.force"));
        let own = required_nodes(&player, &accept(true), Some(OWN));
        let other = required_nodes(&player, &accept(true), Some(OTHER));
        assert_eq!(texts(&own), ["command.quest", "command.quest.force"]);
        assert_eq!(
            texts(&other),
            [
                "command.quest",
                "command.quest.others",
                "command.quest.force"
            ]
        );
    }

    #[test]
    fn a_token_caller_always_needs_the_others_node() {
        let token = Caller::Token("ops".to_owned());
        let console = Caller::Console {
            server: ServerId::new(1).unwrap(),
        };
        for caller in [token, console] {
            let give = admin_op::Op::GrantItems(GrantItemsOp::default());
            let nodes = required_nodes(&caller, &give, Some(OWN));
            assert_eq!(texts(&nodes), ["command.give", "command.give.others"]);
        }
    }

    #[test]
    fn an_untargeted_op_needs_only_its_node() {
        let token = Caller::Token("ops".to_owned());
        for (op, node) in untargeted_ops() {
            assert_eq!(texts(&required_nodes(&token, &op, None)), [node]);
            assert_eq!(texts(&required_nodes(&token, &op, Some(OTHER))), [node]);
        }
    }

    #[test]
    fn a_star_satisfies_every_op() {
        let token = Caller::Token("ops".to_owned());
        let all = PermissionSet::all();
        for (op, _) in targeted_ops().into_iter().chain(untargeted_ops()) {
            assert!(holds_all(&all, &required_nodes(&token, &op, Some(OTHER))));
        }
        assert!(AdminNode::ALL.iter().all(|node| all.allows(&node.node())));
    }

    #[test]
    fn a_denial_in_the_callers_set_refuses_that_op() {
        let held = set("command.*,-command.give.others");
        let player = Caller::Player(OWN);
        let give = admin_op::Op::GrantItems(GrantItemsOp::default());
        let tp = admin_op::Op::Teleport(TeleportOp::default());

        assert!(holds_all(&held, &required_nodes(&player, &give, Some(OWN))));
        assert!(!holds_all(
            &held,
            &required_nodes(&player, &give, Some(OTHER))
        ));
        assert!(holds_all(&held, &required_nodes(&player, &tp, Some(OTHER))));
    }

    #[test]
    fn a_star_minus_admin_set_refuses_every_admin_op() {
        let held = set("*,-admin.*");
        for node in AdminNode::ALL {
            assert!(!held.allows(&node.node()), "{node:?}");
        }
        let give = admin_op::Op::GrantItems(GrantItemsOp::default());
        let token = Caller::Token("ops".to_owned());
        assert!(holds_all(&held, &required_nodes(&token, &give, Some(OWN))));
    }

    #[test]
    fn the_guard_passes_a_set_the_caller_covers() {
        let held = set("command.*,admin.account.read");
        let granted = set("command.give,command.tp.others");
        assert_eq!(check_grant(&held, &granted, &set("command.heal")), Ok(()));
    }

    #[test]
    fn the_guard_refuses_a_node_the_caller_does_not_hold() {
        let held = set("command.give");
        let denied = check_grant(
            &held,
            &set("command.give,command.tp"),
            &PermissionSet::empty(),
        );
        assert_eq!(
            denied,
            Err(AdminError::PermissionDenied("command.tp".to_owned()))
        );
    }

    #[test]
    fn the_guard_refuses_a_subtree_the_caller_holds_only_partly() {
        let held = set("command.*,-command.give.others");
        let denied = check_grant(&held, &set("command.*"), &PermissionSet::empty());
        assert_eq!(
            denied,
            Err(AdminError::PermissionDenied("command.*".to_owned()))
        );
        let partly = check_grant(&set("command.give"), &set("command.*"), &set(""));
        assert_eq!(
            partly,
            Err(AdminError::PermissionDenied("command.*".to_owned()))
        );
    }

    #[test]
    fn the_guard_refuses_replacing_a_set_the_caller_does_not_cover() {
        let held = set("command.give");
        let denied = check_grant(&held, &PermissionSet::empty(), &set("admin.*"));
        assert_eq!(
            denied,
            Err(AdminError::PermissionDenied("admin.*".to_owned()))
        );
    }

    #[test]
    fn the_guard_lets_any_caller_add_denials() {
        let held = set("command.give");
        let granted = set("command.give,-command.give.others,-admin.*");
        assert_eq!(check_grant(&held, &granted, &set("-command.*")), Ok(()));
    }
}
