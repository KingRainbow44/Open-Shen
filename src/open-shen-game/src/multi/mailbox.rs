//! The mailbox executors: `FetchMailbox`, `UpdateMails` and `ClaimMails` against multi.

use open_shen_common::proto::{
    MailAttachment as AttachmentBin, MailAttachmentState, MailBin, MailImportance as ImportanceBin,
    mail_body,
};
use open_shen_data::OfflineOpSeq;
use open_shen_ecs::prelude::{Entity, GameData, HandlerCtx, PlayerIndex, Registrar, World};
use open_shen_feature_mail::cache::CachedMail;
use open_shen_feature_mail::intent::{ClaimMails, FetchMailbox, MailOp, UpdateMails};
use open_shen_feature_mail::reply::{self, Claimed, Updated};
use open_shen_player_core::intent::MailAttachment;
use open_shen_player_core::item::{EquipInit, ItemClass, classify};
use open_shen_proto::game::{EquipParam, MailCollectState, MailData, MailItem, MailTextContent};
use open_shen_resources::ResourcePack;
use open_shen_transport::catalogue::multi;
use open_shen_transport::proto::{
    ClaimMailsReq, ClaimMailsRsp, GetMailsReq, MailUpdateOp, UpdateMailsReq,
};
use open_shen_types::{ItemCount, ItemId, ItemLimitType, Retcode, Uid};
use tracing::{debug, warn};

use super::calls;
use crate::login::language::PlayerCreatedAt;
use crate::runtime::WorldCx;
use crate::save::offline::{OfflineApplyError, apply_through, catch_up, deliver_offline_ops};

pub(crate) fn register(r: &mut Registrar) {
    r.on_intent(fetch_mailbox);
    r.on_intent(update_mails);
    r.on_intent(claim_mails);
}

fn fetch_mailbox(world: &mut World, intent: FetchMailbox) {
    let FetchMailbox { uid, generation } = intent;
    let Some((player, created_ms)) = caller(world, uid) else {
        return;
    };
    let request = GetMailsReq {
        uid: uid.0,
        created_ms,
        ..GetMailsReq::default()
    };

    calls(world).call(&multi::MAIL_LIST, uid, request, move |cx, listed| {
        if !still_here(cx, uid, player) {
            return;
        }
        let data = cx.world.resource::<GameData>().0.clone();
        let mails = answered(uid, "list", listed, |rsp| rsp.retcode).map(|rsp| {
            rsp.mails
                .into_iter()
                .map(|bin| cached_mail(&data, bin))
                .collect()
        });
        reply::on_mailbox_fetched(cx.world, player, generation, mails);
    });
}

fn update_mails(world: &mut World, intent: UpdateMails) {
    let UpdateMails { uid, op, ids, ctx } = intent;
    let Some((player, created_ms)) = caller(world, uid) else {
        return;
    };
    let request = UpdateMailsReq {
        uid: uid.0,
        created_ms,
        op: update_op(op),
        mail_ids: ids,
        ..UpdateMailsReq::default()
    };

    calls(world).call(&multi::MAIL_UPDATE, uid, request, move |cx, changed| {
        if !still_here(cx, uid, player) {
            return;
        }
        let lost = changed.is_err();
        let data = cx.world.resource::<GameData>().0.clone();
        let updated = answered(uid, "update", changed, |rsp| rsp.retcode).map(|rsp| Updated {
            ids: rsp.mail_ids,
            mails: rsp
                .mails
                .into_iter()
                .map(|bin| cached_mail(&data, bin))
                .collect(),
        });

        reply::on_mails_updated(cx.world, player, op, ctx, updated);
        if lost {
            reply::refetch(cx.world, player);
        }
    });
}

