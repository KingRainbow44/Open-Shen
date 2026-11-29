mod bin;
mod pool;
mod service;
mod unit;

use std::num::NonZeroU16;
use std::sync::Arc;
use std::time::Duration;

use open_shen_transport::catalogue::multi;
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::{
    AddMatchUnitReq, AddMatchUnitRsp, ConfirmMatchReq, ConfirmMatchRsp, MatchMemberNotify,
    RemoveMatchUnitReq, RemoveMatchUnitRsp, SyncMatchUnitReq, SyncMatchUnitRsp,
};
use open_shen_transport::{Broker, BrokerError, ClockOffset, FailStatus, Sender, ServerId};
use tokio::sync::{Semaphore, mpsc, oneshot};
use tokio::task::JoinSet;
use tracing::debug;

use crate::config::MultiConfig;
use crate::limits::MatchSizes;
use crate::service::{Fail, MultiService, serve_rpc, serve_topic_in_order};
use crate::status::Offline;
use service::MatchService;
pub(crate) use unit::NewPlayerRule;

/// Official `dealMatch` runs once a second.
const DEAL_EVERY: Duration = Duration::from_secs(1);
const QUEUE: usize = 256;

type Tasks = JoinSet<(MultiService, Partition)>;

enum Command {
    Add {
        request: AddMatchUnitReq,
        game: ServerId,
        reply: oneshot::Sender<Result<AddMatchUnitRsp, Fail>>,
    },
    Remove {
        request: RemoveMatchUnitReq,
        reply: oneshot::Sender<Result<RemoveMatchUnitRsp, Fail>>,
    },
    Confirm {
        request: ConfirmMatchReq,
        reply: oneshot::Sender<ConfirmMatchRsp>,
    },
    Member(MatchMemberNotify),
    Sync {
        request: SyncMatchUnitReq,
        game: ServerId,
        reply: oneshot::Sender<SyncMatchUnitRsp>,
    },
}

/// Serves the match pools on partition 0; returns where node's offline players go.
pub(crate) async fn start(
    broker: &Broker,
    config: &MultiConfig,
    match_sizes: MatchSizes,
    clock: &ClockOffset,
    tasks: &mut Tasks,
) -> Result<mpsc::Sender<Vec<Offline>>, BrokerError> {
    let (commands, inbox) = mpsc::channel(QUEUE);
    let (offline, offline_inbox) = mpsc::channel(QUEUE);
    let limit = Arc::new(Semaphore::new(config.max_inflight));
    let tag = (MultiService::Match, PartitionMap::REGION);

    let sender = commands.clone();
    let add = move |request, from: Sender| {
        let sender = sender.clone();
        async move {
            let (reply, answer) = oneshot::channel();
            let game = from.id;
            ask(
                &sender,
                Command::Add {
                    request,
                    game,
                    reply,
                },
            )
            .await?;
            answer.await.map_err(|_| stopped())?
        }
    };
    serve_rpc(broker, &multi::MATCH_UNIT_ADD, tag, &limit, tasks, add).await?;

    let sender = commands.clone();
    let remove = move |request, _| {
        let sender = sender.clone();
        async move {
            let (reply, answer) = oneshot::channel();
            ask(&sender, Command::Remove { request, reply }).await?;
            answer.await.map_err(|_| stopped())?
        }
    };
    serve_rpc(
        broker,
        &multi::MATCH_UNIT_REMOVE,
        tag,
        &limit,
        tasks,
        remove,
    )
    .await?;

    let sender = commands.clone();
    let confirm = move |request, _| {
        let sender = sender.clone();
        async move {
            let (reply, answer) = oneshot::channel();
            ask(&sender, Command::Confirm { request, reply }).await?;
            answer.await.map_err(|_| stopped())
        }
    };
    serve_rpc(
        broker,
        &multi::MATCH_UNIT_CONFIRM,
        tag,
        &limit,
        tasks,
        confirm,
    )
    .await?;

    let sender = commands.clone();
    let member = move |notify| {
        let sender = sender.clone();
        async move { ask(&sender, Command::Member(notify)).await }
    };
    serve_topic_in_order(broker, &multi::MATCH_UNIT_MEMBER, tag, tasks, member).await?;

    let sync = move |request, from: Sender| {
        let sender = commands.clone();
        async move {
            let (reply, answer) = oneshot::channel();
            let game = from.id;
            ask(
                &sender,
                Command::Sync {
                    request,
                    game,
                    reply,
                },
            )
            .await?;
            answer.await.map_err(|_| stopped())
        }
    };
    serve_rpc(broker, &multi::MATCH_UNIT_SYNC, tag, &limit, tasks, sync).await?;

    let partitions = NonZeroU16::new(config.partitions).expect("multi config validated at startup");
    let service = MatchService::new(
        broker.clone(),
        config.r#match.clone(),
        match_sizes,
        partitions,
        clock.clone(),
    );
    tasks.spawn(async move {
        serve(service, inbox, offline_inbox).await;
        tag
    });

    Ok(offline)
}

