//! Items: stacks, weapons, granting and paying, the store notifies and the items save part.

mod destroy;
mod equipment;
mod exact;
mod exchange;
mod expire;
mod grant;
mod limits;
mod notify;
mod pay;
mod persist;
mod relic;
mod stacks;
mod star;
mod use_item;
mod weapon;

use open_shen_ecs::prelude::*;
use open_shen_ecs::world::WorldInit;
use open_shen_proto::game::check_add_item_exceed_limit_notify::ItemExceedLimitMsgType;
use open_shen_proto::game::{ActionReasonType, Retcode};
use open_shen_resources::{ItemUse, ItemUseOp, ResourcePack};
use open_shen_types::{DropId, ItemId, ItemLimitType, ItemType};
use tracing::warn;

pub use destroy::{DestroyPlan, check_destroy, destroy, on_destroy_material};
pub use equipment::{
    EquipInit, EquipLock, ItemError, Reliquary, TrialEquip, Weapon,
    on_set_is_auto_unlock_specific_equip, set_lock, set_locks,
};
pub(crate) use equipment::{TrialGear, spawn_trial_equip, write_summaries};
pub(crate) use exact::{ArtifactGrant, ArtifactGrantError, grant_artifact};
pub use exact::{WeaponGrant, WeaponGrantError, grant_weapon};
pub use exchange::{exchange_mcoin, on_mcoin_exchange_hcoin};
pub use expire::on_take_material_delete_return;
pub(crate) use grant::add_to_stack;
pub use grant::{
    AsterCurrencyCheck, GrantOrMail, GrantReport, ObtainedItem, RoguelikeCoinGrant, SlabTokenCheck,
    VintageCoinCheck, add_mcoin, check_drop_loose, check_grant, check_loose, clip_to_stacks, grant,
    grant_equipment, grant_or_mail, grant_or_send_mail, grant_with_stack_limit, loose_exceeded,
    room_for,
};
pub use limits::drop_count::{
    ActivityBeginTimes, ActivityCounts, ActivityDropCounts, DropCounts, LimitTypeCounts,
    OutputCounts, RewardCounts, check_and_record_mail_reward, check_and_record_output_count,
    check_and_record_reward,
};
pub use limits::obtain_total::ObtainTotals;
pub use limits::output::{
    ItemLimitRecord, ItemLimitRecords, RollError, count_output, limit_drop, roll_drop,
};
pub use limits::{BagLimits, BagOverrides, LegendaryKeyLimit, Limit};
pub use notify::{Exceeded, auto_pick_drop_info, flush_item_notifies, item_proto, notify_all};
pub use pay::{
    AsterCurrencySpend, Cost, CostToken, RoguelikeCoinSpend, SlabTokenSpend, check_cost,
    check_equipment_cost, pay,
};
pub use persist::ITEMS;
pub use relic::guarantee::{GuaranteeCount, MainPropGuarantees};
pub use relic::upgrade::{
    RelicExp, UpgradePlan as RelicUpgradePlan, Upgraded as RelicUpgraded, on_reliquary_upgrade,
};
pub use stacks::{
    ActivityCoins, ChargeBackError, Currency, CurrencyDebt, ItemHistory, ItemStacks, Stack,
    UsedUnlocks, charge_back, count, real_balance, set_debt,
};
pub use use_item::cooldown::{ItemCooldowns, notify_all_cooldowns};
pub use use_item::{
    ItemEffect, UseOpCheck, UseOpClaims, UsePlan, UseTarget, UseTargets, check_use,
    claim_checked_use_op, claim_use_op, consume, gained_effects, selected_items,
};
pub use weapon::awaken::{
    AwakenPlan, Awakened, Refined, awaken, check_awaken, on_weapon_awaken, refine,
};
pub use weapon::enhance::on_weapon_quest_snezhnaya_enhance;
pub use weapon::tps::{TpsWeapon, gun_accessory_counts};
pub(crate) use weapon::tps::{
    carried_weapons, carry, check_carry, grant_tps_weapon, tps_weapons, unlock_accessory,
};
pub use weapon::{
    FoodWeapon, PromotePlan as WeaponPromotePlan, UpgradePlan as WeaponUpgradePlan,
    WeaponSaleRatio, on_calc_return_items, on_weapon_promote, on_weapon_upgrade,
};

