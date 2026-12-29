//! The co-op availability, kept as player prop `IS_MP_MODE_AVAILABLE`.

use std::time::Duration;

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::{
    Changed, Component, Entity, Fired, IntoScheduleConfigs, Or, Phase, Registrar, WallClock, World,
};
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::basic::{set_prop, set_prop_and_notify};
use open_shen_player_quest::exec::state::ExecState;
use open_shen_player_quest::state::QuestBook;
use open_shen_world_scene::enter::ScenePresence;

use super::apply::after;
use super::judge::{MpBlock, mp_mode_available};
use crate::login::burst::RANK_MP;

pub(super) fn register(r: &mut Registrar) {
    r.login_notify(RANK_MP, notify_all);
    r.react(|schedule| {
        schedule.add_systems((refresh_changed, time_blocks).in_set(Phase::Player));
    });
}

/// Runtime only: the login burst sent the prop, so a refresh may send a flip.
#[derive(Component)]
struct Sent;

/// Sent whether or not it changed.
fn notify_all(world: &mut World, player: Entity) {
    let available = i64::from(mp_mode_available(world, player).is_ok());
    set_prop_and_notify(world, player, PlayerProp::IsMpModeAvailable, available);
    world.entity_mut(player).insert(Sent);
}

/// The GM `QUEST BLOCK UNLOCK` flag, in memory only, never saved.
#[derive(Component)]
pub(crate) struct QuestBlockUnlocked;

/// GM `QUEST BLOCK UNLOCK`: co-op stops refusing on the started `isMpBlock` quests.
pub(crate) fn unlock_quest_block(world: &mut World, player: Entity) {
    world.entity_mut(player).insert(QuestBlockUnlocked);
    refresh(world, player);
}

/// GM `QUEST BLOCK NORMAL`, which sends no prop flip until the next refresh.
pub(crate) fn normal_quest_block(world: &mut World, player: Entity) {
    world.entity_mut(player).remove::<QuestBlockUnlocked>();
}

/// Recomputes the prop, and `set_prop` notifies only a flip.
fn refresh(world: &mut World, player: Entity) {
    // Before the burst the saved value is stale, and a flip from it would race the login send.
    if world.get::<Sent>(player).is_none() {
        return;
    }

    let available = i64::from(mp_mode_available(world, player).is_ok());
    set_prop(world, player, PlayerProp::IsMpModeAvailable, available);
}

/// The book, not quest events: removing or rolling back a sub quest raises none.
type RefreshFilter = Or<(
    Changed<ScenePresence>,
    Changed<QuestBook>,
    Changed<ExecState>,
    Changed<MpBlock>,
)>;

fn refresh_changed(world: &mut World, changed: &mut QueryState<Entity, RefreshFilter>) {
    let changed: Vec<Entity> = changed.iter(world).collect();
    for player in changed {
        refresh(world, player);
    }
}

/// Official `onMpUpdateTimer` polls every 10 s; a timer at the block's end flips it on time.
fn time_blocks(world: &mut World, changed: &mut QueryState<(Entity, &MpBlock), Changed<MpBlock>>) {
    let now = world.resource::<WallClock>().now();
    let ends: Vec<(Entity, u64)> = changed
        .iter(world)
        .map(|(player, block)| (player, u64::from(block.0) * 1000))
        .filter(|(_, end_ms)| *end_ms > now.0)
        .collect();

    for (player, end_ms) in ends {
        after(
            world,
            player,
            Duration::from_millis(end_ms - now.0),
            0,
            block_ended,
        );
    }
}

