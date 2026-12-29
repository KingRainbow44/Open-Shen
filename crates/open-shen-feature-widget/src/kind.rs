//! `WidgetKind` from a config class name, the recovered 7.2 one or the legacy one.

use open_shen_resources::{WidgetRow, WidgetTables};
use open_shen_types::ItemId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WidgetKind {
    AnchorPoint,
    Bonfire,
    LunchBox,
    GadgetCreator,
    GadgetBuilder,
    OpenPage,
    ToyInstrument,
    ToyCrystal,
    QuickHitTree,
    AddBuffToy,
    ClientDetector,
    OneoffGatherPointDetector,
    TreasureMapDetector,
    /// The treasure compasses of Nod-Krai, the Temple of Space and Snezhnaya.
    Seeker,
    LightStone,
    ClientCollector,
    Camera,
    ScanCamera,
    TakePhoto,
    CaptureAnimal,
    AbilityGroupGenerator,
    AttachAbilityGroup,
    UseAttachAbilityTrigger,
    ThunderBirdFeather,
    WeatherWizard,
    Background,
    FireworksLauncher,
    Sorush,
    /// The Crystalfly Trap, placed from the bag alone.
    WispCage,
    /// Activity-only kinds such as the miracle ring and water sprite: answered, never built.
    Activity,
}

impl WidgetKind {
    /// The attach ability group config and the capture class that extends it.
    pub const fn toggles_ability_group(self) -> bool {
        matches!(self, Self::AttachAbilityGroup | Self::CaptureAnimal)
    }
}

/// 7.2 `$type`s named by a legacy row, their own fields, or the client's runtime class.
const RECOVERED_TYPES: &[(&str, &str)] = &[
    ("AAOGPILGKKL", "ConfigWidgetScanCamera"),
    ("AGAMNLEIMPF", "ConfigWidgetToyClintCollector"),
    ("BJDIOFNCDCA", "ConfigWidgetCaptureAnimal"),
    ("BNPBPADCCIP", "ConfigWidgetAddBuff"),
    ("BPNGHEGFPJL", "ConfigWidgetToyInstrument"),
    ("CAFNKBOKIPM", "ConfigWidgetDigScanner"),
    ("CBPCAHKFPNL", "ConfigWidgetToyWaterSprite"),
    ("CGFHBPBIJEB", "ConfigWidgetActivityGacha"),
    ("DBDDDDGMNND", "ConfigWidgetToyAbilityGroupGenerator"),
    ("DDECJCBIBNB", "ConfigWidgetToyCamera"),
    ("DIIICBCIHNK", "ConfigWidgetUseAttachAbilityTrigger"),
    // The teapot's Place sends `widget_creator_info`, which only the creators read.
    ("DIKGGOAFEFN", "ConfigWidgetToyAdeptiAbode"),
    ("DLLBAMHDDOL", "ConfigWidgetCoinCollect"),
    ("EGOMJBEGMOK", "ConfigWidgetToySeeker"),
    // A subclass of the creator base without a field of its own.
    ("EIDINCDAEMB", "ConfigWidgetToyCreateGadgetBase"),
    ("FAJAABMDEJF", "ConfigWidgetAranaraController"),
    ("FBLCMELPKCG", "ConfigWidgetToyCrystal"),
    ("FDOPJBAOEPN", "ConfigWidgetToySeeker"),
    ("FLKLMICONBL", "ConfigWidgetFishing"),
    ("GBOKAEILIOK", "ConfigWidgetRockBoardDetector"),
    ("GDHOBMCFAHB", "ConfigWidgetWeatherWizard"),
    ("GIKIBABBIPO", "ConfigWidgetToyClintDetector"),
    ("GJFBJPLDEEE", "ConfigWidgetToySeeker"),
    ("GJKILFFOEKN", "ConfigWidgetToyHitTree"),
    ("HFCFOMFPEFM", "ConfigWidgetToyCreateGadgetBase"),
    ("HIPJMEDMBNO", "ConfigWidgetToyMiracleRing"),
    ("HNCFFPEJDPL", "ConfigWidgetToyGadgetBuilder"),
    // Sandrone's tea table: its placing sends `creator_info` too.
    ("IGNGDDODCAN", "ConfigWidgetToyTeaTable"),
    ("JPOOPJPKPOC", "ConfigWidgetToyBlessingCamera"),
    ("LAGGOAJNAML", "ConfigWidgetUseAttachAbilityGroup"),
    ("LHBECPIOJCM", "ConfigWidgetToyTreasureMapDetector"),
    ("LMLHEICPNOG", "ConfigWidgetToyFeather"),
    ("MDFBMCJMCFI", "ConfigWidgetToyOneoffGatherPointDetector"),
    ("MFHKLODLEDM", "ConfigWidgetToyBonfire"),
    ("MGNMPOBMBOD", "ConfigWidgetSorush"),
    ("MIHPFGFBMEC", "ConfigWidgetToyTakePhoto"),
    ("MJDPJJBINAD", "ConfigWidgetToyAnchorPoint"),
    ("NBCLJEHMLFN", "ConfigWidgetToyWispCage"),
    ("NOAMDEHLMDJ", "ConfigWidgetToyWindFieldItem"),
    ("OGGDFHPOGDO", "ConfigWidgetFireworksLauncher"),
    ("OPDOKGCHLGG", "ConfigWidgetToyLunchBox"),
    ("PIFIPONNLFD", "ConfigWidgetToyZoomLens"),
    ("PJONBJIKAPC", "ConfigWidgetLightStone"),
    ("PMAMJFPOLLE", "ConfigWidgetToyOpenPage"),
];