fn stopped() -> Fail {
    Fail {
        status: FailStatus::Unavailable,
        reason: "the match service stopped".into(),
    }
}

async fn ask(sender: &mpsc::Sender<Command>, command: Command) -> Result<(), Fail> {
    sender.send(command).await.map_err(|_| stopped())
}

/// One actor over every pool, so each call, report, offline batch and pass runs alone.
async fn serve(
    mut service: MatchService,
    mut inbox: mpsc::Receiver<Command>,
    mut offline: mpsc::Receiver<Vec<Offline>>,
) {
    let mut deals = tokio::time::interval(DEAL_EVERY);
    loop {
        tokio::select! {
            command = inbox.recv() => {
                let Some(command) = command else {
                    return;
                };
                apply(&mut service, command).await;
            }
            Some(players) = offline.recv() => {
                let uids = players.iter().map(|player| player.uid).collect();
                service.offline(uids).await;
            }
            _ = deals.tick() => service.tick().await,
        }
    }
}

async fn apply(service: &mut MatchService, command: Command) {
    let answered = match command {
        Command::Add {
            request,
            game,
            reply,
        } => reply.send(service.add(request, game)).is_ok(),
        Command::Remove { request, reply } => reply.send(service.remove(request).await).is_ok(),
        Command::Confirm { request, reply } => reply.send(service.confirm(request).await).is_ok(),
        Command::Member(notify) => {
            service.member(&notify);
            true
        }
        Command::Sync {
            request,
            game,
            reply,
        } => reply.send(service.sync(request, game)).is_ok(),
    };
    if !answered {
        debug!("a match caller gave up before its reply");
    }
}

#[cfg(test)]
mod tests {
    use open_shen_protobuf::Message;
    use open_shen_transport::Subscription;
    use open_shen_transport::catalogue::game;
    use open_shen_transport::proto::{
        CreateGcgDuelReq, CreateGcgDuelRsp, GcgMatchDeck, GcgPlayerData, MatchKindBin,
        MatchPlayerInfo, MatchRemoveReason, MatchResultNotify, match_result_notify,
    };
    use open_shen_transport::{
        Context, Delivery, InProcessBus, PartitionRpc, QueueGroup, ServiceKind,
    };
    use open_shen_types::Retcode;

    use super::*;
    use crate::mail::fake::broker;

    struct Region {
        bus: InProcessBus,
        _tasks: Tasks,
    }

    async fn region() -> Region {
        let bus = InProcessBus::new();
        let mut tasks = JoinSet::new();
        let multi = broker(&bus, ServiceKind::Multi, 1);
        start(
            &multi,
            &MultiConfig::default(),
            MatchSizes::default(),
            &ClockOffset::default(),
            &mut tasks,
        )
        .await
        .unwrap();

        Region { bus, _tasks: tasks }
    }

    async fn results(region: &Region, id: u32) -> Subscription<MatchResultNotify> {
        let game = broker(&region.bus, ServiceKind::Game, id);
        let route = game.topic_to(&game::MATCH_RESULT, ServerId::new(id).unwrap());
        game.subscribe(&route, Delivery::Fanout).await.unwrap()
    }

    async fn call<Q: Message, R: Message>(
        region: &Region,
        game: u32,
        rpc: &PartitionRpc<Q, R>,
        request: &Q,
    ) -> R {
        let game = broker(&region.bus, ServiceKind::Game, game);
        let route = game.route_part(rpc, 0);
        game.request(&route, request, &Context::default())
            .await
            .unwrap()
    }

    fn dungeon_unit(uid: u32, wants_host: bool) -> AddMatchUnitReq {
        let player = MatchPlayerInfo {
            uid,
            level: 40,
            world_level: 5,
            ..MatchPlayerInfo::default()
        };
        AddMatchUnitReq {
            kind: MatchKindBin::DUNGEON,
            target_id: 5101,
            players: vec![player],
            wants_host,
            ..AddMatchUnitReq::default()
        }
    }

