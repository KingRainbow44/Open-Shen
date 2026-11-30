use std::collections::hash_map::Entry;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Debug;
use std::hash::Hash;

use open_shen_ecs::prelude::*;
use open_shen_resources::{
    AchievementTables, AnimalCodexCountType, MonsterTables, PushTipsRow, ReliquaryCodexRow,
    ReliquaryRow, Table,
};
use open_shen_types::{ConfigId, EquipType, GroupId, ItemId, MainQuestId, MonsterId, SceneId};
use tracing::warn;

use super::types::{CodexInput, CodexType};

/// Official `CodexExcelConfigMgr` key maps: disused rows dropped, a repeated key keeps the first.
#[derive(Resource, Debug, Default)]
pub struct CodexIndex {
    by_describe: HashMap<u32, u32>,
    count_type: HashMap<u32, AnimalCodexCountType>,
    seen_active: HashSet<u32>,
    by_weapon: HashMap<ItemId, u32>,
    by_material: HashMap<ItemId, u32>,
    by_main_quest: HashMap<MainQuestId, u32>,
    by_view: HashMap<(SceneId, GroupId, ConfigId), u32>,
    by_push_tip: HashMap<u32, u32>,
    push_tip_of: HashMap<u32, u32>,
    /// A grouped tutorial entry to every entry of its push tip group.
    push_tip_groups: HashMap<u32, BTreeSet<u32>>,
    /// An artifact to the entry of its set and rank.
    by_reliquary: HashMap<ItemId, u32>,
    /// A `Reliquary` entry to every artifact row of its set and rank, with its slot.
    reliquary_pieces: HashMap<u32, Vec<(ItemId, EquipType)>>,
    known: HashSet<(CodexType, u32)>,
}

impl CodexIndex {
    pub fn build(tables: &AchievementTables, reliquaries: &Table<ReliquaryRow>) -> Self {
        let mut index = Self::default();
        let known = &mut index.known;
        for row in tables.animal_codex.iter().filter(|row| !row.is_disuse) {
            let key = row.describe_id;
            insert_first(
                &mut index.by_describe,
                known,
                CodexType::Animal,
                key,
                row.id,
            );
            index.count_type.insert(row.id, row.count_type);
            if row.is_seen_active {
                index.seen_active.insert(row.id);
            }
        }
        for row in tables.weapon_codex.iter().filter(|row| !row.is_disuse) {
            let key = row.weapon_id;
            insert_first(&mut index.by_weapon, known, CodexType::Weapon, key, row.id);
        }
        for row in tables.material_codex.iter().filter(|row| !row.is_disuse) {
            let key = row.material_id;
            insert_first(
                &mut index.by_material,
                known,
                CodexType::Material,
                key,
                row.id,
            );
        }
        for row in tables.quest_codex.iter().filter(|row| !row.is_disuse) {
            let key = row.parent_quest_id;
            insert_first(
                &mut index.by_main_quest,
                known,
                CodexType::Quest,
                key,
                row.id,
            );
        }
        for row in tables.view_codex.iter().filter(|row| !row.is_disuse) {
            let key = (row.scene_id, row.group_id, row.config_id);
            insert_first(&mut index.by_view, known, CodexType::View, key, row.id);
        }
        for row in tables.push_tips_codex.iter().filter(|row| !row.is_disuse) {
            let key = row.push_tip_id;
            insert_first(
                &mut index.by_push_tip,
                known,
                CodexType::Pushtips,
                key,
                row.id,
            );
            index.push_tip_of.insert(row.id, row.push_tip_id);
        }
        for row in tables.books_codex.iter().filter(|row| !row.is_disuse) {
            known.insert((CodexType::Books, row.id));
        }
        index.add_reliquaries(&tables.reliquary_codex, reliquaries);

        index
    }

