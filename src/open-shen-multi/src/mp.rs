//! The co-op directory: who is open for co-op, who hosts whom, and the "join a world" list.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use open_shen_transport::catalogue::multi;
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::{
    GetMpStatusListReq, GetMpStatusListRsp, GetMpStatusReq, GetMpStatusRsp, MpListingBin,
    MpSettingKind, RemoveMpStatusNotify, UpdateMpStatusNotify,
};
use open_shen_transport::{Broker, BrokerError, FailStatus};
use open_shen_types::{Retcode, Uid};
use rand::RngExt;
use tokio::sync::{Semaphore, mpsc, oneshot};
use tokio::task::JoinSet;
use tracing::debug;

use crate::config::MultiConfig;
use crate::service::{Fail, MultiService, serve_rpc, serve_topic_in_order};

/// A world holds at most four players, host included.
const MAX_WORLD_PLAYERS: usize = 4;
/// The game refreshes every 60 s; three missed refreshes drop the listing.
const LISTING_TTL: Duration = Duration::from_secs(180);
/// About what the client's co-op list shows.
const JOIN_LIST_LIMIT: usize = 20;
const EXPIRE_EVERY: Duration = Duration::from_secs(1);
const QUEUE: usize = 256;

type Tasks = JoinSet<(MultiService, Partition)>;

/// The client's `MpSettingType`; its `NO_ENTER` is `Refuse`.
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
    pub(crate) refreshed: Instant,
}

#[derive(Debug, Default)]
pub(crate) struct MpDirectory {
    by_uid: HashMap<Uid, MpListing>,
    /// Guest to host, from the hosts' guest lists; a guest's own role answers first.
    host_of: HashMap<Uid, Uid>,
}

impl MpDirectory {
    /// Replaces the listing and rebuilds `host_of` entries for its guests.
    pub(crate) fn update(&mut self, listing: MpListing) {
        let uid = listing.uid;
        self.host_of.retain(|_, host| *host != uid);
        if let WorldRole::Hosting { guests } = &listing.role {
            for &guest in guests {
                self.host_of.insert(guest, uid);
            }
        }

        self.by_uid.insert(uid, listing);
    }