/// The fields this crate reads, where a refused bag check shows by default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionReason {
    pub reason_type: ActionReasonType,
    pub is_show_check_add_item_exceed_limit_notify: bool,
    pub item_exceed_msg_type: ItemExceedLimitMsgType,
    /// The parent quest a quest reward is for, 0 otherwise, carried by the hint.
    pub quest_id: u32,
    /// The output caps the grant counts against, where `NONE` caps nothing.
    pub item_limit: ItemLimitType,
}

impl ActionReason {
    pub const fn new(reason_type: ActionReasonType) -> Self {
        Self::limited(reason_type, ItemLimitType::NONE)
    }

    pub const fn limited(reason_type: ActionReasonType, item_limit: ItemLimitType) -> Self {
        Self {
            reason_type,
            is_show_check_add_item_exceed_limit_notify: true,
            item_exceed_msg_type: ItemExceedLimitMsgType::DEFAULT,
            quest_id: 0,
            item_limit,
        }
    }
}

impl From<ActionReasonType> for ActionReason {
    fn from(reason_type: ActionReasonType) -> Self {
        Self::new(reason_type)
    }
}

/// The game's `RANK_ITEM`, which a test pins to the game's burst table.
const BURST_RANK: LoginRank = LoginRank(400);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemClass {
    Currency(Currency),
    Applied(AppliedVirtual),
    Material,
    Furniture,
    Weapon,
    Reliquary,
    /// A gun or grenade of the shooter, one of each at most.
    TpsWeapon,
    /// A `useOnGain` material: its ops run when it is granted and it is never stored.
    UsedOnGain,
}

/// The ops a `useOnGain` material may carry.
///
/// Features run some on `ItemUsed`, and the 7.2-only unlocks are only recorded in `UsedUnlocks`.
const ON_GAIN_OPS: [ItemUseOp; 32] = [
    ItemUseOp::GainNameCard,
    ItemUseOp::UnlockProfilePicture,
    ItemUseOp::GainAvatar,
    ItemUseOp::AddWeaponSkin,
    ItemUseOp::UnlockAvatarTrace,
    ItemUseOp::UnlockPhotographPose,
    ItemUseOp::GainCostume,
    ItemUseOp::GainFlycloak,
    ItemUseOp::GainAvatarTalentMaterial,
    ItemUseOp::AddAvatarExtraProperty,
    ItemUseOp::UnlockCodex,
    ItemUseOp::GainGcgCard,
    ItemUseOp::GainGcgCardFace,
    ItemUseOp::GainGcgCardBack,
    ItemUseOp::GainGcgCardField,
    ItemUseOp::AddDungeonCondTime,
    ItemUseOp::AddChannellerSlabBuff,
    ItemUseOp::AddRegionalPlayVar,
    ItemUseOp::OpenRandomChest,
    ItemUseOp::AddPhlogiston,
    ItemUseOp::AddSnezhnayaEnergy,
    ItemUseOp::AddIceCreatureMaterial,
    ItemUseOp::AddMagnetPower,
    ItemUseOp::MusicGameBookUnlockTheme,
    ItemUseOp::UnlockProfileFrame,
    ItemUseOp::AddAlchemySimItem,
    ItemUseOp::UnlockIceCreatureGadget,
    ItemUseOp::AddItem,
    ItemUseOp::AddElemEnergy,
    ItemUseOp::AddAllEnergy,
    ItemUseOp::AddCurHp,
    ItemUseOp::AddServerBuff,
];

