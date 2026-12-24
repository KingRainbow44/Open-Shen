use std::collections::{BTreeMap, BTreeSet};
use std::convert::Infallible;
use std::num::NonZeroU16;
use std::time::Duration;

use open_shen_common::proto::{ChatMessageBin, PlayerBrief, ShowAvatarBlobs};
use open_shen_data::DataVersion;
use open_shen_transport::catalogue::{game, multi};
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::{
    AddBlacklistReq, AddBlacklistRsp, AskFriendReq, AskFriendRsp, ChatReceived, DealFriendReq,
    DealFriendRsp, DeleteFriendReq, DeleteFriendRsp, FriendAdded, FriendAsked, FriendRemoved,
    GetFriendsReq, GetFriendsRsp, GetPlayerBriefsReq, GetPlayerBriefsRsp, GetShowAvatarsReq,
    GetShowAvatarsRsp, PeekBriefsReq, PeekBriefsRsp, PeekChatsReq, PeekChatsRsp, PeerEditReq,
    PeerEditRsp, PullPrivateChatReq, PullPrivateChatRsp, PullRecentChatReq, PullRecentChatRsp,
    ReadPrivateChatNotify, RecentChat, RemoveBlacklistReq, RemoveBlacklistRsp, SendPrivateChatReq,
    SendPrivateChatRsp, SetFriendRemarkReq, SetFriendRemarkRsp, SocialPushNotify,
    UpdatePlayerBriefNotify, send_private_chat_req, social_push_notify,
};
use open_shen_transport::{Broker, BrokerError, ClockOffset, Context, FailStatus};
use open_shen_types::{Retcode, Uid, UnixMillis};
use tracing::{debug, warn};

use super::brief::{self, MAX_BRIEF_UIDS, StoredBrief};
use super::chat::{self, ChatBody, ChatError, ChatKey, ChatSeq, Conversation};
use super::record::{Applied, Half, SocialError, SocialLimits, SocialRecord};
use crate::config::MultiConfig;
use crate::delivery::push::Pusher;
use crate::lease::Owned;
use crate::plugin::Plugins;
use crate::proto::{BriefBin, ChatBin, SocialBin};
use crate::service::{Fail, MultiService};
use crate::store::blobs::{BlobKind, BlobStore, StoreError};
use crate::store::record::Stored;
use crate::store::slots::{SlotGuard, Slots};

/// Caps a pull's `pull_num`.
const MAX_PULL: usize = 100;
const PEER_TRIES: u32 = 3;

/// A refusal the client sees as a retcode, or a failure the caller sees as a reply status.
type Outcome<T> = Result<Result<T, SocialError>, Fail>;

/// The stored brief is newer than the published one.
struct OlderBrief;

/// A resend's first try may have applied, its reply lost to a timeout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Attempt {
    First,
    Resend,
}

impl Stored for SocialRecord {
    type Bin = SocialBin;
    const KIND: BlobKind = BlobKind::Social;

    fn to_bin(&self) -> SocialBin {
        SocialRecord::to_bin(self)
    }

    fn from_bin(bin: SocialBin) -> Self {
        SocialRecord::from_bin(bin)
    }
}

impl Stored for StoredBrief {
    type Bin = BriefBin;
    const KIND: BlobKind = BlobKind::Brief;

    fn to_bin(&self) -> BriefBin {
        let show_avatars = self
            .show_avatars
            .clone()
            .map(|avatars| ShowAvatarBlobs { avatars, ..ShowAvatarBlobs::default() });
        BriefBin {
            brief: Some(self.brief.clone()),
            show_avatars,
            ..BriefBin::default()
        }
    }

    fn from_bin(bin: BriefBin) -> Self {
        Self {
            brief: bin.brief.unwrap_or_default(),
            show_avatars: bin.show_avatars.map(|blobs| blobs.avatars),
        }
    }
}

impl Stored for Conversation {
    type Bin = ChatBin;
    const KIND: BlobKind = BlobKind::Chat;

    fn to_bin(&self) -> ChatBin {
        Conversation::to_bin(self)
    }

    fn from_bin(bin: ChatBin) -> Self {
        Conversation::from_bin(bin)
    }
}

/// One per process, shared by every social partition it serves.
///
/// Records are keyed by uid.
pub(crate) struct SocialService {
    broker: Broker,
    store: BlobStore,
    pusher: Pusher,
    records: Slots<Uid, SocialRecord>,
    briefs: Slots<Uid, StoredBrief>,
    chats: Slots<ChatKey, Conversation>,
    limits: SocialLimits,
    chat_history: usize,
    partitions: PartitionMap,
    clock: ClockOffset,
    plugins: Plugins,
}

impl SocialService {
    pub(crate) fn new(
        broker: Broker,
        config: &MultiConfig,
        limits: SocialLimits,
        clock: ClockOffset,
        owned: Owned,
    ) -> Self {
        let idle = Duration::from_millis(config.cache_idle_ms);
        Self {
            store: BlobStore::new(broker.clone(), owned),
            pusher: Pusher::new(broker.clone(), MultiService::Social),
            broker,
            records: Slots::new(MultiService::Social, idle),
            briefs: Slots::new(MultiService::Social, idle),
            chats: Slots::new(MultiService::Social, idle),
            limits,
            chat_history: config.social.chat_history,
            partitions: PartitionMap::new(
                NonZeroU16::new(config.partitions).expect("multi config validated at startup"),
            ),
            clock,
            plugins: Plugins::default(),
        }
    }

    pub(crate) fn with_plugins(self, plugins: Plugins) -> Self {
        Self { plugins, ..self }
    }

    pub(crate) fn broker(&self) -> &Broker {
        &self.broker
    }

    /// Drops idle records, briefs and conversations.
    pub(crate) fn sweep(&self, now: tokio::time::Instant) {
        self.records.sweep(now);
        self.briefs.sweep(now);
        self.chats.sweep(now);
    }

    /// Drops what this process cached of `partition`, so a win back reloads it.
    pub(crate) fn forget(&self, partition: Partition) {
        let moved = |uid: &Uid| self.partitions.of_uid(*uid) == partition;
        self.records.evict(moved);
        self.briefs.evict(moved);
        self.chats
            .evict(|key| key.partition(self.partitions) == partition);
    }

    pub(crate) async fn friends(
        &self,
        partition: Partition,
        request: GetFriendsReq,
    ) -> Result<GetFriendsRsp, Fail> {
        let uid = Uid(request.uid);
        self.check_owner(partition, uid)?;

        let guard = self.record(uid).await?;
        let record = loaded(&guard);

        Ok(GetFriendsRsp {
            friends: record.friend_bins(),
            asks: record.ask_bins(),
            blacklist: record.blacklist.iter().map(|uid| uid.0).collect(),
            ..GetFriendsRsp::default()
        })
    }

    pub(crate) async fn remark(
        &self,
        partition: Partition,
        request: SetFriendRemarkReq,
    ) -> Result<SetFriendRemarkRsp, Fail> {
        let uid = Uid(request.uid);
        self.check_owner(partition, uid)?;

        let mut guard = self.record(uid).await?;
        let other = Uid(request.other);
        let remarked = self
            .edit(&mut guard, (uid.0, 0), |record: &mut SocialRecord| {
                record.set_remark(other, request.remark.clone())
            })
            .await?;
        if let Err(refused) = remarked {
            return Ok(SetFriendRemarkRsp {
                retcode: refused.retcode().0,
                ..SetFriendRemarkRsp::default()
            });
        }

        Ok(SetFriendRemarkRsp::default())
    }

    pub(crate) async fn unblock(
        &self,
        partition: Partition,
        request: RemoveBlacklistReq,
    ) -> Result<RemoveBlacklistRsp, Fail> {
        let uid = Uid(request.uid);
        self.check_owner(partition, uid)?;

        let mut guard = self.record(uid).await?;
        let Ok(()) = self
            .edit(&mut guard, (uid.0, 0), |record: &mut SocialRecord| {
                record.unblock(Uid(request.other));
                Ok::<_, Infallible>(())
            })
            .await?;

        Ok(RemoveBlacklistRsp::default())
    }

