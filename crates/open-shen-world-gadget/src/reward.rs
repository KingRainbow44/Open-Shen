//! General reward gadgets: who may take a gadget's reward, shown on its appear.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::GadgetGeneralRewardInfo;
use open_shen_types::{RewardId, Uid};

/// Official `GroupGadgetGeneralRewardParam`; the appear carries it, only a take notifies.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct GeneralReward {
    pub reward_id: RewardId,
    pub qualified: BTreeSet<Uid>,
    pub remaining: BTreeSet<Uid>,
}

impl GeneralReward {
    /// Every qualified player still to take it.
    pub fn for_players(reward_id: RewardId, players: BTreeSet<Uid>) -> Self {
        Self {
            reward_id,
            remaining: players.clone(),
            qualified: players,
        }
    }
}

pub(crate) fn info(reward: &GeneralReward) -> GadgetGeneralRewardInfo {
    let uids = |set: &BTreeSet<Uid>| set.iter().map(|uid| uid.0).collect();
    GadgetGeneralRewardInfo {
        qualify_uid_list: uids(&reward.qualified),
        remain_uid_list: uids(&reward.remaining),
        ..GadgetGeneralRewardInfo::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        GadgetBornType, GadgetGeneralRewardInfoNotify, SceneEntityInfo, scene_entity_info,
        scene_gadget_info,
    };
    use open_shen_types::Vec3;

    use super::*;
    use crate::GadgetState;
    use crate::gadget::{GadgetSpawn, Interactable, scene_gadget_info, spawn_gadget};
    use crate::testing::{Harness, WORKTOP};

    #[test]
    fn a_general_reward_gadget_shows_its_uids_on_its_appear_without_a_notify() {
        let mut harness = Harness::new(&[]);
        let scene = harness.big_world();
        let spawn = GadgetSpawn {
            entity: None,
            scene,
            gadget_id: WORKTOP,
            pos: Vec3::ZERO,
            rot: Vec3::ZERO,
            born: GadgetBornType::NONE,
            state: GadgetState::DEFAULT,
            interact: Interactable::Enabled,
            owner: None,
            script: None,
            level: 1,
        };
        let gadget = spawn_gadget(&mut harness.world, spawn).unwrap();

        let players = BTreeSet::from([Uid(1), Uid(2)]);
        let reward = GeneralReward::for_players(RewardId(3_031_008), players);
        harness.world.entity_mut(gadget).insert(reward);
        harness.settle();

        assert!(harness.sent::<GadgetGeneralRewardInfoNotify>().is_empty());
        let expected = GadgetGeneralRewardInfo {
            qualify_uid_list: vec![1, 2],
            remain_uid_list: vec![1, 2],
            ..GadgetGeneralRewardInfo::default()
        };
        let mut appear = SceneEntityInfo::default();
        scene_gadget_info(&harness.world, gadget, &mut appear);
        let Some(scene_entity_info::Entity::Gadget(shown)) = appear.entity else {
            panic!("no gadget member");
        };
        let content = Some(scene_gadget_info::Content::GeneralReward(expected));
        assert_eq!(shown.content, content);
    }
}
