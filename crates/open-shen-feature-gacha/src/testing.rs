//! Test-only gacha tables over made-up items, and a `Harness` with one restored player.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_player_core::avatar::{self, AddNotify, AvatarDepots, TalentId};
use open_shen_player_core::basic::open_state;
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::basic::set_prop;
use open_shen_player_core::intent::RequestSave;
use open_shen_player_core::item::{self, ActionReason};
use open_shen_proto::Packet;
use open_shen_proto::game::ActionReasonType;
use open_shen_resources::{
    AvatarCardChangeRow, AvatarCardRepeat, AvatarRow, AvatarSkillDepotRow, AvatarTables,
    AvatarTalentRow, ConstValueRow, ConstValues, GachaBannerRow, GachaItemType, GachaNewbieCost,
    GachaPoolRow, GachaProbRow, GachaProbRuleRow, GachaRadianceRow, GachaRestrictRow, GachaRuleRow,
    GachaTables, GachaTokenDropRow, GachaType, GachaUpRow, GachaWishRow, GuaranteeKind,
    GuaranteeReset, ItemLimitKey, ItemLimitRefresh, ItemLimits, ItemTables, ItemUse, ItemUseOp,
    MaterialRow, MaterialType, MultiTable, OpenStateRow, OutputLimit, QualityType, ResourcePack,
    Table, TokenOutcome, WeaponRow, WeaponTables,
};
use open_shen_types::{
    AvatarId, ClientSeq, ItemCount, ItemId, ItemLimitType, ItemType, SkillDepotId, Uid, UnixMillis,
};

use crate::banner::{RawBannerEntry, apply_banner_windows};
use crate::handlers::OPEN_STATE_GACHA;
use crate::state::GachaState;
use crate::types::Rarity;
use crate::wish::GachaPulled;
use crate::wish::history::{AppendGachaRecords, IssueAuthkey};

pub(crate) const UID: Uid = Uid(10001);
/// 2026-11-18 12:00 UTC.
pub(crate) const NOW: UnixMillis = UnixMillis(1_795_003_200_000);
pub(crate) const BEGIN: UnixMillis = UnixMillis(NOW.0 - 86_400_000);
pub(crate) const END: UnixMillis = UnixMillis(NOW.0 + 86_400_000);
pub(crate) const SCHEDULE: u32 = 10;

pub(crate) const FATE: ItemId = ItemId(223);
pub(crate) const STARGLITTER: ItemId = ItemId(221);
pub(crate) const STARDUST: ItemId = ItemId(222);
pub(crate) const STELLA: ItemId = ItemId(104_300);

pub(crate) const PROMO: ItemId = ItemId(10_000_089);
pub(crate) const STANDARD_FIVE: ItemId = ItemId(10_000_003);
pub(crate) const FOUR_UP: ItemId = ItemId(10_000_050);
pub(crate) const FOUR: ItemId = ItemId(10_000_031);
const AVATARS: [ItemId; 4] = [PROMO, STANDARD_FIVE, FOUR_UP, FOUR];
/// Gains `PROMO` at level 15, as 7.2's 3004 gains Ayaka, below `card(PROMO)` on purpose.
pub(crate) const LEVELLED_CARD: ItemId = ItemId(1001);
const BLADE: ItemId = ItemId(11_101);
pub(crate) const WEAPON_UP: [ItemId; 2] = [ItemId(11_501), ItemId(11_502)];
pub(crate) const OTHER_FIVE_WEAPON: ItemId = ItemId(11_503);
const FOUR_WEAPON: ItemId = ItemId(11_401);
const THREE_WEAPON: ItemId = ItemId(11_301);

/// An avatar's constellation item: its id plus 900000.
pub(crate) fn constellation(avatar: ItemId) -> ItemId {
    ItemId(avatar.0 % 1000 + 900_000)
}

