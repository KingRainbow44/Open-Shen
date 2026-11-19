//! The friend list: the server contact only, until multi's friend records are read.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    FriendBrief, FriendOnlineState, GetPlayerFriendListReq, GetPlayerFriendListRsp, ProfilePicture,
};

use crate::contact::{ContactProfile, SERVER_CONTACT_UID};

pub(crate) fn on_get_friend_list(
    world: &mut World,
    _: &HandlerCtx,
    _: GetPlayerFriendListReq,
) -> GetPlayerFriendListRsp {
    let contact = contact_brief(world.resource::<ContactProfile>());
    GetPlayerFriendListRsp {
        friend_list: vec![contact],
        ..GetPlayerFriendListRsp::default()
    }
}

/// The fields the official brief fill sets that the contact has.
fn contact_brief(profile: &ContactProfile) -> FriendBrief {
    let picture = ProfilePicture {
        avatar_id: profile.head_avatar_id.0,
        ..ProfilePicture::default()
    };
    FriendBrief {
        uid: SERVER_CONTACT_UID.0,
        nickname: profile.nickname.clone(),
        signature: profile.signature.clone(),
        name_card_id: profile.name_card_id,
        online_state: FriendOnlineState::ONLINE,
        is_game_source: true,
        profile_picture: Some(picture),
        ..FriendBrief::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::{AvatarId, ClientSeq};

    use super::*;
    use crate::contact::tests::{UID, world_with_player};

    #[test]
    fn the_friend_list_holds_the_online_contact_first() {
        let (mut world, player) = world_with_player();
        world.insert_resource(ContactProfile {
            nickname: "Server".to_owned(),
            signature: "Type help".to_owned(),
            head_avatar_id: AvatarId(10_000_005),
            name_card_id: 210_001,
        });
        let ctx = HandlerCtx {
            uid: UID,
            player,
            client_seq: ClientSeq(1),
            sent_ms: None,
        };

        let rsp = on_get_friend_list(&mut world, &ctx, GetPlayerFriendListReq::default());

        assert_eq!(rsp.retcode, 0);
        let [contact] = rsp.friend_list.as_slice() else {
            panic!("only the contact expected");
        };
        assert_eq!(contact.uid, SERVER_CONTACT_UID.0);
        assert_eq!(contact.nickname, "Server");
        assert_eq!(contact.signature, "Type help");
        assert_eq!(contact.online_state, FriendOnlineState::ONLINE);
        assert_eq!(contact.name_card_id, 210_001);
        let picture = contact.profile_picture.as_ref().unwrap();
        assert_eq!(picture.avatar_id, 10_000_005);
        assert!(contact.is_game_source);
    }
}
