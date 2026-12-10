//! The pack table and name kind behind each lookup key.

use open_shen_commands::{ArgValue, Lookup, LookupCx, LookupKey, Resolved};
use open_shen_player_core::item::classify;
use open_shen_proto::game::GCGLevelType;
use open_shen_resources::{AvatarRow, NameKind, ResourcePack, Row, Table};
use open_shen_types::{ItemId, MonsterId, PointId, SceneId};

use super::PackLookup;
use super::choices::gcg_level_type_of;

/// The argument a `point` reads its scene from, so the scene comes first in the grammar.
pub const SCENE_ARG: &str = "scene";
/// The argument a `gcg_level` reads its level type from, so the type comes first too.
pub const LEVEL_TYPE_ARG: &str = "level_type";

/// `UI_AvatarIcon_PlayerBoy`: what is left tells the Travelers apart.
const AVATAR_ICON_PREFIX: &str = "UI_AvatarIcon_";

/// Gadget types a monster or an avatar carries, which `spawn gadget` doesn't suggest.
const CARRIED_GADGET_TYPES: [&str; 5] = ["Bullet", "Equip", "FishRod", "MonsterEquip", "SubEquip"];

/// `None` for a key whose rows have no names: those resolve by id only.
pub(super) fn name_kind(key: LookupKey, cx: &LookupCx<'_>) -> Option<NameKind> {
    let kind = match key {
        LookupKey::AbyssWarLevel => NameKind::AbyssWarLevel,
        LookupKey::Activity => NameKind::Activity,
        LookupKey::AmusementStage => NameKind::AmusementStage,
        LookupKey::Avatar => NameKind::Avatar,
        LookupKey::ChessMap => NameKind::ChessMap,
        LookupKey::DailyTask => NameKind::DailyTask,
        LookupKey::Dungeon | LookupKey::FungusPlotDungeon | LookupKey::FungusTrainingDungeon => {
            NameKind::Dungeon
        }
        LookupKey::Effigy2Level => NameKind::Effigy2Level,
        LookupKey::EffigyChallenge => NameKind::EffigyChallenge,
        LookupKey::ExpeditionPath => NameKind::ExpeditionPath,
        LookupKey::ExploreArea => NameKind::ExploreArea,
        LookupKey::Gadget | LookupKey::SpawnableGadget => NameKind::Gadget,
        LookupKey::Gallery | LookupKey::RankedGallery => NameKind::Gallery,
        LookupKey::GcgCard => NameKind::GcgCard,
        LookupKey::GcgChar => NameKind::GcgChar,
        LookupKey::GcgLevel if level_type(cx) == Some(GCGLevelType::WORLD) => {
            NameKind::GcgWorldLevel
        }
        LookupKey::GroupLink => NameKind::GroupLink,
        LookupKey::HideAndSeekMap => NameKind::HideAndSeekMap,
        LookupKey::HomeModule => NameKind::HomeModule,
        LookupKey::FishBait | LookupKey::Item => NameKind::Item,
        LookupKey::LevelTag => NameKind::LevelTag,
        LookupKey::MainQuest | LookupKey::Quest | LookupKey::RunningQuest => NameKind::Quest,
        LookupKey::CatchableMonster | LookupKey::Monster => NameKind::Monster,
        LookupKey::MonsterAffix => NameKind::MonsterAffix,
        LookupKey::MpPlay => NameKind::MpPlay,
        LookupKey::OpenState => NameKind::OpenState,
        LookupKey::ProductCard => NameKind::ProductCard,
        LookupKey::ProductMcoin => NameKind::ProductMcoin,
        LookupKey::RandTask => NameKind::RandTask,
        LookupKey::Scene => NameKind::Scene,
        LookupKey::ServerBuff => NameKind::ServerBuff,
        LookupKey::SlabDungeon => NameKind::SlabDungeon,
        LookupKey::DropTag
        | LookupKey::Fungus
        | LookupKey::FungusCultivate
        | LookupKey::GcgGuest
        | LookupKey::GcgLevel
        | LookupKey::Group
        | LookupKey::GroupConfig
        | LookupKey::GroupVar
        | LookupKey::IrodoriLevel
        | LookupKey::IrodoriTheme
        | LookupKey::Point
        | LookupKey::Suite
        | LookupKey::Talk
        | LookupKey::VintageHunt
        | LookupKey::Unknown => return None,
    };

    Some(kind)
}

