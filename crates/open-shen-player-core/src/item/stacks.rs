use std::collections::{BTreeMap, BTreeSet, HashMap};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::Retcode;
use open_shen_types::{Guid, ItemId};
use tracing::warn;

use super::RoguelikeCoin;
use super::grant::roguelike_coin;
use crate::basic::props::{PlayerProp, queue_currency_notify};

/// Materials, furniture and the currencies, one stack per item id.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct ItemStacks {
    stacks: BTreeMap<ItemId, Stack>,
    /// Runtime index, kept by `set`.
    by_guid: HashMap<Guid, ItemId>,
}

/// The guid comes with the first unit and goes with the last; the client addresses stacks by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stack {
    pub guid: Guid,
    pub count: u32,
}

impl ItemStacks {
    pub fn count(&self, id: ItemId) -> u32 {
        self.stack(id).map_or(0, |stack| stack.count)
    }

    pub fn stack(&self, id: ItemId) -> Option<Stack> {
        self.stacks.get(&id).copied()
    }

    pub fn item_by_guid(&self, guid: Guid) -> Option<ItemId> {
        self.by_guid.get(&guid).copied()
    }

    pub fn iter(&self) -> impl Iterator<Item = (ItemId, Stack)> + '_ {
        self.stacks.iter().map(|(id, stack)| (*id, *stack))
    }

    /// A count of 0 removes the stack and frees its guid.
    pub(crate) fn set(&mut self, id: ItemId, stack: Stack) {
        if let Some(old) = self.stacks.remove(&id) {
            self.by_guid.remove(&old.guid);
        }
        if stack.count > 0 {
            self.by_guid.insert(stack.guid, id);
            self.stacks.insert(id, stack);
        }
    }
}

/// `ItemStacks::count` of the player, 0 when it has none; roguelike coins are the open one's.
pub fn count(world: &World, player: Entity, item: ItemId) -> u32 {
    if let Some(coin) = RoguelikeCoin::from_item(item) {
        return roguelike_coin(world, player, coin).unwrap_or(0);
    }
    if ActivityCoins::holds(item) {
        let coins = world.get::<ActivityCoins>(player);
        return coins.map_or(0, |coins| coins.get(item));
    }

    world
        .get::<ItemStacks>(player)
        .map_or(0, |stacks| stacks.count(item))
}

/// Official activities' own coin counters, kept here so costs and grants can reach them.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct ActivityCoins(pub(crate) BTreeMap<ItemId, u32>);

impl ActivityCoins {
    /// Coins no kind keeps: 7.2 avatar picks' prices, 138 and 168 (shop 1041's); official has more.
    pub const IDS: [ItemId; 10] = [
        ItemId(115),
        ItemId(127),
        ItemId(128),
        ItemId(137),
        ItemId(138),
        ItemId(139),
        ItemId(151),
        ItemId(152),
        ItemId(168),
        ItemId(190),
    ];

    pub fn holds(item: ItemId) -> bool {
        Self::IDS.contains(&item)
    }

    pub fn get(&self, item: ItemId) -> u32 {
        self.0.get(&item).copied().unwrap_or(0)
    }
}

/// The official `wait_sub_*`: what is owed per currency; the stored count never goes below 0.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct CurrencyDebt(pub(crate) BTreeMap<Currency, u32>);

impl CurrencyDebt {
    pub fn get(&self, currency: Currency) -> u32 {
        self.0.get(&currency).copied().unwrap_or(0)
    }
}

/// Writes what is owed of `currency`; a currency with no debt prop is left alone.
pub fn set_debt(world: &mut World, player: Entity, currency: Currency, owed: u32) {
    let Some(debt_prop) = currency.debt_prop() else {
        warn!("{currency:?} carries no debt; {owed} not set");
        return;
    };

    let mut entity = world.entity_mut(player);
    let mut debt = entity.entry::<CurrencyDebt>().or_default().into_mut();
    let old = debt.get(currency);
    if old == owed {
        return;
    }
    if owed == 0 {
        debt.0.remove(&currency);
    } else {
        debt.0.insert(currency, owed);
    }

    queue_currency_notify(world, player, debt_prop, i64::from(old));
}

