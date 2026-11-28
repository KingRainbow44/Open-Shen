//! Profiles: this player's brief for multi, other players' briefs as the client shows them.

use open_shen_common::proto::{BriefStat, PlayerBrief, ShowAvatar};
use open_shen_common::{
    LEY_LINE_BEST_TIME_S, LEY_LINE_DIFFICULTY, LEY_LINE_SCHEDULE_ID, SHOW_AVATAR_DETAILS,
    shows_avatar_details,
};
use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::{self, AvatarCore};
use open_shen_player_core::basic::daily::{DailyRules, boundaries_crossed};
use open_shen_player_core::basic::profile::Profile;
use open_shen_player_core::basic::props::{self, PlayerProp};
use open_shen_proto::game::{
    Birthday, FriendBrief, FriendOnlineState, GetPlayerSocialDetailReq, GetPlayerSocialDetailRsp,
    ProfilePicture, SocialDetail, SocialShowAvatarInfo,
};
use open_shen_resources::ProfilePictureUnlockType;
use open_shen_types::{AvatarId, Retcode, Uid, UnixMillis};
use tracing::warn;

use crate::call::{self, BriefEntry, BriefPurpose, SocialRequest};
use crate::contact::{self, ContactProfile, SERVER_CONTACT_UID};
use crate::showcase::{Showcase, Visibility};

const MAX_DAYS_OFFLINE: u32 = 31;
const CONTACT_LEVEL: u32 = 60;
const CONTACT_WORLD_LEVEL: u32 = 8;

/// What multi stores and other players see of `player`; the game publishes it on each change.
pub fn brief(world: &World, player: Entity) -> PlayerBrief {
    let uid = world.get::<PlayerUid>(player).map_or(0, |uid| uid.0.0);
    let profile = world.get::<Profile>(player).cloned().unwrap_or_default();
    let showcase = world.get::<Showcase>(player).cloned().unwrap_or_default();
    let level = world.get::<PlayerLevel>(player).map_or(0, |level| level.0);
    let world_level = world.get::<WorldLevel>(player).map_or(0, |level| level.0);
    let mp_setting = world
        .get::<PlayerCard>(player)
        .map_or(0, |card| card.0.mp_setting_type.0);
    let details = BriefStat {
        kind: SHOW_AVATAR_DETAILS,
        value: u32::from(showcase.avatar_details == Visibility::Shown),
        ..BriefStat::default()
    };

    PlayerBrief {
        uid,
        level,
        world_level,
        nickname: profile.nickname,
        signature: profile.signature,
        name_card_id: profile.name_card.0,
        head_avatar_id: profile.head_image.avatar_id.0,
        head_costume_id: profile.head_image.costume_id,
        head_picture_id: profile.head_image.picture.0,
        show_avatars: show_avatars(world, player, &showcase.avatars),
        show_name_cards: showcase.name_cards.iter().map(|card| card.0).collect(),
        birthday_month: profile.birthday.map_or(0, |birthday| birthday.month()),
        birthday_day: profile.birthday.map_or(0, |birthday| birthday.day()),
        last_active_ms: world.resource::<WallClock>().now().0,
        mp_setting: u32::try_from(mp_setting).unwrap_or(0),
        stats: vec![details],
        ..PlayerBrief::default()
    }
}

/// Display order; an avatar the roster hides (the pack lacks it) is left out.
fn show_avatars(world: &World, player: Entity, ids: &[AvatarId]) -> Vec<ShowAvatar> {
    let mut shown = Vec::with_capacity(ids.len());
    for &avatar_id in ids {
        let Some(avatar) = avatar::by_id(world, player, avatar_id) else {
            continue;
        };
        let level = world.get::<AvatarCore>(avatar).map_or(0, |core| core.level);
        let costume_id = world
            .get::<AvatarSceneInfo>(avatar)
            .map_or(0, |info| info.0.costume_id);
        shown.push(ShowAvatar {
            avatar_id: avatar_id.0,
            level,
            costume_id,
            ..ShowAvatar::default()
        });
    }

    shown
}