/// Group keys are world state, so any id passes and the target checks it.
pub(super) fn has_row(lookup: &PackLookup<'_>, key: LookupKey, id: u32, cx: &LookupCx<'_>) -> bool {
    let pack = lookup.pack;
    match key {
        LookupKey::AbyssWarLevel => row(&pack.quest().abyss_war_levels, id),
        LookupKey::Activity => row(&pack.activity().activities, id),
        LookupKey::AmusementStage => row(&pack.activity().char_amusement.stages, id),
        LookupKey::Avatar => row(&pack.avatar().avatars, id),
        LookupKey::ChessMap => row(&pack.activity().chess.maps, id),
        LookupKey::DailyTask => row(&pack.quest().daily.tasks, id),
        LookupKey::Dungeon | LookupKey::FungusPlotDungeon | LookupKey::FungusTrainingDungeon => {
            row(&pack.dungeon().dungeons, id)
        }
        LookupKey::Effigy2Level => row(&pack.activity().effigy.v2_levels, id),
        LookupKey::EffigyChallenge => row(&pack.activity().effigy.challenges, id),
        LookupKey::ExpeditionPath => row(&pack.activity().expedition_paths, id),
        LookupKey::ExploreArea => row(&pack.exploration().explore_totals, id),
        LookupKey::Fungus => row(&pack.activity().fungus.fungus, id),
        LookupKey::FungusCultivate => row(&pack.activity().fungus.cultivates, id),
        LookupKey::Gadget | LookupKey::SpawnableGadget => row(&pack.gadget().gadgets, id),
        LookupKey::Gallery | LookupKey::RankedGallery => row(&pack.dungeon().galleries, id),
        LookupKey::GcgCard => row(&pack.gcg().cards, id),
        LookupKey::GcgChar => row(&pack.gcg().characters, id),
        LookupKey::GcgGuest => row(&pack.gcg().week_levels, id),
        LookupKey::GcgLevel => gcg_levels(pack, cx).is_none_or(|levels| levels.contains(&id)),
        LookupKey::GroupLink => row(&pack.exploration().group_link_bundles, id),
        LookupKey::HideAndSeekMap => row(&pack.activity().hide_and_seek.maps, id),
        LookupKey::HomeModule => row(&pack.home().modules, id),
        LookupKey::IrodoriLevel => row(&pack.activity().irodori_chess.levels, id),
        LookupKey::IrodoriTheme => row(&pack.activity().irodori_flower_themes, id),
        LookupKey::FishBait | LookupKey::Item => classify(pack, ItemId(id)).is_some(),
        LookupKey::LevelTag => row(&pack.scene().level_tags, id),
        LookupKey::MainQuest => row(&pack.quest().mains, id),
        LookupKey::CatchableMonster | LookupKey::Monster => row(&pack.monster().monsters, id),
        LookupKey::MonsterAffix => row(&pack.monster().affixes, id),
        LookupKey::MpPlay => row(&pack.dungeon().mp_play_matches, id),
        LookupKey::OpenState => row(&pack.avatar().open_states, id),
        LookupKey::Point => is_point(lookup, id, cx),
        LookupKey::ProductCard => row(&pack.shop().card_products, id),
        LookupKey::ProductMcoin => row(&pack.shop().mcoin_products, id),
        LookupKey::Quest | LookupKey::RunningQuest => row(&pack.quest().subs, id),
        LookupKey::RandTask => row(&pack.quest().rand_task.tasks, id),
        LookupKey::Scene => row(&pack.scene().scenes, id),
        LookupKey::ServerBuff => row(&pack.item().buffs, id),
        LookupKey::SlabDungeon => row(&pack.activity().slab.loop_dungeons, id),
        LookupKey::Talk => row(&pack.quest().talk.talks, id),
        LookupKey::VintageHunt => row(&pack.activity().vintage_hunts, id),
        LookupKey::DropTag
        | LookupKey::Group
        | LookupKey::GroupConfig
        | LookupKey::GroupVar
        | LookupKey::Suite
        | LookupKey::Unknown => true,
    }
}

