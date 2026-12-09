use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_player_watcher::{self as watcher, WatcherId, WatcherKind, WatcherStatus};
use open_shen_proto::game::{
    AddNewUgcDungeonReq, AddNewUgcDungeonRsp, BackPlayCustomDungeonOfficialReq,
    BackPlayCustomDungeonOfficialRsp, ChangeCustomDungeonRoomReq, ChangeCustomDungeonRoomRsp,
    ChangePublishedUgcDungeonSettingReq, ChangePublishedUgcDungeonSettingRsp,
    ChangeUgcDungeonEditRoomReq, ChangeUgcDungeonEditRoomRsp, CheckUgcDungeonFeatureSwitchReq,
    CheckUgcDungeonFeatureSwitchRsp, CheckUgcStateReq, CheckUgcStateRsp, CheckUgcUpdateReq,
    CheckUgcUpdateRsp, CustomDungeonRoom, DelUgcDungeonReq, DelUgcDungeonRsp, DelUgcReq, DelUgcRsp,
    EditUgcDungeonReq, EditUgcDungeonRsp, EnterCustomDungeonReq, EnterCustomDungeonRsp,
    EnterCustomDungeonType, EnterUgcDungeonReq, EnterUgcDungeonRsp, EnterUgcDungeonType,
    ExitCustomDungeonTryReq, ExitCustomDungeonTryRsp, GetCustomDungeonReq, GetCustomDungeonRsp,
    GetRecommendCustomDungeonReq, GetRecommendCustomDungeonRsp, GetStoreCustomDungeonReq,
    GetStoreCustomDungeonRsp, GetUgcBriefInfoReq, GetUgcBriefInfoRsp, GetUgcDungeonBriefListReq,
    GetUgcDungeonBriefListRsp, GetUgcDungeonBriefType, GetUgcReq, GetUgcRsp, LikeCustomDungeonReq,
    LikeCustomDungeonRsp, LikeUgcDungeonReq, LikeUgcDungeonRsp, OutStuckCustomDungeonReq,
    OutStuckCustomDungeonRsp, PublishCustomDungeonReq, PublishCustomDungeonRsp,
    PublishUgcDungeonReq, PublishUgcDungeonRsp, PublishUgcReq, PublishUgcRsp, RecordUsage,
    RemoveCustomDungeonReq, RemoveCustomDungeonRsp, ReplayCustomDungeonReq, ReplayCustomDungeonRsp,
    RestartUgcDungeonReq, RestartUgcDungeonRsp, SaveCustomDungeonRoomReq, SaveCustomDungeonRoomRsp,
    SaveUgcDungeonDataReq, SaveUgcDungeonDataRsp, SaveUgcDungeonDeploymentReq,
    SaveUgcDungeonDeploymentRsp, SaveUgcReq, SaveUgcRsp, SearchCustomDungeonReq,
    SearchCustomDungeonRsp, StoreCustomDungeonReq, StoreCustomDungeonRsp, TryCustomDungeonReq,
    TryCustomDungeonRsp, UgcDungeonBackToEditReq, UgcDungeonBackToEditRsp,
    UgcDungeonCandidateTeamCreateReq, UgcDungeonCandidateTeamCreateRsp, UgcDungeonExitStuckReq,
    UgcDungeonExitStuckRsp, UgcDungeonImportReq, UgcDungeonImportRsp,
    UgcDungeonOpStarredDungeonReq, UgcDungeonOpStarredDungeonRsp, UgcDungeonOpStarredRoomReq,
    UgcDungeonOpStarredRoomRsp, UgcDungeonStarredDungeonAndRoomNotify,
    UgcDungeonSwitchRoomInviteReplyReq, UgcDungeonSwitchRoomInviteReplyRsp,
    UgcDungeonSwitchRoomReq, UgcDungeonSwitchRoomRsp, UgcGetShopGadgetInfoReq,
    UgcGetShopGadgetInfoRsp, UgcItemInfo, UgcNotify, UgcPlayerAssembleBuffReq,
    UgcPlayerAssembleBuffRsp, UgcPlayerBuyItemInShopReq, UgcPlayerBuyItemInShopRsp,
    UgcPlayerBuyTowerReq, UgcPlayerBuyTowerRsp, UgcPlayerOpenChestReq, UgcPlayerOpenChestRsp,
    UgcPlayerTowerLevelUpReq, UgcPlayerTowerLevelUpRsp, UgcPlayerTowerRemoveReq,
    UgcPlayerTowerRemoveRsp, UgcSetUpAvatarTeamReq, UgcSetUpAvatarTeamRsp, UgcType, UgcVote,
    UgcVoteReq, UgcVoteRsp, WatcherEventTypeNotify,
};
use open_shen_proto::{Command, Packet};
use open_shen_resources::{
    ActivityTables, AvatarTables, BeyondHandbookWatcherRow, ItemTables, NameIndex, ResourcePack,
    SceneTables, Table, TriggerConfig, TypeName, WatcherTables, WatcherTriggerType, WeaponTables,
};
use open_shen_types::{ClientSeq, Retcode, Uid, UnixMillis};

