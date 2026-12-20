//! The 7.3 pack has the item cards but no rows for the current event wishes.

use open_shen_types::ItemId;

use crate::excel::gacha::{
    GachaBannerRow, GachaItemParentType, GachaItemType, GachaPoolRow, GachaSchedule, GachaType,
    GachaUpRow,
};

const STANDARD_POOL: u32 = 22;

// The two card ranges in the 7.3 MaterialExcelConfigData GainAvatar entries.
// Compare by avatar, but keep the overlay's item ID for rolls and rate-ups.
fn avatar_id(id: u32) -> u32 {
    match id {
        1001..=1099 => 10_000_000 + (id - 1000),
        4100..=4150 => 10_000_000 + (id - 4000),
        _ => id,
    }
}

fn is_starter(row: &GachaPoolRow) -> bool {
    row.item_type.is_avatar()
        && STARTER_CARDS
            .iter()
            .any(|&card| avatar_id(card) == avatar_id(row.item_id.0))
}

fn pool_item(pool: &[GachaPoolRow], id: u32, avatar: bool) -> Option<ItemId> {
    pool.iter()
        .find(|row| {
            row.item_id.0 == id
                || (avatar
                    && row.item_type.is_avatar()
                    && avatar_id(row.item_id.0) == avatar_id(id))
        })
        .map(|row| row.item_id)
}

const STARTER_CARDS: [u32; 3] = [1006, 1015, 1021];
const NEW_STANDARD_FIVES: &[u32] = &[1079, 4109];
const NEW_STANDARD_FOURS: &[u32] = &[
    1061, 1074, 1076, 1077, 1080, 1081, 1083, 1085, 1088, 1090, 1092, 1097, 4100, 4105, 4108, 4110,
    4113, 4115, 4121, 4124, 4127, 4132, 4137, 4148,
];

struct Wish {
    template: u32,
    panel: u32,
    title: u32,
    schedule: u32,
    fives: &'static [u32],
    fours: &'static [u32],
}

const CHARACTER_FOURS: &[u32] = &[4148, 1074, 1043];
const PHASE_ONE: &[Wish] = &[
    Wish {
        template: 301,
        panel: 319,
        title: 253,
        schedule: 730101,
        fives: &[4149],
        fours: CHARACTER_FOURS,
    },
    Wish {
        template: 302,
        panel: 320,
        title: 254,
        schedule: 730102,
        fives: &[4147],
        fours: CHARACTER_FOURS,
    },
    Wish {
        template: 303,
        panel: 321,
        title: 21,
        schedule: 730103,
        fives: &[15517, 12517],
        fours: &[15437, 11405, 12405, 13407, 14403],
    },
];

// Keep the second phase closed until both four-star lineups are published.
const SECOND_CHARACTERS: &[u32] = &[];
const SECOND_WEAPONS: &[u32] = &[];
const PHASE_TWO: &[Wish] = &[
    Wish {
        template: 301,
        panel: 322,
        title: 246,
        schedule: 730201,
        fives: &[4131],
        fours: SECOND_CHARACTERS,
    },
    Wish {
        template: 302,
        panel: 323,
        title: 244,
        schedule: 730202,
        fives: &[4128],
        fours: SECOND_CHARACTERS,
    },
    Wish {
        template: 303,
        panel: 324,
        title: 21,
        schedule: 730203,
        fives: &[14523, 12515],
        fours: SECOND_WEAPONS,
    },
];

/// China server time, 2026-12-16 11:00 until the 2027-01-05 18:00 rotation.
const BEGIN: u32 = 1_797_390_000;
const ROTATION: u32 = 1_799_143_200;
/// Provisional end, 2027-01-26 15:00 China server time.
const END: u32 = 1_800_946_800;

pub(super) fn supplement(banners: &mut Vec<GachaBannerRow>, pools: &mut Vec<GachaPoolRow>) {
    if !banners
        .iter()
        .any(|row| row.gacha_type == GachaType::Standard && row.pool_id == STANDARD_POOL)
    {
        return;
    }

    let mut standard: Vec<_> = pools
        .iter()
        .copied()
        .filter(|row| row.pool_id == STANDARD_POOL)
        .collect();
    if standard.is_empty() {
        return;
    }
    let existing = standard.len();
    add_items(
        &mut standard,
        STANDARD_POOL,
        GachaItemType::AvatarS5,
        NEW_STANDARD_FIVES,
    );
    add_items(
        &mut standard,
        STANDARD_POOL,
        GachaItemType::AvatarS4,
        NEW_STANDARD_FOURS,
    );
    pools.extend_from_slice(&standard[existing..]);

    for (begin, end, wishes) in [(BEGIN, ROTATION, PHASE_ONE), (ROTATION, END, PHASE_TWO)] {
        if wishes.iter().all(|wish| !wish.fours.is_empty()) {
            add_phase(banners, pools, &standard, wishes, begin, end);
        }
    }
}