/// Whether a narrowed key suggests `id`. Typed, it still resolves any row of its table.
pub(super) fn offers(pack: &ResourcePack, key: LookupKey, id: u32) -> bool {
    match key {
        LookupKey::Avatar => pack
            .avatar()
            .avatars
            .get(id.into())
            .is_some_and(AvatarRow::is_playable),
        LookupKey::CatchableMonster => !pack.monster().capture_tags(MonsterId(id)).is_empty(),
        LookupKey::FishBait => {
            let baits = &pack.gadget().fish_baits;
            baits.is_empty() || row(baits, id)
        }
        LookupKey::FungusPlotDungeon => row(&pack.activity().fungus.plot_dungeons, id),
        LookupKey::FungusTrainingDungeon => row(&pack.activity().fungus.training_dungeons, id),
        LookupKey::RankedGallery => pack.activity().ranked_match.level_of_gallery(id).is_some(),
        LookupKey::SpawnableGadget => pack
            .gadget()
            .gadgets
            .get(id.into())
            .is_some_and(|row| !CARRIED_GADGET_TYPES.contains(&row.gadget_type.as_str())),
        _ => true,
    }
}

/// The ids a key with no names completes by, none for named and group keys.
pub(super) fn ids(lookup: &PackLookup<'_>, key: LookupKey, cx: &LookupCx<'_>) -> Vec<u32> {
    let pack = lookup.pack;
    match key {
        LookupKey::Fungus => keys(&pack.activity().fungus.fungus),
        LookupKey::FungusCultivate => keys(&pack.activity().fungus.cultivates),
        LookupKey::GcgGuest => keys(&pack.gcg().week_levels),
        LookupKey::GcgLevel => gcg_levels(pack, cx).unwrap_or_default(),
        LookupKey::IrodoriLevel => keys(&pack.activity().irodori_chess.levels),
        LookupKey::IrodoriTheme => keys(&pack.activity().irodori_flower_themes),
        LookupKey::Point => points(lookup, cx),
        LookupKey::Talk => keys(&pack.quest().talk.talks),
        LookupKey::VintageHunt => keys(&pack.activity().vintage_hunts),
        _ => Vec::new(),
    }
}

/// What tells rows of one name apart: rarity, code name or type. Empty when nothing does.
pub(super) fn detail(pack: &ResourcePack, key: LookupKey, id: u32) -> String {
    match key {
        LookupKey::Avatar => pack
            .avatar()
            .avatars
            .get(id.into())
            .map_or_else(String::new, |row| {
                let icon = &row.icon_name;
                icon.strip_prefix(AVATAR_ICON_PREFIX)
                    .unwrap_or(icon)
                    .to_owned()
            }),
        LookupKey::Dungeon | LookupKey::FungusPlotDungeon | LookupKey::FungusTrainingDungeon => {
            pack.dungeon()
                .dungeons
                .get(id.into())
                .map_or_else(String::new, |row| row.dungeon_type.clone())
        }
        LookupKey::Gadget | LookupKey::SpawnableGadget => pack
            .gadget()
            .gadgets
            .get(id.into())
            .map_or_else(String::new, |row| row.gadget_type.clone()),
        LookupKey::FishBait | LookupKey::Item => {
            item_rank(pack, id).map_or_else(String::new, |rank| format!("{rank}-star"))
        }
        LookupKey::CatchableMonster | LookupKey::Monster => pack
            .monster()
            .monsters
            .get(id.into())
            .map_or_else(String::new, |row| row.monster_name.clone()),
        LookupKey::Scene => pack
            .scene()
            .scenes
            .get(id.into())
            .map_or_else(String::new, |row| row.scene_type.short_name().to_owned()),
        _ => String::new(),
    }
}

