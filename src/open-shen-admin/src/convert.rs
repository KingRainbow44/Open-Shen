use open_shen_admin_api::v1;
use open_shen_common::proto::ItemCount;
use open_shen_transport::admin::{
    AdminError, AdminOp, AnnounceOp, GodmodeOp, GrantItemsOp, HealOp, KickOp, OnlineCountOp,
    QuestAction, QuestOp, SendMailOp, SetPropOp, SpawnKind, SpawnOp, TeleportOp, admin_op,
};
use open_shen_transport::proto::{
    AccountInfo, CreateAccountReq, FindPlayerReq, GetAccountReq, PlayerLocation, PlayerPresence,
    PlayerRowSummary, ServerInfo, SetPermissionsReq, find_player_req, get_account_req,
};
use open_shen_transport::{Region, ServerState, ServiceKind};

/// `""` is the admin server's own region.
pub fn region(name: &str) -> Result<Option<Region>, AdminError> {
    if name.is_empty() {
        return Ok(None);
    }
    let region = Region::new(name);

    region
        .map(Some)
        .map_err(|error| AdminError::BadArgument(format!("region {name:?}: {error}")))
}

/// The internal op of a `RunOp`; a request without an op is a bad argument.
pub fn run_op(request: &v1::RunOpRequest) -> Result<AdminOp, AdminError> {
    use v1::run_op_request::Op as Api;

    let Some(op) = &request.op else {
        return Err(AdminError::BadArgument(
            "the request names no op".to_owned(),
        ));
    };
    let op = match op {
        Api::Give(give) => admin_op::Op::GrantItems(GrantItemsOp {
            items: give.items.iter().map(item).collect(),
            ..GrantItemsOp::default()
        }),
        Api::Teleport(tp) => admin_op::Op::Teleport(TeleportOp {
            scene_id: tp.scene_id,
            x: tp.x,
            y: tp.y,
            z: tp.z,
            ..TeleportOp::default()
        }),
        Api::Spawn(spawn) => admin_op::Op::Spawn(spawn_op(spawn)?),
        Api::SetProp(prop) => admin_op::Op::SetProp(SetPropOp {
            prop: prop.prop.clone(),
            value: prop.value,
            ..SetPropOp::default()
        }),
        Api::Quest(quest) => admin_op::Op::Quest(quest_op(quest)?),
        Api::Heal(_) => admin_op::Op::Heal(HealOp::default()),
        Api::Kick(_) => admin_op::Op::Kick(KickOp::default()),
        Api::OnlineCount(_) => admin_op::Op::OnlineCount(OnlineCountOp::default()),
        Api::Announce(announce) => admin_op::Op::Announce(AnnounceOp {
            text: announce.text.clone(),
            seconds: announce.seconds,
            ..AnnounceOp::default()
        }),
        Api::SendMail(mail) => admin_op::Op::SendMail(SendMailOp {
            title: mail.title.clone(),
            content: mail.content.clone(),
            sender: mail.sender.clone(),
            items: mail.items.iter().map(item).collect(),
            expire_days: mail.expire_days,
            ..SendMailOp::default()
        }),
        Api::Godmode(godmode) => admin_op::Op::Godmode(GodmodeOp {
            on: godmode.on,
            ..GodmodeOp::default()
        }),
    };

    Ok(AdminOp {
        op: Some(op),
        ..AdminOp::default()
    })
}

fn spawn_op(spawn: &v1::Spawn) -> Result<SpawnOp, AdminError> {
    let kind = match spawn.kind() {
        v1::spawn::Kind::Monster => SpawnKind::MONSTER,
        v1::spawn::Kind::Gadget => SpawnKind::GADGET,
        v1::spawn::Kind::Unspecified => {
            return Err(AdminError::BadArgument(
                "spawn needs a monster or gadget kind".to_owned(),
            ));
        }
    };

    Ok(SpawnOp {
        kind,
        id: spawn.id,
        count: spawn.count,
        level: spawn.level,
        ..SpawnOp::default()
    })
}

/// A forced finish is refused as the console refuses `quest finish --force`.
fn quest_op(quest: &v1::Quest) -> Result<QuestOp, AdminError> {
    let action = match quest.action() {
        v1::quest::Action::Accept => QuestAction::ACCEPT,
        v1::quest::Action::Finish if quest.force => {
            return Err(AdminError::BadArgument(
                "force only applies to a quest accept".to_owned(),
            ));
        }
        v1::quest::Action::Finish => QuestAction::FINISH,
        v1::quest::Action::Unspecified => {
            return Err(AdminError::BadArgument(
                "quest needs an accept or finish action".to_owned(),
            ));
        }
    };
    Ok(QuestOp {
        action,
        quest_id: quest.quest_id,
        force: quest.force,
        ..QuestOp::default()
    })
}

