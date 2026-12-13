//! Domain arguments: ids and names the frontend resolves through the game's tables.

use open_shen_i18n::Locale;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::arg::args::Args;
use crate::arg::player::{PlayerSpec, is_decimal};

macro_rules! lookup_keys {
    ($($key:ident => $name:literal;)+) => {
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
        }
    };
}

lookup_keys! {
    AbyssWarLevel => "abyss_war_level";
    Activity => "activity";
    AmusementStage => "amusement_stage";
    Avatar => "avatar";
    CatchableMonster => "catchable_monster";
    ChessMap => "chess_map";
    DailyTask => "daily_task";
    DropTag => "drop_tag";
    Dungeon => "dungeon";
    Effigy2Level => "effigy2_level";
    EffigyChallenge => "effigy_challenge";
    ExpeditionPath => "expedition_path";
    ExploreArea => "explore_area";
    FishBait => "fish_bait";
    Fungus => "fungus";
    FungusCultivate => "fungus_cultivate";
    FungusPlotDungeon => "fungus_plot_dungeon";
    FungusTrainingDungeon => "fungus_training_dungeon";
    Gadget => "gadget";
    Gallery => "gallery";
    GcgCard => "gcg_card";
    GcgChar => "gcg_char";
    GcgGuest => "gcg_guest";
    GcgLevel => "gcg_level";
    Group => "group";
    GroupConfig => "group_config";
    GroupLink => "group_link";
    GroupVar => "group_var";
    HideAndSeekMap => "hide_and_seek_map";
    HomeModule => "home_module";
    IrodoriLevel => "irodori_level";
    IrodoriTheme => "irodori_theme";
    Item => "item";
    LevelTag => "level_tag";
    MainQuest => "main_quest";
    Monster => "monster";
    MonsterAffix => "monster_affix";
    MpPlay => "mp_play";
    OpenState => "open_state";
    Point => "point";
    ProductCard => "product_card";
    ProductMcoin => "product_mcoin";
    Quest => "quest";
    RandTask => "rand_task";
    RankedGallery => "ranked_gallery";
    RunningQuest => "running_quest";
    Scene => "scene";
    ServerBuff => "server_buff";
    SlabDungeon => "slab_dungeon";
    SpawnableGadget => "spawnable_gadget";
    Suite => "suite";
    Talk => "talk";
    VintageHunt => "vintage_hunt";
}

impl LookupKey {
    /// What `count` rows are, as messages name them: "No item is called ...".
    pub fn noun(self, locale: Locale, count: usize) -> String {
        let id = format!("commands-noun-{}", self.name().replace('_', "-"));

        locale.format(&id, &[("count", count.into())])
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
