use std::collections::BTreeSet;
use std::convert::Infallible;
use std::num::{NonZeroU16, NonZeroU64};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use open_shen_common::proto::{ItemCount, MailBin};
use open_shen_data::{DataVersion, OfflineOpRequestId};
use open_shen_transport::catalogue::{dbgate, game, multi};
use open_shen_transport::multi::{Partition, PartitionMap};
use open_shen_transport::proto::{
    ClaimMailsReq, ClaimMailsRsp, GetMailsReq, GetMailsRsp, GlobalMailChangedNotify,
    GlobalMailNotify, GrantItems, MailUpdateOp, NewMailNotify, OfflineOp, OfflineOpNotify,
    RevokeGlobalMailReq, RevokeGlobalMailRsp, SendGlobalMailReq, SendGlobalMailRsp, SendMailReq,
    SendMailRsp, UidReq, UpdateMailsReq, UpdateMailsRsp, offline_op,
};
use open_shen_transport::{
    Broker, ClockOffset, Context, FailStatus, Incoming, Sender, ServiceKind,
};
use open_shen_types::{Retcode, Uid, UnixMillis};
use tokio::sync::{Mutex as AsyncMutex, MutexGuard as AsyncMutexGuard};
use tracing::{debug, warn};

use super::global::{self, GlobalMail};
use super::mailbox::{
    Claim, Mail, MailCaps, MailError, MailId, MailSource, MailUpdate, Mailbox, NewMail,
};
use crate::config::MultiConfig;
use crate::delivery::offline::{self, Appended};
use crate::delivery::push::Pusher;
use crate::lease::Owned;
use crate::plugin::Plugins;
use crate::proto::{GlobalMailBin, MailboxBin};
use crate::service::{Fail, MultiService};
use crate::store::blobs::{BlobKind, BlobStore, StoreError, Versioned};
use crate::store::record::Stored;
use crate::store::slots::{SlotGuard, Slots};

const CLAIM_TRIES: u32 = 3;

type Globals = Option<Arc<Vec<GlobalMail>>>;

struct Refreshed {
    delivered: Vec<MailId>,
    dropped: Vec<MailId>,
}

impl Stored for Mailbox {
    type Bin = MailboxBin;
    const KIND: BlobKind = BlobKind::Mailbox;

    fn to_bin(&self) -> MailboxBin {
        Mailbox::to_bin(self)
    }

    fn from_bin(bin: MailboxBin) -> Self {
        Mailbox::from_bin(bin)
    }
}

/// One per process, shared by every mail partition it serves.
///
/// Mailboxes are keyed by uid.
pub(crate) struct MailService {
    broker: Broker,
    store: BlobStore,
    pusher: Pusher,
    slots: Slots<Uid, Mailbox>,
    /// `None` until first needed, and again after `mail.global.changed`.
    globals: AsyncMutex<Globals>,
    /// Uids whose stored mailbox may hold a `Claiming` mail, for the retry task.
    stuck: Mutex<BTreeSet<Uid>>,
    caps: MailCaps,
    default_expire_days: u32,
    strict_delete: bool,
    partitions: PartitionMap,
    clock: ClockOffset,
    plugins: Plugins,
}

/// What appending a batch of claims did to a mailbox.
#[derive(Debug, Default)]
pub(super) struct Settled {
    pub(super) confirmed: Vec<MailId>,
    pub(super) unclaimed: Vec<MailId>,
    pub(super) newest: Option<(u64, OfflineOp)>,
    pub(super) failure: Option<Fail>,
}