/// A recovered 7.2 `$type`'s kind, or a 3.4 `ConfigWidgetToy*` or legacy `ConfigWidget*` one.
pub fn kind_of_type(name: &str) -> Option<WidgetKind> {
    let kind = match class_core(name)? {
        "AnchorPoint" => WidgetKind::AnchorPoint,
        "Bonfire" => WidgetKind::Bonfire,
        "LunchBox" => WidgetKind::LunchBox,
        // The 7.3 client places the bare base class too, which the 3.4 server built nothing for.
        "AdeptiAbode" | "CreateGadgetBase" | "TeaTable" => WidgetKind::GadgetCreator,
        "GadgetBuilder" => WidgetKind::GadgetBuilder,
        "OpenPage" => WidgetKind::OpenPage,
        "Instrument" => WidgetKind::ToyInstrument,
        "Crystal" => WidgetKind::ToyCrystal,
        "HitTree" => WidgetKind::QuickHitTree,
        "AddBuff" | "AddBuffToy" => WidgetKind::AddBuffToy,
        // 3.4 spells the new classes `Clint`.
        "ClientDetector" | "ClintDetector" => WidgetKind::ClientDetector,
        "OneoffGatherPointDetector" => WidgetKind::OneoffGatherPointDetector,
        "TreasureMapDetector" => WidgetKind::TreasureMapDetector,
        "Seeker" => WidgetKind::Seeker,
        "LightStone" => WidgetKind::LightStone,
        "ClientCollector" | "ClintCollector" => WidgetKind::ClientCollector,
        "Camera" => WidgetKind::Camera,
        "ScanCamera" => WidgetKind::ScanCamera,
        "TakePhoto" => WidgetKind::TakePhoto,
        "CaptureAnimal" => WidgetKind::CaptureAnimal,
        // 3.4 has no attach avatar class: the generator took its rows.
        "AbilityGroupGenerator" | "AttachAvatar" => WidgetKind::AbilityGroupGenerator,
        "UseAttachAbilityGroup" | "UseAttachAbilityGroupToy" => WidgetKind::AttachAbilityGroup,
        // The wind generator only adds a check of its own on the client, that you glide.
        "UseAttachAbilityTrigger" | "WindFieldItem" => WidgetKind::UseAttachAbilityTrigger,
        "Feather" => WidgetKind::ThunderBirdFeather,
        "WeatherWizard" => WidgetKind::WeatherWizard,
        // Fishing and the zoom lens are background widgets with fields of their own only.
        "Background" | "Fishing" | "ZoomLens" => WidgetKind::Background,
        "FireworksLauncher" => WidgetKind::FireworksLauncher,
        "Sorush" => WidgetKind::Sorush,
        "WispCage" => WidgetKind::WispCage,
        "ActivityGacha" | "AranaraController" | "CoinCollect" | "DigScanner"
        | "RockBoardDetector" | "MiracleRing" | "WaterSprite" | "WaterSpriteToy" => {
            WidgetKind::Activity
        }
        _ => return None,
    };

    Some(kind)
}

