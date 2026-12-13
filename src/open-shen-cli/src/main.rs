//! The operator CLI over a region's admin gRPC API.

mod args;
mod operator;
mod output;
mod shell;

use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::OnceLock;
use std::time::Duration;

use clap::FromArgMatches;
use open_shen_admin_api::v1;
use open_shen_admin_api::v1::admin_service_client::AdminServiceClient;
use open_shen_i18n::{FluentValue, Locale};
use prost::Message;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::io::{AsyncBufReadExt, BufReader};
use tonic::metadata::MetadataValue;
use tonic::service::interceptor::InterceptedService;
use tonic::transport::{Certificate, Channel, ClientTlsConfig, Endpoint};
use tonic::{Code, Request, Status};

use crate::args::{
    AccountCommand, ActivityCommand, ApiKeyCommand, AuditCommand, CalendarCommand, CalendarKind,
    CalendarSet, Cli, Command, ConditionArg, DeadCommand, GlobalMailCommand, ItemArg, MailCommand,
    MaintenanceCommand, OfflineOpCommand, Output, PlayerCommand, PluginsCommand, ProtoCommand,
    ServerCommand, Switch, Verdict,
};
use crate::output::{PluginVerb, Reply};

const MAX_MESSAGE_BYTES: usize = 64 * 1024 * 1024;
const SDK_TIMEOUT: Duration = Duration::from_secs(30);
/// Keep in sync with the admin server's `OPERATOR_HEADER`.
const OPERATOR_HEADER: &str = "x-operator-token";
/// 2031-01-01 UTC, the end `enable-banner` sets without `--end`.
const ENABLED_UNTIL_MS: u64 = 1_924_992_000_000;
const ENABLED_UNTIL: &str = "2031-01-01T00:00:00Z";

type Client = AdminServiceClient<InterceptedService<Channel, Bearer>>;

static LOCALE: OnceLock<Locale> = OnceLock::new();

/// Fetches the operator's `--language`.
///
/// Tests never set it, so they read en-US.
fn locale() -> Locale {
    LOCALE.get().copied().unwrap_or_default()
}

fn error_line(message: &str) -> String {
    locale().format("operator-cli-error", &[("message", message.into())])
}

/// Adds the token, and the operator token `login` stored, to every call.
#[derive(Clone)]
struct Bearer(
    MetadataValue<tonic::metadata::Ascii>,
    Option<MetadataValue<tonic::metadata::Ascii>>,
);

impl tonic::service::Interceptor for Bearer {
    fn call(&mut self, mut request: Request<()>) -> Result<Request<()>, Status> {
        let metadata = request.metadata_mut();
        metadata.insert("authorization", self.0.clone());
        if let Some(operator) = &self.1 {
            metadata.insert(OPERATOR_HEADER, operator.clone());
        }
        Ok(request)
    }
}

/// Why a run ended without a reply to print.
enum Failure {
    Usage(String),
    Connect(String),
    Status(Status),
}

fn main() -> ExitCode {
    let words: Vec<_> = std::env::args_os().collect();
    let locale = args::language(&words, std::env::var(args::LANGUAGE_ENV).ok());
    let _ = LOCALE.set(locale);

    let matches = args::command(locale).get_matches_from(words);
    let cli = Cli::from_arg_matches(&matches).unwrap_or_else(|error| error.exit());
    if let Err(error) = args::check_endpoint(&cli.endpoint) {
        eprintln!("{}", error_line(&error));
        return ExitCode::from(output::USAGE);
    }

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    let runtime = match runtime {
        Ok(runtime) => runtime,
        Err(error) => {
            let failed = message(
                "operator-cli-runtime-failed",
                &[("error", error.to_string().into())],
            );
            eprintln!("{}", error_line(&failed));
            return ExitCode::FAILURE;
        }
    };

    // The shell blocks on each call from inside the editor, so it runs outside `block_on`.
    if let Command::Shell { uid } = cli.command {
        if cli.output == Output::Json {
            eprintln!(
                "{}",
                error_line(&locale.text("operator-cli-shell-text-only"))
            );
            return ExitCode::from(output::USAGE);
        }

        return match runtime.block_on(connect(&cli)) {
            Ok(client) => shell::run(&runtime, client, cli.region.clone(), uid),
            Err(failure) => failed(failure),
        };
    }

    match runtime.block_on(run(&cli)) {
        Ok(reply) => {
            let rendered = reply.render(cli.output, output::color(&io::stdout()));
            if !rendered.is_empty() {
                println!("{rendered}");
            }
            ExitCode::SUCCESS
        }
        Err(Failure::Status(status)) if matches!(cli.command, Command::Run { .. }) => {
            refused_line(&status)
        }
        Err(failure) => failed(failure),
    }
}

/// A refused `run` line prints as the shell prints it, with its caret and usage lines.
fn refused_line(status: &Status) -> ExitCode {
    let refusal = shell::refusal(status);
    for line in output::styled(&refusal, output::color(&io::stderr())) {
        eprintln!("{line}");
    }

    ExitCode::from(output::exit_code(status.code()))
}

fn failed(failure: Failure) -> ExitCode {
    match failure {
        Failure::Usage(error) => {
            eprintln!("{}", error_line(&error));
            ExitCode::from(output::USAGE)
        }
        Failure::Connect(error) => {
            eprintln!("{}", error_line(&error));
            ExitCode::from(output::exit_code(Code::Unavailable))
        }
        Failure::Status(status) => {
            eprintln!("{}", error_line(status.message()));
            ExitCode::from(output::exit_code(status.code()))
        }
    }
}

