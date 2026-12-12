//! `game.run-op`: an admin op run in the calling world when it can be, else through the router.

use open_shen_commands::Reply;
use open_shen_ecs::prelude::{PlayerIndex, World};
use open_shen_i18n::Locale;
use open_shen_plugin_host::wit::game::{OpError, OpOutcome, OpRejection};
use open_shen_plugin_host::wit::replies::Reply as WitReply;
use open_shen_plugin_host::wit::types::InstanceKind;
use open_shen_plugin_host::{ADMIN_OP, Reach};
use open_shen_resources::Lang;
use open_shen_transport::admin::{
    AdminError, AdminOp, AdminRequest, AdminRouter, Caller, admin_op, audit_outcome, op_name,
    required_nodes,
};
use open_shen_types::{PermissionSet, Uid};

use super::PluginWorld;
use super::reads::with_world;
use super::world::{self, plugin_id};
use crate::admin::exec::{ExecError, exec};
use crate::runtime::defer;

/// The audit row of an op a plugin ran in its own world.
#[derive(Debug, PartialEq, Eq)]
struct Row {
    caller: Caller,
    op: &'static str,
    target: Uid,
    outcome: String,
}

pub(super) fn run_op(
    uid: u32,
    op: AdminOp,
    reach: Reach,
    asking: InstanceKind,
) -> Result<OpOutcome, OpError> {
    let asker = match asking {
        InstanceKind::Thread(thread) => Some(thread),
        _ => None,
    };

    let ran = with_world(|world, plugin| Ok(run(world, plugin, Uid(uid), op, reach, asker)));

    ran.unwrap_or_else(|_| Err(OpError::Unavailable("run-op outside a world call".into())))
}

fn run(
    world: &mut World,
    plugin: usize,
    uid: Uid,
    op: AdminOp,
    reach: Reach,
    asker: Option<u32>,
) -> Result<OpOutcome, OpError> {
    let id = plugin_id(world, plugin);
    let player = world.resource::<PlayerIndex>().get(uid);
    let operator = open_shen_commands::Caller::Operator;
    let ran = player.map(|player| exec(world, player, &op, Lang::En, operator));

    match ran {
        Some(Err(ExecError::WrongServer)) if reach == Reach::Region || stays_with_player(&op) => {
            Ok(route(world, plugin, asker, id, uid, op))
        }
        Some(Err(ExecError::WrongServer)) => Err(OpError::Denied(ADMIN_OP.to_owned())),
        Some(ran) => {
            let row = row(&id, &op, uid, &ran);
            defer(world, move |cx| {
                let router = AdminRouter::new(cx.env().broker.clone());
                cx.env().audits.spawn(async move {
                    router
                        .audit_local(&row.caller, row.op, row.target, row.outcome)
                        .await;
                });
            });

            ran.map(|reply| OpOutcome::Done(plain(&reply)))
                .map_err(|error| op_error(error.into_admin(Locale::default())))
        }
        None if reach == Reach::Region => Ok(route(world, plugin, asker, id, uid, op)),
        None => Err(OpError::Denied(ADMIN_OP.to_owned())),
    }
}

/// A routed kick or mail touches only its player; an announce or a player teleport reach further.
fn stays_with_player(op: &AdminOp) -> bool {
    matches!(
        op.op,
        Some(admin_op::Op::Kick(_) | admin_op::Op::SendMail(_))
    )
}

fn row(plugin: &str, op: &AdminOp, target: Uid, ran: &Result<Reply, ExecError>) -> Row {
    let outcome = match ran {
        Ok(reply) => audit_outcome(reply),
        Err(error) => error.to_string(),
    };

    Row {
        caller: Caller::Plugin(plugin.to_owned()),
        op: op_name(op.op.as_ref()),
        target,
        outcome,
    }
}

/// Sends `op` to the router, which audits it, and answers the plugin's `on-reply` with a ticket.
fn route(
    world: &mut World,
    plugin: usize,
    asker: Option<u32>,
    id: String,
    uid: Uid,
    op: AdminOp,
) -> OpOutcome {
    let ticket = world.resource::<PluginWorld>().plugins().host.plugins()[plugin].next_ticket();
    let caller = Caller::Plugin(id);
    let mut grants = PermissionSet::empty();
    for node in op
        .op
        .iter()
        .flat_map(|kind| required_nodes(&caller, kind, Some(uid)))
    {
        let _ = grants.insert(node);
    }
    let request = AdminRequest {
        caller,
        region: None,
        target: Some(uid),
        server: None,
        op,
        line: None,
        language: None,
        grants: Some(grants),
    };

    defer(world, move |cx| {
        let (key, task) = (cx.key(), cx.id());
        let router = AdminRouter::new(cx.env().broker.clone());
        let directory = cx.env().directory.clone();
        cx.env().audits.spawn(async move {
            let answer = router.run(request).await;
            let answer = answer.map(|ran| plain(&ran.reply())).map_err(op_error);
            let Some(handle) = directory.get(key) else {
                return;
            };

            // A world started again under the same key never asked.
            let _ = handle
                .run(move |cx| {
                    if cx.id() == task {
                        let reply = WitReply::Op(answer);
                        world::call_on(cx.world, plugin, asker, |instance| {
                            instance.on_reply(ticket, &reply)
                        });
                    }
                })
                .await;
        });
    });

    OpOutcome::Pending(ticket)
}