/// The class name past its `ConfigWidgetToy` or `ConfigWidget` prefix, the recovered name first.
fn class_core(name: &str) -> Option<&str> {
    let recovered = RECOVERED_TYPES.binary_search_by_key(&name, |&(obfuscated, _)| obfuscated);
    let name = recovered.map_or(name, |found| RECOVERED_TYPES[found].1);

    name.strip_prefix("ConfigWidgetToy")
        .or_else(|| name.strip_prefix("ConfigWidget"))
}

/// The recovered `$type` first, else the legacy one.
///
/// Two that disagree leave the row unusable.
pub fn kind_of(row: &WidgetRow) -> Option<WidgetKind> {
    let recovered = kind_of_type(&row.type_name);
    let legacy = row.legacy_type.as_deref().and_then(kind_of_type);
    match (recovered, legacy) {
        (Some(recovered), Some(legacy)) if recovered != legacy => None,
        (Some(recovered), _) => Some(recovered),
        (None, legacy) => legacy,
    }
}

/// The bonfire row, read for its combat reach.
pub fn bonfire(tables: &WidgetTables) -> Option<&WidgetRow> {
    let mut rows = tables.widgets.values();
    rows.find(|row| kind_of(row) == Some(WidgetKind::Bonfire))
}

/// The quick hit tree row.
pub fn hit_tree(tables: &WidgetTables) -> Option<&WidgetRow> {
    let mut rows = tables.widgets.values();
    rows.find(|row| kind_of(row) == Some(WidgetKind::QuickHitTree))
}

/// Its kind is shared, so by class.
pub fn miracle_ring(tables: &WidgetTables) -> Option<&WidgetRow> {
    let is_ring = |name: &str| class_core(name) == Some("MiracleRing");
    let mut rows = tables.widgets.values();

    rows.find(|row| is_ring(&row.type_name) || row.legacy_type.as_deref().is_some_and(is_ring))
}

/// Its kind is shared, so by class.
pub fn is_water_sprite(row: &WidgetRow) -> bool {
    let is_sprite = |name: &str| class_core(name) == Some("WaterSprite");
    is_sprite(&row.type_name) || row.legacy_type.as_deref().is_some_and(is_sprite)
}

