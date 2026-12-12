//! Plugin GM commands: the specs each service `init` registered, as trees under `plugin.<id>`.

use std::collections::{BTreeMap, HashSet};
use std::iter;
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use open_shen_commands::{
    ArgType, ArgValue, Args, CommandDef, LookupKey, NodeDef, Reply, Status, Style, TargetRule,
    Text, arg, command, literal, player,
};
use open_shen_ecs::prelude::{Entity, PlayerUid, World};
use open_shen_plugin_host::CallError;
use open_shen_plugin_host::wit::commands::{
    ArgKind, ArgSpec, ArgValue as WitArgValue, CommandArg, CommandCall, CommandReply, CommandSpec,
    StyledLine, TextStyle,
};
use open_shen_plugin_host::wit::types::CommandStatus;
use tracing::error;

use super::world::call;
use super::{GamePlugins, PluginWorld};
use crate::commands::CommandRegistry;
use crate::commands::handler::Handler;
use crate::runtime::RuntimeEnv;

/// Longest `rest` argument a plugin command takes.
const REST_CHARS: usize = 1000;
/// Past this a service instance's answer counts as lost, and the line fails.
const REPLY_TIMEOUT: Duration = Duration::from_secs(30);

/// Which plugin and which of its registered specs a line runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PluginCommand {
    plugin: u16,
    spec: u16,
    /// Run on the target's world instance, else on the service instance.
    pub(crate) targeted: bool,
}

/// One tree per plugin and first word.
///
/// A tree that can't join `present` is left out.
pub(crate) fn command_defs(
    plugins: &GamePlugins,
    present: &CommandRegistry,
) -> Vec<CommandDef<Handler>> {
    let mut taken = HashSet::new();
    let mut defs = Vec::new();
    for (index, plugin) in plugins.host.plugins().iter().enumerate() {
        let mut roots: BTreeMap<&str, Vec<(usize, &CommandSpec)>> = BTreeMap::new();
        for (spec, command) in plugins.registrations[index].commands().iter().enumerate() {
            match command.path.first() {
                Some(root) => roots.entry(root).or_default().push((spec, command)),
                None => error!(plugin = %plugin.id(), "left out a command with no words"),
            }
        }

        for (root, specs) in roots {
            let def = tree(plugin.id().as_str(), index, root, &specs)
                .ok_or_else(|| "some of its commands take a player target, some don't".to_owned());
            match def.and_then(|def| admit(def, present, &mut taken)) {
                Ok(def) => defs.push(def),
                Err(reason) => error!(plugin = %plugin.id(), "left out {root}: {reason}"),
            }
        }
    }

    defs
}

/// `def` when it builds on its own and takes no name `present` or an earlier plugin holds.
fn admit(
    def: CommandDef<Handler>,
    present: &CommandRegistry,
    taken: &mut HashSet<String>,
) -> Result<CommandDef<Handler>, String> {
    let alone = CommandRegistry::new(vec![def.clone()]).map_err(|error| error.to_string())?;
    let tree = &alone.trees().commands()[0];
    let names: Vec<String> = iter::once(tree.name())
        .chain(tree.aliases().iter().map(AsRef::as_ref))
        .map(str::to_owned)
        .collect();

    let held = |name: &&String| present.trees().find(name).is_some() || taken.contains(*name);
    if let Some(name) = names.iter().find(held) {
        return Err(format!("{name} is already a command"));
    }
    taken.extend(names);

    Ok(def)
}

