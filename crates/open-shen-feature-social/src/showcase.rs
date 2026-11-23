//! The avatars and name cards this player shows on the profile card.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar;
use open_shen_player_core::basic::profile::Profile;
use open_shen_player_core::basic::props::{PlayerProp, prop};
use open_shen_player_core::item::item_proto;
use open_shen_proto::game::{
    AvatarExcelInfo, AvatarFetterInfo, GetFriendShowAvatarInfoReq, GetFriendShowAvatarInfoRsp,
    PropValue, ShowAvatarInfo, ShowEquip, UpdatePlayerShowAvatarListReq,
    UpdatePlayerShowAvatarListRsp, UpdatePlayerShowNameCardListReq,
    UpdatePlayerShowNameCardListRsp, equip, item, prop_value, show_equip,
};
use open_shen_resources::AvatarRow;
use open_shen_types::{AvatarId, ItemId, Retcode, Uid, UnixMillis};
use tracing::{debug, warn};

use crate::call::{self, SocialReply, SocialRequest};

/// Official 3.4 reads both limits from the const table; these are the 7.2 client's slots.
pub const MAX_SHOW_AVATARS: usize = 12;
pub const MAX_SHOW_NAME_CARDS: usize = 16;

const REQ_FRIEND_AVATAR_TIME_LIMIT: &str = "CONST_VALUE_REQ_FRIEND_AVATAR_TIME_LIMIT";

#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Showcase {
    pub avatars: Vec<AvatarId>,
    pub avatar_details: Visibility,
    pub name_cards: Vec<ItemId>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Visibility {
    Shown,
    #[default]
    Hidden,
}

impl Visibility {
    pub fn from_flag(shown: bool) -> Self {
        if shown { Self::Shown } else { Self::Hidden }
    }
}

/// Runtime only: official keeps `last_req_friend_avatar_time_` out of the save too.
#[derive(Component, Clone, Copy, Debug)]
struct LastFriendAvatarAsk(UnixMillis);

/// The showcase was stored; the game publishes the brief again.
#[derive(Clone, Debug)]
pub struct ShowcaseChanged {
    pub uid: Uid,
}

impl Event for ShowcaseChanged {}

/// Official `onUpdatePlayerShowAvatarList`: the count, then per id ownership before repeats.
pub(crate) fn check_show_avatars(
    ids: &[AvatarId],
    owned: impl Fn(AvatarId) -> bool,
) -> Result<(), Retcode> {
    if ids.len() > MAX_SHOW_AVATARS {
        return Err(Retcode::FAIL);
    }

    let mut seen = BTreeSet::new();
    for &id in ids {
        if !owned(id) {
            return Err(Retcode::CAN_NOT_FIND_AVATAR);
        }
        if !seen.insert(id) {
            return Err(Retcode::FAIL);
        }
    }

    Ok(())
}

/// Official `onUpdatePlayerShowNameCardList`: the count, then per id repeats before unlocks.
pub(crate) fn check_show_name_cards(
    ids: &[ItemId],
    unlocked: &BTreeSet<ItemId>,
) -> Result<(), Retcode> {
    if ids.len() > MAX_SHOW_NAME_CARDS {
        return Err(Retcode::FAIL);
    }

    let mut seen = BTreeSet::new();
    for &id in ids {
        if !seen.insert(id) {
            return Err(Retcode::SOCIAL_UPDATE_SHOW_LIST_REPEAT_ID);
        }
        if !unlocked.contains(&id) {
            return Err(Retcode::NAME_CARD_NOT_UNLOCKED);
        }
    }

    Ok(())
}

pub(crate) fn on_update_show_avatars(
    world: &mut World,
    ctx: &HandlerCtx,
    req: UpdatePlayerShowAvatarListReq,
) -> UpdatePlayerShowAvatarListRsp {
    let ids: Vec<AvatarId> = req
        .show_avatar_id_list
        .iter()
        .copied()
        .map(AvatarId)
        .collect();
    let owned = |id| avatar::by_id(world, ctx.player, id).is_some();
    if let Err(retcode) = check_show_avatars(&ids, owned) {
        return UpdatePlayerShowAvatarListRsp {
            retcode: retcode.0,
            ..UpdatePlayerShowAvatarListRsp::default()
        };
    }

    let mut showcase = showcase_mut(world, ctx.player);
    showcase.avatars = ids;
    showcase.avatar_details = Visibility::from_flag(req.is_show_avatar);
    emit(world, ShowcaseChanged { uid: ctx.uid });

    UpdatePlayerShowAvatarListRsp {
        show_avatar_id_list: req.show_avatar_id_list,
        is_show_avatar: req.is_show_avatar,
        ..UpdatePlayerShowAvatarListRsp::default()
    }
}

