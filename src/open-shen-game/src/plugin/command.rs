//! Plugin GM commands: the specs each service `init` registered, as trees under `plugin.<id>`.

use std::collections::{BTreeMap, HashSet};
use std::iter;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use open_shen_commands::{
    ArgType, ArgValue, Args, CommandDef, LookupKey, NodeDef, Reply, Status, Style, TargetRule,
    Text, arg, command, literal, player,
};
use open_shen_ecs::prelude::{Entity, PlayerUid, Resource, World};
use open_shen_i18n::Locale;
use open_shen_plugin_host::wit::commands::{
    ArgKind, ArgSpec, ArgValue as WitArgValue, CommandArg, CommandCall, CommandOutput,
    CommandReply, CommandSpec, StyledLine, TextStyle,
};
use open_shen_plugin_host::wit::types::CommandStatus;
use open_shen_plugin_host::{CallError, LoadedPlugin};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;
use tracing::{error, info, warn};

use super::world::call;
use super::{GamePlugins, PluginWorld};
use crate::commands::line::Console;
use crate::commands::line::handler::Handler;
use crate::commands::{CommandRegistry, LiveCommands};
use crate::runtime::RuntimeEnv;

/// Longest `rest` argument a plugin command takes.
const REST_CHARS: usize = 1000;
/// Past this a plugin's answer counts as lost, and the line fails.
///
/// Under the console's default `reply_timeout_ms`, or the console's own timeout answers first.
const REPLY_TIMEOUT: Duration = Duration::from_secs(8);

/// Which plugin and which of its registered specs a line runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PluginCommand {
    plugin: u16,
    spec: u16,
    /// The routing it was built from, since a reload may reorder or drop specs.
    generation: u64,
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
    let routing = plugins.routing();
    let mut taken = HashSet::new();
    let mut defs = Vec::new();
    for (index, plugin) in plugins.host.plugins().iter().enumerate() {
        let mut roots: BTreeMap<&str, Vec<(usize, &CommandSpec)>> = BTreeMap::new();
        for (spec, command) in routing.registrations[index].commands().iter().enumerate() {
            match command.path.first() {
                Some(root) => roots.entry(root).or_default().push((spec, command)),
                None => error!(plugin = %plugin.id(), "left out a command with no words"),
            }
        }

        for (root, specs) in roots {
            let def = tree(
                plugin.id().as_str(),
                index,
                routing.generation,
                root,
                &specs,
            )
            .ok_or_else(|| "some of its commands take a player target, some don't".to_owned());
            match def.and_then(|def| admit(def, present, &mut taken)) {
                Ok(def) => defs.push(def),
                Err(reason) => error!(plugin = %plugin.id(), "left out {root}: {reason}"),
            }
        }
    }

    defs
}

