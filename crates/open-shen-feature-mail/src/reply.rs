//! Multi's answers, as the game hands them back on the world task.

use open_shen_ecs::prelude::*;
use open_shen_player_core::intent::MailAttachment;
use open_shen_proto::Command;
use open_shen_proto::game::{
    ClientNewMailNotify, DelMailRsp, EquipParam, GetAllMailResultNotify, GetAllMailRsp,
    GetMailItemRsp, MailChangeNotify, MailData,
};
use open_shen_types::{ItemCount, Retcode, Uid};
use tracing::debug;

use crate::cache::{CacheState, CachedMail, Collected, MailboxCache, Waiting, pages};
use crate::intent::{FetchMailbox, MailOp};

/// Mails per page, a stand-in for the server's own batch limit.
const PAGE_SIZE: usize = 100;

/// Multi's answer to an update: the ids it changed or deleted, and the changed mails as stored.
#[derive(Clone, Debug, Default)]
pub struct Updated {
    pub ids: Vec<u32>,
    pub mails: Vec<CachedMail>,
}

/// A claim multi granted, raised only while a server plugin listens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailClaimed {
    pub uid: Uid,
    pub mail_ids: Vec<u32>,
    pub items: Vec<ItemCount>,
}

impl Event for MailClaimed {}

#[derive(Clone, Debug, Default)]
pub struct Claimed {
    pub mails: Vec<CachedMail>,
    pub items: Vec<MailAttachment>,
}

/// Gives the player an empty runtime-only mailbox cache and fetches it.
pub(crate) fn on_spawned(world: &mut World, player: Entity) {
    world.entity_mut(player).insert(MailboxCache::default());
    fetch(world, player);
}

/// Replaces the cache, sends what it added or dropped, and answers the waiting requests.
///
/// Global mail sends and revokes arrive as added or dropped mails.
pub fn on_mailbox_fetched(
    world: &mut World,
    player: Entity,
    generation: u32,
    result: Result<Vec<CachedMail>, Retcode>,
) {
    let before = counts(world, player);
    let mut cache = cache_mut(world, player);
    if generation != cache.fetch_gen {
        return debug!(
            "mailbox fetch {generation} dropped, fetch {} is newer",
            cache.fetch_gen
        );
    }

    let waiting = std::mem::take(&mut cache.waiting);
    let (ready, (added, dropped)) = match result {
        Ok(mails) => {
            let changed = cache.replace(mails);
            cache.state = CacheState::Ready;
            (true, changed)
        }
        Err(retcode) => {
            cache.state = CacheState::Failed;
            debug!("mailbox fetch failed with retcode {}", retcode.0);
            (false, (Vec::new(), Vec::new()))
        }
    };

    // The 7.2 client lists a mail only once a `MailChangeNotify` or a full list carries it.
    if !added.is_empty() || !dropped.is_empty() {
        let change = MailChangeNotify {
            mail_list: client_mails(added),
            del_mail_id_list: dropped,
            ..MailChangeNotify::default()
        };
        send_to(world, player, change);
    }

    for request in waiting {
        answer(world, player, request, ready);
    }

    // A zero badge goes out only when the count changed: the 7.2 red dot clears on it.
    let badge = badge(world, player);
    let counts = (badge.not_got_attachment_num, badge.not_read_num);
    if ready && (counts != (0, 0) || counts != before) {
        send_to(world, player, badge);
    }
}

