//! The WIT `admin-op` as the admin catalogue's op, and the capability each kind needs.

use open_shen_transport::admin::{
    AdminError, AdminOp, AdminOutcome, AdminRequest, AnnounceOp, Caller, GodmodeOp, GrantItemsOp,
    GrantProductOp, HealOp, KickOp, ProductKind, QuestAction, QuestContentList, QuestOp,
    QuestStepState, SendMailOp, SetPropOp, SpawnKind, SpawnOp, TeleportOp, TeleportToPlayerOp,
    UnlockMapCategory, UnlockMapOp, admin_op, op_name, required_nodes,
};
use open_shen_types::{ItemCount, ItemId, PermissionSet, Uid};

use crate::wit::game::{self as wit, OpError, OpRejection};
use crate::wit::types::ItemCount as WitItemCount;

/// Item lines one grant or mail may carry.
pub(crate) const MAX_ITEM_LINES: usize = 256;

/// A routed kick or mail touches only its player; an announce or a player teleport reach further.
pub fn stays_with_player(op: &AdminOp) -> bool {
    matches!(
        op.op,
        Some(admin_op::Op::Kick(_) | admin_op::Op::SendMail(_))
    )
}

/// The router's request for plugin `plugin`'s `op` on `uid`, granted only the op's own nodes.
pub fn routed_request(plugin: &str, uid: Uid, op: AdminOp) -> AdminRequest {
    let caller = Caller::Plugin(plugin.to_owned());
    let mut grants = PermissionSet::empty();
    for node in op
        .op
        .iter()
        .flat_map(|kind| required_nodes(&caller, kind, Some(uid)))
    {
        let _ = grants.insert(node);
    }

    AdminRequest {
        caller,
        region: None,
        target: Some(uid),
        server: None,
        op,
        line: None,
        language: None,
        grants: Some(grants),
    }
}

/// The router's answer as `run-op`'s reply: the reply's plain lines, or the error's kind.
pub fn op_answer(ran: Result<AdminOutcome, AdminError>) -> Result<Vec<String>, OpError> {
    let ran = ran.map_err(op_error)?;

    Ok(ran
        .reply()
        .lines
        .iter()
        .map(|line| line.to_plain())
        .collect())
}

/// The admin error as `run-op`'s error, keeping its kind.
pub fn op_error(error: AdminError) -> OpError {
    match error {
        AdminError::PermissionDenied(node) => OpError::Denied(node),
        AdminError::PlayerOffline(_) => OpError::PlayerOffline,
        AdminError::NotFound(_) => OpError::NotFound,
        AdminError::BadArgument(text) | AdminError::UnknownCommand(text) => {
            OpError::BadArgument(text)
        }
        AdminError::Rejected(retcode) => {
            OpError::Rejected(OpRejection { retcode: retcode.0, message: error.to_string() })
        }
        AdminError::Timeout(_) => OpError::Timeout,
        AdminError::NotHere
        | AdminError::WrongServer
        | AdminError::Unavailable(_)
        | AdminError::Internal(_) => OpError::Unavailable(error.to_string()),
    }
}

/// `game.write.` and the op's name in audit rows: `game.write.grant_items`.
pub(crate) fn write_node(op: &AdminOp) -> String {
    format!("game.write.{}", op_name(op.op.as_ref()))
}

pub(crate) fn admin_op(op: wit::AdminOp) -> AdminOp {
    let op = match op {
        wit::AdminOp::GrantItems(items) => admin_op::Op::GrantItems(GrantItemsOp {
            items: items
                .into_iter()
                .map(|line| item_line(line).into())
                .collect(),
            ..GrantItemsOp::default()
        }),
        wit::AdminOp::Teleport(teleport) => admin_op::Op::Teleport(teleport_of(teleport)),
        wit::AdminOp::TeleportToPlayer(to_uid) => {
            admin_op::Op::TeleportToPlayer(TeleportToPlayerOp {
                to_uid,
                ..TeleportToPlayerOp::default()
            })
        }
        wit::AdminOp::Spawn(spawn) => admin_op::Op::Spawn(spawn_of(spawn)),
        wit::AdminOp::SetProp(set) => admin_op::Op::SetProp(SetPropOp {
            prop: set.prop,
            value: set.value,
            ..SetPropOp::default()
        }),
        wit::AdminOp::Quest(quest) => admin_op::Op::Quest(quest_of(quest)),
        wit::AdminOp::Heal => admin_op::Op::Heal(HealOp::default()),
        wit::AdminOp::Kick => admin_op::Op::Kick(KickOp::default()),
        wit::AdminOp::Announce(announce) => admin_op::Op::Announce(AnnounceOp {
            text: announce.text,
            seconds: announce.seconds,
            ..AnnounceOp::default()
        }),
        wit::AdminOp::SendMail(mail) => admin_op::Op::SendMail(SendMailOp {
            title: mail.title,
            content: mail.content,
            sender: mail.sender,
            items: mail
                .items
                .into_iter()
                .map(|line| item_line(line).into())
                .collect(),
            expire_days: mail.expire_days,
            item_limit_type: mail.item_limit_type,
            ..SendMailOp::default()
        }),
        wit::AdminOp::GrantProduct(product) => admin_op::Op::GrantProduct(GrantProductOp {
            kind: product_kind(product.kind),
            config_id: product.config_id,
            ..GrantProductOp::default()
        }),
        wit::AdminOp::UnlockMap(category) => admin_op::Op::UnlockMap(UnlockMapOp {
            category: map_category(category),
            ..UnlockMapOp::default()
        }),
        wit::AdminOp::Godmode(on) => {
            admin_op::Op::Godmode(GodmodeOp { on, ..GodmodeOp::default() })
        }
    };

    AdminOp { op: Some(op), ..AdminOp::default() }
}

