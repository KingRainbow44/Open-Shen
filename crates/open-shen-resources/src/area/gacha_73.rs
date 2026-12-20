//! The 7.3 pack has the item cards but no rows for the current event wishes.

use open_shen_types::ItemId;

use crate::excel::gacha::{
    GachaBannerRow, GachaItemParentType, GachaItemType, GachaPoolRow, GachaSchedule, GachaType,
    GachaUpRow,
};

const STANDARD_POOL: u32 = 22;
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
        let row = wish.banner(template, weapon, begin, end);
        pools.extend(wish.pool(standard, weapon));
        banners.push(row);
    }
}

impl Wish {
    fn banner(
        &self,
        template: &GachaBannerRow,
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
            items: items.iter().copied().map(ItemId).collect(),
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
            .filter(|row| !STARTER_CARDS.contains(&row.item_id.0))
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
        if !pool.iter().any(|row| row.item_id == item_id) {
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
