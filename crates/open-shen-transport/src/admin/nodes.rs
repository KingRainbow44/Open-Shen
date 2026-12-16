use open_shen_types::{PermissionNode, PermissionSet, Uid};

use super::{
    AdminError, Caller, ProtoOp, QuestAction, QuestOp, QuestStepState, SpawnKind, StandingChange,
    admin_op, clock_op,
};

/// The nodes of the admin methods that are not ops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdminNode {
    AccountCreate,
    AccountPermissions,
    AccountRead,
    AccountBan,
    AccountDelete,
    PlayerFind,
    PlayerStatus,
    PlayerExport,
    PlayerImport,
    PlayerBan,
    PlayerDelete,
    ServerList,
    RegionMaintenance,
    AuditRead,
    MailGlobal,
    ActivityCalendar,
    OfflineOpRead,
    OfflineOpReplay,
    OfflineOpDiscard,
    ProtoRemap,
    ProtoSchema,
    ApiKeyCreate,
    ApiKeyRead,
    ApiKeyRevoke,
    PluginList,
    PluginEnable,
    PluginDisable,
    PluginReload,
    PluginSend,
    Run,
}

impl AdminNode {
    pub const ALL: [Self; 30] = [
        Self::AccountCreate,
        Self::AccountPermissions,
        Self::AccountRead,
        Self::AccountBan,
        Self::AccountDelete,
        Self::PlayerFind,
        Self::PlayerStatus,
        Self::PlayerExport,
        Self::PlayerImport,
        Self::PlayerBan,
        Self::PlayerDelete,
        Self::ServerList,
        Self::RegionMaintenance,
        Self::AuditRead,
        Self::MailGlobal,
        Self::ActivityCalendar,
        Self::OfflineOpRead,
        Self::OfflineOpReplay,
        Self::OfflineOpDiscard,
        Self::ProtoRemap,
        Self::ProtoSchema,
        Self::ApiKeyCreate,
        Self::ApiKeyRead,
        Self::ApiKeyRevoke,
        Self::PluginList,
        Self::PluginEnable,
        Self::PluginDisable,
        Self::PluginReload,
        Self::PluginSend,
        Self::Run,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AccountCreate => "admin.account.create",
            Self::AccountPermissions => "admin.account.permissions",
            Self::AccountRead => "admin.account.read",
            Self::AccountBan => "admin.account.ban",
            Self::AccountDelete => "admin.account.delete",
            Self::PlayerFind => "admin.player.find",
            Self::PlayerStatus => "admin.player.status",
            Self::PlayerExport => "admin.player.export",
            Self::PlayerImport => "admin.player.import",
            Self::PlayerBan => "admin.player.ban",
            Self::PlayerDelete => "admin.player.delete",
            Self::ServerList => "admin.server.list",
            Self::RegionMaintenance => "admin.region.maintenance",
            Self::AuditRead => "admin.audit.read",
            Self::MailGlobal => "admin.mail.global",
            Self::ActivityCalendar => "admin.activity.calendar",
            Self::OfflineOpRead => "admin.offline_op.read",
            Self::OfflineOpReplay => "admin.offline_op.replay",
            Self::OfflineOpDiscard => "admin.offline_op.discard",
            Self::ProtoRemap => "admin.proto.remap",
            Self::ProtoSchema => "admin.proto.schema",
            Self::ApiKeyCreate => "admin.api_key.create",
            Self::ApiKeyRead => "admin.api_key.read",
            Self::ApiKeyRevoke => "admin.api_key.revoke",
            Self::PluginList => "admin.plugins.list",
            Self::PluginEnable => "admin.plugins.enable",
            Self::PluginDisable => "admin.plugins.disable",
            Self::PluginReload => "admin.plugins.reload",
            Self::PluginSend => "admin.plugins.send",
            Self::Run => "admin.run",
        }
    }

    pub fn node(self) -> PermissionNode {
        PermissionNode::parse(self.as_str()).expect("admin nodes are valid nodes")
    }

    /// An unban needs the ban node, a reactivation the delete node.
    pub const fn account_standing(change: StandingChange) -> Self {
        match change {
            StandingChange::Unban => Self::AccountBan,
            StandingChange::Delete | StandingChange::Reactivate => Self::AccountDelete,
        }
    }

    pub const fn uid_standing(change: StandingChange) -> Self {
        match change {
            StandingChange::Unban => Self::PlayerBan,
            StandingChange::Delete | StandingChange::Reactivate => Self::PlayerDelete,
        }
    }

    pub const fn proto(op: &ProtoOp) -> Self {
        match op {
            ProtoOp::Remap(_) | ProtoOp::ClearRemaps(_) => Self::ProtoRemap,
            ProtoOp::LoadSchema(_) => Self::ProtoSchema,
        }
    }
}