/// An avatar's `MATERIAL_AVATAR` card: its id plus 1000, as 7.2's 1036 for Chongyun.
pub(crate) fn card(avatar: ItemId) -> ItemId {
    ItemId(avatar.0 % 1000 + 1000)
}

/// The character event banner, published rates and fan-made radiance.
pub(crate) const CHARACTER: u32 = 1001;
/// Character event wish-2, sharing `CHARACTER`'s pity, its own rule under `SPECIAL_RULE`.
pub(crate) const SPECIAL: u32 = 1002;
/// Twenty wishes, ten at a time, the first ten for 8 fates, `FOUR_UP` on the tenth.
pub(crate) const NEWBIE: u32 = 1004;
/// `NEWBIE`'s and `STANDARD`'s schedule ids in `permanent_pack`.
pub(crate) const NEWBIE_SCHEDULE: u32 = 803;
pub(crate) const STANDARD_SCHEDULE: u32 = 893;
/// The five-star guarantee rule of `CHARACTER`, reset on a schedule change.
pub(crate) const FIVE_STAR_RULE: u32 = 1;
/// The 301 and 400 rows' general daily limit, where the pack's is 2000.
pub(crate) const RESTRICT_LIMIT: u32 = 12;
/// `SPECIAL`'s copy of the five-star rule under another id, which never counts with a 301 open.
pub(crate) const SPECIAL_RULE: u32 = 2;
/// `NEWBIE`'s `SPECIFIED_COUNT` rule: `FOUR_UP` on the tenth pull.
pub(crate) const BEGINNER_RULE: u32 = 3;
pub(crate) const WEAPON: u32 = 2001;
pub(crate) const STANDARD: u32 = 3001;
/// The chronicled wish: `CHARACTER`'s row under the 7.2 type 500, its own pity.
pub(crate) const CHRONICLED: u32 = 5001;
/// Always the promotional five-star, won.
pub(crate) const SURE_PROMO: u32 = 4001;
/// Always the promotional five-star, by Capturing Radiance.
pub(crate) const SURE_RADIANCE: u32 = 4002;
/// Always `FOUR`, won.
pub(crate) const SURE_FOUR: u32 = 4003;
/// Its up item is outside its pool, so it never loads.
pub(crate) const BROKEN: u32 = 9001;
/// A gacha type neither 3.4 nor the 7.2 client names.
pub(crate) const UNKNOWN_TYPE: u32 = 9002;

fn material(id: ItemId) -> MaterialRow {
    MaterialRow {
        id,
        item_type: ItemType::Material,
        stack_limit: 9999,
        ..MaterialRow::default()
    }
}

fn card_row(id: ItemId, avatar: ItemId, level: &str) -> MaterialRow {
    let gain = ItemUse {
        use_op: ItemUseOp::GainAvatar,
        use_param: vec![avatar.0.to_string(), level.to_owned()],
    };
    MaterialRow {
        material_type: MaterialType::Avatar,
        use_on_gain: true,
        item_use: vec![gain],
        ..material(id)
    }
}

fn avatar_tables() -> AvatarTables {
    let avatars = [
        (PROMO, QualityType::Orange),
        (STANDARD_FIVE, QualityType::Orange),
        (FOUR_UP, QualityType::Purple),
        (FOUR, QualityType::Purple),
    ];
    let depot = |avatar: ItemId| SkillDepotId(avatar.0 % 1000);
    let talents = |avatar: ItemId| (1..=6).map(move |at| avatar.0 % 1000 * 10 + at);
    let rows = avatars.map(|(id, quality_type)| AvatarRow {
        id: AvatarId(id.0),
        quality_type,
        skill_depot_id: depot(id),
        initial_weapon: BLADE,
        ..AvatarRow::default()
    });

    let depots = avatars.map(|(id, _)| AvatarSkillDepotRow {
        id: depot(id),
        talents: talents(id).collect(),
        ..AvatarSkillDepotRow::default()
    });

    let talent_rows = avatars.iter().flat_map(|&(id, _)| {
        talents(id).map(move |talent_id| AvatarTalentRow {
            talent_id,
            main_cost_item_id: constellation(id),
            main_cost_item_count: 1,
            ..AvatarTalentRow::default()
        })
    });

    let gacha_state = OpenStateRow { id: OPEN_STATE_GACHA.0, ..OpenStateRow::default() };

    AvatarTables {
        avatars: Table::from_rows("avatars", rows.into()).unwrap(),
        skill_depots: Table::from_rows("depots", depots.into()).unwrap(),
        talents: Table::from_rows("talents", talent_rows.collect()).unwrap(),
        open_states: Table::from_rows("open states", vec![gacha_state]).unwrap(),
        ..AvatarTables::default()
    }
}