/// Virtual items that are applied on gain and never stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppliedVirtual {
    AvatarExp,
    AdventureExp,
    FetterExp,
    HomeExp,
    GcgExp,
    /// The treasure map kind adds them.
    TreasureMapToken,
    /// The chess kind adds it, capped by the day.
    ChessExp,
    /// The chess kind keeps them.
    ChessCoin,
    /// The slab kind adds them.
    SlabToken,
    /// The fleur fair kind adds them up to its cap.
    FleurFairToken,
    /// The vintage kind adds them.
    VintagePopularity,
    VintageCoinA,
    VintageCoinB,
    VintageCoinC,
    /// The Aster kind keeps them.
    AsterCredit,
    AsterToken,
    /// The roguelike kind keeps them.
    RoguelikeCoin(RoguelikeCoin),
    /// A `ReputationCityExcelConfigData` `virtualItemId`, whose exp the city's feature adds.
    CityReputationExp(ItemId),
    /// A `TribalReputationExcelConfigData` `virtualItemId`, whose exp the tribe's feature adds.
    TribeExp(ItemId),
    /// One of `ActivityCoins::IDS`, kept on the player's `ActivityCoins`.
    ActivityCoin(ItemId),
}

impl AppliedVirtual {
    /// The fixed ids only, as city and tribe exp items come from their tables.
    pub const ALL: [Self; 19] = [
        Self::AvatarExp,
        Self::AdventureExp,
        Self::FetterExp,
        Self::HomeExp,
        Self::GcgExp,
        Self::TreasureMapToken,
        Self::ChessExp,
        Self::ChessCoin,
        Self::SlabToken,
        Self::FleurFairToken,
        Self::VintagePopularity,
        Self::VintageCoinA,
        Self::VintageCoinB,
        Self::VintageCoinC,
        Self::AsterCredit,
        Self::AsterToken,
        Self::RoguelikeCoin(RoguelikeCoin::A),
        Self::RoguelikeCoin(RoguelikeCoin::B),
        Self::RoguelikeCoin(RoguelikeCoin::C),
    ];

    /// The item id each virtual currency is granted as.
    pub const fn item_id(self) -> ItemId {
        ItemId(match self {
            Self::AvatarExp => 101,
            Self::AdventureExp => 102,
            Self::FetterExp => 105,
            Self::HomeExp => 121,
            Self::GcgExp => 146,
            Self::TreasureMapToken => 114,
            Self::ChessExp => 129,
            Self::ChessCoin => 130,
            Self::SlabToken => 122,
            Self::FleurFairToken => 119,
            Self::VintagePopularity => 147,
            Self::VintageCoinA => 148,
            Self::VintageCoinB => 149,
            Self::VintageCoinC => 150,
            Self::AsterCredit => 109,
            Self::AsterToken => 110,
            Self::RoguelikeCoin(coin) => coin.item_id().0,
            Self::CityReputationExp(item) | Self::TribeExp(item) | Self::ActivityCoin(item) => {
                item.0
            }
        })
    }
}

/// The roguelike coins, `ITEM_VIRTUAL_ROGUELIKE_COIN_*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoguelikeCoin {
    A,
    B,
    C,
}

impl RoguelikeCoin {
    pub const ALL: [Self; 3] = [Self::A, Self::B, Self::C];

    pub const fn item_id(self) -> ItemId {
        ItemId(match self {
            Self::A => 132,
            Self::B => 133,
            Self::C => 134,
        })
    }

    pub fn from_item(item: ItemId) -> Option<Self> {
        Self::ALL.into_iter().find(|coin| coin.item_id() == item)
    }

    /// The answer past `u32`.
    pub const fn exceed_limit(self) -> Retcode {
        match self {
            Self::A => Retcode::ROGUELIKE_COIN_A_EXCEED_LIMIT,
            Self::B => Retcode::ROGUELIKE_COIN_B_EXCEED_LIMIT,
            Self::C => Retcode::ROGUELIKE_COIN_C_EXCEED_LIMIT,
        }
    }
}