    pub(crate) async fn ask(
        &self,
        partition: Partition,
        request: AskFriendReq,
    ) -> Result<AskFriendRsp, Fail> {
        let (from, to, at) = (Uid(request.from), Uid(request.to), self.clock.now());
        let asked = self
            .pair(
                partition,
                (from, Some(Half::Ask)),
                (to, Some(Half::Asked { at })),
            )
            .await?;

        if let Err(refused) = asked {
            return Ok(AskFriendRsp {
                retcode: refused.retcode().0,
                ..AskFriendRsp::default()
            });
        }

        self.plugins.friend_requested(from, to);
        let push = FriendAsked {
            from: from.0,
            brief: self.brief_of(partition, from).await,
            at_ms: at.0,
            ..FriendAsked::default()
        };
        self.push(to, social_push_notify::Push::Asked(push)).await;

        Ok(AskFriendRsp::default())
    }

    pub(crate) async fn deal(
        &self,
        partition: Partition,
        request: DealFriendReq,
    ) -> Result<DealFriendRsp, Fail> {
        let (uid, asker, at) = (Uid(request.uid), Uid(request.asker), self.clock.now());
        let halves = if request.accept {
            (Half::Accept { at }, Some(Half::Accepted { at }))
        } else {
            (Half::Reject, None)
        };
        let dealt = self
            .pair(partition, (uid, Some(halves.0)), (asker, halves.1))
            .await?;
        if let Err(refused) = dealt {
            return Ok(DealFriendRsp {
                retcode: refused.retcode().0,
                ..DealFriendRsp::default()
            });
        }

        if request.accept {
            let push = FriendAdded {
                uid: uid.0,
                brief: self.brief_of(partition, uid).await,
                ..FriendAdded::default()
            };
            self.push(asker, social_push_notify::Push::Added(push))
                .await;
        }

        Ok(DealFriendRsp::default())
    }

    pub(crate) async fn delete(
        &self,
        partition: Partition,
        request: DeleteFriendReq,
    ) -> Result<DeleteFriendRsp, Fail> {
        let (uid, other) = (Uid(request.uid), Uid(request.other));
        let deleted = self
            .pair(
                partition,
                (uid, Some(Half::Delete)),
                (other, Some(Half::Deleted)),
            )
            .await?;
        let retcode = self.unfriended(uid, other, deleted).await;

        Ok(DeleteFriendRsp { retcode: retcode.0, ..DeleteFriendRsp::default() })
    }

    pub(crate) async fn block(
        &self,
        partition: Partition,
        request: AddBlacklistReq,
    ) -> Result<AddBlacklistRsp, Fail> {
        let (uid, other) = (Uid(request.uid), Uid(request.other));
        let blocked = self
            .pair(
                partition,
                (uid, Some(Half::Block)),
                (other, Some(Half::Blocked)),
            )
            .await?;
        let retcode = self.unfriended(uid, other, blocked).await;

        Ok(AddBlacklistRsp { retcode: retcode.0, ..AddBlacklistRsp::default() })
    }

    /// The higher uid's half, asked by the lower uid's partition.
    pub(crate) async fn peer_apply(
        &self,
        partition: Partition,
        request: PeerEditReq,
    ) -> Result<PeerEditRsp, Fail> {
        let uid = Uid(request.uid);
        self.check_owner(partition, uid)?;

        let Some(half) = Half::from_peer(request.kind, UnixMillis(request.at_ms)) else {
            return Err(Fail::bad_request(format!(
                "unknown peer edit {}",
                request.kind.0
            )));
        };

        let attempt = match request.resend {
            true => Attempt::Resend,
            false => Attempt::First,
        };

        let reply = match self
            .apply_local(uid, Uid(request.other), half, attempt)
            .await?
        {
            Ok(applied) => PeerEditRsp {
                changed: applied != Applied::Unchanged,
                unfriended: applied == Applied::Unfriended,
                ..PeerEditRsp::default()
            },
            Err(refused) => PeerEditRsp {
                retcode: refused.retcode().0,
                ..PeerEditRsp::default()
            },
        };

        Ok(reply)
    }

    /// Unknown uids are left out.
    ///
    /// The viewer's own relation comes with each brief.
    pub(crate) async fn brief_get(
        &self,
        partition: Partition,
        request: GetPlayerBriefsReq,
    ) -> Result<GetPlayerBriefsRsp, Fail> {
        let viewer = Uid(request.viewer);
        self.check_owner(partition, viewer)?;

        if request.uids.len() > MAX_BRIEF_UIDS {
            return Err(Fail::bad_request(format!(
                "{} uids asked, over {MAX_BRIEF_UIDS}",
                request.uids.len()
            )));
        }

        let record = loaded(&self.record(viewer).await?).clone();
        let uids: Vec<Uid> = request.uids.iter().copied().map(Uid).collect();
        let mut briefs = self.briefs_of(partition, &uids).await?;
        let found: Vec<Uid> = briefs.keys().copied().collect();
        let online = match found.is_empty() {
            true => Default::default(),
            false => self.pusher.locate(&found).await.map_err(unavailable)?,
        };

        let mut entries = Vec::with_capacity(briefs.len());
        for uid in uids {
            if let Some(stored) = briefs.remove(&uid) {
                entries.push(brief::entry(stored, &record, online.contains_key(&uid)));
            }
        }

        Ok(GetPlayerBriefsRsp { entries, ..GetPlayerBriefsRsp::default() })
    }

    pub(crate) async fn brief_peek(
        &self,
        partition: Partition,
        request: PeekBriefsReq,
    ) -> Result<PeekBriefsRsp, Fail> {
        let mut briefs = Vec::with_capacity(request.uids.len());
        for uid in request.uids.into_iter().map(Uid) {
            self.check_owner(partition, uid)?;
            briefs.extend(self.stored_brief(uid).await?);
        }

        Ok(PeekBriefsRsp { briefs, ..PeekBriefsRsp::default() })
    }

    pub(crate) async fn brief_update(
        &self,
        partition: Partition,
        notify: UpdatePlayerBriefNotify,
    ) -> Result<(), Fail> {
        let uid = Uid(notify.uid);
        self.check_owner(partition, uid)?;

        let brief = PlayerBrief { uid: uid.0, ..notify.brief.unwrap_or_default() };
        let show_avatars = notify.show_avatars.map(|blobs| blobs.avatars);
        let mut guard = self.brief(uid).await?;
        let published = self
            .edit(&mut guard, (uid.0, 0), |stored: &mut StoredBrief| {
                let merged = brief::merge(stored, brief.clone(), show_avatars.clone());
                *stored = merged.ok_or(OlderBrief)?;
                Ok(())
            })
            .await?;
        if let Err(OlderBrief) = published {
            debug!("brief of uid {} older than the stored one dropped", uid.0);
        }

        Ok(())
    }

    pub(crate) async fn show_avatars(
        &self,
        partition: Partition,
        request: GetShowAvatarsReq,
    ) -> Result<GetShowAvatarsRsp, Fail> {
        let uid = Uid(request.uid);
        self.check_owner(partition, uid)?;

        let guard = self.brief(uid).await?;
        let stored = guard.state.as_ref().expect("a locked slot is loaded");
        let published = (stored.version != DataVersion(0)).then(|| stored.value.clone());

        let reply = match brief::show_avatars(published) {
            Ok(show_avatars) => GetShowAvatarsRsp { show_avatars, ..GetShowAvatarsRsp::default() },
            Err(refused) => {
                GetShowAvatarsRsp { retcode: refused.0, ..GetShowAvatarsRsp::default() }
            }
        };

        Ok(reply)
    }

    /// Checks only the lower uid's friendship: a block ends it on both sides.
    pub(crate) async fn chat_send(
        &self,
        partition: Partition,
        request: SendPrivateChatReq,
    ) -> Result<SendPrivateChatRsp, Fail> {
        let (from, to) = (Uid(request.from), Uid(request.to));
        let key = ChatKey::new(from, to);
        self.check_owner(partition, key.low())?;

        let body = match request.body {
            Some(send_private_chat_req::Body::Text(text)) => ChatBody::Text(text),
            Some(send_private_chat_req::Body::Icon(icon)) => ChatBody::Icon(icon),
            None => {
                let empty = ChatError::Text(Retcode::RPIVATE_CHAT_INVALID_CONTENT_TYPE);
                return Ok(chat_refused(empty));
            }
        };
        if let Err(refused) = chat::check_body(&body) {
            return Ok(chat_refused(refused));
        }

        let mut low = self.record(key.low()).await?;
        if from == to || !loaded(&low).friends.contains_key(&key.high()) {
            return Ok(chat_refused(ChatError::NotFriend));
        }

        let message = self.append_chat(key, from, body).await?;
        if !loaded(&low).chat_peers.contains(&key.high()) {
            self.add_chat_peers(partition, key, &mut low).await;
        }
        drop(low);

        let reply = SendPrivateChatRsp {
            seq: message.seq,
            at_ms: message.at_ms,
            ..SendPrivateChatRsp::default()
        };
        let push = ChatReceived { message: Some(message), ..ChatReceived::default() };
        self.push(to, social_push_notify::Push::Chat(push)).await;

        Ok(reply)
    }

