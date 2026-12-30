//! The player's half of a duel: start, the link to multi, pushes and the settle.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_player_core::basic::is_open;
use open_shen_player_core::basic::open_state::OpenStateId;
use open_shen_player_core::basic::profile::Profile;
use open_shen_player_core::intent::EnterDungeon;
use open_shen_player_core::item::{
    ActionReason, Exceeded, check_and_record_reward, grant, loose_exceeded,
};
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_player_quest::api::state as quest_state;
use open_shen_player_quest::state::QuestState;
use open_shen_proto::Packet;
use open_shen_proto::game::gcg_settle_notify::Detail as SettleDetail;
use open_shen_proto::game::{
    ActionReasonType, GCGAskDuelReq, GCGAskDuelRsp, GCGBackToDuelReq, GCGBackToDuelRsp,
    GCGDSCardProficiencyNotify, GCGDuelPrepareReq, GCGDuelPrepareRsp, GCGEndReason,
    GCGGameBriefData, GCGGameBriefDataNotify, GCGInitFinishReq, GCGInitFinishRsp,
    GCGLevelChallengeFinishNotify, GCGLevelType, GCGOperationReq, GCGOperationRsp,
    GCGPVEInfiniteStartGameReq, GCGPVEPuzzleStartGameReq, GCGPVEStartGameReq, GCGSettleNotify,
    GCGSettleOption, GCGSettleOptionReq, GCGSettleOptionRsp, GCGStartChallengeByCheckRewardReq,
    GCGStartChallengeByCheckRewardRsp, GCGStartChallengeReq, GCGStartChallengeRsp, ItemParam,
};
use open_shen_resources::{
    GcgChallengeRow, GcgCharacterLevelRow, GcgGameRow, GcgTables, QuestContentType, ResourcePack,
    SubQuestRow, reward,
};
use open_shen_types::{ClientSeq, DungeonId, ItemCount, PointId, QuestId, Retcode, SceneType, Uid};
use tracing::debug;

use crate::activity::pve::{self, GcgPveHooks, PveStage, PveView};
use crate::challenge::unlock;
use crate::challenge::{self, Settle, SettleResult};
use crate::deck::{self, DeckLimits, DuelDeck};
use crate::intent::{
    AskDuel, BackToDuel, CreateDuel, ForwardDuelInit, ForwardDuelOperation, GiveUpDuel,
    LeaveDungeon,
};
use crate::model::{
    BusinessType, ChallengeId, GameId, GcgActiveDuel, GcgCardId, GcgChallenges, GcgDeck,
    GcgDeckSystem, GcgDuelLink, GcgPreLevel, GcgProgress, GcgTavern, GcgTavernInvite, LinkState,
    PveChoice, StartRequest, TavernScene, WeekState,
};
use crate::tavern::scene;
use crate::tavern::week::{self, WeekFinish};
use crate::{activity::pick, challenge::guide, pvp::arena, tavern, watchers};

/// `CONST_VALUE_GCG_DUNGEON_ID`'s `DUNGEON_GCG` entry.
///
/// 2163 and 2164 are replay and watch.
pub const DUEL_DUNGEON: DungeonId = DungeonId(2162);
const PROFICIENCY_LIMIT: &str = "CONST_VALUE_GCG_CARD_PROFICIENCY_LIMIT";
const DEFAULT_PVP_GAME: &str = "CONST_VALUE_GCG_DEFAULT_PVP_GAME_ID";
/// `QUEST_CONTENT_GCG_LEVEL_WIN`'s second param on a win step.
///
/// A loss step holds 2.
const LEVEL_WON: i64 = 1;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum StartError {
    #[error("already in a duel")]
    InDuel,
    #[error("a pick draft is running")]
    InDraft,
    #[error("not in a player scene")]
    NotInPlayerWorld,
    #[error("level {0:?} is locked")]
    Locked(GameId),
    #[error("boss level {0:?} is locked")]
    BossLocked(GameId),
    #[error("open state {0:?} is closed")]
    NotOpen(OpenStateId),
    #[error("no valid current deck")]
    NoValidDeck,
    #[error("unknown level {0:?}")]
    UnknownLevel(GameId),
    #[error("activity duels are closed")]
    Closed,
    #[error("no tavern character invited for this level")]
    NotInvited,
    #[error("a cond quest of tavern character {0} is running")]
    CondQuestRunning(u32),
    #[error("quest {0} has no quest level")]
    UnknownQuest(u32),
    #[error("quest {0} is not running")]
    QuestNotRunning(u32),
    #[error("week guest {0} is not in this week's list")]
    UnknownWeekGuest(u32),
    #[error("week guest {0} is locked or plays another level")]
    WeekGuestNotReady(u32),
    #[error("regular {0} sits on no seat of that level")]
    RegularNotSeated(u32),
    #[error("const level {0:?} cannot start")]
    ConstLocked(GameId),
    #[error("level type {0:?} is none of the duel kinds")]
    UnknownLevelType(GCGLevelType),
    #[error("no card game PvE activity is open")]
    ActivityClosed,
    #[error("PvE challenge {0} is not one of the open schedule's")]
    UnknownPveChallenge(u32),
    #[error("game {0:?} is none of its PvE challenge's levels")]
    PveGameNotOffered(GameId),
    #[error("affix {0} is not offered by its PvE challenge")]
    AffixNotOffered(u32),
    #[error("{0} affixes sent, not one per affix list")]
    AffixCount(usize),
}

impl StartError {
    pub fn retcode(&self) -> Retcode {
        match self {
            Self::InDuel => Retcode::GCG_ALREADY_IN_DUEL,
            Self::InDraft => Retcode::GCG_FESTIVAL_MODE_IN_PICK,
            Self::NotInPlayerWorld => Retcode::GCG_NOT_IN_PLAYER_WORLD,
            Self::Locked(_) => Retcode::GCG_WORLD_LEVEL_LOCKED,
            Self::BossLocked(_) => Retcode::GCG_BOSS_LEVEL_LOCKED,
            Self::NotOpen(_) => Retcode::OPEN_STATE_NOT_OPEN,
            Self::NoValidDeck => Retcode::GCG_CUR_DECK_INVALID,
            Self::UnknownLevel(_) => Retcode::GCG_GAME_ID_INVALID,
            Self::Closed => Retcode::FEATURE_CLOSED,
            Self::NotInvited => Retcode::GCG_TC_NO_INVITE_DATA,
            Self::CondQuestRunning(_) => Retcode::GCG_TC_COND_QUEST,
            Self::UnknownQuest(_) => Retcode::GCG_QUEST_ID_ERROR,
            Self::QuestNotRunning(_) => Retcode::GCG_QUEST_NEED_UNFINISHED,
            Self::UnknownWeekGuest(_) => Retcode::GCG_WEEK_NPC_NOT_EXIST,
            Self::WeekGuestNotReady(_) => Retcode::FAIL,
            Self::RegularNotSeated(_) => Retcode::FAIL,
            Self::ConstLocked(_) => Retcode::GCG_CONST_LEVEL_LOCKED,
            Self::UnknownLevelType(_) => Retcode::FAIL,
            Self::ActivityClosed => Retcode::ACTIVITY_CLOSE,
            Self::UnknownPveChallenge(_) => Retcode::FAIL,
            Self::PveGameNotOffered(_) => Retcode::FAIL,
            Self::AffixNotOffered(_) => Retcode::FAIL,
            Self::AffixCount(_) => Retcode::FAIL,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DuelPlan {
    pub business: BusinessType,
    pub game_id: GameId,
    pub deck: GcgDeck,
    /// A game's own `cardGroupId` deck, which the built-deck limits would refuse.
    pub fixed_deck: bool,
    pub custom_params: Vec<u32>,
    pub dungeon_id: DungeonId,
    pub point_id: PointId,
    /// Unfinished challenges whose reward the bag refuses.
    pub forbid_finish_challenges: Vec<ChallengeId>,
    /// A PvE activity start's choice, kept for its settle's score.
    pub pve: Option<PveChoice>,
    /// A pick draft's AI picks, a fixed deck in place of the game's enemy deck.
    pub opponent: Option<GcgDeck>,
    /// HP and max HP every AI character starts with on top of its card's.
    pub ai_hp_bonus: u32,
    /// Shown in the duel and updated through it.
    pub challenges: Vec<GcgChallengeRow>,
}

/// What multi shows of the player on the duel table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DuelProfile {
    pub nickname: String,
    pub head_avatar_id: u32,
    pub head_costume_id: u32,
}

impl DuelProfile {
    pub fn of(profile: &Profile) -> Self {
        Self {
            nickname: profile.nickname.clone(),
            head_avatar_id: profile.head_image.avatar_id.0,
            head_costume_id: profile.head_image.costume_id,
        }
    }
}

/// Activity kinds answer `FEATURE_CLOSED`, other unknown kinds `FAIL`.
pub fn business_of(level_type: GCGLevelType) -> Result<BusinessType, StartError> {
    let business = match level_type {
        GCGLevelType::CONST => BusinessType::ConstChallenge,
        GCGLevelType::WEEK => BusinessType::WeekChallenge,
        GCGLevelType::WORLD => BusinessType::WorldChallenge,
        GCGLevelType::BOSS => BusinessType::BossChallenge,
        GCGLevelType::CHARACTER => BusinessType::TavernChallenge,
        GCGLevelType::BREAK => BusinessType::BreakChallenge,
        GCGLevelType::QUEST => BusinessType::Quest,
        GCGLevelType::GUIDE_GROUP => BusinessType::GuideGroup,
        GCGLevelType::OTHER => BusinessType::Other,
        GCGLevelType::JOURNEY | GCGLevelType::PVE => return Err(StartError::Closed),
        _ => return Err(StartError::UnknownLevelType(level_type)),
    };
    Ok(business)
}

/// The player's side of a duel start, before multi checks the decks.
pub struct StartView<'a> {
    pub sys: &'a GcgDeckSystem,
    pub progress: &'a GcgProgress,
    pub challenges: &'a GcgChallenges,
    pub is_open: &'a dyn Fn(OpenStateId) -> bool,
    /// A duel still being created.
    ///
    /// An active one is given up instead.
    pub creating_duel: bool,
    pub invite: Option<GcgTavernInvite>,
    pub quest_running: &'a dyn Fn(QuestId) -> bool,
    /// `config_id`'s sub quest, for a quest or guide start.
    pub quest: Option<&'a SubQuestRow>,
    pub week: &'a WeekState,
    pub scene: &'a TavernScene,
}

/// Plans a duel start, refused by the first failing gate or check.
pub fn plan_start(
    view: &StartView<'_>,
    level_type: GCGLevelType,
    level_id: GameId,
    config_id: u32,
    tables: &GcgTables,
    limits: &DeckLimits,
) -> Result<DuelPlan, StartError> {
    let business = business_of(level_type)?;
    let game_id = start_level(view, business, level_id, config_id, tables)?;
    let custom_params = custom_start_params(view, business, game_id, config_id, tables)?;
    if view.creating_duel {
        return Err(StartError::InDuel);
    }

    let game = tables.games.get(game_id.0);
    let game = game.ok_or(StartError::UnknownLevel(game_id))?;
    check_unlocked_level(view, business, game_id, tables)?;

    let deck = deck::duel_deck(view.sys, game, tables, limits)?;
    check_quests_available(view, business, config_id, tables)?;

    Ok(DuelPlan {
        business,
        game_id,
        deck: deck.deck,
        fixed_deck: deck.fixed,
        custom_params,
        dungeon_id: DUEL_DUNGEON,
        point_id: PointId(0),
        forbid_finish_challenges: Vec::new(),
        pve: None,
        opponent: None,
        ai_hp_bonus: 0,
        challenges: Vec::new(),
    })
}

/// The start params a week or const challenge carries, none for other kinds.
fn custom_start_params(
    view: &StartView<'_>,
    business: BusinessType,
    game_id: GameId,
    config_id: u32,
    tables: &GcgTables,
) -> Result<Vec<u32>, StartError> {
    let can_start = |level| unlock::can_start(view.challenges, tables, view.progress, level);

    match business {
        BusinessType::WeekChallenge => {
            week::start_params(view.week, config_id, game_id, view.is_open)
        }
        BusinessType::ConstChallenge => scene::const_start_params(
            view.scene,
            config_id,
            game_id,
            tables,
            view.is_open,
            &can_start,
        ),
        _ => Ok(Vec::new()),
    }
}

/// Refuses a level the player has not unlocked, for the kinds that read the unlock conditions.
fn check_unlocked_level(
    view: &StartView<'_>,
    business: BusinessType,
    game_id: GameId,
    tables: &GcgTables,
) -> Result<(), StartError> {
    let reads_conds = !matches!(
        business,
        BusinessType::Quest
            | BusinessType::GuideGroup
            | BusinessType::TavernChallenge
            | BusinessType::WeekChallenge
            | BusinessType::ConstChallenge
    );
    let rewards = tables.game_rewards.get(game_id.0);
    let locked =
        rewards.is_some_and(|row| !challenge::is_unlocked(row, view.progress, view.challenges));
    if reads_conds && locked {
        return Err(StartError::Locked(game_id));
    }

    Ok(())
}

/// Refuses a quest level whose quest is not running, and a tavern character with a quest running.
fn check_quests_available(
    view: &StartView<'_>,
    business: BusinessType,
    config_id: u32,
    tables: &GcgTables,
) -> Result<(), StartError> {
    let quest_level = matches!(business, BusinessType::Quest | BusinessType::GuideGroup);
    if quest_level && !(view.quest_running)(QuestId(config_id)) {
        return Err(StartError::QuestNotRunning(config_id));
    }

    let character = tables.character_levels.get(config_id);
    let running = |row: &GcgCharacterLevelRow| {
        let mut quests = row.cond_quest_list.iter();
        quests.any(|&quest| (view.quest_running)(quest))
    };

    let busy = character.is_some_and(running);
    if business == BusinessType::TavernChallenge && busy {
        return Err(StartError::CondQuestRunning(config_id));
    }

    Ok(())
}

/// The level a kind's gate lets start: a quest's or guide group's level, the invited tavern one.
fn start_level(
    view: &StartView<'_>,
    business: BusinessType,
    level_id: GameId,
    config_id: u32,
    tables: &GcgTables,
) -> Result<GameId, StartError> {
    match business {
        BusinessType::Quest => {
            quest_level(tables, config_id, view.quest).ok_or(StartError::UnknownQuest(config_id))
        }

        BusinessType::GuideGroup => {
            let progress = &view.challenges.guide_progress;
            let current = view
                .quest
                .and_then(|quest| guide_group(tables, quest))
                .and_then(|group| guide::current_level(progress, tables, group));

            // Level 0 is a first start or a continue; a restart names the level it plays again.
            match current {
                Some(current) if level_id == GameId(0) || level_id == current => Ok(current),
                _ => Err(StartError::UnknownQuest(config_id)),
            }
        }

        BusinessType::TavernChallenge => {
            let invited = view.invite.is_some_and(|invite| {
                invite.character_id == config_id && invite.level_id == level_id
            });
            invited.then_some(level_id).ok_or(StartError::NotInvited)
        }

        _ => {
            check_unlocked(view, business, level_id, config_id, tables)?;
            Ok(level_id)
        }
    }
}

/// The level a quest plays, its row's else its won level unless another kind lists it.
pub fn quest_level(
    tables: &GcgTables,
    quest_id: u32,
    quest: Option<&SubQuestRow>,
) -> Option<GameId> {
    let mut rows = tables.quest_levels.iter();
    if let Some(row) = rows.find(|row| row.quest_id == quest_id) {
        return Some(GameId(row.level_id));
    }

    let level = won_level(quest?)?;
    let quest_kind = tables.quest_levels.get(level.0).is_some();

    (quest_kind || !another_kind_lists(tables, level)).then_some(level)
}

/// Guide group of the quest, else of the won level.
///
/// 7.2 strips the quest list.
fn guide_group(tables: &GcgTables, quest: &SubQuestRow) -> Option<u32> {
    guide::group_of_quest(quest).or_else(|| guide::group_of_level(tables, won_level(quest)?))
}

/// The one level the quest's won `GCG_LEVEL_WIN` steps name.
///
/// None without one or with two.
fn won_level(quest: &SubQuestRow) -> Option<GameId> {
    let mut level = None;
    for step in &quest.finish_cond {
        let win = step.kind.known() == Some(QuestContentType::GcgLevelWin);
        if !win || step.params.get(1) != Some(&LEVEL_WON) {
            continue;
        }

        let named = u32::try_from(*step.params.first()?).ok()?;
        if level.is_some_and(|level| level != named) {
            return None;
        }

        level = Some(named);
    }

    level.map(GameId)
}

/// Whether a world, boss, character, weekly guest, other, guide or PvE level lists the game.
fn another_kind_lists(tables: &GcgTables, level: GameId) -> bool {
    let mut week = tables
        .week_levels
        .iter()
        .flat_map(|row| &row.level_cond_list);
    let mut guide = tables
        .game_groups
        .iter()
        .flat_map(|group| &group.level_list);
    let mut pve = tables.pve_challenges.iter().flat_map(|row| &row.level_list);

    tables.level_ids().contains(&level.0)
        || week.any(|cond| cond.level_id == level.0)
        || guide.any(|&id| id == level.0)
        || pve.any(|pve| pve.id == level.0)
}

/// The duel and deck checks.
///
/// No level is a built deck's match.
pub(crate) fn enter_deck(
    world: &World,
    player: Entity,
    level: Option<GameId>,
) -> Result<DuelDeck, StartError> {
    check_free(world, player)?;
    level_deck(world, player, level)
}

/// The enter checks for a multi game, which gives an active duel up instead.
pub(crate) fn multi_enter_deck(world: &World, player: Entity) -> Result<DuelDeck, StartError> {
    check_can_enter(world, player)?;
    level_deck(world, player, None)
}

fn level_deck(
    world: &World,
    player: Entity,
    level: Option<GameId>,
) -> Result<DuelDeck, StartError> {
    let data = world.resource::<GameData>().0.clone();
    let limits = DeckLimits::load(data.gcg(), &data.item().const_values);
    let sys = world
        .get::<GcgDeckSystem>(player)
        .cloned()
        .unwrap_or_default();
    let no_level = GcgGameRow::default();
    let game = match level {
        Some(level) => data
            .gcg()
            .games
            .get(level.0)
            .ok_or(StartError::UnknownLevel(level))?,
        None => &no_level,
    };

    deck::duel_deck(&sys, game, data.gcg(), &limits)
}

/// Neither in a duel nor in a pick draft.
pub(crate) fn check_free(world: &World, player: Entity) -> Result<(), StartError> {
    if world.entity(player).contains::<GcgActiveDuel>() {
        return Err(StartError::InDuel);
    }

    check_can_enter(world, player)
}

/// No duel still being created (a guess, for a 10 s enter guard) and no pick draft.
fn check_can_enter(world: &World, player: Entity) -> Result<(), StartError> {
    let entity = world.entity(player);
    if entity.contains::<GcgDuelLink>() && !entity.contains::<GcgActiveDuel>() {
        return Err(StartError::InDuel);
    }

    if !in_player_scene(world, player) {
        return Err(StartError::NotInPlayerWorld);
    }

    let uid = entity.get::<PlayerUid>().map(|uid| uid.0);
    if uid.is_some_and(|uid| pick::drafting_here(world, uid)) {
        return Err(StartError::InDraft);
    }

    Ok(())
}

/// The current scene is a player scene.
///
/// One without a row passes.
fn in_player_scene(world: &World, player: Entity) -> bool {
    let scene = WorldFacts::of(world, player).scene_id;
    let data = &world.resource::<GameData>().0;
    let row = data.scene().scenes.get(scene);

    row.is_none_or(|row| matches!(row.scene_type, SceneType::World | SceneType::Room))
}

/// A world level needs its world challenge and reward row.
///
/// A boss level needs its boss's unlocked set.
fn check_unlocked(
    view: &StartView<'_>,
    business: BusinessType,
    level_id: GameId,
    config_id: u32,
    tables: &GcgTables,
) -> Result<(), StartError> {
    match business {
        BusinessType::WorldChallenge => {
            if !(view.is_open)(unlock::WORLD_CHALLENGE_OPEN_STATE) {
                return Err(StartError::NotOpen(unlock::WORLD_CHALLENGE_OPEN_STATE));
            }

            let mut worlds = tables.world_levels.iter();
            let world = worlds.find(|row| row.level_id == level_id.0);
            let world_unlocked =
                world.is_some_and(|row| view.challenges.world_unlocked.contains(&row.id));
            let rewards = tables.game_rewards.get(level_id.0);
            let startable = rewards
                .is_some_and(|row| challenge::is_unlocked(row, view.progress, view.challenges));

            if !world_unlocked || !startable {
                return Err(StartError::Locked(level_id));
            }
        }

        BusinessType::BossChallenge => {
            if !(view.is_open)(unlock::BOSS_CHALLENGE_OPEN_STATE) {
                return Err(StartError::NotOpen(unlock::BOSS_CHALLENGE_OPEN_STATE));
            }

            let levels = view.challenges.boss_unlocked.get(&config_id);
            if !levels.is_some_and(|levels| levels.contains(&level_id)) {
                return Err(StartError::BossLocked(level_id));
            }
        }

        _ => {}
    }

    Ok(())
}

pub fn on_start(world: &mut World, ctx: &HandlerCtx, req: GCGStartChallengeReq) {
    start_duel(world, ctx, StartRequest::Challenge(req));
}

pub fn on_start_infinite(world: &mut World, ctx: &HandlerCtx, req: GCGPVEInfiniteStartGameReq) {
    start_stage(world, ctx, PveStage::Infinite, req.level_id);
}

pub fn on_start_puzzle(world: &mut World, ctx: &HandlerCtx, req: GCGPVEPuzzleStartGameReq) {
    start_stage(world, ctx, PveStage::Puzzle, req.level_id);
}

/// The 7.2 stage pages' own starts.
///
/// Unanswered, as their replies are not identified.
fn start_stage(world: &mut World, ctx: &HandlerCtx, stage: PveStage, stage_id: u32) {
    let level = GcgPreLevel {
        level_type: stage.level_type(),
        level_id: GameId(stage_id),
        config_id: 0,
    };
    if let Err(error) = create_level(world, ctx, level, None) {
        debug!(
            "{} cannot start {stage:?} stage {stage_id}: {error}",
            ctx.uid
        );
    }
}

/// A reward the bag would refuse refuses the start.
pub fn on_start_by_check_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GCGStartChallengeByCheckRewardReq,
) {
    let level = GameId(req.level_id);
    let Err(refusal) = check_rewards(world, ctx.player, req.level_type, level) else {
        return start_duel(world, ctx, StartRequest::CheckReward(req));
    };

    debug!(
        "{} cannot take level {}'s rewards: {}",
        ctx.uid, level.0, refusal.retcode.0
    );

    let rsp = GCGStartChallengeByCheckRewardRsp {
        exceeded_item_list: refusal.exceeded.items.iter().map(|item| item.0).collect(),
        exceeded_item_type_list: refusal.exceeded.stores.into_iter().collect(),
        config_id: req.config_id,
        retcode: refusal.retcode.0,
        level_type: req.level_type,
        level_id: req.level_id,
        ..GCGStartChallengeByCheckRewardRsp::default()
    };

    world.resource_mut::<Outbox>().respond(ctx, rsp);
}