fn item_tables() -> ItemTables {
    let mut materials = vec![FATE, STARGLITTER, STARDUST, STELLA];
    materials.extend(AVATARS.map(constellation));
    let mut rows: Vec<MaterialRow> = materials.into_iter().map(material).collect();
    rows.extend(AVATARS.map(|avatar| card_row(card(avatar), avatar, "")));
    rows.push(card_row(LEVELLED_CARD, PROMO, "15"));
    let constant = |name: &str, value: [&str; 6]| ConstValueRow {
        name: name.to_owned(),
        value: value.map(str::to_owned).into(),
    };

    let constants = vec![
        constant(
            "CONST_VALUE_RARE_GROWTH_PARAM",
            ["5", "225", "104300", "7016", "6", ""],
        ),
        constant(
            "CONST_VALUE_GACHA_GUARANTEE_START_COEFFICIENT",
            ["0.44", "", "", "", "", ""],
        ),
        constant(
            "CONST_VALUE_GACHA_GUARANTEE_INCREASE_COEFFICIENT",
            ["10", "", "", "", "", ""],
        ),
        constant(
            "CONST_VALUE_GACHA_DYNAMIC_UP_BASE",
            ["3", "", "", "", "", ""],
        ),
    ];

    ItemTables {
        materials: Table::from_rows("materials", rows).unwrap(),
        const_values: ConstValues::from_rows("constants", constants).unwrap(),
        ..ItemTables::default()
    }
}

fn weapon_tables() -> WeaponTables {
    let weapons = [
        BLADE,
        WEAPON_UP[0],
        WEAPON_UP[1],
        OTHER_FIVE_WEAPON,
        FOUR_WEAPON,
        THREE_WEAPON,
    ];
    let rows = weapons.map(|id| WeaponRow { id, ..WeaponRow::default() });

    WeaponTables {
        weapons: Table::from_rows("weapons", rows.into()).unwrap(),
        ..WeaponTables::default()
    }
}

/// Five-stars walk first, then four-stars.
///
/// Both soften, three-stars fill the rest.
fn prob(item_type: GachaItemType, base: u32) -> GachaProbRow {
    let rarity = item_type.rarity();
    GachaProbRow {
        item_type,
        priority: match rarity {
            Rarity::S5 => 1,
            Rarity::S4 => 10,
            Rarity::S3 => 100,
        },
        base,
        guaranteed: rarity != Rarity::S3,
        start: 0,
        inc: 0,
    }
}

fn pooled(pool_id: u32, item_id: ItemId, item_type: GachaItemType) -> GachaPoolRow {
    GachaPoolRow {
        pool_id,
        item_id,
        item_type,
        weight: 1,
        flash_card_prob: 0,
    }
}

fn up(rarity: Rarity, prob: u32, items: &[ItemId]) -> GachaUpRow {
    GachaUpRow { rarity, prob, items: items.to_vec() }
}

