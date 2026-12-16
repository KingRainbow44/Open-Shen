//! Admin operations: who asked, the request, its outcome, and the router that sends it.

mod audit;
mod clock;
mod nodes;
mod plugins;
mod router;

use std::fmt;

use open_shen_commands::{Reply, Status, Style, Text, render};
use open_shen_i18n::Locale;
use open_shen_protobuf::Message;
use open_shen_types::{PermissionError, PermissionNode, PermissionSet, Retcode, Uid};

pub use crate::proto::{
    AdminCommandReq, AdminCommandRsp, AdminErrorCode, AdminOp, AnnounceOp, CallerInfo, ClockOp,
    CommandStatus, CommandSuggestion, CustomOp, ExportedBlock, ExportedPlayer, GodmodeOp,
    GrantArtifactOp, GrantItemsOp, GrantProductOp, HealOp, KickOp, OnlineCountOp, ProductKind,
    QuestAction, QuestContentList, QuestOp, QuestReportOp, QuestStepState, RunCommandReq,
    RunCommandRsp, SendMailOp, ServerAnnounce, SetPropOp, SpawnKind, SpawnOp, StyledLine,
    SuggestCommandReq, SuggestCommandRsp, TeleportOp, TeleportToPlayerOp, UnlockMapCategory,
    UnlockMapOp, WorldMembersOp, admin_op, caller_info, clock_op,
};
pub use audit::audit_outcome;
pub use nodes::{AdminNode, check_grant, flag_node, op_node, required_nodes};
pub use plugins::{ADMIN_SENDER, ServerPlugins, plugin_op_name};
pub use router::{AdminRouter, RUN_TIMEOUT, op_name, text_mail};

use crate::address::identity::{Region, ServerId};
use crate::proto::{ProtoClearRemapsReq, ProtoLoadSchemaReq, ProtoRemapReq};

/// Who asked, with `Display` as the audit form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Caller {
    Player(Uid),
    Console {
        server: ServerId,
    },
    Token(String),
    /// A server plugin, by its id.
    Plugin(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct AdminRequest {
    pub caller: Caller,
    /// `None`: the router's own region.
    pub region: Option<Region>,
    pub target: Option<Uid>,
    /// `QuestReport`'s game. `None`: the lowest live one.
    pub server: Option<ServerId>,
    pub op: AdminOp,
    /// Set when the op came from a command line, which its audit row then carries.
    pub line: Option<CommandLine>,
    /// The caller's `Lang` suffix such as `EN` or a tag such as `ja-JP`, for names and replies.
    pub language: Option<String>,
    /// The caller's set, which the target game checks the op against again. `None`: not sent.
    pub grants: Option<PermissionSet>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandLine {
    pub typed: String,
    /// With ids for names and the target written in: `give @100000001 202 10`.
    pub canonical: String,
}

/// Styled lines past this many encoded bytes stay home, well under the broker's payload limit.
const MAX_STYLED_BYTES: usize = 1024 * 1024;

#[derive(Debug, PartialEq)]
pub struct AdminOutcome {
    pub status: Status,
    /// `render::plain`, with `Error: ` and carets, as readers older than `styled` print it.
    pub lines: Vec<String>,
    /// The reply's own lines, empty when all plain or past `MAX_STYLED_BYTES`.
    pub styled: Vec<StyledLine>,
}

impl AdminOutcome {
    pub fn from_reply(reply: &Reply) -> Self {
        Self {
            status: reply.status,
            lines: render::plain(reply),
            styled: styled_lines(&reply.lines),
        }
    }

    pub fn reply(&self) -> Reply {
        Reply {
            status: self.status,
            lines: self.texts(),
            breaks: Vec::new(),
        }
    }

    /// The styled lines, else the plain ones without the `Error: ` the status already says.
    pub fn texts(&self) -> Vec<Text> {
        if !self.styled.is_empty() {
            return self.styled.iter().map(Text::from).collect();
        }

        let unprefixed = |(index, line): (usize, &String)| match (self.status, index) {
            (Status::Error, 0) => Text::from(line.strip_prefix("Error: ").unwrap_or(line)),
            _ => Text::from(line.as_str()),
        };

        self.lines.iter().enumerate().map(unprefixed).collect()
    }
}

/// `lines` for the wire, or none when every span is plain or they would encode too big.
pub fn styled_lines(lines: &[Text]) -> Vec<StyledLine> {
    let styled = lines
        .iter()
        .flat_map(Text::spans)
        .any(|span| span.style != Style::Plain);
    if !styled {
        return Vec::new();
    }

    let lines: Vec<StyledLine> = lines.iter().map(StyledLine::from).collect();
    let size: usize = lines.iter().map(Message::encoded_len).sum();

    match size <= MAX_STYLED_BYTES {
        true => lines,
        false => Vec::new(),
    }
}

/// The standing calls besides a ban, on an account (sdk) or a uid (the region's dbgate).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StandingChange {
    Unban,
    Delete,
    Reactivate,
}

/// One protocol request, sent to every gate of a region.
#[derive(Clone, Debug, PartialEq)]
pub enum ProtoOp {
    Remap(ProtoRemapReq),
    ClearRemaps(ProtoClearRemapsReq),
    LoadSchema(ProtoLoadSchemaReq),
}

#[derive(Debug, PartialEq, Eq)]
pub enum AdminError {
    /// The node the request needs.
    PermissionDenied(String),
    PlayerOffline(Uid),
    /// `player 100000002`, `account 7`.
    NotFound(String),
    /// A full sentence, already in the caller's locale where the sender knew it.
    BadArgument(String),
    Rejected(Retcode),
    /// A full sentence, since only the sender knows which game lacked the command.
    UnknownCommand(String),
    NotHere,
    WrongServer,
    /// `gate`, `node or dbgate`.
    Unavailable(String),
    /// `node`, `command`.
    Timeout(String),
    Internal(String),
}

/// The en-US message, as the logs print it.
impl fmt::Display for AdminError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message(Locale::EnUs))
    }
}

