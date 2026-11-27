//! Official `PlayerAvatarComp`'s unfinished combat end list (`ServerCombatEndNotify`).

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{ClientRemoveCombatEndModifierNotify, ServerCombatEndNotify};
use open_shen_world_scene::events::TransferFinished;

/// The 7.2 client's `CombatEndType` values the server sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CombatEnd {
    TowerHalfLevelEnd,
    TowerLevelEnd,
    DungeonSettle,
}

impl CombatEnd {
    pub const fn code(self) -> u32 {
        match self {
            Self::TowerHalfLevelEnd => 1,
            Self::TowerLevelEnd => 2,
            Self::DungeonSettle => 3,
        }
    }
}

/// Runtime only, as official's set on the team entity: ends the client has not removed yet.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
struct UnfinishedCombatEnds(BTreeSet<u32>);

/// Official `triggerCombatEnd`: the end joins the list and the whole list goes out.
pub fn trigger(world: &mut World, player: Entity, end: CombatEnd) {
    let Ok(mut entity) = world.get_entity_mut(player) else {
        return;
    };
    let mut ends = entity
        .entry::<UnfinishedCombatEnds>()
        .or_default()
        .into_mut();
    ends.0.insert(end.code());
    notify(world, player);
}

/// Official `onClientFinishedCombatEndList`.
pub(crate) fn on_client_removed(
    world: &mut World,
    ctx: &HandlerCtx,
    notify: ClientRemoveCombatEndModifierNotify,
) {
    let Some(mut ends) = world.get_mut::<UnfinishedCombatEnds>(ctx.player) else {
        return;
    };
    for code in &notify.combat_end_type_list {
        ends.0.remove(code);
    }
}

/// Official `postEnterScene` resends the list after every entry.
pub(crate) fn on_transfer_finished(world: &mut World, finished: &TransferFinished) {
    if let Some(player) = world.resource::<PlayerIndex>().get(finished.uid) {
        notify(world, player);
    }
}

/// Official `tryNotifyUnfinishedCombatEndList`: nothing goes out for an empty list.
fn notify(world: &mut World, player: Entity) {
    let Some(ends) = world.get::<UnfinishedCombatEnds>(player) else {
        return;
    };
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    if ends.0.is_empty() {
        return;
    }

    let notify = ServerCombatEndNotify {
        combat_end_type_list: ends.0.iter().copied().collect(),
        ..ServerCombatEndNotify::default()
    };
    send(world, Recipient::Player(uid), notify);
}

#[cfg(test)]
mod tests {
    use open_shen_types::ClientSeq;
    use open_shen_world_scene::enter::TransferReason;

    use super::*;
    use crate::testing::*;

    fn trigger_as_owner(harness: &mut Harness, end: CombatEnd) {
        let player = harness.player(OWNER);
        trigger(&mut harness.world, player, end);
        harness.settle();
    }

    fn remove(harness: &mut Harness, end: CombatEnd) {
        let ctx = HandlerCtx {
            uid: OWNER,
            player: harness.player(OWNER),
            client_seq: ClientSeq(1),
            sent_ms: None,
        };
        let notify = ClientRemoveCombatEndModifierNotify {
            combat_end_type_list: vec![end.code()],
            ..ClientRemoveCombatEndModifierNotify::default()
        };
        on_client_removed(&mut harness.world, &ctx, notify);
        harness.settle();
    }

    fn lists(harness: &mut Harness) -> Vec<Vec<u32>> {
        let sent = harness.sent::<ServerCombatEndNotify>();
        assert!(sent.iter().all(|(to, _)| *to == Recipient::Player(OWNER)));
        sent.into_iter()
            .map(|(_, notify)| notify.combat_end_type_list)
            .collect()
    }

    #[test]
    fn each_end_sends_every_end_the_client_has_not_removed() {
        let mut harness = Harness::new();

        trigger_as_owner(&mut harness, CombatEnd::DungeonSettle);
        trigger_as_owner(&mut harness, CombatEnd::TowerLevelEnd);
        trigger_as_owner(&mut harness, CombatEnd::TowerLevelEnd);

        assert_eq!(lists(&mut harness), [vec![3], vec![2, 3], vec![2, 3]]);
    }

    #[test]
    fn an_entry_resends_only_the_ends_the_client_has_not_removed() {
        let mut harness = Harness::new();
        trigger_as_owner(&mut harness, CombatEnd::TowerHalfLevelEnd);
        trigger_as_owner(&mut harness, CombatEnd::DungeonSettle);
        lists(&mut harness);

        remove(&mut harness, CombatEnd::TowerHalfLevelEnd);
        harness.enter(OWNER, FIGHT);
        let after_one = lists(&mut harness);
        remove(&mut harness, CombatEnd::DungeonSettle);
        let finished = TransferFinished {
            uid: OWNER,
            scene_id: DUNGEON_SCENE,
            reason: TransferReason::Gm,
        };
        emit(&mut harness.world, finished);
        harness.settle();

        assert_eq!(after_one, [vec![3]]);
        assert!(lists(&mut harness).is_empty());
    }
}
