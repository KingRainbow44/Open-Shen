use std::net::IpAddr;
use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use tonic::codegen::http::Uri;
use tonic::codegen::http::uri::Authority;

/// Operator commands against a region's admin server.
#[derive(Debug, Parser)]
#[command(name = "open-shen-cli", version)]
pub struct Cli {
    /// `https://` uses TLS; plain `http://` only reaches a loopback address.
    #[arg(
        long,
        env = "OPEN_SHEN_ADMIN_ENDPOINT",
        default_value = "http://127.0.0.1:22400"
    )]
    pub endpoint: String,
    /// Prefer the variable: an argument shows up in process lists.
    #[arg(long, env = "OPEN_SHEN_ADMIN_TOKEN", hide_env_values = true)]
    pub token: String,
    /// A PEM certificate to trust besides the system roots, such as the server's `cert.pem`.
    #[arg(long, env = "OPEN_SHEN_ADMIN_CA")]
    pub ca: Option<PathBuf>,
    /// Another region than the admin server's own.
    #[arg(long, default_value = "")]
    pub region: String,
    #[arg(long, value_enum, default_value_t = Output::Text)]
    pub output: Output,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Output {
    Text,
    Json,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    #[command(subcommand)]
    Account(AccountCommand),
    #[command(subcommand)]
    Player(PlayerCommand),
    #[command(subcommand)]
    Server(ServerCommand),
    /// Runs a command line on a game that registered it.
    Run {
        #[arg(long)]
        uid: Option<u32>,
        #[arg(last = true, required = true)]
        line: Vec<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum AccountCommand {
    /// The password is one line read from stdin, never an argument.
    Create {
        username: String,
        #[arg(long)]
        email: Option<String>,
        #[arg(long)]
        permissions: Option<String>,
    },
    Get {
        #[arg(required_unless_present = "id", conflicts_with = "id")]
        username: Option<String>,
        #[arg(long)]
        id: Option<u32>,
    },
    Permissions {
        account_id: u32,
        permissions: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum PlayerCommand {
    Find(FindArgs),
    Status {
        #[arg(required = true)]
        uids: Vec<u32>,
    },
    Give {
        uid: u32,
        item_id: u32,
        #[arg(default_value_t = 1)]
        count: u32,
    },
    Tp {
        uid: u32,
        #[arg(allow_negative_numbers = true)]
        x: f32,
        #[arg(allow_negative_numbers = true)]
        y: f32,
        #[arg(allow_negative_numbers = true)]
        z: f32,
        /// 0: the current scene.
        #[arg(long, default_value_t = 0)]
        scene: u32,
    },
    Spawn {
        uid: u32,
        kind: SpawnKind,
        id: u32,
        #[arg(default_value_t = 1)]
        count: u32,
        #[arg(long, default_value_t = 1)]
        level: u32,
    },
    Setprop {
        uid: u32,
        prop: String,
        #[arg(allow_negative_numbers = true)]
        value: i64,
    },
    Quest {
        uid: u32,
        action: QuestAction,
        quest_id: u32,
        /// Accept past the startability gate; refused on a finish.
        #[arg(long)]
        force: bool,
    },
    Heal {
        uid: u32,
    },
    Kick {
        uid: u32,
    },
    Mail {
        uid: u32,
        title: String,
        content: String,
        #[arg(long = "item", value_parser = parse_item)]
        items: Vec<ItemArg>,
        #[arg(long, default_value_t = 0)]
        expire_days: u32,
        #[arg(long, default_value = "")]
        sender: String,
    },
    Godmode {
        uid: u32,
        state: Switch,
    },
}

#[derive(Debug, Args)]
#[group(required = true, multiple = false)]
pub struct FindArgs {
    #[arg(long)]
    pub uid: Option<u32>,
    #[arg(long)]
    pub account: Option<u32>,
    #[arg(long)]
    pub nickname: Option<String>,
    #[arg(long, default_value_t = 0)]
    pub limit: u32,
}

#[derive(Debug, Subcommand)]
pub enum ServerCommand {
    List {
        /// A server kind such as `game`; every kind when left out.
        #[arg(long, default_value = "")]
        kind: String,
    },
    Count,
    Announce {
        seconds: u32,
        text: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum SpawnKind {
    Monster,
    Gadget,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum QuestAction {
    Accept,
    Finish,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Switch {
    On,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemArg {
    pub item_id: u32,
    pub count: u32,
}

/// `ID:COUNT`, as in `202:1000`.
fn parse_item(text: &str) -> Result<ItemArg, String> {
    let parsed = text
        .split_once(':')
        .and_then(|(id, count)| Some((id.parse().ok()?, count.parse().ok()?)));
    let Some((item_id, count)) = parsed else {
        return Err(format!("{text:?} is not ID:COUNT"));
    };

    Ok(ItemArg { item_id, count })
}

/// A token sent over plain `http://` must not leave the host; userinfo would hide the real host.
pub fn check_endpoint(endpoint: &str) -> Result<(), String> {
    let uri: Uri = endpoint
        .parse()
        .map_err(|error| format!("endpoint {endpoint}: {error}"))?;
    let authority = uri.authority().map(Authority::as_str).unwrap_or_default();
    if authority.contains('@') {
        return Err(format!("endpoint {endpoint} carries userinfo"));
    }

    match uri.scheme_str() {
        Some("https") => Ok(()),
        Some("http") if uri.host().is_some_and(is_loopback) => Ok(()),
        Some("http") => Err(format!(
            "endpoint {endpoint} would send the token in clear; use https:// for a remote host"
        )),
        _ => Err(format!(
            "endpoint {endpoint} is neither http:// nor https://"
        )),
    }
}

/// The words as one line the game's console splits back into the same words.
pub fn command_line(words: &[String]) -> String {
    let quoted: Vec<String> = words.iter().map(|word| quote(word)).collect();
    quoted.join(" ")
}

/// Trailing backslashes stay outside the quotes: one before the closing quote escapes it.
fn quote(word: &str) -> String {
    let grouped = word.contains(|c: char| c.is_ascii_whitespace() || c == '"');
    if !word.is_empty() && !grouped {
        return word.to_owned();
    }

    let body = word.trim_end_matches('\\');
    let trailing = &word[body.len()..];
    format!("\"{}\"{trailing}", body.replace('"', "\\\""))
}

fn is_loopback(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host == "localhost" || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    fn parse(args: &[&str]) -> Cli {
        let full = ["open-shen-cli", "--token", "t"]
            .into_iter()
            .chain(args.iter().copied());
        Cli::try_parse_from(full).unwrap()
    }

    #[test]
    fn the_cli_definition_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn give_parses_uid_item_and_default_count() {
        let Command::Player(PlayerCommand::Give {
            uid,
            item_id,
            count,
        }) = parse(&["player", "give", "100000001", "202"]).command
        else {
            panic!("not a give");
        };
        assert_eq!((uid, item_id, count), (100_000_001, 202, 1));
    }

    #[test]
    fn mail_items_parse_as_id_and_count() {
        let args = [
            "player",
            "mail",
            "100000001",
            "Hi",
            "Welcome",
            "--item",
            "202:1000",
            "--item",
            "104003:5",
        ];
        let Command::Player(PlayerCommand::Mail { items, .. }) = parse(&args).command else {
            panic!("not a mail");
        };
        let expected = [
            ItemArg {
                item_id: 202,
                count: 1000,
            },
            ItemArg {
                item_id: 104_003,
                count: 5,
            },
        ];
        assert_eq!(items, expected);
        assert!(parse_item("202").is_err());
        assert!(parse_item("202:x").is_err());
    }

    #[test]
    fn tp_takes_negative_coordinates() {
        let args = [
            "player",
            "tp",
            "100000001",
            "-1000.5",
            "250",
            "-3",
            "--scene",
            "3",
        ];
        let Command::Player(PlayerCommand::Tp { x, z, scene, .. }) = parse(&args).command else {
            panic!("not a tp");
        };
        assert_eq!((x, z, scene), (-1000.5, -3.0, 3));
    }

    #[test]
    fn quest_parses_uid_action_id_and_force() {
        let args = ["player", "quest", "100000001", "accept", "35501", "--force"];
        let Command::Player(PlayerCommand::Quest {
            uid,
            action,
            quest_id,
            force,
        }) = parse(&args).command
        else {
            panic!("not a quest");
        };
        assert_eq!(
            (uid, action, quest_id),
            (100_000_001, QuestAction::Accept, 35_501)
        );
        assert!(force);

        let args = ["player", "quest", "100000001", "finish", "35501"];
        let Command::Player(PlayerCommand::Quest { action, force, .. }) = parse(&args).command
        else {
            panic!("not a quest");
        };
        assert_eq!((action, force), (QuestAction::Finish, false));
    }

    #[test]
    fn heal_parses_the_uid() {
        let Command::Player(PlayerCommand::Heal { uid }) =
            parse(&["player", "heal", "100000001"]).command
        else {
            panic!("not a heal");
        };
        assert_eq!(uid, 100_000_001);
    }

    #[test]
    fn the_token_falls_back_to_the_environment() {
        let command = Cli::command();
        let env = |id: &str| {
            let arg = command
                .get_arguments()
                .find(|arg| arg.get_id() == id)
                .unwrap();
            arg.get_env()
                .map(|name| name.to_string_lossy().into_owned())
        };
        assert_eq!(env("token").as_deref(), Some("OPEN_SHEN_ADMIN_TOKEN"));
        assert_eq!(env("endpoint").as_deref(), Some("OPEN_SHEN_ADMIN_ENDPOINT"));
        assert_eq!(env("ca").as_deref(), Some("OPEN_SHEN_ADMIN_CA"));
    }

    #[test]
    fn a_plain_http_endpoint_to_a_remote_host_is_a_usage_error() {
        let refused = [
            "http://10.0.0.5:22400",
            "http://admin:22400",
            "ftp://127.0.0.1",
            "http://127.0.0.1:80@evil.com/",
            "https://127.0.0.1@evil.com",
        ];
        for endpoint in refused {
            assert!(check_endpoint(endpoint).is_err(), "{endpoint}");
        }
        let allowed = [
            "http://127.0.0.1:22400",
            "http://[::1]:22400",
            "http://localhost:22400",
            "https://admin:22400",
        ];
        for endpoint in allowed {
            assert_eq!(check_endpoint(endpoint), Ok(()), "{endpoint}");
        }
    }

    #[test]
    fn run_words_survive_the_games_line_grammar() {
        let words = [
            "announce",
            "60",
            "Maintenance soon",
            "",
            r#"say "hi""#,
            r"a b\",
        ];
        let words = words.map(str::to_owned);

        // Keep in sync with the game's `a_cli_run_line_splits_back_into_its_words`.
        let line = r#"announce 60 "Maintenance soon" "" "say \"hi\"" "a b"\"#;
        assert_eq!(command_line(&words), line);
        assert_eq!(
            command_line(&["give".to_owned(), "202".to_owned()]),
            "give 202"
        );
    }

    #[test]
    fn run_takes_the_line_after_two_dashes() {
        let Command::Run { uid, line } = parse(&["run", "--uid", "7", "--", "give", "202"]).command
        else {
            panic!("not a run");
        };
        assert_eq!((uid, line.join(" ")), (Some(7), "give 202".to_owned()));
    }
}
