//! Avatar renames, official `AvatarRenameData`: by quest and by rename item.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ActionReasonType, AvatarRenameInfo, AvatarRenameInfoNotify, ItemRenameAvatarReq,
    ItemRenameAvatarRsp, Retcode,
};
use open_shen_types::{AvatarId, ItemCount, ItemId, UnixMillis};
use tracing::debug;

use super::rename_audit;
use crate::basic::cond::{self, CondKey, CondKind};
use crate::basic::profile::{NameLimits, check_nickname};
use crate::item::{Cost, CostToken, check_cost, pay};

/// Player entity: official `avatar_rename_data_map_`, owned avatar or not.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct AvatarRenames(pub BTreeMap<AvatarId, AvatarRename>);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AvatarRename {
    pub name: String,
    pub by_quest: bool,
    pub audit: Option<RenameAudit>,
}

/// Official `AvatarRenameAuditData` in state 1: an item rename waiting for its verdict.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenameAudit {
    pub name: String,
    pub submitted: UnixMillis,
}

/// Official `has_set_by_quest` of the avatar's rename data; false without one.
pub fn renamed_by_quest(world: &World, player: Entity, avatar: AvatarId) -> bool {
    world
        .get::<AvatarRenames>(player)
        .and_then(|renames| renames.0.get(&avatar))
        .is_some_and(|rename| rename.by_quest)
}

/// Official `setAvatarRenameByQuest`'s store; call `notify_renames` after the quest event.
pub fn rename_by_quest(world: &mut World, player: Entity, avatar: AvatarId, name: &str) {
    let mut player_entity = world.entity_mut(player);
    let mut renames = player_entity
        .entry::<AvatarRenames>()
        .or_default()
        .into_mut();
    let rename = renames.0.entry(avatar).or_default();
    rename.name = name.trim().to_owned();
    rename.by_quest = true;
}

/// A checked item rename, paid by `rename_with_item`.
#[derive(Debug)]
pub(crate) struct ItemRenamePlan {
    rename_id: u32,
    avatar: AvatarId,
    name: String,
    cost: CostToken,
}

/// Official `checkItemAvatarRename`, refusals in its order.
pub(crate) fn check_item_rename(
    world: &World,
    player: Entity,
    rename_id: u32,
    name: &str,
) -> Result<ItemRenamePlan, Retcode> {
    let data = &world.resource::<GameData>().0;
    let tables = data.avatar();
    let row = tables.renames.get(rename_id).ok_or(Retcode::FAIL)?;
    // 7.2 dropped 3.4's rename type, so a row without an item stands in for a non-item type.
    if row.rename_item_id == ItemId(0) {
        return Err(Retcode::FAIL);
    }
    let one_item = Cost(vec![ItemCount {
        item: row.rename_item_id,
        count: 1,
    }]);
    let cost = check_cost(world, player, &one_item, ActionReasonType::AVATAR_RENAME)?;

    let name = name.trim();
    check_nickname(name, *world.resource::<NameLimits>()).map_err(|error| error.retcode())?;
    let avatar = row.related_avatar_id;
    if let Some(rename) = rename_of(world, player, avatar) {
        if rename.audit.is_some() {
            return Err(Retcode::AVATAR_RENAME_IN_AUDIT);
        }
        if rename.name == name {
            return Err(Retcode::NICKNAME_NOT_CHANGED);
        }
    }
    let pre_quest = CondKey {
        kind: CondKind::QuestFinished,
        params: [row.rename_pre_quest_id.0, 0],
    };
    if !cond::eval(world, player, pre_quest) {
        return Err(Retcode::FAIL);
    }
    if tables.is_inappropriate_name(rename_id, name) {
        return Err(Retcode::AVATAR_RENAME_IN_IP_BLACK_LIST);
    }

    Ok(ItemRenamePlan {
        rename_id,
        avatar,
        name: name.to_owned(),
        cost,
    })
}

fn rename_of(world: &World, player: Entity, avatar: AvatarId) -> Option<&AvatarRename> {
    world.get::<AvatarRenames>(player)?.0.get(&avatar)
}

/// Pays the item, then official `setAuditAvatarData`: parked for a verdict, or set at once.
pub(crate) fn rename_with_item(
    world: &mut World,
    player: Entity,
    plan: ItemRenamePlan,
    now: UnixMillis,
) {
    pay(world, plan.cost);
    if rename_audit::is_open(world, plan.rename_id) {
        rename_audit::park(world, player, plan.rename_id, plan.avatar, plan.name, now);
        return;
    }

    let mut player_entity = world.entity_mut(player);
    let mut renames = player_entity
        .entry::<AvatarRenames>()
        .or_default()
        .into_mut();
    renames.0.entry(plan.avatar).or_default().name = plan.name;

    notify_renames(world, player);
}