    /// Official `getPushtipsGroupIdByCodexId` and `findCodexIdSetByPushtipsGroupId` in one map.
    pub fn with_push_tip_groups(mut self, tips: &Table<PushTipsRow>) -> Self {
        let mut groups: HashMap<u32, BTreeSet<u32>> = HashMap::new();
        for (&codex_id, &tip) in &self.push_tip_of {
            let group = tips.get(tip).map_or(0, |row| row.group_id);
            if group != 0 {
                groups.entry(group).or_default().insert(codex_id);
            }
        }

        for members in groups.into_values() {
            for &codex_id in &members {
                self.push_tip_groups.insert(codex_id, members.clone());
            }
        }
        self
    }

    /// The entries sharing a tutorial's recent list slot: its group, else itself.
    pub fn push_tip_group(&self, codex_id: u32) -> BTreeSet<u32> {
        let group = self.push_tip_groups.get(&codex_id).cloned();
        group.unwrap_or_else(|| BTreeSet::from([codex_id]))
    }

    /// Official `rewriteReliquaryConfig` keys, then every artifact row of each set and rank.
    fn add_reliquaries(&mut self, sets: &Table<ReliquaryCodexRow>, rows: &Table<ReliquaryRow>) {
        let mut by_suit = HashMap::new();
        for set in sets.iter().filter(|set| !set.is_disuse) {
            let key = (set.suit_id, set.level);
            insert_first(
                &mut by_suit,
                &mut self.known,
                CodexType::Reliquary,
                key,
                set.id,
            );
        }

        for row in rows.iter() {
            let Some(&codex_id) = by_suit.get(&(row.set_id, row.rank_level)) else {
                continue;
            };
            self.by_reliquary.insert(row.id, codex_id);
            let pieces = self.reliquary_pieces.entry(codex_id).or_default();
            pieces.push((row.id, row.equip_type));
        }
    }

    /// The entry an input unlocks; `WeaponPromoted` and `AnimalNetted` unlock nothing.
    pub fn unlock(&self, monsters: &MonsterTables, input: &CodexInput) -> Option<(CodexType, u32)> {
        let found = match *input {
            CodexInput::MonsterKilled { monster_id }
            | CodexInput::AnimalCaptured { monster_id }
            | CodexInput::FishCaught { monster_id } => {
                (CodexType::Animal, self.animal(monsters, monster_id)?)
            }
            CodexInput::AnimalSeen { monster_id } => {
                if !self.seen_active(monsters, monster_id) {
                    return None;
                }
                (CodexType::Animal, self.animal(monsters, monster_id)?)
            }
            CodexInput::ItemObtained { item } => self.obtained(item)?,
            CodexInput::WeaponPromoted { .. } | CodexInput::AnimalNetted { .. } => return None,
            CodexInput::MainQuestFinished { main_quest_id } => {
                (CodexType::Quest, *self.by_main_quest.get(&main_quest_id)?)
            }
            CodexInput::ViewpointUnlocked {
                scene_id,
                group_id,
                config_id,
            } => {
                let key = (scene_id, group_id, config_id);
                (CodexType::View, *self.by_view.get(&key)?)
            }
            CodexInput::PushTipsAdded { push_tip_id } => {
                (CodexType::Pushtips, *self.by_push_tip.get(&push_tip_id)?)
            }
            CodexInput::BookRead { codex_id } => {
                let known = self.knows(CodexType::Books, codex_id);
                known.then_some((CodexType::Books, codex_id))?
            }
        };

        Some(found)
    }

    /// Official `getCodexTypeAndIdByMaterialId` minus its books step, which an obtain ignores.
    fn obtained(&self, item: ItemId) -> Option<(CodexType, u32)> {
        let material = self
            .by_material
            .get(&item)
            .map(|&id| (CodexType::Material, id));
        let weapon = || self.weapon(item).map(|id| (CodexType::Weapon, id));
        let reliquary = || {
            self.by_reliquary
                .get(&item)
                .map(|&id| (CodexType::Reliquary, id))
        };
        material.or_else(weapon).or_else(reliquary)
    }

