use serde::Deserialize;

use crate::error::PackError;
use crate::excel::activity::NewActivityRow;
use crate::excel::quest_type::{TypeName, TypeNamed};
use crate::table::{MultiTable, Row, Table};

/// 3.4 `NewActivityActionType` names a reader here runs; any other loads as `Unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewActivityActionType {
    UnlockFleurFairDungeon,
    FleurFairOpenDungeonSection,
    FleurFairOpenMinigame,
    CloseFleurFairContent,
    OpenGravenInnocenceCampStage,
    OpenGravenInnocencePhotoStage,
    OpenGravenInnocenceRaceLevel,
    OpenGravenInnocenceCarveStage,
    CloseGravenInnocenceContent,
    AcceptQuest,
    CancelQuest,
    LoadDynamicGroup,
    UnloadDynamicGroup,
    DelayUnloadDynamicGroup,
    UnlockPoint,
    LockPoint,
    AddSceneTag,
    DelSceneTag,
    OpenWeatherArea,
    CloseWeatherArea,
    RegisterGroupBundle,
    ForbidGroup,
    ActiveGroup,
    ActivateSale,
    DeactivateSale,
    SendMail,
    OpenWinterCampExplore,
    OpenWinterCampBattle,
    OpenWinterCampRace,
    CloseWinterCampContent,
    CloseFindHilichurlStage,
    OpenVintageOpenBooth,
    CloseChessContent,
    SetScoreLimit,
    OpenFungusFighterFungusCaltivate,
    OpenGearStage,
    OpenVintageHuntingStage,
    CloseVintageContent,
    VintageOpenMarketContent,
    VintageCloseMarketContent,
    VintageFinishMarketContent,
    VintageOpenMarketShop,
    VintageOpenMarketShopContent,
    VintageInterruptMarketShopContent,
    VintageFinishMarketShopContent,
    VintageShopUnlockStrategyModule,
    VintageShopUnlockHelpModule,
    VintageShopRefreshHelpCd,
    OpenGachaStage,
    CommonCloseContent,
    OpenCrystalLinkLevel,
    OpenCoinCollectLevel,
    ElectroherculesBattleOpenLevel,
    OpenRoguelikeDungeonStage,
    CloseRoguelikeDungeonContent,
    OpenRogueDiaryStage,
    CloseRogueDiaryContent,
    CloseLanternRiteContent,
    OpenIrodoriChessStage,
    OpenIrodoriMasterStage,
    OpenRegionSearch,
    CloseRegionSearch,
    OpenSpiceStage,
    OpenAsterPhase,
    CloseAsterContent,
    CloseBartenderContent,
    UnlockBartenderMaterial,
    UnlockBartenderStoryModule,
    UnlockBartenderLevel,
    UnlockBartenderDevelopModule,
    OpenMpPlay,
    CloseMpPlay,
    ActivateSceneMpPlay,
    OpenSceneMpPlay,
    CloseSceneMpPlay,
    RefreshGroupSuite,
    HideScenePoint,
    ShowScenePoint,
    LockPlayerWorldScene,
    UnlockPlayerWorldScene,
    UnregisterGroupBundle,
    UnloadGroupBundle,
    UnregisterAllGroupBundle,
    ActiveItemGiving,
    DeactiveItemGiving,
    ModifyActivityCondDefault,
    OperateSceneTagVec,
    ActivityBannerNotify,
    DisableTransferPointInteraction,
    EnableTransferPointInteraction,
    OpenMistTrialDungeonChallenge,
    OpenSumoStage,
    OpenInstableSprayStage,
    OpenPhotoPosId,
    ClosePhotoPosId,
    UnlockMusicByMusicGameActivity,
}

