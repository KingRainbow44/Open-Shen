//! The game's admin subjects: ops for its players, raw lines and their completion, announcements.

use std::fmt::Display;
use std::sync::Arc;
use std::time::Duration;

use open_shen_command_dispatch::{Line, Remembers};
use open_shen_commands::{HelpLayout, Origin, PlayerSpec, Reply, Status, Suggestion, render};
use open_shen_ecs::prelude::{Entity, PlayerIndex, Recipient, World, send};
use open_shen_i18n::Locale;
use open_shen_proto::game::{AnnounceData, ServerAnnounceNotify};
use open_shen_resources::Lang;
use open_shen_transport::admin::{
    AdminCommandReq, AdminCommandRsp, AdminError, AdminOp, Caller, CallerInfo, CommandSuggestion,
    QuestReportOp, RunCommandReq, RunCommandRsp, ServerAnnounce, SuggestCommandReq,
    SuggestCommandRsp, TeleportOp, admin_op, styled_lines,
};
use open_shen_transport::catalogue::game;
use open_shen_transport::{BrokerError, Delivery, Request, Service, Subscription};
use open_shen_types::{MainQuestId, PermissionSet, Retcode, Uid, UnixMillis};
use tokio::task::JoinHandle;
use tokio::time::MissedTickBehavior;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use tracing::{debug, warn};

use crate::admin::exec::{Unplaced, exec, inside_dungeon, origin};
use crate::admin::recheck::recheck;
use crate::admin::said;
use crate::commands;
use crate::commands::line::Console;
use crate::runtime::{RuntimeEnv, WorldError, WorldHandle};

/// How often the region's command table is fetched from node.
const REFRESH_EVERY: Duration = Duration::from_secs(30);

struct Subjects {
    commands: Service<AdminCommandReq, AdminCommandRsp>,
    runs: Service<RunCommandReq, RunCommandRsp>,
    suggests: Service<SuggestCommandReq, SuggestCommandRsp>,
    announces: Subscription<ServerAnnounce>,
}

/// Serves until `stop`, then waits for the requests in flight.
pub(crate) async fn start(
    console: Arc<Console>,
    stop: CancellationToken,
) -> Result<JoinHandle<()>, BrokerError> {
    let broker = &console.env.broker;
    let id = broker.identity().id;
    let commands = broker.route_to(&game::ADMIN_COMMAND, id);
    let runs = broker.route_to(&game::ADMIN_RUN, id);
    let suggests = broker.route_to(&game::ADMIN_SUGGEST, id);
    let announces = broker.topic(&game::SERVER_ANNOUNCE);
    let subjects = Subjects {
        commands: broker.serve(&commands, Delivery::Fanout).await?,
        runs: broker.serve(&runs, Delivery::Fanout).await?,
        suggests: broker.serve(&suggests, Delivery::Fanout).await?,
        announces: broker.subscribe(&announces, Delivery::Fanout).await?,
    };

    Ok(tokio::spawn(serve(console, subjects, stop)))
}

/// Each request runs on its own: a line on `admin.run` routes back to this game's `admin.command`.
async fn serve(console: Arc<Console>, mut subjects: Subjects, stop: CancellationToken) {
    let tasks = TaskTracker::new();
    let mut refresh = tokio::time::interval(REFRESH_EVERY);
    refresh.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        let console = console.clone();
        tokio::select! {
            () = stop.cancelled() => break,
            Some(request) = subjects.commands.next() => {
                tasks.spawn(async move { on_command(&console, request).await });
            }
            Some(request) = subjects.runs.next() => {
                tasks.spawn(async move { on_run(&console, request).await });
            }
            Some(request) = subjects.suggests.next() => {
                tasks.spawn(async move { on_suggest(&console, request).await });
            }
            Some(announce) = subjects.announces.next() => {
                tasks.spawn(async move { announce_to_all(&console.env, &announce.message).await });
            }
            _ = refresh.tick() => {
                tasks.spawn(async move { console.refresh().await });
            }
        }
    }

    tasks.close();
    tasks.wait().await;
}