/// `None` for a `useOnGain` op `grant` can't run yet, and for artifacts nothing can roll.
pub fn classify(pack: &ResourcePack, id: ItemId) -> Option<ItemClass> {
    if let Some(currency) = Currency::from_item(id) {
        return Some(ItemClass::Currency(currency));
    }

    if let Some(applied) = AppliedVirtual::ALL
        .into_iter()
        .find(|applied| applied.item_id() == id)
    {
        return Some(ItemClass::Applied(applied));
    }

    if ActivityCoins::holds(id) {
        return Some(ItemClass::Applied(AppliedVirtual::ActivityCoin(id)));
    }

    if is_city_reputation_exp(pack, id) {
        return Some(ItemClass::Applied(AppliedVirtual::CityReputationExp(id)));
    }

    if is_tribe_exp(pack, id) {
        return Some(ItemClass::Applied(AppliedVirtual::TribeExp(id)));
    }

    if pack.weapon().weapons.contains(id) {
        return Some(ItemClass::Weapon);
    }

    if let Some(row) = pack.item().reliquaries.get(id) {
        return relic::rollable(pack, row).then_some(ItemClass::Reliquary);
    }

    if pack.weapon().tps_weapons.contains(id) {
        return Some(ItemClass::TpsWeapon);
    }

    if pack.item().furniture.contains(id) {
        return Some(ItemClass::Furniture);
    }

    let material = pack.item().materials.get(id)?;
    if material.item_type != ItemType::Material {
        return None;
    }

    if !material.use_on_gain {
        return Some(ItemClass::Material);
    }

    let uses = &material.item_use;
    let runs = !uses.is_empty()
        && uses
            .iter()
            .all(|item_use| ON_GAIN_OPS.contains(&item_use.use_op));
    if runs && uses.iter().any(|item_use| lacks_slab_buff(pack, item_use)) {
        return Some(ItemClass::Material);
    }

    if runs && uses.iter().any(|item_use| lacks_chest_drop(pack, item_use)) {
        return None;
    }

    runs.then_some(ItemClass::UsedOnGain)
}

/// A buff with no row fails the use check, so the material goes to the bag.
fn lacks_slab_buff(pack: &ResourcePack, item_use: &ItemUse) -> bool {
    if item_use.use_op != ItemUseOp::AddChannellerSlabBuff {
        return false;
    }

    let param = item_use.use_param.first();
    let buff_id = param.and_then(|param| param.trim().parse::<u32>().ok());
    let buffs = pack.try_activity().map(|tables| &tables.slab.buffs);

    !buff_id.is_some_and(|buff_id| buffs.is_some_and(|buffs| buffs.contains(buff_id)))
}

/// A chest whose drop no table has would be paid for and give nothing, so it stays refused.
fn lacks_chest_drop(pack: &ResourcePack, item_use: &ItemUse) -> bool {
    if item_use.use_op != ItemUseOp::OpenRandomChest {
        return false;
    }

    let param = item_use.use_param.first();
    let drop = param.and_then(|param| param.parse().ok()).map(DropId);

    !drop.is_some_and(|drop| pack.drops().drops.contains(drop))
}

/// Ids 314 to 317 go to the reputation, the city table names them.
fn is_city_reputation_exp(pack: &ResourcePack, id: ItemId) -> bool {
    let cities = pack
        .try_exploration()
        .map(|tables| &tables.reputation_cities);
    cities.is_some_and(|cities| cities.iter().any(|row| row.virtual_item_id == id))
}

/// Natlan postdates 3.4: the 7.2 tribe rows name each tribe's exp item.
fn is_tribe_exp(pack: &ResourcePack, id: ItemId) -> bool {
    let tribes = pack.try_exploration().map(|tables| &tables.tribes);
    tribes.is_some_and(|tribes| tribes.iter().any(|row| row.virtual_item_id == id))
}

/// 0 when the pack has no material or furniture row for `id`.
pub(crate) fn stack_limit(pack: &ResourcePack, id: ItemId) -> u32 {
    let item = pack.item();
    match item.materials.get(id) {
        Some(material) => material.stack_limit,
        None => item
            .furniture
            .get(id)
            .map_or(0, |furniture| furniture.stack_limit),
    }
}