async fn run(cli: &Cli) -> Result<Reply, Failure> {
    match &cli.command {
        Command::Login { username } => return login(cli, username).await,
        Command::Logout => return logout(cli).await,
        _ => {}
    }

    let mut client = connect(cli).await?;
    let region = cli.region.clone();

    let reply = match &cli.command {
        Command::Account(command) => account(&mut client, command).await?,
        Command::Player(command) => player(&mut client, region, command).await?,
        Command::Server(command) => server(&mut client, region, command).await?,
        Command::Mail(MailCommand::Global(command)) => {
            global_mail(&mut client, region, command).await?
        }
        Command::Activity(ActivityCommand::Calendar(command)) => {
            calendar(&mut client, region, command).await?
        }
        Command::OfflineOp(OfflineOpCommand::Dead(command)) => {
            dead_op(&mut client, region, command).await?
        }
        Command::Proto(command) => proto(&mut client, region, command).await?,
        Command::Maintenance(command) => maintenance(&mut client, command).await?,
        Command::Audit(AuditCommand::List { since, until, caller, uid, limit }) => {
            let request = v1::ListAuditRequest {
                since_ms: optional_millis(*since)?,
                until_ms: optional_millis(*until)?,
                caller: caller.clone().unwrap_or_default(),
                target_uid: uid.unwrap_or_default(),
                limit: *limit,
            };
            Reply::Audit(client.list_audit(request).await?.into_inner())
        }
        Command::ApiKey(command) => api_key(&mut client, command).await?,
        Command::Plugins(command) => plugins(&mut client, region, command).await?,
        Command::Run { uid, line } => {
            let request = v1::RunCommandRequest {
                region,
                target_uid: uid.unwrap_or_default(),
                line: args::command_line(line),
            };
            Reply::Op(client.run_command(request).await?.into_inner())
        }
        Command::Shell { .. } => unreachable!("main runs the shell before any call"),
        Command::Login { .. } | Command::Logout => unreachable!("run answers them unconnected"),
    };

    Ok(reply)
}

fn operator_file(cli: &Cli) -> Result<PathBuf, Failure> {
    let path = cli.operator_file.clone();
    let path = path.or_else(|| operator::default_path(|name| std::env::var(name).ok()));

    path.ok_or_else(|| usage("operator-cli-operator-file-missing", &[]))
}

/// The sdk's own route, never the admin server: the password goes nowhere near a region.
fn sdk_url(cli: &Cli, path: &str) -> Result<String, Failure> {
    let Some(sdk) = &cli.sdk else {
        return Err(usage("operator-cli-sdk-missing", &[]));
    };
    args::check_endpoint(sdk).map_err(Failure::Usage)?;

    Ok(format!("{}{path}", sdk.trim_end_matches('/')))
}

/// Follows no redirect, so the password can't be resent to another host.
async fn sdk_post(url: &str, body: serde_json::Value) -> Result<reqwest::Response, Failure> {
    let unreachable = |error: reqwest::Error| {
        let args = [("url", url.into()), ("error", chain(&error).into())];
        Failure::Connect(message("operator-cli-sdk-unreachable", &args))
    };
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(SDK_TIMEOUT)
        .build()
        .map_err(unreachable)?;
    let sent = client.post(url).json(&body).send().await;
    let response = sent.map_err(unreachable)?;
    if response.status().is_success() {
        return Ok(response);
    }

    let code = match response.status().as_u16() {
        401 => Code::Unauthenticated,
        403 => Code::PermissionDenied,
        429 => Code::ResourceExhausted,
        400..=499 => Code::InvalidArgument,
        _ => Code::Unavailable,
    };
    let body: serde_json::Value = response.json().await.unwrap_or_default();
    let error = body["message"]
        .as_str()
        .unwrap_or("no reason given")
        .to_owned();
    let refused = message("operator-cli-sdk-refused", &[("error", error.into())]);

    Err(Failure::Status(Status::new(code, refused)))
}

async fn login(cli: &Cli, username: &str) -> Result<Reply, Failure> {
    let (url, path) = (sdk_url(cli, "/operator/login")?, operator_file(cli)?);
    let password = read_password().await?;
    let body = serde_json::json!({ "username": username, "password": password });
    let reply: serde_json::Value = sdk_post(&url, body).await?.json().await.map_err(|error| {
        let args = [
            ("url", url.as_str().into()),
            ("error", chain(&error).into()),
        ];
        Failure::Connect(message("operator-cli-sdk-unreachable", &args))
    })?;

    let account = reply["account_id"]
        .as_u64()
        .and_then(|id| u32::try_from(id).ok());
    let token = reply["token"].as_str();
    let expires_at_ms = reply["expires_at_ms"].as_u64();
    let (Some(account), Some(token), Some(expires_at_ms)) = (account, token, expires_at_ms) else {
        return Err(Failure::Status(Status::internal(message(
            "operator-cli-sdk-garbled",
            &[],
        ))));
    };

    let token = operator::OperatorToken { account, token: token.to_owned(), expires_at_ms };
    if let Err(error) = operator::store(&path, &token) {
        // A token nobody kept would sign for its whole life, so sdk ends it now.
        let url = sdk_url(cli, "/operator/logout")?;
        let _ = sdk_post(&url, serde_json::json!({ "token": token.token })).await;
        return Err(usage_io("operator-cli-write-failed", &path, &error));
    }
    let until = OffsetDateTime::from_unix_timestamp_nanos(i128::from(expires_at_ms) * 1_000_000);
    let until = until.map_or_else(|_| expires_at_ms.to_string(), rfc3339);
    let args = [("id", account.into()), ("until", until.into())];

    Ok(Reply::Done(
        v1::Empty {},
        message("operator-cli-logged-in", &args),
    ))
}