pub(crate) fn item_lines(op: &wit::AdminOp) -> usize {
    match op {
        wit::AdminOp::GrantItems(items) => items.len(),
        wit::AdminOp::SendMail(mail) => mail.items.len(),
        _ => 0,
    }
}

fn item_line(line: WitItemCount) -> ItemCount {
    ItemCount { item: ItemId(line.item), count: line.count }
}

fn teleport_of(teleport: wit::TeleportOp) -> TeleportOp {
    let (pos, born) = match teleport.dest {
        wit::TeleportDest::Position(pos) => ([pos.x, pos.y, pos.z], false),
        wit::TeleportDest::Born => ([0.0; 3], true),
    };
    let [x, y, z] = pos;

    TeleportOp {
        scene_id: teleport.scene_id,
        x,
        y,
        z,
        born,
        ..TeleportOp::default()
    }
}

fn spawn_of(spawn: wit::SpawnOp) -> SpawnOp {
    let kind = match spawn.kind {
        wit::SpawnKind::Monster => SpawnKind::MONSTER,
        wit::SpawnKind::Gadget => SpawnKind::GADGET,
    };

    SpawnOp {
        kind,
        id: spawn.id,
        count: spawn.count,
        level: spawn.level,
        affixes: spawn.affixes,
        ahead_m: spawn.ahead_m,
        ..SpawnOp::default()
    }
}

fn quest_of(quest: wit::QuestOp) -> QuestOp {
    QuestOp {
        action: quest_action(quest.action),
        quest_id: quest.quest_id,
        force: quest.force,
        index: quest.index,
        value: quest.value,
        state: quest.state.map_or(QuestStepState::NONE, step_state),
        list: quest
            .content_list
            .map_or(QuestContentList::NONE, content_list),
        ..QuestOp::default()
    }
}

fn quest_action(action: wit::QuestAction) -> QuestAction {
    match action {
        wit::QuestAction::Accept => QuestAction::ACCEPT,
        wit::QuestAction::Finish => QuestAction::FINISH,
        wit::QuestAction::Clear => QuestAction::CLEAR,
        wit::QuestAction::FinishParent => QuestAction::FINISH_PARENT,
        wit::QuestAction::Fail => QuestAction::FAIL,
        wit::QuestAction::Rollback => QuestAction::ROLLBACK,
        wit::QuestAction::Var => QuestAction::VAR,
        wit::QuestAction::Global => QuestAction::GLOBAL,
        wit::QuestAction::State => QuestAction::STATE,
        wit::QuestAction::Content => QuestAction::CONTENT,
    }
}

fn step_state(state: wit::QuestStepState) -> QuestStepState {
    match state {
        wit::QuestStepState::Unstarted => QuestStepState::UNSTARTED,
        wit::QuestStepState::Running => QuestStepState::RUNNING,
        wit::QuestStepState::Finished => QuestStepState::FINISHED,
        wit::QuestStepState::Failed => QuestStepState::FAILED,
    }
}

fn content_list(list: wit::QuestContentList) -> QuestContentList {
    match list {
        wit::QuestContentList::Finish => QuestContentList::FINISH,
        wit::QuestContentList::Fail => QuestContentList::FAIL,
    }
}

fn product_kind(kind: wit::ProductKind) -> ProductKind {
    match kind {
        wit::ProductKind::Mcoin => ProductKind::MCOIN,
        wit::ProductKind::Card => ProductKind::CARD,
        wit::ProductKind::BattlePass => ProductKind::BATTLE_PASS,
    }
}

