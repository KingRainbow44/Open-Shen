//! Domain arguments: ids and names the frontend resolves through the game's tables.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::args::Args;
use crate::player::{PlayerSpec, is_decimal};

macro_rules! lookup_keys {
    ($($key:ident => $name:literal, $noun:literal, $plural:literal;)+) => {
        /// A table a `Lookup` argument resolves against.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum LookupKey {
            $($key,)+
            /// A key from a newer game this build lacks; any word passes as typed.
            Unknown,
        }

        impl LookupKey {
            pub const ALL: &[Self] = &[$(Self::$key),+];

            /// The wire name, which the tree hash reads too.
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$key => $name,)+
                    Self::Unknown => "unknown",
                }
            }

            const fn nouns(self) -> (&'static str, &'static str) {
                match self {
                    $(Self::$key => ($noun, $plural),)+
                    Self::Unknown => ("value", "values"),
                }
            }
        }
    };
}

lookup_keys! {
    AbyssWarLevel => "abyss_war_level", "abyss war level", "abyss war levels";
    Activity => "activity", "activity", "activities";
    AmusementStage => "amusement_stage", "amusement stage", "amusement stages";
    Avatar => "avatar", "avatar", "avatars";
    CatchableMonster => "catchable_monster", "monster", "monsters";
    ChessMap => "chess_map", "chess map", "chess maps";
    DailyTask => "daily_task", "daily task", "daily tasks";
    DropTag => "drop_tag", "drop tag", "drop tags";
    Dungeon => "dungeon", "dungeon", "dungeons";
    Effigy2Level => "effigy2_level", "effigy level", "effigy levels";
    EffigyChallenge => "effigy_challenge", "effigy challenge", "effigy challenges";
    ExpeditionPath => "expedition_path", "expedition path", "expedition paths";
    ExploreArea => "explore_area", "exploration area", "exploration areas";
    FishBait => "fish_bait", "fish bait", "fish baits";
    Fungus => "fungus", "fungus", "fungi";
    FungusCultivate => "fungus_cultivate", "fungus cultivation", "fungus cultivations";
    FungusPlotDungeon => "fungus_plot_dungeon", "fungus plot dungeon", "fungus plot dungeons";
    FungusTrainingDungeon => "fungus_training_dungeon", "fungus training dungeon",
        "fungus training dungeons";
    Gadget => "gadget", "gadget", "gadgets";
    Gallery => "gallery", "gallery", "galleries";
    GcgCard => "gcg_card", "card", "cards";
    GcgChar => "gcg_char", "character card", "character cards";
    GcgGuest => "gcg_guest", "card game guest", "card game guests";
    GcgLevel => "gcg_level", "card game level", "card game levels";
    Group => "group", "group", "groups";
    GroupConfig => "group_config", "group config", "group configs";
    GroupLink => "group_link", "group link", "group links";
    GroupVar => "group_var", "group variable", "group variables";
    HideAndSeekMap => "hide_and_seek_map", "hide and seek map", "hide and seek maps";
    HomeModule => "home_module", "home module", "home modules";
    IrodoriLevel => "irodori_level", "Irodori level", "Irodori levels";
    IrodoriTheme => "irodori_theme", "Irodori theme", "Irodori themes";
    Item => "item", "item", "items";
    LevelTag => "level_tag", "level tag", "level tags";
    MainQuest => "main_quest", "main quest", "main quests";
    Monster => "monster", "monster", "monsters";
    MonsterAffix => "monster_affix", "monster affix", "monster affixes";
    MpPlay => "mp_play", "multiplayer play", "multiplayer plays";
    OpenState => "open_state", "open state", "open states";
    Point => "point", "point", "points";
    ProductCard => "product_card", "card product", "card products";
    ProductMcoin => "product_mcoin", "Genesis Crystal product", "Genesis Crystal products";
    Quest => "quest", "quest", "quests";
    RandTask => "rand_task", "random task", "random tasks";
    RankedGallery => "ranked_gallery", "ranked match gallery", "ranked match galleries";
    RunningQuest => "running_quest", "quest", "quests";
    Scene => "scene", "scene", "scenes";
    ServerBuff => "server_buff", "server buff", "server buffs";
    SlabDungeon => "slab_dungeon", "slab dungeon", "slab dungeons";
    SpawnableGadget => "spawnable_gadget", "gadget", "gadgets";
    Suite => "suite", "suite", "suites";
    Talk => "talk", "talk", "talks";
    VintageHunt => "vintage_hunt", "vintage hunt", "vintage hunts";
}

impl LookupKey {
    /// The thing one row is, as messages name it: "No item is called ...".
    pub const fn noun(self) -> &'static str {
        self.nouns().0
    }

    pub const fn plural(self) -> &'static str {
        self.nouns().1
    }
}

impl Serialize for LookupKey {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for LookupKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        let known = Self::ALL.iter().find(|key| key.name() == name);

        Ok(known.copied().unwrap_or(Self::Unknown))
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
    /// A row keyed by name, such as a group variable or a drop tag.
    Word(Box<str>),
    Many(Vec<Candidate>),
    /// Nothing matched; `closest` feeds "Did you mean Mora (202)?".
    None {
        closest: Vec<Candidate>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

    /// Whether the name, quoted into a positional slot, resolves to this row alone.
    ///
    /// `named` says whether a bare word there reads as a named parameter.
    /// After `key=` no quote may open; only completion knows that context and checks it.
    pub fn reads_back(
        &self,
        lookup: &dyn Lookup,
        key: LookupKey,
        cx: &LookupCx<'_>,
        named: impl Fn(&str) -> bool,
    ) -> bool {
        // A decimal name reads as an id, quoted or not.
        let misread = is_decimal(&self.name) || named(&self.name);

        // A row the key leaves out, or one in another language, can claim the same name.
        !misread
            && match lookup.resolve(key, &self.name, cx) {
                Resolved::One(id) => id == self.id,
                Resolved::Word(_) => true,
                Resolved::Many(_) | Resolved::None { .. } => false,
            }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_reads_back_from_its_wire_name() {
        for key in LookupKey::ALL {
            let json = serde_json::to_value(key).unwrap();

            assert_eq!(json, key.name());
            assert_eq!(serde_json::from_value::<LookupKey>(json).unwrap(), *key);
        }
    }

    #[test]
    fn a_key_this_build_lacks_decodes_as_unknown() {
        let key: LookupKey = serde_json::from_str("\"furniture_suite\"").unwrap();

        assert_eq!(key, LookupKey::Unknown);
    }
}
