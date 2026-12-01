//! Monsters the player has seen, official `PlayerSceneComp::monster_seen_set_`.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AddSeenMonsterNotify, AllSeenMonsterNotify, Retcode, SeeMonsterReq, SeeMonsterRsp,
};
use open_shen_types::MonsterId;
use tracing::debug;

use crate::event::{PlayerEventKind, emit_player};

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct SeenMonsters(pub(crate) BTreeSet<MonsterId>);

/// Official `addSeenMonster`: a monster without a row fails, a repeat succeeds with nothing sent.
pub fn add_seen_monster(
    world: &mut World,
    player: Entity,
    monster_id: MonsterId,
) -> Result<(), Retcode> {
    let data = &world.resource::<GameData>().0;
    if data.monster().monsters.get(monster_id).is_none() {
        return Err(Retcode::FAIL);
    }
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return Err(Retcode::FAIL);
    };

    let mut seen = world
        .get::<SeenMonsters>(player)
        .cloned()
        .unwrap_or_default();
    if !seen.0.insert(monster_id) {
        return Ok(());
    }
    world.entity_mut(player).insert(seen);

    emit_player(world, player, PlayerEventKind::MonsterSeen { monster_id });
    let notify = AddSeenMonsterNotify {
        monster_id_list: vec![monster_id.0],
        ..AddSeenMonsterNotify::default()
    };
    send(world, Recipient::Player(uid), notify);

    Ok(())
}

pub(super) fn on_see_monster(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SeeMonsterReq,
) -> SeeMonsterRsp {
    let monster_id = MonsterId(req.monster_id);
    let retcode = match add_seen_monster(world, ctx.player, monster_id) {
        Ok(()) => 0,
        Err(retcode) => {
            debug!("SeeMonsterReq for monster {monster_id} refused: {retcode:?}");
            retcode.0
        }
    };

    SeeMonsterRsp {
        retcode,
        ..SeeMonsterRsp::default()
    }
}

/// Official `notifySeenMonster`, the login burst's `AllSeenMonsterNotify`, sent even when empty.
pub(super) fn notify_all(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let seen = world.get::<SeenMonsters>(player);
    let notify = AllSeenMonsterNotify {
        monster_id_list: seen
            .iter()
            .flat_map(|seen| seen.0.iter())
            .map(|id| id.0)
            .collect(),
        ..AllSeenMonsterNotify::default()
    };
    send(world, Recipient::Player(uid), notify);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::Packet;

    use super::*;
    use crate::basic::testing::Harness;
    use crate::scene_progress::tests::{CRANE, SLIME};

    fn seen(packets: &[Packet]) -> Vec<Vec<u32>> {
        let added = packets.iter().cloned();
        added
            .filter_map(|packet| AddSeenMonsterNotify::try_from(packet).ok())
            .map(|notify| notify.monster_id_list)
            .collect()
    }

    #[test]
    fn a_first_sighting_is_kept_notified_and_raised_once() {
        let mut harness = Harness::spawned();
        let (world, player) = (&mut harness.world, harness.player);

        let first = add_seen_monster(world, player, CRANE);
        let again = add_seen_monster(world, player, CRANE);

        harness.settle();
        assert_eq!((first, again), (Ok(()), Ok(())));
        let kept = harness.world.get::<SeenMonsters>(player).unwrap();
        assert_eq!(kept.0, BTreeSet::from([CRANE]));
        assert_eq!(seen(&harness.sent()), [vec![CRANE.0]]);
        let raised = harness.events().into_iter().filter(|kind| {
            matches!(kind, PlayerEventKind::MonsterSeen { monster_id } if *monster_id == CRANE)
        });
        assert_eq!(raised.count(), 1);
    }

    #[test]
    fn a_monster_without_a_row_fails_and_is_not_kept() {
        let mut harness = Harness::spawned();
        let (world, player) = (&mut harness.world, harness.player);

        let unknown = add_seen_monster(world, player, MonsterId(1));

        assert_eq!(unknown, Err(Retcode::FAIL));
        assert!(world.get::<SeenMonsters>(player).is_none());
        assert!(seen(&harness.sent()).is_empty());
    }

    #[test]
    fn the_request_answers_the_add_s_retcode() {
        let mut harness = Harness::spawned();
        let ctx = harness.ctx();
        let req = |id: MonsterId| SeeMonsterReq {
            monster_id: id.0,
            ..SeeMonsterReq::default()
        };

        let known = on_see_monster(&mut harness.world, &ctx, req(SLIME));
        let unknown = on_see_monster(&mut harness.world, &ctx, req(MonsterId(1)));

        assert_eq!(known.retcode, 0);
        assert_eq!(unknown.retcode, Retcode::FAIL.0);
    }

    #[test]
    fn the_login_notify_lists_every_seen_monster_ascending_and_goes_out_empty() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        notify_all(&mut harness.world, player);
        let empty: Vec<AllSeenMonsterNotify> = harness
            .sent()
            .into_iter()
            .filter_map(|packet| AllSeenMonsterNotify::try_from(packet).ok())
            .collect();
        add_seen_monster(&mut harness.world, player, CRANE).unwrap();
        add_seen_monster(&mut harness.world, player, SLIME).unwrap();
        harness.sent();

        notify_all(&mut harness.world, player);

        let all: Vec<AllSeenMonsterNotify> = harness
            .sent()
            .into_iter()
            .filter_map(|packet| AllSeenMonsterNotify::try_from(packet).ok())
            .collect();
        assert_eq!(empty.len(), 1);
        assert!(empty[0].monster_id_list.is_empty());
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].monster_id_list, [SLIME.0, CRANE.0]);
    }
}