/// Keeps the file until sdk ended the token, so a failed logout can be retried.
async fn logout(cli: &Cli) -> Result<Reply, Failure> {
    let (url, path) = (sdk_url(cli, "/operator/logout")?, operator_file(cli)?);
    if let Some(stored) = operator::load(&path) {
        sdk_post(&url, serde_json::json!({ "token": stored.token })).await?;
    }

    operator::remove(&path)
        .map_err(|error| usage_io("operator-cli-write-failed", &path, &error))?;

    Ok(Reply::Done(
        v1::Empty {},
        message("operator-cli-logged-out", &[]),
    ))
}

/// The stored operator token as a header; an expired one is left out with a warning.
fn operator_header(cli: &Cli) -> Result<Option<MetadataValue<tonic::metadata::Ascii>>, Failure> {
    let file = match &cli.operator_token {
        Some(_) => None,
        None => operator_file(cli).ok(),
    };
    let now = u64::try_from(OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000);
    let header = operator::header(
        cli.operator_token.as_deref(),
        file.as_deref(),
        now.unwrap_or(0),
    );
    let header = match header {
        Ok(header) => header,
        Err(path) => {
            let args = [("path", path.display().to_string().into())];
            eprintln!("{}", message("operator-cli-operator-expired", &args));
            None
        }
    };

    let Some(header) = header else {
        return Ok(None);
    };
    let value = header
        .parse()
        .map_err(|_| usage("operator-cli-token-not-ascii", &[]))?;

    Ok(Some(value))
}

/// Connects up front, so a refused connection is exit 4 before any call or prompt.
async fn connect(cli: &Cli) -> Result<Client, Failure> {
    let token = format!("Bearer {}", cli.token).parse();
    let token = token.map_err(|_| usage("operator-cli-token-not-ascii", &[]))?;
    let endpoint = Endpoint::from_shared(cli.endpoint.clone());
    let mut endpoint = endpoint.map_err(|error| {
        usage(
            "operator-cli-endpoint-invalid",
            &[("error", chain(&error).into())],
        )
    })?;

    if cli.endpoint.starts_with("https://") {
        let mut tls = ClientTlsConfig::new().with_native_roots();
        if let Some(path) = &cli.ca {
            let pem = std::fs::read(path)
                .map_err(|error| usage_io("operator-cli-read-failed", path, &error))?;
            tls = tls.ca_certificate(Certificate::from_pem(pem));
        }
        endpoint = endpoint.tls_config(tls).map_err(|error| {
            usage(
                "operator-cli-tls-failed",
                &[("error", chain(&error).into())],
            )
        })?;
    }

    let channel = endpoint.connect().await.map_err(|error| {
        let args = [
            ("endpoint", cli.endpoint.as_str().into()),
            ("error", chain(&error).into()),
        ];
        Failure::Connect(message("operator-cli-connect-failed", &args))
    })?;
    let client =
        AdminServiceClient::with_interceptor(channel, Bearer(token, operator_header(cli)?))
            .max_decoding_message_size(MAX_MESSAGE_BYTES)
            .max_encoding_message_size(MAX_MESSAGE_BYTES);

    Ok(client)
}

async fn account(client: &mut Client, command: &AccountCommand) -> Result<Reply, Failure> {
    let reply = match command {
        AccountCommand::Create { username, email, permissions } => {
            let request = v1::CreateAccountRequest {
                username: username.clone(),
                email: email.clone().unwrap_or_default(),
                password: read_password().await?,
                permissions: permissions.clone().unwrap_or_default(),
            };
            client.create_account(request).await?
        }
        AccountCommand::Get { username, id } => {
            let by = match (username, id) {
                (_, Some(id)) => v1::get_account_request::By::AccountId(*id),
                (Some(name), None) => v1::get_account_request::By::Username(name.clone()),
                (None, None) => unreachable!("clap requires a username or --id"),
            };
            client
                .get_account(v1::GetAccountRequest { by: Some(by) })
                .await?
        }
        AccountCommand::Permissions { account_id, permissions } => {
            let request = v1::SetPermissionsRequest {
                account_id: *account_id,
                permissions: permissions.clone(),
            };
            client.set_permissions(request).await?
        }
        AccountCommand::PermissionsReplace { from, to } => {
            let request = v1::ReplacePermissionsRequest { from: from.clone(), to: to.clone() };
            let reply = client.replace_permissions(request).await?;
            return Ok(Reply::Replaced(reply.into_inner()));
        }
        AccountCommand::Ban { account_id, until, reason } => {
            let request = v1::BanAccountRequest {
                account_id: *account_id,
                until_ms: optional_millis(*until)?,
                reason: reason.clone(),
            };
            client.ban_account(request).await?
        }
        AccountCommand::Unban { account_id } => {
            client
                .unban_account(account_id_request(*account_id))
                .await?
        }
        AccountCommand::Delete { account_id } => {
            client
                .delete_account(account_id_request(*account_id))
                .await?
        }
        AccountCommand::Reactivate { account_id } => {
            let request = account_id_request(*account_id);
            client.reactivate_account(request).await?
        }
    };

    Ok(Reply::Account(reply.into_inner()))
}