pub(crate) fn register(registrar: &mut Registrar) {
    registrar.init_world(init_world);
    registrar.persist(ITEMS);
    registrar.on_request(on_destroy_material);
    registrar.on_request(destroy::on_drop_item);
    registrar.on_request(on_mcoin_exchange_hcoin);
    registrar.on_request(on_set_is_auto_unlock_specific_equip);
    registrar.on_request(relic::strongbox::on_reliquary_decompose);
    registrar.on_request(relic::offer::on_reliquary_offer);
    registrar.on_request(relic::offer::on_reliquary_purchase);
    registrar.on_request(relic::dust::on_reliquary_dust);
    registrar.on_request(relic::dust::on_reliquary_dust_confirm);
    registrar.on_request(relic::salvage::on_reliquary_transfer);
    registrar.on_request(relic::lock::on_get_setting);
    registrar.on_request(relic::lock::on_get_plans);
    registrar.on_notify(relic::lock::on_set_auto_lock);
    registrar.on_notify(relic::lock::on_set_option);
    registrar.on_notify(relic::lock::on_set_recommend_plan);
    registrar.on_request(relic::lock::on_save_plan);
    registrar.on_notify(relic::lock::on_del_plans);
    registrar.on_request(relic::lock::on_batch_lock);
    registrar.on_request(relic::plan::on_get_plans);
    registrar.on_request(relic::plan::on_save_plan);
    registrar.on_request(relic::plan::on_reset_plan);
    registrar.on_request(relic::plan::on_preview);
    registrar.on_request(on_take_material_delete_return);
    registrar.on_request(star::on_set_food_star_state);
    registrar.on_request(star::on_set_reliquary_star_state);
    registrar.on_player(PlayerPhase::Spawned, expire::check_all);
    registrar.login_notify(BURST_RANK, notify_all);
    registrar.login_notify(BURST_RANK, notify_all_cooldowns);
    registrar.login_notify(BURST_RANK, crate::basic::resin::send_change);
    registrar.react(|schedule| {
        schedule.add_systems(
            notify::flush_store
                .in_set(Phase::Player)
                .after(crate::basic::props::send_prop_notifies),
        );
    });
}

