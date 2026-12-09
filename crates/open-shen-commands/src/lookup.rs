//! Domain arguments: ids and names the frontend resolves through the game's tables.

use serde::{Deserialize, Serialize};

use crate::args::Args;
use crate::player::PlayerSpec;

/// A table a `Lookup` argument resolves against.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LookupKey {
    AbyssWarLevel,
    Activity,
    AmusementStage,
    Avatar,
    ChessMap,
    DailyTask,
    Dungeon,
    Effigy2Level,
    EffigyChallenge,
    ExpeditionPath,
    ExploreArea,
    Fungus,
    FungusCultivate,
    Gadget,
    Gallery,
    GcgCard,
    GcgChar,
    GcgGuest,
    GcgLevel,
    GroupLink,
    HideAndSeekMap,
    HomeModule,
    IrodoriLevel,
    IrodoriTheme,
    Item,
    LevelTag,
    MainQuest,
    Monster,
    MonsterAffix,
    MpPlay,
    OpenState,
    ProductCard,
    ProductMcoin,
    Quest,
    RandTask,
    Scene,
    ServerBuff,
    SlabDungeon,
    Talk,
    VintageHunt,
}

impl LookupKey {
    /// The thing one row is, as messages name it: "No item is called ...".
    pub const fn noun(self) -> &'static str {
        self.nouns().0
    }

    pub const fn plural(self) -> &'static str {
        self.nouns().1
    }

    const fn nouns(self) -> (&'static str, &'static str) {
        match self {
            Self::AbyssWarLevel => ("abyss war level", "abyss war levels"),
            Self::Activity => ("activity", "activities"),
            Self::AmusementStage => ("amusement stage", "amusement stages"),
            Self::Avatar => ("avatar", "avatars"),
            Self::ChessMap => ("chess map", "chess maps"),
            Self::DailyTask => ("daily task", "daily tasks"),
            Self::Dungeon => ("dungeon", "dungeons"),
            Self::Effigy2Level => ("effigy level", "effigy levels"),
            Self::EffigyChallenge => ("effigy challenge", "effigy challenges"),
            Self::ExpeditionPath => ("expedition path", "expedition paths"),
            Self::ExploreArea => ("exploration area", "exploration areas"),
            Self::Fungus => ("fungus", "fungi"),
            Self::FungusCultivate => ("fungus cultivation", "fungus cultivations"),
            Self::Gadget => ("gadget", "gadgets"),
            Self::Gallery => ("gallery", "galleries"),
            Self::GcgCard => ("card", "cards"),
            Self::GcgChar => ("character card", "character cards"),
            Self::GcgGuest => ("card game guest", "card game guests"),
            Self::GcgLevel => ("card game level", "card game levels"),
            Self::GroupLink => ("group link", "group links"),
            Self::HideAndSeekMap => ("hide and seek map", "hide and seek maps"),
            Self::HomeModule => ("home module", "home modules"),
            Self::IrodoriLevel => ("Irodori level", "Irodori levels"),
            Self::IrodoriTheme => ("Irodori theme", "Irodori themes"),
            Self::Item => ("item", "items"),
            Self::LevelTag => ("level tag", "level tags"),
            Self::MainQuest => ("main quest", "main quests"),
            Self::Monster => ("monster", "monsters"),
            Self::MonsterAffix => ("monster affix", "monster affixes"),
            Self::MpPlay => ("multiplayer play", "multiplayer plays"),
            Self::OpenState => ("open state", "open states"),
            Self::ProductCard => ("card product", "card products"),
            Self::ProductMcoin => ("Genesis Crystal product", "Genesis Crystal products"),
            Self::Quest => ("quest", "quests"),
            Self::RandTask => ("random task", "random tasks"),
            Self::Scene => ("scene", "scenes"),
            Self::ServerBuff => ("server buff", "server buffs"),
            Self::SlabDungeon => ("slab dungeon", "slab dungeons"),
            Self::Talk => ("talk", "talks"),
            Self::VintageHunt => ("vintage hunt", "vintage hunts"),
        }
    }
}

/// Resolves and completes `Lookup` arguments; the game implements it over its pack.
pub trait Lookup {
    /// A name, or a decimal id to check against the table.
    fn resolve(&self, key: LookupKey, word: &str, cx: &LookupCx<'_>) -> Resolved;

    fn suggest(&self, key: LookupKey, prefix: &str, cx: &LookupCx<'_>) -> Vec<Candidate>;
}

pub struct LookupCx<'a> {
    /// The line's target as typed or remembered, before any expansion.
    pub target: Option<&'a PlayerSpec>,
    /// Every argument parsed before this one.
    pub parsed: &'a Args,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolved {
    One(u32),
    Many(Vec<Candidate>),
    None,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub id: u32,
    pub name: Box<str>,
    /// What tells two equal names apart: rarity, code name or type.
    pub detail: Box<str>,
}

impl Candidate {
    /// `Hilichurl, Hili_Wooden (21010101)`, or `Mora (202)` with no detail.
    pub fn label(&self) -> String {
        match self.detail.is_empty() {
            true => format!("{} ({})", self.name, self.id),
            false => format!("{}, {} ({})", self.name, self.detail, self.id),
        }
    }
}