/// One line from stdin, so the password never shows in a process list or shell history.
async fn read_password() -> Result<String, Failure> {
    let mut line = String::new();
    let mut stdin = BufReader::new(tokio::io::stdin());
    let read = stdin.read_line(&mut line).await;
    read.map_err(|error| {
        usage(
            "operator-cli-password-unread",
            &[("error", error.to_string().into())],
        )
    })?;
    let password = line.trim_end_matches(['\r', '\n']);
    if password.is_empty() {
        return Err(usage("operator-cli-password-missing", &[]));
    }

    Ok(password.to_owned())
}

async fn player(
    client: &mut Client,
    region: String,
    command: &PlayerCommand,
) -> Result<Reply, Failure> {
    use v1::run_op_request::Op;

    let (uid, op) = match command {
        PlayerCommand::Find(find) => {
            let by = match (find.key.uid, find.key.account, &find.key.nickname) {
                (Some(uid), _, _) => v1::find_players_request::By::Uid(uid),
                (_, Some(account), _) => v1::find_players_request::By::AccountId(account),
                (_, _, Some(name)) => v1::find_players_request::By::Nickname(name.clone()),
                _ => unreachable!("clap requires one of --uid, --account and --nickname"),
            };
            let request = v1::FindPlayersRequest { region, by: Some(by), limit: find.limit };
            return Ok(Reply::Players(
                client.find_players(request).await?.into_inner(),
            ));
        }
        PlayerCommand::Status { uids } => {
            let request = v1::PlayerStatusRequest { region, uids: uids.clone() };
            let reply = client.get_player_status(request).await?;
            return Ok(Reply::Status(reply.into_inner()));
        }
        PlayerCommand::Give { uid, item_id, count } => {
            let items = vec![stack(ItemArg { item_id: *item_id, count: *count })];
            (*uid, Op::Give(v1::GiveItems { items }))
        }
        PlayerCommand::Tp { uid, x, y, z, scene } => {
            let teleport = v1::Teleport { scene_id: *scene, x: *x, y: *y, z: *z };
            (*uid, Op::Teleport(teleport))
        }
        PlayerCommand::Spawn { uid, kind, id, count, level } => {
            let kind = match kind {
                args::SpawnKind::Monster => v1::spawn::Kind::Monster,
                args::SpawnKind::Gadget => v1::spawn::Kind::Gadget,
            };
            let spawn = v1::Spawn {
                kind: kind as i32,
                id: *id,
                count: *count,
                level: *level,
            };
            (*uid, Op::Spawn(spawn))
        }
        PlayerCommand::Setprop { uid, prop, value } => {
            let prop = v1::SetProp { prop: prop.clone(), value: *value };
            (*uid, Op::SetProp(prop))
        }
        PlayerCommand::Quest { uid, action, quest_id, force } => {
            let action = match action {
                args::QuestAction::Accept => v1::quest::Action::Accept,
                args::QuestAction::Finish => v1::quest::Action::Finish,
            };
            let quest = v1::Quest {
                action: action as i32,
                quest_id: *quest_id,
                force: *force,
            };
            (*uid, Op::Quest(quest))
        }
        PlayerCommand::Heal { uid } => (*uid, Op::Heal(v1::Heal {})),
        PlayerCommand::Kick { uid } => (*uid, Op::Kick(v1::Kick {})),
        PlayerCommand::Mail {
            uid,
            title,
            content,
            items,
            expire_days,
            sender,
            item_limit_type,
        } => {
            let mail = v1::SendMail {
                title: title.clone(),
                content: content.clone(),
                sender: sender.clone(),
                items: items.iter().copied().map(stack).collect(),
                expire_days: *expire_days,
                item_limit_type: *item_limit_type,
            };
            (*uid, Op::SendMail(mail))
        }
        PlayerCommand::Recharge { uid, kind, config_id } => {
            let kind = match kind {
                args::ProductKind::Mcoin => v1::grant_product::Kind::Mcoin,
                args::ProductKind::Card => v1::grant_product::Kind::Card,
                args::ProductKind::BattlePass => v1::grant_product::Kind::BattlePass,
            };
            let product = v1::GrantProduct {
                kind: kind as i32,
                config_id: config_id.unwrap_or_default(),
            };
            (*uid, Op::GrantProduct(product))
        }
        PlayerCommand::Godmode { uid, state } => {
            let on = *state == Switch::On;
            (*uid, Op::Godmode(v1::Godmode { on }))
        }
        PlayerCommand::Unlockmap { uid } => (*uid, Op::UnlockMap(v1::UnlockMap::default())),
        PlayerCommand::AuditResult { uid, kind, content, verdict } => {
            let kind = match kind {
                args::AuditKind::Nickname => v1::audit_result::Kind::Nickname,
                args::AuditKind::Signature => v1::audit_result::Kind::Signature,
            };
            let verdict = v1::AuditResult {
                kind: kind as i32,
                content: content.clone(),
                pass: *verdict == Verdict::Pass,
            };
            (*uid, Op::AuditResult(verdict))
        }
        PlayerCommand::RenameAuditResult { uid, rename_id, name, verdict } => {
            let verdict = v1::AvatarRenameAuditResult {
                rename_id: *rename_id,
                name: name.clone(),
                pass: *verdict == Verdict::Pass,
            };
            (*uid, Op::AvatarRenameAuditResult(verdict))
        }
        PlayerCommand::RenameReset { uid, avatar_id, reason } => {
            let reset = v1::ResetAvatarRename {
                avatar_id: *avatar_id,
                reason: rename_reset_reason(*reason) as i32,
            };
            (*uid, Op::ResetAvatarRename(reset))
        }
        PlayerCommand::ChargeBack { uid, currency, amount } => {
            let charge = v1::ChargeBack { currency: *currency, amount: *amount };
            (*uid, Op::ChargeBack(charge))
        }
        PlayerCommand::Ban { uid, until, reason } => {
            let request = v1::BanPlayerRequest {
                region,
                uid: *uid,
                until_ms: optional_millis(*until)?,
                reason: reason.clone(),
            };
            let reply = client.ban_player(request).await?;
            return Ok(Reply::Standing(reply.into_inner()));
        }
        PlayerCommand::Unban { uid } => {
            let reply = client.unban_player(player_id(region, *uid)).await?;
            return Ok(Reply::Standing(reply.into_inner()));
        }
        PlayerCommand::Delete { uid } => {
            let reply = client.delete_player(player_id(region, *uid)).await?;
            return Ok(Reply::Standing(reply.into_inner()));
        }
        PlayerCommand::Reactivate { uid } => {
            let reply = client.reactivate_player(player_id(region, *uid)).await?;
            return Ok(Reply::Standing(reply.into_inner()));
        }
        PlayerCommand::Export { uid, file } => {
            let request = v1::ExportPlayerRequest { region, uid: *uid };
            let export = client.export_player(request).await?.into_inner();
            let written = std::fs::write(file, export.encode_to_vec());
            written.map_err(|error| usage_io("operator-cli-write-failed", file, &error))?;
            return Ok(Reply::Exported(export, file.clone()));
        }
        PlayerCommand::Import { uid, file, expected_version } => {
            let bytes = std::fs::read(file)
                .map_err(|error| usage_io("operator-cli-read-failed", file, &error))?;
            let export = v1::PlayerExport::decode(bytes.as_slice()).map_err(|error| {
                let args = [
                    ("file", file.display().to_string().into()),
                    ("error", error.to_string().into()),
                ];
                usage("operator-cli-import-not-export", &args)
            })?;
            let request = v1::ImportPlayerRequest {
                region,
                uid: *uid,
                export: Some(export),
                expected_data_version: *expected_version,
            };
            let reply = client.import_player(request).await?;
            return Ok(Reply::Imported(*uid, reply.into_inner()));
        }
    };

    let request = v1::RunOpRequest {
        region,
        target_uid: uid,
        op: Some(op),
        ..v1::RunOpRequest::default()
    };

    Ok(Reply::Op(client.run_op(request).await?.into_inner()))
}