/// The node an op needs, its subcommand's where it has one, shared with the game's commands.
///
/// `None` for a custom op and the world-members read.
pub fn op_node(op: &admin_op::Op) -> Option<&'static str> {
    let node = match op {
        admin_op::Op::GrantArtifact(_) => "command.artifact.give",
        admin_op::Op::Spawn(spawn) => match spawn.kind {
            SpawnKind::MONSTER => "command.spawn.monster",
            SpawnKind::GADGET => "command.spawn.gadget",
            _ => "command.spawn",
        },
        admin_op::Op::Quest(quest) => match quest.action {
            QuestAction::ACCEPT => "command.quest.accept",
            QuestAction::FINISH => "command.quest.finish",
            QuestAction::CLEAR => "command.quest.clear",
            QuestAction::FINISH_PARENT => "command.quest.finish_parent",
            QuestAction::FAIL => "command.quest.fail",
            QuestAction::ROLLBACK => "command.quest.rollback",
            QuestAction::VAR => "command.quest.var",
            QuestAction::GLOBAL => "command.quest.global",
            QuestAction::STATE => "command.quest.state",
            QuestAction::CONTENT => "command.quest.content",
            _ => "command.quest",
        },
        admin_op::Op::Clock(clock) => match clock.change {
            Some(clock_op::Change::SetUnixMs(_)) => "command.time.set",
            Some(clock_op::Change::ShiftMs(_)) => "command.time.shift",
            Some(clock_op::Change::Reset(_)) => "command.time.reset",
            None => "command.time",
        },
        admin_op::Op::QuestReport(_) => "command.questreport.live",
        other => command_node(other)?,
    };

    Some(node)
}

/// The command an op belongs to, whose node `.others` hangs off.
fn command_node(op: &admin_op::Op) -> Option<&'static str> {
    let node = match op {
        admin_op::Op::GrantArtifact(_) => "command.artifact",
        admin_op::Op::GrantItems(_) => "command.give",
        admin_op::Op::Teleport(_) | admin_op::Op::TeleportToPlayer(_) => "command.tp",
        admin_op::Op::Spawn(_) => "command.spawn",
        admin_op::Op::SetProp(_) => "command.setprop",
        admin_op::Op::Quest(_) => "command.quest",
        admin_op::Op::Heal(_) => "command.heal",
        admin_op::Op::Kick(_) => "command.kick",
        admin_op::Op::OnlineCount(_) => "command.list",
        admin_op::Op::Announce(_) => "command.announce",
        admin_op::Op::SendMail(_) => "command.mail",
        admin_op::Op::Godmode(_) => "command.godmode",
        admin_op::Op::UnlockMap(_) => "command.unlockmap",
        admin_op::Op::GrantProduct(_) => "command.recharge",
        admin_op::Op::QuestReport(_) => "command.questreport",
        admin_op::Op::AuditResult(_) => "admin.player.audit",
        admin_op::Op::ChargeBack(_) => "admin.player.chargeback",
        admin_op::Op::AvatarRenameAuditResult(_) => "admin.player.audit",
        admin_op::Op::ResetAvatarRename(_) => "admin.player.rename",
        admin_op::Op::Clock(_) => "command.time",
        // The game checks the registered command's nodes when it parses the line.
        admin_op::Op::Custom(_) => return None,
        // A read for `@w`; the dispatcher checks the selector once it knows who it reached.
        admin_op::Op::WorldMembers(_) => return None,
    };

    Some(node)
}

/// The node a flag of the op adds on top of the op's own: a forced quest accept's.
pub fn flag_node(op: &admin_op::Op) -> Option<&'static str> {
    match op {
        admin_op::Op::Quest(quest) if quest.force || skips_gate(quest) => {
            Some("command.quest.force")
        }
        _ => None,
    }
}

/// Every `quest state` but `unstarted` accepts past the gate, as a forced accept does.
fn skips_gate(quest: &QuestOp) -> bool {
    quest.action == QuestAction::STATE && quest.state != QuestStepState::UNSTARTED
}

