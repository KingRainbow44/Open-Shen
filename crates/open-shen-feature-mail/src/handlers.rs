//! The client's mail requests, all registered as notifies since every answer may wait on multi.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{ActionReason, check_grant};
use open_shen_proto::game::{
    ActionReasonType, ChangeMailStarNotify, DelMailReq, GetAllMailNotify, GetAllMailReq,
    GetMailItemReq, MailData, ReadMailNotify,
};
use open_shen_types::{ItemCount, ItemId, ItemLimitType, Retcode, UnixMillis};

use crate::cache::{CacheState, Collected, MailboxCache, Waiting, has_unclaimed_items, is_expired};
use crate::intent::{ClaimMails, MailOp, UpdateMails};
use crate::reply::{answer, cache_mut, fetch, refuse};

const MAX_WAITING: usize = 8;

pub(crate) fn on_get_all_mail(world: &mut World, ctx: &HandlerCtx, req: GetAllMailReq) {
    let collected = Collected::from_flag(req.is_collected);
    answer_or_wait(world, ctx.player, Waiting::AllMailReq(*ctx, collected));
}

/// The paged form the 7.x client sends.
pub(crate) fn on_get_all_mail_notify(
    world: &mut World,
    ctx: &HandlerCtx,
    notify: GetAllMailNotify,
) {
    let collected = Collected::from_flag(notify.is_collected);
    answer_or_wait(world, ctx.player, Waiting::AllMailNotify(collected));
}

pub(crate) fn on_read_mail(world: &mut World, ctx: &HandlerCtx, notify: ReadMailNotify) {
    update_known(world, ctx, MailOp::MarkRead, &notify.mail_id_list);
}

pub(crate) fn on_change_mail_star(
    world: &mut World,
    ctx: &HandlerCtx,
    notify: ChangeMailStarNotify,
) {
    let op = if notify.is_star {
        MailOp::Star
    } else {
        MailOp::Unstar
    };
    update_known(world, ctx, op, &notify.mail_id_list);
}

/// Multi keeps a mail being claimed, or more under `strict_delete`, and the reply names what went.
pub(crate) fn on_del_mail(world: &mut World, ctx: &HandlerCtx, req: DelMailReq) {
    let update = UpdateMails {
        uid: ctx.uid,
        op: MailOp::Delete,
        ids: req.mail_id_list,
        ctx: Some(*ctx),
    };
    request(world, update);
}

pub(crate) fn on_get_mail_item(world: &mut World, ctx: &HandlerCtx, req: GetMailItemReq) {
    let now = world.resource::<WallClock>().now();
    let Some(cache) = world.entity_mut(ctx.player).take::<MailboxCache>() else {
        return refuse(world, ctx, Retcode::MAIL_ITEM_NOT_GET);
    };

    let mut fits = |items: &[ItemCount], limit: ItemLimitType| {
        let reason = ActionReason::limited(ActionReasonType::MAIL_ATTACHMENT, limit);
        check_grant(world, ctx.player, items, reason).map_err(|code| Retcode(code.0))
    };

    let checked = check_claim(&cache, &req.mail_id_list, now, &mut fits);
    world.entity_mut(ctx.player).insert(cache);

    let ids = match checked {
        Ok(ids) => ids,
        Err(retcode) => return refuse(world, ctx, retcode),
    };

    cache_mut(world, ctx.player)
        .claiming
        .extend(ids.iter().copied());
    let claim = ClaimMails { uid: ctx.uid, ids, ctx: *ctx };
    request(world, claim);
}

/// Item id to its summed count.
type Counts = BTreeMap<ItemId, u32>;