impl MailService {
    pub(crate) fn new(
        broker: Broker,
        config: &MultiConfig,
        caps: MailCaps,
        clock: ClockOffset,
        owned: Owned,
    ) -> Self {
        Self {
            store: BlobStore::new(broker.clone(), owned),
            pusher: Pusher::new(broker.clone(), MultiService::Mail),
            broker,
            slots: Slots::new(
                MultiService::Mail,
                Duration::from_millis(config.cache_idle_ms),
            ),
            globals: AsyncMutex::new(None),
            stuck: Mutex::new(BTreeSet::new()),
            caps,
            default_expire_days: config.mail.default_expire_days,
            strict_delete: config.mail.strict_delete,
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

    /// Refuses a uid another partition owns, so one mailbox never has two writers.
    pub(crate) fn check_owner(&self, partition: Partition, uid: u32) -> Result<(), Fail> {
        let owner = self.partitions.of_uid(Uid(uid));
        if owner == partition {
            return Ok(());
        }

        let reason = format!(
            "uid {uid} is partition {}'s, not {}'s",
            owner.0, partition.0
        );
        Err(Fail::bad_request(reason))
    }

    pub(crate) fn broker(&self) -> &Broker {
        &self.broker
    }

    pub(crate) fn slots(&self) -> &Slots<Uid, Mailbox> {
        &self.slots
    }

    /// Drops what this process cached of `partition`'s mailboxes, so a win back reloads them.
    pub(crate) fn forget(&self, partition: Partition) {
        let moved = |uid: &Uid| self.partitions.of_uid(*uid) == partition;
        self.slots.evict(moved);
        self.stuck_set().retain(|uid| !moved(uid));
    }

    pub(crate) async fn list(&self, request: GetMailsReq) -> Result<GetMailsRsp, Fail> {
        let uid = Uid(request.uid);
        let mut guard = self.lock(uid).await?;
        let globals = self.globals().await?;
        let (created, now) = (UnixMillis(request.created_ms), self.clock.now());
        let Ok(_) = self
            .edit(uid, &mut guard, |mailbox| {
                Ok::<_, Infallible>(self.refresh(mailbox, &globals, created, now))
            })
            .await?;

        Ok(GetMailsRsp {
            mails: loaded(&guard).mails().map(Mail::to_bin).collect(),
            ..GetMailsRsp::default()
        })
    }

    pub(crate) async fn update(&self, request: UpdateMailsReq) -> Result<UpdateMailsRsp, Fail> {
        let op = match request.op {
            MailUpdateOp::MARK_READ => MailUpdate::MarkRead,
            MailUpdateOp::STAR => MailUpdate::Star,
            MailUpdateOp::UNSTAR => MailUpdate::Unstar,
            MailUpdateOp::DELETE => MailUpdate::Delete,
            MailUpdateOp(other) => {
                return Err(Fail::bad_request(format!("unknown mail update op {other}")));
            }
        };
        let uid = Uid(request.uid);
        let ids = mail_ids(&request.mail_ids);

        let mut guard = self.lock(uid).await?;
        let globals = self.globals().await?;
        let (created, now) = (UnixMillis(request.created_ms), self.clock.now());
        let Ok((refreshed, changed)) = self
            .edit(uid, &mut guard, |mailbox| {
                let refreshed = self.refresh(mailbox, &globals, created, now);
                let changed = match op {
                    MailUpdate::Delete if self.strict_delete => {
                        let ids = mailbox.strictly_deletable(&ids);
                        mailbox.update(op, &ids)
                    }
                    _ => mailbox.update(op, &ids),
                };
                Ok::<_, Infallible>((refreshed, changed))
            })
            .await?;

        let stored = loaded(&guard);
        let mails = match op {
            MailUpdate::Delete => Vec::new(),
            _ => bins(stored, &changed),
        };
        let delivered = bins(stored, &refreshed.delivered);
        drop(guard);
        self.push(uid, delivered, &refreshed.dropped).await;

        Ok(UpdateMailsRsp {
            mail_ids: changed.iter().map(|id| id.0.get()).collect(),
            mails,
            ..UpdateMailsRsp::default()
        })
    }

    /// The only path that grants items: through an offline op, so exactly once.
    pub(crate) async fn claim(&self, request: ClaimMailsReq) -> Result<ClaimMailsRsp, Fail> {
        let uid = Uid(request.uid);
        let ids = mail_ids(&request.mail_ids);

        let mut guard = self.lock(uid).await?;
        let globals = self.globals().await?;
        let (created, now) = (UnixMillis(request.created_ms), self.clock.now());
        let Ok((refreshed, claims)) = self
            .edit(uid, &mut guard, |mailbox| {
                let refreshed = self.refresh(mailbox, &globals, created, now);
                let mut claims: Vec<Claim> = mailbox
                    .pending_claims()
                    .into_iter()
                    .filter(|claim| claim.claimed.iter().any(|id| ids.contains(id)))
                    .collect();
                claims.extend(mailbox.claim(&ids, now, random_request));
                Ok::<_, Infallible>((refreshed, claims))
            })
            .await?;
        let delivered = bins(loaded(&guard), &refreshed.delivered);

        let mut mailbox = loaded(&guard).clone();
        let settled = self
            .settle_claims(uid, &mut mailbox, claims, CLAIM_TRIES)
            .await;
        let claiming = mailbox.is_claiming();
        let saved = self.save_if_changed(uid, &mut guard, mailbox).await;
        if claiming || saved.is_err() {
            self.stick(uid);
        }
        saved?;

        let claimed = bins(loaded(&guard), &settled.confirmed);
        drop(guard);
        self.push(uid, delivered, &refreshed.dropped).await;

        // All or nothing; the game's lost-claim path still applies a confirmed op.
        if let Some(failure) = settled.failure {
            return Err(failure);
        }

        let (seq, op) = settled.newest.unzip();
        Ok(ClaimMailsRsp {
            claimed,
            seq: seq.unwrap_or_default(),
            op,
            ..ClaimMailsRsp::default()
        })
    }

    /// A send carries no creation time, so global mail waits for the next list, update or claim.
    pub(crate) async fn send(
        &self,
        request: SendMailReq,
        sender: Sender,
    ) -> Result<SendMailRsp, Fail> {
        let source = match sender.kind {
            ServiceKind::Admin => MailSource::Admin,
            _ => MailSource::Game,
        };
        let uid = Uid(request.to_uid);
        let body = request.mail.unwrap_or_default();

        let mut guard = self.lock(uid).await?;
        let stored = guard.state.as_ref().expect("a locked slot is loaded");
        // An op's append already found the uid's `player_uid` row, there before any save.
        let unchecked = stored.version == DataVersion(0) && request.from_offline_op_seq == 0;
        if unchecked && !self.player_exists(uid).await? {
            return Ok(retcode(Retcode::PLAYER_NOT_EXIST));
        }

        if loaded(&guard).applied(request.from_offline_op_seq) {
            return Ok(SendMailRsp { duplicate: true, ..SendMailRsp::default() });
        }

        // Not `FAIL`, which the game retries: a forbidden op mail parks.
        if self.plugins.mail_refused(&body, &[uid]).await.is_some() {
            return Ok(retcode(Retcode::FORBIDDEN));
        }

        let mail = match NewMail::from_body(body, source, self.default_expire_days) {
            Ok(mail) => mail,
            Err(error) => return Ok(retcode(mail_retcode(&error))),
        };

        let now = self.clock.now();
        let inserted = self
            .edit(uid, &mut guard, |mailbox| {
                mailbox.expire(now);
                match request.from_offline_op_seq {
                    0 => mailbox.insert(mail.clone(), now, self.caps).map(Some),
                    seq => mailbox.insert_from_op(seq, mail.clone(), now, self.caps),
                }
            })
            .await?;
        let id = match inserted {
            Ok(Some(id)) => id,
            Ok(None) => {
                return Ok(SendMailRsp { duplicate: true, ..SendMailRsp::default() });
            }
            Err(error) => return Ok(retcode(mail_retcode(&error))),
        };

        let mails = bins(loaded(&guard), &[id]);
        drop(guard);
        self.push(uid, mails, &[]).await;

        Ok(SendMailRsp { mail_id: id.0.get(), ..SendMailRsp::default() })
    }

    pub(crate) async fn send_global(
        &self,
        request: SendGlobalMailReq,
    ) -> Result<SendGlobalMailRsp, Fail> {
        let body = request.mail.unwrap_or_default();
        let mail =
            match NewMail::from_body(body.clone(), MailSource::Admin, self.default_expire_days) {
                Ok(mail) => mail,
                Err(error) => return Ok(global_retcode(&error)),
            };

        if request.end_at_ms <= request.begin_at_ms {
            return Err(Fail::bad_request("the window ends before it begins"));
        }
        if self.plugins.mail_refused(&body, &[]).await.is_some() {
            return Ok(SendGlobalMailRsp {
                retcode: Retcode::FORBIDDEN.0,
                ..SendGlobalMailRsp::default()
            });
        }

        let now = self.clock.now();
        let mut cached = self.globals.lock().await;
        let globals = self.load_globals(&mut cached).await?;
        let highest = globals.iter().map(|global| global.id.0.get()).max();
        let Some(id) = global::next_id(highest.unwrap_or_default(), now) else {
            return Err(internal("global mail ids are exhausted"));
        };

        // A copy no empty mailbox can hold would wait in every mailbox forever.
        let copy = NewMail { source: MailSource::Global(id), ..mail };
        if let Err(error) = Mailbox::default().insert(copy, now, self.caps) {
            return Ok(global_retcode(&error));
        }

        let id = id.0.get();
        let created_before_ms = match request.created_before_ms {
            0 => now.0,
            set => set,
        };
        let bin = GlobalMailBin {
            id,
            mail: Some(body),
            begin_at_ms: request.begin_at_ms,
            end_at_ms: request.end_at_ms,
            created_before_ms,
            ..GlobalMailBin::default()
        };
        let versioned = Versioned { value: bin, version: DataVersion(0) };
        self.store_global(cached, versioned).await?;

        Ok(SendGlobalMailRsp { id, ..SendGlobalMailRsp::default() })
    }

    /// Saves the global mail, then announces it unless the save surely failed.
    async fn store_global(
        &self,
        mut cached: AsyncMutexGuard<'_, Globals>,
        mut versioned: Versioned<GlobalMailBin>,
    ) -> Result<(), StoreError> {
        let id = versioned.value.id;
        let saved = self
            .store
            .save(BlobKind::GlobalMail, 0, id, &mut versioned)
            .await;
        // A lost reply may still have stored it, so every partition reloads either way.
        let maybe_stored = matches!(saved, Ok(()) | Err(StoreError::Broker(_)));
        if maybe_stored {
            *cached = None;
        }
        drop(cached);

        if maybe_stored {
            self.announce_global(id).await;
        }

        saved
    }

    pub(crate) async fn revoke_global(
        &self,
        request: RevokeGlobalMailReq,
    ) -> Result<RevokeGlobalMailRsp, Fail> {
        let mut cached = self.globals.lock().await;
        let mut stored = self
            .store
            .load::<GlobalMailBin>(BlobKind::GlobalMail, 0, request.id)
            .await?;
        if stored.version == DataVersion(0) {
            return Ok(RevokeGlobalMailRsp::default());
        }

        stored.value.revoked = true;
        stored.value.mail = None;
        self.store
            .save(BlobKind::GlobalMail, 0, request.id, &mut stored)
            .await?;
        *cached = None;
        drop(cached);
        self.announce_global(request.id).await;

        Ok(RevokeGlobalMailRsp::default())
    }

    /// A peer told the games before this cache forgot, so a refetch may have read it stale.
    pub(crate) async fn on_global_changed(&self, changed: Incoming<GlobalMailChangedNotify>) {
        *self.globals.lock().await = None;
        if changed.sender.id != self.broker.identity().id {
            self.tell_games(changed.message.id).await;
        }
    }

    /// Every mail partition reloads the list, then every game refetches its mailboxes.
    async fn announce_global(&self, id: u32) {
        let changed = GlobalMailChangedNotify { id, ..GlobalMailChangedNotify::default() };
        let route = self.broker.topic(&multi::MAIL_GLOBAL_CHANGED);
        let context = Context::default();
        if let Err(error) = self.broker.publish(&route, &changed, &context).await {
            warn!("global mail {id} changed but the other partitions were not told: {error}");
        }

        self.tell_games(id).await;
    }

    async fn tell_games(&self, id: u32) {
        let notify = GlobalMailNotify { id, ..GlobalMailNotify::default() };
        let route = self.broker.topic(&game::MAIL_GLOBAL);
        let context = Context::default();
        if let Err(error) = self.broker.publish(&route, &notify, &context).await {
            warn!("global mail {id} stored but the games were not told: {error}");
        }
    }

    async fn globals(&self) -> Result<Arc<Vec<GlobalMail>>, Fail> {
        let mut cached = self.globals.lock().await;
        self.load_globals(&mut cached).await
    }

    /// Ascending by id, as `deliver_global` needs them.
    ///
    /// A body over the item cap is skipped.
    async fn load_globals(
        &self,
        cached: &mut AsyncMutexGuard<'_, Globals>,
    ) -> Result<Arc<Vec<GlobalMail>>, Fail> {
        if let Some(globals) = cached.as_ref() {
            return Ok(Arc::clone(globals));
        }

        let records = self
            .store
            .load_all::<GlobalMailBin>(BlobKind::GlobalMail, 0)
            .await?;
        let mut globals = Vec::with_capacity(records.len());
        for (key, versioned) in records {
            match GlobalMail::from_bin(versioned.value, self.default_expire_days) {
                Ok(Some(global)) => globals.push(global),
                Ok(None) => warn!("global mail record {key} has no id; skipped"),
                Err(error) => warn!("global mail {key} skipped: {error}"),
            }
        }
        globals.sort_by_key(|global| global.id);

        let globals = Arc::new(globals);
        **cached = Some(Arc::clone(&globals));

        Ok(globals)
    }

    fn refresh(
        &self,
        mailbox: &mut Mailbox,
        globals: &[GlobalMail],
        created: UnixMillis,
        now: UnixMillis,
    ) -> Refreshed {
        mailbox.expire(now);
        let dropped = mailbox.drop_revoked(globals);
        let delivered = mailbox.deliver_global(globals, created, now, self.caps);

        Refreshed { delivered, dropped }
    }

    /// Whether the uid's row exists, which a player has before its first save.
    async fn player_exists(&self, uid: Uid) -> Result<bool, Fail> {
        let request = UidReq { uid: uid.0, ..UidReq::default() };
        let route = self.broker.route(&dbgate::PLAYER_EXISTS);
        let reply = self
            .broker
            .request(&route, &request, &Context::default())
            .await
            .map_err(StoreError::from)?;
        if Retcode(reply.retcode) != Retcode::SUCC {
            return Err(internal(format!(
                "dbgate answered player.exists with retcode {}",
                reply.retcode
            )));
        }

        Ok(reply.exists)
    }

    pub(super) fn stuck_uids(&self) -> Vec<Uid> {
        self.stuck_set().iter().copied().collect()
    }

    pub(super) fn unstick(&self, uid: Uid) {
        self.stuck_set().remove(&uid);
    }

    fn stick(&self, uid: Uid) {
        self.stuck_set().insert(uid);
    }

    fn stuck_set(&self) -> std::sync::MutexGuard<'_, BTreeSet<Uid>> {
        self.stuck.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Locks the mailbox of `uid`, loading it on first use.
    pub(super) async fn lock(&self, uid: Uid) -> Result<SlotGuard<Mailbox>, Fail> {
        let guard = self.slots.lock(uid, || self.load(uid)).await?;
        Ok(guard)
    }

    /// Loads a mailbox, adding a `Claiming` mail left by a crash mid-claim to the retry set.
    async fn load(&self, uid: Uid) -> Result<Versioned<Mailbox>, StoreError> {
        let stored: Versioned<Mailbox> = self.store.load_record((uid.0, 0)).await?;
        if stored.value.is_claiming() {
            self.stick(uid);
        }

        Ok(stored)
    }

    async fn edit<R, E>(
        &self,
        uid: Uid,
        guard: &mut SlotGuard<Mailbox>,
        edit: impl Fn(&mut Mailbox) -> Result<R, E>,
    ) -> Result<Result<R, E>, Fail> {
        Ok(self.store.edit_record((uid.0, 0), guard, edit).await?)
    }

    pub(super) async fn save_if_changed(
        &self,
        uid: Uid,
        guard: &mut SlotGuard<Mailbox>,
        mailbox: Mailbox,
    ) -> Result<(), Fail> {
        Ok(self.store.save_record((uid.0, 0), guard, mailbox).await?)
    }

    /// Appends each claim's grant under its own request id and settles its mails.
    pub(super) async fn settle_claims(
        &self,
        uid: Uid,
        mailbox: &mut Mailbox,
        claims: Vec<Claim>,
        tries: u32,
    ) -> Settled {
        let tag = (MultiService::Mail, self.partitions.of_uid(uid));
        let mut settled = Settled::default();

        for claim in claims {
            let op = grant_op(&claim);
            match offline::append(&self.broker, tag, uid, claim.request, &op, tries).await {
                Appended::Queued(seq) => {
                    settled.confirmed.extend(mailbox.confirm(claim.request));
                    let newer = settled
                        .newest
                        .as_ref()
                        .is_none_or(|&(newest, _)| seq > newest);
                    if newer {
                        settled.newest = Some((seq, op));
                    }
                }
                Appended::Refused(reason) => {
                    warn!(
                        "mail claim of uid {} refused, items put back: {reason}",
                        uid.0
                    );
                    settled.unclaimed.extend(mailbox.unclaim(claim.request));
                    settled.failure = Some(internal(format!("claim refused: {reason}")));
                }
                Appended::Unsettled(reason) => {
                    warn!("mail claim of uid {} left claiming: {reason}", uid.0);
                    settled.failure = Some(Fail {
                        status: FailStatus::Unavailable,
                        reason: format!("claim not settled: {reason}"),
                    });
                }
            }
        }

        settled
    }

    pub(super) async fn push(&self, uid: Uid, mails: Vec<MailBin>, dropped: &[MailId]) {
        if mails.is_empty() && dropped.is_empty() {
            return;
        }

        let notify = NewMailNotify {
            uid: uid.0,
            mails,
            dropped_ids: dropped.iter().map(|id| id.0.get()).collect(),
            ..NewMailNotify::default()
        };
        if let Err(error) = self.pusher.push(&game::PUSH_MAIL, uid, &notify).await {
            debug!("new mail push to uid {} failed: {error}", uid.0);
        }
    }

    /// Pushes a grant no claim reply carries, so an online game applies it now.
    pub(super) async fn push_offline_op(&self, uid: Uid, seq: u64) {
        let notify = OfflineOpNotify { uid: uid.0, seq, ..OfflineOpNotify::default() };
        if let Err(error) = self.pusher.push(&game::PUSH_OFFLINE_OP, uid, &notify).await {
            debug!("offline op push to uid {} failed: {error}", uid.0);
        }
    }
}

pub(super) fn loaded(guard: &SlotGuard<Mailbox>) -> &Mailbox {
    &guard.state.as_ref().expect("a locked slot is loaded").value
}

pub(super) fn bins(mailbox: &Mailbox, ids: &[MailId]) -> Vec<MailBin> {
    ids.iter()
        .filter_map(|&id| mailbox.mail(id))
        .map(Mail::to_bin)
        .collect()
}

fn retcode(retcode: Retcode) -> SendMailRsp {
    SendMailRsp { retcode: retcode.0, ..SendMailRsp::default() }
}

fn global_retcode(error: &MailError) -> SendGlobalMailRsp {
    SendGlobalMailRsp {
        retcode: mail_retcode(error).0,
        ..SendGlobalMailRsp::default()
    }
}

/// Retcodes, not failures, so the offline op handoff parks the op instead of retrying it.
fn mail_retcode(error: &MailError) -> Retcode {
    match error {
        MailError::Full => Retcode::MAIL_SPACE_OR_REST_NUM_NOT_ENOUGH,
        MailError::TooManyItems(_) => Retcode::MAIL_ITEM_NUM_EXCEED,
        MailError::TitleTooLong(_) => Retcode::MAIL_TITLE_LEN_EXCEED,
        MailError::ContentTooLong(_) => Retcode::MAIL_CONTENT_LEN_EXCEED,
        MailError::SenderTooLong(_) => Retcode::MAIL_SENDER_LEN_EXCEED,
    }
}

fn internal(reason: impl Into<String>) -> Fail {
    Fail {
        status: FailStatus::Internal,
        reason: reason.into(),
    }
}

fn random_request() -> OfflineOpRequestId {
    let drawn = NonZeroU64::new(rand::random::<u64>().max(1));
    OfflineOpRequestId(drawn.expect("drawn ids are at least 1"))
}

/// `GrantItems` carries counts only, so an attachment's level and promote level are dropped.
fn grant_op(claim: &Claim) -> OfflineOp {
    let items = claim
        .items
        .iter()
        .map(|item| ItemCount {
            item: item.item_id.0,
            count: item.count,
            ..ItemCount::default()
        })
        .collect();
    let grant = GrantItems {
        items,
        reason: claim.reason.0,
        item_limit_type: claim.item_limit.0,
        ..GrantItems::default()
    };

    OfflineOp {
        op: Some(offline_op::Op::GrantItems(grant)),
        ..OfflineOp::default()
    }
}

fn mail_ids(raw: &[u32]) -> Vec<MailId> {
    raw.iter()
        .filter_map(|&id| std::num::NonZeroU32::new(id).map(MailId))
        .collect()
}

#[cfg(test)]
mod tests {
    use open_shen_common::proto::{MailBody, MailTemplate, MailText, mail_body};
    #[cfg(feature = "plugins")]
    use open_shen_plugin_host::fixtures::Fixtures;
    use open_shen_transport::proto::AppendResult;
    use open_shen_transport::{Delivery, ServerId};

    use super::*;
    use crate::mail::fake::{Fixture, broker, item_body, online_on_game_four};
    use crate::mail::mailbox::GrantReason;
    use crate::store::blobs::SAVE_TRIES;
    use crate::store::record::MAX_SAVES;

    fn claim_request(uid: u32, ids: &[u32]) -> ClaimMailsReq {
        ClaimMailsReq {
            uid,
            mail_ids: ids.to_vec(),
            ..ClaimMailsReq::default()
        }
    }

    fn open_window(now: UnixMillis) -> SendGlobalMailReq {
        SendGlobalMailReq {
            mail: Some(item_body(202, 1)),
            begin_at_ms: now.0 - 1000,
            end_at_ms: now.0 + 60_000,
            ..SendGlobalMailReq::default()
        }
    }

    fn send_request(uid: u32, seq: u64) -> SendMailReq {
        SendMailReq {
            to_uid: uid,
            mail: Some(item_body(201, 3)),
            from_offline_op_seq: seq,
            ..SendMailReq::default()
        }
    }

    #[test]
    fn the_attachment_reason_matches_the_client_enum() {
        let define = include_str!("../../../../crates/open-shen-proto/base/proto/define.proto");
        assert!(define.contains("ACTION_REASON_TYPE_MAIL_ATTACHMENT = 12;"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_sent_mail_lists_back_and_a_claim_grants_it_through_one_offline_op() {
        let fixture = Fixture::new().await;
        let sent = fixture
            .service
            .send(send_request(7, 0), fixture.game())
            .await
            .unwrap();
        assert_eq!((sent.retcode, sent.mail_id), (0, 1));

        let listed = fixture
            .service
            .list(GetMailsReq { uid: 7, ..GetMailsReq::default() });
        let listed = listed.await.unwrap();
        assert_eq!(listed.mails.len(), 1);

        let claimed = fixture.service.claim(claim_request(7, &[1])).await.unwrap();
        assert_eq!(claimed.claimed.len(), 1);
        assert_eq!(claimed.seq, 1);
        let Some(offline_op::Op::GrantItems(grant)) = claimed.op.unwrap().op else {
            panic!("a claim grants items");
        };
        assert_eq!(grant.reason, GrantReason::MAIL_ATTACHMENT.0);
        assert_eq!(grant.items[0].count, 3);
        assert_eq!(fixture.db().appends.len(), 1);

        let again = fixture.service.claim(claim_request(7, &[1])).await.unwrap();
        assert!(again.claimed.is_empty());
        assert_eq!(fixture.db().appends.len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_claim_grants_under_the_item_limit_type_the_mail_was_sent_with() {
        let fixture = Fixture::new().await;
        let request = SendMailReq {
            mail: Some(MailBody { item_limit_type: 56, ..item_body(201, 3) }),
            ..send_request(7, 0)
        };
        fixture.service.send(request, fixture.game()).await.unwrap();

        let claimed = fixture.service.claim(claim_request(7, &[1])).await.unwrap();

        let Some(offline_op::Op::GrantItems(grant)) = claimed.op.unwrap().op else {
            panic!("a claim grants items");
        };
        assert_eq!(grant.item_limit_type, 56);
    }

    #[tokio::test(start_paused = true)]
    async fn a_claim_grants_under_the_reason_the_mail_was_sent_with() {
        let fixture = Fixture::new().await;
        let request = SendMailReq {
            mail: Some(MailBody { reason_type: 55, ..item_body(201, 3) }),
            ..send_request(7, 0)
        };
        fixture.service.send(request, fixture.game()).await.unwrap();
        fixture
            .service
            .send(send_request(7, 0), fixture.game())
            .await
            .unwrap();

        let mut reasons = Vec::new();
        for mail in [1, 2] {
            let claimed = fixture.service.claim(claim_request(7, &[mail])).await;
            let Some(offline_op::Op::GrantItems(grant)) = claimed.unwrap().op.unwrap().op else {
                panic!("a claim grants items");
            };
            reasons.push(grant.reason);
        }

        assert_eq!(reasons, [55, GrantReason::MAIL_ATTACHMENT.0]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_claim_over_two_item_limit_types_appends_one_grant_per_type() {
        let fixture = Fixture::new().await;
        let capped = SendMailReq {
            mail: Some(MailBody { item_limit_type: 56, ..item_body(202, 1) }),
            ..send_request(7, 0)
        };
        for request in [capped, send_request(7, 0)] {
            fixture.service.send(request, fixture.game()).await.unwrap();
        }

        let claimed = fixture
            .service
            .claim(claim_request(7, &[1, 2]))
            .await
            .unwrap();

        // Claimed in ascending limit type order, so the uncapped mail 2 settles first.
        let ids: Vec<u32> = claimed.claimed.iter().map(|mail| mail.id).collect();
        assert_eq!(ids, [2, 1]);
        let requests = fixture.db().append_requests();
        assert_eq!(requests.len(), 2);
        assert_ne!(requests[0], requests[1]);
        assert_eq!(fixture.db().queued.len(), 2);
        assert_eq!(claimed.seq, 2);
        let Some(offline_op::Op::GrantItems(newest)) = claimed.op.unwrap().op else {
            panic!("a claim grants items");
        };
        assert_eq!((newest.item_limit_type, newest.items[0].item), (56, 202));
    }

    #[tokio::test(start_paused = true)]
    async fn a_send_to_a_uid_with_no_player_is_player_not_exist() {
        let fixture = Fixture::new().await;
        let sent = fixture
            .service
            .send(send_request(8, 0), fixture.game())
            .await
            .unwrap();
        assert_eq!(Retcode(sent.retcode), Retcode::PLAYER_NOT_EXIST);
        assert!(fixture.db().rows.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn an_offline_op_send_needs_no_player_row_since_its_append_checked_the_uid() {
        let fixture = Fixture::new().await;

        let sent = fixture
            .service
            .send(send_request(8, 3), fixture.game())
            .await
            .unwrap();

        assert_eq!((sent.retcode, sent.mail_id), (0, 1));
    }

    #[tokio::test(start_paused = true)]
    async fn a_mail_over_a_limit_is_answered_with_its_retcode_so_the_op_parks() {
        let fixture = Fixture::new().await;
        let mut crowded = send_request(7, 5);
        let body = crowded.mail.as_mut().unwrap();
        body.items = vec![body.items[0].clone(); 51];
        let sent = fixture.service.send(crowded, fixture.game()).await.unwrap();
        assert_eq!(Retcode(sent.retcode), Retcode::MAIL_ITEM_NUM_EXCEED);

        let titled = MailBody {
            content: Some(mail_body::Content::Text(MailText {
                title: "t".repeat(301),
                ..MailText::default()
            })),
            ..MailBody::default()
        };
        let global = SendGlobalMailReq {
            mail: Some(titled),
            begin_at_ms: 1,
            end_at_ms: 2,
            ..SendGlobalMailReq::default()
        };
        let sent = fixture.service.send_global(global).await.unwrap();
        assert_eq!(Retcode(sent.retcode), Retcode::MAIL_TITLE_LEN_EXCEED);
        assert!(fixture.db().rows.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_global_mail_no_mailbox_can_hold_is_refused_before_it_is_stored() {
        let fixture = Fixture::new().await;
        let template = MailTemplate {
            config_id: 1,
            arguments: vec!["x".repeat(961 * 1024)],
            ..MailTemplate::default()
        };
        let bulky = MailBody {
            content: Some(mail_body::Content::Template(template)),
            ..MailBody::default()
        };
        let now = UnixMillis::now();
        let global = SendGlobalMailReq {
            mail: Some(bulky),
            begin_at_ms: now.0,
            end_at_ms: now.0 + 60_000,
            ..SendGlobalMailReq::default()
        };
        let sent = fixture.service.send_global(global).await.unwrap();
        assert_eq!(
            Retcode(sent.retcode),
            Retcode::MAIL_SPACE_OR_REST_NUM_NOT_ENOUGH
        );
        assert!(fixture.db().rows.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn an_offline_send_mail_op_resent_is_a_duplicate() {
        let fixture = Fixture::new().await;
        let first = fixture
            .service
            .send(send_request(7, 5), fixture.game())
            .await
            .unwrap();
        assert!(!first.duplicate);
        let again = fixture
            .service
            .send(send_request(7, 5), fixture.game())
            .await
            .unwrap();
        assert!(again.duplicate);
        let listed = fixture
            .service
            .list(GetMailsReq { uid: 7, ..GetMailsReq::default() });
        assert_eq!(listed.await.unwrap().mails.len(), 1);
    }

    #[cfg(feature = "plugins")]
    fn titled(uid: u32, seq: u64, title: &str) -> SendMailReq {
        let text = MailText { title: title.into(), ..MailText::default() };
        let mail = MailBody {
            content: Some(mail_body::Content::Text(text)),
            ..item_body(201, 3)
        };

        SendMailReq { mail: Some(mail), ..send_request(uid, seq) }
    }

    #[cfg(feature = "plugins")]
    async fn refusing_free_mails(test: &str) -> (Fixtures, Fixture) {
        use crate::plugin::tests::{HEARD, MAIL, plugins};

        let (fixtures, plugins) = plugins(test, &[HEARD, MAIL], "deny mail free");
        let fixture = Fixture::new().await.with_plugins(plugins);

        (fixtures, fixture)
    }

    #[cfg(feature = "plugins")]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_mail_a_plugin_refuses_is_forbidden_and_stored_nowhere() {
        let (_fixtures, fixture) = refusing_free_mails("mail-refused").await;

        let free = titled(7, 5, "free primogems");
        let sent = fixture.service.send(free, fixture.game()).await.unwrap();

        assert_eq!(Retcode(sent.retcode), Retcode::FORBIDDEN);
        assert!(fixture.db().rows.is_empty());
    }

    #[cfg(feature = "plugins")]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_resent_op_mail_stays_a_duplicate_once_a_plugin_refuses_it() {
        let (_fixtures, fixture) = refusing_free_mails("mail-resent").await;
        let news = titled(7, 5, "patch notes");
        let first = fixture.service.send(news, fixture.game()).await.unwrap();

        let free = titled(7, 5, "free primogems");
        let again = fixture.service.send(free, fixture.game()).await.unwrap();

        assert_eq!((first.retcode, first.duplicate), (0, false));
        assert_eq!((again.retcode, again.duplicate), (0, true));
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_save_leaves_the_cached_mailbox_unchanged() {
        let fixture = Fixture::new().await;
        fixture
            .service
            .send(send_request(7, 0), fixture.game())
            .await
            .unwrap();
        fixture.db().fail_saves = 1;

        let update = UpdateMailsReq {
            uid: 7,
            op: MailUpdateOp::MARK_READ,
            mail_ids: vec![1],
            ..UpdateMailsReq::default()
        };
        let failed = fixture.service.update(update.clone()).await;
        assert_eq!(failed.unwrap_err().status, FailStatus::Unavailable);
        let listed = fixture
            .service
            .list(GetMailsReq { uid: 7, ..GetMailsReq::default() });
        assert!(!listed.await.unwrap().mails[0].read);

        let updated = fixture.service.update(update).await.unwrap();
        assert_eq!(updated.mail_ids, [1]);
        assert!(updated.mails[0].read);
    }

    #[tokio::test(start_paused = true)]
    async fn a_mail_saved_behind_another_writer_is_added_to_their_mailbox() {
        let fixture = Fixture::new().await;
        for _ in 0..2 {
            fixture
                .service
                .send(send_request(7, 0), fixture.game())
                .await
                .unwrap();
            fixture.db().conflicts = 1;
        }

        let mails = fixture.stored_mailbox(7).mails;
        let ids: Vec<u32> = mails.iter().map(|mail| mail.id).collect();
        assert_eq!(ids, [1, 2]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_mailbox_others_keep_storing_first_answers_internal_and_is_reloaded() {
        let fixture = Fixture::new().await;
        fixture
            .service
            .send(send_request(7, 0), fixture.game())
            .await
            .unwrap();

        fixture.db().conflicts = MAX_SAVES;
        let stale = fixture
            .service
            .send(send_request(7, 0), fixture.game())
            .await;
        assert_eq!(stale.unwrap_err().status, FailStatus::Internal);
        let reloaded = fixture
            .service
            .send(send_request(7, 0), fixture.game())
            .await
            .unwrap();
        assert_eq!(reloaded.mail_id, 2);
    }

    #[tokio::test(start_paused = true)]
    async fn a_mail_whose_save_replies_are_lost_does_not_block_the_next_one() {
        let fixture = Fixture::new().await;
        fixture.db().drop_saves = 1;
        let resent = fixture
            .service
            .send(send_request(7, 0), fixture.game())
            .await
            .unwrap();
        fixture.db().drop_saves = SAVE_TRIES;
        let lost = fixture
            .service
            .send(send_request(7, 0), fixture.game())
            .await;
        let next = fixture
            .service
            .send(send_request(7, 0), fixture.game())
            .await
            .unwrap();

        assert_eq!(resent.mail_id, 1);
        assert_eq!(lost.unwrap_err().status, FailStatus::Unavailable);
        assert_eq!(next.mail_id, 3);
        assert_eq!(fixture.stored_mailbox(7).mails.len(), 3);
    }

    #[tokio::test(start_paused = true)]
    async fn a_claim_whose_append_is_refused_reverts_the_mailbox() {
        let fixture = Fixture::new().await;
        fixture
            .service
            .send(send_request(7, 0), fixture.game())
            .await
            .unwrap();
        fixture.db().refuse_appends = Some(AppendResult::QUEUE_FULL);

        let refused = fixture.service.claim(claim_request(7, &[1])).await;
        assert_eq!(refused.unwrap_err().status, FailStatus::Internal);
        let stored = fixture.stored_mailbox(7);
        assert_eq!(
            stored.mails[0].attachment,
            open_shen_common::proto::MailAttachmentState::UNCLAIMED
        );
        assert!(fixture.service.stuck_uids().is_empty());

        fixture.db().refuse_appends = None;
        let claimed = fixture.service.claim(claim_request(7, &[1])).await.unwrap();
        assert_eq!(claimed.claimed.len(), 1);
        let requests = fixture.db().append_requests();
        assert_ne!(requests[0], requests[1]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_timed_out_append_is_retried_with_the_same_request_id_and_grants_once() {
        let fixture = Fixture::new().await;
        fixture
            .service
            .send(send_request(7, 0), fixture.game())
            .await
            .unwrap();
        fixture.db().drop_appends = 1;

        let claimed = fixture.service.claim(claim_request(7, &[1])).await.unwrap();
        assert_eq!(claimed.claimed.len(), 1);
        let requests = fixture.db().append_requests();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0], requests[1]);
        assert_eq!(fixture.db().queued.len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_claim_left_claiming_resends_its_stored_request_id() {
        let fixture = Fixture::new().await;
        fixture
            .service
            .send(send_request(7, 0), fixture.game())
            .await
            .unwrap();
        fixture.db().drop_appends = CLAIM_TRIES;

        let unsettled = fixture.service.claim(claim_request(7, &[1])).await;
        assert_eq!(unsettled.unwrap_err().status, FailStatus::Unavailable);
        assert_eq!(fixture.service.stuck_uids(), [Uid(7)]);

        let claimed = fixture.service.claim(claim_request(7, &[1])).await.unwrap();
        assert_eq!(claimed.claimed.len(), 1);
        let requests = fixture.db().append_requests();
        assert_eq!(requests.len(), CLAIM_TRIES as usize + 1);
        assert!(requests.iter().all(|request| *request == requests[0]));
        assert_eq!(fixture.db().queued.len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_claim_that_settles_part_of_its_mails_answers_the_failure() {
        let fixture = Fixture::new().await;
        for _ in 0..2 {
            fixture
                .service
                .send(send_request(7, 0), fixture.game())
                .await
                .unwrap();
        }
        fixture.db().drop_appends = CLAIM_TRIES;
        let stuck = fixture.service.claim(claim_request(7, &[1])).await;
        assert!(stuck.is_err());

        fixture.db().drop_appends = CLAIM_TRIES;
        let partial = fixture.service.claim(claim_request(7, &[1, 2])).await;

        assert_eq!(partial.unwrap_err().status, FailStatus::Unavailable);
        let stored = fixture.stored_mailbox(7);
        let claimed = open_shen_common::proto::MailAttachmentState::CLAIMED;
        assert_eq!(stored.mails[1].attachment, claimed);
        assert_eq!(fixture.db().queued.len(), 2);
        assert_eq!(fixture.service.stuck_uids(), [Uid(7)]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_global_mail_reaches_older_accounts_on_their_next_list() {
        let fixture = Fixture::new().await;
        let now = UnixMillis::now();
        let send = SendGlobalMailReq {
            mail: Some(item_body(202, 1)),
            begin_at_ms: now.0 - 1000,
            end_at_ms: now.0 + 60_000,
            ..SendGlobalMailReq::default()
        };
        let sent = fixture.service.send_global(send).await.unwrap();
        assert!(sent.id > 0);

        let veteran = GetMailsReq {
            uid: 7,
            created_ms: now.0 - 5000,
            ..GetMailsReq::default()
        };
        let mails = fixture.service.list(veteran.clone()).await.unwrap().mails;
        assert_eq!(mails.len(), 1);
        assert_eq!(mails[0].global_id, sent.id);
        assert_eq!(fixture.service.list(veteran).await.unwrap().mails.len(), 1);

        let newcomer = GetMailsReq {
            uid: 8,
            created_ms: now.0 + 5000,
            ..GetMailsReq::default()
        };
        assert!(
            fixture
                .service
                .list(newcomer)
                .await
                .unwrap()
                .mails
                .is_empty()
        );

        let revoke = RevokeGlobalMailReq { id: sent.id, ..RevokeGlobalMailReq::default() };
        fixture.service.revoke_global(revoke).await.unwrap();
        let other = GetMailsReq {
            uid: 9,
            created_ms: now.0 - 5000,
            ..GetMailsReq::default()
        };
        assert!(fixture.service.list(other).await.unwrap().mails.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_revoke_removes_delivered_copies_and_tells_every_game_to_refetch() {
        let fixture = Fixture::new().await;
        let broker = fixture.service.broker();
        let route = broker.topic(&game::MAIL_GLOBAL);
        let mut refetch = broker.subscribe(&route, Delivery::Fanout).await.unwrap();
        let now = UnixMillis::now();
        let send = SendGlobalMailReq {
            mail: Some(item_body(202, 1)),
            begin_at_ms: now.0 - 1000,
            end_at_ms: now.0 + 60_000,
            ..SendGlobalMailReq::default()
        };
        let sent = fixture.service.send_global(send).await.unwrap();
        let veteran = GetMailsReq {
            uid: 7,
            created_ms: now.0 - 5000,
            ..GetMailsReq::default()
        };
        let listed = fixture.service.list(veteran.clone()).await.unwrap();
        assert_eq!(listed.mails.len(), 1);
        assert!(refetch.next().await.is_some());

        let revoke = RevokeGlobalMailReq { id: sent.id, ..RevokeGlobalMailReq::default() };
        fixture.service.revoke_global(revoke).await.unwrap();

        let announced = tokio::time::timeout(Duration::from_secs(5), refetch.next());
        assert!(announced.await.expect("announced").is_some());
        let restarted = MailService::new(
            broker.clone(),
            &MultiConfig::default(),
            MailCaps::OFFICIAL,
            ClockOffset::default(),
            Owned::every(PartitionMap::ALL_IN_ONE),
        );
        assert!(restarted.list(veteran).await.unwrap().mails.is_empty());
        assert!(fixture.stored_mailbox(7).mails.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn an_update_pushes_the_revoked_copies_it_drops_to_the_game() {
        let fixture = Fixture::new().await;
        online_on_game_four(&fixture).await;
        let game = broker(&fixture.bus, ServiceKind::Game, 4);
        let route = game.topic_to(&game::PUSH_MAIL, ServerId::new(4).unwrap());
        let mut pushes = game.subscribe(&route, Delivery::Fanout).await.unwrap();
        let now = UnixMillis::now();
        let sent = fixture.service.send_global(open_window(now)).await.unwrap();
        let veteran = GetMailsReq {
            uid: 7,
            created_ms: now.0 - 5000,
            ..GetMailsReq::default()
        };
        let copy = fixture.service.list(veteran).await.unwrap().mails[0].id;
        let revoke = RevokeGlobalMailReq { id: sent.id, ..RevokeGlobalMailReq::default() };
        fixture.service.revoke_global(revoke).await.unwrap();

        let read = UpdateMailsReq {
            uid: 7,
            created_ms: now.0 - 5000,
            op: MailUpdateOp::MARK_READ,
            mail_ids: vec![copy],
            ..UpdateMailsReq::default()
        };
        let updated = fixture.service.update(read).await.unwrap();

        assert!(updated.mail_ids.is_empty());
        let pushed = tokio::time::timeout(Duration::from_secs(5), pushes.next());
        let pushed = pushed.await.expect("pushed").unwrap().message;
        assert!(pushed.mails.is_empty());
        assert_eq!(pushed.dropped_ids, [copy]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_peers_global_change_is_told_to_the_games_once_this_cache_forgets() {
        let fixture = Fixture::new().await;
        let ours = fixture.service.broker();
        let route = ours.topic(&multi::MAIL_GLOBAL_CHANGED);
        let mut changed = ours.subscribe(&route, Delivery::Fanout).await.unwrap();
        let route = ours.topic(&game::MAIL_GLOBAL);
        let mut refetch = ours.subscribe(&route, Delivery::Fanout).await.unwrap();
        let peer = MailService::new(
            broker(&fixture.bus, ServiceKind::Multi, 2),
            &MultiConfig::default(),
            MailCaps::OFFICIAL,
            ClockOffset::default(),
            Owned::every(PartitionMap::ALL_IN_ONE),
        );
        let now = UnixMillis::now();
        let veteran = GetMailsReq {
            uid: 7,
            created_ms: now.0 - 5000,
            ..GetMailsReq::default()
        };
        let before = fixture.service.list(veteran.clone()).await.unwrap();
        assert!(before.mails.is_empty());

        peer.send_global(open_window(now)).await.unwrap();
        assert!(refetch.next().await.is_some());
        let stale = fixture.service.list(veteran.clone()).await.unwrap();
        assert!(stale.mails.is_empty());
        let change = changed.next().await.unwrap();
        fixture.service.on_global_changed(change).await;

        let told = tokio::time::timeout(Duration::from_secs(5), refetch.next());
        assert!(told.await.expect("told").is_some());
        assert_eq!(fixture.service.list(veteran).await.unwrap().mails.len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn its_own_global_change_is_not_told_to_the_games_twice() {
        let fixture = Fixture::new().await;
        let ours = fixture.service.broker();
        let route = ours.topic(&multi::MAIL_GLOBAL_CHANGED);
        let mut changed = ours.subscribe(&route, Delivery::Fanout).await.unwrap();
        let route = ours.topic(&game::MAIL_GLOBAL);
        let mut refetch = ours.subscribe(&route, Delivery::Fanout).await.unwrap();
        let now = UnixMillis::now();
        fixture.service.send_global(open_window(now)).await.unwrap();
        assert!(refetch.next().await.is_some());

        let change = changed.next().await.unwrap();
        fixture.service.on_global_changed(change).await;

        let again = tokio::time::timeout(Duration::from_secs(5), refetch.next());
        assert!(again.await.is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn a_revoked_global_mail_id_is_never_handed_out_again_after_a_restart() {
        let fixture = Fixture::new().await;
        let now = UnixMillis::now();
        let send = SendGlobalMailReq {
            mail: Some(item_body(202, 1)),
            begin_at_ms: now.0,
            end_at_ms: now.0 + 60_000,
            ..SendGlobalMailReq::default()
        };
        let first = fixture.service.send_global(send.clone()).await.unwrap();
        let revoke = RevokeGlobalMailReq { id: first.id, ..RevokeGlobalMailReq::default() };
        fixture.service.revoke_global(revoke).await.unwrap();

        let restarted = MailService::new(
            fixture.service.broker().clone(),
            &MultiConfig::default(),
            MailCaps::OFFICIAL,
            ClockOffset::default(),
            Owned::every(PartitionMap::ALL_IN_ONE),
        );
        let second = restarted.send_global(send).await.unwrap();
        assert!(second.id > first.id);
    }

    #[tokio::test(start_paused = true)]
    async fn a_global_mail_whose_save_reply_is_lost_is_still_announced() {
        let fixture = Fixture::new().await;
        let broker = fixture.service.broker();
        let route = broker.topic(&multi::MAIL_GLOBAL_CHANGED);
        let mut changed = broker.subscribe(&route, Delivery::Fanout).await.unwrap();
        fixture.db().fail_saves = 1;

        let now = UnixMillis::now();
        let send = SendGlobalMailReq {
            mail: Some(item_body(202, 1)),
            begin_at_ms: now.0,
            end_at_ms: now.0 + 60_000,
            ..SendGlobalMailReq::default()
        };
        assert!(fixture.service.send_global(send).await.is_err());
        let announced = tokio::time::timeout(Duration::from_secs(5), changed.next());
        assert!(announced.await.expect("announced").is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn a_uid_another_partition_owns_is_a_bad_request() {
        let fixture = Fixture::new().await;
        let config = MultiConfig { partitions: 2, ..MultiConfig::default() };
        let service = MailService::new(
            fixture.service.broker().clone(),
            &config,
            MailCaps::OFFICIAL,
            ClockOffset::default(),
            Owned::every(config.partition_map()),
        );
        assert!(service.check_owner(Partition(1), 7).is_ok());
        let refused = service.check_owner(Partition(0), 7);
        assert_eq!(refused.unwrap_err().status, FailStatus::BadRequest);
    }

    #[tokio::test(start_paused = true)]
    async fn a_global_mail_with_an_empty_window_is_a_bad_request() {
        let fixture = Fixture::new().await;
        let send = SendGlobalMailReq {
            begin_at_ms: 10,
            end_at_ms: 10,
            ..SendGlobalMailReq::default()
        };
        let refused = fixture.service.send_global(send).await;
        assert_eq!(refused.unwrap_err().status, FailStatus::BadRequest);
    }
}
