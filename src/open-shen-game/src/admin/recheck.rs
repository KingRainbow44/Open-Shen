//! The target game's own check of a routed op against the grants its caller sent.

use std::sync::atomic::{AtomicU32, Ordering};

use open_shen_commands::{CommandTree, PlayerSpec};
use open_shen_resources::{Lang, ResourcePack};
use open_shen_transport::admin::{
    AdminCommandReq, AdminError, Caller, CustomOp, admin_op, op_name, required_nodes,
};
use open_shen_types::{PermissionNode, PermissionSet, Uid};
use tracing::warn;

use crate::commands::CommandRegistry;
use crate::commands::handler::Handler;
use crate::commands::world;

static UNCHECKED: AtomicU32 = AtomicU32::new(0);

/// Fails with the first node the op needs that its caller's grants lack, reading names in `lang`.
///
/// A frontend older than the grants sends none: the op runs, with a throttled warning.
pub(crate) fn recheck(
    commands: &CommandRegistry,
    pack: &ResourcePack,
    lang: Lang,
    request: &AdminCommandReq,
) -> Result<(), AdminError> {
    let info = request.caller.clone().unwrap_or_default();
    let op = request.op.as_ref().and_then(|op| op.op.as_ref());
    let Some(grants) = &info.grants else {
        let count = UNCHECKED.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        if count.is_power_of_two() {
            let caller = Caller::try_from(&info).map(|caller| caller.to_string());
            warn!(
                caller = caller.as_deref().unwrap_or("unknown"),
                op = op_name(op),
                "an admin op came without its caller's grants and ran unchecked ({count} so far)"
            );
        }
        return Ok(());
    };

    let grants = PermissionSet::parse(grants).map_err(|error| AdminError::caller_set(&error))?;
    let caller = Caller::try_from(&info)?;
    let target = (request.uid != 0).then_some(Uid(request.uid));
    let required = match op {
        Some(admin_op::Op::Custom(custom)) => {
            custom_required(commands, pack, lang, custom, &caller, target)?
        }
        Some(op) => required_nodes(&caller, op, target),
        None => Vec::new(),
    };

    match required.iter().find(|node| !grants.allows(node)) {
        Some(node) => Err(AdminError::PermissionDenied(node.as_str().to_owned())),
        None => Ok(()),
    }
}

/// The nodes the frontend checked for the command `custom` names, aimed at `target`.
///
/// An unknown command or another build's line we can't parse needs none: the world refuses those.
fn custom_required(
    commands: &CommandRegistry,
    pack: &ResourcePack,
    lang: Lang,
    custom: &CustomOp,
    caller: &Caller,
    target: Option<Uid>,
) -> Result<Vec<PermissionNode>, AdminError> {
    let Some(uid) = target else {
        return Ok(Vec::new());
    };

    if let Some(tree) = commands.world_command(&custom.name) {
        let hash = commands.tree_hash(&custom.name);
        let parsed = match world::parse(tree, hash, custom, uid, pack, lang) {
            Ok(parsed) => parsed,
            Err(_) if custom.tree_hash != hash => return Ok(Vec::new()),
            Err(error) => return Err(AdminError::BadArgument(error.kind.to_string())),
        };

        return Ok([tree.required(&parsed), aimed(tree, caller, uid)].concat());
    }

    let trees = commands.trees().commands();
    // The world finds a legacy spec in any case, so we match it the same way.
    let named = |tree: &&CommandTree<Handler>| tree.name().eq_ignore_ascii_case(&custom.name);
    let Some(tree) = trees.iter().find(named) else {
        return Ok(Vec::new());
    };

    // A legacy tree reads raw words, so its own node is all it needs.
    let own = tree.permission().cloned();

    Ok(own.into_iter().chain(aimed(tree, caller, uid)).collect())
}

/// `.others` when `uid` is not the caller.
fn aimed(tree: &CommandTree<Handler>, caller: &Caller, uid: Uid) -> Vec<PermissionNode> {
    let caller = match caller {
        Caller::Player(uid) => open_shen_commands::Caller::Player(*uid),
        Caller::Console { .. } | Caller::Token(_) => open_shen_commands::Caller::Operator,
    };

    tree.for_target(PlayerSpec::Uid(uid), &[uid], caller)
}

#[cfg(test)]
mod tests {
    use open_shen_commands::{
        ArgType, Args, Failure, Reply, TargetRule, arg, command, literal, player,
    };
    use open_shen_ecs::prelude::{Entity, World, WorldExec};
    use open_shen_transport::ServerId;
    use open_shen_transport::admin::{
        AdminOp, Caller, CallerInfo, CustomOp, GrantItemsOp, admin_op,
    };
    use open_shen_types::Uid;

    use super::*;
    use crate::commands::handler::Handler;
    use crate::commands::{CommandSpec, SpecKind, TargetRule as SpecTarget};

    const UID: Uid = Uid(100_000_001);

    fn snow(_: &mut World, _: Entity, _: &Args) -> Result<Reply, Failure> {
        Ok(Reply::success("Snowed."))
    }

    fn rain(_: &mut World, _: Entity, _: &[String]) -> Result<Vec<String>, String> {
        Ok(vec!["Rained.".to_owned()])
    }

