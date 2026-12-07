use crate::script::CardTag;

/// The 7.1 client's `GCGTagType` values.
///
/// 4.0 to 7.1 only ever added members, so 7.2 reads these.
const TAG_VALUES: [(&str, u32); 63] = [
    ("GCG_TAG_UNIQUE", 1),
    ("GCG_TAG_SLOWLY", 2),
    ("GCG_TAG_WEAPON", 3),
    ("GCG_TAG_ARTIFACT", 4),
    ("GCG_TAG_FORBIDDEN_ATTACK", 5),
    ("GCG_TAG_TALENT", 6),
    ("GCG_TAG_LEGEND", 7),
    ("GCG_TAG_SKILL", 8),
    ("GCG_TAG_SHEILD", 10),
    ("GCG_TAG_VEHICLE", 11),
    ("GCG_TAG_PREPARE_SKILL", 12),
    ("GCG_TAG_HEXENZIRKEL", 13),
    ("GCG_TAG_FOOD", 101),
    ("GCG_TAG_ITEM", 102),
    ("GCG_TAG_ALLY", 103),
    ("GCG_TAG_PLACE", 104),
    ("GCG_TAG_RESONANCE", 105),
    ("GCG_TAG_WEAPON_NONE", 200),
    ("GCG_TAG_WEAPON_SWORD", 201),
    ("GCG_TAG_WEAPON_CATALYST", 202),
    ("GCG_TAG_WEAPON_CLAYMORE", 203),
    ("GCG_TAG_WEAPON_BOW", 204),
    ("GCG_TAG_WEAPON_POLE", 205),
    ("GCG_TAG_ELEMENT_NONE", 300),
    ("GCG_TAG_ELEMENT_CRYO", 301),
    ("GCG_TAG_ELEMENT_HYDRO", 302),
    ("GCG_TAG_ELEMENT_PYRO", 303),
    ("GCG_TAG_ELEMENT_ELECTRO", 304),
    ("GCG_TAG_ELEMENT_GEO", 305),
    ("GCG_TAG_ELEMENT_DENDRO", 306),
    ("GCG_TAG_ELEMENT_ANEMO", 307),
    ("GCG_TAG_NATION_MONDSTADT", 401),
    ("GCG_TAG_NATION_LIYUE", 402),
    ("GCG_TAG_NATION_INAZUMA", 403),
    ("GCG_TAG_NATION_SUMERU", 404),
    ("GCG_TAG_NATION_FONTAINE", 405),
    ("GCG_TAG_NATION_NATLAN", 406),
    ("GCG_TAG_NATION_SNEZHNAYA", 407),
    ("GCG_TAG_NATION_KHAENRIAH", 408),
    ("GCG_TAG_NATION_SIMULANKA", 409),
    ("GCG_TAG_NATION_COSMIC_CALAMITY", 410),
    ("GCG_TAG_NATION_NODKRAI", 411),
    ("GCG_TAG_CAMP_FATUI", 501),
    ("GCG_TAG_CAMP_HILICHURL", 502),
    ("GCG_TAG_CAMP_MONSTER", 503),
    ("GCG_TAG_CAMP_KAIRAGI", 504),
    ("GCG_TAG_CAMP_EREMITE", 505),
    ("GCG_TAG_CAMP_SACREAD", 506),
    ("GCG_TAG_DENDRO_PRODUCE", 601),
    ("GCG_TAG_ARKHE_OUSIA", 602),
    ("GCG_TAG_ARKHE_PNEUMA", 603),
    ("GCG_TAG_FALL_ATTACK", 604),
    ("GCG_TAG_NYX_STATE", 605),
    ("GCG_TAG_IMMUNE_FREEZING", 701),
    ("GCG_TAG_IMMUNE_CONTROL", 702),
    ("GCG_TAG_SUB_HURT", 703),
    ("GCG_TAG_RETURNED", 704),
    ("GCG_TAG_DISABLE", 705),
    ("GCG_TAG_NON_DISCOVERABLE", 706),
    ("GCG_TAG_ADVENTURE_PLACE", 707),
    ("GCG_TAG_CARD_BLESSING", 708),
    ("GCG_TAG_NOT_HENSHIN", 709),
    ("GCG_TAG_ABC", 10000),
];

impl CardTag {
    /// The client's `GCGTagType` value.
    ///
    /// `None` for a name the client enum lacks.
    pub fn wire(&self) -> Option<u32> {
        TAG_VALUES
            .iter()
            .find(|(name, _)| *name == self.0)
            .map(|(_, value)| *value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(name: &str) -> CardTag {
        CardTag(name.to_owned())
    }

    #[test]
    fn tags_take_the_client_enum_values_and_an_unknown_name_takes_none() {
        assert_eq!(tag("GCG_TAG_UNIQUE").wire(), Some(1));
        assert_eq!(tag("GCG_TAG_FOOD").wire(), Some(101));
        assert_eq!(tag("GCG_TAG_WEAPON_SWORD").wire(), Some(201));
        assert_eq!(tag("GCG_TAG_ELEMENT_CRYO").wire(), Some(301));
        assert_eq!(tag("GCG_TAG_NATION_NODKRAI").wire(), Some(411));
        assert_eq!(tag("GCG_TAG_NYX_STATE").wire(), Some(605));
        assert_eq!(tag("GCG_TAG_NOT_HENSHIN").wire(), Some(709));
        assert_eq!(tag("GCG_TAG_SOMETHING_NEW").wire(), None);
    }
}