/// Every material with no kind, for the pack validation report.
pub fn unresolved(tables: &WidgetTables) -> Vec<ItemId> {
    let rows = tables.widgets.values();
    rows.filter(|row| kind_of(row).is_none())
        .map(|row| row.material)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(material: u32, type_name: &str, legacy: Option<&str>) -> WidgetRow {
        WidgetRow {
            material: ItemId(material),
            type_name: type_name.to_owned(),
            legacy_type: legacy.map(str::to_owned),
            ..WidgetRow::default()
        }
    }

    #[test]
    fn kind_of_reads_the_recovered_type_name() {
        let builder = row(220017, "ConfigWidgetToyGadgetBuilder", None);
        let detector = row(220003, "ConfigWidgetToyClintDetector", None);
        let ring = row(220021, "ConfigWidgetToyMiracleRing", None);

        assert_eq!(kind_of(&builder), Some(WidgetKind::GadgetBuilder));
        assert_eq!(kind_of(&detector), Some(WidgetKind::ClientDetector));
        assert_eq!(kind_of(&ring), Some(WidgetKind::Activity));
    }

    #[test]
    fn the_water_sprite_reads_by_its_class() {
        let named = row(220022, "ConfigWidgetToyWaterSprite", None);
        let obfuscated = row(220022, "CBPCAHKFPNL", Some("ConfigWidgetWaterSprite"));
        let legacy_only = row(220022, "ZZZZZZZZZZZ", Some("ConfigWidgetWaterSprite"));
        let ring = row(220021, "ConfigWidgetToyMiracleRing", None);

        assert!(is_water_sprite(&named));
        assert!(is_water_sprite(&obfuscated));
        assert!(is_water_sprite(&legacy_only));
        assert!(!is_water_sprite(&ring));
    }

    #[test]
    fn an_obfuscated_type_falls_back_to_the_legacy_name() {
        let photo = row(101516, "MIHPFGFBMEC", Some("ConfigWidgetTakePhoto"));
        let toy = row(
            220029,
            "LAGGOAJNAML",
            Some("ConfigWidgetUseAttachAbilityGroupToy"),
        );
        assert_eq!(kind_of(&photo), Some(WidgetKind::TakePhoto));
        assert_eq!(kind_of(&toy), Some(WidgetKind::AttachAbilityGroup));
    }

    #[test]
    fn a_recovered_name_that_disagrees_with_the_old_config_has_no_kind() {
        let conflicting = row(
            220017,
            "ConfigWidgetToyGadgetBuilder",
            Some("ConfigWidgetTakePhoto"),
        );
        let agreeing = row(
            220004,
            "ConfigWidgetToyClintCollector",
            Some("ConfigWidgetClientCollector"),
        );
        assert_eq!(kind_of(&conflicting), None);
        assert_eq!(kind_of(&agreeing), Some(WidgetKind::ClientCollector));
    }

    #[test]
    fn the_legacy_attach_avatar_is_the_ability_group_generator() {
        let seelie = row(
            220014,
            "ConfigWidgetToyAbilityGroupGenerator",
            Some("ConfigWidgetAttachAvatar"),
        );
        let legacy_only = row(220015, "DBDDDDGMNND", Some("ConfigWidgetAttachAvatar"));
        assert_eq!(kind_of(&seelie), Some(WidgetKind::AbilityGroupGenerator));
        assert_eq!(
            kind_of(&legacy_only),
            Some(WidgetKind::AbilityGroupGenerator)
        );
    }

    #[test]
    fn the_adepti_abode_is_a_gadget_creator() {
        let abode = row(220040, "ConfigWidgetToyAdeptiAbode", None);
        assert_eq!(kind_of(&abode), Some(WidgetKind::GadgetCreator));
    }

    #[test]
    fn the_tea_table_is_a_gadget_creator() {
        let table = row(220132, "IGNGDDODCAN", None);
        assert_eq!(kind_of(&table), Some(WidgetKind::GadgetCreator));
    }

    #[test]
    fn a_widget_of_the_creator_base_is_a_gadget_creator() {
        let base = row(220121, "HFCFOMFPEFM", None);
        let fieldless = row(220098, "EIDINCDAEMB", None);

        assert_eq!(kind_of(&base), Some(WidgetKind::GadgetCreator));
        assert_eq!(kind_of(&fieldless), Some(WidgetKind::GadgetCreator));
    }

    #[test]
    fn the_7_2_teapot_type_is_a_gadget_creator() {
        let teapot = row(220026, "DIKGGOAFEFN", None);
        assert_eq!(kind_of(&teapot), Some(WidgetKind::GadgetCreator));
    }

    #[test]
    fn recovered_types_are_sorted_and_read_as_their_class() {
        let names: Vec<&str> = RECOVERED_TYPES.iter().map(|(name, _)| *name).collect();
        assert!(names.is_sorted());
        for (name, class) in RECOVERED_TYPES {
            assert_eq!(kind_of_type(name), kind_of_type(class), "{name}");
        }
    }

    #[test]
    fn the_runtime_read_types_take_their_class_kind() {
        let trigger = row(220035, "DIIICBCIHNK", None);
        let page = row(220033, "PMAMJFPOLLE", None);
        let lyre = row(220025, "BPNGHEGFPJL", None);
        let fishing = row(220065, "FLKLMICONBL", None);
        let fireworks = row(220047, "OGGDFHPOGDO", None);
        let aranara = row(220053, "FAJAABMDEJF", None);
        let sorush = row(220076, "MGNMPOBMBOD", None);

        assert_eq!(kind_of(&trigger), Some(WidgetKind::UseAttachAbilityTrigger));
        assert_eq!(kind_of(&page), Some(WidgetKind::OpenPage));
        assert_eq!(kind_of(&lyre), Some(WidgetKind::ToyInstrument));
        assert_eq!(kind_of(&fishing), Some(WidgetKind::Background));
        assert_eq!(kind_of(&fireworks), Some(WidgetKind::FireworksLauncher));
        assert_eq!(kind_of(&aranara), Some(WidgetKind::Activity));
        assert_eq!(kind_of(&sorush), Some(WidgetKind::Sorush));
    }

    #[test]
    fn the_three_gadgets_of_fontaine_take_the_kind_their_client_class_extends() {
        let trap = row(220088, "NBCLJEHMLFN", None);
        let wind_generator = row(220089, "NOAMDEHLMDJ", None);
        let zoom_lens = row(220093, "PIFIPONNLFD", None);

        let trigger = Some(WidgetKind::UseAttachAbilityTrigger);
        assert_eq!(kind_of(&trap), Some(WidgetKind::WispCage));
        assert_eq!(kind_of(&wind_generator), trigger);
        assert_eq!(kind_of(&zoom_lens), Some(WidgetKind::Background));
    }

    #[test]
    fn a_class_that_builds_no_widget_has_no_kind() {
        let blessing = row(220019, "JPOOPJPKPOC", None);

        assert_eq!(class_core("JPOOPJPKPOC"), Some("BlessingCamera"));
        assert_eq!(kind_of(&blessing), None);
    }

    #[test]
    fn a_7_2_type_with_no_legacy_row_reads_its_recovered_class() {
        let anchor = row(220005, "MJDPJJBINAD", None);
        let bonfire = row(220006, "MFHKLODLEDM", None);
        let lunch_box = row(220008, "OPDOKGCHLGG", None);
        let net = row(220043, "BJDIOFNCDCA", None);
        let lyre = row(220025, "BPNGHEGFPJL", None);

        assert_eq!(kind_of(&anchor), Some(WidgetKind::AnchorPoint));
        assert_eq!(kind_of(&bonfire), Some(WidgetKind::Bonfire));
        assert_eq!(kind_of(&lunch_box), Some(WidgetKind::LunchBox));
        assert_eq!(kind_of(&net), Some(WidgetKind::CaptureAnimal));
        assert_eq!(kind_of(&lyre), Some(WidgetKind::ToyInstrument));
    }

    #[test]
    fn the_bonfire_row_is_the_one_of_bonfire_kind() {
        let builder = row(220017, "HNCFFPEJDPL", None);
        let bonfire = row(220006, "MFHKLODLEDM", None);
        let with: WidgetTables = [builder.clone(), bonfire].into_iter().collect();
        let without: WidgetTables = [builder].into_iter().collect();

        let found = super::bonfire(&with).map(|row| row.material);

        assert_eq!(found, Some(ItemId(220006)));
        assert!(super::bonfire(&without).is_none());
    }

    #[test]
    fn a_material_with_no_known_kind_has_no_kind() {
        let obfuscated = row(220085, "DCFACFHKPJE", None);
        let unknown_class = row(220019, "JPOOPJPKPOC", Some("ConfigWidgetBlessingCamera"));
        let tables: WidgetTables = [obfuscated.clone(), unknown_class.clone()]
            .into_iter()
            .chain([row(
                220017,
                "HNCFFPEJDPL",
                Some("ConfigWidgetGadgetBuilder"),
            )])
            .collect();

        assert_eq!(kind_of(&obfuscated), None);
        assert_eq!(kind_of(&unknown_class), None);
        assert_eq!(unresolved(&tables), [ItemId(220019), ItemId(220085)]);
    }
}