pub(crate) fn friend_brief(
    world: &World,
    brief: &PlayerBrief,
    online: bool,
    remark: &str,
) -> FriendBrief {
    let last_active = UnixMillis(brief.last_active_ms);

    FriendBrief {
        uid: brief.uid,
        nickname: brief.nickname.clone(),
        level: brief.level,
        avatar_id: brief.head_avatar_id,
        world_level: brief.world_level,
        signature: brief.signature.clone(),
        online_state: online_state(online),
        param: param(world, brief, online),
        last_active_time: contact::seconds(last_active),
        name_card_id: brief.name_card_id,
        remark_name: remark.to_owned(),
        show_avatar_info_list: show_avatar_infos(brief),
        profile_picture: Some(picture(brief)),
        is_game_source: true,
        is_mp_mode_available: brief.mp_available,
        ..FriendBrief::default()
    }
}

/// Offline, the days since the last publish, as official `getPlayerOnlineStatus` sets `param`.
fn param(world: &World, brief: &PlayerBrief, online: bool) -> u32 {
    if online {
        return 0;
    }

    let rules = world.get_resource::<DailyRules>().copied();
    let now = world.resource::<WallClock>().now();
    let last_active = UnixMillis(brief.last_active_ms);
    days_offline(last_active, now, rules.unwrap_or_default())
}

/// Local midnights since `last_active`, capped, as official `getPlayerOnlineStatus` counts them.
pub(crate) fn days_offline(last_active: UnixMillis, now: UnixMillis, rules: DailyRules) -> u32 {
    let midnight = DailyRules {
        reset_hour: 0,
        ..rules
    };
    boundaries_crossed(last_active, now, midnight).min(MAX_DAYS_OFFLINE)
}

/// For a notify whose brief multi could not find: the client still learns the uid.
pub(crate) fn bare_brief(uid: Uid) -> FriendBrief {
    FriendBrief {
        uid: uid.0,
        is_game_source: true,
        ..FriendBrief::default()
    }
}

pub(crate) fn social_detail(world: &World, entry: &BriefEntry) -> SocialDetail {
    let brief = &entry.brief;
    // Never absent: the 7.2 client throws on a detail without one, before it takes the name card.
    let birthday = Birthday {
        month: brief.birthday_month,
        day: brief.birthday_day,
        ..Birthday::default()
    };
    SocialDetail {
        uid: brief.uid,
        nickname: brief.nickname.clone(),
        level: brief.level,
        avatar_id: brief.head_avatar_id,
        signature: brief.signature.clone(),
        birthday: Some(birthday),
        world_level: brief.world_level,
        online_state: online_state(entry.online),
        param: param(world, brief, entry.online),
        is_friend: entry.friend,
        name_card_id: brief.name_card_id,
        is_in_blacklist: entry.blocked,
        remark_name: entry.remark.clone(),
        is_show_avatar: shows_avatar_details(brief),
        show_avatar_info_list: show_avatar_infos(brief),
        show_name_card_id_list: brief.show_name_cards.clone(),
        profile_picture: Some(picture(brief)),
        is_mp_mode_available: brief.mp_available,
        ley_line_challenge_last_difficulty: stat(brief, LEY_LINE_DIFFICULTY),
        ley_line_challenge_last_best_time: stat(brief, LEY_LINE_BEST_TIME_S),
        ley_line_challenge_last_schedule_id: stat(brief, LEY_LINE_SCHEDULE_ID),
        ..SocialDetail::default()
    }
}

fn stat(brief: &PlayerBrief, kind: u32) -> u32 {
    let found = brief.stats.iter().find(|stat| stat.kind == kind);
    found.map_or(0, |stat| stat.value)
}

pub(crate) fn on_get_social_detail(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetPlayerSocialDetailReq,
) {
    let uid = Uid(req.uid);
    if uid == ctx.uid {
        let mut own = brief(world, ctx.player);
        own.mp_available = props::prop(world, ctx.player, PlayerProp::IsMpModeAvailable) != 0;
        let own = BriefEntry {
            brief: own,
            online: true,
            ..BriefEntry::default()
        };
        return respond(world, ctx, Ok(social_detail(world, &own)));
    }
    if uid == SERVER_CONTACT_UID {
        let profile = world.resource::<ContactProfile>();
        let picture_id = avatar_picture(world, profile.head_avatar_id);
        let detail = contact_detail(profile, picture_id);
        return respond(world, ctx, Ok(detail));
    }

    let request = SocialRequest::Briefs {
        uids: vec![uid],
        purpose: BriefPurpose::Detail,
    };
    call::call(world, ctx, request);
}