    /// Official `isReliquarySuitActive`: every slot the entry's set has at its rank was obtained.
    pub fn suit_complete(&self, codex_id: u32, obtained: impl Fn(ItemId) -> bool) -> bool {
        let Some(pieces) = self.reliquary_pieces.get(&codex_id) else {
            return false;
        };
        let needed: HashSet<EquipType> = pieces.iter().map(|&(_, slot)| slot).collect();
        let held: HashSet<EquipType> = pieces
            .iter()
            .filter(|&&(item, slot)| is_artifact_slot(slot) && obtained(item))
            .map(|&(_, slot)| slot)
            .collect();

        held.len() >= needed.len()
    }

    /// Official `recordAnimalCodex` reads the monster row's `describeId`, not its id's digits.
    pub fn animal(&self, monsters: &MonsterTables, monster_id: MonsterId) -> Option<u32> {
        let describe_id = monsters.monsters.get(monster_id)?.describe_id;
        self.by_describe.get(&describe_id).copied()
    }

    /// Official `onSeeEnvAnimal` gates on the creature describe id's entry, then records by row.
    fn seen_active(&self, monsters: &MonsterTables, monster_id: MonsterId) -> bool {
        monsters
            .creature_describe_id(monster_id)
            .and_then(|describe_id| self.by_describe.get(&describe_id))
            .is_some_and(|codex_id| self.seen_active.contains(codex_id))
    }

    pub fn weapon(&self, item: ItemId) -> Option<u32> {
        self.by_weapon.get(&item).copied()
    }

    pub fn count_type(&self, codex_id: u32) -> AnimalCodexCountType {
        self.count_type.get(&codex_id).copied().unwrap_or_default()
    }

    /// Official `isCodexIdValid` minus the disused rows, which official `init` drops too.
    pub fn knows(&self, kind: CodexType, codex_id: u32) -> bool {
        self.known.contains(&(kind, codex_id))
    }

    /// Official `findPushTipsCodexExcelConfig`: the push tip behind a tutorial entry.
    pub fn push_tip(&self, codex_id: u32) -> Option<u32> {
        self.push_tip_of.get(&codex_id).copied()
    }

    pub fn main_quests(&self) -> impl Iterator<Item = (MainQuestId, u32)> + '_ {
        self.by_main_quest.iter().map(|(&main, &id)| (main, id))
    }

    pub fn materials(&self) -> impl Iterator<Item = (ItemId, u32)> + '_ {
        self.by_material.iter().map(|(&item, &id)| (item, id))
    }
}

fn insert_first<K: Copy + Eq + Hash + Debug>(
    map: &mut HashMap<K, u32>,
    known: &mut HashSet<(CodexType, u32)>,
    kind: CodexType,
    key: K,
    codex_id: u32,
) {
    match map.entry(key) {
        Entry::Occupied(first) => {
            warn!(
                "{kind:?} codex {codex_id} repeats key {key:?} of {}, ignored",
                first.get()
            );
        }
        Entry::Vacant(slot) => {
            slot.insert(codex_id);
            known.insert((kind, codex_id));
        }
    }
}

/// Official `recordReliquarySuit` records no other slot, so a set needing one never completes.
fn is_artifact_slot(slot: EquipType) -> bool {
    matches!(
        slot,
        EquipType::Bracer
            | EquipType::Necklace
            | EquipType::Shoes
            | EquipType::Ring
            | EquipType::Dress
    )
}

pub(crate) fn init(world: &mut World, init: &WorldInit) {
    let data = &init.data;
    let index = CodexIndex::build(data.achievement(), &data.item().reliquaries)
        .with_push_tip_groups(&data.watcher().push_tips);
    world.insert_resource(index);
}

#[cfg(test)]
pub(crate) mod tests {
    use open_shen_resources::{
        AnimalCodexRow, AnimalDescribeRow, BooksCodexRow, MaterialCodexRow, MonsterDescribeRow,
        MonsterRow, PushTipsCodexRow, QuestCodexRow, ViewCodexRow, WeaponCodexRow,
    };

    use super::*;

