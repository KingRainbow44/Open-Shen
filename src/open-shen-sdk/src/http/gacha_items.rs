//! What the wish pages show for one item: its name, rarity and kind, read from the pack.

use open_shen_resources::{Lang, MaterialType, NameKind, QualityType, ResourcePack};
use open_shen_types::{AvatarId, ItemId};

/// The official history page's item type column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ItemKind {
    Character,
    Weapon,
}

impl ItemKind {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Character => "Character",
            Self::Weapon => "Weapon",
        }
    }
}

/// `name`, `rarity` and `kind` are `None` without a pack or for an id it does not know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ItemLabel<'p> {
    pub id: ItemId,
    pub name: Option<&'p str>,
    pub rarity: Option<u8>,
    pub kind: Option<ItemKind>,
}

/// An avatar, a weapon or a material, the last a Character when it is an avatar's card.
pub(crate) fn item_label(pack: Option<&ResourcePack>, id: ItemId, lang: Lang) -> ItemLabel<'_> {
    let unknown = ItemLabel {
        id,
        name: None,
        rarity: None,
        kind: None,
    };
    let Some(pack) = pack else {
        return unknown;
    };

    let name = move |kind: NameKind| {
        let names = pack.names();
        names
            .name(kind, lang, id.0)
            .or_else(|| names.name(kind, Lang::En, id.0))
    };
    if let Some(avatar) = pack.avatar().avatars.get(AvatarId(id.0)) {
        return ItemLabel {
            name: name(NameKind::Avatar),
            rarity: avatar_rarity(avatar.quality_type),
            kind: Some(ItemKind::Character),
            ..unknown
        };
    }
    if let Some(weapon) = pack.weapon().weapons.get(id) {
        return ItemLabel {
            name: name(NameKind::Item),
            rarity: rank(weapon.rank_level),
            kind: Some(ItemKind::Weapon),
            ..unknown
        };
    }

    let Some(material) = pack.item().materials.get(id) else {
        return ItemLabel {
            name: name(NameKind::Item),
            ..unknown
        };
    };
    let card = material.material_type == MaterialType::Avatar;
    ItemLabel {
        name: name(NameKind::Item),
        rarity: rank(material.rank_level),
        kind: card.then_some(ItemKind::Character),
        ..unknown
    }
}

/// The client's `lang` query (`en`, `en-us`, `zh-cn`, `ja-jp`, ...); anything else is `En`.
pub(crate) fn page_lang(lang: &str) -> Lang {
    let lang = lang.to_ascii_lowercase();
    let (language, region) = lang.split_once('-').unwrap_or((&lang, ""));
    match (language, region) {
        ("zh", "tw") => Lang::Cht,
        ("zh", _) => Lang::Chs,
        ("de", _) => Lang::De,
        ("es", _) => Lang::Es,
        ("fr", _) => Lang::Fr,
        ("id", _) => Lang::Id,
        ("it", _) => Lang::It,
        ("ja", _) => Lang::Jp,
        ("ko", _) => Lang::Kr,
        ("pt", _) => Lang::Pt,
        ("ru", _) => Lang::Ru,
        ("th", _) => Lang::Th,
        ("tr", _) => Lang::Tr,
        ("vi", _) => Lang::Vi,
        _ => Lang::En,
    }
}

/// `Venti (5-Star)`, escaped; the id stands in for a name the pack lacks.
pub(crate) fn name_text(label: &ItemLabel) -> String {
    let name = label.name.map_or_else(|| label.id.0.to_string(), escape);
    match label.rarity {
        Some(rarity @ 4..=5) => format!("{name} ({rarity}-Star)"),
        _ => name,
    }
}

/// `<td class="rank-5">Venti (5-Star)</td>`, the class colouring it by rarity.
pub(crate) fn name_cell(label: &ItemLabel) -> String {
    let text = name_text(label);
    match label.rarity {
        Some(rarity) => format!("<td class=\"rank-{rarity}\">{text}</td>"),
        None => format!("<td>{text}</td>"),
    }
}