pub(crate) fn on_detail_brief(
    world: &mut World,
    ctx: Option<HandlerCtx>,
    entries: Result<Vec<BriefEntry>, Retcode>,
) {
    let Some(ctx) = ctx else {
        return;
    };
    let detail = entries.and_then(|entries| {
        let found = entries.first().map(|entry| social_detail(world, entry));
        found.ok_or(Retcode::PLAYER_NOT_EXIST)
    });

    respond(world, &ctx, detail);
}

fn respond(world: &mut World, ctx: &HandlerCtx, detail: Result<SocialDetail, Retcode>) {
    let rsp = match detail {
        Ok(detail) => GetPlayerSocialDetailRsp {
            detail_data: Some(detail),
            ..GetPlayerSocialDetailRsp::default()
        },
        Err(retcode) => GetPlayerSocialDetailRsp {
            retcode: retcode.0,
            ..GetPlayerSocialDetailRsp::default()
        },
    };
    world.resource_mut::<Outbox>().respond(ctx, rsp);
}

fn avatar_picture(world: &World, avatar_id: AvatarId) -> u32 {
    let Some(data) = world.get_resource::<GameData>() else {
        return 0;
    };
    let row = data
        .0
        .avatar()
        .profile_pictures
        .iter()
        .filter(|row| row.unlock_type == ProfilePictureUnlockType::ByAvatar)
        .find(|row| row.unlock_param == avatar_id.0);
    let Some(row) = row else {
        warn!(
            "contact avatar {} unlocks no profile picture; the 7.2 card won't open",
            avatar_id.0
        );
        return 0;
    };

    row.id
}

fn contact_detail(profile: &ContactProfile, picture_id: u32) -> SocialDetail {
    let picture = ProfilePicture {
        avatar_id: profile.head_avatar_id.0,
        picture_id,
        ..ProfilePicture::default()
    };
    SocialDetail {
        uid: SERVER_CONTACT_UID.0,
        nickname: profile.nickname.clone(),
        avatar_id: profile.head_avatar_id.0,
        signature: profile.signature.clone(),
        level: CONTACT_LEVEL,
        world_level: CONTACT_WORLD_LEVEL,
        online_state: FriendOnlineState::ONLINE,
        is_friend: true,
        name_card_id: profile.name_card_id,
        profile_picture: Some(picture),
        birthday: Some(Birthday::default()),
        ..SocialDetail::default()
    }
}

fn show_avatar_infos(brief: &PlayerBrief) -> Vec<SocialShowAvatarInfo> {
    let info = |shown: &ShowAvatar| SocialShowAvatarInfo {
        avatar_id: shown.avatar_id,
        level: shown.level,
        costume_id: shown.costume_id,
        ..SocialShowAvatarInfo::default()
    };
    brief.show_avatars.iter().map(info).collect()
}

fn picture(brief: &PlayerBrief) -> ProfilePicture {
    ProfilePicture {
        avatar_id: brief.head_avatar_id,
        costume_id: brief.head_costume_id,
        picture_id: brief.head_picture_id,
        ..ProfilePicture::default()
    }
}

