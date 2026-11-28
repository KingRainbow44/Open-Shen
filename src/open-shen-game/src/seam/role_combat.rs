//! The Theater's act settle: a `DUNGEON_ROLE_COMBAT` dungeon's settle info from feature-role-combat.

use open_shen_ecs::prelude::*;
use open_shen_feature_role_combat::{ActOutcome, on_act_settled};
use open_shen_proto::game::dungeon_settle_notify::Detail;
use open_shen_world_dungeon::{DungeonOutcome, DungeonSettled};

const ROLE_COMBAT_DUNGEON: &str = "DUNGEON_ROLE_COMBAT";

/// The creator's act settle, when the dungeon is a Theater one and a run is going.
pub(super) fn settle_detail(world: &mut World, settled: &DungeonSettled) -> Option<Detail> {
    let data = world.resource::<GameData>().0.clone();
    let row = data.dungeon().dungeons.get(settled.dungeon_id)?;
    if row.dungeon_type != ROLE_COMBAT_DUNGEON {
        return None;
    }
    let player = world
        .resource::<PlayerIndex>()
        .get(settled.result.creator)?;

    let outcome = match settled.result.outcome {
        DungeonOutcome::Success => ActOutcome::Success,
        DungeonOutcome::Fail(_) => ActOutcome::Fail,
        DungeonOutcome::Cancel => ActOutcome::Cancel,
    };
    let use_time = u32::try_from(settled.result.use_time.as_secs()).unwrap_or(u32::MAX);
    let info = on_act_settled(world, player, outcome, use_time)?;

    Some(Detail::RoleCombatSettleInfo(info))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use open_shen_proto::Command;
    use open_shen_proto::game::role_combat_avatar_pick::Detail as PickDetail;
    use open_shen_proto::game::{RoleCombatAvatarPick, RoleCombatSelectAvatarReq};
    use open_shen_resources::{
        DungeonRow, DungeonTables, LocalTime, ResourcePack, RoleCombatAvatarConfigRow,
        RoleCombatScheduleRow, RoleCombatTables, Table,
    };
    use open_shen_types::{AvatarId, ClientSeq, DungeonId, Uid, UnixMillis};
    use open_shen_world_dungeon::{FailReason, SettleResult};

    use super::*;
    use crate::runtime::testing::{LEVEL, first_team, fixture_pack};

    const OWNER: Uid = Uid(1);
    /// 2026-11-18 03:00 UTC, inside the fixture season.
    const NOW: UnixMillis = UnixMillis(1_794_970_800_000);
    const DIFFICULTY: u32 = 127;
    /// The minimal pack's hero, which `first_team` obtains.
    const HERO: AvatarId = AvatarId(10_000_901);
    const ACT: DungeonId = DungeonId(149);
    const REST: DungeonId = DungeonId(156);
    const TOWER: DungeonId = DungeonId(3100);
    const TRIAL: DungeonId = DungeonId(2181);
    const PLAIN: DungeonId = DungeonId(2);

    struct Fixture {
        registry: Arc<Registry>,
        world: World,
        player: Entity,
    }

    fn pack() -> ResourcePack {
        let mut pack = fixture_pack();
        let schedule = RoleCombatScheduleRow {
            schedule_id: 31,
            begin_time: LocalTime::parse("2026-11-01 04:00:00").unwrap(),
            end_time: LocalTime::parse("2026-12-01 03:59:59").unwrap(),
            difficulty_ids: vec![DIFFICULTY],
            avatar_config_id: 1,
        };
        let config = RoleCombatAvatarConfigRow {
            avatar_config_id: 1,
            trial_ids: Vec::new(),
        };
        pack.set_role_combat(RoleCombatTables {
            schedules: Table::from_rows("schedules", vec![schedule]).unwrap(),
            avatar_configs: Table::from_rows("avatar configs", vec![config]).unwrap(),
            ..RoleCombatTables::default()
        });

        let dungeon = |id, dungeon_type: &str| DungeonRow {
            id,
            dungeon_type: dungeon_type.to_owned(),
            ..DungeonRow::default()
        };
        let dungeons = vec![
            dungeon(ACT, "DUNGEON_ROLE_COMBAT"),
            dungeon(REST, "DUNGEON_ROLE_COMBAT_REST"),
            dungeon(TOWER, "DUNGEON_TOWER"),
            dungeon(TRIAL, "DUNGEON_ACTIVITY"),
            dungeon(PLAIN, "DUNGEON_FIGHT"),
        ];
        pack.set_dungeon(DungeonTables {
            dungeons: Table::from_rows("dungeons", dungeons).unwrap(),
            ..DungeonTables::default()
        });
        pack
    }

    /// The owner with the hero, before any cast pick.
    fn fixture() -> Fixture {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(open_shen_feature_role_combat::PLUGIN);
        registrar.persist(LEVEL);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(pack()),
            now: NOW,
        };
        let mut world = registry.new_world(&init, &|_| {}).world;
        let player = registry
            .restore_player(
                &mut world,
                OWNER,
                &SaveEnvelope::default(),
                WorldRole::Owner,
            )
            .unwrap();
        first_team(&mut world, player);

        Fixture {
            registry,
            world,
            player,
        }
    }

    /// Starts a run of the hero through the registered 5537 handler.
    fn started() -> Fixture {
        let mut fixture = fixture();
        let pick = RoleCombatAvatarPick {
            detail: Some(PickDetail::AvatarId(HERO.0)),
            ..RoleCombatAvatarPick::default()
        };
        let req = RoleCombatSelectAvatarReq {
            pick_list: vec![pick],
            difficulty_id: DIFFICULTY,
            ..RoleCombatSelectAvatarReq::default()
        };
        let ctx = HandlerCtx {
            uid: OWNER,
            player: fixture.player,
            client_seq: ClientSeq(1),
            sent_ms: None,
        };

        let registry = fixture.registry.clone();
        let Some(Handler::Notify(handler)) = registry.handler(RoleCombatSelectAvatarReq::KIND)
        else {
            panic!("no notify handler for the cast pick");
        };
        handler(&mut fixture.world, &ctx, req.into());

        fixture
    }

    fn settle(
        fixture: &mut Fixture,
        dungeon_id: DungeonId,
        outcome: DungeonOutcome,
    ) -> Option<Detail> {
        let settled = DungeonSettled {
            scene: fixture.world.spawn_empty().id(),
            dungeon_id,
            result: SettleResult {
                outcome,
                use_time: Duration::from_secs(95),
                close_at: NOW,
                creator: OWNER,
                fail_conds: Vec::new(),
            },
            players: Vec::new(),
        };

        settle_detail(&mut fixture.world, &settled)
    }

    #[test]
    fn a_won_act_in_a_theater_dungeon_attaches_the_settle_info() {
        let mut fixture = started();

        let detail = settle(&mut fixture, ACT, DungeonOutcome::Success);

        let Some(Detail::RoleCombatSettleInfo(info)) = detail else {
            panic!("no Theater settle info: {detail:?}");
        };
        assert_eq!((info.difficulty_id, info.use_time), (DIFFICULTY, 95));
    }

    #[test]
    fn a_lost_or_cancelled_act_attaches_nothing() {
        let mut fixture = started();

        let lost = settle(&mut fixture, ACT, DungeonOutcome::Fail(FailReason::AllDead));
        let quit = settle(&mut fixture, ACT, DungeonOutcome::Cancel);

        assert_eq!(lost, None);
        assert_eq!(quit, None);
    }

    #[test]
    fn the_rest_tower_trial_and_plain_dungeons_get_no_theater_info_during_a_run() {
        let mut fixture = started();

        for dungeon_id in [REST, TOWER, TRIAL, PLAIN] {
            let detail = settle(&mut fixture, dungeon_id, DungeonOutcome::Success);

            assert_eq!(detail, None, "{dungeon_id:?}");
        }
    }

    #[test]
    fn a_won_act_outside_a_run_attaches_nothing() {
        let mut fixture = fixture();

        assert_eq!(settle(&mut fixture, ACT, DungeonOutcome::Success), None);
    }
}
