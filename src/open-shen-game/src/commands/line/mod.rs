pub(crate) mod handler;
pub(crate) mod hooks;
pub(crate) mod registry;
pub(crate) mod remote;
pub(crate) mod world;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};
use std::time::Duration;

use open_shen_command_dispatch::{Dispatcher, Executed, Line, Remembers, TargetChange};
use open_shen_commands::{HelpLayout, PlayerSpec, Reply, Suggestions};
use open_shen_commands::{OnlinePlayer, Players};
use open_shen_resources::Lang;
use open_shen_transport::admin::{AdminError, Caller};
use open_shen_types::{PermissionSet, Uid};
use tracing::warn;

use crate::coop::Target;
use crate::runtime::RuntimeEnv;
use hooks::{GameHooks, lang_of};

/// The console for stdin and worlds.
///
/// Weak, because `Console` holds the env that holds this.
#[derive(Clone, Default)]
pub struct ConsoleHandle(Arc<OnceLock<Weak<Console>>>);

pub(crate) struct Console {
    pub env: RuntimeEnv,
    /// `[game.console] language`, for a caller who names none.
    lang: Lang,
    dispatcher: Dispatcher<GameHooks>,
    targets: TargetMemories,
}

impl ConsoleHandle {
    pub(crate) fn attach(&self, console: &Arc<Console>) {
        if self.0.set(Arc::downgrade(console)).is_err() {
            warn!("the console was attached twice; the first game keeps it");
        }
    }

    /// `None` before `run` serves and once it has returned.
    pub(crate) fn get(&self) -> Option<Arc<Console>> {
        self.0.get().and_then(Weak::upgrade)
    }

    /// A stdin line: the operator holds every node and reads names in the config language.
    pub async fn run_operator_line(&self, line: &str, remembered: Option<PlayerSpec>) -> Executed {
        let Some(console) = self.get() else {
            return not_serving();
        };

        let all = PermissionSet::all();
        let line = operator_line(&console, line, remembered, &all);

        console.execute(line).await
    }

    /// What the operator may type at `cursor`, a byte offset into `text`.
    pub(crate) fn suggest(
        &self,
        text: &str,
        cursor: usize,
        remembered: Option<PlayerSpec>,
        players: &dyn Players,
    ) -> Suggestions {
        let Some(console) = self.get() else {
            return Suggestions::default();
        };

        let all = PermissionSet::all();
        let line = operator_line(&console, text, remembered, &all);

        console.dispatcher.suggest_with(&line, cursor, players)
    }

    /// The players `suggest` completes now; nobody before `run` serves.
    pub(crate) async fn players(&self) -> Box<dyn Players + Send + Sync> {
        match self.get() {
            Some(console) => console.dispatcher.players().await,
            None => Box::new(NoPlayers),
        }
    }
}

/// Nobody online: the console before its first gather, or a routed world command.
pub(crate) struct NoPlayers;

impl Players for NoPlayers {
    fn online(&self, _: &str) -> Vec<OnlinePlayer> {
        Vec::new()
    }

    fn known(&self, _: Uid) -> bool {
        false
    }
}

fn operator_line<'a>(
    console: &Console,
    text: &'a str,
    remembered: Option<PlayerSpec>,
    all: &'a PermissionSet,
) -> Line<'a> {
    Line {
        caller: Caller::Console { server: console.env.broker.identity().id },
        permissions: all,
        remembered,
        remembers: Remembers::Target,
        language: Some(console.lang.suffix()),
        help: HelpLayout::Terminal,
        text,
    }
}

/// One player's remembered `target`, kept by the frontend their lines come through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TargetMemory(Option<PlayerSpec>);

impl TargetMemory {
    pub(crate) fn get(self) -> Option<PlayerSpec> {
        self.0
    }

    pub(crate) fn apply(&mut self, change: TargetChange) {
        match change {
            TargetChange::Keep => {}
            TargetChange::Set(target) => self.0 = Some(target),
            TargetChange::Clear => self.0 = None,
        }
    }
}

/// Held for a whole line, so a `target` line reaches the next one.
pub(crate) type SharedTarget = Arc<tokio::sync::Mutex<TargetMemory>>;

/// Each uid's `target`, kept across moves inside this game but not to another game.
#[derive(Default)]
pub(crate) struct TargetMemories(Mutex<HashMap<Uid, SharedTarget>>);

impl TargetMemories {
    pub(crate) fn of(&self, uid: Uid) -> SharedTarget {
        let mut memories = self.0.lock().unwrap_or_else(PoisonError::into_inner);

        memories.entry(uid).or_default().clone()
    }

    /// At a login or a departure: only a transfer keeps the uid's memory.
    pub(crate) fn forget_unless_transfer(&self, uid: Uid, transfer: Option<Target>) {
        if transfer.is_none() {
            let mut memories = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            memories.remove(&uid);
        }
    }
}

/// What a frontend answers when no console is attached.
pub(crate) fn not_serving() -> Executed {
    let error = AdminError::Unavailable("game".to_owned());

    Executed::failed(
        Reply::error(
            "The game is not accepting commands right now. Wait until the game is running, \
             then try again.",
        ),
        error,
    )
}

impl Console {
    pub(crate) fn new(env: RuntimeEnv, lang: Lang, reply_timeout: Duration) -> Self {
        let trees = env.commands.get().trees().clone();
        let hooks = GameHooks::new(env.clone(), lang, reply_timeout);
        let dispatcher = Dispatcher::new(trees, hooks, env.broker.clone());

        Self {
            env,
            lang,
            dispatcher,
            targets: TargetMemories::default(),
        }
    }

    pub(crate) fn dispatcher(&self) -> &Dispatcher<GameHooks> {
        &self.dispatcher
    }

    pub(crate) fn targets(&self) -> &TargetMemories {
        &self.targets
    }

    /// The one path every frontend awaits.
    pub(crate) async fn execute(&self, line: Line<'_>) -> Executed {
        self.dispatcher.execute(self.spoken(line)).await
    }

