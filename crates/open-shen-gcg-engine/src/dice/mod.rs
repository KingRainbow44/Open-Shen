pub(crate) mod rng;

use serde::Deserialize;

use crate::dice::rng::DuelRng;
use crate::error::OpError;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
pub enum Element {
    Cryo,
    Hydro,
    Pyro,
    Electro,
    Anemo,
    Geo,
    Dendro,
}

impl Element {
    pub const ALL: [Self; 7] = [
        Self::Cryo,
        Self::Hydro,
        Self::Pyro,
        Self::Electro,
        Self::Anemo,
        Self::Geo,
        Self::Dendro,
    ];

    /// `GCGDiceSideType`, which puts Geo and Dendro before Anemo.
    pub const fn die_side(self) -> u32 {
        match self {
            Self::Cryo => 1,
            Self::Hydro => 2,
            Self::Pyro => 3,
            Self::Electro => 4,
            Self::Geo => 5,
            Self::Dendro => 6,
            Self::Anemo => 7,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
pub enum DieFace {
    /// `GCG_DICE_SIDE_TYPE_PAIMON`.
    Omni,
    Of(Element),
}

impl DieFace {
    const OMNI_SIDE: u32 = 8;

    pub const fn wire(self) -> u32 {
        match self {
            Self::Omni => Self::OMNI_SIDE,
            Self::Of(element) => element.die_side(),
        }
    }

    pub fn from_wire(side: u32) -> Option<Self> {
        if side == Self::OMNI_SIDE {
            return Some(Self::Omni);
        }

        Element::ALL
            .into_iter()
            .find(|element| element.die_side() == side)
            .map(Self::Of)
    }
}

/// A controller's dice in display order, each with the index the client knows it by.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dice {
    faces: Vec<DieFace>,
    /// Kept across costs: a spent slot empties and the first empty one is refilled.
    slots: Vec<u32>,
}

impl Dice {
    pub fn new(faces: Vec<DieFace>) -> Self {
        let slots = (0..).take(faces.len()).collect();

        Self { faces, slots }
    }

    /// Each die uniform over the eight sides.
    pub fn roll(count: u8, rng: &mut DuelRng) -> Self {
        let faces = (0..count)
            .map(|_| DieFace::from_wire(rng.below(DieFace::OMNI_SIDE) + 1).expect("sides 1 to 8"))
            .collect();

        Self::new(faces)
    }

    /// Omni, then `priority` in order, then the rest by count descending, ties by `Element`.
    pub fn sort(&mut self, priority: &[Element]) {
        let mut counts = [0usize; Element::ALL.len()];
        for face in &self.faces {
            if let DieFace::Of(element) = face {
                counts[*element as usize] += 1;
            }
        }

        let mut dice: Vec<(DieFace, u32)> = self
            .faces
            .iter()
            .copied()
            .zip(self.slots.iter().copied())
            .collect();
        dice.sort_by_key(|(face, _)| match face {
            DieFace::Omni => (0, 0, 0),
            DieFace::Of(element) => match priority.iter().position(|first| first == element) {
                Some(rank) => (1, rank, 0),
                None => (2, usize::MAX - counts[*element as usize], *element as usize),
            },
        });
        (self.faces, self.slots) = dice.into_iter().unzip();
    }

    pub fn faces(&self) -> &[DieFace] {
        &self.faces
    }

    pub fn slots(&self) -> &[u32] {
        &self.slots
    }

    /// Each die's client slot and face, in display order.
    pub fn slot_faces(&self) -> Vec<(u32, DieFace)> {
        self.slots
            .iter()
            .copied()
            .zip(self.faces.iter().copied())
            .collect()
    }

    /// The positions of the dice the client names by `slots`.
    ///
    /// An empty slot is a bad die.
    pub fn positions(&self, slots: &[u32]) -> Result<Vec<u32>, OpError> {
        slots
            .iter()
            .map(|&slot| {
                let position = self.slots.iter().position(|&held| held == slot);
                position
                    .and_then(|position| u32::try_from(position).ok())
                    .ok_or(OpError::BadDie(slot))
            })
            .collect()
    }

    /// The client slots of the dice at `positions`.
    pub fn slots_of(&self, positions: &[u32]) -> Vec<u32> {
        positions
            .iter()
            .map(|&position| self.slots[position as usize])
            .collect()
    }

    pub fn len(&self) -> usize {
        self.faces.len()
    }

    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }

    /// Drops the dice at `indices`.
    ///
    /// The others keep their order and slots.
    pub fn remove(&mut self, indices: &[u32]) {
        let mut index = 0;
        let kept: Vec<bool> = self
            .faces
            .iter()
            .map(|_| {
                let kept = !indices.contains(&index);
                index += 1;

                kept
            })
            .collect();

        let mut keep = kept.iter();
        self.faces
            .retain(|_| *keep.next().expect("one flag per die"));
        let mut keep = kept.iter();
        self.slots
            .retain(|_| *keep.next().expect("one flag per die"));
    }

    /// Turns the die at `position` into `face`, keeping its slot.
    pub fn set(&mut self, position: usize, face: DieFace) {
        self.faces[position] = face;
    }

    /// Adds `face` in the first empty slot.
    pub fn push(&mut self, face: DieFace) {
        let slot = (0..)
            .find(|slot| !self.slots.contains(slot))
            .expect("a free slot");
        self.faces.push(face);
        self.slots.push(slot);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CostKind {
    Element(Element),
    /// `GCG_COST_DICE_SAME`: every die one face, Omni wild.
    Matching,
    /// `GCG_COST_DICE_VOID`: any dice.
    Unaligned,
    Energy,
    /// Once per duel.
    Legend,
    /// Fighting Spirit its user must hold.
    ///
    /// The skill's own script spends it, not the cost.
    SpecialEnergy,
    /// Serpent's Subtlety, held and spent as `SpecialEnergy` is.
    SkirkSpecialEnergy,
}

impl CostKind {
    /// `GCGCostType`.
    pub const fn wire(self) -> u32 {
        match self {
            Self::Energy => 1,
            Self::Matching => 3,
            Self::Legend => 6,
            Self::Unaligned => 10,
            Self::Element(element) => 10 + element.die_side(),
            Self::SpecialEnergy => 19,
            Self::SkirkSpecialEnergy => 20,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CostItem {
    pub kind: CostKind,
    pub count: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cost(pub Vec<CostItem>);

impl Cost {
    pub fn dice_count(&self) -> usize {
        self.0
            .iter()
            .filter(|item| {
                !matches!(
                    item.kind,
                    CostKind::Energy
                        | CostKind::Legend
                        | CostKind::SpecialEnergy
                        | CostKind::SkirkSpecialEnergy
                )
            })
            .map(|item| usize::from(item.count))
            .sum()
    }

    pub fn energy(&self) -> u32 {
        self.count_of(CostKind::Energy)
    }

    pub fn legend(&self) -> bool {
        self.count_of(CostKind::Legend) > 0
    }

    pub fn special_energy(&self) -> u32 {
        self.count_of(CostKind::SpecialEnergy)
    }

    pub fn skirk_special_energy(&self) -> u32 {
        self.count_of(CostKind::SkirkSpecialEnergy)
    }

    fn count_of(&self, kind: CostKind) -> u32 {
        self.0
            .iter()
            .filter(|item| item.kind == kind)
            .map(|item| u32::from(item.count))
            .sum()
    }
}

/// What a checked selection takes: the dice indices ascending, energy, the legend use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Payment {
    pub dice: Vec<u32>,
    pub energy: u32,
    pub legend: bool,
}

/// Checks that `selected` (indices into `dice`) pays `cost` exactly, with no die to spare.
pub fn pay(dice: &Dice, selected: &[u32], cost: &Cost, energy: u32) -> Result<Payment, OpError> {
    let mut indices = selected.to_vec();
    indices.sort_unstable();
    if let Some(&bad) = indices.iter().find(|&&index| index as usize >= dice.len()) {
        return Err(OpError::BadDie(bad));
    }

    if indices.windows(2).any(|pair| pair[0] == pair[1]) || indices.len() != cost.dice_count() {
        return Err(OpError::CannotPay);
    }

    if energy < cost.energy() {
        return Err(OpError::CannotPay);
    }

    let faces: Vec<DieFace> = indices
        .iter()
        .map(|&index| dice.faces[index as usize])
        .collect();
    if !covers(faces, cost) {
        return Err(OpError::CannotPay);
    }

    Ok(Payment {
        dice: indices,
        energy: cost.energy(),
        legend: cost.legend(),
    })
}

/// Element costs take their own face before Omni, so Omni stays free for Matching.
fn covers(mut faces: Vec<DieFace>, cost: &Cost) -> bool {
    for item in &cost.0 {
        let CostKind::Element(element) = item.kind else {
            continue;
        };

        for _ in 0..item.count {
            let own = faces.iter().position(|face| *face == DieFace::Of(element));
            let Some(found) = own.or_else(|| faces.iter().position(|face| *face == DieFace::Omni))
            else {
                return false;
            };
            faces.swap_remove(found);
        }
    }

    let matching: usize = cost
        .0
        .iter()
        .filter(|item| item.kind == CostKind::Matching)
        .map(|item| usize::from(item.count))
        .sum();
    if matching == 0 {
        return true;
    }

    let omni = faces.iter().filter(|face| **face == DieFace::Omni).count();
    let best = Element::ALL
        .into_iter()
        .map(|element| {
            faces
                .iter()
                .filter(|face| **face == DieFace::Of(element))
                .count()
        })
        .max()
        .unwrap_or(0);

    best + omni >= matching
}

#[cfg(test)]
mod tests {
    use super::*;

    use CostKind::{Matching, Unaligned};
    use DieFace::{Of, Omni};
    use Element::{Anemo, Cryo, Dendro, Electro, Geo, Hydro, Pyro};

    fn cost(items: &[(CostKind, u8)]) -> Cost {
        Cost(
            items
                .iter()
                .map(|&(kind, count)| CostItem { kind, count })
                .collect(),
        )
    }

    #[test]
    fn cost_kinds_match_gcg_cost_type() {
        let elements: Vec<u32> = Element::ALL
            .into_iter()
            .map(|element| CostKind::Element(element).wire())
            .collect();

        assert_eq!(elements, [11, 12, 13, 14, 17, 15, 16]);
        assert_eq!(
            [CostKind::Energy, Matching, CostKind::Legend, Unaligned].map(CostKind::wire),
            [1, 3, 6, 10]
        );
    }

    #[test]
    fn fighting_spirit_is_cost_type_19_and_takes_no_die() {
        let burst = cost(&[(CostKind::Element(Pyro), 4), (CostKind::SpecialEnergy, 3)]);
        assert_eq!(CostKind::SpecialEnergy.wire(), 19);
        assert_eq!(burst.dice_count(), 4);
        assert_eq!(burst.special_energy(), 3);
    }

    #[test]
    fn serpents_subtlety_is_cost_type_20_and_takes_no_die() {
        let burst = cost(&[
            (CostKind::Element(Cryo), 3),
            (CostKind::SkirkSpecialEnergy, 2),
        ]);
        assert_eq!(CostKind::SkirkSpecialEnergy.wire(), 20);
        assert_eq!(burst.dice_count(), 3);
        assert_eq!(burst.skirk_special_energy(), 2);
        assert_eq!(burst.special_energy(), 0);
    }

    #[test]
    fn die_sides_match_gcg_dice_side_type() {
        let sides: Vec<u32> = Element::ALL.into_iter().map(Element::die_side).collect();

        assert_eq!(sides, [1, 2, 3, 4, 7, 5, 6]);
        assert_eq!(Omni.wire(), 8);
        assert_eq!(DieFace::from_wire(7), Some(Of(Anemo)));
        assert_eq!(DieFace::from_wire(0), None);
    }

    #[test]
    fn dice_keep_their_client_slots_across_a_cost_a_sort_and_an_added_die() {
        let mut dice = Dice::new(vec![Omni, Of(Pyro), Of(Cryo), Of(Anemo), Of(Electro)]);

        dice.remove(&[1, 2]);
        assert_eq!(dice.slots(), [0, 3, 4]);
        assert_eq!(dice.positions(&[4, 0]), Ok(vec![2, 0]));
        assert_eq!(dice.positions(&[1]), Err(OpError::BadDie(1)));
        dice.set(2, Of(Pyro));
        dice.push(Of(Cryo));
        dice.sort(&[Pyro]);

        assert_eq!(
            dice.slot_faces(),
            [(0, Omni), (4, Of(Pyro)), (1, Of(Cryo)), (3, Of(Anemo))]
        );
    }

    #[test]
    fn dice_sort_puts_omni_first_then_living_character_elements() {
        let mut dice = Dice::new(vec![
            Of(Geo),
            Of(Pyro),
            Of(Hydro),
            Omni,
            Of(Geo),
            Of(Cryo),
            Of(Pyro),
            Of(Dendro),
            Omni,
            Of(Anemo),
        ]);

        dice.sort(&[Cryo, Pyro]);

        assert_eq!(
            dice.faces(),
            [
                Omni,
                Omni,
                Of(Cryo),
                Of(Pyro),
                Of(Pyro),
                Of(Geo),
                Of(Geo),
                Of(Hydro),
                Of(Anemo),
                Of(Dendro)
            ]
        );
    }

    #[test]
    fn a_roll_draws_each_side_and_is_fixed_by_the_seed() {
        let first = Dice::roll(8, &mut DuelRng::new(3));
        let again = Dice::roll(8, &mut DuelRng::new(3));
        let many = Dice::roll(200, &mut DuelRng::new(4));

        assert_eq!(first, again);
        assert_eq!(first.len(), 8);
        assert!(many.faces().contains(&Omni));

        for element in Element::ALL {
            assert!(many.faces().contains(&Of(element)), "{element:?}");
        }
    }

    #[test]
    fn removing_dice_keeps_the_others_in_order() {
        let mut dice = Dice::new(vec![Omni, Of(Cryo), Of(Pyro), Of(Geo)]);

        dice.remove(&[2, 0]);

        assert_eq!(dice.faces(), [Of(Cryo), Of(Geo)]);
    }

    #[test]
    fn an_element_cost_takes_its_own_face_or_omni() {
        let dice = Dice::new(vec![Omni, Of(Cryo), Of(Cryo), Of(Pyro)]);
        let skill = cost(&[(CostKind::Element(Cryo), 3)]);

        assert_eq!(pay(&dice, &[0, 1, 2], &skill, 0).unwrap().dice, [0, 1, 2]);
        assert_eq!(pay(&dice, &[1, 2, 3], &skill, 0), Err(OpError::CannotPay));
    }

    #[test]
    fn matching_cost_accepts_one_face_with_omni_wild_and_rejects_mixed() {
        let dice = Dice::new(vec![Omni, Of(Hydro), Of(Hydro), Of(Pyro), Omni]);
        let matching = cost(&[(Matching, 3)]);

        assert!(pay(&dice, &[0, 1, 2], &matching, 0).is_ok());
        assert!(pay(&dice, &[0, 3, 4], &matching, 0).is_ok());
        assert_eq!(
            pay(&dice, &[1, 2, 3], &matching, 0),
            Err(OpError::CannotPay)
        );
    }

    #[test]
    fn an_element_and_unaligned_cost_accepts_any_rest() {
        let dice = Dice::new(vec![Of(Electro), Of(Geo), Of(Dendro), Of(Cryo)]);
        let attack = cost(&[(CostKind::Element(Electro), 1), (Unaligned, 2)]);

        assert!(pay(&dice, &[2, 0, 1], &attack, 0).is_ok());
        assert_eq!(pay(&dice, &[1, 2, 3], &attack, 0), Err(OpError::CannotPay));
    }

    #[test]
    fn pay_rejects_a_selection_with_an_extra_die() {
        let dice = Dice::new(vec![Omni, Of(Cryo), Of(Cryo), Of(Pyro)]);
        let switch = cost(&[(Unaligned, 1)]);

        assert_eq!(pay(&dice, &[0, 1], &switch, 0), Err(OpError::CannotPay));
        assert_eq!(pay(&dice, &[], &switch, 0), Err(OpError::CannotPay));
        assert_eq!(
            pay(&dice, &[1, 1], &cost(&[(Unaligned, 2)]), 0),
            Err(OpError::CannotPay)
        );
        assert_eq!(pay(&dice, &[4], &switch, 0), Err(OpError::BadDie(4)));
    }

    #[test]
    fn energy_cost_requires_full_energy_and_empties_it() {
        let dice = Dice::new(vec![Of(Cryo), Of(Cryo), Of(Cryo)]);
        let burst = cost(&[(CostKind::Element(Cryo), 3), (CostKind::Energy, 3)]);

        let paid = pay(&dice, &[0, 1, 2], &burst, 3).unwrap();

        assert_eq!(paid.energy, 3);
        assert_eq!(pay(&dice, &[0, 1, 2], &burst, 2), Err(OpError::CannotPay));
    }

    #[test]
    fn a_legend_cost_is_reported_on_the_payment() {
        let dice = Dice::new(vec![Omni]);
        let legend = cost(&[(CostKind::Legend, 1)]);

        let paid = pay(&dice, &[], &legend, 0).unwrap();

        assert!(paid.legend);
        assert!(paid.dice.is_empty());
    }
}