fn plain(reply: &Reply) -> Vec<String> {
    reply.lines.iter().map(|line| line.to_plain()).collect()
}

fn op_error(error: AdminError) -> OpError {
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

#[cfg(test)]
mod tests {
    use open_shen_commands::{Status, Text};
    use open_shen_transport::admin::{AnnounceOp, GrantItemsOp, KickOp, TeleportToPlayerOp};
    use open_shen_types::Retcode;

    use super::*;
    use crate::plugin::reads::scoped;
    use crate::plugin::testing::{Fixtures, NOTHING, world};

    const UID: Uid = Uid(10_001);
    const ASKING: InstanceKind = InstanceKind::World(1);

    fn grant() -> AdminOp {
        AdminOp {
            op: Some(admin_op::Op::GrantItems(GrantItemsOp::default())),
            ..AdminOp::default()
        }
    }

    #[test]
    fn the_audit_row_names_the_plugin_as_caller() {
        let done = Ok(Reply {
            status: Status::Success,
            lines: vec![Text::from("ok")],
            breaks: Vec::new(),
        });
        let refused = Err(ExecError::Rejected(Retcode::FAIL));

        let done = row("item_gift", &grant(), UID, &done);
        let refused = row("item_gift", &grant(), UID, &refused);

        assert_eq!(done.caller.to_string(), "plugin:item_gift");
        assert_eq!(
            (done.op, done.target, done.outcome.as_str()),
            ("grant_items", UID, "ok")
        );
        assert_eq!(
            refused.outcome,
            ExecError::Rejected(Retcode::FAIL).to_string()
        );
    }

    #[test]
    fn router_errors_keep_their_kind_for_the_plugin() {
        let denied = op_error(AdminError::PermissionDenied("command.give".into()));
        let offline = op_error(AdminError::PlayerOffline(UID));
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
    fn a_player_outside_the_world_needs_admin_op() {
        let fixtures = Fixtures::new("op-reach").add("item_gift", "noop", &[], 0);
        let (mut world, _) = world(&fixtures.load(), NOTHING);

        let here = scoped(&mut world, 0, || {
            run_op(UID.0, grant(), Reach::World, ASKING)
        });
        let routed = scoped(&mut world, 0, || {
            run_op(UID.0, grant(), Reach::Region, ASKING)
        });
        let again = scoped(&mut world, 0, || {
            run_op(UID.0, grant(), Reach::Region, ASKING)
        });

        assert!(matches!(here, Err(OpError::Denied(node)) if node == ADMIN_OP));
        assert!(matches!(routed, Ok(OpOutcome::Pending(1))));
        assert!(matches!(again, Ok(OpOutcome::Pending(2))));
    }

    #[test]
    fn an_op_the_world_cannot_run_routes_even_without_admin_op() {
        use open_shen_ecs::prelude::spawn_player;

        let fixtures = Fixtures::new("op-kick").add("item_gift", "noop", &[], 0);
        let (mut world, _) = world(&fixtures.load(), NOTHING);
        spawn_player(&mut world, UID).unwrap();
        let kick = AdminOp {
            op: Some(admin_op::Op::Kick(KickOp::default())),
            ..AdminOp::default()
        };

        let ran = scoped(&mut world, 0, || run_op(UID.0, kick, Reach::World, ASKING));

        assert!(matches!(ran, Ok(OpOutcome::Pending(_))));
    }

    #[test]
    fn an_announce_or_a_teleport_to_a_player_needs_admin_op() {
        use open_shen_ecs::prelude::spawn_player;

        let fixtures = Fixtures::new("op-far").add("item_gift", "noop", &[], 0);
        let (mut world, _) = world(&fixtures.load(), NOTHING);
        spawn_player(&mut world, UID).unwrap();
        let op = |op| AdminOp { op: Some(op), ..AdminOp::default() };
        let announce = op(admin_op::Op::Announce(AnnounceOp::default()));
        let teleport = op(admin_op::Op::TeleportToPlayer(TeleportToPlayerOp::default()));

        let here = scoped(&mut world, 0, || {
            run_op(UID.0, announce.clone(), Reach::World, ASKING)
        });
        let moved = scoped(&mut world, 0, || {
            run_op(UID.0, teleport, Reach::World, ASKING)
        });
        let granted = scoped(&mut world, 0, || {
            run_op(UID.0, announce, Reach::Region, ASKING)
        });

        assert!(matches!(here, Err(OpError::Denied(node)) if node == ADMIN_OP));
        assert!(matches!(moved, Err(OpError::Denied(node)) if node == ADMIN_OP));
        assert!(matches!(granted, Ok(OpOutcome::Pending(_))));
    }
}
