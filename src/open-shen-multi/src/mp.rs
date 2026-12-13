//! The co-op directory: who is open for co-op, who hosts whom, and the "join a world" list.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use open_shen_transport::catalogue::{multi, node};
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::{
    GetMpStatusListReq, GetMpStatusListRsp, GetMpStatusReq, GetMpStatusRsp, ListServersReq,
    MpListingBin, MpSettingKind, MpStatusVersion, RemoveMpStatusNotify, UpdateMpStatusNotify,
};
use open_shen_transport::{Broker, BrokerError, Context, Delivery, FailStatus, ServiceKind};
use open_shen_types::{Retcode, Uid};
use rand::RngExt;
use tokio::sync::{Semaphore, mpsc, oneshot};
use tokio::task::JoinSet;
use tracing::{debug, warn};

use crate::config::MultiConfig;
use crate::service::{Fail, MultiService, serve_rpc, serve_topic_in_order};
use crate::status::Offline;

/// The game refreshes every 60 s. Three missed refreshes drop the listing.
const LISTING_TTL: Duration = Duration::from_secs(180);
/// About what the client's co-op list shows.
const JOIN_LIST_LIMIT: usize = 20;
const EXPIRE_EVERY: Duration = Duration::from_secs(1);
/// One game refresh and some slack: a copy joining a live one answers once it heard everyone.
const WARM_UP: Duration = Duration::from_secs(65);
/// How often a warming copy checks another one still answers meanwhile.
const WARM_CHECK: Duration = Duration::from_secs(2);
const QUEUE: usize = 256;

type Tasks = JoinSet<(MultiService, Partition)>;

/// The client's `MpSettingType`.
///
/// Its `NO_ENTER` is `Refuse`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MpSetting {
    Refuse,
    Ask,
    Free,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum WorldRole {
    Solo,
    Hosting { guests: Vec<Uid> },
    GuestOf(Uid),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MpListing {
    pub(crate) uid: Uid,
    pub(crate) nickname: String,
    pub(crate) level: u32,
    pub(crate) world_level: u32,
    pub(crate) head_avatar_id: u32,
    pub(crate) head_costume_id: u32,
    pub(crate) head_picture_id: u32,
    pub(crate) name_card_id: u32,
    pub(crate) signature: String,
    pub(crate) setting: MpSetting,
    pub(crate) role: WorldRole,
    /// The listed player's own blacklist.
    pub(crate) blacklist: Vec<Uid>,
    /// `None` from a game that predates the version.
    pub(crate) version: Option<ListingVersion>,
    pub(crate) refreshed: Instant,
}

/// Node's login epoch, then the game's count within it.
///
/// The derived order is the publish order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ListingVersion {
    pub(crate) login_epoch: u64,
    pub(crate) sequence: u64,
}

impl ListingVersion {
    /// Node's offline for `login_epoch` outranks everything that login published.
    fn offline(login_epoch: u64) -> Self {
        Self { login_epoch, sequence: u64::MAX }
    }

    fn from_bin(bin: Option<MpStatusVersion>) -> Option<Self> {
        bin.map(|bin| Self {
            login_epoch: bin.login_epoch,
            sequence: bin.sequence,
        })
    }
}

#[derive(Debug)]
struct Tombstone {
    version: ListingVersion,
    removed: Instant,
}

#[derive(Debug, Default)]
pub(crate) struct MpDirectory {
    by_uid: HashMap<Uid, MpListing>,
    /// Guest to host, from the hosts' guest lists. A guest's own role answers first.
    host_of: HashMap<Uid, Uid>,
    /// Kept for the listing TTL, so an update still in flight can't relist a removed uid.
    removed: HashMap<Uid, Tombstone>,
}

impl MpDirectory {
    /// Relists and rebuilds `host_of`.
    ///
    /// A versioned update older than the uid's last is dropped.
    pub(crate) fn update(&mut self, listing: MpListing) {
        let uid = listing.uid;
        if listing.version.is_some() && self.last_version(uid) > listing.version {
            debug!("an mp status of {uid} older than the last one seen dropped");
            return;
        }

        self.removed.remove(&uid);
        self.host_of.retain(|_, host| *host != uid);
        if let WorldRole::Hosting { guests } = &listing.role {
            for &guest in guests {
                self.host_of.insert(guest, uid);
            }
        }

        self.by_uid.insert(uid, listing);
    }