pub(crate) fn on_update_show_name_cards(
    world: &mut World,
    ctx: &HandlerCtx,
    req: UpdatePlayerShowNameCardListReq,
) -> UpdatePlayerShowNameCardListRsp {
    let ids: Vec<ItemId> = req
        .show_name_card_id_list
        .iter()
        .copied()
        .map(ItemId)
        .collect();
    let unlocked = world
        .get::<Profile>(ctx.player)
        .map(|profile| profile.name_cards.clone())
        .unwrap_or_default();
    if let Err(retcode) = check_show_name_cards(&ids, &unlocked) {
        return UpdatePlayerShowNameCardListRsp {
            retcode: retcode.0,
            ..UpdatePlayerShowNameCardListRsp::default()
        };
    }

    showcase_mut(world, ctx.player).name_cards = ids;
    emit(world, ShowcaseChanged { uid: ctx.uid });

    UpdatePlayerShowNameCardListRsp {
        show_name_card_id_list: req.show_name_card_id_list,
        ..UpdatePlayerShowNameCardListRsp::default()
    }
}

/// Official `Avatar::toShowAvatarInfo`; `None` for an avatar not owned.
pub(crate) fn show_avatar_info(
    world: &World,
    player: Entity,
    avatar_id: AvatarId,
) -> Option<ShowAvatarInfo> {
    let avatar = avatar::by_id(world, player, avatar_id)?;
    let info = avatar::avatar_info(world, avatar)?;

    let row = world
        .resource::<GameData>()
        .0
        .avatar()
        .avatars
        .get(avatar_id);
    let excel_info = row.map(excel_info).unwrap_or_default();

    let max_stamina = PlayerProp::MaxStamina as u32;
    let stamina = prop(world, player, PlayerProp::MaxStamina);
    let mut prop_map = info.prop_map;
    prop_map.insert(
        max_stamina,
        PropValue {
            r#type: max_stamina,
            val: stamina,
            value: Some(prop_value::Value::Ival(stamina)),
            ..PropValue::default()
        },
    );

    Some(ShowAvatarInfo {
        avatar_id: info.avatar_id,
        prop_map,
        talent_id_list: info.talent_id_list,
        fight_prop_map: info.fight_prop_map,
        skill_depot_id: info.skill_depot_id,
        core_proud_skill_level: info.core_proud_skill_level,
        inherent_proud_skill_list: info.inherent_proud_skill_list,
        skill_level_map: info.skill_level_map,
        proud_skill_extra_level_map: info.proud_skill_extra_level_map,
        equip_list: show_equips(world, avatar),
        fetter_info: info.fetter_info.map(|fetter| AvatarFetterInfo {
            exp_level: fetter.exp_level,
            ..AvatarFetterInfo::default()
        }),
        costume_id: info.costume_id,
        excel_info: Some(excel_info),
        ..ShowAvatarInfo::default()
    })
}

/// Official `Avatar::fillAvatarExcelInfo`.
fn excel_info(row: &AvatarRow) -> AvatarExcelInfo {
    AvatarExcelInfo {
        prefab_path_hash: row.prefab_path_hash.0,
        prefab_path_remote_hash: row.prefab_path_remote_hash.0,
        controller_path_hash: row.controller_path_hash.0,
        controller_path_remote_hash: row.controller_path_remote_hash.0,
        combat_config_hash: row.combat_config_hash.0,
        ..AvatarExcelInfo::default()
    }
}

/// Official `EquipComp` order: the five relic slots, then the weapon.
fn show_equips(world: &World, avatar: Entity) -> Vec<ShowEquip> {
    let equipment = world.get::<Equipment>(avatar).copied().unwrap_or_default();
    equipment
        .relics
        .into_iter()
        .chain([equipment.weapon])
        .flatten()
        .filter_map(|worn| show_equip(world, worn))
        .collect()
}