impl TypeNamed for NewActivityActionType {
    fn from_excel_name(name: &str) -> Option<Self> {
        let action = match name {
            "NEW_ACTIVITY_ACTION_UNLOCK_FLEUR_FAIR_DUNGEON" => Self::UnlockFleurFairDungeon,
            "NEW_ACTIVITY_ACTION_FLEUR_FAIR_OPEN_DUNGEON_SECTION" => {
                Self::FleurFairOpenDungeonSection
            }
            "NEW_ACTIVITY_ACTION_FLEUR_FAIR_OPEN_MINIGAME" => Self::FleurFairOpenMinigame,
            "NEW_ACTIVITY_ACTION_CLOSE_FLEUR_FAIR_CONTENT" => Self::CloseFleurFairContent,
            "NEW_ACTIVITY_ACTION_OPEN_GRAVEN_INNOCENCE_CAMP_STAGE" => {
                Self::OpenGravenInnocenceCampStage
            }
            "NEW_ACTIVITY_ACTION_OPEN_GRAVEN_INNOCENCE_PHOTO_STAGE" => {
                Self::OpenGravenInnocencePhotoStage
            }
            "NEW_ACTIVITY_ACTION_OPEN_GRAVEN_INNOCENCE_RACE_LEVEL" => {
                Self::OpenGravenInnocenceRaceLevel
            }
            "NEW_ACTIVITY_ACTION_OPEN_GRAVEN_INNOCENCE_CARVE_STAGE" => {
                Self::OpenGravenInnocenceCarveStage
            }
            "NEW_ACTIVITY_ACTION_CLOSE_GRAVEN_INNOCENCE_CONTENT" => {
                Self::CloseGravenInnocenceContent
            }
            "NEW_ACTIVITY_ACTION_ACCEPT_QUEST" => Self::AcceptQuest,
            "NEW_ACTIVITY_ACTION_CANCEL_QUEST" => Self::CancelQuest,
            "NEW_ACTIVITY_ACTION_LOAD_DYNAMIC_GROUP" => Self::LoadDynamicGroup,
            "NEW_ACTIVITY_ACTION_UNLOAD_DYNAMIC_GROUP" => Self::UnloadDynamicGroup,
            "NEW_ACTIVITY_ACTION_DELAY_UNLOAD_DYNAMIC_GROUP" => Self::DelayUnloadDynamicGroup,
            "NEW_ACTIVITY_ACTION_UNLOCK_POINT" => Self::UnlockPoint,
            "NEW_ACTIVITY_ACTION_LOCK_POINT" => Self::LockPoint,
            "NEW_ACTIVITY_ACTION_ADD_SCENE_TAG" => Self::AddSceneTag,
            "NEW_ACTIVITY_ACTION_DEL_SCENE_TAG" => Self::DelSceneTag,
            "NEW_ACTIVITY_ACTION_OPEN_WEATHER_AREA" => Self::OpenWeatherArea,
            "NEW_ACTIVITY_ACTION_CLOSE_WEATHER_AREA" => Self::CloseWeatherArea,
            "NEW_ACTIVITY_ACTION_REGISTER_GROUP_BUNDLE" => Self::RegisterGroupBundle,
            "NEW_ACTIVITY_ACTION_FORBID_GROUP" => Self::ForbidGroup,
            "NEW_ACTIVITY_ACTION_ACTIVE_GROUP" => Self::ActiveGroup,
            "NEW_ACTIVITY_ACTION_ACTIVATE_SALE" => Self::ActivateSale,
            "NEW_ACTIVITY_ACTION_DEACTIVATE_SALE" => Self::DeactivateSale,
            "NEW_ACTIVITY_ACTION_SEND_MAIL" => Self::SendMail,
            "NEW_ACTIVITY_ACTION_OPEN_WINTER_CAMP_EXPLORE" => Self::OpenWinterCampExplore,
            "NEW_ACTIVITY_ACTION_OPEN_WINTER_CAMP_BATTLE" => Self::OpenWinterCampBattle,
            "NEW_ACTIVITY_ACTION_OPEN_WINTER_CAMP_RACE" => Self::OpenWinterCampRace,
            "NEW_ACTIVITY_ACTION_CLOSE_WINTER_CAMP_CONTENT" => Self::CloseWinterCampContent,
            "NEW_ACTIVITY_ACTION_CLOSE_FIND_HILICHURL_STAGE" => Self::CloseFindHilichurlStage,
            "NEW_ACTIVITY_ACTION_OPEN_VINTAGE_OPEN_BOOTH" => Self::OpenVintageOpenBooth,
            "NEW_ACTIVITY_ACTION_CLOSE_CHESS_CONTENT" => Self::CloseChessContent,
            "NEW_ACTIVITY_ACTION_SET_SCORE_LIMIT" => Self::SetScoreLimit,
            "NEW_ACTIVITY_ACTION_OPEN_FUNGUS_FIGHTER_FUNGUS_CALTIVATE" => {
                Self::OpenFungusFighterFungusCaltivate
            }
            "NEW_ACTIVITY_ACTION_OPEN_GEAR_STAGE" => Self::OpenGearStage,
            "NEW_ACTIVITY_ACTION_OPEN_VINTAGE_HUNTING_STAGE" => Self::OpenVintageHuntingStage,
            "NEW_ACTIVITY_ACTION_CLOSE_VINTAGE_CONTENT" => Self::CloseVintageContent,
            "NEW_ACTIVITY_ACTION_VINTAGE_OPEN_MARKET_CONTENT" => Self::VintageOpenMarketContent,
            "NEW_ACTIVITY_ACTION_VINTAGE_CLOSE_MARKET_CONTENT" => Self::VintageCloseMarketContent,
            "NEW_ACTIVITY_ACTION_VINTAGE_FINISH_MARKET_CONTENT" => Self::VintageFinishMarketContent,
            "NEW_ACTIVITY_ACTION_VINTAGE_OPEN_MARKET_SHOP" => Self::VintageOpenMarketShop,
            "NEW_ACTIVITY_ACTION_VINTAGE_OPEN_MARKET_SHOP_CONTENT" => {
                Self::VintageOpenMarketShopContent
            }
            "NEW_ACTIVITY_ACTION_VINTAGE_INTERRUPT_MARKET_SHOP_CONTENT" => {
                Self::VintageInterruptMarketShopContent
            }
            "NEW_ACTIVITY_ACTION_VINTAGE_FINISH_MARKET_SHOP_CONTENT" => {
                Self::VintageFinishMarketShopContent
            }
            "NEW_ACTIVITY_ACTION_VINTAGE_SHOP_UNLOCK_STRATEGY_MODULE" => {
                Self::VintageShopUnlockStrategyModule
            }
            "NEW_ACTIVITY_ACTION_VINTAGE_SHOP_UNLOCK_HELP_MODULE" => {
                Self::VintageShopUnlockHelpModule
            }
            "NEW_ACTIVITY_ACTION_VINTAGE_SHOP_REFRESH_HELP_CD" => Self::VintageShopRefreshHelpCd,
            "NEW_ACTIVITY_ACTION_OPEN_GACHA_STAGE" => Self::OpenGachaStage,
            "NEW_ACTIVITY_ACTION_COMMON_CLOSE_CONTENT" => Self::CommonCloseContent,
            "NEW_ACTIVITY_ACTION_OPEN_CRYSTAL_LINK_LEVEL" => Self::OpenCrystalLinkLevel,
            "NEW_ACTIVITY_ACTION_OPEN_COIN_COLLECT_LEVEL" => Self::OpenCoinCollectLevel,
            "NEW_ACTIVITY_ACTION_ELECTROHERCULES_BATTLE_OPEN_LEVEL" => {
                Self::ElectroherculesBattleOpenLevel
            }
            "NEW_ACTIVITY_ACTION_OPEN_ROGUELIKE_DUNGEON_STAGE" => Self::OpenRoguelikeDungeonStage,
            "NEW_ACTIVITY_ACTION_CLOSE_ROGUELIKE_DUNGEON_CONTENT" => {
                Self::CloseRoguelikeDungeonContent
            }
            "NEW_ACTIVITY_ACTION_OPEN_ROGUE_DIARY_STAGE" => Self::OpenRogueDiaryStage,
            "NEW_ACTIVITY_ACTION_CLOSE_ROGUE_DIARY_CONTENT" => Self::CloseRogueDiaryContent,
            "NEW_ACTIVITY_ACTION_CLOSE_LANTERN_RITE_CONTENT" => Self::CloseLanternRiteContent,
            "NEW_ACTIVITY_ACTION_OPEN_IRODORI_CHESS_STAGE" => Self::OpenIrodoriChessStage,
            "NEW_ACTIVITY_ACTION_OPEN_IRODORI_MASTER_STAGE" => Self::OpenIrodoriMasterStage,
            "NEW_ACTIVITY_ACTION_OPEN_REGION_SEARCH" => Self::OpenRegionSearch,
            "NEW_ACTIVITY_ACTION_CLOSE_REGION_SEARCH" => Self::CloseRegionSearch,
            "NEW_ACTIVITY_ACTION_OPEN_SPICE_STAGE" => Self::OpenSpiceStage,
            "NEW_ACTIVITY_ACTION_OPEN_ASTER_PHASE" => Self::OpenAsterPhase,
            "NEW_ACTIVITY_ACTION_CLOSE_ASTER_CONTENT" => Self::CloseAsterContent,
            "NEW_ACTIVITY_ACTION_CLOSE_BARTENDER_CONTENT" => Self::CloseBartenderContent,
            "NEW_ACTIVITY_ACTION_UNLOCK_BARTENDER_MATERIAL" => Self::UnlockBartenderMaterial,
            "NEW_ACTIVITY_ACTION_UNLOCK_BARTENDER_STORY_MODULE" => Self::UnlockBartenderStoryModule,
            "NEW_ACTIVITY_ACTION_UNLOCK_BARTENDER_LEVEL" => Self::UnlockBartenderLevel,
            "NEW_ACTIVITY_ACTION_UNLOCK_BARTENDER_DEVELOP_MODULE" => {
                Self::UnlockBartenderDevelopModule
            }
            "NEW_ACTIVITY_ACTION_OPEN_MP_PLAY" => Self::OpenMpPlay,
            "NEW_ACTIVITY_ACTION_CLOSE_MP_PLAY" => Self::CloseMpPlay,
            "NEW_ACTIVITY_ACTION_ACTIVATE_SCENE_MP_PLAY" => Self::ActivateSceneMpPlay,
            "NEW_ACTIVITY_ACTION_OPEN_SCENE_MP_PLAY" => Self::OpenSceneMpPlay,
            "NEW_ACTIVITY_ACTION_CLOSE_SCENE_MP_PLAY" => Self::CloseSceneMpPlay,
            // Official's own spelling.
            "NEW_ACTIVIYT_ACTION_REFRESH_GROUP_SUITE" => Self::RefreshGroupSuite,
            "NEW_ACTIVITY_ACTION_HIDE_SCENE_POINT" => Self::HideScenePoint,
            "NEW_ACTIVITY_ACTION_SHOW_SCENE_POINT" => Self::ShowScenePoint,
            "NEW_ACTIVITY_ACTION_LOCK_PLAYER_WORLD_SCENE" => Self::LockPlayerWorldScene,
            "NEW_ACTIVITY_ACTION_UNLOCK_PLAYER_WORLD_SCENE" => Self::UnlockPlayerWorldScene,
            "NEW_ACTIVITY_ACTION_UNREGISTER_GROUP_BUNDLE" => Self::UnregisterGroupBundle,
            "NEW_ACTIVITY_ACTION_UNLOAD_GROUP_BUNDLE" => Self::UnloadGroupBundle,
            "NEW_ACTIVITY_ACTION_UNREGISTER_ALL_GROUP_BUNDLE" => Self::UnregisterAllGroupBundle,
            "NEW_ACTIVITY_ACTION_ACTIVE_ITEM_GIVING" => Self::ActiveItemGiving,
            "NEW_ACTIVITY_ACTION_DEACTIVE_ITEM_GIVING" => Self::DeactiveItemGiving,
            "NEW_ACTIVITY_ACTION_MODIFY_ACTIVITY_COND_DEFAULT" => Self::ModifyActivityCondDefault,
            "NEW_ACTIVITY_ACTION_OPERATE_SCENE_TAG_VEC" => Self::OperateSceneTagVec,
            "NEW_ACTIVITY_ACTION_ACTIVITY_BANNER_NOTIFY" => Self::ActivityBannerNotify,
            "NEW_ACTIVITY_ACTION_DISABLE_TRANSFER_POINT_INTERACTION" => {
                Self::DisableTransferPointInteraction
            }
            "NEW_ACTIVITY_ACTION_ENABLE_TRANSFER_POINT_INTERACTION" => {
                Self::EnableTransferPointInteraction
            }
            "NEW_ACTIVITY_ACTION_OPEN_MIST_TRIAL_DUNGEON_CHALLENGE" => {
                Self::OpenMistTrialDungeonChallenge
            }
            "NEW_ACTIVITY_ACTION_OPEN_SUMO_STAGE" => Self::OpenSumoStage,
            "NEW_ACTIVITY_ACTION_OPEN_INSTABLE_SPRAY_STAGE" => Self::OpenInstableSprayStage,
            "NEW_ACTIVITY_ACTION_OPEN_PHOTO_POS_ID" => Self::OpenPhotoPosId,
            "NEW_ACTIVITY_ACTION_CLOSE_PHOTO_POS_ID" => Self::ClosePhotoPosId,
            "NEW_ACTIVITY_ACTION_UNLOCK_MUSIC_BY_MUSIC_GAME_ACTIVITY" => {
                Self::UnlockMusicByMusicGameActivity
            }
            _ => return None,
        };

        Some(action)
    }
}