/// The console's `gcg duel`: the start a cat, board or guest would send.
///
/// Refusals answer the client.
pub fn start_by_console(
    world: &mut World,
    player: Entity,
    uid: Uid,
    level_type: GCGLevelType,
    level_id: u32,
    config_id: u32,
) {
    let ctx = HandlerCtx {
        uid,
        player,
        client_seq: ClientSeq::default(),
        sent_ms: None,
    };
    let req = GCGStartChallengeByCheckRewardReq {
        level_type,
        level_id,
        config_id,
        ..GCGStartChallengeByCheckRewardReq::default()
    };
    on_start_by_check_reward(world, &ctx, req);
}

/// The boss whose normal or hard level `level_id` is, the `config_id` its cat sends.
pub fn boss_of_level(tables: &GcgTables, level_id: u32) -> Option<u32> {
    let mut bosses = tables.boss_levels.iter();
    let boss = bosses.find(|row| row.normal_level_id == level_id || row.hard_level_id == level_id);

    boss.map(|row| row.id)
}

/// Checks continue past a refused reward: the sets add up and the last code answers.
#[derive(Debug, Default, PartialEq, Eq)]
struct RewardRefusal {
    retcode: Retcode,
    exceeded: Exceeded,
}

impl RewardRefusal {
    fn add(&mut self, retcode: Retcode, exceeded: Exceeded) {
        self.retcode = retcode;
        self.exceeded.items.extend(exceeded.items);
        self.exceeded.stores.extend(exceeded.stores);
    }
}

/// Guide, break and quest levels skip it.
///
/// No exceed notify is sent, the reply carries the sets.
fn check_rewards(
    world: &World,
    player: Entity,
    level_type: GCGLevelType,
    level: GameId,
) -> Result<(), RewardRefusal> {
    let unchecked = [
        GCGLevelType::GUIDE_GROUP,
        GCGLevelType::BREAK,
        GCGLevelType::QUEST,
    ];
    // A PvE stage's level id is a stage id, which can match another game's reward row.
    if unchecked.contains(&level_type) || PveStage::of(level_type).is_some() {
        return Ok(());
    }

    if level.0 == 0 {
        return Err(RewardRefusal { retcode: Retcode::FAIL, ..RewardRefusal::default() });
    }

    let data = world.resource::<GameData>().0.clone();
    let challenges = world
        .get::<GcgChallenges>(player)
        .cloned()
        .unwrap_or_default();
    let mut refusal = RewardRefusal::default();
    for reward_id in challenge::unfinished_rewards(&challenges, level, data.gcg()) {
        let items = match reward::items(&data, reward_id) {
            Ok(items) => items,
            Err(error) => {
                debug!("challenge reward {reward_id:?} not checked: {error}");
                continue;
            }
        };
        match loose_exceeded(world, player, &items) {
            Ok(exceeded) if exceeded.is_empty() => {}
            Ok(exceeded) => refusal.add(Retcode::ITEM_EXCEED_LIMIT, exceeded),
            Err(code) => refusal.add(Retcode(code.0), Exceeded::default()),
        }
    }

    if refusal.retcode.is_success() {
        Ok(())
    } else {
        Err(refusal)
    }
}

fn start_duel(world: &mut World, ctx: &HandlerCtx, start: StartRequest) {
    let level = GcgPreLevel {
        level_type: start.level_type(),
        level_id: start.level_id(),
        config_id: start.config_id(),
    };
    if let Err(error) = create_level(world, ctx, level, Some(start.clone())) {
        debug!(
            "{} cannot start level {}: {error}",
            ctx.uid, level.level_id.0
        );
        answer_start(world, ctx, &start, error.retcode());
    }
}

/// A level whose checks pass is created and becomes the one to restart.
fn create_level(
    world: &mut World,
    ctx: &HandlerCtx,
    level: GcgPreLevel,
    start: Option<StartRequest>,
) -> Result<(), StartError> {
    if pick::drafting_here(world, ctx.uid) {
        return Err(StartError::InDraft);
    }

    let (plan, level) = plan_level(world, ctx, level)?;

    world.entity_mut(ctx.player).insert(level);
    create_duel(world, ctx, plan, start);

    Ok(())
}

/// The plan for `level`, and the level to remember for a restart.
fn plan_level(
    world: &mut World,
    ctx: &HandlerCtx,
    level: GcgPreLevel,
) -> Result<(DuelPlan, GcgPreLevel), StartError> {
    let data = world.resource::<GameData>().0.clone();
    let limits = DeckLimits::load(data.gcg(), &data.item().const_values);
    let player = world.entity(ctx.player);
    let sys = player.get::<GcgDeckSystem>().cloned().unwrap_or_default();
    let progress = player.get::<GcgProgress>().cloned().unwrap_or_default();
    let challenges = player.get::<GcgChallenges>().cloned().unwrap_or_default();
    let tavern = player.get::<GcgTavern>().cloned().unwrap_or_default();
    let open = |id| is_open(world, ctx.player, id);
    let quest_running = |quest| quest_state(world, ctx.player, quest) == QuestState::Unfinished;
    let quest = data.quest().subs.get(QuestId(level.config_id));
    let view = StartView {
        sys: &sys,
        progress: &progress,
        challenges: &challenges,
        is_open: &open,
        creating_duel: player.contains::<GcgDuelLink>() && !player.contains::<GcgActiveDuel>(),
        invite: player.get::<GcgTavernInvite>().copied(),
        quest_running: &quest_running,
        quest,
        week: &tavern.week,
        scene: &tavern.scene,
    };

    let planned = plan_stage_or_level(world, ctx, level, &view, &data, &limits);

    dismiss_if_busy(world, ctx, &planned);
    let mut plan = planned?;
    plan.forbid_finish_challenges =
        forbidden_challenges(world, ctx.player, &challenges, plan.game_id);

    let level = match level.level_type {
        GCGLevelType::GUIDE_GROUP => GcgPreLevel { level_id: plan.game_id, ..level },
        _ => level,
    };

    Ok((plan, level))
}

/// Plans the start as a PvE stage or a level.
fn plan_stage_or_level(
    world: &World,
    ctx: &HandlerCtx,
    level: GcgPreLevel,
    view: &StartView<'_>,
    data: &ResourcePack,
    limits: &DeckLimits,
) -> Result<DuelPlan, StartError> {
    match PveStage::of(level.level_type) {
        Some(stage) => {
            let hooks = world.get_resource::<GcgPveHooks>().copied();
            let opening_schedule = hooks.unwrap_or_default().opening_schedule;
            let pve_view = PveView {
                schedule: opening_schedule(world, ctx.player, stage.activity_type()),
                sys: view.sys,
                creating_duel: view.creating_duel,
            };

            pve::plan_stage(&pve_view, stage, level.level_id.0, data.gcg(), limits)
        }
        None => plan_start(
            view,
            level.level_type,
            level.level_id,
            level.config_id,
            data.gcg(),
            limits,
        ),
    }
}

/// A character busy in a cond quest is refused and leaves the tavern.
fn dismiss_if_busy(world: &mut World, ctx: &HandlerCtx, planned: &Result<DuelPlan, StartError>) {
    if let Err(StartError::CondQuestRunning(_)) = planned {
        tavern::dismiss(world, ctx.player, ctx.uid);
    }
}

/// The 7.2 PvE activity start.
///
/// Unanswered, as no version maps `GCGPVEStartGameRsp`.
pub fn start_pve(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GCGPVEStartGameReq,
    schedule: Option<u32>,
) {
    if pick::drafting_here(world, ctx.uid) {
        return debug!("{} cannot start a PvE level during a pick draft", ctx.uid);
    }

    let data = world.resource::<GameData>().0.clone();
    let limits = DeckLimits::load(data.gcg(), &data.item().const_values);
    let player = world.entity(ctx.player);
    let sys = player.get::<GcgDeckSystem>().cloned().unwrap_or_default();
    let view = PveView {
        schedule,
        sys: &sys,
        creating_duel: player.contains::<GcgDuelLink>() && !player.contains::<GcgActiveDuel>(),
    };

    let plan = match pve::plan_start(&view, &req, data.gcg(), &limits) {
        Ok(plan) => plan,
        Err(error) => {
            debug!(
                "{} cannot start PvE level {}: {error}",
                ctx.uid, req.level_id
            );
            return;
        }
    };

    world.entity_mut(ctx.player).remove::<GcgPreLevel>();
    create_duel(world, ctx, plan, None);
}

/// A finished pick draft's duel, as a PvE start: no level to restart, no request to answer.
pub(crate) fn start_picked(world: &mut World, player: Entity, uid: Uid, plan: DuelPlan) {
    let ctx = HandlerCtx {
        uid,
        player,
        client_seq: ClientSeq(0),
        sent_ms: None,
    };

    world.entity_mut(player).remove::<GcgPreLevel>();
    create_duel(world, &ctx, plan, None);
}

/// The active duel rides the create as its give up.
fn create_duel(world: &mut World, ctx: &HandlerCtx, plan: DuelPlan, start: Option<StartRequest>) {
    let profile = world.get::<Profile>(ctx.player).map(DuelProfile::of);

    let give_up = take_active(world, ctx.player, ctx.uid);
    let link = GcgDuelLink::new(LinkState::Creating, start.map(|start| (*ctx, start)));
    world.entity_mut(ctx.player).insert(link);

    let create = CreateDuel {
        uid: ctx.uid,
        plan,
        player: profile.unwrap_or_default(),
        give_up,
    };

    request(world, create);
}

/// The active duel is given up and forgotten.
pub(crate) fn give_up_active(world: &mut World, player: Entity, uid: Uid) {
    if let Some(give_up) = take_active(world, player, uid) {
        request(world, give_up);
    }
}

/// Forgets the active duel here.
///
/// Multi has not heard the give up it returns yet.
pub(crate) fn take_active(world: &mut World, player: Entity, uid: Uid) -> Option<GiveUpDuel> {
    let active = world.get::<GcgActiveDuel>(player).cloned()?;
    world
        .entity_mut(player)
        .remove::<(GcgActiveDuel, GcgDuelLink)>();

    Some(GiveUpDuel {
        uid,
        duel_id: active.duel_id,
        verify_code: active.verify_code,
    })
}

/// Either reply echoes the request's level type, level and config.
fn answer_start(world: &mut World, ctx: &HandlerCtx, start: &StartRequest, retcode: Retcode) {
    let mut outbox = world.resource_mut::<Outbox>();
    match start {
        StartRequest::Challenge(req) => {
            let rsp = GCGStartChallengeRsp {
                level_type: req.level_type,
                level_id: req.level_id,
                retcode: retcode.0,
                config_id: req.config_id,
                ..GCGStartChallengeRsp::default()
            };
            outbox.respond(ctx, rsp);
        }
        StartRequest::CheckReward(req) => {
            let rsp = GCGStartChallengeByCheckRewardRsp {
                config_id: req.config_id,
                retcode: retcode.0,
                level_type: req.level_type,
                level_id: req.level_id,
                ..GCGStartChallengeByCheckRewardRsp::default()
            };
            outbox.respond(ctx, rsp);
        }
    }
}

/// Multi's create reply, echoing the plan it was made from.
#[derive(Clone, Debug)]
pub struct Created {
    pub retcode: Retcode,
    pub duel_id: u32,
    pub verify_code: u32,
    pub brief: Option<GCGGameBriefData>,
    pub plan: DuelPlan,
}

/// Brief, then the start answer, then the dungeon entry, as the client expects them.
pub fn on_created(world: &mut World, uid: Uid, created: Created) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        debug!(
            "dropped the duel {} create reply for {uid}, gone",
            created.duel_id
        );
        return;
    };

    let start_req = world
        .get::<GcgDuelLink>(player)
        .and_then(|link| link.start.clone());
    if !created.retcode.is_success() {
        world.entity_mut(player).remove::<GcgDuelLink>();
        if let Some((ctx, start)) = start_req {
            answer_start(world, &ctx, &start, created.retcode);
        }

        return;
    }

    let active = GcgActiveDuel {
        duel_id: created.duel_id,
        verify_code: created.verify_code,
        business: created.plan.business,
        game_id: created.plan.game_id,
        custom_params: created.plan.custom_params.clone(),
    };

    begin_duel(world, player, uid, active, created.brief);
    if let Some(choice) = created.plan.pve {
        pve::on_created(world, player, created.duel_id, choice);
    }

    if let Some((ctx, start)) = start_req {
        answer_start(world, &ctx, &start, Retcode::SUCC);
    }

    let enter = EnterDungeon {
        uid,
        dungeon_id: created.plan.dungeon_id,
        point_id: created.plan.point_id,
    };

    request(world, enter);
}

/// Any duel but a tavern one dismisses the invited character.
fn begin_duel(
    world: &mut World,
    player: Entity,
    uid: Uid,
    active: GcgActiveDuel,
    brief: Option<GCGGameBriefData>,
) {
    if active.business != BusinessType::TavernChallenge {
        tavern::dismiss(world, player, uid);
    }

    let link = GcgDuelLink::new(LinkState::Loading, None);
    world.entity_mut(player).insert((active, link));

    let notify = GCGGameBriefDataNotify {
        gcg_brief_data: brief,
        is_new_game: true,
        ..GCGGameBriefDataNotify::default()
    };

    send(world, Recipient::Player(uid), notify);
}