const UID: Uid = Uid(10001);
const DUNGEON_GUID: u64 = 0x0000_2711_0000_0042;
/// The 7.2 handbook's subscribe and personal edit watchers, and its disused hall edit one.
const SUBSCRIBE: u32 = 120_013;
const EDIT_PERSONAL: u32 = 120_016;
const HALL_EDIT: u32 = 120_017;
/// Keep in sync with `v72/client_codes.toml`.
const SUBSCRIBE_CODE: u32 = 6111;
const EDIT_PERSONAL_CODE: u32 = 6113;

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
    pack.set_watcher(WatcherTables::default());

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
fn read_requests_answer_success_with_nothing_in_them() {
    let state: CheckUgcStateRsp = answer(CheckUgcStateReq::default());
    let update: CheckUgcUpdateRsp = answer(CheckUgcUpdateReq {
        ugc_type: UgcType::MUSIC_GAME,
        ..CheckUgcUpdateReq::default()
    });

    let briefs: GetUgcDungeonBriefListRsp = answer(GetUgcDungeonBriefListReq {
        get_brief_type: GetUgcDungeonBriefType::HISTORY,
        ..GetUgcDungeonBriefListReq::default()
    });

    let switch: CheckUgcDungeonFeatureSwitchRsp =
        answer(CheckUgcDungeonFeatureSwitchReq::default());

    assert_eq!(state.retcode, 0);
    assert_eq!((update.retcode, update.ugc_type), (0, UgcType::MUSIC_GAME));
    assert!(update.update_ugc_guid_list.is_empty());

    assert_eq!(briefs.retcode, 0);
    assert_eq!(briefs.get_brief_type, GetUgcDungeonBriefType::HISTORY);
    assert!(briefs.brief_list.is_empty() && briefs.starred_room_list.is_empty());

    assert_eq!(switch.retcode, 0);
}

#[test]
fn a_brief_lookup_by_guid_finds_nothing() {
    let brief: GetUgcBriefInfoRsp = answer(GetUgcBriefInfoReq {
        ugc_type: UgcType::MUSIC_GAME,
        ugc_guid: 42,
        ..GetUgcBriefInfoReq::default()
    });

    assert_eq!(brief.retcode, Retcode::UGC_BRIEF_NOT_FOUND.0);
    assert_eq!((brief.ugc_type, brief.ugc_guid), (UgcType::MUSIC_GAME, 42));
    assert_eq!(brief.brief, None);
}

#[test]
fn custom_dungeon_reads_answer_not_open_with_nothing_in_them() {
    let closed = Retcode::CUSTOM_DUNGEON_NOT_OPEN.0;

    let own: GetCustomDungeonRsp = answer(GetCustomDungeonReq::default());
    let recommend: GetRecommendCustomDungeonRsp = answer(GetRecommendCustomDungeonReq {
        is_refresh: true,
        ..GetRecommendCustomDungeonReq::default()
    });

    let stored: GetStoreCustomDungeonRsp = answer(GetStoreCustomDungeonReq::default());
    let search: SearchCustomDungeonRsp = answer(SearchCustomDungeonReq {
        dungeon_code: "ABCD".to_owned(),
        ..SearchCustomDungeonReq::default()
    });

    let own_closed = GetCustomDungeonRsp { retcode: closed, ..GetCustomDungeonRsp::default() };
    assert_eq!(own, own_closed);

    let recommend_closed = GetRecommendCustomDungeonRsp {
        retcode: closed,
        ..GetRecommendCustomDungeonRsp::default()
    };

    assert_eq!(recommend, recommend_closed);

    let stored_closed = GetStoreCustomDungeonRsp {
        retcode: closed,
        ..GetStoreCustomDungeonRsp::default()
    };

    assert_eq!(stored, stored_closed);
    assert_eq!(search.retcode, closed);
    assert_eq!(search.custom_dungeon_brief, None);
}

