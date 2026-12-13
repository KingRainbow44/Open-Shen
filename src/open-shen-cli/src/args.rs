use std::ffi::OsString;
use std::net::IpAddr;
use std::path::PathBuf;

use clap::{Arg, Args, CommandFactory, Parser, Subcommand, ValueEnum};
use open_shen_commands::reader::quote;
use open_shen_i18n::Locale;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tonic::codegen::http::Uri;
use tonic::codegen::http::uri::{Authority, InvalidUri};

use crate::locale;

pub const LANGUAGE_ENV: &str = "OPEN_SHEN_ADMIN_LANGUAGE";

#[derive(Debug, Parser)]
#[command(name = "open-shen-cli", version)]
pub struct Cli {
    #[arg(
        long,
        env = "OPEN_SHEN_ADMIN_ENDPOINT",
        default_value = "http://127.0.0.1:22400"
    )]
    pub endpoint: String,
    #[arg(long, env = "OPEN_SHEN_ADMIN_TOKEN", hide_env_values = true)]
    pub token: String,
    #[arg(long, env = "OPEN_SHEN_ADMIN_CA")]
    pub ca: Option<PathBuf>,
    #[arg(long, env = "OPEN_SHEN_SDK_URL")]
    pub sdk: Option<String>,
    #[arg(long, env = "OPEN_SHEN_OPERATOR_FILE")]
    pub operator_file: Option<PathBuf>,
    #[arg(long, env = "OPEN_SHEN_OPERATOR_TOKEN", hide_env_values = true)]
    pub operator_token: Option<String>,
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
    #[command(subcommand)]
    Mail(MailCommand),
    #[command(subcommand)]
    Activity(ActivityCommand),
    #[command(subcommand)]
    OfflineOp(OfflineOpCommand),
    #[command(subcommand)]
    Proto(ProtoCommand),
    #[command(subcommand)]
    Maintenance(MaintenanceCommand),
    #[command(subcommand)]
    Audit(AuditCommand),
    #[command(subcommand)]
    ApiKey(ApiKeyCommand),
    #[command(subcommand)]
    Plugins(PluginsCommand),
    Run {
        #[arg(long)]
        uid: Option<u32>,
        #[arg(last = true, required = true)]
        line: Vec<String>,
    },
    Shell {
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
        uid: Option<u32>,
    },
    Login {
        username: String,
    },
    Logout,
}

#[derive(Debug, Subcommand)]
pub enum AccountCommand {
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
    PermissionsReplace {
        from: String,
        to: String,
    },
    Ban {
        account_id: u32,
        #[arg(long, value_parser = parse_time)]
        until: Option<OffsetDateTime>,
        #[arg(long, default_value = "")]
        reason: String,
    },
    Unban {
        account_id: u32,
    },
    Delete {
        account_id: u32,
    },
    Reactivate {
        account_id: u32,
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
        #[arg(long, default_value_t = 0)]
        item_limit_type: u32,
    },
    Recharge {
        uid: u32,
        kind: ProductKind,
        #[arg(required_if_eq_any([("kind", "mcoin"), ("kind", "card")]))]
        config_id: Option<u32>,
    },
    Godmode {
        uid: u32,
        state: Switch,
    },
    Unlockmap {
        uid: u32,
    },
    AuditResult {
        uid: u32,
        kind: AuditKind,
        content: String,
        verdict: Verdict,
    },
    RenameAuditResult {
        uid: u32,
        rename_id: u32,
        name: String,
        verdict: Verdict,
    },
    RenameReset {
        uid: u32,
        avatar_id: u32,
        reason: RenameResetReason,
    },
    ChargeBack {
        uid: u32,
        currency: u32,
        amount: u32,
    },
    Ban {
        uid: u32,
        #[arg(long, value_parser = parse_time)]
        until: Option<OffsetDateTime>,
        #[arg(long, default_value = "")]
        reason: String,
    },
    Unban {
        uid: u32,
    },
    Delete {
        uid: u32,
    },
    Reactivate {
        uid: u32,
    },
    Export {
        uid: u32,
        file: PathBuf,
    },
    Import {
        uid: u32,
        file: PathBuf,
        #[arg(long)]
        expected_version: u32,
    },
}