pub fn on_mails_updated(
    world: &mut World,
    player: Entity,
    op: MailOp,
    ctx: Option<HandlerCtx>,
    result: Result<Updated, Retcode>,
) {
    let updated = match result {
        Ok(updated) => updated,
        Err(retcode) => {
            debug!("mail update {op:?} failed with retcode {}", retcode.0);
            if let Some(ctx) = ctx.filter(|_| op == MailOp::Delete) {
                let rsp = DelMailRsp { retcode: retcode.0, ..DelMailRsp::default() };
                world.resource_mut::<Outbox>().respond(&ctx, rsp);
            }

            return;
        }
    };

    let before = counts(world, player);
    let mut cache = cache_mut(world, player);
    let change = if op == MailOp::Delete {
        cache.remove(&updated.ids);
        MailChangeNotify {
            del_mail_id_list: updated.ids.clone(),
            ..MailChangeNotify::default()
        }
    } else {
        cache.merge(updated.mails.iter().cloned());
        MailChangeNotify {
            mail_list: client_mails(updated.mails),
            ..MailChangeNotify::default()
        }
    };

    refetch_if_loading(world, player);

    if !updated.ids.is_empty() {
        send_to(world, player, change);
    }

    if counts(world, player) != before {
        let badge = badge(world, player);
        send_to(world, player, badge);
    }

    if let Some(ctx) = ctx.filter(|_| op == MailOp::Delete) {
        let rsp = DelMailRsp { mail_id_list: updated.ids, ..DelMailRsp::default() };
        world.resource_mut::<Outbox>().respond(&ctx, rsp);
    }
}

/// `ids` are the ones the claim asked for, so they leave `claiming` whatever multi answered.
pub fn on_mails_claimed(
    world: &mut World,
    player: Entity,
    ids: &[u32],
    ctx: HandlerCtx,
    result: Result<Claimed, Retcode>,
) {
    let mut cache = cache_mut(world, player);
    for id in ids {
        cache.claiming.remove(id);
    }

    // Multi answers an empty claim when another claim or an expiry got there first.
    let claimed = match result {
        Ok(claimed) if !claimed.mails.is_empty() => claimed,
        Ok(_) => return refuse(world, &ctx, Retcode::MAIL_ITEM_NOT_GET),
        Err(retcode) => return refuse(world, &ctx, retcode),
    };

    let mail_id_list = claimed.mails.iter().map(|mail| mail.data.mail_id).collect();
    cache.merge(claimed.mails.iter().cloned());
    refetch_if_loading(world, player);

    let change = MailChangeNotify {
        mail_list: client_mails(claimed.mails),
        ..MailChangeNotify::default()
    };

    send_to(world, player, change);
    let badge = badge(world, player);
    send_to(world, player, badge);

    let rsp = GetMailItemRsp {
        mail_id_list,
        item_list: claimed.items.iter().map(equip_param).collect(),
        ..GetMailItemRsp::default()
    };

    let mail_ids = rsp.mail_id_list.clone();
    world.resource_mut::<Outbox>().respond(&ctx, rsp);
    emit_listened(world, || MailClaimed {
        uid: ctx.uid,
        mail_ids,
        items: claimed
            .items
            .iter()
            .map(|line| ItemCount { item: line.item, count: line.count })
            .collect(),
    });
}

/// `NewMailNotify`: mails multi added or settled for this player, and revoked copies it dropped.
pub fn on_new_mail(world: &mut World, player: Entity, mails: Vec<CachedMail>, dropped: Vec<u32>) {
    let mut cache = cache_mut(world, player);
    cache.merge(mails.iter().cloned());
    cache.remove(&dropped);
    refetch_if_loading(world, player);

    let change = MailChangeNotify {
        mail_list: client_mails(mails),
        del_mail_id_list: dropped,
        ..MailChangeNotify::default()
    };

    send_to(world, player, change);
    let badge = badge(world, player);
    send_to(world, player, badge);
}

/// `GlobalMailNotify`: multi applies a global send or revoke on the next list, so all refetch.
pub fn on_global_mail(world: &mut World) {
    let mut cached = world.query_filtered::<Entity, With<MailboxCache>>();
    let players: Vec<Entity> = cached.iter(world).collect();

    for player in players {
        refetch(world, player);
    }
}

/// Refetches even with a fetch in flight, since that one may predate the mail that just landed.
pub fn refetch(world: &mut World, player: Entity) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };

    let mut cache = cache_mut(world, player);
    cache.state = CacheState::Loading;
    cache.fetch_gen = cache.fetch_gen.wrapping_add(1);
    let generation = cache.fetch_gen;

    request(world, FetchMailbox { uid, generation });
}

/// The fetch in flight may have been read before this change, so a newer one replaces it.
fn refetch_if_loading(world: &mut World, player: Entity) {
    if cache_mut(world, player).state == CacheState::Loading {
        refetch(world, player);
    }
}