    /// Unlists unless newer than `version`, kept as a tombstone. `None` always unlists.
    pub(crate) fn remove(
        &mut self,
        uid: Uid,
        version: Option<ListingVersion>,
        now: Instant,
    ) -> bool {
        if let Some(version) = version {
            if self.last_version(uid) > Some(version) {
                return false;
            }
            let removed = Tombstone { version, removed: now };
            self.removed.insert(uid, removed);
        }

        self.host_of.remove(&uid);
        self.host_of.retain(|_, host| *host != uid);

        self.by_uid.remove(&uid).is_some()
    }

    fn last_version(&self, uid: Uid) -> Option<ListingVersion> {
        let listed = self.by_uid.get(&uid).and_then(|listing| listing.version);
        let removed = self.removed.get(&uid).map(|tombstone| tombstone.version);

        listed.max(removed)
    }

    pub(crate) fn get(&self, uid: Uid) -> Option<&MpListing> {
        self.by_uid.get(&uid)
    }

    pub(crate) fn host_of(&self, uid: Uid) -> Option<Uid> {
        if let Some(WorldRole::GuestOf(host)) = self.get(uid).map(|listing| &listing.role) {
            return Some(*host);
        }

        self.host_of.get(&uid).copied()
    }

    /// All but the viewer and its blacklist.
    ///
    /// At most `limit`, `below(n)` in `0..n`.
    pub(crate) fn joinable(
        &self,
        viewer: Uid,
        viewer_blacklist: &[Uid],
        limit: usize,
        below: &mut dyn FnMut(u32) -> u32,
    ) -> Vec<&MpListing> {
        let mut hosts: Vec<&MpListing> = self
            .by_uid
            .values()
            .filter(|listing| listing.uid != viewer && !viewer_blacklist.contains(&listing.uid))
            .collect();
        hosts.sort_unstable_by_key(|listing| listing.uid);

        let picked = limit.min(hosts.len());
        for index in 0..picked {
            let left = u32::try_from(hosts.len() - index).unwrap_or(u32::MAX);
            let drawn = index + below(left) as usize;
            hosts.swap(index, drawn);
        }
        hosts.truncate(picked);

        hosts
    }

    /// Drops listings not refreshed within `ttl`, and tombstones older than `ttl`.
    pub(crate) fn expire(&mut self, now: Instant, ttl: Duration) -> Vec<Uid> {
        let stale: Vec<(Uid, Option<ListingVersion>)> = self
            .by_uid
            .values()
            .filter(|listing| now.saturating_duration_since(listing.refreshed) > ttl)
            .map(|listing| (listing.uid, listing.version))
            .collect();
        for &(uid, version) in &stale {
            self.remove(uid, version, now);
        }
        self.removed
            .retain(|_, tombstone| now.saturating_duration_since(tombstone.removed) <= ttl);

        stale.into_iter().map(|(uid, _)| uid).collect()
    }
}

impl MpListing {
    fn from_bin(
        bin: MpListingBin,
        version: Option<ListingVersion>,
        now: Instant,
    ) -> Result<Self, Fail> {
        let setting = match bin.setting {
            MpSettingKind::REFUSE => MpSetting::Refuse,
            MpSettingKind::ASK => MpSetting::Ask,
            MpSettingKind::FREE => MpSetting::Free,
            other => return Err(Fail::bad_request(format!("mp setting {other:?}"))),
        };
        if bin.uid == 0 {
            return Err(Fail::bad_request("listing without a uid"));
        }

        let role = match (bin.host_uid, bin.guests.is_empty()) {
            (0, true) => WorldRole::Solo,
            (0, false) => WorldRole::Hosting { guests: bin.guests.into_iter().map(Uid).collect() },
            (host, true) => WorldRole::GuestOf(Uid(host)),
            (_, false) => return Err(Fail::bad_request("a guest listing its own guests")),
        };

        Ok(Self {
            uid: Uid(bin.uid),
            nickname: bin.nickname,
            level: bin.level,
            world_level: bin.world_level,
            head_avatar_id: bin.head_avatar_id,
            head_costume_id: bin.head_costume_id,
            head_picture_id: bin.head_picture_id,
            name_card_id: bin.name_card_id,
            signature: bin.signature,
            setting,
            role,
            blacklist: bin.blacklist.into_iter().map(Uid).collect(),
            version,
            refreshed: now,
        })
    }

