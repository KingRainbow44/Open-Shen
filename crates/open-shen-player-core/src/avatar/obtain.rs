use open_shen_ecs::prelude::*;
use open_shen_proto::game::{ActionReasonType, AvatarAddNotify};
use open_shen_types::{AvatarId, Guid, ItemCount};
use tracing::{error, warn};

use super::{AvatarCore, AvatarDepots, Roster, avatar_info, by_id, info, props};
use crate::basic::guid::next_guid;
use crate::event::{PlayerEventKind, emit_player};

#[derive(Debug, PartialEq, Eq)]
pub enum ObtainOutcome {
    Created {
        guid: Guid,
    },
    /// A duplicate; empty until the item grant turns duplicates into constellation items.
    Converted {
        items: Vec<ItemCount>,
    },
    /// No avatar row for the id.
    Unknown,
    /// No guid left for this player, or the guid is taken.
    Failed,
}

/// The official `is_notify`: the born avatar reaches the client in the login burst instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddNotify {
    Send,
    Skip,
}

pub fn obtain(
    world: &mut World,
    player: Entity,
    avatar_id: AvatarId,
    reason: ActionReasonType,
    notify: AddNotify,
) -> ObtainOutcome {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.avatar().avatars.get(avatar_id) else {
        warn!(
            "avatar {} is not in the pack; nothing obtained",
            avatar_id.0
        );
        return ObtainOutcome::Unknown;
    };
    if by_id(world, player, avatar_id).is_some() {
        warn!(
            "avatar {} is already owned; duplicates are not converted yet",
            avatar_id.0
        );
        return ObtainOutcome::Converted { items: Vec::new() };
    }
    let Some(guid) = next_guid(world, player) else {
        return ObtainOutcome::Failed;
    };
    let avatar = match spawn_object(world, player, guid) {
        Ok(avatar) => avatar,
        Err(error) => {
            error!("avatar {} not spawned: {error}", avatar_id.0);
            return ObtainOutcome::Failed;
        }
    };
    let born = world.resource::<WallClock>().now();
    world.entity_mut(avatar).insert((
        Avatar { avatar_id },
        AvatarCore {
            level: 1,
            exp: 0,
            promote_level: 0,
            born,
        },
        AvatarDepots {
            current: row.skill_depot_id,
        },
    ));
    info::write_scene_info(world, avatar);
    props::rebuild_base(world, avatar);
    let mut player_entity = world.entity_mut(player);
    let mut roster = player_entity.entry::<Roster>().or_default().into_mut();
    roster.0.insert(avatar_id, avatar);
    if notify == AddNotify::Send {
        send_add_notify(world, player, avatar);
    }
    emit_player(
        world,
        player,
        PlayerEventKind::AvatarObtained {
            guid,
            avatar_id,
            reason,
        },
    );
    ObtainOutcome::Created { guid }
}