    pub(crate) const SLIME: MonsterId = MonsterId(20_011_201);
    pub(crate) const SLIME_DESCRIBE: u32 = 112;
    pub(crate) const SLIME_CODEX: u32 = 20_011_201;
    /// An animal: its describe entry is its own monster id.
    pub(crate) const BIRD: MonsterId = MonsterId(28_010_101);
    pub(crate) const BIRD_CODEX: u32 = 28_010_101;
    pub(crate) const FISH: MonsterId = MonsterId(28_040_201);
    pub(crate) const FISH_CODEX: u32 = 28_040_201;
    /// Disused, so a kill of it unlocks nothing.
    pub(crate) const HILICHURL: MonsterId = MonsterId(21_010_101);
    const HILICHURL_DESCRIBE: u32 = 10101;
    /// Its `describeId` is not its id's digits 2 to 6, which name no describe row.
    const ARCHDEACON: MonsterId = MonsterId(22_100_101);
    const ARCHDEACON_DESCRIBE: u32 = 21_005;
    const ARCHDEACON_CODEX: u32 = 22_100_501;
    pub(crate) const SWORD: ItemId = ItemId(11_101);
    pub(crate) const SWORD_CODEX: u32 = 30_211_101;
    pub(crate) const ORE: ItemId = ItemId(104_011);
    pub(crate) const ORE_CODEX: u32 = 40_104_011;
    pub(crate) const MAIN_QUEST: MainQuestId = MainQuestId(351);
    pub(crate) const QUEST_CODEX: u32 = 10_010_001;
    pub(crate) const VIEW: (SceneId, GroupId, ConfigId) =
        (SceneId(3), GroupId(133_003_635), ConfigId(635_001));
    pub(crate) const VIEW_CODEX: u32 = 70_100_001;
    pub(crate) const TIP: u32 = 1002;
    pub(crate) const TIP_CODEX: u32 = 60_100_001;
    pub(crate) const BARE_TIP: u32 = 1003;
    pub(crate) const BARE_TIP_CODEX: u32 = 60_100_002;
    pub(crate) const PAID_TIP: u32 = 1004;
    pub(crate) const PAID_TIP_CODEX: u32 = 60_100_003;
    pub(crate) const UNWATCHED_TIP: u32 = 1005;
    pub(crate) const UNWATCHED_TIP_CODEX: u32 = 60_100_004;
    pub(crate) const UNREWARDED_TIP: u32 = 1006;
    pub(crate) const UNREWARDED_TIP_CODEX: u32 = 60_100_005;
    pub(crate) const BOOK_CODEX: u32 = 50_001_001;
    const DISUSED_BOOK_CODEX: u32 = 50_001_002;
    /// Set 10010 at rank 1 has the five slots; two bracers, as 7.2 has five of each.
    pub(crate) const SET_CODEX: u32 = 30_106_001;
    const SET: u32 = 10_010;
    pub(crate) const SET_RING: ItemId = ItemId(60_110);
    pub(crate) const SET_NECKLACE: ItemId = ItemId(60_120);
    pub(crate) const SET_DRESS: ItemId = ItemId(60_130);
    pub(crate) const SET_BRACER: ItemId = ItemId(60_140);
    pub(crate) const SET_OTHER_BRACER: ItemId = ItemId(60_141);
    pub(crate) const SET_SHOES: ItemId = ItemId(60_150);
    /// The same set's ring at rank 2, which has no entry.
    pub(crate) const RANK_2_RING: ItemId = ItemId(60_210);
    /// Set 15009 at rank 3 has circlets alone.
    const CIRCLET_CODEX: u32 = 30_108_303;
    const CIRCLET_SET: u32 = 15_009;
    const CIRCLET: ItemId = ItemId(83_330);
    /// The test pack's one main stat depot, so the artifacts can be granted.
    pub(crate) const RELIC_DEPOT: u32 = 9_000;

    fn animal(id: u32, describe_id: u32, count_type: AnimalCodexCountType) -> AnimalCodexRow {
        AnimalCodexRow {
            id,
            describe_id,
            count_type,
            ..AnimalCodexRow::default()
        }
    }

