//! The item rename audit, its cooldown and the resets, official 3.4's operator flow.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::ActionReasonType;
use open_shen_resources::{AvatarRenameRow, ConstValues};
use open_shen_types::{AvatarId, ItemCount, ItemId, ItemLimitType, UnixMillis};
use tracing::{debug, warn};

use super::rename::{AvatarRenames, RenameAudit, notify_renames};
use crate::basic::audit::{AuditOutcome, AuditRules};
use crate::intent::{
    MailAttachment, MailContent, MailImportance, OutgoingMail, SendKeyedMail, SendMail,
    SubmitRenameAudit,
};
use crate::item::{ActionReason, grant_or_mail};

const AUTO_FAIL_HOUR: &str = "CONST_VALUE_AVATAR_RENAME_AUTO_FAIL_HOUR";
const COOL_DOWN: &str = "CONST_VALUE_AVATAR_RENAME_COOL_DOWM";
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);
const AUDIT_FAILED_REASON: ActionReason = ActionReason::limited(
    ActionReasonType::AVATAR_RENAME_AUDIT_FAILED,
    ItemLimitType::AVATAR_RENAME,
);
const IP_RESET_REASON: ActionReason = ActionReason::limited(
    ActionReasonType::AVATAR_RENAME_RESET,
    ItemLimitType::AVATAR_RENAME,
);
const RESET_REASON: ActionReason = ActionReason::new(ActionReasonType::AVATAR_RENAME_RESET);

/// Player entity: official `avatar_rename_during_last_time_count_` and its two times.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct RenameCooldown {
    pub(crate) count: u32,
    pub(crate) window_end: UnixMillis,
    pub(crate) next_rename: UnixMillis,
}

/// Official `ResetAvatarRenameReason`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResetReason {
    None,
    IpBlackList,
    QuestAudit,
    Active,
}

/// What `reset` did; anything but `Cleared` sent nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResetOutcome {
    Cleared,
    NoName,
    UnknownAvatar,
}

/// `CONST_VALUE_AVATAR_RENAME_COOL_DOWM`; the slot order is an agent pick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CooldownRule {
    interval: Duration,
    window: Duration,
    limit: u32,
    punish: Duration,
}

impl CooldownRule {
    fn from_consts(consts: &ConstValues) -> Option<Self> {
        let minutes = |slot| {
            let count = consts.u32_at(COOL_DOWN, slot)?;
            Some(MINUTE.saturating_mul(count))
        };

        Some(Self {
            interval: minutes(0)?,
            window: minutes(1)?,
            limit: consts.u32_at(COOL_DOWN, 2)?,
            punish: minutes(3)?,
        })
    }
}

fn row(world: &World, rename_id: u32) -> Option<&AvatarRenameRow> {
    world
        .resource::<GameData>()
        .0
        .avatar()
        .renames
        .get(rename_id)
}

/// Official `findAvatarRenameExcelConfigByAvatarId`.
fn row_of_avatar(world: &World, avatar: AvatarId) -> Option<&AvatarRenameRow> {
    let tables = world.resource::<GameData>().0.avatar();
    tables
        .renames
        .iter()
        .find(|row| row.related_avatar_id == avatar)
}

/// Official `submit + 3600 * hours`, so a missing or 0 const fails at the next login.
fn auto_fail_after(world: &World) -> Duration {
    let consts = &world.resource::<GameData>().0.item().const_values;
    let hours = consts.u32(AUTO_FAIL_HOUR).unwrap_or(0);
    HOUR.saturating_mul(hours)
}

/// Official `isItemAvatarRenameAuditClosed`, open only for a row with its fail mail seeded.
pub(super) fn is_open(world: &World, rename_id: u32) -> bool {
    world.resource::<AuditRules>().enabled
        && row(world, rename_id).is_some_and(|row| row.audit_fail_mail_id != 0)
}

