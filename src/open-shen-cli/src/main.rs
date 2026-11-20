//! The operator CLI over a region's admin gRPC API.

mod args;
mod output;

use std::process::ExitCode;

use clap::Parser;
use open_shen_admin_api::v1;
use open_shen_admin_api::v1::admin_service_client::AdminServiceClient;
use tokio::io::{AsyncBufReadExt, BufReader};
use tonic::metadata::MetadataValue;
use tonic::service::interceptor::InterceptedService;
use tonic::transport::{Certificate, Channel, ClientTlsConfig, Endpoint};
use tonic::{Code, Request, Status};

use crate::args::{AccountCommand, Cli, Command, ItemArg, PlayerCommand, ServerCommand, Switch};
use crate::output::Reply;

const MAX_MESSAGE_BYTES: usize = 64 * 1024 * 1024;

type Client = AdminServiceClient<InterceptedService<Channel, Bearer>>;

/// Adds the token to every call.
#[derive(Clone)]
struct Bearer(MetadataValue<tonic::metadata::Ascii>);

impl tonic::service::Interceptor for Bearer {
    fn call(&mut self, mut request: Request<()>) -> Result<Request<()>, Status> {
        request
            .metadata_mut()
            .insert("authorization", self.0.clone());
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
    let cli = Cli::parse();
    if let Err(error) = args::check_endpoint(&cli.endpoint) {
        eprintln!("error: {error}");
        return ExitCode::from(output::USAGE);
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    let runtime = match runtime {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("error: tokio runtime: {error}");
            return ExitCode::FAILURE;
        }
    };

    match runtime.block_on(run(&cli)) {
        Ok(reply) => {
            let rendered = reply.render(cli.output);
            if !rendered.is_empty() {
                println!("{rendered}");
            }
            ExitCode::SUCCESS
        }
        Err(Failure::Usage(error)) => {
            eprintln!("error: {error}");
            ExitCode::from(output::USAGE)
        }
        Err(Failure::Connect(error)) => {
            eprintln!("error: {error}");
            ExitCode::from(output::exit_code(Code::Unavailable))
        }
        Err(Failure::Status(status)) => {
            eprintln!("error: {}", status.message());
            ExitCode::from(output::exit_code(status.code()))
        }
    }
}

async fn run(cli: &Cli) -> Result<Reply, Failure> {
    let mut client = connect(cli).await?;
    let region = cli.region.clone();

    let reply = match &cli.command {
        Command::Account(command) => account(&mut client, command).await?,
        Command::Player(command) => player(&mut client, region, command).await?,
        Command::Server(command) => server(&mut client, region, command).await?,
        Command::Run { uid, line } => {
            let request = v1::RunCommandRequest {
                region,
                target_uid: uid.unwrap_or_default(),
                line: args::command_line(line),
            };
            Reply::Op(client.run_command(request).await?.into_inner())
        }
    };

    Ok(reply)
}

/// One request per run, so the channel connects up front and a refused connection is exit 4.
async fn connect(cli: &Cli) -> Result<Client, Failure> {
    let token = format!("Bearer {}", cli.token).parse();
    let token = token.map_err(|_| Failure::Usage("the token is not printable ASCII".into()))?;
    let endpoint = Endpoint::from_shared(cli.endpoint.clone());
    let mut endpoint = endpoint.map_err(|error| Failure::Usage(error.to_string()))?;
    if cli.endpoint.starts_with("https://") {
        let mut tls = ClientTlsConfig::new().with_native_roots();
        if let Some(path) = &cli.ca {
            let pem = std::fs::read(path)
                .map_err(|error| Failure::Usage(format!("reading {}: {error}", path.display())))?;
            tls = tls.ca_certificate(Certificate::from_pem(pem));
        }
        endpoint = endpoint
            .tls_config(tls)
            .map_err(|error| Failure::Usage(error.to_string()))?;
    }

    let channel = endpoint.connect().await.map_err(|error| {
        Failure::Connect(format!("connecting to {}: {}", cli.endpoint, chain(&error)))
    })?;
    let client = AdminServiceClient::with_interceptor(channel, Bearer(token))
        .max_decoding_message_size(MAX_MESSAGE_BYTES)
        .max_encoding_message_size(MAX_MESSAGE_BYTES);

    Ok(client)
}

async fn account(client: &mut Client, command: &AccountCommand) -> Result<Reply, Failure> {
    let reply = match command {
        AccountCommand::Create {
            username,
            email,
            permissions,
        } => {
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
        AccountCommand::Permissions {
            account_id,
            permissions,
        } => {
            let request = v1::SetPermissionsRequest {
                account_id: *account_id,
                permissions: permissions.clone(),
            };
            client.set_permissions(request).await?
        }
    };

    Ok(Reply::Account(reply.into_inner()))
}

/// One line from stdin, so the password never shows in a process list or shell history.
async fn read_password() -> Result<String, Failure> {
    let mut line = String::new();
    let mut stdin = BufReader::new(tokio::io::stdin());
    let read = stdin.read_line(&mut line).await;
    read.map_err(|error| Failure::Usage(format!("reading the password from stdin: {error}")))?;
    let password = line.trim_end_matches(['\r', '\n']);
    if password.is_empty() {
        return Err(Failure::Usage("no password on stdin".to_owned()));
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
            let by = match (find.uid, find.account, &find.nickname) {
                (Some(uid), _, _) => v1::find_players_request::By::Uid(uid),
                (_, Some(account), _) => v1::find_players_request::By::AccountId(account),
                (_, _, Some(name)) => v1::find_players_request::By::Nickname(name.clone()),
                _ => unreachable!("clap requires one of --uid, --account and --nickname"),
            };
            let request = v1::FindPlayersRequest {
                region,
                by: Some(by),
                limit: find.limit,
            };
            return Ok(Reply::Players(
                client.find_players(request).await?.into_inner(),
            ));
        }
        PlayerCommand::Status { uids } => {
            let request = v1::PlayerStatusRequest {
                region,
                uids: uids.clone(),
            };
            let reply = client.get_player_status(request).await?;
            return Ok(Reply::Status(reply.into_inner()));
        }
        PlayerCommand::Give {
            uid,
            item_id,
            count,
        } => {
            let items = vec![stack(ItemArg {
                item_id: *item_id,
                count: *count,
            })];
            (*uid, Op::Give(v1::GiveItems { items }))
        }
        PlayerCommand::Tp {
            uid,
            x,
            y,
            z,
            scene,
        } => {
            let teleport = v1::Teleport {
                scene_id: *scene,
                x: *x,
                y: *y,
                z: *z,
            };
            (*uid, Op::Teleport(teleport))
        }
        PlayerCommand::Spawn {
            uid,
            kind,
            id,
            count,
            level,
        } => {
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
            let prop = v1::SetProp {
                prop: prop.clone(),
                value: *value,
            };
            (*uid, Op::SetProp(prop))
        }
        PlayerCommand::Quest {
            uid,
            action,
            quest_id,
            force,
        } => {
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
        } => {
            let mail = v1::SendMail {
                title: title.clone(),
                content: content.clone(),
                sender: sender.clone(),
                items: items.iter().copied().map(stack).collect(),
                expire_days: *expire_days,
            };
            (*uid, Op::SendMail(mail))
        }
        PlayerCommand::Godmode { uid, state } => {
            let on = *state == Switch::On;
            (*uid, Op::Godmode(v1::Godmode { on }))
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
            let request = v1::ListServersRequest {
                region,
                kind: kind.clone(),
            };
            return Ok(Reply::Servers(
                client.list_servers(request).await?.into_inner(),
            ));
        }
        ServerCommand::Count => Op::OnlineCount(v1::OnlineCount {}),
        ServerCommand::Announce { seconds, text } => Op::Announce(v1::Announce {
            text: text.clone(),
            seconds: *seconds,
        }),
    };
    let request = v1::RunOpRequest {
        region,
        op: Some(op),
        ..v1::RunOpRequest::default()
    };

    Ok(Reply::Op(client.run_op(request).await?.into_inner()))
}

/// tonic's own text is only "transport error"; the cause sits further down the chain.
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
    v1::ItemStack {
        item_id: item.item_id,
        count: item.count,
    }
}

impl From<Status> for Failure {
    fn from(status: Status) -> Self {
        Self::Status(status)
    }
}