/// Briefs a relogging player on a running duel, for an entry outside the duel dungeon.
///
/// A tutorial duel is given up instead.
pub fn brief_running_duel(world: &mut World, player: Entity) {
    let entity = world.entity(player);
    let (Some(uid), Some(active)) = (entity.get::<PlayerUid>(), entity.get::<GcgActiveDuel>())
    else {
        return;
    };

    let uid = uid.0;
    // The client starts a tutorial over on a login and then refuses every move.
    if active.business == BusinessType::GuideGroup {
        give_up_active(world, player, uid);
        return;
    }

    let notify = relog_brief(active);

    send(world, Recipient::Player(uid), notify);
}

/// Multi fills the player briefs only once the client asks to go back.
fn relog_brief(active: &GcgActiveDuel) -> GCGGameBriefDataNotify {
    let brief = GCGGameBriefData {
        game_uid: active.duel_id,
        verify_code: active.verify_code,
        business_type: active.business.wire(),
        game_id: active.game_id.0,
        ..GCGGameBriefData::default()
    };

    GCGGameBriefDataNotify {
        gcg_brief_data: Some(brief),
        is_new_game: false,
        ..GCGGameBriefDataNotify::default()
    }
}

/// The duel multi created for a formed card game team.
#[derive(Clone, Debug)]
pub struct MatchDuel {
    pub retcode: Retcode,
    pub duel_id: u32,
    pub verify_code: u32,
    pub brief: Option<GCGGameBriefData>,
}

/// As `on_created` with no request to answer: a `Match` or `Arena` duel of its brief's game.
pub fn on_match_formed(world: &mut World, uid: Uid, duel: MatchDuel) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return debug!("dropped the match duel {} for {uid}, gone", duel.duel_id);
    };

    if !duel.retcode.is_success() {
        return debug!("multi created no match duel for {uid}: {:?}", duel.retcode);
    }

    let arena = BusinessType::Arena.wire();
    let business = match duel.brief.as_ref().map(|brief| brief.business_type) {
        Some(wire) if wire == arena => BusinessType::Arena,
        _ => BusinessType::Match,
    };

    begin_pvp(world, player, uid, business, duel);
}

/// As `on_match_formed` for a `Pvp` invite duel.
///
/// A failed create drops the `Creating` link.
pub fn on_invite_formed(world: &mut World, uid: Uid, duel: MatchDuel) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return debug!("dropped the invite duel {} for {uid}, gone", duel.duel_id);
    };

    if !duel.retcode.is_success() {
        world.entity_mut(player).remove::<GcgDuelLink>();
        return debug!("multi created no invite duel for {uid}: {:?}", duel.retcode);
    }

    begin_pvp(world, player, uid, BusinessType::Pvp, duel);
}

/// A duel of the brief's game (else the default PvP game), then the duel table.
fn begin_pvp(world: &mut World, player: Entity, uid: Uid, business: BusinessType, duel: MatchDuel) {
    let briefed = duel.brief.as_ref().map_or(0, |brief| brief.game_id);
    let game_id = match briefed {
        0 => default_pvp_game(world),
        id => GameId(id),
    };

    let active = GcgActiveDuel {
        duel_id: duel.duel_id,
        verify_code: duel.verify_code,
        business,
        game_id,
        custom_params: Vec::new(),
    };

    begin_duel(world, player, uid, active, duel.brief);

    let enter = EnterDungeon {
        uid,
        dungeon_id: DUEL_DUNGEON,
        point_id: PointId(0),
    };

    request(world, enter);
}

/// `CONST_VALUE_GCG_DEFAULT_PVP_GAME_ID`, 0 when the pack lacks it.
pub(crate) fn default_pvp_game(world: &World) -> GameId {
    let data = world.resource::<GameData>().0.clone();
    let game_id = data.item().const_values.u32(DEFAULT_PVP_GAME);

    GameId(game_id.unwrap_or_default())
}

pub fn on_init_finish(
    world: &mut World,
    ctx: &HandlerCtx,
    _: GCGInitFinishReq,
) -> GCGInitFinishRsp {
    GCGInitFinishRsp {
        retcode: forward_init(world, ctx).0,
        ..GCGInitFinishRsp::default()
    }
}

/// The 7.2 ready: its client sends `GCGInitFinishReq` only once the duel has left `START`.
pub fn on_prepare(world: &mut World, ctx: &HandlerCtx, _: GCGDuelPrepareReq) -> GCGDuelPrepareRsp {
    GCGDuelPrepareRsp {
        retcode: forward_init(world, ctx).0,
        ..GCGDuelPrepareRsp::default()
    }
}

/// Multi starts the duel on the first init and ignores the rest.
fn forward_init(world: &mut World, ctx: &HandlerCtx) -> Retcode {
    let Some(active) = world.get::<GcgActiveDuel>(ctx.player).cloned() else {
        return Retcode::GCG_GAME_NOT_RUNNING;
    };

    if let Some(mut link) = world.get_mut::<GcgDuelLink>(ctx.player) {
        link.state = LinkState::Running;
    }

    let init = ForwardDuelInit {
        uid: ctx.uid,
        duel_id: active.duel_id,
        verify_code: active.verify_code,
    };

    request(world, init);

    Retcode::SUCC
}

/// `FAIL` when there is nothing to ask, else multi answers.
pub fn on_ask(world: &mut World, ctx: &HandlerCtx, _: GCGAskDuelReq) {
    let Some(active) = world.get::<GcgActiveDuel>(ctx.player).cloned() else {
        debug!("{} asked for a duel outside one", ctx.uid);
        let rsp = GCGAskDuelRsp {
            retcode: Retcode::FAIL.0,
            ..GCGAskDuelRsp::default()
        };
        world.resource_mut::<Outbox>().respond(ctx, rsp);

        return;
    };

    let mut entity = world.entity_mut(ctx.player);
    let link = entity.entry::<GcgDuelLink>();
    let mut link = link.or_insert_with(|| GcgDuelLink::new(LinkState::Running, None));
    link.get_mut().pending_ask.push_back(*ctx);
    let ask = AskDuel {
        uid: ctx.uid,
        duel_id: active.duel_id,
        verify_code: active.verify_code,
    };

    request(world, ask);
}

/// Multi's `GCGAskDuelRsp` answers the oldest queued ask.
pub fn on_ask_reply(world: &mut World, uid: Uid, packet: Packet) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    let asked = world
        .get_mut::<GcgDuelLink>(player)
        .and_then(|mut link| link.pending_ask.pop_front());

    match asked {
        Some(ctx) => world.resource_mut::<Outbox>().respond_packet(&ctx, packet),
        None => debug!("dropped an ask reply for {uid}, nothing asked"),
    }
}

/// A back forwards, a decline gives the duel up and forgets it.
pub fn on_back(world: &mut World, ctx: &HandlerCtx, req: GCGBackToDuelReq) {
    let Some(active) = world.get::<GcgActiveDuel>(ctx.player).cloned() else {
        debug!("{} asked to go back to no duel", ctx.uid);
        let rsp = GCGBackToDuelRsp {
            retcode: Retcode::GCG_BACK_DUEL_NO_GAME.0,
            ..GCGBackToDuelRsp::default()
        };
        world.resource_mut::<Outbox>().respond(ctx, rsp);

        return;
    };

    if !req.is_back {
        let give_up = GiveUpDuel {
            uid: ctx.uid,
            duel_id: active.duel_id,
            verify_code: active.verify_code,
        };

        request(world, give_up);
        world
            .entity_mut(ctx.player)
            .remove::<(GcgActiveDuel, GcgDuelLink)>();
        world
            .resource_mut::<Outbox>()
            .respond(ctx, GCGBackToDuelRsp::default());

        return;
    }

    let back = BackToDuel {
        ctx: *ctx,
        duel_id: active.duel_id,
        verify_code: active.verify_code,
    };

    request(world, back);
}

/// A duel multi no longer holds is forgotten.
///
/// Otherwise the player returns to the table.
pub fn on_back_reply(world: &mut World, uid: Uid, retcode: Retcode) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };

    if retcode == Retcode::GCG_BACK_DUEL_NO_GAME {
        world
            .entity_mut(player)
            .remove::<(GcgActiveDuel, GcgDuelLink)>();
        return;
    }

    if !retcode.is_success() {
        return;
    }

    let link = GcgDuelLink::new(LinkState::Running, None);
    world.entity_mut(player).insert(link);
    let enter = EnterDungeon {
        uid,
        dungeon_id: DUEL_DUNGEON,
        point_id: PointId(0),
    };

    request(world, enter);
}

/// `GCGOperationReq`: queued for its answer and forwarded.
///
/// Outside a duel it is dropped.
pub(crate) fn on_operation(world: &mut World, ctx: &HandlerCtx, req: GCGOperationReq) {
    let Some(active) = world.get::<GcgActiveDuel>(ctx.player).cloned() else {
        debug!("{} sent an operation outside a duel", ctx.uid);
        return;
    };

    let Some(mut link) = world.get_mut::<GcgDuelLink>(ctx.player) else {
        debug!(
            "{} sent an operation before re-joining duel {}",
            ctx.uid, active.duel_id
        );
        return;
    };

    link.state = LinkState::Running;
    link.pending_ops.push_back((req.op_seq, *ctx));
    let forward = ForwardDuelOperation {
        uid: ctx.uid,
        duel_id: active.duel_id,
        verify_code: active.verify_code,
        request: req,
    };

    request(world, forward);
}

/// Multi's answer to one operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpAnswer {
    pub op_seq: u32,
    pub retcode: Retcode,
}

/// Packets go out in arrival order, then the answer replies to its request.
pub fn on_push(world: &mut World, uid: Uid, packets: Vec<Packet>, answer: Option<OpAnswer>) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        debug!("dropped {} duel packets for {uid}, gone", packets.len());
        return;
    };

    for packet in packets {
        world
            .resource_mut::<Outbox>()
            .send_packet(Recipient::Player(uid), packet);
    }

    let Some(answer) = answer else { return };
    let mut link = world.get_mut::<GcgDuelLink>(player);
    let asked = link.as_mut().and_then(|link| link.take_op(answer.op_seq));
    let Some(ctx) = asked else {
        return debug!("dropped an answer to unknown op {} of {uid}", answer.op_seq);
    };

    // The 7.2 client stalls until this clears its pending op, else resyncs 15 s later.
    let rsp = GCGOperationRsp {
        retcode: answer.retcode.0,
        op_seq: answer.op_seq,
        ..GCGOperationRsp::default()
    };

    world.resource_mut::<Outbox>().respond(&ctx, rsp);
}

/// Every settle rewards.
///
/// Only the one matching the active duel notifies and ends it.
pub fn apply_settle(world: &mut World, uid: Uid, settle: &Settle) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        debug!("dropped the duel {} settle for {uid}, gone", settle.duel_id);
        return;
    };

    let active = world.get::<GcgActiveDuel>(player);
    let ends_active = active.is_some_and(|duel| settles(duel, settle));
    if !ends_active {
        debug!(
            "{uid} settles duel {} without a notify, active is {:?}",
            settle.duel_id,
            active.map(|duel| duel.duel_id)
        );
    }

    let data = world.resource::<GameData>().0.clone();
    let business = BusinessType::from_wire(settle.business_type);
    let (result, week_finish) = record_settle(world, player, settle, business, &data);

    let detail = settle_business(world, player, settle, business, ends_active);
    if business == Some(BusinessType::TavernChallenge) {
        record_tavern_result(world, player, uid, settle.is_win);
    }

    let rewarded = grant_challenge_rewards(world, player, uid, settle, &result, &data);
    grant_proficiency(world, player, uid, &result, &data);
    if week_finish.is_some() {
        watchers::report_week_finished(world, player);
    }

    if week_finish == Some(WeekFinish::ThisWeek) {
        week::send_info(world, player, uid, false);
    }

    if ends_active {
        end_duel(world, player, uid, settle, &result, &rewarded, detail);
        if business == Some(BusinessType::Arena) {
            arena::refresh(world, player);
        }
    }

    if settle.is_win {
        tavern::on_win(world, player, uid, settle.game_id);
        unlock::on_win(world, player, uid, settle.game_id);
    }

    watchers::report_settle(world, player, settle);
}

/// Remembers the tavern challenge's result and reports it to the tavern.
fn record_tavern_result(world: &mut World, player: Entity, uid: Uid, won: bool) {
    let mut entity = world.entity_mut(player);
    let mut tavern = entity.entry::<GcgTavern>().or_default().into_mut();
    tavern.last_duel_won = won;
    tavern::on_settle(world, player, uid, won);
}

/// Pays the settle's proficiency within the pack's limit.
fn grant_proficiency(
    world: &mut World,
    player: Entity,
    uid: Uid,
    result: &SettleResult,
    data: &ResourcePack,
) {
    let limit = data
        .item()
        .const_values
        .u32(PROFICIENCY_LIMIT)
        .unwrap_or(u32::MAX);
    gain_proficiency(world, player, uid, &result.proficiency, limit);
}

/// Counts the settle into the player's challenges and guide progress.
fn record_settle(
    world: &mut World,
    player: Entity,
    settle: &Settle,
    business: Option<BusinessType>,
    data: &ResourcePack,
) -> (SettleResult, Option<WeekFinish>) {
    let mut ch = world
        .get::<GcgChallenges>(player)
        .cloned()
        .unwrap_or_default();
    let (result, week_finish) = settle_challenges(world, player, &mut ch, settle, data.gcg());
    if business == Some(BusinessType::GuideGroup) {
        let progress = &mut ch.guide_progress;
        guide::on_settle(progress, data.gcg(), settle.game_id, settle.is_win);
    }

    world.entity_mut(player).insert(ch);

    (result, week_finish)
}

fn settle_business(
    world: &mut World,
    player: Entity,
    settle: &Settle,
    business: Option<BusinessType>,
    ends_active: bool,
) -> Option<SettleDetail> {
    match business {
        Some(BusinessType::Arena) if ends_active => {
            arena::on_settle(world, player, settle.is_win).map(SettleDetail::ArenaSettle)
        }
        Some(BusinessType::PveActivity) if ends_active => {
            pve::on_settle(world, player, settle).map(SettleDetail::PveActivitySettle)
        }
        Some(BusinessType::PveInfinite) if ends_active => {
            pve::on_infinite_settle(world, player, settle)
                .map(SettleDetail::PveInfiniteActivitySettle)
        }
        Some(BusinessType::PvePuzzle) if ends_active => {
            pve::on_puzzle_settle(world, player, settle);
            None
        }
        _ => None,
    }
}

/// Pays the challenge rewards within the limit and tells the client which finished.
fn grant_challenge_rewards(
    world: &mut World,
    player: Entity,
    uid: Uid,
    settle: &Settle,
    result: &SettleResult,
    data: &ResourcePack,
) -> Vec<ItemCount> {
    let limit = challenge::reward_limit(data.gcg(), settle.game_id);
    let mut rewarded = Vec::new();
    for reward_id in &result.rewards {
        match reward::items(data, *reward_id) {
            Ok(items) if check_and_record_reward(world, player, *reward_id, limit) => {
                rewarded.extend(items);
            }
            Ok(_) => debug!("challenge reward {reward_id:?} refused by its output counts"),
            Err(error) => debug!("challenge reward {reward_id:?} skipped: {error}"),
        }
    }

    let reason = ActionReason::limited(ActionReasonType::GCG_CHALLENGE_FINISH, limit);
    grant(world, player, &rewarded, reason);
    if let Some(notify) = challenge_finish_notify(settle.game_id, &result.newly_finished) {
        send(world, Recipient::Player(uid), notify);
    }

    rewarded
}

/// A week duel settles through its guest, others by level.
fn settle_challenges(
    world: &mut World,
    player: Entity,
    ch: &mut GcgChallenges,
    settle: &Settle,
    tables: &GcgTables,
) -> (SettleResult, Option<WeekFinish>) {
    if BusinessType::from_wire(settle.business_type) != Some(BusinessType::WeekChallenge) {
        return (challenge::settle(ch, settle, tables), None);
    }

    let now = world.resource::<WallClock>().now();
    let before = world
        .get::<GcgTavern>(player)
        .map(|tavern| tavern.week.clone())
        .unwrap_or_default();
    let mut week = before.clone();
    let settled = week::settle(&mut week, ch, settle, tables, now);
    if week != before {
        let mut entity = world.entity_mut(player);
        entity.entry::<GcgTavern>().or_default().into_mut().week = week;
    }

    (settled.result, settled.finished)
}

/// The challenges whose reward exceeds the bag, checked at the start.
fn forbidden_challenges(
    world: &World,
    player: Entity,
    ch: &GcgChallenges,
    level: GameId,
) -> Vec<ChallengeId> {
    let data = world.resource::<GameData>().0.clone();
    let mut forbidden = Vec::new();
    for (challenge, reward_id) in challenge::unfinished_challenges(ch, level, data.gcg()) {
        let Ok(items) = reward::items(&data, reward_id) else {
            continue;
        };

        let fits = loose_exceeded(world, player, &items).is_ok_and(|exceeded| exceeded.is_empty());
        if !fits {
            forbidden.push(challenge);
        }
    }

    forbidden
}

/// The active duel ends and the client is told.
fn end_duel(
    world: &mut World,
    player: Entity,
    uid: Uid,
    settle: &Settle,
    result: &SettleResult,
    rewarded: &[ItemCount],
    detail: Option<SettleDetail>,
) {
    world
        .entity_mut(player)
        .remove::<(GcgActiveDuel, GcgDuelLink)>();

    let notify = GCGSettleNotify {
        forbid_finish_challenge_list: settle
            .forbid_finish_challenges
            .iter()
            .map(|id| id.0)
            .collect(),
        finished_challenge_id_list: result.newly_finished.iter().map(|id| id.0).collect(),
        reward_item_list: rewarded
            .iter()
            .map(|line| ItemParam {
                item_id: line.item.0,
                count: line.count,
                ..ItemParam::default()
            })
            .collect(),
        reason: GCGEndReason(i32::try_from(settle.end_reason).unwrap_or_default()),
        game_id: settle.game_id.0,
        business_type: open_shen_proto::game::GCGGameBusinessType(
            i32::try_from(settle.business_type).unwrap_or_default(),
        ),
        is_win: settle.is_win,
        win_controller_id: settle.winner_controller,
        detail,
        ..GCGSettleNotify::default()
    };
    send(world, Recipient::Player(uid), notify);
}