    pub(crate) fn remove(&mut self, uid: Uid) -> bool {
        self.host_of.remove(&uid);
        self.host_of.retain(|_, host| *host != uid);

        self.by_uid.remove(&uid).is_some()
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

    /// Hosts the viewer may join, a random sample of at most `limit`; `below(n)` draws `0..n`.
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
            .filter(|listing| self.may_join(listing, viewer, viewer_blacklist))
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

    fn may_join(&self, listing: &MpListing, viewer: Uid, viewer_blacklist: &[Uid]) -> bool {
        let players = match &listing.role {
            WorldRole::Solo => 1,
            WorldRole::Hosting { guests } => 1 + guests.len(),
            WorldRole::GuestOf(_) => return false,
        };

        listing.uid != viewer
            && listing.setting != MpSetting::Refuse
            && !self.host_of.contains_key(&listing.uid)
            && players < MAX_WORLD_PLAYERS
            && !viewer_blacklist.contains(&listing.uid)
            && !listing.blacklist.contains(&viewer)
    }

    /// Drops listings not refreshed within `ttl`.
    pub(crate) fn expire(&mut self, now: Instant, ttl: Duration) -> Vec<Uid> {
        let stale: Vec<Uid> = self
            .by_uid
            .values()
            .filter(|listing| now.saturating_duration_since(listing.refreshed) > ttl)
            .map(|listing| listing.uid)
            .collect();
        for &uid in &stale {
            self.remove(uid);
        }

        stale
    }
}

impl MpListing {
    fn from_bin(bin: MpListingBin, now: Instant) -> Result<Self, Fail> {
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
            (0, false) => WorldRole::Hosting {
                guests: bin.guests.into_iter().map(Uid).collect(),
            },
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
    Remove(Uid),
    List {
        request: GetMpStatusListReq,
        reply: oneshot::Sender<GetMpStatusListRsp>,
    },
    Get {
        uid: Uid,
        reply: oneshot::Sender<GetMpStatusRsp>,
    },
}

/// Serves the directory on partition 0; returns where node's offline players go.
pub(crate) async fn start(
    broker: &Broker,
    config: &MultiConfig,
    tasks: &mut Tasks,
) -> Result<mpsc::Sender<Vec<Uid>>, BrokerError> {
    let (commands, inbox) = mpsc::channel(QUEUE);
    let (offline, offline_inbox) = mpsc::channel(QUEUE);
    let limit = Arc::new(Semaphore::new(config.max_inflight));
    let tag = (MultiService::Mp, PartitionMap::REGION);

    let sender = commands.clone();
    let update = move |notify: UpdateMpStatusNotify| {
        let sender = sender.clone();
        async move {
            let bin = notify.listing.unwrap_or_default();
            let listing = MpListing::from_bin(bin, now())?;
            ask(&sender, Command::Update(listing)).await
        }
    };
    serve_topic_in_order(broker, &multi::MP_STATUS_UPDATE, tag, tasks, update).await?;

    let sender = commands.clone();
    let remove = move |notify: RemoveMpStatusNotify| {
        let sender = sender.clone();
        async move { ask(&sender, Command::Remove(Uid(notify.uid))).await }
    };
    serve_topic_in_order(broker, &multi::MP_STATUS_REMOVE, tag, tasks, remove).await?;

    let sender = commands.clone();
    let list = move |request, _| {
        let sender = sender.clone();
        async move {
            let (reply, answer) = oneshot::channel();
            ask(&sender, Command::List { request, reply }).await?;
            answer.await.map_err(|_| stopped())
        }
    };
    serve_rpc(broker, &multi::MP_STATUS_LIST, tag, &limit, tasks, list).await?;

    let get = move |request: GetMpStatusReq, _| {
        let sender = commands.clone();
        async move {
            let (reply, answer) = oneshot::channel();
            let uid = Uid(request.uid);
            ask(&sender, Command::Get { uid, reply }).await?;
            answer.await.map_err(|_| stopped())
        }
    };
    serve_rpc(broker, &multi::MP_STATUS_GET, tag, &limit, tasks, get).await?;

    tasks.spawn(async move {
        serve(inbox, offline_inbox).await;
        tag
    });

    Ok(offline)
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
async fn serve(mut inbox: mpsc::Receiver<Command>, mut offline: mpsc::Receiver<Vec<Uid>>) {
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
            Some(uids) = offline.recv() => {
                for uid in uids {
                    directory.remove(uid);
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
            Command::Remove(uid) => {
                self.remove(uid);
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
    use open_shen_transport::{Context, InProcessBus, ServiceKind};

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
            refreshed: at,
        }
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
    fn joinable_excludes_refusing_guests_full_worlds_and_blacklists_both_ways() {
        let now = Instant::now();
        let mut directory = MpDirectory::default();
        let mut refusing = listing(2, WorldRole::Solo, now);
        refusing.setting = MpSetting::Refuse;
        let full = WorldRole::Hosting {
            guests: vec![Uid(31), Uid(32), Uid(33)],
        };
        let mut blocks_viewer = listing(5, WorldRole::Solo, now);
        blocks_viewer.blacklist = vec![Uid(1)];
        let hosting = WorldRole::Hosting {
            guests: vec![Uid(71), Uid(72)],
        };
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
        assert_eq!(uids(joinable), [7, 8]);
    }

    #[test]
    fn a_guest_listed_only_by_its_host_is_not_joinable() {
        let now = Instant::now();
        let mut directory = MpDirectory::default();
        let hosting = WorldRole::Hosting {
            guests: vec![Uid(4)],
        };
        directory.update(listing(3, hosting, now));
        directory.update(listing(4, WorldRole::Solo, now));

        assert_eq!(uids(directory.joinable(Uid(1), &[], 20, &mut first)), [3]);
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
        let two = WorldRole::Hosting {
            guests: vec![Uid(2), Uid(3)],
        };
        directory.update(listing(1, two, now));
        assert_eq!(directory.host_of(Uid(2)), Some(Uid(1)));
        assert_eq!(directory.host_of(Uid(3)), Some(Uid(1)));

        let one = WorldRole::Hosting {
            guests: vec![Uid(3)],
        };
        directory.update(listing(1, one, now));
        assert_eq!(directory.host_of(Uid(2)), None);
        assert_eq!(directory.host_of(Uid(3)), Some(Uid(1)));

        directory.update(listing(4, WorldRole::GuestOf(Uid(9)), now));
        assert_eq!(directory.host_of(Uid(4)), Some(Uid(9)));
        directory.update(listing(4, WorldRole::Solo, now));
        assert_eq!(directory.host_of(Uid(4)), None);

        assert!(directory.remove(Uid(1)));
        assert_eq!(directory.host_of(Uid(3)), None);
        assert!(!directory.remove(Uid(1)));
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

        let back = MpListing::from_bin(listed.to_bin(), listed.refreshed).unwrap();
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

        let viewer = GetMpStatusListReq {
            viewer: 3,
            ..GetMpStatusListReq::default()
        };
        let list = game.route_part(&multi::MP_STATUS_LIST, 0);
        let listed = game.request(&list, &viewer, &Context::default()).await;
        let uids: Vec<u32> = listed.unwrap().listings.iter().map(|l| l.uid).collect();
        assert_eq!(uids, [1]);
        let get = game.route_part(&multi::MP_STATUS_GET, 0);
        let guest = GetMpStatusReq {
            uid: 2,
            ..GetMpStatusReq::default()
        };
        let got = game
            .request(&get, &guest, &Context::default())
            .await
            .unwrap();
        assert_eq!(got.listing.unwrap().host_uid, 1);
        assert_eq!(got.host.unwrap().guests, [2]);

        let remove = game.topic_part(&multi::MP_STATUS_REMOVE, 0);
        let gone = RemoveMpStatusNotify {
            uid: 2,
            ..RemoveMpStatusNotify::default()
        };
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
}