    async fn event(
        inbox: &mut Subscription<MatchResultNotify>,
    ) -> (u32, match_result_notify::Event) {
        let notify = inbox.next().await.unwrap().message;
        (notify.uid, notify.event.unwrap())
    }

    #[tokio::test(start_paused = true)]
    async fn a_dungeon_match_pushes_the_host_the_offer_and_the_agreement_to_each_game() {
        use match_result_notify::Event;

        let region = region().await;
        let (mut four, mut five) = (results(&region, 4).await, results(&region, 5).await);
        let added = call(&region, 4, &multi::MATCH_UNIT_ADD, &dungeon_unit(1, true)).await;
        assert_eq!((added.retcode, added.estimate_ms), (0, 1_800_000));
        call(&region, 5, &multi::MATCH_UNIT_ADD, &dungeon_unit(2, false)).await;

        tokio::time::sleep(DEAL_EVERY).await;
        assert!(matches!(event(&mut four).await, (1, Event::Host(_))));
        let (uid, Event::Offered(offered)) = event(&mut five).await else {
            panic!("the single player should be offered to the host");
        };
        assert_eq!((uid, offered.host_uid), (2, 1));

        let agree = ConfirmMatchReq {
            uid: 2,
            agree: true,
            ..ConfirmMatchReq::default()
        };
        let confirmed = call(&region, 5, &multi::MATCH_UNIT_CONFIRM, &agree).await;
        assert_eq!(confirmed.retcode, 0);
        assert!(matches!(event(&mut five).await, (2, Event::GuestAgreed(_))));
        let (uid, Event::GuestAgreed(agreed)) = event(&mut four).await else {
            panic!("the host should hear its guest agreed");
        };
        assert_eq!((uid, agreed.guest_uid), (1, 2));
    }

    #[tokio::test(start_paused = true)]
    async fn a_kind_without_its_table_data_is_refused_and_a_queued_player_is_already_matching() {
        let region = region().await;
        let mut unknown_general = dungeon_unit(3, false);
        unknown_general.kind = MatchKindBin::GENERAL;
        unknown_general.target_id = 1;
        let refused = call(&region, 4, &multi::MATCH_UNIT_ADD, &unknown_general).await;
        assert_eq!(Retcode(refused.retcode), Retcode::MP_MATCH_PLAY_NOT_OPEN);

        call(&region, 4, &multi::MATCH_UNIT_ADD, &dungeon_unit(1, false)).await;
        let mut other_dungeon = dungeon_unit(1, false);
        other_dungeon.target_id = 5102;
        let twice = call(&region, 4, &multi::MATCH_UNIT_ADD, &other_dungeon).await;
        assert_eq!(Retcode(twice.retcode), Retcode::MATCH_ALREADY_IN_MATCH);
    }

    #[tokio::test(start_paused = true)]
    async fn a_cancel_removes_the_unit_and_pushes_the_reason() {
        use match_result_notify::Event;

        let region = region().await;
        let mut four = results(&region, 4).await;
        call(&region, 4, &multi::MATCH_UNIT_ADD, &dungeon_unit(1, true)).await;

        let cancel = RemoveMatchUnitReq {
            uid: 1,
            reason: MatchRemoveReason::CANCELLED,
            ..RemoveMatchUnitReq::default()
        };
        let removed = call(&region, 4, &multi::MATCH_UNIT_REMOVE, &cancel).await;
        assert_eq!(removed.retcode, 0);
        let (uid, Event::Removed(reason)) = event(&mut four).await else {
            panic!("the cancel should be pushed back");
        };
        assert_eq!((uid, reason.reason), (1, MatchRemoveReason::CANCELLED));
        let again = call(&region, 4, &multi::MATCH_UNIT_REMOVE, &cancel).await;
        assert_eq!(Retcode(again.retcode), Retcode::MATCH_NOT_IN_MATCH);
    }

    #[tokio::test(start_paused = true)]
    async fn a_sync_after_a_restart_answers_not_in_match() {
        let region = region().await;
        let sync = SyncMatchUnitReq {
            uid: 1,
            ..SyncMatchUnitReq::default()
        };

        let answered = call(&region, 4, &multi::MATCH_UNIT_SYNC, &sync).await;
        assert_eq!(Retcode(answered.retcode), Retcode::MATCH_NOT_IN_MATCH);
        call(&region, 4, &multi::MATCH_UNIT_ADD, &dungeon_unit(1, false)).await;
        let answered = call(&region, 4, &multi::MATCH_UNIT_SYNC, &sync).await;
        assert_eq!(answered.retcode, 0);
    }