    /// `execute` for `admin.run`, where a line that ran nothing gets a row too.
    pub(crate) async fn execute_audited(&self, line: Line<'_>) -> Executed {
        self.dispatcher.execute_audited(self.spoken(line)).await
    }

    /// The language a caller's code names, else the console's.
    pub(crate) fn lang_of(&self, code: Option<&str>) -> Lang {
        code.and_then(lang_of).unwrap_or(self.lang)
    }

    /// The line in the console's language when it names none, so a routed op carries one.
    fn spoken<'a>(&self, line: Line<'a>) -> Line<'a> {
        let language = line.language.or(Some(self.lang.suffix()));

        Line { language, ..line }
    }

    pub(crate) async fn suggest(&self, line: &Line<'_>, cursor: usize) -> Suggestions {
        self.dispatcher.suggest(line, cursor).await
    }

    /// Replaces the other games' commands from node's table.
    pub(crate) async fn refresh(&self) {
        self.dispatcher.refresh().await;
    }
}

#[cfg(test)]
mod tests {
    use open_shen_commands::{ArgType, CommandTree, TargetRule, arg, command, literal, player};
    use open_shen_resources::{MainQuestRow, QuestTables, ResourcePack, SubQuestRow, Table};
    use open_shen_transport::admin::{
        AdminCommandReq, AdminCommandRsp, CallerInfo, QuestAction, QuestContentList,
        QuestStepState, RunCommandReq, admin_op,
    };
    use open_shen_transport::catalogue::{game, node, sdk};
    use open_shen_transport::proto::{
        AccountInfo, AppendAuditRsp, AuditEntry, CommandInfo, CommandTargetRule, GetAccountRsp,
        ListCommandsRsp, ListOnlineReq, ListOnlineRsp, LocatePlayersRsp, PlayerLocation,
        PlayerNickname, PlayerPresence, RegisteredCommand, SetPermissionsRsp,
    };
    use open_shen_transport::proto::{
        AppendAuditReq, CommandServersReq, CommandServersRsp, ListCommandsReq,
    };
    use open_shen_transport::{
        Broker, BrokerConfig, Delivery, Identity, InProcessBus, QueueGroup, Region, Scope,
        ServerId, Service, ServiceKind,
    };
    use open_shen_types::{MainQuestId, PermissionNode, QuestId, Uid};

    use super::handler::{CommandTrees, Handler};
    use super::*;
    use crate::config::LoginSaveConfig;
    use crate::runtime::RuntimeConfig;
    use crate::runtime::testing::{GAME, empty_registry, env_on, game_broker, test_pack, within};

    fn broker(bus: &InProcessBus, scope: Scope, kind: ServiceKind) -> Broker {
        let identity = Identity::new(scope, kind, GAME).unwrap();
        let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();

        Broker::in_process(bus, identity, &config)
    }

    fn region(bus: &InProcessBus, kind: ServiceKind) -> Broker {
        broker(bus, Scope::Region(Region::new("dev").unwrap()), kind)
    }

    fn group(kind: ServiceKind) -> Delivery {
        Delivery::Queue(QueueGroup::service(kind))
    }

    async fn audits(bus: &InProcessBus) -> Service<AppendAuditReq, AppendAuditRsp> {
        let sdk_broker = broker(bus, Scope::Global, ServiceKind::Sdk);
        let append = sdk_broker.route(&sdk::AUDIT_APPEND);

        sdk_broker
            .serve(&append, group(ServiceKind::Sdk))
            .await
            .unwrap()
    }

    fn console(game: Broker, reply_timeout: Duration) -> Arc<Console> {
        let login_save = LoginSaveConfig::default();
        let (env, _saves) = env_on(empty_registry(), RuntimeConfig::default(), game, login_save);

        Arc::new(Console::new(env, Lang::En, reply_timeout))
    }

    /// `line` from `caller` holding `held`, on its own task so the test can answer the broker.
    fn spawn_line(
        console: &Arc<Console>,
        caller: Caller,
        held: &str,
        line: &'static str,
    ) -> tokio::task::JoinHandle<Executed> {
        let (console, held) = (console.clone(), PermissionSet::parse(held).unwrap());
        tokio::spawn(async move {
            let line = Line {
                caller,
                permissions: &held,
                remembered: None,
                remembers: Remembers::Target,
                language: None,
                help: HelpLayout::Unpaged,
                text: line,
            };
            console.execute(line).await
        })
    }

    /// The next audit row, answered.
    async fn next_row(audits: &mut Service<AppendAuditReq, AppendAuditRsp>) -> AuditEntry {
        let audit = within(audits.next()).await.unwrap();
        let entry = audit.message.entry.clone().unwrap();
        audit.reply(&AppendAuditRsp::default()).await.unwrap();

        entry
    }

    async fn no_more_rows(audits: &mut Service<AppendAuditReq, AppendAuditRsp>) {
        let second = tokio::time::timeout(Duration::from_millis(50), audits.next()).await;
        assert!(second.is_err(), "one row only");
    }

    #[test]
    fn a_target_is_remembered_until_target_off() {
        let mut memory = TargetMemory::default();

        let other = PlayerSpec::Uid(Uid(100_000_002));

        memory.apply(TargetChange::Set(other));
        memory.apply(TargetChange::Keep);
        let kept = memory.get();
        memory.apply(TargetChange::Clear);

        assert_eq!(kept, Some(other));
        assert_eq!(memory.get(), None);
    }

    #[test]
    fn a_transfer_keeps_the_target_and_a_fresh_login_or_logout_drops_it() {
        let memories = TargetMemories::default();
        let uid = Uid(100_000_001);
        let other = PlayerSpec::Uid(Uid(100_000_002));
        let remembered = || memories.of(uid).try_lock().unwrap().get();
        let set = || {
            memories
                .of(uid)
                .try_lock()
                .unwrap()
                .apply(TargetChange::Set(other))
        };

        set();
        memories.forget_unless_transfer(uid, Some(Target::Home(uid)));
        let transferred = remembered();
        memories.forget_unless_transfer(uid, None);
        let fresh = remembered();

        assert_eq!((transferred, fresh), (Some(other), None));
    }