/// Asks multi for the mailbox unless a fetch is already in flight.
pub(crate) fn fetch(world: &mut World, player: Entity) {
    if cache_mut(world, player).state != CacheState::Loading {
        refetch(world, player);
    }
}

/// Answers `request` from the cache, or with `SVR_ERROR` when the fetch failed.
pub(crate) fn answer(world: &mut World, player: Entity, request: Waiting, ready: bool) {
    let retcode = if ready {
        Retcode::SUCC
    } else {
        Retcode::SVR_ERROR
    };

    match request {
        Waiting::AllMailReq(ctx, collected) => {
            let mail_list = if ready {
                listed(world, player, collected)
            } else {
                Vec::new()
            };

            let rsp = GetAllMailRsp {
                mail_list,
                is_collected: collected.flag(),
                retcode: retcode.0,
                ..GetAllMailRsp::default()
            };

            world.resource_mut::<Outbox>().respond(&ctx, rsp);
        }
        Waiting::AllMailNotify(collected) => {
            let mails = if ready {
                listed(world, player, collected)
            } else {
                Vec::new()
            };

            let mut cache = cache_mut(world, player);
            let transaction = cache.next_transaction.to_string();
            cache.next_transaction = cache.next_transaction.wrapping_add(1);

            let total_page_count = pages(&mails, PAGE_SIZE).count();
            let notifies: Vec<GetAllMailResultNotify> = pages(&mails, PAGE_SIZE)
                .zip(1..)
                .map(|(page, page_index)| GetAllMailResultNotify {
                    mail_list: page.to_vec(),
                    transaction: transaction.clone(),
                    total_page_count: u32::try_from(total_page_count).unwrap_or(u32::MAX),
                    is_collected: collected.flag(),
                    retcode: retcode.0,
                    page_index,
                    ..GetAllMailResultNotify::default()
                })
                .collect();

            for notify in notifies {
                send_to(world, player, notify);
            }
        }
    }
}

pub(crate) fn cache_mut(world: &mut World, player: Entity) -> Mut<'_, MailboxCache> {
    if world.get::<MailboxCache>(player).is_none() {
        world.entity_mut(player).insert(MailboxCache::default());
    }
    world
        .get_mut::<MailboxCache>(player)
        .expect("inserted above")
}

fn client_mails(mails: Vec<CachedMail>) -> Vec<MailData> {
    mails.into_iter().map(|mail| mail.data).collect()
}

fn listed(world: &World, player: Entity, collected: Collected) -> Vec<MailData> {
    let now = world.resource::<WallClock>().now();
    let Some(cache) = world.get::<MailboxCache>(player) else {
        return Vec::new();
    };

    cache.list(collected, now).into_iter().cloned().collect()
}

fn counts(world: &World, player: Entity) -> (u32, u32) {
    let now = world.resource::<WallClock>().now();
    world
        .get::<MailboxCache>(player)
        .map_or((0, 0), |cache| cache.counts(now))
}

fn badge(world: &World, player: Entity) -> ClientNewMailNotify {
    let (not_got_attachment_num, not_read_num) = counts(world, player);
    ClientNewMailNotify {
        not_got_attachment_num,
        not_read_num,
        // The 7.2 client draws its mailbox red dot from this flag alone.
        aabeckmmeac: not_got_attachment_num != 0 || not_read_num != 0,
        ..ClientNewMailNotify::default()
    }
}

/// Answers a `GetMailItemReq` with `retcode` and nothing claimed.
pub(crate) fn refuse(world: &mut World, ctx: &HandlerCtx, retcode: Retcode) {
    let rsp = GetMailItemRsp { retcode: retcode.0, ..GetMailItemRsp::default() };
    world.resource_mut::<Outbox>().respond(ctx, rsp);
}

fn send_to<M: Command>(world: &mut World, player: Entity, message: M) {
    let Some(&PlayerUid(uid)) = world.get::<PlayerUid>(player) else {
        return;
    };
    send(world, Recipient::Player(uid), message);
}

fn equip_param(item: &MailAttachment) -> EquipParam {
    EquipParam {
        item_id: item.item.0,
        item_num: item.count,
        item_level: item.level,
        promote_level: item.promote_level,
        ..EquipParam::default()
    }
}