    pub(crate) fn codex_tables() -> AchievementTables {
        let animals = vec![
            animal(SLIME_CODEX, SLIME_DESCRIBE, AnimalCodexCountType::Kill),
            AnimalCodexRow {
                is_seen_active: true,
                ..animal(BIRD_CODEX, BIRD.0, AnimalCodexCountType::Capture)
            },
            animal(FISH_CODEX, FISH.0, AnimalCodexCountType::Fish),
            animal(
                ARCHDEACON_CODEX,
                ARCHDEACON_DESCRIBE,
                AnimalCodexCountType::Kill,
            ),
            AnimalCodexRow {
                is_disuse: true,
                ..animal(21_010_101, HILICHURL_DESCRIBE, AnimalCodexCountType::Kill)
            },
        ];
        let weapon = WeaponCodexRow {
            id: SWORD_CODEX,
            weapon_id: SWORD,
            is_disuse: false,
        };
        let material = MaterialCodexRow {
            id: ORE_CODEX,
            material_id: ORE,
            is_disuse: false,
        };
        let quest = QuestCodexRow {
            id: QUEST_CODEX,
            parent_quest_id: MAIN_QUEST,
            is_disuse: false,
        };
        let view = ViewCodexRow {
            id: VIEW_CODEX,
            scene_id: VIEW.0,
            group_id: VIEW.1,
            config_id: VIEW.2,
            is_disuse: false,
        };
        let tip = |id, push_tip_id| PushTipsCodexRow {
            id,
            push_tip_id,
            is_disuse: false,
        };
        let tips = vec![
            tip(TIP_CODEX, TIP),
            tip(BARE_TIP_CODEX, BARE_TIP),
            tip(PAID_TIP_CODEX, PAID_TIP),
            tip(UNWATCHED_TIP_CODEX, UNWATCHED_TIP),
            tip(UNREWARDED_TIP_CODEX, UNREWARDED_TIP),
        ];
        let book = |id, is_disuse| BooksCodexRow { id, is_disuse };
        let books = vec![book(BOOK_CODEX, false), book(DISUSED_BOOK_CODEX, true)];
        let set = |id, suit_id, level| ReliquaryCodexRow {
            id,
            suit_id,
            level,
            is_disuse: false,
        };
        let sets = vec![set(SET_CODEX, SET, 1), set(CIRCLET_CODEX, CIRCLET_SET, 3)];
        AchievementTables {
            animal_codex: Table::from_rows("animal", animals).unwrap(),
            weapon_codex: Table::from_rows("weapon", vec![weapon]).unwrap(),
            material_codex: Table::from_rows("material", vec![material]).unwrap(),
            quest_codex: Table::from_rows("quest", vec![quest]).unwrap(),
            view_codex: Table::from_rows("view", vec![view]).unwrap(),
            push_tips_codex: Table::from_rows("tips", tips).unwrap(),
            books_codex: Table::from_rows("books", books).unwrap(),
            reliquary_codex: Table::from_rows("sets", sets).unwrap(),
            ..AchievementTables::default()
        }
    }

    pub(crate) fn reliquary_rows() -> Vec<ReliquaryRow> {
        let relic = |id: ItemId, equip_type, set_id, rank_level| ReliquaryRow {
            id,
            equip_type,
            set_id,
            rank_level,
            main_prop_depot_id: RELIC_DEPOT,
            ..ReliquaryRow::default()
        };
        vec![
            relic(SET_RING, EquipType::Ring, SET, 1),
            relic(SET_NECKLACE, EquipType::Necklace, SET, 1),
            relic(SET_DRESS, EquipType::Dress, SET, 1),
            relic(SET_BRACER, EquipType::Bracer, SET, 1),
            relic(SET_OTHER_BRACER, EquipType::Bracer, SET, 1),
            relic(SET_SHOES, EquipType::Shoes, SET, 1),
            relic(RANK_2_RING, EquipType::Ring, SET, 2),
            relic(CIRCLET, EquipType::Dress, CIRCLET_SET, 3),
        ]
    }

