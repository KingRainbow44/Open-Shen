//! The bodies a robot sends, as the gate log writes them.

use std::f32::consts::TAU;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use open_shen_proto::{CmdId, Version};
use serde_json::{Value as Json, json};
use tokio::time::Duration;

use crate::codec::{CodecError, encode_client};
use crate::replay::client::{Login, client_version};

/// Aether, the avatar the born screen's default pick gives.
const BORN_AVATAR: u32 = 10000005;
const BORN_NICKNAME: &str = "Robot";
/// The Server friend that runs chat commands.
const CONSOLE_UID: u32 = 99;
/// `OPEN_STATE_MULTIPLAYER`, which a fresh account lacks and co-op needs.
const OPEN_STATE_MULTIPLAYER: u32 = 49;
const WALK_RADIUS: f32 = 4.0;
/// A slow walk's speed, well under any speed check.
const WALK_SPEED: f32 = 2.0;
const HIT_DAMAGE: f32 = 10.0;
/// The lists a recorded 7.2 login asks about.
const ACTIVITY_IDS: &[u32] = &[
    2004, 2005, 2009, 2010, 2012, 2014, 2016, 2017, 2052, 5002, 5006, 5011, 5014, 5017, 5024, 5034,
    5037, 5049, 5053, 5079, 5091, 5095, 5099, 5107, 5108, 5111, 5114, 5119, 5143, 5148, 5176, 5177,
    5269, 5294, 5299, 5338, 5350, 5353, 5354, 5356, 5357, 6015,
];
const AREA_IDS: &[u32] = &[
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 17, 18, 200, 19, 300, 20, 21, 22, 23, 24, 25,
    29, 26, 27, 28, 32, 30, 31, 33, 34, 35, 36, 37, 38, 39, 40, 41, 47, 42, 600, 44, 43, 45, 46,
    48, 49, 53, 51, 800, 52, 70, 71, 72, 73, 74, 75, 77, 1000, 76, 900, 910, 920, 55, 56, 57, 58,
    59, 60, 61,
];
const CITY_IDS: &[u32] = &[1, 2, 3, 100, 99, 4, 101, 102, 5, 103, 104, 6, 7, 8, 9, 105];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Position {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Position {
    pub fn from_json(vector: &Json) -> Self {
        let axis = |name: &str| vector[name].as_f64().unwrap_or_default() as f32;
        Self { x: axis("x"), y: axis("y"), z: axis("z") }
    }

    fn to_json(self) -> Json {
        json!({ "x": self.x, "y": self.y, "z": self.z })
    }
}

/// A body ready for `GateSession::send`.
pub(crate) type Encoded = (CmdId, Vec<u8>);

pub(crate) fn token_req(
    version: Version,
    login: &Login,
    ticket: &str,
) -> Result<Encoded, CodecError> {
    let body = json!({
        "account_type": 1,
        "account_uid": login.account_id,
        "account_token": login.combo_token,
        "channel_id": 1,
        "lang": 1,
        "platform_type": 3,
        "ticket": ticket,
    });
    encode_client(version, "GetPlayerTokenReq", &body)
}

pub(crate) fn login_req(version: Version, login: &Login) -> Result<Encoded, CodecError> {
    let body = json!({
        "account_type": 1,
        "checksum_client_version": client_version(version),
        "language_type": 1,
        "platform_type": 3,
        "token": login.combo_token,
    });
    encode_client(version, "PlayerLoginReq", &body)
}

pub(crate) fn born_req(version: Version) -> Result<Encoded, CodecError> {
    let body = json!({ "avatar_id": BORN_AVATAR, "nick_name": BORN_NICKNAME });
    encode_client(version, "SetPlayerBornDataReq", &body)
}

/// One step of scene entry, `EnterSceneReadyReq` through `PostEnterSceneReq`.
pub(crate) fn scene_step(version: Version, kind: &str, token: u64) -> Result<Encoded, CodecError> {
    encode_client(version, kind, &json!({ "enter_scene_token": token }))
}

pub(crate) fn ping_req(
    version: Version,
    seq: u32,
    client_time: u64,
) -> Result<Encoded, CodecError> {
    let body = json!({ "seq": seq, "client_time": client_time, "fps": 60 });
    encode_client(version, "PingReq", &body)
}

/// Where a walk round `origin` is after `walked`, wrapped in a union as the client sends it.
pub(crate) fn walk_union(
    version: Version,
    entity_id: u32,
    origin: Position,
    walked: Duration,
    seq: u32,
) -> Result<Encoded, CodecError> {
    let angle = walked.as_secs_f32() * WALK_SPEED / WALK_RADIUS % TAU;
    let pos = Position {
        x: origin.x + WALK_RADIUS * angle.cos(),
        z: origin.z + WALK_RADIUS * angle.sin(),
        ..origin
    };
    let speed = Position {
        x: -WALK_SPEED * angle.sin(),
        y: 0.0,
        z: WALK_SPEED * angle.cos(),
    };
    let entry = json!({
        "combat_data": {
            "argument": "ENTITY_MOVE",
            "message": {
                "entity_id": entity_id,
                "motion_info": {
                    "pos": pos.to_json(),
                    "rot": { "y": (90.0 - angle.to_degrees()).rem_euclid(360.0) },
                    "speed": speed.to_json(),
                    "state": "WALK",
                },
                "scene_time": walked.as_millis() as u64,
                "reliable_seq": seq,
            },
        },
        "forward_type": "TO_ALL_EXCEPT_CUR",
    });
    union(
        version,
        "CombatInvocationsNotify",
        &json!({ "invoke_list": [entry] }),
    )
}

pub(crate) fn hit_union(
    version: Version,
    attacker_id: u32,
    defense_id: u32,
) -> Result<Encoded, CodecError> {
    let entry = json!({
        "combat_data": {
            "argument": "EVT_BEING_HIT",
            "message": {
                "attack_result": {
                    "attacker_id": attacker_id,
                    "defense_id": defense_id,
                    "damage": HIT_DAMAGE,
                },
            },
        },
        "forward_type": "TO_ALL",
    });
    union(
        version,
        "CombatInvocationsNotify",
        &json!({ "invoke_list": [entry] }),
    )
}

pub(crate) fn logout_req(version: Version) -> Result<Encoded, CodecError> {
    encode_client(version, "PlayerLogoutReq", &json!({}))
}

pub(crate) fn open_coop_req(version: Version) -> Result<Encoded, CodecError> {
    let text = format!("openstate @s {OPEN_STATE_MULTIPLAYER} 1");
    encode_client(
        version,
        "PrivateChatReq",
        &json!({ "target_uid": CONSOLE_UID, "text": text }),
    )
}

pub(crate) fn apply_req(version: Version, host_uid: u32) -> Result<Encoded, CodecError> {
    encode_client(
        version,
        "PlayerApplyEnterMpReq",
        &json!({ "target_uid": host_uid }),
    )
}

pub(crate) fn agree_req(version: Version, guest_uid: u64) -> Result<Encoded, CodecError> {
    let body = json!({ "apply_uid": guest_uid, "is_agreed": true });
    encode_client(version, "PlayerApplyEnterMpResultReq", &body)
}

pub(crate) fn join_req(version: Version, host_uid: u64) -> Result<Encoded, CodecError> {
    encode_client(
        version,
        "JoinPlayerSceneReq",
        &json!({ "target_uid": host_uid }),
    )
}

/// Where in the first scene entry a part of the client's request burst goes out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Burst {
    AfterLogin,
    BeforeInitFinish,
    BeforePostEnter,
    AfterPostEnter,
}

