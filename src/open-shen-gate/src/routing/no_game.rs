//! The wait for a live game server at login, and the dialog the client shows without one.

use std::time::Duration;

use open_shen_i18n::Locale;
use open_shen_proto::game::{LanguageType, StopServerInfo};
use open_shen_transport::catalogue::node;
use open_shen_transport::proto::{ListServersReq, ServerInfo, ServerStatus};
use open_shen_transport::{Context, ServiceKind};
use open_shen_types::{Retcode, UnixMillis};
use tokio::time::{sleep, timeout};
use tracing::warn;

use crate::routing::RoutingDeps;
use crate::routing::refuse::Refusal;
use crate::routing::token::broker_failed;
use crate::throttle::Throttle;

/// The pause before node is asked for a game again.
pub(super) const RETRY_INTERVAL: Duration = Duration::from_secs(1);

/// How long a token request waits for a game before the client gets the dialog.
const TOKEN_WAIT: Duration = Duration::from_secs(5);

/// The client's dialog always prints an end time, so we give it a guess.
const EXPECTED_START: Duration = Duration::from_secs(5 * 60);

/// Waits a few seconds for node to list a live game, else refuses the token request.
///
/// Refused any later, the client is already on its loading screen.
pub(super) async fn wait_for_game(
    deps: &RoutingDeps,
    context: &Context,
    locale: Locale,
) -> Result<(), Refusal> {
    static REFUSED: Throttle = Throttle::new();
    let until_live = async {
        while !game_listed(deps, context).await {
            sleep(RETRY_INTERVAL).await;
        }
    };

    timeout(TOKEN_WAIT, until_live).await.map_err(|_| {
        if let Some(count) = REFUSED.hit() {
            warn!("no live game server, login refused with STOP_SERVER ({count} so far)");
        }
        refusal(locale, UnixMillis::now())
    })
}

/// An unreachable node lists nothing: it could not grant the login either.
async fn game_listed(deps: &RoutingDeps, context: &Context) -> bool {
    static FAILED: Throttle = Throttle::new();
    let request = ListServersReq {
        kind: ServiceKind::Game as u32,
        ..ListServersReq::default()
    };

    let route = deps.broker.route(&node::SERVER_LIST);
    match deps.broker.request(&route, &request, context).await {
        Ok(listed) => any_live_game(&listed.servers),
        Err(error) => {
            broker_failed(&FAILED, &error);
            false
        }
    }
}

/// Can one of these servers take a login?
///
/// A full game counts, as a player it still holds may come back.
fn any_live_game(servers: &[ServerInfo]) -> bool {
    servers.iter().any(|server| {
        server.kind == ServiceKind::Game as u32 && server.status == ServerStatus::LIVE
    })
}

/// `STOP_SERVER`, whose dialog leads back to the login screen.
pub(super) fn refusal(locale: Locale, now: UnixMillis) -> Refusal {
    let unix_secs = |at: UnixMillis| u32::try_from(at.as_secs()).unwrap_or(u32::MAX);
    let stop = StopServerInfo {
        stop_begin_time: unix_secs(now),
        stop_end_time: unix_secs(now.saturating_add(EXPECTED_START)),
        content_msg: locale.text("gate-no-game-content"),
        ..StopServerInfo::default()
    };

    Refusal {
        msg: locale.text("gate-no-game-title"),
        stop_server: Some(stop),
        ..Retcode::STOP_SERVER.into()
    }
}

/// The locale for a client's `lang`, en-US for one we don't know.
pub(super) fn locale(lang: u32) -> Locale {
    match LanguageType(i32::try_from(lang).unwrap_or_default()) {
        LanguageType::SC => Locale::ZhCn,
        LanguageType::TC => Locale::ZhTw,
        LanguageType::FR => Locale::FrFr,
        LanguageType::DE => Locale::DeDe,
        LanguageType::ES => Locale::EsEs,
        LanguageType::PT => Locale::PtPt,
        LanguageType::RU => Locale::RuRu,
        LanguageType::JP => Locale::JaJp,
        LanguageType::KR => Locale::KoKr,
        LanguageType::TH => Locale::ThTh,
        LanguageType::VN => Locale::ViVn,
        LanguageType::ID => Locale::IdId,
        LanguageType::TR => Locale::TrTr,
        LanguageType::IT => Locale::ItIt,
        _ => Locale::EnUs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(kind: ServiceKind, status: ServerStatus) -> ServerInfo {
        ServerInfo {
            kind: kind as u32,
            server_id: 1,
            status,
            ..ServerInfo::default()
        }
    }

    #[test]
    fn only_a_live_game_server_can_take_a_login() {
        let live_game = server(ServiceKind::Game, ServerStatus::LIVE);
        let draining_game = server(ServiceKind::Game, ServerStatus::DRAINING);
        let live_gate = server(ServiceKind::Gate, ServerStatus::LIVE);

        assert!(!any_live_game(&[]));
        assert!(!any_live_game(&[draining_game.clone(), live_gate]));
        assert!(any_live_game(&[draining_game, live_game]));
    }

    #[test]
    fn a_full_game_still_takes_the_players_it_holds() {
        let full = ServerInfo {
            load: 10,
            max_load: 10,
            ..server(ServiceKind::Game, ServerStatus::LIVE)
        };

        assert!(any_live_game(&[full]));
    }

    #[test]
    fn the_refusal_fills_everything_the_clients_stop_dialog_reads() {
        let refused = refusal(Locale::EnUs, UnixMillis(1_794_960_000_000));

        assert_eq!(refused.retcode, Retcode::STOP_SERVER);
        assert_eq!(refused.msg, "The server is not ready");
        let stop = refused.stop_server.expect("the client reads it unchecked");
        assert_eq!(
            (stop.stop_begin_time, stop.stop_end_time),
            (1_794_960_000, 1_794_960_300)
        );
        assert!(stop.content_msg.contains("Try again"));
        assert!(stop.url.is_empty());
    }

    #[test]
    fn a_client_language_without_a_locale_reads_english() {
        assert_eq!(locale(LanguageType::JP.0 as u32), Locale::JaJp);
        assert_eq!(locale(LanguageType::SC.0 as u32), Locale::ZhCn);
        for unknown in [0, 99, u32::MAX] {
            assert_eq!(locale(unknown), Locale::EnUs);
        }
    }
}