fn block_ended(world: &mut World, fired: Fired) {
    refresh(world, fired.owner);
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_ecs::prelude::{
        GameData, Outbox, Registry, Schedule, SettleLimits, fire_due, settle,
    };
    use open_shen_player_quest::state::QuestBook;
    use open_shen_player_quest::{Gate, force_accept, force_fail};
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::PlayerPropNotify;
    use open_shen_resources::{
        MainQuestRow, QuestBanGroup, QuestContent, QuestContentType, QuestTables, ResourcePack,
        SubQuestRow, Table, TypeName,
    };
    use open_shen_types::{MainQuestId, QuestId, Retcode, UnixMillis};
    use open_shen_world_dungeon::def::DungeonKind;
    use open_shen_world_scene::kind::SceneKind;

    use super::*;
    use crate::coop::CoopTimes;
    use crate::coop::judge::{blocking_quests, guest_can_apply, host_takes_guests};
    use crate::coop::testing::{self, GUEST, HOST, NOW, into_dungeon};
    use crate::runtime::testing::{LEVEL, fixture_pack};

    const BLOCKING: QuestId = QuestId(90101);

    /// One react schedule for the whole test: a fresh one sees every component as changed.
    struct Host {
        registry: Arc<Registry>,
        world: World,
        react: Schedule,
        player: Entity,
    }

    impl Host {
        fn placed(registry: Arc<Registry>, data: Option<ResourcePack>) -> Self {
            let mut world = testing::world(&registry, HOST);
            if let Some(data) = data {
                world.insert_resource(GameData(Arc::new(data)));
            }

            let player = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
            let react = registry.build_react();

            Self { registry, world, react, player }
        }

        fn logged_in() -> Self {
            let mut host = Self::placed(testing::registry(), None);
            host.login();

            host
        }

        fn login(&mut self) {
            self.registry.run_login_burst(&mut self.world, self.player);
        }

        fn settle(&mut self) {
            let routes = self.registry.routes();
            let limits = SettleLimits::default();
            settle(&mut self.world, routes, &mut self.react, limits);
        }

        /// Every value of prop 10018 sent so far, one per `PlayerPropNotify` carrying it.
        fn sent(&mut self) -> Vec<i64> {
            let id = PlayerProp::IsMpModeAvailable.id();
            self.world
                .resource_mut::<Outbox>()
                .take()
                .into_iter()
                .filter(|sent| sent.packet.kind() == MessageKind::PlayerPropNotify)
                .filter_map(|sent| {
                    let notify = PlayerPropNotify::try_from(sent.packet).unwrap();
                    notify.prop_map.get(&id).map(|value| value.val)
                })
                .collect()
        }
    }

    /// The fixture pack whose only quest, `BLOCKING`, carries `isMpBlock` and never finishes.
    fn blocking_pack() -> ResourcePack {
        let sub = SubQuestRow { is_mp_block: true, ..SubQuestRow::default() };
        pack_with(sub)
    }

    /// As `blocking_pack`, but the quest carries a `banType` instead of `isMpBlock`.
    fn banned_pack() -> ResourcePack {
        let sub = SubQuestRow {
            ban_type: Some(QuestBanGroup::TransportMap),
            ..SubQuestRow::default()
        };
        pack_with(sub)
    }

    fn pack_with(sub: SubQuestRow) -> ResourcePack {
        let sub = SubQuestRow {
            id: BLOCKING,
            main: MainQuestId(901),
            order: 1,
            finish_cond: vec![QuestContent {
                kind: TypeName::Known(QuestContentType::FinishPlot),
                ..QuestContent::default()
            }],
            ..sub
        };

        let main = MainQuestRow { id: MainQuestId(901), ..MainQuestRow::default() };
        let quests = QuestTables::new(
            Table::from_rows("mains", vec![main]).unwrap(),
            Table::from_rows("subs", vec![sub]).unwrap(),
            Table::default(),
            Table::default(),
        );
        let mut pack = fixture_pack();
        pack.set_quest(quests);

        pack
    }

    fn with_quests() -> Arc<Registry> {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(open_shen_player_quest::PLUGIN);
        registrar.add(crate::coop::plugin());
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);

        Arc::new(registrar.finish().unwrap())
    }

    #[test]
    fn the_login_burst_sends_mp_mode_available() {
        let mut host = Host::logged_in();
        assert_eq!(host.sent(), [1]);
    }

    #[test]
    fn a_plot_dungeon_flips_mp_mode_off_and_leaving_flips_it_back() {
        let mut host = Host::logged_in();
        host.settle();
        host.sent();
        let big_world = *host.world.get::<ScenePresence>(host.player).unwrap();

        into_dungeon(&mut host.world, host.player, DungeonKind::Plot);
        host.settle();
        assert_eq!(host.sent(), [0]);

        host.world.entity_mut(host.player).insert(big_world);
        host.settle();
        assert_eq!(host.sent(), [1]);
    }

    #[test]
    fn a_closed_scene_flips_mp_mode_off_until_its_quest_opens_it() {
        let mut host = Host::logged_in();
        host.settle();
        host.sent();

        testing::into_firmament(&mut host.world, host.player);
        host.settle();
        assert_eq!(host.sent(), [0]);

        testing::open_firmament(&mut host.world, host.player);
        host.settle();
        assert_eq!(host.sent(), [1]);
    }

    #[test]
    fn nothing_is_sent_before_the_login_burst() {
        let mut host = Host::placed(testing::registry(), None);
        host.settle();
        assert!(host.sent().is_empty());

        host.login();
        assert_eq!(host.sent(), [1]);
    }

    #[test]
    fn a_quest_dropped_from_the_book_without_an_event_flips_mp_mode_back() {
        let mut host = Host::placed(with_quests(), Some(blocking_pack()));
        host.login();
        host.settle();
        assert_eq!(host.sent(), [1]);

        force_accept(&mut host.world, host.player, BLOCKING, Gate::Skip).unwrap();
        host.settle();
        assert_eq!(host.sent(), [0]);

        host.world
            .entity_mut(host.player)
            .insert(QuestBook::default());
        host.settle();
        assert_eq!(host.sent(), [1]);
    }

    #[test]
    fn a_running_ban_group_quest_refuses_an_apply_only_with_the_option_on() {
        let mut host = Host::placed(with_quests(), Some(banned_pack()));
        force_accept(&mut host.world, host.player, BLOCKING, Gate::Skip).unwrap();
        host.settle();
        assert_eq!(guest_can_apply(&host.world, host.player, GUEST), Ok(()));

        let times = CoopTimes {
            refuse_quest_banned_apply: true,
            ..CoopTimes::default()
        };

        host.world.insert_resource(times);
        let refused = Err(Retcode::MP_QUEST_BLOCK_MP);
        assert_eq!(guest_can_apply(&host.world, host.player, GUEST), refused);
        assert_eq!(mp_mode_available(&host.world, host.player), Ok(()));

        force_fail(&mut host.world, host.player, BLOCKING).unwrap();
        host.settle();
        assert_eq!(guest_can_apply(&host.world, host.player, GUEST), Ok(()));
    }

    #[test]
    fn the_login_burst_sends_mp_mode_off_while_a_blocking_quest_runs() {
        let mut host = Host::placed(with_quests(), Some(blocking_pack()));
        force_accept(&mut host.world, host.player, BLOCKING, Gate::Skip).unwrap();
        host.login();
        assert_eq!(host.sent(), [0]);
    }

    #[test]
    fn a_failed_blocking_quest_flips_mp_mode_back() {
        let mut host = Host::placed(with_quests(), Some(blocking_pack()));
        host.login();
        host.settle();
        assert_eq!(host.sent(), [1]);

        force_accept(&mut host.world, host.player, BLOCKING, Gate::Skip).unwrap();
        host.settle();
        assert_eq!(host.sent(), [0]);

        force_fail(&mut host.world, host.player, BLOCKING).unwrap();
        host.settle();
        assert_eq!(host.sent(), [1]);
    }

    #[test]
    fn the_gm_quest_block_unlock_lifts_the_quest_block_until_normal() {
        let mut host = Host::placed(with_quests(), Some(blocking_pack()));
        force_accept(&mut host.world, host.player, BLOCKING, Gate::Skip).unwrap();
        host.login();
        assert_eq!(host.sent(), [0]);

        unlock_quest_block(&mut host.world, host.player);
        host.settle();
        assert_eq!(host.sent(), [1]);
        assert_eq!(mp_mode_available(&host.world, host.player), Ok(()));
        assert_eq!(blocking_quests(&host.world, host.player), [BLOCKING.0]);

        normal_quest_block(&mut host.world, host.player);
        host.settle();
        assert!(host.sent().is_empty());
        let blocked = mp_mode_available(&host.world, host.player).map_err(|r| r.retcode);
        assert_eq!(blocked, Err(Retcode::MP_QUEST_BLOCK_MP));

        unlock_quest_block(&mut host.world, host.player);
        into_dungeon(&mut host.world, host.player, DungeonKind::Plot);
        let plot = mp_mode_available(&host.world, host.player).map_err(|r| r.retcode);
        assert_eq!(plot, Err(Retcode::MP_ENTER_MAIN_PLAYER_IN_PLOT));
    }

    #[test]
    fn a_host_with_a_blocking_quest_takes_no_guests() {
        let mut host = Host::placed(with_quests(), Some(blocking_pack()));
        force_accept(&mut host.world, host.player, BLOCKING, Gate::Skip).unwrap();
        let refused = Err(Retcode::MP_MODE_NOT_AVAILABLE);
        assert_eq!(host_takes_guests(&host.world, host.player), refused);
    }

    #[test]
    fn an_operator_block_flips_mp_mode_off_until_it_runs_out_or_is_lifted() {
        let mut host = Host::logged_in();
        host.settle();
        host.sent();
        let end = u32::try_from(NOW.as_secs()).unwrap() + 60;

        host.world.entity_mut(host.player).insert(MpBlock(end));
        host.settle();
        assert_eq!(host.sent(), [0]);

        let later = WallClock::new(UnixMillis(NOW.0 + 60_000));
        host.world.insert_resource(later);
        fire_due(&mut host.world, &mut |_| {});
        host.settle();
        assert_eq!(host.sent(), [1]);

        host.world.entity_mut(host.player).insert(MpBlock(end + 60));
        host.settle();
        assert_eq!(host.sent(), [0]);

        host.world.entity_mut(host.player).insert(MpBlock(0));
        host.settle();
        assert_eq!(host.sent(), [1]);
    }

    #[test]
    fn an_unchanged_availability_sends_no_notify() {
        let mut host = Host::logged_in();
        host.settle();
        assert_eq!(host.sent(), [1]);

        into_dungeon(&mut host.world, host.player, DungeonKind::Fight);
        host.settle();
        assert!(host.sent().is_empty());
    }
}