/// The claim's grant is applied before the mailbox hears of it, so the items show first.
fn claim_mails(world: &mut World, intent: ClaimMails) {
    let ClaimMails { uid, ids, ctx } = intent;
    let Some((player, created_ms)) = caller(world, uid) else {
        return;
    };
    let request = ClaimMailsReq {
        uid: uid.0,
        created_ms,
        mail_ids: ids.clone(),
        ..ClaimMailsReq::default()
    };

    calls(world).call(&multi::MAIL_CLAIM, uid, request, move |cx, claimed| {
        if !still_here(cx, uid, player) {
            return;
        }
        let lost = claimed.is_err();
        let claimed = answered(uid, "claim", claimed, |rsp| rsp.retcode);
        let grant = match &claimed {
            Ok(rsp) if rsp.seq != 0 => rsp.op.clone().map(|op| (OfflineOpSeq(rsp.seq), op)),
            _ => None,
        };
        let claim = ClaimAnswer {
            uid,
            player,
            ids,
            ctx,
            lost,
            claimed,
        };

        let Some((seq, op)) = grant else {
            return claim.finish(cx);
        };
        if let Err(OfflineApplyError::Gap { .. }) = apply_through(cx, uid, seq, Some((seq, op))) {
            let delivery = deliver_offline_ops(cx.env().clone(), uid, seq);
            return calls(cx.world).spawn_then(delivery, move |cx, ()| {
                if still_here(cx, uid, player) {
                    claim.finish(cx);
                }
            });
        }
        claim.finish(cx);
    });
}

/// Multi's answer to a claim, held until its grant is in the bag.
struct ClaimAnswer {
    uid: Uid,
    player: Entity,
    ids: Vec<u32>,
    ctx: HandlerCtx,
    lost: bool,
    claimed: Result<ClaimMailsRsp, Retcode>,
}

impl ClaimAnswer {
    fn finish(self, cx: &mut WorldCx<'_>) {
        let data = cx.world.resource::<GameData>().0.clone();
        let claimed = self.claimed.map(|rsp| Claimed {
            items: rsp
                .claimed
                .iter()
                .flat_map(|bin| attachments(&data, bin))
                .collect(),
            mails: rsp
                .claimed
                .into_iter()
                .map(|bin| cached_mail(&data, bin))
                .collect(),
        });
        reply::on_mails_claimed(cx.world, self.player, &self.ids, self.ctx, claimed);
        // Multi may have claimed anyway, so its mailbox and grant are fetched again.
        if self.lost {
            reply::refetch(cx.world, self.player);
            catch_up(cx, self.uid);
        }
    }
}

/// The player a mailbox call answers, and their creation time, which global mail filters on.
fn caller(world: &World, uid: Uid) -> Option<(Entity, u64)> {
    let player = world.resource::<PlayerIndex>().get(uid)?;
    let Some(created) = world.get::<PlayerCreatedAt>(player) else {
        warn!("mailbox call for {uid} dropped, the player has no creation time here");
        return None;
    };
    Some((player, created.0.0))
}

/// Whether `player` is still the uid's entity in this world.
fn still_here(cx: &WorldCx<'_>, uid: Uid, player: Entity) -> bool {
    let here = cx.world.resource::<PlayerIndex>().get(uid) == Some(player);
    if !here {
        debug!("mailbox reply for {uid}, who left, dropped");
    }
    here
}

/// A broker failure is `SVR_ERROR` to the client; multi's own retcode goes through as is.
fn answered<R>(
    uid: Uid,
    call: &str,
    reply: Result<R, String>,
    retcode: impl FnOnce(&R) -> i32,
) -> Result<R, Retcode> {
    let rsp = reply.map_err(|error| {
        warn!("mailbox {call} for {uid} failed: {error}");
        Retcode::SVR_ERROR
    })?;
    match Retcode(retcode(&rsp)) {
        Retcode::SUCC => Ok(rsp),
        refused => Err(refused),
    }
}

fn update_op(op: MailOp) -> MailUpdateOp {
    match op {
        MailOp::MarkRead => MailUpdateOp::MARK_READ,
        MailOp::Star => MailUpdateOp::STAR,
        MailOp::Unstar => MailUpdateOp::UNSTAR,
        MailOp::Delete => MailUpdateOp::DELETE,
    }
}

