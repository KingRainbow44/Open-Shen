//! Monster summons and the summoner's tag table.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::ability_invoke_entry::AbilityData;
use open_shen_proto::game::{
    MonsterBornType, MonsterSummonTagNotify, SceneEntityInfo, ServantInfo, Vector,
    scene_entity_info,
};
use open_shen_resources::{ActionParams, ConfigAction, SummonParams, SummonTag};
use open_shen_types::{EntityId, Vec3};
use open_shen_world_ability::{ExecCtx, ExecError};
use open_shen_world_scene::aoi::viewers_of;
use open_shen_world_scene::authority::{Authority, AuthoritySeed};
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::movement::{valid_pos, valid_rot};
use tracing::debug;

use crate::ability::{MEET, handed_values, owner_group_vision};
use crate::gadget::Gadget;
use crate::monster::{Monster, MonsterSpawn, spawn_monster_as};

/// Each configured tag's cap and the summons it holds.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct SummonSlots(BTreeMap<u32, SummonSlot>);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SummonSlot {
    pub max: u32,
    pub summons: BTreeSet<Entity>,
}

impl SummonSlots {
    /// A tag listed twice keeps the later cap.
    pub fn from_tags(tags: &[SummonTag]) -> Self {
        let slots = tags.iter().map(|tag| {
            let slot = SummonSlot { max: tag.max_num, summons: BTreeSet::new() };
            (tag.summon_tag, slot)
        });

        Self(slots.collect())
    }

    /// Every configured tag with its count, zero included.
    pub fn counts(&self) -> BTreeMap<u32, u32> {
        self.0
            .iter()
            .map(|(tag, slot)| (*tag, slot.summons.len() as u32))
            .collect()
    }

    /// An unconfigured tag holds none.
    fn has_room(&self, tag: u32) -> bool {
        self.0
            .get(&tag)
            .is_some_and(|slot| (slot.summons.len() as u32) < slot.max)
    }
}

/// On a monster another summoned.
///
/// It dies with `summoner`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summoned {
    pub summoner: Entity,
    pub alive_by_owner: bool,
    /// The summoner's slot it fills.
    pub tag: u32,
    /// The entity whose ability summoned it.
    pub master: EntityId,
    pub born_slot_index: u32,
}

/// Overwritten on the death, so only the HP drops honour it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct BanAllDrop;

/// Summons a monster.
///
/// 7.2 hides `hasDrop` and `isElite`, so both read false there.
pub(crate) fn summon(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::Summon(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };

    let Some(summoner) = summoner_of(world, ctx) else {
        debug!("{}: Summon without a monster to summon for", ctx.entity);
        return Ok(());
    };

    let Some((scene, pos, rot)) = checked_place(world, ctx, summoner, params) else {
        return Ok(());
    };

    let level = world
        .get::<Monster>(summoner)
        .map_or(0, |monster| monster.level);
    let entity = spawn_link(world, ctx, summoner, params);
    let values = handed_values(world, ctx, action, &params.start_values);
    world.entity_mut(entity).insert(values);
    let spawn = MonsterSpawn {
        entity: Some(entity),
        scene,
        monster_id: params.monster_id,
        pos,
        rot,
        level: level.saturating_add_signed(params.level_delta).max(1),
        born: MonsterBornType::DEFAULT,
        script: None,
        affixes: &params.affix_list,
        is_elite: params.is_elite,
    };

    let sight_owner = params.sight_group_with_owner.then_some(summoner);
    let summon = match spawn_monster_as(world, spawn, MEET, sight_owner) {
        Ok(summon) => summon,
        Err(error) => {
            world.despawn(entity);
            debug!("{summoner}: Summon failed: {error}");

            return Ok(());
        }
    };

    book_summon(world, summoner, summon, params);

    Ok(())
}

/// The bare entity a summon spawns onto, with its summoner's vision and authority seed.
fn spawn_link(world: &mut World, ctx: &ExecCtx, summoner: Entity, params: &SummonParams) -> Entity {
    let link = summoned(world, ctx, summoner, params);
    let entity = world.spawn(link).id();
    if let Some(vision) = owner_group_vision(world, summoner) {
        world.entity_mut(entity).insert(vision);
    }

    if let Some(held) = world.get::<Authority>(summoner).copied() {
        world.entity_mut(entity).insert(AuthoritySeed(held.0));
    }

    entity
}