#[test]
fn beatmap_publish_and_delete_answer_ugc_not_open() {
    let publish: PublishUgcRsp = answer(PublishUgcReq {
        ugc_guid: 42,
        ugc_type: UgcType::MUSIC_GAME,
        ..PublishUgcReq::default()
    });

    let delete: DelUgcRsp = answer(DelUgcReq {
        ugc_guid: 42,
        ugc_type: UgcType::MUSIC_GAME,
        ..DelUgcReq::default()
    });

    let closed = Retcode::UGC_NOT_OPEN.0;
    assert_eq!(
        (publish.retcode, publish.ugc_guid, publish.ugc_type),
        (closed, 42, UgcType::MUSIC_GAME)
    );
    assert_eq!(
        (delete.retcode, delete.ugc_guid, delete.ugc_type),
        (closed, 42, UgcType::MUSIC_GAME)
    );
}

#[test]
fn a_beatmap_vote_answers_ugc_not_open_with_the_ids_echoed() {
    let vote: UgcVoteRsp = answer(UgcVoteReq {
        ugc_guid: 42,
        ugc_type: UgcType::MUSIC_GAME,
        ugc_vote: UgcVote::POSITIVE,
        ..UgcVoteReq::default()
    });

    assert_eq!(
        (vote.retcode, vote.ugc_guid, vote.ugc_type, vote.ugc_vote),
        (
            Retcode::UGC_NOT_OPEN.0,
            42,
            UgcType::MUSIC_GAME,
            UgcVote::NONE
        )
    );
}

#[test]
fn every_custom_dungeon_write_answers_not_open_and_echoes_its_ids() {
    let closed = Retcode::CUSTOM_DUNGEON_NOT_OPEN.0;
    let room = |room_id| CustomDungeonRoom { room_id, ..CustomDungeonRoom::default() };

    let enter: EnterCustomDungeonRsp = answer(EnterCustomDungeonReq {
        dungeon_guid: DUNGEON_GUID,
        dungeon_id: 9,
        enter_type: EnterCustomDungeonType::PLAY,
        ..EnterCustomDungeonReq::default()
    });

    let tried: TryCustomDungeonRsp =
        answer(TryCustomDungeonReq { room_id: 3, ..TryCustomDungeonReq::default() });
    let saved: SaveCustomDungeonRoomRsp = answer(SaveCustomDungeonRoomReq {
        custom_dungeon_room: Some(room(4)),
        ..SaveCustomDungeonRoomReq::default()
    });

    let changed: ChangeCustomDungeonRoomRsp = answer(ChangeCustomDungeonRoomReq {
        room_id: 5,
        ..ChangeCustomDungeonRoomReq::default()
    });

    let removed: RemoveCustomDungeonRsp = answer(RemoveCustomDungeonReq {
        dungeon_guid: DUNGEON_GUID,
        ..RemoveCustomDungeonReq::default()
    });

    let published: PublishCustomDungeonRsp = answer(PublishCustomDungeonReq::default());
    let stored: StoreCustomDungeonRsp = answer(StoreCustomDungeonReq::default());
    let liked: LikeCustomDungeonRsp = answer(LikeCustomDungeonReq::default());
    let replayed: ReplayCustomDungeonRsp = answer(ReplayCustomDungeonReq::default());
    let back: BackPlayCustomDungeonOfficialRsp =
        answer(BackPlayCustomDungeonOfficialReq::default());
    let exited: ExitCustomDungeonTryRsp = answer(ExitCustomDungeonTryReq::default());
    let unstuck: OutStuckCustomDungeonRsp = answer(OutStuckCustomDungeonReq::default());

    assert_eq!(enter.retcode, closed);
    assert_eq!(enter.enter_type, EnterCustomDungeonType::PLAY);
    assert_eq!(enter.custom_dungeon, None);
    assert_eq!((tried.retcode, tried.room_id), (closed, 3));
    assert_eq!((saved.retcode, saved.room_id), (closed, 4));
    assert_eq!((changed.retcode, changed.room_id), (closed, 5));
    assert_eq!(
        (removed.retcode, removed.dungeon_guid),
        (closed, DUNGEON_GUID)
    );

    let plain = [
        published.retcode,
        stored.retcode,
        liked.retcode,
        replayed.retcode,
        back.retcode,
        exited.retcode,
        unstuck.retcode,
    ];
    assert_eq!(plain, [closed; 7]);
}