async fn on_command(console: &Console, request: Request<AdminCommandReq, AdminCommandRsp>) {
    let lang = console.lang_of(language(request.message.caller.as_ref()));
    let reply = match command(&console.env, lang, &request.message).await {
        Ok(reply) => command_rsp(&reply),
        Err(error) => error.to_command_rsp(),
    };

    if let Err(error) = request.reply(&reply).await {
        debug!("admin command reply dropped: {error}");
    }
}

/// `output` is the plain form an older router prints; `styled` goes only when styled and small.
fn command_rsp(reply: &Reply) -> AdminCommandRsp {
    AdminCommandRsp {
        retcode: Retcode::SUCC.0,
        output: render::plain(reply),
        styled: styled_lines(&reply.lines),
        status: reply.status.into(),
        ..AdminCommandRsp::default()
    }
}

/// Runs the op on the world holding `uid`, a world command reading names in `lang`.
///
/// Refused first when the grants the caller sent lack a node the op needs.
/// A player who left is `NotHere`, so the router locates again.
pub(crate) async fn command(
    env: &RuntimeEnv,
    lang: Lang,
    request: &AdminCommandReq,
) -> Result<Reply, AdminError> {
    recheck(&env.commands.get(), &env.data, lang, request)?;

    let (uid, locale) = (Uid(request.uid), Locale::from(lang));
    let op = request.op.clone().unwrap_or_default();
    if let Some(admin_op::Op::QuestReport(report)) = &op.op {
        return quest_report(env, report, locale).await;
    }

    let world = env.login.locator.world_of(uid).ok_or(AdminError::NotHere)?;
    let op = with_destination(env, uid, op, locale).await?;
    let caller = line_caller(request.caller.as_ref());
    let ran = world
        .run(move |cx| {
            let player = cx.world.resource::<PlayerIndex>().get(uid);
            let player = player.ok_or(AdminError::NotHere)?;
            let ran = exec(cx.world, player, &op, lang, caller);
            let ran = ran.map_err(|error| error.into_admin(locale));
            #[cfg(feature = "plugins")]
            if let Some(later) = cx.world.remove_resource::<crate::plugin::LaterReply>() {
                return Ok(Ran::Later(later));
            }

            Ok(Ran::Now(ran))
        })
        .await;

    let ran = match ran {
        Ok(ran) => ran?,
        Err(WorldError::Gone(_)) => return Err(AdminError::NotHere),
        Err(error @ WorldError::Panicked(_)) => {
            warn!(%uid, %error, "admin command failed in the world");
            return Err(AdminError::Internal(locale.text("admin-world-failed")));
        }
    };

    match ran {
        Ran::Now(outcome) => outcome,
        #[cfg(feature = "plugins")]
        Ran::Later(later) => later.wait().await.map_err(AdminError::BadArgument),
    }
}

/// An op's reply, or the one a plugin command gives later.
enum Ran {
    Now(Result<Reply, AdminError>),
    #[cfg(feature = "plugins")]
    Later(crate::plugin::LaterReply),
}

/// A teleport to a player made one to where they stand, read on this process.
async fn with_destination(
    env: &RuntimeEnv,
    uid: Uid,
    op: AdminOp,
    locale: Locale,
) -> Result<AdminOp, AdminError> {
    let Some(admin_op::Op::TeleportToPlayer(teleport)) = &op.op else {
        return Ok(op);
    };

    let to = Uid(teleport.to_uid);
    let there = origin_of(env, to).await;
    if let Ok(there) = there
        && let Ok(Some(dungeon)) = read_player(env, to, inside_dungeon).await
        && !origin_of(env, uid)
            .await
            .is_ok_and(|here| here.scene == there.scene)
    {
        let args: [(&str, &dyn Display); 3] =
            [("target", &to), ("uid", &uid), ("dungeon", &dungeon)];
        let refused = said(locale, "admin-teleport-target-in-dungeon", &args);

        return Err(AdminError::BadArgument(refused));
    }

    let teleport = to_player(uid, to, there, locale)?;

    Ok(AdminOp { op: Some(admin_op::Op::Teleport(teleport)), ..op })
}