/// Multi's stored mail for the cache, with the item limit type its claim counts against.
pub(crate) fn cached_mail(pack: &ResourcePack, bin: MailBin) -> CachedMail {
    let item_limit = bin.body.as_ref().map_or(0, |body| body.item_limit_type);
    CachedMail {
        data: mail_data(pack, bin),
        item_limit: ItemLimitType(item_limit),
    }
}

/// Multi's stored mail in the client's shape; times go to seconds, a star is importance 1.
pub(crate) fn mail_data(pack: &ResourcePack, bin: MailBin) -> MailData {
    let seconds = |ms: u64| u32::try_from(ms / 1000).unwrap_or(u32::MAX);
    let item_list = attachments(pack, &bin).iter().map(mail_item).collect();
    let body = bin.body.unwrap_or_default();
    let mut data = MailData {
        mail_id: bin.id,
        item_list,
        send_time: seconds(bin.sent_at_ms),
        expire_time: seconds(bin.expire_at_ms),
        importance: u32::from(body.importance == ImportanceBin::STARRED),
        is_read: bin.read,
        is_attachment_got: bin.attachment == MailAttachmentState::CLAIMED,
        collect_state: MailCollectState(i32::try_from(bin.collect_state).unwrap_or_default()),
        // Even empty for a template: the 7.2 mailbox hangs on "Receiving Mail" without it.
        mail_text_content: Some(MailTextContent::default()),
        ..MailData::default()
    };
    match body.content {
        Some(mail_body::Content::Text(text)) => {
            data.mail_text_content = Some(MailTextContent {
                title: text.title,
                content: text.content,
                sender: text.sender,
                ..MailTextContent::default()
            });
        }
        Some(mail_body::Content::Template(template)) => {
            data.config_id = template.config_id;
            data.argument_list = template.arguments;
        }
        None => {}
    }

    data
}

fn mail_item(attachment: &MailAttachment) -> MailItem {
    let param = EquipParam {
        item_id: attachment.item.0,
        item_num: attachment.count,
        item_level: attachment.level,
        promote_level: attachment.promote_level,
        ..EquipParam::default()
    };
    MailItem {
        equip_param: Some(param),
        ..MailItem::default()
    }
}

fn attachments(pack: &ResourcePack, bin: &MailBin) -> Vec<MailAttachment> {
    let items = bin.body.as_ref().map(|body| body.items.as_slice());
    items
        .unwrap_or_default()
        .iter()
        .map(|attachment| shown_attachment(pack, attachment))
        .collect()
}

fn shown_attachment(pack: &ResourcePack, attachment: &AttachmentBin) -> MailAttachment {
    let count = ItemCount::from(attachment.item.clone().unwrap_or_default());
    let stored = (attachment.level, attachment.promote_level);
    let (level, promote_level) = shown_levels(pack, count.item, stored);

    MailAttachment {
        item: count.item,
        count: count.count,
        level,
        promote_level,
    }
}

