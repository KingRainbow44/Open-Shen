use open_shen_types::{AvatarId, DropId, ItemCount, ItemId};
use serde::{Deserialize, Deserializer};

use super::item_counts;
use crate::table::Row;

/// Official `CookFoodType`; life effect params name it by number, the recipe rows by name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum CookFoodType {
    #[default]
    #[serde(rename = "COOK_FOOD_NONE")]
    None,
    #[serde(rename = "COOK_FOOD_HEAL")]
    Heal,
    #[serde(rename = "COOK_FOOD_ATTACK")]
    Attack,
    #[serde(rename = "COOK_FOOD_FUNCTION")]
    Function,
    #[serde(rename = "COOK_FOOD_DEFENSE")]
    Defense,
    #[serde(other)]
    Unknown,
}

/// Official `CookMethodType`, numbered like `CookFoodType`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum CookMethodType {
    #[default]
    #[serde(rename = "COOK_METHOD_NONE")]
    None,
    #[serde(rename = "COOK_METHOD_STEAM")]
    Steam,
    #[serde(rename = "COOK_METHOD_BOIL")]
    Boil,
    #[serde(rename = "COOK_METHOD_FRY")]
    Fry,
    #[serde(rename = "COOK_METHOD_BAKE")]
    Bake,
    #[serde(other)]
    Unknown,
}

impl CookFoodType {
    pub const fn from_number(number: u32) -> Option<Self> {
        Some(match number {
            0 => Self::None,
            1 => Self::Heal,
            2 => Self::Attack,
            3 => Self::Function,
            4 => Self::Defense,
            _ => return None,
        })
    }
}