    fn to_bin(&self) -> MpListingBin {
        let setting = match self.setting {
            MpSetting::Refuse => MpSettingKind::REFUSE,
            MpSetting::Ask => MpSettingKind::ASK,
            MpSetting::Free => MpSettingKind::FREE,
        };
        let (guests, host_uid) = match &self.role {
            WorldRole::Solo => (Vec::new(), 0),
            WorldRole::Hosting { guests } => (guests.iter().map(|uid| uid.0).collect(), 0),
            WorldRole::GuestOf(host) => (Vec::new(), host.0),
        };

        MpListingBin {
            uid: self.uid.0,
            nickname: self.nickname.clone(),
            level: self.level,
            world_level: self.world_level,
            head_avatar_id: self.head_avatar_id,
            head_costume_id: self.head_costume_id,
            head_picture_id: self.head_picture_id,
            name_card_id: self.name_card_id,
            signature: self.signature.clone(),
            setting,
            guests,
            host_uid,
            blacklist: self.blacklist.iter().map(|uid| uid.0).collect(),
            ..MpListingBin::default()
        }
    }
}

enum Command {
    Update(MpListing),
    Remove(Uid, Option<ListingVersion>),
    List {
        request: GetMpStatusListReq,
        reply: oneshot::Sender<GetMpStatusListRsp>,
    },
    Get {
        uid: Uid,
        reply: oneshot::Sender<GetMpStatusRsp>,
    },
}

/// Keeps a copy of the directory on partition 0, beside every other multi's copy.
///
/// Returns where node's offline players go.
pub(crate) async fn start(
    broker: &Broker,
    config: &MultiConfig,
    tasks: &mut Tasks,
) -> Result<mpsc::Sender<Vec<Offline>>, BrokerError> {
    let (commands, inbox) = mpsc::channel(QUEUE);
    let (offline, offline_inbox) = mpsc::channel(QUEUE);
    let limit = Arc::new(Semaphore::new(config.max_inflight));
    let tag = (MultiService::Mp, PartitionMap::REGION);

    let sender = commands.clone();
    let update = move |notify: UpdateMpStatusNotify| {
        let sender = sender.clone();
        async move {
            let bin = notify.listing.unwrap_or_default();
            let version = ListingVersion::from_bin(notify.version);
            let listing = MpListing::from_bin(bin, version, now())?;
            ask(&sender, Command::Update(listing)).await
        }
    };
    let topic = &multi::MP_STATUS_UPDATE;
    serve_topic_in_order(broker, topic, tag, Delivery::Fanout, tasks, update).await?;

    let sender = commands.clone();
    let remove = move |notify: RemoveMpStatusNotify| {
        let sender = sender.clone();
        let version = ListingVersion::from_bin(notify.version);
        async move { ask(&sender, Command::Remove(Uid(notify.uid), version)).await }
    };
    let topic = &multi::MP_STATUS_REMOVE;
    serve_topic_in_order(broker, topic, tag, Delivery::Fanout, tasks, remove).await?;

    if another_copy_answers(broker).await {
        let broker = broker.clone();
        tasks.spawn(async move {
            warm_up(&broker).await;
            let mut reads = Tasks::new();
            match serve_reads(&broker, &commands, &limit, &mut reads).await {
                Ok(()) => drop(reads.join_next().await),
                Err(error) => warn!("mp directory reads not served: {error}"),
            }
            tag
        });
    } else {
        serve_reads(broker, &commands, &limit, tasks).await?;
    }

    tasks.spawn(async move {
        serve(inbox, offline_inbox).await;
        tag
    });

    Ok(offline)
}

/// Does node list another multi that keeps a copy of the directory?
async fn another_copy(broker: &Broker) -> bool {
    let request = ListServersReq {
        kind: u32::from(ServiceKind::Multi as u8),
        ..ListServersReq::default()
    };
    let route = broker.route(&node::SERVER_LIST);
    let Ok(listed) = broker.request(&route, &request, &Context::default()).await else {
        return false;
    };

    let own = broker.identity().id.get();
    listed
        .servers
        .iter()
        .filter(|server| server.server_id != own)
        .flat_map(|server| &server.endpoints)
        .filter(|endpoint| endpoint.name == crate::SERVICES_ENDPOINT)
        .any(|endpoint| {
            endpoint
                .address
                .split(',')
                .any(|label| label == MultiService::Mp.label())
        })
}

/// Node lists another copy and one answers: a copy still warming up isn't worth waiting for.
async fn another_copy_answers(broker: &Broker) -> bool {
    if !another_copy(broker).await {
        return false;
    }

    let route = broker.route_part(&multi::MP_STATUS_GET, PartitionMap::REGION.0);
    let probe = GetMpStatusReq::default();
    broker
        .request(&route, &probe, &Context::default())
        .await
        .is_ok()
}

/// Waits for a full refresh, or until no other copy answers.
async fn warm_up(broker: &Broker) {
    let until = tokio::time::Instant::now() + WARM_UP;
    while tokio::time::Instant::now() < until && another_copy_answers(broker).await {
        tokio::time::sleep(WARM_CHECK).await;
    }
}