fn show_equip(world: &World, worn: Entity) -> Option<ShowEquip> {
    let proto = item_proto(world, worn)?;
    let Some(item::Detail::Equip(equip)) = proto.detail else {
        return None;
    };
    let detail = match equip.detail? {
        equip::Detail::Weapon(weapon) => show_equip::Detail::Weapon(weapon),
        equip::Detail::Reliquary(relic) => show_equip::Detail::Reliquary(relic),
    };

    Some(ShowEquip {
        item_id: proto.item_id,
        detail: Some(detail),
        ..ShowEquip::default()
    })
}

/// Official `notifyShowAvatarInfo`: unowned avatars left out, unfillable ones kept with the id.
pub fn show_avatar_info_list(world: &World, player: Entity) -> Vec<ShowAvatarInfo> {
    let Some(showcase) = world.get::<Showcase>(player) else {
        return Vec::new();
    };

    let mut shown = Vec::with_capacity(showcase.avatars.len());
    for &avatar_id in &showcase.avatars {
        if avatar::by_id(world, player, avatar_id).is_none() {
            debug!(
                "shown avatar {} not owned, left out of the brief",
                avatar_id.0
            );
            continue;
        }
        let info = show_avatar_info(world, player, avatar_id).unwrap_or_else(|| {
            debug!(
                "shown avatar {} only partly filled for the brief",
                avatar_id.0
            );
            ShowAvatarInfo {
                avatar_id: avatar_id.0,
                ..ShowAvatarInfo::default()
            }
        });
        shown.push(info);
    }

    shown
}

/// Official `now < limit + last`, against `getNowMs`, so the limit is in milliseconds.
pub(crate) fn asked_too_soon(last: UnixMillis, now: UnixMillis, limit_ms: u64) -> bool {
    now.0 < last.0.saturating_add(limit_ms)
}

/// Official `onGetFriendShowAvatarInfoReq`: the own uid from this world, another through multi.
pub(crate) fn on_get_show_avatar_info(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GetFriendShowAvatarInfoReq,
) {
    if req.uid == ctx.uid.0 {
        let rsp = own_show_avatar_info(world, ctx.player, req.uid);
        world.resource_mut::<Outbox>().respond(ctx, rsp);
        return;
    }

    let now = world.resource::<WallClock>().now();
    let last = world
        .get::<LastFriendAvatarAsk>(ctx.player)
        .map_or(UnixMillis(0), |last| last.0);
    if asked_too_soon(last, now, ask_limit_ms(world)) {
        let rsp = GetFriendShowAvatarInfoRsp {
            retcode: Retcode::REQ_FRIEND_AVATAR_FREQUENTLY.0,
            ..GetFriendShowAvatarInfoRsp::default()
        };
        world.resource_mut::<Outbox>().respond(ctx, rsp);
        return;
    }

    let asked = LastFriendAvatarAsk(now);
    world.entity_mut(ctx.player).insert(asked);

    let of = Uid(req.uid);
    call::call(world, ctx, SocialRequest::ShowAvatars { of });
}

/// Official `onServerGetFriendShowAvatarInfoRsp`.
pub(crate) fn on_show_avatars(
    world: &mut World,
    ctx: Option<HandlerCtx>,
    of: Uid,
    reply: Result<SocialReply, Retcode>,
) {
    let Some(ctx) = ctx else {
        return;
    };
    let shown = call::expect(reply, |reply| match reply {
        SocialReply::ShowAvatars(shown) => Some(shown),
        _ => None,
    });

    let rsp = match shown {
        Ok(shown) => GetFriendShowAvatarInfoRsp {
            uid: of.0,
            show_avatar_info_list: shown,
            ..GetFriendShowAvatarInfoRsp::default()
        },
        Err(retcode) => GetFriendShowAvatarInfoRsp {
            retcode: retcode.0,
            uid: of.0,
            ..GetFriendShowAvatarInfoRsp::default()
        },
    };
    world.resource_mut::<Outbox>().respond(&ctx, rsp);
}