#[derive(Debug, Args)]
pub struct FindArgs {
    #[command(flatten)]
    pub key: FindKey,
    #[arg(long, default_value_t = 0)]
    pub limit: u32,
}

#[derive(Debug, Args)]
#[group(required = true, multiple = false)]
pub struct FindKey {
    #[arg(long)]
    pub uid: Option<u32>,
    #[arg(long)]
    pub account: Option<u32>,
    #[arg(long)]
    pub nickname: Option<String>,
}

#[derive(Debug, Subcommand)]
pub enum ServerCommand {
    List {
        #[arg(long, default_value = "")]
        kind: String,
    },
    Count,
    Announce {
        seconds: u32,
        text: String,
    },
    QuestReport {
        #[arg(long)]
        server: Option<u32>,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        main: Option<u32>,
    },
}

#[derive(Debug, Subcommand)]
pub enum MailCommand {
    #[command(subcommand)]
    Global(GlobalMailCommand),
}

#[derive(Debug, Subcommand)]
pub enum GlobalMailCommand {
    Send {
        title: String,
        content: String,
        #[arg(long = "item", value_parser = parse_item)]
        items: Vec<ItemArg>,
        #[arg(long, default_value = "")]
        sender: String,
        #[arg(long, default_value_t = 0)]
        expire_days: u32,
        #[arg(long, value_parser = parse_time)]
        begin: Option<OffsetDateTime>,
        #[arg(long, value_parser = parse_time)]
        end: OffsetDateTime,
        #[arg(long, value_parser = parse_time)]
        created_before: Option<OffsetDateTime>,
    },
    Revoke {
        id: u32,
    },
}

#[derive(Debug, Subcommand)]
pub enum ActivityCommand {
    #[command(subcommand)]
    Calendar(CalendarCommand),
}

#[derive(Debug, Subcommand)]
pub enum CalendarCommand {
    #[command(subcommand)]
    Set(CalendarSet),
    Remove {
        kind: CalendarKind,
        id: u32,
    },
    DisableBanner {
        schedule_id: u32,
        banner_id: u32,
    },
    EnableBanner {
        schedule_id: u32,
        banner_id: u32,
        #[arg(long, value_parser = parse_time)]
        end: Option<OffsetDateTime>,
    },
}

#[derive(Debug, Subcommand)]
pub enum CalendarSet {
    Activity {
        schedule_id: u32,
        activity_id: u32,
        #[arg(value_parser = parse_time)]
        begin: OffsetDateTime,
        #[arg(value_parser = parse_time)]
        end: OffsetDateTime,
        #[arg(long = "cond", value_parser = parse_condition)]
        conditions: Vec<ConditionArg>,
    },
    Banner {
        schedule_id: u32,
        banner_id: u32,
        #[arg(value_parser = parse_time)]
        begin: OffsetDateTime,
        #[arg(value_parser = parse_time)]
        end: OffsetDateTime,
        #[arg(long = "cond", value_parser = parse_condition)]
        conditions: Vec<ConditionArg>,
        #[arg(long)]
        payload: Option<PathBuf>,
    },
    BattlePass {
        season_id: u32,
        schedule_row: u32,
        #[arg(value_parser = parse_time)]
        begin: OffsetDateTime,
        #[arg(value_parser = parse_time)]
        end: OffsetDateTime,
    },
}

#[derive(Debug, Subcommand)]
pub enum OfflineOpCommand {
    #[command(subcommand)]
    Dead(DeadCommand),
}

#[derive(Debug, Subcommand)]
pub enum DeadCommand {
    List {
        #[arg(long)]
        uid: Option<u32>,
        #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u32).range(1..=100))]
        limit: u32,
        #[arg(long, requires = "after_seq")]
        after_uid: Option<u32>,
        #[arg(long, requires = "after_uid")]
        after_seq: Option<u64>,
    },
    Show {
        uid: u32,
        seq: u64,
    },
    Replay {
        uid: u32,
        seq: u64,
    },
    Discard {
        uid: u32,
        seq: u64,
    },
}