    pub(crate) async fn chat_pull(
        &self,
        partition: Partition,
        request: PullPrivateChatReq,
    ) -> Result<PullPrivateChatRsp, Fail> {
        let key = ChatKey::new(Uid(request.uid), Uid(request.peer));
        self.check_owner(partition, key.low())?;

        if !self.chat_friends(key).await? {
            return Ok(PullPrivateChatRsp {
                retcode: ChatError::NotFriend.retcode().0,
                ..PullPrivateChatRsp::default()
            });
        }

        let before = (request.before_seq != 0).then_some(ChatSeq(request.before_seq));
        let count = (request.count as usize).min(MAX_PULL);
        let guard = self.chat(key).await?;
        let page = loaded(&guard).page(before, count);

        Ok(PullPrivateChatRsp {
            messages: page.into_iter().map(|message| message.to_bin()).collect(),
            ..PullPrivateChatRsp::default()
        })
    }

    /// Dropped between non-friends.
    ///
    /// A notify has no reply to refuse with.
    pub(crate) async fn chat_read(
        &self,
        partition: Partition,
        notify: ReadPrivateChatNotify,
    ) -> Result<(), Fail> {
        let reader = Uid(notify.uid);
        let key = ChatKey::new(reader, Uid(notify.peer));
        self.check_owner(partition, key.low())?;

        if !self.chat_friends(key).await? {
            debug!("read of uid {}'s chat with a non-friend dropped", reader.0);
            return Ok(());
        }

        let mut guard = self.chat(key).await?;
        let row = (key.low().0, key.high().0);
        let Ok(()) = self
            .edit(&mut guard, row, |conversation: &mut Conversation| {
                conversation.mark_read(reader, key);
                Ok::<_, Infallible>(())
            })
            .await?;

        Ok(())
    }

    /// Copies the chat peers and lets go of the record before reading any conversation.
    pub(crate) async fn chat_recent(
        &self,
        partition: Partition,
        request: PullRecentChatReq,
    ) -> Result<PullRecentChatRsp, Fail> {
        let uid = Uid(request.uid);
        self.check_owner(partition, uid)?;

        let peers = loaded(&self.record(uid).await?).chat_peers.clone();

        let mut grouped: BTreeMap<Partition, Vec<Uid>> = BTreeMap::new();
        for peer in peers {
            let owner = ChatKey::new(uid, peer).partition(self.partitions);
            grouped.entry(owner).or_default().push(peer);
        }

        let mut chats = Vec::new();
        for (owner, peers) in grouped {
            if owner == partition {
                chats.extend(self.recent(uid, &peers).await?);
                continue;
            }

            let request = PeekChatsReq {
                viewer: uid.0,
                peers: peers.iter().map(|peer| peer.0).collect(),
                ..PeekChatsReq::default()
            };
            let route = self.broker.route_part(&multi::SOCIAL_CHAT_PEEK, owner.0);
            let context = Context::default();
            let peeked = self.broker.request(&route, &request, &context);
            chats.extend(peeked.await.map_err(unavailable)?.chats);
        }

        Ok(PullRecentChatRsp { chats, ..PullRecentChatRsp::default() })
    }

    pub(crate) async fn chat_peek(
        &self,
        partition: Partition,
        request: PeekChatsReq,
    ) -> Result<PeekChatsRsp, Fail> {
        let viewer = Uid(request.viewer);
        let peers: Vec<Uid> = request.peers.into_iter().map(Uid).collect();
        for &peer in &peers {
            self.check_owner(partition, ChatKey::new(viewer, peer).low())?;
        }

        Ok(PeekChatsRsp {
            chats: self.recent(viewer, &peers).await?,
            ..PeekChatsRsp::default()
        })
    }

    /// Refuses a uid another partition owns, so one record never has two writers.
    fn check_owner(&self, partition: Partition, uid: Uid) -> Result<(), Fail> {
        let owner = self.partitions.of_uid(uid);
        if owner == partition {
            return Ok(());
        }

        let reason = format!(
            "uid {} is partition {}'s, not {}'s",
            uid.0, owner.0, partition.0
        );

        Err(Fail::bad_request(reason))
    }

    /// Saves the lower record last, so a refusal writes nothing.
    ///
    /// A higher `Ask` is checked first.
    async fn pair(
        &self,
        partition: Partition,
        (a, a_half): (Uid, Option<Half>),
        (b, b_half): (Uid, Option<Half>),
    ) -> Outcome<(Applied, Applied)> {
        if a == b {
            return Ok(Err(SocialError::SelfTarget));
        }

        let ((low, low_half), (high, mut high_half)) = if a < b {
            ((a, a_half), (b, b_half))
        } else {
            ((b, b_half), (a, a_half))
        };
        self.check_owner(partition, low)?;

        if matches!(low_half, Some(Half::Asked { .. })) && self.stored_brief(low).await?.is_none() {
            return Ok(Err(SocialError::NoSuchPlayer));
        }

        let mut guard = self.record(low).await?;

        let mut high_applied = Applied::Unchanged;
        if high_half == Some(Half::Ask) {
            high_half = None;
            match self.apply_half(partition, high, low, Half::Ask).await? {
                Ok(applied) => high_applied = applied,
                Err(refused) => return Ok(Err(refused)),
            }
        }

        // We try the lower half out before the higher one is stored.
        if let Some(half) = low_half {
            let mut record = loaded(&guard).clone();
            if let Err(refused) = record.apply(high, half, &self.limits) {
                return Ok(Err(refused));
            }
        }

        if let Some(half) = high_half {
            match self.apply_half(partition, high, low, half).await? {
                Ok(applied) => high_applied = applied,
                Err(refused) => return Ok(Err(refused)),
            }
        }

        let mut low_applied = Applied::Unchanged;
        if let Some(half) = low_half {
            let applied = self
                .edit(&mut guard, (low.0, 0), |record: &mut SocialRecord| {
                    record.apply(high, half, &self.limits)
                })
                .await?;
            match applied {
                Ok(applied) => low_applied = applied,
                Err(refused) => return Ok(Err(refused)),
            }
        }

        if a < b {
            Ok(Ok((low_applied, high_applied)))
        } else {
            Ok(Ok((high_applied, low_applied)))
        }
    }

    /// `uid`'s half here when this partition owns it, else through its partition's `peer.apply`.
    async fn apply_half(
        &self,
        partition: Partition,
        uid: Uid,
        other: Uid,
        half: Half,
    ) -> Outcome<Applied> {
        let owner = self.partitions.of_uid(uid);
        if owner == partition {
            return self.apply_local(uid, other, half, Attempt::First).await;
        }

        let (kind, at) = half.to_peer();
        let mut request = PeerEditReq {
            uid: uid.0,
            other: other.0,
            kind,
            at_ms: at.0,
            ..PeerEditReq::default()
        };
        let route = self.broker.route_part(&multi::SOCIAL_PEER_APPLY, owner.0);
        let (context, mut left) = (Context::default(), PEER_TRIES);
        let reply = loop {
            let sent = self.broker.request(&route, &request, &context).await;
            left -= 1;
            match sent {
                Err(BrokerError::Timeout { .. }) if left > 0 => request.resend = true,
                Err(error) => return Err(unavailable(error)),
                Ok(reply) => break reply,
            }
        };

        let retcode = Retcode(reply.retcode);
        if retcode.is_success() {
            let applied = match (reply.changed, reply.unfriended) {
                (_, true) => Applied::Unfriended,
                (true, false) => Applied::Changed,
                (false, false) => Applied::Unchanged,
            };
            return Ok(Ok(applied));
        }

        match SocialError::from_retcode(retcode) {
            Some(refused) => Ok(Err(refused)),
            None => Err(internal(format!(
                "peer.apply answered retcode {}",
                retcode.0
            ))),
        }
    }