/// Ids that may be claimed now, or the retcode of the first refused check.
pub(crate) fn check_claim(
    cache: &MailboxCache,
    ids: &[u32],
    now: UnixMillis,
    mut fits: impl FnMut(&[ItemCount], ItemLimitType) -> Result<(), Retcode>,
) -> Result<Vec<u32>, Retcode> {
    let mut asked = ids.to_vec();
    asked.sort_unstable();
    asked.dedup();

    let mut kept = Vec::new();
    let mut expired = 0;
    let mut by_limit: BTreeMap<ItemLimitType, Counts> = BTreeMap::new();
    let mut total = Counts::new();
    for id in &asked {
        let Some(mail) = cache.get(*id) else {
            continue;
        };

        if !has_unclaimed_items(mail) || cache.claiming.contains(id) {
            continue;
        }

        if is_expired(mail, now) {
            expired += 1;
            continue;
        }

        kept.push(*id);
        add_attachments(by_limit.entry(cache.item_limit(*id)).or_default(), mail);
        add_attachments(&mut total, mail);
    }

    if kept.is_empty() && expired > 0 && expired == asked.len() {
        return Err(Retcode::MAIL_EXPIRED);
    }

    if kept.is_empty() {
        return Err(Retcode::MAIL_ITEM_NOT_GET);
    }

    add_in_flight(cache, &mut by_limit, &mut total);

    // A claim over the cap is refused whole, never partly mailed.
    for (limit, counts) in &by_limit {
        fits(&lines(counts), *limit)?;
    }

    fits(&lines(&total), ItemLimitType::UNLIMITED)?;

    Ok(kept)
}

/// Counts every claim still in flight as already granted.
fn add_in_flight(
    cache: &MailboxCache,
    by_limit: &mut BTreeMap<ItemLimitType, Counts>,
    total: &mut Counts,
) {
    for id in &cache.claiming {
        let Some(mail) = cache.get(*id) else {
            continue;
        };

        if let Some(counts) = by_limit.get_mut(&cache.item_limit(*id)) {
            add_attachments(counts, mail);
        }

        add_attachments(total, mail);
    }
}

fn add_attachments(counts: &mut Counts, mail: &MailData) {
    for item in &mail.item_list {
        let Some(param) = &item.equip_param else {
            continue;
        };
        let counted = counts.entry(ItemId(param.item_id)).or_default();
        *counted = counted.saturating_add(param.item_num);
    }
}

fn lines(counts: &Counts) -> Vec<ItemCount> {
    let line = |(&item, &count)| ItemCount { item, count };
    counts.iter().map(line).collect()
}

/// A client that keeps asking while multi is silent gets `SVR_ERROR`, not a growing queue.
fn answer_or_wait(world: &mut World, player: Entity, request: Waiting) {
    let cache = cache_mut(world, player);
    if cache.state == CacheState::Ready {
        return answer(world, player, request, true);
    }

    if cache.waiting.len() >= MAX_WAITING {
        return answer(world, player, request, false);
    }

    cache_mut(world, player).waiting.push(request);
    fetch(world, player);
}