async fn serve_reads(
    broker: &Broker,
    commands: &mpsc::Sender<Command>,
    limit: &Arc<Semaphore>,
    tasks: &mut Tasks,
) -> Result<(), BrokerError> {
    let tag = (MultiService::Mp, PartitionMap::REGION);
    let sender = commands.clone();
    let list = move |request, _| {
        let sender = sender.clone();
        async move {
            let (reply, answer) = oneshot::channel();
            ask(&sender, Command::List { request, reply }).await?;
            answer.await.map_err(|_| stopped())
        }
    };
    serve_rpc(broker, &multi::MP_STATUS_LIST, tag, limit, tasks, list).await?;

    let sender = commands.clone();
    let get = move |request: GetMpStatusReq, _| {
        let sender = sender.clone();
        async move {
            let (reply, answer) = oneshot::channel();
            let uid = Uid(request.uid);
            ask(&sender, Command::Get { uid, reply }).await?;
            answer.await.map_err(|_| stopped())
        }
    };
    serve_rpc(broker, &multi::MP_STATUS_GET, tag, limit, tasks, get).await
}

fn now() -> Instant {
    tokio::time::Instant::now().into_std()
}

fn stopped() -> Fail {
    Fail {
        status: FailStatus::Unavailable,
        reason: "the mp directory stopped".into(),
    }
}

async fn ask(sender: &mpsc::Sender<Command>, command: Command) -> Result<(), Fail> {
    sender.send(command).await.map_err(|_| stopped())
}

/// One actor owns the directory, so every update, query and expiry is applied in order.
async fn serve(mut inbox: mpsc::Receiver<Command>, mut offline: mpsc::Receiver<Vec<Offline>>) {
    let mut directory = MpDirectory::default();
    let mut expiry = tokio::time::interval(EXPIRE_EVERY);

    loop {
        tokio::select! {
            command = inbox.recv() => {
                let Some(command) = command else {
                    return;
                };
                directory.apply(command);
            }
            Some(players) = offline.recv() => {
                for player in players {
                    let ended = Some(ListingVersion::offline(player.login_epoch));
                    directory.remove(player.uid, ended, now());
                }
            }
            _ = expiry.tick() => {
                directory.expire(now(), LISTING_TTL);
            }
        }
    }
}

impl MpDirectory {
    fn apply(&mut self, command: Command) {
        match command {
            Command::Update(listing) => self.update(listing),
            Command::Remove(uid, version) => {
                self.remove(uid, version, now());
            }
            Command::List { request, reply } => {
                let blacklist: Vec<Uid> = request.blacklist.into_iter().map(Uid).collect();
                let mut rng = rand::rng();
                let mut below = |n: u32| rng.random_range(0..n);
                let viewer = Uid(request.viewer);
                let joinable = self.joinable(viewer, &blacklist, JOIN_LIST_LIMIT, &mut below);
                let rsp = GetMpStatusListRsp {
                    listings: joinable.into_iter().map(MpListing::to_bin).collect(),
                    ..GetMpStatusListRsp::default()
                };

                if reply.send(rsp).is_err() {
                    debug!("an mp list caller gave up before its reply");
                }
            }
            Command::Get { uid, reply } => {
                if reply.send(self.status(uid)).is_err() {
                    debug!("an mp status caller gave up before its reply");
                }
            }
        }
    }