fn tree(
    id: &str,
    plugin: usize,
    root: &str,
    specs: &[(usize, &CommandSpec)],
) -> Option<CommandDef<Handler>> {
    let targeted = specs[0].1.targets_player;
    if specs
        .iter()
        .any(|(_, spec)| spec.targets_player != targeted)
    {
        return None;
    }

    let summary = specs
        .iter()
        .map(|(_, spec)| spec.summary.as_str())
        .find(|summary| !summary.is_empty())
        .unwrap_or_default();
    let def = command(root, &format!("plugin.{id}.{root}")).summary(summary);
    let handlers = specs.iter().map(|&(spec, command)| {
        let plugin = PluginCommand { plugin: plugin as u16, spec: spec as u16, targeted };
        (Handler::Plugin(plugin), command)
    });

    if !targeted {
        let def = handlers.fold(def, |def, (handler, spec)| {
            match tail(&spec.path[1..], &spec.args, handler) {
                Tail::Node(node) => def.then(node),
                Tail::Here(optional) => optional
                    .into_iter()
                    .fold(def.runs(handler), CommandDef::optional),
            }
        });

        return Some(def);
    }

    let target = handlers.fold(player(), |node, (handler, spec)| {
        match tail(&spec.path[1..], &spec.args, handler) {
            Tail::Node(child) => node.then(child),
            Tail::Here(optional) => optional
                .into_iter()
                .fold(node.runs(handler), NodeDef::optional),
        }
    });

    Some(def.target(TargetRule::Online).then(target))
}

/// What follows the node a spec hangs from.
enum Tail {
    /// The words and required args, the last running the handler.
    Node(NodeDef<Handler>),
    /// Nothing required: the parent runs the handler and takes these optional args.
    Here(Vec<NodeDef<Handler>>),
}

fn tail(words: &[String], args: &[ArgSpec], handler: Handler) -> Tail {
    let required = args.iter().filter(|spec| !spec.optional).map(arg_node);
    let optional: Vec<_> = args
        .iter()
        .filter(|spec| spec.optional)
        .map(arg_node)
        .collect();
    let mut chain: Vec<NodeDef<Handler>> = words
        .iter()
        .map(|word| literal(word))
        .chain(required)
        .collect();

    let Some(last) = chain.pop() else {
        return Tail::Here(optional);
    };
    let last = optional
        .into_iter()
        .fold(last.runs(handler), NodeDef::optional);

    Tail::Node(
        chain
            .into_iter()
            .rev()
            .fold(last, |child, parent| parent.then(child)),
    )
}

fn arg_node(spec: &ArgSpec) -> NodeDef<Handler> {
    let ty = match spec.kind {
        ArgKind::Int => ArgType::int(i64::MIN, i64::MAX),
        ArgKind::Float => ArgType::float(f32::MIN, f32::MAX),
        ArgKind::Word => ArgType::word(&format!("<{}>", spec.name)),
        ArgKind::Rest => ArgType::greedy(REST_CHARS),
        ArgKind::Item => ArgType::lookup(LookupKey::Item),
        ArgKind::Avatar => ArgType::lookup(LookupKey::Avatar),
        ArgKind::Quest => ArgType::lookup(LookupKey::Quest),
        ArgKind::Player => ArgType::int(1, u32::MAX.into()),
    };

    arg(&spec.name, ty)
}

/// `command` on the world of its target, `player`.
pub(crate) fn run_world_command(
    world: &mut World,
    player: Entity,
    command: PluginCommand,
    args: &Args,
) -> Result<Reply, String> {
    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0.0);
    let uid = uid.ok_or_else(|| "The target is not a player.".to_owned())?;
    let plugins = world
        .get_resource::<PluginWorld>()
        .map(|plugins| Arc::clone(plugins.plugins()));
    let plugins = plugins.ok_or_else(|| "This world runs no plugins.".to_owned())?;
    let call_args = plugins.call_of(command, args, Some(uid))?;

    let reply = call(world, usize::from(command.plugin), |instance| {
        instance.on_command(&call_args)
    });

    answer(reply.ok_or_else(|| "The plugin is busy with another call.".to_owned())?)
}

/// `command` on its plugin's service instance.
///
/// Blocks, so off the async threads only.
pub(crate) fn run_service_command(
    env: &RuntimeEnv,
    command: PluginCommand,
    args: &Args,
) -> Result<Reply, String> {
    let plugins = env.plugins.as_ref();

    plugins
        .ok_or_else(|| "This game runs no plugins.".to_owned())?
        .on_service(command, args)
}

