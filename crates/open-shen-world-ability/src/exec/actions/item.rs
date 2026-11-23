use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::Avatar;
use open_shen_resources::{ActionParams, ConfigAction};
use open_shen_types::{ItemId, Uid};
use open_shen_world_combat::original_player;
use tracing::debug;

use crate::exec::{ExecCtx, ExecError};

/// Official `useItemHandler`'s `subItem`: the seam takes at most `count` of the player's material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UseItemFromAbility {
    pub uid: Uid,
    pub item: ItemId,
    pub count: u32,
}

impl Intent for UseItemFromAbility {}

/// Official `useItemHandler`: only an avatar using it on itself; a refusal only logs.
pub(super) fn use_item(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::UseItem(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    if ctx.entity != ctx.target {
        debug!(
            "{}: item {} used on another entity {}",
            ctx.entity, params.item_id, ctx.target
        );
        return Ok(());
    }

    let avatar = ctx.target;
    let uid = world
        .get::<Avatar>(avatar)
        .and_then(|_| original_player(world, avatar));
    let Some(uid) = uid else {
        debug!(
            "{avatar}: item {} used by no player's avatar",
            params.item_id
        );
        return Ok(());
    };

    let used = UseItemFromAbility {
        uid,
        item: params.item_id,
        count: params.item_num,
    };
    request(world, used);

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_resources::{ActionKind, Site, UseItemParams};

    use super::*;
    use crate::exec::testing::{Stage, action, on_added};
    use crate::testing::OWNER;

    const CAT_FOOD: ItemId = ItemId(100_084);

    fn site() -> Site {
        let params = UseItemParams {
            item_id: CAT_FOOD,
            item_num: 1,
        };
        action(ActionKind::UseItem, ActionParams::UseItem(params))
    }

    /// `OWNER` invokes the use on `entity`, aimed at `target`.
    fn used(stage: &mut Stage, entity: Entity, target: Option<Entity>) -> Vec<UseItemFromAbility> {
        let id = stage.ability(entity, vec![(on_added(1), site())], &[]);
        stage.invoke(entity, id, on_added(1), target, AbilityData::default());
        stage.harness.intents::<UseItemFromAbility>()
    }

    #[test]
    fn use_item_requests_the_item_from_the_avatars_player() {
        let mut stage = Stage::new(&[]);
        let avatar = stage.avatar;

        let used = used(&mut stage, avatar, None);

        let expected = UseItemFromAbility {
            uid: OWNER,
            item: CAT_FOOD,
            count: 1,
        };
        assert_eq!(used, [expected]);
    }

    #[test]
    fn use_item_aimed_at_another_entity_requests_nothing() {
        let mut stage = Stage::new(&[]);
        let (avatar, monster) = (stage.avatar, stage.monster);
        let used = used(&mut stage, avatar, Some(monster));
        assert!(used.is_empty());
    }

    #[test]
    fn use_item_on_a_non_avatar_requests_nothing() {
        let mut stage = Stage::new(&[]);
        let monster = stage.monster;
        let used = used(&mut stage, monster, None);
        assert!(used.is_empty());
    }
}
