//! `GmTalkReq` from the GM mod: a console line, or one JSON request, answered with `GmTalkRsp`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use open_shen_command_dispatch::{Hooks, Line, Remembers};
use open_shen_commands::grant::others;
use open_shen_commands::text::thousands;
use open_shen_commands::{
    Args, Candidate, CommandRegistry as CommandTrees, CommandTree, ErrorKind, FlatTree, HelpLayout,
    LookupCx, LookupKey, OnlinePlayer, PlayerSpec, Reply as Styled,
};
use open_shen_ecs::prelude::{
    Avatar, ChildOf, Component, Entity, GameData, HandlerCtx, IntoScheduleConfigs, Outbox, Phase,
    PlayerIndex, PlayerPhase, Registrar, World,
};
use open_shen_i18n::Locale;
use open_shen_player_core::avatar::{self, AvatarCore};
use open_shen_player_core::basic::{self, profile::Profile};
use open_shen_player_core::item::{self, Reliquary, Weapon};
use open_shen_player_core::team::Teams;
use open_shen_player_quest::random::{is_random_quest, sub_row};
use open_shen_player_quest::state::{ParentQuestState, QuestBook, QuestState, SubQuest};
use open_shen_player_quest::talk::is_talk_finished;
use open_shen_player_quest::{Startabilities, quest_global_var};
use open_shen_proto::game::{GmTalkReq, GmTalkRsp, LanguageType};
use open_shen_resources::{
    AvatarRow, AvatarTables, Lang, MainQuestRow, MainQuestType, NameIndex, NameKind, QualityType,
    QuestContent, QuestContentType, QuestShowType, ResourcePack, SubQuestRow, TypeName,
};
use open_shen_transport::admin::Caller;
use open_shen_types::{AvatarId, QuestId, WeaponType};
use open_shen_types::{
    ElementType, ItemId, MainQuestId, PermissionNode, PermissionSet, SPLIT_COMMANDS, Uid,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::task::JoinError;
use tracing::{debug, warn};

use crate::commands::Executed;
use crate::commands::handle::{SharedTarget, not_serving};
use crate::commands::registry::{CommandRegistry, one_line_usage};
use crate::login::language::{ClientLanguage, text_map};
use crate::login::{LoginEpoch, OnlineEntry};
use crate::runtime::{RuntimeEnv, WorldError, defer};

mod book;
mod chain;
mod links;
mod watch;

use book::{EndExecs, MainDetail, QuestBookList, quest_book, quest_main};
use chain::{ChainPlan, ChainRead, ChainReply, ChainWants, MAX_DEPTH, MAX_EXPAND, PackChains};

const PROTOCOL_VERSION: u32 = 1;
const RETCODE_OK: i32 = 0;
const RETCODE_FAILED: i32 = 1;
const DEFAULT_ITEMS: usize = 50;
const MAX_ITEMS: usize = 200;
const QUEST_NODE: &str = "command.quest";
/// Well under the tunnel's 8 MiB frame cap, past which the flush kicks the player.
const MAX_REPLY_BYTES: usize = 4 * 1024 * 1024;
const TRUNCATED: &str = "\n... (truncated)";
/// Per player, since each `items` request runs a blocking pack scan.
const IN_FLIGHT_LIMIT: usize = 4;
const BUSY: &str = "Too many requests are waiting for an answer. Wait for an answer, then send \
                    this request again.";
/// The `names` kind for online players; every other kind is a `LookupKey` wire name.
const PLAYER_KIND: &str = "player";

#[derive(Debug, PartialEq)]
struct Request {
    id: Value,
    lang: Option<LanguageType>,
    op: Op,
}

#[derive(Debug, Deserialize)]
struct Envelope {
    v: Option<u32>,
    lang: Option<i32>,
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Op {
    Hello,
    Run {
        line: String,
        /// Was it typed in the panel's console, where it reads and sets the remembered `target`?
        #[serde(default)]
        console: bool,
    },
    Avatars,
    Items(ItemQuery),
    Quests,
    /// Read through `NameFields`, so its kind and target refusals keep our wording.
    #[serde(skip_deserializing)]
    Names(NameQuery),
    QuestBook,
    QuestMain {
        main: MainQuestId, // Not `id`: that's the envelope's request id.
    },
    Subscribe {
        topics: Vec<Topic>,
    },
    QuestChain {
        main: MainQuestId,
        #[serde(default)]
        depth: u32,
        #[serde(default)]
        expand: Vec<MainQuestId>,
    },
}

/// One slot's names, matched as `run` would match them in the same line.
#[derive(Debug, PartialEq)]
struct NameQuery {
    kind: NameSource,
    prefix: String,
    /// What the line parsed before the slot, for a kind such as `point` that needs its scene.
    args: Args,
    target: Option<PlayerSpec>,
}

/// A `names` request with its kind and target still as sent.
#[derive(Deserialize)]
struct NameFields {
    kind: String,
    #[serde(default)]
    prefix: String,
    #[serde(default)]
    args: Args,
    #[serde(default)]
    target: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NameSource {
    Player,
    Lookup(LookupKey),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Topic {
    Quests,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(default)]
struct ItemQuery {
    query: String,
    kind: ItemKind,
    offset: usize,
    limit: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum ItemKind {
    #[default]
    All,
    Material,
    Weapon,
    Artifact,
    Furniture,
}

#[derive(Debug, Serialize)]
struct Reply {
    v: u32,
    id: Value,
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<Data>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<Failure>,
}

#[derive(Debug, PartialEq, Serialize)]
struct Failure {
    code: Code,
    message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Code {
    BadRequest,
    Permission,
    NotFound,
    Internal,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
enum Data {
    Hello(Hello),
    Run(RunLines),
    Avatars(AvatarList),
    Items(ItemPage),
    Quests(QuestList),
    Names(NameList),
    QuestBook(QuestBookList),
    QuestMain(MainDetail),
    Subscribe(Topics),
    QuestChain(ChainReply),
}

#[derive(Debug, Serialize)]
struct Topics {
    topics: Vec<Topic>,
}

#[derive(Debug, Serialize)]
struct Hello {
    uid: u32,
    nickname: String,
    level: u32,
    profile_icon: String,
    permissions: String,
    commands: Vec<CommandEntry>,
    /// Left out with no console attached, so the panel falls back to `commands`.
    #[serde(skip_serializing_if = "Option::is_none")]
    tree: Option<Vec<TreeEntry>>,
    target: Option<PlayerSpec>,
}

/// One command's tree, with whether the player may use each node, by index.
#[derive(Debug, Serialize)]
struct TreeEntry {
    #[serde(flatten)]
    tree: FlatTree,
    allowed: Vec<bool>,
}

#[derive(Debug, Serialize)]
struct CommandEntry {
    name: String,
    aliases: Vec<String>,
    usage: String,
    summary: String,
    allowed: bool,
}

#[derive(Debug, Serialize)]
struct RunLines {
    lines: Vec<String>,
    success: bool,
    /// Dropped when it would push the reply past `MAX_REPLY_BYTES`.
    #[serde(skip_serializing_if = "Option::is_none")]
    styled: Option<Styled>,
    /// Remembered after the line ran, so a `target` line shows its effect.
    target: Option<PlayerSpec>,
}

#[derive(Debug, Serialize)]
struct NameList {
    names: Vec<NameEntry>,
}

/// One row, `unique` when its quoted name would name that row alone in the same line.
#[derive(Debug, Serialize)]
struct NameEntry {
    #[serde(flatten)]
    candidate: Candidate,
    unique: bool,
}

#[derive(Debug, Serialize)]
struct AvatarList {
    avatars: Vec<AvatarEntry>,
    team: Vec<u32>,
}

#[derive(Debug, Serialize)]
struct AvatarEntry {
    id: u32,
    name: String,
    quality: u32,
    element: &'static str,
    weapon: &'static str,
    owned: bool,
    playable: bool,
    icon: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    level: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    constellation: Option<u32>,
}

#[derive(Debug, PartialEq, Serialize)]
struct ItemPage {
    total: usize,
    items: Vec<ItemEntry>,
}

#[derive(Debug, PartialEq, Serialize)]
struct ItemEntry {
    id: u32,
    name: String,
    quality: u32,
    kind: ItemKind,
    owned: u32,
    icon: String,
}

#[derive(Debug, Default, Serialize)]
struct QuestList {
    parents: Vec<ParentEntry>,
    global_vars: Vec<GlobalVar>,
}

#[derive(Debug, Serialize)]
struct ParentEntry {
    id: u32,
    title: String,
    #[serde(rename = "type")]
    kind: &'static str,
    hidden: bool,
    state: &'static str,
    vars: Vec<i32>,
    subs: Vec<SubEntry>,
}

#[derive(Debug, Serialize)]
struct SubEntry {
    id: u32,
    title: String,
    state: &'static str,
    order: u32,
    finish: Vec<CondEntry>,
    fail: Vec<CondEntry>,
}

#[derive(Debug, Serialize)]
struct CondEntry {
    #[serde(rename = "type")]
    kind: String,
    params: Vec<i64>,
    progress: u32,
    count: u32,
}

#[derive(Debug, Clone, Serialize)]
struct GlobalVar {
    id: u32,
    value: i32,
}

/// What `quests` reads off the world, so the list builds without holding it.
#[derive(Default)]
struct QuestSnapshot {
    book: QuestBook,
    random_rows: BTreeMap<QuestId, SubQuestRow>,
    global_vars: Vec<GlobalVar>,
}

/// The player's requests still being answered.
#[derive(Component, Clone, Default)]
struct InFlight(Arc<AtomicUsize>);

/// One of the player's in-flight slots, given back on drop.
struct Slot(Arc<AtomicUsize>);

impl Default for ItemQuery {
    fn default() -> Self {
        Self {
            query: String::new(),
            kind: ItemKind::All,
            offset: 0,
            limit: DEFAULT_ITEMS,
        }
    }
}

impl NameSource {
    /// An unknown kind fails the request, so a newer panel learns this game lacks it.
    fn named(name: &str) -> Result<Self, String> {
        if name == PLAYER_KIND {
            return Ok(Self::Player);
        }

        match LookupKey::ALL.iter().find(|key| key.name() == name) {
            Some(key) => Ok(Self::Lookup(*key)),
            None => Err(format!("No lookup kind is called \"{name}\".")),
        }
    }
}

impl NameFields {
    /// Refusals come back as our own sentences, which `bad` would word a second time.
    fn query(self) -> Result<NameQuery, String> {
        let kind = NameSource::named(&self.kind)?;
        let target = self.target.map(|text| text.parse::<PlayerSpec>());
        let target = target.transpose().map_err(|error| match error {
            // The line message also offers a uid or a nickname, which this field refuses.
            ErrorKind::BadSelector { got } => {
                format!("\"{got}\" is not a target. Use @s, @a, @w or @<uid>.")
            }
            error => error.to_string(),
        })?;

        Ok(NameQuery { kind, prefix: self.prefix, args: self.args, target })
    }
}

impl Failure {
    fn new(code: Code, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

impl InFlight {
    /// A slot, or `None` with `IN_FLIGHT_LIMIT` already held.
    fn reserve(&self) -> Option<Slot> {
        let held = self.0.fetch_add(1, Ordering::Relaxed);
        let slot = Slot(self.0.clone());

        (held < IN_FLIGHT_LIMIT).then_some(slot)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Reply {
    fn new(id: Value, result: Result<Data, Failure>) -> Self {
        let (data, error) = match result {
            Ok(data) => (Some(data), None),
            Err(failure) => (None, Some(failure)),
        };

        Self {
            v: PROTOCOL_VERSION,
            id,
            ok: error.is_none(),
            data,
            error,
        }
    }
}

pub(crate) fn register(registrar: &mut Registrar) {
    registrar.on_notify::<GmTalkReq>(on_gm_talk);
    registrar.on_player(PlayerPhase::Login, watch::end_on_login);
    registrar.tick(|schedule| {
        schedule.add_systems(watch::push_quest_events.in_set(Phase::Feature));
    });
}

/// Answers on the async threads, since a line or a pack scan must not hold the world.
fn on_gm_talk(world: &mut World, ctx: &HandlerCtx, req: GmTalkReq) {
    let Ok(mut player) = world.get_entity_mut(ctx.player) else {
        return;
    };

    let in_flight = player.entry::<InFlight>().or_default().get().clone();
    let Some(slot) = in_flight.reserve() else {
        world
            .resource_mut::<Outbox>()
            .respond(ctx, busy_rsp(&req.msg));
        return;
    };

    let language = world
        .get::<ClientLanguage>(ctx.player)
        .map(|language| language.0);
    let ctx = *ctx;

    defer(world, move |cx| {
        let env = cx.env().clone();
        let Some(online) = env.login.locator.get(ctx.uid) else {
            return;
        };

        let answer = answer(env.clone(), ctx, online.epoch, req.msg, language, slot);
        env.audits.spawn(answer);
    });
}

fn busy_rsp(msg: &str) -> GmTalkRsp {
    if !msg.starts_with('{') {
        return GmTalkRsp {
            msg: BUSY.to_owned(),
            retcode: RETCODE_FAILED,
            ..GmTalkRsp::default()
        };
    }

    let value = serde_json::from_str::<Value>(msg).ok();
    let id = value.and_then(|value| value.get("id").cloned());
    let busy = Failure::new(Code::Internal, BUSY);

    json_rsp(Reply::new(id.unwrap_or_default(), Err(busy)))
}

async fn answer(
    env: RuntimeEnv,
    ctx: HandlerCtx,
    epoch: LoginEpoch,
    msg: String,
    language: Option<LanguageType>,
    _slot: Slot,
) {
    let online = env.login.locator.get(ctx.uid);
    let Some(online) = online.filter(|online| online.epoch == epoch) else {
        return;
    };

    let target = match env.console.get() {
        Some(console) => console.targets().of(ctx.uid),
        None => SharedTarget::default(),
    };
    let rsp = match msg.starts_with('{') {
        true => json_rsp(reply(&env, &online, ctx.uid, &msg, language, &target).await),
        false => text_rsp(&env, &online, ctx.uid, &msg, language, &target).await,
    };

    respond(&env, ctx, epoch, rsp).await;
}

/// On the player's world now, which may not be the one the request came from.
async fn respond(env: &RuntimeEnv, ctx: HandlerCtx, epoch: LoginEpoch, rsp: GmTalkRsp) {
    let online = env.login.locator.get(ctx.uid);
    let Some(online) = online.filter(|online| online.epoch == epoch) else {
        debug!("GM talk answer for {}, whose login ended, dropped", ctx.uid);
        return;
    };

    let sent = online
        .world
        .run(move |cx| {
            cx.world.resource::<PlayerIndex>().get(ctx.uid)?;
            cx.world.resource_mut::<Outbox>().respond(&ctx, rsp);
            Some(())
        })
        .await;

    if !matches!(sent, Ok(Some(()))) {
        debug!(
            "GM talk answer for {}, who left the world, dropped",
            ctx.uid
        );
    }
}

async fn text_rsp(
    env: &RuntimeEnv,
    online: &OnlineEntry,
    uid: Uid,
    line: &str,
    language: Option<LanguageType>,
    target: &SharedTarget,
) -> GmTalkRsp {
    let lang = console_lang(env, language);
    let executed = run_line(env, uid, &online.permissions, line, lang, Some(target)).await;

    GmTalkRsp {
        msg: capped(executed.lines().join("\n")),
        retcode: match executed.error {
            None => RETCODE_OK,
            Some(_) => RETCODE_FAILED,
        },
        ..GmTalkRsp::default()
    }
}

fn capped(mut text: String) -> String {
    if text.len() <= MAX_REPLY_BYTES {
        return text;
    }

    let mut end = MAX_REPLY_BYTES - TRUNCATED.len();
    while !text.is_char_boundary(end) {
        end -= 1;
    }

    text.truncate(end);
    text.push_str(TRUNCATED);

    text
}

fn json_rsp(mut reply: Reply) -> GmTalkRsp {
    let mut msg = serde_json::to_string(&reply).expect("replies have string keys only");
    let mut ok = reply.ok;
    if msg.len() > MAX_REPLY_BYTES
        && let Some(Data::Run(run)) = &mut reply.data
        && run.styled.take().is_some()
    {
        msg = serde_json::to_string(&reply).expect("replies have string keys only");
    }

    if msg.len() > MAX_REPLY_BYTES {
        let bytes = |len: usize| thousands(i64::try_from(len).unwrap_or(i64::MAX));
        let message = format!(
            "The reply is {} bytes, over the limit of {} bytes. Narrow the request.",
            bytes(msg.len()),
            bytes(MAX_REPLY_BYTES)
        );
        let failed = Reply::new(reply.id.clone(), Err(Failure::new(Code::Internal, message)));
        msg = serde_json::to_string(&failed).expect("replies have string keys only");
        ok = false;
    }

    GmTalkRsp {
        msg,
        retcode: if ok { RETCODE_OK } else { RETCODE_FAILED },
        ..GmTalkRsp::default()
    }
}

async fn reply(
    env: &RuntimeEnv,
    online: &OnlineEntry,
    uid: Uid,
    msg: &str,
    client: Option<LanguageType>,
    target: &SharedTarget,
) -> Reply {
    let request = match parse_request(msg) {
        Ok(request) => request,
        Err((id, failure)) => return Reply::new(id, Err(failure)),
    };

    let language = request.lang.or(client);
    let result = match check(&request.op, &online.permissions) {
        Ok(()) => run_op(env, online, uid, language, request.op, target).await,
        Err(failure) => Err(failure),
    };

    Reply::new(request.id, result)
}

/// The request, or the id to echo with a `bad_request`.
fn parse_request(msg: &str) -> Result<Request, (Value, Failure)> {
    let value: Value = serde_json::from_str(msg).map_err(|error| (Value::Null, bad(error)))?;
    let id = value.get("id").cloned().unwrap_or_default();

    let envelope = Envelope::deserialize(&value).map_err(|error| (id.clone(), bad(error)))?;
    if let Some(v) = envelope.v.filter(|v| *v != PROTOCOL_VERSION) {
        let failure = Failure::new(
            Code::BadRequest,
            format!(
                "The request uses protocol version {v}, but the game takes version \
                 {PROTOCOL_VERSION}. Use a panel built for protocol version {PROTOCOL_VERSION}."
            ),
        );
        return Err((id, failure));
    }

    let mut op = match value.get("op").and_then(Value::as_str) {
        Some("names") => {
            let fields =
                NameFields::deserialize(&value).map_err(|error| (id.clone(), bad(error)))?;
            let query = fields
                .query()
                .map_err(|message| (id.clone(), Failure::new(Code::BadRequest, message)))?;

            Op::Names(query)
        }
        _ => Op::deserialize(&value).map_err(|error| (id.clone(), bad(error)))?,
    };

    match &mut op {
        Op::Items(query) => query.limit = query.limit.min(MAX_ITEMS),
        Op::QuestChain { expand, .. } if expand.len() > MAX_EXPAND => {
            let message = format!(
                "The request expands {} mains, but the game expands at most {MAX_EXPAND}.",
                expand.len()
            );
            return Err((id, Failure::new(Code::BadRequest, message)));
        }
        Op::QuestChain { depth, .. } => *depth = (*depth).min(MAX_DEPTH),
        _ => {}
    }

    Ok(Request { id, lang: envelope.lang.map(LanguageType), op })
}

fn bad(error: serde_json::Error) -> Failure {
    let error = error.to_string().replace('`', "");

    Failure::new(
        Code::BadRequest,
        format!("The request is not valid: {error}."),
    )
}

/// Ops that run a console line check its own node there instead.
fn check(op: &Op, held: &PermissionSet) -> Result<(), Failure> {
    let quest_op = matches!(
        op,
        Op::Quests | Op::QuestBook | Op::QuestMain { .. } | Op::QuestChain { .. }
    );
    if !quest_op || holds_quest(held) {
        return Ok(());
    }

    Err(Failure::new(
        Code::Permission,
        format!("You do not have the permission {QUEST_NODE}, which this request needs."),
    ))
}

/// The known topics the player may hear, each once.
fn allowed_topics(asked: &[Topic], held: &PermissionSet) -> Vec<Topic> {
    let allowed = |topic: &&Topic| match topic {
        Topic::Quests => holds_quest(held),
        Topic::Unknown => false,
    };
    let topics: BTreeSet<Topic> = asked.iter().filter(allowed).copied().collect();

    topics.into_iter().collect()
}

/// Whether `held` reaches the quest command at all: its own node or any subcommand's.
fn holds_quest(held: &PermissionSet) -> bool {
    let split = SPLIT_COMMANDS.iter().find(|split| split.node == QUEST_NODE);
    let subcommands = split.map_or(&[][..], |split| split.subcommands);
    let nodes = std::iter::once(QUEST_NODE.to_owned())
        .chain(subcommands.iter().map(|sub| format!("{QUEST_NODE}.{sub}")));

    nodes
        .filter_map(|node| PermissionNode::parse(&node).ok())
        .any(|node| held.allows(&node))
}

async fn run_op(
    env: &RuntimeEnv,
    online: &OnlineEntry,
    uid: Uid,
    language: Option<LanguageType>,
    op: Op,
    target: &SharedTarget,
) -> Result<Data, Failure> {
    let lang = names_lang(env.data.names(), language);
    match op {
        Op::Hello => {
            let (nickname, level, profile_icon) = on_player(online, uid, |world, player| {
                let profile = world.get::<Profile>(player);
                let nickname = profile.map(|profile| profile.nickname.clone());
                let level = basic::level(world, player);
                (
                    nickname.unwrap_or_default(),
                    level,
                    profile_icon(world, player),
                )
            })
            .await?;

            Ok(Data::Hello(Hello {
                uid: uid.0,
                nickname,
                level,
                profile_icon,
                permissions: online.permissions.to_db_string(),
                commands: commands(&env.commands, &online.permissions, locale(env, language)),
                tree: env.console.get().map(|console| {
                    let locale = locale(env, language);
                    console
                        .dispatcher()
                        .registry(|registry| trees(registry, &online.permissions, locale))
                }),
                target: target.lock().await.get(),
            }))
        }
        Op::Run { line, console } => {
            let lang = console_lang(env, language);
            let remembered = console.then_some(target);
            let executed = run_line(env, uid, &online.permissions, &line, lang, remembered).await;
            Ok(Data::Run(RunLines {
                lines: executed.lines(),
                success: executed.error.is_none(),
                styled: Some(executed.reply),
                target: target.lock().await.get(),
            }))
        }
        Op::Names(query) => {
            let language = console_lang(env, language).map(Lang::suffix);
            let names = names(env, online, uid, language, query).await?;
            Ok(Data::Names(NameList { names }))
        }
        Op::Avatars => {
            let list = on_player(online, uid, move |world, player| AvatarList {
                avatars: avatars(world, player, lang),
                team: team(world, player),
            });
            Ok(Data::Avatars(list.await?))
        }
        Op::Items(query) => {
            let data = env.data.clone();
            let page = tokio::task::spawn_blocking(move || search_items(&data, lang, &query));
            let mut page = page.await.map_err(|error| search_failed("item", &error))?;
            let page = on_player(online, uid, move |world, player| {
                fill_owned(world, player, &mut page.items);
                page
            });
            Ok(Data::Items(page.await?))
        }
        Op::Quests => {
            let snapshot = on_player(online, uid, |world, player| quest_snapshot(world, player));
            let snapshot = snapshot.await?;
            let data = env.data.clone();
            let list = tokio::task::spawn_blocking(move || match snapshot {
                Some(snapshot) => quests(&data, lang, snapshot),
                None => QuestList::default(),
            });
            let list = list.await.map_err(|error| search_failed("quest", &error))?;
            Ok(Data::Quests(list))
        }
        Op::QuestBook => {
            let read = on_player(online, uid, |world, player| {
                (quest_snapshot(world, player), Startabilities::of(world))
            });
            let (snapshot, gate) = read.await?;
            let (data, snapshot) = (env.data.clone(), snapshot.unwrap_or_default());
            let book = tokio::task::spawn_blocking(move || {
                quest_book(&data, lang, |main| gate.get(main), &snapshot)
            });
            let book = book.await.map_err(|error| {
                Failure::new(Code::Internal, format!("the quest book: {error}"))
            })?;
            Ok(Data::QuestBook(book))
        }
        Op::QuestMain { main } => {
            let read = on_player(online, uid, move |world, player| {
                (
                    main_snapshot(world, player, main),
                    EndExecs::of(world, main),
                )
            });
            let (snapshot, end) = read.await?;
            let detail = quest_main(&env.data, main, &snapshot, end);
            let detail = detail.ok_or_else(|| no_main(main))?;
            Ok(Data::QuestMain(detail))
        }
        Op::Subscribe { topics } => {
            let topics = allowed_topics(&topics, &online.permissions);
            subscribe(online, uid, topics.contains(&Topic::Quests)).await?;
            Ok(Data::Subscribe(Topics { topics }))
        }
        Op::QuestChain { main, depth, expand } => {
            let chain = quest_chain(env, online, uid, lang, main, depth, expand).await?;
            Ok(Data::QuestChain(chain.ok_or_else(|| no_main(main))?))
        }
    }
}

fn no_main(main: MainQuestId) -> Failure {
    Failure::new(Code::NotFound, format!("no main quest {main}"))
}

/// Refused once the request's login has ended, so an old session's subscribe can't leak in.
async fn subscribe(online: &OnlineEntry, uid: Uid, quests: bool) -> Result<(), Failure> {
    let epoch = online.epoch;
    let ran = online
        .world
        .run(move |cx| {
            let current = cx.env().login.locator.get(uid);
            current.filter(|online| online.epoch == epoch)?;
            let player = cx.world.resource::<PlayerIndex>().get(uid)?;
            watch::watch(cx.world, player, quests);

            Some(())
        })
        .await;

    match ran {
        Ok(Some(())) => Ok(()),
        Ok(None) => Err(Failure::new(Code::Internal, "the player left the world")),
        Err(error) => Err(Failure::new(Code::Internal, error.to_string())),
    }
}

/// Plans on a blocking thread, reads the player in their world, then renders and walks.
async fn quest_chain(
    env: &RuntimeEnv,
    online: &OnlineEntry,
    uid: Uid,
    lang: Lang,
    main: MainQuestId,
    depth: u32,
    expand: Vec<MainQuestId>,
) -> Result<Option<ChainReply>, Failure> {
    let blocking = |error: tokio::task::JoinError| {
        Failure::new(Code::Internal, format!("the quest chain: {error}"))
    };

    let data = env.data.clone();
    let plan = tokio::task::spawn_blocking(move || {
        let chains = PackChains::of(&data);
        let plan = ChainPlan::new(&data, &chains.links, main, depth, &expand);
        (chains, plan)
    });
    let (chains, plan) = plan.await.map_err(blocking)?;

    let wants = plan.wants();
    let read = on_player(online, uid, move |world, player| {
        chain_read(world, player, &wants)
    });
    let read = read.await?;

    let data = env.data.clone();
    let reply = tokio::task::spawn_blocking(move || {
        let stalls = chains.stalls(&plan);
        plan.render(&data, lang, read, stalls)
    });

    reply.await.map_err(blocking)
}

fn chain_read(world: &World, player: Entity, wants: &ChainWants) -> ChainRead {
    let book = world.get::<QuestBook>(player).cloned().unwrap_or_default();
    let random_rows = random_rows(world, player, &book);
    let global_vars = wants
        .global_vars
        .iter()
        .map(|&id| GlobalVar { id, value: quest_global_var(world, player, id) });
    let end = wants
        .mains
        .iter()
        .map(|&main| (main, EndExecs::of(world, main)));
    let finished = wants.talks.iter().copied();

    ChainRead {
        snapshot: QuestSnapshot {
            book,
            random_rows,
            global_vars: global_vars.collect(),
        },
        end: end.collect(),
        finished_talks: finished
            .filter(|&talk| is_talk_finished(world, player, talk))
            .collect(),
    }
}

/// Runs `read` on the player in their world.
async fn on_player<T: Send + 'static>(
    online: &OnlineEntry,
    uid: Uid,
    read: impl FnOnce(&mut World, Entity) -> T + Send + 'static,
) -> Result<T, Failure> {
    let ran = online
        .world
        .run(move |cx| {
            let player = cx.world.resource::<PlayerIndex>().get(uid)?;
            Some(read(cx.world, player))
        })
        .await;

    match ran {
        Ok(Some(value)) => Ok(value),
        Ok(None) => Err(Failure::new(
            Code::Internal,
            "The player is not in a world right now.",
        )),
        Err(error) => {
            warn!(%uid, %error, "GM talk read on a world failed");
            let text = match error {
                WorldError::Gone(_) => "The world stopped before the request finished.",
                WorldError::Panicked(_) => "The request failed in the world.",
            };
            Err(Failure::new(Code::Internal, text))
        }
    }
}

/// Runs the line as the player; `target` is read and set for a console line, refused otherwise.
async fn run_line(
    env: &RuntimeEnv,
    uid: Uid,
    held: &PermissionSet,
    line: &str,
    lang: Option<Lang>,
    target: Option<&SharedTarget>,
) -> Executed {
    let Some(console) = env.console.get() else {
        return not_serving();
    };

    let (mut memory, remembers) = match target {
        Some(target) => (Some(target.lock().await), Remembers::Target),
        None => (None, Remembers::Nothing),
    };
    let line = Line {
        caller: Caller::Player(uid),
        permissions: held,
        remembered: memory.as_ref().and_then(|memory| memory.get()),
        remembers,
        language: lang.map(Lang::suffix),
        help: HelpLayout::Unpaged,
        text: line,
    };
    let executed = console.execute(line).await;
    if let Some(memory) = &mut memory {
        memory.apply(executed.target);
    }

    executed
}

/// One slot's candidates, from the same lookup and players a line in `language` resolves by.
async fn names(
    env: &RuntimeEnv,
    online: &OnlineEntry,
    uid: Uid,
    language: Option<&'static str>,
    query: NameQuery,
) -> Result<Vec<NameEntry>, Failure> {
    let Some(console) = env.console.get() else {
        return Err(Failure::new(
            Code::Internal,
            "The game is not accepting requests right now.",
        ));
    };

    let NameQuery { kind, prefix, args, target } = query;
    let dispatcher = console.dispatcher();
    let key = match kind {
        NameSource::Lookup(key) => key,
        NameSource::Player => {
            let named = |word: &str| dispatcher.registry(|registry| registry.is_parameter(word));
            let held = &online.permissions;
            let others = dispatcher.registry(|registry| sees_others(registry, held));
            // A twin shares the prefix, so `everyone` holds it even when we list only the caller.
            let (players, everyone) = match others {
                true => {
                    let everyone = dispatcher.online(&prefix).await;
                    (everyone.clone(), everyone)
                }
                // The table as last fetched, so a caller alone never waits on node.
                false => (
                    myself(online, uid, &prefix).await?,
                    dispatcher.online_cached(&prefix),
                ),
            };

            let entries = players
                .into_iter()
                .map(|player| player_entry(player, &everyone, named));
            return Ok(entries.collect());
        }
    };

    let search = tokio::task::spawn_blocking(move || {
        let dispatcher = console.dispatcher();
        let named = |word: &str| dispatcher.registry(|registry| registry.is_parameter(word));
        let lookup = dispatcher.hooks().lookup(language);
        let cx = LookupCx { target: target.as_ref(), parsed: &args };
        let found = lookup.suggest(key, &prefix, &cx);

        let entry = |candidate: Candidate| NameEntry {
            unique: candidate.reads_back(&*lookup, key, &cx, named),
            candidate,
        };

        found.into_iter().map(entry).collect()
    });

    search.await.map_err(|error| search_failed("name", &error))
}

/// A panicked search's dump goes to the log, never into the panel.
fn search_failed(search: &str, error: &JoinError) -> Failure {
    warn!(search, %error, "GM talk search failed");

    Failure::new(Code::Internal, "The search failed on the server.")
}

/// Every command but `help` and `target`, which the panel brings its own of.
fn trees<H>(registry: &CommandTrees<H>, held: &PermissionSet, locale: Locale) -> Vec<TreeEntry> {
    let commands = registry.commands().iter().chain(registry.remote());

    commands
        .map(|tree| TreeEntry {
            tree: tree.flatten().localized(locale),
            allowed: tree.allowed_nodes(held),
        })
        .collect()
}

/// Whether the player holds any `.others` grant, without which they can aim at no one else.
fn sees_others<H>(registry: &CommandTrees<H>, held: &PermissionSet) -> bool {
    let commands = registry.commands().iter().chain(registry.remote());
    let mut bases = commands.filter_map(CommandTree::permission);

    bases.any(|base| held.allows(&others(base)))
}

/// The caller alone when their nickname starts with `prefix`, read off their own world.
async fn myself(
    online: &OnlineEntry,
    uid: Uid,
    prefix: &str,
) -> Result<Vec<OnlinePlayer>, Failure> {
    let nickname = on_player(online, uid, |world, player| {
        let profile = world.get::<Profile>(player);
        profile.map(|profile| profile.nickname.as_str().into())
    });
    let nickname: Box<str> = nickname.await?.unwrap_or_default();
    let matches = nickname.to_lowercase().starts_with(&prefix.to_lowercase());
    let me = OnlinePlayer { uid, nickname };

    Ok(Vec::from_iter(matches.then_some(me)))
}

/// `unique` when the nickname, inserted as completion would, names this player alone.
fn player_entry(
    player: OnlinePlayer,
    everyone: &[OnlinePlayer],
    named: impl Fn(&str) -> bool,
) -> NameEntry {
    let unique = player.reads_back(everyone, named);
    let candidate = Candidate {
        id: player.uid.0,
        name: player.nickname,
        detail: "".into(),
    };

    NameEntry { unique, candidate }
}

/// `None` reads names in `[game.console] language`, as chat does.
fn console_lang(env: &RuntimeEnv, language: Option<LanguageType>) -> Option<Lang> {
    let names = env.data.names();
    language.and_then(text_map).filter(|lang| names.has(*lang))
}

/// The player's client language, else `[game.console] language`, for help and summaries.
fn locale(env: &RuntimeEnv, language: Option<LanguageType>) -> Locale {
    let client = language.and_then(text_map);
    let console = env.console.get().map(|console| console.lang_of(None));

    client.or(console).map_or(Locale::default(), Locale::from)
}

fn names_lang(names: &NameIndex, language: Option<LanguageType>) -> Lang {
    let lang = language.and_then(text_map).filter(|lang| names.has(*lang));
    lang.unwrap_or(Lang::En)
}

/// The id's name in `lang`, else in English, else empty.
fn localized(names: &NameIndex, kind: NameKind, lang: Lang, id: u32) -> &str {
    let name = names.name(kind, lang, id);
    name.or_else(|| names.name(kind, Lang::En, id))
        .unwrap_or_default()
}

/// Every command, `allowed` where `help` would list it.
fn commands(registry: &CommandRegistry, held: &PermissionSet, locale: Locale) -> Vec<CommandEntry> {
    let trees = registry.trees();
    let builtins = trees
        .builtins()
        .iter()
        .map(|tree| entry(tree, true, locale));
    let typed = trees
        .commands()
        .iter()
        .map(|tree| entry(tree, tree.allows_any(held), locale));

    builtins.chain(typed).collect()
}

fn entry<H>(tree: &CommandTree<H>, allowed: bool, locale: Locale) -> CommandEntry {
    CommandEntry {
        name: tree.name().to_owned(),
        aliases: tree.aliases().iter().map(ToString::to_string).collect(),
        usage: one_line_usage(tree),
        summary: tree.summary_in(locale).into_owned(),
        allowed,
    }
}

/// The profile menu's picture sprite, else the head avatar's icon, else the team lead's.
fn profile_icon(world: &World, player: Entity) -> String {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.avatar();
    let head = world
        .get::<Profile>(player)
        .map(|profile| profile.head_image);
    let picture = head.and_then(|head| tables.profile_pictures.get(head.picture.0));
    if let Some(row) = picture.filter(|row| !row.icon_path.is_empty()) {
        return row.icon_path.clone();
    }

    let avatar = head.and_then(|head| tables.avatars.get(head.avatar_id));
    let avatar = avatar.or_else(|| {
        let lead = team(world, player).first().copied();
        lead.and_then(|lead| tables.avatars.get(AvatarId(lead)))
    });
    avatar.map(|row| row.icon_name.clone()).unwrap_or_default()
}

/// Every avatar row, which is what `avatar add` accepts, with the player's own.
fn avatars(world: &World, player: Entity, lang: Lang) -> Vec<AvatarEntry> {
    let data = world.resource::<GameData>().0.clone();
    let tables = data.avatar();
    let mut avatars = Vec::with_capacity(tables.avatars.len());
    for row in tables.avatars.iter() {
        let owned = avatar::by_id(world, player, row.id);
        let core = owned.and_then(|owned| world.get::<AvatarCore>(owned));
        let element = match owned {
            Some(owned) => avatar::element(world, owned),
            None => row_element(tables, row),
        };

        avatars.push(AvatarEntry {
            id: row.id.0,
            name: localized(data.names(), NameKind::Avatar, lang, row.id.0).to_owned(),
            quality: quality(row.quality_type),
            element: element_name(element),
            weapon: weapon_name(row.weapon_type),
            owned: owned.is_some(),
            playable: row.is_playable(),
            icon: row.icon_name.clone(),
            level: core.map(|core| core.level),
            constellation: owned.map(|owned| avatar::talent_count(world, owned)),
        });
    }

    avatars
}

/// The current preset's avatar ids in slot order, as `team set` takes them back.
fn team(world: &World, player: Entity) -> Vec<u32> {
    let teams = world.get::<Teams>(player);
    let Some(preset) = teams.and_then(|teams| teams.presets.get(&teams.current)) else {
        return Vec::new();
    };

    preset
        .avatars
        .iter()
        .copied()
        .filter_map(|guid| avatar::by_guid(world, player, guid))
        .filter_map(|avatar| world.get::<Avatar>(avatar))
        .map(|avatar| avatar.avatar_id.0)
        .collect()
}

fn row_element(tables: &AvatarTables, row: &AvatarRow) -> ElementType {
    let depot = tables.skill_depots.get(row.skill_depot_id);
    let skill = depot.and_then(|depot| tables.skills.get(depot.energy_skill));

    skill.map_or(ElementType::None, |skill| skill.cost_elem_type)
}

/// `QUALITY_ORANGE_SP`'s 105 is a five-star too.
fn quality(quality: QualityType) -> u32 {
    match quality {
        QualityType::OrangeSp => QualityType::Orange.code(),
        quality => quality.code(),
    }
}

fn element_name(element: ElementType) -> &'static str {
    match element {
        ElementType::Fire => "Pyro",
        ElementType::Water => "Hydro",
        ElementType::Wind => "Anemo",
        ElementType::Electric => "Electro",
        ElementType::Grass => "Dendro",
        ElementType::Ice => "Cryo",
        ElementType::Rock => "Geo",
        _ => "None",
    }
}

fn weapon_name(weapon: WeaponType) -> &'static str {
    match weapon {
        WeaponType::SwordOneHand => "Sword",
        WeaponType::Claymore => "Claymore",
        WeaponType::Pole => "Polearm",
        WeaponType::Bow => "Bow",
        WeaponType::Catalyst => "Catalyst",
        _ => "None",
    }
}

/// One page of the item tables, `owned` left at 0 for `fill_owned`.
fn search_items(data: &ResourcePack, lang: Lang, query: &ItemQuery) -> ItemPage {
    let wants = |kind: ItemKind| query.kind == ItemKind::All || query.kind == kind;
    let item = data.item();
    let mut rows: Vec<(ItemKind, ItemId, u32, &str)> = Vec::new();
    if wants(ItemKind::Material) {
        let materials = item.materials.iter();
        rows.extend(materials.map(|row| {
            (
                ItemKind::Material,
                row.id,
                row.rank_level,
                row.icon.as_str(),
            )
        }));
    }
    if wants(ItemKind::Weapon) {
        let weapons = data.weapon().weapons.iter();
        rows.extend(
            weapons.map(|row| (ItemKind::Weapon, row.id, row.rank_level, row.icon.as_str())),
        );
    }
    if wants(ItemKind::Artifact) {
        let artifacts = item.reliquaries.iter();
        rows.extend(artifacts.map(|row| {
            (
                ItemKind::Artifact,
                row.id,
                row.rank_level,
                row.icon.as_str(),
            )
        }));
    }
    if wants(ItemKind::Furniture) {
        rows.extend(
            item.furniture
                .iter()
                .map(|row| (ItemKind::Furniture, row.id, 0, row.icon.as_str())),
        );
    }

    let needle = query.query.trim().to_lowercase();
    let mut page = ItemPage { total: 0, items: Vec::new() };
    for (kind, id, quality, icon) in rows {
        let name = localized(data.names(), NameKind::Item, lang, id.0);
        let found = needle.is_empty()
            || id.0.to_string() == needle
            || name.to_lowercase().contains(&needle);
        if !found {
            continue;
        }

        if page.total >= query.offset && page.items.len() < query.limit {
            let name = name.to_owned();
            page.items.push(ItemEntry {
                id: id.0,
                name,
                quality,
                kind,
                owned: 0,
                icon: icon.to_owned(),
            });
        }

        page.total += 1;
    }

    page
}

/// Stacks for materials and furniture, the bag's own pieces for weapons and artifacts.
fn fill_owned(world: &mut World, player: Entity, items: &mut [ItemEntry]) {
    let mut pieces: BTreeMap<u32, u32> = BTreeMap::new();
    let mut weapons = world.query::<(&Weapon, &ChildOf)>();
    for (weapon, parent) in weapons.iter(world) {
        if parent.parent() == player {
            *pieces.entry(weapon.item_id.0).or_default() += 1;
        }
    }

    let mut artifacts = world.query::<(&Reliquary, &ChildOf)>();
    for (artifact, parent) in artifacts.iter(world) {
        if parent.parent() == player {
            *pieces.entry(artifact.item_id.0).or_default() += 1;
        }
    }

    for entry in items {
        entry.owned = match entry.kind {
            ItemKind::Weapon | ItemKind::Artifact => pieces.get(&entry.id).copied().unwrap_or(0),
            _ => item::count(world, player, ItemId(entry.id)),
        };
    }
}

fn quest_snapshot(world: &World, player: Entity) -> Option<QuestSnapshot> {
    let data = world.resource::<GameData>().0.clone();
    let book = world.get::<QuestBook>(player)?.clone();
    let random_rows = random_rows(world, player, &book);

    let global_vars = data.quest().global_vars.iter();
    let global_vars = global_vars.map(|row| GlobalVar {
        id: row.id,
        value: quest_global_var(world, player, row.id),
    });

    Some(QuestSnapshot {
        book,
        random_rows,
        global_vars: global_vars.collect(),
    })
}

/// `quest_snapshot` of one main, with no global vars.
fn main_snapshot(world: &World, player: Entity, main: MainQuestId) -> QuestSnapshot {
    let Some(book) = world.get::<QuestBook>(player) else {
        return QuestSnapshot::default();
    };

    let book = book.of_main(main);
    let random_rows = random_rows(world, player, &book);

    QuestSnapshot { book, random_rows, global_vars: Vec::new() }
}

fn random_rows(world: &World, player: Entity, book: &QuestBook) -> BTreeMap<QuestId, SubQuestRow> {
    let data = world.resource::<GameData>().0.clone();

    let mut random_rows = BTreeMap::new();
    for quest in book.quests().filter(|quest| is_random_quest(quest.id)) {
        if let Some(row) = sub_row(world, player, data.quest(), quest.id) {
            random_rows.insert(quest.id, row.into_owned());
        }
    }

    random_rows
}

/// Every parent the book holds with its live or recorded steps, then the global vars.
fn quests(data: &ResourcePack, lang: Lang, snapshot: QuestSnapshot) -> QuestList {
    let QuestSnapshot { book, random_rows, global_vars } = snapshot;

    let mut live: BTreeMap<MainQuestId, Vec<&SubQuest>> = BTreeMap::new();
    for quest in book.quests() {
        live.entry(quest.main).or_default().push(quest);
    }

    let mains: BTreeSet<MainQuestId> = book
        .parents()
        .map(|parent| parent.id)
        .chain(live.keys().copied())
        .collect();
    let mut parents = Vec::with_capacity(mains.len());
    for main in mains {
        let parent = book.parent(main);
        let mut subs: Vec<SubEntry> = live
            .get(&main)
            .into_iter()
            .flatten()
            .map(|quest| live_sub(data, &random_rows, lang, quest))
            .collect();
        for (&id, &state) in parent.iter().flat_map(|parent| &parent.children) {
            if !subs.iter().any(|sub| sub.id == id.0) {
                subs.push(recorded_sub(data, lang, id, state));
            }
        }

        subs.sort_by_key(|sub| (sub.order, sub.id));
        let row = main_row(data, main);
        parents.push(ParentEntry {
            id: main.0,
            title: localized(data.names(), NameKind::Quest, lang, main.0).to_owned(),
            kind: row.map_or("", main_type),
            hidden: row.is_some_and(|row| row.show_type == QuestShowType::Hidden),
            state: parent.map_or("running", |parent| parent_state(parent.state)),
            vars: parent.map_or_else(Vec::new, |parent| parent.quest_vars.to_vec()),
            subs,
        });
    }

    QuestList { parents, global_vars }
}

fn live_sub(
    data: &ResourcePack,
    random_rows: &BTreeMap<QuestId, SubQuestRow>,
    lang: Lang,
    quest: &SubQuest,
) -> SubEntry {
    let row = match is_random_quest(quest.id) {
        true => random_rows.get(&quest.id),
        false => data.quest().subs.get(quest.id),
    };
    let (order, finish, fail) = match row {
        Some(row) => (row.order, &row.finish_cond[..], &row.fail_cond[..]),
        None => (0, &[][..], &[][..]),
    };

    SubEntry {
        id: quest.id.0,
        title: localized(data.names(), NameKind::Quest, lang, quest.id.0).to_owned(),
        state: quest_state(quest.state),
        order,
        finish: conds(finish, &quest.finish_progress),
        fail: conds(fail, &quest.fail_progress),
    }
}

/// A step its finished parent recorded, which keeps no progress.
fn recorded_sub(data: &ResourcePack, lang: Lang, id: QuestId, state: QuestState) -> SubEntry {
    SubEntry {
        id: id.0,
        title: localized(data.names(), NameKind::Quest, lang, id.0).to_owned(),
        state: quest_state(state),
        order: data.quest().subs.get(id).map_or(0, |row| row.order),
        finish: Vec::new(),
        fail: Vec::new(),
    }
}

fn conds(conds: &[QuestContent], progress: &[u32]) -> Vec<CondEntry> {
    let entry = |(index, cond): (usize, &QuestContent)| CondEntry {
        kind: type_name(&cond.kind, QuestContentType::excel_name),
        params: cond.params.clone(),
        progress: progress.get(index).copied().unwrap_or(0),
        count: cond.count,
    };

    conds.iter().enumerate().map(entry).collect()
}

fn main_row(data: &ResourcePack, main: MainQuestId) -> Option<&MainQuestRow> {
    let quests = data.quest();
    quests
        .mains
        .get(main)
        .or_else(|| quests.random_mains.get(main))
}

fn main_type(row: &MainQuestRow) -> &'static str {
    match row.kind {
        MainQuestType::Archon => "AQ",
        MainQuestType::Festival => "FQ",
        MainQuestType::Legend => "LQ",
        MainQuestType::Event => "EQ",
        MainQuestType::Daily => "DQ",
        MainQuestType::Impression => "IQ",
        MainQuestType::Vice => "VQ",
        MainQuestType::World => "WQ",
    }
}

fn parent_state(state: ParentQuestState) -> &'static str {
    match state {
        ParentQuestState::None => "running",
        ParentQuestState::Finished => "finished",
        ParentQuestState::Failed | ParentQuestState::Canceled => "failed",
    }
}

pub(crate) fn quest_state(state: QuestState) -> &'static str {
    match state {
        QuestState::None | QuestState::Unstarted => "unstarted",
        QuestState::Unfinished => "running",
        QuestState::Finished => "finished",
        QuestState::Failed => "failed",
    }
}

fn type_name<T: Copy>(kind: &TypeName<T>, excel_name: fn(T) -> &'static str) -> String {
    match kind {
        TypeName::Known(kind) => excel_name(*kind).to_owned(),
        TypeName::Unknown(name) => name.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use open_shen_commands::{
        ArgType, ArgValue, TargetRule, Text, arg, command, legacy, literal, player,
    };
    use open_shen_ecs::prelude::spawn_player;
    use open_shen_player_core::basic::profile::ProfilePictureId;
    use open_shen_proto::Packet;
    use open_shen_resources::{
        FishBaitRow, GadgetTables, ItemTables, MaterialRow, NameRow, ProfilePictureRow, Table,
    };
    use open_shen_transport::catalogue::node;
    use open_shen_transport::proto::{ListOnlineReq, ListOnlineRsp, PlayerNickname};
    use open_shen_transport::{Broker, Delivery, InProcessBus, QueueGroup, Service, ServiceKind};
    use open_shen_types::ClientSeq;
    use serde_json::json;

    use super::*;
    use crate::commands::handle::Console;
    use crate::config::LoginSaveConfig;
    use crate::runtime::RuntimeConfig;
    use crate::runtime::testing::{
        big, broker, empty_registry, env, env_on, fixture_pack, game_broker, test_pack,
    };

    const UID: Uid = Uid(100_000_001);

    fn failure(msg: &str) -> (Value, Code) {
        let (id, failure) = parse_request(msg).unwrap_err();
        (id, failure.code)
    }

    fn held(text: &str) -> PermissionSet {
        PermissionSet::parse(text).unwrap()
    }

    #[test]
    fn an_unknown_op_or_unreadable_json_is_a_bad_request() {
        let unknown = failure(r#"{"v": 1, "id": 7, "op": "fly"}"#);
        let broken = failure("{\"op\": ");
        let no_line = failure(r#"{"v": 1, "id": "a", "op": "run"}"#);
        let newer = failure(r#"{"v": 2, "id": 8, "op": "hello"}"#);

        assert_eq!(unknown, (json!(7), Code::BadRequest));
        assert_eq!(broken, (Value::Null, Code::BadRequest));
        assert_eq!(no_line, (json!("a"), Code::BadRequest));
        assert_eq!(newer, (json!(8), Code::BadRequest));
        let (_, missing) = parse_request(r#"{"v": 1, "id": "a", "op": "run"}"#).unwrap_err();
        assert_eq!(
            missing.message,
            "The request is not valid: missing field line."
        );
    }

    #[test]
    fn a_names_request_reads_its_kind_prefix_args_and_target() {
        let point = r#"{"v": 1, "id": 1, "op": "names", "kind": "point", "prefix": "1",
            "args": {"values": [["scene", {"id": 3}]]}, "target": "@s"}"#;
        let players = r#"{"v": 1, "id": 2, "op": "names", "kind": "player"}"#;

        let point = parse_request(point).unwrap().op;
        let players = parse_request(players).unwrap().op;

        let scene = Args::from_iter([("scene", ArgValue::Id(3))]);
        let wanted = NameQuery {
            kind: NameSource::Lookup(LookupKey::Point),
            prefix: "1".to_owned(),
            args: scene,
            target: Some(PlayerSpec::Caller),
        };
        assert_eq!(point, Op::Names(wanted));
        let everyone = NameQuery {
            kind: NameSource::Player,
            prefix: String::new(),
            args: Args::default(),
            target: None,
        };
        assert_eq!(players, Op::Names(everyone));
    }

    #[test]
    fn a_names_request_for_a_kind_this_game_lacks_is_a_bad_request() {
        let newer = failure(r#"{"v": 1, "id": 3, "op": "names", "kind": "furniture_suite"}"#);
        let unknown = failure(r#"{"v": 1, "id": 4, "op": "names", "kind": "unknown"}"#);
        let bad_target =
            failure(r#"{"v": 1, "id": 5, "op": "names", "kind": "item", "target": "x"}"#);

        assert_eq!(newer, (json!(3), Code::BadRequest));
        assert_eq!(unknown, (json!(4), Code::BadRequest));
        assert_eq!(bad_target, (json!(5), Code::BadRequest));
    }

    #[test]
    fn a_names_refusal_we_word_is_answered_as_it_is() {
        let kind = r#"{"v": 1, "id": 3, "op": "names", "kind": "furniture_suite"}"#;
        let target = r#"{"v": 1, "id": 5, "op": "names", "kind": "item", "target": "bob"}"#;
        let missing = r#"{"v": 1, "id": 6, "op": "names"}"#;

        let message = |request| parse_request(request).unwrap_err().1.message;

        assert_eq!(
            message(kind),
            "No lookup kind is called \"furniture_suite\"."
        );
        assert_eq!(
            message(target),
            "\"bob\" is not a target. Use @s, @a, @w or @<uid>."
        );
        assert_eq!(
            message(missing),
            "The request is not valid: missing field kind."
        );
    }

    /// `quest accept|clear <player> <quest>` here, and a legacy `fly` from another game.
    fn quest_and_fly() -> CommandTrees<()> {
        let step = |verb| {
            let quest = arg("quest", ArgType::int(1, 99_999)).runs(());
            literal(verb).then(player().then(quest))
        };
        let quest = command("quest", "command.quest")
            .target(TargetRule::Player)
            .then(step("accept"))
            .then(step("clear"));
        let mut registry = CommandTrees::new(vec![quest]).unwrap();

        let fly = legacy("fly", "command.fly", TargetRule::Player, ());
        let fly = CommandTrees::new(vec![fly]).unwrap().commands()[0].flatten();
        assert!(registry.replace_remote(vec![fly], |_| ()).is_empty());

        registry
    }

    #[test]
    fn the_tree_lists_every_command_with_the_nodes_the_player_may_use() {
        let entries = trees(
            &quest_and_fly(),
            &held("command.quest.accept"),
            Locale::EnUs,
        );

        let name = |entry: &TreeEntry| entry.tree.nodes[0].kind.name().to_owned();
        assert_eq!(
            entries.iter().map(name).collect::<Vec<_>>(),
            ["quest", "fly"]
        );
        let quest = &entries[0];
        let allowed = |verb: &str| {
            let at = quest
                .tree
                .nodes
                .iter()
                .position(|node| node.kind.name() == verb);
            quest.allowed[at.unwrap()]
        };
        assert!(allowed("quest") && allowed("accept"));
        assert!(!allowed("clear"));
        assert!(entries[1].allowed.iter().all(|allowed| !allowed));
    }

    #[test]
    fn the_command_list_names_the_builtins_and_marks_what_the_player_may_run() {
        let registry = CommandRegistry::new(crate::commands::stock_commands()).unwrap();

        let entries = commands(&registry, &held("command.give"), Locale::EnUs);

        let entry = |name: &str| entries.iter().find(|entry| entry.name == name).unwrap();
        assert_eq!(entries[0].name, "help");
        assert_eq!(entries[1].name, "target");
        assert_eq!(entry("target").aliases, ["t"]);
        assert_eq!(entry("target").usage, "target <player> | target off");
        assert_eq!(entry("give").usage, "give <player> <item> [count]");
        assert!(entry("help").allowed && entry("target").allowed && entry("give").allowed);
        assert!(!entry("kick").allowed);
    }

    #[test]
    fn any_others_grant_shows_the_player_everyone_online() {
        let registry = quest_and_fly();

        assert!(sees_others(&registry, &held("command.fly.others")));
        assert!(sees_others(&registry, &held("*")));
        assert!(!sees_others(
            &registry,
            &held("command.quest.*,-command.quest.others")
        ));
        assert!(!sees_others(&registry, &held("command.selector.many")));
    }

    #[test]
    fn a_request_reads_its_op_fields_and_caps_the_item_limit() {
        let run = parse_request(r#"{"v": 1, "id": 1, "op": "run", "line": "give 201 x1000"}"#);
        let typed = r#"{"v": 1, "id": 4, "op": "run", "line": "kick", "console": true}"#;
        let typed = parse_request(typed);
        let items =
            r#"{"v": 1, "id": 2, "op": "items", "lang": 2, "kind": "weapon", "limit": 900}"#;
        let items = parse_request(items);
        let hello = parse_request(r#"{"id": 3, "op": "hello"}"#);

        let run_op = Op::Run { line: "give 201 x1000".to_owned(), console: false };
        assert_eq!(run.unwrap().op, run_op);
        let typed_op = Op::Run { line: "kick".to_owned(), console: true };
        assert_eq!(typed.unwrap().op, typed_op);
        let items = items.unwrap();
        assert_eq!(items.lang, Some(LanguageType::SC));
        let query = ItemQuery {
            query: String::new(),
            kind: ItemKind::Weapon,
            offset: 0,
            limit: MAX_ITEMS,
        };
        assert_eq!(items.op, Op::Items(query));
        let hello = hello.unwrap();
        assert_eq!(
            (hello.id, hello.lang, hello.op),
            (json!(3), None, Op::Hello)
        );
    }

    #[test]
    fn quests_need_a_quest_node_and_the_other_ops_need_nothing() {
        let quests = check(&Op::Quests, &held("command.give"));
        let granted = check(&Op::Quests, &held("command.*"));
        let every_sub = check(&Op::Quests, &held("command.quest.*"));
        let one_sub = check(&Op::Quests, &held("command.quest.accept"));
        let denied = check(&Op::Quests, &held("*,-command.quest"));
        let hello = check(&Op::Hello, &PermissionSet::empty());
        let items = check(&Op::Items(ItemQuery::default()), &PermissionSet::empty());

        assert_eq!(quests.unwrap_err().code, Code::Permission);
        assert_eq!(granted, Ok(()));
        assert_eq!(every_sub, Ok(()));
        assert_eq!(one_sub, Ok(()));
        assert_eq!(denied.unwrap_err().code, Code::Permission);
        assert_eq!(hello, Ok(()));
        assert_eq!(items, Ok(()));
    }

    #[test]
    fn the_quest_book_and_quest_main_ops_read_their_fields() {
        let book = parse_request(r#"{"v": 1, "id": 4, "op": "quest_book", "lang": 1}"#);
        let main = parse_request(r#"{"v": 1, "id": 5, "op": "quest_main", "main": 351}"#);
        let no_main = failure(r#"{"v": 1, "id": 6, "op": "quest_main"}"#);

        assert_eq!(book.unwrap().op, Op::QuestBook);
        let main = main.unwrap();
        assert_eq!(
            (main.id, main.op),
            (json!(5), Op::QuestMain { main: MainQuestId(351) })
        );
        assert_eq!(no_main, (json!(6), Code::BadRequest));
    }

    #[test]
    fn the_quest_book_and_quest_main_need_command_quest() {
        let main = Op::QuestMain { main: MainQuestId(351) };

        let book = check(&Op::QuestBook, &held("command.give"));
        let one = check(&main, &held("command.give"));
        let granted = check(&main, &held("command.quest"));

        assert_eq!(book.unwrap_err().code, Code::Permission);
        assert_eq!(one.unwrap_err().code, Code::Permission);
        assert_eq!(granted, Ok(()));
    }

    #[test]
    fn replies_encode_as_the_protocol_document_spells_them() {
        let list = CommandTrees::new(vec![command("list", "command.list").runs(())]).unwrap();
        let lines = RunLines {
            lines: vec!["Gave 1,000 Primogem.".to_owned()],
            success: true,
            styled: Some(Styled::success(
                Text::new().plain("Gave ").value("1,000 Primogem."),
            )),
            target: None,
        };
        let ran = json_rsp(Reply::new(json!(7), Ok(Data::Run(lines))));
        let refused = Failure::new(
            Code::Permission,
            "You do not have the permission command.quest, which this request needs.",
        );
        let refused = json_rsp(Reply::new(json!(8), Err(refused)));
        let avatar = AvatarEntry {
            id: 10_000_002,
            name: "Kamisato Ayaka".to_owned(),
            quality: 5,
            element: "Cryo",
            weapon: "Sword",
            owned: false,
            playable: true,
            icon: "UI_AvatarIcon_Ayaka".to_owned(),
            level: None,
            constellation: None,
        };
        let avatars = Data::Avatars(AvatarList { avatars: vec![avatar], team: vec![10_000_002] });
        let avatars = json_rsp(Reply::new(json!(9), Ok(avatars)));
        let hello = Data::Hello(Hello {
            uid: 100_000_001,
            nickname: "Traveler".to_owned(),
            level: 60,
            profile_icon: "UI_AvatarIcon_PlayerGirl_Circle".to_owned(),
            permissions: "*".to_owned(),
            commands: Vec::new(),
            tree: Some(trees(&list, &held("*"), Locale::EnUs)),
            target: Some(PlayerSpec::Uid(Uid(100_000_002))),
        });
        let hello = json_rsp(Reply::new(json!(10), Ok(hello)));
        let mora = Candidate { id: 202, name: "Mora".into(), detail: "".into() };
        let mora = NameEntry { candidate: mora, unique: true };
        let names = Data::Names(NameList { names: vec![mora] });
        let names = json_rsp(Reply::new(json!(11), Ok(names)));

        assert_eq!(
            (ran.msg.as_str(), ran.retcode, ran.retmsg.as_str()),
            (
                concat!(
                    r#"{"v":1,"id":7,"ok":true,"data":{"lines":["Gave 1,000 Primogem."],"#,
                    r#""success":true,"styled":{"status":"success","lines":[[{"text":"Gave ","#,
                    r#""style":"plain"},{"text":"1,000 Primogem.","style":"value"}]]},"#,
                    r#""target":null}}"#
                ),
                0,
                ""
            )
        );
        assert_eq!(
            (refused.msg.as_str(), refused.retcode),
            (
                r#"{"v":1,"id":8,"ok":false,"error":{"code":"permission","message":"You do not have the permission command.quest, which this request needs."}}"#,
                1
            )
        );
        assert_eq!(
            avatars.msg,
            r#"{"v":1,"id":9,"ok":true,"data":{"avatars":[{"id":10000002,"name":"Kamisato Ayaka","quality":5,"element":"Cryo","weapon":"Sword","owned":false,"playable":true,"icon":"UI_AvatarIcon_Ayaka"}],"team":[10000002]}}"#
        );
        let hello: Value = serde_json::from_str(&hello.msg).unwrap();
        let list_nodes = serde_json::to_value(list.commands()[0].flatten().nodes).unwrap();
        assert_eq!(
            hello,
            json!({"v": 1, "id": 10, "ok": true, "data": {
                "uid": 100000001,
                "nickname": "Traveler",
                "level": 60,
                "profile_icon": "UI_AvatarIcon_PlayerGirl_Circle",
                "permissions": "*",
                "commands": [],
                "tree": [{ "target": "none", "nodes": list_nodes, "allowed": [true] }],
                "target": "@100000002",
            }})
        );
        assert_eq!(
            names.msg,
            r#"{"v":1,"id":11,"ok":true,"data":{"names":[{"id":202,"name":"Mora","detail":"","unique":true}]}}"#
        );
    }

    #[test]
    fn the_profile_icon_is_the_picture_s_sprite_then_the_head_avatar_s_icon() {
        let mut pack = test_pack();
        let picture = ProfilePictureRow {
            id: 2,
            icon_path: "UI_AvatarIcon_PlayerGirl_Circle".to_owned(),
            ..ProfilePictureRow::default()
        };
        let ayaka = AvatarRow {
            id: AvatarId(10_000_002),
            icon_name: "UI_AvatarIcon_Ayaka".to_owned(),
            ..AvatarRow::default()
        };
        pack.set_avatar(AvatarTables {
            avatars: Table::from_rows("avatars", vec![ayaka]).unwrap(),
            profile_pictures: Table::from_rows("pictures", vec![picture]).unwrap(),
            ..AvatarTables::default()
        });
        let mut world = World::new();
        world.insert_resource(GameData(Arc::new(pack)));
        let player = spawn_player(&mut world, UID).unwrap();
        let mut profile = Profile::default();
        profile.head_image.picture = ProfilePictureId(2);
        world.entity_mut(player).insert(profile);

        assert_eq!(
            profile_icon(&world, player),
            "UI_AvatarIcon_PlayerGirl_Circle"
        );
        world.get_mut::<Profile>(player).unwrap().head_image.picture = ProfilePictureId(9);
        assert_eq!(profile_icon(&world, player), "");
        world
            .get_mut::<Profile>(player)
            .unwrap()
            .head_image
            .avatar_id = AvatarId(10_000_002);
        assert_eq!(profile_icon(&world, player), "UI_AvatarIcon_Ayaka");
    }

    /// Materials 101, 102 and 202, the first two named.
    fn item_pack() -> ResourcePack {
        let mut pack = test_pack();
        let material = |id| MaterialRow {
            id: ItemId(id),
            rank_level: 1,
            ..MaterialRow::default()
        };
        let materials = vec![material(101), material(102), material(202)];
        let materials = Table::from_rows("materials", materials).unwrap();
        pack.set_item(ItemTables { materials, ..ItemTables::default() });
        let name = |id, name: &str| NameRow {
            kind: NameKind::Item,
            id,
            name: name.to_owned(),
            alias: false,
        };
        let names = vec![name(101, "Fixture Ore"), name(102, "Fixture Ore Chunk")];
        pack.set_names(NameIndex::from_rows(BTreeMap::from([(Lang::En, names)])));

        pack
    }

    #[test]
    fn an_item_search_matches_the_name_or_the_id_and_pages() {
        let pack = item_pack();
        let search = |query: &str, kind, offset| {
            let query = ItemQuery { query: query.to_owned(), kind, offset, limit: 1 };
            search_items(&pack, Lang::Jp, &query)
        };

        let ores = search("ORE", ItemKind::Material, 0);
        let second = search(" ore ", ItemKind::All, 1);
        let by_id = search("202", ItemKind::All, 0);
        let weapons = search("", ItemKind::Weapon, 0);

        let ids = |page: &ItemPage| page.items.iter().map(|item| item.id).collect::<Vec<_>>();
        assert_eq!((ores.total, ids(&ores)), (2, vec![101]));
        let first = &ores.items[0];
        assert_eq!(
            (first.name.as_str(), first.kind),
            ("Fixture Ore", ItemKind::Material)
        );
        assert_eq!((second.total, ids(&second)), (2, vec![102]));
        assert_eq!((by_id.total, by_id.items[0].name.as_str()), (1, ""));
        assert_eq!(weapons.total, 0);
    }

    #[test]
    fn a_request_past_the_in_flight_limit_is_answered_busy() {
        let mut world = World::new();
        world.init_resource::<Outbox>();
        let player = spawn_player(&mut world, UID).unwrap();
        let in_flight = InFlight::default();
        world.entity_mut(player).insert(in_flight.clone());
        let ctx = HandlerCtx {
            uid: UID,
            player,
            client_seq: ClientSeq(1),
            sent_ms: None,
        };
        let talk = |msg: &str| GmTalkReq { msg: msg.to_owned(), ..GmTalkReq::default() };
        let mut held: Vec<Slot> = (0..IN_FLIGHT_LIMIT)
            .map(|_| in_flight.reserve().unwrap())
            .collect();

        on_gm_talk(
            &mut world,
            &ctx,
            talk(r#"{"v": 1, "id": 5, "op": "hello"}"#),
        );
        let busy = world.resource_mut::<Outbox>().take();
        held.pop();
        on_gm_talk(&mut world, &ctx, talk("help"));

        let [busy] = busy.as_slice() else {
            panic!("one answer expected");
        };
        let Packet::GmTalkRsp(busy) = &busy.packet else {
            panic!("a GM talk answer expected");
        };
        assert_eq!(
            busy.msg,
            r#"{"v":1,"id":5,"ok":false,"error":{"code":"internal","message":"Too many requests are waiting for an answer. Wait for an answer, then send this request again."}}"#
        );
        assert!(world.resource::<Outbox>().is_empty());
        assert_eq!(in_flight.0.load(Ordering::Relaxed), IN_FLIGHT_LIMIT);
    }

    #[test]
    fn a_subscribe_keeps_only_the_known_topics_the_player_may_hear() {
        let msg =
            r#"{"v": 1, "id": 9, "op": "subscribe", "topics": ["quests", "weather", "quests"]}"#;
        let asked = parse_request(msg).unwrap();
        let none = failure(r#"{"v": 1, "id": 10, "op": "subscribe"}"#);

        let Op::Subscribe { topics } = asked.op else {
            panic!("a subscribe expected");
        };
        assert_eq!(topics, [Topic::Quests, Topic::Unknown, Topic::Quests]);
        assert_eq!(
            allowed_topics(&topics, &held("command.quest")),
            [Topic::Quests]
        );
        assert!(allowed_topics(&topics, &held("command.give")).is_empty());
        assert_eq!(
            check(&Op::Subscribe { topics }, &PermissionSet::empty()),
            Ok(())
        );
        assert_eq!(none, (json!(10), Code::BadRequest));
    }

    #[test]
    fn a_quest_chain_clamps_its_depth_and_needs_command_quest() {
        let deep =
            parse_request(r#"{"v": 1, "id": 11, "op": "quest_chain", "main": 351, "depth": 9}"#);
        let bare = parse_request(r#"{"v": 1, "id": 12, "op": "quest_chain", "main": 351}"#);
        let main = MainQuestId(351);
        let chain = Op::QuestChain { main, depth: 1, expand: Vec::new() };

        let deep_chain = Op::QuestChain { main, depth: MAX_DEPTH, expand: Vec::new() };
        assert_eq!(deep.unwrap().op, deep_chain);
        assert_eq!(
            bare.unwrap().op,
            Op::QuestChain { main, depth: 0, expand: Vec::new() }
        );
        assert_eq!(
            check(&chain, &held("command.give")).unwrap_err().code,
            Code::Permission
        );
        assert_eq!(check(&chain, &held("command.quest")), Ok(()));
    }

    #[test]
    fn a_quest_chain_expands_up_to_eight_integer_mains() {
        let chain = |expand: &str| {
            format!(r#"{{"v": 1, "id": 13, "op": "quest_chain", "main": 355, "expand": {expand}}}"#)
        };
        let nine = format!("{:?}", [360; 9]);

        let two = parse_request(&chain("[360, 361]")).unwrap().op;

        let expand = vec![MainQuestId(360), MainQuestId(361)];
        assert_eq!(
            two,
            Op::QuestChain { main: MainQuestId(355), depth: 0, expand }
        );
        assert!(parse_request(&chain(&format!("{:?}", [360; 8]))).is_ok());
        for bad in [
            nine.as_str(),
            "360",
            r#"["360"]"#,
            "[360.5]",
            "[-1]",
            "null",
        ] {
            assert_eq!(failure(&chain(bad)), (json!(13), Code::BadRequest), "{bad}");
        }
    }

    #[test]
    fn a_subscribe_reply_lists_the_topics_now_on() {
        let topics = Data::Subscribe(Topics { topics: vec![Topic::Quests] });

        let reply = json_rsp(Reply::new(json!(9), Ok(topics)));

        assert_eq!(
            reply.msg,
            r#"{"v":1,"id":9,"ok":true,"data":{"topics":["quests"]}}"#
        );
    }

    fn online(env: &RuntimeEnv, permissions: &str) -> OnlineEntry {
        OnlineEntry {
            world: env.directory.get_or_start(big(UID.0), env),
            session: None,
            epoch: LoginEpoch::new(1).unwrap(),
            account: open_shen_types::AccountId(1),
            permissions: held(permissions),
            created_at: open_shen_types::UnixMillis(0),
            account_updated_at: Default::default(),
        }
    }

    #[tokio::test]
    async fn a_plain_line_runs_with_the_players_permissions() {
        let env = env(empty_registry());
        let console = Arc::new(Console::new(env.clone(), Lang::En, Duration::from_secs(10)));
        env.console.attach(&console);
        let online = online(&env, "command.give");
        let target = SharedTarget::default();

        let help = text_rsp(&env, &online, UID, "help", None, &target).await;
        let spawn = text_rsp(&env, &online, UID, "spawn gadget 70210101", None, &target).await;

        assert_eq!(help.retcode, RETCODE_OK);
        assert!(
            help.msg.lines().any(|line| line.starts_with("give")),
            "{help:?}"
        );
        assert!(!help.msg.contains("spawn"), "{help:?}");
        assert_eq!(spawn.retcode, RETCODE_FAILED);
        assert!(
            spawn.msg.contains("no command called \"spawn\""),
            "{spawn:?}"
        );
    }

    /// An env whose console runs lines and resolves names over `pack`.
    fn serving(pack: ResourcePack) -> (RuntimeEnv, Arc<Console>) {
        serving_on(pack, game_broker().1)
    }

    fn serving_on(pack: ResourcePack, broker: Broker) -> (RuntimeEnv, Arc<Console>) {
        let config = RuntimeConfig::default();
        let (mut env, _saves) =
            env_on(empty_registry(), config, broker, LoginSaveConfig::default());
        env.data = Arc::new(pack);
        let console = Arc::new(Console::new(env.clone(), Lang::En, Duration::from_secs(10)));
        env.console.attach(&console);

        (env, console)
    }

    #[tokio::test]
    async fn a_console_target_line_is_remembered_and_a_page_line_leaves_it_alone() {
        let (env, _console) = serving(test_pack());
        let online = online(&env, "*");
        let target = SharedTarget::default();
        let run = |line: &str, console| Op::Run { line: line.to_owned(), console };

        let set = run_op(
            &env,
            &online,
            UID,
            None,
            run("target @100000002", true),
            &target,
        );
        let set = set.await;
        let page = run_op(
            &env,
            &online,
            UID,
            None,
            run("target @100000003", false),
            &target,
        );
        let page = page.await;
        let remembered = target.lock().await.get();
        let off = run_op(&env, &online, UID, None, run("target off", true), &target).await;

        let (Ok(Data::Run(set)), Ok(Data::Run(page)), Ok(Data::Run(off))) = (set, page, off) else {
            panic!("run answers expected");
        };
        let lumine = Some(PlayerSpec::Uid(Uid(100_000_002)));
        assert_eq!(
            (set.success, set.target, page.target, remembered),
            (true, lumine, lumine, lumine)
        );
        assert_eq!((off.target, target.lock().await.get()), (None, None));
    }

    #[tokio::test]
    async fn a_page_target_line_is_refused_since_nothing_would_remember_it() {
        let (env, _console) = serving(test_pack());
        let online = online(&env, "*");
        let target = SharedTarget::default();

        for line in ["target @s", "target off"] {
            let op = Op::Run { line: line.to_owned(), console: false };
            let Ok(Data::Run(ran)) = run_op(&env, &online, UID, None, op, &target).await else {
                panic!("a run answer expected");
            };

            assert!(!ran.success, "{line}: {:?}", ran.lines);
            assert_eq!(ran.target, None, "{line}");
        }
    }

    #[tokio::test]
    async fn a_names_search_offers_what_a_line_would_resolve() {
        let (env, _console) = serving(item_pack());
        let query = NameQuery {
            kind: NameSource::Lookup(LookupKey::Item),
            prefix: "Fixture Ore".to_owned(),
            args: Args::default(),
            target: None,
        };

        let ores = names(&env, &online(&env, ""), UID, None, query)
            .await
            .unwrap();

        assert_eq!(ids(&ores), [101, 102]);
        assert_eq!(ores[0].candidate.name.as_ref(), "Fixture Ore");
    }

    fn ids(found: &[NameEntry]) -> Vec<u32> {
        found.iter().map(|entry| entry.candidate.id).collect()
    }

    /// Baits 101, 103 and 104; 102 shares 101's name, and a Japanese 105 has 104's.
    fn bait_pack() -> ResourcePack {
        let mut pack = test_pack();
        let name = |id, name: &str| NameRow {
            kind: NameKind::Item,
            id,
            name: name.to_owned(),
            alias: false,
        };
        let english = vec![
            name(101, "Fixture Bait"),
            name(102, "Fixture Bait"),
            name(103, "Fixture Lure"),
            name(104, "Fixture Worm"),
        ];
        let japanese = vec![name(105, "Fixture Worm")];
        let names = BTreeMap::from([(Lang::En, english), (Lang::Jp, japanese)]);
        pack.set_names(NameIndex::from_rows(names));

        let bait = |id| FishBaitRow { id, ..FishBaitRow::default() };
        let baits = vec![bait(101), bait(103), bait(104)];
        let fish_baits = Table::from_rows("fish_baits", baits).unwrap();
        pack.set_gadget(GadgetTables { fish_baits, ..GadgetTables::default() });

        pack
    }

    #[tokio::test]
    async fn a_name_is_unique_only_when_a_line_in_that_language_resolves_it_to_the_row() {
        let (env, _console) = serving(bait_pack());
        let online = online(&env, "");
        let baits = || NameQuery {
            kind: NameSource::Lookup(LookupKey::FishBait),
            prefix: "fixture".to_owned(),
            args: Args::default(),
            target: None,
        };

        let english = names(&env, &online, UID, Some(Lang::En.suffix()), baits()).await;
        let japanese = names(&env, &online, UID, Some(Lang::Jp.suffix()), baits()).await;

        let unique = |found: Vec<NameEntry>| {
            let rows = found
                .into_iter()
                .map(|entry| (entry.candidate.id, entry.unique));
            rows.collect::<Vec<_>>()
        };
        assert_eq!(
            unique(english.unwrap()),
            [(101, false), (103, true), (104, true)]
        );
        assert_eq!(
            unique(japanese.unwrap()),
            [(101, false), (103, true), (104, false)]
        );
    }

    #[test]
    fn a_nickname_is_unique_only_when_no_one_else_online_has_it_in_any_case() {
        let player =
            |uid, nickname: &str| OnlinePlayer { uid: Uid(uid), nickname: nickname.into() };
        let lumine = player(1, "Lumine");
        let unique = |me: &OnlinePlayer, everyone: &[OnlinePlayer]| {
            player_entry(me.clone(), everyone, |word| word == "x5").unique
        };

        let alone = unique(&lumine, &[lumine.clone(), player(2, "Lumie")]);
        let twinned = unique(&lumine, &[lumine.clone(), player(2, "LUMINE")]);
        let unlisted = unique(&lumine, &[]);
        let misread = ["1234", "@s", "x5"].map(|nickname| {
            let me = player(1, nickname);
            unique(&me, std::slice::from_ref(&me))
        });

        assert_eq!((alone, twinned, unlisted), (true, false, false));
        assert_eq!(misread, [false; 3]);
    }

    #[tokio::test]
    async fn a_point_offers_only_the_points_of_the_scene_the_line_parsed() {
        let (env, _console) = serving(fixture_pack());
        let online = online(&env, "");
        let points = |args| NameQuery {
            kind: NameSource::Lookup(LookupKey::Point),
            prefix: String::new(),
            args,
            target: None,
        };

        let scene = Args::from_iter([("scene", ArgValue::Id(3))]);
        let in_scene = names(&env, &online, UID, None, points(scene)).await;
        let no_scene = names(&env, &online, UID, None, points(Args::default())).await;

        assert_eq!(ids(&in_scene.unwrap()), [1, 2]);
        assert!(no_scene.unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_point_request_reads_its_scene_from_a_name_sent_as_a_word() {
        let mut pack = fixture_pack();
        let isle = NameRow {
            kind: NameKind::Scene,
            id: 3,
            name: "Fixture Isle".to_owned(),
            alias: false,
        };
        let scenes = BTreeMap::from([(Lang::En, vec![isle])]);
        pack.set_names(NameIndex::from_rows(scenes));
        let (env, _console) = serving(pack);
        let online = online(&env, "");
        let request = r#"{"v": 1, "id": 1, "op": "names", "kind": "point", "target": "@s",
            "args": {"values": [["scene", {"word": "Fixture Isle"}]]}}"#;

        let Op::Names(query) = parse_request(request).unwrap().op else {
            panic!("a names request expected");
        };
        let found = names(&env, &online, UID, None, query).await;

        assert_eq!(ids(&found.unwrap()), [1, 2]);
    }

    /// Node's online table, answering every `ListOnline` with `players`.
    async fn node_online(bus: &InProcessBus, players: &[(Uid, &str)]) {
        let node = broker(bus, ServiceKind::Node, 1);
        let route = node.route(&node::PLAYER_ONLINE);
        let group = Delivery::Queue(QueueGroup::service(ServiceKind::Node));
        let mut asks: Service<ListOnlineReq, ListOnlineRsp> =
            node.serve(&route, group).await.unwrap();
        let players = players.iter().map(|&(uid, nickname)| PlayerNickname {
            uid: uid.0,
            nickname: nickname.to_owned(),
            ..PlayerNickname::default()
        });
        let listed = ListOnlineRsp {
            players: players.collect(),
            ..ListOnlineRsp::default()
        };

        tokio::spawn(async move {
            while let Some(asked) = asks.next().await {
                let _ = asked.reply(&listed).await;
            }
        });
    }

    /// The caller's own player, in `me`'s world, named `nickname`.
    async fn spawn_me(me: &OnlineEntry, nickname: &str) {
        let nickname = nickname.to_owned();
        let spawned = me.world.run(move |cx| {
            let player = spawn_player(cx.world, UID).unwrap();
            let profile = Profile { nickname, ..Profile::default() };
            cx.world.entity_mut(player).insert(profile);
        });

        spawned.await.unwrap();
    }

    #[tokio::test]
    async fn only_an_others_grant_lists_the_other_players_online() {
        let (bus, game) = game_broker();
        let (env, _console) = serving_on(test_pack(), game);
        let paimon = Uid(100_000_002);
        node_online(&bus, &[(UID, "Lumine"), (paimon, "Lumie")]).await;
        let me = online(&env, "command.give");
        spawn_me(&me, "Lumine").await;
        let lu = || NameQuery {
            kind: NameSource::Player,
            prefix: "LU".to_owned(),
            args: Args::default(),
            target: None,
        };

        let alone = names(&env, &me, UID, None, lu()).await.unwrap();
        let everyone = names(&env, &online(&env, "*"), UID, None, lu())
            .await
            .unwrap();

        assert_eq!(ids(&alone), [UID.0]);
        assert_eq!(alone[0].candidate.name.as_ref(), "Lumine");
        assert_eq!(ids(&everyone), [UID.0, paimon.0]);
    }

    /// The caller's row without `.others`, before and after the dispatcher reads node's table.
    async fn my_row_beside(me: &str, other: &str) -> [bool; 2] {
        let (bus, game) = game_broker();
        let (env, console) = serving_on(test_pack(), game);
        node_online(&bus, &[(UID, me), (Uid(100_000_002), other)]).await;
        let held = online(&env, "command.give");
        spawn_me(&held, me).await;
        let all = || NameQuery {
            kind: NameSource::Player,
            prefix: String::new(),
            args: Args::default(),
            target: None,
        };

        let unfetched = names(&env, &held, UID, None, all()).await.unwrap();
        console.dispatcher().online("").await;
        let fetched = names(&env, &held, UID, None, all()).await.unwrap();

        assert_eq!((ids(&unfetched), ids(&fetched)), (vec![UID.0], vec![UID.0]));

        [unfetched[0].unique, fetched[0].unique]
    }

    #[tokio::test]
    async fn a_caller_alone_is_unique_once_the_last_fetched_table_shows_no_twin() {
        assert_eq!(my_row_beside("Lumine", "Lumie").await, [false, true]);
        assert_eq!(my_row_beside("Lumine", "LUMINE").await, [false, false]);
        assert_eq!(my_row_beside("limit5", "Lumie").await, [false, false]);
    }

    #[test]
    fn a_run_reply_past_the_cap_drops_its_styled_lines_first() {
        let text = "x".repeat(MAX_REPLY_BYTES / 2 + 1);
        let lines = RunLines {
            lines: vec![text.clone()],
            success: true,
            styled: Some(Styled::success(Text::new().plain(&text))),
            target: None,
        };

        let rsp = json_rsp(Reply::new(json!(1), Ok(Data::Run(lines))));

        let reply: Value = serde_json::from_str(&rsp.msg).unwrap();
        assert_eq!((rsp.retcode, &reply["ok"]), (RETCODE_OK, &json!(true)));
        assert_eq!(reply["data"]["lines"][0].as_str(), Some(text.as_str()));
        assert!(reply["data"].get("styled").is_none());
    }

    /// Writes the quest ops' replies for a fresh player into `GM_TALK_DUMP`, for the panel's tests.
    #[test]
    #[ignore = "needs OPEN_SHEN_TEST_PACK and GM_TALK_DUMP; run with --ignored"]
    fn the_quest_replies_for_a_fresh_player_dump_to_files() {
        use open_shen_ecs::prelude::{
            Registrar, SaveEnvelope, Schedule, SettleLimits, WorldInit, WorldKind, WorldRole,
            settle,
        };
        use open_shen_resources::{Area, ResourcesConfig};

        let (Some(pack), Some(out)) = (
            std::env::var_os("OPEN_SHEN_TEST_PACK"),
            std::env::var_os("GM_TALK_DUMP"),
        ) else {
            eprintln!("skipped: OPEN_SHEN_TEST_PACK or GM_TALK_DUMP is unset");
            return;
        };

        let out = std::path::PathBuf::from(out);
        std::fs::create_dir_all(&out).unwrap();
        let config = ResourcesConfig { path: pack.into() };
        let areas = [
            Area::Avatar,
            Area::Weapon,
            Area::Item,
            Area::Drop,
            Area::Quest,
            Area::Scene,
            Area::Npc,
            Area::Names,
        ];
        let data = Arc::new(ResourcePack::load(&config, &areas).unwrap());

        let mut registrar = Registrar::new();
        registrar.add(open_shen_player_quest::PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: UID,
            kind: WorldKind::Big,
            seed: 1,
            data: data.clone(),
            now: open_shen_types::UnixMillis(1_795_003_200_000),
        };
        let parts = registry.new_world(&init, &|_| {});
        let (mut world, mut react) = (parts.world, parts.react);
        let player = registry
            .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
            .unwrap();
        registry.run_player_hooks(&mut world, PlayerPhase::FirstLogin, player);
        registry.run_player_hooks(&mut world, PlayerPhase::Login, player);
        settle(
            &mut world,
            registry.routes(),
            &mut react,
            SettleLimits::default(),
        );

        let mut id = 0;
        let mut dump = |name: &str, result: Result<Data, Failure>| {
            id += 1;
            let msg = json_rsp(Reply::new(json!(id), result)).msg;
            eprintln!("{name}: {} bytes", msg.len());
            std::fs::write(out.join(format!("{name}.json")), msg).unwrap();
        };

        let snapshot = quest_snapshot(&world, player).unwrap();
        let gate = Startabilities::of(&world);
        let book = quest_book(&data, Lang::En, |main| gate.get(main), &snapshot);
        dump("quest_book", Ok(Data::QuestBook(book)));

        let quests = data.quest();
        let mut ids = quests.mains.iter().map(|row| row.id);
        let bare = ids.find(|&main| quests.subs_of(main).is_empty()).unwrap();
        for main in [351, 352, 355, bare.0, 30000].map(MainQuestId) {
            let snapshot = main_snapshot(&world, player, main);
            let detail = quest_main(&data, main, &snapshot, EndExecs::of(&world, main));
            let detail = detail.map(Data::QuestMain).ok_or_else(|| no_main(main));
            dump(&format!("quest_main_{main}"), detail);
        }

        let chains = PackChains::new(&data);
        let reach = |&main: &MainQuestId| {
            let (depths, truncated) = chains.links.reach(main, MAX_DEPTH);
            (truncated, depths.len(), std::cmp::Reverse(main))
        };
        let big = quests
            .mains
            .iter()
            .map(|row| row.id)
            .max_by_key(reach)
            .unwrap();
        let chain = |main: u32, depth: u32, expand: &[MainQuestId]| {
            let plan = ChainPlan::new(&data, &chains.links, MainQuestId(main), depth, expand);
            let read = chain_read(&world, player, &plan.wants());
            plan.render(&data, Lang::En, read, chains.stalls(&plan))
                .unwrap()
        };
        for (main, depth) in [(355, 0), (355, 1), (355, 3), (big.0, 3)] {
            dump(
                &format!("quest_chain_{main}_d{depth}"),
                Ok(Data::QuestChain(chain(main, depth, &[]))),
            );
        }

        // Dumped last so the other files keep their request ids.
        let one_out = serde_json::to_value(chain(355, 1, &[])).unwrap();
        let stubs = one_out["stubs"].as_array().unwrap().iter().take(2);
        let id = |stub: &Value| u32::try_from(stub["id"].as_u64().unwrap()).unwrap();
        let stubs: Vec<u32> = stubs.map(id).collect();
        let expand: Vec<MainQuestId> = stubs.iter().map(|&main| MainQuestId(main)).collect();
        let first = chain(355, 1, &expand[..1]);
        let first_name = format!("quest_chain_355_d1_x{}", stubs[0]);
        let expanded = chain(355, 1, &expand);
        let expanded_name = format!("quest_chain_355_d1_x{}_{}", stubs[0], stubs[1]);

        let grants = crate::login::Grants(held("command.quest"));
        world.entity_mut(player).insert(grants);
        watch::watch(&mut world, player, true);
        let topics = Topics { topics: vec![Topic::Quests] };
        dump("subscribe", Ok(Data::Subscribe(topics)));
        dump(&first_name, Ok(Data::QuestChain(first)));
        dump(&expanded_name, Ok(Data::QuestChain(expanded)));

        let mut tick = Schedule::default();
        tick.add_systems(watch::push_quest_events);
        tick.run(&mut world);
        world.resource_mut::<Outbox>().take();
        let opening = QuestId(35104);
        open_shen_player_quest::force_finish(&mut world, player, opening).unwrap();
        settle(
            &mut world,
            registry.routes(),
            &mut react,
            SettleLimits::default(),
        );
        tick.run(&mut world);
        let sent = world.resource_mut::<Outbox>().take();
        let events = sent
            .into_iter()
            .filter_map(|outbound| match outbound.packet {
                Packet::GmTalkRsp(rsp) => Some(rsp.msg),
                _ => None,
            });
        let [event] = events.collect::<Vec<_>>().try_into().unwrap();
        eprintln!("event_quests: {} bytes", event.len());
        std::fs::write(out.join("event_quests.json"), event).unwrap();
    }
}