impl GamePlugins {
    fn on_service(&self, command: PluginCommand, args: &Args) -> Result<Reply, String> {
        let call = self.call_of(command, args, None)?;
        let id = self.host.plugins()[usize::from(command.plugin)].id();
        let service = self.host.service(id);
        let service = service.ok_or_else(|| "The plugin's service instance is gone.".to_owned())?;

        let (reply, answered) = mpsc::channel();
        service
            .run(move |instance| {
                let _ = reply.send(instance.on_command(&call));
            })
            .map_err(|error| error.to_string())?;

        let reply = answered
            .recv_timeout(REPLY_TIMEOUT)
            .map_err(|error| match error {
                RecvTimeoutError::Timeout => "The plugin's service gave no answer in time.",
                RecvTimeoutError::Disconnected => {
                    "The plugin's service stopped before it answered."
                }
            });
        answer(reply?)
    }

    fn call_of(
        &self,
        command: PluginCommand,
        args: &Args,
        target: Option<u32>,
    ) -> Result<CommandCall, String> {
        let specs = self.registrations[usize::from(command.plugin)].commands();
        let spec = specs.get(usize::from(command.spec));
        let spec = spec.ok_or_else(|| "The plugin no longer has this command.".to_owned())?;
        let args = spec.args.iter().filter_map(|arg| {
            let value = wit_value(arg.kind, args.get(&arg.name)?)?;
            Some(CommandArg { name: arg.name.clone(), value })
        });

        Ok(CommandCall {
            id: 0,
            path: spec.path.clone(),
            args: args.collect(),
            caller: None,
            target,
        })
    }
}

fn wit_value(kind: ArgKind, value: &ArgValue) -> Option<WitArgValue> {
    let value = match (kind, value) {
        (ArgKind::Int, &ArgValue::Int(value)) => WitArgValue::Int(value),
        (ArgKind::Float, &ArgValue::Float(value)) => WitArgValue::Float(f64::from(value)),
        (ArgKind::Word, ArgValue::Word(word)) => WitArgValue::Word(word.to_string()),
        (ArgKind::Rest, ArgValue::Text(text) | ArgValue::Word(text)) => {
            WitArgValue::Rest(text.to_string())
        }
        (ArgKind::Item, &ArgValue::Id(id)) => WitArgValue::Item(id),
        (ArgKind::Avatar, &ArgValue::Id(id)) => WitArgValue::Avatar(id),
        (ArgKind::Quest, &ArgValue::Id(id)) => WitArgValue::Quest(id),
        (ArgKind::Player, &ArgValue::Int(uid)) => WitArgValue::Player(u32::try_from(uid).ok()?),
        _ => return None,
    };

    Some(value)
}

fn answer(reply: Result<CommandReply, CallError>) -> Result<Reply, String> {
    let output = match reply {
        Ok(CommandReply::Output(output)) => output,
        Ok(CommandReply::Pending) => {
            return Err("The plugin answered later, which this server doesn't support yet.".into());
        }
        Err(error) => return Err(format!("The plugin failed: {error}")),
    };

    Ok(Reply {
        status: status(output.status),
        lines: output.lines.into_iter().map(text).collect(),
        breaks: Vec::new(),
    })
}

fn text(line: StyledLine) -> Text {
    let spans = line.spans.into_iter();

    spans.fold(Text::new(), |text, span| {
        text.with(style(span.style), span.text)
    })
}

fn status(status: CommandStatus) -> Status {
    match status {
        CommandStatus::Success => Status::Success,
        CommandStatus::Info => Status::Info,
        CommandStatus::Warning => Status::Warning,
        CommandStatus::Error => Status::Error,
    }
}