#[test]
fn every_ugc_dungeon_editor_write_answers_edit_closed_and_echoes_its_ids() {
    let closed = Retcode::UGC_DUNGEON_CUSTOM_EDIT_IS_NOT_OPEN.0;

    let entered: EnterUgcDungeonRsp = answer(EnterUgcDungeonReq {
        room_id: 3,
        dungeon_guid: DUNGEON_GUID,
        dungeon_id: 9,
        enter_type: EnterUgcDungeonType::PLAY,
        ..EnterUgcDungeonReq::default()
    });

    let added: AddNewUgcDungeonRsp =
        answer(AddNewUgcDungeonReq { dungeon_id: 9, ..AddNewUgcDungeonReq::default() });
    let deleted: DelUgcDungeonRsp =
        answer(DelUgcDungeonReq { guid: DUNGEON_GUID, ..DelUgcDungeonReq::default() });
    let room: ChangeUgcDungeonEditRoomRsp = answer(ChangeUgcDungeonEditRoomReq {
        guid: DUNGEON_GUID,
        room_id: 4,
        ..ChangeUgcDungeonEditRoomReq::default()
    });

    let shop: UgcGetShopGadgetInfoRsp = answer(UgcGetShopGadgetInfoReq {
        group_id: 6,
        shop_guid: 5,
        ..UgcGetShopGadgetInfoReq::default()
    });

    let tower: UgcPlayerBuyTowerRsp = answer(UgcPlayerBuyTowerReq {
        target_tower_id: 7,
        target_tower_state: 1,
        group_id: 6,
        tower_guid: 8,
        ..UgcPlayerBuyTowerReq::default()
    });

    let buff: UgcPlayerAssembleBuffRsp = answer(UgcPlayerAssembleBuffReq {
        buff_id_list: vec![11],
        ..UgcPlayerAssembleBuffReq::default()
    });

    let chest: UgcPlayerOpenChestRsp = answer(UgcPlayerOpenChestReq {
        chest_guid: 12,
        group_id: 6,
        ..UgcPlayerOpenChestReq::default()
    });

    let level: UgcPlayerTowerLevelUpRsp = answer(UgcPlayerTowerLevelUpReq {
        target_level_config_id: 2,
        entity_id: 13,
        ..UgcPlayerTowerLevelUpReq::default()
    });

    let removed: UgcPlayerTowerRemoveRsp = answer(UgcPlayerTowerRemoveReq {
        entity_id: 13,
        ..UgcPlayerTowerRemoveReq::default()
    });

    let published: PublishUgcDungeonRsp = answer(PublishUgcDungeonReq {
        guid: DUNGEON_GUID,
        ..PublishUgcDungeonReq::default()
    });

    let setting: ChangePublishedUgcDungeonSettingRsp =
        answer(ChangePublishedUgcDungeonSettingReq {
            guid: DUNGEON_GUID,
            is_allow_import: true,
            ..ChangePublishedUgcDungeonSettingReq::default()
        });

    let saved: SaveUgcDungeonDataRsp = answer(SaveUgcDungeonDataReq::default());
    let edited: EditUgcDungeonRsp = answer(EditUgcDungeonReq::default());
    let deployed: SaveUgcDungeonDeploymentRsp = answer(SaveUgcDungeonDeploymentReq::default());
    let unstuck: UgcDungeonExitStuckRsp = answer(UgcDungeonExitStuckReq::default());
    let switched: UgcDungeonSwitchRoomRsp = answer(UgcDungeonSwitchRoomReq::default());
    let replied: UgcDungeonSwitchRoomInviteReplyRsp =
        answer(UgcDungeonSwitchRoomInviteReplyReq::default());
    let restarted: RestartUgcDungeonRsp = answer(RestartUgcDungeonReq::default());
    let back: UgcDungeonBackToEditRsp = answer(UgcDungeonBackToEditReq::default());
    let team: UgcSetUpAvatarTeamRsp = answer(UgcSetUpAvatarTeamReq::default());
    let imported: UgcDungeonImportRsp = answer(UgcDungeonImportReq::default());
    let liked: LikeUgcDungeonRsp = answer(LikeUgcDungeonReq::default());

    assert_eq!(
        (entered.retcode, entered.enter_type),
        (closed, EnterUgcDungeonType::PLAY)
    );
    assert_eq!((added.retcode, added.guid), (closed, 0));
    assert_eq!((deleted.retcode, deleted.guid), (closed, DUNGEON_GUID));
    assert_eq!(
        (room.retcode, room.guid, room.room_id),
        (closed, DUNGEON_GUID, 4)
    );
    assert_eq!(
        (shop.retcode, shop.shop_guid, shop.group_id),
        (closed, 5, 6)
    );
    assert_eq!(shop.shop_pack_info, None);
    assert_eq!(
        (tower.retcode, tower.group_id, tower.tower_guid),
        (closed, 6, 8)
    );
    assert_eq!((tower.target_tower_id, tower.target_tower_state), (0, 0));
    assert_eq!(buff.retcode, closed);
    assert!(buff.buff_id_list.is_empty());

    assert_eq!(
        (chest.retcode, chest.chest_guid, chest.group_id),
        (closed, 12, 6)
    );
    assert_eq!(
        (level.retcode, level.entity_id, level.target_level_config_id),
        (closed, 13, 0)
    );
    assert_eq!((removed.retcode, removed.entity_id), (closed, 13));
    assert_eq!((published.retcode, published.guid), (closed, DUNGEON_GUID));
    assert_eq!(
        (setting.retcode, setting.guid, setting.is_allow_import),
        (closed, DUNGEON_GUID, false)
    );

    let plain = [
        saved.retcode,
        edited.retcode,
        deployed.retcode,
        unstuck.retcode,
        switched.retcode,
        replied.retcode,
        restarted.retcode,
        back.retcode,
        team.retcode,
        imported.retcode,
        liked.retcode,
    ];
    assert_eq!(plain, [closed; 11]);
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

fn handbook_row(id: u32, trigger: WatcherTriggerType, progress: u32) -> BeyondHandbookWatcherRow {
    BeyondHandbookWatcherRow {
        id,
        is_disuse: id == HALL_EDIT,
        trigger_config: TriggerConfig {
            trigger: TypeName::Known(trigger),
            ..TriggerConfig::default()
        },
        progress,
    }
}

/// A restored player past the login hooks, over the 7.2 handbook's client rows and a disused one.
fn handbook_login() -> (Arc<Registry>, World, Entity) {
    let rows = vec![
        handbook_row(SUBSCRIBE, WatcherTriggerType::ClientSubscribeBeyondLevel, 5),
        handbook_row(
            EDIT_PERSONAL,
            WatcherTriggerType::ClientOpenEditBeyondPersonal,
            1,
        ),
        handbook_row(HALL_EDIT, WatcherTriggerType::EnterBeyondHallEdit, 1),
    ];
    let mut pack = test_pack();
    pack.set_activity(ActivityTables {
        beyond_handbook_watchers: Table::from_rows("handbook", rows).unwrap(),
        ..ActivityTables::default()
    });

    let registry = Arc::new(registry());
    let init = WorldInit {
        owner: UID,
        kind: WorldKind::Big,
        seed: 1,
        data: Arc::new(pack),
        now: UnixMillis(1_700_000_000_000),
    };

    let mut world = registry.new_world(&init, &|_| {}).world;
    let player = registry
        .restore_player(&mut world, UID, &SaveEnvelope::default(), WorldRole::Owner)
        .unwrap();
    registry.run_player_hooks(&mut world, PlayerPhase::Login, player);

    (registry, world, player)
}

fn report_type(registry: &Registry, world: &mut World, player: Entity, code: u32) {
    let Some(Handler::Notify(handle)) = registry.handler(WatcherEventTypeNotify::KIND) else {
        panic!("WatcherEventTypeNotify has no notify handler");
    };

    let ctx = HandlerCtx {
        uid: UID,
        player,
        client_seq: ClientSeq(7),
        sent_ms: None,
    };

    let notify = WatcherEventTypeNotify {
        watcher_trigger_type: code,
        add_progress: 1,
        ..WatcherEventTypeNotify::default()
    };

    handle(world, &ctx, notify.into());
}

fn handbook(world: &World, player: Entity, id: u32) -> Option<watcher::WatcherProgress> {
    watcher::progress(world, player, WatcherId::new(WatcherKind::Beyond, id))
}

#[test]
fn a_login_adds_every_handbook_watcher_but_the_disused_one() {
    let (_, world, player) = handbook_login();

    assert_eq!(
        handbook(&world, player, SUBSCRIBE).map(|live| live.cur),
        Some(0)
    );
    assert_eq!(
        handbook(&world, player, EDIT_PERSONAL).map(|live| live.cur),
        Some(0)
    );
    assert!(handbook(&world, player, HALL_EDIT).is_none());
}

#[test]
fn the_clients_subscribe_and_edit_reports_step_the_handbook_watchers() {
    let (registry, mut world, player) = handbook_login();

    report_type(&registry, &mut world, player, SUBSCRIBE_CODE);
    report_type(&registry, &mut world, player, EDIT_PERSONAL_CODE);

    let subscribe = handbook(&world, player, SUBSCRIBE).unwrap();
    let edit = handbook(&world, player, EDIT_PERSONAL).unwrap();
    assert_eq!(
        (subscribe.cur, subscribe.status),
        (1, WatcherStatus::InProgress)
    );
    assert_eq!(edit.status, WatcherStatus::Finished);
}