    #[tokio::test]
    async fn a_command_past_the_reply_deadline_still_writes_its_audit_row() {
        let (bus, game) = game_broker();
        let node = region(&bus, ServiceKind::Node);
        let locate = node.route(&node::PLAYER_LOCATE);
        let mut locates = node.serve(&locate, group(ServiceKind::Node)).await.unwrap();
        let mut audits = audits(&bus).await;
        let console = console(game, Duration::from_millis(50));
        let operator = Caller::Console { server: GAME };

        let ran = spawn_line(&console, operator, "*", "heal @100000001");
        let executed = within(ran).await.unwrap();

        assert_eq!(
            executed.error,
            Some(AdminError::Timeout("command".to_owned()))
        );
        assert_eq!(console.env.audits.len(), 1, "the drain holds it");
        let asked = within(locates.next()).await.unwrap();
        let _ = asked.reply(&LocatePlayersRsp::default()).await;
        let entry = next_row(&mut audits).await;
        assert_eq!((entry.op.as_str(), entry.target_uid), ("heal", 100_000_001));
        assert_eq!(
            (entry.line.as_str(), entry.canonical_line.as_str()),
            ("heal @100000001", "heal @100000001")
        );
    }

    #[tokio::test]
    async fn a_routed_op_carries_the_lines_language_to_the_targets_game() {
        let (bus, game) = game_broker();
        let node = region(&bus, ServiceKind::Node);
        let locate = node.route(&node::PLAYER_LOCATE);
        let mut locates = node.serve(&locate, group(ServiceKind::Node)).await.unwrap();
        let other = ServerId::new(2).unwrap();
        let dev = Scope::Region(Region::new("dev").unwrap());
        let identity = Identity::new(dev, ServiceKind::Game, other).unwrap();
        let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
        let target = Broker::in_process(&bus, identity, &config);
        let route = target.route_to(&game::ADMIN_COMMAND, other);
        let mut commands: Service<AdminCommandReq, AdminCommandRsp> =
            target.serve(&route, Delivery::Fanout).await.unwrap();
        let mut audits = audits(&bus).await;
        let console = console(game, Duration::from_secs(10));
        let located = LocatePlayersRsp {
            players: vec![PlayerLocation {
                uid: 100_000_001,
                presence: PlayerPresence::ONLINE,
                game_id: other.get(),
                ..PlayerLocation::default()
            }],
            ..LocatePlayersRsp::default()
        };

        let ran = tokio::spawn(async move {
            let held =
                PermissionSet::parse("command.give,command.give.others,-command.tp").unwrap();
            let line = Line {
                caller: Caller::Console { server: GAME },
                permissions: &held,
                remembered: None,
                remembers: Remembers::Target,
                language: Some("CHS"),
                help: HelpLayout::Unpaged,
                text: "give @100000001 202",
            };
            console.execute(line).await
        });
        let asked = within(locates.next()).await.unwrap();
        asked.reply(&located).await.unwrap();
        let routed = within(commands.next()).await.unwrap();
        let caller = routed.message.caller.clone().unwrap_or_default();
        routed.reply(&AdminCommandRsp::default()).await.unwrap();
        next_row(&mut audits).await;

        assert_eq!(within(ran).await.unwrap().error, None);
        assert_eq!(caller.language, "CHS");
        let grants = "-command.tp,command.give,command.give.others";
        assert_eq!(caller.grants.as_deref(), Some(grants));
    }

    #[tokio::test]
    async fn the_quest_book_subcommands_route_their_op_for_at_s_on_their_own_grants() {
        let (bus, game) = game_broker();
        let node = region(&bus, ServiceKind::Node);
        let locate = node.route(&node::PLAYER_LOCATE);
        let mut locates = node.serve(&locate, group(ServiceKind::Node)).await.unwrap();
        let other = ServerId::new(2).unwrap();
        let dev = Scope::Region(Region::new("dev").unwrap());
        let identity = Identity::new(dev, ServiceKind::Game, other).unwrap();
        let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
        let target = Broker::in_process(&bus, identity, &config);
        let route = target.route_to(&game::ADMIN_COMMAND, other);
        let mut commands: Service<AdminCommandReq, AdminCommandRsp> =
            target.serve(&route, Delivery::Fanout).await.unwrap();
        let mut audits = audits(&bus).await;
        let login_save = LoginSaveConfig::default();
        let (mut env, _saves) =
            env_on(empty_registry(), RuntimeConfig::default(), game, login_save);
        env.data = Arc::new(quest_pack());
        let console = Arc::new(Console::new(env, Lang::En, Duration::from_secs(10)));
        let me = Uid(100_000_001);
        let located = LocatePlayersRsp {
            players: vec![PlayerLocation {
                uid: me.0,
                presence: PlayerPresence::ONLINE,
                game_id: other.get(),
                ..PlayerLocation::default()
            }],
            ..LocatePlayersRsp::default()
        };

        let (no_state, no_list) = (QuestStepState::default(), QuestContentList::default());
        let lines = [
            (
                "quest fail @s 35104",
                "fail",
                QuestAction::FAIL,
                35104,
                0,
                0,
                no_state,
                no_list,
            ),
            (
                "quest rollback @s 351",
                "rollback",
                QuestAction::ROLLBACK,
                351,
                0,
                0,
                no_state,
                no_list,
            ),
            (
                "quest var @s 351 39 -2",
                "var",
                QuestAction::VAR,
                351,
                39,
                -2,
                no_state,
                no_list,
            ),
            (
                "quest global @s 1001 2",
                "global",
                QuestAction::GLOBAL,
                1001,
                0,
                2,
                no_state,
                no_list,
            ),
            (
                "quest state @s 35104 failed",
                "state",
                QuestAction::STATE,
                35104,
                0,
                0,
                QuestStepState::FAILED,
                no_list,
            ),
            (
                "quest content @s 35104 fail 2 30",
                "content",
                QuestAction::CONTENT,
                35104,
                2,
                30,
                no_state,
                QuestContentList::FAIL,
            ),
        ];
        for (line, sub, action, quest_id, index, value, state, list) in lines {
            let mut held = format!("command.quest.{sub}");
            if sub == "state" {
                held.push_str(",command.quest.force");
            }
            let ran = spawn_line(&console, Caller::Player(me), &held, line);
            let asked = within(locates.next()).await.unwrap();
            asked.reply(&located).await.unwrap();
            let routed = within(commands.next()).await.unwrap();
            let (uid, op) = (
                routed.message.uid,
                routed.message.op.clone().and_then(|op| op.op),
            );
            routed.reply(&AdminCommandRsp::default()).await.unwrap();
            next_row(&mut audits).await;

            assert_eq!(within(ran).await.unwrap().error, None, "{line}");
            assert_eq!(uid, me.0, "{line}");
            let Some(admin_op::Op::Quest(quest)) = op else {
                panic!("{line} routed {op:?}");
            };
            assert_eq!(
                (quest.action, quest.quest_id, quest.index, quest.value),
                (action, quest_id, index, value),
                "{line}"
            );
            assert_eq!((quest.state, quest.list), (state, list), "{line}");
        }
    }