    pub(crate) fn test_index() -> CodexIndex {
        let reliquaries = Table::from_rows("reliquaries", reliquary_rows()).unwrap();
        CodexIndex::build(&codex_tables(), &reliquaries)
    }

    pub(crate) fn monster_tables() -> MonsterTables {
        let monster = |id: MonsterId, describe_id| MonsterRow {
            id,
            describe_id,
            ..MonsterRow::default()
        };
        let describe = |id| MonsterDescribeRow {
            id,
            ..MonsterDescribeRow::default()
        };
        let animal = |id: MonsterId| AnimalDescribeRow { id: id.0 };
        MonsterTables {
            monsters: Table::from_rows(
                "monsters",
                vec![
                    monster(SLIME, SLIME_DESCRIBE),
                    monster(BIRD, BIRD.0),
                    monster(FISH, FISH.0),
                    monster(HILICHURL, HILICHURL_DESCRIBE),
                    monster(ARCHDEACON, ARCHDEACON_DESCRIBE),
                ],
            )
            .unwrap(),
            describes: Table::from_rows(
                "describes",
                vec![
                    describe(SLIME_DESCRIBE),
                    describe(HILICHURL_DESCRIBE),
                    describe(ARCHDEACON_DESCRIBE),
                ],
            )
            .unwrap(),
            animal_describes: Table::from_rows("animals", vec![animal(BIRD), animal(FISH)])
                .unwrap(),
            ..MonsterTables::default()
        }
    }

    fn unlock(input: CodexInput) -> Option<(CodexType, u32)> {
        test_index().unlock(&monster_tables(), &input)
    }

    #[test]
    fn grouped_tutorials_share_one_recent_slot_and_the_rest_keep_their_own() {
        let tip = |push_tips_id, group_id| PushTipsRow {
            push_tips_id,
            group_id,
            ..PushTipsRow::default()
        };
        let tips = vec![tip(TIP, 1), tip(BARE_TIP, 1), tip(PAID_TIP, 0)];
        let tips = Table::from_rows("push tips", tips).unwrap();

        let index = test_index().with_push_tip_groups(&tips);

        let shared = BTreeSet::from([TIP_CODEX, BARE_TIP_CODEX]);
        assert_eq!(index.push_tip_group(TIP_CODEX), shared);
        assert_eq!(index.push_tip_group(BARE_TIP_CODEX), shared);
        assert_eq!(
            index.push_tip_group(PAID_TIP_CODEX),
            BTreeSet::from([PAID_TIP_CODEX])
        );
    }

    #[test]
    fn a_monster_kill_maps_through_describe_id_to_its_animal_entry() {
        let killed = unlock(CodexInput::MonsterKilled { monster_id: SLIME });
        let caught = unlock(CodexInput::AnimalCaptured { monster_id: BIRD });

        assert_eq!(killed, Some((CodexType::Animal, SLIME_CODEX)));
        assert_eq!(caught, Some((CodexType::Animal, BIRD_CODEX)));
        let index = test_index();
        assert_eq!(index.count_type(FISH_CODEX), AnimalCodexCountType::Fish);
    }

    #[test]
    fn a_kill_reads_the_monster_row_s_describe_id_not_its_id_digits() {
        let killed = unlock(CodexInput::MonsterKilled {
            monster_id: ARCHDEACON,
        });
        let unknown = unlock(CodexInput::MonsterKilled {
            monster_id: MonsterId(22_100_102),
        });

        assert_eq!(killed, Some((CodexType::Animal, ARCHDEACON_CODEX)));
        assert_eq!(unknown, None);
    }

    #[test]
    fn a_seen_animal_unlocks_only_a_seen_active_entry() {
        let seen = unlock(CodexInput::AnimalSeen { monster_id: BIRD });
        let fish = unlock(CodexInput::AnimalSeen { monster_id: FISH });

        assert_eq!(seen, Some((CodexType::Animal, BIRD_CODEX)));
        assert_eq!(fish, None);
    }