/// Names come from the pack, and some carry an apostrophe ("Amos' Bow").
fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            other => escaped.push(other),
        }
    }
    escaped
}

fn avatar_rarity(quality: QualityType) -> Option<u8> {
    match quality {
        QualityType::Orange | QualityType::OrangeSp => Some(5),
        QualityType::Purple => Some(4),
        QualityType::None
        | QualityType::White
        | QualityType::Green
        | QualityType::Blue
        | QualityType::Unknown => None,
    }
}

/// `rankLevel` is 1 to 5; anything else is no rarity.
fn rank(level: u32) -> Option<u8> {
    u8::try_from(level)
        .ok()
        .filter(|rank| (1..=5).contains(rank))
}

/// A pack of two avatars, one avatar card, two weapons and Mora; Venti also named in Japanese.
#[cfg(test)]
pub(crate) mod fixtures {
    use std::collections::BTreeMap;

    use open_shen_resources::{
        AvatarRow, AvatarTables, ItemTables, MaterialRow, NameIndex, NameRow, Table, WeaponRow,
        WeaponTables,
    };

    use super::*;

    pub(crate) const VENTI: u32 = 10_000_022;
    pub(crate) const VENTI_CARD: u32 = 1022;
    pub(crate) const NOELLE: u32 = 10_000_034;
    pub(crate) const COOL_STEEL: u32 = 11_301;
    pub(crate) const AMOS_BOW: u32 = 15_502;
    pub(crate) const MORA: u32 = 202;

    fn named(kind: NameKind, id: u32, name: &str) -> NameRow {
        NameRow {
            kind,
            id,
            name: name.to_owned(),
        }
    }

    pub(crate) fn test_pack() -> ResourcePack {
        let avatar = |id, quality_type| AvatarRow {
            id: AvatarId(id),
            quality_type,
            ..AvatarRow::default()
        };
        let avatars = AvatarTables {
            avatars: Table::from_rows(
                "avatars",
                vec![
                    avatar(VENTI, QualityType::Orange),
                    avatar(NOELLE, QualityType::Purple),
                ],
            )
            .unwrap(),
            ..AvatarTables::default()
        };
        let weapon = |id, rank_level| WeaponRow {
            id: ItemId(id),
            rank_level,
            ..WeaponRow::default()
        };
        let weapons = WeaponTables {
            weapons: Table::from_rows("weapons", vec![weapon(COOL_STEEL, 3), weapon(AMOS_BOW, 5)])
                .unwrap(),
            ..WeaponTables::default()
        };
        let card = MaterialRow {
            id: ItemId(VENTI_CARD),
            material_type: MaterialType::Avatar,
            rank_level: 5,
            ..MaterialRow::default()
        };
        let mora = MaterialRow {
            id: ItemId(MORA),
            ..MaterialRow::default()
        };
        let items = ItemTables {
            materials: Table::from_rows("materials", vec![card, mora]).unwrap(),
            ..ItemTables::default()
        };
        let english = vec![
            named(NameKind::Avatar, VENTI, "Venti"),
            named(NameKind::Avatar, NOELLE, "Noelle"),
            named(NameKind::Item, VENTI_CARD, "Venti"),
            named(NameKind::Item, COOL_STEEL, "Cool Steel"),
            named(NameKind::Item, AMOS_BOW, "Amos' Bow"),
            named(NameKind::Item, MORA, "Mora"),
        ];
        let japanese = vec![named(NameKind::Avatar, VENTI, "ウェンティ")];
        let names =
            NameIndex::from_rows(BTreeMap::from([(Lang::En, english), (Lang::Jp, japanese)]));

        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_avatar(avatars);
        pack.set_weapon(weapons);
        pack.set_item(items);
        pack.set_names(names);
        pack
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;

    fn label(pack: &ResourcePack, id: u32) -> ItemLabel<'_> {
        item_label(Some(pack), ItemId(id), Lang::En)
    }

