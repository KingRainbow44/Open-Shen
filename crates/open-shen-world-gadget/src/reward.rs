//! General reward gadgets: who may take a gadget's reward, shown on its appear.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{GadgetGeneralRewardInfo, GadgetGeneralRewardInfoNotify};
use open_shen_types::{RewardId, Uid};
use open_shen_world_scene::ids::InScene;

/// Official `GroupGadgetGeneralRewardParam`; taking it is not built.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct GeneralReward {
    pub reward_id: RewardId,
    pub qualified: BTreeSet<Uid>,
    pub remaining: BTreeSet<Uid>,
    /// The `ActionReasonType` code of the grant.
    pub reason: u32,
}

impl GeneralReward {
    /// Every qualified player still to take it.
    pub fn for_players(reward_id: RewardId, players: BTreeSet<Uid>, reason: u32) -> Self {
        Self {
            reward_id,
            remaining: players.clone(),
            qualified: players,
            reason,
        }
    }
}

/// Sets the reward on a spawned gadget, then tells its scene with `GadgetGeneralRewardInfoNotify`.
pub fn put_general_reward(world: &mut World, gadget: Entity, reward: GeneralReward) {
    let notify = GadgetGeneralRewardInfoNotify {
        general_reward_info: Some(info(&reward)),
        ..GadgetGeneralRewardInfoNotify::default()
    };
    world.entity_mut(gadget).insert(reward);
    let Some(in_scene) = world.get::<InScene>(gadget).copied() else {
        return;
    };

    let to = Recipient::Scene {
        scene: in_scene.scene,
        except: None,
    };
    let notify = GadgetGeneralRewardInfoNotify {
        entity_id: in_scene.id.raw(),
        ..notify
    };
    send(world, to, notify);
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
        GadgetBornType, SceneEntityInfo, scene_entity_info, scene_gadget_info,
    };
    use open_shen_types::Vec3;

    use super::*;
    use crate::GadgetState;
    use crate::gadget::{GadgetSpawn, Interactable, scene_gadget_info, spawn_gadget};
    use crate::testing::{Harness, WORKTOP};

    #[test]
    fn a_general_reward_gadget_shows_its_qualified_and_remaining_uids() {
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
        harness.settle();
        harness.sent::<GadgetGeneralRewardInfoNotify>();

        let players = BTreeSet::from([Uid(1), Uid(2)]);
        let reward = GeneralReward::for_players(RewardId(3_031_008), players, 1503);
        put_general_reward(&mut harness.world, gadget, reward);
        harness.settle();

        let expected = GadgetGeneralRewardInfo {
            qualify_uid_list: vec![1, 2],
            remain_uid_list: vec![1, 2],
            ..GadgetGeneralRewardInfo::default()
        };
        let id = harness.world.get::<InScene>(gadget).unwrap().id;
        let sent = harness.sent::<GadgetGeneralRewardInfoNotify>();
        assert_eq!(sent.len(), 1);
        let (to, notify) = &sent[0];
        assert_eq!(
            *to,
            Recipient::Scene {
                scene,
                except: None
            }
        );
        assert_eq!(notify.entity_id, id.raw());
        assert_eq!(notify.general_reward_info, Some(expected.clone()));
        let mut appear = SceneEntityInfo::default();
        scene_gadget_info(&harness.world, gadget, &mut appear);
        let Some(scene_entity_info::Entity::Gadget(shown)) = appear.entity else {
            panic!("no gadget member");
        };
        let content = Some(scene_gadget_info::Content::GeneralReward(expected));
        assert_eq!(shown.content, content);
    }
}