/// Official `onItemRenameAvatarReq`: a running cooldown refuses before any check.
pub(crate) fn on_item_rename(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ItemRenameAvatarReq,
) -> ItemRenameAvatarRsp {
    let now = world.resource::<WallClock>().now();
    let mut rsp = ItemRenameAvatarRsp {
        rename_id: req.rename_id,
        ..Default::default()
    };
    if let Some(next_rename) = rename_audit::cooling_until(world, ctx.player, now) {
        rsp.cd_time = u32::try_from(next_rename.as_secs()).unwrap_or(u32::MAX);
        rsp.retcode = Retcode::AVATAR_RENAME_IN_CD.0;
        return rsp;
    }

    let checked = check_item_rename(world, ctx.player, req.rename_id, &req.avatar_name);
    let retcode = match checked {
        Ok(plan) => {
            rename_with_item(world, ctx.player, plan, now);
            Retcode::SUCC
        }
        Err(retcode) => {
            debug!("item rename {} refused: {retcode:?}", req.rename_id);
            retcode
        }
    };
    rsp.retcode = retcode.0;

    rsp
}

/// Official `notifyAvatarRenameData`: every rename in one `AvatarRenameInfoNotify`.
pub fn notify_renames(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let notify = AvatarRenameInfoNotify {
        avatar_rename_list: rename_list(world, player),
        ..Default::default()
    };
    send(world, Recipient::Player(uid), notify);
}