/// The pack's constants under the preset's `BagOverrides`.
///
/// A world given `BagLimits` keeps them.
fn init_world(world: &mut World, _: &WorldInit) {
    world.init_resource::<LegendaryKeyLimit>();
    if world.contains_resource::<BagLimits>() {
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    let limits = BagLimits::from_consts(&data.item().const_values).unwrap_or_else(|| {
        warn!("the pack lacks a bag limit const value; the 7.2 limits fill in");
        BagLimits::default()
    });

    let overrides = world.get_resource::<BagOverrides>().copied();
    world.insert_resource(limits.overridden(&overrides.unwrap_or_default()));
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{
        ActivityTables, ExplorationTables, ItemTables, MaterialRow, ReputationCityRow, SlabBuffRow,
        SlabTables, Table, TribeRow, WeaponTables,
    };

    use super::*;

    use crate::basic::testing::{
        CHAIR, DULL_BLADE, GCG_CARD, Harness, NOW, ON_GAIN, ORE, RELIC, UID, UNWEIGHTED_RELIC,
    };

    #[test]
    fn a_world_takes_the_pack_limits_under_the_preset_overrides() {
        let data = Harness::spawned().world.resource::<GameData>().clone();
        let init = WorldInit {
            owner: UID,
            kind: WorldKind::Big,
            seed: 1,
            data: data.0.clone(),
            now: NOW,
        };

        let small = Limit { soft: 1, hard: 2 };
        let mut world = World::new();
        world.insert_resource(data);
        world.insert_resource(BagOverrides { weapons: Some(small), ..BagOverrides::default() });

        init_world(&mut world, &init);

        let expected = BagLimits { weapons: small, ..BagLimits::default() };
        assert_eq!(*world.resource::<BagLimits>(), expected);
    }

    #[test]
    fn the_burst_rank_matches_the_game_s_item_rank() {
        let burst = include_str!("../../../../src/open-shen-game/src/login/burst.rs");
        assert!(burst.contains("pub const RANK_ITEM: LoginRank = LoginRank(400);"));
        assert_eq!(BURST_RANK, LoginRank(400));
    }

    #[test]
    fn classify_knows_currencies_applied_exp_equipment_materials_and_furniture_and_nothing_else() {
        let harness = Harness::spawned();
        let data = harness.world.resource::<GameData>().0.clone();
        let class = |id| classify(&data, ItemId(id));
        assert_eq!(class(202), Some(ItemClass::Currency(Currency::Mora)));
        assert_eq!(class(205), Some(ItemClass::Currency(Currency::GcgCoin)));
        assert_eq!(
            class(206),
            Some(ItemClass::Currency(Currency::RoleCombatCoin))
        );
        assert_eq!(
            class(207),
            Some(ItemClass::Currency(Currency::MusicGameBookCoin))
        );
        assert_eq!(class(106), Some(ItemClass::Currency(Currency::Resin)));
        assert_eq!(
            class(101),
            Some(ItemClass::Applied(AppliedVirtual::AvatarExp))
        );
        assert_eq!(
            class(102),
            Some(ItemClass::Applied(AppliedVirtual::AdventureExp))
        );
        assert_eq!(
            class(105),
            Some(ItemClass::Applied(AppliedVirtual::FetterExp))
        );
        assert_eq!(
            class(121),
            Some(ItemClass::Applied(AppliedVirtual::HomeExp))
        );
        assert_eq!(class(146), Some(ItemClass::Applied(AppliedVirtual::GcgExp)));
        assert_eq!(
            class(114),
            Some(ItemClass::Applied(AppliedVirtual::TreasureMapToken))
        );
        assert_eq!(
            class(129),
            Some(ItemClass::Applied(AppliedVirtual::ChessExp))
        );
        assert_eq!(
            class(130),
            Some(ItemClass::Applied(AppliedVirtual::ChessCoin))
        );
        assert_eq!(
            class(122),
            Some(ItemClass::Applied(AppliedVirtual::SlabToken))
        );
        assert_eq!(
            class(119),
            Some(ItemClass::Applied(AppliedVirtual::FleurFairToken))
        );
        let coins = [147, 148, 149, 150].map(class);
        let applied = [
            AppliedVirtual::VintagePopularity,
            AppliedVirtual::VintageCoinA,
            AppliedVirtual::VintageCoinB,
            AppliedVirtual::VintageCoinC,
        ];
        assert_eq!(coins, applied.map(|coin| Some(ItemClass::Applied(coin))));
        let aster = [AppliedVirtual::AsterCredit, AppliedVirtual::AsterToken];
        assert_eq!(
            [109, 110].map(class),
            aster.map(|coin| Some(ItemClass::Applied(coin)))
        );
        assert_eq!(classify(&data, DULL_BLADE), Some(ItemClass::Weapon));
        assert_eq!(
            classify(&data, crate::basic::testing::ICE_GUN),
            Some(ItemClass::TpsWeapon)
        );
        assert_eq!(classify(&data, ORE), Some(ItemClass::Material));
        assert_eq!(classify(&data, ON_GAIN), None);
        assert_eq!(classify(&data, GCG_CARD), Some(ItemClass::UsedOnGain));
        assert_eq!(classify(&data, RELIC), Some(ItemClass::Reliquary));
        assert_eq!(classify(&data, UNWEIGHTED_RELIC), None);
        assert_eq!(classify(&data, CHAIR), Some(ItemClass::Furniture));
        assert_eq!(class(104_014), None);
        assert_eq!(class(319), None);
        assert_eq!(class(42), None);
    }

    #[test]
    fn a_city_s_virtual_item_is_applied_as_that_city_s_reputation_exp() {
        let mondstadt = ReputationCityRow {
            city_id: 1,
            virtual_item_id: ItemId(315),
            ..ReputationCityRow::default()
        };

        let mut pack = crate::basic::testing::test_pack();
        pack.set_exploration(ExplorationTables {
            reputation_cities: Table::from_rows("cities", vec![mondstadt]).unwrap(),
            ..ExplorationTables::default()
        });

        let applied = ItemClass::Applied(AppliedVirtual::CityReputationExp(ItemId(315)));
        assert_eq!(classify(&pack, ItemId(315)), Some(applied));
        assert_eq!(classify(&pack, ItemId(317)), None);
    }

    #[test]
    fn a_tribe_s_virtual_item_is_applied_as_that_tribe_s_exp() {
        let first_tribe = TribeRow {
            tribe_id: 1,
            virtual_item_id: ItemId(319),
            ..TribeRow::default()
        };

        let mut pack = crate::basic::testing::test_pack();
        pack.set_exploration(ExplorationTables {
            tribes: Table::from_rows("tribes", vec![first_tribe]).unwrap(),
            ..ExplorationTables::default()
        });

        let applied = ItemClass::Applied(AppliedVirtual::TribeExp(ItemId(319)));
        assert_eq!(classify(&pack, ItemId(319)), Some(applied));
        assert_eq!(classify(&pack, ItemId(320)), None);
    }

    #[test]
    fn a_slab_buff_material_without_its_buff_row_goes_to_the_bag() {
        let material = |id, buff: &str| MaterialRow {
            id: ItemId(id),
            item_type: ItemType::Material,
            stack_limit: 1,
            use_on_gain: true,
            item_use: vec![ItemUse {
                use_op: ItemUseOp::AddChannellerSlabBuff,
                use_param: vec![buff.to_owned()],
            }],
            ..MaterialRow::default()
        };

        let rows = vec![material(1, "38"), material(2, "1"), material(3, "")];
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_weapon(WeaponTables::default());
        pack.set_item(ItemTables {
            materials: Table::from_rows("materials", rows).unwrap(),
            ..ItemTables::default()
        });

        let no_activity = [1, 2, 3].map(|id| classify(&pack, ItemId(id)));
        let buff = SlabBuffRow { id: 38, ..SlabBuffRow::default() };
        pack.set_activity(ActivityTables {
            slab: SlabTables {
                buffs: Table::from_rows("buffs", vec![buff]).unwrap(),
                ..SlabTables::default()
            },
            ..ActivityTables::default()
        });

        let classes = [1, 2, 3].map(|id| classify(&pack, ItemId(id)));

        let material = Some(ItemClass::Material);
        assert_eq!(no_activity, [material; 3]);
        assert_eq!(classes, [Some(ItemClass::UsedOnGain), material, material]);
    }

    #[test]
    fn every_card_game_gain_op_and_the_dungeon_time_op_are_used_on_gain() {
        let ops = [
            ItemUseOp::GainGcgCard,
            ItemUseOp::GainGcgCardFace,
            ItemUseOp::GainGcgCardBack,
            ItemUseOp::GainGcgCardField,
            ItemUseOp::AddDungeonCondTime,
        ];
        let row = |(id, use_op)| MaterialRow {
            id: ItemId(id),
            item_type: ItemType::Material,
            stack_limit: 1,
            use_on_gain: true,
            item_use: vec![ItemUse { use_op, use_param: vec!["0".to_owned()] }],
            ..MaterialRow::default()
        };

        let rows = (1..).zip(ops).map(row).collect();
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_weapon(WeaponTables::default());
        pack.set_item(ItemTables {
            materials: Table::from_rows("materials", rows).unwrap(),
            ..ItemTables::default()
        });

        for (id, op) in (1..).zip(ops) {
            let class = classify(&pack, ItemId(id));
            assert_eq!(class, Some(ItemClass::UsedOnGain), "{op:?}");
        }
    }

    #[test]
    fn the_7_2_only_unlock_ops_are_used_on_gain() {
        let ops = [
            ItemUseOp::MusicGameBookUnlockTheme,
            ItemUseOp::UnlockProfileFrame,
            ItemUseOp::AddAlchemySimItem,
            ItemUseOp::UnlockIceCreatureGadget,
        ];
        let row = |(id, use_op)| MaterialRow {
            id: ItemId(id),
            item_type: ItemType::Material,
            stack_limit: 1,
            use_on_gain: true,
            item_use: vec![ItemUse { use_op, use_param: vec!["1".to_owned()] }],
            ..MaterialRow::default()
        };

        let rows = (1..).zip(ops).map(row).collect();
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_weapon(WeaponTables::default());
        pack.set_item(ItemTables {
            materials: Table::from_rows("materials", rows).unwrap(),
            ..ItemTables::default()
        });

        for (id, op) in (1..).zip(ops) {
            let class = classify(&pack, ItemId(id));
            assert_eq!(class, Some(ItemClass::UsedOnGain), "{op:?}");
        }
    }
}