/// The next rename's time while it is still ahead of `now`.
pub(super) fn cooling_until(world: &World, player: Entity, now: UnixMillis) -> Option<UnixMillis> {
    let next_rename = world.get::<RenameCooldown>(player)?.next_rename;
    (next_rename > now).then_some(next_rename)
}

/// Official `setCurAuditAvatarName`, the audit callout, then `updateAvatarRenameCoolDown`.
pub(super) fn park(
    world: &mut World,
    player: Entity,
    rename_id: u32,
    avatar: AvatarId,
    name: String,
    now: UnixMillis,
) {
    let audit = RenameAudit {
        name: name.clone(),
        submitted: now,
    };
    let mut player_entity = world.entity_mut(player);
    let mut renames = player_entity
        .entry::<AvatarRenames>()
        .or_default()
        .into_mut();
    renames.0.entry(avatar).or_default().audit = Some(audit);

    let auto_fail_at = now.saturating_add(auto_fail_after(world));
    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        let callout = SubmitRenameAudit {
            uid,
            rename_id,
            avatar,
            name,
            auto_fail_at,
        };
        request(world, callout);
    }

    let consts = &world.resource::<GameData>().0.item().const_values;
    let Some(rule) = CooldownRule::from_consts(consts) else {
        debug!("no {COOL_DOWN}, so the rename of {avatar:?} starts no cooldown");
        return;
    };
    let mut player_entity = world.entity_mut(player);
    let cooldown = player_entity
        .entry::<RenameCooldown>()
        .or_default()
        .into_mut();
    update_cooldown(cooldown.into_inner(), rule, now);
}

fn update_cooldown(cooldown: &mut RenameCooldown, rule: CooldownRule, now: UnixMillis) {
    if cooldown.count == 0 {
        cooldown.window_end = now.saturating_add(rule.window);
    }
    if now >= cooldown.window_end {
        cooldown.count = 1;
        cooldown.window_end = now.saturating_add(rule.window);
    } else {
        cooldown.count += 1;
    }

    if cooldown.count < rule.limit {
        cooldown.next_rename = now.saturating_add(rule.interval);
    } else {
        cooldown.next_rename = now.saturating_add(rule.punish);
        cooldown.count = 0;
    }
}

/// Official `handleAvatarRenameAuditResult` for the row's avatar; `None` for an unknown row.
pub fn on_audit_result(
    world: &mut World,
    player: Entity,
    rename_id: u32,
    name: &str,
    pass: bool,
) -> Option<AuditOutcome> {
    let row = row(world, rename_id)?;
    let (avatar, item, fail_mail) = (
        row.related_avatar_id,
        row.rename_item_id,
        row.audit_fail_mail_id,
    );

    let audit = match settle_audit(world, player, avatar, name, pass) {
        Ok(audit) => audit,
        Err(outcome) => return Some(outcome),
    };
    if pass {
        notify_renames(world, player);
        return Some(AuditOutcome::Applied);
    }

    if fail_mail == 0 {
        warn!("rename {rename_id} failed with no fail mail id (server data), item to the bag");
        let line = ItemCount { item, count: 1 };
        grant_or_mail(world, player, &[line], AUDIT_FAILED_REASON);
    } else if let Some(to) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        let mail = SendKeyedMail {
            to,
            mail: template_mail(fail_mail, Some(item), AUDIT_FAILED_REASON),
            key: fail_mail_key(rename_id, audit.submitted),
        };
        request(world, mail);
    }

    Some(AuditOutcome::Rejected)
}

/// Takes the waiting audit; a pass makes its name the shown one, a fail keeps the old one.
fn settle_audit(
    world: &mut World,
    player: Entity,
    avatar: AvatarId,
    name: &str,
    pass: bool,
) -> Result<RenameAudit, AuditOutcome> {
    let Some(mut renames) = world.get_mut::<AvatarRenames>(player) else {
        return Err(AuditOutcome::NotWaiting);
    };
    let Some(rename) = renames.0.get_mut(&avatar) else {
        return Err(AuditOutcome::NotWaiting);
    };
    let Some(audit) = rename.audit.take_if(|audit| audit.name == name) else {
        return Err(match rename.audit {
            Some(_) => AuditOutcome::Mismatch,
            None => AuditOutcome::NotWaiting,
        });
    };

    if pass {
        rename.name.clone_from(&audit.name);
    }

    Ok(audit)
}