    fn status(&self, uid: Uid) -> GetMpStatusRsp {
        let Some(listing) = self.get(uid) else {
            return GetMpStatusRsp {
                retcode: Retcode::PLAYER_NOT_ONLINE.0,
                ..GetMpStatusRsp::default()
            };
        };

        let host = self.host_of(uid).and_then(|host| self.get(host));
        GetMpStatusRsp {
            listing: Some(listing.to_bin()),
            host: host.map(MpListing::to_bin),
            ..GetMpStatusRsp::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use open_shen_transport::proto::{Endpoint, ListServersRsp, ServerInfo};
    use open_shen_transport::{InProcessBus, QueueGroup};

    use super::*;
    use crate::mail::fake::broker;

    fn listing(uid: u32, role: WorldRole, at: Instant) -> MpListing {
        MpListing {
            uid: Uid(uid),
            nickname: format!("p{uid}"),
            level: 30,
            world_level: 4,
            head_avatar_id: 10000007,
            head_costume_id: 0,
            head_picture_id: 0,
            name_card_id: 210001,
            signature: String::new(),
            setting: MpSetting::Ask,
            role,
            blacklist: Vec::new(),
            version: None,
            refreshed: at,
        }
    }

    fn version(login_epoch: u64, sequence: u64) -> Option<ListingVersion> {
        Some(ListingVersion { login_epoch, sequence })
    }

    fn versioned(uid: u32, at: Instant, login_epoch: u64, sequence: u64) -> MpListing {
        let mut listed = listing(uid, WorldRole::Solo, at);
        listed.version = version(login_epoch, sequence);
        listed
    }

    fn uids(listings: Vec<&MpListing>) -> Vec<u32> {
        let mut uids: Vec<u32> = listings.iter().map(|listing| listing.uid.0).collect();
        uids.sort_unstable();
        uids
    }

    fn first(_: u32) -> u32 {
        0
    }

    #[test]
    fn joinable_drops_only_the_viewer_and_the_viewers_blacklist() {
        let now = Instant::now();
        let mut directory = MpDirectory::default();
        let mut refusing = listing(2, WorldRole::Solo, now);
        refusing.setting = MpSetting::Refuse;
        let full = WorldRole::Hosting { guests: vec![Uid(31), Uid(32), Uid(33)] };
        let mut blocks_viewer = listing(5, WorldRole::Solo, now);
        blocks_viewer.blacklist = vec![Uid(1)];
        let hosting = WorldRole::Hosting { guests: vec![Uid(71), Uid(72)] };
        let mut free = listing(8, WorldRole::Solo, now);
        free.setting = MpSetting::Free;
        for entry in [
            listing(1, WorldRole::Solo, now),
            refusing,
            listing(3, full, now),
            listing(4, WorldRole::GuestOf(Uid(7)), now),
            blocks_viewer,
            listing(6, WorldRole::Solo, now),
            listing(7, hosting, now),
            free,
        ] {
            directory.update(entry);
        }

        let joinable = directory.joinable(Uid(1), &[Uid(6)], 20, &mut first);
        assert_eq!(uids(joinable), [2, 3, 4, 5, 7, 8]);
    }

    #[test]
    fn joinable_samples_at_most_the_limit() {
        let now = Instant::now();
        let mut directory = MpDirectory::default();
        for uid in 2..30 {
            directory.update(listing(uid, WorldRole::Solo, now));
        }
        let mut draws = 0;
        let mut last = |n: u32| {
            draws += 1;
            n - 1
        };

        let sample = directory.joinable(Uid(1), &[], 20, &mut last);
        assert_eq!(sample.len(), 20);
        assert_eq!(draws, 20);
        let all = directory.joinable(Uid(1), &[], 100, &mut first);
        assert_eq!(all.len(), 28);
    }

    #[test]
    fn updating_a_host_rebuilds_host_of_for_its_guests() {
        let now = Instant::now();
        let mut directory = MpDirectory::default();
        let two = WorldRole::Hosting { guests: vec![Uid(2), Uid(3)] };
        directory.update(listing(1, two, now));
        assert_eq!(directory.host_of(Uid(2)), Some(Uid(1)));
        assert_eq!(directory.host_of(Uid(3)), Some(Uid(1)));

        let one = WorldRole::Hosting { guests: vec![Uid(3)] };
        directory.update(listing(1, one, now));
        assert_eq!(directory.host_of(Uid(2)), None);
        assert_eq!(directory.host_of(Uid(3)), Some(Uid(1)));

        directory.update(listing(4, WorldRole::GuestOf(Uid(9)), now));
        assert_eq!(directory.host_of(Uid(4)), Some(Uid(9)));
        directory.update(listing(4, WorldRole::Solo, now));
        assert_eq!(directory.host_of(Uid(4)), None);

        assert!(directory.remove(Uid(1), None, now));
        assert_eq!(directory.host_of(Uid(3)), None);
        assert!(!directory.remove(Uid(1), None, now));
    }

    #[test]
    fn an_update_older_than_the_listing_is_dropped() {
        let now = Instant::now();
        let mut directory = MpDirectory::default();
        directory.update(versioned(1, now, 7, 2));

        let mut late = versioned(1, now, 7, 1);
        late.nickname = "late".into();
        directory.update(late);

        let listed = directory.get(Uid(1)).unwrap();
        assert_eq!(listed.version, version(7, 2));
        assert_eq!(listed.nickname, "p1");
    }

    #[test]
    fn a_late_update_does_not_relist_a_removed_player() {
        let now = Instant::now();
        let mut directory = MpDirectory::default();
        directory.update(versioned(1, now, 7, 1));

        assert!(directory.remove(Uid(1), version(7, 3), now));
        directory.update(versioned(1, now, 7, 2));
        assert!(directory.get(Uid(1)).is_none());

        directory.update(versioned(1, now, 9, 1));
        assert!(directory.get(Uid(1)).is_some());
    }

    #[test]
    fn a_removal_older_than_the_listing_keeps_it() {
        let now = Instant::now();
        let mut directory = MpDirectory::default();
        directory.update(versioned(1, now, 9, 1));

        assert!(!directory.remove(Uid(1), version(7, 4), now));
        assert!(directory.get(Uid(1)).is_some());
    }

    #[test]
    fn an_unversioned_update_from_an_older_game_is_accepted() {
        let now = Instant::now();
        let mut directory = MpDirectory::default();
        directory.update(versioned(1, now, 9, 4));
        directory.remove(Uid(2), version(9, 4), now);

        let mut legacy = listing(1, WorldRole::Solo, now);
        legacy.nickname = "legacy".into();
        directory.update(legacy);
        directory.update(listing(2, WorldRole::Solo, now));

        assert_eq!(directory.get(Uid(1)).unwrap().nickname, "legacy");
        assert!(directory.get(Uid(2)).is_some());
    }

    #[test]
    fn an_unversioned_remove_unlists_whatever_the_listing_version() {
        let now = Instant::now();
        let mut directory = MpDirectory::default();
        directory.update(versioned(1, now, 9, 4));

        assert!(directory.remove(Uid(1), None, now));
        assert!(directory.get(Uid(1)).is_none());
    }

    #[test]
    fn an_offline_ends_its_login_and_keeps_a_newer_logins_listing() {
        let now = Instant::now();
        let mut directory = MpDirectory::default();
        directory.update(versioned(1, now, 9, 1));

        assert!(!directory.remove(Uid(1), Some(ListingVersion::offline(7)), now));
        assert!(directory.get(Uid(1)).is_some());
        assert!(directory.remove(Uid(1), Some(ListingVersion::offline(9)), now));
        directory.update(versioned(1, now, 9, 5));
        assert!(directory.get(Uid(1)).is_none());
    }

    #[test]
    fn a_tombstone_expires_with_the_listing_ttl() {
        let start = Instant::now();
        let ttl = Duration::from_secs(180);
        let mut directory = MpDirectory::default();
        directory.remove(Uid(1), version(7, 3), start);

        directory.expire(start + ttl, ttl);
        directory.update(versioned(1, start, 7, 2));
        assert!(directory.get(Uid(1)).is_none());

        directory.expire(start + ttl + Duration::from_secs(1), ttl);
        directory.update(versioned(1, start, 7, 2));
        assert!(directory.get(Uid(1)).is_some());
    }

    #[test]
    fn listings_expire_after_the_ttl_without_a_refresh() {
        let start = Instant::now();
        let ttl = Duration::from_secs(180);
        let mut directory = MpDirectory::default();
        directory.update(listing(1, WorldRole::Solo, start));
        directory.update(listing(2, WorldRole::Solo, start));
        let later = start + Duration::from_secs(100);
        directory.update(listing(2, WorldRole::Solo, later));

        assert!(directory.expire(start + ttl, ttl).is_empty());
        let expired = directory.expire(start + ttl + Duration::from_secs(1), ttl);
        assert_eq!(expired, [Uid(1)]);
        assert!(directory.get(Uid(1)).is_none());
        assert!(directory.get(Uid(2)).is_some());
    }

    #[test]
    fn the_head_picture_survives_the_bin() {
        let mut listed = listing(1, WorldRole::Solo, Instant::now());
        listed.head_picture_id = 3000;

        let back = MpListing::from_bin(listed.to_bin(), listed.version, listed.refreshed).unwrap();
        assert_eq!(back.head_picture_id, 3000);
    }

    fn bin(uid: u32, host_uid: u32, guests: Vec<u32>) -> MpListingBin {
        MpListingBin {
            uid,
            nickname: format!("p{uid}"),
            world_level: 4,
            setting: MpSettingKind::ASK,
            guests,
            host_uid,
            ..MpListingBin::default()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn published_listings_are_listed_to_others_and_a_guest_is_got_with_its_host() {
        let bus = InProcessBus::new();
        let mut tasks = JoinSet::new();
        let multi = broker(&bus, ServiceKind::Multi, 1);
        start(&multi, &MultiConfig::default(), &mut tasks)
            .await
            .unwrap();
        let game = broker(&bus, ServiceKind::Game, 4);
        let update = game.topic_part(&multi::MP_STATUS_UPDATE, 0);
        for listing in [
            bin(1, 0, vec![2]),
            bin(2, 1, Vec::new()),
            bin(3, 0, Vec::new()),
        ] {
            let notify = UpdateMpStatusNotify {
                listing: Some(listing),
                ..UpdateMpStatusNotify::default()
            };
            game.publish(&update, &notify, &Context::default())
                .await
                .unwrap();
        }
        tokio::time::sleep(Duration::from_millis(10)).await;

        let viewer = GetMpStatusListReq { viewer: 3, ..GetMpStatusListReq::default() };
        let list = game.route_part(&multi::MP_STATUS_LIST, 0);
        let listed = game.request(&list, &viewer, &Context::default()).await;
        let mut uids: Vec<u32> = listed.unwrap().listings.iter().map(|l| l.uid).collect();
        uids.sort_unstable();
        assert_eq!(uids, [1, 2]);
        let get = game.route_part(&multi::MP_STATUS_GET, 0);
        let guest = GetMpStatusReq { uid: 2, ..GetMpStatusReq::default() };
        let got = game
            .request(&get, &guest, &Context::default())
            .await
            .unwrap();
        assert_eq!(got.listing.unwrap().host_uid, 1);
        assert_eq!(got.host.unwrap().guests, [2]);

        let remove = game.topic_part(&multi::MP_STATUS_REMOVE, 0);
        let gone = RemoveMpStatusNotify { uid: 2, ..RemoveMpStatusNotify::default() };
        game.publish(&remove, &gone, &Context::default())
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(10)).await;
        let got = game
            .request(&get, &guest, &Context::default())
            .await
            .unwrap();
        assert_eq!(Retcode(got.retcode), Retcode::PLAYER_NOT_ONLINE);
    }

    fn stamped(uid: u32, login_epoch: u64, sequence: u64) -> UpdateMpStatusNotify {
        UpdateMpStatusNotify {
            listing: Some(bin(uid, 0, Vec::new())),
            version: Some(MpStatusVersion {
                login_epoch,
                sequence,
                ..MpStatusVersion::default()
            }),
            ..UpdateMpStatusNotify::default()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_late_update_after_a_versioned_remove_is_not_listed() {
        let bus = InProcessBus::new();
        let mut tasks = JoinSet::new();
        let multi = broker(&bus, ServiceKind::Multi, 1);
        start(&multi, &MultiConfig::default(), &mut tasks)
            .await
            .unwrap();
        let game = broker(&bus, ServiceKind::Game, 4);
        let update = game.topic_part(&multi::MP_STATUS_UPDATE, 0);
        let remove = game.topic_part(&multi::MP_STATUS_REMOVE, 0);
        let get = game.route_part(&multi::MP_STATUS_GET, 0);
        let one = GetMpStatusReq { uid: 1, ..GetMpStatusReq::default() };
        let gone = RemoveMpStatusNotify {
            uid: 1,
            version: stamped(1, 7, 3).version,
            ..RemoveMpStatusNotify::default()
        };

        game.publish(&remove, &gone, &Context::default())
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(10)).await;
        game.publish(&update, &stamped(1, 7, 2), &Context::default())
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(10)).await;
        let got = game.request(&get, &one, &Context::default()).await;
        assert_eq!(Retcode(got.unwrap().retcode), Retcode::PLAYER_NOT_ONLINE);

        game.publish(&update, &stamped(1, 8, 1), &Context::default())
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(10)).await;
        let got = game.request(&get, &one, &Context::default()).await;
        assert_eq!(got.unwrap().listing.unwrap().uid, 1);
    }

    async fn publish(game: &Broker, uid: u32) {
        let update = game.topic_part(&multi::MP_STATUS_UPDATE, 0);
        let notify = UpdateMpStatusNotify {
            listing: Some(bin(uid, 0, Vec::new())),
            ..UpdateMpStatusNotify::default()
        };
        game.publish(&update, &notify, &Context::default())
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    async fn got(game: &Broker, uid: u32) -> Result<GetMpStatusRsp, BrokerError> {
        let get = game.route_part(&multi::MP_STATUS_GET, 0);
        let request = GetMpStatusReq { uid, ..GetMpStatusReq::default() };

        game.request(&get, &request, &Context::default()).await
    }

    #[tokio::test(start_paused = true)]
    async fn every_copy_hears_each_listing_so_either_answers_alone() {
        for survivor in [0, 1] {
            let bus = InProcessBus::new();
            let mut copies = [JoinSet::new(), JoinSet::new()];
            for (id, tasks) in (1..).zip(&mut copies) {
                let multi = broker(&bus, ServiceKind::Multi, id);
                start(&multi, &MultiConfig::default(), tasks).await.unwrap();
            }
            let game = broker(&bus, ServiceKind::Game, 4);
            publish(&game, 1).await;

            copies[1 - survivor].abort_all();
            tokio::time::sleep(Duration::from_millis(10)).await;
            let listing = got(&game, 1).await.unwrap().listing;
            assert_eq!(
                listing.map(|listing| listing.uid),
                Some(1),
                "copy {survivor}"
            );
        }
    }

    type Listed = Arc<std::sync::Mutex<Vec<ServerInfo>>>;

    /// Node, listing whatever `listed` holds right now.
    async fn fake_node(bus: &InProcessBus, listed: &Listed, tasks: &mut Tasks) {
        let node = broker(bus, ServiceKind::Node, 1);
        let group = Delivery::Queue(QueueGroup::service(ServiceKind::Node));
        let route = node.route(&node::SERVER_LIST);
        let mut list = node.serve(&route, group).await.unwrap();
        let listed = Arc::clone(listed);
        tasks.spawn(async move {
            while let Some(request) = list.next().await {
                let servers = listed.lock().unwrap().clone();
                let reply = ListServersRsp { servers, ..ListServersRsp::default() };
                request.reply(&reply).await.unwrap();
            }
            (MultiService::Mp, PartitionMap::REGION)
        });
    }

    fn running_mp(id: u32) -> ServerInfo {
        let services = Endpoint {
            name: crate::SERVICES_ENDPOINT.into(),
            address: "mail,mp".into(),
            ..Endpoint::default()
        };
        ServerInfo {
            kind: u32::from(ServiceKind::Multi as u8),
            server_id: id,
            endpoints: vec![services],
            ..ServerInfo::default()
        }
    }

    /// Copy 1 answers with uid 1 listed, then copy 2 joins, node lists both and uid 2 is heard.
    async fn joined_a_live_copy() -> (InProcessBus, Broker, [Tasks; 3]) {
        let bus = InProcessBus::new();
        let mut tasks = [JoinSet::new(), JoinSet::new(), JoinSet::new()];
        let listed = Listed::new(std::sync::Mutex::new(vec![running_mp(1)]));
        fake_node(&bus, &listed, &mut tasks[0]).await;
        let game = broker(&bus, ServiceKind::Game, 4);
        let first = broker(&bus, ServiceKind::Multi, 1);
        start(&first, &MultiConfig::default(), &mut tasks[1])
            .await
            .unwrap();
        publish(&game, 1).await;

        let second = broker(&bus, ServiceKind::Multi, 2);
        start(&second, &MultiConfig::default(), &mut tasks[2])
            .await
            .unwrap();
        listed.lock().unwrap().push(running_mp(2));
        publish(&game, 2).await;

        (bus, game, tasks)
    }

    /// The listed uid of `uid` from two asks in a row, so each copy answering gets a turn.
    async fn asked_twice(game: &Broker, uid: u32) -> [Option<u32>; 2] {
        let mut answers = [None, None];
        for answer in &mut answers {
            let got = got(game, uid).await.unwrap();
            *answer = got.listing.map(|listing| listing.uid);
        }

        answers
    }

    #[tokio::test(start_paused = true)]
    async fn a_copy_joining_a_live_one_answers_only_after_a_refresh_and_with_what_it_heard() {
        let (_bus, game, _tasks) = joined_a_live_copy().await;
        assert_eq!(
            asked_twice(&game, 1).await,
            [Some(1); 2],
            "only copy 1 answers"
        );

        tokio::time::sleep(WARM_UP + WARM_CHECK).await;
        let mut before_it_joined = asked_twice(&game, 1).await;
        before_it_joined.sort_unstable();
        assert_eq!(before_it_joined, [None, Some(1)]);
        assert_eq!(asked_twice(&game, 2).await, [Some(2); 2]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_warming_copy_answers_once_the_live_one_stops_answering() {
        let (_bus, game, mut tasks) = joined_a_live_copy().await;
        tasks[1].abort_all();
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert!(got(&game, 2).await.is_err(), "still warming");

        tokio::time::sleep(WARM_CHECK * 2).await;
        let listing = got(&game, 2).await.unwrap().listing;
        assert_eq!(listing.map(|listing| listing.uid), Some(2));
    }

    #[tokio::test(start_paused = true)]
    async fn a_copy_restarted_beside_a_warming_one_answers_at_once() {
        let (bus, game, mut tasks) = joined_a_live_copy().await;
        tasks[1].abort_all();
        tokio::time::sleep(Duration::from_millis(10)).await;

        let mut restarted = JoinSet::new();
        let first = broker(&bus, ServiceKind::Multi, 1);
        start(&first, &MultiConfig::default(), &mut restarted)
            .await
            .unwrap();
        publish(&game, 3).await;

        let listing = got(&game, 3).await.unwrap().listing;
        assert_eq!(listing.map(|listing| listing.uid), Some(3));
    }
}