#[derive(Debug, Subcommand)]
pub enum ProtoCommand {
    Remap {
        version: String,
        #[arg(required = true, value_parser = parse_remap)]
        entries: Vec<RemapArg>,
    },
    Clear {
        version: String,
    },
    Load {
        version: String,
        dir: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum MaintenanceCommand {
    Set {
        region: String,
        #[arg(long, value_parser = parse_time)]
        begin: OffsetDateTime,
        #[arg(long, value_parser = parse_time)]
        end: OffsetDateTime,
        #[arg(long, default_value = "")]
        message: String,
        #[arg(long, default_value = "")]
        url: String,
        #[arg(long = "allow-ip")]
        allow_ips: Vec<IpAddr>,
    },
    Clear {
        region: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum AuditCommand {
    List {
        #[arg(long, value_parser = parse_time)]
        since: Option<OffsetDateTime>,
        #[arg(long, value_parser = parse_time)]
        until: Option<OffsetDateTime>,
        #[arg(long)]
        caller: Option<String>,
        #[arg(long)]
        uid: Option<u32>,
        #[arg(long, default_value_t = 0)]
        limit: u32,
    },
}

/// Keys for the sdk's `/api/v1` routes.
#[derive(Debug, Subcommand)]
pub enum ApiKeyCommand {
    /// Prints the key once; the server keeps only its hash.
    Create {
        name: String,
    },
    List,
    Revoke {
        name: String,
    },
}

/// Server plugins, asked of every server of the region.
#[derive(Debug, Subcommand)]
pub enum PluginsCommand {
    List,
    Enable {
        plugin: String,
    },
    Disable {
        plugin: String,
    },
    Reload {
        plugin: String,
    },
    Send {
        plugin: String,
        channel: String,
        #[arg(default_value = "")]
        payload: String,
        #[arg(long, default_value = "")]
        kind: String,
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
pub enum ProductKind {
    Mcoin,
    Card,
    BattlePass,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Switch {
    On,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum AuditKind {
    Nickname,
    Signature,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Verdict {
    Pass,
    Fail,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum RenameResetReason {
    IpBlackList,
    QuestAudit,
    Active,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum CalendarKind {
    Activity,
    Banner,
    BattlePass,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConditionArg {
    pub kind: u32,
    pub params: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemapArg {
    pub message: String,
    pub field: String,
    pub number: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemArg {
    pub item_id: u32,
    pub count: u32,
}

/// Builds the clap tree with `--language` and every help text read in `locale`.
///
/// `Cli` has no `language` field, since `main` reads it ahead of clap for help.
pub fn command(locale: Locale) -> clap::Command {
    let language = Arg::new("language")
        .long("language")
        .value_name("LANGUAGE")
        .global(true)
        .env(LANGUAGE_ENV)
        .default_value(Locale::default().tag())
        .value_parser(parse_language);
    let mut lookup = |id: &str| locale.lookup(id, &[]);

    localized(Cli::command().arg(language), "operator-cli", &mut lookup)
}

/// Reads `<prefix>-summary` as the about and `<prefix>-param-<arg>` as each help.
fn localized(
    command: clap::Command,
    prefix: &str,
    lookup: &mut impl FnMut(&str) -> Option<String>,
) -> clap::Command {
    let mut command = command.mut_args(|arg| {
        let id = format!("{prefix}-param-{}", arg.get_id().as_str().replace('_', "-"));
        match lookup(&id) {
            Some(help) => arg.help(help),
            None => arg,
        }
    });

    if let Some(about) = lookup(&format!("{prefix}-summary")) {
        command = command.about(about);
    }

    command.mut_subcommands(|subcommand| {
        let prefix = format!("{prefix}-{}", subcommand.get_name());
        localized(subcommand, &prefix, lookup)
    })
}

/// Reads `--language` ahead of clap.
///
/// The variable, then en-US, when the words have none.
/// Words after `--` belong to `run`'s line.
pub fn language(words: &[OsString], variable: Option<String>) -> Locale {
    let mut words = words
        .iter()
        .skip(1)
        .map(|word| word.to_string_lossy())
        .take_while(|word| word != "--");
    let mut tag = None;
    while let Some(word) = words.next() {
        if word == "--language" {
            tag = words.next().map(|tag| tag.into_owned());
        } else if let Some(value) = word.strip_prefix("--language=") {
            tag = Some(value.to_owned());
        }
    }

    let tag = tag.or(variable).unwrap_or_default();

    Locale::from_tag(&tag).unwrap_or_default()
}

fn parse_language(text: &str) -> Result<Locale, String> {
    let invalid = || locale().format("operator-cli-language-invalid", &[("text", text.into())]);

    Locale::from_tag(text).ok_or_else(invalid)
}

/// `ID:COUNT`, as in `202:1000`.
fn parse_item(text: &str) -> Result<ItemArg, String> {
    let parsed = text
        .split_once(':')
        .and_then(|(id, count)| Some((id.parse().ok()?, count.parse().ok()?)));
    let Some((item_id, count)) = parsed else {
        return Err(locale().format("operator-cli-item-invalid", &[("text", text.into())]));
    };

    Ok(ItemArg { item_id, count })
}

/// RFC 3339, as in `2026-11-20T18:00:00Z`.
fn parse_time(text: &str) -> Result<OffsetDateTime, String> {
    OffsetDateTime::parse(text, &Rfc3339).map_err(|error| {
        let args = [("text", text.into()), ("error", error.to_string().into())];
        locale().format("operator-cli-time-invalid", &args)
    })
}

/// `KIND:P,...`, as in `3:20,1`.
///
/// `KIND:` takes no params.
fn parse_condition(text: &str) -> Result<ConditionArg, String> {
    let malformed = || locale().format("operator-cli-condition-invalid", &[("text", text.into())]);
    let (kind, params) = text.split_once(':').ok_or_else(malformed)?;
    let kind = kind.parse().map_err(|_| malformed())?;
    let params = params
        .split(',')
        .filter(|param| !param.is_empty())
        .map(str::parse)
        .collect::<Result<Vec<u32>, _>>()
        .map_err(|_| malformed())?;

    Ok(ConditionArg { kind, params })
}

/// `<Message>.<field>=<number>`.
///
/// The message is everything before the last dot.
fn parse_remap(text: &str) -> Result<RemapArg, String> {
    let malformed = || locale().format("operator-cli-remap-invalid", &[("text", text.into())]);
    let (path, number) = text.split_once('=').ok_or_else(malformed)?;
    let (message, field) = path.rsplit_once('.').ok_or_else(malformed)?;
    if message.is_empty() || field.is_empty() {
        return Err(malformed());
    }

    let number = number.parse().map_err(|_| malformed())?;

    Ok(RemapArg {
        message: message.to_owned(),
        field: field.to_owned(),
        number,
    })
}

/// A token sent over plain `http://` must not leave the host.
///
/// Userinfo would hide the real host.
pub fn check_endpoint(endpoint: &str) -> Result<(), String> {
    let refused = |id| locale().format(id, &[("endpoint", endpoint.into())]);
    let uri: Uri = endpoint.parse().map_err(|error: InvalidUri| {
        let args = [
            ("endpoint", endpoint.into()),
            ("error", error.to_string().into()),
        ];
        locale().format("operator-cli-endpoint-unparsed", &args)
    })?;
    let authority = uri.authority().map(Authority::as_str).unwrap_or_default();

    if authority.contains('@') {
        return Err(locale().text("operator-cli-endpoint-userinfo"));
    }

    match uri.scheme_str() {
        Some("https") => Ok(()),
        Some("http") if uri.host().is_some_and(is_loopback) => Ok(()),
        Some("http") => Err(refused("operator-cli-endpoint-clear")),
        _ => Err(refused("operator-cli-endpoint-scheme")),
    }
}

/// The words as one line the game's console splits back into the same words.
pub fn command_line(words: &[String]) -> String {
    let quoted: Vec<String> = words.iter().map(|word| quote(word, false)).collect();
    quoted.join(" ")
}

fn is_loopback(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host == "localhost" || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

#[cfg(test)]
mod tests {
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
        command(Locale::EnUs).debug_assert();
    }

    #[test]
    fn every_help_message_names_a_command_or_argument_of_the_tree() {
        let source = include_str!("../../../locales/en-US/operator.ftl");
        let mut asked = Vec::new();
        localized(Cli::command(), "operator-cli", &mut |id: &str| {
            asked.push(id.to_owned());
            None
        });

        let help = source
            .lines()
            .filter_map(|line| line.split_once(" = ").map(|(id, _)| id))
            .filter(|id| id.starts_with(concat!("operator", "-cli-")))
            .filter(|id| id.ends_with("-summary") || id.contains("-param-"));
        for id in help.filter(|id| *id != "operator-cli-param-language") {
            assert!(asked.iter().any(|asked| asked == id), "{id}");
        }
    }

    #[test]
    fn help_reads_its_text_from_the_bundle() {
        let about = |locale| {
            let command = command(locale);
            let ban = command
                .find_subcommand("account")
                .unwrap()
                .find_subcommand("ban");
            ban.unwrap().get_about().unwrap().to_string()
        };

        assert_eq!(about(Locale::EnUs), "Permanent without `--until`.");
        for locale in Locale::ALL {
            assert_eq!(
                about(locale),
                locale.text("operator-cli-account-ban-summary")
            );
        }
    }

    #[test]
    fn the_language_comes_from_the_flag_then_the_variable_then_en_us() {
        let language = |words: &[&str], variable: Option<&str>| {
            let words: Vec<OsString> = words.iter().map(OsString::from).collect();
            super::language(&words, variable.map(str::to_owned))
        };
        let cli = "open-shen-cli";

        assert_eq!(
            language(&[cli, "--language", "ja-JP", "shell"], None),
            Locale::JaJp
        );
        assert_eq!(
            language(&[cli, "shell", "--language=ko_kr"], Some("de-DE")),
            Locale::KoKr
        );
        assert_eq!(language(&[cli, "shell"], Some("de-DE")), Locale::DeDe);
        assert_eq!(
            language(&[cli, "run", "--", "--language", "ja-JP"], None),
            Locale::EnUs
        );
        assert_eq!(
            language(&[cli, "--language", "Klingon"], None),
            Locale::EnUs
        );
        assert_eq!(language(&[cli], None), Locale::EnUs);
    }

    #[test]
    fn the_language_flag_parses_anywhere_and_refuses_an_unknown_tag() {
        let parse = |words: &[&str]| {
            let full = ["open-shen-cli", "--token", "t"].iter().chain(words);
            command(Locale::EnUs).try_get_matches_from(full)
        };

        assert!(parse(&["--language", "ja-JP", "server", "count"]).is_ok());
        assert!(parse(&["server", "count", "--language", "zh_tw"]).is_ok());
        assert!(parse(&["--language", "pt-BR", "server", "count"]).is_err());
    }

    #[test]
    fn give_parses_uid_item_and_default_count() {
        let Command::Player(PlayerCommand::Give { uid, item_id, count }) =
            parse(&["player", "give", "100000001", "202"]).command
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
            ItemArg { item_id: 202, count: 1000 },
            ItemArg { item_id: 104_003, count: 5 },
        ];
        assert_eq!(items, expected);
        assert!(parse_item("202").is_err());
        assert!(parse_item("202:x").is_err());
    }

    #[test]
    fn a_mail_takes_an_item_limit_type_and_none_when_left_out() {
        let limit_of = |extra: &[&str]| {
            let mail = ["player", "mail", "100000001", "Hi", "Welcome"];
            let args: Vec<&str> = mail.iter().chain(extra).copied().collect();
            let Command::Player(PlayerCommand::Mail { item_limit_type, .. }) = parse(&args).command
            else {
                panic!("not a mail");
            };
            item_limit_type
        };

        assert_eq!(limit_of(&[]), 0);
        assert_eq!(limit_of(&["--item-limit-type", "7"]), 7);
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
        let Command::Player(PlayerCommand::Quest { uid, action, quest_id, force }) =
            parse(&args).command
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
    fn recharge_parses_uid_kind_and_config_id() {
        let args = ["player", "recharge", "100000001", "card", "101"];
        let Command::Player(PlayerCommand::Recharge { uid, kind, config_id }) =
            parse(&args).command
        else {
            panic!("not a recharge");
        };
        assert_eq!(
            (uid, kind, config_id),
            (100_000_001, ProductKind::Card, Some(101))
        );
    }

    #[test]
    fn recharge_battle_pass_needs_no_config_id_and_the_others_do() {
        let args = ["player", "recharge", "100000001", "battle-pass"];
        let Command::Player(PlayerCommand::Recharge { kind, config_id, .. }) = parse(&args).command
        else {
            panic!("not a recharge");
        };
        assert_eq!((kind, config_id), (ProductKind::BattlePass, None));

        for kind in ["mcoin", "card"] {
            let full = [
                "open-shen-cli",
                "--token",
                "t",
                "player",
                "recharge",
                "1",
                kind,
            ];
            assert!(Cli::try_parse_from(full).is_err());
        }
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

        // Keep in sync with open-shen-commands' `a_cli_run_line_splits_back_into_its_words`.
        let line = r#"announce 60 "Maintenance soon" "" "say \"hi\"" "a b"\"#;
        assert_eq!(command_line(&words), line);
        assert_eq!(
            command_line(&["give".to_owned(), "202".to_owned()]),
            "give 202"
        );
    }

    #[test]
    fn api_key_create_list_and_revoke_parse_their_names() {
        let Command::ApiKey(ApiKeyCommand::Create { name }) =
            parse(&["api-key", "create", "site"]).command
        else {
            panic!("not an api key create");
        };
        assert_eq!(name, "site");

        let list = parse(&["api-key", "list"]).command;
        assert!(matches!(list, Command::ApiKey(ApiKeyCommand::List)));

        let Command::ApiKey(ApiKeyCommand::Revoke { name }) =
            parse(&["api-key", "revoke", "site"]).command
        else {
            panic!("not an api key revoke");
        };
        assert_eq!(name, "site");

        let nameless = ["open-shen-cli", "--token", "t", "api-key", "create"];
        assert!(Cli::try_parse_from(nameless).is_err());
    }

    #[test]
    fn run_takes_the_line_after_two_dashes() {
        let Command::Run { uid, line } = parse(&["run", "--uid", "7", "--", "give", "202"]).command
        else {
            panic!("not a run");
        };
        assert_eq!((uid, line.join(" ")), (Some(7), "give 202".to_owned()));
    }

    #[test]
    fn shell_refuses_uid_0_as_the_api_reads_it_as_no_target() {
        let shell = |uid: &str| {
            let full = ["open-shen-cli", "--token", "t", "shell", "--uid", uid];
            Cli::try_parse_from(full).map(|cli| cli.command)
        };

        assert!(shell("0").is_err());
        assert!(matches!(
            shell("100000001"),
            Ok(Command::Shell { uid: Some(100_000_001) })
        ));
    }

    #[test]
    fn maintenance_times_parse_as_rfc3339() {
        let args = [
            "maintenance",
            "set",
            "east",
            "--begin",
            "2026-11-20T18:00:00Z",
            "--end",
            "2026-11-20T20:00:00+01:00",
            "--allow-ip",
            "10.0.0.1",
        ];
        let Command::Maintenance(MaintenanceCommand::Set { region, begin, end, allow_ips, .. }) =
            parse(&args).command
        else {
            panic!("not a maintenance set");
        };
        assert_eq!(region, "east");
        assert_eq!(begin.unix_timestamp(), 1_795_197_600);
        assert_eq!(end.unix_timestamp(), 1_795_201_200);
        assert_eq!(allow_ips, ["10.0.0.1".parse::<IpAddr>().unwrap()]);
        assert!(parse_time("2026-11-20 18:00").is_err());
    }

    #[test]
    fn calendar_conditions_parse_as_kind_and_params() {
        let args = [
            "activity",
            "calendar",
            "set",
            "activity",
            "5072001",
            "5072",
            "2026-11-20T18:00:00Z",
            "2026-11-27T18:00:00Z",
            "--cond",
            "3:20,1",
            "--cond",
            "7:",
        ];
        let Command::Activity(ActivityCommand::Calendar(CalendarCommand::Set(
            CalendarSet::Activity { schedule_id, activity_id, conditions, .. },
        ))) = parse(&args).command
        else {
            panic!("not a calendar set");
        };
        assert_eq!((schedule_id, activity_id), (5_072_001, 5072));
        let expected = [
            ConditionArg { kind: 3, params: vec![20, 1] },
            ConditionArg { kind: 7, params: Vec::new() },
        ];
        assert_eq!(conditions, expected);
        assert!(parse_condition("3").is_err());
        assert!(parse_condition("3:x").is_err());
    }

    #[test]
    fn proto_remap_entries_parse_as_message_field_and_number() {
        let args = [
            "proto",
            "remap",
            "v72",
            "SceneEntityInfo.entity_id=9",
            "A.B.c=3",
        ];
        let Command::Proto(ProtoCommand::Remap { version, entries }) = parse(&args).command else {
            panic!("not a remap");
        };
        assert_eq!(version, "v72");
        let expected = [
            RemapArg {
                message: "SceneEntityInfo".to_owned(),
                field: "entity_id".to_owned(),
                number: 9,
            },
            RemapArg {
                message: "A.B".to_owned(),
                field: "c".to_owned(),
                number: 3,
            },
        ];
        assert_eq!(entries, expected);
        for bad in [
            "entity_id=9",
            "Scene.entity_id",
            "Scene.entity_id=x",
            ".f=1",
            "M.=1",
        ] {
            assert!(parse_remap(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn audit_result_parses_kind_content_and_verdict() {
        let args = [
            "player",
            "audit-result",
            "100000001",
            "nickname",
            "Traveler",
            "pass",
        ];
        let Command::Player(PlayerCommand::AuditResult { uid, kind, content, verdict }) =
            parse(&args).command
        else {
            panic!("not an audit result");
        };
        assert_eq!(
            (uid, kind, verdict),
            (100_000_001, AuditKind::Nickname, Verdict::Pass)
        );
        assert_eq!(content, "Traveler");
    }

    #[test]
    fn rename_audit_result_and_rename_reset_parse_their_arguments() {
        let verdict = [
            "player",
            "rename-audit-result",
            "100000001",
            "1",
            "Scara",
            "fail",
        ];
        let reset = [
            "player",
            "rename-reset",
            "100000001",
            "10000075",
            "ip-black-list",
        ];

        let Command::Player(PlayerCommand::RenameAuditResult { uid, rename_id, name, verdict }) =
            parse(&verdict).command
        else {
            panic!("not a rename audit result");
        };
        let Command::Player(PlayerCommand::RenameReset { avatar_id, reason, .. }) =
            parse(&reset).command
        else {
            panic!("not a rename reset");
        };

        assert_eq!((uid, rename_id, verdict), (100_000_001, 1, Verdict::Fail));
        assert_eq!(name, "Scara");
        assert_eq!(
            (avatar_id, reason),
            (10_000_075, RenameResetReason::IpBlackList)
        );
    }

    #[test]
    fn a_ban_without_until_is_permanent() {
        let Command::Player(PlayerCommand::Ban { until, reason, .. }) =
            parse(&["player", "ban", "100000001", "--reason", "cheating"]).command
        else {
            panic!("not a ban");
        };
        assert_eq!((until, reason.as_str()), (None, "cheating"));

        let args = ["account", "ban", "7", "--until", "2027-01-01T00:00:00Z"];
        let Command::Account(AccountCommand::Ban { until, .. }) = parse(&args).command else {
            panic!("not a ban");
        };
        assert_eq!(until.unwrap().unix_timestamp(), 1_798_761_600);
    }

    #[test]
    fn import_needs_the_expected_version() {
        let full = [
            "open-shen-cli",
            "--token",
            "t",
            "player",
            "import",
            "1",
            "save.bin",
        ];
        assert!(Cli::try_parse_from(full).is_err());

        let args = [
            "player",
            "import",
            "1",
            "save.bin",
            "--expected-version",
            "4",
        ];
        let Command::Player(PlayerCommand::Import { expected_version, .. }) = parse(&args).command
        else {
            panic!("not an import");
        };
        assert_eq!(expected_version, 4);
    }

    #[test]
    fn a_global_mail_needs_an_end() {
        let full = [
            "open-shen-cli",
            "--token",
            "t",
            "mail",
            "global",
            "send",
            "Hi",
            "Body",
        ];
        assert!(Cli::try_parse_from(full).is_err());

        let args = [
            "mail",
            "global",
            "send",
            "Hi",
            "Body",
            "--item",
            "201:300",
            "--end",
            "2027-01-01T00:00:00Z",
        ];
        let Command::Mail(MailCommand::Global(GlobalMailCommand::Send {
            items,
            begin,
            created_before,
            ..
        })) = parse(&args).command
        else {
            panic!("not a global mail");
        };
        assert_eq!(items.len(), 1);
        assert_eq!((begin, created_before), (None, None));
    }

    #[test]
    fn a_calendar_remove_names_its_kind() {
        let args = ["activity", "calendar", "remove", "battle-pass", "12"];
        let Command::Activity(ActivityCommand::Calendar(CalendarCommand::Remove { kind, id })) =
            parse(&args).command
        else {
            panic!("not a calendar remove");
        };
        assert_eq!((kind, id), (CalendarKind::BattlePass, 12));
    }

    #[test]
    fn a_banner_disable_takes_its_schedule_and_banner() {
        let args = ["activity", "calendar", "disable-banner", "893", "22"];
        let Command::Activity(ActivityCommand::Calendar(CalendarCommand::DisableBanner {
            schedule_id,
            banner_id,
        })) = parse(&args).command
        else {
            panic!("not a banner disable");
        };
        assert_eq!((schedule_id, banner_id), (893, 22));
    }

    #[test]
    fn a_banner_enable_takes_an_optional_end() {
        let enable_end = |args: &[&str]| match parse(args).command {
            Command::Activity(ActivityCommand::Calendar(CalendarCommand::EnableBanner {
                schedule_id: 803,
                banner_id: 16,
                end,
            })) => end,
            _ => panic!("not a banner enable of 803 and 16"),
        };

        let open_ended = enable_end(&["activity", "calendar", "enable-banner", "803", "16"]);
        let until = enable_end(&[
            "activity",
            "calendar",
            "enable-banner",
            "803",
            "16",
            "--end",
            "2027-01-01T00:00:00Z",
        ]);

        assert_eq!(open_ended, None);
        assert_eq!(
            until.map(OffsetDateTime::unix_timestamp),
            Some(1_798_761_600)
        );
    }

    #[test]
    fn a_dead_list_asks_for_a_full_page_and_takes_a_cursor() {
        let list = |args: &[&str]| match parse(args).command {
            Command::OfflineOp(OfflineOpCommand::Dead(DeadCommand::List {
                limit,
                after_uid,
                after_seq,
                ..
            })) => (limit, after_uid, after_seq),
            other => panic!("not a dead list: {other:?}"),
        };
        let cursor = [
            "offline-op",
            "dead",
            "list",
            "--after-uid",
            "7",
            "--after-seq",
            "4",
        ];
        let over = [
            "open-shen-cli",
            "--token",
            "t",
            "offline-op",
            "dead",
            "list",
        ];
        let half = ["--after-uid", "7"];

        assert_eq!(list(&["offline-op", "dead", "list"]), (100, None, None));
        assert_eq!(list(&cursor), (100, Some(7), Some(4)));
        assert!(Cli::try_parse_from(over.iter().chain(&["--limit", "101"])).is_err());
        assert!(Cli::try_parse_from(over.iter().chain(&half)).is_err());
    }

    #[test]
    fn find_takes_exactly_one_key_and_a_limit_beside_it() {
        let find = |args: &[&str]| {
            let full = ["open-shen-cli", "--token", "t", "player", "find"];
            Cli::try_parse_from(full.iter().chain(args))
        };

        let Ok(Cli {
            command: Command::Player(PlayerCommand::Find(found)),
            ..
        }) = find(&["--nickname", "second2", "--limit", "5"])
        else {
            panic!("a nickname with a limit does not parse");
        };
        assert_eq!(found.key.nickname.as_deref(), Some("second2"));
        assert_eq!(found.limit, 5);

        assert!(find(&["--limit", "5"]).is_err());
        assert!(find(&[]).is_err());
        assert!(find(&["--uid", "1", "--nickname", "second2"]).is_err());
    }
}