/// Bans the drop if asked, fills the summoner's slot and tells the client the counts.
fn book_summon(world: &mut World, summoner: Entity, summon: Entity, params: &SummonParams) {
    if !params.has_drop {
        world.entity_mut(summon).insert(BanAllDrop);
    }

    if let Some(mut slots) = world.get_mut::<SummonSlots>(summoner) {
        let slot = slots.0.entry(params.summon_tag).or_default();
        slot.summons.insert(summon);
    }

    notify_counts(world, summoner);
}

/// The scene and place a summon lands at, `None` when it is full, sceneless or refused.
fn checked_place(
    world: &World,
    ctx: &ExecCtx,
    summoner: Entity,
    params: &SummonParams,
) -> Option<(Entity, Vec3, Vec3)> {
    let has_room = world
        .get::<SummonSlots>(summoner)
        .is_some_and(|slots| slots.has_room(params.summon_tag));
    if !has_room {
        debug!("{summoner}: no room for summon tag {}", params.summon_tag);
        return None;
    }

    let scene = world.get::<InScene>(ctx.target).map(|at| at.scene)?;
    let Some((pos, rot)) = payload_place(ctx.payload) else {
        debug!("{}: Summon without its payload", ctx.entity);
        return None;
    };

    if !valid_pos(world, scene, pos) || !valid_rot(rot) {
        debug!("{}: Summon at {pos:?} turned {rot:?} refused", ctx.entity);
        return None;
    }

    Some((scene, pos, rot))
}

/// A monster target, else the ability's own monster for a target gadget with an owner.
fn summoner_of(world: &World, ctx: &ExecCtx) -> Option<Entity> {
    if world.get::<Monster>(ctx.target).is_some() {
        return Some(ctx.target);
    }
    let owned_gadget = world
        .get::<Gadget>(ctx.target)
        .is_some_and(|gadget| gadget.owner.is_some());
    let own_monster = world.get::<Monster>(ctx.entity).is_some();

    (owned_gadget && own_monster).then_some(ctx.entity)
}

fn summoned(world: &World, ctx: &ExecCtx, summoner: Entity, params: &SummonParams) -> Summoned {
    let master = world
        .get::<InScene>(ctx.entity)
        .map_or(EntityId::from_raw(0), |at| at.id);
    Summoned {
        summoner,
        alive_by_owner: params.alive_by_owner,
        tag: params.summon_tag,
        master,
        born_slot_index: params.born_slot_index,
    }
}

/// Runs on the summoner of a dying summon.
pub(crate) fn on_summon_died(world: &mut World, summon: Entity) {
    let Some(link) = world.get::<Summoned>(summon).copied() else {
        return;
    };

    let Some(mut slots) = world.get_mut::<SummonSlots>(link.summoner) else {
        return;
    };

    if let Some(slot) = slots.0.get_mut(&link.tag) {
        slot.summons.remove(&summon);
    }

    notify_counts(world, link.summoner);
}

/// Sends `MonsterSummonTagNotify` to the summoner's viewers.
fn notify_counts(world: &mut World, summoner: Entity) {
    let (Some(in_scene), Some(slots)) = (
        world.get::<InScene>(summoner),
        world.get::<SummonSlots>(summoner),
    ) else {
        return;
    };

    let notify = MonsterSummonTagNotify {
        monster_entity_id: in_scene.id.raw(),
        summon_tag_map: slots.counts(),
        ..MonsterSummonTagNotify::default()
    };

    let viewers = viewers_of(world, summoner);
    if !viewers.is_empty() {
        send(world, Recipient::Players(viewers), notify);
    }
}

/// Runs after the monster's own info: the summon and summoner fields.
pub(crate) fn summon_info(world: &World, entity: Entity, info: &mut SceneEntityInfo) {
    let Some(scene_entity_info::Entity::Monster(monster)) = &mut info.entity else {
        return;
    };

    if let Some(slots) = world.get::<SummonSlots>(entity) {
        monster.summon_tag_map = slots.counts();
    }

    let Some(link) = world.get::<Summoned>(entity) else {
        return;
    };

    monster.owner_entity_id = world
        .get::<InScene>(link.summoner)
        .map_or(0, |at| at.id.raw());
    monster.summoned_tag = link.tag;
    // Nothing is written while both are zero.
    if link.master.raw() == 0 && link.born_slot_index == 0 {
        return;
    }

    let servant = ServantInfo {
        master_entity_id: link.master.raw(),
        born_slot_index: link.born_slot_index,
        ..ServantInfo::default()
    };

    let ai_info = info
        .entity_authority_info
        .as_mut()
        .and_then(|authority| authority.ai_info.as_mut());
    if let Some(ai_info) = ai_info {
        ai_info.servant_info = Some(servant);
    }
}