/// Official `AvatarRenameData::toClient` of every entry, by avatar id.
pub(crate) fn rename_list(world: &World, player: Entity) -> Vec<AvatarRenameInfo> {
    let Some(renames) = world.get::<AvatarRenames>(player) else {
        return Vec::new();
    };
    renames
        .0
        .iter()
        .map(|(avatar, rename)| AvatarRenameInfo {
            avatar_id: avatar.0,
            avatar_name: rename.name.clone(),
            ..Default::default()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;

    use super::*;
    use crate::avatar::avatar_data_notify;
    use crate::basic::testing::{
        Harness, INAPPROPRIATE_NAME, ITEM_RENAME, NOW, ORE, OTHER_AVATAR, QUEST_ONLY_RENAME,
        RENAME_PRE_QUEST,
    };
    use crate::item::{ActionReason, count, grant};

    const WANDERER: AvatarId = AvatarId(10_000_075);

    fn info(avatar: AvatarId, name: &str) -> AvatarRenameInfo {
        AvatarRenameInfo {
            avatar_id: avatar.0,
            avatar_name: name.to_owned(),
            ..AvatarRenameInfo::default()
        }
    }

    #[test]
    fn a_quest_rename_stores_the_trimmed_name_and_the_notify_lists_every_rename() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        harness.sent();

        rename_by_quest(&mut harness.world, player, OTHER_AVATAR, "Other");
        rename_by_quest(&mut harness.world, player, WANDERER, " Kunikuzushi ");
        let stored_only = harness.sent();
        notify_renames(&mut harness.world, player);

        assert!(stored_only.is_empty());
        assert!(renamed_by_quest(&harness.world, player, WANDERER));
        let sent = harness.sent();
        let kinds: Vec<_> = sent.iter().map(|packet| packet.kind()).collect();
        assert_eq!(kinds, [MessageKind::AvatarRenameInfoNotify]);
        let notify = AvatarRenameInfoNotify::try_from(sent[0].clone()).unwrap();
        let expected = [info(WANDERER, "Kunikuzushi"), info(OTHER_AVATAR, "Other")];
        assert_eq!(notify.avatar_rename_list, expected);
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

    fn item_rename(harness: &mut Harness, name: &str) -> ItemRenameAvatarRsp {
        let ctx = harness.ctx();
        let req = ItemRenameAvatarReq {
            avatar_name: name.to_owned(),
            rename_id: ITEM_RENAME,
            ..Default::default()
        };
        let rsp = on_item_rename(&mut harness.world, &ctx, req);
        harness.settle();
        rsp
    }

    fn refusal(harness: &Harness, rename_id: u32, name: &str) -> Retcode {
        let checked = check_item_rename(&harness.world, harness.player, rename_id, name);
        checked.unwrap_err()
    }

    #[test]
    fn an_item_rename_pays_the_item_and_notifies_the_trimmed_name() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        hold_ore(&mut harness);
        harness.finish_quest(RENAME_PRE_QUEST);

        let rsp = item_rename(&mut harness, " Scara ");

        assert_eq!((rsp.retcode, rsp.rename_id), (Retcode::SUCC.0, ITEM_RENAME));
        assert_eq!(count(&harness.world, player, ORE), 0);
        let renames = harness.world.get::<AvatarRenames>(player).unwrap();
        let expected = AvatarRename {
            name: "Scara".to_owned(),
            by_quest: false,
            audit: None,
        };
        assert_eq!(renames.0.get(&OTHER_AVATAR), Some(&expected));
        let sent = harness.sent();
        let notify = sent
            .iter()
            .find(|packet| packet.kind() == MessageKind::AvatarRenameInfoNotify)
            .unwrap();
        let notify = AvatarRenameInfoNotify::try_from(notify.clone()).unwrap();
        assert_eq!(notify.avatar_rename_list, [info(OTHER_AVATAR, "Scara")]);
    }

    #[test]
    fn an_item_rename_keeps_the_quest_mark() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        hold_ore(&mut harness);
        harness.finish_quest(RENAME_PRE_QUEST);
        rename_by_quest(&mut harness.world, player, OTHER_AVATAR, "Kuni");

        let rsp = item_rename(&mut harness, "Scara");

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert!(renamed_by_quest(&harness.world, player, OTHER_AVATAR));
    }

    #[test]
    fn an_item_rename_refuses_in_the_official_order_and_pays_nothing() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        assert_eq!(refusal(&harness, 99, "Scara"), Retcode::FAIL);
        assert_eq!(refusal(&harness, QUEST_ONLY_RENAME, "Scara"), Retcode::FAIL);
        let short = refusal(&harness, ITEM_RENAME, "Scara");
        assert_eq!(short, Retcode::ITEM_COUNT_NOT_ENOUGH);
        hold_ore(&mut harness);
        let limits = *harness.world.resource::<NameLimits>();
        let empty = check_nickname("", limits).unwrap_err().retcode();
        assert_eq!(refusal(&harness, ITEM_RENAME, "  "), empty);
        rename_by_quest(&mut harness.world, player, OTHER_AVATAR, "Kuni");

        let same = refusal(&harness, ITEM_RENAME, " Kuni ");
        let before_quest = refusal(&harness, ITEM_RENAME, "Scara");
        harness.finish_quest(RENAME_PRE_QUEST);
        let listed = refusal(&harness, ITEM_RENAME, INAPPROPRIATE_NAME);

        assert_eq!(same, Retcode::NICKNAME_NOT_CHANGED);
        assert_eq!(before_quest, Retcode::FAIL);
        assert_eq!(listed, Retcode::AVATAR_RENAME_IN_IP_BLACK_LIST);
        assert!(check_item_rename(&harness.world, player, ITEM_RENAME, "Scara").is_ok());
        assert_eq!(count(&harness.world, player, ORE), 1);
    }

    #[test]
    fn a_refused_item_rename_answers_its_retcode_and_the_rename_id() {
        let mut harness = Harness::spawned();

        let rsp = item_rename(&mut harness, "Scara");

        let refused = (rsp.retcode, rsp.rename_id);
        assert_eq!(refused, (Retcode::ITEM_COUNT_NOT_ENOUGH.0, ITEM_RENAME));
        assert!(harness.world.get::<AvatarRenames>(harness.player).is_none());
    }

    #[test]
    fn an_avatar_nobody_renamed_is_not_renamed_by_quest() {
        let harness = Harness::spawned();

        assert!(!renamed_by_quest(&harness.world, harness.player, WANDERER));
        assert!(rename_list(&harness.world, harness.player).is_empty());
    }

    #[test]
    fn the_avatar_data_notify_lists_the_renames() {
        let mut harness = Harness::spawned();
        let player = harness.player;

        rename_by_quest(&mut harness.world, player, WANDERER, "Kunikuzushi");

        let data = avatar_data_notify(&harness.world, player);
        assert_eq!(data.avatar_rename_list, [info(WANDERER, "Kunikuzushi")]);
    }

    #[test]
    fn renames_round_trip_through_the_save() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        rename_by_quest(&mut harness.world, player, WANDERER, "Kunikuzushi");

        let envelope = harness.snapshot();
        let restored = Harness::restored(&envelope, NOW, false);

        let renames = restored.world.get::<AvatarRenames>(restored.player);
        let expected = AvatarRename {
            name: "Kunikuzushi".to_owned(),
            by_quest: true,
            audit: None,
        };
        assert_eq!(renames.unwrap().0.get(&WANDERER), Some(&expected));
    }
}