/// `GrantItems` drops an attachment's levels, so equipment shows the ones it is created with.
fn shown_levels(pack: &ResourcePack, item: ItemId, stored: (u32, u32)) -> (u32, u32) {
    match classify(pack, item) {
        Some(ItemClass::Weapon) => EquipInit::NEW_WEAPON.levels(),
        Some(ItemClass::Reliquary) => EquipInit::NEW_RELIQUARY.levels(),
        _ => stored,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_common::proto::{ItemCount as CountBin, MailBody, MailTemplate, MailText};
    use open_shen_ecs::prelude::{HandlerCtx, Intent, Plugin, Registry, request};
    use open_shen_feature_mail::cache::{CacheState, MailboxCache};
    use open_shen_transport::proto::{ClaimMailsRsp, GetMailsRsp, offline_op};
    use open_shen_types::ClientSeq;

    use super::*;
    use crate::config::LoginSaveConfig;
    use crate::runtime::testing::{Harness, Multi, fixture_pack, test_pack, until, within};
    use crate::save::offline::tests::{UID, grant_op, grant_table, row, state};

    const MAILBOX_GLUE: Plugin = Plugin {
        name: "test-mailbox-glue",
        api: 1,
        build: register,
    };

    fn mailbox_registry() -> Registry {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(MAILBOX_GLUE);
        registrar.finish().unwrap()
    }

    async fn logged_in() -> (Harness, Multi) {
        let login_save = LoginSaveConfig::default();
        let mut harness =
            Harness::with_offline_ops(mailbox_registry(), login_save, grant_table()).await;
        let multi = harness.multi().await;
        harness.log_in_new(7, UID).await;
        until(|| harness.dbgate.lists() == 2).await;
        (harness, multi)
    }

    async fn push(harness: &Harness, intent: impl Intent) {
        let pushed = move |cx: &mut WorldCx<'_>| request(cx.world, intent);
        harness.world(UID).run(pushed).await.unwrap();
    }

    async fn ctx(harness: &Harness) -> HandlerCtx {
        let player = harness
            .world(UID)
            .run(|cx| cx.world.resource::<PlayerIndex>().get(Uid(UID)).unwrap())
            .await
            .unwrap();
        HandlerCtx {
            uid: Uid(UID),
            player,
            client_seq: ClientSeq(9),
            sent_ms: None,
        }
    }

    /// The cache state and whether mail `id` is in it with its items got.
    async fn cached(harness: &Harness, id: u32) -> (Option<CacheState>, Option<bool>) {
        harness
            .world(UID)
            .run(move |cx| {
                let player = cx.world.resource::<PlayerIndex>().get(Uid(UID));
                let cache = player.and_then(|player| cx.world.get::<MailboxCache>(player));
                let got = cache
                    .and_then(|cache| cache.get(id))
                    .map(|mail| mail.is_attachment_got);
                (cache.map(MailboxCache::state), got)
            })
            .await
            .unwrap()
    }

    async fn settles(harness: &Harness, id: u32, expected: (Option<CacheState>, Option<bool>)) {
        within(async {
            while cached(harness, id).await != expected {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await;
    }

    fn bin(id: u32, attachment: MailAttachmentState) -> MailBin {
        let text = MailText {
            title: "Welcome".to_owned(),
            content: "Hi".to_owned(),
            sender: "Paimon".to_owned(),
            ..MailText::default()
        };
        let item = CountBin {
            item: 104_001,
            count: 3,
            ..CountBin::default()
        };
        let attachment_bin = AttachmentBin {
            item: Some(item),
            level: 2,
            promote_level: 1,
            ..AttachmentBin::default()
        };
        let body = MailBody {
            content: Some(mail_body::Content::Text(text)),
            items: vec![attachment_bin],
            importance: ImportanceBin::STARRED,
            ..MailBody::default()
        };
        MailBin {
            id,
            body: Some(body),
            sent_at_ms: 1_795_003_200_999,
            expire_at_ms: 1_797_595_200_000,
            read: true,
            attachment,
            collect_state: 1,
            ..MailBin::default()
        }
    }

    #[test]
    fn a_mail_bin_becomes_the_client_mail_data() {
        let pack = test_pack();
        let data = mail_data(&pack, bin(4, MailAttachmentState::CLAIMED));

        assert_eq!(data.mail_id, 4);
        let text = data.mail_text_content.unwrap();
        assert_eq!(
            (text.title.as_str(), text.sender.as_str()),
            ("Welcome", "Paimon")
        );
        let item = data.item_list[0].equip_param.clone().unwrap();
        assert_eq!(
            (
                item.item_id,
                item.item_num,
                item.item_level,
                item.promote_level
            ),
            (104_001, 3, 2, 1)
        );
        assert_eq!(
            (data.send_time, data.expire_time),
            (1_795_003_200, 1_797_595_200)
        );
        assert_eq!(data.importance, 1);
        assert!(data.is_read && data.is_attachment_got);
        assert_eq!(data.collect_state, MailCollectState::NOT_COLLECTIBLE);

        let claiming = mail_data(&pack, bin(5, MailAttachmentState::CLAIMING));
        assert!(!claiming.is_attachment_got);

        let template = MailTemplate {
            config_id: 1001,
            arguments: vec!["7".to_owned()],
            ..MailTemplate::default()
        };
        let mut templated = bin(6, MailAttachmentState::NONE);
        let body = templated.body.as_mut().unwrap();
        body.content = Some(mail_body::Content::Template(template));
        body.importance = ImportanceBin::NORMAL;
        let data = mail_data(&pack, templated);
        assert_eq!(
            (data.config_id, data.argument_list),
            (1001, vec!["7".to_owned()])
        );
        assert_eq!(data.mail_text_content, Some(MailTextContent::default()));
        assert_eq!(data.importance, 0);
    }

    #[test]
    fn a_cached_mail_keeps_the_item_limit_type_multi_stored() {
        let pack = test_pack();
        let mut limited = bin(4, MailAttachmentState::UNCLAIMED);
        limited.body.as_mut().unwrap().item_limit_type = 56;

        let cached = cached_mail(&pack, limited);

        assert_eq!(cached.item_limit, ItemLimitType::BLOSSOM_CHEST_DROP);
        assert_eq!(cached.data.mail_id, 4);
        let unset = cached_mail(&pack, MailBin::default());
        assert_eq!(unset.item_limit, ItemLimitType::NONE);
    }

    fn with_item(mut mail: MailBin, item: u32) -> MailBin {
        let attachment = &mut mail.body.as_mut().unwrap().items[0];
        attachment.item.as_mut().unwrap().item = item;
        attachment.level = 0;
        attachment.promote_level = 0;
        mail
    }

    #[test]
    fn mailed_equipment_shows_the_levels_the_grant_creates_it_with() {
        let pack = fixture_pack();
        let weapon = with_item(bin(4, MailAttachmentState::UNCLAIMED), 11901);

        let shown = |mail: &MailBin| {
            let data = mail_data(&pack, mail.clone());
            let param = data.item_list[0].equip_param.clone().unwrap();
            let claimed = &attachments(&pack, mail)[0];
            assert_eq!(
                (param.item_level, param.promote_level),
                (claimed.level, claimed.promote_level)
            );
            (param.item_level, param.promote_level)
        };
        assert_eq!(shown(&weapon), (1, 0));
        assert_eq!(shown(&bin(6, MailAttachmentState::UNCLAIMED)), (2, 1));
    }

    #[tokio::test(start_paused = true)]
    async fn a_fetch_sends_the_creation_time_and_fills_the_cache() {
        let (harness, mut multi) = logged_in().await;
        let fetch = FetchMailbox {
            uid: Uid(UID),
            generation: 0,
        };

        push(&harness, fetch).await;

        let list = multi.next_list().await;
        assert_eq!((list.message.uid, list.message.created_ms), (UID, 42));
        let listed = GetMailsRsp {
            mails: vec![bin(4, MailAttachmentState::UNCLAIMED)],
            ..GetMailsRsp::default()
        };
        list.reply(&listed).await.unwrap();
        settles(&harness, 4, (Some(CacheState::Ready), Some(false))).await;
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_fetch_multi_does_not_answer_fails_the_cache() {
        let (harness, multi) = logged_in().await;
        drop(multi);
        let fetch = FetchMailbox {
            uid: Uid(UID),
            generation: 0,
        };

        push(&harness, fetch).await;

        settles(&harness, 4, (Some(CacheState::Failed), None)).await;
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_claim_applies_its_grant_and_then_marks_the_mail_claimed() {
        let (harness, mut multi) = logged_in().await;
        let claim = ClaimMails {
            uid: Uid(UID),
            ids: vec![4],
            ctx: ctx(&harness).await,
        };

        push(&harness, claim).await;

        let asked = multi.next_claim().await;
        assert_eq!(
            (
                asked.message.uid,
                asked.message.created_ms,
                asked.message.mail_ids.clone()
            ),
            (UID, 42, vec![4])
        );
        let claimed = ClaimMailsRsp {
            claimed: vec![bin(4, MailAttachmentState::CLAIMED)],
            seq: 1,
            op: Some(grant_op(3, 0)),
            ..ClaimMailsRsp::default()
        };
        asked.reply(&claimed).await.unwrap();
        settles(&harness, 4, (Some(CacheState::Empty), Some(true))).await;
        assert_eq!(state(&harness).await, (3, OfflineOpSeq(1)));
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_claim_past_a_gap_marks_the_mail_claimed_only_once_the_listed_grants_apply() {
        let (harness, mut multi) = logged_in().await;
        let grant = grant_op(3, 0);
        let rows = [
            row(1, &grant_op(1, 0)),
            row(2, &grant_op(1, 0)),
            row(3, &grant),
        ];
        harness.dbgate.queue_offline_ops(&rows);
        harness.dbgate.hold_lists();
        let claim = ClaimMails {
            uid: Uid(UID),
            ids: vec![4],
            ctx: ctx(&harness).await,
        };

        push(&harness, claim).await;

        let claimed = ClaimMailsRsp {
            claimed: vec![bin(4, MailAttachmentState::CLAIMED)],
            seq: 3,
            op: Some(grant),
            ..ClaimMailsRsp::default()
        };
        multi.next_claim().await.reply(&claimed).await.unwrap();
        until(|| harness.dbgate.lists() == 3).await;
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert_eq!(cached(&harness, 4).await.1, None);
        harness.dbgate.release_lists();
        settles(&harness, 4, (Some(CacheState::Empty), Some(true))).await;
        assert_eq!(state(&harness).await, (5, OfflineOpSeq(3)));
        assert_eq!(harness.dbgate.lists(), 3);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_claim_over_two_limit_types_applies_both_grants_before_the_reply() {
        let (harness, mut multi) = logged_in().await;
        let mut capped = grant_op(2, 0);
        if let Some(offline_op::Op::GrantItems(grant)) = &mut capped.op {
            grant.item_limit_type = ItemLimitType::BLOSSOM_CHEST_DROP.0;
        }
        let rows = [row(1, &grant_op(3, 0)), row(2, &capped)];
        harness.dbgate.queue_offline_ops(&rows);
        let claim = ClaimMails {
            uid: Uid(UID),
            ids: vec![4, 5],
            ctx: ctx(&harness).await,
        };

        push(&harness, claim).await;

        let mut capped_mail = bin(5, MailAttachmentState::CLAIMED);
        capped_mail.body.as_mut().unwrap().item_limit_type = ItemLimitType::BLOSSOM_CHEST_DROP.0;
        let claimed = ClaimMailsRsp {
            claimed: vec![bin(4, MailAttachmentState::CLAIMED), capped_mail],
            seq: 2,
            op: Some(capped),
            ..ClaimMailsRsp::default()
        };
        multi.next_claim().await.reply(&claimed).await.unwrap();
        settles(&harness, 5, (Some(CacheState::Empty), Some(true))).await;
        assert_eq!(cached(&harness, 4).await.1, Some(true));
        assert_eq!(state(&harness).await, (5, OfflineOpSeq(2)));
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_claim_whose_reply_is_lost_refetches_and_lists_the_offline_ops() {
        let (harness, mut multi) = logged_in().await;
        let claim = ClaimMails {
            uid: Uid(UID),
            ids: vec![4],
            ctx: ctx(&harness).await,
        };

        push(&harness, claim).await;

        drop(multi.next_claim().await);
        // Past the broker's request timeout, which `next_list`'s own wait would race.
        tokio::time::sleep(Duration::from_secs(6)).await;
        let list = multi.next_list().await;
        assert_eq!(list.message.uid, UID);
        until(|| harness.dbgate.lists() == 3).await;
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_update_multi_never_answers_refetches_the_mailbox() {
        let (harness, mut multi) = logged_in().await;
        let update = UpdateMails {
            uid: Uid(UID),
            op: MailOp::MarkRead,
            ids: vec![4],
            ctx: None,
        };

        push(&harness, update).await;

        let list = multi.next_list().await;
        assert_eq!(list.message.uid, UID);
        harness.shutdown().await;
    }
}