/// The position and rotation the client put in the action.
fn payload_place(payload: &AbilityData) -> Option<(Vec3, Vec3)> {
    let AbilityData::AbilityActionSummon(summon) = payload else {
        return None;
    };
    let vec3 = |vector: Option<&Vector>| {
        vector.map_or(Vec3::ZERO, |vector| Vec3::new(vector.x, vector.y, vector.z))
    };

    Some((vec3(summon.pos.as_ref()), vec3(summon.rot.as_ref())))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_proto::game::{
        AbilityActionSummon, EntityAuthorityChangeNotify, MonsterBornType, MonsterSummonTagNotify,
        SceneEntityAppearNotify, SceneMonsterInfo, ServantInfo, Vector, VisionType,
        scene_entity_info,
    };
    use open_shen_resources::SummonParams;
    use open_shen_resources::{
        ActionKind, ActionParams, ActionTarget, ConfigTypeName, DynamicFloat,
    };
    use open_shen_types::{MonsterId, Vec3};
    use open_shen_world_ability::{InstancedAbilityId, ServerGlobalValues, key_hash};
    use open_shen_world_combat::{CreatureDied, HpReason};
    use open_shen_world_group::spawn::RemoveMode;
    use open_shen_world_scene::aoi::{GroupVisionType, SceneSight, Visibility};
    use open_shen_world_scene::authority::{Authority, force_authority};
    use open_shen_world_scene::entity::Transform;
    use open_shen_world_scene::ids::InScene;
    use open_shen_world_scene::peer::peer_of;

    use super::*;
    use crate::monster::death::kill_monster;
    use crate::monster::{Monster, remove_member};
    use crate::testing::{GUEST, HILI, Harness, OWNER, SLIME, pack, with_summon_tags};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const AHEAD: Vec3 = Vec3::new(153.0, 1.0, 151.0);
    const TAG: u32 = 20010101;

    fn camp() -> String {
        format!(
            "monsters = {{ {{ config_id = 1, monster_id = {HILI}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 10 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, rand_weight = 100 }} }}\n"
        )
    }

    struct Fixture {
        harness: Harness,
        summoner: Entity,
    }

    fn fixture(max_num: u32) -> Fixture {
        let mut data = pack();
        with_summon_tags(&mut data, vec![SummonTag { summon_tag: TAG, max_num }]);
        let source = camp();
        let mut harness = Harness::with_data(&[(7, AT, source.as_str())], data);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let summoner = harness.monster(group, 1).expect("spawned by the builder");
        harness.give_hp(summoner, 100.0);
        harness.sent::<SceneEntityAppearNotify>();

        Fixture { harness, summoner }
    }

    fn action(edit: impl FnOnce(&mut SummonParams)) -> ConfigAction {
        let mut params = SummonParams {
            monster_id: SLIME,
            summon_tag: TAG,
            born_slot_index: 2,
            level_delta: 3,
            has_drop: true,
            ..SummonParams::default()
        };
        edit(&mut params);

        ConfigAction {
            kind: ActionKind::Summon,
            type_name: ConfigTypeName("Summon".into()),
            target: ActionTarget::SelfEntity,
            predicates: Vec::new(),
            params: ActionParams::Summon(Box::new(params)),
        }
    }

    fn vector(at: Vec3) -> Vector {
        Vector { x: at.x, y: at.y, z: at.z, ..Vector::default() }
    }

    fn payload(pos: Vec3, rot: Vec3) -> AbilityData {
        AbilityData::AbilityActionSummon(AbilityActionSummon {
            pos: Some(vector(pos)),
            rot: Some(vector(rot)),
            ..AbilityActionSummon::default()
        })
    }

    impl Fixture {
        fn run(&mut self, target: Entity, action: &ConfigAction, payload: &AbilityData) {
            let ctx = ExecCtx {
                entity: self.summoner,
                caster: self.summoner,
                target,
                ability: InstancedAbilityId(1),
                modifier: None,
                payload,
                sender: None,
            };
            summon(&mut self.harness.world, &ctx, action).unwrap();
            self.harness.settle();
        }

        fn summon(&mut self, action: &ConfigAction) {
            let summoner = self.summoner;
            self.run(summoner, action, &payload(AHEAD, Vec3::ZERO));
        }

        fn summons(&mut self) -> Vec<Entity> {
            let world = &mut self.harness.world;
            let mut query = world.query::<(Entity, &Summoned, &InScene)>();

            query.iter(world).map(|(entity, _, _)| entity).collect()
        }

        fn tag_notifies(&mut self) -> Vec<MonsterSummonTagNotify> {
            let sent = self.harness.sent::<MonsterSummonTagNotify>();
            sent.into_iter().map(|(_, notify)| notify).collect()
        }

        fn counts(&self) -> BTreeMap<u32, u32> {
            let slots = self.harness.world.get::<SummonSlots>(self.summoner);
            slots.map(SummonSlots::counts).unwrap_or_default()
        }
    }

    fn monster_info(appear: &SceneEntityAppearNotify) -> SceneMonsterInfo {
        match &appear.entity_list[0].entity {
            Some(scene_entity_info::Entity::Monster(monster)) => monster.clone(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_summon_starts_with_the_values_its_summoner_hands_it() {
        let mut fixture = fixture(2);
        let shadow = ("SGV_Shadow".to_owned(), DynamicFloat::Const(4.0));

        fixture.summon(&action(|params| params.start_values = [shadow].into()));

        let summon = fixture.summons()[0];
        let values = fixture.harness.world.get::<ServerGlobalValues>(summon);
        assert_eq!(values.unwrap().get(key_hash("SGV_Shadow")), Some(4.0));
    }

    #[test]
    fn a_summon_appears_at_the_payload_naming_its_summoner_and_tag() {
        let mut fixture = fixture(2);
        let summoner = fixture.summoner;
        let rot = Vec3::new(0.0, 45.0, 0.0);

        fixture.run(summoner, &action(|_| {}), &payload(AHEAD, rot));

        let summons = fixture.summons();
        assert_eq!(summons.len(), 1);
        let summon = summons[0];
        let world = &fixture.harness.world;
        let monster = world.get::<Monster>(summon).unwrap();
        assert_eq!(monster.monster_id, SLIME);
        assert_eq!(monster.level, 13);
        assert_eq!(monster.born, MonsterBornType::DEFAULT);
        let at = world.get::<Transform>(summon).unwrap();
        assert_eq!((at.pos, at.rot), (AHEAD, rot));
        let authority = world.get::<Authority>(summon);
        assert_eq!(authority, world.get::<Authority>(summoner));

        let appeared = fixture.harness.sent::<SceneEntityAppearNotify>();
        assert_eq!(appeared.len(), 1);
        let appear = &appeared[0].1;
        assert_eq!(appear.appear_type, VisionType::MEET);
        let summoner_id = fixture.harness.entity_id(summoner).raw();
        let info = monster_info(appear);
        assert_eq!(info.owner_entity_id, summoner_id);
        assert_eq!(info.summoned_tag, TAG);
        let authority = appear.entity_list[0]
            .entity_authority_info
            .as_ref()
            .unwrap();
        let servant = ServantInfo {
            master_entity_id: summoner_id,
            born_slot_index: 2,
            ..ServantInfo::default()
        };

        let ai = authority.ai_info.as_ref().unwrap();
        assert_eq!(ai.servant_info, Some(servant));

        let notifies = fixture.tag_notifies();
        assert_eq!(notifies.len(), 1);
        assert_eq!(notifies[0].monster_entity_id, summoner_id);
        assert_eq!(notifies[0].summon_tag_map, BTreeMap::from([(TAG, 1)]));
    }

    #[test]
    fn a_guest_held_summoners_summon_appears_held_by_the_guest_unannounced() {
        let mut fixture = fixture(2);
        let summoner = fixture.summoner;
        fixture.harness.add_guest();
        let scene = fixture.harness.big_world();
        fixture
            .harness
            .enter(GUEST, scene, Vec3::new(140.0, 0.0, 150.0));
        let guest_peer = peer_of(&fixture.harness.world, GUEST).unwrap();
        assert!(force_authority(
            &mut fixture.harness.world,
            summoner,
            guest_peer
        ));
        fixture.harness.sent::<SceneEntityAppearNotify>();
        fixture.harness.sent::<EntityAuthorityChangeNotify>();

        fixture.summon(&action(|_| {}));
        fixture.harness.tick();

        let appeared = fixture.harness.sent::<SceneEntityAppearNotify>();
        let shown: Vec<u32> = appeared
            .iter()
            .map(|(_, appear)| monster_info(appear).authority_peer_id)
            .collect();
        assert_eq!(shown, [guest_peer.0, guest_peer.0]);
        let summon = fixture.summons()[0];
        let held = fixture.harness.world.get::<Authority>(summon);
        assert_eq!(held, Some(&Authority(guest_peer)));
        let changes = fixture.harness.sent::<EntityAuthorityChangeNotify>();
        assert!(changes.is_empty());
    }

    #[test]
    fn a_summon_with_its_owners_sight_group_is_seen_exactly_with_the_summoner() {
        let mut fixture = fixture(2);
        let summoner = fixture.summoner;

        fixture.summon(&action(|params| params.sight_group_with_owner = true));
        let grouped = fixture.summons()[0];
        fixture.summon(&action(|_| {}));

        let summons = fixture.summons();
        let ranged = summons.iter().find(|summon| **summon != grouped).unwrap();
        let world = &fixture.harness.world;
        let seen = world.get::<Visibility>(grouped);
        assert_eq!(seen, Some(&Visibility::WithOwner(summoner)));
        let seen = world.get::<Visibility>(*ranged);
        assert!(matches!(seen, Some(Visibility::Range(_))), "{seen:?}");
    }

    #[test]
    fn a_summon_takes_its_summoners_group_vision_type() {
        let mut fixture = fixture(1);
        let summoner = fixture.summoner;
        let world = &mut fixture.harness.world;
        world.entity_mut(summoner).insert(GroupVisionType(9));

        fixture.summon(&action(|_| {}));

        let summon = fixture.summons()[0];
        let scene = fixture.harness.big_world();
        let sight = fixture.harness.world.get::<SceneSight>(scene).unwrap();
        assert_eq!(sight.group_vision_type(summon), 9);
    }

    #[test]
    fn the_summoners_appear_lists_every_configured_tag_with_its_count() {
        let mut fixture = fixture(2);
        let summoner = fixture.summoner;
        assert_eq!(fixture.counts(), BTreeMap::from([(TAG, 0)]));

        fixture.summon(&action(|_| {}));

        let mut info = SceneEntityInfo {
            entity: Some(scene_entity_info::Entity::Monster(
                SceneMonsterInfo::default(),
            )),
            ..SceneEntityInfo::default()
        };

        summon_info(&fixture.harness.world, summoner, &mut info);
        let Some(scene_entity_info::Entity::Monster(monster)) = info.entity else {
            panic!("no monster info");
        };

        assert_eq!(monster.summon_tag_map, BTreeMap::from([(TAG, 1)]));
        assert_eq!(monster.owner_entity_id, 0);
    }

    #[test]
    fn a_full_or_unconfigured_tag_summons_nothing() {
        let mut fixture = fixture(1);

        fixture.summon(&action(|_| {}));
        fixture.summon(&action(|_| {}));
        fixture.summon(&action(|params| params.summon_tag = TAG + 1));

        assert_eq!(fixture.summons().len(), 1);
        assert_eq!(fixture.counts(), BTreeMap::from([(TAG, 1)]));
    }

    #[test]
    fn summon_needs_a_monster_host_a_payload_and_a_valid_place() {
        let mut fixture = fixture(4);
        let summoner = fixture.summoner;
        let avatar = {
            let player = fixture.harness.player(OWNER);
            open_shen_world_scene::team::current_avatar(&fixture.harness.world, player).unwrap()
        };

        let summon = action(|_| {});

        fixture.run(avatar, &summon, &payload(AHEAD, Vec3::ZERO));
        fixture.run(summoner, &summon, &AbilityData::default());
        let outside = Vec3::new(-5000.0, 0.0, 0.0);
        fixture.run(summoner, &summon, &payload(outside, Vec3::ZERO));
        let turned = Vec3::new(400.0, 0.0, 0.0);
        fixture.run(summoner, &summon, &payload(AHEAD, turned));
        let unknown = action(|params| params.monster_id = MonsterId(1));
        fixture.run(summoner, &unknown, &payload(AHEAD, Vec3::ZERO));

        assert!(fixture.summons().is_empty());
        assert_eq!(fixture.counts(), BTreeMap::from([(TAG, 0)]));
    }

    #[test]
    fn a_summon_without_drops_is_banned_from_them() {
        let mut fixture = fixture(2);

        fixture.summon(&action(|params| params.has_drop = false));
        let dropless = fixture.summons()[0];
        fixture.summon(&action(|_| {}));

        let summons = fixture.summons();
        let dropping = summons.iter().find(|summon| **summon != dropless).unwrap();
        let world = &fixture.harness.world;
        assert!(world.get::<BanAllDrop>(dropless).is_some());
        assert!(world.get::<BanAllDrop>(*dropping).is_none());
    }

    #[test]
    fn an_elite_summon_spawns_elite() {
        let mut fixture = fixture(2);

        fixture.summon(&action(|params| params.is_elite = true));
        let elite = fixture.summons()[0];
        fixture.summon(&action(|_| {}));

        let summons = fixture.summons();
        let plain = summons.iter().find(|summon| **summon != elite).unwrap();
        let world = &fixture.harness.world;
        assert!(world.get::<Monster>(elite).unwrap().is_elite);
        assert!(!world.get::<Monster>(*plain).unwrap().is_elite);
    }

    #[test]
    fn a_summon_never_drops_below_level_one() {
        let mut fixture = fixture(2);

        fixture.summon(&action(|params| params.level_delta = -50));

        let summon = fixture.summons()[0];
        let monster = fixture.harness.world.get::<Monster>(summon).unwrap();
        assert_eq!(monster.level, 1);
    }

    #[test]
    fn a_summon_takes_its_actions_affixes() {
        let mut fixture = fixture(2);

        fixture.summon(&action(|params| params.affix_list = vec![62405, 62432]));

        let summon = fixture.summons()[0];
        let monster = fixture.harness.world.get::<Monster>(summon).unwrap();
        assert!(monster.affixes.contains(&62405));
        assert!(monster.affixes.contains(&62432));
    }

    #[test]
    fn a_dying_summon_frees_its_slot_and_tells_the_viewers() {
        let mut fixture = fixture(1);
        fixture.summon(&action(|_| {}));
        let summon = fixture.summons()[0];
        fixture.harness.give_hp(summon, 10.0);
        fixture.tag_notifies();

        kill_monster(&mut fixture.harness.world, summon, None);
        fixture.harness.settle();

        assert_eq!(fixture.counts(), BTreeMap::from([(TAG, 0)]));
        let notifies = fixture.tag_notifies();
        assert_eq!(notifies.len(), 1);
        assert_eq!(notifies[0].summon_tag_map, BTreeMap::from([(TAG, 0)]));
        fixture.summon(&action(|_| {}));
        assert_eq!(fixture.summons().len(), 1);
    }

    #[test]
    fn a_summon_alive_by_its_summoner_dies_with_it() {
        for (alive_by_owner, survives) in [(true, false), (false, true)] {
            let mut fixture = fixture(1);
            fixture.summon(&action(|params| params.alive_by_owner = alive_by_owner));
            let summon = fixture.summons()[0];
            fixture.harness.give_hp(summon, 10.0);

            kill_monster(&mut fixture.harness.world, fixture.summoner, None);
            fixture.harness.settle();

            let died: Vec<HpReason> = fixture
                .harness
                .events::<CreatureDied>()
                .into_iter()
                .filter(|died| died.entity == summon)
                .map(|died| died.reason)
                .collect();
            let expected = if survives {
                vec![]
            } else {
                vec![HpReason::SubSummon]
            };

            assert_eq!(died, expected, "alive by owner: {alive_by_owner}");
            assert_eq!(fixture.harness.world.get_entity(summon).is_ok(), survives);
        }
    }

    #[test]
    fn a_summon_alive_by_its_summoner_leaves_the_scene_with_it() {
        let mut fixture = fixture(1);
        fixture.summon(&action(|params| params.alive_by_owner = true));
        let summon = fixture.summons()[0];

        remove_member(
            &mut fixture.harness.world,
            fixture.summoner,
            RemoveMode::Silent,
        );
        fixture.harness.settle();

        assert!(fixture.harness.world.get_entity(summon).is_err());
    }
}
