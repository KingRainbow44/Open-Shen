use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    EnterUgcDungeonType, GetUgcReq, GetUgcRsp, RecordUsage, SaveUgcReq, SaveUgcRsp,
    UgcDungeonCandidateTeamCreateReq, UgcDungeonCandidateTeamCreateRsp,
    UgcDungeonOpStarredDungeonReq, UgcDungeonOpStarredDungeonRsp, UgcDungeonOpStarredRoomReq,
    UgcDungeonOpStarredRoomRsp, UgcDungeonStarredDungeonAndRoomNotify, UgcItemInfo, UgcNotify,
    UgcPlayerBuyItemInShopReq, UgcPlayerBuyItemInShopRsp, UgcType,
};
use open_shen_proto::{Command, Packet};
use open_shen_resources::{
    AvatarTables, ItemTables, NameIndex, ResourcePack, SceneTables, WeaponTables,
};
use open_shen_types::{ClientSeq, Retcode, Uid, UnixMillis};

const UID: Uid = Uid(10001);
const DUNGEON_GUID: u64 = 0x0000_2711_0000_0042;

fn registry() -> Registry {
    let mut registrar = Registrar::new();
    registrar.add(open_shen_feature_ugc::PLUGIN);
    registrar.finish().expect("the plugin registers cleanly")
}

fn answer<Q: Command, P: Command>(req: Q) -> P {
    let registry = registry();
    let Some(Handler::Request(handle)) = registry.handler(Q::KIND) else {
        panic!("{:?} has no request handler", Q::KIND);
    };

    let mut world = World::new();
    let player = world.spawn_empty().id();
    let ctx = HandlerCtx {
        uid: UID,
        player,
        client_seq: ClientSeq(7),
        sent_ms: None,
    };

    match P::try_from(handle(&mut world, &ctx, req.into())) {
        Ok(rsp) => rsp,
        Err(other) => panic!("{:?} answered with {other:?}", Q::KIND),
    }
}

fn test_pack() -> ResourcePack {
    let mut pack = ResourcePack::for_tests("7.2.0");
    pack.set_avatar(AvatarTables::default());
    pack.set_item(ItemTables::default());
    pack.set_weapon(WeaponTables::default());
    pack.set_scene(SceneTables::default());
    pack.set_names(NameIndex::default());
    pack
}

/// The UGC packets of a whole login burst, player-core's own notifies left out.
fn ugc_burst() -> Vec<Packet> {
    let registry = Arc::new(registry());
    let init = WorldInit {
        owner: UID,
        kind: WorldKind::Big,
        seed: 1,
        data: Arc::new(test_pack()),
        now: UnixMillis(1_700_000_000_000),
    };
    let mut world = registry.new_world(&init, &|_| {}).world;
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    world.resource_mut::<Outbox>().take();

    registry.run_login_burst(&mut world, player);

    let mut ugc = Vec::new();
    for out in world.resource_mut::<Outbox>().take() {
        if let Packet::UgcNotify(_) | Packet::UgcDungeonStarredDungeonAndRoomNotify(_) = out.packet
        {
            assert_eq!(out.to, Recipient::Player(UID));
            ugc.push(out.packet);
        }
    }
    ugc
}

#[test]
fn every_write_request_answers_its_features_not_open_retcode() {
    let edit_closed = Retcode::UGC_DUNGEON_CUSTOM_EDIT_IS_NOT_OPEN.0;

    let save: SaveUgcRsp = answer(SaveUgcReq::default());
    let starred: UgcDungeonOpStarredDungeonRsp = answer(UgcDungeonOpStarredDungeonReq::default());
    let room: UgcDungeonOpStarredRoomRsp = answer(UgcDungeonOpStarredRoomReq::default());
    let team: UgcDungeonCandidateTeamCreateRsp =
        answer(UgcDungeonCandidateTeamCreateReq::default());
    let shop: UgcPlayerBuyItemInShopRsp = answer(UgcPlayerBuyItemInShopReq::default());

    assert_eq!(save.retcode, Retcode::UGC_NOT_OPEN.0);
    assert!(!save.is_new_ugc);
    assert_eq!(starred.retcode, edit_closed);
    assert_eq!(room.retcode, edit_closed);
    assert_eq!(team.retcode, edit_closed);
    assert_eq!(team.ugc_dungeon, None);
    assert_eq!(shop.retcode, edit_closed);
}