    /// Main 351 and its step 35104, which the quest lookups check a decimal id against.
    fn quest_pack() -> ResourcePack {
        let main = MainQuestRow { id: MainQuestId(351), ..MainQuestRow::default() };
        let step = SubQuestRow {
            id: QuestId(35104),
            main: MainQuestId(351),
            ..SubQuestRow::default()
        };
        let mut pack = test_pack();
        pack.set_quest(QuestTables::new(
            Table::from_rows("mains", vec![main]).unwrap(),
            Table::from_rows("subs", vec![step]).unwrap(),
            Table::default(),
            Table::default(),
        ));

        pack
    }

    #[tokio::test]
    async fn a_refusal_writes_one_audit_row_naming_its_target() {
        let (bus, game) = game_broker();
        let mut audits = audits(&bus).await;
        let console = console(game, Duration::from_secs(10));
        let player = Caller::Player(Uid(100_000_001));

        let refused = spawn_line(&console, player, "", "HEAL @100000002");
        let entry = next_row(&mut audits).await;

        let executed = within(refused).await.unwrap();
        let heal = AdminError::PermissionDenied("command.heal".to_owned());
        assert_eq!(executed.error, Some(heal));
        assert_eq!(
            executed.lines()[0],
            "Error: There is no command called \"HEAL\". Did you mean help?"
        );
        assert_eq!(
            (entry.op.as_str(), entry.line.as_str()),
            ("heal", "HEAL @100000002")
        );
        assert_eq!(
            (entry.target_uid, entry.canonical_line.as_str()),
            (100_000_002, "heal @100000002")
        );
        assert_eq!(
            entry.outcome,
            "You do not have the permission command.heal, which this request needs."
        );
        no_more_rows(&mut audits).await;
    }

    #[tokio::test]
    async fn a_negated_node_refuses_what_a_wildcard_grants() {
        let (bus, game) = game_broker();
        let mut audits = audits(&bus).await;
        let console = console(game, Duration::from_secs(10));
        let player = Caller::Player(Uid(100_000_001));

        let refused = spawn_line(&console, player, "command.*,-command.give", "give 202 1");
        let entry = next_row(&mut audits).await;

        let executed = within(refused).await.unwrap();
        let give = AdminError::PermissionDenied("command.give".to_owned());
        assert_eq!(executed.error, Some(give));
        assert_eq!(entry.op, "give");
    }

    #[tokio::test]
    async fn aiming_at_another_player_without_the_others_grant_is_refused_with_its_row() {
        let (bus, game) = game_broker();
        let mut audits = audits(&bus).await;
        let console = console(game, Duration::from_secs(10));
        let player = Caller::Player(Uid(100_000_001));

        let refused = spawn_line(&console, player, "command.heal", "heal @100000002");
        let entry = next_row(&mut audits).await;

        let executed = within(refused).await.unwrap();
        let others = AdminError::PermissionDenied("command.heal.others".to_owned());
        assert_eq!(executed.error, Some(others));
        assert_eq!(
            (entry.target_uid, entry.canonical_line.as_str()),
            (100_000_002, "heal @100000002")
        );
    }

    #[tokio::test]
    async fn teleporting_to_another_player_without_the_others_grant_is_refused_with_its_row() {
        let (bus, game) = game_broker();
        let mut audits = audits(&bus).await;
        let console = console(game, Duration::from_secs(10));
        let player = Caller::Player(Uid(100_000_001));

        let refused = spawn_line(&console, player, "command.tp", "tp @s @100000002");
        let entry = next_row(&mut audits).await;

        let executed = within(refused).await.unwrap();
        let others = AdminError::PermissionDenied("command.tp.others".to_owned());
        assert_eq!(executed.error, Some(others));
        assert_eq!(
            (entry.target_uid, entry.canonical_line.as_str()),
            (100_000_001, "tp @100000001 @100000002")
        );
    }

    #[tokio::test]
    async fn the_others_refusal_comes_before_a_tilde_is_read() {
        let (bus, game) = game_broker();
        let mut audits = audits(&bus).await;
        let console = console(game, Duration::from_secs(10));
        let player = Caller::Player(Uid(100_000_001));

        let refused = spawn_line(&console, player, "command.tp", "tp @100000002 ~ ~10 ~");
        next_row(&mut audits).await;

        let executed = within(refused).await.unwrap();
        let others = AdminError::PermissionDenied("command.tp.others".to_owned());
        assert_eq!(executed.error, Some(others));
    }