async fn server(
    client: &mut Client,
    region: String,
    command: &ServerCommand,
) -> Result<Reply, Failure> {
    use v1::run_op_request::Op;

    let op = match command {
        ServerCommand::List { kind } => {
            let request = v1::ListServersRequest { region, kind: kind.clone() };
            return Ok(Reply::Servers(
                client.list_servers(request).await?.into_inner(),
            ));
        }
        ServerCommand::Count => Op::OnlineCount(v1::OnlineCount {}),
        ServerCommand::Announce { seconds, text } => {
            Op::Announce(v1::Announce { text: text.clone(), seconds: *seconds })
        }
        ServerCommand::QuestReport { json, main, .. } => {
            Op::QuestReport(v1::QuestReport { json: *json, main_id: main.unwrap_or_default() })
        }
    };

    let server_id = match command {
        ServerCommand::QuestReport { server, .. } => server.unwrap_or_default(),
        _ => 0,
    };

    let request = v1::RunOpRequest {
        region,
        server_id,
        op: Some(op),
        ..v1::RunOpRequest::default()
    };

    Ok(Reply::Op(client.run_op(request).await?.into_inner()))
}

async fn global_mail(
    client: &mut Client,
    region: String,
    command: &GlobalMailCommand,
) -> Result<Reply, Failure> {
    let reply = match command {
        GlobalMailCommand::Send {
            title,
            content,
            items,
            sender,
            expire_days,
            begin,
            end,
            created_before,
        } => {
            let mail = v1::SendMail {
                title: title.clone(),
                content: content.clone(),
                sender: sender.clone(),
                items: items.iter().copied().map(stack).collect(),
                expire_days: *expire_days,
                item_limit_type: 0,
            };
            let begin = begin.unwrap_or_else(OffsetDateTime::now_utc);
            let request = v1::SendGlobalMailRequest {
                region,
                mail: Some(mail),
                begin_at_ms: millis(begin)?,
                end_at_ms: millis(*end)?,
                created_before_ms: optional_millis(*created_before)?,
            };
            Reply::GlobalMail(client.send_global_mail(request).await?.into_inner())
        }
        GlobalMailCommand::Revoke { id } => {
            let request = v1::RevokeGlobalMailRequest { region, id: *id };
            let reply = client.revoke_global_mail(request).await?.into_inner();
            let done = message(
                "operator-cli-global-mail-revoked",
                &[("id", id.to_string().into())],
            );
            Reply::Done(reply, done)
        }
    };

    Ok(reply)
}