fn banner(id: u32, gacha_type: GachaType, pool_id: u32, prob_rule_id: u32) -> GachaBannerRow {
    GachaBannerRow {
        id,
        gacha_type,
        sort_id: id,
        cost_item_id: FATE,
        cost_item_num: 1,
        pool_id,
        prob_rule_id,
        up: Vec::new(),
        rules: Vec::new(),
        display_up4: Vec::new(),
        prefab_path: "GachaShowPanel_A022".to_owned(),
        preview_prefab_path: "UI_Tab_GachaShowPanel_A022".to_owned(),
        title_textmap: format!("UI_GACHA_SHOW_PANEL_A{id}_TITLE"),
        record_url: "http://localhost:8080/gacha/record?s={schedule}&t={type}".to_owned(),
        prob_url: "http://localhost:8080/gacha/details?banner={banner}&up5={up5}&up4={up4}"
            .to_owned(),
        newbie: None,
        permanent_schedule_id: None,
    }
}

fn rule(id: u32, kind: GuaranteeKind, times: u32, reset: GuaranteeReset) -> GachaRuleRow {
    GachaRuleRow {
        id,
        priority: id,
        kind,
        times,
        item: None,
        rarity: None,
        item_types: Vec::new(),
        parent_type_weights: Vec::new(),
        reset,
    }
}

fn banners() -> Vec<GachaBannerRow> {
    let character = GachaBannerRow {
        up: vec![
            up(Rarity::S5, 500, &[PROMO]),
            up(Rarity::S4, 500, &[FOUR_UP]),
        ],
        rules: vec![FIVE_STAR_RULE],
        display_up4: vec![FOUR_UP],
        ..banner(CHARACTER, GachaType::ActivityAvatar, 1, 1)
    };

    let special = GachaBannerRow {
        id: SPECIAL,
        gacha_type: GachaType::SpecialActivityAvatar,
        rules: vec![SPECIAL_RULE],
        ..character.clone()
    };

    let chronicled = GachaBannerRow {
        id: CHRONICLED,
        gacha_type: GachaType::ActivityCity,
        ..character.clone()
    };

    let weapon = GachaBannerRow {
        up: vec![up(Rarity::S5, 750, &WEAPON_UP)],
        ..banner(WEAPON, GachaType::ActivityWeapon, 2, 2)
    };

    let sure = |id, prob, rarity, item, rule| GachaBannerRow {
        up: vec![up(rarity, prob, &[item])],
        ..banner(id, GachaType::ActivityAvatar, 1, rule)
    };

    let newbie = GachaBannerRow {
        rules: vec![BEGINNER_RULE],
        newbie: Some(GachaNewbieCost {
            single_cost_item_id: FATE,
            single_cost_item_num: 1,
            ten_cost_item_id: FATE,
            ten_cost_item_num: 10,
            first_ten_cost_item_id: FATE,
            first_ten_cost_item_num: 8,
            gacha_times_limit: 20,
        }),
        ..banner(NEWBIE, GachaType::Newbie, 1, 1)
    };

    let broken = GachaBannerRow {
        up: vec![up(Rarity::S5, 500, &[WEAPON_UP[0]])],
        ..banner(BROKEN, GachaType::ActivityAvatar, 1, 1)
    };

    vec![
        character,
        special,
        chronicled,
        newbie,
        weapon,
        banner(STANDARD, GachaType::Standard, 1, 1),
        sure(SURE_PROMO, 1000, Rarity::S5, PROMO, 4),
        sure(SURE_RADIANCE, 0, Rarity::S5, PROMO, 4),
        sure(SURE_FOUR, 1000, Rarity::S4, FOUR, 5),
        broken,
        banner(UNKNOWN_TYPE, GachaType::Unknown, 1, 1),
    ]
}