/// The teleport to `at`, where player `to` stands.
fn to_player(
    uid: Uid,
    to: Uid,
    at: Result<Origin, Unplaced>,
    locale: Locale,
) -> Result<TeleportOp, AdminError> {
    let at = match at {
        Ok(at) => at,
        Err(unplaced) => {
            let id = match unplaced {
                Unplaced::Away => "admin-teleport-target-away",
                Unplaced::Loading => "admin-teleport-target-loading",
                Unplaced::NoSpot => "admin-teleport-target-no-spot",
            };
            let refused = said(locale, id, &[("target", &to), ("uid", &uid)]);
            return Err(AdminError::BadArgument(refused));
        }
    };

    let [x, y, z] = at.pos;

    Ok(TeleportOp {
        scene_id: at.scene,
        x,
        y,
        z,
        ..TeleportOp::default()
    })
}

/// Where `uid` stands, read on the world of this process that holds them.
pub(crate) async fn origin_of(env: &RuntimeEnv, uid: Uid) -> Result<Origin, Unplaced> {
    read_player(env, uid, origin).await?
}

/// What `read` says of `uid` on the world of this process that holds them.
async fn read_player<T: Send + 'static>(
    env: &RuntimeEnv,
    uid: Uid,
    read: fn(&World, Entity) -> T,
) -> Result<T, Unplaced> {
    let world = env.login.locator.world_of(uid).ok_or(Unplaced::Away)?;
    let answer = world
        .run(move |cx| {
            let player = cx
                .world
                .resource::<PlayerIndex>()
                .get(uid)
                .ok_or(Unplaced::Loading)?;

            Ok(read(cx.world, player))
        })
        .await;

    answer.unwrap_or(Err(Unplaced::Away))
}

/// Needs no player: the router sends it with uid 0.
async fn quest_report(
    env: &RuntimeEnv,
    op: &QuestReportOp,
    locale: Locale,
) -> Result<Reply, AdminError> {
    let main = (op.main_id != 0).then_some(MainQuestId(op.main_id));
    let (env, json) = (env.clone(), op.json);
    let report = tokio::task::spawn_blocking(move || commands::live_report(&env, json, main));

    match report.await {
        Ok(report) => report
            .map(|lines| Reply { status: Status::Info, lines, breaks: Vec::new() })
            .map_err(|failure| AdminError::BadArgument(failure.text.to_plain())),
        Err(error) => {
            warn!(%error, "quest report task failed");
            Err(AdminError::Internal(
                locale.text("admin-quest-report-stopped"),
            ))
        }
    }
}

async fn on_run(console: &Console, request: Request<RunCommandReq, RunCommandRsp>) {
    let reply = match run(console, &request.message).await {
        Ok(reply) => run_rsp(&reply),
        Err(error) => error.to_run_rsp(),
    };

    if let Err(error) = request.reply(&reply).await {
        debug!("admin run reply dropped: {error}");
    }
}

/// `command_rsp` for a raw line.
fn run_rsp(reply: &Reply) -> RunCommandRsp {
    RunCommandRsp {
        retcode: Retcode::SUCC.0,
        output: render::plain(reply),
        styled: styled_lines(&reply.lines),
        status: reply.status.into(),
        ..RunCommandRsp::default()
    }
}

/// The line is checked against the set the router carried, the token's own.
///
/// `target_uid` is the line's remembered target, so a target the line types wins.
pub(crate) async fn run(console: &Console, request: &RunCommandReq) -> Result<Reply, AdminError> {
    let caller_info = request.caller.clone().unwrap_or_default();
    let caller = Caller::try_from(&caller_info)?;
    let permissions = permissions(&request.permissions)?;
    let line = Line {
        caller,
        permissions: &permissions,
        remembered: remembered(request.target_uid),
        remembers: Remembers::Nothing,
        language: language(Some(&caller_info)),
        help: HelpLayout::Terminal,
        text: &request.line,
    };

    let executed = console.execute_audited(line).await;
    match executed.error {
        Some(error) => Err(error),
        None => Ok(executed.reply),
    }
}