async fn calendar(
    client: &mut Client,
    region: String,
    command: &CalendarCommand,
) -> Result<Reply, Failure> {
    let (entry, done) = match command {
        CalendarCommand::Remove { kind, id } => {
            let key = v1::CalendarKey { kind: calendar_kind(*kind) as i32, id: *id };
            let request = v1::RemoveCalendarEntriesRequest { region, keys: vec![key] };
            let reply = client.remove_calendar_entries(request).await?.into_inner();
            let args = [
                ("kind", calendar_selector(*kind).into()),
                ("id", id.to_string().into()),
            ];
            let done = message("operator-cli-calendar-removed", &args);
            return Ok(Reply::Done(reply, done));
        }
        CalendarCommand::Set(set) => (calendar_entry(set)?, calendar_set_line(set)),
        CalendarCommand::DisableBanner { schedule_id, banner_id } => {
            let now = millis(OffsetDateTime::now_utc())?;
            let args = [
                ("banner", banner_id.to_string().into()),
                ("schedule", schedule_id.to_string().into()),
            ];
            let done = message("operator-cli-banner-disabled", &args);
            (banner_switch(*schedule_id, *banner_id, 0, now), done)
        }
        CalendarCommand::EnableBanner { schedule_id, banner_id, end } => {
            let now = millis(OffsetDateTime::now_utc())?;
            let until = end.map_or_else(|| ENABLED_UNTIL.to_owned(), rfc3339);
            let end = end.map_or(Ok(ENABLED_UNTIL_MS), millis)?;
            let args = [
                ("banner", banner_id.to_string().into()),
                ("schedule", schedule_id.to_string().into()),
                ("until", until.into()),
            ];
            let done = message("operator-cli-banner-enabled", &args);
            (banner_switch(*schedule_id, *banner_id, now, end), done)
        }
    };

    let request = v1::SetCalendarEntriesRequest { region, entries: vec![entry] };
    let reply = client.set_calendar_entries(request).await?;

    Ok(Reply::Done(reply.into_inner(), done))
}

fn calendar_set_line(set: &CalendarSet) -> String {
    let (id, (first, first_id), (second, second_id), begin, end) = match set {
        CalendarSet::Activity { schedule_id, activity_id, begin, end, .. } => (
            "operator-cli-calendar-set-activity",
            ("schedule", schedule_id),
            ("activity", activity_id),
            begin,
            end,
        ),
        CalendarSet::Banner { schedule_id, banner_id, begin, end, .. } => (
            "operator-cli-calendar-set-banner",
            ("schedule", schedule_id),
            ("banner", banner_id),
            begin,
            end,
        ),
        CalendarSet::BattlePass { season_id, schedule_row, begin, end } => (
            "operator-cli-calendar-set-battle-pass",
            ("season", season_id),
            ("schedule", schedule_row),
            begin,
            end,
        ),
    };

    let args = [
        (first, first_id.to_string().into()),
        (second, second_id.to_string().into()),
        ("begin", rfc3339(*begin).into()),
        ("end", rfc3339(*end).into()),
    ];

    message(id, &args)
}

/// The `$kind` selector of `operator-cli-calendar-removed`.
fn calendar_selector(kind: CalendarKind) -> &'static str {
    match kind {
        CalendarKind::Activity => "activity",
        CalendarKind::Banner => "banner",
        CalendarKind::BattlePass => "battle-pass",
    }
}

fn calendar_entry(set: &CalendarSet) -> Result<v1::CalendarEntry, Failure> {
    let entry = match set {
        CalendarSet::Activity { schedule_id, activity_id, begin, end, conditions } => {
            v1::CalendarEntry {
                kind: v1::CalendarKind::Activity as i32,
                id: *schedule_id,
                ref_id: *activity_id,
                begin_at_ms: millis(*begin)?,
                end_at_ms: millis(*end)?,
                conditions: conditions.iter().map(calendar_condition).collect(),
                payload: Vec::new(),
            }
        }
        CalendarSet::Banner {
            schedule_id,
            banner_id,
            begin,
            end,
            conditions,
            payload,
        } => {
            let payload = match payload {
                Some(path) => std::fs::read(path)
                    .map_err(|error| usage_io("operator-cli-read-failed", path, &error))?,
                None => Vec::new(),
            };
            v1::CalendarEntry {
                kind: v1::CalendarKind::GachaBanner as i32,
                id: *schedule_id,
                ref_id: *banner_id,
                begin_at_ms: millis(*begin)?,
                end_at_ms: millis(*end)?,
                conditions: conditions.iter().map(calendar_condition).collect(),
                payload,
            }
        }
        CalendarSet::BattlePass { season_id, schedule_row, begin, end } => v1::CalendarEntry {
            kind: v1::CalendarKind::BattlePassSeason as i32,
            id: *season_id,
            ref_id: *schedule_row,
            begin_at_ms: millis(*begin)?,
            end_at_ms: millis(*end)?,
            conditions: Vec::new(),
            payload: Vec::new(),
        },
    };

    Ok(entry)
}

/// A bare `GachaBanner` entry: no conditions, the row's lists.
fn banner_switch(
    schedule_id: u32,
    banner_id: u32,
    begin_ms: u64,
    end_ms: u64,
) -> v1::CalendarEntry {
    v1::CalendarEntry {
        kind: v1::CalendarKind::GachaBanner as i32,
        id: schedule_id,
        ref_id: banner_id,
        begin_at_ms: begin_ms,
        end_at_ms: end_ms,
        conditions: Vec::new(),
        payload: Vec::new(),
    }
}

fn calendar_condition(condition: &ConditionArg) -> v1::CalendarCondition {
    v1::CalendarCondition {
        kind: condition.kind,
        params: condition.params.clone(),
    }
}

fn calendar_kind(kind: CalendarKind) -> v1::CalendarKind {
    match kind {
        CalendarKind::Activity => v1::CalendarKind::Activity,
        CalendarKind::Banner => v1::CalendarKind::GachaBanner,
        CalendarKind::BattlePass => v1::CalendarKind::BattlePassSeason,
    }
}