fn prob_rules() -> Vec<GachaProbRuleRow> {
    let radiance = |chance| GachaRadianceRow {
        chance_by_streak: vec![chance],
        source: "Recovered".to_owned(),
    };
    let prob_rule = |id, item_types, radiance| GachaProbRuleRow { id, item_types, radiance };

    vec![
        prob_rule(
            1,
            vec![
                prob(GachaItemType::AvatarS5, 60),
                prob(GachaItemType::AvatarS4, 255),
                prob(GachaItemType::WeaponS4, 255),
                prob(GachaItemType::WeaponS3, 9430),
            ],
            Some(radiance(1000)),
        ),
        prob_rule(
            2,
            vec![
                prob(GachaItemType::WeaponS5, 70),
                prob(GachaItemType::WeaponS4, 600),
                prob(GachaItemType::WeaponS3, 9330),
            ],
            None,
        ),
        prob_rule(
            4,
            vec![prob(GachaItemType::AvatarS5, 10_000)],
            Some(radiance(10_000)),
        ),
        prob_rule(5, vec![prob(GachaItemType::AvatarS4, 10_000)], None),
    ]
}

fn gacha_tables() -> GachaTables {
    let pools = vec![
        pooled(1, PROMO, GachaItemType::AvatarS5),
        pooled(1, STANDARD_FIVE, GachaItemType::AvatarS5),
        pooled(1, FOUR_UP, GachaItemType::AvatarS4),
        pooled(1, FOUR, GachaItemType::AvatarS4),
        pooled(1, FOUR_WEAPON, GachaItemType::WeaponS4),
        pooled(1, THREE_WEAPON, GachaItemType::WeaponS3),
        pooled(2, WEAPON_UP[0], GachaItemType::WeaponS5),
        pooled(2, WEAPON_UP[1], GachaItemType::WeaponS5),
        pooled(2, OTHER_FIVE_WEAPON, GachaItemType::WeaponS5),
        pooled(2, FOUR_WEAPON, GachaItemType::WeaponS4),
        pooled(2, THREE_WEAPON, GachaItemType::WeaponS3),
    ];

    let five_star = |id| GachaRuleRow {
        rarity: Some(Rarity::S5),
        ..rule(
            id,
            GuaranteeKind::NCount,
            90,
            GuaranteeReset::ScheduleChange,
        )
    };

    let beginner = GachaRuleRow {
        item: Some(FOUR_UP),
        ..rule(
            BEGINNER_RULE,
            GuaranteeKind::SpecifiedCount,
            10,
            GuaranteeReset::Never,
        )
    };

    let rules = vec![five_star(FIVE_STAR_RULE), five_star(SPECIAL_RULE), beginner];
    let wishes = vec![GachaWishRow {
        gacha_type: GachaType::ActivityWeapon,
        wish_parent_type: Rarity::S5,
        wish_max_progress: 1,
    }];

    let token = |id, item_type, outcome, item, count| GachaTokenDropRow {
        id,
        item_type,
        outcome,
        items: vec![ItemCount { item, count }],
    };

    let tokens = vec![
        token(
            1,
            GachaItemType::AvatarS5,
            Some(TokenOutcome::Maxed),
            STARGLITTER,
            25,
        ),
        token(2, GachaItemType::AvatarS5, None, STARGLITTER, 10),
        token(
            3,
            GachaItemType::AvatarS4,
            Some(TokenOutcome::Maxed),
            STARGLITTER,
            5,
        ),
        token(4, GachaItemType::AvatarS4, None, STARGLITTER, 2),
        token(5, GachaItemType::WeaponS3, None, STARDUST, 15),
    ];

    let restrict =
        |gacha_type, general_limit_count| GachaRestrictRow { gacha_type, general_limit_count };
    let restricts = vec![restrict(301, RESTRICT_LIMIT), restrict(400, RESTRICT_LIMIT)];

    GachaTables {
        banners: Table::from_rows("banners", banners()).unwrap(),
        pools: MultiTable::from_rows("pools", pools),
        prob_rules: Table::from_rows("prob rules", prob_rules()).unwrap(),
        rules: Table::from_rows("rules", rules).unwrap(),
        wishes: Table::from_rows("wishes", wishes).unwrap(),
        token_drops: Table::from_rows("tokens", tokens).unwrap(),
        restricts: Table::from_rows("restricts", restricts).unwrap(),
    }
}