fn online_state(online: bool) -> FriendOnlineState {
    if online {
        FriendOnlineState::ONLINE
    } else {
        FriendOnlineState::DISCONNECT
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_player_core::basic::profile::{
        Birthday as ProfileBirthday, HeadImage, ProfilePictureId,
    };
    use open_shen_player_core::basic::props::PlayerProps;
    use open_shen_player_core::basic::set_prop;
    use open_shen_proto::Packet;
    use open_shen_resources::{AvatarTables, ProfilePictureRow, ResourcePack, Table};
    use open_shen_types::ItemId;

    use super::*;
    use crate::call::{SocialReply, on_social_reply};
    use crate::contact::tests::{UID, world_with_player};
    use crate::testing::{calls, ctx, entry, packets};

    fn detail_rsp(world: &mut World) -> GetPlayerSocialDetailRsp {
        match packets(world).as_slice() {
            [Packet::GetPlayerSocialDetailRsp(rsp)] => (**rsp).clone(),
            other => panic!("one detail response expected, got {other:?}"),
        }
    }

    #[test]
    fn the_brief_carries_the_showcase_in_display_order() {
        let (mut world, player) = world_with_player();
        let profile = Profile {
            nickname: "Lumine".to_owned(),
            signature: "hi".to_owned(),
            head_image: HeadImage {
                avatar_id: AvatarId(10_000_007),
                costume_id: 3,
                ..HeadImage::default()
            },
            name_card: ItemId(210_001),
            birthday: Some(ProfileBirthday::new(2, 29).unwrap()),
            ..Profile::default()
        };
        let showcase = Showcase {
            avatars: Vec::new(),
            avatar_details: Visibility::Shown,
            name_cards: vec![ItemId(210_003), ItemId(210_001), ItemId(210_002)],
        };
        world
            .entity_mut(player)
            .insert((profile, showcase, PlayerLevel(45), WorldLevel(6)));

        let brief = brief(&world, player);

        assert_eq!(brief.uid, UID.0);
        assert_eq!(
            (brief.nickname.as_str(), brief.signature.as_str()),
            ("Lumine", "hi")
        );
        assert_eq!((brief.level, brief.world_level), (45, 6));
        assert_eq!(
            (brief.head_avatar_id, brief.head_costume_id),
            (10_000_007, 3)
        );
        assert_eq!((brief.birthday_month, brief.birthday_day), (2, 29));
        assert_eq!(brief.show_name_cards, [210_003, 210_001, 210_002]);
        assert_eq!(brief.last_active_ms, 1_795_003_200_000);
        assert!(shows_avatar_details(&brief));
    }

    #[test]
    fn friends_and_profile_cards_show_the_worn_picture_and_costume() {
        let (mut world, player) = world_with_player();
        let profile = Profile {
            head_image: HeadImage {
                avatar_id: AvatarId(10_000_007),
                costume_id: 3,
                picture: ProfilePictureId(1),
            },
            ..Profile::default()
        };
        world.entity_mut(player).insert(profile);

        let brief = brief(&world, player);
        let entry = BriefEntry {
            brief: brief.clone(),
            ..BriefEntry::default()
        };

        let expected = ProfilePicture {
            avatar_id: 10_000_007,
            costume_id: 3,
            picture_id: 1,
            ..ProfilePicture::default()
        };
        assert_eq!(brief.head_picture_id, 1);
        let friend = friend_brief(&world, &brief, true, "");
        assert_eq!(friend.profile_picture, Some(expected.clone()));
        let detail = social_detail(&world, &entry);
        assert_eq!(detail.profile_picture, Some(expected));
    }

    #[test]
    fn a_detail_is_filled_from_the_brief_and_the_viewers_relation() {
        let (mut world, player) = world_with_player();
        let other = Uid(100_000_002);
        let req = GetPlayerSocialDetailReq {
            uid: other.0,
            ..GetPlayerSocialDetailReq::default()
        };

        on_get_social_detail(&mut world, &ctx(player), req);
        let [call] = calls(&mut world).try_into().unwrap();
        let mut found = entry(other.0, "Aether", true);
        found.remark = "bro".to_owned();
        found.brief.show_name_cards = vec![210_002];
        found.brief.show_avatars = vec![ShowAvatar {
            avatar_id: 10_000_021,
            level: 90,
            ..ShowAvatar::default()
        }];
        let reply = Ok(SocialReply::Briefs(vec![found]));
        on_social_reply(&mut world, player, call.ctx, call.request.clone(), reply);

        let expected = SocialRequest::Briefs {
            uids: vec![other],
            purpose: BriefPurpose::Detail,
        };
        assert_eq!(call.request, expected);
        let detail = detail_rsp(&mut world).detail_data.unwrap();
        assert_eq!((detail.uid, detail.nickname.as_str()), (other.0, "Aether"));
        assert_eq!(
            (detail.is_friend, detail.remark_name.as_str()),
            (true, "bro")
        );
        assert_eq!(detail.online_state, FriendOnlineState::ONLINE);
        assert_eq!(detail.show_name_card_id_list, [210_002]);
        assert_eq!(detail.show_avatar_info_list[0].level, 90);
        assert!(!detail.is_show_avatar);
    }

    #[test]
    fn the_own_detail_carries_the_players_co_op_availability() {
        let (mut world, player) = world_with_player();
        world.entity_mut(player).insert(PlayerProps::default());
        let own = || GetPlayerSocialDetailReq {
            uid: UID.0,
            ..GetPlayerSocialDetailReq::default()
        };

        set_prop(&mut world, player, PlayerProp::IsMpModeAvailable, 1);
        on_get_social_detail(&mut world, &ctx(player), own());
        let open = detail_rsp(&mut world).detail_data.unwrap();
        set_prop(&mut world, player, PlayerProp::IsMpModeAvailable, 0);
        on_get_social_detail(&mut world, &ctx(player), own());
        let closed = detail_rsp(&mut world).detail_data.unwrap();

        assert!(open.is_mp_mode_available);
        assert!(!closed.is_mp_mode_available);
    }

    #[test]
    fn every_detail_carries_a_birthday_empty_when_unset() {
        let (mut world, player) = world_with_player();
        let own = GetPlayerSocialDetailReq {
            uid: UID.0,
            ..GetPlayerSocialDetailReq::default()
        };
        let contact = GetPlayerSocialDetailReq {
            uid: SERVER_CONTACT_UID.0,
            ..GetPlayerSocialDetailReq::default()
        };
        with_pictures(&mut world, Vec::new());

        on_get_social_detail(&mut world, &ctx(player), own);
        let own = detail_rsp(&mut world).detail_data.unwrap();
        on_get_social_detail(&mut world, &ctx(player), contact);
        let contact = detail_rsp(&mut world).detail_data.unwrap();

        assert_eq!(own.birthday, Some(Birthday::default()));
        assert_eq!(contact.birthday, Some(Birthday::default()));
    }

    fn with_pictures(world: &mut World, rows: Vec<ProfilePictureRow>) {
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_avatar(AvatarTables {
            profile_pictures: Table::from_rows("pictures", rows).unwrap(),
            ..AvatarTables::default()
        });
        world.insert_resource(GameData(Arc::new(pack)));
    }

    #[test]
    fn the_contacts_detail_comes_from_its_profile() {
        let (mut world, player) = world_with_player();
        let picture = |id, unlock_type, unlock_param| ProfilePictureRow {
            id,
            unlock_type,
            unlock_param,
        };
        let rows = vec![
            picture(11, ProfilePictureUnlockType::ByCostume, 200_501),
            picture(2, ProfilePictureUnlockType::ByAvatar, 10_000_007),
            picture(1, ProfilePictureUnlockType::ByAvatar, 10_000_005),
        ];
        with_pictures(&mut world, rows);
        {
            let mut profile = world.resource_mut::<ContactProfile>();
            profile.nickname = "Server".to_owned();
            profile.head_avatar_id = AvatarId(10_000_005);
        }
        let req = GetPlayerSocialDetailReq {
            uid: SERVER_CONTACT_UID.0,
            ..GetPlayerSocialDetailReq::default()
        };

        on_get_social_detail(&mut world, &ctx(player), req);

        assert!(calls(&mut world).is_empty());
        let detail = detail_rsp(&mut world).detail_data.unwrap();
        assert_eq!((detail.uid, detail.nickname.as_str()), (99, "Server"));
        assert!(detail.is_friend);
        assert_eq!((detail.level, detail.world_level), (60, 8));
        let picture = detail.profile_picture.unwrap();
        assert_eq!((picture.avatar_id, picture.picture_id), (10_000_005, 1));
    }

    #[test]
    fn the_contacts_picture_is_zero_when_its_avatar_has_none() {
        let (mut world, player) = world_with_player();
        with_pictures(&mut world, Vec::new());
        world.resource_mut::<ContactProfile>().head_avatar_id = AvatarId(10_000_005);
        let req = GetPlayerSocialDetailReq {
            uid: SERVER_CONTACT_UID.0,
            ..GetPlayerSocialDetailReq::default()
        };

        on_get_social_detail(&mut world, &ctx(player), req);

        let detail = detail_rsp(&mut world).detail_data.unwrap();
        assert_eq!(detail.profile_picture.unwrap().picture_id, 0);
    }

    #[test]
    fn days_offline_count_local_midnights_up_to_31() {
        const DAY_MS: u64 = 86_400_000;
        let last_active = UnixMillis(100 * DAY_MS + 15 * 3_600_000);
        let two_hours_later = UnixMillis(last_active.0 + 2 * 3_600_000);
        let asia = DailyRules {
            timezone: "Asia/Shanghai".parse().unwrap(),
            ..DailyRules::default()
        };
        let utc = DailyRules::default();

        assert_eq!(days_offline(last_active, two_hours_later, asia), 1);
        assert_eq!(days_offline(last_active, two_hours_later, utc), 0);
        let forty_days_later = UnixMillis(last_active.0 + 40 * DAY_MS);
        assert_eq!(days_offline(last_active, forty_days_later, utc), 31);
    }

    #[test]
    fn days_offline_turn_at_the_region_midnight_not_utc_midnight() {
        let america = DailyRules {
            timezone: "Etc/GMT+5".parse().unwrap(),
            ..DailyRules::default()
        };
        // 2026-11-20 23:30 and 2026-11-21 00:30 at UTC-5, both on 2026-11-21 UTC.
        let before_midnight = UnixMillis(1_795_235_400_000);
        let after_midnight = UnixMillis(1_795_239_000_000);

        assert_eq!(days_offline(before_midnight, after_midnight, america), 1);
        assert_eq!(
            days_offline(before_midnight, after_midnight, DailyRules::default()),
            0
        );
    }

    #[test]
    fn only_an_offline_friend_brief_carries_its_days_offline() {
        let (world, _) = world_with_player();
        let mut found = entry(100_000_002, "Aether", true);
        found.brief.last_active_ms = 1_795_003_200_000 - 3 * 86_400_000;

        let offline = friend_brief(&world, &found.brief, false, "");
        let online = friend_brief(&world, &found.brief, true, "");

        assert_eq!(offline.param, 3);
        assert_eq!(online.param, 0);
    }

    #[test]
    fn a_friend_brief_and_a_detail_carry_the_published_co_op_availability() {
        let (world, _) = world_with_player();
        let mut open = entry(100_000_002, "Aether", true);
        open.brief.mp_available = true;
        let closed = entry(100_000_003, "Lumine", true);

        assert!(friend_brief(&world, &open.brief, true, "").is_mp_mode_available);
        assert!(social_detail(&world, &open).is_mp_mode_available);
        assert!(!friend_brief(&world, &closed.brief, true, "").is_mp_mode_available);
        assert!(!social_detail(&world, &closed).is_mp_mode_available);
    }

    #[test]
    fn only_an_offline_players_detail_carries_its_days_offline() {
        let (world, _) = world_with_player();
        let mut online = entry(100_000_002, "Aether", true);
        online.brief.last_active_ms = 1_795_003_200_000 - 2 * 86_400_000;
        let offline = BriefEntry {
            online: false,
            ..online.clone()
        };

        assert_eq!(social_detail(&world, &offline).param, 2);
        assert_eq!(social_detail(&world, &online).param, 0);
    }

    #[test]
    fn a_detail_carries_the_published_stygian_onslaught_record() {
        let (world, _) = world_with_player();
        let mut found = entry(100_000_002, "Aether", true);
        let stat = |kind, value| BriefStat {
            kind,
            value,
            ..BriefStat::default()
        };
        found.brief.stats = vec![
            stat(SHOW_AVATAR_DETAILS, 1),
            stat(LEY_LINE_SCHEDULE_ID, 5_269_013),
            stat(LEY_LINE_DIFFICULTY, 6),
            stat(LEY_LINE_BEST_TIME_S, 95),
        ];

        let detail = social_detail(&world, &found);

        assert_eq!(detail.ley_line_challenge_last_difficulty, 6);
        assert_eq!(detail.ley_line_challenge_last_best_time, 95);
        assert_eq!(detail.ley_line_challenge_last_schedule_id, 5_269_013);
    }

    #[test]
    fn a_detail_without_a_record_leaves_the_stygian_onslaught_part_zero() {
        let (world, _) = world_with_player();
        let found = entry(100_000_002, "Aether", true);

        let detail = social_detail(&world, &found);

        let part = (
            detail.ley_line_challenge_last_difficulty,
            detail.ley_line_challenge_last_best_time,
            detail.ley_line_challenge_last_schedule_id,
        );
        assert_eq!(part, (0, 0, 0));
    }

    #[test]
    fn an_unknown_uid_has_no_detail() {
        let (mut world, player) = world_with_player();
        let request = SocialRequest::Briefs {
            uids: vec![Uid(100_000_009)],
            purpose: BriefPurpose::Detail,
        };

        let empty = Ok(SocialReply::Briefs(Vec::new()));
        on_social_reply(&mut world, player, Some(ctx(player)), request, empty);

        let rsp = detail_rsp(&mut world);
        assert_eq!(rsp.retcode, Retcode::PLAYER_NOT_EXIST.0);
        assert!(rsp.detail_data.is_none());
    }
}
