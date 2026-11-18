use std::collections::{BTreeMap, BTreeSet, HashMap};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::Retcode;
use open_shen_types::{Guid, ItemId};

use crate::basic::props::PlayerProp;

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

/// `ItemStacks::count` of the player, 0 when it has none.
pub fn count(world: &World, player: Entity, item: ItemId) -> u32 {
    world
        .get::<ItemStacks>(player)
        .map_or(0, |stacks| stacks.count(item))
}

/// Every item id ever obtained; drives `ItemHint.is_new`.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct ItemHistory(pub(crate) BTreeSet<ItemId>);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Currency {
    Primogem,
    Mora,
    Genesis,
    RealmCurrency,
    Resin,
    LegendaryKey,
    GcgCoin,
}

impl Currency {
    pub const ALL: [Self; 7] = [
        Self::Primogem,
        Self::Mora,
        Self::Genesis,
        Self::RealmCurrency,
        Self::Resin,
        Self::LegendaryKey,
        Self::GcgCoin,
    ];

    /// 205 is the 7.2 card game coin (`UI_GcgIcon_CardCurrency`); 3.4 has no such item.
    pub const fn item_id(self) -> ItemId {
        ItemId(match self {
            Self::Primogem => 201,
            Self::Mora => 202,
            Self::Genesis => 203,
            Self::RealmCurrency => 204,
            Self::Resin => 106,
            Self::LegendaryKey => 107,
            Self::GcgCoin => 205,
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
        }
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
    use open_shen_types::Uid;

    use super::*;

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
}