impl CookMethodType {
    pub const fn from_number(number: u32) -> Option<Self> {
        Some(match number {
            0 => Self::None,
            1 => Self::Steam,
            2 => Self::Boil,
            3 => Self::Fry,
            4 => Self::Bake,
            _ => return None,
        })
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CookRecipeRow {
    pub id: u32,
    pub food_type: CookFoodType,
    pub cook_method: CookMethodType,
    #[serde(deserialize_with = "item_counts")]
    pub input_vec: Vec<ItemCount>,
    pub max_proficiency: u32,
    /// Failed, normal, perfect.
    pub qte_quality_weight_vec: Vec<u32>,
    /// One output per quality, failed first; a padding `{}` keeps its slot as item 0.
    #[serde(deserialize_with = "slotted_counts")]
    pub quality_output_vec: Vec<ItemCount>,
    pub is_default_unlocked: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum CookBonusType {
    #[default]
    #[serde(rename = "COOK_BONUS_NONE")]
    None,
    #[serde(rename = "COOK_BONUS_REPLACE")]
    Replace,
    #[serde(rename = "COOK_BONUS_PROFICIENCY")]
    Proficiency,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CookBonusRow {
    pub avatar_id: AvatarId,
    pub recipe_id: u32,
    pub bonus_type: CookBonusType,
    /// The replacing dish first for `Replace`, the proficiency added for `Proficiency`.
    pub param_vec: Vec<u32>,
    /// Replace percent per quality, failed first.
    pub complex_param_vec: Vec<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum CompoundType {
    #[default]
    #[serde(rename = "COMPOUND_COOK")]
    Cook,
    #[serde(rename = "COMPOUND_RANDOM_COOK")]
    RandomCook,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CompoundRow {
    pub id: u32,
    #[serde(rename = "type")]
    pub compound_type: CompoundType,
    #[serde(rename = "groupID")]
    pub group_id: u32,
    #[serde(rename = "costTime")]
    pub cost_time_secs: u32,
    pub queue_size: u32,
    #[serde(deserialize_with = "item_counts")]
    pub input_vec: Vec<ItemCount>,
    #[serde(deserialize_with = "item_counts")]
    pub output_vec: Vec<ItemCount>,
    pub drop_id: DropId,
    pub is_default_unlocked: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CompoundBoostRow {
    pub id: ItemId,
    #[serde(rename = "boostTime")]
    pub boost_time_secs: u32,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ForgeRow {
    pub id: u32,
    pub forge_type: u32,
    #[serde(rename = "forgeTime")]
    pub forge_time_secs: u32,
    pub queue_num: u32,
    #[serde(deserialize_with = "item_counts")]
    pub material_items: Vec<ItemCount>,
    pub scoin_cost: u32,
    pub result_item_id: ItemId,
    pub result_item_count: u32,
    pub main_random_drop_id: DropId,
    pub player_level: u32,
    pub effective_world_levels: Vec<u32>,
    pub forge_point: u32,
    pub is_default_show: bool,
    /// The pack's 3.4-seeded column; `None` on an older pack without it.
    pub unlock_method: Option<ForgeUnlockMethod>,
    pub unlock_param: Vec<String>,
}

/// Official `ForgeUnlockMethod`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum ForgeUnlockMethod {
    #[serde(rename = "FORGE_UNLOCK_NONE")]
    None,
    #[serde(rename = "FORGE_UNLOCK_QUEST")]
    Quest,
    #[serde(rename = "FORGE_UNLOCK_FORMULA")]
    Formula,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ForgeUpdateRow {
    pub player_level: u32,
    pub forge_queue_num: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum RecipeType {
    #[default]
    #[serde(rename = "RECIPE_TYPE_COMBINE")]
    Combine,
    #[serde(rename = "RECIPE_TYPE_CONVERT")]
    Convert,
    #[serde(rename = "RECIPE_TYPE_COMBINE_HOMEWORLD")]
    CombineHomeworld,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CombineRow {
    pub combine_id: u32,
    pub recipe_type: RecipeType,
    pub combine_type: u32,
    #[serde(deserialize_with = "item_counts")]
    pub material_items: Vec<ItemCount>,
    pub scoin_cost: u32,
    pub result_item_id: ItemId,
    pub result_item_count: u32,
    /// Not in 3.4; six 7.2 convert rows carry it and no result item.
    pub drop_id: DropId,
    pub player_level: u32,
    pub is_default_show: bool,
    /// The pack's 3.4-seeded column; `None` on an older pack without it.
    pub unlock_method: Option<CombineUnlockMethod>,
    pub unlock_param: Vec<String>,
}

/// A strongbox recipe, official `ReliquaryDecomposeExcelConfig`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReliquaryDecomposeRow {
    pub id: u32,
    pub need_reliquary_count: u32,
    pub need_reliquary_rank_level: u32,
    /// The pack's 3.4-seeded column; 0 on a recipe newer than 3.4 or an older pack.
    pub drop_id: DropId,
}

/// Official `CombineUnlockMethod`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum CombineUnlockMethod {
    #[serde(rename = "COMBINE_UNLOCK_NONE")]
    None,
    #[serde(rename = "COMBINE_UNLOCK_QUEST")]
    Quest,
    #[serde(rename = "COMBINE_UNLOCK_FORMULA")]
    Formula,
    #[serde(rename = "COMBINE_UNLOCK_SEA_LAMP_QUEST")]
    SeaLampQuest,
    #[serde(rename = "COMBINE_UNLOCK_ACTIVITY_COND_MEET")]
    ActivityCondMeet,
}

/// Like `item_counts`, but a `{}` keeps its slot, since the index is the quality.
fn slotted_counts<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<ItemCount>, D::Error> {
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Slot {
        id: ItemId,
        count: u32,
    }

    let slots = Vec::<Slot>::deserialize(deserializer)?;
    Ok(slots
        .into_iter()
        .map(|slot| ItemCount {
            item: slot.id,
            count: slot.count,
        })
        .collect())
}

impl Row for CookRecipeRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for CookBonusRow {
    type Key = (AvatarId, u32);
    fn key(&self) -> (AvatarId, u32) {
        (self.avatar_id, self.recipe_id)
    }
}

impl Row for CompoundRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for CompoundBoostRow {
    type Key = ItemId;
    fn key(&self) -> ItemId {
        self.id
    }
}

impl Row for ForgeRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

impl Row for ForgeUpdateRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.player_level
    }
}

impl Row for CombineRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.combine_id
    }
}

impl Row for ReliquaryDecomposeRow {
    type Key = u32;
    fn key(&self) -> u32 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recipe_row_keeps_its_quality_slots_and_drops_input_padding() {
        let rows: Vec<CookRecipeRow> = serde_json::from_str(
            r#"[{"cookMethod": "COOK_METHOD_BAKE", "foodType": "COOK_FOOD_HEAL", "id": 1001,
                "inputVec": [{"count": 1, "id": 100011}, {"count": 1, "id": 100064}, {}, {}, {}],
                "isDefaultUnlocked": true, "maxProficiency": 5, "qteParam": "0.63,0.4",
                "qteQualityWeightVec": [0, 0, 100],
                "qualityOutputVec": [{"count": 1, "id": 108011}, {}, {"count": 1, "id": 108013}]}]"#,
        )
        .unwrap();
        let row = &rows[0];
        assert_eq!(row.food_type, CookFoodType::Heal);
        assert_eq!(row.cook_method, CookMethodType::Bake);
        assert_eq!(row.input_vec.len(), 2);
        assert_eq!(row.qte_quality_weight_vec, [0, 0, 100]);
        assert_eq!(row.quality_output_vec.len(), 3);
        assert_eq!(row.quality_output_vec[1].item, ItemId(0));
        assert_eq!(row.quality_output_vec[2].item, ItemId(108013));
        assert!(row.is_default_unlocked);
    }

    #[test]
    fn a_bonus_row_is_keyed_by_avatar_and_recipe() {
        let rows: Vec<CookBonusRow> = serde_json::from_str(
            r#"[{"avatarId": 10000021, "bonusType": "COOK_BONUS_REPLACE",
                "complexParamVec": [10, 15, 20], "paramVec": [108010, 0], "recipeId": 1004}]"#,
        )
        .unwrap();
        assert_eq!(rows[0].key(), (AvatarId(10000021), 1004));
        assert_eq!(rows[0].bonus_type, CookBonusType::Replace);
        assert_eq!(rows[0].complex_param_vec, [10, 15, 20]);
    }