fn item(stack: &v1::ItemStack) -> ItemCount {
    ItemCount {
        item: stack.item_id,
        count: stack.count,
        ..ItemCount::default()
    }
}

pub fn account(info: AccountInfo) -> v1::Account {
    v1::Account {
        account_id: info.account_id,
        username: info.username,
        permissions: info.permissions,
        created_at_ms: info.created_at_ms,
        banned_until_ms: info.banned_until_ms,
        ban_reason: info.ban_reason,
        deleted_at_ms: info.deleted_at_ms,
    }
}

pub fn create_account(request: v1::CreateAccountRequest) -> CreateAccountReq {
    CreateAccountReq {
        username: request.username,
        email: request.email,
        password: request.password,
        permissions: request.permissions,
        ..CreateAccountReq::default()
    }
}

pub fn set_permissions(request: v1::SetPermissionsRequest) -> SetPermissionsReq {
    SetPermissionsReq {
        account_id: request.account_id,
        permissions: request.permissions,
        ..SetPermissionsReq::default()
    }
}

pub fn get_account(request: v1::GetAccountRequest) -> GetAccountReq {
    let key = request.by.map(|by| match by {
        v1::get_account_request::By::AccountId(id) => get_account_req::Key::AccountId(id),
        v1::get_account_request::By::Username(name) => get_account_req::Key::Username(name),
    });

    GetAccountReq {
        key,
        ..GetAccountReq::default()
    }
}

pub fn find_players(request: &v1::FindPlayersRequest) -> FindPlayerReq {
    use v1::find_players_request::By;

    let by = request.by.as_ref().map(|by| match by {
        By::Uid(uid) => find_player_req::By::Uid(*uid),
        By::AccountId(id) => find_player_req::By::AccountId(*id),
        By::Nickname(name) => find_player_req::By::Nickname(name.clone()),
    });

    FindPlayerReq {
        by,
        limit: request.limit,
        ..FindPlayerReq::default()
    }
}

pub fn player_row(row: PlayerRowSummary) -> v1::PlayerRow {
    v1::PlayerRow {
        uid: row.uid,
        nickname: row.nickname,
        level: row.level,
        data_version: row.data_version,
        updated_at_ms: row.updated_at_ms,
        sealed_bytes: row.sealed_bytes,
    }
}

/// A login node granted but the game has not committed yet is neither state.
pub fn presence(location: PlayerLocation) -> v1::PlayerPresence {
    let state = match location.presence {
        PlayerPresence::ONLINE => v1::PresenceState::Online,
        PlayerPresence::SAVE_WAIT => v1::PresenceState::SaveWait,
        PlayerPresence::OFFLINE => v1::PresenceState::Offline,
        _ => v1::PresenceState::Unspecified,
    };

    v1::PlayerPresence {
        uid: location.uid,
        state: state as i32,
        game_id: location.game_id,
        gate_id: location.gate_id,
    }
}

/// `""` is every kind, else a server kind's label such as `"game"`.
pub fn server_kind(label: &str) -> Result<u32, AdminError> {
    if label.is_empty() {
        return Ok(0);
    }
    let kind = ServiceKind::from_label(label);

    kind.map(|kind| u32::from(kind as u8))
        .ok_or_else(|| AdminError::BadArgument(format!("no server kind is called {label:?}")))
}