    async fn apply_local(
        &self,
        uid: Uid,
        other: Uid,
        half: Half,
        attempt: Attempt,
    ) -> Outcome<Applied> {
        if matches!(half, Half::Asked { .. }) && self.stored_brief(uid).await?.is_none() {
            return Ok(Err(SocialError::NoSuchPlayer));
        }

        let mut guard = self.record(uid).await?;
        self.edit(
            &mut guard,
            (uid.0, 0),
            |record: &mut SocialRecord| match attempt {
                Attempt::First => record.apply(other, half, &self.limits),
                Attempt::Resend => record.apply_resent(other, half, &self.limits),
            },
        )
        .await
    }

    /// Pushes `FriendRemoved` when either half ended a friendship.
    ///
    /// A resent `Block` cannot tell.
    async fn unfriended(
        &self,
        uid: Uid,
        other: Uid,
        outcome: Result<(Applied, Applied), SocialError>,
    ) -> Retcode {
        match outcome {
            Ok((Applied::Unfriended, _) | (_, Applied::Unfriended)) => {
                let push = FriendRemoved { uid: uid.0, ..FriendRemoved::default() };
                self.push(other, social_push_notify::Push::Removed(push))
                    .await;
                Retcode::SUCC
            }
            Ok(_) => Retcode::SUCC,
            Err(refused) => refused.retcode(),
        }
    }

    async fn append_chat(
        &self,
        key: ChatKey,
        from: Uid,
        body: ChatBody,
    ) -> Result<ChatMessageBin, Fail> {
        let mut guard = self.chat(key).await?;
        let (row, now) = ((key.low().0, key.high().0), self.clock.now());
        let Ok(message) = self
            .edit(&mut guard, row, |conversation: &mut Conversation| {
                let appended = conversation.append(from, body.clone(), now, self.chat_history);
                Ok::<_, Infallible>(appended.to_bin())
            })
            .await?;

        Ok(message)
    }

    /// Reads only the lower uid's record, as `chat_send` does.
    async fn chat_friends(&self, key: ChatKey) -> Result<bool, Fail> {
        let low = self.record(key.low()).await?;
        Ok(loaded(&low).friends.contains_key(&key.high()))
    }

    /// The higher uid's entry first, so a failed one is retried by the next message.
    async fn add_chat_peers(
        &self,
        partition: Partition,
        key: ChatKey,
        low: &mut SlotGuard<SocialRecord>,
    ) {
        let higher = self
            .apply_half(partition, key.high(), key.low(), Half::ChatPeer)
            .await;
        if !matches!(higher, Ok(Ok(_))) {
            warn!(
                "chat peer of uid {} not added for uid {}; the next message retries",
                key.low().0,
                key.high().0
            );
            return;
        }

        let added = self
            .edit(low, (key.low().0, 0), |record: &mut SocialRecord| {
                record.chat_peers.insert(key.high());
                Ok::<_, Infallible>(())
            })
            .await;
        if let Err(fail) = added {
            warn!(
                "chat peer of uid {} not saved for uid {}: {}",
                key.high().0,
                key.low().0,
                fail.reason
            );
        }
    }

    /// The last line and unread count of each stored conversation of `viewer` with `peers`.
    async fn recent(&self, viewer: Uid, peers: &[Uid]) -> Result<Vec<RecentChat>, Fail> {
        let mut chats = Vec::with_capacity(peers.len());
        for &peer in peers {
            let key = ChatKey::new(viewer, peer);
            let guard = self.chat(key).await?;
            let conversation = loaded(&guard);
            let Some(last) = conversation.last() else {
                continue;
            };

            chats.push(RecentChat {
                peer: peer.0,
                last: Some(last.to_bin()),
                unread: conversation.unread_for(viewer, key),
                ..RecentChat::default()
            });
        }

        Ok(chats)
    }

    /// Stored briefs of `uids`: this partition's from its slots, each other one's in one peek.
    async fn briefs_of(
        &self,
        partition: Partition,
        uids: &[Uid],
    ) -> Result<BTreeMap<Uid, PlayerBrief>, Fail> {
        let mut found = BTreeMap::new();
        for (owner, group) in brief::by_partition(uids, self.partitions) {
            if owner == partition {
                for uid in group {
                    if let Some(stored) = self.stored_brief(uid).await? {
                        found.insert(uid, stored);
                    }
                }
                continue;
            }

            let request = PeekBriefsReq {
                uids: group.iter().map(|uid| uid.0).collect(),
                ..PeekBriefsReq::default()
            };
            let route = self.broker.route_part(&multi::SOCIAL_BRIEF_PEEK, owner.0);
            let context = Context::default();
            let peeked = self.broker.request(&route, &request, &context);
            let asked: BTreeSet<Uid> = group.into_iter().collect();
            for stored in peeked.await.map_err(unavailable)?.briefs {
                if asked.contains(&Uid(stored.uid)) {
                    found.insert(Uid(stored.uid), stored);
                }
            }
        }

        Ok(found)
    }

    /// For a push: a brief that cannot be read is left out, not a reason to drop the push.
    async fn brief_of(&self, partition: Partition, uid: Uid) -> Option<PlayerBrief> {
        match self.briefs_of(partition, &[uid]).await {
            Ok(mut briefs) => briefs.remove(&uid),
            Err(fail) => {
                debug!("brief of uid {} left out of a push: {}", uid.0, fail.reason);
                None
            }
        }
    }

    async fn stored_brief(&self, uid: Uid) -> Result<Option<PlayerBrief>, Fail> {
        let guard = self.brief(uid).await?;
        let stored = guard.state.as_ref().expect("a locked slot is loaded");

        Ok((stored.version != DataVersion(0)).then(|| stored.value.brief.clone()))
    }

    async fn push(&self, uid: Uid, push: social_push_notify::Push) {
        let notify = SocialPushNotify {
            uid: uid.0,
            push: Some(push),
            ..SocialPushNotify::default()
        };
        if let Err(error) = self.pusher.push(&game::PUSH_SOCIAL, uid, &notify).await {
            debug!("social push to uid {} dropped: {error}", uid.0);
        }
    }

    async fn record(&self, uid: Uid) -> Result<SlotGuard<SocialRecord>, Fail> {
        self.lock(&self.records, uid, (uid.0, 0)).await
    }

    async fn brief(&self, uid: Uid) -> Result<SlotGuard<StoredBrief>, Fail> {
        self.lock(&self.briefs, uid, (uid.0, 0)).await
    }

    async fn chat(&self, key: ChatKey) -> Result<SlotGuard<Conversation>, Fail> {
        self.lock(&self.chats, key, (key.low().0, key.high().0))
            .await
    }

    async fn lock<K, T>(
        &self,
        slots: &Slots<K, T>,
        slot: K,
        (owner, key): (u32, u32),
    ) -> Result<SlotGuard<T>, Fail>
    where
        K: Copy + Eq + std::hash::Hash + Ord,
        T: Stored,
    {
        let load = || self.store.load_record((owner, key));
        Ok(slots.lock(slot, load).await?)
    }

    async fn edit<T: Stored, R, E>(
        &self,
        guard: &mut SlotGuard<T>,
        row: (u32, u32),
        edit: impl Fn(&mut T) -> Result<R, E>,
    ) -> Result<Result<R, E>, Fail> {
        Ok(self.store.edit_record(row, guard, edit).await?)
    }
}

fn loaded<T>(guard: &SlotGuard<T>) -> &T {
    &guard.state.as_ref().expect("a locked slot is loaded").value
}

fn chat_refused(refused: ChatError) -> SendPrivateChatRsp {
    SendPrivateChatRsp {
        retcode: refused.retcode().0,
        ..SendPrivateChatRsp::default()
    }
}

fn unavailable(error: BrokerError) -> Fail {
    Fail::from(StoreError::Broker(error))
}