/// The challenges this settle finished, nothing when none did.
fn challenge_finish_notify(
    level: GameId,
    finished: &[ChallengeId],
) -> Option<GCGLevelChallengeFinishNotify> {
    if finished.is_empty() {
        return None;
    }
    Some(GCGLevelChallengeFinishNotify {
        finished_challenge_id_list: finished.iter().map(|id| id.0).collect(),
        level_id: level.0,
        ..GCGLevelChallengeFinishNotify::default()
    })
}

fn settles(active: &GcgActiveDuel, settle: &Settle) -> bool {
    active.duel_id == settle.duel_id
        && active.verify_code == settle.verify_code
        && BusinessType::from_wire(settle.business_type) == Some(active.business)
}

fn gain_proficiency(world: &mut World, player: Entity, uid: Uid, cards: &[GcgCardId], limit: u32) {
    let Some(mut sys) = world.get_mut::<GcgDeckSystem>(player) else {
        return;
    };

    let mut gained = Vec::new();
    for card in cards.iter().collect::<BTreeSet<_>>() {
        let Some(owned) = sys.cards.get_mut(card) else {
            continue;
        };

        if owned.proficiency < limit {
            owned.proficiency += 1;
            gained.push((card.0, owned.proficiency));
        }
    }

    if !gained.is_empty() {
        watchers::report_proficiency(world, player);
    }

    for (card_id, proficiency) in gained {
        let notify = GCGDSCardProficiencyNotify {
            card_id,
            proficiency,
            ..GCGDSCardProficiencyNotify::default()
        };
        send(world, Recipient::Player(uid), notify);
    }
}

/// The seam knows whether the player sits at the duel table.
pub fn on_settle_option(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GCGSettleOptionReq,
    at_duel_table: bool,
) -> GCGSettleOptionRsp {
    let retcode = settle_option(world, ctx, req.option, at_duel_table);

    GCGSettleOptionRsp {
        retcode: retcode.0,
        option: req.option,
        ..GCGSettleOptionRsp::default()
    }
}

fn settle_option(
    world: &mut World,
    ctx: &HandlerCtx,
    option: GCGSettleOption,
    at_duel_table: bool,
) -> Retcode {
    if world.entity(ctx.player).contains::<GcgActiveDuel>() {
        return Retcode::GCG_SETTLE_STILL_IN_DUEL;
    }

    if !at_duel_table {
        return Retcode::GCG_SETTLE_NOT_IN_DUNGEON;
    }

    match option {
        GCGSettleOption::OPT_EXIT => {
            request(world, LeaveDungeon { uid: ctx.uid });
            Retcode::SUCC
        }
        GCGSettleOption::OPT_RESTART => restart_level(world, ctx),
        GCGSettleOption::OPT_CONTINUE => continue_level(world, ctx),
        _ => Retcode::GCG_UNSUPPORT_SETTLE_OPTION,
    }
}

/// The last level started plays again, answering no start request.
fn restart_level(world: &mut World, ctx: &HandlerCtx) -> Retcode {
    let Some(level) = world.get::<GcgPreLevel>(ctx.player).copied() else {
        debug!("{} restarts with no level started", ctx.uid);
        return Retcode::FAIL;
    };

    // A relog drops the invite, and a tavern level starts only against the invited character.
    let mut player = world.entity_mut(ctx.player);
    if level.level_type == GCGLevelType::CHARACTER && !player.contains::<GcgTavernInvite>() {
        player.insert(GcgTavernInvite {
            character_id: level.config_id,
            level_id: level.level_id,
            owner_in_duel: true,
            ..GcgTavernInvite::default()
        });
    }

    match create_level(world, ctx, level, None) {
        Ok(()) => Retcode::SUCC,
        Err(error) => {
            debug!(
                "{} cannot restart level {}: {error}",
                ctx.uid, level.level_id.0
            );
            error.retcode()
        }
    }
}