    #[tokio::test]
    async fn a_typed_target_beats_the_target_uid_of_an_admin_line() {
        let (bus, game) = game_broker();
        let mut audits = audits(&bus).await;
        let console = console(game, Duration::from_secs(10));
        let request = RunCommandReq {
            caller: Some(CallerInfo::from(&Caller::Token("ops".to_owned()))),
            permissions: "command.give".to_owned(),
            target_uid: 100_000_001,
            line: "give @100000002 202 1".to_owned(),
            ..RunCommandReq::default()
        };

        let refused =
            tokio::spawn(async move { crate::admin::serve::run(&console, &request).await });
        let entry = next_row(&mut audits).await;

        let others = AdminError::PermissionDenied("command.give.others".to_owned());
        assert_eq!(within(refused).await.unwrap(), Err(others));
        assert_eq!(
            (entry.target_uid, entry.canonical_line.as_str()),
            (100_000_002, "give @100000002 202 1")
        );
    }

    #[tokio::test]
    async fn an_admin_target_line_is_refused_since_the_caller_keeps_its_own() {
        let (bus, game) = game_broker();
        let mut audits = audits(&bus).await;
        let console = console(game, Duration::from_secs(10));
        let memory = "Nothing here remembers a target. Add @<uid> to each line instead.";

        let lines = [
            ("target @100000002", "run target"),
            ("t @100000002", "run t"),
            ("target off", "run target"),
        ];

        for (line, op) in lines {
            let request = RunCommandReq {
                caller: Some(CallerInfo::from(&Caller::Token("ops".to_owned()))),
                permissions: "*".to_owned(),
                target_uid: 100_000_001,
                line: line.to_owned(),
                ..RunCommandReq::default()
            };
            let console = console.clone();

            let refused =
                tokio::spawn(async move { crate::admin::serve::run(&console, &request).await });
            let entry = next_row(&mut audits).await;

            let refused = within(refused).await.unwrap();
            assert_eq!(
                refused,
                Err(AdminError::BadArgument(memory.to_owned())),
                "{line}"
            );
            assert_eq!(
                (entry.op.as_str(), entry.outcome.as_str()),
                (op, memory),
                "{line}"
            );
        }
    }

    #[tokio::test]
    async fn an_admin_suggestion_completes_the_commands_the_token_may_run() {
        let (_bus, game) = game_broker();
        let console = console(game, Duration::from_secs(10));
        let held = PermissionSet::parse("command.give").unwrap();
        let line = Line {
            caller: Caller::Token("ops".to_owned()),
            permissions: &held,
            remembered: None,
            remembers: Remembers::Nothing,
            language: None,
            help: HelpLayout::Terminal,
            text: "g",
        };

        let suggested = console.suggest(&line, 1).await;

        let inserts: Vec<&str> = suggested
            .items
            .iter()
            .map(|item| item.insert.as_str())
            .collect();
        assert!(inserts.contains(&"give"), "{inserts:?}");
        assert!(!inserts.contains(&"godmode"), "{inserts:?}");
        assert_eq!(suggested.range, 0..1);
    }

    #[tokio::test]
    async fn an_operator_line_without_a_target_is_refused_before_anything_runs() {
        let (bus, game) = game_broker();
        let mut audits = audits(&bus).await;
        let console = console(game, Duration::from_secs(10));
        let operator = Caller::Console { server: GAME };

        let executed = within(spawn_line(&console, operator, "*", "give 202"))
            .await
            .unwrap();

        assert!(matches!(executed.error, Some(AdminError::BadArgument(_))));
        no_more_rows(&mut audits).await;
    }

    #[tokio::test]
    async fn a_local_run_writes_one_audit_row() {
        let (bus, game) = game_broker();
        let mut audits = audits(&bus).await;
        let console = console(game, Duration::from_secs(10));
        let operator = Caller::Console { server: GAME };

        let ran = spawn_line(&console, operator, "*", "quest-report live");
        let entry = next_row(&mut audits).await;

        let executed = within(ran).await.unwrap();
        let lines = executed.lines();
        assert!(
            lines[0].starts_with("pack 7.2.0: 0 main quests"),
            "{lines:?}"
        );
        assert_eq!(
            (entry.op.as_str(), entry.target_uid, entry.outcome.as_str()),
            ("quest-report", 0, "ok")
        );
        assert_eq!(entry.canonical_line, "quest-report live");
        no_more_rows(&mut audits).await;
    }

    #[tokio::test]
    async fn a_line_typed_by_alias_is_audited_by_the_commands_name() {
        let (bus, game) = game_broker();
        let mut audits = audits(&bus).await;
        let console = console(game, Duration::from_secs(10));
        let operator = Caller::Console { server: GAME };

        let ran = spawn_line(&console, operator, "*", "questreport LIVE");
        let entry = next_row(&mut audits).await;

        within(ran).await.unwrap();
        assert_eq!(
            (entry.op.as_str(), entry.canonical_line.as_str()),
            ("quest-report", "quest-report live")
        );
    }

    #[tokio::test]
    async fn an_admin_line_that_runs_nothing_still_writes_a_row() {
        let (bus, game) = game_broker();
        let mut audits = audits(&bus).await;
        let console = console(game, Duration::from_secs(10));
        let token = Caller::Token("ops".to_owned());

        let ran = tokio::spawn({
            let console = console.clone();
            async move {
                let all = PermissionSet::all();
                let line = Line {
                    caller: token,
                    permissions: &all,
                    remembered: None,
                    remembers: Remembers::Nothing,
                    language: None,
                    help: HelpLayout::Terminal,
                    text: "give",
                };
                console.execute_audited(line).await
            }
        });
        let entry = next_row(&mut audits).await;

        let executed = within(ran).await.unwrap();
        assert!(matches!(executed.error, Some(AdminError::BadArgument(_))));
        assert_eq!(
            (entry.op.as_str(), entry.line.as_str()),
            ("run give", "give")
        );
        no_more_rows(&mut audits).await;
    }