pub(crate) fn test_pack() -> ResourcePack {
    pack_of("7.2.0")
}

/// The 7.3 pack with `banner` on a panel only the 7.3 client has.
pub(crate) fn new_panel_pack(banner: u32) -> ResourcePack {
    let mut pack = pack_of("7.3.0");
    pack.set_gacha(tables_with(|row| {
        if row.id == banner {
            row.prefab_path = "GachaShowPanel_A316".to_owned();
        }
    }));

    pack
}

fn pack_of(version: &str) -> ResourcePack {
    let mut pack = ResourcePack::for_tests(version);
    pack.set_avatar(avatar_tables());
    pack.set_weapon(weapon_tables());
    pack.set_item(item_tables());
    pack.set_gacha(gacha_tables());

    pack
}

/// `test_pack` with a forbidding Starglitter cap of 10 under `GACHA_TOKEN_DROP`.
pub(crate) fn capped_token_pack() -> ResourcePack {
    let key = ItemLimitKey {
        item_type: ItemType::Material,
        index: STARGLITTER.0,
    };

    let capped = OutputLimit {
        refresh: ItemLimitRefresh::Persistent,
        caps: HashMap::from([(key, 10)]),
        forbiddable: HashSet::from([key]),
        ..OutputLimit::default()
    };

    let mut pack = test_pack();
    pack.set_item(ItemTables {
        item_limits: ItemLimits(HashMap::from([(ItemLimitType::GACHA_TOKEN_DROP, capped)])),
        ..item_tables()
    });

    pack
}

/// `test_pack` with `edit` run on every banner row.
pub(crate) fn pack_with(edit: impl Fn(&mut GachaBannerRow)) -> ResourcePack {
    let mut pack = test_pack();
    pack.set_gacha(tables_with(edit));

    pack
}

/// The test gacha tables with `edit` run on every banner row.
pub(crate) fn tables_with(edit: impl Fn(&mut GachaBannerRow)) -> GachaTables {
    let mut tables = gacha_tables();
    let rows = tables.banners.iter().cloned().map(|mut row| {
        edit(&mut row);
        row
    });
    tables.banners = Table::from_rows("banners", rows.collect()).unwrap();

    tables
}

/// `test_pack` with every avatar in pools, up, display lists and rules written as its card.
pub(crate) fn card_pack() -> ResourcePack {
    let as_card = |item: ItemId| {
        if AVATARS.contains(&item) {
            card(item)
        } else {
            item
        }
    };

    let as_cards = |items: &mut [ItemId]| {
        for item in items {
            *item = as_card(*item);
        }
    };

    let mut tables = gacha_tables();
    let pools = tables
        .pools
        .iter()
        .map(|row| GachaPoolRow { item_id: as_card(row.item_id), ..*row });
    tables.pools = MultiTable::from_rows("pools", pools.collect());
    let banners = tables.banners.iter().cloned().map(|mut row| {
        row.up.iter_mut().for_each(|up| as_cards(&mut up.items));
        as_cards(&mut row.display_up4);

        row
    });

    tables.banners = Table::from_rows("banners", banners.collect()).unwrap();
    let rules = tables.rules.iter().cloned().map(|mut rule| {
        rule.item = rule.item.map(as_card);
        rule
    });

    tables.rules = Table::from_rows("rules", rules.collect()).unwrap();

    let mut pack = test_pack();
    pack.set_gacha(tables);

    pack
}