/// Updates the mails the cache holds, and ids it lacks are dropped.
fn update_known(world: &mut World, ctx: &HandlerCtx, op: MailOp, ids: &[u32]) {
    let cache = cache_mut(world, ctx.player);
    let known: Vec<u32> = ids
        .iter()
        .copied()
        .filter(|id| cache.get(*id).is_some())
        .collect();
    if known.is_empty() {
        return;
    }

    let update = UpdateMails { uid: ctx.uid, op, ids: known, ctx: None };
    request(world, update);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        ClientNewMailNotify, GetAllMailResultNotify, GetMailItemRsp, MailChangeNotify,
        Retcode as ProtoRetcode,
    };
    use open_shen_proto::{Command, MessageKind, Packet};

    use super::*;
    use crate::cache::tests::{NOW, cached, expired, mail, with_items};
    use crate::cache::{CacheState, CachedMail};
    use crate::reply::{self, Claimed, MailClaimed, Updated};
    use crate::testing::{CAPPED, Harness, ORE, packets};

    const OUTPUT_LIMIT: Retcode = Retcode(ProtoRetcode::ITEM_EXCEED_OUTPUT_LIMIT.0);

    fn kinds(sent: &[Outbound]) -> Vec<MessageKind> {
        sent.iter().map(|outbound| outbound.packet.kind()).collect()
    }

    fn unread_with_items(id: u32) -> MailData {
        with_items(mail(id), &[(ORE.0, 2)])
    }

    fn ore_mail(id: u32, count: u32, item_limit: ItemLimitType) -> CachedMail {
        CachedMail {
            data: with_items(mail(id), &[(ORE.0, count)]),
            item_limit,
        }
    }

    fn claim(harness: &mut Harness, ids: &[u32]) -> Vec<Outbound> {
        let ctx = harness.ctx(7);
        let req = GetMailItemReq {
            mail_id_list: ids.to_vec(),
            ..GetMailItemReq::default()
        };

        harness.run(|world, _| on_get_mail_item(world, &ctx, req))
    }

    fn claim_refused(sent: &[Outbound]) -> i32 {
        let [Packet::GetMailItemRsp(rsp)] = packets(sent)[..] else {
            panic!("one GetMailItemRsp expected, got {sent:?}");
        };
        assert!(rsp.mail_id_list.is_empty() && rsp.item_list.is_empty());

        rsp.retcode
    }

    #[test]
    fn a_mail_request_before_the_first_fetch_is_answered_when_the_fetch_returns() {
        let mut harness = Harness::new();
        assert_eq!(harness.pushed().fetches.len(), 1);
        let ctx = harness.ctx(5);

        let waited = harness.run(|world, _| {
            on_get_all_mail(world, &ctx, GetAllMailReq::default());
            on_get_all_mail_notify(world, &ctx, GetAllMailNotify::default());
        });

        assert!(waited.is_empty());
        assert!(harness.pushed().fetches.is_empty());

        let mails = vec![mail(1), unread_with_items(2)];
        let generation = harness.generation();
        let sent = harness.run(|world, player| {
            reply::on_mailbox_fetched(world, player, generation, Ok(cached(mails)));
        });

        let [rsp, page, badge] = &sent[..] else {
            panic!("response, page and badge expected, got {sent:?}");
        };

        let Packet::GetAllMailRsp(rsp_body) = &rsp.packet else {
            panic!("{rsp:?}");
        };

        assert_eq!(rsp.client_seq, Some(ctx.client_seq));
        assert_eq!(rsp_body.mail_list.len(), 2);
        assert!(!rsp_body.is_truncated);
        let Packet::GetAllMailResultNotify(page) = &page.packet else {
            panic!("{page:?}");
        };

        assert_eq!((page.page_index, page.total_page_count), (1, 1));
        assert_eq!(page.mail_list.len(), 2);
        let Packet::ClientNewMailNotify(badge) = &badge.packet else {
            panic!("{badge:?}");
        };

        assert_eq!((badge.not_got_attachment_num, badge.not_read_num), (1, 2));
    }

    #[test]
    fn a_failed_fetch_answers_waiting_requests_with_svr_error() {
        let mut harness = Harness::new();
        harness.pushed();
        let ctx = harness.ctx(5);
        harness.run(|world, _| on_get_all_mail(world, &ctx, GetAllMailReq::default()));

        let generation = harness.generation();
        let sent = harness.run(|world, player| {
            reply::on_mailbox_fetched(world, player, generation, Err(Retcode::SVR_ERROR));
        });

        let [Packet::GetAllMailRsp(rsp)] = packets(&sent)[..] else {
            panic!("one GetAllMailRsp expected, got {sent:?}");
        };

        assert_eq!(rsp.retcode, Retcode::SVR_ERROR.0);
        let cache = harness.world.get::<MailboxCache>(harness.player).unwrap();
        assert_eq!(cache.state(), CacheState::Failed);

        harness.run(|world, _| on_get_all_mail(world, &ctx, GetAllMailReq::default()));
        assert_eq!(harness.pushed().fetches.len(), 1);
    }

    #[test]
    fn the_paged_mailbox_sends_pages_of_one_hundred_under_one_transaction() {
        let mut harness = Harness::new();
        harness.ready((1..=150).map(mail).collect());
        let ctx = harness.ctx(5);
        let notify = GetAllMailNotify::default();

        let first = harness.run(|world, _| on_get_all_mail_notify(world, &ctx, notify.clone()));
        let second = harness.run(|world, _| on_get_all_mail_notify(world, &ctx, notify));

        let pages: Vec<&GetAllMailResultNotify> = packets(&first)
            .into_iter()
            .map(|packet| match packet {
                Packet::GetAllMailResultNotify(page) => &**page,
                other => panic!("{other:?}"),
            })
            .collect();
        let shape: Vec<_> = pages
            .iter()
            .map(|page| (page.page_index, page.total_page_count, page.mail_list.len()))
            .collect();
        assert_eq!(shape, [(1, 2, 100), (2, 2, 50)]);
        assert_eq!(pages[0].transaction, pages[1].transaction);
        let Packet::GetAllMailResultNotify(next) = &second[0].packet else {
            panic!("{second:?}");
        };

        assert_ne!(next.transaction, pages[0].transaction);
    }

    #[test]
    fn read_marks_drop_ids_the_cache_lacks_and_the_reply_moves_the_badge() {
        let mut harness = Harness::new();
        harness.ready(vec![mail(1), mail(2)]);
        let ctx = harness.ctx(5);
        let notify = ReadMailNotify {
            mail_id_list: vec![1, 9],
            ..ReadMailNotify::default()
        };

        harness.run(|world, _| on_read_mail(world, &ctx, notify));
        let [update] = &harness.pushed().updates[..] else {
            panic!("one update expected");
        };

        assert_eq!(
            (update.op, update.ids.as_slice()),
            (MailOp::MarkRead, &[1][..])
        );
        assert!(update.ctx.is_none());

        let mut read = mail(1);
        read.is_read = true;
        let updated = Updated { ids: vec![1], mails: vec![read.into()] };
        let sent = harness.run(|world, player| {
            reply::on_mails_updated(world, player, MailOp::MarkRead, None, Ok(updated));
        });

        assert_eq!(
            kinds(&sent),
            [MailChangeNotify::KIND, ClientNewMailNotify::KIND]
        );
        let Packet::ClientNewMailNotify(badge) = &sent[1].packet else {
            unreachable!();
        };

        assert_eq!(badge.not_read_num, 1);
    }

    #[test]
    fn the_badge_raises_the_red_dot_flag_only_while_a_count_is_nonzero() {
        let mut harness = Harness::new();
        harness.ready(vec![mail(1)]);
        let mut read = mail(1);
        read.is_read = true;
        let updated = Updated { ids: vec![1], mails: vec![read.into()] };

        let sent = harness.run(|world, player| {
            reply::on_mails_updated(world, player, MailOp::MarkRead, None, Ok(updated));
        });

        let Packet::ClientNewMailNotify(cleared) = &sent[1].packet else {
            unreachable!();
        };

        assert_eq!(
            (cleared.not_got_attachment_num, cleared.not_read_num),
            (0, 0)
        );
        assert!(!cleared.aabeckmmeac);

        let sent = harness.run(|world, player| {
            reply::on_new_mail(world, player, vec![unread_with_items(2).into()], Vec::new());
        });

        let Packet::ClientNewMailNotify(raised) = &sent[1].packet else {
            unreachable!();
        };

        assert!(raised.aabeckmmeac);
    }

    #[test]
    fn a_delete_answers_only_the_ids_multi_deleted() {
        let mut harness = Harness::new();
        harness.ready(vec![mail(1), unread_with_items(2), mail(3)]);
        let ctx = harness.ctx(5);
        let req = DelMailReq {
            mail_id_list: vec![1, 2, 3],
            ..DelMailReq::default()
        };

        harness.run(|world, _| on_del_mail(world, &ctx, req));
        let [update] = &harness.pushed().updates[..] else {
            panic!("one update expected");
        };

        assert_eq!(update.op, MailOp::Delete);
        assert_eq!(update.ctx.map(|ctx| ctx.client_seq), Some(ctx.client_seq));

        let updated = Updated { ids: vec![1, 3], mails: Vec::new() };
        let sent = harness.run(|world, player| {
            reply::on_mails_updated(world, player, MailOp::Delete, Some(ctx), Ok(updated));
        });

        let change = sent.iter().find_map(|sent| match &sent.packet {
            Packet::MailChangeNotify(change) => Some(change),
            _ => None,
        });

        assert_eq!(change.unwrap().del_mail_id_list, [1, 3]);
        let rsp = sent.last().unwrap();
        let Packet::DelMailRsp(rsp_body) = &rsp.packet else {
            panic!("DelMailRsp last expected, got {sent:?}");
        };

        assert_eq!(rsp_body.mail_id_list, [1, 3]);
        assert_eq!(rsp.client_seq, Some(ctx.client_seq));
        let cache = harness.world.get::<MailboxCache>(harness.player).unwrap();
        assert!(cache.get(1).is_none() && cache.get(2).is_some() && cache.get(3).is_none());
    }

    #[test]
    fn claiming_an_expired_mail_fails_with_mail_expired() {
        let mut harness = Harness::new();
        harness.ready(vec![expired(unread_with_items(1)), mail(2)]);

        assert_eq!(
            claim_refused(&claim(&mut harness, &[1])),
            Retcode::MAIL_EXPIRED.0
        );
        assert_eq!(
            claim_refused(&claim(&mut harness, &[1, 2])),
            Retcode::MAIL_ITEM_NOT_GET.0
        );
        assert!(harness.pushed().claims.is_empty());
    }

    #[test]
    fn claiming_a_mail_already_in_flight_is_refused() {
        let mut harness = Harness::new();
        harness.ready(vec![unread_with_items(1)]);

        assert!(claim(&mut harness, &[1]).is_empty());
        let [first] = &harness.pushed().claims[..] else {
            panic!("one claim expected");
        };

        assert_eq!(first.ids, [1]);

        let again = claim(&mut harness, &[1]);
        assert_eq!(claim_refused(&again), Retcode::MAIL_ITEM_NOT_GET.0);
        assert!(harness.pushed().claims.is_empty());
    }

    #[test]
    fn a_claim_that_does_not_fit_the_bag_claims_nothing() {
        let mut harness = Harness::new();
        let too_many = with_items(mail(1), &[(ORE.0, 6)]);
        harness.ready(vec![too_many.clone(), with_items(mail(2), &[(ORE.0, 6)])]);

        let sent = claim(&mut harness, &[1, 2]);
        let [
            Packet::CheckAddItemExceedLimitNotify(notify),
            Packet::GetMailItemRsp(rsp),
        ] = packets(&sent)[..]
        else {
            panic!("the exceed notice, then the response, expected, got {sent:?}");
        };

        assert_eq!(notify.exceeded_item_list, [ORE.0]);
        assert_eq!(notify.reason, ActionReasonType::MAIL_ATTACHMENT.0 as u32);
        assert!(!notify.is_drop);
        assert_eq!(rsp.retcode, Retcode::ITEM_EXCEED_LIMIT.0);
        assert!(rsp.mail_id_list.is_empty() && rsp.item_list.is_empty());
        assert!(harness.pushed().claims.is_empty());

        assert!(claim(&mut harness, &[1]).is_empty());
        assert_eq!(harness.pushed().claims[0].ids, [1]);
    }

    #[test]
    fn a_claim_checks_each_limit_type_then_the_whole_claim_unlimited() {
        let mut cache = MailboxCache::default();
        cache.merge([
            ore_mail(1, 2, CAPPED),
            ore_mail(2, 3, ItemLimitType::NONE),
            ore_mail(3, 1, CAPPED),
        ]);
        let mut checked = Vec::new();
        let mut fits = |items: &[ItemCount], limit| {
            let counts: Vec<u32> = items.iter().map(|line| line.count).collect();
            checked.push((limit, counts));

            Ok(())
        };

        let ids = check_claim(&cache, &[3, 2, 1], NOW, &mut fits);

        assert_eq!(ids, Ok(vec![1, 2, 3]));
        let expected = [
            (ItemLimitType::NONE, vec![3]),
            (CAPPED, vec![3]),
            (ItemLimitType::UNLIMITED, vec![6]),
        ];
        assert_eq!(checked, expected);
    }

    #[test]
    fn two_capped_mails_claimed_together_are_checked_as_their_sum() {
        let mut harness = Harness::new();
        harness.ready_cached(vec![ore_mail(1, 2, CAPPED), ore_mail(3, 1, CAPPED)]);

        let refused = claim(&mut harness, &[1, 3]);

        assert_eq!(claim_refused(&refused), OUTPUT_LIMIT.0);
        assert!(harness.pushed().claims.is_empty());
    }

    #[test]
    fn a_claim_counts_the_items_of_a_claim_still_in_flight() {
        let mut harness = Harness::new();
        harness.ready_cached(vec![
            ore_mail(1, 2, CAPPED),
            ore_mail(2, 1, CAPPED),
            ore_mail(3, 9, ItemLimitType::NONE),
        ]);
        assert!(claim(&mut harness, &[1]).is_empty());
        assert_eq!(harness.pushed().claims[0].ids, [1]);

        let capped = claim(&mut harness, &[2]);
        let bag = claim(&mut harness, &[3]);

        assert_eq!(claim_refused(&capped), OUTPUT_LIMIT.0);
        let [
            Packet::CheckAddItemExceedLimitNotify(_),
            Packet::GetMailItemRsp(rsp),
        ] = packets(&bag)[..]
        else {
            panic!("the exceed notice, then the response, expected, got {bag:?}");
        };

        assert_eq!(rsp.retcode, Retcode::ITEM_EXCEED_LIMIT.0);
        assert!(harness.pushed().claims.is_empty());
    }

    #[test]
    fn the_first_refused_check_answers_its_retcode() {
        let mut cache = MailboxCache::default();
        cache.merge([ore_mail(1, 2, CAPPED), ore_mail(2, 3, ItemLimitType::NONE)]);
        let mut checked = Vec::new();
        let mut fits = |_: &[ItemCount], limit| {
            checked.push(limit);
            match limit {
                CAPPED => Err(OUTPUT_LIMIT),
                _ => Ok(()),
            }
        };

        let refused = check_claim(&cache, &[1, 2], NOW, &mut fits);

        assert_eq!(refused, Err(OUTPUT_LIMIT));
        assert_eq!(checked, [ItemLimitType::NONE, CAPPED]);
    }

    #[test]
    fn an_attachment_past_its_output_cap_is_refused_and_an_uncapped_one_claimed() {
        let mut harness = Harness::new();
        harness.ready_cached(vec![
            ore_mail(1, 3, CAPPED),
            ore_mail(2, 3, ItemLimitType::NONE),
        ]);

        let refused = claim(&mut harness, &[1]);

        assert_eq!(claim_refused(&refused), OUTPUT_LIMIT.0);
        assert!(harness.pushed().claims.is_empty());
        assert!(claim(&mut harness, &[2]).is_empty());
        assert_eq!(harness.pushed().claims[0].ids, [2]);
    }

    #[test]
    fn a_claim_reply_sends_change_then_badge_then_response() {
        let mut harness = Harness::new();
        harness.ready(vec![unread_with_items(1), unread_with_items(2)]);
        claim(&mut harness, &[1]);
        let ctx = harness.pushed().claims[0].ctx;

        let mut claimed = unread_with_items(1);
        claimed.is_attachment_got = true;
        claimed.is_read = true;
        let attachment = open_shen_player_core::intent::MailAttachment {
            item: ORE,
            count: 2,
            level: 0,
            promote_level: 0,
        };

        let reply = Claimed {
            mails: vec![claimed.into()],
            items: vec![attachment],
        };

        let sent = harness.run(|world, player| {
            reply::on_mails_claimed(world, player, &[1], ctx, Ok(reply));
        });

        assert!(harness.pushed().claimed.is_empty());
        assert_eq!(
            kinds(&sent),
            [
                MailChangeNotify::KIND,
                ClientNewMailNotify::KIND,
                GetMailItemRsp::KIND
            ]
        );
        let Packet::ClientNewMailNotify(badge) = &sent[1].packet else {
            unreachable!();
        };

        assert_eq!((badge.not_got_attachment_num, badge.not_read_num), (1, 1));
        let Packet::GetMailItemRsp(rsp) = &sent[2].packet else {
            unreachable!();
        };

        assert_eq!(rsp.mail_id_list, [1]);
        let item = &rsp.item_list[0];
        assert_eq!((item.item_id, item.item_num), (ORE.0, 2));
        assert_eq!(sent[2].client_seq, Some(ctx.client_seq));
        let cache = harness.world.get::<MailboxCache>(harness.player).unwrap();
        assert!(cache.claiming.is_empty());
    }

    #[test]
    fn a_listened_claim_reply_raises_mail_claimed() {
        let mut harness = Harness::new();
        harness.ready(vec![unread_with_items(1)]);
        claim(&mut harness, &[1]);
        let ctx = harness.pushed().claims[0].ctx;
        let listened = [std::any::TypeId::of::<MailClaimed>()];
        harness
            .world
            .insert_resource(PluginListeners::new([], listened));
        let attachment = open_shen_player_core::intent::MailAttachment {
            item: ORE,
            count: 2,
            level: 0,
            promote_level: 0,
        };
        let reply = Claimed {
            mails: vec![unread_with_items(1).into()],
            items: vec![attachment],
        };

        harness.run(|world, player| {
            reply::on_mails_claimed(world, player, &[1], ctx, Ok(reply));
        });

        let claimed = MailClaimed {
            uid: ctx.uid,
            mail_ids: vec![1],
            items: vec![ItemCount { item: ORE, count: 2 }],
        };
        assert_eq!(harness.pushed().claimed, [claimed]);
    }

    #[test]
    fn an_empty_claim_reply_answers_mail_item_not_get_and_frees_the_mail() {
        let mut harness = Harness::new();
        harness.ready(vec![unread_with_items(1)]);
        claim(&mut harness, &[1]);
        let ctx = harness.pushed().claims[0].ctx;

        let sent = harness.run(|world, player| {
            reply::on_mails_claimed(world, player, &[1], ctx, Ok(Claimed::default()));
        });

        assert_eq!(claim_refused(&sent), Retcode::MAIL_ITEM_NOT_GET.0);
        assert!(claim(&mut harness, &[1]).is_empty());
    }

    #[test]
    fn a_new_mail_push_reaches_the_open_mailbox_and_the_badge() {
        let mut harness = Harness::new();
        harness.ready(vec![mail(1)]);

        let sent = harness.run(|world, player| {
            reply::on_new_mail(world, player, vec![unread_with_items(2).into()], Vec::new());
        });

        assert_eq!(
            kinds(&sent),
            [MailChangeNotify::KIND, ClientNewMailNotify::KIND]
        );
        let cache = harness.world.get::<MailboxCache>(harness.player).unwrap();
        assert_eq!(cache.counts(NOW), (1, 2));
    }

    #[test]
    fn a_global_mail_refetches_every_mailbox_in_the_world() {
        let mut harness = Harness::new();
        harness.ready(vec![mail(1)]);

        harness.run(|world, _| reply::on_global_mail(world));

        assert_eq!(harness.pushed().fetches.len(), 1);
    }

    #[test]
    fn a_global_mail_reaches_an_open_mailbox_as_a_change_then_the_badge() {
        let mut harness = Harness::new();
        harness.ready(vec![mail(1)]);
        harness.run(|world, _| reply::on_global_mail(world));
        harness.pushed();

        let generation = harness.generation();
        let mails = cached(vec![mail(1), unread_with_items(2)]);
        let sent = harness.run(|world, player| {
            reply::on_mailbox_fetched(world, player, generation, Ok(mails));
        });

        assert_eq!(
            kinds(&sent),
            [MailChangeNotify::KIND, ClientNewMailNotify::KIND]
        );
        let Packet::MailChangeNotify(change) = &sent[0].packet else {
            panic!("{sent:?}");
        };

        let ids: Vec<u32> = change.mail_list.iter().map(|mail| mail.mail_id).collect();
        assert_eq!(ids, [2]);
    }

    #[test]
    fn a_revoked_global_mail_leaves_an_open_mailbox_as_a_delete_then_the_cleared_badge() {
        let mut harness = Harness::new();
        harness.ready(vec![unread_with_items(2)]);
        harness.run(|world, _| reply::on_global_mail(world));
        harness.pushed();

        let generation = harness.generation();
        let sent = harness.run(|world, player| {
            reply::on_mailbox_fetched(world, player, generation, Ok(Vec::new()));
        });

        let [
            Packet::MailChangeNotify(change),
            Packet::ClientNewMailNotify(badge),
        ] = packets(&sent)[..]
        else {
            panic!("a change then the badge expected, got {sent:?}");
        };

        assert!(change.mail_list.is_empty());
        assert_eq!(change.del_mail_id_list, [2]);
        assert_eq!((badge.not_got_attachment_num, badge.not_read_num), (0, 0));
        assert!(!badge.aabeckmmeac);
    }

    #[test]
    fn an_expired_mail_a_refetch_drops_leaves_as_a_delete_with_no_badge() {
        let mut harness = Harness::new();
        harness.ready(vec![expired(mail(2))]);
        harness.run(|world, _| reply::on_global_mail(world));
        harness.pushed();

        let generation = harness.generation();
        let sent = harness.run(|world, player| {
            reply::on_mailbox_fetched(world, player, generation, Ok(Vec::new()));
        });

        assert_eq!(kinds(&sent), [MailChangeNotify::KIND]);
    }

    #[test]
    fn a_pushed_drop_leaves_an_open_mailbox_as_a_delete_then_the_badge() {
        let mut harness = Harness::new();
        harness.ready(vec![mail(1), unread_with_items(2)]);

        let sent = harness.run(|world, player| {
            reply::on_new_mail(world, player, Vec::new(), vec![2]);
        });

        let [
            Packet::MailChangeNotify(change),
            Packet::ClientNewMailNotify(badge),
        ] = packets(&sent)[..]
        else {
            panic!("a change then the badge expected, got {sent:?}");
        };

        assert!(change.mail_list.is_empty());
        assert_eq!(change.del_mail_id_list, [2]);
        assert_eq!((badge.not_got_attachment_num, badge.not_read_num), (0, 1));
        let cache = harness.world.get::<MailboxCache>(harness.player).unwrap();
        assert!(cache.get(2).is_none());
    }

    #[test]
    fn an_older_fetch_answering_last_is_dropped() {
        let mut harness = Harness::new();
        let older = harness.pushed().fetches.remove(0).generation;
        harness.run(reply::refetch);
        let newer = harness.pushed().fetches.remove(0).generation;
        assert_ne!(older, newer);

        harness.run(|world, player| {
            reply::on_mailbox_fetched(world, player, newer, Ok(cached(vec![mail(1), mail(2)])));
        });

        let sent = harness.run(|world, player| {
            reply::on_mailbox_fetched(world, player, older, Ok(cached(vec![mail(1)])));
        });

        assert!(sent.is_empty());
        let cache = harness.world.get::<MailboxCache>(harness.player).unwrap();
        assert!(cache.get(2).is_some());
    }

    #[test]
    fn a_new_mail_while_a_fetch_is_in_flight_fetches_again() {
        let mut harness = Harness::new();
        harness.pushed();

        harness.run(|world, player| {
            reply::on_new_mail(world, player, vec![mail(2).into()], Vec::new())
        });

        let [fetch] = &harness.pushed().fetches[..] else {
            panic!("one fetch expected");
        };

        assert_eq!(fetch.generation, harness.generation());
    }

    #[test]
    fn a_mailbox_request_past_eight_waiting_is_refused_at_once() {
        let mut harness = Harness::new();
        let ctx = harness.ctx(5);
        for _ in 0..8 {
            harness.run(|world, _| on_get_all_mail(world, &ctx, GetAllMailReq::default()));
        }

        let sent = harness.run(|world, _| on_get_all_mail(world, &ctx, GetAllMailReq::default()));

        let [Packet::GetAllMailRsp(rsp)] = packets(&sent)[..] else {
            panic!("one GetAllMailRsp expected, got {sent:?}");
        };

        assert_eq!(rsp.retcode, Retcode::SVR_ERROR.0);
        let cache = harness.world.get::<MailboxCache>(harness.player).unwrap();
        assert_eq!(cache.waiting.len(), 8);
    }
}