impl std::error::Error for AdminError {}

impl fmt::Display for Caller {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Player(uid) => write!(f, "player {uid}"),
            Self::Console { server } => write!(f, "console {}", server.get()),
            Self::Token(name) => write!(f, "token {name}"),
            Self::Plugin(id) => write!(f, "plugin:{id}"),
        }
    }
}

impl AdminError {
    /// A set the operator typed: what is wrong with it, then what to write.
    pub fn typed_set(error: &PermissionError) -> Self {
        let fix = match error {
            PermissionError::BadNode(node) if node.is_empty() => "Remove the extra comma.",
            PermissionError::BadNode(_) => {
                "Write lowercase words joined by dots, such as command.give, with an optional - \
                 in front and an optional .* at the end."
            }
            PermissionError::NodeTooLong(_) => "Shorten it.",
            PermissionError::TooManyNodes(_) => "Cover several with a wildcard such as command.*.",
        };

        Self::BadArgument(format!("{} {fix}", set_problem(error)))
    }

    /// A set the frontend sent for the caller, who typed none of it.
    pub fn caller_set(error: &PermissionError) -> Self {
        Self::BadArgument(format!(
            "The permission set sent with your request does not parse, so nothing ran. {}",
            set_problem(error)
        ))
    }
}

/// What is wrong with a set, as one sentence that suits any reader.
fn set_problem(error: &PermissionError) -> String {
    match error {
        PermissionError::BadNode(node) if node.is_empty() => {
            "The set holds an empty permission node.".to_owned()
        }
        PermissionError::BadNode(node) => format!("\"{node}\" is not a valid permission node."),
        PermissionError::NodeTooLong(node) => {
            let start: String = node.chars().take(PermissionNode::MAX_LEN).collect();
            format!(
                "The permission node starting \"{start}\" is {} bytes long, more than the {} \
                 allowed.",
                node.len(),
                PermissionNode::MAX_LEN
            )
        }
        PermissionError::TooManyNodes(count) => format!(
            "The set holds {count} permission nodes, more than the {} allowed.",
            PermissionSet::MAX_NODES
        ),
    }
}

impl From<&Caller> for CallerInfo {
    fn from(caller: &Caller) -> Self {
        let who = match caller {
            Caller::Player(uid) => caller_info::Who::PlayerUid(uid.0),
            Caller::Console { server } => caller_info::Who::ConsoleServerId(server.get()),
            Caller::Token(name) => caller_info::Who::TokenName(name.clone()),
            Caller::Plugin(id) => caller_info::Who::PluginId(id.clone()),
        };
        Self { who: Some(who), ..Self::default() }
    }
}