/// `test_pack` with the card change rows for `PROMO` and `FOUR`, and empty avatar
/// token drops.
pub(crate) fn card_change_pack() -> ResourcePack {
    let repeat = |min, max, transfer_items| AvatarCardRepeat {
        repeat_count_min: min,
        repeat_count_max: max,
        transfer_items,
    };

    let row = |avatar: ItemId, glitter: u32| {
        let line = |item, count| ItemCount { item, count };
        let below_six = vec![line(constellation(avatar), 1), line(STARGLITTER, glitter)];
        let maxed = vec![line(STARGLITTER, glitter * 5 / 2)];

        AvatarCardChangeRow {
            avatar_id: AvatarId(avatar.0),
            repeat_transfer_list: vec![
                repeat(1, 1, below_six.clone()),
                repeat(2, 6, below_six),
                repeat(7, 7, maxed),
            ],
        }
    };

    let rows = vec![row(PROMO, 10), row(FOUR, 2)];

    let mut tables = gacha_tables();
    let tokens = tables
        .token_drops
        .iter()
        .filter(|row| !row.item_type.is_avatar());
    tables.token_drops = Table::from_rows("tokens", tokens.cloned().collect()).unwrap();

    let mut pack = test_pack();
    pack.set_avatar(AvatarTables {
        card_changes: Table::from_rows("card changes", rows).unwrap(),
        ..avatar_tables()
    });

    pack.set_gacha(tables);

    pack
}

/// `NEWBIE` and `STANDARD` always open, under their own schedule ids.
pub(crate) fn make_permanent(row: &mut GachaBannerRow) {
    row.permanent_schedule_id = match row.id {
        NEWBIE => Some(NEWBIE_SCHEDULE),
        STANDARD => Some(STANDARD_SCHEDULE),
        _ => None,
    };
}

pub(crate) fn permanent_pack() -> ResourcePack {
    pack_with(make_permanent)
}

/// The entry `schedule` running `banner` from `BEGIN` to `END` for everyone.
pub(crate) fn entry(schedule: u32, banner: u32) -> RawBannerEntry {
    RawBannerEntry {
        id: schedule,
        ref_id: banner,
        begin: BEGIN,
        end: END,
        conditions: Vec::new(),
        payload: Vec::new(),
    }
}

#[derive(Resource, Default)]
pub(crate) struct Pushed {
    pub appends: Vec<AppendGachaRecords>,
    pub authkeys: Vec<IssueAuthkey>,
    pub saves: Vec<Uid>,
    pub pulled: Vec<GachaPulled>,
}

fn pushed(world: &mut World) -> Mut<'_, Pushed> {
    world.get_resource_or_init::<Pushed>()
}

const CAPTURE: Plugin = Plugin {
    name: "test-gacha-capture",
    api: 1,
    build: |r| {
        r.add(crate::PLUGIN);
        r.on_intent::<AppendGachaRecords>(|world, intent| pushed(world).appends.push(intent));
        r.on_intent::<IssueAuthkey>(|world, intent| pushed(world).authkeys.push(intent));
        r.on_intent::<RequestSave>(|world, intent| pushed(world).saves.push(intent.uid));
        r.on_event::<GachaPulled>(|world, pulled| pushed(world).pulled.push(pulled.clone()));
    },
};

pub(crate) struct Harness {
    registry: Arc<Registry>,
    pub world: World,
    react: Schedule,
    pub player: Entity,
}

impl Harness {
    /// A spawned level 30 player, wishes open, no avatars, `banner` as `SCHEDULE`, no packets.
    pub(crate) fn new(banner: u32) -> Self {
        Self::over(test_pack(), &[entry(SCHEDULE, banner)])
    }

    /// As `new`, over `data` with only `entries` in the calendar.
    pub(crate) fn over(data: ResourcePack, entries: &[RawBannerEntry]) -> Self {
        let mut registrar = Registrar::new();
        registrar.add(CAPTURE);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: UID,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(data),
            now: NOW,
        };

        let parts = registry.new_world(&init, &|_| {});
        let mut harness = Self {
            registry,
            world: parts.world,
            react: parts.react,
            player: Entity::PLACEHOLDER,
        };

