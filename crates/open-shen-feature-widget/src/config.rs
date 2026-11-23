//! `WidgetConfig`, one material's widget row in the shape the player side reads.

use std::time::Duration;

use open_shen_resources::{ResourcePack, WidgetOccupyTag, WidgetRow};
use open_shen_types::{GadgetId, ItemId, SceneId};

use crate::kind::{WidgetKind, kind_of};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CdGroupId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsumeMode {
    Keep,
    ConsumeOne,
}

/// Official `isTeam`: `addTeamAbilityGroup` when set, else `addNoneFilterAbilityGroup`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbilityScope {
    Team,
    NoneFilter,
}

/// Official `ActionPanel` and `FlyAttach`; the client's `WidgetSlotTag` 0 and 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SlotTag {
    QuickUse,
    AttachAvatar,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WidgetConfig {
    pub material: ItemId,
    pub kind: Option<WidgetKind>,
    pub group: CdGroupId,
    pub consume: ConsumeMode,
    /// Empty for a bag-only widget, which `WidgetDoBagReq` uses instead.
    pub slots: Vec<SlotTag>,
    /// The row's own `coolDown`, which only the anchor point reads.
    pub cooldown: Duration,
    pub gadget: Option<GadgetId>,
    pub lasting: Option<Duration>,
    pub max_in_scene: u32,
    pub max_by_player: u32,
    pub invalid_scenes: Vec<SceneId>,
    pub ability_group: Option<String>,
    pub ability_scope: AbilityScope,
    pub buff: Option<u32>,
    pub hint_radius: u32,
    /// One-off gather point detectors sharing one clear each other's hints.
    pub hint_group: u32,
    pub gather_point_type: u32,
    /// In Remote mesh cells around the avatar's cell.
    pub grid_search_range: u32,
    pub nearby_radius: u32,
    /// Keys `WidgetTables::camera_scan` with the target's config id.
    pub camera_id: u32,
    pub max_points: u32,
    pub recharge_points: u32,
    pub shield_max: u32,
}

impl WidgetConfig {
    pub fn from_row(row: &WidgetRow) -> Self {
        let slots = row.tags.iter().filter_map(|tag| match tag {
            WidgetOccupyTag::ActionPanel => Some(SlotTag::QuickUse),
            WidgetOccupyTag::FlyAttach => Some(SlotTag::AttachAvatar),
            WidgetOccupyTag::Unknown => None,
        });
        let consume = match row.is_consume_material {
            true => ConsumeMode::ConsumeOne,
            false => ConsumeMode::Keep,
        };
        let seconds = |value: u32| (value != 0).then(|| Duration::from_secs(value.into()));

        Self {
            material: row.material,
            kind: kind_of(row),
            group: CdGroupId(row.cd_group),
            consume,
            slots: slots.collect(),
            cooldown: Duration::from_secs(row.cool_down_s.into()),
            gadget: (row.gadget_id.0 != 0).then_some(row.gadget_id),
            lasting: seconds(row.lasting_time_s),
            max_in_scene: row.max_count_in_scene,
            max_by_player: row.max_count_by_player,
            invalid_scenes: row.invalid_scene_ids.clone(),
            ability_group: (!row.ability_group_name.is_empty())
                .then(|| row.ability_group_name.clone()),
            ability_scope: match row.is_team {
                true => AbilityScope::Team,
                false => AbilityScope::NoneFilter,
            },
            buff: (row.buff_id != 0).then_some(row.buff_id),
            hint_radius: row.hint_radius,
            hint_group: row.hint_group,
            gather_point_type: row.gather_point_type,
            grid_search_range: row.grid_search_range,
            nearby_radius: row.nearby_radius,
            camera_id: row.camera_id,
            max_points: row.max_points,
            recharge_points: row.recharge_points,
            shield_max: row.shield_max,
        }
    }

    /// `None` for a material the pack has no widget row for.
    pub fn find(data: &ResourcePack, material: ItemId) -> Option<Self> {
        data.widget().widget(material).map(Self::from_row)
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::HealMaterials;

    use super::*;

    #[test]
    fn a_row_becomes_its_config() {
        let row = WidgetRow {
            material: ItemId(220017),
            type_name: "HNCFFPEJDPL".to_owned(),
            legacy_type: Some("ConfigWidgetGadgetBuilder".to_owned()),
            cd_group: 7,
            tags: vec![WidgetOccupyTag::ActionPanel, WidgetOccupyTag::FlyAttach],
            is_consume_material: true,
            gadget_id: GadgetId(70500014),
            lasting_time_s: 6,
            max_count_in_scene: 5,
            max_count_by_player: 1,
            heal_materials: HealMaterials::default(),
            ..WidgetRow::default()
        };

        let config = WidgetConfig::from_row(&row);

        assert_eq!(config.kind, Some(WidgetKind::GadgetBuilder));
        assert_eq!(config.group, CdGroupId(7));
        assert_eq!(config.consume, ConsumeMode::ConsumeOne);
        assert_eq!(config.slots, [SlotTag::QuickUse, SlotTag::AttachAvatar]);
        assert_eq!(config.gadget, Some(GadgetId(70500014)));
        assert_eq!(config.lasting, Some(Duration::from_secs(6)));
        assert_eq!((config.max_in_scene, config.max_by_player), (5, 1));
        assert_eq!((config.ability_group, config.buff), (None, None));
        assert_eq!(config.ability_scope, AbilityScope::NoneFilter);
    }

    #[test]
    fn a_team_row_adds_its_ability_group_to_the_team() {
        let row = WidgetRow {
            material: ItemId(220014),
            ability_group_name: "DynamicAbility_Toys_Seelie03".to_owned(),
            is_team: true,
            ..WidgetRow::default()
        };

        let config = WidgetConfig::from_row(&row);

        assert_eq!(config.ability_scope, AbilityScope::Team);
    }

    #[test]
    fn an_unknown_tag_takes_no_slot_and_zero_fields_read_as_absent() {
        let row = WidgetRow {
            material: ItemId(220025),
            tags: vec![WidgetOccupyTag::Unknown],
            ..WidgetRow::default()
        };

        let config = WidgetConfig::from_row(&row);

        assert!(config.slots.is_empty());
        assert_eq!(config.consume, ConsumeMode::Keep);
        assert_eq!((config.gadget, config.lasting), (None, None));
        assert_eq!(config.kind, None);
    }
}