/// Official `NewActivityExec` with the activity day it ran on.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ActivityDayExec {
    pub activity_id: u32,
    /// From 1, the activity's first day.
    pub open_day: u32,
    #[serde(rename = "type")]
    pub exec_type: TypeName<NewActivityActionType>,
    #[serde(default)]
    pub param: Vec<String>,
}

impl Row for ActivityDayExec {
    type Key = u32;

    fn key(&self) -> u32 {
        self.activity_id
    }
}

/// An activity the excel lacks, a day 0 or a row given twice fails naming the row.
pub(crate) fn check_day_execs(
    path: &str,
    activities: &Table<NewActivityRow>,
    rows: Vec<ActivityDayExec>,
) -> Result<MultiTable<ActivityDayExec>, PackError> {
    for (row, exec) in rows.iter().enumerate() {
        let message = if !activities.contains(exec.activity_id) {
            format!("activity {} has no excel row", exec.activity_id)
        } else if exec.open_day == 0 {
            "openDay counts from 1".to_owned()
        } else if rows[..row].contains(exec) {
            "repeats an earlier row".to_owned()
        } else {
            continue;
        };
        let path = path.to_owned();
        return Err(PackError::Invalid { path, row, message });
    }

    Ok(MultiTable::from_rows(path, rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "Server/NewActivityExec.json";

    fn execs(json: &str) -> Result<MultiTable<ActivityDayExec>, PackError> {
        let activity = NewActivityRow {
            activity_id: 2003,
            ..NewActivityRow::default()
        };
        let activities = Table::from_rows("activities", vec![activity]).unwrap();
        check_day_execs(PATH, &activities, serde_json::from_str(json).unwrap())
    }

    #[test]
    fn section_and_unlock_rows_read_by_activity_in_file_order() {
        let json = r#"[
            {"activityId": 2003, "openDay": 1,
                "type": "NEW_ACTIVITY_ACTION_UNLOCK_FLEUR_FAIR_DUNGEON", "param": []},
            {"activityId": 2003, "openDay": 4,
                "type": "NEW_ACTIVITY_ACTION_FLEUR_FAIR_OPEN_DUNGEON_SECTION", "param": ["2"]}]"#;

        let execs = execs(json).unwrap();

        let open = ActivityDayExec {
            activity_id: 2003,
            open_day: 4,
            exec_type: TypeName::Known(NewActivityActionType::FleurFairOpenDungeonSection),
            param: vec!["2".to_owned()],
        };
        let rows = execs.get(2003);
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[0].exec_type,
            TypeName::Known(NewActivityActionType::UnlockFleurFairDungeon)
        );
        assert_eq!(rows[1], open);
    }

    #[test]
    fn the_cond_exec_names_read_as_their_actions() {
        let read = |name: &str| NewActivityActionType::from_excel_name(name);

        assert_eq!(
            read("NEW_ACTIVITY_ACTION_ACCEPT_QUEST"),
            Some(NewActivityActionType::AcceptQuest)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_DELAY_UNLOAD_DYNAMIC_GROUP"),
            Some(NewActivityActionType::DelayUnloadDynamicGroup)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_ACTIVATE_SALE"),
            Some(NewActivityActionType::ActivateSale)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_SEND_MAIL"),
            Some(NewActivityActionType::SendMail)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_OPEN_WINTER_CAMP_RACE"),
            Some(NewActivityActionType::OpenWinterCampRace)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_CLOSE_FIND_HILICHURL_STAGE"),
            Some(NewActivityActionType::CloseFindHilichurlStage)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_OPEN_VINTAGE_OPEN_BOOTH"),
            Some(NewActivityActionType::OpenVintageOpenBooth)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_CLOSE_CHESS_CONTENT"),
            Some(NewActivityActionType::CloseChessContent)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_SET_SCORE_LIMIT"),
            Some(NewActivityActionType::SetScoreLimit)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_OPEN_FUNGUS_FIGHTER_FUNGUS_CALTIVATE"),
            Some(NewActivityActionType::OpenFungusFighterFungusCaltivate)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_OPEN_GEAR_STAGE"),
            Some(NewActivityActionType::OpenGearStage)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_OPEN_VINTAGE_HUNTING_STAGE"),
            Some(NewActivityActionType::OpenVintageHuntingStage)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_OPEN_GACHA_STAGE"),
            Some(NewActivityActionType::OpenGachaStage)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_OPEN_ASTER_PHASE"),
            Some(NewActivityActionType::OpenAsterPhase)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_CLOSE_ASTER_CONTENT"),
            Some(NewActivityActionType::CloseAsterContent)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_CLOSE_BARTENDER_CONTENT"),
            Some(NewActivityActionType::CloseBartenderContent)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_UNLOCK_BARTENDER_STORY_MODULE"),
            Some(NewActivityActionType::UnlockBartenderStoryModule)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_UNLOCK_BARTENDER_DEVELOP_MODULE"),
            Some(NewActivityActionType::UnlockBartenderDevelopModule)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_OPEN_SPICE_STAGE"),
            Some(NewActivityActionType::OpenSpiceStage)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_CLOSE_VINTAGE_CONTENT"),
            Some(NewActivityActionType::CloseVintageContent)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_VINTAGE_OPEN_MARKET_SHOP"),
            Some(NewActivityActionType::VintageOpenMarketShop)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_VINTAGE_INTERRUPT_MARKET_SHOP_CONTENT"),
            Some(NewActivityActionType::VintageInterruptMarketShopContent)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_VINTAGE_SHOP_REFRESH_HELP_CD"),
            Some(NewActivityActionType::VintageShopRefreshHelpCd)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_CLOSE_LANTERN_RITE_CONTENT"),
            Some(NewActivityActionType::CloseLanternRiteContent)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_COMMON_CLOSE_CONTENT"),
            Some(NewActivityActionType::CommonCloseContent)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_FLEUR_FAIR_OPEN_MINIGAME"),
            Some(NewActivityActionType::FleurFairOpenMinigame)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_CLOSE_FLEUR_FAIR_CONTENT"),
            Some(NewActivityActionType::CloseFleurFairContent)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_OPEN_GRAVEN_INNOCENCE_RACE_LEVEL"),
            Some(NewActivityActionType::OpenGravenInnocenceRaceLevel)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_CLOSE_GRAVEN_INNOCENCE_CONTENT"),
            Some(NewActivityActionType::CloseGravenInnocenceContent)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_OPEN_CRYSTAL_LINK_LEVEL"),
            Some(NewActivityActionType::OpenCrystalLinkLevel)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_OPEN_COIN_COLLECT_LEVEL"),
            Some(NewActivityActionType::OpenCoinCollectLevel)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_ELECTROHERCULES_BATTLE_OPEN_LEVEL"),
            Some(NewActivityActionType::ElectroherculesBattleOpenLevel)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_OPEN_ROGUELIKE_DUNGEON_STAGE"),
            Some(NewActivityActionType::OpenRoguelikeDungeonStage)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_CLOSE_ROGUELIKE_DUNGEON_CONTENT"),
            Some(NewActivityActionType::CloseRoguelikeDungeonContent)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_OPEN_ROGUE_DIARY_STAGE"),
            Some(NewActivityActionType::OpenRogueDiaryStage)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_CLOSE_ROGUE_DIARY_CONTENT"),
            Some(NewActivityActionType::CloseRogueDiaryContent)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_OPEN_IRODORI_CHESS_STAGE"),
            Some(NewActivityActionType::OpenIrodoriChessStage)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_OPEN_IRODORI_MASTER_STAGE"),
            Some(NewActivityActionType::OpenIrodoriMasterStage)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_OPEN_MP_PLAY"),
            Some(NewActivityActionType::OpenMpPlay)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_CLOSE_MP_PLAY"),
            Some(NewActivityActionType::CloseMpPlay)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_ACTIVATE_SCENE_MP_PLAY"),
            Some(NewActivityActionType::ActivateSceneMpPlay)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_OPEN_SCENE_MP_PLAY"),
            Some(NewActivityActionType::OpenSceneMpPlay)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_CLOSE_SCENE_MP_PLAY"),
            Some(NewActivityActionType::CloseSceneMpPlay)
        );
        assert_eq!(
            read("NEW_ACTIVIYT_ACTION_REFRESH_GROUP_SUITE"),
            Some(NewActivityActionType::RefreshGroupSuite)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_MODIFY_ACTIVITY_COND_DEFAULT"),
            Some(NewActivityActionType::ModifyActivityCondDefault)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_ENABLE_TRANSFER_POINT_INTERACTION"),
            Some(NewActivityActionType::EnableTransferPointInteraction)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_OPEN_SUMO_STAGE"),
            Some(NewActivityActionType::OpenSumoStage)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_OPEN_INSTABLE_SPRAY_STAGE"),
            Some(NewActivityActionType::OpenInstableSprayStage)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_CLOSE_PHOTO_POS_ID"),
            Some(NewActivityActionType::ClosePhotoPosId)
        );
        assert_eq!(
            read("NEW_ACTIVITY_ACTION_UNLOCK_MUSIC_BY_MUSIC_GAME_ACTIVITY"),
            Some(NewActivityActionType::UnlockMusicByMusicGameActivity)
        );
        assert_eq!(read("NEW_ACTIVITY_ACTION_OPEN_DRAGON_SPINE_PHASE"), None);
    }

    #[test]
    fn an_action_no_reader_runs_keeps_its_name() {
        let json = r#"[{"activityId": 2003, "openDay": 2,
            "type": "NEW_ACTIVITY_ACTION_OPEN_SUMMER_TIME_STAGE", "param": ["1"]}]"#;

        let execs = execs(json).unwrap();

        let name = TypeName::Unknown("NEW_ACTIVITY_ACTION_OPEN_SUMMER_TIME_STAGE".into());
        assert_eq!(execs.get(2003)[0].exec_type, name);
    }

    #[test]
    fn an_unknown_activity_a_day_0_or_a_repeated_row_fails_the_load() {
        let row = |activity: u32, day: u32| {
            format!(
                r#"{{"activityId": {activity}, "openDay": {day},
                "type": "NEW_ACTIVITY_ACTION_UNLOCK_FLEUR_FAIR_DUNGEON"}}"#
            )
        };
        let unknown = format!("[{}]", row(2004, 1));
        let day_0 = format!("[{}]", row(2003, 0));
        let repeated = format!("[{}, {}]", row(2003, 1), row(2003, 1));

        let errors = [unknown, day_0, repeated].map(|json| execs(&json).unwrap_err().to_string());

        assert_eq!(
            errors,
            [
                format!("{PATH}: row 0: activity 2004 has no excel row"),
                format!("{PATH}: row 0: openDay counts from 1"),
                format!("{PATH}: row 1: repeats an earlier row"),
            ]
        );
    }

    #[test]
    fn a_misspelt_field_is_refused() {
        let json = r#"[{"activityId": 2003, "openDays": 1,
            "type": "NEW_ACTIVITY_ACTION_UNLOCK_FLEUR_FAIR_DUNGEON"}]"#;

        assert!(serde_json::from_str::<Vec<ActivityDayExec>>(json).is_err());
    }
}