fn send_add_notify(world: &mut World, player: Entity, avatar: Entity) {
    let (Some(uid), Some(info)) = (
        world.get::<PlayerUid>(player).map(|uid| uid.0),
        avatar_info(world, avatar),
    ) else {
        return;
    };
    let notify = AvatarAddNotify {
        avatar: Some(info),
        is_in_team: false,
        ..Default::default()
    };
    send(world, Recipient::Player(uid), notify);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_types::{SkillDepotId, Uid};

    use super::*;
    use crate::avatar::{AvatarCore, AvatarDepots, by_id, count};
    use crate::basic::guid::GuidSeq;
    use crate::basic::testing::{AETHER, Harness, NOW, OTHER_AVATAR, UID};
    use crate::event::PlayerEventKind;

    fn obtain_other(harness: &mut Harness, notify: AddNotify) -> ObtainOutcome {
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        obtain(&mut harness.world, player, OTHER_AVATAR, reason, notify)
    }

    #[test]
    fn a_new_avatar_has_level_one_and_its_depot() {
        let mut harness = Harness::spawned();
        let outcome = obtain_other(&mut harness, AddNotify::Send);
        let guid = Guid::new(UID, 1);
        assert_eq!(outcome, ObtainOutcome::Created { guid });

        let world = &harness.world;
        let avatar = by_id(world, harness.player, OTHER_AVATAR).unwrap();
        assert_eq!(world.get::<ObjectGuid>(avatar), Some(&ObjectGuid(guid)));
        assert_eq!(world.get::<Avatar>(avatar).unwrap().avatar_id, OTHER_AVATAR);
        let core = AvatarCore {
            level: 1,
            exp: 0,
            promote_level: 0,
            born: NOW,
        };
        assert_eq!(world.get::<AvatarCore>(avatar), Some(&core));
        let depots = world.get::<AvatarDepots>(avatar).unwrap();
        assert_eq!(depots.current, SkillDepotId(9003));
        let scene = &world.get::<AvatarSceneInfo>(avatar).unwrap().0;
        assert_eq!((scene.uid, scene.guid), (UID.0, guid.0));
        assert_eq!(scene.skill_depot_id, 9003);
        let sources = world.get::<PropSources>(avatar).unwrap();
        assert!(sources.get(PropSource::Base).is_some());

        let sent = harness.sent();
        assert_eq!(sent.len(), 1);
        let added = AvatarAddNotify::try_from(sent[0].clone()).unwrap();
        assert_eq!(added.avatar.unwrap().guid, guid.0);
        assert!(!added.is_in_team);
        harness.settle();
        let obtained = PlayerEventKind::AvatarObtained {
            guid,
            avatar_id: OTHER_AVATAR,
            reason: ActionReasonType::ADD_AVATAR,
        };
        assert!(harness.events().contains(&obtained));
    }

    #[test]
    fn a_skipped_add_notify_sends_nothing() {
        let mut harness = Harness::spawned();
        let outcome = obtain_other(&mut harness, AddNotify::Skip);
        assert_eq!(
            outcome,
            ObtainOutcome::Created {
                guid: Guid::new(UID, 1)
            }
        );
        let kinds: Vec<_> = harness.sent().iter().map(|packet| packet.kind()).collect();
        assert!(!kinds.contains(&MessageKind::AvatarAddNotify));
    }

    #[test]
    fn an_unknown_avatar_id_creates_nothing() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        let outcome = obtain(
            &mut harness.world,
            player,
            AvatarId(42),
            reason,
            AddNotify::Send,
        );
        assert_eq!(outcome, ObtainOutcome::Unknown);
        assert_eq!(count(&harness.world, player), 0);
        assert_eq!(harness.world.get::<GuidSeq>(player), Some(&GuidSeq(0)));
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_duplicate_leaves_the_roster_as_it_was() {
        let mut harness = Harness::spawned();
        obtain_other(&mut harness, AddNotify::Skip);
        let again = obtain_other(&mut harness, AddNotify::Send);
        assert_eq!(again, ObtainOutcome::Converted { items: Vec::new() });
        assert_eq!(count(&harness.world, harness.player), 1);
        let player = harness.player;
        assert_eq!(harness.world.get::<GuidSeq>(player), Some(&GuidSeq(1)));
    }

    #[test]
    fn an_exhausted_guid_sequence_fails_without_an_avatar() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        harness.world.entity_mut(player).insert(GuidSeq(u32::MAX));
        let outcome = obtain_other(&mut harness, AddNotify::Send);
        assert_eq!(outcome, ObtainOutcome::Failed);
        assert_eq!(count(&harness.world, player), 0);
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_save_with_a_stale_guid_seq_still_obtains_a_fresh_guid() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        obtain_other(&mut harness, AddNotify::Skip);
        harness.world.entity_mut(player).insert(GuidSeq(0));
        let envelope = harness.snapshot();

        let mut restored = Harness::restored(&envelope, NOW, false);
        let player = restored.player;
        let reason = ActionReasonType::ADD_AVATAR;
        let outcome = obtain(&mut restored.world, player, AETHER, reason, AddNotify::Skip);
        let guid = Guid::new(UID, 2);
        assert_eq!(outcome, ObtainOutcome::Created { guid });
    }

    #[test]
    fn rosters_of_two_players_do_not_mix() {
        let mut harness = Harness::spawned();
        let other = harness
            .registry
            .restore_player(
                &mut harness.world,
                Uid(10002),
                &SaveEnvelope::default(),
                WorldRole::Owner,
            )
            .unwrap();
        let reason = ActionReasonType::ADD_AVATAR;
        obtain(&mut harness.world, other, AETHER, reason, AddNotify::Skip);
        assert_eq!(count(&harness.world, harness.player), 0);
        assert_eq!(by_id(&harness.world, harness.player, AETHER), None);
        assert!(by_id(&harness.world, other, AETHER).is_some());
    }
}