    #[test]
    fn a_compound_row_reads_its_group_time_and_drop() {
        let rows: Vec<CompoundRow> = serde_json::from_str(
            r#"[{"costTime": 60, "dropId": 21340001, "groupID": 15, "id": 1042,
                "inputVec": [{"count": 1, "id": 100097}, {}, {}, {}, {}],
                "isDefaultUnlocked": true, "outputVec": [{}, {}], "queueSize": 99,
                "type": "COMPOUND_RANDOM_COOK"}]"#,
        )
        .unwrap();
        let row = &rows[0];
        assert_eq!(row.compound_type, CompoundType::RandomCook);
        assert_eq!(row.group_id, 15);
        assert_eq!(row.cost_time_secs, 60);
        assert_eq!(row.drop_id, DropId(21340001));
        assert!(row.output_vec.is_empty());
    }

    #[test]
    fn a_forge_row_reads_its_point_cost_and_world_levels() {
        let rows: Vec<ForgeRow> = serde_json::from_str(
            r#"[{"effectiveWorldLevels": [0, 1, 2], "forgePoint": 400, "forgeTime": 3,
                "forgeType": 1, "id": 11001, "isDefaultShow": true,
                "materialItems": [{"count": 2, "id": 101001}, {}, {}], "playerLevel": 2,
                "queueNum": 40, "randomItems": [{}], "resultItemCount": 1,
                "resultItemId": 104011, "scoinCost": 5}]"#,
        )
        .unwrap();
        let row = &rows[0];
        assert_eq!(row.forge_time_secs, 3);
        assert_eq!(row.forge_point, 400);
        assert_eq!(row.effective_world_levels, [0, 1, 2]);
        assert_eq!(row.material_items.len(), 1);
        assert_eq!(row.result_item_id, ItemId(104011));
    }

    #[test]
    fn a_combine_row_reads_its_recipe_type() {
        let rows: Vec<CombineRow> = serde_json::from_str(
            r#"[{"combineId": 51001, "combineType": 11, "dropId": 22005000,
                "materialItems": [{"count": 1, "id": 131032}, {}, {}],
                "recipeType": "RECIPE_TYPE_CONVERT", "resultItemCount": 1}]"#,
        )
        .unwrap();
        let row = &rows[0];
        assert_eq!(row.recipe_type, RecipeType::Convert);
        assert_eq!(row.drop_id, DropId(22005000));
        assert_eq!(row.result_item_id, ItemId(0));
    }

    #[test]
    fn a_strongbox_recipe_reads_its_seeded_drop_and_none_without_the_column() {
        let rows: Vec<ReliquaryDecomposeRow> = serde_json::from_str(
            r#"[{"dropId": 23100000, "effectDescTextMapHash": 1546547195, "id": 1,
                "maxReliquaryNum": 39, "needReliquaryCount": 3, "needReliquaryRankLevel": 5,
                "rewardPreviewId": 40101}, {"id": 15, "needReliquaryCount": 3}]"#,
        )
        .unwrap();

        assert_eq!(rows[0].need_reliquary_count, 3);
        assert_eq!(rows[0].need_reliquary_rank_level, 5);
        assert_eq!(rows[0].drop_id, DropId(23100000));
        assert_eq!(rows[1].drop_id, DropId(0));
    }

    #[test]
    fn a_forge_row_reads_its_seeded_unlock_method_and_none_without_the_column() {
        let rows: Vec<ForgeRow> = serde_json::from_str(
            r#"[{"id": 13011, "unlockMethod": "FORGE_UNLOCK_FORMULA", "unlockParam": []},
                {"id": 11001}]"#,
        )
        .unwrap();

        assert_eq!(rows[0].unlock_method, Some(ForgeUnlockMethod::Formula));
        assert_eq!(rows[1].unlock_method, None);
    }

    #[test]
    fn a_combine_row_reads_its_seeded_unlock_method_and_params() {
        let rows: Vec<CombineRow> = serde_json::from_str(
            r#"[{"combineId": 16003, "unlockMethod": "COMBINE_UNLOCK_QUEST",
                "unlockParam": ["101210", "101215"]},
                {"combineId": 220029, "unlockMethod": "COMBINE_UNLOCK_ACTIVITY_COND_MEET",
                "unlockParam": ["2005", "2005041"]}]"#,
        )
        .unwrap();

        assert_eq!(rows[0].unlock_method, Some(CombineUnlockMethod::Quest));
        assert_eq!(rows[0].unlock_param, ["101210", "101215"]);
        let activity = Some(CombineUnlockMethod::ActivityCondMeet);
        assert_eq!(rows[1].unlock_method, activity);
    }
}