fn style(style: TextStyle) -> Style {
    match style {
        TextStyle::Plain => Style::Plain,
        TextStyle::Muted => Style::Muted,
        TextStyle::Heading => Style::Heading,
        TextStyle::Command => Style::Command,
        TextStyle::Argument => Style::Argument,
        TextStyle::Value => Style::Value,
        TextStyle::Player => Style::Player,
        TextStyle::Success => Style::Success,
        TextStyle::Warning => Style::Warning,
        TextStyle::Error => Style::Error,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_command_dispatch::{Call, Prepared};
    use open_shen_commands::render;
    use open_shen_ecs::prelude::{PLUGIN_API, Plugin, SettleLimits, emit, settle, spawn_player};
    use open_shen_plugin_host::wit::commands::{CommandOutput, StyledSpan};
    use open_shen_types::{
        ConfigId, EntityCategory, EntityId, GroupId, ItemLimitType, MonsterId, SceneId, Uid, Vec3,
    };
    use open_shen_world_gadget::{MonsterDied, MonsterKind};
    use open_shen_world_scene::ids::EntityIndex;
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::scene::SceneRoot;

    use super::*;
    use crate::commands::handler::prepare;
    use crate::plugin::testing::{COMMANDS, Fixtures, LOGIN, MONSTER_DIED, SYSTEM_MESSAGE, world};

    const UID: Uid = Uid(10_001);
    const NOTHING: Plugin = Plugin {
        name: "test-nothing",
        api: PLUGIN_API,
        build: |_| {},
    };

    fn fixtures(test: &str) -> Fixtures {
        Fixtures::new(test)
            .add("greeter", "greeter", &[LOGIN, COMMANDS, SYSTEM_MESSAGE], 0)
            .add("kill_counter", "kill_counter", &[MONSTER_DIED, COMMANDS], 0)
    }

    fn registry(plugins: &GamePlugins) -> CommandRegistry {
        let mut commands = crate::commands::stock_commands();
        let stock = CommandRegistry::new(commands.clone()).unwrap();
        commands.extend(command_defs(plugins, &stock));

        CommandRegistry::new(commands).unwrap()
    }

    fn names(defs: &[CommandDef<Handler>]) -> Vec<String> {
        let registry = CommandRegistry::new(defs.to_vec()).unwrap();
        let trees = registry.trees().commands().iter();

        trees
            .map(|tree| tree.permission().unwrap().as_str().to_owned())
            .collect()
    }

    /// The plugin command the first runnable node of `name` holds.
    fn plugin_command(registry: &CommandRegistry, name: &str) -> PluginCommand {
        let tree = registry
            .trees()
            .commands()
            .iter()
            .find(|tree| tree.name() == name)
            .unwrap();
        let run = tree.nodes().iter().find_map(|node| node.run).unwrap();
        let Handler::Plugin(command) = *tree.run(run) else {
            panic!("{name} is not a plugin command");
        };

        command
    }

    fn died(scene: Entity) -> MonsterDied {
        MonsterDied {
            scene,
            entity_id: EntityId::new(EntityCategory::Monster, 7).unwrap(),
            pos: Vec3::ZERO,
            rot: Vec3::ZERO,
            room: 0,
            killer: Some(UID),
            monster_id: MonsterId(21_010_101),
            group_id: GroupId(0),
            config_id: ConfigId(0),
            owners: vec![UID],
            script_drop_owners: Vec::new(),
            kill_drop_owners: Vec::new(),
            activity_drop_owners: Vec::new(),
            kind: MonsterKind::Ordinary,
            drop: None,
            drop_tag: None,
            drop_limit: ItemLimitType::NONE,
            level: 1,
            kill_drop: None,
            kill_score: 0,
            climate_area: 0,
        }
    }

    #[test]
    fn plugin_commands_join_the_tree_under_their_own_nodes() {
        let fixtures = fixtures("command-tree");
        let registry = registry(&fixtures.load());
        let tree = |name: &str| {
            let trees = registry.trees().commands();
            trees.iter().find(|tree| tree.name() == name).unwrap()
        };

        let (motd, kills) = (tree("motd"), tree("kills"));
        assert_eq!(motd.permission().unwrap().as_str(), "plugin.greeter.motd");
        assert_eq!(motd.target(), TargetRule::None);
        assert_eq!(
            kills.permission().unwrap().as_str(),
            "plugin.kill_counter.kills"
        );
        assert_eq!(kills.target(), TargetRule::Online);
        assert!(registry.world_command("motd").is_none());
        assert!(registry.world_command("kills").is_some());
    }

    #[test]
    fn of_two_plugins_sharing_a_root_the_higher_priority_keeps_it() {
        let fixtures = Fixtures::new("command-shared-root")
            .add(
                "greeter_low",
                "greeter",
                &[LOGIN, COMMANDS, SYSTEM_MESSAGE],
                1,
            )
            .add(
                "greeter_high",
                "greeter",
                &[LOGIN, COMMANDS, SYSTEM_MESSAGE],
                5,
            );
        let plugins = fixtures.load();
        let stock = CommandRegistry::new(crate::commands::stock_commands()).unwrap();

        let defs = command_defs(&plugins, &stock);

        assert_eq!(names(&defs), ["plugin.greeter_high.motd"]);
    }

    #[test]
    fn a_plugin_command_named_like_a_present_one_is_left_out() {
        let fixtures = fixtures("command-clash");
        let plugins = fixtures.load();
        let present = registry(&plugins);

        let defs = command_defs(&plugins, &present);

        assert!(defs.is_empty());
    }

    #[test]
    fn a_targeted_command_routes_and_an_untargeted_one_runs_here() {
        let fixtures = fixtures("command-prepare");
        let registry = registry(&fixtures.load());
        let args = Args::default();
        let call = |name, handler| Call {
            command: name,
            handler,
            args: &args,
            canonical: &[],
            raw: &[],
            target: None,
            language: None,
        };
        let motd = Handler::Plugin(plugin_command(&registry, "motd"));
        let kills = Handler::Plugin(plugin_command(&registry, "kills"));

        assert!(matches!(
            prepare(&call("motd", &motd), 0),
            Ok(Prepared::Local(_))
        ));
        assert!(matches!(
            prepare(&call("kills", &kills), 0),
            Ok(Prepared::Route(_))
        ));
    }

    #[test]
    fn an_untargeted_command_answers_from_the_service_instance() {
        let fixtures = fixtures("command-service");
        let plugins = fixtures.load();
        let motd = plugin_command(&registry(&plugins), "motd");

        let reply = plugins.on_service(motd, &Args::default()).unwrap();

        assert_eq!(
            render::plain(&reply),
            ["Today: double drops in every domain."]
        );
    }

    #[test]
    fn a_targeted_command_answers_from_the_targets_world() {
        let fixtures = fixtures("command-world");
        let plugins = fixtures.load();
        let kills = plugin_command(&registry(&plugins), "kills");
        let (mut world, registry) = world(&plugins, NOTHING);
        world.init_resource::<EntityIndex>();
        let root = SceneRoot {
            id: SceneId(3),
            kind: SceneKind::BigWorld,
            owner: UID,
        };
        let scene = world.spawn(root).id();
        let player = spawn_player(&mut world, UID).unwrap();

        emit(&mut world, died(scene));
        emit(&mut world, died(scene));
        let mut react = registry.build_react();
        settle(
            &mut world,
            registry.routes(),
            &mut react,
            SettleLimits::default(),
        );
        let reply = run_world_command(&mut world, player, kills, &Args::default()).unwrap();

        assert_eq!(render::plain(&reply), ["10001 killed 2 monsters."]);
    }

    #[test]
    fn an_output_keeps_its_status_and_styles() {
        let span = |text: &str, style| StyledSpan { text: text.into(), style };
        let line = StyledLine {
            spans: vec![
                span("Kills: ", TextStyle::Plain),
                span("2", TextStyle::Value),
            ],
        };
        let output = CommandOutput { status: CommandStatus::Warning, lines: vec![line] };

        let reply = answer(Ok(CommandReply::Output(output))).unwrap();

        let expected = Reply::warning(Text::new().plain("Kills: ").value("2"));
        assert_eq!(reply, expected);
        assert!(answer(Ok(CommandReply::Pending)).is_err());
    }
}
