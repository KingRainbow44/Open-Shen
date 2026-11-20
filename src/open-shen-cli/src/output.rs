use open_shen_admin_api::v1;
use tonic::Code;

use crate::args::Output;

/// What one call answered, printed as text lines or as the reply message in JSON.
#[derive(Debug)]
pub enum Reply {
    Account(v1::AccountReply),
    Players(v1::FindPlayersReply),
    Status(v1::PlayerStatusReply),
    Op(v1::OpReply),
    Servers(v1::ListServersReply),
}

/// Usage errors are clap's own exit 2.
pub const USAGE: u8 = 2;

/// 1 a server error, 3 not allowed, 4 not reached.
pub fn exit_code(code: Code) -> u8 {
    match code {
        Code::Ok => 0,
        Code::Unauthenticated | Code::PermissionDenied => 3,
        Code::Unavailable | Code::DeadlineExceeded => 4,
        _ => 1,
    }
}

impl Reply {
    pub fn render(&self, output: Output) -> String {
        match output {
            Output::Json => self.json(),
            Output::Text => self.lines().join("\n"),
        }
    }

    fn json(&self) -> String {
        let json = match self {
            Self::Account(reply) => serde_json::to_string_pretty(reply),
            Self::Players(reply) => serde_json::to_string_pretty(reply),
            Self::Status(reply) => serde_json::to_string_pretty(reply),
            Self::Op(reply) => serde_json::to_string_pretty(reply),
            Self::Servers(reply) => serde_json::to_string_pretty(reply),
        };

        json.expect("generated messages always serialize")
    }

    fn lines(&self) -> Vec<String> {
        match self {
            Self::Account(reply) => reply.account.iter().map(account_line).collect(),
            Self::Players(reply) => reply.players.iter().map(player_line).collect(),
            Self::Status(reply) => reply.players.iter().map(presence_line).collect(),
            Self::Op(reply) => reply.output.clone(),
            Self::Servers(reply) => reply.servers.iter().map(server_line).collect(),
        }
    }
}

fn account_line(account: &v1::Account) -> String {
    let v1::Account {
        account_id,
        username,
        permissions,
        banned_until_ms,
        deleted_at_ms,
        ..
    } = account;
    format!(
        "{account_id}  {username}  [{permissions}]  banned until {banned_until_ms}  \
         deleted at {deleted_at_ms}"
    )
}

fn player_line(row: &v1::PlayerRow) -> String {
    let v1::PlayerRow {
        uid,
        nickname,
        level,
        data_version,
        ..
    } = row;
    format!("{uid}  {nickname}  {level}  {data_version}")
}

fn presence_line(presence: &v1::PlayerPresence) -> String {
    let state = match presence.state() {
        v1::PresenceState::Online => "online",
        v1::PresenceState::SaveWait => "saving",
        v1::PresenceState::Offline => "offline",
        v1::PresenceState::Unspecified => "logging in",
    };
    let v1::PlayerPresence {
        uid,
        game_id,
        gate_id,
        ..
    } = presence;
    format!("{uid}  {state}  game {game_id}  gate {gate_id}")
}

fn server_line(server: &v1::Server) -> String {
    let v1::Server {
        kind,
        id,
        load,
        max_load,
        state,
    } = server;
    format!("{kind} {id}  {state}  load {load}/{max_load}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn op(lines: &[&str]) -> Reply {
        Reply::Op(v1::OpReply {
            output: lines.iter().map(|line| (*line).to_owned()).collect(),
        })
    }

    #[test]
    fn json_output_is_the_reply_message() {
        let reply = Reply::Players(v1::FindPlayersReply {
            players: vec![v1::PlayerRow {
                uid: 100_000_001,
                nickname: "Traveler".to_owned(),
                level: 60,
                data_version: 4,
                ..v1::PlayerRow::default()
            }],
        });

        let json: serde_json::Value = serde_json::from_str(&reply.render(Output::Json)).unwrap();

        assert_eq!(json["players"][0]["uid"], 100_000_001);
        assert_eq!(json["players"][0]["nickname"], "Traveler");
        assert_eq!(json["players"][0]["data_version"], 4);
    }

    #[test]
    fn text_output_is_one_line_per_result() {
        let reply = Reply::Players(v1::FindPlayersReply {
            players: vec![v1::PlayerRow {
                uid: 100_000_001,
                nickname: "Traveler".to_owned(),
                level: 60,
                data_version: 4,
                ..v1::PlayerRow::default()
            }],
        });

        assert_eq!(reply.render(Output::Text), "100000001  Traveler  60  4");
        assert_eq!(op(&["gave", "done"]).render(Output::Text), "gave\ndone");
    }

    #[test]
    fn exit_codes_follow_the_status_table() {
        let cases = [
            (Code::Ok, 0),
            (Code::InvalidArgument, 1),
            (Code::NotFound, 1),
            (Code::FailedPrecondition, 1),
            (Code::Internal, 1),
            (Code::Unauthenticated, 3),
            (Code::PermissionDenied, 3),
            (Code::Unavailable, 4),
            (Code::DeadlineExceeded, 4),
        ];
        for (code, exit) in cases {
            assert_eq!(exit_code(code), exit, "{code:?}");
        }
    }
}