/// One per parked audit: a verdict replayed on the restored audit after a crash mails once.
fn fail_mail_key(rename_id: u32, submitted: UnixMillis) -> u64 {
    (u64::from(rename_id) << 48 ^ submitted.0).max(1)
}

/// Official `onLoginOfflineMsgDone`'s auto fail, then its inappropriate name resets.
pub(super) fn on_login(world: &mut World, player: Entity) {
    let now = world.resource::<WallClock>().now();
    auto_fail(world, player, now);
    reset_inappropriate(world, player);
}

/// Official `checkAndAutoFailAvatarRenameAudit`, switch or not, so no parked rename is stuck.
fn auto_fail(world: &mut World, player: Entity, now: UnixMillis) {
    let wait = auto_fail_after(world);
    let Some(renames) = world.get::<AvatarRenames>(player) else {
        return;
    };

    let mut expired = Vec::new();
    for (avatar, rename) in &renames.0 {
        let Some(audit) = &rename.audit else {
            continue;
        };
        if now >= audit.submitted.saturating_add(wait) {
            expired.push((*avatar, audit.name.clone()));
        }
    }
    for (avatar, name) in expired {
        let Some(rename_id) = row_of_avatar(world, avatar).map(|row| row.id) else {
            continue;
        };
        let outcome = on_audit_result(world, player, rename_id, &name, false);
        debug!("rename audit of {avatar:?} auto failed: {outcome:?}");
    }
}

/// Official `checkAndAutoResetAllIPBlackListAvatarName`, skipping a row that can't mail the item.
fn reset_inappropriate(world: &mut World, player: Entity) {
    let Some(renames) = world.get::<AvatarRenames>(player) else {
        return;
    };
    let tables = world.resource::<GameData>().0.avatar();

    let mut listed = Vec::new();
    for (avatar, rename) in &renames.0 {
        let Some(row) = row_of_avatar(world, *avatar) else {
            continue;
        };
        if row.ip_reset_mail_id == 0 {
            continue;
        }
        if !rename.name.is_empty() && tables.is_inappropriate_name(row.id, &rename.name) {
            listed.push(*avatar);
        }
    }
    for avatar in listed {
        let outcome = reset(world, player, avatar, ResetReason::IpBlackList);
        debug!("inappropriate name of {avatar:?} reset: {outcome:?}");
    }
}

/// Official `resetAvatarRename`: clears a set name and notifies, then the reason's mail.
pub fn reset(
    world: &mut World,
    player: Entity,
    avatar: AvatarId,
    reason: ResetReason,
) -> ResetOutcome {
    let Some(row) = row_of_avatar(world, avatar) else {
        debug!("rename reset of {avatar:?}, which no rename row names, ignored");
        return ResetOutcome::UnknownAvatar;
    };
    let (item, reset_mail, ip_reset_mail) =
        (row.rename_item_id, row.reset_mail_id, row.ip_reset_mail_id);
    if !clear_name(world, player, avatar) {
        return ResetOutcome::NoName;
    }

    notify_renames(world, player);
    match reason {
        ResetReason::IpBlackList => {
            mail(world, player, ip_reset_mail, Some(item), IP_RESET_REASON);
        }
        ResetReason::QuestAudit | ResetReason::Active => {
            mail(world, player, reset_mail, None, RESET_REASON);
        }
        ResetReason::None => {}
    }

    ResetOutcome::Cleared
}