    /// Heated Battle Mode: Omnipotent Guide's game.
    const GUIDE_GAME: u32 = 21;
    /// Heated Battle Mode: Tactical Formation's game, a pick draft.
    const TACTICAL_GAME: u32 = 24;

    fn card_game_unit(uid: u32, game_id: u32, pick: bool) -> AddMatchUnitReq {
        let deck = GcgPlayerData {
            characters: vec![1101, 1201, 1301],
            nickname: format!("player {uid}"),
            ..GcgPlayerData::default()
        };
        AddMatchUnitReq {
            kind: MatchKindBin::GCG,
            target_id: 1,
            players: vec![MatchPlayerInfo {
                uid,
                ..MatchPlayerInfo::default()
            }],
            gcg: Some(GcgMatchDeck {
                deck: deck.encode_to_vec(),
                game_id,
                pick,
                ..GcgMatchDeck::default()
            }),
            ..AddMatchUnitReq::default()
        }
    }

    /// Forms a card game team on `game_id` and returns the create request multi sent.
    async fn formed_card_game_create(game_id: u32, pick: bool) -> CreateGcgDuelReq {
        use match_result_notify::Event;

        let region = region().await;
        let gcg = broker(&region.bus, ServiceKind::Multi, 2);
        let route = gcg.route_part(&multi::GCG_DUEL_CREATE, 0);
        let delivery = Delivery::Queue(QueueGroup::service(ServiceKind::Multi));
        let mut creates = gcg.serve(&route, delivery).await.unwrap();
        let (mut four, mut five) = (results(&region, 4).await, results(&region, 5).await);
        call(
            &region,
            4,
            &multi::MATCH_UNIT_ADD,
            &card_game_unit(1, game_id, pick),
        )
        .await;
        call(
            &region,
            5,
            &multi::MATCH_UNIT_ADD,
            &card_game_unit(2, game_id, pick),
        )
        .await;
        tokio::time::sleep(DEAL_EVERY).await;
        assert!(matches!(event(&mut four).await, (1, Event::TeamConfirm(_))));
        assert!(matches!(event(&mut five).await, (2, Event::TeamConfirm(_))));

        let agree = |uid| ConfirmMatchReq {
            uid,
            agree: true,
            ..ConfirmMatchReq::default()
        };
        call(&region, 4, &multi::MATCH_UNIT_CONFIRM, &agree(1)).await;
        let stub = async {
            let create = creates.next().await.unwrap();
            let (request, _, _, responder) = create.into_parts();
            let created = CreateGcgDuelRsp {
                duel_id: 9,
                verify_code: 3,
                ..CreateGcgDuelRsp::default()
            };
            responder.reply(&created).await.unwrap();
            request
        };
        let second_agree = agree(2);
        let second = call(&region, 5, &multi::MATCH_UNIT_CONFIRM, &second_agree);
        let (confirmed, request): (ConfirmMatchRsp, CreateGcgDuelReq) = tokio::join!(second, stub);

        assert_eq!(confirmed.retcode, 0);
        for inbox in [&mut four, &mut five] {
            let formed = loop {
                if let (_, Event::Formed(formed)) = event(inbox).await {
                    break formed;
                }
            };
            assert_eq!(formed.duel.map(|duel| duel.duel_id), Some(9));
        }

        request
    }

    #[tokio::test(start_paused = true)]
    async fn a_formed_card_game_team_creates_one_duel_and_pushes_it_to_both_games() {
        let request = formed_card_game_create(0, false).await;

        let seated: Vec<(u32, u32)> = request
            .players
            .iter()
            .map(|player| (player.uid, player.game))
            .collect();
        assert_eq!(seated, [(1, 4), (2, 5)]);
        assert_eq!((request.business_type, request.game_id), (2, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn a_formed_festival_team_creates_its_duel_on_the_festival_game() {
        let request = formed_card_game_create(GUIDE_GAME, false).await;

        assert_eq!((request.business_type, request.game_id), (2, GUIDE_GAME));
        assert_eq!(request.pick_match_id, 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_formed_pick_team_asks_multi_for_its_draft_by_match_id() {
        let request = formed_card_game_create(TACTICAL_GAME, true).await;

        assert_eq!(request.game_id, TACTICAL_GAME);
        assert_eq!(request.pick_match_id, 1);
    }
}