async fn on_suggest(console: &Console, request: Request<SuggestCommandReq, SuggestCommandRsp>) {
    let reply = match suggest(console, &request.message).await {
        Ok(reply) => reply,
        Err(error) => {
            debug!("admin suggestion refused: {error}");
            SuggestCommandRsp {
                retcode: Retcode::FAIL.0,
                ..SuggestCommandRsp::default()
            }
        }
    };

    if let Err(error) = request.reply(&reply).await {
        debug!("admin suggestion reply dropped: {error}");
    }
}

/// What the token may type at the cursor, as `run` would read the line.
async fn suggest(
    console: &Console,
    request: &SuggestCommandReq,
) -> Result<SuggestCommandRsp, AdminError> {
    let caller_info = request.caller.clone().unwrap_or_default();
    let caller = Caller::try_from(&caller_info)?;
    let permissions = permissions(&request.permissions)?;
    let line = Line {
        caller,
        permissions: &permissions,
        remembered: remembered(request.target_uid),
        remembers: Remembers::Nothing,
        language: language(Some(&caller_info)),
        help: HelpLayout::Terminal,
        text: &request.line,
    };
    let cursor = usize::try_from(request.cursor).unwrap_or(usize::MAX);

    let suggestions = console.suggest(&line, cursor).await;
    let offset = |at: usize| u32::try_from(at).unwrap_or(u32::MAX);
    let item = |item: Suggestion| CommandSuggestion {
        insert: item.insert,
        label: item.label,
        ..CommandSuggestion::default()
    };

    Ok(SuggestCommandRsp {
        retcode: Retcode::SUCC.0,
        start: offset(suggestions.range.start),
        end: offset(suggestions.range.end),
        items: suggestions.items.into_iter().map(item).collect(),
        hints: suggestions.hints,
        ..SuggestCommandRsp::default()
    })
}

fn permissions(set: &str) -> Result<PermissionSet, AdminError> {
    PermissionSet::parse(set).map_err(|error| AdminError::caller_set(&error))
}

fn remembered(target_uid: u32) -> Option<PlayerSpec> {
    (target_uid != 0).then_some(PlayerSpec::Uid(Uid(target_uid)))
}

/// A player as themselves; the console, a token or a plugin as an operator.
fn line_caller(caller: Option<&CallerInfo>) -> open_shen_commands::Caller {
    match caller.map(Caller::try_from) {
        Some(Ok(Caller::Player(uid))) => open_shen_commands::Caller::Player(uid),
        _ => open_shen_commands::Caller::Operator,
    }
}

/// The caller's `Lang` suffix, `None` when it sent none.
fn language(caller: Option<&CallerInfo>) -> Option<&str> {
    caller
        .map(|caller| caller.language.as_str())
        .filter(|language| !language.is_empty())
}

/// Sends one notify per world to every player in it, skipping a world stopped meanwhile.
async fn announce_to_all(env: &RuntimeEnv, announce: &ServerAnnounce) {
    let notify = announce_notify(announce, env.clock.now());
    let mut worlds = Vec::new();
    for (_, entry) in env.login.locator.entries() {
        if !worlds
            .iter()
            .any(|seen: &WorldHandle| seen.id() == entry.world.id())
        {
            worlds.push(entry.world);
        }
    }

    for world in worlds {
        let notify = notify.clone();
        let sent = world
            .run(move |cx| send(cx.world, Recipient::World { except: None }, notify))
            .await;
        if let Err(error) = sent {
            debug!("announcement skipped a world: {error}");
        }
    }
}