/// False when there is no set name to clear; the quest mark and any audit stay.
fn clear_name(world: &mut World, player: Entity, avatar: AvatarId) -> bool {
    let Some(mut renames) = world.get_mut::<AvatarRenames>(player) else {
        return false;
    };
    let Some(rename) = renames.0.get_mut(&avatar) else {
        return false;
    };
    if rename.name.is_empty() {
        return false;
    }
    rename.name.clear();

    true
}

/// Official `addMailById` with no arguments; a row the pack seeded no mail id for sends none.
fn mail(
    world: &mut World,
    player: Entity,
    config_id: u32,
    item: Option<ItemId>,
    reason: ActionReason,
) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    if config_id == 0 {
        warn!("rename mail for {uid} not sent: its row has no mail id (server data)");
        return;
    }

    let mail = template_mail(config_id, item, reason);
    request(world, SendMail { to: uid, mail });
}

fn template_mail(config_id: u32, item: Option<ItemId>, reason: ActionReason) -> OutgoingMail {
    let items = item
        .into_iter()
        .map(|item| MailAttachment {
            item,
            count: 1,
            level: 0,
            promote_level: 0,
        })
        .collect();
    let content = MailContent::Template {
        config_id,
        arguments: Vec::new(),
    };

    OutgoingMail {
        content,
        items,
        expire_days: None,
        importance: MailImportance::Normal,
        reason: reason.reason_type,
        item_limit: reason.item_limit,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use open_shen_proto::MessageKind;
    use open_shen_proto::game::{
        ActionReasonType, ItemRenameAvatarReq, ItemRenameAvatarRsp, Retcode,
    };
    use open_shen_types::ItemCount;

    use super::*;
    use crate::avatar::rename::{AvatarRename, on_item_rename, rename_by_quest};
    use crate::basic::audit::AuditRules;
    use crate::basic::testing::{
        AUDIT_FAIL_MAIL, Harness, INAPPROPRIATE_NAME, IP_RESET_MAIL, ITEM_RENAME, NOW, ORE,
        OTHER_AVATAR, RENAME_PRE_QUEST, RESET_MAIL, UID, UNARMED_AVATAR, UNSEEDED_RENAME,
        const_values_without, test_pack_with,
    };
    use crate::intent::{MailAttachment, MailContent, SendKeyedMail, SendMail, SubmitRenameAudit};
    use crate::item::{ActionReason, count, grant};

    const RULE: CooldownRule = CooldownRule {
        interval: MINUTE,
        window: Duration::from_secs(1440 * 60),
        limit: 3,
        punish: Duration::from_secs(10080 * 60),
    };

    fn audited() -> Harness {
        let mut harness = Harness::spawned();
        harness.world.resource_mut::<AuditRules>().enabled = true;
        harness.finish_quest(RENAME_PRE_QUEST);
        harness
    }

    fn hold_ore(harness: &mut Harness) {
        let player = harness.player;
        let line = ItemCount {
            item: ORE,
            count: 1,
        };
        let reason = ActionReason::new(ActionReasonType::GM);
        grant(&mut harness.world, player, &[line], reason);
        harness.settle();
        harness.sent();
    }

    fn item_rename(harness: &mut Harness, rename_id: u32, name: &str) -> ItemRenameAvatarRsp {
        hold_ore(harness);
        let ctx = harness.ctx();
        let req = ItemRenameAvatarReq {
            avatar_name: name.to_owned(),
            rename_id,
            ..Default::default()
        };
        let rsp = on_item_rename(&mut harness.world, &ctx, req);
        harness.settle();
        rsp
    }

    fn rename(harness: &Harness, avatar: AvatarId) -> AvatarRename {
        let renames = harness.world.get::<AvatarRenames>(harness.player).unwrap();
        renames.0.get(&avatar).cloned().unwrap()
    }

    fn mail(config_id: u32, items: Vec<MailAttachment>, reason: ActionReason) -> SendMail {
        let content = MailContent::Template {
            config_id,
            arguments: Vec::new(),
        };
        SendMail {
            to: UID,
            mail: crate::intent::OutgoingMail {
                content,
                items,
                expire_days: None,
                importance: crate::intent::MailImportance::Normal,
                reason: reason.reason_type,
                item_limit: reason.item_limit,
            },
        }
    }

    fn ip_reset_mail() -> SendMail {
        let reason = ActionReason::limited(
            ActionReasonType::AVATAR_RENAME_RESET,
            ItemLimitType::AVATAR_RENAME,
        );
        mail(IP_RESET_MAIL, one_ore(), reason)
    }

    fn reset_mail() -> SendMail {
        mail(
            RESET_MAIL,
            Vec::new(),
            ActionReasonType::AVATAR_RENAME_RESET.into(),
        )
    }

    fn fail_mail(submitted: UnixMillis) -> SendKeyedMail {
        let reason = ActionReason::limited(
            ActionReasonType::AVATAR_RENAME_AUDIT_FAILED,
            ItemLimitType::AVATAR_RENAME,
        );
        SendKeyedMail {
            to: UID,
            mail: mail(AUDIT_FAIL_MAIL, one_ore(), reason).mail,
            key: fail_mail_key(ITEM_RENAME, submitted),
        }
    }

    fn one_ore() -> Vec<MailAttachment> {
        vec![MailAttachment {
            item: ORE,
            count: 1,
            level: 0,
            promote_level: 0,
        }]
    }

    fn renames_notified(harness: &mut Harness) -> bool {
        let sent = harness.sent();
        sent.iter()
            .any(|packet| packet.kind() == MessageKind::AvatarRenameInfoNotify)
    }

    fn parked(harness: &mut Harness) {
        let rsp = item_rename(harness, ITEM_RENAME, " Scara ");
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        harness.renames_submitted();
        harness.sent();
    }

    #[test]
    fn an_open_audit_parks_the_name_pays_the_item_and_posts_the_callout() {
        let mut harness = audited();
        let player = harness.player;

        let rsp = item_rename(&mut harness, ITEM_RENAME, " Scara ");

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(count(&harness.world, player, ORE), 0);
        let audit = RenameAudit {
            name: "Scara".to_owned(),
            submitted: NOW,
        };
        let expected = AvatarRename {
            audit: Some(audit),
            ..AvatarRename::default()
        };
        assert_eq!(rename(&harness, OTHER_AVATAR), expected);
        assert!(!renames_notified(&mut harness));
        let callout = SubmitRenameAudit {
            uid: UID,
            rename_id: ITEM_RENAME,
            avatar: OTHER_AVATAR,
            name: "Scara".to_owned(),
            auto_fail_at: NOW.saturating_add(24 * HOUR),
        };
        assert_eq!(harness.renames_submitted(), [callout]);
    }

    #[test]
    fn a_row_without_its_fail_mail_renames_at_once_with_the_audit_on() {
        let mut harness = audited();

        let rsp = item_rename(&mut harness, UNSEEDED_RENAME, "Scara");

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        let set = rename(&harness, UNARMED_AVATAR);
        assert_eq!((set.name.as_str(), set.audit), ("Scara", None));
        assert!(harness.renames_submitted().is_empty());
    }

    #[test]
    fn the_cooldown_refuses_with_its_cd_time_before_any_check() {
        let mut harness = audited();
        parked(&mut harness);

        let rsp = item_rename(&mut harness, 99, "Kuni");

        let next = NOW.saturating_add(MINUTE);
        assert_eq!(rsp.retcode, Retcode::AVATAR_RENAME_IN_CD.0);
        assert_eq!(u64::from(rsp.cd_time), next.as_secs());
        assert_eq!(rsp.rename_id, 99);
    }

    #[test]
    fn a_pending_audit_refuses_another_rename_in_audit() {
        let mut harness = audited();
        parked(&mut harness);
        harness.set_now(NOW.saturating_add(2 * MINUTE));

        let rsp = item_rename(&mut harness, ITEM_RENAME, "Kuni");

        assert_eq!(rsp.retcode, Retcode::AVATAR_RENAME_IN_AUDIT.0);
        assert_eq!(count(&harness.world, harness.player, ORE), 1);
    }

    #[test]
    fn the_cooldown_reads_its_four_slots() {
        let harness = Harness::spawned();
        let data = &harness.world.resource::<GameData>().0;

        let rule = CooldownRule::from_consts(&data.item().const_values);

        assert_eq!(rule, Some(RULE));
        assert_eq!(CooldownRule::from_consts(&ConstValues::default()), None);
    }

    #[test]
    fn the_cooldown_waits_its_interval_then_punishes_the_limit_th_rename() {
        let mut cooldown = RenameCooldown::default();

        update_cooldown(&mut cooldown, RULE, NOW);
        let first = cooldown;
        let second_at = NOW.saturating_add(2 * MINUTE);
        update_cooldown(&mut cooldown, RULE, second_at);
        let second = cooldown;
        let third_at = NOW.saturating_add(4 * MINUTE);
        update_cooldown(&mut cooldown, RULE, third_at);

        let window_end = NOW.saturating_add(RULE.window);
        let expected_first = RenameCooldown {
            count: 1,
            window_end,
            next_rename: NOW.saturating_add(MINUTE),
        };
        assert_eq!(first, expected_first);
        assert_eq!(second.count, 2);
        assert_eq!(second.next_rename, second_at.saturating_add(MINUTE));
        let punished = RenameCooldown {
            count: 0,
            window_end,
            next_rename: third_at.saturating_add(RULE.punish),
        };
        assert_eq!(cooldown, punished);
    }

    #[test]
    fn a_rename_past_the_window_starts_a_new_one_at_count_1() {
        let mut cooldown = RenameCooldown::default();
        update_cooldown(&mut cooldown, RULE, NOW);
        update_cooldown(&mut cooldown, RULE, NOW.saturating_add(MINUTE));
        let later = NOW.saturating_add(RULE.window);

        update_cooldown(&mut cooldown, RULE, later);

        assert_eq!(cooldown.count, 1);
        assert_eq!(cooldown.window_end, later.saturating_add(RULE.window));
        assert_eq!(cooldown.next_rename, later.saturating_add(MINUTE));
    }

    #[test]
    fn a_pass_sets_the_name_clears_the_audit_and_notifies() {
        let mut harness = audited();
        let player = harness.player;
        parked(&mut harness);

        let outcome = on_audit_result(&mut harness.world, player, ITEM_RENAME, "Scara", true);

        assert_eq!(outcome, Some(AuditOutcome::Applied));
        let set = rename(&harness, OTHER_AVATAR);
        assert_eq!((set.name.as_str(), set.audit), ("Scara", None));
        assert!(renames_notified(&mut harness));
        assert!(harness.posted().is_empty());
    }

    #[test]
    fn a_fail_clears_the_audit_and_mails_the_rename_item_back() {
        let mut harness = audited();
        let player = harness.player;
        parked(&mut harness);

        let outcome = on_audit_result(&mut harness.world, player, ITEM_RENAME, "Scara", false);

        assert_eq!(outcome, Some(AuditOutcome::Rejected));
        assert_eq!(rename(&harness, OTHER_AVATAR), AvatarRename::default());
        assert_eq!(harness.keyed_posted(), [fail_mail(NOW)]);
        assert!(harness.posted().is_empty());
    }

    #[test]
    fn a_fail_replayed_on_the_restored_audit_mails_under_the_same_key() {
        let mut harness = audited();
        parked(&mut harness);
        let envelope = harness.snapshot();
        let player = harness.player;
        on_audit_result(&mut harness.world, player, ITEM_RENAME, "Scara", false);
        let first = harness.keyed_posted();

        let mut restored = Harness::restored(&envelope, NOW, false);
        let player = restored.player;
        on_audit_result(&mut restored.world, player, ITEM_RENAME, "Scara", false);

        assert_eq!(first, [fail_mail(NOW)]);
        assert_eq!(restored.keyed_posted(), first);
    }

    #[test]
    fn fail_mail_keys_differ_per_rename_and_submit_time() {
        let key = fail_mail_key(ITEM_RENAME, NOW);

        assert_ne!(key, 0);
        assert_ne!(key, fail_mail_key(UNSEEDED_RENAME, NOW));
        assert_ne!(key, fail_mail_key(ITEM_RENAME, NOW.saturating_add(MINUTE)));
    }

    #[test]
    fn a_fail_whose_mail_id_is_gone_grants_the_rename_item_back() {
        let mut harness = audited();
        let player = harness.player;
        let audit = RenameAudit {
            name: "Scara".to_owned(),
            submitted: NOW,
        };
        let parked = AvatarRename {
            audit: Some(audit),
            ..AvatarRename::default()
        };
        let renames = AvatarRenames(BTreeMap::from([(UNARMED_AVATAR, parked)]));
        harness.world.entity_mut(player).insert(renames);

        let world = &mut harness.world;
        let outcome = on_audit_result(world, player, UNSEEDED_RENAME, "Scara", false);

        assert_eq!(outcome, Some(AuditOutcome::Rejected));
        assert_eq!(rename(&harness, UNARMED_AVATAR), AvatarRename::default());
        assert_eq!(count(&harness.world, player, ORE), 1);
        assert!(harness.keyed_posted().is_empty());
        assert!(harness.posted().is_empty());
    }

    #[test]
    fn a_verdict_for_another_name_no_audit_or_no_row_changes_nothing() {
        let mut harness = audited();
        let player = harness.player;
        let world = &mut harness.world;
        let not_waiting = on_audit_result(world, player, ITEM_RENAME, "Scara", true);
        parked(&mut harness);
        let world = &mut harness.world;

        let mismatch = on_audit_result(world, player, ITEM_RENAME, "Kuni", true);
        let unknown = on_audit_result(world, player, 99, "Scara", true);

        assert_eq!(not_waiting, Some(AuditOutcome::NotWaiting));
        assert_eq!(mismatch, Some(AuditOutcome::Mismatch));
        assert_eq!(unknown, None);
        assert!(rename(&harness, OTHER_AVATAR).audit.is_some());
        assert!(harness.keyed_posted().is_empty());
    }

    #[test]
    fn the_login_fails_an_audit_once_its_auto_fail_hours_pass() {
        let mut harness = audited();
        parked(&mut harness);

        harness.set_now(NOW.saturating_add(23 * HOUR));
        harness.login();
        let early = rename(&harness, OTHER_AVATAR).audit.is_some();
        harness.set_now(NOW.saturating_add(24 * HOUR));
        harness.login();

        assert!(early);
        assert_eq!(rename(&harness, OTHER_AVATAR).audit, None);
        assert_eq!(harness.keyed_posted(), [fail_mail(NOW)]);
    }

    #[test]
    fn the_login_auto_fails_a_parked_audit_with_the_audit_switched_off() {
        let mut harness = audited();
        parked(&mut harness);
        harness.world.resource_mut::<AuditRules>().enabled = false;

        harness.set_now(NOW.saturating_add(24 * HOUR));
        harness.login();

        assert_eq!(rename(&harness, OTHER_AVATAR).audit, None);
        assert_eq!(harness.keyed_posted(), [fail_mail(NOW)]);
    }

    #[test]
    fn without_the_auto_fail_const_the_callout_and_the_next_login_fail_at_submit_time() {
        let mut harness = audited();
        let pack = test_pack_with(const_values_without(AUTO_FAIL_HOUR));
        harness.world.insert_resource(GameData(Arc::new(pack)));

        let rsp = item_rename(&mut harness, ITEM_RENAME, "Scara");
        let callouts = harness.renames_submitted();
        harness.login();

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        let auto_fail_at: Vec<_> = callouts
            .iter()
            .map(|callout| callout.auto_fail_at)
            .collect();
        assert_eq!(auto_fail_at, [NOW]);
        assert_eq!(rename(&harness, OTHER_AVATAR).audit, None);
        assert_eq!(harness.keyed_posted(), [fail_mail(NOW)]);
    }

    #[test]
    fn a_quest_rename_keeps_a_pending_audit() {
        let mut harness = audited();
        parked(&mut harness);

        rename_by_quest(&mut harness.world, harness.player, OTHER_AVATAR, " Kuni ");

        let kept = rename(&harness, OTHER_AVATAR);
        assert_eq!((kept.name.as_str(), kept.by_quest), ("Kuni", true));
        assert_eq!(kept.audit.map(|audit| audit.name), Some("Scara".to_owned()));
    }

    #[test]
    fn the_login_resets_an_inappropriate_name_unless_its_ip_reset_mail_is_0() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        rename_by_quest(&mut harness.world, player, OTHER_AVATAR, INAPPROPRIATE_NAME);
        rename_by_quest(
            &mut harness.world,
            player,
            UNARMED_AVATAR,
            INAPPROPRIATE_NAME,
        );

        harness.login();

        let reset = rename(&harness, OTHER_AVATAR);
        assert_eq!((reset.name.as_str(), reset.by_quest), ("", true));
        assert_eq!(rename(&harness, UNARMED_AVATAR).name, INAPPROPRIATE_NAME);
        assert_eq!(harness.posted(), [ip_reset_mail()]);
    }

    #[test]
    fn each_reset_reason_clears_the_name_and_mails_as_official() {
        let cases = [
            (ResetReason::IpBlackList, Some(ip_reset_mail())),
            (ResetReason::QuestAudit, Some(reset_mail())),
            (ResetReason::Active, Some(reset_mail())),
            (ResetReason::None, None),
        ];
        for (reason, expected) in cases {
            let mut harness = Harness::spawned();
            let player = harness.player;
            rename_by_quest(&mut harness.world, player, OTHER_AVATAR, "Kuni");
            harness.sent();

            let outcome = reset(&mut harness.world, player, OTHER_AVATAR, reason);

            assert_eq!(outcome, ResetOutcome::Cleared, "{reason:?}");
            assert_eq!(rename(&harness, OTHER_AVATAR).name, "", "{reason:?}");
            assert!(renames_notified(&mut harness), "{reason:?}");
            assert_eq!(harness.posted(), Vec::from_iter(expected), "{reason:?}");
        }
    }

    #[test]
    fn a_reset_of_an_unset_name_or_an_unknown_avatar_sends_nothing() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let world = &mut harness.world;

        let unset = reset(world, player, OTHER_AVATAR, ResetReason::Active);
        let unknown = reset(world, player, AvatarId(1), ResetReason::Active);

        assert_eq!(unset, ResetOutcome::NoName);
        assert_eq!(unknown, ResetOutcome::UnknownAvatar);
        assert!(!renames_notified(&mut harness));
        assert!(harness.posted().is_empty());
    }

    #[test]
    fn the_audit_and_the_cooldown_round_trip_through_the_save() {
        let mut harness = audited();
        parked(&mut harness);
        let cooldown = *harness.world.get::<RenameCooldown>(harness.player).unwrap();

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);

        let renames = restored
            .world
            .get::<AvatarRenames>(restored.player)
            .unwrap();
        let audit = renames.0.get(&OTHER_AVATAR).unwrap().audit.clone();
        assert_eq!(audit.map(|audit| audit.name), Some("Scara".to_owned()));
        let restored_cooldown = restored.world.get::<RenameCooldown>(restored.player);
        assert_eq!(restored_cooldown, Some(&cooldown));
    }
}
