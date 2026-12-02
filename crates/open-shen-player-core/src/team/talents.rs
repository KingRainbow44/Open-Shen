//! Team passives: each field avatar's team proud skills on its player's other field avatars.

use open_shen_ecs::prelude::*;
use open_shen_resources::{ResourcePack, TalentMixin};
use open_shen_types::{AbilityHash, Guid};

use super::facts::FieldAvatars;
use crate::avatar::{AvatarDepots, info, props, skill};

/// One field avatar as official `foreachTeamTalentFromOtherTeamAvatars` reads it.
struct Member {
    avatar: Entity,
    player: Entity,
    guid: Guid,
    talents: Vec<(u32, GrantedTalent)>,
}

/// `Phase::Player` and the seam's team hook, official `TalentComp::onSceneTeamChange`.
pub fn rebuild(world: &mut World) {
    let field = world
        .get_resource::<FieldAvatars>()
        .map(|field| field.0.clone())
        .unwrap_or_default();
    let data = world.resource::<GameData>().0.clone();
    let members: Vec<Member> = field
        .iter()
        .filter_map(|avatar| member(world, &data, *avatar))
        .collect();

    let benched: Vec<Entity> = world
        .query::<(Entity, &GrantedTalents)>()
        .iter(world)
        .filter(|(avatar, talents)| !is_member(&members, *avatar) && has_team_talent(talents))
        .map(|(avatar, _)| avatar)
        .collect();

    let mut changed = false;
    for avatar in benched {
        changed |= write(world, avatar, Vec::new(), Vec::new());
    }
    for target in &members {
        let talents = shared_with(target, &members);
        let abilities = added_abilities(&data, &talents);
        changed |= write(world, target.avatar, talents, abilities);
    }

    // world-ability's grant sync runs earlier in `Phase::World`, so it needs another pass.
    if changed {
        world.resource_mut::<SignalQueue>().rerun_react();
    }
}

fn is_member(members: &[Member], avatar: Entity) -> bool {
    members.iter().any(|member| member.avatar == avatar)
}

fn member(world: &World, data: &ResourcePack, avatar: Entity) -> Option<Member> {
    let depots = world.get::<AvatarDepots>(avatar)?;
    let state = depots.current_state()?;
    Some(Member {
        avatar,
        player: owner_of(world, avatar)?.0,
        guid: world.get::<ObjectGuid>(avatar)?.0,
        talents: props::team_talents(
            data.avatar(),
            depots.current,
            state,
            &props::team_granted(world, avatar),
        ),
    })
}

/// Official `team_talent_map_`: the player's other members' talents by source guid, then id.
fn shared_with(target: &Member, members: &[Member]) -> Vec<GrantedTalent> {
    let mut keyed: Vec<(Guid, u32, &GrantedTalent)> = Vec::new();
    for source in members
        .iter()
        .filter(|source| source.avatar != target.avatar && source.player == target.player)
    {
        for (id, talent) in &source.talents {
            keyed.push((source.guid, *id, talent));
        }
    }
    keyed.sort_by_key(|(guid, id, _)| (*guid, *id));
    keyed
        .into_iter()
        .map(|(_, _, talent)| talent.clone())
        .collect()
}

fn added_abilities(data: &ResourcePack, talents: &[GrantedTalent]) -> Vec<AbilityHash> {
    let mut abilities = Vec::new();
    for talent in talents {
        for mixin in data.avatar().open_configs.get(&talent.open_config) {
            if let TalentMixin::AddAbility { ability_name } = mixin {
                abilities.push(AbilityHash::of(ability_name));
            }
        }
    }
    abilities
}

fn has_team_talent(talents: &GrantedTalents) -> bool {
    team_talents_of(talents).next().is_some()
}

fn team_talents_of(talents: &GrantedTalents) -> impl Iterator<Item = &GrantedTalent> {
    talents
        .iter()
        .filter(|(source, _)| *source == AbilitySource::TeamTalent)
        .map(|(_, talent)| talent)
}