fn row<R: Row>(table: &Table<R>, id: u32) -> bool
where
    R::Key: From<u32>,
{
    table.contains(id.into())
}

fn keys<R: Row>(table: &Table<R>) -> Vec<u32>
where
    R::Key: Into<u32>,
{
    table.iter().map(|row| row.key().into()).collect()
}

/// Furniture has no rank, and a few rows leave theirs at 0.
fn item_rank(pack: &ResourcePack, id: u32) -> Option<u32> {
    let items = pack.item();
    let material = items.materials.get(id.into()).map(|row| row.rank_level);
    let relic = || items.reliquaries.get(id.into()).map(|row| row.rank_level);
    let weapon = || {
        pack.weapon()
            .weapons
            .get(id.into())
            .map(|row| row.rank_level)
    };

    material
        .or_else(relic)
        .or_else(weapon)
        .filter(|rank| *rank > 0)
}

/// Checked once the scene reads as one id; until then, any id passes.
fn is_point(lookup: &PackLookup<'_>, id: u32, cx: &LookupCx<'_>) -> bool {
    let Some(scene) = scene(lookup, cx) else {
        return true;
    };

    lookup
        .pack
        .scene()
        .points
        .get(&SceneId(scene))
        .is_some_and(|points| points.points.contains_key(&PointId(id)))
}

fn points(lookup: &PackLookup<'_>, cx: &LookupCx<'_>) -> Vec<u32> {
    let Some(scene) = scene(lookup, cx) else {
        return Vec::new();
    };

    let scene = lookup.pack.scene().points.get(&SceneId(scene));
    scene.map_or_else(Vec::new, |points| {
        points.points.keys().map(|id| id.0).collect()
    })
}

/// Reads the parsed scene, resolving the name a GM panel's `names` sends as typed.
fn scene(lookup: &PackLookup<'_>, cx: &LookupCx<'_>) -> Option<u32> {
    match cx.parsed.get(SCENE_ARG)? {
        ArgValue::Id(id) => Some(*id),
        ArgValue::Word(word) => match lookup.resolve(LookupKey::Scene, word, cx) {
            Resolved::One(id) => Some(id),
            _ => None,
        },
        _ => None,
    }
}

fn level_type(cx: &LookupCx<'_>) -> Option<GCGLevelType> {
    cx.parsed
        .str(LEVEL_TYPE_ARG)
        .ok()
        .and_then(gcg_level_type_of)
}

/// The duel level ids of the parsed level type, `None` for a type no table lists.
fn gcg_levels(pack: &ResourcePack, cx: &LookupCx<'_>) -> Option<Vec<u32>> {
    let gcg = pack.gcg();
    let mut levels: Vec<u32> = match level_type(cx)? {
        GCGLevelType::WORLD => gcg.world_levels.iter().map(|row| row.level_id).collect(),
        GCGLevelType::BOSS => gcg
            .boss_levels
            .iter()
            .flat_map(|row| [row.normal_level_id, row.hard_level_id])
            .collect(),
        GCGLevelType::CHARACTER => gcg
            .character_levels
            .iter()
            .flat_map(|row| {
                let gated = row.normal_level_list.iter().map(|gated| gated.level_id);
                gated.chain([row.normal_level_id, row.hard_level_id])
            })
            .collect(),
        GCGLevelType::QUEST => keys(&gcg.quest_levels),
        GCGLevelType::OTHER => keys(&gcg.other_levels),
        _ => return None,
    };

    // A boss or character without a hard level leaves its id at 0.
    levels.retain(|level| *level != 0);

    Some(levels)
}