    #[test]
    fn a_material_maps_before_a_weapon() {
        let ore = unlock(CodexInput::ItemObtained { item: ORE });
        let sword = unlock(CodexInput::ItemObtained { item: SWORD });
        let promoted = unlock(CodexInput::WeaponPromoted {
            item: SWORD,
            promote_level: 2,
        });

        assert_eq!(ore, Some((CodexType::Material, ORE_CODEX)));
        assert_eq!(sword, Some((CodexType::Weapon, SWORD_CODEX)));
        assert_eq!(promoted, None);
        assert_eq!(unlock(CodexInput::ItemObtained { item: ItemId(1) }), None);
    }

    #[test]
    fn disused_rows_are_not_indexed() {
        let index = test_index();

        let killed = index.unlock(
            &monster_tables(),
            &CodexInput::MonsterKilled {
                monster_id: HILICHURL,
            },
        );

        assert_eq!(killed, None);
        assert!(!index.knows(CodexType::Animal, 21_010_101));
        assert!(index.knows(CodexType::Animal, SLIME_CODEX));
        assert!(!index.knows(CodexType::Weapon, SLIME_CODEX));
    }

    #[test]
    fn a_viewpoint_is_keyed_by_scene_group_and_config() {
        let (scene_id, group_id, config_id) = VIEW;

        let found = unlock(CodexInput::ViewpointUnlocked {
            scene_id,
            group_id,
            config_id,
        });
        let other_scene = unlock(CodexInput::ViewpointUnlocked {
            scene_id: SceneId(5),
            group_id,
            config_id,
        });

        assert_eq!(found, Some((CodexType::View, VIEW_CODEX)));
        assert_eq!(other_scene, None);
        let quest = unlock(CodexInput::MainQuestFinished {
            main_quest_id: MAIN_QUEST,
        });
        assert_eq!(quest, Some((CodexType::Quest, QUEST_CODEX)));
        let tip = unlock(CodexInput::PushTipsAdded { push_tip_id: TIP });
        assert_eq!(tip, Some((CodexType::Pushtips, TIP_CODEX)));
    }

    #[test]
    fn a_read_book_unlocks_only_a_live_books_entry() {
        let read = |codex_id| unlock(CodexInput::BookRead { codex_id });

        assert_eq!(read(BOOK_CODEX), Some((CodexType::Books, BOOK_CODEX)));
        assert_eq!(read(DISUSED_BOOK_CODEX), None);
        assert_eq!(read(4242), None);
    }

    #[test]
    fn an_artifact_maps_through_its_set_and_rank_to_its_entry() {
        let obtained = |item| unlock(CodexInput::ItemObtained { item });

        assert_eq!(
            obtained(SET_OTHER_BRACER),
            Some((CodexType::Reliquary, SET_CODEX))
        );
        assert_eq!(
            obtained(CIRCLET),
            Some((CodexType::Reliquary, CIRCLET_CODEX))
        );
        assert_eq!(obtained(RANK_2_RING), None);
        assert!(test_index().knows(CodexType::Reliquary, SET_CODEX));
    }

    #[test]
    fn a_set_completes_once_every_slot_of_its_rank_was_obtained() {
        let index = test_index();
        let rank_2_ring = [
            RANK_2_RING,
            SET_NECKLACE,
            SET_DRESS,
            SET_OTHER_BRACER,
            SET_SHOES,
        ];
        let five = [
            SET_RING,
            SET_NECKLACE,
            SET_DRESS,
            SET_OTHER_BRACER,
            SET_SHOES,
        ];

        let without_ring = index.suit_complete(SET_CODEX, |item| rank_2_ring.contains(&item));
        let with_five = index.suit_complete(SET_CODEX, |item| five.contains(&item));

        assert!(!without_ring);
        assert!(with_five);
        assert!(!index.suit_complete(BOOK_CODEX, |_| true));
    }

    #[test]
    fn a_set_whose_rows_have_one_slot_completes_with_one_piece() {
        let index = test_index();

        let complete = index.suit_complete(CIRCLET_CODEX, |item| item == CIRCLET);

        assert!(complete);
        assert!(!index.suit_complete(CIRCLET_CODEX, |_| false));
    }
}