/// What a recorded 7.2 login requests around scene entry, so a robot's login costs the same.
///
/// Requests tied to where the player stands (`EnterWorldAreaReq`, `QueryPathReq`) are left out.
pub(crate) fn login_burst(
    version: Version,
    at: Burst,
    uid: u32,
    scene_id: u32,
) -> Result<Vec<Encoded>, CodecError> {
    let scene = json!({ "belong_uid": uid, "scene_id": scene_id });
    let bodies = match at {
        Burst::AfterLogin => vec![
            ("GetPlayerSocialDetailReq", json!({ "uid": uid })),
            ("GetShopReq", json!({ "shop_type": 2000 })),
            ("GetShopReq", json!({ "shop_type": 2003 })),
            (
                "GetActivityInfoReq",
                json!({ "activity_id_list": ACTIVITY_IDS }),
            ),
            ("TowerAllDataReq", json!({})),
            ("QueryCodexMonsterBeKilledNumReq", json!({})),
            ("GetPlayerFriendListReq", json!({})),
            ("GetPlayerBlacklistReq", json!({})),
            ("GetChatEmojiCollectionReq", json!({})),
            ("GetShopReq", json!({ "shop_type": 900 })),
            ("PullRecentChatReq", json!({ "pull_num": 20 })),
        ],
        Burst::BeforeInitFinish => vec![
            ("PersonalLineAllDataReq", json!({})),
            ("ReunionBriefInfoReq", json!({})),
            ("GetRegionSearchReq", json!({})),
            ("GetAllActivatedBargainDataReq", json!({})),
            (
                "GetBeyondPlayerSocialInfoReq",
                json!({ "param": u32::MAX - 1, "player_uid_list": [CONSOLE_UID] }),
            ),
            ("PathfindingEnterSceneReq", json!({ "scene_id": scene_id })),
            ("ToTheMoonEnterSceneReq", json!({ "scene_id": scene_id })),
            ("GetScenePointReq", scene.clone()),
            ("GetSceneAreaReq", scene.clone()),
        ],
        Burst::BeforePostEnter => vec![
            ("GetWidgetSlotReq", json!({})),
            ("GetWidgetQuickSlotListReq", json!({})),
        ],
        Burst::AfterPostEnter => vec![
            ("GetMapAreaReq", json!({})),
            (
                "GetAreaExplorePointReq",
                json!({ "area_id_list": AREA_IDS }),
            ),
            (
                "GetScenePointReq",
                json!({ "belong_uid": uid, "scene_id": scene_id, "is_relogin": true }),
            ),
            (
                "GetInvestigationMonsterReq",
                json!({ "city_id_list": CITY_IDS }),
            ),
            ("GetAllSceneGalleryInfoReq", json!({})),
            ("GetPlayerHomeCompInfoReq", json!({})),
            ("GetFurnitureCurModuleArrangeCountReq", json!({})),
            ("FurnitureMakeReq", json!({})),
            ("GetHomeExchangeWoodInfoReq", json!({})),
            ("GetRegionSearchReq", json!({})),
            ("QueryCodexMonsterBeKilledNumReq", json!({})),
        ],
    };

    bodies
        .iter()
        .map(|(kind, body)| encode_client(version, kind, body))
        .collect()
}

