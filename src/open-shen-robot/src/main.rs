//! Replays a recorded client session against a server and compares the replies, or swarms it.

mod codec;
mod compare;
mod recording;
mod replay;
mod swarm;

use std::fs;
use std::io::{self, BufRead};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use open_shen_proto::Version;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::time::Duration;

use crate::compare::{IgnoreRule, Rules, Verdict, compare};
use crate::recording::{
    CHECK_FILE, CLIENT_FILE, CheckFile, GOLDEN_FILE, REPLIES_FILE, Received, Sent, read_ndjson,
    write_ndjson,
};

const PASSWORD_VARIABLE: &str = "REPLAY_PASSWORD";

#[derive(Parser)]
#[command(about = "Replays recorded packet-only checks against a server")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Cuts one session out of a gate packet log into a recording folder.
    Record {
        #[arg(long)]
        log: PathBuf,
        #[arg(long)]
        session: u32,
        /// RFC 3339, at or before the session's `GetPlayerTokenReq`.
        #[arg(long)]
        from: String,
        #[arg(long)]
        until: String,
        #[arg(long)]
        check: String,
        /// The `**In-game:**` text the recording stands for.
        #[arg(long)]
        test: String,
        #[arg(long)]
        out: PathBuf,
    },
    /// Logs in through sdk, dispatch and gate, replays the recording and compares.
    Replay {
        #[arg(long)]
        dir: PathBuf,
        /// sdk and dispatch base URL, `http://127.0.0.1:28080`.
        #[arg(long)]
        sdk: String,
        #[arg(long, default_value = "dev")]
        region: String,
        /// Username. The password comes from `REPLAY_PASSWORD`.
        #[arg(long)]
        account: String,
        #[arg(long, default_value_t = 3000)]
        settle_ms: u64,
    },
    /// Compares a folder's `replies.ndjson` with its golden again.
    Compare {
        #[arg(long)]
        dir: PathBuf,
    },
    /// Prints the Argon2id PHC string of the password read from stdin.
    HashPassword,
    /// Logs in many robots at once and reports login times, round trips and server load.
    Swarm(swarm::SwarmArgs),
    /// Folds the `summary*.json` of every shard in the folders into one `summary-merged.*`.
    SwarmMerge {
        #[arg(required = true)]
        dirs: Vec<PathBuf>,
        /// Where the merged files go, the first folder when absent.
        #[arg(long)]
        out: Option<PathBuf>,
    },
}

