use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AvatarDataNotify, AvatarFetterInfo, AvatarInfo, AvatarType, PropValue, SceneAvatarInfo,
    prop_value,
};
use open_shen_types::LifeState;

use super::{AvatarCore, AvatarDepots, Roster, props};
use crate::team;

/// The avatar `PropType` numbers of `AvatarInfo.prop_map`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
enum AvatarProp {
    Exp = 1001,
    BreakLevel = 1002,
    SatiationVal = 1003,
    SatiationPenaltyTime = 1004,
    Level = 4001,
}

/// The glider every avatar starts with; owned by every player.
const DEFAULT_FLYCLOAK: u32 = 140_001;
/// Friendship of a new avatar, until friendship exp exists.
const FIRST_FETTER_LEVEL: u32 = 1;

/// `None` when `avatar` is not an avatar.
pub fn avatar_info(world: &World, avatar: Entity) -> Option<AvatarInfo> {
    let avatar_id = world.get::<Avatar>(avatar)?.avatar_id;
    let core = world.get::<AvatarCore>(avatar)?;
    let guid = world.get::<ObjectGuid>(avatar)?.0;
    let props = [
        (AvatarProp::Level, core.level),
        (AvatarProp::Exp, core.exp),
        (AvatarProp::BreakLevel, core.promote_level),
        (AvatarProp::SatiationVal, 0),
        (AvatarProp::SatiationPenaltyTime, 0),
    ];
    Some(AvatarInfo {
        avatar_id: avatar_id.0,
        guid: guid.0,
        prop_map: props
            .into_iter()
            .map(|(prop, value)| (prop as u32, avatar_prop(prop, value)))
            .collect(),
        life_state: LifeState::Alive.code(),
        fight_prop_map: world
            .get::<PropSources>(avatar)
            .map(props::fight_prop_map)
            .unwrap_or_default(),
        skill_depot_id: world
            .get::<AvatarDepots>(avatar)
            .map_or(0, |depots| depots.current.0),
        fetter_info: Some(AvatarFetterInfo {
            exp_level: FIRST_FETTER_LEVEL,
            ..Default::default()
        }),
        avatar_type: AvatarType::FORMAL.0 as u32,
        wearing_flycloak_id: DEFAULT_FLYCLOAK,
        born_time: born_secs(core),
        ..Default::default()
    })
}

pub fn avatar_data_notify(world: &World, player: Entity) -> AvatarDataNotify {
    let avatar_list = world
        .get::<Roster>(player)
        .into_iter()
        .flat_map(|roster| roster.0.values())
        .filter_map(|avatar| avatar_info(world, *avatar))
        .collect();
    let mut notify = AvatarDataNotify {
        avatar_list,
        owned_flycloak_list: vec![DEFAULT_FLYCLOAK],
        ..Default::default()
    };
    team::fill_avatar_data(world, player, &mut notify);
    notify
}

/// The avatar part of the login burst.
pub fn notify_all(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let data = avatar_data_notify(world, player);
    send(world, Recipient::Player(uid), data);
}

/// `AvatarSceneInfo` from the player-owned avatar components.
pub(crate) fn write_scene_info(world: &mut World, avatar: Entity) {
    let Some(info) = avatar_info(world, avatar) else {
        return;
    };
    let uid = owner_of(world, avatar).map_or(0, |(_, uid)| uid.0);
    let scene = SceneAvatarInfo {
        uid,
        avatar_id: info.avatar_id,
        guid: info.guid,
        skill_depot_id: info.skill_depot_id,
        wearing_flycloak_id: info.wearing_flycloak_id,
        born_time: info.born_time,
        ..Default::default()
    };
    let mut entity = world.entity_mut(avatar);
    if entity.get::<AvatarSceneInfo>().map(|current| &current.0) != Some(&scene) {
        entity.insert(AvatarSceneInfo(scene));
    }
}

fn avatar_prop(prop: AvatarProp, value: u32) -> PropValue {
    PropValue {
        r#type: prop as u32,
        val: i64::from(value),
        value: Some(prop_value::Value::Ival(i64::from(value))),
        ..Default::default()
    }
}