    #[tokio::test]
    async fn an_account_call_passes_the_callers_own_set_as_held() {
        let (bus, game) = game_broker();
        let sdk_broker = broker(&bus, Scope::Global, ServiceKind::Sdk);
        let get = sdk_broker.route(&sdk::ACCOUNT_GET);
        let mut gets = sdk_broker
            .serve(&get, group(ServiceKind::Sdk))
            .await
            .unwrap();
        let set = sdk_broker.route(&sdk::ACCOUNT_SET_PERMISSIONS);
        let mut sets = sdk_broker
            .serve(&set, group(ServiceKind::Sdk))
            .await
            .unwrap();
        let mut audits = audits(&bus).await;
        let console = console(game, Duration::from_secs(10));
        let account = |permissions: &str| AccountInfo {
            account_id: 7,
            permissions: permissions.to_owned(),
            ..AccountInfo::default()
        };

        let player = Caller::Player(Uid(100_000_001));
        let held = "admin.account.permissions.*,command.give";

        let refused = spawn_line(&console, player, held, "permission set 7 command.*");
        let asked = within(gets.next()).await.unwrap();
        let current = GetAccountRsp {
            account: Some(account("")),
            ..GetAccountRsp::default()
        };

        asked.reply(&current).await.unwrap();
        next_row(&mut audits).await;
        let refused = within(refused).await.unwrap();

        let operator = Caller::Console { server: GAME };
        let granted = spawn_line(&console, operator, "*", "permission set 7 command.quest");
        let asked = within(gets.next()).await.unwrap();
        asked.reply(&current).await.unwrap();
        let written = within(sets.next()).await.unwrap();
        let rsp = SetPermissionsRsp {
            account: Some(account(&written.message.permissions)),
            ..SetPermissionsRsp::default()
        };

        written.reply(&rsp).await.unwrap();
        let row = next_row(&mut audits).await;
        let granted = within(granted).await.unwrap();

        assert_eq!(
            refused.lines(),
            ["Error: You do not have the permission command.*, which this request needs."]
        );
        let warnings = PermissionSet::parse("command.quest")
            .unwrap()
            .exact_command_warnings();
        assert!(!warnings.is_empty());
        let mut holds = vec!["Account 7 now holds command.quest.".to_owned()];
        holds.extend(warnings);
        assert_eq!(granted.lines(), holds);
        assert_eq!(
            (row.line.as_str(), row.canonical_line.as_str()),
            (
                "permission set 7 command.quest",
                "permission set 7 \"command.quest\""
            )
        );
    }

    /// Node's online table, answering every `ListOnline` with `players` as uid and nickname.
    async fn online(bus: &InProcessBus) -> Service<ListOnlineReq, ListOnlineRsp> {
        let node = region(bus, ServiceKind::Node);
        let route = node.route(&node::PLAYER_ONLINE);

        node.serve(&route, group(ServiceKind::Node)).await.unwrap()
    }