/// A pack without the row has no limit.
fn ask_limit_ms(world: &World) -> u64 {
    let limit = world.get_resource::<GameData>().and_then(|data| {
        let consts = &data.0.item().const_values;
        consts.u32(REQ_FRIEND_AVATAR_TIME_LIMIT)
    });
    limit.map_or(0, u64::from)
}

fn own_show_avatar_info(world: &World, player: Entity, uid: u32) -> GetFriendShowAvatarInfoRsp {
    let shown = world
        .get::<Showcase>(player)
        .map(|showcase| showcase.avatars.clone())
        .unwrap_or_default();
    let mut rsp = GetFriendShowAvatarInfoRsp {
        uid,
        ..GetFriendShowAvatarInfoRsp::default()
    };
    for avatar_id in shown {
        let Some(info) = show_avatar_info(world, player, avatar_id) else {
            warn!("shown avatar {} has no show info", avatar_id.0);
            rsp.retcode = Retcode::FAIL.0;
            break;
        };
        rsp.show_avatar_info_list.push(info);
    }

    rsp
}

fn showcase_mut(world: &mut World, player: Entity) -> Mut<'_, Showcase> {
    if world.get::<Showcase>(player).is_none() {
        world.entity_mut(player).insert(Showcase::default());
    }
    world.get_mut::<Showcase>(player).expect("inserted above")
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_player_core::avatar::AvatarCore;
    use open_shen_player_core::basic::props::{PlayerProp, prop};
    use open_shen_proto::Packet;
    use open_shen_proto::game::show_equip;
    use open_shen_resources::{ConstValueRow, ConstValues, ItemTables, PathHash, ResourcePack};

    use super::*;
    use crate::call::on_social_reply;
    use crate::contact::tests::{UID, world_with_player};
    use crate::testing::{calls, ctx, only, packets, world_with_avatars};

    const AMBER: AvatarId = AvatarId(10_000_021);
    const KAEYA: AvatarId = AvatarId(10_000_015);
    const OTHER: Uid = Uid(100_000_002);

    fn show_avatar_rsp(world: &mut World) -> GetFriendShowAvatarInfoRsp {
        let Packet::GetFriendShowAvatarInfoRsp(rsp) = only(world) else {
            panic!("a GetFriendShowAvatarInfoRsp expected");
        };
        *rsp
    }

    /// A pack holding only the 7.2 row of the friend avatar time limit.
    fn ask_limit_data(limit_ms: u32) -> GameData {
        let row = ConstValueRow {
            name: REQ_FRIEND_AVATAR_TIME_LIMIT.to_owned(),
            value: vec![limit_ms.to_string()],
        };
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_item(ItemTables {
            const_values: ConstValues::from_rows("constants", vec![row]).unwrap(),
            ..ItemTables::default()
        });
        GameData(Arc::new(pack))
    }

    fn avatars(ids: &[u32]) -> Vec<AvatarId> {
        ids.iter().copied().map(AvatarId).collect()
    }

    fn cards(ids: std::ops::RangeInclusive<u32>) -> Vec<ItemId> {
        ids.map(ItemId).collect()
    }

    fn changes(world: &mut World) -> usize {
        #[derive(Resource, Default)]
        struct Seen(usize);
        const COUNT: Plugin = Plugin {
            name: "test-showcase-changed",
            api: 1,
            build: |r| {
                r.on_event::<ShowcaseChanged>(|world, _| {
                    world.get_resource_or_init::<Seen>().0 += 1;
                });
            },
        };
        let mut registrar = Registrar::new();
        registrar.add(COUNT);
        let registry = registrar.finish().unwrap();
        let limits = SettleLimits::default();
        settle(world, registry.routes(), &mut Schedule::default(), limits);
        world.remove_resource::<Seen>().map_or(0, |seen| seen.0)
    }

    #[test]
    fn show_avatars_reject_unowned_avatars_then_repeats() {
        let owned = |id: AvatarId| id.0 != 10_000_099;

        let unowned = check_show_avatars(&avatars(&[10_000_002, 10_000_099]), owned);
        let repeated = check_show_avatars(&avatars(&[10_000_002, 10_000_002]), owned);
        let unowned_after_repeat =
            check_show_avatars(&avatars(&[10_000_002, 10_000_002, 10_000_099]), owned);

        assert_eq!(unowned, Err(Retcode::CAN_NOT_FIND_AVATAR));
        assert_eq!(repeated, Err(Retcode::FAIL));
        assert_eq!(unowned_after_repeat, Err(Retcode::FAIL));
        assert_eq!(check_show_avatars(&avatars(&[10_000_002]), owned), Ok(()));
    }

    #[test]
    fn show_avatars_over_the_limit_are_refused() {
        let twelve: Vec<AvatarId> = (1..=12).map(AvatarId).collect();
        let thirteen: Vec<AvatarId> = (1..=13).map(AvatarId).collect();
        assert_eq!(check_show_avatars(&twelve, |_| true), Ok(()));
        assert_eq!(check_show_avatars(&thirteen, |_| true), Err(Retcode::FAIL));
    }

    #[test]
    fn a_seventeenth_name_card_is_refused() {
        let unlocked: BTreeSet<ItemId> = cards(1..=20).into_iter().collect();
        assert_eq!(check_show_name_cards(&cards(1..=16), &unlocked), Ok(()));
        let seventeen = check_show_name_cards(&cards(1..=17), &unlocked);
        assert_eq!(seventeen, Err(Retcode::FAIL));
    }

    #[test]
    fn a_repeated_or_locked_name_card_cannot_be_shown() {
        let unlocked = BTreeSet::from([ItemId(210_001), ItemId(210_002)]);

        let locked = check_show_name_cards(&[ItemId(210_001), ItemId(210_009)], &unlocked);
        let repeated = check_show_name_cards(&[ItemId(210_001), ItemId(210_001)], &unlocked);

        assert_eq!(locked, Err(Retcode::NAME_CARD_NOT_UNLOCKED));
        assert_eq!(repeated, Err(Retcode::SOCIAL_UPDATE_SHOW_LIST_REPEAT_ID));
    }

    #[test]
    fn a_stored_showcase_is_echoed_and_announced() {
        let (mut world, player) = world_with_player();
        let profile = Profile {
            name_cards: BTreeSet::from([ItemId(210_001), ItemId(210_002)]),
            ..Profile::default()
        };
        world.entity_mut(player).insert(profile);
        let req = UpdatePlayerShowNameCardListReq {
            show_name_card_id_list: vec![210_002, 210_001],
            ..UpdatePlayerShowNameCardListReq::default()
        };
        let locked = UpdatePlayerShowNameCardListReq {
            show_name_card_id_list: vec![210_003],
            ..UpdatePlayerShowNameCardListReq::default()
        };

        let rsp = on_update_show_name_cards(&mut world, &ctx(player), req);
        let refused = on_update_show_name_cards(&mut world, &ctx(player), locked);

        assert_eq!(
            (rsp.retcode, rsp.show_name_card_id_list),
            (0, vec![210_002, 210_001])
        );
        assert_eq!(refused.retcode, Retcode::NAME_CARD_NOT_UNLOCKED.0);
        let showcase = world.get::<Showcase>(player).unwrap();
        assert_eq!(showcase.name_cards, [ItemId(210_002), ItemId(210_001)]);
        assert_eq!(showcase.avatar_details, Visibility::Hidden);
        assert_eq!(changes(&mut world), 1);
    }

    #[test]
    fn a_show_avatar_info_carries_the_avatar_its_weapon_and_the_max_stamina() {
        let (mut world, player) = world_with_avatars(&[AMBER]);
        let avatar = avatar::by_id(&world, player, AMBER).unwrap();
        let fetter = avatar::AvatarFetter {
            level: 4,
            exp: 500,
            rewarded: BTreeSet::from([2]),
        };
        world.entity_mut(avatar).insert(fetter);

        let info = show_avatar_info(&world, player, AMBER).unwrap();

        let full = avatar::avatar_info(&world, avatar).unwrap();
        assert_eq!(info.avatar_id, AMBER.0);
        assert_eq!(info.skill_depot_id, full.skill_depot_id);
        assert_eq!(info.fight_prop_map, full.fight_prop_map);
        assert_eq!(info.prop_map[&4001], full.prop_map[&4001]);
        let max_stamina = prop(&world, player, PlayerProp::MaxStamina);
        let stamina = &info.prop_map[&10010];
        assert_eq!((stamina.r#type, stamina.val), (10010, max_stamina));
        let [equip] = info.equip_list.as_slice() else {
            panic!("one worn weapon expected: {:?}", info.equip_list);
        };
        assert_eq!(equip.item_id, 11_101);
        assert!(matches!(equip.detail, Some(show_equip::Detail::Weapon(_))));
        let fetter = AvatarFetterInfo {
            exp_level: 4,
            ..AvatarFetterInfo::default()
        };
        assert_eq!(info.fetter_info, Some(fetter));
        assert_eq!(show_avatar_info(&world, player, KAEYA), None);
    }

    #[test]
    fn excel_info_copies_each_hash_into_its_own_field() {
        let row = AvatarRow {
            prefab_path_hash: PathHash(1),
            prefab_path_remote_hash: PathHash(2),
            controller_path_hash: PathHash(3),
            controller_path_remote_hash: PathHash(4),
            combat_config_hash: PathHash(5),
            ..AvatarRow::default()
        };

        let info = excel_info(&row);

        let hashes = [
            info.prefab_path_hash,
            info.prefab_path_remote_hash,
            info.controller_path_hash,
            info.controller_path_remote_hash,
            info.combat_config_hash,
        ];
        assert_eq!(hashes, [1, 2, 3, 4, 5]);
    }

    #[test]
    fn a_show_avatar_info_carries_the_avatars_excel_hashes() {
        let (world, player) = world_with_avatars(&[AMBER, KAEYA]);

        let amber = show_avatar_info(&world, player, AMBER).unwrap();
        let kaeya = show_avatar_info(&world, player, KAEYA).unwrap();

        let prefab = |info: ShowAvatarInfo| info.excel_info.unwrap().prefab_path_hash;
        assert_eq!(prefab(amber), u64::from(AMBER.0));
        assert_eq!(prefab(kaeya), u64::from(KAEYA.0));
    }

    #[test]
    fn the_own_showcase_details_list_the_shown_avatars_in_order() {
        let (mut world, player) = world_with_avatars(&[AMBER, KAEYA]);
        let showcase = Showcase {
            avatars: vec![KAEYA, AMBER],
            ..Showcase::default()
        };
        world.entity_mut(player).insert(showcase);
        let req = GetFriendShowAvatarInfoReq {
            uid: UID.0,
            ..GetFriendShowAvatarInfoReq::default()
        };

        on_get_show_avatar_info(&mut world, &ctx(player), req);

        let rsp = show_avatar_rsp(&mut world);
        let shown: Vec<u32> = rsp
            .show_avatar_info_list
            .iter()
            .map(|info| info.avatar_id)
            .collect();
        assert_eq!((rsp.retcode, rsp.uid), (0, UID.0));
        assert_eq!(shown, [KAEYA.0, AMBER.0]);
    }

    #[test]
    fn a_shown_avatar_that_cannot_be_filled_fails_the_own_details() {
        let (mut world, player) = world_with_avatars(&[AMBER]);
        let showcase = Showcase {
            avatars: vec![KAEYA],
            ..Showcase::default()
        };
        world.entity_mut(player).insert(showcase);
        let req = GetFriendShowAvatarInfoReq {
            uid: UID.0,
            ..GetFriendShowAvatarInfoReq::default()
        };

        on_get_show_avatar_info(&mut world, &ctx(player), req);

        assert_eq!(show_avatar_rsp(&mut world).retcode, Retcode::FAIL.0);
    }

    #[test]
    fn the_published_show_avatars_leave_out_one_not_owned() {
        let (mut world, player) = world_with_avatars(&[AMBER, KAEYA]);
        let showcase = Showcase {
            avatars: vec![KAEYA, AvatarId(10_000_099), AMBER],
            ..Showcase::default()
        };
        world.entity_mut(player).insert(showcase);

        let published = show_avatar_info_list(&world, player);

        let ids: Vec<u32> = published.iter().map(|info| info.avatar_id).collect();
        assert_eq!(ids, [KAEYA.0, AMBER.0]);
        assert_eq!(
            published[1],
            show_avatar_info(&world, player, AMBER).unwrap()
        );
    }

    #[test]
    fn the_published_show_avatars_keep_one_that_cannot_be_filled_partly_filled() {
        let (mut world, player) = world_with_avatars(&[AMBER, KAEYA]);
        let kaeya = avatar::by_id(&world, player, KAEYA).unwrap();
        world.entity_mut(kaeya).remove::<AvatarCore>();
        let showcase = Showcase {
            avatars: vec![KAEYA, AMBER],
            ..Showcase::default()
        };
        world.entity_mut(player).insert(showcase);

        let published = show_avatar_info_list(&world, player);

        let partly = ShowAvatarInfo {
            avatar_id: KAEYA.0,
            ..ShowAvatarInfo::default()
        };
        assert_eq!(published.len(), 2);
        assert_eq!(published[0], partly);
        assert_eq!(published[1].avatar_id, AMBER.0);
    }

    #[test]
    fn a_friend_avatar_ask_is_too_soon_until_the_limit_has_passed() {
        let last = UnixMillis(10_000);

        assert!(asked_too_soon(last, UnixMillis(10_499), 500));
        assert!(!asked_too_soon(last, UnixMillis(10_500), 500));
        assert!(!asked_too_soon(last, UnixMillis(10_000), 0));
        assert!(!asked_too_soon(
            UnixMillis(0),
            UnixMillis(1_795_003_200_000),
            500
        ));
    }

    #[test]
    fn another_players_details_ask_multi_then_refuse_a_second_ask_within_the_limit() {
        let (mut world, player) = world_with_player();
        world.insert_resource(ask_limit_data(500));
        let req = || GetFriendShowAvatarInfoReq {
            uid: OTHER.0,
            ..GetFriendShowAvatarInfoReq::default()
        };

        on_get_show_avatar_info(&mut world, &ctx(player), req());
        let first = calls(&mut world);
        let answered_at_once = packets(&mut world);
        on_get_show_avatar_info(&mut world, &ctx(player), req());
        let refused = show_avatar_rsp(&mut world);
        let refused_calls = calls(&mut world);
        let later = UnixMillis(1_795_003_200_500);
        world.resource_mut::<WallClock>().set(later);
        on_get_show_avatar_info(&mut world, &ctx(player), req());
        let again = calls(&mut world);

        let asked = |calls: Vec<call::SocialCall>| -> Vec<SocialRequest> {
            calls.into_iter().map(|call| call.request).collect()
        };
        let ask = SocialRequest::ShowAvatars { of: OTHER };
        assert_eq!(asked(first), std::slice::from_ref(&ask));
        assert!(answered_at_once.is_empty());
        let frequently = Retcode::REQ_FRIEND_AVATAR_FREQUENTLY.0;
        assert_eq!((refused.retcode, refused.uid), (frequently, 0));
        assert!(refused_calls.is_empty());
        assert_eq!(asked(again), [ask]);
    }

    #[test]
    fn multis_answer_becomes_the_details_or_its_refusal() {
        let (mut world, player) = world_with_player();
        let info = ShowAvatarInfo {
            avatar_id: AMBER.0,
            ..ShowAvatarInfo::default()
        };
        let request = SocialRequest::ShowAvatars { of: OTHER };
        let shown = Ok(SocialReply::ShowAvatars(vec![info.clone()]));
        let hidden = Err(Retcode::PLAYER_NOT_SHOW_AVATAR);

        on_social_reply(
            &mut world,
            player,
            Some(ctx(player)),
            request.clone(),
            shown,
        );
        let shown = show_avatar_rsp(&mut world);
        on_social_reply(&mut world, player, Some(ctx(player)), request, hidden);
        let hidden = show_avatar_rsp(&mut world);

        assert_eq!((shown.retcode, shown.uid), (0, OTHER.0));
        assert_eq!(shown.show_avatar_info_list, [info]);
        let not_shown = Retcode::PLAYER_NOT_SHOW_AVATAR.0;
        assert_eq!((hidden.retcode, hidden.uid), (not_shown, OTHER.0));
        assert!(hidden.show_avatar_info_list.is_empty());
    }
}