/// Which text field the 7.2 client draws is an in-game check, so both carry the text.
pub(crate) fn announce_notify(announce: &ServerAnnounce, now: UnixMillis) -> ServerAnnounceNotify {
    let begin = u32::try_from(now.0 / 1000).unwrap_or(u32::MAX);
    let data = AnnounceData {
        config_id: announce.config_id,
        center_system_text: announce.text.clone(),
        count_down_text: announce.text.clone(),
        begin_time: begin,
        end_time: begin.saturating_add(announce.seconds),
        center_system_frequency: 1,
        count_down_frequency: 1,
        ..AnnounceData::default()
    };

    ServerAnnounceNotify {
        announce_data_list: vec![data],
        ..ServerAnnounceNotify::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_commands::Text;
    use open_shen_ecs::prelude::GameData;
    use open_shen_proto::Packet;
    use open_shen_resources::{
        AcceptData, Lang, LogicType, MainQuestRow, OverlaySource, QuestContent, QuestContentType,
        QuestExecType, QuestTables, ResourcePack, SubQuestRow, Table, TypeName,
    };
    use open_shen_transport::Context;
    use open_shen_transport::admin::{
        AdminOp, CallerInfo, CommandStatus, GrantItemsOp, StyledLine, TeleportToPlayerOp, admin_op,
    };
    use open_shen_types::QuestId;
    use open_shen_world_dungeon::def::DungeonKind;
    use open_shen_world_scene::movement::location::PlayerLocation;

    use super::*;
    use crate::config::LoginSaveConfig;
    use crate::coop::testing::into_dungeon;
    use crate::runtime::testing::{
        Harness, Sent, empty_registry, env, fixture_pack, login_registry, within,
    };

    const LUMINE: Uid = Uid(100_000_001);
    const AETHER: Uid = Uid(100_000_002);

    /// The op's lines as the plain `output` the router reads.
    async fn command(
        env: &RuntimeEnv,
        lang: Lang,
        request: &AdminCommandReq,
    ) -> Result<Vec<String>, AdminError> {
        let reply = super::command(env, lang, request).await?;

        Ok(reply.lines.iter().map(Text::to_plain).collect())
    }

    #[test]
    fn an_all_plain_reply_sends_no_styled_lines_and_a_styled_one_sends_its_status() {
        let plain = command_rsp(&Reply::success("pack 7.2.0: 2 main quests"));
        let warned = Text::new().plain("Snowed ").value(30).plain(" cm.");

        let styled = command_rsp(&Reply::warning(warned.clone()));

        assert_eq!(plain.output, ["pack 7.2.0: 2 main quests"]);
        assert!(plain.styled.is_empty());
        assert_eq!(styled.styled, [StyledLine::from(&warned)]);
        assert_eq!(styled.status, CommandStatus::WARNING);
    }

    #[test]
    fn an_error_reply_keeps_its_legacy_output_beside_unprefixed_styled_lines() {
        let bad = Text::new().muted("give @s mora ").error("ten");
        let reply = Reply::error("Expected a whole number.").line(bad.clone());

        let ran = run_rsp(&reply);
        let routed = command_rsp(&reply);

        for (output, styled, status) in [
            (&ran.output, &ran.styled, ran.status),
            (&routed.output, &routed.styled, routed.status),
        ] {
            assert_eq!(
                output,
                &[
                    "Error: Expected a whole number.",
                    "give @s mora ten",
                    "             ^^^"
                ]
            );
            assert_eq!(
                styled[0],
                StyledLine::from(&Text::from("Expected a whole number."))
            );
            assert_eq!(styled[1], StyledLine::from(&bad));
            assert_eq!(status, CommandStatus::ERROR);
        }
    }

    #[tokio::test]
    async fn a_command_for_a_uid_not_here_is_not_here() {
        let env = env(empty_registry());
        let request = AdminCommandReq {
            uid: 100_000_001,
            caller: Some(CallerInfo::default()),
            op: Some(AdminOp {
                op: Some(admin_op::Op::GrantItems(GrantItemsOp::default())),
                ..AdminOp::default()
            }),
            ..AdminCommandReq::default()
        };

        assert_eq!(
            command(&env, Lang::En, &request).await,
            Err(AdminError::NotHere)
        );
    }

    #[test]
    fn a_teleport_to_a_player_goes_to_their_scene_and_spot() {
        let at = Origin { scene: 3, pos: [10.0, 20.0, -30.0] };

        let teleport = to_player(Uid(100_000_001), Uid(100_000_002), Ok(at), Locale::EnUs);

        let wanted = TeleportOp {
            scene_id: 3,
            x: 10.0,
            y: 20.0,
            z: -30.0,
            ..TeleportOp::default()
        };
        assert_eq!(teleport, Ok(wanted));
    }

    #[test]
    fn a_teleport_to_a_player_still_loading_says_so() {
        let refused = to_player(
            Uid(100_000_001),
            Uid(100_000_002),
            Err(Unplaced::Loading),
            Locale::EnUs,
        );

        let sentence = "Player 100000002 is still loading into a scene, so player 100000001 \
                        cannot be teleported to them yet. Try again in a moment.";
        assert_eq!(refused, Err(AdminError::BadArgument(sentence.to_owned())));
    }

    #[test]
    fn a_teleport_to_a_player_with_no_readable_spot_says_so() {
        let refused = to_player(
            Uid(100_000_001),
            Uid(100_000_002),
            Err(Unplaced::NoSpot),
            Locale::EnUs,
        );

        let sentence = "Player 100000002 has no position the server can read, so player \
                        100000001 cannot be teleported to them.";
        assert_eq!(refused, Err(AdminError::BadArgument(sentence.to_owned())));
    }

    #[tokio::test]
    async fn a_teleport_to_a_player_not_on_this_game_is_refused_with_both_uids() {
        let mut harness = Harness::new(login_registry(), LoginSaveConfig::default()).await;
        harness.log_in_new(1, 100_000_001).await;
        let teleport = TeleportToPlayerOp {
            to_uid: 100_000_002,
            ..TeleportToPlayerOp::default()
        };
        let request = AdminCommandReq {
            uid: 100_000_001,
            caller: Some(CallerInfo::default()),
            op: Some(AdminOp {
                op: Some(admin_op::Op::TeleportToPlayer(teleport)),
                ..AdminOp::default()
            }),
            ..AdminCommandReq::default()
        };

        let refused = command(&harness.env, Lang::En, &request).await;

        let sentence = "Player 100000002 is offline or on another game server, so player \
                        100000001 cannot be teleported to them.";
        assert_eq!(refused, Err(AdminError::BadArgument(sentence.to_owned())));
    }

    #[tokio::test]
    async fn a_teleport_to_a_player_inside_a_dungeon_names_that_dungeon() {
        let mut harness = Harness::new(login_registry(), LoginSaveConfig::default()).await;
        harness.log_in_new(1, LUMINE.0).await;
        harness.log_in_new(2, AETHER.0).await;
        let world = harness.env.login.locator.world_of(AETHER).unwrap();
        world
            .run(|cx| {
                let player = cx.world.resource::<PlayerIndex>().get(AETHER).unwrap();
                cx.world.insert_resource(GameData(Arc::new(fixture_pack())));
                into_dungeon(cx.world, player, DungeonKind::Fight);
                cx.world
                    .entity_mut(player)
                    .insert(PlayerLocation::default());
            })
            .await
            .unwrap();

        let to = |uid: Uid| AdminOp {
            op: Some(admin_op::Op::TeleportToPlayer(TeleportToPlayerOp {
                to_uid: uid.0,
                ..TeleportToPlayerOp::default()
            })),
            ..AdminOp::default()
        };
        let refused = with_destination(&harness.env, LUMINE, to(AETHER), Locale::EnUs).await;
        let own = with_destination(&harness.env, AETHER, to(AETHER), Locale::EnUs).await;

        let sentence = "Player 100000002 is inside dungeon 1, which a teleport does not enter, \
                        so player 100000001 cannot be teleported to them.";
        assert_eq!(refused, Err(AdminError::BadArgument(sentence.to_owned())));
        assert!(own.is_ok(), "{own:?}");
    }

    #[tokio::test]
    async fn a_command_its_caller_lacks_the_node_for_is_refused_before_any_world() {
        let env = env(empty_registry());
        let caller = CallerInfo {
            grants: Some("command.tp".to_owned()),
            ..CallerInfo::from(&Caller::Player(Uid(100_000_001)))
        };
        let request = AdminCommandReq {
            uid: 100_000_001,
            caller: Some(caller),
            op: Some(AdminOp {
                op: Some(admin_op::Op::GrantItems(GrantItemsOp::default())),
                ..AdminOp::default()
            }),
            ..AdminCommandReq::default()
        };

        let denied = AdminError::PermissionDenied("command.give".to_owned());
        assert_eq!(command(&env, Lang::En, &request).await, Err(denied));
    }

    /// Main 901 runs, main 902 waits on a finish content from a later client.
    fn quest_pack() -> ResourcePack {
        let step = |id, main, kind| SubQuestRow {
            id: QuestId(id),
            main: MainQuestId(main),
            order: 1,
            accept: Some(AcceptData {
                cond_comb: LogicType::None,
                conds: Vec::new(),
                begin_exec: Vec::new(),
                source: OverlaySource::Curated,
            }),
            finish_cond: vec![QuestContent { kind, ..QuestContent::default() }],
            ..SubQuestRow::default()
        };

        let later = TypeName::Unknown("QUEST_CONTENT_FROM_A_LATER_CLIENT".into());
        let subs = vec![
            step(90101, 901, TypeName::Known(QuestContentType::FinishPlot)),
            step(90201, 902, later),
        ];
        let main = |id| MainQuestRow { id: MainQuestId(id), ..MainQuestRow::default() };
        let quests = QuestTables::new(
            Table::from_rows("mains", vec![main(901), main(902)]).unwrap(),
            Table::from_rows("subs", subs).unwrap(),
            Table::default(),
            Table::default(),
        );
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_quest(quests);

        pack
    }

    fn report_request(json: bool, main_id: u32) -> AdminCommandReq {
        let report = QuestReportOp { json, main_id, ..QuestReportOp::default() };
        AdminCommandReq {
            uid: 0,
            caller: Some(CallerInfo::default()),
            op: Some(AdminOp {
                op: Some(admin_op::Op::QuestReport(report)),
                ..AdminOp::default()
            }),
            ..AdminCommandReq::default()
        }
    }

    #[tokio::test]
    async fn a_quest_report_op_for_uid_zero_returns_the_rendered_report() {
        let mut env = env(empty_registry());
        env.data = Arc::new(quest_pack());
        let failures = env.preset.quest_exec_failures();
        failures.record(MainQuestId(901), QuestExecType::SetQuestVar);

        let text = command(&env, Lang::En, &report_request(false, 0))
            .await
            .unwrap();

        assert_eq!(
            text[0],
            "pack 7.2.0: 2 main quests, 1 startable, 0 of them with gaps, 1 blocked, 0 recovered"
        );
        let failed = "main 901: exec QUEST_EXEC_SET_QUEST_VAR failed 1 times";
        assert!(text.iter().any(|line| line == failed), "{text:?}");
    }

    #[tokio::test]
    async fn a_quest_report_for_one_main_keeps_only_that_main() {
        let mut env = env(empty_registry());
        env.data = Arc::new(quest_pack());
        let failures = env.preset.quest_exec_failures();
        failures.record(MainQuestId(901), QuestExecType::SetQuestVar);

        let blocked = command(&env, Lang::En, &report_request(true, 902))
            .await
            .unwrap();
        let running = command(&env, Lang::En, &report_request(false, 901))
            .await
            .unwrap();
        let unknown = command(&env, Lang::En, &report_request(false, 903)).await;

        let [json] = blocked.as_slice() else {
            panic!("one json line expected, got {blocked:?}");
        };

        assert!(json.contains(r#""mains":1"#), "{json}");
        assert!(json.contains(r#""startable":0"#), "{json}");
        assert!(json.contains(r#""main":902"#), "{json}");
        assert!(json.contains(r#""failed_execs":[]"#), "{json}");
        assert_eq!(
            running[0],
            "pack 7.2.0: 1 main quests, 1 startable, 0 of them with gaps, 0 blocked, 0 recovered"
        );
        assert_eq!(
            running.last().unwrap(),
            "main 901: exec QUEST_EXEC_SET_QUEST_VAR failed 1 times"
        );
        let missing = "No main quest has the id 903.".to_owned();
        assert_eq!(unknown, Err(AdminError::BadArgument(missing)));
    }

    #[tokio::test]
    async fn run_command_checks_the_tokens_permissions() {
        let console = Console::new(env(empty_registry()), Lang::En, Duration::from_secs(10));
        let request = |permissions: &str| RunCommandReq {
            caller: Some(CallerInfo::from(&Caller::Token("ops".to_owned()))),
            permissions: permissions.to_owned(),
            target_uid: 100_000_001,
            line: "give 202 5".to_owned(),
            ..RunCommandReq::default()
        };

        let refused = run(&console, &request("command.give")).await;

        let others = AdminError::PermissionDenied("command.give.others".to_owned());
        assert_eq!(refused, Err(others));
        let unparsable = run(&console, &request("Command..Give")).await;
        assert!(matches!(unparsable, Err(AdminError::BadArgument(_))));
    }

    #[tokio::test(start_paused = true)]
    async fn an_announcement_reaches_every_online_player_once() {
        let mut harness = Harness::new(login_registry(), LoginSaveConfig::default()).await;
        harness.log_in_new(1, 100_000_001).await;
        harness.log_in_new(2, 100_000_002).await;
        let env = harness.env.clone();
        let console = Arc::new(Console::new(env, Lang::En, Duration::from_secs(10)));
        let stop = CancellationToken::new();
        let serving = start(console, stop.clone()).await.unwrap();
        let announce = ServerAnnounce {
            text: "Restart in five minutes".to_owned(),
            seconds: 30,
            ..ServerAnnounce::default()
        };

        let broker = &harness.env.broker;
        let topic = broker.topic(&game::SERVER_ANNOUNCE);

        broker
            .publish(&topic, &announce, &Context::new_trace())
            .await
            .unwrap();

        let mut reached = Vec::new();
        let next = Duration::from_secs(1);
        while let Ok(sent) = tokio::time::timeout(next, harness.gate.next_sent()).await {
            if let Sent::Packet(session, Packet::ServerAnnounceNotify(_), _) = sent {
                reached.push(session);
            }
        }

        reached.sort_unstable();
        assert_eq!(reached, [1, 2]);
        stop.cancel();
        within(serving).await.unwrap();
    }

    #[test]
    fn an_announcement_runs_from_now_for_its_seconds_in_both_text_fields() {
        let announce = ServerAnnounce {
            text: "Restart in five minutes".to_owned(),
            seconds: 30,
            config_id: 77,
            ..ServerAnnounce::default()
        };

        let notify = announce_notify(&announce, UnixMillis(1_700_000_000_500));

        let [data] = notify.announce_data_list.as_slice() else {
            panic!("one announcement expected");
        };

        assert_eq!(data.config_id, 77);
        assert_eq!(data.center_system_text, "Restart in five minutes");
        assert_eq!(data.count_down_text, "Restart in five minutes");
        assert_eq!(
            (data.begin_time, data.end_time),
            (1_700_000_000, 1_700_000_030)
        );
        assert_eq!(
            (data.center_system_frequency, data.count_down_frequency),
            (1, 1)
        );
    }

    #[test]
    fn only_a_player_runs_a_routed_line_as_themselves() {
        let player = CallerInfo::from(&Caller::Player(Uid(7)));
        let token = CallerInfo::from(&Caller::Token("ops".to_owned()));
        let operator = open_shen_commands::Caller::Operator;

        assert_eq!(
            line_caller(Some(&player)),
            open_shen_commands::Caller::Player(Uid(7))
        );
        assert_eq!(line_caller(Some(&token)), operator);
        assert_eq!(line_caller(None), operator);
    }
}
