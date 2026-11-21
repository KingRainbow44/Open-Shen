use crate::dice::Element;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DamageElement {
    Physical,
    Piercing,
    Of(Element),
}