#[derive(Debug, thiserror::Error)]
enum CliError {
    #[error("{path}: {source}")]
    File { path: PathBuf, source: io::Error },
    #[error("{0}: {1}")]
    Toml(PathBuf, toml::de::Error),
    #[error("time `{0}`: {1}")]
    Time(String, time::error::Parse),
    #[error("{0} is not set")]
    NoPassword(&'static str),
    #[error("{0}")]
    Client(#[from] replay::client::ClientError),
    #[error("{0}")]
    Replay(#[from] replay::ReplayError),
    #[error("{0}")]
    Crypto(#[from] open_shen_crypto::CryptoError),
    #[error("{0}")]
    Swarm(#[from] swarm::SwarmError),
    #[error("no GetPlayerTokenReq/Rsp in the window")]
    NoLogin,
    #[error("no packet in the window names the session's version")]
    NoVersion,
    #[error("{0}: `{1}` is not a client version the robot speaks")]
    UnknownVersion(PathBuf, String),
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let outcome = match cli.command {
        Command::Record { log, session, from, until, check, test, out } => {
            record(&log, session, &from, &until, check, test, &out).map(|()| true)
        }
        Command::Replay { dir, sdk, region, account, settle_ms } => run_replay(
            &dir,
            &sdk,
            &region,
            &account,
            Duration::from_millis(settle_ms),
        ),
        Command::Compare { dir } => compare_folder(&dir),
        Command::HashPassword => hash_password().map(|()| true),
        Command::Swarm(args) => swarm::run(args).map(|()| true).map_err(CliError::from),
        Command::SwarmMerge { dirs, out } => swarm::merge_run(&dirs, out.as_deref())
            .map(|()| true)
            .map_err(CliError::from),
    };

    match outcome {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::from(2)
        }
    }
}

fn record(
    log_path: &Path,
    session: u32,
    from: &str,
    until: &str,
    check: String,
    test: String,
    out: &Path,
) -> Result<(), CliError> {
    let parse = |text: &str| {
        OffsetDateTime::parse(text, &Rfc3339).map_err(|error| CliError::Time(text.into(), error))
    };
    let (start, end) = (parse(from)?, parse(until)?);

    let packets = session_packets(log_path, session)?;
    let recorded = recording::extract(packets, session, start, end);
    let (account_id, uid) = login_ids(&recorded)?;
    let version = recorded.version.ok_or(CliError::NoVersion)?;

    fs::create_dir_all(out).map_err(|source| file_error(out, source))?;

    let check_file = CheckFile {
        check,
        version: version.name().to_owned(),
        test,
        account_id,
        uid,
        source: log_path.display().to_string(),
        session,
        from: from.into(),
        until: until.into(),
        watch: Vec::new(),
        ignore: Vec::new(),
    };

    let text = toml::to_string(&check_file).expect("a check file always serializes");
    let path = out.join(CHECK_FILE);
    fs::write(&path, text).map_err(|source| file_error(&path, source))?;
    write_file(&out.join(CLIENT_FILE), &recorded.sent)?;
    write_file(&out.join(GOLDEN_FILE), &recorded.golden)?;

    println!(
        "recorded {} client and {} server packets",
        recorded.sent.len(),
        recorded.golden.len()
    );

    Ok(())
}

fn session_packets(
    log_path: &Path,
    session: u32,
) -> Result<Vec<recording::log::LoggedPacket>, CliError> {
    let file = fs::File::open(log_path).map_err(|source| file_error(log_path, source))?;
    let mut reader = io::BufReader::new(file);
    let mut packets = Vec::new();
    let mut line = Vec::new();

    while reader
        .read_until(b'\n', &mut line)
        .map_err(|source| file_error(log_path, source))?
        > 0
    {
        let packet = recording::log::parse_line(&String::from_utf8_lossy(&line));
        if let Some(packet) = packet.filter(|packet| packet.session == session) {
            packets.push(packet);
        }
        line.clear();
    }

    Ok(packets)
}

/// The account id from the token request and the uid from its response.
fn login_ids(recorded: &recording::Recorded) -> Result<(u32, u32), CliError> {
    let account_id = recorded
        .sent
        .iter()
        .find(|packet| packet.kind.as_deref() == Some("GetPlayerTokenReq"))
        .and_then(|packet| match &packet.body {
            recording::Body::Json(body) => body["account_uid"].as_str()?.parse().ok(),
            recording::Body::Hex(_) => None,
        });
    let uid = recorded
        .golden
        .iter()
        .find(|reply| reply.kind == "GetPlayerTokenRsp")
        .and_then(|reply| reply.body["uid"].as_u64())
        .and_then(|uid| u32::try_from(uid).ok());

    match (account_id, uid) {
        (Some(account_id), Some(uid)) => Ok((account_id, uid)),
        _ => Err(CliError::NoLogin),
    }
}

fn run_replay(
    dir: &Path,
    sdk: &str,
    region: &str,
    account: &str,
    settle: Duration,
) -> Result<bool, CliError> {
    let password =
        std::env::var(PASSWORD_VARIABLE).map_err(|_| CliError::NoPassword(PASSWORD_VARIABLE))?;

    let check = read_check(dir)?;
    let version = Version::from_name(&check.version)
        .ok_or_else(|| CliError::UnknownVersion(dir.join(CHECK_FILE), check.version.clone()))?;
    let sent: Vec<Sent> = read_file(&dir.join(CLIENT_FILE))?;
    let golden: Vec<Received> = read_file(&dir.join(GOLDEN_FILE))?;

    let recorded_at = OffsetDateTime::parse(&check.from, &Rfc3339)
        .map_err(|error| CliError::Time(check.from.clone(), error))?;

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|source| file_error(dir, source))?;

    let (replies, outcome) = runtime.block_on(async {
        let http = reqwest::Client::new();
        let login = replay::client::sdk_login(&http, sdk, account, &password).await?;
        let region = replay::client::query_region(&http, sdk, region, version).await?;
        let replay = replay::Replay {
            version,
            sent: &sent,
            golden: &golden,
            recorded_at,
            settle,
        };
        Ok::<_, CliError>(replay::run(replay, &login, region).await)
    })?;

    write_file(&dir.join(REPLIES_FILE), &replies)?;
    outcome?;

    Ok(report(&check, &golden, &replies))
}

fn compare_folder(dir: &Path) -> Result<bool, CliError> {
    let check = read_check(dir)?;
    let golden: Vec<Received> = read_file(&dir.join(GOLDEN_FILE))?;
    let replies: Vec<Received> = read_file(&dir.join(REPLIES_FILE))?;

    Ok(report(&check, &golden, &replies))
}

fn report(check: &CheckFile, golden: &[Received], replies: &[Received]) -> bool {
    let rules = Rules {
        watch: check.watch.clone(),
        ignore: check
            .ignore
            .iter()
            .map(|rule| IgnoreRule::parse(rule))
            .collect(),
    };
    let verdict = compare(golden, replies, &rules);
    match &verdict {
        Verdict::Same => println!("SAME {}", check.check),
        Verdict::Diff(first) => println!("DIFF {}: {first}", check.check),
    }

    verdict == Verdict::Same
}

fn hash_password() -> Result<(), CliError> {
    let mut password = String::new();
    io::stdin()
        .read_line(&mut password)
        .map_err(|source| file_error(Path::new("stdin"), source))?;
    println!("{}", open_shen_crypto::hash_password(password.trim_end())?);

    Ok(())
}

fn read_check(dir: &Path) -> Result<CheckFile, CliError> {
    let path = dir.join(CHECK_FILE);
    let text = fs::read_to_string(&path).map_err(|source| file_error(&path, source))?;
    toml::from_str(&text).map_err(|error| CliError::Toml(path, error))
}

fn read_file<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Vec<T>, CliError> {
    read_ndjson(path).map_err(|source| file_error(path, source))
}

fn write_file<T: serde::Serialize>(path: &Path, items: &[T]) -> Result<(), CliError> {
    write_ndjson(path, items).map_err(|source| file_error(path, source))
}

fn file_error(path: &Path, source: io::Error) -> CliError {
    CliError::File { path: path.to_owned(), source }
}