fn map_category(category: wit::UnlockMapCategory) -> UnlockMapCategory {
    match category {
        wit::UnlockMapCategory::All => UnlockMapCategory::ALL,
        wit::UnlockMapCategory::Waypoints => UnlockMapCategory::WAYPOINTS,
        wit::UnlockMapCategory::Statues => UnlockMapCategory::STATUES,
        wit::UnlockMapCategory::Domains => UnlockMapCategory::DOMAINS,
        wit::UnlockMapCategory::World => UnlockMapCategory::WORLD,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::Retcode;

    use super::*;
    use crate::wit::types::Vec3;

    fn mapped(op: wit::AdminOp) -> admin_op::Op {
        admin_op(op).op.expect("every kind maps to an op")
    }

    #[test]
    fn router_errors_keep_their_kind_for_the_plugin() {
        let denied = op_error(AdminError::PermissionDenied("command.give".into()));
        let offline = op_error(AdminError::PlayerOffline(Uid(10_001)));
        let rejected = op_error(AdminError::Rejected(Retcode::FAIL));
        let timeout = op_error(AdminError::Timeout("command".into()));
        let not_here = op_error(AdminError::NotHere);

        assert!(matches!(denied, OpError::Denied(node) if node == "command.give"));
        assert!(matches!(offline, OpError::PlayerOffline));
        assert!(matches!(
            rejected,
            OpError::Rejected(OpRejection { retcode: -1, .. })
        ));
        assert!(matches!(timeout, OpError::Timeout));
        assert!(matches!(not_here, OpError::Unavailable(_)));
    }

    #[test]
    fn a_grant_keeps_each_item_and_count() {
        let grant = wit::AdminOp::GrantItems(vec![
            WitItemCount { item: 202, count: 5 },
            WitItemCount { item: 104_003, count: 1 },
        ]);

        let admin_op::Op::GrantItems(grant) = mapped(grant) else {
            panic!("not a grant");
        };
        let items: Vec<(u32, u32)> = grant
            .items
            .iter()
            .map(|line| (line.item, line.count))
            .collect();
        assert_eq!(items, [(202, 5), (104_003, 1)]);
    }

    #[test]
    fn a_teleport_to_the_born_point_reads_no_position() {
        let born = wit::TeleportOp { scene_id: 3, dest: wit::TeleportDest::Born };
        let pos = Vec3 { x: 1.0, y: 2.0, z: 3.0 };
        let placed = wit::TeleportOp {
            scene_id: 0,
            dest: wit::TeleportDest::Position(pos),
        };

        let admin_op::Op::Teleport(born) = mapped(wit::AdminOp::Teleport(born)) else {
            panic!("not a teleport");
        };
        let admin_op::Op::Teleport(placed) = mapped(wit::AdminOp::Teleport(placed)) else {
            panic!("not a teleport");
        };
        assert!(born.born);
        assert_eq!(born.scene_id, 3);
        assert!(!placed.born);
        assert_eq!((placed.x, placed.y, placed.z), (1.0, 2.0, 3.0));
    }

    #[test]
    fn a_quest_op_without_a_state_or_list_sends_none() {
        let quest = wit::QuestOp {
            action: wit::QuestAction::FinishParent,
            quest_id: 351,
            force: true,
            index: 0,
            value: 0,
            state: None,
            content_list: None,
        };

        let admin_op::Op::Quest(quest) = mapped(wit::AdminOp::Quest(quest)) else {
            panic!("not a quest op");
        };
        assert_eq!(quest.action, QuestAction::FINISH_PARENT);
        assert_eq!((quest.quest_id, quest.force), (351, true));
        assert_eq!(quest.state, QuestStepState::NONE);
        assert_eq!(quest.list, QuestContentList::NONE);
    }

    #[test]
    fn a_spawn_keeps_its_kind_and_affixes() {
        let spawn = wit::SpawnOp {
            kind: wit::SpawnKind::Gadget,
            id: 70_220_005,
            count: 2,
            level: 90,
            affixes: vec![1, 2],
            ahead_m: 3,
        };

        let admin_op::Op::Spawn(spawn) = mapped(wit::AdminOp::Spawn(spawn)) else {
            panic!("not a spawn");
        };
        assert_eq!(spawn.kind, SpawnKind::GADGET);
        assert_eq!((spawn.id, spawn.count, spawn.level), (70_220_005, 2, 90));
        assert_eq!(
            (spawn.affixes.as_slice(), spawn.ahead_m),
            ([1, 2].as_slice(), 3)
        );
    }

    #[test]
    fn each_kind_needs_its_own_write_node() {
        let cases = [
            (wit::AdminOp::Heal, "game.write.heal"),
            (wit::AdminOp::Kick, "game.write.kick"),
            (
                wit::AdminOp::TeleportToPlayer(10_002),
                "game.write.teleport_to_player",
            ),
            (
                wit::AdminOp::UnlockMap(wit::UnlockMapCategory::World),
                "game.write.unlock_map",
            ),
            (wit::AdminOp::Godmode(true), "game.write.godmode"),
            (
                wit::AdminOp::GrantItems(Vec::new()),
                "game.write.grant_items",
            ),
        ];

        for (op, node) in cases {
            assert_eq!(write_node(&admin_op(op)), node);
        }
    }
}