/// True when the team talents differ; abilities and the raised skill levels follow from them.
fn write(
    world: &mut World,
    avatar: Entity,
    talents: Vec<GrantedTalent>,
    abilities: Vec<AbilityHash>,
) -> bool {
    let extra_before = skill::extra_index_of(world, avatar);
    let mut entity = world.entity_mut(avatar);
    let changed = entity
        .get::<GrantedTalents>()
        .map_or(!talents.is_empty(), |granted| {
            !team_talents_of(granted).eq(talents.iter())
        });

    let mut granted = entity.entry::<GrantedTalents>().or_default().into_mut();
    GrantedTalents::set(&mut granted, AbilitySource::TeamTalent, talents);
    let mut granted = entity.entry::<GrantedAbilities>().or_default().into_mut();
    GrantedAbilities::set(&mut granted, AbilitySource::TeamTalent, abilities);

    if changed {
        props::rebuild_talent(world, avatar);
        info::write_scene_info(world, avatar);
        skill::notify_extra_levels(world, avatar, &extra_before);
    }
    changed
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_proto::Packet;
    use open_shen_types::{SkillDepotId, SkillId, Uid};

    use super::*;
    use crate::avatar::{AvatarCore, DepotState, ProudSkillId, avatar_info};
    use crate::basic::testing::{
        Harness, NOW, OTHER_AVATAR, SKILL_LEVEL_ABILITY, TEAM_PASSIVE_ABILITY, UID,
    };

    const DEPOT: SkillDepotId = SkillDepotId(9003);
    const TEAM_PASSIVE: ProudSkillId = ProudSkillId(903_301);
    const OWN_PASSIVE: ProudSkillId = ProudSkillId(903_101);
    /// Depot 9003's first skill, proud skill group 9301; the team passive raises it by one.
    const NORMAL_ATTACK: SkillId = SkillId(90031);
    const NORMAL_ATTACK_GROUP: u32 = 9301;

    fn avatar_of(
        harness: &mut Harness,
        player: Entity,
        seq: u32,
        prouds: &[ProudSkillId],
    ) -> Entity {
        let uid = harness.world.get::<PlayerUid>(player).unwrap().0;
        let state = DepotState {
            skill_levels: BTreeMap::from([(NORMAL_ATTACK, 1)]),
            inherent_proud: prouds.iter().copied().collect(),
            ..DepotState::default()
        };
        let depots = AvatarDepots {
            current: DEPOT,
            depots: BTreeMap::from([(DEPOT, state)]),
        };
        let core = AvatarCore {
            level: 1,
            exp: 0,
            promote_level: 0,
            born: NOW,
        };
        let avatar = Avatar {
            avatar_id: OTHER_AVATAR,
        };
        let guid = ObjectGuid(Guid::new(uid, seq));
        harness
            .world
            .spawn((avatar, core, depots, guid, ChildOf(player)))
            .id()
    }

    fn team_talents(world: &World, avatar: Entity) -> Vec<String> {
        world
            .get::<GrantedTalents>(avatar)
            .map(|talents| {
                talents
                    .iter()
                    .filter(|(source, _)| *source == AbilitySource::TeamTalent)
                    .map(|(_, talent)| talent.open_config.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn a_team_passive_reaches_the_owners_other_field_avatars_only() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let owner = avatar_of(&mut harness, player, 9001, &[TEAM_PASSIVE, OWN_PASSIVE]);
        let mate = avatar_of(&mut harness, player, 9002, &[]);
        harness
            .world
            .insert_resource(FieldAvatars(vec![owner, mate]));

        rebuild(&mut harness.world);

        assert_eq!(team_talents(&harness.world, mate), [TEAM_PASSIVE_ABILITY]);
        assert!(team_talents(&harness.world, owner).is_empty());
    }

    #[test]
    fn a_team_passive_grants_its_abilities_to_the_mate() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let owner = avatar_of(&mut harness, player, 9001, &[TEAM_PASSIVE]);
        let mate = avatar_of(&mut harness, player, 9002, &[]);
        harness
            .world
            .insert_resource(FieldAvatars(vec![owner, mate]));

        rebuild(&mut harness.world);

        let granted: Vec<AbilityHash> = harness
            .world
            .get::<GrantedAbilities>(mate)
            .map(|abilities| abilities.all().collect())
            .unwrap_or_default();
        assert!(granted.contains(&AbilityHash::of(TEAM_PASSIVE_ABILITY)));
    }

    #[test]
    fn another_players_field_avatar_gets_no_team_passive() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let guest = spawn_player(&mut harness.world, Uid(UID.0 + 1)).unwrap();
        let owner = avatar_of(&mut harness, player, 9001, &[TEAM_PASSIVE]);
        let stranger = avatar_of(&mut harness, guest, 9002, &[]);
        harness
            .world
            .insert_resource(FieldAvatars(vec![owner, stranger]));

        rebuild(&mut harness.world);

        assert!(team_talents(&harness.world, stranger).is_empty());
    }

    #[test]
    fn leaving_the_field_drops_the_team_passive_from_both_sides() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let owner = avatar_of(&mut harness, player, 9001, &[TEAM_PASSIVE]);
        let mate = avatar_of(&mut harness, player, 9002, &[]);
        let other = avatar_of(&mut harness, player, 9003, &[]);
        harness
            .world
            .insert_resource(FieldAvatars(vec![owner, mate, other]));
        rebuild(&mut harness.world);
        let before = team_talents(&harness.world, mate);

        harness
            .world
            .insert_resource(FieldAvatars(vec![owner, other]));
        rebuild(&mut harness.world);

        assert_eq!(before, [TEAM_PASSIVE_ABILITY]);
        assert!(team_talents(&harness.world, mate).is_empty());
        assert_eq!(team_talents(&harness.world, other), [TEAM_PASSIVE_ABILITY]);
    }

    #[test]
    fn a_new_team_passive_on_a_field_avatar_reaches_its_mates_on_settle() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let owner = avatar_of(&mut harness, player, 9001, &[]);
        let mate = avatar_of(&mut harness, player, 9002, &[]);
        harness
            .world
            .insert_resource(FieldAvatars(vec![owner, mate]));
        harness.settle();
        let before = team_talents(&harness.world, mate);

        let mut depots = harness.world.get_mut::<AvatarDepots>(owner).unwrap();
        let state = depots.depots.get_mut(&DEPOT).unwrap();
        state.inherent_proud.insert(TEAM_PASSIVE);
        harness.settle();

        assert!(before.is_empty());
        assert_eq!(team_talents(&harness.world, mate), [TEAM_PASSIVE_ABILITY]);
    }

    /// Mates holding a team passive, as a `Phase::World` system such as the grant sync sees them.
    #[derive(Resource, Default)]
    struct WorldPhaseSaw(usize);

    fn record_world_phase(mut saw: ResMut<WorldPhaseSaw>, talents: Query<&GrantedTalents>) {
        saw.0 = talents
            .iter()
            .filter(|talents| has_team_talent(talents))
            .count();
    }

    #[test]
    fn a_new_team_passive_reaches_the_world_phase_in_the_same_settle() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let owner = avatar_of(&mut harness, player, 9001, &[]);
        let mate = avatar_of(&mut harness, player, 9002, &[]);
        harness
            .world
            .insert_resource(FieldAvatars(vec![owner, mate]));
        harness.world.init_resource::<WorldPhaseSaw>();
        harness
            .react
            .add_systems(record_world_phase.in_set(Phase::World));
        harness.settle();
        let before = harness.world.resource::<WorldPhaseSaw>().0;

        let mut depots = harness.world.get_mut::<AvatarDepots>(owner).unwrap();
        let state = depots.depots.get_mut(&DEPOT).unwrap();
        state.inherent_proud.insert(TEAM_PASSIVE);
        harness.settle();

        assert_eq!(before, 0);
        assert_eq!(harness.world.resource::<WorldPhaseSaw>().0, 1);
    }

    #[test]
    fn a_field_avatar_that_stops_being_a_member_loses_its_team_passive() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let owner = avatar_of(&mut harness, player, 9001, &[TEAM_PASSIVE]);
        let mate = avatar_of(&mut harness, player, 9002, &[]);
        harness
            .world
            .insert_resource(FieldAvatars(vec![owner, mate]));
        rebuild(&mut harness.world);
        let before = team_talents(&harness.world, mate);

        harness.world.entity_mut(mate).remove::<ObjectGuid>();
        rebuild(&mut harness.world);

        assert_eq!(before, [TEAM_PASSIVE_ABILITY]);
        assert!(team_talents(&harness.world, mate).is_empty());
    }

    fn extra_levels(world: &World, avatar: Entity) -> BTreeMap<u32, u32> {
        avatar_info(world, avatar)
            .map(|info| info.proud_skill_extra_level_map.into_iter().collect())
            .unwrap_or_default()
    }

    fn talent_configs(world: &World, avatar: Entity) -> Vec<String> {
        world
            .get::<GrantedTalents>(avatar)
            .map(|talents| {
                talents
                    .iter()
                    .filter(|(source, _)| *source == AbilitySource::Talent)
                    .map(|(_, talent)| talent.open_config.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn extra_notifies(harness: &mut Harness) -> Vec<(u64, u32, u32)> {
        harness
            .sent()
            .into_iter()
            .filter_map(|packet| match packet {
                Packet::ProudSkillExtraLevelNotify(notify) => {
                    Some((notify.avatar_guid, notify.talent_index, notify.extra_level))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_team_level_passive_raises_the_mates_skill_and_tells_the_team() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let owner = avatar_of(&mut harness, player, 9001, &[TEAM_PASSIVE]);
        let mate = avatar_of(&mut harness, player, 9002, &[]);
        let mate_guid = harness.world.get::<ObjectGuid>(mate).unwrap().0;
        harness
            .world
            .insert_resource(FieldAvatars(vec![owner, mate]));
        harness.sent();

        rebuild(&mut harness.world);

        let raised = BTreeMap::from([(NORMAL_ATTACK_GROUP, 1)]);
        assert_eq!(extra_levels(&harness.world, mate), raised);
        assert!(talent_configs(&harness.world, mate).contains(&SKILL_LEVEL_ABILITY.to_owned()));
        assert_eq!(extra_notifies(&mut harness), [(mate_guid.0, 1, 1)]);
    }

    #[test]
    fn a_team_level_passive_raises_its_owners_own_skill_once() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let owner = avatar_of(&mut harness, player, 9001, &[TEAM_PASSIVE]);
        let mate = avatar_of(&mut harness, player, 9002, &[]);
        harness
            .world
            .insert_resource(FieldAvatars(vec![owner, mate]));

        rebuild(&mut harness.world);

        let raised = BTreeMap::from([(NORMAL_ATTACK_GROUP, 1)]);
        assert_eq!(extra_levels(&harness.world, owner), raised);
    }

    #[test]
    fn leaving_the_field_takes_the_mates_extra_level_back() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let owner = avatar_of(&mut harness, player, 9001, &[TEAM_PASSIVE]);
        let mate = avatar_of(&mut harness, player, 9002, &[]);
        let mate_guid = harness.world.get::<ObjectGuid>(mate).unwrap().0;
        harness
            .world
            .insert_resource(FieldAvatars(vec![owner, mate]));
        rebuild(&mut harness.world);
        harness.sent();

        harness.world.insert_resource(FieldAvatars(vec![owner]));
        rebuild(&mut harness.world);

        assert!(extra_levels(&harness.world, mate).is_empty());
        assert!(!talent_configs(&harness.world, mate).contains(&SKILL_LEVEL_ABILITY.to_owned()));
        assert_eq!(extra_notifies(&mut harness), [(mate_guid.0, 1, 0)]);
    }
}