/// Only a guide group moves on, to its quest's current level.
fn continue_level(world: &mut World, ctx: &HandlerCtx) -> Retcode {
    let level = world.get::<GcgPreLevel>(ctx.player).copied();
    let Some(level) = level.filter(|level| level.level_type == GCGLevelType::GUIDE_GROUP) else {
        return Retcode::GCG_UNSUPPORT_SETTLE_OPTION;
    };

    let next = GcgPreLevel { level_id: GameId(0), ..level };
    match create_level(world, ctx, next, None) {
        Ok(()) => Retcode::SUCC,
        Err(error) => {
            debug!(
                "{} cannot continue guide group quest {}: {error}",
                ctx.uid, level.config_id
            );
            error.retcode()
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use open_shen_proto::game::{
        ActivityInfo, ActivityInfoNotify, GCGPVEActivitySettle, GCGPveInfiniteActivitySettle,
    };
    use open_shen_resources::{
        GcgGameRewardRow, GcgGameRow, GcgLevelCond, GcgQuestLevelRow, GcgSceneConstNpcRow,
        GcgWorldLevelRow, NewActivityType, QuestContent, Table, TypeName,
    };

    use open_shen_ecs::persist::WorldRole;
    use open_shen_types::{ClientSeq, ItemId};

    use super::*;
    use crate::activity::pve::GcgPveHooks;
    use crate::deck::tests::{limits, owner, tables};
    use crate::model::{Deck, DeckSlot, GcgPve, WeekGuest};
    use crate::testing::{
        GUIDE_GROUP, Harness, INFINITE_SCHEDULE, INFINITE_STAGE, PUZZLE_SCHEDULE, PUZZLE_STAGE,
        PVE_CHALLENGE, PVE_SCHEDULE, UID,
    };

    #[test]
    fn a_reward_refusal_adds_up_the_sets_and_answers_with_the_last_code() {
        let exceeded = |items: &[u32], stores: &[u32]| Exceeded {
            items: items.iter().map(|&id| ItemId(id)).collect(),
            stores: stores.iter().copied().collect(),
        };

        let mut refusal = RewardRefusal::default();

        refusal.add(Retcode::ITEM_EXCEED_LIMIT, exceeded(&[101], &[2]));
        refusal.add(Retcode::FAIL, Exceeded::default());
        refusal.add(Retcode::ITEM_EXCEED_LIMIT, exceeded(&[102, 101], &[1]));

        let expected = RewardRefusal {
            retcode: Retcode::ITEM_EXCEED_LIMIT,
            exceeded: exceeded(&[101, 102], &[1, 2]),
        };

        assert_eq!(refusal, expected);
    }

    const BOSS: u32 = 7;
    const QUEST: u32 = 7066507;
    const UNLISTED_LEVEL: u32 = 4;

    /// Games 1, 2 and `UNLISTED_LEVEL`, world challenges 10 to 30 on levels 1 to 3.
    ///
    /// Level 2 needs card level 3.
    /// Quest `QUEST` plays it.
    fn start_tables() -> GcgTables {
        let game = |id| GcgGameRow { id, ..GcgGameRow::default() };
        let world = |id, level_id| GcgWorldLevelRow { id, level_id, ..GcgWorldLevelRow::default() };
        let open = GcgGameRewardRow { level_id: 1, ..GcgGameRewardRow::default() };
        let gated = GcgGameRewardRow {
            level_id: 2,
            cond_list: vec![GcgLevelCond {
                cond_type: "GCG_LEVEL".into(),
                param_list: vec![3, 0],
            }],
            ..GcgGameRewardRow::default()
        };

        let worlds = vec![world(10, 1), world(20, 2), world(30, 3)];
        let quest = GcgQuestLevelRow { level_id: 2, quest_id: QUEST };

        GcgTables {
            games: Table::from_rows("games", vec![game(1), game(2), game(UNLISTED_LEVEL)]).unwrap(),
            quest_levels: Table::from_rows("quests", vec![quest]).unwrap(),
            game_rewards: Table::from_rows("rewards", vec![open, gated]).unwrap(),
            world_levels: Table::from_rows("worlds", worlds).unwrap(),
            ..tables()
        }
    }

    fn all_open(_: OpenStateId) -> bool {
        true
    }

    fn never(_: QuestId) -> bool {
        false
    }

    /// A sub quest finishing on one step per `(kind, first param)`.
    fn quest_on(steps: &[(QuestContentType, i64)]) -> SubQuestRow {
        let content = |&(kind, param): &(QuestContentType, i64)| QuestContent {
            kind: TypeName::Known(kind),
            params: vec![param, 1],
            ..QuestContent::default()
        };

        SubQuestRow {
            finish_cond: steps.iter().map(content).collect(),
            ..SubQuestRow::default()
        }
    }

    /// Every world challenge, and boss `BOSS` with level 1.
    fn unlocked() -> GcgChallenges {
        GcgChallenges {
            world_unlocked: BTreeSet::from([10, 20, 30]),
            boss_unlocked: [(BOSS, BTreeSet::from([GameId(1)]))].into(),
            ..GcgChallenges::default()
        }
    }

    pub(crate) fn valid_deck_owner() -> GcgDeckSystem {
        let mut sys = owner();
        let ids = |list: &[u32]| list.iter().copied().map(GcgCardId).collect();
        let deck = Deck {
            characters: ids(&[1, 2]),
            cards: ids(&[101, 102, 103, 104]),
            ..Deck::default()
        };

        sys.decks.insert(DeckSlot(1), deck);
        sys.current = Some(DeckSlot(1));

        sys
    }

    #[test]
    fn a_week_start_carries_its_guests_params_and_skips_the_level_conds() {
        let progress = GcgProgress { level: 1, ..GcgProgress::default() };
        let challenges = GcgChallenges::default();
        let mut guest = WeekGuest::new(7);
        guest.level_id = GameId(2);
        guest.unlocked = true;
        let week = WeekState {
            refreshed_at: open_shen_types::UnixMillis(5_000),
            guests: vec![guest],
            ..WeekState::default()
        };

        let sys = valid_deck_owner();
        let view = StartView {
            sys: &sys,
            progress: &progress,
            challenges: &challenges,
            is_open: &all_open,
            creating_duel: false,
            invite: None,
            quest_running: &never,
            quest: None,
            week: &week,
            scene: &TavernScene::default(),
        };

        let plan = |config_id| {
            let week_type = GCGLevelType::WEEK;
            plan_start(
                &view,
                week_type,
                GameId(2),
                config_id,
                &start_tables(),
                &limits(),
            )
        };

        let started = plan(7).unwrap();

        assert_eq!(started.business, BusinessType::WeekChallenge);
        assert_eq!(started.custom_params, [7, 5, 0]);
        assert_eq!(plan(8), Err(StartError::UnknownWeekGuest(8)));
    }

    #[test]
    fn a_const_start_plays_a_seated_regulars_level_with_its_id_as_param() {
        let progress = GcgProgress { level: 1, ..GcgProgress::default() };
        let challenges = GcgChallenges::default();
        let sys = valid_deck_owner();
        let scene = TavernScene {
            distribution_id: 1,
            regulars: [(3, 101), (4, 102)].into(),
        };

        let view = StartView {
            sys: &sys,
            progress: &progress,
            challenges: &challenges,
            is_open: &all_open,
            creating_duel: false,
            invite: None,
            quest_running: &never,
            quest: None,
            week: &WeekState::default(),
            scene: &scene,
        };

        let regular =
            |id, level_id| GcgSceneConstNpcRow { id, level_id, ..GcgSceneConstNpcRow::default() };
        let tables = GcgTables {
            scene_const_npcs: Table::from_rows("regulars", vec![regular(3, 1), regular(4, 2)])
                .unwrap(),
            ..start_tables()
        };

        let plan = |config_id, level| {
            let const_type = GCGLevelType::CONST;
            plan_start(
                &view,
                const_type,
                GameId(level),
                config_id,
                &tables,
                &limits(),
            )
        };

        let started = plan(3, 1).unwrap();

        assert_eq!(started.business, BusinessType::ConstChallenge);
        assert_eq!(started.custom_params, [3]);
        assert_eq!(plan(4, 2), Err(StartError::ConstLocked(GameId(2))));
        assert_eq!(plan(5, 1), Err(StartError::RegularNotSeated(5)));
    }

    #[test]
    fn check_start_refuses_a_locked_level_and_an_invalid_deck() {
        let progress = GcgProgress { level: 1, ..GcgProgress::default() };
        let challenges = unlocked();
        let plan = |sys: &GcgDeckSystem, kind, level| {
            let view = StartView {
                sys,
                progress: &progress,
                challenges: &challenges,
                is_open: &all_open,
                creating_duel: false,
                invite: None,
                quest_running: &never,
                quest: None,
                week: &WeekState::default(),
                scene: &TavernScene::default(),
            };
            plan_start(&view, kind, GameId(level), 0, &start_tables(), &limits())
        };

        let world = GCGLevelType::WORLD;

        assert_eq!(plan(&owner(), world, 2), Err(StartError::Locked(GameId(2))));
        assert_eq!(plan(&owner(), world, 1), Err(StartError::NoValidDeck));
        let unknown = Err(StartError::UnknownLevel(GameId(3)));
        assert_eq!(plan(&owner(), GCGLevelType::BREAK, 3), unknown);
        let started = plan(&valid_deck_owner(), world, 1).unwrap();
        assert_eq!(started.business, BusinessType::WorldChallenge);
        assert_eq!(started.dungeon_id, DUEL_DUNGEON);
    }

    #[test]
    fn a_world_level_starts_only_with_its_state_open_and_its_world_challenge_unlocked() {
        let progress = GcgProgress::default();
        let plan = |challenges: &GcgChallenges, is_open: &dyn Fn(OpenStateId) -> bool, level| {
            let view = StartView {
                sys: &owner(),
                progress: &progress,
                challenges,
                is_open,
                creating_duel: false,
                invite: None,
                quest_running: &never,
                quest: None,
                week: &WeekState::default(),
                scene: &TavernScene::default(),
            };
            let world = GCGLevelType::WORLD;

            plan_start(&view, world, GameId(level), 0, &start_tables(), &limits())
        };

        let closed = |_: OpenStateId| false;
        let not_open = Err(StartError::NotOpen(unlock::WORLD_CHALLENGE_OPEN_STATE));

        assert_eq!(plan(&unlocked(), &closed, 1), not_open);
        let none = GcgChallenges::default();
        assert_eq!(
            plan(&none, &all_open, 1),
            Err(StartError::Locked(GameId(1)))
        );
        assert_eq!(
            plan(&unlocked(), &all_open, 3),
            Err(StartError::Locked(GameId(3)))
        );
        assert_eq!(
            plan(&unlocked(), &all_open, 1),
            Err(StartError::NoValidDeck)
        );
        let closed_state = StartError::NotOpen(unlock::WORLD_CHALLENGE_OPEN_STATE);
        assert_eq!(closed_state.retcode(), Retcode::OPEN_STATE_NOT_OPEN);
    }

    #[test]
    fn a_boss_level_starts_only_with_its_state_open_and_the_level_in_its_bosss_set() {
        let progress = GcgProgress::default();
        let challenges = unlocked();
        let plan = |is_open: &dyn Fn(OpenStateId) -> bool, config_id, level| {
            let view = StartView {
                sys: &owner(),
                progress: &progress,
                challenges: &challenges,
                is_open,
                creating_duel: false,
                invite: None,
                quest_running: &never,
                quest: None,
                week: &WeekState::default(),
                scene: &TavernScene::default(),
            };
            let boss = GCGLevelType::BOSS;

            plan_start(
                &view,
                boss,
                GameId(level),
                config_id,
                &start_tables(),
                &limits(),
            )
        };

        let closed = |_: OpenStateId| false;
        let not_open = Err(StartError::NotOpen(unlock::BOSS_CHALLENGE_OPEN_STATE));

        assert_eq!(plan(&closed, BOSS, 1), not_open);
        assert_eq!(
            plan(&all_open, BOSS, 2),
            Err(StartError::BossLocked(GameId(2)))
        );
        let other_boss = Err(StartError::BossLocked(GameId(1)));
        assert_eq!(plan(&all_open, BOSS + 1, 1), other_boss);
        assert_eq!(plan(&all_open, BOSS, 1), Err(StartError::NoValidDeck));
        let locked = StartError::BossLocked(GameId(2)).retcode();
        assert_eq!(locked, Retcode::GCG_BOSS_LEVEL_LOCKED);
    }

    #[test]
    fn an_arena_or_activity_duel_answers_feature_closed() {
        let view = StartView {
            sys: &owner(),
            progress: &GcgProgress::default(),
            challenges: &GcgChallenges::default(),
            is_open: &all_open,
            creating_duel: true,
            invite: None,
            quest_running: &never,
            quest: None,
            week: &WeekState::default(),
            scene: &TavernScene::default(),
        };

        let pve = GCGLevelType::PVE;

        let refused = plan_start(&view, pve, GameId(1), 0, &start_tables(), &limits());

        assert_eq!(refused, Err(StartError::Closed));
        assert_eq!(StartError::Closed.retcode(), Retcode::FEATURE_CLOSED);
    }

    #[test]
    fn a_duel_of_no_level_type_answers_fail() {
        let view = StartView {
            sys: &owner(),
            progress: &GcgProgress::default(),
            challenges: &GcgChallenges::default(),
            is_open: &all_open,
            creating_duel: true,
            invite: None,
            quest_running: &never,
            quest: None,
            week: &WeekState::default(),
            scene: &TavernScene::default(),
        };

        let none = GCGLevelType::NONE;

        let refused = plan_start(&view, none, GameId(1), 0, &start_tables(), &limits());

        assert_eq!(refused, Err(StartError::UnknownLevelType(none)));
        assert_eq!(refused.unwrap_err().retcode(), Retcode::FAIL);
    }

    #[test]
    fn a_duel_while_another_is_still_being_created_is_refused() {
        let challenges = unlocked();
        let view = StartView {
            sys: &owner(),
            progress: &GcgProgress::default(),
            challenges: &challenges,
            is_open: &all_open,
            creating_duel: true,
            invite: None,
            quest_running: &never,
            quest: None,
            week: &WeekState::default(),
            scene: &TavernScene::default(),
        };

        let world = GCGLevelType::WORLD;

        let refused = plan_start(&view, world, GameId(1), 0, &start_tables(), &limits());

        assert_eq!(refused, Err(StartError::InDuel));
    }

    #[test]
    fn a_duel_kind_without_a_recovered_dungeon_loads_2162() {
        let sys = valid_deck_owner();
        let challenges = unlocked();
        let invite = GcgTavernInvite {
            character_id: BOSS,
            level_id: GameId(1),
            point_id: 0,
            ..GcgTavernInvite::default()
        };

        let view = StartView {
            sys: &sys,
            progress: &GcgProgress::default(),
            challenges: &challenges,
            is_open: &all_open,
            creating_duel: false,
            invite: Some(invite),
            quest_running: &|_| true,
            quest: None,
            week: &WeekState::default(),
            scene: &TavernScene::default(),
        };

        let kinds = [
            GCGLevelType::WORLD,
            GCGLevelType::CHARACTER,
            GCGLevelType::BOSS,
            GCGLevelType::QUEST,
        ];

        for kind in kinds {
            let tables = start_tables();
            let config = if kind == GCGLevelType::QUEST {
                QUEST
            } else {
                BOSS
            };
            let plan = plan_start(&view, kind, GameId(1), config, &tables, &limits()).unwrap();
            assert_eq!((plan.dungeon_id, plan.point_id), (DUEL_DUNGEON, PointId(0)));
        }
    }

    #[test]
    fn a_quest_start_plays_its_quest_level_only_while_the_quest_runs() {
        let (valid, invalid) = (valid_deck_owner(), owner());
        let challenges = unlocked();
        let progress = GcgProgress::default();
        let plan = |sys: &GcgDeckSystem, config_id, running: bool| {
            let quest_running = move |quest: QuestId| running && quest == QuestId(QUEST);
            let view = StartView {
                sys,
                progress: &progress,
                challenges: &challenges,
                is_open: &all_open,
                creating_duel: false,
                invite: None,
                quest_running: &quest_running,
                quest: None,
                week: &WeekState::default(),
                scene: &TavernScene::default(),
            };
            let quest = GCGLevelType::QUEST;

            plan_start(
                &view,
                quest,
                GameId(1),
                config_id,
                &start_tables(),
                &limits(),
            )
        };

        let unknown = plan(&valid, QUEST + 1, true);
        assert_eq!(unknown, Err(StartError::UnknownQuest(QUEST + 1)));
        assert_eq!(plan(&invalid, QUEST, false), Err(StartError::NoValidDeck));
        let idle = plan(&valid, QUEST, false);
        assert_eq!(idle, Err(StartError::QuestNotRunning(QUEST)));
        let started = plan(&valid, QUEST, true).unwrap();
        assert_eq!(started.business, BusinessType::Quest);
        assert_eq!(started.game_id, GameId(2));
        let retcodes = [
            StartError::UnknownQuest(QUEST).retcode(),
            StartError::QuestNotRunning(QUEST).retcode(),
        ];
        let expected = [
            Retcode::GCG_QUEST_ID_ERROR,
            Retcode::GCG_QUEST_NEED_UNFINISHED,
        ];
        assert_eq!(retcodes, expected);
    }

    #[test]
    fn a_quest_the_level_table_lacks_plays_the_one_unlisted_level_its_win_step_names() {
        let group = open_shen_resources::GcgGameGroupRow { id: 4, level_list: vec![5] };
        let tables = GcgTables {
            game_groups: Table::from_rows("groups", vec![group]).unwrap(),
            ..start_tables()
        };

        let win = QuestContentType::GcgLevelWin;
        let talk = QuestContentType::CompleteTalk;
        let free = i64::from(UNLISTED_LEVEL);
        let (unlisted, won) = (QUEST + 1, Some(GameId(UNLISTED_LEVEL)));
        let level =
            |quest_id, quest: Option<SubQuestRow>| quest_level(&tables, quest_id, quest.as_ref());
        let mut lost = quest_on(&[(win, free)]);
        lost.finish_cond[0].params[1] = 2;
        let mut won_and_lost = quest_on(&[(win, free), (win, 1)]);
        won_and_lost.finish_cond[1].params[1] = 2;

        assert_eq!(level(QUEST, None), Some(GameId(2)));
        assert_eq!(
            level(QUEST, Some(quest_on(&[(win, free)]))),
            Some(GameId(2))
        );
        assert_eq!(
            level(unlisted, Some(quest_on(&[(talk, 3), (win, free)]))),
            won
        );
        assert_eq!(
            level(unlisted, Some(quest_on(&[(win, free), (win, free)]))),
            won
        );
        assert_eq!(level(unlisted, Some(won_and_lost)), won);
        assert_eq!(
            level(unlisted, Some(quest_on(&[(win, 2)]))),
            Some(GameId(2))
        );
        assert_eq!(
            level(unlisted, Some(quest_on(&[(win, free), (win, 2)]))),
            None
        );
        assert_eq!(level(unlisted, Some(lost)), None);
        assert_eq!(level(unlisted, Some(quest_on(&[(win, 1)]))), None);
        assert_eq!(level(unlisted, Some(quest_on(&[(win, 5)]))), None);
        assert_eq!(level(unlisted, Some(quest_on(&[(talk, 1)]))), None);
        assert_eq!(level(unlisted, None), None);
    }

    #[test]
    fn a_quest_start_without_a_level_row_plays_its_win_step_s_level_while_the_quest_runs() {
        let sys = valid_deck_owner();
        let challenges = unlocked();
        let progress = GcgProgress::default();
        let win = QuestContentType::GcgLevelWin;
        let plan = |level: u32, running: bool| {
            let quest = quest_on(&[(win, i64::from(level))]);
            let quest_running = move |quest: QuestId| running && quest == QuestId(QUEST + 1);
            let view = StartView {
                sys: &sys,
                progress: &progress,
                challenges: &challenges,
                is_open: &all_open,
                creating_duel: false,
                invite: None,
                quest_running: &quest_running,
                quest: Some(&quest),
                week: &WeekState::default(),
                scene: &TavernScene::default(),
            };

            let level_type = GCGLevelType::QUEST;

            plan_start(
                &view,
                level_type,
                GameId(0),
                QUEST + 1,
                &start_tables(),
                &limits(),
            )
        };

        let started = plan(UNLISTED_LEVEL, true).unwrap();
        assert_eq!(started.business, BusinessType::Quest);
        assert_eq!(started.game_id, GameId(UNLISTED_LEVEL));
        let idle = plan(UNLISTED_LEVEL, false);
        assert_eq!(idle, Err(StartError::QuestNotRunning(QUEST + 1)));
        let world = plan(1, true);
        assert_eq!(world, Err(StartError::UnknownQuest(QUEST + 1)));
    }

    #[test]
    fn a_guide_start_plays_its_quest_s_current_level_while_the_quest_runs() {
        let sys = valid_deck_owner();
        let progress = GcgProgress::default();
        let group = open_shen_resources::GcgGameGroupRow { id: 4, level_list: vec![1, 2] };
        let tables = GcgTables {
            game_groups: Table::from_rows("groups", vec![group]).unwrap(),
            ..start_tables()
        };

        let guide_quest = quest_on(&[(QuestContentType::GcgGuideProgress, 4)]);
        let listed_by_level = quest_on(&[(QuestContentType::GcgLevelWin, 2)]);
        let unlisted = quest_on(&[(QuestContentType::GcgLevelWin, i64::from(UNLISTED_LEVEL))]);
        let plan = |place, quest, running: bool, level| {
            let challenges = GcgChallenges { guide_progress: [(4, place)].into(), ..unlocked() };
            let quest_running = move |quest: QuestId| running && quest == QuestId(QUEST);
            let view = StartView {
                sys: &sys,
                progress: &progress,
                challenges: &challenges,
                is_open: &all_open,
                creating_duel: false,
                invite: None,
                quest_running: &quest_running,
                quest,
                week: &WeekState::default(),
                scene: &TavernScene::default(),
            };

            let guide = GCGLevelType::GUIDE_GROUP;

            plan_start(&view, guide, GameId(level), QUEST, &tables, &limits())
        };

        let unknown = Err(StartError::UnknownQuest(QUEST));

        let started = plan(1, Some(&guide_quest), true, 0).unwrap();
        assert_eq!(started.business, BusinessType::GuideGroup);
        assert_eq!(started.game_id, GameId(2));
        let restarted = plan(1, Some(&guide_quest), true, 2).map(|plan| plan.game_id);
        assert_eq!(restarted, Ok(GameId(2)));
        assert_eq!(plan(1, Some(&guide_quest), true, 1), unknown);
        assert_eq!(plan(2, Some(&guide_quest), true, 0), unknown);
        assert_eq!(plan(0, None, true, 0), unknown);
        let by_level = plan(1, Some(&listed_by_level), true, 0).unwrap();
        assert_eq!(by_level.business, BusinessType::GuideGroup);
        assert_eq!(by_level.game_id, GameId(2));
        assert_eq!(plan(2, Some(&listed_by_level), true, 0), unknown);
        assert_eq!(plan(0, Some(&unlisted), true, 0), unknown);
        let idle = plan(1, Some(&guide_quest), false, 0);
        assert_eq!(idle, Err(StartError::QuestNotRunning(QUEST)));
    }

    #[test]
    fn a_character_start_needs_the_invite_of_its_character_and_level() {
        let sys = valid_deck_owner();
        let challenges = unlocked();
        let progress = GcgProgress::default();
        let plan = |invite: Option<(u32, u32)>, config_id, level| {
            let invite = invite.map(|(character_id, level)| GcgTavernInvite {
                character_id,
                level_id: GameId(level),
                point_id: 0,
                ..GcgTavernInvite::default()
            });
            let view = StartView {
                sys: &sys,
                progress: &progress,
                challenges: &challenges,
                is_open: &all_open,
                creating_duel: false,
                invite,
                quest_running: &never,
                quest: None,
                week: &WeekState::default(),
                scene: &TavernScene::default(),
            };
            let character = GCGLevelType::CHARACTER;

            plan_start(
                &view,
                character,
                GameId(level),
                config_id,
                &start_tables(),
                &limits(),
            )
        };

        let refused = Err(StartError::NotInvited);

        assert_eq!(plan(None, 4, 1), refused);
        assert_eq!(plan(Some((4, 1)), 5, 1), refused);
        assert_eq!(plan(Some((4, 1)), 4, 2), refused);
        let started = plan(Some((4, 1)), 4, 1).unwrap();
        assert_eq!(started.business, BusinessType::TavernChallenge);
        let gated = plan(Some((4, 2)), 4, 2).unwrap();
        assert_eq!(gated.game_id, GameId(2));
        let no_invite = StartError::NotInvited.retcode();
        assert_eq!(no_invite, Retcode::GCG_TC_NO_INVITE_DATA);
    }

    #[test]
    fn a_character_start_during_one_of_its_cond_quests_is_refused() {
        let sys = valid_deck_owner();
        let challenges = unlocked();
        let progress = GcgProgress::default();
        let row = GcgCharacterLevelRow {
            id: 4,
            cond_quest_list: vec![QuestId(QUEST)],
            ..GcgCharacterLevelRow::default()
        };

        let tables = GcgTables {
            character_levels: Table::from_rows("characters", vec![row]).unwrap(),
            ..start_tables()
        };

        let plan = |running: bool| {
            let quest_running = move |quest: QuestId| running && quest == QuestId(QUEST);
            let view = StartView {
                sys: &sys,
                progress: &progress,
                challenges: &challenges,
                is_open: &all_open,
                creating_duel: false,
                invite: Some(GcgTavernInvite {
                    character_id: 4,
                    level_id: GameId(1),
                    ..GcgTavernInvite::default()
                }),
                quest_running: &quest_running,
                quest: None,
                week: &WeekState::default(),
                scene: &TavernScene::default(),
            };
            let character = GCGLevelType::CHARACTER;

            plan_start(&view, character, GameId(1), 4, &tables, &limits())
        };

        assert_eq!(plan(true), Err(StartError::CondQuestRunning(4)));
        assert!(plan(false).is_ok());
        let busy = StartError::CondQuestRunning(4).retcode();
        assert_eq!(busy, Retcode::GCG_TC_COND_QUEST);
    }

    #[test]
    fn a_start_refused_for_a_running_cond_quest_dismisses_the_invited_character() {
        let mut harness = Harness::new();
        let ctx = harness.ctx(1);
        let invite = GcgTavernInvite { character_id: 4, ..GcgTavernInvite::default() };
        harness.world.entity_mut(harness.player).insert(invite);
        let invited = |harness: &Harness| {
            let invite = harness.world.get::<GcgTavernInvite>(harness.player);
            invite.is_some()
        };

        dismiss_if_busy(&mut harness.world, &ctx, &Err(StartError::InDuel));
        assert!(invited(&harness));
        dismiss_if_busy(
            &mut harness.world,
            &ctx,
            &Err(StartError::CondQuestRunning(4)),
        );

        assert!(!invited(&harness));
    }

    fn plan_of(business: BusinessType) -> DuelPlan {
        DuelPlan {
            business,
            game_id: GameId(1),
            deck: GcgDeck::default(),
            fixed_deck: false,
            custom_params: Vec::new(),
            dungeon_id: DUEL_DUNGEON,
            point_id: PointId(0),
            forbid_finish_challenges: Vec::new(),
            pve: None,
            opponent: None,
            ai_hp_bonus: 0,
            challenges: Vec::new(),
        }
    }

    #[test]
    fn any_other_duel_dismisses_the_invited_character_and_tells_the_tavern() {
        let mut harness = Harness::new();
        let player = harness.player;
        let invite = GcgTavernInvite {
            character_id: 4,
            level_id: GameId(1),
            point_id: 104,
            ..GcgTavernInvite::default()
        };

        let invited = |harness: &Harness| harness.world.get::<GcgTavernInvite>(player).copied();

        harness.world.entity_mut(player).insert(invite);
        on_created(
            &mut harness.world,
            UID,
            created(plan_of(BusinessType::TavernChallenge)),
        );
        harness.settle();
        assert_eq!(invited(&harness), Some(invite));
        assert!(harness.captured().infos.is_empty());
        harness.world.entity_mut(player).remove::<GcgActiveDuel>();
        on_created(
            &mut harness.world,
            UID,
            created(plan_of(BusinessType::WorldChallenge)),
        );
        harness.settle();

        assert_eq!(invited(&harness), None);
        let infos = harness.captured().infos.clone();
        assert_eq!(infos.len(), 1);
        assert_eq!(infos[0].notify.character_id, 0);
        assert_eq!(infos[0].notify.point_id, 0);
    }

    #[test]
    fn a_formed_match_duel_is_active_and_briefs_the_client() {
        let mut harness = Harness::new();
        let player = harness.player;
        let duel = MatchDuel {
            retcode: Retcode::SUCC,
            duel_id: 5,
            verify_code: 7,
            brief: Some(GCGGameBriefData::default()),
        };

        on_match_formed(&mut harness.world, UID, duel);

        let expected = GcgActiveDuel {
            business: BusinessType::Match,
            game_id: GameId(10),
            ..active(5)
        };

        assert_eq!(harness.world.get::<GcgActiveDuel>(player), Some(&expected));
        assert_eq!(link_state(&harness), Some(LinkState::Loading));
        let briefs = harness.sent_of::<GCGGameBriefDataNotify>();
        assert_eq!(briefs.len(), 1);
        assert!(briefs[0].is_new_game);
    }

    #[test]
    fn a_formed_festival_match_duel_is_active_on_the_game_its_brief_names() {
        let mut harness = Harness::new();
        let player = harness.player;
        let brief = GCGGameBriefData { game_id: 21, ..GCGGameBriefData::default() };
        let duel = MatchDuel {
            retcode: Retcode::SUCC,
            duel_id: 5,
            verify_code: 7,
            brief: Some(brief),
        };

        on_match_formed(&mut harness.world, UID, duel);

        let active = harness.world.get::<GcgActiveDuel>(player).unwrap();
        assert_eq!(active.game_id, GameId(21));
    }

    #[test]
    fn a_formed_arena_match_duel_is_active_as_an_arena_duel() {
        let mut harness = Harness::new();
        let brief = GCGGameBriefData {
            business_type: open_shen_proto::game::GCGGameBusinessType::ARENA,
            ..GCGGameBriefData::default()
        };

        let duel = MatchDuel {
            retcode: Retcode::SUCC,
            duel_id: 5,
            verify_code: 7,
            brief: Some(brief),
        };

        on_match_formed(&mut harness.world, UID, duel);

        let active = harness.world.get::<GcgActiveDuel>(harness.player).unwrap();
        assert_eq!(active.business, BusinessType::Arena);
    }

    #[test]
    fn a_match_duel_multi_failed_to_create_starts_nothing() {
        let mut harness = Harness::new();
        let duel = MatchDuel {
            retcode: Retcode::FAIL,
            duel_id: 0,
            verify_code: 0,
            brief: None,
        };

        on_match_formed(&mut harness.world, UID, duel);

        assert!(harness.world.get::<GcgActiveDuel>(harness.player).is_none());
        assert_eq!(link_state(&harness), None);
        assert!(harness.sent_of::<GCGGameBriefDataNotify>().is_empty());
    }

    #[test]
    fn an_invite_duel_is_active_as_pvp() {
        let mut harness = Harness::new();
        let player = harness.player;
        let creating = GcgDuelLink::new(LinkState::Creating, None);
        harness.world.entity_mut(player).insert(creating);
        let duel = MatchDuel {
            retcode: Retcode::SUCC,
            duel_id: 5,
            verify_code: 7,
            brief: Some(GCGGameBriefData::default()),
        };

        on_invite_formed(&mut harness.world, UID, duel);

        let expected = GcgActiveDuel {
            business: BusinessType::Pvp,
            game_id: GameId(10),
            ..active(5)
        };

        assert_eq!(harness.world.get::<GcgActiveDuel>(player), Some(&expected));
        assert_eq!(link_state(&harness), Some(LinkState::Loading));
        assert_eq!(harness.sent_of::<GCGGameBriefDataNotify>().len(), 1);
    }

    #[test]
    fn a_failed_invite_duel_drops_the_creating_link() {
        let mut harness = Harness::new();
        let player = harness.player;
        let creating = GcgDuelLink::new(LinkState::Creating, None);
        harness.world.entity_mut(player).insert(creating);
        let duel = MatchDuel {
            retcode: Retcode::GCG_ALREADY_IN_DUEL,
            duel_id: 0,
            verify_code: 0,
            brief: None,
        };

        on_invite_formed(&mut harness.world, UID, duel);

        assert!(harness.world.get::<GcgActiveDuel>(player).is_none());
        assert_eq!(link_state(&harness), None);
        assert!(harness.sent_of::<GCGGameBriefDataNotify>().is_empty());
    }

    #[test]
    fn a_running_duel_is_briefed_again_as_a_relog_on_a_scene_entry() {
        let mut harness = Harness::new();
        let player = harness.player;
        harness.world.entity_mut(player).insert(active(5));

        brief_running_duel(&mut harness.world, player);

        let briefs = harness.sent_of::<GCGGameBriefDataNotify>();
        assert_eq!(briefs.len(), 1);
        assert!(!briefs[0].is_new_game);
        let brief = briefs[0].gcg_brief_data.clone().unwrap();
        assert_eq!(brief.game_id, 1);
        assert_eq!(brief.business_type, BusinessType::WorldChallenge.wire());
    }

    #[test]
    fn a_tutorial_duel_is_given_up_on_a_scene_entry_instead_of_briefed() {
        let mut harness = Harness::new();
        let player = harness.player;
        let tutorial = GcgActiveDuel { business: BusinessType::GuideGroup, ..active(5) };
        harness.world.entity_mut(player).insert(tutorial);

        brief_running_duel(&mut harness.world, player);
        harness.settle();

        assert!(harness.sent_of::<GCGGameBriefDataNotify>().is_empty());
        assert!(harness.world.get::<GcgActiveDuel>(player).is_none());
        let give_ups = std::mem::take(&mut harness.captured().give_ups);
        let given_up: Vec<u32> = give_ups.iter().map(|give_up| give_up.duel_id).collect();
        assert_eq!(given_up, [5]);
    }

    #[test]
    fn no_duel_no_brief_on_a_scene_entry() {
        let mut harness = Harness::new();
        let player = harness.player;

        brief_running_duel(&mut harness.world, player);

        assert!(harness.sent_of::<GCGGameBriefDataNotify>().is_empty());
    }

    fn active(duel_id: u32) -> GcgActiveDuel {
        GcgActiveDuel {
            duel_id,
            verify_code: 7,
            business: BusinessType::WorldChallenge,
            game_id: GameId(1),
            custom_params: Vec::new(),
        }
    }

    #[test]
    fn only_the_settle_matching_the_active_duel_notifies_and_ends_it() {
        let mut harness = Harness::new();
        let player = harness.player;
        let link = GcgDuelLink::new(LinkState::Running, None);
        harness.world.entity_mut(player).insert((active(5), link));
        let business = u32::try_from(BusinessType::WorldChallenge.wire().0).unwrap();
        let current = Settle {
            duel_id: 5,
            verify_code: 7,
            business_type: business,
            game_id: GameId(1),
            is_win: true,
            ..Settle::default()
        };

        let stale = [
            Settle { duel_id: 4, ..current.clone() },
            Settle { verify_code: 8, ..current.clone() },
            Settle {
                business_type: u32::try_from(BusinessType::BossChallenge.wire().0).unwrap(),
                ..current.clone()
            },
        ];

        for settle in &stale {
            apply_settle(&mut harness.world, UID, settle);
        }

        assert!(harness.sent_of::<GCGSettleNotify>().is_empty());
        assert!(harness.world.get::<GcgChallenges>(player).is_some());
        assert_eq!(harness.world.get::<GcgActiveDuel>(player), Some(&active(5)));
        assert!(harness.world.get::<GcgDuelLink>(player).is_some());
        apply_settle(&mut harness.world, UID, &current);
        assert_eq!(harness.sent_of::<GCGSettleNotify>().len(), 1);
        assert!(harness.world.get::<GcgActiveDuel>(player).is_none());
        assert!(harness.world.get::<GcgDuelLink>(player).is_none());
    }

    #[test]
    fn an_unplayable_deck_reply_answers_the_start_with_its_retcode() {
        let mut harness = Harness::new();
        let player = harness.player;
        let req = GCGStartChallengeReq {
            level_type: GCGLevelType::WORLD,
            level_id: 1,
            config_id: 33,
            ..GCGStartChallengeReq::default()
        };

        let start = StartRequest::Challenge(req);
        let link = GcgDuelLink::new(LinkState::Creating, Some((harness.ctx(9), start)));
        harness.world.entity_mut(player).insert(link);
        let plan = DuelPlan {
            business: BusinessType::WorldChallenge,
            game_id: GameId(1),
            deck: GcgDeck::default(),
            fixed_deck: false,
            custom_params: Vec::new(),
            dungeon_id: DUEL_DUNGEON,
            point_id: PointId(0),
            forbid_finish_challenges: Vec::new(),
            pve: None,
            opponent: None,
            ai_hp_bonus: 0,
            challenges: Vec::new(),
        };

        let refused = Created {
            retcode: Retcode::GCG_CUR_DECK_INVALID,
            duel_id: 0,
            verify_code: 0,
            brief: None,
            plan,
        };

        on_created(&mut harness.world, UID, refused);

        let answered = harness.sent_of::<GCGStartChallengeRsp>();
        let echoed: Vec<_> = answered
            .iter()
            .map(|rsp| {
                (
                    Retcode(rsp.retcode),
                    rsp.level_type,
                    rsp.level_id,
                    rsp.config_id,
                )
            })
            .collect();

        let expected = (Retcode::GCG_CUR_DECK_INVALID, GCGLevelType::WORLD, 1, 33);
        assert_eq!(echoed, [expected]);
        assert!(harness.world.get::<GcgDuelLink>(player).is_none());
        assert!(harness.world.get::<GcgActiveDuel>(player).is_none());
    }

    #[test]
    fn pushed_packets_go_out_in_order_before_the_answer_replies_to_its_op() {
        let mut harness = Harness::new();
        let player = harness.player;
        let mut link = GcgDuelLink::new(LinkState::Running, None);
        link.pending_ops.push_back((3, harness.ctx(30)));
        link.pending_ops.push_back((4, harness.ctx(40)));
        harness.world.entity_mut(player).insert((active(5), link));
        let beat = |server_seq| {
            Packet::from(open_shen_proto::game::GCGHeartBeatNotify {
                server_seq,
                ..Default::default()
            })
        };

        let answer = OpAnswer { op_seq: 4, retcode: Retcode::SUCC };

        on_push(
            &mut harness.world,
            UID,
            vec![beat(1), beat(2)],
            Some(answer),
        );

        let sent: Vec<_> = harness
            .world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .map(|outbound| (outbound.client_seq, outbound.packet))
            .collect();
        let rsp = GCGOperationRsp { op_seq: 4, ..GCGOperationRsp::default() };
        let expected = [
            (None, beat(1)),
            (None, beat(2)),
            (Some(ClientSeq(40)), Packet::from(rsp)),
        ];
        assert_eq!(sent, expected);
        let link = harness.world.get::<GcgDuelLink>(player).unwrap();
        let left: Vec<u32> = link.pending_ops.iter().map(|(seq, _)| *seq).collect();
        assert_eq!(left, [3]);
    }

    #[test]
    fn a_started_duel_carries_the_profile_and_the_current_decks_cosmetics() {
        let mut harness = Harness::new();
        let player = harness.player;
        let mut sys = owner();
        let ids = |list: &[u32]| list.iter().copied().map(GcgCardId).collect();
        let deck = Deck {
            characters: ids(&[1, 2]),
            cards: ids(&[101, 102, 103, 104]),
            card_back: 7,
            ..Deck::default()
        };

        sys.decks.insert(DeckSlot(1), deck);
        sys.current = Some(DeckSlot(1));
        harness.world.entity_mut(player).insert(sys);
        unlock_world_one(&mut harness);
        harness.world.get_mut::<Profile>(player).unwrap().nickname = "Traveler".into();
        let req = GCGStartChallengeReq {
            level_type: GCGLevelType::WORLD,
            level_id: 1,
            config_id: 33,
            ..GCGStartChallengeReq::default()
        };

        let ctx = harness.ctx(9);
        on_start(&mut harness.world, &ctx, req.clone());
        harness.settle();

        let creates = std::mem::take(&mut harness.captured().creates);
        assert_eq!(creates.len(), 1);
        assert_eq!(creates[0].player.nickname, "Traveler");
        assert_eq!(creates[0].plan.deck.card_back, 7);
        let link = harness.world.get::<GcgDuelLink>(player).unwrap();
        let start = StartRequest::Challenge(req);
        assert_eq!(link.start.as_ref().map(|(_, start)| start), Some(&start));
    }

    #[test]
    fn starting_a_duel_while_one_is_active_gives_the_old_one_up_with_its_create() {
        let mut harness = Harness::new();
        let player = harness.player;
        with_valid_deck(&mut harness);
        let old_link = GcgDuelLink::new(LinkState::Running, None);
        harness
            .world
            .entity_mut(player)
            .insert((active(5), old_link));
        let req = GCGStartChallengeReq {
            level_type: GCGLevelType::WORLD,
            level_id: 1,
            config_id: 33,
            ..GCGStartChallengeReq::default()
        };

        let ctx = harness.ctx(9);
        on_start(&mut harness.world, &ctx, req);
        harness.settle();

        assert!(harness.captured().give_ups.is_empty());
        let creates = std::mem::take(&mut harness.captured().creates);
        let given_up: Vec<_> = creates
            .iter()
            .map(|create| create.give_up.as_ref().map(|give_up| give_up.duel_id))
            .collect();
        assert_eq!(given_up, [Some(5)]);
        assert!(harness.world.get::<GcgActiveDuel>(player).is_none());
        assert_eq!(link_state(&harness), Some(LinkState::Creating));
    }

    #[test]
    fn a_refused_start_keeps_the_active_duel() {
        let mut harness = Harness::new();
        let player = harness.player;
        harness.world.entity_mut(player).insert(active(5));
        let req = GCGStartChallengeReq {
            level_type: GCGLevelType::WORLD,
            level_id: 1,
            config_id: 33,
            ..GCGStartChallengeReq::default()
        };

        let ctx = harness.ctx(9);
        on_start(&mut harness.world, &ctx, req);
        harness.settle();

        assert!(harness.captured().give_ups.is_empty());
        assert!(harness.world.get::<GcgActiveDuel>(player).is_some());
    }

    #[test]
    fn asking_for_a_duel_outside_one_answers_fail() {
        let mut harness = Harness::new();

        let ctx = harness.ctx(3);
        on_ask(&mut harness.world, &ctx, GCGAskDuelReq::default());

        let answered = harness.sent_of::<GCGAskDuelRsp>();
        let retcodes: Vec<Retcode> = answered.iter().map(|rsp| Retcode(rsp.retcode)).collect();
        assert_eq!(retcodes, [Retcode::FAIL]);
    }

    #[test]
    fn preparing_outside_a_duel_answers_game_not_running() {
        let mut harness = Harness::new();

        let ctx = harness.ctx(3);
        let rsp = on_prepare(&mut harness.world, &ctx, GCGDuelPrepareReq::default());

        assert_eq!(Retcode(rsp.retcode), Retcode::GCG_GAME_NOT_RUNNING);
    }

    #[test]
    fn preparing_an_active_duel_forwards_the_init_and_runs_the_link() {
        let mut harness = Harness::new();
        with_valid_deck(&mut harness);
        let req = GCGStartChallengeReq {
            level_type: GCGLevelType::WORLD,
            level_id: 1,
            ..GCGStartChallengeReq::default()
        };

        let ctx = harness.ctx(9);
        on_start(&mut harness.world, &ctx, req);
        harness.settle();
        let plan = harness.captured().creates.remove(0).plan;
        on_created(&mut harness.world, UID, created(plan));

        let rsp = on_prepare(&mut harness.world, &ctx, GCGDuelPrepareReq::default());
        harness.settle();

        assert_eq!(Retcode(rsp.retcode), Retcode::SUCC);
        assert_eq!(link_state(&harness), Some(LinkState::Running));
        let inits: Vec<(Uid, u32, u32)> = harness
            .captured()
            .inits
            .iter()
            .map(|init| (init.uid, init.duel_id, init.verify_code))
            .collect();
        assert_eq!(inits, [(UID, 5, 7)]);
    }

    fn pve_req(game_id: u32) -> GCGPVEStartGameReq {
        GCGPVEStartGameReq {
            level_id: PVE_CHALLENGE,
            game_id,
            affix_list: vec![101, 0],
            ..GCGPVEStartGameReq::default()
        }
    }

    #[test]
    fn a_pve_start_creates_its_duel_records_no_restart_and_sends_nothing() {
        let mut harness = Harness::new();
        with_valid_deck(&mut harness);
        let player = harness.player;
        let earlier = GcgPreLevel {
            level_type: GCGLevelType::WORLD,
            level_id: GameId(1),
            config_id: 0,
        };

        harness.world.entity_mut(player).insert(earlier);
        harness.sent();

        let ctx = harness.ctx(9);
        start_pve(&mut harness.world, &ctx, pve_req(1), Some(PVE_SCHEDULE));
        harness.settle();
        let queued = harness.sent();
        let create = harness.captured().creates.remove(0);
        on_created(&mut harness.world, UID, created(create.plan.clone()));

        assert_eq!(create.plan.business, BusinessType::PveActivity);
        assert_eq!(create.plan.game_id, GameId(1));
        assert!(harness.world.get::<GcgPreLevel>(player).is_none());
        let active = harness.world.get::<GcgActiveDuel>(player);
        assert_eq!(
            active.map(|duel| duel.business),
            Some(BusinessType::PveActivity)
        );
        assert!(queued.is_empty(), "{queued:?}");
    }

    #[test]
    fn a_refused_pve_start_creates_nothing() {
        let mut harness = Harness::new();
        with_valid_deck(&mut harness);

        let ctx = harness.ctx(9);
        start_pve(&mut harness.world, &ctx, pve_req(1), None);
        start_pve(&mut harness.world, &ctx, pve_req(2), Some(PVE_SCHEDULE));
        harness.settle();

        assert!(harness.captured().creates.is_empty());
        assert!(harness.world.get::<GcgDuelLink>(harness.player).is_none());
    }

    /// Starts challenge `PVE_CHALLENGE`'s game 1 with affix 101 and no skill affix.
    fn running_pve_duel(harness: &mut Harness) {
        with_valid_deck(harness);
        let ctx = harness.ctx(9);
        start_pve(&mut harness.world, &ctx, pve_req(1), Some(PVE_SCHEDULE));
        harness.settle();

        let create = harness.captured().creates.remove(0);
        on_created(&mut harness.world, UID, created(create.plan));
        harness.sent();
    }

    fn pve_settle(is_win: bool) -> Settle {
        Settle {
            duel_id: 5,
            verify_code: 7,
            business_type: u32::try_from(BusinessType::PveActivity.wire().0).unwrap(),
            game_id: GameId(1),
            is_win,
            ..Settle::default()
        }
    }

    fn settle_details(harness: &mut Harness) -> Vec<Option<SettleDetail>> {
        let sent = harness.sent_of::<GCGSettleNotify>();
        sent.into_iter().map(|notify| notify.detail).collect()
    }

    fn best_score(harness: &Harness) -> Option<u32> {
        let pve = harness.world.get::<GcgPve>(harness.player)?;
        pve.bests.get(&PVE_CHALLENGE).map(|best| best.max_score)
    }

    #[test]
    fn a_won_pve_duel_settles_with_its_scores_and_keeps_the_best() {
        let mut harness = Harness::new();
        running_pve_duel(&mut harness);

        apply_settle(&mut harness.world, UID, &pve_settle(true));
        let first = settle_details(&mut harness);
        running_pve_duel(&mut harness);
        apply_settle(&mut harness.world, UID, &pve_settle(true));
        let again = settle_details(&mut harness);

        let scored = |is_new_record| {
            Some(SettleDetail::PveActivitySettle(GCGPVEActivitySettle {
                level_id: PVE_CHALLENGE,
                score_list: vec![1000, 500],
                is_new_record,
                ..GCGPVEActivitySettle::default()
            }))
        };

        assert_eq!(first, [scored(true)]);
        assert_eq!(again, [scored(false)]);
        assert_eq!(best_score(&harness), Some(1500));
    }

    /// Stands in for the seam's resend, so its place among the settle's packets shows.
    fn send_detail(world: &mut World, _: Entity, _: NewActivityType) {
        send(world, Recipient::Player(UID), ActivityInfoNotify::default());
    }

    fn with_detail_hook(harness: &mut Harness) {
        let hooks = GcgPveHooks { best_kept: send_detail, ..GcgPveHooks::default() };
        harness.world.insert_resource(hooks);
    }

    #[test]
    fn only_a_win_that_keeps_a_new_best_resends_the_detail() {
        let mut harness = Harness::new();
        with_detail_hook(&mut harness);

        let mut resent = Vec::new();
        for is_win in [true, true, false] {
            running_pve_duel(&mut harness);
            apply_settle(&mut harness.world, UID, &pve_settle(is_win));
            resent.push(harness.sent_of::<ActivityInfoNotify>().len());
        }

        assert_eq!(resent, [1, 0, 0]);
    }

    #[test]
    fn a_new_record_s_detail_reaches_the_client_before_its_settle() {
        let mut harness = Harness::new();
        with_detail_hook(&mut harness);
        running_pve_duel(&mut harness);

        apply_settle(&mut harness.world, UID, &pve_settle(true));
        let sent = harness.sent();

        let is_detail = |packet: &Packet| ActivityInfoNotify::try_from(packet.clone()).is_ok();
        let is_settle = |packet: &Packet| GCGSettleNotify::try_from(packet.clone()).is_ok();
        let detail_at = sent.iter().position(is_detail);
        assert!(detail_at.is_some());
        assert!(detail_at < sent.iter().position(is_settle));
    }

    const LEVEL_PVE_INFINITE: GCGLevelType = GCGLevelType(12);
    const LEVEL_PVE_PUZZLE: GCGLevelType = GCGLevelType(13);

    /// The seam's stand-in: the test schedules of Endless Swarm and the puzzle are open.
    fn stages_open(_: &World, _: Entity, activity_type: NewActivityType) -> Option<u32> {
        match activity_type {
            NewActivityType::GcgPveInfinite => Some(INFINITE_SCHEDULE),
            NewActivityType::GcgPvePuzzle => Some(PUZZLE_SCHEDULE),
            _ => None,
        }
    }

    fn start_stage(harness: &mut Harness, level_type: GCGLevelType, stage: u32) {
        with_valid_deck(harness);
        let req = GCGStartChallengeReq {
            level_type,
            level_id: stage,
            ..GCGStartChallengeReq::default()
        };

        let ctx = harness.ctx(9);
        on_start(&mut harness.world, &ctx, req);
        harness.settle();
    }

    fn with_stages_open(harness: &mut Harness) {
        let hooks = GcgPveHooks {
            opening_schedule: stages_open,
            ..GcgPveHooks::default()
        };
        harness.world.insert_resource(hooks);
    }

    fn running_stage(harness: &mut Harness, level_type: GCGLevelType, stage: u32) {
        with_stages_open(harness);
        start_stage(harness, level_type, stage);

        let create = harness.captured().creates.remove(0);
        on_created(&mut harness.world, UID, created(create.plan));
        harness.sent();
    }

    fn stage_settle(business: BusinessType, is_win: bool, defeated: &[u32]) -> Settle {
        Settle {
            duel_id: 5,
            verify_code: 7,
            business_type: u32::try_from(business.wire().0).unwrap(),
            game_id: GameId(1),
            is_win,
            defeated_opponent_cards: defeated.iter().copied().map(GcgCardId).collect(),
            ..Settle::default()
        }
    }

    fn start_answers(harness: &mut Harness) -> Vec<(i32, u32)> {
        let answers = harness.sent_of::<GCGStartChallengeRsp>();
        answers
            .iter()
            .map(|rsp| (rsp.retcode, rsp.level_id))
            .collect()
    }

    #[test]
    fn a_7_2_stage_level_type_starts_its_stage_s_duel_and_answers_the_start() {
        let mut harness = Harness::new();
        with_stages_open(&mut harness);
        start_stage(&mut harness, LEVEL_PVE_INFINITE, INFINITE_STAGE);

        let create = harness.captured().creates.remove(0);
        on_created(&mut harness.world, UID, created(create.plan.clone()));

        assert_eq!(create.plan.business, BusinessType::PveInfinite);
        assert_eq!(create.plan.game_id, GameId(1));
        assert_eq!(start_answers(&mut harness), [(0, INFINITE_STAGE)]);
        let pve = harness.world.get::<GcgPve>(harness.player).unwrap();
        let running = pve.running.as_ref().map(|duel| duel.choice.level_id);
        assert_eq!(running, Some(INFINITE_STAGE));
    }

    fn start_infinite(harness: &mut Harness) {
        with_valid_deck(harness);
        let req = GCGPVEInfiniteStartGameReq {
            level_id: INFINITE_STAGE,
            ..GCGPVEInfiniteStartGameReq::default()
        };

        let ctx = harness.ctx(9);
        on_start_infinite(&mut harness.world, &ctx, req);
        harness.settle();
    }

    #[test]
    fn the_7_2_endless_swarm_start_starts_its_stage_s_duel_unanswered() {
        let mut harness = Harness::new();
        with_stages_open(&mut harness);
        start_infinite(&mut harness);

        let create = harness.captured().creates.remove(0);
        on_created(&mut harness.world, UID, created(create.plan.clone()));

        assert_eq!(create.plan.business, BusinessType::PveInfinite);
        assert!(start_answers(&mut harness).is_empty());
        let pve = harness.world.get::<GcgPve>(harness.player).unwrap();
        let running = pve.running.as_ref().map(|duel| duel.choice.level_id);
        assert_eq!(running, Some(INFINITE_STAGE));
    }

    #[test]
    fn the_7_2_puzzle_start_starts_its_stage_s_duel() {
        let mut harness = Harness::new();
        with_stages_open(&mut harness);
        with_valid_deck(&mut harness);
        let req = GCGPVEPuzzleStartGameReq {
            level_id: PUZZLE_STAGE,
            ..GCGPVEPuzzleStartGameReq::default()
        };

        let ctx = harness.ctx(9);
        on_start_puzzle(&mut harness.world, &ctx, req);
        harness.settle();

        let create = harness.captured().creates.remove(0);
        assert_eq!(create.plan.business, BusinessType::PvePuzzle);
    }

    #[test]
    fn a_7_2_stage_start_without_its_activity_open_creates_nothing_and_answers_nothing() {
        let mut harness = Harness::new();

        start_infinite(&mut harness);

        assert!(harness.captured().creates.is_empty());
        assert!(harness.sent().is_empty());
    }

    #[test]
    fn a_stage_start_without_its_activity_open_answers_activity_close() {
        let mut harness = Harness::new();

        start_stage(&mut harness, LEVEL_PVE_PUZZLE, PUZZLE_STAGE);

        assert!(harness.captured().creates.is_empty());
        let closed = Retcode::ACTIVITY_CLOSE.0;
        assert_eq!(start_answers(&mut harness), [(closed, PUZZLE_STAGE)]);
    }

    fn infinite_best(harness: &Harness) -> Option<u32> {
        let pve = harness.world.get::<GcgPve>(harness.player)?;
        pve.infinite_bests.get(&INFINITE_STAGE).copied()
    }

    #[test]
    fn every_end_of_an_endless_swarm_duel_scores_its_defeats_and_keeps_the_best() {
        let mut harness = Harness::new();
        let infinite = BusinessType::PveInfinite;

        running_stage(&mut harness, LEVEL_PVE_INFINITE, INFINITE_STAGE);
        apply_settle(
            &mut harness.world,
            UID,
            &stage_settle(infinite, false, &[3, 4, 3]),
        );
        let lost = infinite_best(&harness);
        running_stage(&mut harness, LEVEL_PVE_INFINITE, INFINITE_STAGE);
        apply_settle(&mut harness.world, UID, &stage_settle(infinite, true, &[4]));
        let lower = infinite_best(&harness);

        assert_eq!(lost, Some(1900));
        assert_eq!(lower, Some(1900));
        let pve = harness.world.get::<GcgPve>(harness.player).unwrap();
        assert!(pve.running.is_none());
    }

    #[test]
    fn an_endless_swarm_end_with_no_defeat_keeps_no_best() {
        let mut harness = Harness::new();
        let infinite = BusinessType::PveInfinite;

        running_stage(&mut harness, LEVEL_PVE_INFINITE, INFINITE_STAGE);
        apply_settle(&mut harness.world, UID, &stage_settle(infinite, false, &[]));

        assert_eq!(infinite_best(&harness), None);
    }

    fn infinite_settle(score: u32, is_new_record: bool) -> Option<GCGPveInfiniteActivitySettle> {
        Some(GCGPveInfiniteActivitySettle {
            level_id: INFINITE_STAGE,
            score,
            is_new_record,
            ..GCGPveInfiniteActivitySettle::default()
        })
    }

    #[test]
    fn an_endless_swarm_settle_carries_the_stage_s_score_and_whether_it_beat_the_best() {
        let mut harness = Harness::new();
        let infinite = BusinessType::PveInfinite;

        let mut details = Vec::new();
        for defeated in [&[4][..], &[3, 4, 3], &[3], &[]] {
            running_stage(&mut harness, LEVEL_PVE_INFINITE, INFINITE_STAGE);
            let settle = stage_settle(infinite, false, defeated);
            let player = harness.player;
            details.push(pve::on_infinite_settle(&mut harness.world, player, &settle));
        }

        let expected = [
            infinite_settle(300, true),
            infinite_settle(1900, true),
            infinite_settle(800, false),
            infinite_settle(0, false),
        ];
        assert_eq!(details, expected);
    }

    #[test]
    fn an_endless_swarm_settle_notify_carries_the_stage_s_score() {
        let mut harness = Harness::new();
        running_stage(&mut harness, LEVEL_PVE_INFINITE, INFINITE_STAGE);

        let settle = stage_settle(BusinessType::PveInfinite, false, &[4]);
        apply_settle(&mut harness.world, UID, &settle);

        let detail = infinite_settle(300, true).map(SettleDetail::PveInfiniteActivitySettle);
        assert_eq!(settle_details(&mut harness), [detail]);
    }

    /// Stands in for the seam's resend, naming the kind whose record it resends.
    fn send_kind_detail(world: &mut World, _: Entity, activity_type: NewActivityType) {
        let info = ActivityInfo {
            activity_type: activity_type.code(),
            ..ActivityInfo::default()
        };
        let notify = ActivityInfoNotify {
            activity_info: Some(info),
            ..ActivityInfoNotify::default()
        };
        send(world, Recipient::Player(UID), notify);
    }

    #[test]
    fn a_new_endless_swarm_best_or_a_first_puzzle_win_resends_its_kind_s_detail() {
        let mut harness = Harness::new();
        let (infinite, puzzle) = (BusinessType::PveInfinite, BusinessType::PvePuzzle);
        let runs = [
            (LEVEL_PVE_INFINITE, stage_settle(infinite, false, &[3])),
            (LEVEL_PVE_INFINITE, stage_settle(infinite, true, &[4])),
            (LEVEL_PVE_PUZZLE, stage_settle(puzzle, true, &[])),
            (LEVEL_PVE_PUZZLE, stage_settle(puzzle, true, &[])),
        ];

        let mut resent = Vec::new();
        for (level_type, settle) in runs {
            let stage = match level_type {
                LEVEL_PVE_INFINITE => INFINITE_STAGE,
                _ => PUZZLE_STAGE,
            };

            running_stage(&mut harness, level_type, stage);
            let hooks = GcgPveHooks {
                best_kept: send_kind_detail,
                ..GcgPveHooks::default()
            };

            harness.world.insert_resource(hooks);
            apply_settle(&mut harness.world, UID, &settle);
            let notifies = harness.sent_of::<ActivityInfoNotify>();
            let kinds = notifies
                .iter()
                .filter_map(|notify| notify.activity_info.as_ref());
            resent.push(kinds.map(|info| info.activity_type).collect::<Vec<_>>());
        }

        let (infinite_code, puzzle_code) = (
            NewActivityType::GcgPveInfinite.code(),
            NewActivityType::GcgPvePuzzle.code(),
        );
        assert_eq!(
            resent,
            [vec![infinite_code], vec![], vec![puzzle_code], vec![]]
        );
    }

    #[test]
    fn only_a_won_puzzle_duel_keeps_its_stage() {
        let mut harness = Harness::new();
        let puzzle = BusinessType::PvePuzzle;
        let won = |harness: &Harness| {
            let pve = harness.world.get::<GcgPve>(harness.player);
            pve.is_some_and(|pve| pve.puzzles_won.contains(&PUZZLE_STAGE))
        };

        running_stage(&mut harness, LEVEL_PVE_PUZZLE, PUZZLE_STAGE);
        apply_settle(&mut harness.world, UID, &stage_settle(puzzle, false, &[]));
        let after_loss = won(&harness);
        running_stage(&mut harness, LEVEL_PVE_PUZZLE, PUZZLE_STAGE);
        apply_settle(&mut harness.world, UID, &stage_settle(puzzle, true, &[]));

        assert!(!after_loss);
        assert!(won(&harness));
    }

    #[test]
    fn a_lost_pve_duel_settles_with_no_scores_and_keeps_no_best() {
        let mut harness = Harness::new();
        running_pve_duel(&mut harness);

        apply_settle(&mut harness.world, UID, &pve_settle(false));

        assert_eq!(settle_details(&mut harness), [None]);
        assert_eq!(best_score(&harness), None);
        let pve = harness.world.get::<GcgPve>(harness.player);
        assert_eq!(pve.and_then(|pve| pve.running.as_ref()), None);
    }

    #[test]
    fn a_settle_of_another_duel_than_the_active_one_leaves_the_pve_run_unscored() {
        let mut harness = Harness::new();
        running_pve_duel(&mut harness);
        let stale = Settle { duel_id: 6, ..pve_settle(true) };

        apply_settle(&mut harness.world, UID, &stale);

        assert_eq!(settle_details(&mut harness), []);
        assert_eq!(best_score(&harness), None);
        let pve = harness.world.get::<GcgPve>(harness.player).unwrap();
        assert_eq!(pve.running.as_ref().map(|duel| duel.duel_id), Some(5));
    }

    #[test]
    fn the_active_duel_s_settle_scores_nothing_when_the_pve_run_names_another_duel() {
        let mut harness = Harness::new();
        running_pve_duel(&mut harness);
        let mut pve = harness.world.get_mut::<GcgPve>(harness.player).unwrap();
        pve.running.as_mut().unwrap().duel_id = 4;

        apply_settle(&mut harness.world, UID, &pve_settle(true));

        assert_eq!(settle_details(&mut harness), [None]);
        assert_eq!(best_score(&harness), None);
        let pve = harness.world.get::<GcgPve>(harness.player).unwrap();
        assert_eq!(pve.running.as_ref().map(|duel| duel.duel_id), Some(4));
    }

    #[test]
    fn going_back_to_no_duel_answers_no_game() {
        let mut harness = Harness::new();
        let req = GCGBackToDuelReq { is_back: true, ..GCGBackToDuelReq::default() };

        let ctx = harness.ctx(3);
        on_back(&mut harness.world, &ctx, req);
        harness.settle();

        let answered = harness.sent_of::<GCGBackToDuelRsp>();
        let retcodes: Vec<Retcode> = answered.iter().map(|rsp| Retcode(rsp.retcode)).collect();
        assert_eq!(retcodes, [Retcode::GCG_BACK_DUEL_NO_GAME]);
        assert!(harness.captured().backs.is_empty());
    }

    #[test]
    fn going_back_forwards_to_the_duel() {
        let mut harness = Harness::new();
        let player = harness.player;
        harness.world.entity_mut(player).insert(active(5));
        let req = GCGBackToDuelReq { is_back: true, ..GCGBackToDuelReq::default() };

        let ctx = harness.ctx(3);
        on_back(&mut harness.world, &ctx, req);
        harness.settle();

        assert!(harness.sent_of::<GCGBackToDuelRsp>().is_empty());
        assert!(harness.captured().give_ups.is_empty());
        let backs = std::mem::take(&mut harness.captured().backs);
        let forwarded: Vec<(u32, ClientSeq)> = backs
            .iter()
            .map(|back| (back.duel_id, back.ctx.client_seq))
            .collect();
        assert_eq!(forwarded, [(5, ClientSeq(3))]);
    }

    #[test]
    fn declining_to_go_back_gives_the_duel_up_forgets_it_and_answers_at_once() {
        let mut harness = Harness::new();
        let player = harness.player;
        harness.world.entity_mut(player).insert(active(5));

        let ctx = harness.ctx(3);
        on_back(&mut harness.world, &ctx, GCGBackToDuelReq::default());
        harness.settle();

        let answered = harness.sent_of::<GCGBackToDuelRsp>();
        let retcodes: Vec<i32> = answered.iter().map(|rsp| rsp.retcode).collect();
        assert_eq!(retcodes, [0]);
        assert!(harness.captured().backs.is_empty());
        let give_ups = std::mem::take(&mut harness.captured().give_ups);
        let given_up: Vec<u32> = give_ups.iter().map(|give_up| give_up.duel_id).collect();
        assert_eq!(given_up, [5]);
        assert!(harness.world.get::<GcgActiveDuel>(player).is_none());
    }

    fn with_valid_deck(harness: &mut Harness) {
        let mut sys = owner();
        let ids = |list: &[u32]| list.iter().copied().map(GcgCardId).collect();
        let deck = Deck {
            characters: ids(&[1, 2]),
            cards: ids(&[101, 102, 103, 104]),
            ..Deck::default()
        };

        sys.decks.insert(DeckSlot(1), deck);
        sys.current = Some(DeckSlot(1));
        harness.world.entity_mut(harness.player).insert(sys);
        unlock_world_one(harness);
    }

    fn unlock_world_one(harness: &mut Harness) {
        let mut player = harness.world.entity_mut(harness.player);
        let mut challenges = player.entry::<GcgChallenges>().or_default();
        challenges.get_mut().world_unlocked.insert(1);
    }

    fn created(plan: DuelPlan) -> Created {
        Created {
            retcode: Retcode::SUCC,
            duel_id: 5,
            verify_code: 7,
            brief: None,
            plan,
        }
    }

    fn link_state(harness: &Harness) -> Option<LinkState> {
        harness
            .world
            .get::<GcgDuelLink>(harness.player)
            .map(|link| link.state)
    }

    #[test]
    fn a_link_goes_creating_loading_running_and_ends_with_the_matching_settle() {
        let mut harness = Harness::new();
        with_valid_deck(&mut harness);
        let req = GCGStartChallengeReq {
            level_type: GCGLevelType::WORLD,
            level_id: 1,
            ..GCGStartChallengeReq::default()
        };

        let ctx = harness.ctx(9);
        on_start(&mut harness.world, &ctx, req);
        harness.settle();
        assert_eq!(link_state(&harness), Some(LinkState::Creating));
        let plan = harness.captured().creates.remove(0).plan;
        on_created(&mut harness.world, UID, created(plan));
        assert_eq!(link_state(&harness), Some(LinkState::Loading));
        let init = on_init_finish(&mut harness.world, &ctx, GCGInitFinishReq::default());
        assert_eq!(Retcode(init.retcode), Retcode::SUCC);
        assert_eq!(link_state(&harness), Some(LinkState::Running));
        let business = u32::try_from(BusinessType::WorldChallenge.wire().0).unwrap();
        let settle = Settle {
            duel_id: 5,
            verify_code: 7,
            business_type: business,
            game_id: GameId(1),
            ..Settle::default()
        };

        apply_settle(&mut harness.world, UID, &settle);
        assert_eq!(link_state(&harness), None);
    }

    #[test]
    fn going_back_relinks_a_running_duel_and_no_game_drops_it() {
        let mut harness = Harness::new();
        let player = harness.player;
        harness.world.entity_mut(player).insert(active(5));

        on_back_reply(&mut harness.world, UID, Retcode::SUCC);
        assert_eq!(link_state(&harness), Some(LinkState::Running));
        on_back_reply(&mut harness.world, UID, Retcode::GCG_BACK_DUEL_NO_GAME);

        assert_eq!(link_state(&harness), None);
        assert!(harness.world.get::<GcgActiveDuel>(player).is_none());
    }

    fn check_reward_req(
        level_type: GCGLevelType,
        level_id: u32,
    ) -> GCGStartChallengeByCheckRewardReq {
        GCGStartChallengeByCheckRewardReq {
            level_type,
            level_id,
            config_id: 33,
            ..GCGStartChallengeByCheckRewardReq::default()
        }
    }

    fn check_reward_answers(harness: &mut Harness) -> Vec<(Retcode, GCGLevelType, u32, u32)> {
        harness
            .sent_of::<GCGStartChallengeByCheckRewardRsp>()
            .iter()
            .map(|rsp| {
                (
                    Retcode(rsp.retcode),
                    rsp.level_type,
                    rsp.level_id,
                    rsp.config_id,
                )
            })
            .collect()
    }

    #[test]
    fn a_check_reward_start_is_answered_with_its_own_reply_once_created() {
        let mut harness = Harness::new();
        with_valid_deck(&mut harness);
        let req = check_reward_req(GCGLevelType::WORLD, 1);

        let ctx = harness.ctx(9);
        on_start_by_check_reward(&mut harness.world, &ctx, req);
        harness.settle();
        let plan = harness.captured().creates.remove(0).plan;
        on_created(&mut harness.world, UID, created(plan));

        let answers = check_reward_answers(&mut harness);
        assert_eq!(answers, [(Retcode::SUCC, GCGLevelType::WORLD, 1, 33)]);
    }

    #[test]
    fn a_check_reward_start_of_level_0_answers_fail_and_starts_nothing() {
        let mut harness = Harness::new();
        with_valid_deck(&mut harness);

        let ctx = harness.ctx(9);
        let req = check_reward_req(GCGLevelType::WORLD, 0);
        on_start_by_check_reward(&mut harness.world, &ctx, req);
        harness.settle();

        let answers = check_reward_answers(&mut harness);
        assert_eq!(answers, [(Retcode::FAIL, GCGLevelType::WORLD, 0, 33)]);
        assert!(harness.captured().creates.is_empty());
        assert_eq!(link_state(&harness), None);
    }

    #[test]
    fn a_start_forbids_the_challenges_the_bag_refuses() {
        let mut harness = Harness::new();
        with_valid_deck(&mut harness);
        with_unfinished_reward_of_unknown_item(&mut harness, 1);
        let req = GCGStartChallengeReq {
            level_type: GCGLevelType::WORLD,
            level_id: 1,
            ..GCGStartChallengeReq::default()
        };

        let ctx = harness.ctx(9);
        on_start(&mut harness.world, &ctx, req);
        harness.settle();

        let plan = harness.captured().creates.remove(0).plan;
        assert_eq!(plan.forbid_finish_challenges, [ChallengeId(1)]);
    }

    #[test]
    fn a_settle_keeps_multis_forbidden_challenges_and_names_the_winner() {
        let mut harness = Harness::new();
        with_unfinished_reward_of_unknown_item(&mut harness, 1);
        let player = harness.player;
        let link = GcgDuelLink::new(LinkState::Running, None);
        harness.world.entity_mut(player).insert((active(5), link));
        let business = u32::try_from(BusinessType::WorldChallenge.wire().0).unwrap();
        let settle = Settle {
            duel_id: 5,
            verify_code: 7,
            business_type: business,
            game_id: GameId(1),
            is_win: true,
            winner_controller: 1,
            forbid_finish_challenges: vec![ChallengeId(1)],
            ..Settle::default()
        };

        apply_settle(&mut harness.world, UID, &settle);

        let [notify] = &harness.sent_of::<GCGSettleNotify>()[..] else {
            panic!("one settle notify expected");
        };

        assert_eq!(notify.forbid_finish_challenge_list, [1]);
        assert_eq!(notify.win_controller_id, 1);
    }

    #[test]
    fn the_finish_notify_lists_only_the_newly_finished_challenges_of_the_level() {
        let finished = [ChallengeId(1), ChallengeId(3)];

        let notify = challenge_finish_notify(GameId(220101), &finished).unwrap();

        assert_eq!(notify.level_id, 220101);
        assert_eq!(notify.finished_challenge_id_list, [1, 3]);
        assert_eq!(challenge_finish_notify(GameId(220101), &[]), None);
    }

    #[test]
    fn a_won_settle_tells_the_client_its_finished_challenges_before_the_settle_once() {
        let mut harness = Harness::new();
        with_win_challenge(&mut harness);
        let player = harness.player;
        let business = u32::try_from(BusinessType::WorldChallenge.wire().0).unwrap();
        let settle = Settle {
            duel_id: 5,
            verify_code: 7,
            business_type: business,
            game_id: GameId(1),
            is_win: true,
            ..Settle::default()
        };

        harness.world.entity_mut(player).insert(active(5));
        apply_settle(&mut harness.world, UID, &settle);
        let first = harness.sent();
        apply_settle(&mut harness.world, UID, &settle);
        let again = harness.sent_of::<GCGLevelChallengeFinishNotify>();

        let finishes: Vec<_> = first
            .iter()
            .filter_map(|packet| GCGLevelChallengeFinishNotify::try_from(packet.clone()).ok())
            .collect();
        let is_settle = |packet: &Packet| GCGSettleNotify::try_from(packet.clone()).is_ok();
        let finish_at = first
            .iter()
            .position(|packet| GCGLevelChallengeFinishNotify::try_from(packet.clone()).is_ok());
        assert_eq!(finishes.len(), 1);
        assert_eq!(finishes[0].level_id, 1);
        assert_eq!(finishes[0].finished_challenge_id_list, [1]);
        assert!(finish_at < first.iter().position(is_settle));
        assert!(again.is_empty());
    }

    /// Level 1's challenge 1 finishes on a win and pays an empty reward.
    fn with_win_challenge(harness: &mut Harness) {
        let mut pack = crate::testing::test_pack();
        let reward = open_shen_resources::RewardRow {
            reward_id: open_shen_types::RewardId(900),
            reward_item_list: Vec::new(),
        };

        pack.set_drops(open_shen_resources::DropTables {
            rewards: Table::from_rows("rewards", vec![reward]).unwrap(),
            ..open_shen_resources::DropTables::default()
        });

        let level = GcgGameRewardRow {
            level_id: 1,
            challenge_reward_list: vec![open_shen_resources::GcgChallengeReward {
                challenge_id: 1,
                reward_id: open_shen_types::RewardId(900),
            }],
            ..GcgGameRewardRow::default()
        };

        let win = open_shen_resources::GcgChallengeRow {
            id: 1,
            challenge_type: "GCG_CHALLENGE_WIN".into(),
            progress: 1,
            ..open_shen_resources::GcgChallengeRow::default()
        };

        pack.set_gcg(GcgTables {
            game_rewards: Table::from_rows("game rewards", vec![level]).unwrap(),
            challenges: Table::from_rows("challenges", vec![win]).unwrap(),
            ..crate::testing::gcg_tables()
        });

        harness
            .world
            .insert_resource(GameData(std::sync::Arc::new(pack)));
    }

    fn with_unfinished_reward_of_unknown_item(harness: &mut Harness, level_id: u32) {
        let mut pack = crate::testing::test_pack();
        pack.set_weapon(open_shen_resources::WeaponTables::default());
        let reward = open_shen_resources::RewardRow {
            reward_id: open_shen_types::RewardId(900),
            reward_item_list: vec![open_shen_types::ItemCount {
                item: open_shen_types::ItemId(999_999),
                count: 1,
            }],
        };

        pack.set_drops(open_shen_resources::DropTables {
            rewards: Table::from_rows("rewards", vec![reward]).unwrap(),
            ..open_shen_resources::DropTables::default()
        });

        let level = GcgGameRewardRow {
            level_id,
            challenge_reward_list: vec![open_shen_resources::GcgChallengeReward {
                challenge_id: 1,
                reward_id: open_shen_types::RewardId(900),
            }],
            ..GcgGameRewardRow::default()
        };

        pack.set_gcg(GcgTables {
            game_rewards: Table::from_rows("game rewards", vec![level]).unwrap(),
            ..crate::testing::gcg_tables()
        });

        harness
            .world
            .insert_resource(GameData(std::sync::Arc::new(pack)));
    }

    #[test]
    fn a_reward_the_bag_refuses_answers_the_check_reward_start_at_once() {
        let mut harness = Harness::new();
        with_valid_deck(&mut harness);
        with_unfinished_reward_of_unknown_item(&mut harness, 1);

        let ctx = harness.ctx(9);
        let req = check_reward_req(GCGLevelType::WORLD, 1);
        on_start_by_check_reward(&mut harness.world, &ctx, req);
        harness.settle();

        let answers = check_reward_answers(&mut harness);
        assert_eq!(answers, [(Retcode::FAIL, GCGLevelType::WORLD, 1, 33)]);
        assert!(harness.captured().creates.is_empty());
    }

    #[test]
    fn a_guide_start_skips_the_reward_check_and_needs_its_quest_s_group() {
        let mut harness = Harness::new();
        with_valid_deck(&mut harness);
        with_unfinished_reward_of_unknown_item(&mut harness, 1);

        let ctx = harness.ctx(9);
        let req = check_reward_req(GCGLevelType::GUIDE_GROUP, 0);
        on_start_by_check_reward(&mut harness.world, &ctx, req);
        harness.settle();

        let answers = check_reward_answers(&mut harness);
        let no_group = (
            Retcode::GCG_QUEST_ID_ERROR,
            GCGLevelType::GUIDE_GROUP,
            0,
            33,
        );
        assert_eq!(answers, [no_group]);
        assert!(harness.captured().creates.is_empty());
    }

    #[test]
    fn a_stage_start_skips_the_reward_check_of_the_game_sharing_its_id() {
        let mut harness = Harness::new();
        with_valid_deck(&mut harness);
        with_unfinished_reward_of_unknown_item(&mut harness, INFINITE_STAGE);
        with_stages_open(&mut harness);

        let ctx = harness.ctx(9);
        let req = check_reward_req(LEVEL_PVE_INFINITE, INFINITE_STAGE);
        on_start_by_check_reward(&mut harness.world, &ctx, req);
        harness.settle();

        assert!(check_reward_answers(&mut harness).is_empty());
        let creates = &harness.captured().creates;
        let business: Vec<_> = creates.iter().map(|create| create.plan.business).collect();
        assert_eq!(business, [BusinessType::PveInfinite]);
    }

    fn settle_option_answer(
        harness: &mut Harness,
        option: GCGSettleOption,
        at_table: bool,
    ) -> Retcode {
        let ctx = harness.ctx(11);
        let req = GCGSettleOptionReq { option, ..GCGSettleOptionReq::default() };
        let rsp = on_settle_option(&mut harness.world, &ctx, req, at_table);
        harness.settle();

        Retcode(rsp.retcode)
    }

    /// World level 1 started as the 7.2 client does, created, then won and settled.
    fn play_world_one(harness: &mut Harness) {
        with_valid_deck(harness);
        let ctx = harness.ctx(9);
        let req = check_reward_req(GCGLevelType::WORLD, 1);
        on_start_by_check_reward(&mut harness.world, &ctx, req);
        harness.settle();
        let plan = harness.captured().creates.remove(0).plan;
        on_created(&mut harness.world, UID, created(plan));
        let settle = Settle {
            duel_id: 5,
            verify_code: 7,
            business_type: u32::try_from(BusinessType::WorldChallenge.wire().0).unwrap(),
            game_id: GameId(1),
            is_win: true,
            ..Settle::default()
        };

        apply_settle(&mut harness.world, UID, &settle);
        harness.sent();
    }

    #[test]
    fn a_restart_creates_the_last_level_again_and_answers_no_start_request() {
        let mut harness = Harness::new();
        play_world_one(&mut harness);

        let restarted = settle_option_answer(&mut harness, GCGSettleOption::OPT_RESTART, true);

        assert_eq!(restarted, Retcode::SUCC);
        assert_eq!(link_state(&harness), Some(LinkState::Creating));
        let creates = std::mem::take(&mut harness.captured().creates);
        let planned: Vec<_> = creates
            .iter()
            .map(|create| (create.plan.business, create.plan.game_id))
            .collect();
        assert_eq!(planned, [(BusinessType::WorldChallenge, GameId(1))]);
        let plan = creates.into_iter().next().unwrap().plan;
        on_created(&mut harness.world, UID, created(plan));
        let sent = harness.sent();
        let briefs = sent
            .iter()
            .filter(|packet| GCGGameBriefDataNotify::try_from((*packet).clone()).is_ok());
        assert_eq!(briefs.count(), 1);
        let answers = sent.iter().filter(|packet| {
            GCGStartChallengeByCheckRewardRsp::try_from((*packet).clone()).is_ok()
        });

        assert_eq!(answers.count(), 0);
        assert_eq!(link_state(&harness), Some(LinkState::Loading));
    }

    fn relog(harness: &mut Harness) {
        let envelope = harness
            .registry
            .extract_player(&mut harness.world, UID)
            .unwrap();
        harness.player = harness
            .registry
            .restore_player(&mut harness.world, UID, &envelope, WorldRole::Owner)
            .unwrap();
        harness.settle();
    }

    #[test]
    fn a_restart_after_a_relog_still_plays_the_invited_tavern_character() {
        let mut harness = Harness::new();
        with_valid_deck(&mut harness);
        let level = GcgPreLevel {
            level_type: GCGLevelType::CHARACTER,
            level_id: GameId(1),
            config_id: 4,
        };
        let invite = GcgTavernInvite {
            character_id: 4,
            level_id: GameId(1),
            ..GcgTavernInvite::default()
        };
        let player = harness.player;
        harness.world.entity_mut(player).insert((level, invite));
        relog(&mut harness);

        let restarted = settle_option_answer(&mut harness, GCGSettleOption::OPT_RESTART, true);

        assert_eq!(restarted, Retcode::SUCC);
        let creates = &harness.captured().creates;
        let planned: Vec<_> = creates.iter().map(|create| create.plan.business).collect();
        assert_eq!(planned, [BusinessType::TavernChallenge]);
        let seated = harness.world.get::<GcgTavernInvite>(harness.player);
        assert_eq!(seated.map(|invite| invite.character_id), Some(4));
    }

    #[test]
    fn a_restart_after_a_relog_creates_the_level_started_before_it() {
        let mut harness = Harness::new();
        play_world_one(&mut harness);
        relog(&mut harness);

        let restarted = settle_option_answer(&mut harness, GCGSettleOption::OPT_RESTART, true);

        assert_eq!(restarted, Retcode::SUCC);
        let creates = &harness.captured().creates;
        let planned: Vec<_> = creates.iter().map(|create| create.plan.game_id).collect();
        assert_eq!(planned, [GameId(1)]);
    }

    #[test]
    fn a_settle_option_mid_duel_or_away_from_the_table_is_refused_first() {
        let mut harness = Harness::new();
        let player = harness.player;
        harness.world.entity_mut(player).insert(active(5));

        let mid_duel = settle_option_answer(&mut harness, GCGSettleOption::OPT_EXIT, true);
        harness.world.entity_mut(player).remove::<GcgActiveDuel>();
        let away = settle_option_answer(&mut harness, GCGSettleOption::OPT_EXIT, false);

        assert_eq!(mid_duel, Retcode::GCG_SETTLE_STILL_IN_DUEL);
        assert_eq!(away, Retcode::GCG_SETTLE_NOT_IN_DUNGEON);
        assert!(harness.captured().leaves.is_empty());
    }

    #[test]
    fn the_settle_exit_leaves_the_duel_table() {
        let mut harness = Harness::new();
        play_world_one(&mut harness);

        let exited = settle_option_answer(&mut harness, GCGSettleOption::OPT_EXIT, true);

        assert_eq!(exited, Retcode::SUCC);
        assert_eq!(harness.captured().leaves.len(), 1);
    }

    #[test]
    fn a_restart_with_no_level_started_answers_fail() {
        let mut harness = Harness::new();
        with_valid_deck(&mut harness);

        let restarted = settle_option_answer(&mut harness, GCGSettleOption::OPT_RESTART, true);

        assert_eq!(restarted, Retcode::FAIL);
        assert!(harness.captured().creates.is_empty());
    }

    #[test]
    fn a_restart_whose_start_checks_fail_answers_their_code_and_creates_nothing() {
        let mut harness = Harness::new();
        play_world_one(&mut harness);
        harness
            .world
            .entity_mut(harness.player)
            .remove::<GcgDeckSystem>();

        let restarted = settle_option_answer(&mut harness, GCGSettleOption::OPT_RESTART, true);

        assert_eq!(restarted, Retcode::GCG_CUR_DECK_INVALID);
        assert!(harness.captured().creates.is_empty());
        assert_eq!(link_state(&harness), None);
    }

    #[test]
    fn continue_is_unsupported_outside_a_guide_level() {
        let mut harness = Harness::new();
        play_world_one(&mut harness);

        let continued = settle_option_answer(&mut harness, GCGSettleOption::OPT_CONTINUE, true);

        assert_eq!(continued, Retcode::GCG_UNSUPPORT_SETTLE_OPTION);
        assert!(harness.captured().creates.is_empty());
    }

    #[test]
    fn continue_after_a_guide_level_starts_its_quest_s_current_level() {
        let mut harness = Harness::new();
        play_world_one(&mut harness);
        let guide = GcgPreLevel {
            level_type: GCGLevelType::GUIDE_GROUP,
            level_id: GameId(1),
            config_id: 33,
        };

        harness.world.entity_mut(harness.player).insert(guide);

        let continued = settle_option_answer(&mut harness, GCGSettleOption::OPT_CONTINUE, true);

        assert_eq!(continued, Retcode::GCG_QUEST_ID_ERROR);
        assert!(harness.captured().creates.is_empty());
    }

    #[test]
    fn a_won_guide_level_moves_its_group_on_and_a_lost_one_does_not() {
        let mut harness = Harness::new();
        let settle = |is_win| Settle {
            business_type: u32::try_from(BusinessType::GuideGroup.wire().0).unwrap(),
            game_id: GameId(1),
            is_win,
            ..Settle::default()
        };
        let guide_progress = |harness: &Harness| {
            let challenges = harness.world.get::<GcgChallenges>(harness.player);
            challenges.map(|challenges| challenges.guide_progress.clone())
        };

        apply_settle(&mut harness.world, UID, &settle(false));
        assert_eq!(guide_progress(&harness), Some([].into()));
        apply_settle(&mut harness.world, UID, &settle(true));
        assert_eq!(guide_progress(&harness), Some([(GUIDE_GROUP, 1)].into()));
    }

    #[test]
    fn a_boss_level_names_its_boss_by_the_normal_or_hard_level() {
        let boss = open_shen_resources::GcgBossLevelRow {
            id: 7,
            normal_level_id: 220101,
            hard_level_id: 220102,
            ..open_shen_resources::GcgBossLevelRow::default()
        };

        let tables = GcgTables {
            boss_levels: open_shen_resources::Table::from_rows("bosses", vec![boss]).unwrap(),
            ..GcgTables::default()
        };

        assert_eq!(boss_of_level(&tables, 220101), Some(7));
        assert_eq!(boss_of_level(&tables, 220102), Some(7));
        assert_eq!(boss_of_level(&tables, 220103), None);
    }
}