/// What the stored count says less what is owed; below 0 while in debt.
pub fn real_balance(world: &World, player: Entity, currency: Currency) -> i64 {
    let owed = world
        .get::<CurrencyDebt>(player)
        .map_or(0, |debt| debt.get(currency));
    i64::from(count(world, player, currency.item_id())) - i64::from(owed)
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ChargeBackError {
    #[error("{0:?} carries no debt")]
    NoDebt(Currency),
    #[error("{0:?} debt would pass u32::MAX")]
    DebtOverflow(Currency),
}

/// Official `subHcoinNegative` and its kin: takes `amount` past 0, the rest owed as debt.
pub fn charge_back(
    world: &mut World,
    player: Entity,
    currency: Currency,
    amount: u32,
) -> Result<(), ChargeBackError> {
    if currency.debt_prop().is_none() {
        return Err(ChargeBackError::NoDebt(currency));
    }
    let owed = world
        .get::<CurrencyDebt>(player)
        .map_or(0, |debt| debt.get(currency));
    if owed.checked_add(amount).is_none() {
        return Err(ChargeBackError::DebtOverflow(currency));
    }

    let item = currency.item_id();
    let stack = world
        .get::<ItemStacks>(player)
        .and_then(|stacks| stacks.stack(item));
    let held = stack.map_or(0, |stack| stack.count);
    if let Some(stack) = stack {
        let left = Stack {
            count: held.saturating_sub(amount),
            ..stack
        };
        let mut entity = world.entity_mut(player);
        let mut stacks = entity.entry::<ItemStacks>().or_default().into_mut();
        stacks.set(item, left);
    }

    queue_currency_notify(world, player, currency.prop(), i64::from(held));
    set_debt(world, player, currency, owed + amount.saturating_sub(held));
    Ok(())
}

/// Every item id ever obtained; drives `ItemHint.is_new`.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct ItemHistory(pub(crate) BTreeSet<ItemId>);

impl ItemHistory {
    pub fn contains(&self, id: ItemId) -> bool {
        self.0.contains(&id)
    }
}

/// Items of the four 7.2-only unlock ops used on gain, kept for the features that will apply them.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct UsedUnlocks(pub(crate) BTreeSet<ItemId>);

impl UsedUnlocks {
    pub fn contains(&self, id: ItemId) -> bool {
        self.0.contains(&id)
    }
}

// The 7.2 client's Beyond coin codes, which base `retcode.proto` lacks.
const BEYOND_COSTUME_GACHA_COIN_EXCEED_LIMIT: Retcode = Retcode(16013);
const BEYOND_COSTUME_GACHA_COIN_NOT_ENOUGH: Retcode = Retcode(16014);
const BEYOND_COSTUME_TRANS_COIN_EXCEED_LIMIT: Retcode = Retcode(16019);
const BEYOND_COSTUME_TRANS_COIN_NOT_ENOUGH: Retcode = Retcode(16020);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Currency {
    Primogem,
    Mora,
    Genesis,
    RealmCurrency,
    Resin,
    LegendaryKey,
    GcgCoin,
    RoleCombatCoin,
    MusicGameBookCoin,
    BeyondCostumeGachaCoin,
    BeyondCostumeTransCoin,
}

impl Currency {
    pub const ALL: [Self; 11] = [
        Self::Primogem,
        Self::Mora,
        Self::Genesis,
        Self::RealmCurrency,
        Self::Resin,
        Self::LegendaryKey,
        Self::GcgCoin,
        Self::RoleCombatCoin,
        Self::MusicGameBookCoin,
        Self::BeyondCostumeGachaCoin,
        Self::BeyondCostumeTransCoin,
    ];

    /// Past 3.4: 205 card game, 206 pose shop, 207 music game book, 232 and 234 Beyond exchange.
    pub const fn item_id(self) -> ItemId {
        ItemId(match self {
            Self::Primogem => 201,
            Self::Mora => 202,
            Self::Genesis => 203,
            Self::RealmCurrency => 204,
            Self::Resin => 106,
            Self::LegendaryKey => 107,
            Self::GcgCoin => 205,
            Self::RoleCombatCoin => 206,
            Self::MusicGameBookCoin => 207,
            Self::BeyondCostumeGachaCoin => 232,
            Self::BeyondCostumeTransCoin => 234,
        })
    }

    pub const fn prop(self) -> PlayerProp {
        match self {
            Self::Primogem => PlayerProp::Hcoin,
            Self::Mora => PlayerProp::Scoin,
            Self::Genesis => PlayerProp::Mcoin,
            Self::RealmCurrency => PlayerProp::HomeCoin,
            Self::Resin => PlayerProp::Resin,
            Self::LegendaryKey => PlayerProp::LegendaryKey,
            Self::GcgCoin => PlayerProp::GcgCoin,
            Self::RoleCombatCoin => PlayerProp::RoleCombatCoin,
            Self::MusicGameBookCoin => PlayerProp::MusicGameBookCoin,
            Self::BeyondCostumeGachaCoin => PlayerProp::BeyondCostumeGachaCoin,
            Self::BeyondCostumeTransCoin => PlayerProp::BeyondCostumeTransCoin,
        }
    }

    /// No 7.2 wait-sub prop: Resin, Legendary Key, the pose shop and music game book coins.
    pub const fn debt_prop(self) -> Option<PlayerProp> {
        match self {
            Self::Primogem => Some(PlayerProp::WaitSubHcoin),
            Self::Mora => Some(PlayerProp::WaitSubScoin),
            Self::Genesis => Some(PlayerProp::WaitSubMcoin),
            Self::RealmCurrency => Some(PlayerProp::WaitSubHomeCoin),
            Self::GcgCoin => Some(PlayerProp::WaitSubGcgCoin),
            Self::BeyondCostumeGachaCoin => Some(PlayerProp::WaitSubBeyondCostumeGachaCoin),
            Self::BeyondCostumeTransCoin => Some(PlayerProp::WaitSubBeyondCostumeTransCoin),
            Self::Resin | Self::LegendaryKey | Self::RoleCombatCoin | Self::MusicGameBookCoin => {
                None
            }
        }
    }

    pub fn from_debt_prop(prop: PlayerProp) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|currency| currency.debt_prop() == Some(prop))
    }

    pub const fn not_enough(self) -> Retcode {
        match self {
            Self::Primogem => Retcode::HCOIN_NOT_ENOUGH,
            Self::Mora => Retcode::SCOIN_NOT_ENOUGH,
            Self::Genesis => Retcode::MCOIN_NOT_ENOUGH,
            Self::RealmCurrency => Retcode::HOME_COIN_NOT_ENOUGH,
            Self::Resin => Retcode::RESIN_NOT_ENOUGH,
            Self::LegendaryKey => Retcode::LEGENDARY_KEY_NOT_ENOUGH,
            Self::GcgCoin => Retcode::GCG_COIN_NOT_ENOUGH,
            Self::RoleCombatCoin => Retcode::ROLE_COMBAT_COIN_NOT_ENOUGH,
            Self::MusicGameBookCoin => Retcode::MUSIC_GAME_BOOK_COIN_NOT_ENOUGH,
            Self::BeyondCostumeGachaCoin => BEYOND_COSTUME_GACHA_COIN_NOT_ENOUGH,
            Self::BeyondCostumeTransCoin => BEYOND_COSTUME_TRANS_COIN_NOT_ENOUGH,
        }
    }

    /// Official `checkAddVirtualItem` passes each currency's own code up, not `ITEM_EXCEED_LIMIT`.
    pub const fn exceed_limit(self) -> Retcode {
        match self {
            Self::Primogem => Retcode::HCOIN_EXCEED_LIMIT,
            Self::Mora => Retcode::SCOIN_EXCEED_LIMIT,
            Self::Genesis => Retcode::MCOIN_EXCEED_LIMIT,
            Self::RealmCurrency => Retcode::HOME_COIN_EXCEED_LIMIT,
            Self::Resin => Retcode::RESIN_EXCEED_LIMIT,
            Self::LegendaryKey => Retcode::LEGENDARY_KEY_EXCEED_LIMIT,
            Self::GcgCoin => Retcode::GCG_COIN_EXCEED_LIMIT,
            Self::RoleCombatCoin => Retcode::ROLE_COMBAT_COIN_EXCEED_LIMIT,
            Self::MusicGameBookCoin => Retcode::MUSIC_GAME_BOOK_COIN_EXCEED_LIMIT,
            Self::BeyondCostumeGachaCoin => BEYOND_COSTUME_GACHA_COIN_EXCEED_LIMIT,
            Self::BeyondCostumeTransCoin => BEYOND_COSTUME_TRANS_COIN_EXCEED_LIMIT,
        }
    }

    pub fn from_item(id: ItemId) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|currency| currency.item_id() == id)
    }

    pub fn from_prop(prop: PlayerProp) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|currency| currency.prop() == prop)
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;
    use open_shen_proto::game::{ActionReasonType, PlayerPropNotify};
    use open_shen_types::{ItemCount, Uid};

    use super::*;
    use crate::basic::testing::Harness;
    use crate::item::{Cost, GrantReport, add_mcoin, check_cost, check_grant, grant, pay};

    const UID: Uid = Uid(10001);

    #[test]
    fn a_new_stack_gets_a_guid_and_loses_it_at_zero() {
        let mut stacks = ItemStacks::default();
        let guid = Guid::new(UID, 7);
        stacks.set(ItemId(101_001), Stack { guid, count: 3 });
        assert_eq!(
            stacks.stack(ItemId(101_001)),
            Some(Stack { guid, count: 3 })
        );
        assert_eq!(stacks.count(ItemId(101_001)), 3);

        stacks.set(ItemId(101_001), Stack { guid, count: 0 });
        assert_eq!(stacks.stack(ItemId(101_001)), None);
        assert_eq!(stacks.item_by_guid(guid), None);
        assert_eq!(stacks, ItemStacks::default());
    }

    #[test]
    fn guid_lookup_finds_the_stack_item() {
        let mut stacks = ItemStacks::default();
        stacks.set(
            ItemId(202),
            Stack {
                guid: Guid::new(UID, 1),
                count: 50,
            },
        );
        stacks.set(
            ItemId(201),
            Stack {
                guid: Guid::new(UID, 2),
                count: 9,
            },
        );
        assert_eq!(stacks.item_by_guid(Guid::new(UID, 1)), Some(ItemId(202)));
        assert_eq!(stacks.item_by_guid(Guid::new(UID, 2)), Some(ItemId(201)));
        assert_eq!(stacks.item_by_guid(Guid::new(UID, 3)), None);
        let ids: Vec<_> = stacks.iter().map(|(id, _)| id).collect();
        assert_eq!(ids, [ItemId(201), ItemId(202)]);
    }

    #[test]
    fn each_currency_past_its_cap_answers_the_official_retcode() {
        let codes: Vec<_> = Currency::ALL
            .into_iter()
            .map(|currency| (currency, currency.exceed_limit().0))
            .collect();
        let golden = [
            (Currency::Primogem, 626),
            (Currency::Mora, 627),
            (Currency::Genesis, 656),
            (Currency::RealmCurrency, 9724),
            (Currency::Resin, 661),
            (Currency::LegendaryKey, 8002),
            (Currency::GcgCoin, 12101),
            (Currency::RoleCombatCoin, 1602),
            (Currency::MusicGameBookCoin, 1651),
            (Currency::BeyondCostumeGachaCoin, 16013),
            (Currency::BeyondCostumeTransCoin, 16019),
        ];
        assert_eq!(codes, golden);
    }

    #[test]
    fn currency_ids_and_props_map_both_ways() {
        let golden = [
            (
                Currency::Primogem,
                201,
                PlayerProp::Hcoin,
                Retcode::HCOIN_NOT_ENOUGH,
            ),
            (
                Currency::Mora,
                202,
                PlayerProp::Scoin,
                Retcode::SCOIN_NOT_ENOUGH,
            ),
            (
                Currency::Genesis,
                203,
                PlayerProp::Mcoin,
                Retcode::MCOIN_NOT_ENOUGH,
            ),
            (
                Currency::RealmCurrency,
                204,
                PlayerProp::HomeCoin,
                Retcode::HOME_COIN_NOT_ENOUGH,
            ),
            (
                Currency::Resin,
                106,
                PlayerProp::Resin,
                Retcode::RESIN_NOT_ENOUGH,
            ),
            (
                Currency::LegendaryKey,
                107,
                PlayerProp::LegendaryKey,
                Retcode::LEGENDARY_KEY_NOT_ENOUGH,
            ),
            (
                Currency::GcgCoin,
                205,
                PlayerProp::GcgCoin,
                Retcode::GCG_COIN_NOT_ENOUGH,
            ),
            (
                Currency::RoleCombatCoin,
                206,
                PlayerProp::RoleCombatCoin,
                Retcode::ROLE_COMBAT_COIN_NOT_ENOUGH,
            ),
            (
                Currency::MusicGameBookCoin,
                207,
                PlayerProp::MusicGameBookCoin,
                Retcode::MUSIC_GAME_BOOK_COIN_NOT_ENOUGH,
            ),
            (
                Currency::BeyondCostumeGachaCoin,
                232,
                PlayerProp::BeyondCostumeGachaCoin,
                Retcode(16014),
            ),
            (
                Currency::BeyondCostumeTransCoin,
                234,
                PlayerProp::BeyondCostumeTransCoin,
                Retcode(16020),
            ),
        ];
        let ours: Vec<_> = Currency::ALL
            .into_iter()
            .map(|currency| {
                (
                    currency,
                    currency.item_id().0,
                    currency.prop(),
                    currency.not_enough(),
                )
            })
            .collect();
        assert_eq!(ours, golden);
        for currency in Currency::ALL {
            assert_eq!(Currency::from_item(currency.item_id()), Some(currency));
            assert_eq!(Currency::from_prop(currency.prop()), Some(currency));
        }
        assert_eq!(Currency::from_item(ItemId(102)), None);
        assert_eq!(Currency::from_prop(PlayerProp::WaitSubHcoin), None);
    }

    #[test]
    fn resin_and_legendary_keys_carry_no_debt() {
        let debt_props: Vec<_> = Currency::ALL
            .into_iter()
            .map(|currency| (currency, currency.debt_prop()))
            .collect();
        let golden = [
            (Currency::Primogem, Some(PlayerProp::WaitSubHcoin)),
            (Currency::Mora, Some(PlayerProp::WaitSubScoin)),
            (Currency::Genesis, Some(PlayerProp::WaitSubMcoin)),
            (Currency::RealmCurrency, Some(PlayerProp::WaitSubHomeCoin)),
            (Currency::Resin, None),
            (Currency::LegendaryKey, None),
            (Currency::GcgCoin, Some(PlayerProp::WaitSubGcgCoin)),
            (Currency::RoleCombatCoin, None),
            (Currency::MusicGameBookCoin, None),
            (
                Currency::BeyondCostumeGachaCoin,
                Some(PlayerProp::WaitSubBeyondCostumeGachaCoin),
            ),
            (
                Currency::BeyondCostumeTransCoin,
                Some(PlayerProp::WaitSubBeyondCostumeTransCoin),
            ),
        ];
        assert_eq!(debt_props, golden);
        for (currency, prop) in golden {
            if let Some(prop) = prop {
                assert_eq!(Currency::from_debt_prop(prop), Some(currency));
            }
        }
        assert_eq!(Currency::from_debt_prop(PlayerProp::Hcoin), None);
    }

    fn in_debt(currency: Currency, debt: u32) -> Harness {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let owed = CurrencyDebt(BTreeMap::from([(currency, debt)]));
        harness.world.entity_mut(player).insert(owed);
        harness
    }

    fn debt_of(harness: &Harness, currency: Currency) -> u32 {
        harness
            .world
            .get::<CurrencyDebt>(harness.player)
            .map_or(0, |debt| debt.get(currency))
    }

    fn give(harness: &mut Harness, currency: Currency, count: u32) -> GrantReport {
        let item = ItemCount {
            item: currency.item_id(),
            count,
        };
        let player = harness.player;
        grant(
            &mut harness.world,
            player,
            &[item],
            ActionReasonType::GM.into(),
        )
    }

    #[test]
    fn a_grant_repays_debt_before_adding() {
        let mut harness = in_debt(Currency::Primogem, 50);
        let player = harness.player;
        let report = give(&mut harness, Currency::Primogem, 30);
        assert_eq!(report.obtained[0].count, 30);
        assert_eq!(count(&harness.world, player, ItemId(201)), 0);
        assert_eq!(debt_of(&harness, Currency::Primogem), 20);

        give(&mut harness, Currency::Primogem, 45);
        assert_eq!(count(&harness.world, player, ItemId(201)), 25);
        assert_eq!(debt_of(&harness, Currency::Primogem), 0);

        harness.settle();
        let props = harness
            .sent()
            .into_iter()
            .find(|packet| packet.kind() == MessageKind::PlayerPropNotify)
            .map(|packet| PlayerPropNotify::try_from(packet).unwrap().prop_map)
            .unwrap();
        assert_eq!(props[&PlayerProp::WaitSubHcoin.id()].val, 0);
        assert_eq!(props[&PlayerProp::Hcoin.id()].val, 25);
    }

    #[test]
    fn add_mcoin_repays_the_debt_before_adding_crystals() {
        let mut harness = in_debt(Currency::Genesis, 40);
        let player = harness.player;

        add_mcoin(&mut harness.world, player, 100);

        let genesis = Currency::Genesis.item_id();
        assert_eq!(count(&harness.world, player, genesis), 60);
        assert_eq!(debt_of(&harness, Currency::Genesis), 0);
        let props = props_sent(&mut harness);
        assert_eq!(props[&PlayerProp::Mcoin.id()], 60);
        assert_eq!(props[&PlayerProp::WaitSubMcoin.id()], 0);
    }

    fn props_sent(harness: &mut Harness) -> std::collections::HashMap<u32, i64> {
        harness.settle();
        let notify = harness
            .sent()
            .into_iter()
            .find(|packet| packet.kind() == MessageKind::PlayerPropNotify)
            .map(|packet| PlayerPropNotify::try_from(packet).unwrap())
            .unwrap();
        notify
            .prop_map
            .into_iter()
            .map(|(id, value)| (id, value.val))
            .collect()
    }

    #[test]
    fn a_charge_back_past_zero_becomes_debt() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        give(&mut harness, Currency::Primogem, 50);
        harness.settle();
        harness.sent();

        charge_back(&mut harness.world, player, Currency::Primogem, 100).unwrap();
        assert_eq!(count(&harness.world, player, ItemId(201)), 0);
        assert_eq!(debt_of(&harness, Currency::Primogem), 50);
        let real = real_balance(&harness.world, player, Currency::Primogem);
        assert_eq!(real, -50);
        let props = props_sent(&mut harness);
        assert_eq!(props[&PlayerProp::Hcoin.id()], 0);
        assert_eq!(props[&PlayerProp::WaitSubHcoin.id()], 50);
    }

    #[test]
    fn a_charge_back_within_the_count_owes_nothing() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        give(&mut harness, Currency::Mora, 300);

        charge_back(&mut harness.world, player, Currency::Mora, 120).unwrap();
        assert_eq!(count(&harness.world, player, ItemId(202)), 180);
        assert_eq!(debt_of(&harness, Currency::Mora), 0);
        assert_eq!(real_balance(&harness.world, player, Currency::Mora), 180);
    }

    #[test]
    fn a_charge_back_adds_to_what_is_already_owed() {
        let mut harness = in_debt(Currency::Genesis, 40);
        let player = harness.player;
        charge_back(&mut harness.world, player, Currency::Genesis, 25).unwrap();
        assert_eq!(debt_of(&harness, Currency::Genesis), 65);
        let real = real_balance(&harness.world, player, Currency::Genesis);
        assert_eq!(real, -65);
    }

    #[test]
    fn a_debt_past_u32_max_is_refused_and_changes_nothing() {
        let mut harness = in_debt(Currency::Mora, u32::MAX - 10);
        let player = harness.player;
        let refused = charge_back(&mut harness.world, player, Currency::Mora, 11);
        assert_eq!(refused, Err(ChargeBackError::DebtOverflow(Currency::Mora)));
        assert_eq!(debt_of(&harness, Currency::Mora), u32::MAX - 10);

        charge_back(&mut harness.world, player, Currency::Mora, 10).unwrap();
        assert_eq!(debt_of(&harness, Currency::Mora), u32::MAX);
    }

    #[test]
    fn resin_and_legendary_keys_cannot_be_charged_back() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        give(&mut harness, Currency::LegendaryKey, 1);
        for currency in [Currency::Resin, Currency::LegendaryKey] {
            let refused = charge_back(&mut harness.world, player, currency, 1);
            assert_eq!(refused, Err(ChargeBackError::NoDebt(currency)));
        }
        assert_eq!(count(&harness.world, player, ItemId(107)), 1);
    }

    #[test]
    fn the_music_game_book_coin_is_granted_and_spent_as_its_prop() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let coins = |count| {
            Cost(vec![ItemCount {
                item: ItemId(207),
                count,
            }])
        };
        let one_book = [ItemCount {
            item: ItemId(207),
            count: 600,
        }];
        let reason = ActionReasonType::GM;

        let checked = check_grant(&mut harness.world, player, &one_book, reason.into());
        let report = grant(&mut harness.world, player, &one_book, reason.into());
        let granted = props_sent(&mut harness);

        assert_eq!(checked, Ok(()));
        assert_eq!(report.obtained[0].count, 600);
        assert_eq!(count(&harness.world, player, ItemId(207)), 600);
        assert_eq!(granted[&PlayerProp::MusicGameBookCoin.id()], 600);

        let short = check_cost(&harness.world, player, &coins(601), reason);
        let token = check_cost(&harness.world, player, &coins(600), reason).unwrap();
        pay(&mut harness.world, token);
        let paid = props_sent(&mut harness);

        assert_eq!(short.unwrap_err(), Retcode::MUSIC_GAME_BOOK_COIN_NOT_ENOUGH);
        assert_eq!(count(&harness.world, player, ItemId(207)), 0);
        assert_eq!(paid[&PlayerProp::MusicGameBookCoin.id()], 0);
    }

    #[test]
    fn the_pose_shop_coin_is_granted_and_spent_as_the_role_combat_coin_prop() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let coins = |count| {
            Cost(vec![ItemCount {
                item: ItemId(206),
                count,
            }])
        };
        let three_poses = [ItemCount {
            item: ItemId(206),
            count: 3,
        }];
        let reason = ActionReasonType::GM;

        let checked = check_grant(&mut harness.world, player, &three_poses, reason.into());
        let report = grant(&mut harness.world, player, &three_poses, reason.into());
        let granted = props_sent(&mut harness);

        assert_eq!(checked, Ok(()));
        assert_eq!(report.obtained[0].count, 3);
        assert_eq!(count(&harness.world, player, ItemId(206)), 3);
        assert_eq!(granted[&10053], 3);

        let short = check_cost(&harness.world, player, &coins(4), reason);
        let token = check_cost(&harness.world, player, &coins(3), reason).unwrap();
        pay(&mut harness.world, token);
        let paid = props_sent(&mut harness);

        assert_eq!(short.unwrap_err(), Retcode::ROLE_COMBAT_COIN_NOT_ENOUGH);
        assert_eq!(count(&harness.world, player, ItemId(206)), 0);
        assert_eq!(paid[&10053], 0);
    }

    #[test]
    fn the_beyond_exchange_coins_are_granted_onto_their_7_2_props() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let coins = [
            ItemCount {
                item: ItemId(232),
                count: 5,
            },
            ItemCount {
                item: ItemId(234),
                count: 7,
            },
        ];

        let report = grant(
            &mut harness.world,
            player,
            &coins,
            ActionReasonType::GM.into(),
        );
        let granted = props_sent(&mut harness);

        assert_eq!(report.obtained.len(), 2);
        assert_eq!(count(&harness.world, player, ItemId(232)), 5);
        assert_eq!(count(&harness.world, player, ItemId(234)), 7);
        assert_eq!(granted[&10065], 5);
        assert_eq!(granted[&10061], 7);
    }

    #[test]
    fn a_player_in_debt_cannot_pay_even_with_the_count_held() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        give(&mut harness, Currency::Mora, 5);
        let owed = CurrencyDebt(BTreeMap::from([(Currency::Mora, 10)]));
        harness.world.entity_mut(player).insert(owed);
        let cost = Cost(vec![ItemCount {
            item: ItemId(202),
            count: 1,
        }]);
        let checked = check_cost(
            &harness.world,
            harness.player,
            &cost,
            ActionReasonType::NONE,
        );
        assert_eq!(checked.unwrap_err(), Retcode::SCOIN_NOT_ENOUGH);
    }
}