/// The op's node, plus its command's `.others` for a `command.*` op acting on another uid.
///
/// A teleport to a player names a second uid, which counts the same as the target.
pub fn required_nodes(
    caller: &Caller,
    op: &admin_op::Op,
    target: Option<Uid>,
) -> Vec<PermissionNode> {
    let (Some(node), Some(command)) = (op_node(op), command_node(op)) else {
        return Vec::new();
    };

    let is_caller = |uid: Uid| matches!(caller, Caller::Player(caller) if *caller == uid);
    let destination = match op {
        admin_op::Op::TeleportToPlayer(teleport) => Some(Uid(teleport.to_uid)),
        _ => None,
    };
    let own = target.is_some_and(is_caller) && destination.is_none_or(is_caller);

    let untargeted = matches!(
        op,
        admin_op::Op::OnlineCount(_)
            | admin_op::Op::Announce(_)
            | admin_op::Op::QuestReport(_)
            | admin_op::Op::Clock(_)
    );
    let node = PermissionNode::parse(node).expect("op nodes are valid nodes");

    let mut nodes = vec![node];
    if command.starts_with("command.") && target.is_some() && !own && !untargeted {
        let others = format!("{command}.others");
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
    match held.uncovered(granted).or_else(|| held.uncovered(current)) {
        Some(node) => Err(AdminError::PermissionDenied(node.as_str().to_owned())),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::address::identity::ServerId;
    use crate::admin::{
        AnnounceOp, ClockOp, CustomOp, GodmodeOp, GrantItemsOp, GrantProductOp, HealOp, KickOp,
        OnlineCountOp, QuestOp, QuestReportOp, SendMailOp, SetPropOp, SpawnOp, TeleportOp,
        TeleportToPlayerOp, UnlockMapOp, WorldMembersOp,
    };
    use crate::proto::{
        AuditResult, AvatarRenameAuditResult, ChargeBack, ProtoClearRemapsReq, ProtoLoadSchemaReq,
        ProtoRemapReq, ResetAvatarRename,
    };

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
            (
                admin_op::Op::UnlockMap(UnlockMapOp::default()),
                "command.unlockmap",
            ),
            (
                admin_op::Op::GrantProduct(GrantProductOp::default()),
                "command.recharge",
            ),
        ]
    }

    fn offline_ops() -> Vec<(admin_op::Op, &'static str)> {
        vec![
            (
                admin_op::Op::AuditResult(AuditResult::default()),
                "admin.player.audit",
            ),
            (
                admin_op::Op::ChargeBack(ChargeBack::default()),
                "admin.player.chargeback",
            ),
            (
                admin_op::Op::AvatarRenameAuditResult(AvatarRenameAuditResult::default()),
                "admin.player.audit",
            ),
            (
                admin_op::Op::ResetAvatarRename(ResetAvatarRename::default()),
                "admin.player.rename",
            ),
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
            (
                admin_op::Op::QuestReport(QuestReportOp::default()),
                "command.questreport.live",
            ),
            (admin_op::Op::Clock(ClockOp::default()), "command.time"),
        ]
    }

    fn holds_all(held: &PermissionSet, nodes: &[PermissionNode]) -> bool {
        nodes.iter().all(|node| held.allows(node))
    }

    #[test]
    fn each_op_needs_its_command_node() {
        let ops = targeted_ops().into_iter().chain(untargeted_ops());
        for (op, node) in ops.chain(offline_ops()) {
            assert_eq!(op_node(&op), Some(node), "{op:?}");
        }

        let custom = admin_op::Op::Custom(CustomOp::default());
        assert_eq!(op_node(&custom), None);
    }

    #[test]
    fn the_world_members_read_needs_no_node_so_at_w_alone_reaches_the_caller() {
        let members = admin_op::Op::WorldMembers(WorldMembersOp::default());

        assert!(required_nodes(&Caller::Player(OWN), &members, Some(OWN)).is_empty());
        assert!(required_nodes(&Caller::Player(OWN), &members, Some(OTHER)).is_empty());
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
    fn a_teleport_to_another_player_needs_the_others_node_even_when_moving_oneself() {
        let player = Caller::Player(OWN);
        let to = |uid: Uid| {
            admin_op::Op::TeleportToPlayer(TeleportToPlayerOp {
                to_uid: uid.0,
                ..TeleportToPlayerOp::default()
            })
        };

        assert_eq!(op_node(&to(OTHER)), Some("command.tp"));
        assert_eq!(
            texts(&required_nodes(&player, &to(OWN), Some(OWN))),
            ["command.tp"]
        );
        for (to_uid, target) in [(OTHER, OWN), (OWN, OTHER)] {
            assert_eq!(
                texts(&required_nodes(&player, &to(to_uid), Some(target))),
                ["command.tp", "command.tp.others"]
            );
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
        let state = |state| {
            admin_op::Op::Quest(QuestOp {
                action: QuestAction::STATE,
                quest_id: 35501,
                state,
                ..QuestOp::default()
            })
        };
        assert_eq!(flag_node(&state(QuestStepState::UNSTARTED)), None);
        for to in [
            QuestStepState::RUNNING,
            QuestStepState::FINISHED,
            QuestStepState::FAILED,
        ] {
            assert_eq!(flag_node(&state(to)), Some("command.quest.force"));
        }
        let own = required_nodes(&player, &accept(true), Some(OWN));
        let other = required_nodes(&player, &accept(true), Some(OTHER));
        assert_eq!(texts(&own), ["command.quest.accept", "command.quest.force"]);
        assert_eq!(
            texts(&other),
            [
                "command.quest.accept",
                "command.quest.others",
                "command.quest.force"
            ]
        );
    }

    #[test]
    fn an_artifact_grant_requires_its_own_node_and_the_others_node_for_another_player() {
        let op = admin_op::Op::GrantArtifact(crate::admin::GrantArtifactOp::default());
        let player = Caller::Player(OWN);

        assert_eq!(
            texts(&required_nodes(&player, &op, Some(OWN))),
            ["command.artifact.give"]
        );
        assert_eq!(
            texts(&required_nodes(&player, &op, Some(OTHER))),
            ["command.artifact.give", "command.artifact.others"]
        );
    }

    #[test]
    fn an_op_with_a_subcommand_needs_its_node_and_the_commands_others() {
        let quest = |action| QuestOp { action, ..QuestOp::default() };
        let spawn = |kind| SpawnOp { kind, ..SpawnOp::default() };
        let clock = |change| ClockOp { change: Some(change), ..ClockOp::default() };
        let cases = [
            (
                admin_op::Op::Quest(quest(QuestAction::ACCEPT)),
                "command.quest.accept",
            ),
            (
                admin_op::Op::Quest(quest(QuestAction::FINISH)),
                "command.quest.finish",
            ),
            (
                admin_op::Op::Quest(quest(QuestAction::CLEAR)),
                "command.quest.clear",
            ),
            (
                admin_op::Op::Quest(quest(QuestAction::FINISH_PARENT)),
                "command.quest.finish_parent",
            ),
            (
                admin_op::Op::Quest(quest(QuestAction::FAIL)),
                "command.quest.fail",
            ),
            (
                admin_op::Op::Quest(quest(QuestAction::ROLLBACK)),
                "command.quest.rollback",
            ),
            (
                admin_op::Op::Quest(quest(QuestAction::VAR)),
                "command.quest.var",
            ),
            (
                admin_op::Op::Quest(quest(QuestAction::GLOBAL)),
                "command.quest.global",
            ),
            (
                admin_op::Op::Quest(quest(QuestAction::STATE)),
                "command.quest.state",
            ),
            (
                admin_op::Op::Quest(quest(QuestAction::CONTENT)),
                "command.quest.content",
            ),
            (
                admin_op::Op::Spawn(spawn(SpawnKind::MONSTER)),
                "command.spawn.monster",
            ),
            (
                admin_op::Op::Spawn(spawn(SpawnKind::GADGET)),
                "command.spawn.gadget",
            ),
            (
                admin_op::Op::Clock(clock(clock_op::Change::SetUnixMs(0))),
                "command.time.set",
            ),
            (
                admin_op::Op::Clock(clock(clock_op::Change::ShiftMs(0))),
                "command.time.shift",
            ),
            (
                admin_op::Op::Clock(clock(clock_op::Change::Reset(true))),
                "command.time.reset",
            ),
        ];
        let player = Caller::Player(OWN);
        for (op, node) in cases {
            assert_eq!(op_node(&op), Some(node), "{op:?}");
        }

        let monster = admin_op::Op::Spawn(spawn(SpawnKind::MONSTER));
        assert_eq!(
            texts(&required_nodes(&player, &monster, Some(OTHER))),
            ["command.spawn.monster", "command.spawn.others"]
        );
    }

    #[test]
    fn a_migrated_exact_grant_still_runs_each_subcommand_op() {
        let held = set("command.quest,command.quest.*,-command.quest.others,-command.quest.force");
        let player = Caller::Player(OWN);
        let finish =
            admin_op::Op::Quest(QuestOp { action: QuestAction::FINISH, ..QuestOp::default() });

        assert!(holds_all(
            &held,
            &required_nodes(&player, &finish, Some(OWN))
        ));
        assert!(!holds_all(
            &held,
            &required_nodes(&player, &finish, Some(OTHER))
        ));
    }

    #[test]
    fn a_token_caller_always_needs_the_others_node() {
        let token = Caller::Token("ops".to_owned());
        let console = Caller::Console { server: ServerId::new(1).unwrap() };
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
        let ops = targeted_ops().into_iter().chain(untargeted_ops());
        for (op, _) in ops.chain(offline_ops()) {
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
    fn offline_ops_need_their_admin_nodes_without_others() {
        let callers = [Caller::Token("ops".to_owned()), Caller::Player(OWN)];
        for caller in callers {
            for (op, node) in offline_ops() {
                assert_eq!(texts(&required_nodes(&caller, &op, Some(OTHER))), [node]);
                assert_eq!(texts(&required_nodes(&caller, &op, Some(OWN))), [node]);
            }
        }
    }

    #[test]
    fn each_ban_and_delete_op_needs_its_admin_node() {
        let cases = [
            (
                StandingChange::Unban,
                "admin.account.ban",
                "admin.player.ban",
            ),
            (
                StandingChange::Delete,
                "admin.account.delete",
                "admin.player.delete",
            ),
            (
                StandingChange::Reactivate,
                "admin.account.delete",
                "admin.player.delete",
            ),
        ];
        for (change, account, uid) in cases {
            assert_eq!(AdminNode::account_standing(change).as_str(), account);
            assert_eq!(AdminNode::uid_standing(change).as_str(), uid);
        }

        assert_eq!(AdminNode::AccountBan.as_str(), "admin.account.ban");
        assert_eq!(AdminNode::PlayerBan.as_str(), "admin.player.ban");
    }

    #[test]
    fn each_dead_letter_command_needs_its_own_node() {
        let nodes = [
            AdminNode::OfflineOpRead,
            AdminNode::OfflineOpReplay,
            AdminNode::OfflineOpDiscard,
        ];
        assert_eq!(
            nodes.map(AdminNode::as_str),
            [
                "admin.offline_op.read",
                "admin.offline_op.replay",
                "admin.offline_op.discard"
            ]
        );
    }

    #[test]
    fn each_api_key_call_needs_its_own_node() {
        let nodes = [
            AdminNode::ApiKeyCreate,
            AdminNode::ApiKeyRead,
            AdminNode::ApiKeyRevoke,
        ];
        assert_eq!(
            nodes.map(AdminNode::as_str),
            [
                "admin.api_key.create",
                "admin.api_key.read",
                "admin.api_key.revoke"
            ]
        );
    }

    #[test]
    fn proto_remap_and_schema_load_need_separate_nodes() {
        let remap = ProtoOp::Remap(ProtoRemapReq::default());
        let clear = ProtoOp::ClearRemaps(ProtoClearRemapsReq::default());
        let load = ProtoOp::LoadSchema(ProtoLoadSchemaReq::default());

        assert_eq!(AdminNode::proto(&remap).as_str(), "admin.proto.remap");
        assert_eq!(AdminNode::proto(&clear).as_str(), "admin.proto.remap");
        assert_eq!(AdminNode::proto(&load).as_str(), "admin.proto.schema");
    }

    #[test]
    fn a_star_minus_admin_set_refuses_every_admin_op() {
        let held = set("*,-admin.*");
        for node in AdminNode::ALL {
            assert!(!held.allows(&node.node()), "{node:?}");
        }

        let token = Caller::Token("ops".to_owned());
        for (op, _) in offline_ops() {
            assert!(!holds_all(&held, &required_nodes(&token, &op, Some(OWN))));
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
    fn a_delegated_admin_edits_an_account_whose_migrated_set_carries_their_denial() {
        let held =
            set("admin.account.permissions,command.quest,command.quest.*,-command.quest.others");
        let current =
            set("command.quest,command.quest.*,-command.quest.others,-command.quest.force");
        assert_eq!(
            check_grant(&held, &PermissionSet::empty(), &current),
            Ok(())
        );
    }

    #[test]
    fn the_guard_refuses_a_wildcard_without_the_holders_denial() {
        let held = set("command.quest,command.quest.*,-command.quest.others");
        let denied = check_grant(&held, &set("command.quest.*"), &PermissionSet::empty());
        assert_eq!(
            denied,
            Err(AdminError::PermissionDenied("command.quest.*".to_owned()))
        );
    }

    #[test]
    fn the_guard_passes_a_copy_of_the_holders_own_set() {
        let held = set("command.*,-command.give.others,-command.quest.force");
        assert_eq!(check_grant(&held, &held, &held), Ok(()));
    }

    #[test]
    fn the_guard_lets_any_caller_add_denials() {
        let held = set("command.give");
        let granted = set("command.give,-command.give.others,-admin.*");
        assert_eq!(check_grant(&held, &granted, &set("-command.*")), Ok(()));
    }
}