    async fn answer_online(
        online: &mut Service<ListOnlineReq, ListOnlineRsp>,
        players: &[(u32, &str)],
    ) {
        let players = players
            .iter()
            .map(|&(uid, nickname)| PlayerNickname {
                uid,
                nickname: nickname.to_owned(),
                ..PlayerNickname::default()
            })
            .collect();
        let asked = within(online.next()).await.unwrap();
        asked
            .reply(&ListOnlineRsp { players, ..ListOnlineRsp::default() })
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn target_with_a_nickname_or_a_bare_uid_remembers_the_online_players_uid() {
        let (bus, game) = game_broker();
        let mut online = online(&bus).await;
        let console = console(game, Duration::from_secs(10));
        let operator = Caller::Console { server: GAME };

        let by_name = spawn_line(&console, operator.clone(), "*", "target lUMINE");
        answer_online(&mut online, &[(100_000_002, "Lumine")]).await;
        let by_name = within(by_name).await.unwrap();
        let by_uid = within(spawn_line(&console, operator, "*", "target 100000002"))
            .await
            .unwrap();

        let lumine = TargetChange::Set(PlayerSpec::Uid(Uid(100_000_002)));
        assert_eq!(by_name.target, lumine);
        assert_eq!(by_uid.target, lumine);
    }

    #[tokio::test]
    async fn at_a_runs_the_line_once_per_online_player_and_folds_the_replies() {
        let (bus, game) = game_broker();
        let mut online = online(&bus).await;
        let node = region(&bus, ServiceKind::Node);
        let locate = node.route(&node::PLAYER_LOCATE);
        let mut locates = node.serve(&locate, group(ServiceKind::Node)).await.unwrap();
        let mut audits = audits(&bus).await;
        let console = console(game, Duration::from_secs(10));
        let operator = Caller::Console { server: GAME };

        let ran = spawn_line(&console, operator, "*", "heal @a");
        answer_online(
            &mut online,
            &[(100_000_001, "Lumine"), (100_000_002, "Aether")],
        )
        .await;
        for _ in 0..2 {
            let asked = within(locates.next()).await.unwrap();
            asked.reply(&LocatePlayersRsp::default()).await.unwrap();
        }
        let rows = [next_row(&mut audits).await, next_row(&mut audits).await];

        let executed = within(ran).await.unwrap();
        assert_eq!(
            executed.lines(),
            [
                "Error: The command failed for all 2 players.",
                "Player 100000001 is offline. This command needs an online player.",
                "Player 100000002 is offline. This command needs an online player.",
            ]
        );
        let mut targets: Vec<u32> = rows.iter().map(|row| row.target_uid).collect();
        targets.sort_unstable();
        assert_eq!(targets, [100_000_001, 100_000_002]);
        assert!(rows.iter().all(|row| row.line == "heal @a"));
        no_more_rows(&mut audits).await;
    }

    #[tokio::test]
    async fn at_a_with_nobody_online_says_so_and_runs_nothing() {
        let (bus, game) = game_broker();
        let mut online = online(&bus).await;
        let mut audits = audits(&bus).await;
        let console = console(game, Duration::from_secs(10));
        let operator = Caller::Console { server: GAME };

        let ran = spawn_line(&console, operator, "*", "heal @a");
        answer_online(&mut online, &[]).await;

        let executed = within(ran).await.unwrap();
        assert_eq!(executed.lines(), ["No player is online."]);
        assert_eq!(executed.error, None);
        no_more_rows(&mut audits).await;
    }

    #[tokio::test]
    async fn at_a_reaching_other_players_needs_the_selector_grant() {
        let (bus, game) = game_broker();
        let mut online = online(&bus).await;
        let mut audits = audits(&bus).await;
        let console = console(game, Duration::from_secs(10));
        let player = Caller::Player(Uid(100_000_001));

        let held = "command.heal,command.heal.others";
        let refused = spawn_line(&console, player, held, "heal @a");
        answer_online(
            &mut online,
            &[(100_000_001, "Lumine"), (100_000_002, "Aether")],
        )
        .await;
        let entry = next_row(&mut audits).await;

        let executed = within(refused).await.unwrap();
        let many = AdminError::PermissionDenied("command.selector.many".to_owned());
        assert_eq!(executed.error, Some(many));
        assert_eq!(
            (entry.target_uid, entry.canonical_line.as_str()),
            (0, "heal @a")
        );
        no_more_rows(&mut audits).await;
    }

    /// Node locating every asked uid online on this game.
    async fn all_here(bus: &InProcessBus) {
        let node = region(bus, ServiceKind::Node);
        let locate = node.route(&node::PLAYER_LOCATE);
        let mut locates = node.serve(&locate, group(ServiceKind::Node)).await.unwrap();

        tokio::spawn(async move {
            while let Some(asked) = locates.next().await {
                let located = asked.message.uids.iter().map(|&uid| PlayerLocation {
                    uid,
                    presence: PlayerPresence::ONLINE,
                    game_id: GAME.get(),
                    ..PlayerLocation::default()
                });
                let located = LocatePlayersRsp {
                    players: located.collect(),
                    ..LocatePlayersRsp::default()
                };
                asked.reply(&located).await.unwrap();
            }
        });
    }

    #[tokio::test]
    async fn at_w_from_a_player_runs_the_line_for_everyone_in_their_world() {
        let (bus, game) = game_broker();
        all_here(&bus).await;
        let region_game = region(&bus, ServiceKind::Game);
        let command = region_game.route_to(&game::ADMIN_COMMAND, GAME);
        let mut commands = region_game.serve(&command, Delivery::Fanout).await.unwrap();
        let mut audits = audits(&bus).await;
        let console = console(game, Duration::from_secs(10));
        let player = Caller::Player(Uid(100_000_001));

        let held = "command.heal,command.heal.others,command.selector.many";
        let ran = spawn_line(&console, player, held, "heal @w");
        let members = within(commands.next()).await.unwrap();
        assert_eq!(members.message.uid, 100_000_001);
        let listed = AdminCommandRsp {
            output: vec!["100000001".to_owned(), "100000002".to_owned()],
            ..AdminCommandRsp::default()
        };
        members.reply(&listed).await.unwrap();
        let mut healed = Vec::new();
        for _ in 0..2 {
            let heal = within(commands.next()).await.unwrap();
            healed.push(heal.message.uid);
            let reply = AdminCommandRsp {
                output: vec!["healed 4 avatars".to_owned()],
                ..AdminCommandRsp::default()
            };
            heal.reply(&reply).await.unwrap();
        }
        let rows = [next_row(&mut audits).await, next_row(&mut audits).await];

        let executed = within(ran).await.unwrap();
        assert_eq!(
            executed.lines(),
            ["The command ran for 2 players.", "healed 4 avatars"]
        );
        healed.sort_unstable();
        assert_eq!(healed, [100_000_001, 100_000_002]);
        assert!(rows.iter().all(|row| row.op == "heal"));
        no_more_rows(&mut audits).await;
    }

    #[tokio::test]
    async fn an_operator_cannot_remember_at_w() {
        let (_bus, game) = game_broker();
        let console = console(game, Duration::from_secs(10));
        let operator = Caller::Console { server: GAME };

        let executed = within(spawn_line(&console, operator, "*", "target @w"))
            .await
            .unwrap();

        assert!(matches!(executed.error, Some(AdminError::BadArgument(_))));
        assert_eq!(executed.target, TargetChange::Keep);
    }

    #[tokio::test]
    async fn at_w_from_an_operator_needs_a_remembered_player() {
        let (bus, game) = game_broker();
        let mut audits = audits(&bus).await;
        let console = console(game, Duration::from_secs(10));
        let operator = Caller::Console { server: GAME };

        let executed = within(spawn_line(&console, operator, "*", "heal @w"))
            .await
            .unwrap();

        assert!(matches!(executed.error, Some(AdminError::BadArgument(_))));
        no_more_rows(&mut audits).await;
    }

    fn listing(names: &[&str]) -> ListCommandsRsp {
        let commands = names
            .iter()
            .map(|&name| RegisteredCommand {
                info: Some(CommandInfo {
                    name: name.to_owned(),
                    node: format!("command.{name}"),
                    target: CommandTargetRule::ONLINE,
                    ..CommandInfo::default()
                }),
                server_ids: vec![GAME.get()],
                ..RegisteredCommand::default()
            })
            .collect();
        ListCommandsRsp { commands, ..ListCommandsRsp::default() }
    }

    #[tokio::test]
    async fn another_games_command_typed_by_alias_routes_by_its_name() {
        let (bus, game) = game_broker();
        let node = region(&bus, ServiceKind::Node);
        let list = node.route(&node::COMMANDS_LIST);
        let mut lists: Service<ListCommandsReq, ListCommandsRsp> =
            node.serve(&list, group(ServiceKind::Node)).await.unwrap();
        let locate = node.route(&node::PLAYER_LOCATE);
        let mut locates = node.serve(&locate, group(ServiceKind::Node)).await.unwrap();
        let mut audits = audits(&bus).await;
        let console = console(game, Duration::from_secs(10));
        let mut rain = listing(&["rain"]);
        rain.commands[0].info.as_mut().unwrap().aliases = vec!["drizzle".to_owned()];

        let refresh = tokio::spawn({
            let console = console.clone();
            async move { console.refresh().await }
        });
        let asked = within(lists.next()).await.unwrap();
        asked.reply(&rain).await.unwrap();
        within(refresh).await.unwrap();

        let player = Caller::Player(Uid(100_000_001));
        let ran = spawn_line(&console, player, "command.rain", "drizzle 30");
        let asked = within(locates.next()).await.unwrap();
        asked.reply(&LocatePlayersRsp::default()).await.unwrap();
        let entry = next_row(&mut audits).await;

        within(ran).await.unwrap();
        assert_eq!(
            (entry.op.as_str(), entry.canonical_line.as_str()),
            ("rain", "rain @100000001 30")
        );
    }

    /// `snow fall <player> <depth>` as a game runs it; `deepest` tells two builds apart.
    fn snow_fall(deepest: i64) -> CommandTree<Handler> {
        let snow = command("snow", "command.snow")
            .target(TargetRule::Online)
            .then(
                literal("fall").then(
                    player().then(
                        arg("depth", ArgType::int(0, deepest))
                            .runs(Handler::World(|_, _, _| Ok(Reply::success("Snowed.")))),
                    ),
                ),
            );

        CommandTrees::new(vec![snow]).unwrap().commands()[0].clone()
    }

    #[tokio::test]
    async fn another_games_typed_command_routes_both_its_words_and_another_build_reparses_them() {
        let (bus, game) = game_broker();
        let node = region(&bus, ServiceKind::Node);
        let list = node.route(&node::COMMANDS_LIST);
        let mut lists: Service<ListCommandsReq, ListCommandsRsp> =
            node.serve(&list, group(ServiceKind::Node)).await.unwrap();
        let locate = node.route(&node::PLAYER_LOCATE);
        let mut locates = node.serve(&locate, group(ServiceKind::Node)).await.unwrap();
        let registered = node.route(&node::COMMAND_SERVERS);
        let mut servers: Service<CommandServersReq, CommandServersRsp> = node
            .serve(&registered, group(ServiceKind::Node))
            .await
            .unwrap();
        let other = ServerId::new(2).unwrap();
        let dev = Scope::Region(Region::new("dev").unwrap());
        let identity = Identity::new(dev, ServiceKind::Game, other).unwrap();
        let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
        let target = Broker::in_process(&bus, identity, &config);
        let route = target.route_to(&game::ADMIN_COMMAND, other);
        let mut commands: Service<AdminCommandReq, AdminCommandRsp> =
            target.serve(&route, Delivery::Fanout).await.unwrap();
        let mut audits = audits(&bus).await;
        let console = console(game, Duration::from_secs(10));
        let sent = snow_fall(100).flatten();
        let snow = ListCommandsRsp {
            commands: vec![RegisteredCommand {
                info: Some(CommandInfo::default().with_tree(&sent)),
                server_ids: vec![other.get()],
                ..RegisteredCommand::default()
            }],
            ..ListCommandsRsp::default()
        };
        let located = LocatePlayersRsp {
            players: vec![PlayerLocation {
                uid: 100_000_001,
                presence: PlayerPresence::ONLINE,
                game_id: other.get(),
                ..PlayerLocation::default()
            }],
            ..LocatePlayersRsp::default()
        };

        let refresh = tokio::spawn({
            let console = console.clone();
            async move { console.refresh().await }
        });
        let asked = within(lists.next()).await.unwrap();
        asked.reply(&snow).await.unwrap();
        within(refresh).await.unwrap();
        let operator = Caller::Console { server: GAME };
        let ran = spawn_line(&console, operator, "*", "snow FALL @100000001 30");
        let asked = within(locates.next()).await.unwrap();
        asked.reply(&located).await.unwrap();
        let asked = within(servers.next()).await.unwrap();
        let game_two = CommandServersRsp {
            server_ids: vec![other.get()],
            ..Default::default()
        };
        asked.reply(&game_two).await.unwrap();
        let routed = within(commands.next()).await.unwrap();
        let op = routed.message.op.clone().and_then(|op| op.op);
        let caller = routed.message.caller.clone().unwrap_or_default();
        routed.reply(&AdminCommandRsp::default()).await.unwrap();
        let entry = next_row(&mut audits).await;

        assert_eq!(within(ran).await.unwrap().error, None);
        let Some(admin_op::Op::Custom(custom)) = op else {
            panic!("not a custom op: {op:?}");
        };
        assert_eq!(custom.args, ["FALL", "30"]);
        assert_eq!(custom.canonical, ["fall", "30"]);
        assert_eq!(custom.tree_hash, sent.hash());
        assert_eq!(entry.canonical_line, "snow fall @100000001 30");
        assert_eq!(caller.language, "EN");

        let newer = snow_fall(200);
        let (uid, hash) = (Uid(100_000_001), newer.flatten().hash());
        let data = &console.env.data;
        let parsed = world::parse(&newer, hash, &custom, uid, data, Lang::En).unwrap();
        assert_eq!(parsed.args.u32("depth"), Ok(30));
        let fall = PermissionNode::parse("command.snow.fall").unwrap();
        assert!(newer.required(&parsed).contains(&fall));
    }

    #[tokio::test]
    async fn a_refresh_replaces_the_other_games_commands() {
        let (bus, game) = game_broker();
        let node = region(&bus, ServiceKind::Node);
        let list = node.route(&node::COMMANDS_LIST);
        let mut lists: Service<ListCommandsReq, ListCommandsRsp> =
            node.serve(&list, group(ServiceKind::Node)).await.unwrap();
        let console = console(game, Duration::from_secs(10));

        for names in [&["rain", "snow"][..], &["hail"][..]] {
            let refresh = tokio::spawn({
                let console = console.clone();
                async move { console.refresh().await }
            });
            let asked = within(lists.next()).await.unwrap();
            asked.reply(&listing(names)).await.unwrap();
            within(refresh).await.unwrap();
        }

        let operator = Caller::Console { server: GAME };
        let help = within(spawn_line(&console, operator, "*", "help"))
            .await
            .unwrap();
        let listed = |name: &str| help.lines().iter().any(|line| line.starts_with(name));
        assert!(listed("hail"));
        assert!(!listed("rain"));
        assert!(!listed("snow"));
    }
}
