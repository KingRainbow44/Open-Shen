//! Avatar pool items as their `MATERIAL_AVATAR` cards, the item id the 7.2 client draws.

use open_shen_resources::{ItemUseOp, MaterialRow, MaterialType, ResourcePack};
use open_shen_types::{AvatarId, ItemId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AvatarCard {
    pub card: ItemId,
    pub avatar: AvatarId,
}

/// A card id, or a bare avatar id an older overlay carries; `None` when either side is missing.
pub(crate) fn avatar_card(data: &ResourcePack, item: ItemId) -> Option<AvatarCard> {
    let avatars = &data.avatar().avatars;
    let materials = &data.item().materials;
    if let Some(avatar) = materials.get(item).and_then(gained_avatar) {
        let found = AvatarCard { card: item, avatar };
        return avatars.contains(avatar).then_some(found);
    }

    let avatar = AvatarId(item.0);
    if !avatars.contains(avatar) {
        return None;
    }
    // 7.2's 3004 also gains Ayaka, at level 15; the gacha card is the one without a level.
    let card = materials
        .iter()
        .filter(|row| gained_avatar(row) == Some(avatar) && levelless(row))
        .map(|row| row.id)
        .min()?;

    Some(AvatarCard { card, avatar })
}

/// The id the client is sent: an avatar's card, anything else unchanged.
pub(crate) fn client_item(data: &ResourcePack, item: ItemId) -> ItemId {
    avatar_card(data, item).map_or(item, |found| found.card)
}

/// Official `ITEM_USE_GAIN_AVATAR`: the avatar id, then an initial level, blank for 1.
fn gain_params(row: &MaterialRow) -> Option<&[String]> {
    if row.material_type != MaterialType::Avatar {
        return None;
    }

    let mut uses = row.item_use.iter();
    let gain = uses.find(|item_use| item_use.use_op == ItemUseOp::GainAvatar)?;
    Some(gain.use_param.as_slice())
}

fn gained_avatar(row: &MaterialRow) -> Option<AvatarId> {
    let id = gain_params(row)?.first()?.parse().ok()?;
    Some(AvatarId(id))
}

fn levelless(row: &MaterialRow) -> bool {
    gain_params(row).is_some_and(|params| params.get(1).is_none_or(String::is_empty))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{AvatarAddNotify, DoGachaReq, DoGachaRsp, GachaItem};

    use super::*;
    use crate::testing::*;
    use crate::wish::on_do_gacha;

    fn pull_once(harness: &mut Harness) -> DoGachaRsp {
        harness.give(FATE, 1);

        let ctx = harness.ctx();
        let req = DoGachaReq {
            gacha_times: 1,
            gacha_type: 301,
            gacha_random: harness.random(),
            gacha_schedule_id: SCHEDULE,
            ..DoGachaReq::default()
        };
        let rsp = on_do_gacha(&mut harness.world, &ctx, req);
        harness.settle();

        rsp
    }

    fn drawn(item: &GachaItem) -> u32 {
        item.gacha_item.as_ref().map_or(0, |line| line.item_id)
    }

    fn added_avatar(harness: &mut Harness) -> Option<u32> {
        let added = harness.sent_of::<AvatarAddNotify>();
        let info = added.first()?.avatar.as_ref()?;
        Some(info.avatar_id)
    }

    #[test]
    fn a_card_resolves_to_the_avatar_it_gains() {
        let data = test_pack();

        let found = avatar_card(&data, card(PROMO));

        let expected = AvatarCard {
            card: card(PROMO),
            avatar: AvatarId(PROMO.0),
        };
        assert_eq!(found, Some(expected));
    }

    #[test]
    fn a_bare_avatar_id_resolves_to_its_levelless_card() {
        let data = test_pack();

        let found = avatar_card(&data, PROMO);

        assert!(LEVELLED_CARD < card(PROMO));
        assert_eq!(found.map(|found| found.card), Some(card(PROMO)));
        assert_eq!(client_item(&data, PROMO), card(PROMO));
    }

    #[test]
    fn a_weapon_id_is_sent_as_it_is() {
        let data = test_pack();

        assert_eq!(avatar_card(&data, WEAPON_UP[0]), None);
        assert_eq!(client_item(&data, WEAPON_UP[0]), WEAPON_UP[0]);
    }

    #[test]
    fn an_avatar_id_pool_is_drawn_and_recorded_as_its_card() {
        let mut harness = Harness::new(SURE_PROMO);

        let rsp = pull_once(&mut harness);

        assert_eq!(drawn(&rsp.gacha_item_list[0]), card(PROMO).0);
        assert_eq!(harness.appends()[0].items, [card(PROMO)]);
        assert_eq!(added_avatar(&mut harness), Some(PROMO.0));
    }

    #[test]
    fn a_card_pool_obtains_the_avatar_and_sends_the_card() {
        let mut harness = Harness::over(card_pack(), &[entry(SCHEDULE, SURE_PROMO)]);

        let rsp = pull_once(&mut harness);

        assert_eq!(rsp.retcode, 0);
        let first = &rsp.gacha_item_list[0];
        assert_eq!(drawn(first), card(PROMO).0);
        assert!(first.is_gacha_item_new);
        assert_eq!(harness.appends()[0].items, [card(PROMO)]);
        assert_eq!(harness.count(card(PROMO)), 0);
        assert_eq!(added_avatar(&mut harness), Some(PROMO.0));
    }

    #[test]
    fn a_card_pool_duplicate_still_converts_to_the_constellation_item() {
        let mut harness = Harness::over(card_pack(), &[entry(SCHEDULE, SURE_PROMO)]);
        harness.own(PROMO, 0);

        let rsp = pull_once(&mut harness);

        let first = &rsp.gacha_item_list[0];
        let transfer = first.transfer_items[0].item.as_ref();
        assert_eq!(
            transfer.map(|line| line.item_id),
            Some(constellation(PROMO).0)
        );
        assert!(!first.is_gacha_item_new);
        assert_eq!(harness.count(constellation(PROMO)), 1);
    }
}