impl TryFrom<&CallerInfo> for Caller {
    type Error = AdminError;

    fn try_from(info: &CallerInfo) -> Result<Self, Self::Error> {
        let unset = || AdminError::BadArgument("the caller is unset".to_owned());
        match info.who.as_ref().ok_or_else(unset)? {
            caller_info::Who::PlayerUid(uid) => Ok(Self::Player(Uid(*uid))),
            caller_info::Who::ConsoleServerId(id) => {
                let server = ServerId::new(*id).ok_or_else(unset)?;
                Ok(Self::Console { server })
            }
            caller_info::Who::TokenName(name) => Ok(Self::Token(name.clone())),
            caller_info::Who::PluginId(id) => Ok(Self::Plugin(id.clone())),
        }
    }
}

impl AdminError {
    pub fn code(&self) -> AdminErrorCode {
        match self {
            Self::PermissionDenied(_) => AdminErrorCode::PERMISSION_DENIED,
            Self::PlayerOffline(_) => AdminErrorCode::PLAYER_OFFLINE,
            Self::BadArgument(_) => AdminErrorCode::BAD_ARGUMENT,
            Self::Rejected(_) => AdminErrorCode::REJECTED,
            Self::UnknownCommand(_) => AdminErrorCode::UNKNOWN_COMMAND,
            Self::NotHere => AdminErrorCode::NOT_HERE,
            Self::WrongServer => AdminErrorCode::WRONG_SERVER,
            Self::NotFound(_) => AdminErrorCode::NOT_FOUND,
            Self::Unavailable(_) => AdminErrorCode::UNAVAILABLE,
            Self::Timeout(_) => AdminErrorCode::TIMEOUT,
            Self::Internal(_) => AdminErrorCode::NONE,
        }
    }

    /// What a game answers on `admin.command`.
    ///
    /// `message` carries the error's own text.
    pub fn to_command_rsp(&self) -> AdminCommandRsp {
        AdminCommandRsp {
            retcode: Retcode::FAIL.0,
            error: self.code(),
            game_retcode: self.game_retcode(),
            message: self.payload(),
            ..AdminCommandRsp::default()
        }
    }

    pub fn to_run_rsp(&self) -> RunCommandRsp {
        RunCommandRsp {
            retcode: Retcode::FAIL.0,
            error: self.code(),
            message: self.payload(),
            game_retcode: self.game_retcode(),
            ..RunCommandRsp::default()
        }
    }

    pub(crate) fn from_run_rsp(uid: Uid, rsp: RunCommandRsp) -> Result<AdminOutcome, Self> {
        let command = AdminCommandRsp {
            retcode: rsp.retcode,
            error: rsp.error,
            game_retcode: rsp.game_retcode,
            message: rsp.message,
            ..AdminCommandRsp::default()
        };
        Self::from_command_rsp(uid, command)?;

        Ok(AdminOutcome {
            status: rsp.status.into(),
            lines: rsp.output,
            styled: rsp.styled,
        })
    }

    fn game_retcode(&self) -> i32 {
        match self {
            Self::Rejected(retcode) => retcode.0,
            Self::PlayerOffline(uid) => uid.0.cast_signed(),
            _ => 0,
        }
    }

    /// The game's answer for `uid`.
    ///
    /// A failure without a code is `Internal`.
    pub(crate) fn from_command_rsp(uid: Uid, rsp: AdminCommandRsp) -> Result<AdminOutcome, Self> {
        if Retcode(rsp.retcode).is_success() && rsp.error == AdminErrorCode::NONE {
            return Ok(AdminOutcome {
                status: rsp.status.into(),
                lines: rsp.output,
                styled: rsp.styled,
            });
        }
        let error = match rsp.error {
            AdminErrorCode::NOT_HERE => Self::NotHere,
            AdminErrorCode::REJECTED => Self::Rejected(Retcode(rsp.game_retcode)),
            AdminErrorCode::UNKNOWN_COMMAND => Self::UnknownCommand(rsp.message),
            AdminErrorCode::WRONG_SERVER => Self::WrongServer,
            AdminErrorCode::BAD_ARGUMENT => Self::BadArgument(rsp.message),
            AdminErrorCode::PERMISSION_DENIED => Self::PermissionDenied(rsp.message),
            AdminErrorCode::PLAYER_OFFLINE => match rsp.game_retcode {
                0 => Self::PlayerOffline(uid),
                named => Self::PlayerOffline(Uid(named.cast_unsigned())),
            },
            AdminErrorCode::NOT_FOUND => Self::NotFound(rsp.message),
            AdminErrorCode::UNAVAILABLE => Self::Unavailable(rsp.message),
            AdminErrorCode::TIMEOUT => Self::Timeout(rsp.message),
            _ => Self::Internal(rsp.message),
        };

        Err(error)
    }