fn add_phase(
    banners: &mut Vec<GachaBannerRow>,
    pools: &mut Vec<GachaPoolRow>,
    standard: &[GachaPoolRow],
    wishes: &[Wish],
    begin: u32,
    end: u32,
) {
    for wish in wishes {
        if banners.iter().any(|row| row.id == wish.panel)
            || pools.iter().any(|row| row.pool_id == wish.panel)
        {
            continue;
        }
        let Some(template) = banners.iter().find(|row| row.id == wish.template) else {
            continue;
        };
        let weapon = template.gacha_type == GachaType::ActivityWeapon;
        let pool = wish.pool(standard, weapon);
        let row = wish.banner(template, &pool, weapon, begin, end);
        pools.extend(pool);
        banners.push(row);
    }
}

impl Wish {
    fn banner(
        &self,
        template: &GachaBannerRow,
        pool: &[GachaPoolRow],
        weapon: bool,
        begin: u32,
        end: u32,
    ) -> GachaBannerRow {
        let mut row = template.clone();
        row.id = self.panel;
        row.pool_id = self.panel;
        row.prefab_path = format!("GachaShowPanel_A{}", self.panel);
        row.preview_prefab_path = format!("UI_Tab_{}", row.prefab_path);
        row.title_textmap = format!("UI_GACHA_SHOW_PANEL_A0{}_TITLE", self.title);
        row.permanent_schedule_id = None;
        row.default_schedule = Some(GachaSchedule { id: self.schedule, begin, end });

        let prob = if weapon { 750 } else { 500 };
        let up = |rarity, items: &[u32]| GachaUpRow {
            rarity,
            prob,
            items: items
                .iter()
                .map(|&id| pool_item(pool, id, !weapon).unwrap_or(ItemId(id)))
                .collect(),
        };
        row.up = vec![
            up(GachaItemParentType::S5, self.fives),
            up(GachaItemParentType::S4, self.fours),
        ];
        row.display_up4 = row.up[1].items.clone();
        if weapon {
            row.display_up4.truncate(1);
        }
        row
    }

    fn pool(&self, standard: &[GachaPoolRow], weapon: bool) -> Vec<GachaPoolRow> {
        let (five, four) = if weapon {
            (GachaItemType::WeaponS5, GachaItemType::WeaponS4)
        } else {
            (GachaItemType::AvatarS5, GachaItemType::AvatarS4)
        };
        let mut pool: Vec<_> = standard
            .iter()
            .filter(|row| !is_starter(row))
            .filter(|row| {
                row.item_type.rarity() != GachaItemParentType::S5 || row.item_type == five
            })
            .map(|row| GachaPoolRow { pool_id: self.panel, ..*row })
            .collect();
        add_items(&mut pool, self.panel, five, self.fives);
        add_items(&mut pool, self.panel, four, self.fours);
        pool
    }
}

fn add_items(pool: &mut Vec<GachaPoolRow>, pool_id: u32, item_type: GachaItemType, items: &[u32]) {
    for &id in items {
        let item_id = ItemId(id);
        if pool_item(pool, id, item_type.is_avatar()).is_none() {
            pool.push(GachaPoolRow {
                pool_id,
                item_id,
                item_type,
                weight: 1,
                flash_card_prob: 0,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn avatar(id: u32, item_type: GachaItemType) -> GachaPoolRow {
        GachaPoolRow {
            pool_id: STANDARD_POOL,
            item_id: ItemId(id),
            item_type,
            weight: 17,
            flash_card_prob: 0,
        }
    }

    #[test]
    fn event_pools_exclude_starters_in_both_forms() {
        for id in [1006, 1015, 1021, 10000006, 10000015, 10000021] {
            let starter = avatar(id, GachaItemType::AvatarS4);
            for wish in PHASE_ONE {
                let pool = wish.pool(&[starter], wish.template == 303);
                assert!(!pool.iter().any(|row| row.item_id == starter.item_id));
            }
        }
    }

    #[test]
    fn bare_avatars_keep_their_weight_and_id_when_adding_standard_and_featured_cards() {
        use GachaItemType::{AvatarS4, AvatarS5};
        let mut pool = vec![
            avatar(10000079, AvatarS5),
            avatar(10000148, AvatarS4),
            avatar(10000149, AvatarS5),
        ];
        add_items(&mut pool, STANDARD_POOL, AvatarS5, NEW_STANDARD_FIVES);
        add_items(&mut pool, STANDARD_POOL, AvatarS4, NEW_STANDARD_FOURS);
        let event = PHASE_ONE[0].pool(&pool, false);
        for rows in [&pool, &event] {
            for card in [1079, 4148, 4149] {
                let id = avatar_id(card);
                assert_eq!(pool_item(rows, card, true), Some(ItemId(id)));
                assert!(!rows.iter().any(|row| row.item_id == ItemId(card)));
                assert_eq!(
                    rows.iter()
                        .find(|row| row.item_id == ItemId(id))
                        .unwrap()
                        .weight,
                    17
                );
            }
        }
    }
}
