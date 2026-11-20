//! Profiles: this player's brief for multi, other players' briefs as the client shows them.

use open_shen_common::proto::{BriefStat, PlayerBrief, ShowAvatar};
use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::{self, AvatarCore};
use open_shen_player_core::basic::profile::Profile;
use open_shen_proto::game::{
    Birthday, FriendBrief, FriendOnlineState, GetPlayerSocialDetailReq, GetPlayerSocialDetailRsp,
    ProfilePicture, SocialDetail, SocialShowAvatarInfo,
};
use open_shen_types::{AvatarId, Retcode, Uid, UnixMillis};

use crate::call::{self, BriefEntry, BriefPurpose, SocialRequest};
use crate::contact::{self, ContactProfile, SERVER_CONTACT_UID};
use crate::showcase::{Showcase, Visibility};

/// `BriefStat` kind of the showcase's avatar details: 1 shown, 0 hidden.
pub const SHOW_AVATAR_DETAILS: u32 = 1;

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

pub(crate) fn friend_brief(brief: &PlayerBrief, online: bool, remark: &str) -> FriendBrief {
    FriendBrief {
        uid: brief.uid,
        nickname: brief.nickname.clone(),
        level: brief.level,
        avatar_id: brief.head_avatar_id,
        world_level: brief.world_level,
        signature: brief.signature.clone(),
        online_state: online_state(online),
        last_active_time: contact::seconds(UnixMillis(brief.last_active_ms)),
        name_card_id: brief.name_card_id,
        remark_name: remark.to_owned(),
        show_avatar_info_list: show_avatar_infos(brief),
        profile_picture: Some(picture(brief)),
        is_game_source: true,
        ..FriendBrief::default()
    }
}

/// For a notify whose brief multi could not find: the client still learns the uid.
pub(crate) fn bare_brief(uid: Uid) -> FriendBrief {
    FriendBrief {
        uid: uid.0,
        is_game_source: true,
        ..FriendBrief::default()
    }
}

pub(crate) fn social_detail(entry: &BriefEntry) -> SocialDetail {
    let brief = &entry.brief;
    let birthday = (brief.birthday_month != 0).then(|| Birthday {
        month: brief.birthday_month,
        day: brief.birthday_day,
        ..Birthday::default()
    });
    SocialDetail {
        uid: brief.uid,
        nickname: brief.nickname.clone(),
        level: brief.level,
        avatar_id: brief.head_avatar_id,
        signature: brief.signature.clone(),
        birthday,
        world_level: brief.world_level,
        online_state: online_state(entry.online),
        is_friend: entry.friend,
        name_card_id: brief.name_card_id,
        is_in_blacklist: entry.blocked,
        remark_name: entry.remark.clone(),
        is_show_avatar: shows_avatar_details(brief),
        show_avatar_info_list: show_avatar_infos(brief),
        show_name_card_id_list: brief.show_name_cards.clone(),
        profile_picture: Some(picture(brief)),
        ..SocialDetail::default()
    }
}

pub(crate) fn on_get_social_detail(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetPlayerSocialDetailReq,
) {
    let uid = Uid(req.uid);
    if uid == ctx.uid {
        let own = BriefEntry {
            brief: brief(world, ctx.player),
            online: true,
            ..BriefEntry::default()
        };
        return respond(world, ctx, Ok(social_detail(&own)));
    }
    if uid == SERVER_CONTACT_UID {
        let detail = contact_detail(world.resource::<ContactProfile>());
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
        let found = entries.first().map(social_detail);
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

fn contact_detail(profile: &ContactProfile) -> SocialDetail {
    let picture = ProfilePicture {
        avatar_id: profile.head_avatar_id.0,
        ..ProfilePicture::default()
    };
    SocialDetail {
        uid: SERVER_CONTACT_UID.0,
        nickname: profile.nickname.clone(),
        avatar_id: profile.head_avatar_id.0,
        signature: profile.signature.clone(),
        online_state: FriendOnlineState::ONLINE,
        is_friend: true,
        name_card_id: profile.name_card_id,
        profile_picture: Some(picture),
        ..SocialDetail::default()
    }
}

fn shows_avatar_details(brief: &PlayerBrief) -> bool {
    let stat = brief
        .stats
        .iter()
        .find(|stat| stat.kind == SHOW_AVATAR_DETAILS);
    stat.is_some_and(|stat| stat.value != 0)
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
    use open_shen_player_core::basic::profile::{Birthday as ProfileBirthday, HeadImage};
    use open_shen_proto::Packet;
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
    fn the_contacts_detail_comes_from_its_profile() {
        let (mut world, player) = world_with_player();
        world.resource_mut::<ContactProfile>().nickname = "Server".to_owned();
        let req = GetPlayerSocialDetailReq {
            uid: SERVER_CONTACT_UID.0,
            ..GetPlayerSocialDetailReq::default()
        };

        on_get_social_detail(&mut world, &ctx(player), req);

        assert!(calls(&mut world).is_empty());
        let detail = detail_rsp(&mut world).detail_data.unwrap();
        assert_eq!((detail.uid, detail.nickname.as_str()), (99, "Server"));
        assert!(detail.is_friend);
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