fn union(version: Version, kind: &str, body: &Json) -> Result<Encoded, CodecError> {
    let (cmd_id, inner) = encode_client(version, kind, body)?;
    let entry = json!({ "message_id": cmd_id.0, "body": STANDARD.encode(inner) });
    encode_client(version, "UnionCmdNotify", &json!({ "cmd_list": [entry] }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::decode_server;

    fn kind_of(version: Version, (cmd_id, body): Encoded) -> String {
        version
            .decode(cmd_id, &body)
            .unwrap()
            .kind()
            .name()
            .to_owned()
    }

    /// The message of the union's one combat invoke.
    fn invoked(version: Version, (cmd_id, body): Encoded) -> Json {
        let (_, union) = decode_server(version, cmd_id, &body).unwrap();
        let entry = &union["cmd_list"][0];
        let inner = STANDARD.decode(entry["body"].as_str().unwrap()).unwrap();
        let message_id = u16::try_from(entry["message_id"].as_u64().unwrap()).unwrap();
        let (kind, mut invokes) = decode_server(version, CmdId(message_id), &inner).unwrap();
        assert_eq!(kind, "CombatInvocationsNotify");

        invokes["invoke_list"][0]["combat_data"]["message"].take()
    }

    #[test]
    fn every_body_the_robot_sends_encodes_for_every_client() {
        let login = Login {
            account_id: "7".into(),
            combo_token: "combo".into(),
        };
        let origin = Position { x: 100.0, y: 200.0, z: -50.0 };
        for &version in Version::ALL {
            let sent = [
                (
                    token_req(version, &login, "ticket").unwrap(),
                    "GetPlayerTokenReq",
                ),
                (login_req(version, &login).unwrap(), "PlayerLoginReq"),
                (born_req(version).unwrap(), "SetPlayerBornDataReq"),
                (
                    scene_step(version, "SceneInitFinishReq", 9).unwrap(),
                    "SceneInitFinishReq",
                ),
                (ping_req(version, 3, 1_800_000_000).unwrap(), "PingReq"),
                (
                    walk_union(version, 16777217, origin, Duration::from_secs(4), 5).unwrap(),
                    "UnionCmdNotify",
                ),
                (
                    hit_union(version, 16777217, 33554433).unwrap(),
                    "UnionCmdNotify",
                ),
                (logout_req(version).unwrap(), "PlayerLogoutReq"),
                (open_coop_req(version).unwrap(), "PrivateChatReq"),
                (
                    apply_req(version, 100000002).unwrap(),
                    "PlayerApplyEnterMpReq",
                ),
                (
                    agree_req(version, 100000003).unwrap(),
                    "PlayerApplyEnterMpResultReq",
                ),
                (join_req(version, 100000002).unwrap(), "JoinPlayerSceneReq"),
            ];
            for (encoded, kind) in sent {
                assert_eq!(kind_of(version, encoded), kind, "{version:?}");
            }
        }
    }

    #[test]
    fn a_host_agrees_to_an_application_as_every_client() {
        for &version in Version::ALL {
            let (cmd_id, body) = agree_req(version, 100000003).unwrap();
            let (kind, agreed) = decode_server(version, cmd_id, &body).unwrap();

            assert_eq!(kind, "PlayerApplyEnterMpResultReq");
            let expected = json!({ "apply_uid": 100000003, "is_agreed": true });
            assert_eq!(agreed, expected, "{version:?}");
        }
    }

    #[test]
    fn a_hit_names_its_attacker_and_target_as_every_client() {
        for &version in Version::ALL {
            let hit = invoked(version, hit_union(version, 16777217, 33554433).unwrap());

            let result = &hit["attack_result"];
            assert_eq!(result["attacker_id"], 16777217, "{version:?}");
            assert_eq!(result["defense_id"], 33554433, "{version:?}");
            assert_eq!(result["damage"], HIT_DAMAGE, "{version:?}");
        }
    }

    #[test]
    fn the_login_burst_sends_every_request_as_every_client() {
        let points = [
            (Burst::AfterLogin, 11),
            (Burst::BeforeInitFinish, 9),
            (Burst::BeforePostEnter, 2),
            (Burst::AfterPostEnter, 11),
        ];
        for (at, count) in points {
            let sent = |version| -> Vec<(String, Json)> {
                login_burst(version, at, 100000002, 3)
                    .unwrap()
                    .into_iter()
                    .map(|(cmd_id, body)| decode_server(version, cmd_id, &body).unwrap())
                    .collect()
            };

            let recorded = sent(Version::V72);
            assert_eq!(recorded.len(), count, "{at:?}");
            for &version in Version::ALL {
                assert_eq!(sent(version), recorded, "{at:?} {version:?}");
            }
        }
    }

    #[test]
    fn a_walk_moves_the_entity_round_its_origin_inside_the_radius() {
        let origin = Position { x: 10.0, y: 5.0, z: 10.0 };
        let walk = walk_union(Version::V73, 42, origin, Duration::from_millis(700), 7).unwrap();
        let moved = invoked(Version::V73, walk);
        assert_eq!(moved["entity_id"], 42);
        let pos = Position::from_json(&moved["motion_info"]["pos"]);
        let distance = ((pos.x - origin.x).powi(2) + (pos.z - origin.z).powi(2)).sqrt();
        assert!((distance - WALK_RADIUS).abs() < 0.01, "{distance}");
        assert_eq!(pos.y, origin.y);
    }
}