#[test]
fn answers_echo_the_requests_identifying_fields() {
    let get: GetUgcRsp = answer(GetUgcReq {
        ugc_guid: 42,
        ugc_record_usage: RecordUsage::UGC_RECORD_USAGE_PLAY,
        ugc_type: UgcType::MUSIC_GAME,
        ..GetUgcReq::default()
    });
    let save: SaveUgcRsp = answer(SaveUgcReq {
        ugc_type: UgcType::MUSIC_GAME,
        ..SaveUgcReq::default()
    });
    let starred: UgcDungeonOpStarredDungeonRsp = answer(UgcDungeonOpStarredDungeonReq {
        is_add: true,
        dungeon_guid: DUNGEON_GUID,
        ..UgcDungeonOpStarredDungeonReq::default()
    });
    let room: UgcDungeonOpStarredRoomRsp = answer(UgcDungeonOpStarredRoomReq {
        is_add: true,
        room_id: 3,
        dungeon_guid: DUNGEON_GUID,
        ..UgcDungeonOpStarredRoomReq::default()
    });
    let team: UgcDungeonCandidateTeamCreateRsp = answer(UgcDungeonCandidateTeamCreateReq {
        dungeon_id: 9,
        enter_type: EnterUgcDungeonType::PLAY,
        dungeon_guid: DUNGEON_GUID,
        ..UgcDungeonCandidateTeamCreateReq::default()
    });
    let shop: UgcPlayerBuyItemInShopRsp = answer(UgcPlayerBuyItemInShopReq {
        buy_item_info_list: vec![UgcItemInfo {
            item_num: 2,
            item_id: 101,
            ..UgcItemInfo::default()
        }],
        shop_guid: 5,
        group_id: 6,
        ..UgcPlayerBuyItemInShopReq::default()
    });

    assert_eq!(get.retcode, Retcode::UGC_DATA_NOT_FOUND.0);
    assert_eq!(get.ugc_guid, 42);
    assert_eq!(get.ugc_record_usage, RecordUsage::UGC_RECORD_USAGE_PLAY);
    assert_eq!(get.ugc_type, UgcType::MUSIC_GAME);
    assert_eq!(get.record, None);
    assert_eq!(get.brief, None);
    assert_eq!(save.ugc_type, UgcType::MUSIC_GAME);
    assert_eq!(save.ugc_guid, 0);
    assert!(starred.is_add);
    assert_eq!(starred.dungeon_guid, DUNGEON_GUID);
    assert!(room.is_add);
    assert_eq!((room.dungeon_guid, room.room_id), (DUNGEON_GUID, 3));
    assert_eq!(team.enter_type, EnterUgcDungeonType::PLAY);
    assert_eq!((shop.shop_guid, shop.group_id), (5, 6));
    assert!(shop.buy_item_info_list.is_empty());
}

#[test]
fn login_sends_ugc_notify_with_publishing_closed() {
    let sent = ugc_burst();

    let expected_state = UgcNotify {
        is_ugc_feature_closed: false,
        is_ugc_publish_ban: false,
        is_ugc_publish_feature_closed: true,
        is_ugc_link_button_feature_closed: true,
        ..UgcNotify::default()
    };
    let expected: [Packet; 2] = [
        expected_state.into(),
        UgcDungeonStarredDungeonAndRoomNotify::default().into(),
    ];
    assert_eq!(sent, expected);
}
