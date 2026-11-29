//! The home aggregate: node's claim, the dbgate load and restore, the saves and the release.

use std::sync::Arc;
use std::time::Duration;

use open_shen_data::{DataVersion, SealedBlob};
use open_shen_ecs::persist::{mark_dirty, needs_save, snapshot};
use open_shen_ecs::prelude::{
    Clock, Entity, Fired, PersistError, Repeat, SaveEnvelope, SaveNeed, TimerSpec, World, schedule,
};
use open_shen_transport::catalogue::{dbgate, node};
use open_shen_transport::proto::{ClaimHomeReq, HomeClaimOutcome, LoadHomeReq};
use open_shen_transport::{BrokerError, Context, ServerId};
use open_shen_types::{Retcode, Uid};
use open_shen_world_home::root::home_root;
use open_shen_world_home::{HomeOwnerLeft, restore_home};
use tracing::{debug, error, warn};

use super::home::{HomeClaim, home_save_waits, release};
use super::home_entry::home_key;
use crate::runtime::{RuntimeEnv, WorldCx, WorldError, WorldHandle, defer};
use crate::save::envelope::{EnvelopeError, open_home};
use crate::save::queue::{AfterAck, AggregateKey, SaveBody, SaveJob};

#[derive(Debug, thiserror::Error)]
pub enum HomeError {
    #[error("home of {owner} is hosted on game {game:?}")]
    HostedElsewhere { owner: Uid, game: ServerId },
    #[error("{0} has no saved home")]
    NoHome(Uid),
    #[error("broker: {0}")]
    Broker(#[from] BrokerError),
    #[error("{what} answered retcode {retcode}")]
    Refused { what: &'static str, retcode: i32 },
    #[error("home blob: {0}")]
    Blob(#[from] EnvelopeError),
    #[error("restore: {0}")]
    Restore(#[from] PersistError),
    #[error("world: {0}")]
    World(#[from] WorldError),
}

impl HomeError {
    /// The `TryEnterHomeRsp` retcode this failure answers with.
    pub(crate) fn retcode(&self) -> Retcode {
        match self {
            Self::NoHome(_) => Retcode::HOME_TARGE_PLAYER_HAS_NO_HOME,
            _ => Retcode::FAIL,
        }
    }
}

type SavedHome = (DataVersion, Arc<SaveEnvelope>);

/// Claims, loads and restores `owner`'s home into a new world; the owner's lock is held.
pub(super) async fn host(
    env: &RuntimeEnv,
    owner: Uid,
    has_facts: bool,
) -> Result<WorldHandle, HomeError> {
    let epoch = claim(env, owner).await?;
    env.homes.claimed(owner, epoch);

    let hosted = load_and_restore(env, owner, epoch, has_facts).await;
    if hosted.is_err() && !home_save_waits(env, owner) {
        release(env, owner, epoch).await;
    }

    hosted
}

/// `R.node.home.claim`: the epoch when granted to this game.
async fn claim(env: &RuntimeEnv, owner: Uid) -> Result<u64, HomeError> {
    const WHAT: &str = "node's home claim";
    let route = env.broker.route(&node::HOME_CLAIM);
    let request = ClaimHomeReq {
        owner_uid: owner.0,
        ..ClaimHomeReq::default()
    };
    let context = Context::for_player(owner);
    let rsp = env.broker.request(&route, &request, &context).await?;
    if rsp.retcode != Retcode::SUCC.0 {
        let retcode = rsp.retcode;
        return Err(HomeError::Refused {
            what: WHAT,
            retcode,
        });
    }

    let refused = HomeError::Refused {
        what: WHAT,
        retcode: Retcode::FAIL.0,
    };
    match rsp.outcome {
        HomeClaimOutcome::GRANTED => Ok(rsp.home_epoch),
        HomeClaimOutcome::HOSTED_ELSEWHERE => match ServerId::new(rsp.game_id) {
            Some(game) => Err(HomeError::HostedElsewhere { owner, game }),
            None => Err(refused),
        },
        _ => Err(refused),
    }
}

async fn load_and_restore(
    env: &RuntimeEnv,
    owner: Uid,
    epoch: u64,
    has_facts: bool,
) -> Result<WorldHandle, HomeError> {
    let (version, envelope) = match load(env, owner).await? {
        Some(saved) => saved,
        None if has_facts => (DataVersion(0), Arc::default()),
        None => return Err(HomeError::NoHome(owner)),
    };

    let home = env.directory.get_or_start(home_key(owner), env);
    let claim = HomeClaim {
        owner,
        epoch,
        version,
    };
    let restored = match home.run(move |cx| restore(cx, claim, &envelope)).await {
        Ok(restored) => restored.map_err(HomeError::from),
        Err(error) => Err(error.into()),
    };
    if let Err(error) = restored {
        home.shutdown().await;
        return Err(error);
    }

    Ok(home)
}

/// The newest home save still queued here, else dbgate's row; `None` for a home never saved.
async fn load(env: &RuntimeEnv, owner: Uid) -> Result<Option<SavedHome>, HomeError> {
    let queued = env.saves.with_latest(owner, |jobs| queued_home(&jobs));
    if queued.is_some() {
        return Ok(queued);
    }

    let route = env.broker.route(&dbgate::HOME_LOAD);
    let request = LoadHomeReq {
        owner_uid: owner.0,
        ..LoadHomeReq::default()
    };
    let context = Context::for_player(owner);
    let rsp = env.broker.request(&route, &request, &context).await?;
    if rsp.retcode != Retcode::SUCC.0 {
        let what = "dbgate's home load";
        return Err(HomeError::Refused {
            what,
            retcode: rsp.retcode,
        });
    }
    if !rsp.exists {
        return Ok(None);
    }

    let envelope = open_home(owner, &SealedBlob::from_stored(rsp.blob))?;

    Ok(Some((DataVersion(rsp.data_version), Arc::new(envelope))))
}

fn queued_home(jobs: &[&SaveJob]) -> Option<SavedHome> {
    jobs.iter().find_map(|job| match (job.key, &job.body) {
        (AggregateKey::Home(_), SaveBody::Home(envelope)) => Some((job.version, envelope.clone())),
        _ => None,
    })
}

fn restore(
    cx: &mut WorldCx<'_>,
    claim: HomeClaim,
    envelope: &SaveEnvelope,
) -> Result<(), PersistError> {
    let root = restore_home(cx.world, cx.registry.persist(), envelope)?;
    cx.world.insert_resource(claim);

    let every = cx.env().login.config.home_save_interval();
    schedule_saves(cx.world, root, every);

    Ok(())
}

/// Repeats until the root goes with the world.
fn schedule_saves(world: &mut World, root: Entity, every: Duration) {
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: every,
        repeat: Repeat::Every(every),
        owner: root,
        callback: save_fired,
        payload: 0,
    };
    if let Err(error) = schedule(world, spec) {
        warn!("home save timer not scheduled: {error}");
    }
}

fn save_fired(world: &mut World, _: Fired) {
    defer(world, save_if_dirty);
}

/// A dirty home at its claim's version plus one, for the save timer.
pub(crate) fn save_if_dirty(cx: &mut WorldCx<'_>) {
    let Some(root) = home_root(cx.world) else {
        return;
    };
    if needs_save(cx.world, cx.registry.persist(), root) == SaveNeed::Dirty {
        save_home(cx, AfterAck::Nothing);
    }
}

/// 052's owner leave, official `onOwnerPlayerLeave`'s refreshed card saved without the timer.
pub(crate) fn owner_left(world: &mut World, _: &HomeOwnerLeft) {
    defer(world, save_if_dirty);
}

/// The world task's stop: saved whatever its state, node's claim released after the ack.
pub(crate) fn on_stop(cx: &mut WorldCx<'_>) {
    save_home(cx, AfterAck::ReleaseHome);
}

/// Nothing for a home world never restored, as it holds no claim.
fn save_home(cx: &mut WorldCx<'_>, after_ack: AfterAck) {
    let claim = cx.world.get_resource::<HomeClaim>().copied();
    let (Some(mut claim), Some(root)) = (claim, home_root(cx.world)) else {
        return;
    };
    let outcome = match snapshot(cx.world, cx.registry.persist(), root) {
        Ok(outcome) => outcome,
        Err(error) => return error!("home of {} could not be saved: {error}", claim.owner),
    };

    claim.version.0 += 1;
    cx.world.insert_resource(claim);
    cx.env().saves.submit(SaveJob {
        key: AggregateKey::Home(claim.owner),
        version: claim.version,
        body: SaveBody::Home(Arc::new(outcome.envelope)),
        after_ack,
    });
}

/// A refused save goes out again with the next one, if the home still runs here.
pub(crate) fn redirty(env: &RuntimeEnv, owner: Uid) {
    let Some(home) = env.directory.get(home_key(owner)) else {
        return;
    };
    env.login.spawn(async move {
        let dirtied = home.run(|cx| {
            if let Some(root) = home_root(cx.world) {
                mark_dirty(cx.world, root);
            }
        });
        if let Err(error) = dirtied.await {
            debug!("marking the home of {owner} dirty failed: {error}");
        }
    });
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use open_shen_ecs::persist::{SchemaVersion, StoredBlob};
    use open_shen_ecs::prelude::{Registrar, Registry, WallClock, spawn_player};
    use open_shen_proto::Packet;
    use open_shen_transport::proto::{DropHomeNotify, ReleaseHomeNotify};
    use open_shen_transport::tunnel::TunnelEvent;
    use open_shen_types::{AccountId, ItemId, PermissionSet, SceneId, UnixMillis, Vec3};
    use open_shen_world_home::arrangement::{BlockArrangement, Furniture, Pose, SceneArrangement};
    use open_shen_world_home::module::{HomeModules, ModuleState};
    use open_shen_world_home::root::{HomeLevel, home_root};
    use open_shen_world_scene::enter::{ArrivalFrom, TransferReason};
    use tokio::sync::mpsc;

    use super::*;
    use crate::config::LoginSaveConfig;
    use crate::coop::admit::AllowedGuests;
    use crate::coop::home::{on_conflicting_homes, on_drop, unload_dropped};
    use crate::coop::home_entry::{home_admits, home_key, start_home};
    use crate::coop::{Return, Target};
    use crate::login::{LoginEpoch, OnlineEntry};
    use crate::runtime::testing::{
        Gate, HOME_EPOCH, Homes, LEVEL, Link, env_on, fixture_pack, game_broker, spawn_reader,
        until, within,
    };
    use crate::runtime::{Route, RuntimeConfig};
    use crate::save::envelope::{open_home, seal_home};
    use crate::save::queue::SaveEvent;
    use crate::seam::home_world::OwnerFacts;

    const OWNER: Uid = Uid(10001);
    const VISITOR: Uid = Uid(10002);
    const STRANGER: Uid = Uid(10003);

    fn registry() -> Registry {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(open_shen_world_home::PLUGIN);
        registrar.add(open_shen_feature_home::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);
        registrar.finish().unwrap()
    }

    async fn hosting() -> (RuntimeEnv, Homes) {
        hosting_with(LoginSaveConfig::default()).await
    }

    /// A game with node's claims and dbgate's home rows faked, its save events handled.
    async fn hosting_with(login: LoginSaveConfig) -> (RuntimeEnv, Homes) {
        let (bus, broker) = game_broker();
        let homes = Homes::serve(&bus).await;
        let config = RuntimeConfig::default();
        let (mut env, events) = env_on(registry(), config, broker, login);
        env.data = Arc::new(fixture_pack());
        tokio::spawn(handle_save_events(env.clone(), events));
        (env, homes)
    }

    async fn handle_save_events(env: RuntimeEnv, events: mpsc::Receiver<SaveEvent>) {
        crate::login::node::run_save_events(env, events).await;
    }

    fn release() -> ReleaseHomeNotify {
        ReleaseHomeNotify {
            owner_uid: OWNER.0,
            home_epoch: HOME_EPOCH,
            ..ReleaseHomeNotify::default()
        }
    }

    fn furnished() -> HomeModules {
        let chair = Furniture {
            furniture_id: ItemId(363_101),
            pose: Pose {
                pos: Vec3::new(10.0, 200.0, -30.0),
                rot: Vec3::new(0.0, 90.0, 0.0),
            },
            guid: 5,
            ..Furniture::default()
        };
        let block = BlockArrangement {
            block_id: 1,
            unlocked: true,
            deployed: vec![chair],
            ..BlockArrangement::default()
        };
        let exterior = SceneArrangement {
            scene_id: SceneId(2001),
            blocks: BTreeMap::from([(1, block)]),
            ..SceneArrangement::default()
        };
        let module = ModuleState {
            module_id: 1,
            exterior: SceneId(2001),
            room_scene: SceneId(2002),
            scenes: BTreeMap::from([(SceneId(2001), exterior)]),
        };
        HomeModules {
            current: Some(1),
            modules: BTreeMap::from([(1, module)]),
        }
    }

    async fn claim_of(home: &WorldHandle) -> Option<HomeClaim> {
        let claim = home.run(|cx| cx.world.get_resource::<HomeClaim>().copied());
        claim.await.unwrap()
    }

    async fn edit(home: &WorldHandle, modules: HomeModules, level: HomeLevel) {
        let edited = home.run(move |cx| {
            let root = home_root(cx.world).unwrap();
            cx.world.entity_mut(root).insert((modules, level));
        });
        edited.await.unwrap();
    }

    async fn stop(home: WorldHandle) {
        home.shutdown().await;
        within(home.finished()).await;
    }

    fn row_version(homes: &Homes) -> Option<u32> {
        homes.row(OWNER).map(|(version, _)| version)
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_home_is_claimed_at_version_zero_with_the_owners_facts() {
        let (env, homes) = hosting().await;

        let home = start_home(&env, OWNER, Some(OwnerFacts::default()))
            .await
            .unwrap();

        let expected = HomeClaim {
            owner: OWNER,
            epoch: HOME_EPOCH,
            version: DataVersion(0),
        };
        assert_eq!(claim_of(&home).await, Some(expected));
        assert_eq!(homes.claims(), 1);
        assert_eq!(env.homes.claims_held(), [(OWNER, HOME_EPOCH)]);
    }

    #[tokio::test(start_paused = true)]
    async fn an_offline_owner_without_a_saved_home_has_none_and_the_claim_is_released() {
        let (env, mut homes) = hosting().await;

        let started = start_home(&env, OWNER, None).await;

        let Err(error) = started else {
            panic!("a home with no row and no facts started");
        };
        assert!(matches!(error, HomeError::NoHome(owner) if owner == OWNER));
        assert_eq!(error.retcode(), Retcode::HOME_TARGE_PLAYER_HAS_NO_HOME);
        assert_eq!(homes.next_release().await, release());
        assert!(env.homes.claims_held().is_empty());
        assert!(env.directory.get(home_key(OWNER)).is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_home_hosted_on_another_game_is_not_started_here() {
        let (env, homes) = hosting().await;
        homes.hosted_elsewhere(OWNER, 2);

        let started = start_home(&env, OWNER, Some(OwnerFacts::default())).await;

        let game = ServerId::new(2).unwrap();
        assert!(matches!(
            started,
            Err(HomeError::HostedElsewhere { owner, game: host }) if owner == OWNER && host == game
        ));
        assert!(env.directory.get(home_key(OWNER)).is_none());
        assert!(env.homes.claims_held().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_dirty_home_saves_one_version_up_and_a_clean_one_not_at_all() {
        let (env, homes) = hosting().await;
        let home = start_home(&env, OWNER, Some(OwnerFacts::default()))
            .await
            .unwrap();

        home.run(save_if_dirty).await.unwrap();
        until(|| row_version(&homes) == Some(1)).await;
        home.run(save_if_dirty).await.unwrap();
        let clean = claim_of(&home).await.unwrap().version;
        edit(&home, furnished(), HomeLevel { level: 4, exp: 9 }).await;
        home.run(save_if_dirty).await.unwrap();
        until(|| row_version(&homes) == Some(2)).await;

        assert_eq!(clean, DataVersion(1));
        assert_eq!(claim_of(&home).await.unwrap().version, DataVersion(2));
    }

    #[tokio::test(start_paused = true)]
    async fn the_owner_leaving_saves_a_changed_home_without_waiting_for_the_timer() {
        let (env, homes) = hosting().await;
        let home = start_home(&env, OWNER, Some(OwnerFacts::default()))
            .await
            .unwrap();
        home.run(save_if_dirty).await.unwrap();
        until(|| row_version(&homes) == Some(1)).await;
        let entered = home.run(|cx| spawn_player(cx.world, OWNER).map(|_| ()));
        entered.await.unwrap().unwrap();
        edit(&home, furnished(), HomeLevel { level: 4, exp: 9 }).await;

        let left = home.run(|cx| cx.registry.extract_player(cx.world, OWNER).is_ok());
        left.await.unwrap();
        until(|| row_version(&homes) == Some(2)).await;

        assert_eq!(claim_of(&home).await.unwrap().version, DataVersion(2));
    }

    #[tokio::test(start_paused = true)]
    async fn the_stop_save_releases_the_claim_only_once_acknowledged() {
        let (env, mut homes) = hosting().await;
        homes.hold_saves();
        let home = start_home(&env, OWNER, Some(OwnerFacts::default()))
            .await
            .unwrap();

        stop(home).await;
        let save = homes.next_save().await;
        let early = homes.no_release().await;
        homes.write(save).await;

        assert!(early, "released before the save landed");
        assert_eq!(homes.next_release().await, release());
        assert!(env.homes.claims_held().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_furnished_realm_saved_at_its_stop_keeps_its_layout_when_loaded_again() {
        let (env, mut homes) = hosting().await;
        let home = start_home(&env, OWNER, Some(OwnerFacts::default()))
            .await
            .unwrap();
        let level = HomeLevel { level: 5, exp: 30 };
        edit(&home, furnished(), level).await;

        stop(home).await;
        assert_eq!(homes.next_release().await, release());
        let (version, blob) = homes.row(OWNER).unwrap();
        let blob = open_shen_data::SealedBlob::from_stored(blob);
        let saved = open_home(OWNER, &blob).unwrap();
        let home = start_home(&env, OWNER, None).await.unwrap();

        let loaded = home.run(|cx| {
            let root = home_root(cx.world).unwrap();
            let modules = cx.world.get::<HomeModules>(root).cloned();
            (modules, cx.world.get::<HomeLevel>(root).copied())
        });
        let (modules, loaded_level) = loaded.await.unwrap();
        assert_eq!(version, 1);
        assert!(saved.components.contains_key("world-home/scene"));
        assert_eq!(modules, Some(furnished()));
        assert_eq!(loaded_level, Some(level));
        assert_eq!(claim_of(&home).await.unwrap().version, DataVersion(1));
    }

    #[tokio::test(start_paused = true)]
    async fn a_home_started_again_before_its_stop_save_landed_takes_the_queued_save() {
        let (env, mut homes) = hosting().await;
        homes.hold_saves();
        let home = start_home(&env, OWNER, Some(OwnerFacts::default()))
            .await
            .unwrap();
        let level = HomeLevel { level: 3, exp: 1 };
        edit(&home, furnished(), level).await;
        stop(home).await;

        let again = start_home(&env, OWNER, None).await.unwrap();
        let save = homes.next_save().await;
        homes.write(save).await;

        let loaded = again.run(|cx| {
            let root = home_root(cx.world).unwrap();
            cx.world.get::<HomeLevel>(root).copied()
        });
        assert_eq!(loaded.await.unwrap(), Some(level));
        assert_eq!(claim_of(&again).await.unwrap().version, DataVersion(1));
        assert!(
            homes.no_release().await,
            "released while a new home world runs"
        );
        assert_eq!(env.homes.claims_held(), [(OWNER, HOME_EPOCH)]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_release_waits_for_the_stop_save_queued_behind_the_acked_one() {
        let (env, mut homes) = hosting().await;
        homes.hold_saves();
        let home = start_home(&env, OWNER, Some(OwnerFacts::default()))
            .await
            .unwrap();
        stop(home).await;
        let first = homes.next_save().await;
        let again = start_home(&env, OWNER, None).await.unwrap();
        stop(again).await;

        homes.write(first).await;
        let early = homes.no_release().await;
        let second = homes.next_save().await;
        homes.write(second).await;

        assert!(early, "released while the newer stop save waited");
        assert_eq!(homes.next_release().await, release());
        assert!(env.homes.claims_held().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_release_waits_for_an_unlisted_home_to_queue_its_stop_save() {
        let (env, mut homes) = hosting().await;
        homes.hold_saves();
        let home = start_home(&env, OWNER, Some(OwnerFacts::default()))
            .await
            .unwrap();
        stop(home).await;
        let first = homes.next_save().await;
        let again = start_home(&env, OWNER, None).await.unwrap();
        assert!(
            env.directory
                .unlist_if(home_key(OWNER), again.id(), |_| true)
        );

        homes.write(first).await;
        let early = homes.no_release().await;
        stop(again).await;
        let second = homes.next_save().await;
        homes.write(second).await;

        assert!(
            early,
            "released before the unlisted home queued its stop save"
        );
        assert_eq!(homes.next_release().await, release());
    }

    #[tokio::test(start_paused = true)]
    async fn a_queued_stop_save_that_fails_to_restore_keeps_the_claim_until_it_lands() {
        let (env, mut homes) = hosting().await;
        homes.hold_saves();
        let broken = StoredBlob {
            schema: SchemaVersion(u16::MAX),
            data: Arc::from([0xff_u8; 4]),
        };
        let envelope = SaveEnvelope {
            components: BTreeMap::from([("world-home/scene".to_owned(), broken)]),
        };
        env.saves.submit(SaveJob {
            key: AggregateKey::Home(OWNER),
            version: DataVersion(1),
            body: SaveBody::Home(Arc::new(envelope)),
            after_ack: AfterAck::ReleaseHome,
        });

        let started = start_home(&env, OWNER, None).await;
        let early = homes.no_release().await;
        let save = homes.next_save().await;
        homes.write(save).await;

        assert!(matches!(started, Err(HomeError::Restore(_))));
        assert!(early, "released while the queued stop save waited");
        assert_eq!(homes.next_release().await, release());
        assert!(env.homes.claims_held().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_foreign_stop_save_drops_the_claim() {
        let (env, mut homes) = hosting().await;
        let home = start_home(&env, OWNER, Some(OwnerFacts::default()))
            .await
            .unwrap();
        homes.set_row(OWNER, 20, Vec::new());

        stop(home).await;

        assert_eq!(homes.next_release().await, release());
        assert!(env.homes.claims_held().is_empty());
    }

    fn dropped() -> DropHomeNotify {
        DropHomeNotify {
            owner_uid: OWNER.0,
            home_epoch: HOME_EPOCH,
            ..DropHomeNotify::default()
        }
    }

    /// A furnished home with a visitor inside, so a stop would have saved it.
    async fn visited_home(env: &RuntimeEnv) -> WorldHandle {
        let home = start_home(env, OWNER, Some(OwnerFacts::default()))
            .await
            .unwrap();
        edit(&home, furnished(), HomeLevel { level: 4, exp: 9 }).await;
        let visited = home.run(|cx| spawn_player(cx.world, VISITOR).map(|_| ()));
        visited.await.unwrap().unwrap();
        home
    }

    #[tokio::test(start_paused = true)]
    async fn a_dropped_home_with_this_epoch_is_unloaded_without_a_save_or_a_release() {
        let (env, mut homes) = hosting().await;
        let home = visited_home(&env).await;

        on_drop(&env, dropped()).await;
        within(home.finished()).await;

        assert!(
            homes.no_release().await,
            "a dropped home released node's claim"
        );
        assert_eq!(row_version(&homes), None);
        assert!(env.homes.claims_held().is_empty());
        assert!(env.directory.get(home_key(OWNER)).is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_home_lost_in_the_reannounce_reply_is_unloaded_without_a_save() {
        let (env, mut homes) = hosting().await;
        let home = visited_home(&env).await;

        on_conflicting_homes(&env, &[OWNER.0]);
        within(home.finished()).await;

        assert!(
            homes.no_release().await,
            "a lost home released node's claim"
        );
        assert_eq!(row_version(&homes), None);
        assert!(env.homes.claims_held().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_home_drop_naming_another_epoch_leaves_the_home_running() {
        let (env, _homes) = hosting().await;
        let home = visited_home(&env).await;
        let stale = DropHomeNotify {
            home_epoch: HOME_EPOCH + 1,
            ..dropped()
        };

        on_drop(&env, stale).await;

        assert!(claim_of(&home).await.is_some());
        assert_eq!(env.homes.claims_held(), [(OWNER, HOME_EPOCH)]);
    }

    /// `uid` in `home` on `session`, routed there and online, as an arrival leaves it.
    async fn inside(env: &RuntimeEnv, home: &WorldHandle, gate: &Gate, session: u32, uid: Uid) {
        gate.open(session);
        let key = gate.key(session);
        until(|| env.sessions.route(key).is_some()).await;
        let tunnel = env.sessions.session(key).unwrap();
        let attached = tunnel.clone();
        let entered = home.run(move |cx| {
            spawn_player(cx.world, uid).unwrap();
            cx.attach(uid, attached);
        });
        entered.await.unwrap();

        let route = Route::InWorld {
            uid,
            world: home.clone(),
        };
        assert!(env.sessions.set_route(&tunnel, route));
        let online = OnlineEntry {
            world: home.clone(),
            session: Some(tunnel),
            epoch: LoginEpoch::new(1).unwrap(),
            account: AccountId(uid.0),
            permissions: PermissionSet::empty(),
            created_at: UnixMillis(0),
            account_updated_at: Default::default(),
        };
        env.login.locator.insert(uid, online);
    }

    /// Each player got the quit notify and went home with its session: still saving, or moved.
    async fn sent_home(env: &RuntimeEnv, gate: &mut Gate, players: &[(u32, Uid, ArrivalFrom)]) {
        let (mut quit, mut moved) = (BTreeSet::new(), BTreeMap::new());
        while quit.len() < players.len() {
            next_event(gate, &mut quit, &mut moved).await;
        }

        for &(session, uid, from) in players {
            let back = Target::Own(Return {
                uid,
                reason: TransferReason::TeamBack,
                from,
            });
            if let Some(pending) = env.login.take_transfer(uid) {
                let route = env.sessions.route(gate.key(session));
                assert!(matches!(route, Some(Route::Transferring { .. })));
                assert_eq!(pending.target, back);
                continue;
            }
            while !moved.contains_key(&session) {
                next_event(gate, &mut quit, &mut moved).await;
            }
            assert_eq!(moved[&session], back);
        }
    }

    /// Notes a quit notify or a transfer the gate got; a closed session fails the test.
    async fn next_event(
        gate: &mut Gate,
        quit: &mut BTreeSet<u32>,
        moved: &mut BTreeMap<u32, Target>,
    ) {
        match gate.next().await {
            TunnelEvent::Frame {
                session,
                kind,
                body,
                ..
            } => {
                let packet = Packet::decode_base(kind, &body);
                if matches!(packet, Ok(Packet::PlayerQuitFromHomeNotify(_))) {
                    quit.insert(session.get());
                }
            }
            TunnelEvent::Transfer { session, transfer } => {
                let target = transfer.target.as_ref().and_then(Target::from_proto);
                moved.insert(session.get(), target.expect("a transfer names its target"));
            }
            TunnelEvent::Closed { session, reason } => {
                panic!("session {} closed: {reason:?}", session.get())
            }
            _ => {}
        }
    }

    #[tokio::test(start_paused = true)]
    async fn everyone_in_a_dropped_home_goes_back_to_its_own_world_even_when_dropped_twice() {
        let (env, mut homes) = hosting().await;
        let mut link = Link::new().await;
        let (mut gate, game_end) = link.gate(2).await;
        let reader = spawn_reader(game_end, &env);
        let home = start_home(&env, OWNER, Some(OwnerFacts::default()))
            .await
            .unwrap();
        edit(&home, furnished(), HomeLevel { level: 4, exp: 9 }).await;
        inside(&env, &home, &gate, 7, OWNER).await;
        inside(&env, &home, &gate, 8, VISITOR).await;

        tokio::join!(on_drop(&env, dropped()), on_drop(&env, dropped()));
        within(home.finished()).await;

        let inside = [
            (7, OWNER, ArrivalFrom::OwnHome),
            (8, VISITOR, ArrivalFrom::Elsewhere),
        ];
        sent_home(&env, &mut gate, &inside).await;
        assert!(env.login.locator.is_empty());
        assert!(homes.no_release().await, "a dropped home released");
        assert_eq!(row_version(&homes), None);
        assert!(env.homes.claims_held().is_empty());
        env.shutdown.cancel();
        within(reader).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_visitor_allowed_into_a_home_as_it_is_dropped_is_turned_back() {
        let (env, _homes) = hosting().await;
        let home = visited_home(&env).await;

        let admitted = home.run(|cx| {
            let now = cx.world.resource::<WallClock>().now();
            let until = now.saturating_add(Duration::from_secs(60));
            let mut allowed = cx.world.get_resource_or_init::<AllowedGuests>();
            allowed.allow(STRANGER, until);
            unload_dropped(cx, OWNER, Some(HOME_EPOCH));
            home_admits(cx.world, STRANGER).map(|_| ())
        });

        assert_eq!(admitted.await.unwrap(), Err(Retcode::FAIL));
    }

    #[tokio::test(start_paused = true)]
    async fn a_home_root_waits_for_the_home_save_interval() {
        let login = LoginSaveConfig {
            home_save_interval_ms: 10_000,
            ..LoginSaveConfig::default()
        };
        let (env, homes) = hosting_with(login).await;
        let home = start_home(&env, OWNER, Some(OwnerFacts::default()))
            .await
            .unwrap();
        let visited = home.run(|cx| spawn_player(cx.world, VISITOR).map(|_| ()));
        visited.await.unwrap().unwrap();

        tokio::time::sleep(Duration::from_millis(9_900)).await;
        let early = row_version(&homes);
        tokio::time::sleep(Duration::from_millis(200)).await;
        until(|| row_version(&homes) == Some(1)).await;
        edit(&home, furnished(), HomeLevel { level: 2, exp: 0 }).await;
        tokio::time::sleep(Duration::from_millis(9_000)).await;
        let edited = row_version(&homes);
        tokio::time::sleep(Duration::from_millis(1_100)).await;
        until(|| row_version(&homes) == Some(2)).await;

        assert_eq!(early, None, "saved before the interval passed");
        assert_eq!(edited, Some(1), "saved again before the interval passed");
        assert_eq!(claim_of(&home).await.unwrap().version, DataVersion(2));
    }

    #[tokio::test(start_paused = true)]
    async fn a_saved_home_row_is_restored_at_its_version() {
        let (env, _homes) = hosting().await;
        let level = HomeLevel { level: 6, exp: 2 };
        let source = start_home(&env, OWNER, Some(OwnerFacts::default()))
            .await
            .unwrap();
        edit(&source, furnished(), level).await;
        let envelope = source.run(|cx| {
            let root = home_root(cx.world).unwrap();
            let registry = cx.registry.persist();
            open_shen_ecs::persist::snapshot(cx.world, registry, root).map(|out| out.envelope)
        });
        let envelope = envelope.await.unwrap().unwrap();
        let (other_bus, other_broker) = game_broker();
        let other_homes = Homes::serve(&other_bus).await;
        let config = RuntimeConfig::default();
        let (mut other, _events) =
            env_on(registry(), config, other_broker, LoginSaveConfig::default());
        other.data = env.data.clone();
        other_homes.set_row(OWNER, 9, seal_home(&envelope).unwrap().as_bytes().to_vec());

        let home = start_home(&other, OWNER, None).await.unwrap();

        let loaded = home.run(|cx| {
            let root = home_root(cx.world).unwrap();
            cx.world.get::<HomeLevel>(root).copied()
        });
        assert_eq!(loaded.await.unwrap(), Some(level));
        assert_eq!(claim_of(&home).await.unwrap().version, DataVersion(9));
    }
}