fn internal(reason: String) -> Fail {
    Fail { status: FailStatus::Internal, reason }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use open_shen_common::SHOW_AVATAR_DETAILS;
    use open_shen_common::proto::BriefStat;
    use open_shen_protobuf::Message;
    use open_shen_transport::catalogue::node;
    use open_shen_transport::proto::{
        LocatePlayersRsp, PlayerLocation, PlayerPresence, social_push_notify::Push,
    };
    use open_shen_transport::{
        Delivery, InProcessBus, QueueGroup, ServerId, ServiceKind, Subscription,
    };
    use tokio::sync::Semaphore;
    use tokio::task::JoinSet;

    use super::*;
    use crate::mail::fake::{Db, DbState, broker, fake_dbgate};
    use crate::service::MultiService;
    use crate::social::serve_partition;
    use crate::store::blobs::SAVE_TRIES;

    const GAME: u32 = 4;

    /// The 7.2 pack's `CONST_VALUE_SOCIAL_CONFIG` caps.
    const LIMITS: SocialLimits = SocialLimits {
        max_friends: 200,
        max_asks: 50,
        max_blacklist: 50,
        friend_caps_at_ask: false,
    };

    /// uid to the game node reports it online on.
    type Online = Arc<Mutex<HashMap<u32, u32>>>;

    struct Fixture {
        bus: InProcessBus,
        db: Db,
        online: Online,
        services: Vec<(Partition, Arc<SocialService>)>,
        _served: JoinSet<(MultiService, Partition)>,
        _fakes: JoinSet<()>,
    }

    impl Fixture {
        /// One social process per partition in `served`, out of `partitions`.
        async fn new(partitions: u16, served: &[u16]) -> Self {
            let (bus, db, online) = (InProcessBus::new(), Db::default(), Online::default());
            let (mut served_tasks, mut fakes) = (JoinSet::new(), JoinSet::new());
            fake_dbgate(&bus, Arc::clone(&db), &mut fakes).await;
            fake_node(&bus, Arc::clone(&online), &mut fakes).await;

            let config = MultiConfig { partitions, ..MultiConfig::default() };
            let limit = Arc::new(Semaphore::new(config.max_inflight));
            let mut services = Vec::new();
            for &partition in served {
                let multi = broker(&bus, ServiceKind::Multi, u32::from(partition) + 1);
                let service = Arc::new(SocialService::new(
                    multi,
                    &config,
                    LIMITS,
                    ClockOffset::default(),
                    Owned::every(config.partition_map()),
                ));
                serve_partition(&service, Partition(partition), &limit, &mut served_tasks)
                    .await
                    .unwrap();
                services.push((Partition(partition), service));
            }

            Self {
                bus,
                db,
                online,
                services,
                _served: served_tasks,
                _fakes: fakes,
            }
        }

        fn db(&self) -> std::sync::MutexGuard<'_, DbState> {
            self.db.lock().unwrap()
        }

        /// The service serving `uid`'s partition, and that partition.
        fn owner(&self, uid: u32) -> (&SocialService, Partition) {
            let partition = self.services[0].1.partitions.of_uid(Uid(uid));
            let (_, service) = self
                .services
                .iter()
                .find(|(served, _)| *served == partition)
                .expect("the owning partition is served");
            (service, partition)
        }

        /// The service serving the pair's lower uid.
        fn lower(&self, a: u32, b: u32) -> (&SocialService, Partition) {
            self.owner(a.min(b))
        }

        async fn publish_brief(&self, uid: u32) {
            let (service, partition) = self.owner(uid);
            let notify = UpdatePlayerBriefNotify {
                uid,
                brief: Some(brief(uid)),
                ..UpdatePlayerBriefNotify::default()
            };
            service.brief_update(partition, notify).await.unwrap();
        }

        async fn show_avatars(&self, uid: u32) -> GetShowAvatarsRsp {
            let (service, partition) = self.owner(uid);
            let request = GetShowAvatarsReq { uid, ..GetShowAvatarsReq::default() };
            service.show_avatars(partition, request).await.unwrap()
        }

        fn put_record(&self, uid: u32, record: &SocialRecord) {
            let bin = record.to_bin().encode_to_vec();
            self.db().rows.insert(record_row(uid), (1, bin));
        }

        fn stored_record(&self, uid: u32) -> (u32, SocialRecord) {
            let (version, bytes) = self.db().rows[&record_row(uid)].clone();
            let record = SocialRecord::from_bin(SocialBin::decode(&bytes[..]).unwrap());
            (version, record)
        }

        async fn inbox(&self) -> Subscription<SocialPushNotify> {
            let game = broker(&self.bus, ServiceKind::Game, GAME);
            let route = game.topic_to(&game::PUSH_SOCIAL, ServerId::new(GAME).unwrap());
            game.subscribe(&route, Delivery::Fanout).await.unwrap()
        }

        fn go_online(&self, uid: u32) {
            self.online.lock().unwrap().insert(uid, GAME);
        }

        async fn deal(&self, uid: u32, asker: u32, accept: bool) -> i32 {
            let (service, partition) = self.lower(uid, asker);
            let request = DealFriendReq { uid, asker, accept, ..DealFriendReq::default() };
            service.deal(partition, request).await.unwrap().retcode
        }

        async fn ask(&self, from: u32, to: u32) -> i32 {
            let (service, partition) = self.lower(from, to);
            let request = AskFriendReq { from, to, ..AskFriendReq::default() };
            service.ask(partition, request).await.unwrap().retcode
        }

        async fn send(&self, from: u32, to: u32, text: &str) -> SendPrivateChatRsp {
            let (service, partition) = self.lower(from, to);
            let request = SendPrivateChatReq {
                from,
                to,
                body: Some(send_private_chat_req::Body::Text(text.into())),
                ..SendPrivateChatReq::default()
            };
            service.chat_send(partition, request).await.unwrap()
        }

        async fn recent(&self, uid: u32) -> Vec<RecentChat> {
            let (service, partition) = self.owner(uid);
            let request = PullRecentChatReq { uid, ..PullRecentChatReq::default() };
            service.chat_recent(partition, request).await.unwrap().chats
        }
    }

    fn blobs(avatars: Vec<Vec<u8>>) -> ShowAvatarBlobs {
        ShowAvatarBlobs { avatars, ..ShowAvatarBlobs::default() }
    }

    fn record_row(uid: u32) -> (u32, u32, u32) {
        (BlobKind::Social as u32, uid, 0)
    }

    fn brief(uid: u32) -> PlayerBrief {
        PlayerBrief {
            uid,
            nickname: format!("player {uid}"),
            ..PlayerBrief::default()
        }
    }

    fn friends(uids: &[u32]) -> SocialRecord {
        let mut record = SocialRecord::default();
        for &uid in uids {
            let friendship =
                super::super::record::Friendship { since: UnixMillis(1), remark: String::new() };
            record.friends.insert(Uid(uid), friendship);
        }
        record
    }

    async fn fake_node(bus: &InProcessBus, online: Online, tasks: &mut JoinSet<()>) {
        let node = broker(bus, ServiceKind::Node, 1);
        let group = Delivery::Queue(QueueGroup::service(ServiceKind::Node));
        let route = node.route(&node::PLAYER_LOCATE);
        let mut locate = node.serve(&route, group).await.unwrap();
        tasks.spawn(async move {
            while let Some(request) = locate.next().await {
                let players = {
                    let online = online.lock().unwrap();
                    request
                        .message
                        .uids
                        .iter()
                        .filter_map(|uid| online.get(uid).map(|&game| (*uid, game)))
                        .map(|(uid, game_id)| PlayerLocation {
                            uid,
                            presence: PlayerPresence::ONLINE,
                            game_id,
                            ..PlayerLocation::default()
                        })
                        .collect()
                };
                let reply = LocatePlayersRsp { players, ..LocatePlayersRsp::default() };
                request.reply(&reply).await.unwrap();
            }
        });
    }

    async fn quiet(inbox: &mut Subscription<SocialPushNotify>) -> bool {
        let wait = tokio::time::timeout(Duration::from_secs(1), inbox.next());
        wait.await.is_err()
    }

    #[tokio::test(start_paused = true)]
    async fn an_ask_and_an_accept_befriend_both_and_push_each_step() {
        let fixture = Fixture::new(1, &[0]).await;
        fixture.publish_brief(7).await;
        fixture.publish_brief(9).await;
        fixture.go_online(7);
        fixture.go_online(9);
        let mut inbox = fixture.inbox().await;

        assert_eq!(fixture.ask(7, 9).await, 0);
        let asked = inbox.next().await.unwrap().message;
        assert_eq!(asked.uid, 9);
        let Some(Push::Asked(asked)) = asked.push else {
            panic!("the target hears the ask");
        };
        assert_eq!((asked.from, asked.brief), (7, Some(brief(7))));
        assert_eq!(fixture.ask(7, 9).await, Retcode::ALREADY_SENT_ADD_REQUEST.0);

        assert_eq!(fixture.deal(9, 7, true).await, 0);
        let added = inbox.next().await.unwrap().message;
        assert_eq!(added.uid, 7);
        assert!(matches!(
            added.push,
            Some(Push::Added(FriendAdded { uid: 9, .. }))
        ));
        assert!(fixture.stored_record(7).1.friends.contains_key(&Uid(9)));
    }

    /// The stored brief of uid 7 with its version.
    fn stored_brief(fixture: &Fixture) -> (u32, PlayerBrief) {
        let (version, bytes) = fixture.db().rows[&(BlobKind::Brief as u32, 7, 0)].clone();
        (
            version,
            BriefBin::decode(&bytes[..]).unwrap().brief.unwrap(),
        )
    }

    async fn publish_at(fixture: &Fixture, at: u64) -> Result<(), Fail> {
        let (service, partition) = fixture.owner(7);
        let notify = UpdatePlayerBriefNotify {
            uid: 7,
            brief: Some(PlayerBrief { last_active_ms: at, ..brief(7) }),
            ..UpdatePlayerBriefNotify::default()
        };
        service.brief_update(partition, notify).await
    }

    #[tokio::test(start_paused = true)]
    async fn a_brief_whose_save_reply_is_lost_is_sent_again_and_stored_once() {
        let fixture = Fixture::new(1, &[0]).await;
        fixture.db().drop_saves = 1;

        publish_at(&fixture, 1).await.unwrap();
        assert_eq!(stored_brief(&fixture).0, 1);
        publish_at(&fixture, 2).await.unwrap();

        let (version, stored) = stored_brief(&fixture);
        assert_eq!((version, stored.last_active_ms), (2, 2));
    }

    #[tokio::test(start_paused = true)]
    async fn the_brief_after_one_that_was_stored_unanswered_is_not_stale() {
        let fixture = Fixture::new(1, &[0]).await;
        publish_at(&fixture, 1).await.unwrap();
        fixture.db().drop_saves = SAVE_TRIES;

        let unanswered = publish_at(&fixture, 2).await.unwrap_err();
        assert_eq!(unanswered.status, FailStatus::Unavailable);
        assert_eq!(stored_brief(&fixture).0, 2);
        publish_at(&fixture, 3).await.unwrap();

        let (version, stored) = stored_brief(&fixture);
        assert_eq!((version, stored.last_active_ms), (3, 3));
    }

    #[tokio::test(start_paused = true)]
    async fn a_message_behind_another_writer_s_is_stored_after_theirs() {
        let fixture = Fixture::new(1, &[0]).await;
        fixture.put_record(7, &friends(&[9]));
        fixture.put_record(9, &friends(&[7]));
        fixture.send(7, 9, "first").await;

        let row = (BlobKind::Chat as u32, 7, 9);
        let (version, bytes) = fixture.db().rows[&row].clone();
        let mut theirs = Conversation::from_bin(ChatBin::decode(&bytes[..]).unwrap());
        theirs.append(Uid(9), ChatBody::Text("theirs".into()), UnixMillis(1), 10);
        let bytes = theirs.to_bin().encode_to_vec();
        fixture.db().rows.insert(row, (version + 1, bytes));
        let sent = fixture.send(7, 9, "second").await;

        assert_eq!((sent.retcode, sent.seq), (0, 3));
        let (version, bytes) = fixture.db().rows[&row].clone();
        let stored = Conversation::from_bin(ChatBin::decode(&bytes[..]).unwrap());
        assert_eq!(version, 3);
        assert_eq!(stored.page(None, 10).len(), 3);
    }

    #[tokio::test(start_paused = true)]
    async fn an_ask_with_a_conflict_on_either_record_befriends_both() {
        let fixture = Fixture::new(1, &[0]).await;
        fixture.publish_brief(7).await;
        fixture.publish_brief(9).await;

        fixture.db().conflicts = 1;
        assert_eq!(fixture.ask(7, 9).await, 0);
        fixture.db().conflicts = 1;
        assert_eq!(fixture.deal(9, 7, true).await, 0);

        assert!(fixture.stored_record(7).1.friends.contains_key(&Uid(9)));
        assert!(fixture.stored_record(9).1.friends.contains_key(&Uid(7)));
    }

    #[tokio::test(start_paused = true)]
    async fn an_ask_to_a_player_with_no_brief_is_player_not_exist() {
        let fixture = Fixture::new(1, &[0]).await;
        fixture.publish_brief(7).await;
        assert_eq!(fixture.ask(7, 9).await, Retcode::PLAYER_NOT_EXIST.0);
        assert_eq!(fixture.ask(7, 7).await, Retcode::CANNOT_ADD_SELF_FRIEND.0);
    }

    #[tokio::test(start_paused = true)]
    async fn show_avatars_answer_the_published_details_unless_unknown_or_hidden() {
        let fixture = Fixture::new(1, &[0]).await;
        let (service, partition) = fixture.owner(7);
        let shown = BriefStat {
            kind: SHOW_AVATAR_DETAILS,
            value: 1,
            ..BriefStat::default()
        };
        let notify = |stats: Vec<BriefStat>, at| UpdatePlayerBriefNotify {
            uid: 7,
            brief: Some(PlayerBrief { stats, last_active_ms: at, ..brief(7) }),
            show_avatars: Some(blobs(vec![vec![1, 2], vec![3]])),
            ..UpdatePlayerBriefNotify::default()
        };

        let unknown = fixture.show_avatars(7).await;
        service
            .brief_update(partition, notify(vec![], 1))
            .await
            .unwrap();
        let hidden = fixture.show_avatars(7).await;
        service
            .brief_update(partition, notify(vec![shown], 2))
            .await
            .unwrap();
        let published = fixture.show_avatars(7).await;

        assert_eq!(unknown.retcode, Retcode::PLAYER_NOT_EXIST.0);
        assert_eq!(hidden.retcode, Retcode::PLAYER_NOT_SHOW_AVATAR.0);
        assert!(hidden.show_avatars.is_empty());
        assert_eq!(published.retcode, 0);
        assert_eq!(published.show_avatars, [vec![1, 2], vec![3]]);
        let (_, bytes) = fixture.db().rows[&(BlobKind::Brief as u32, 7, 0)].clone();
        let stored = BriefBin::decode(&bytes[..]).unwrap();
        assert_eq!(stored.show_avatars, Some(blobs(published.show_avatars)));
    }

    fn shown(uid: u32, at: u64) -> PlayerBrief {
        let stat = BriefStat {
            kind: SHOW_AVATAR_DETAILS,
            value: 1,
            ..BriefStat::default()
        };
        PlayerBrief {
            stats: vec![stat],
            last_active_ms: at,
            ..brief(uid)
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_publish_from_an_older_game_keeps_the_stored_show_avatars() {
        let fixture = Fixture::new(1, &[0]).await;
        let (service, partition) = fixture.owner(7);
        let notify = |at, show_avatars| UpdatePlayerBriefNotify {
            uid: 7,
            brief: Some(shown(7, at)),
            show_avatars,
            ..UpdatePlayerBriefNotify::default()
        };

        let published = notify(1, Some(blobs(vec![vec![1, 2]])));
        service.brief_update(partition, published).await.unwrap();
        service
            .brief_update(partition, notify(2, None))
            .await
            .unwrap();
        let emptied = notify(3, Some(blobs(Vec::new())));
        let kept = fixture.show_avatars(7).await;
        service.brief_update(partition, emptied).await.unwrap();

        assert_eq!((kept.retcode, kept.show_avatars), (0, vec![vec![1, 2]]));
        assert!(fixture.show_avatars(7).await.show_avatars.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_brief_row_from_before_the_show_avatars_answers_fail() {
        let fixture = Fixture::new(1, &[0]).await;
        let row = BriefBin { brief: Some(shown(7, 1)), ..BriefBin::default() };
        let row = (1, row.encode_to_vec());
        fixture
            .db()
            .rows
            .insert((BlobKind::Brief as u32, 7, 0), row);

        let answer = fixture.show_avatars(7).await;

        assert_eq!(answer.retcode, Retcode::FAIL.0);
        assert!(answer.show_avatars.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn asking_someone_who_blocked_you_is_refused_and_never_reaches_them() {
        let fixture = Fixture::new(1, &[0]).await;
        fixture.publish_brief(9).await;
        fixture.go_online(9);
        let mut blocking = SocialRecord::default();
        blocking.blacklist.insert(Uid(7));
        fixture.put_record(9, &blocking);
        let mut inbox = fixture.inbox().await;

        assert_eq!(fixture.ask(7, 9).await, Retcode::IN_TARGET_BLACKLIST.0);
        assert!(quiet(&mut inbox).await);
        assert_eq!(fixture.stored_record(9), (1, blocking));
    }

    #[tokio::test(start_paused = true)]
    async fn an_accept_across_two_partitions_applies_both_halves_once() {
        let fixture = Fixture::new(2, &[0, 1]).await;
        fixture.publish_brief(7).await;
        assert_eq!(fixture.ask(4, 7).await, 0);

        assert_eq!(fixture.deal(7, 4, true).await, 0);
        let (asker_version, asker) = fixture.stored_record(4);
        let (accepter_version, accepter) = fixture.stored_record(7);
        assert_eq!((asker_version, accepter_version), (1, 2));
        assert!(asker.friends.contains_key(&Uid(7)) && asker.asks_in.is_empty());
        assert!(accepter.friends.contains_key(&Uid(4)) && accepter.asks_in.is_empty());

        assert_eq!(
            fixture.deal(7, 4, true).await,
            Retcode::PLAYER_ALREADY_IS_FRIEND.0
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_refused_peer_half_leaves_the_first_record_unwritten() {
        let fixture = Fixture::new(2, &[0, 1]).await;
        let mut accepter = SocialRecord::default();
        accepter.asks_in.insert(Uid(7), UnixMillis(1));
        fixture.put_record(4, &accepter);
        let full: Vec<u32> = (100..).take(LIMITS.max_friends).collect();
        fixture.put_record(7, &friends(&full));

        let refused = fixture.deal(4, 7, true).await;
        assert_eq!(refused, Retcode::TARGET_FRIEND_COUNT_EXCEED.0);
        assert_eq!(fixture.stored_record(4), (1, accepter));
        assert_eq!(fixture.stored_record(7).0, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_bogus_accept_from_the_higher_uid_writes_nothing() {
        let fixture = Fixture::new(2, &[0, 1]).await;
        fixture.put_record(4, &SocialRecord::default());
        fixture.put_record(7, &SocialRecord::default());

        let refused = fixture.deal(7, 4, true).await;
        assert_eq!(refused, Retcode::PLAYER_NOT_ASK_FRIEND.0);
        assert_eq!(fixture.stored_record(4), (1, SocialRecord::default()));
        assert_eq!(fixture.stored_record(7), (1, SocialRecord::default()));
    }

    #[tokio::test(start_paused = true)]
    async fn a_higher_asker_hears_its_own_refusal_before_the_target_s() {
        let fixture = Fixture::new(2, &[0, 1]).await;
        fixture.publish_brief(4).await;
        let (mut target, mut asker) = (SocialRecord::default(), SocialRecord::default());
        target.blacklist.insert(Uid(7));
        asker.blacklist.insert(Uid(4));
        fixture.put_record(4, &target);
        fixture.put_record(7, &asker);

        let refused = fixture.ask(7, 4).await;
        assert_eq!(refused, Retcode::BLACKLIST_PLAYER_CANNOT_ADD_FRIEND.0);
        assert_eq!(fixture.stored_record(4), (1, target));
        assert_eq!(fixture.stored_record(7), (1, asker));
    }

    #[tokio::test(start_paused = true)]
    async fn a_peer_half_nobody_answers_writes_nothing_and_is_unavailable() {
        let fixture = Fixture::new(2, &[0]).await;
        let mut accepter = SocialRecord::default();
        accepter.asks_in.insert(Uid(7), UnixMillis(1));
        fixture.put_record(4, &accepter);

        let (service, partition) = fixture.owner(4);
        let request = DealFriendReq {
            uid: 4,
            asker: 7,
            accept: true,
            ..DealFriendReq::default()
        };
        let failed = service.deal(partition, request).await.unwrap_err();
        assert_eq!(failed.status, FailStatus::Unavailable);
        assert_eq!(fixture.stored_record(4), (1, accepter));
    }

    #[tokio::test(start_paused = true)]
    async fn a_peer_half_applied_with_its_reply_lost_is_resent_and_kept() {
        let fixture = Fixture::new(2, &[0]).await;
        let drops = lossy_peer(&fixture, 1).await;
        let mut accepter = SocialRecord::default();
        accepter.asks_in.insert(Uid(4), UnixMillis(1));
        fixture.put_record(7, &accepter);
        fixture.go_online(4);
        let mut inbox = fixture.inbox().await;

        *drops.lock().unwrap() = 1;
        assert_eq!(fixture.deal(7, 4, true).await, 0);
        assert!(fixture.stored_record(4).1.friends.contains_key(&Uid(7)));
        assert!(fixture.stored_record(7).1.friends.contains_key(&Uid(4)));
        let added = inbox.next().await.unwrap().message;
        assert!(matches!(
            added.push,
            Some(Push::Added(FriendAdded { uid: 7, .. }))
        ));

        *drops.lock().unwrap() = 1;
        let (service, partition) = fixture.lower(7, 4);
        let request = DeleteFriendReq { uid: 7, other: 4, ..DeleteFriendReq::default() };
        assert_eq!(service.delete(partition, request).await.unwrap().retcode, 0);
        assert!(fixture.stored_record(4).1.friends.is_empty());
        assert!(fixture.stored_record(7).1.friends.is_empty());
        let removed = inbox.next().await.unwrap().message;
        assert!(matches!(
            removed.push,
            Some(Push::Removed(FriendRemoved { uid: 7, .. }))
        ));
    }

    /// Serves `peer.apply` on `partition`.
    ///
    /// Each request applies, the next `drops` go unanswered.
    async fn lossy_peer(fixture: &Fixture, partition: u16) -> Arc<Mutex<u32>> {
        let config = MultiConfig { partitions: 2, ..MultiConfig::default() };
        let peer = SocialService::new(
            broker(&fixture.bus, ServiceKind::Multi, 20),
            &config,
            LIMITS,
            ClockOffset::default(),
            Owned::every(config.partition_map()),
        );
        let multi = broker(&fixture.bus, ServiceKind::Multi, 21);
        let route = multi.route_part(&multi::SOCIAL_PEER_APPLY, partition);
        let group = Delivery::Queue(QueueGroup::service(ServiceKind::Multi));
        let mut requests = multi.serve(&route, group).await.unwrap();

        let drops = Arc::new(Mutex::new(0_u32));
        let dropping = Arc::clone(&drops);
        tokio::spawn(async move {
            while let Some(request) = requests.next().await {
                let (message, _, _, responder) = request.into_parts();
                let reply = peer.peer_apply(Partition(partition), message).await;
                let lost = {
                    let mut left = dropping.lock().unwrap();
                    let lost = *left > 0;
                    *left = left.saturating_sub(1);
                    lost
                };
                if !lost {
                    responder.reply(&reply.unwrap()).await.unwrap();
                }
            }
        });
        drops
    }

    #[tokio::test(start_paused = true)]
    async fn two_players_accepting_each_other_at_once_end_as_one_friendship() {
        let fixture = Arc::new(Fixture::new(2, &[0, 1]).await);
        for (uid, other) in [(4, 7), (7, 4)] {
            let mut record = SocialRecord::default();
            record.asks_in.insert(Uid(other), UnixMillis(1));
            fixture.put_record(uid, &record);
        }

        let mut deals = JoinSet::new();
        for (uid, asker) in [(4, 7), (7, 4)] {
            let fixture = Arc::clone(&fixture);
            deals.spawn(async move { fixture.deal(uid, asker, true).await });
        }
        let joined = tokio::time::timeout(Duration::from_secs(30), async {
            let mut retcodes = Vec::new();
            while let Some(retcode) = deals.join_next().await {
                retcodes.push(retcode.unwrap());
            }
            retcodes
        });
        let retcodes = joined.await.expect("both accepts finish");
        assert!(retcodes.contains(&0), "{retcodes:?}");
        assert!(fixture.stored_record(4).1.friends.contains_key(&Uid(7)));
        assert!(fixture.stored_record(7).1.friends.contains_key(&Uid(4)));
    }

    #[tokio::test(start_paused = true)]
    async fn blocking_a_friend_unfriends_both_and_tells_the_blocked_player() {
        let fixture = Fixture::new(2, &[0, 1]).await;
        fixture.put_record(4, &friends(&[7]));
        fixture.put_record(7, &friends(&[4]));
        fixture.go_online(4);
        let mut inbox = fixture.inbox().await;

        let (service, partition) = fixture.lower(7, 4);
        let request = AddBlacklistReq { uid: 7, other: 4, ..AddBlacklistReq::default() };
        assert_eq!(service.block(partition, request).await.unwrap().retcode, 0);
        let removed = inbox.next().await.unwrap().message;
        assert!(matches!(
            removed.push,
            Some(Push::Removed(FriendRemoved { uid: 7, .. }))
        ));
        assert_eq!(fixture.stored_record(4).1, SocialRecord::default());
        assert!(fixture.stored_record(7).1.blacklist.contains(&Uid(4)));
    }

    #[tokio::test(start_paused = true)]
    async fn a_brief_older_than_the_stored_one_is_dropped() {
        let fixture = Fixture::new(1, &[0]).await;
        let (service, partition) = fixture.owner(7);
        let update = |nickname: &str, login_epoch: u64| UpdatePlayerBriefNotify {
            uid: 7,
            brief: Some(PlayerBrief {
                nickname: nickname.to_owned(),
                login_epoch,
                sequence: 1,
                ..brief(7)
            }),
            ..UpdatePlayerBriefNotify::default()
        };

        service
            .brief_update(partition, update("new", 9))
            .await
            .unwrap();
        service
            .brief_update(partition, update("old", 7))
            .await
            .unwrap();
        let kept = service.stored_brief(Uid(7)).await.unwrap().unwrap();
        service
            .brief_update(partition, update("same", 9))
            .await
            .unwrap();
        let tied = service.stored_brief(Uid(7)).await.unwrap().unwrap();

        assert_eq!(kept.nickname, "new");
        assert_eq!(tied.nickname, "same");
    }

    #[tokio::test(start_paused = true)]
    async fn briefs_of_uids_in_other_partitions_are_peeked_once_per_partition() {
        let fixture = Fixture::new(3, &[0]).await;
        fixture.publish_brief(6).await;
        fixture.go_online(4);
        let mut peeks = Vec::new();
        for partition in [1, 2] {
            peeks.push(fake_peek(&fixture, partition).await);
        }
        let mut viewer = friends(&[4]);
        viewer.blacklist.insert(Uid(5));
        fixture.put_record(3, &viewer);

        let (service, partition) = fixture.owner(3);
        let request = GetPlayerBriefsReq {
            viewer: 3,
            uids: vec![5, 6, 4, 7, 100, 4],
            ..GetPlayerBriefsReq::default()
        };
        let entries = service.brief_get(partition, request).await.unwrap().entries;
        let shown: Vec<(u32, bool, bool, bool)> = entries
            .iter()
            .map(|entry| {
                let uid = entry.brief.as_ref().unwrap().uid;
                (uid, entry.online, entry.friend, entry.blocked)
            })
            .collect();
        let expected = [
            (5, false, false, true),
            (6, false, false, false),
            (4, true, true, false),
            (7, false, false, false),
        ];
        assert_eq!(shown, expected);
        let asked: Vec<Vec<Vec<u32>>> = peeks
            .iter()
            .map(|peek| peek.lock().unwrap().clone())
            .collect();
        assert_eq!(asked, [vec![vec![4, 7, 100]], vec![vec![5]]]);
    }

    /// Answers `brief.peek` on `partition` with a brief for every uid below 100, noting each ask.
    async fn fake_peek(fixture: &Fixture, partition: u16) -> Arc<Mutex<Vec<Vec<u32>>>> {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let multi = broker(&fixture.bus, ServiceKind::Multi, 10 + u32::from(partition));
        let route = multi.route_part(&multi::SOCIAL_BRIEF_PEEK, partition);
        let group = Delivery::Queue(QueueGroup::service(ServiceKind::Multi));
        let mut peeks = multi.serve(&route, group).await.unwrap();
        let noted = Arc::clone(&asked);
        tokio::spawn(async move {
            while let Some(request) = peeks.next().await {
                let uids = request.message.uids.clone();
                noted.lock().unwrap().push(uids.clone());
                let briefs = uids
                    .into_iter()
                    .filter(|&uid| uid < 100)
                    .map(brief)
                    .collect();
                let reply = PeekBriefsRsp { briefs, ..PeekBriefsRsp::default() };
                request.reply(&reply).await.unwrap();
            }
        });
        asked
    }

    #[tokio::test(start_paused = true)]
    async fn chat_to_an_offline_friend_is_stored_and_not_pushed() {
        let fixture = Fixture::new(1, &[0]).await;
        fixture.put_record(4, &friends(&[7]));
        fixture.put_record(7, &friends(&[4]));
        let mut inbox = fixture.inbox().await;

        let sent = fixture.send(4, 7, "hi").await;
        assert_eq!((sent.retcode, sent.seq), (0, 1));
        assert!(quiet(&mut inbox).await);
        let recent = fixture.recent(7).await;
        assert_eq!((recent.len(), recent[0].peer, recent[0].unread), (1, 4, 1));
        assert!(fixture.stored_record(4).1.chat_peers.contains(&Uid(7)));

        fixture.go_online(7);
        assert_eq!(fixture.send(4, 7, "again").await.seq, 2);
        let pushed = inbox.next().await.unwrap().message;
        let Some(Push::Chat(chat)) = pushed.push else {
            panic!("an online friend hears the chat");
        };
        assert_eq!(chat.message.unwrap().seq, 2);
    }

    #[tokio::test(start_paused = true)]
    async fn chat_to_a_non_friend_or_an_empty_or_long_text_is_refused() {
        let fixture = Fixture::new(1, &[0]).await;
        fixture.put_record(4, &friends(&[7]));
        let refused = fixture.send(4, 9, "hi").await.retcode;
        assert_eq!(refused, Retcode::PRIVATE_CHAT_TARGET_IS_NOT_FRIEND.0);
        let empty = fixture.send(4, 7, "").await.retcode;
        assert_eq!(empty, Retcode::RPIVATE_CHAT_INVALID_CONTENT_TYPE.0);
        let long = fixture.send(4, 7, &"x".repeat(501)).await.retcode;
        assert_eq!(long, Retcode::PRIVATE_CHAT_CONTENT_TOO_LONG.0);
    }

    #[tokio::test(start_paused = true)]
    async fn pulling_or_reading_a_chat_after_a_delete_is_refused() {
        let fixture = Fixture::new(1, &[0]).await;
        fixture.put_record(4, &friends(&[7]));
        fixture.put_record(7, &friends(&[4]));
        assert_eq!(fixture.send(4, 7, "hi").await.retcode, 0);
        let (service, partition) = fixture.lower(4, 7);
        let delete = DeleteFriendReq { uid: 4, other: 7, ..DeleteFriendReq::default() };
        assert_eq!(service.delete(partition, delete).await.unwrap().retcode, 0);

        let pull = PullPrivateChatReq {
            uid: 7,
            peer: 4,
            count: 10,
            ..PullPrivateChatReq::default()
        };
        let pulled = service.chat_pull(partition, pull).await.unwrap();
        let refused = Retcode::PRIVATE_CHAT_TARGET_IS_NOT_FRIEND.0;
        assert_eq!((pulled.retcode, pulled.messages.len()), (refused, 0));

        let read = ReadPrivateChatNotify {
            uid: 7,
            peer: 4,
            ..ReadPrivateChatNotify::default()
        };
        service.chat_read(partition, read).await.unwrap();
        assert_eq!(fixture.recent(7).await[0].unread, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn recent_chats_and_reads_reach_a_conversation_in_another_partition() {
        let fixture = Fixture::new(2, &[0, 1]).await;
        fixture.put_record(4, &friends(&[7]));
        fixture.put_record(7, &friends(&[4]));
        assert_eq!(fixture.send(7, 4, "hi").await.retcode, 0);

        let seen_by_sender = fixture.recent(7).await;
        assert_eq!((seen_by_sender[0].peer, seen_by_sender[0].unread), (4, 0));
        assert_eq!(fixture.recent(4).await[0].unread, 1);

        let (service, partition) = fixture.lower(4, 7);
        let read = ReadPrivateChatNotify {
            uid: 4,
            peer: 7,
            ..ReadPrivateChatNotify::default()
        };
        service.chat_read(partition, read).await.unwrap();
        assert_eq!(fixture.recent(4).await[0].unread, 0);
        let pull = PullPrivateChatReq {
            uid: 7,
            peer: 4,
            count: 10,
            ..PullPrivateChatReq::default()
        };
        let pulled = service.chat_pull(partition, pull).await.unwrap().messages;
        assert_eq!(pulled.len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_uid_another_partition_owns_is_a_bad_request() {
        let fixture = Fixture::new(2, &[0, 1]).await;
        let (service, _) = fixture.owner(4);
        let request = GetFriendsReq { uid: 4, ..GetFriendsReq::default() };
        let refused = service.friends(Partition(1), request).await.unwrap_err();
        assert_eq!(refused.status, FailStatus::BadRequest);
    }
}
