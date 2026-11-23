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
    /// Activity-only kinds such as the miracle ring and water sprite: answered, never built.
    Activity,
}

impl WidgetKind {
    /// Official `ConfigWidgetUseAttachAbilityGroup` and the capture class that extends it.
    pub const fn toggles_ability_group(self) -> bool {
        matches!(self, Self::AttachAbilityGroup | Self::CaptureAnimal)
    }
}

/// 7.2's teapot 220026: its Place sends `widget_creator_info`, which only official creators read.
const TEAPOT_TYPE: &str = "DIKGGOAFEFN";

/// The kind a config class names, in 3.4's `ConfigWidgetToy*` or the legacy `ConfigWidget*` form.
pub fn kind_of_type(name: &str) -> Option<WidgetKind> {
    if name == TEAPOT_TYPE {
        return Some(WidgetKind::GadgetCreator);
    }
    let core = name
        .strip_prefix("ConfigWidgetToy")
        .or_else(|| name.strip_prefix("ConfigWidget"))?;
    let kind = match core {
        "AnchorPoint" => WidgetKind::AnchorPoint,
        "Bonfire" => WidgetKind::Bonfire,
        "LunchBox" => WidgetKind::LunchBox,
        "AdeptiAbode" => WidgetKind::GadgetCreator,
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
        "LightStone" => WidgetKind::LightStone,
        "ClientCollector" | "ClintCollector" => WidgetKind::ClientCollector,
        "Camera" => WidgetKind::Camera,
        "ScanCamera" => WidgetKind::ScanCamera,
        "TakePhoto" => WidgetKind::TakePhoto,
        "CaptureAnimal" => WidgetKind::CaptureAnimal,
        // 3.4 has no attach avatar class: the generator took its rows.
        "AbilityGroupGenerator" | "AttachAvatar" => WidgetKind::AbilityGroupGenerator,
        "UseAttachAbilityGroup" | "UseAttachAbilityGroupToy" => WidgetKind::AttachAbilityGroup,
        "UseAttachAbilityTrigger" => WidgetKind::UseAttachAbilityTrigger,
        "Feather" => WidgetKind::ThunderBirdFeather,
        "WeatherWizard" => WidgetKind::WeatherWizard,
        "Background" => WidgetKind::Background,
        "FireworksLauncher" => WidgetKind::FireworksLauncher,
        "ActivityGacha" | "AranaraController" | "CoinCollect" | "DigScanner"
        | "RockBoardDetector" | "MiracleRing" | "WaterSprite" | "WaterSpriteToy" => {
            WidgetKind::Activity
        }
        _ => return None,
    };

    Some(kind)
}

/// The recovered `$type` first, else the legacy one; two that disagree leave the row unusable.
pub fn kind_of(row: &WidgetRow) -> Option<WidgetKind> {
    let recovered = kind_of_type(&row.type_name);
    let legacy = row.legacy_type.as_deref().and_then(kind_of_type);
    match (recovered, legacy) {
        (Some(recovered), Some(legacy)) if recovered != legacy => None,
        (Some(recovered), _) => Some(recovered),
        (None, legacy) => legacy,
    }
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
    fn the_7_2_teapot_type_is_a_gadget_creator() {
        let teapot = row(220026, "DIKGGOAFEFN", None);

        assert_eq!(kind_of(&teapot), Some(WidgetKind::GadgetCreator));
    }

    #[test]
    fn a_material_with_no_known_kind_has_no_kind() {
        let obfuscated = row(220005, "MJDPJJBINAD", None);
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
        assert_eq!(unresolved(&tables), [ItemId(220005), ItemId(220019)]);
    }
}