/// Rebuilds the commands after each reload and hands them to the console. Node hears too.
pub(crate) async fn follow_reloads(
    plugins: Arc<GamePlugins>,
    commands: Arc<LiveCommands>,
    console: Arc<Console>,
    stop: CancellationToken,
) {
    let mut reloads = plugins.host.reloads();
    loop {
        tokio::select! {
            () = stop.cancelled() => return,
            changed = reloads.changed() => if changed.is_err() {
                return;
            },
        }

        if let Err(error) = commands.rebuild(|present| command_defs(&plugins, present)) {
            warn!("plugin commands not rebuilt after a reload, the old ones stay: {error}");
            continue;
        }
        info!("plugin commands rebuilt after a reload");
        let dispatcher = console.dispatcher();
        dispatcher.replace_local(commands.get().trees().clone());
        dispatcher.refresh().await;
    }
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
    generation: u64,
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
    // Permission words take no `-`, so `hello-world` needs `plugin.<id>.hello_world`.
    let node = format!("plugin.{id}.{}", root.replace('-', "_"));
    let def = command(root, &node).summary(summary);
    let handlers = specs.iter().map(|&(spec, command)| {
        let plugin = PluginCommand {
            plugin: plugin as u16,
            spec: spec as u16,
            generation,
            targeted,
        };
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

/// `command` on the world of its target, `player`, leaving a `LaterReply` when `pending`.
pub(crate) fn run_world_command(
    world: &mut World,
    player: Entity,
    command: PluginCommand,
    args: &Args,
) -> Result<Reply, String> {
    let locale = args.locale();
    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0.0);
    let uid = uid.ok_or_else(|| locale.text("plugin-command-not-a-player"))?;
    let plugins = world
        .get_resource::<PluginWorld>()
        .map(|plugins| Arc::clone(plugins.plugins()));
    let plugins = plugins.ok_or_else(|| locale.text("plugin-command-no-world-plugins"))?;
    let mut call_args = plugins.call_of(command, args, Some(uid))?;
    let plugin = Arc::clone(&plugins.host.plugins()[usize::from(command.plugin)]);
    let (answered, answer_later) = oneshot::channel();
    call_args.id = plugin.await_reply(move |output| {
        let _ = answered.send(output);
    });

    let reply = call(world, usize::from(command.plugin), |instance| {
        instance.on_command(&call_args)
    });
    if let Some(Ok(CommandReply::Pending)) = reply {
        let later = Later {
            plugin,
            call: call_args.id,
            answer: answer_later,
            locale,
        };
        world.insert_resource(LaterReply(Mutex::new(later)));
        return Ok(Reply {
            status: Status::Info,
            lines: Vec::new(),
            breaks: Vec::new(),
        });
    }

    plugin.forget_reply(call_args.id);
    answer(
        reply.ok_or_else(|| locale.text("plugin-command-busy"))?,
        locale,
    )
}

/// A world command's answer that its plugin gives later through `commands.reply`.
#[derive(Resource)]
pub(crate) struct LaterReply(Mutex<Later>);

struct Later {
    plugin: Arc<LoadedPlugin>,
    call: u64,
    answer: oneshot::Receiver<CommandOutput>,
    locale: Locale,
}

impl LaterReply {
    /// The plugin's answer, or a failure once it's had `REPLY_TIMEOUT`.
    pub(crate) async fn wait(self) -> Result<Reply, String> {
        let later = self.0.into_inner().unwrap_or_else(PoisonError::into_inner);

        match tokio::time::timeout(REPLY_TIMEOUT, later.answer).await {
            Ok(Ok(output)) => Ok(reply_of(output)),
            Ok(Err(_)) => Err(later.locale.text("plugin-command-stopped")),
            Err(_) => {
                later.plugin.forget_reply(later.call);
                Err(no_answer(later.locale))
            }
        }
    }
}

fn no_answer(locale: Locale) -> String {
    let seconds = [("seconds", REPLY_TIMEOUT.as_secs().into())];

    locale.format("plugin-command-no-answer", &seconds)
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
    let plugins = plugins.ok_or_else(|| args.locale().text("plugin-command-no-plugins"))?;

    plugins.on_service(command, args)
}

impl GamePlugins {
    /// Waits `REPLY_TIMEOUT` in all, through a `pending` answer too.
    fn on_service(&self, command: PluginCommand, args: &Args) -> Result<Reply, String> {
        let locale = args.locale();
        let mut call = self.call_of(command, args, None)?;
        let plugin = &self.host.plugins()[usize::from(command.plugin)];
        let service = self.host.service(plugin.id());
        let service = service.ok_or_else(|| locale.text("plugin-command-service-gone"))?;

        let (reply, answered) = mpsc::channel();
        let later = reply.clone();
        let id = plugin.await_reply(move |output| {
            let _ = later.send(Ok(CommandReply::Output(output)));
        });
        call.id = id;
        let posted = service.run(move |instance| {
            let _ = reply.send(instance.on_command(&call));
        });

        let deadline = Instant::now() + REPLY_TIMEOUT;
        let reply = match posted {
            Ok(()) => first_output(&answered, deadline, locale),
            Err(_) => Err(locale.text("plugin-command-service-gone")),
        };
        plugin.forget_reply(id);

        answer(reply?, locale)
    }

    fn call_of(
        &self,
        command: PluginCommand,
        args: &Args,
        target: Option<u32>,
    ) -> Result<CommandCall, String> {
        let gone = || args.locale().text("plugin-command-gone");
        let routing = self.routing();
        if routing.generation != command.generation {
            return Err(gone());
        }
        let specs = routing.registrations[usize::from(command.plugin)].commands();
        let spec = specs.get(usize::from(command.spec)).ok_or_else(gone)?;
        let caller = args.caller().uid().map(|uid| uid.0);
        let args = spec.args.iter().filter_map(|arg| {
            let value = wit_value(arg.kind, args.get(&arg.name)?)?;
            Some(CommandArg { name: arg.name.clone(), value })
        });

        Ok(CommandCall {
            id: 0,
            path: spec.path.clone(),
            args: args.collect(),
            caller,
            target,
        })
    }
}

/// The first answer that isn't `pending`, from the call itself or later from `commands.reply`.
fn first_output(
    answered: &mpsc::Receiver<Result<CommandReply, CallError>>,
    deadline: Instant,
    locale: Locale,
) -> Result<Result<CommandReply, CallError>, String> {
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match answered.recv_timeout(left) {
            Ok(Ok(CommandReply::Pending)) => continue,
            Ok(reply) => return Ok(reply),
            Err(RecvTimeoutError::Timeout) => return Err(no_answer(locale)),
            Err(RecvTimeoutError::Disconnected) => {
                return Err(locale.text("plugin-command-stopped"));
            }
        }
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

fn answer(reply: Result<CommandReply, CallError>, locale: Locale) -> Result<Reply, String> {
    match reply {
        Ok(CommandReply::Output(output)) => Ok(reply_of(output)),
        Ok(CommandReply::Pending) => Err(locale.text("plugin-command-stopped")),
        Err(error) => {
            let error = [("error", error.to_string().into())];
            Err(locale.format("plugin-command-failed", &error))
        }
    }
}

fn reply_of(output: CommandOutput) -> Reply {
    Reply {
        status: status(output.status),
        lines: output.lines.into_iter().map(text).collect(),
        breaks: Vec::new(),
    }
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
    use std::thread;

    use open_shen_command_dispatch::{Call, Hooks, Prepared};
    use open_shen_commands::{Caller, render};
    use open_shen_ecs::prelude::{
        PLUGIN_API, Plugin, Registrar, SettleLimits, emit, settle, spawn_player,
    };
    use open_shen_plugin_host::ADMIN_OP;
    use open_shen_plugin_host::wit::commands::StyledSpan;
    use open_shen_plugin_host::wit::replies::Reply as WitReply;
    use open_shen_plugin_host::wit::types::InstanceKind;
    use open_shen_resources::Lang;
    use open_shen_transport::admin::{AdminError, RUN_TIMEOUT};
    use open_shen_types::{
        ConfigId, EntityCategory, EntityId, GroupId, ItemLimitType, MonsterId, SceneId, Uid, Vec3,
    };
    use open_shen_world_gadget::{MonsterDied, MonsterKind};
    use open_shen_world_scene::ids::EntityIndex;
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::scene::SceneRoot;

    use super::*;
    use crate::commands::line::handler::prepare;
    use crate::commands::line::hooks::GameHooks;
    use crate::commands::testing::{ME, parsed_with_handler};
    use crate::config::ConsoleConfig;
    use crate::plugin::testing::{
        COMMANDS, Fixtures, GREETER, LOGIN, MONSTER_DIED, SYSTEM_MESSAGE, demo, world,
    };
    use crate::plugin::world::call_on;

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

    /// Greeter alone, with `motd` as its one command tree.
    fn greeter(test: &str) -> (Fixtures, Arc<GamePlugins>, CommandDef<Handler>) {
        let fixtures = Fixtures::new(test).add("greeter", "greeter", GREETER, 0);
        let plugins = fixtures.load();
        let stock = CommandRegistry::new(crate::commands::stock_commands()).unwrap();
        let motd = command_defs(&plugins, &stock).pop().unwrap();

        (fixtures, plugins, motd)
    }

    #[test]
    fn a_players_line_hands_the_plugin_their_uid_as_the_caller() {
        let (_fixtures, plugins, motd) = greeter("command-player-caller");
        let (handler, args) = parsed_with_handler(motd, "motd").unwrap();
        let Handler::Plugin(motd) = handler else {
            panic!("motd is not a plugin command");
        };

        let call = plugins.call_of(motd, &args, None).unwrap();

        assert_eq!(call.caller, Some(ME.0));
    }

    #[test]
    fn a_console_line_hands_the_plugin_no_caller() {
        let (_fixtures, plugins, motd) = greeter("command-console-caller");
        let registry = CommandRegistry::new(vec![motd]).unwrap();
        let motd = plugin_command(&registry, "motd");
        let console = Args::default().with_caller(Caller::Operator);

        let call = plugins.call_of(motd, &console, None).unwrap();

        assert_eq!(call.caller, None);
    }

    #[test]
    fn a_hyphenated_root_keeps_its_word_and_underscores_its_permission_node() {
        let (_fixtures, plugins, _) = greeter("command-hyphen");
        let spec = CommandSpec {
            path: vec!["hello-world".to_owned()],
            summary: String::new(),
            args: Vec::new(),
            targets_player: false,
        };
        let stock = CommandRegistry::new(crate::commands::stock_commands()).unwrap();

        let def = tree("greeter", 0, 0, "hello-world", &[(0, &spec)]).unwrap();
        let def = admit(def, &stock, &mut HashSet::new()).unwrap();
        let registry = CommandRegistry::new(vec![def.clone()]).unwrap();
        let (handler, args) = parsed_with_handler(def, "hello-world").unwrap();
        let Handler::Plugin(hello) = handler else {
            panic!("hello-world is not a plugin command");
        };

        let reply = plugins.on_service(hello, &args).unwrap();

        let tree = &registry.trees().commands()[0];
        assert_eq!(tree.name(), "hello-world");
        assert_eq!(
            tree.permission().unwrap().as_str(),
            "plugin.greeter.hello_world"
        );
        assert_eq!(
            render::plain(&reply),
            ["Today: double drops in every domain."]
        );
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
    fn a_command_parsed_before_a_reload_is_refused_as_gone() {
        let fixtures = fixtures("command-stale");
        let plugins = fixtures.load();
        let motd = plugin_command(&registry(&plugins), "motd");
        let greeter = Arc::clone(&plugins.host.plugins()[0]);
        plugins.host.reload(greeter.id()).unwrap();

        let refused = plugins.on_service(motd, &Args::default());

        let gone = Args::default().locale().text("plugin-command-gone");
        assert_eq!(refused.err(), Some(gone));
    }

    #[test]
    fn a_reload_rebuilds_the_commands_from_the_new_build() {
        let fixtures = fixtures("command-reload");
        let plugins = fixtures.load();
        let stock = CommandRegistry::new(crate::commands::stock_commands()).unwrap();
        let before = names(&command_defs(&plugins, &stock));
        fixtures.replace("greeter", "noop");
        let greeter = Arc::clone(&plugins.host.plugins()[0]);
        plugins.host.reload(greeter.id()).unwrap();

        let after = names(&command_defs(&plugins, &stock));

        let greeters =
            |nodes: &[String]| nodes.iter().any(|node| node.starts_with("plugin.greeter."));
        assert!(greeters(&before));
        assert!(!greeters(&after));
        assert!(after.contains(&"plugin.kill_counter.kills".to_owned()));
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

    const GIFT: &[&str] = &[LOGIN, COMMANDS, "game.write.grant_items", ADMIN_OP];

    fn later_gift(test: &str) -> (Fixtures, World, LaterReply) {
        gift_later(Fixtures::new(test).add("item_gift", "item_gift", GIFT, 0))
    }

    /// `gift` from player 10001 to 10002, in another world, so the plugin answers it later.
    fn gift_later(fixtures: Fixtures) -> (Fixtures, World, LaterReply) {
        let plugins = fixtures.load();
        let gift = plugin_command(&registry(&plugins), "gift");
        let (mut world, _) = world(&plugins, NOTHING);
        let player = spawn_player(&mut world, UID).unwrap();
        let to = Args::from_iter([("to", ArgValue::Int(10_002))]);

        let placeholder = run_world_command(&mut world, player, gift, &to).unwrap();
        let later = world.remove_resource::<LaterReply>();

        assert!(placeholder.lines.is_empty());
        (
            fixtures,
            world,
            later.expect("a gift to another world answers later"),
        )
    }

    fn granted(world: &mut World, asker: Option<u32>) {
        let granted = WitReply::Op(Ok(vec!["Granted.".into()]));
        let delivered = call_on(world, 0, asker, |instance| instance.on_reply(1, &granted));

        assert!(matches!(delivered, Some(Ok(()))));
    }

    #[tokio::test(start_paused = true)]
    async fn a_pending_command_answers_once_its_plugin_replies() {
        let (_fixtures, mut world, later) = later_gift("command-later");

        granted(&mut world, None);

        let reply = later.wait().await.unwrap();
        assert_eq!(render::plain(&reply), ["Sent 10002 the gift."]);
    }

    /// The answer to `fixture`'s `gift`, its op's reply delivered from another thread.
    async fn thread_gift(fixture: &str) -> Vec<String> {
        let fixtures = Fixtures::new(&format!("thread-gift-{fixture}"))
            .add(fixture, fixture, GIFT, 0)
            .threaded(fixture);
        let (_fixtures, mut world, later) = gift_later(fixtures);
        let asked = call(&mut world, 0, |instance| instance.kind());
        let Some(InstanceKind::Thread(asker)) = asked else {
            panic!("{fixture} runs on thread instances");
        };

        thread::scope(|scope| scope.spawn(|| granted(&mut world, Some(asker))).join())
            .expect("the reply is delivered");

        render::plain(&later.wait().await.unwrap())
    }

    #[tokio::test(start_paused = true)]
    async fn the_typescript_greeters_gift_answers_once_its_awaited_op_replies() {
        assert_eq!(thread_gift("greeter_ts").await, ["Sent 10002 the gift."]);
    }

    #[tokio::test(start_paused = true)]
    async fn the_python_greeters_gift_answers_once_its_awaited_op_replies() {
        assert_eq!(thread_gift("greeter_py").await, ["Sent 10002 the gift."]);
    }

    #[tokio::test(start_paused = true)]
    async fn the_csharp_greeters_gift_answers_once_its_awaited_op_replies() {
        assert_eq!(thread_gift("greeter_cs").await, ["Sent 10002 the gift."]);
    }

    #[tokio::test(start_paused = true)]
    async fn the_c_greeters_gift_answers_once_its_op_replies() {
        assert_eq!(thread_gift("greeter_c").await, ["Sent 10002 the gift."]);
    }

    /// A world of `plugins`, as world task `task`, whose player `uid` killed `kills` monsters.
    fn hunted(plugins: &Arc<GamePlugins>, uid: Uid, kills: usize, task: u64) -> (World, Entity) {
        let (mut world, registry) = world(plugins, NOTHING);
        world.resource_mut::<PluginWorld>().serve_as(task);
        world.init_resource::<EntityIndex>();
        let root = SceneRoot {
            id: SceneId(3),
            kind: SceneKind::BigWorld,
            owner: uid,
        };
        let scene = world.spawn(root).id();
        let player = spawn_player(&mut world, uid).unwrap();

        for _ in 0..kills {
            let death = MonsterDied {
                killer: Some(uid),
                owners: vec![uid],
                ..died(scene)
            };
            emit(&mut world, death);
        }

        let mut react = registry.build_react();
        settle(
            &mut world,
            registry.routes(),
            &mut react,
            SettleLimits::default(),
        );

        (world, player)
    }

    #[test]
    fn the_typescript_greeter_counts_kills_per_world_on_its_thread_instance() {
        let nodes = [LOGIN, MONSTER_DIED, COMMANDS, SYSTEM_MESSAGE];
        let fixtures = Fixtures::new("thread-kills")
            .add("greeter_ts", "greeter_ts", &nodes, 0)
            .threaded("greeter_ts");
        let plugins = fixtures.load();
        let kills = plugin_command(&registry(&plugins), "kills");

        // One killer in both, so only world-local rows can tell the counts apart.
        let (mut first, in_first) = hunted(&plugins, UID, 2, 1);
        let (mut second, in_second) = hunted(&plugins, UID, 1, 2);
        let twice = run_world_command(&mut first, in_first, kills, &Args::default());
        let once = run_world_command(&mut second, in_second, kills, &Args::default());

        assert_eq!(render::plain(&twice.unwrap()), ["10001 killed 2 monsters."]);
        assert_eq!(render::plain(&once.unwrap()), ["10001 killed 1 monsters."]);
    }

    #[test]
    fn the_csharp_demo_says_hello_to_the_console_and_to_a_player() {
        let fixtures = demo("command-demo-hello");
        let plugins = fixtures.load();
        let stock = CommandRegistry::new(crate::commands::stock_commands()).unwrap();
        let hello = command_defs(&plugins, &stock).pop().unwrap();
        let (handler, from_player) = parsed_with_handler(hello, "hello-world").unwrap();
        let Handler::Plugin(hello) = handler else {
            panic!("hello-world is not a plugin command");
        };
        let from_console = Args::default().with_caller(Caller::Operator);

        let to_player = plugins.on_service(hello, &from_player).unwrap();
        let to_console = plugins.on_service(hello, &from_console).unwrap();

        assert_eq!(render::plain(&to_player), ["Hello, player!"]);
        assert_eq!(render::plain(&to_console), ["Hello, console!"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_pending_command_fails_once_its_plugin_has_had_8_seconds() {
        let (_fixtures, _world, later) = later_gift("command-late");

        let reply = later.wait().await;

        let failure = "The plugin gave no answer within 8 seconds.";
        assert_eq!(reply.unwrap_err(), failure);
    }

    #[tokio::test(start_paused = true)]
    async fn the_console_hears_the_plugins_own_failure_before_its_timeout() {
        let (_fixtures, _world, later) = later_gift("command-track");
        let env = crate::runtime::testing::env(Registrar::new().finish().unwrap());
        let reply_timeout = ConsoleConfig::default().reply_timeout();
        let hooks = GameHooks::new(env, Lang::En, reply_timeout);

        let waited = async move { later.wait().await.map_err(AdminError::BadArgument) };
        let ran = hooks.track(Box::pin(waited)).await;

        let failure = no_answer(Locale::default());
        assert_eq!(ran.unwrap_err(), AdminError::BadArgument(failure));
    }

    #[test]
    fn a_service_command_left_pending_fails_at_its_deadline() {
        let (reply, answered) = mpsc::channel();
        reply.send(Ok(CommandReply::Pending)).unwrap();
        let deadline = Instant::now() + Duration::from_millis(10);

        let reply = first_output(&answered, deadline, Locale::default());

        assert_eq!(reply.unwrap_err(), no_answer(Locale::default()));
    }

    #[test]
    fn the_reply_window_closes_before_the_console_or_the_router_gives_up() {
        // Time a routed line may spend before its world starts waiting on the plugin.
        const ROUTING: Duration = Duration::from_secs(2);

        let console = ConsoleConfig::default().reply_timeout();

        assert!(REPLY_TIMEOUT + ROUTING <= console);
        assert!(REPLY_TIMEOUT + ROUTING <= RUN_TIMEOUT);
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

        let reply = answer(Ok(CommandReply::Output(output)), Locale::default()).unwrap();

        let expected = Reply::warning(Text::new().plain("Kills: ").value("2"));
        assert_eq!(reply, expected);
        assert!(answer(Ok(CommandReply::Pending), Locale::default()).is_err());
    }
}