/// `born_time` is seconds on the wire.
fn born_secs(core: &AvatarCore) -> u32 {
    u32::try_from(core.born.0 / 1000).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::ActionReasonType;

    use open_shen_protobuf::Message;
    use open_shen_types::{AvatarId, FightProp};

    use super::*;
    use crate::avatar::{AddNotify, ObtainOutcome, by_id, count, obtain};
    use crate::basic::testing::{Harness, NOW, OTHER_AVATAR, TRAVELER_HP};
    use crate::proto::AvatarCompBin;

    fn obtain_other(harness: &mut Harness) -> Entity {
        let player = harness.player;
        let reason = ActionReasonType::ADD_AVATAR;
        let outcome = obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            reason,
            AddNotify::Skip,
        );
        assert!(matches!(outcome, ObtainOutcome::Created { .. }));
        by_id(&harness.world, player, OTHER_AVATAR).unwrap()
    }

    #[test]
    fn avatar_info_carries_the_level_props_and_the_starting_glider() {
        let mut harness = Harness::spawned();
        let avatar = obtain_other(&mut harness);
        let info = avatar_info(&harness.world, avatar).unwrap();
        assert_eq!(info.avatar_id, OTHER_AVATAR.0);
        assert_eq!(info.skill_depot_id, 9003);
        let props: Vec<_> = info
            .prop_map
            .iter()
            .map(|(id, value)| (*id, value.r#type, value.val))
            .collect();
        assert_eq!(
            props,
            [
                (1001, 1001, 0),
                (1002, 1002, 0),
                (1003, 1003, 0),
                (1004, 1004, 0),
                (4001, 4001, 1)
            ]
        );
        assert_eq!(info.life_state, 1);
        let max_hp = info.fight_prop_map[&FightProp::MaxHp.code()];
        assert_eq!(max_hp, TRAVELER_HP);
        assert_eq!(info.fight_prop_map[&FightProp::CurHp.code()], max_hp);
        assert_eq!(info.avatar_type, 1);
        assert_eq!(info.wearing_flycloak_id, 140_001);
        assert_eq!(u64::from(info.born_time), NOW.0 / 1000);
        assert_eq!(info.fetter_info.unwrap().exp_level, 1);
        assert_eq!(avatar_info(&harness.world, harness.player), None);
    }

    #[test]
    fn the_burst_sends_one_avatar_data_notify_with_the_roster() {
        let mut harness = Harness::spawned();
        obtain_other(&mut harness);
        let player = harness.player;
        notify_all(&mut harness.world, player);
        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        assert_eq!(kinds, [MessageKind::AvatarDataNotify]);
        let data = AvatarDataNotify::try_from(sent[0].clone()).unwrap();
        let ids: Vec<_> = data.avatar_list.iter().map(|info| info.avatar_id).collect();
        assert_eq!(ids, [OTHER_AVATAR.0]);
        assert_eq!(data.owned_flycloak_list, [140_001]);
    }

    #[test]
    fn an_avatar_missing_from_the_pack_is_kept_and_hidden() {
        let mut harness = Harness::spawned();
        let avatar = obtain_other(&mut harness);
        let unknown = Avatar {
            avatar_id: AvatarId(42),
        };
        harness.world.entity_mut(avatar).insert(unknown);
        let envelope = harness.snapshot();

        let mut restored = Harness::restored(&envelope, NOW, false);
        assert_eq!(count(&restored.world, restored.player), 0);
        assert_eq!(by_id(&restored.world, restored.player, AvatarId(42)), None);
        let data = avatar_data_notify(&restored.world, restored.player);
        assert!(data.avatar_list.is_empty());

        let resaved = restored.snapshot();
        let blob = &resaved.components[crate::avatar::AVATARS.tag];
        let bin = AvatarCompBin::decode(&blob.data).unwrap();
        let ids: Vec<_> = bin.avatars.iter().map(|avatar| avatar.avatar_id).collect();
        assert_eq!(ids, [42]);
    }
}