async fn dead_op(
    client: &mut Client,
    region: String,
    command: &DeadCommand,
) -> Result<Reply, Failure> {
    let (uid, seq) = match command {
        DeadCommand::List { uid, limit, after_uid, after_seq } => {
            let request = v1::ListDeadOpsRequest {
                region,
                uid: uid.unwrap_or_default(),
                after_uid: after_uid.unwrap_or_default(),
                after_seq: after_seq.unwrap_or_default(),
                limit: *limit,
            };
            let listed = client.list_dead_ops(request).await?.into_inner();
            return Ok(Reply::DeadOps(listed, *uid, *limit));
        }
        DeadCommand::Show { uid, seq }
        | DeadCommand::Replay { uid, seq }
        | DeadCommand::Discard { uid, seq } => (*uid, *seq),
    };

    let request = v1::DeadOpRequest { region, uid, seq };

    let reply = match command {
        DeadCommand::Show { .. } => Reply::DeadOp(client.show_dead_op(request).await?.into_inner()),
        DeadCommand::Replay { .. } => {
            Reply::Replayed(client.replay_dead_op(request).await?.into_inner(), uid, seq)
        }
        _ => {
            let reply = client.discard_dead_op(request).await?.into_inner();
            let args = [
                ("seq", seq.to_string().into()),
                ("uid", uid.to_string().into()),
            ];
            Reply::Done(reply, message("operator-cli-dead-op-discarded", &args))
        }
    };

    Ok(reply)
}

async fn proto(
    client: &mut Client,
    region: String,
    command: &ProtoCommand,
) -> Result<Reply, Failure> {
    let reply = match command {
        ProtoCommand::Remap { version, entries } => {
            let entries = entries.iter().map(|entry| v1::ProtoRemapEntry {
                message: entry.message.clone(),
                field: entry.field.clone(),
                number: entry.number,
            });
            let request = v1::RemapProtoRequest {
                region,
                version: version.clone(),
                entries: entries.collect(),
            };
            client.remap_proto(request).await?
        }
        ProtoCommand::Clear { version } => {
            let request = v1::ProtoVersionRequest { region, version: version.clone() };
            client.clear_proto_remaps(request).await?
        }
        ProtoCommand::Load { version, dir } => {
            let request =
                v1::LoadProtoSchemaRequest { region, version: version.clone(), dir: dir.clone() };
            client.load_proto_schema(request).await?
        }
    };

    Ok(Reply::Op(reply.into_inner()))
}

async fn maintenance(client: &mut Client, command: &MaintenanceCommand) -> Result<Reply, Failure> {
    let (reply, done) = match command {
        MaintenanceCommand::Set { region, begin, end, message, url, allow_ips } => {
            let request = v1::SetMaintenanceRequest {
                region: region.clone(),
                begin: begin.unix_timestamp(),
                end: end.unix_timestamp(),
                url: url.clone(),
                message: message.clone(),
                allow_ips: allow_ips.iter().map(ToString::to_string).collect(),
            };
            let args = [
                ("region", region.as_str().into()),
                ("begin", rfc3339(*begin).into()),
                ("end", rfc3339(*end).into()),
            ];
            let done = crate::message(
                &region_id(region, "operator-cli-maintenance-scheduled"),
                &args,
            );
            (client.set_maintenance(request).await?, done)
        }
        MaintenanceCommand::Clear { region } => {
            let request = v1::RegionRequest { region: region.clone() };
            let args = [("region", region.as_str().into())];
            let done = message(
                &region_id(region, "operator-cli-maintenance-cleared"),
                &args,
            );
            (client.clear_maintenance(request).await?, done)
        }
    };

    Ok(Reply::Done(reply.into_inner(), done))
}

async fn plugins(
    client: &mut Client,
    region: String,
    command: &PluginsCommand,
) -> Result<Reply, Failure> {
    let asked =
        |plugin: &String| v1::PluginRequest { region: region.clone(), plugin: plugin.clone() };
    let reply = match command {
        PluginsCommand::List => {
            let request = v1::ListPluginsRequest { region: region.clone() };
            let listed = client.list_plugins(request).await?.into_inner();
            Reply::Plugins(listed, PluginVerb::Listed, String::new())
        }
        PluginsCommand::Enable { plugin } => {
            let done = client.enable_plugin(asked(plugin)).await?.into_inner();
            Reply::Plugins(done, PluginVerb::Enabled, plugin.clone())
        }
        PluginsCommand::Disable { plugin } => {
            let done = client.disable_plugin(asked(plugin)).await?.into_inner();
            Reply::Plugins(done, PluginVerb::Disabled, plugin.clone())
        }
        PluginsCommand::Reload { plugin } => {
            let done = client.reload_plugin(asked(plugin)).await?.into_inner();
            Reply::Plugins(done, PluginVerb::Reloaded, plugin.clone())
        }
        PluginsCommand::Send { plugin, channel, payload, kind } => {
            let request = v1::SendPluginMessageRequest {
                region: region.clone(),
                plugin: plugin.clone(),
                kind: kind.clone(),
                channel: channel.clone(),
                payload: payload.as_bytes().to_vec(),
            };
            Reply::PluginSent(client.send_plugin_message(request).await?.into_inner())
        }
    };

    Ok(reply)
}