    /// What the caller reads, in `locale`.
    pub fn message(&self, locale: Locale) -> String {
        let said = |id, name, value: String| locale.format(id, &[(name, value.into())]);
        match self {
            Self::BadArgument(text) | Self::UnknownCommand(text) => text.clone(),
            Self::PermissionDenied(node) => {
                said("transport-admin-permission-denied", "node", node.clone())
            }
            Self::PlayerOffline(uid) => {
                said("transport-admin-player-offline", "uid", uid.to_string())
            }
            Self::NotFound(what) => said("transport-admin-not-found", "what", what.clone()),
            Self::Rejected(retcode) => {
                said("transport-admin-rejected", "retcode", retcode.to_string())
            }
            Self::NotHere => locale.text("transport-admin-not-here"),
            Self::WrongServer => locale.text("transport-admin-wrong-server"),
            Self::Unavailable(what) => said("transport-admin-unavailable", "what", what.clone()),
            Self::Timeout(what) => said("transport-admin-timeout", "what", what.clone()),
            Self::Internal(what) => said("transport-admin-internal", "what", what.clone()),
        }
    }

    /// The variant's payload where it has one, so the receiver rebuilds the same error.
    fn payload(&self) -> String {
        match self {
            Self::PermissionDenied(text)
            | Self::BadArgument(text)
            | Self::UnknownCommand(text)
            | Self::NotFound(text)
            | Self::Unavailable(text)
            | Self::Timeout(text)
            | Self::Internal(text) => text.clone(),
            other => other.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use open_shen_commands::Text;

    use super::*;

    const UID: Uid = Uid(100_000_001);

    #[test]
    fn every_error_reads_from_the_locale_files_and_displays_in_en_us() {
        let errors = [
            AdminError::PermissionDenied("command.give".to_owned()),
            AdminError::PlayerOffline(UID),
            AdminError::NotFound("account 7".to_owned()),
            AdminError::Rejected(Retcode::FAIL),
            AdminError::NotHere,
            AdminError::WrongServer,
            AdminError::Unavailable("gate".to_owned()),
            AdminError::Timeout("node".to_owned()),
            AdminError::Internal("no reply".to_owned()),
        ];

        for error in &errors {
            assert_eq!(error.to_string(), error.message(Locale::EnUs));
            for locale in Locale::ALL {
                let message = error.message(locale);
                assert!(
                    !message.starts_with("transport-admin"),
                    "{locale:?}: {message}"
                );
            }
        }
        assert_eq!(
            errors[1].to_string(),
            "Player 100000001 is offline. This command needs an online player."
        );
        assert_eq!(
            errors[3].to_string(),
            "The game refused it (retcode -1, RET_FAIL)."
        );
    }

    #[test]
    fn an_unreadable_typed_set_names_the_bad_node_and_what_to_write() {
        let typed = |text| {
            let error = PermissionSet::parse(text).unwrap_err();
            AdminError::typed_set(&error).to_string()
        };
        let long = "a".repeat(70);

        assert_eq!(
            typed("command.give,Give"),
            "\"Give\" is not a valid permission node. Write lowercase words joined by dots, such \
             as command.give, with an optional - in front and an optional .* at the end."
        );
        assert_eq!(
            typed("command.give,"),
            "The set holds an empty permission node. Remove the extra comma."
        );
        assert_eq!(
            typed(&long),
            format!(
                "The permission node starting \"{}\" is 70 bytes long, more than the 64 allowed. \
                 Shorten it.",
                "a".repeat(64)
            )
        );
    }

    #[test]
    fn an_unreadable_caller_set_asks_nothing_of_the_caller() {
        let error = PermissionSet::parse("Give").unwrap_err();

        assert_eq!(
            AdminError::caller_set(&error).to_string(),
            "The permission set sent with your request does not parse, so nothing ran. \"Give\" \
             is not a valid permission node."
        );
    }

    #[test]
    fn a_caller_round_trips_through_caller_info() {
        let callers = [
            Caller::Player(UID),
            Caller::Console { server: ServerId::new(3).unwrap() },
            Caller::Token("ops".to_owned()),
            Caller::Plugin("item_gift".to_owned()),
        ];
        for caller in callers {
            assert_eq!(Caller::try_from(&CallerInfo::from(&caller)), Ok(caller));
        }
    }

    #[test]
    fn an_unset_caller_is_a_bad_argument() {
        let unset = CallerInfo::default();
        let console_zero = CallerInfo {
            who: Some(caller_info::Who::ConsoleServerId(0)),
            ..CallerInfo::default()
        };

        for info in [unset, console_zero] {
            assert!(matches!(
                Caller::try_from(&info),
                Err(AdminError::BadArgument(_))
            ));
        }
    }

    #[test]
    fn the_caller_displays_in_its_audit_form() {
        let console = Caller::Console { server: ServerId::new(1).unwrap() };
        assert_eq!(Caller::Player(UID).to_string(), "player 100000001");
        assert_eq!(console.to_string(), "console 1");
        assert_eq!(Caller::Token("ops".to_owned()).to_string(), "token ops");
        let plugin = Caller::Plugin("item_gift".to_owned());
        assert_eq!(plugin.to_string(), "plugin:item_gift");
    }

    #[test]
    fn a_refusal_names_its_retcode_where_it_is_known() {
        let known = AdminError::Rejected(Retcode::FAIL).to_string();
        let unknown = AdminError::Rejected(Retcode(987_654)).to_string();

        assert_eq!(known, "The game refused it (retcode -1, RET_FAIL).");
        assert_eq!(unknown, "The game refused it (retcode 987654).");
    }

    #[test]
    fn every_error_reads_as_a_sentence() {
        let errors = [
            AdminError::PermissionDenied("command.give".to_owned()),
            AdminError::PlayerOffline(UID),
            AdminError::NotFound("player 100000002".to_owned()),
            AdminError::BadArgument("The count must be from 1 to 50.".to_owned()),
            AdminError::Rejected(Retcode::FAIL),
            AdminError::UnknownCommand("No game runs a command called rain.".to_owned()),
            AdminError::NotHere,
            AdminError::WrongServer,
            AdminError::Unavailable("node".to_owned()),
            AdminError::Timeout("command".to_owned()),
            AdminError::Internal("world gone".to_owned()),
        ];

        for error in errors {
            let text = error.to_string();
            let first = text.chars().next().unwrap();
            assert!(first.is_uppercase() && text.ends_with('.'), "{text}");
        }
        assert_eq!(
            AdminError::PermissionDenied("command.give".to_owned()).to_string(),
            "You do not have the permission command.give, which this request needs."
        );
        assert_eq!(
            AdminError::NotFound("player 100000002".to_owned()).to_string(),
            "There is no player 100000002."
        );
    }

    #[test]
    fn a_game_error_round_trips_through_the_command_reply() {
        let errors = [
            AdminError::NotHere,
            AdminError::Rejected(Retcode(-1)),
            AdminError::UnknownCommand("rain is not registered on game 2".to_owned()),
            AdminError::WrongServer,
            AdminError::BadArgument("spawn failed".to_owned()),
            AdminError::PermissionDenied("command.give".to_owned()),
            AdminError::PlayerOffline(UID),
            AdminError::NotFound("account 7".to_owned()),
            AdminError::Unavailable("multi".to_owned()),
            AdminError::Timeout("node".to_owned()),
            AdminError::Internal("world gone".to_owned()),
        ];
        for error in errors {
            let rsp = error.to_command_rsp();
            assert_eq!(AdminError::from_command_rsp(UID, rsp), Err(error));
        }
    }

    #[test]
    fn a_game_error_round_trips_through_the_run_reply() {
        let errors = [
            AdminError::Rejected(Retcode(-1)),
            AdminError::UnknownCommand("rain".to_owned()),
            AdminError::PermissionDenied("command.give".to_owned()),
            AdminError::PlayerOffline(UID),
            AdminError::NotFound("player 100000002".to_owned()),
            AdminError::Unavailable("multi".to_owned()),
            AdminError::Timeout("the command".to_owned()),
        ];
        for error in errors {
            let rsp = error.to_run_rsp();
            assert_eq!(AdminError::from_run_rsp(UID, rsp), Err(error));
        }
    }

    #[test]
    fn a_run_reply_keeps_the_styles_of_its_lines() {
        let styled = vec![StyledLine::from(&Text::new().success("Gave 1 Mora."))];
        let rsp = RunCommandRsp {
            output: vec!["Gave 1 Mora.".to_owned()],
            styled: styled.clone(),
            ..RunCommandRsp::default()
        };

        let outcome = AdminError::from_run_rsp(UID, rsp).unwrap();

        assert_eq!(outcome.lines, ["Gave 1 Mora."]);
        assert_eq!(outcome.styled, styled);
    }

    #[test]
    fn a_run_reply_keeps_the_status_the_game_sent_and_an_older_game_reads_as_success() {
        let rsp = |status| RunCommandRsp {
            output: vec!["Error: No snow is falling.".to_owned()],
            status,
            ..RunCommandRsp::default()
        };

        let newer = AdminError::from_run_rsp(UID, rsp(CommandStatus::ERROR)).unwrap();
        let older = AdminError::from_run_rsp(UID, rsp(CommandStatus::default())).unwrap();

        assert_eq!(newer.reply(), Reply::error("No snow is falling."));
        assert_eq!(older.reply(), Reply::success("Error: No snow is falling."));
    }

    #[test]
    fn an_outcome_keeps_the_plain_form_with_carets_and_sends_styles_only_when_styled() {
        let bad = Text::new().muted("give @s mora ").error("ten");
        let refused = Reply::error("Expected a whole number.").line(bad);

        let outcome = AdminOutcome::from_reply(&refused);
        let plain = AdminOutcome::from_reply(&Reply::info("Pack 7.2.0 holds 2 quests."));

        assert_eq!(
            outcome.lines,
            [
                "Error: Expected a whole number.",
                "give @s mora ten",
                "             ^^^"
            ]
        );
        assert_eq!(outcome.reply(), refused);
        assert!(plain.styled.is_empty());
        assert_eq!(plain.reply(), Reply::info("Pack 7.2.0 holds 2 quests."));
    }

    #[test]
    fn styled_lines_past_the_cap_are_left_out() {
        let line = Text::new().value("x".repeat(1024));

        let fits = styled_lines(&vec![line.clone(); 1000]);
        let huge = styled_lines(&vec![line; 1100]);

        assert_eq!(fits.len(), 1000);
        assert!(huge.is_empty());
    }

    #[test]
    fn an_untargeted_run_keeps_the_offline_uid_the_game_named() {
        let offline = AdminError::PlayerOffline(Uid(u32::MAX));

        let rsp = offline.to_run_rsp();

        assert_eq!(AdminError::from_run_rsp(Uid(0), rsp), Err(offline));
    }

    #[test]
    fn a_successful_reply_is_its_output() {
        let rsp = AdminCommandRsp {
            output: vec!["gave 1000 x 202 to 100000001".to_owned()],
            ..AdminCommandRsp::default()
        };
        let outcome = AdminError::from_command_rsp(UID, rsp).unwrap();

        assert_eq!(
            outcome.reply(),
            Reply::success("gave 1000 x 202 to 100000001")
        );
    }

    #[test]
    fn a_successful_reply_keeps_the_status_the_game_sent() {
        let rsp = AdminCommandRsp {
            output: vec!["Snow is already falling.".to_owned()],
            status: CommandStatus::WARNING,
            ..AdminCommandRsp::default()
        };

        let outcome = AdminError::from_command_rsp(UID, rsp).unwrap();

        assert_eq!(outcome.reply(), Reply::warning("Snow is already falling."));
    }

    #[test]
    fn a_successful_reply_keeps_the_styles_the_game_sent() {
        let gave = Text::new().plain("Gave ").value(1).plain(" Mora.");
        let rsp = AdminCommandRsp {
            output: vec![gave.to_plain()],
            styled: vec![StyledLine::from(&gave)],
            ..AdminCommandRsp::default()
        };

        let outcome = AdminError::from_command_rsp(UID, rsp).unwrap();

        assert_eq!(outcome.texts(), [gave]);
    }
}