    #[test]
    fn item_label_without_a_pack_is_the_id_only() {
        let label = item_label(None, ItemId(VENTI), Lang::En);

        assert_eq!(
            (label.id, label.name, label.rarity, label.kind),
            (ItemId(VENTI), None, None, None)
        );
    }

    #[test]
    fn item_label_names_an_avatar_and_its_rarity() {
        let pack = test_pack();

        let venti = label(&pack, VENTI);
        let noelle = label(&pack, NOELLE);

        assert_eq!(
            (venti.name, venti.rarity, venti.kind),
            (Some("Venti"), Some(5), Some(ItemKind::Character))
        );
        assert_eq!((noelle.name, noelle.rarity), (Some("Noelle"), Some(4)));
    }

    #[test]
    fn item_label_names_a_weapon_by_its_rank_level() {
        let pack = test_pack();

        let steel = label(&pack, COOL_STEEL);

        assert_eq!(
            (steel.name, steel.rarity, steel.kind),
            (Some("Cool Steel"), Some(3), Some(ItemKind::Weapon))
        );
    }

    #[test]
    fn item_label_names_an_avatar_card_as_a_character() {
        let pack = test_pack();

        let card = label(&pack, VENTI_CARD);
        let mora = label(&pack, MORA);

        assert_eq!(
            (card.name, card.rarity, card.kind),
            (Some("Venti"), Some(5), Some(ItemKind::Character))
        );
        assert_eq!(
            (mora.name, mora.rarity, mora.kind),
            (Some("Mora"), None, None)
        );
    }

    #[test]
    fn item_label_falls_back_to_english_names() {
        let pack = test_pack();

        let venti = item_label(Some(&pack), ItemId(VENTI), Lang::Jp);
        let noelle = item_label(Some(&pack), ItemId(NOELLE), Lang::Jp);
        let steel = item_label(Some(&pack), ItemId(COOL_STEEL), Lang::Kr);

        assert_eq!(venti.name, Some("ウェンティ"));
        assert_eq!(noelle.name, Some("Noelle"));
        assert_eq!(steel.name, Some("Cool Steel"));
    }

    #[test]
    fn an_unknown_item_id_keeps_the_id() {
        let pack = test_pack();

        let unknown = label(&pack, 99_999);

        assert_eq!(
            (unknown.name, unknown.rarity, unknown.kind),
            (None, None, None)
        );
        assert_eq!(name_cell(&unknown), "<td>99999</td>");
    }

    #[test]
    fn page_lang_maps_the_client_codes_and_defaults_to_english() {
        let codes = [
            ("en", Lang::En),
            ("en-us", Lang::En),
            ("zh-cn", Lang::Chs),
            ("zh-TW", Lang::Cht),
            ("ja-jp", Lang::Jp),
            ("ja", Lang::Jp),
            ("ko-kr", Lang::Kr),
            ("pt-pt", Lang::Pt),
            ("vi-vn", Lang::Vi),
            ("", Lang::En),
            ("xx-yy", Lang::En),
        ];
        for (code, lang) in codes {
            assert_eq!(page_lang(code), lang, "{code}");
        }
    }

    #[test]
    fn the_name_cell_escapes_the_name_and_shows_the_stars() {
        let pack = test_pack();

        let amos = name_cell(&label(&pack, AMOS_BOW));
        let steel = name_cell(&label(&pack, COOL_STEEL));

        assert_eq!(amos, "<td class=\"rank-5\">Amos&#39; Bow (5-Star)</td>");
        assert_eq!(steel, "<td class=\"rank-3\">Cool Steel</td>");
        assert_eq!(
            escape("<a href=\"x\">&</a>"),
            "&lt;a href=&quot;x&quot;&gt;&amp;&lt;/a&gt;"
        );
    }
}
