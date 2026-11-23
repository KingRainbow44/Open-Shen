//! Avatar renames, official `AvatarRenameData`; only a quest renames here.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{AvatarRenameInfo, AvatarRenameInfoNotify};
use open_shen_types::AvatarId;

/// Player entity: official `avatar_rename_data_map_`, owned avatar or not.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct AvatarRenames(pub BTreeMap<AvatarId, AvatarRename>);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AvatarRename {
    pub name: String,
    pub by_quest: bool,
}

/// Official `has_set_by_quest` of the avatar's rename data; false without one.
pub fn renamed_by_quest(world: &World, player: Entity, avatar: AvatarId) -> bool {
    world
        .get::<AvatarRenames>(player)
        .and_then(|renames| renames.0.get(&avatar))
        .is_some_and(|rename| rename.by_quest)
}

/// Official `setAvatarRenameByQuest`'s store; call `notify_renames` after the quest event.
pub fn rename_by_quest(world: &mut World, player: Entity, avatar: AvatarId, name: &str) {
    let rename = AvatarRename {
        name: name.trim().to_owned(),
        by_quest: true,
    };
    let mut player_entity = world.entity_mut(player);
    let mut renames = player_entity
        .entry::<AvatarRenames>()
        .or_default()
        .into_mut();
    renames.0.insert(avatar, rename);
}

/// Official `notifyAvatarRenameData`: every rename in one `AvatarRenameInfoNotify`.
pub fn notify_renames(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let notify = AvatarRenameInfoNotify {
        avatar_rename_list: rename_list(world, player),
        ..Default::default()
    };
    send(world, Recipient::Player(uid), notify);
}

/// Official `AvatarRenameData::toClient` of every entry, by avatar id.
pub(crate) fn rename_list(world: &World, player: Entity) -> Vec<AvatarRenameInfo> {
    let Some(renames) = world.get::<AvatarRenames>(player) else {
        return Vec::new();
    };
    renames
        .0
        .iter()
        .map(|(avatar, rename)| AvatarRenameInfo {
            avatar_id: avatar.0,
            avatar_name: rename.name.clone(),
            ..Default::default()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;

    use super::*;
    use crate::avatar::avatar_data_notify;
    use crate::basic::testing::{Harness, NOW, OTHER_AVATAR};

    const WANDERER: AvatarId = AvatarId(10_000_075);

    fn info(avatar: AvatarId, name: &str) -> AvatarRenameInfo {
        AvatarRenameInfo {
            avatar_id: avatar.0,
            avatar_name: name.to_owned(),
            ..AvatarRenameInfo::default()
        }
    }

    #[test]
    fn a_quest_rename_stores_the_trimmed_name_and_the_notify_lists_every_rename() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        harness.sent();

        rename_by_quest(&mut harness.world, player, OTHER_AVATAR, "Other");
        rename_by_quest(&mut harness.world, player, WANDERER, " Kunikuzushi ");
        let stored_only = harness.sent();
        notify_renames(&mut harness.world, player);

        assert!(stored_only.is_empty());
        assert!(renamed_by_quest(&harness.world, player, WANDERER));
        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        assert_eq!(kinds, [MessageKind::AvatarRenameInfoNotify]);
        let notify = AvatarRenameInfoNotify::try_from(sent[0].clone()).unwrap();
        let expected = [info(WANDERER, "Kunikuzushi"), info(OTHER_AVATAR, "Other")];
        assert_eq!(notify.avatar_rename_list, expected);
    }

    #[test]
    fn an_avatar_nobody_renamed_is_not_renamed_by_quest() {
        let harness = Harness::spawned();

        assert!(!renamed_by_quest(&harness.world, harness.player, WANDERER));
        assert!(rename_list(&harness.world, harness.player).is_empty());
    }

    #[test]
    fn the_avatar_data_notify_lists_the_renames() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        rename_by_quest(&mut harness.world, player, WANDERER, "Kunikuzushi");

        let data = avatar_data_notify(&harness.world, player);
        assert_eq!(data.avatar_rename_list, [info(WANDERER, "Kunikuzushi")]);
    }

    #[test]
    fn renames_round_trip_through_the_save() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        rename_by_quest(&mut harness.world, player, WANDERER, "Kunikuzushi");

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);

        let renames = restored.world.get::<AvatarRenames>(restored.player);
        let expected = AvatarRename {
            name: "Kunikuzushi".to_owned(),
            by_quest: true,
        };
        assert_eq!(renames.unwrap().0.get(&WANDERER), Some(&expected));
    }
}