    /// `snow fall <player> <depth>`, so a line needs `command.snow.fall`; `rain` is legacy.
    fn registry() -> CommandRegistry {
        let rain = CommandSpec {
            name: "rain",
            aliases: &[],
            usage: "rain",
            summary: "",
            node: Some("command.rain"),
            target: SpecTarget::Online,
            kind: SpecKind::Custom(rain),
        };
        let exec: WorldExec = snow;
        let snow = command("snow", "command.snow")
            .target(TargetRule::Online)
            .then(
                literal("fall").then(player().then(arg("depth", ArgType::int(0, 100)).runs(exec))),
            )
            .map_runs(Handler::World);

        CommandRegistry::new(vec![rain], vec![snow]).unwrap()
    }

    fn request(caller: Caller, grants: Option<&str>, op: admin_op::Op) -> AdminCommandReq {
        let caller = CallerInfo {
            grants: grants.map(str::to_owned),
            ..CallerInfo::from(&caller)
        };

        AdminCommandReq {
            uid: UID.0,
            caller: Some(caller),
            op: Some(AdminOp { op: Some(op), ..AdminOp::default() }),
            ..AdminCommandReq::default()
        }
    }

    fn give() -> admin_op::Op {
        admin_op::Op::GrantItems(GrantItemsOp::default())
    }

    fn snow_fall(depth: &str) -> admin_op::Op {
        let hash = registry().tree_hash("snow");

        snow_fall_hashed(depth, hash)
    }

    fn snow_fall_hashed(depth: &str, tree_hash: u64) -> admin_op::Op {
        admin_op::Op::Custom(CustomOp {
            name: "snow".to_owned(),
            args: vec!["FALL".to_owned(), depth.to_owned()],
            tree_hash,
            canonical: vec!["fall".to_owned(), depth.to_owned()],
            ..CustomOp::default()
        })
    }

    fn custom(name: &str, tree_hash: u64) -> admin_op::Op {
        admin_op::Op::Custom(CustomOp {
            name: name.to_owned(),
            tree_hash,
            ..CustomOp::default()
        })
    }

    fn rechecked(request: &AdminCommandReq) -> Result<(), AdminError> {
        recheck(
            &registry(),
            &ResourcePack::for_tests("7.2.0"),
            Lang::En,
            request,
        )
    }

    fn denied(node: &str) -> Result<(), AdminError> {
        Err(AdminError::PermissionDenied(node.to_owned()))
    }

    fn console() -> Caller {
        Caller::Console { server: ServerId::new(1).unwrap() }
    }

    #[test]
    fn an_op_whose_node_the_caller_lacks_is_refused() {
        let tp_only = request(Caller::Player(UID), Some("command.tp"), give());

        assert_eq!(rechecked(&tp_only), denied("command.give"));
    }

    #[test]
    fn an_op_on_another_player_needs_the_others_node() {
        let own = request(Caller::Player(UID), Some("command.give"), give());
        let token = request(
            Caller::Token("ops".to_owned()),
            Some("command.give"),
            give(),
        );

        assert_eq!(rechecked(&own), Ok(()));
        assert_eq!(rechecked(&token), denied("command.give.others"));
    }

    #[test]
    fn a_world_line_is_refused_on_the_subcommand_node_it_parses_to() {
        let exact = request(console(), Some("command.snow"), snow_fall("30"));
        let held = request(console(), Some("command.snow.*"), snow_fall("30"));

        assert_eq!(rechecked(&exact), denied("command.snow.fall"));
        assert_eq!(rechecked(&held), Ok(()));
    }

    #[test]
    fn a_legacy_command_needs_its_own_node_in_any_case() {
        let tp_only = request(Caller::Player(UID), Some("command.tp"), custom("rain", 0));
        let shouted = request(Caller::Player(UID), Some("command.tp"), custom("RAIN", 0));
        let token = request(
            Caller::Token("ops".to_owned()),
            Some("command.rain"),
            custom("rain", 0),
        );

        assert_eq!(rechecked(&tp_only), denied("command.rain"));
        assert_eq!(rechecked(&shouted), denied("command.rain"));
        assert_eq!(rechecked(&token), denied("command.rain.others"));
    }

    #[test]
    fn another_builds_world_line_is_refused_on_the_node_its_typed_words_parse_to() {
        let exact = request(console(), Some("command.snow"), snow_fall_hashed("30", 1));
        let unhashed = request(console(), Some("command.snow"), snow_fall_hashed("30", 0));

        assert_eq!(rechecked(&exact), denied("command.snow.fall"));
        assert_eq!(rechecked(&unhashed), denied("command.snow.fall"));
    }

    #[test]
    fn a_world_line_from_another_build_we_cannot_parse_or_with_no_target_needs_no_node() {
        let stale = request(console(), Some("command.tp"), custom("snow", 1));
        let untargeted = AdminCommandReq {
            uid: 0,
            ..request(console(), Some("command.tp"), snow_fall("30"))
        };

        assert_eq!(rechecked(&stale), Ok(()));
        assert_eq!(rechecked(&untargeted), Ok(()));
    }

    #[test]
    fn a_world_line_that_does_not_parse_is_refused_as_the_world_would() {
        let deep = request(console(), Some("command.snow.*"), snow_fall("deep"));

        assert!(matches!(rechecked(&deep), Err(AdminError::BadArgument(_))));
    }

    #[test]
    fn an_op_with_no_grants_sent_is_allowed() {
        let unsent = request(Caller::Token("ops".to_owned()), None, snow_fall("30"));

        assert_eq!(rechecked(&unsent), Ok(()));
    }

    #[test]
    fn grants_that_do_not_parse_are_a_bad_argument() {
        let garbled = request(console(), Some("Command..Give"), give());

        assert!(matches!(
            rechecked(&garbled),
            Err(AdminError::BadArgument(_))
        ));
    }
}