pub fn server(info: ServerInfo) -> v1::Server {
    let kind = u8::try_from(info.kind).ok().and_then(ServiceKind::from_u8);
    let state = match ServerState::from_status(info.status) {
        ServerState::Live => "live",
        ServerState::Draining => "draining",
    };

    v1::Server {
        kind: kind.map_or_else(|| info.kind.to_string(), |kind| kind.label().to_owned()),
        id: info.server_id,
        load: info.load,
        max_load: info.max_load,
        state: state.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_transport::admin::SpawnKind;
    use open_shen_transport::proto::ServerStatus;

    use super::*;

    fn run_op_of(op: v1::run_op_request::Op) -> v1::RunOpRequest {
        v1::RunOpRequest {
            target_uid: 100_000_001,
            op: Some(op),
            ..v1::RunOpRequest::default()
        }
    }

    fn stack(item_id: u32, count: u32) -> v1::ItemStack {
        v1::ItemStack { item_id, count }
    }

    fn item(item: u32, count: u32) -> ItemCount {
        ItemCount {
            item,
            count,
            ..ItemCount::default()
        }
    }

    #[test]
    fn every_run_op_variant_converts_to_the_internal_op() {
        use v1::run_op_request::Op as Api;

        let spawn = v1::Spawn {
            kind: v1::spawn::Kind::Gadget as i32,
            id: 70_210_101,
            count: 2,
            level: 10,
        };
        let mail = v1::SendMail {
            title: "Hi".to_owned(),
            content: "Welcome".to_owned(),
            sender: "Ops".to_owned(),
            items: vec![stack(202, 10)],
            expire_days: 7,
        };
        let teleport = v1::Teleport {
            scene_id: 3,
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let cases = [
            Api::Give(v1::GiveItems {
                items: vec![stack(202, 1000)],
            }),
            Api::Teleport(teleport),
            Api::Spawn(spawn),
            Api::SetProp(v1::SetProp {
                prop: "player_level".to_owned(),
                value: 60,
            }),
            Api::Quest(v1::Quest {
                action: v1::quest::Action::Accept as i32,
                quest_id: 35_501,
                force: true,
            }),
            Api::Heal(v1::Heal {}),
            Api::Kick(v1::Kick {}),
            Api::OnlineCount(v1::OnlineCount {}),
            Api::Announce(v1::Announce {
                text: "Restart".to_owned(),
                seconds: 60,
            }),
            Api::SendMail(mail),
            Api::Godmode(v1::Godmode { on: true }),
        ];
        for case in cases {
            let op = run_op(&run_op_of(case.clone())).unwrap().op.unwrap();
            match (case, op) {
                (Api::Give(_), admin_op::Op::GrantItems(give)) => {
                    assert_eq!(give.items, [item(202, 1000)]);
                }
                (Api::Teleport(_), admin_op::Op::Teleport(tp)) => {
                    assert_eq!((tp.scene_id, tp.x, tp.y, tp.z), (3, 1.0, 2.0, 3.0));
                }
                (Api::Spawn(_), admin_op::Op::Spawn(spawn)) => {
                    assert_eq!(spawn.kind, SpawnKind::GADGET);
                    assert_eq!((spawn.id, spawn.count, spawn.level), (70_210_101, 2, 10));
                }
                (Api::SetProp(_), admin_op::Op::SetProp(prop)) => {
                    assert_eq!((prop.prop.as_str(), prop.value), ("player_level", 60));
                }
                (Api::Quest(_), admin_op::Op::Quest(quest)) => {
                    assert_eq!(quest.action, QuestAction::ACCEPT);
                    assert_eq!((quest.quest_id, quest.force), (35_501, true));
                }
                (Api::Heal(_), admin_op::Op::Heal(_)) => {}
                (Api::Kick(_), admin_op::Op::Kick(_)) => {}
                (Api::OnlineCount(_), admin_op::Op::OnlineCount(_)) => {}
                (Api::Announce(_), admin_op::Op::Announce(announce)) => {
                    assert_eq!((announce.text.as_str(), announce.seconds), ("Restart", 60));
                }
                (Api::SendMail(_), admin_op::Op::SendMail(mail)) => {
                    assert_eq!(
                        (mail.title.as_str(), mail.content.as_str()),
                        ("Hi", "Welcome")
                    );
                    assert_eq!(mail.sender, "Ops");
                    assert_eq!(mail.items, [item(202, 10)]);
                    assert_eq!(mail.expire_days, 7);
                }
                (Api::Godmode(_), admin_op::Op::Godmode(godmode)) => assert!(godmode.on),
                (case, op) => panic!("{case:?} became {op:?}"),
            }
        }
    }

    #[test]
    fn an_op_without_a_variant_is_invalid_argument() {
        let empty = v1::RunOpRequest::default();
        assert!(matches!(run_op(&empty), Err(AdminError::BadArgument(_))));
    }

    #[test]
    fn an_unspecified_spawn_kind_is_a_bad_argument() {
        let spawn = v1::run_op_request::Op::Spawn(v1::Spawn::default());
        assert!(matches!(
            run_op(&run_op_of(spawn)),
            Err(AdminError::BadArgument(_))
        ));
    }

    #[test]
    fn a_quest_finish_converts_without_force() {
        let finish = v1::run_op_request::Op::Quest(v1::Quest {
            action: v1::quest::Action::Finish as i32,
            quest_id: 35_501,
            force: false,
        });

        let op = run_op(&run_op_of(finish)).unwrap().op;

        let Some(admin_op::Op::Quest(quest)) = op else {
            panic!("{op:?} is not a quest op");
        };
        assert_eq!(quest.action, QuestAction::FINISH);
        assert_eq!((quest.quest_id, quest.force), (35_501, false));
    }

    #[test]
    fn a_quest_without_an_action_or_a_forced_finish_is_a_bad_argument() {
        let quest = |action: v1::quest::Action, force| {
            v1::run_op_request::Op::Quest(v1::Quest {
                action: action as i32,
                quest_id: 35_501,
                force,
            })
        };
        let refused = [
            quest(v1::quest::Action::Unspecified, false),
            quest(v1::quest::Action::Finish, true),
        ];
        for op in refused {
            assert!(
                matches!(
                    run_op(&run_op_of(op.clone())),
                    Err(AdminError::BadArgument(_))
                ),
                "{op:?}"
            );
        }
    }

    #[test]
    fn a_region_name_must_be_a_valid_region() {
        assert_eq!(region("").unwrap(), None);
        assert_eq!(region("east").unwrap(), Some(Region::new("east").unwrap()));
        assert!(matches!(region("global"), Err(AdminError::BadArgument(_))));
    }

    #[test]
    fn a_server_kind_is_its_label_and_empty_is_every_kind() {
        assert_eq!(server_kind("").unwrap(), 0);
        assert_eq!(server_kind("game").unwrap(), ServiceKind::Game as u32);
        assert!(matches!(
            server_kind("cache"),
            Err(AdminError::BadArgument(_))
        ));
    }

    #[test]
    fn a_server_shows_its_kind_label_and_state() {
        let info = ServerInfo {
            kind: ServiceKind::Gate as u32,
            server_id: 2,
            load: 10,
            max_load: 100,
            status: ServerStatus::DRAINING,
            ..ServerInfo::default()
        };

        let server = server(info);

        assert_eq!((server.kind.as_str(), server.id), ("gate", 2));
        assert_eq!((server.load, server.max_load), (10, 100));
        assert_eq!(server.state, "draining");
    }

    #[test]
    fn presence_maps_each_state() {
        let cases = [
            (PlayerPresence::ONLINE, v1::PresenceState::Online),
            (PlayerPresence::SAVE_WAIT, v1::PresenceState::SaveWait),
            (PlayerPresence::OFFLINE, v1::PresenceState::Offline),
            (PlayerPresence::PENDING, v1::PresenceState::Unspecified),
        ];
        for (internal, api) in cases {
            let location = PlayerLocation {
                uid: 1,
                presence: internal,
                game_id: 2,
                gate_id: 3,
                ..PlayerLocation::default()
            };
            let presence = presence(location);
            assert_eq!(presence.state(), api);
            assert_eq!(
                (presence.uid, presence.game_id, presence.gate_id),
                (1, 2, 3)
            );
        }
    }

    #[test]
    fn find_players_keeps_its_key_and_limit() {
        let request = v1::FindPlayersRequest {
            by: Some(v1::find_players_request::By::Nickname("Trav".to_owned())),
            limit: 5,
            ..v1::FindPlayersRequest::default()
        };

        let find = find_players(&request);

        assert_eq!(
            find.by,
            Some(find_player_req::By::Nickname("Trav".to_owned()))
        );
        assert_eq!(find.limit, 5);
    }

    #[test]
    fn an_account_keeps_its_standing() {
        let info = AccountInfo {
            account_id: 7,
            username: "alice".to_owned(),
            permissions: "command.*".to_owned(),
            created_at_ms: 1,
            banned_until_ms: 2,
            ban_reason: "spam".to_owned(),
            deleted_at_ms: 3,
            ..AccountInfo::default()
        };

        let account = account(info);

        assert_eq!(
            (account.account_id, account.username.as_str()),
            (7, "alice")
        );
        assert_eq!(account.permissions, "command.*");
        assert_eq!((account.created_at_ms, account.banned_until_ms), (1, 2));
        assert_eq!(
            (account.ban_reason.as_str(), account.deleted_at_ms),
            ("spam", 3)
        );
    }

    #[test]
    fn get_account_keeps_its_key() {
        let by_id = v1::GetAccountRequest {
            by: Some(v1::get_account_request::By::AccountId(7)),
        };

        assert_eq!(
            get_account(by_id).key,
            Some(get_account_req::Key::AccountId(7))
        );
        assert_eq!(get_account(v1::GetAccountRequest::default()).key, None);
    }
}