async fn api_key(client: &mut Client, command: &ApiKeyCommand) -> Result<Reply, Failure> {
    let reply = match command {
        ApiKeyCommand::Create { name } => {
            let request = v1::CreateApiKeyRequest { name: name.clone() };
            Reply::ApiKeyCreated(client.create_api_key(request).await?.into_inner())
        }
        ApiKeyCommand::List => {
            let listed = client.list_api_keys(v1::ListApiKeysRequest {}).await?;
            Reply::ApiKeys(listed.into_inner())
        }
        ApiKeyCommand::Revoke { name } => {
            let request = v1::RevokeApiKeyRequest { name: name.clone() };
            let done = format!("Revoked API key {name}.");
            Reply::Done(client.revoke_api_key(request).await?.into_inner(), done)
        }
    };

    Ok(reply)
}

/// Unix milliseconds.
///
/// A time before 1970 is a usage error.
fn millis(time: OffsetDateTime) -> Result<u64, Failure> {
    let millis = time.unix_timestamp_nanos() / 1_000_000;
    u64::try_from(millis).map_err(|_| {
        usage(
            "operator-cli-time-before-1970",
            &[("time", time.to_string().into())],
        )
    })
}

fn rfc3339(time: OffsetDateTime) -> String {
    time.format(&Rfc3339).unwrap_or_else(|_| time.to_string())
}

/// Picks the `-own` message for an empty region, the admin server's own.
fn region_id(region: &str, id: &'static str) -> String {
    match region.is_empty() {
        true => format!("{id}-own"),
        false => id.to_owned(),
    }
}

/// 0 when left out, which every API field reads as unset.
fn optional_millis(time: Option<OffsetDateTime>) -> Result<u64, Failure> {
    time.map_or(Ok(0), millis)
}

fn account_id_request(account_id: u32) -> v1::AccountIdRequest {
    v1::AccountIdRequest { account_id }
}

fn player_id(region: String, uid: u32) -> v1::PlayerIdRequest {
    v1::PlayerIdRequest { region, uid }
}

fn usage_io(id: &str, path: &Path, error: &std::io::Error) -> Failure {
    let args = [
        ("path", path.display().to_string().into()),
        ("error", error.to_string().into()),
    ];

    usage(id, &args)
}

fn usage(id: &str, args: &[(&str, FluentValue<'_>)]) -> Failure {
    Failure::Usage(message(id, args))
}

fn message(id: &str, args: &[(&str, FluentValue<'_>)]) -> String {
    locale().format(id, args)
}

/// tonic's own text is only "transport error".
///
/// The cause sits further down the chain.
fn chain(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        let cause_text = cause.to_string();
        if !text.contains(&cause_text) {
            text = format!("{text}: {cause_text}");
        }
        source = cause.source();
    }

    text
}

fn stack(item: ItemArg) -> v1::ItemStack {
    v1::ItemStack { item_id: item.item_id, count: item.count }
}

impl From<Status> for Failure {
    fn from(status: Status) -> Self {
        Self::Status(status)
    }
}

fn rename_reset_reason(reason: args::RenameResetReason) -> v1::reset_avatar_rename::Reason {
    match reason {
        args::RenameResetReason::IpBlackList => v1::reset_avatar_rename::Reason::IpBlackList,
        args::RenameResetReason::QuestAudit => v1::reset_avatar_rename::Reason::QuestAudit,
        args::RenameResetReason::Active => v1::reset_avatar_rename::Reason::Active,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_rename_reset_reason_maps_to_its_v1_reason() {
        let reasons = [
            (
                args::RenameResetReason::IpBlackList,
                v1::reset_avatar_rename::Reason::IpBlackList,
            ),
            (
                args::RenameResetReason::QuestAudit,
                v1::reset_avatar_rename::Reason::QuestAudit,
            ),
            (
                args::RenameResetReason::Active,
                v1::reset_avatar_rename::Reason::Active,
            ),
        ];
        for (reason, v1_reason) in reasons {
            assert_eq!(rename_reset_reason(reason), v1_reason);
        }
    }

    #[test]
    fn every_message_the_cli_names_is_in_en_us() {
        let english = include_str!("../../../locales/en-US/operator.ftl");
        let sources = [
            include_str!("args.rs"),
            include_str!("main.rs"),
            include_str!("output.rs"),
            include_str!("shell.rs"),
        ];

        // Split so this test's own needle isn't read as an id.
        let needle = concat!("\"operator", "-cli-");
        for source in sources {
            let ids = source.split(needle).skip(1);
            for id in ids.map(|rest| &rest[..rest.find('"').unwrap()]) {
                let defined = format!("\noperator-cli-{id} = ");
                assert!(english.contains(&defined), "{id}");
            }
        }
    }

    #[test]
    fn a_failure_reads_its_text_from_the_bundle() {
        let Failure::Usage(missing) = usage("operator-cli-password-missing", &[]) else {
            panic!("not a usage failure");
        };

        assert_eq!(
            missing,
            "Standard input held no password. Pipe the password in on one line."
        );
        assert_eq!(error_line("Gone."), "Error: Gone.");
        assert_eq!(
            message(&region_id("", "operator-cli-maintenance-cleared"), &[]),
            "Cleared the maintenance of the admin server's region."
        );
    }

    #[test]
    fn enable_banner_ends_where_a_permanent_banner_does() {
        let banner = include_str!("../../../crates/open-shen-feature-gacha/src/banner.rs");

        assert_eq!(ENABLED_UNTIL_MS, 1_924_992_000_000);
        let until = OffsetDateTime::parse(ENABLED_UNTIL, &Rfc3339).unwrap();
        assert_eq!(millis(until).ok(), Some(ENABLED_UNTIL_MS));
        assert!(banner.contains("PERMANENT_END: UnixMillis = UnixMillis(1_924_992_000_000);"));
    }
}