        harness.player = harness
            .registry
            .restore_player(
                &mut harness.world,
                UID,
                &SaveEnvelope::default(),
                WorldRole::Owner,
            )
            .unwrap();
        set_prop(
            &mut harness.world,
            harness.player,
            PlayerProp::PlayerLevel,
            30,
        );
        open_state::set(&mut harness.world, harness.player, OPEN_STATE_GACHA, 1);
        apply_banner_windows(&mut harness.world, 1, entries.iter().cloned());
        harness.settle();
        harness.sent();

        harness
    }

    pub(crate) fn ctx(&self) -> HandlerCtx {
        HandlerCtx {
            uid: UID,
            player: self.player,
            client_seq: ClientSeq(7),
            sent_ms: None,
        }
    }

    /// Plays as the client of `codec`.
    pub(crate) fn play_as(&mut self, codec: &str) {
        let client = ProtocolVersion(codec.to_owned());
        self.world.entity_mut(self.player).insert(client);
    }

    pub(crate) fn lock_wishes(&mut self) {
        open_state::set(&mut self.world, self.player, OPEN_STATE_GACHA, 0);
        self.settle();
        self.sent();
    }

    pub(crate) fn random(&self) -> u32 {
        self.state().random
    }

    pub(crate) fn state(&self) -> &GachaState {
        self.world.get::<GachaState>(self.player).unwrap()
    }

    pub(crate) fn give(&mut self, item_id: ItemId, count: u32) {
        let line = ItemCount { item: item_id, count };
        let reason = ActionReason::new(ActionReasonType::GM);
        item::grant(&mut self.world, self.player, &[line], reason);
        self.settle();
        self.sent();
    }

    pub(crate) fn count(&self, item_id: ItemId) -> u32 {
        item::count(&self.world, self.player, item_id)
    }

    /// Obtains `avatar` with `talents` constellations unlocked.
    pub(crate) fn own(&mut self, avatar: ItemId, talents: u32) {
        let id = AvatarId(avatar.0);
        avatar::obtain(
            &mut self.world,
            self.player,
            id,
            ActionReasonType::GM,
            AddNotify::Skip,
        );
        let entity = avatar::by_id(&self.world, self.player, id).unwrap();
        let mut depots = self.world.get_mut::<AvatarDepots>(entity).unwrap();
        let current = depots.current;
        let state = depots.depots.entry(current).or_default();
        let first = avatar.0 % 1000 * 10;
        state
            .talents
            .extend((1..=talents).map(|at| TalentId(first + at)));
        self.settle();
        self.sent();
    }

    pub(crate) fn appends(&mut self) -> Vec<AppendGachaRecords> {
        std::mem::take(&mut pushed(&mut self.world).appends)
    }

    pub(crate) fn authkeys(&mut self) -> Vec<IssueAuthkey> {
        std::mem::take(&mut pushed(&mut self.world).authkeys)
    }

    pub(crate) fn pulled(&mut self) -> Vec<GachaPulled> {
        std::mem::take(&mut pushed(&mut self.world).pulled)
    }

    pub(crate) fn saves(&mut self) -> Vec<Uid> {
        std::mem::take(&mut pushed(&mut self.world).saves)
    }

    pub(crate) fn settle(&mut self) {
        let report = settle(
            &mut self.world,
            self.registry.routes(),
            &mut self.react,
            SettleLimits::default(),
        );
        assert!(report.tripped.is_none());
    }

    pub(crate) fn sent(&mut self) -> Vec<Packet> {
        self.world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .map(|outbound| outbound.packet)
            .collect()
    }

    pub(crate) fn sent_of<M: TryFrom<Packet>>(&mut self) -> Vec<M> {
        self.sent()
            .into_iter()
            .filter_map(|packet| M::try_from(packet).ok())
            .collect()
    }
}
