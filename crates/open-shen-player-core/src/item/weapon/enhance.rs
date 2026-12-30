//! The Exaiphanes Blade's enhancement at the Statues of The Seven of Snezhnaya.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    Retcode, WeaponQuestSnezhnayaEnhanceReq, WeaponQuestSnezhnayaEnhanceRsp,
};
use open_shen_resources::{QuestCondType, ResourcePack};
use open_shen_types::{Guid, PointId};

use super::awaken::owned_weapon;
use super::{changed, promote_row};
use crate::event::{PlayerEventKind, emit_player};
use crate::item::Weapon;
use crate::item::equipment::EnhancedAt;

/// The blade's item id, then its count of forms.
const BLADE_PARAM: &str = "CONST_VALUE_SNEZHNAYA_WEAPON_QUEST_PARAM";

/// The statue's scene waits for this reply, so a refusal has to answer too.
pub fn on_weapon_quest_snezhnaya_enhance(
    world: &mut World,
    ctx: &HandlerCtx,
    req: WeaponQuestSnezhnayaEnhanceReq,
) -> WeaponQuestSnezhnayaEnhanceRsp {
    let mut rsp = WeaponQuestSnezhnayaEnhanceRsp {
        target_weapon_guid: req.target_weapon_guid,
        ..Default::default()
    };

    let target = Guid(req.target_weapon_guid);
    let entity = match enhance(world, ctx.player, target, PointId(req.point_id)) {
        Ok(entity) => entity,
        Err(retcode) => {
            rsp.retcode = retcode.0;
            return rsp;
        }
    };

    if let Some(summary) = world.get::<EquipSummary>(entity) {
        rsp.cur_affix_level_map = summary.affixes.iter().copied().collect();
    }

    if let Some(points) = world.get::<EnhancedAt>(entity) {
        rsp.enhanced_point_id_list = points.ids();
    }

    rsp
}

/// Each statue enhances the blade once, in any order: only their count picks the form.
fn enhance(
    world: &mut World,
    player: Entity,
    target: Guid,
    point: PointId,
) -> Result<Entity, Retcode> {
    let (entity, before) = owned_weapon(world, player, target).ok_or(Retcode::ITEM_NOT_EXIST)?;
    let data = world.resource::<GameData>().0.clone();
    let blade = data.item().const_values.u32(BLADE_PARAM);
    if blade != Some(before.item_id.0) || !enhances(&data, point) {
        return Err(Retcode::FAIL);
    }

    let mut points = world.get::<EnhancedAt>(entity).cloned().unwrap_or_default();
    if points.0.contains(&point) {
        return Err(Retcode::FAIL);
    }

    points.0.push(point);
    let form = data
        .weapon()
        .snezhnaya_enhances
        .get(points.0.len() as u32)
        .ok_or(Retcode::FAIL)?;

    let ascension = promote_row(&data, before.item_id, form.promote_level).ok_or(Retcode::FAIL)?;
    if crate::basic::level(world, player) < ascension.required_player_level {
        return Err(Retcode::PLAYER_LEVEL_LESS_THAN);
    }

    // A blade given by an admin can be past its form already.
    let after = Weapon {
        level: before.level.max(form.level),
        exp: if form.level > before.level {
            0
        } else {
            before.exp
        },
        promote_level: before.promote_level.max(form.promote_level),
        refinement: before.refinement.max(form.refinement),
        ..before
    };
    world.entity_mut(entity).insert(points);
    changed(world, player, entity, after);
    emit_growth(world, player, target, before, after);

    Ok(entity)
}

/// Emits what an upgrade, each ascension and a refinement would have.
fn emit_growth(world: &mut World, player: Entity, guid: Guid, before: Weapon, after: Weapon) {
    if after.level > before.level {
        let kind = PlayerEventKind::WeaponUpgraded {
            guid,
            old_level: before.level,
            new_level: after.level,
        };
        emit_player(world, player, kind);
    }

    // The watchers read one ascension per event, and a form can skip one.
    for promote_level in before.promote_level + 1..=after.promote_level {
        let kind = PlayerEventKind::WeaponPromoted { guid, promote_level };
        emit_player(world, player, kind);
    }

    if after.refinement > before.refinement {
        let kind = PlayerEventKind::WeaponRefined { guid, refinement: after.refinement };
        emit_player(world, player, kind);
    }
}

/// Does a talk offer the enhancement at `point`?
fn enhances(data: &ResourcePack, point: PointId) -> bool {
    data.quest()
        .talk
        .talks
        .iter()
        .flat_map(|talk| &talk.begin_cond)
        .any(|cond| {
            cond.kind.known() == Some(QuestCondType::SnezhnayaQuestWeaponUpgraded)
                && cond.number(0) == Some(i64::from(point.0))
        })
}

#[cfg(test)]
mod tests {
    use open_shen_proto::Packet;
    use open_shen_proto::game::{ActionReasonType, equip, item};
    use open_shen_resources::{
        MultiTable, QuestTables, SnezhnayaEnhanceRow, Table, TalkCond, TalkRow, TypeName,
        WeaponPromoteRow,
    };
    use open_shen_types::{ItemId, TalkId};

    use super::*;
    use crate::basic::props::{PlayerProp, set_prop};
    use crate::basic::testing::{
        AQUILA_FAVONIA, DULL_BLADE, Harness, NOW, OTHER_AVATAR, const_values_and, test_pack_with,
        weapon_tables,
    };
    use crate::event::PlayerEventKind;
    use crate::item::{EquipInit, grant_equipment};

    const SVETLOLEDOVKA: u32 = 1757;
    const STORY_STATUE: u32 = 1758;
    const THIRD_STATUE: u32 = 1759;

    /// Aquila Favonia stands in for the blade, with the forms of its first three enhancements.
    fn pack() -> ResourcePack {
        let mut pack = test_pack_with(const_values_and(BLADE_PARAM, &["11501", "8"]));
        let mut quest = QuestTables::default();
        let talks = [SVETLOLEDOVKA, STORY_STATUE, THIRD_STATUE].map(|point| TalkRow {
            id: TalkId(point),
            begin_cond: vec![TalkCond {
                kind: TypeName::Known(QuestCondType::SnezhnayaQuestWeaponUpgraded),
                params: vec![point.to_string().into(), "0".into()],
            }],
            ..Default::default()
        });
        quest.talk.talks = Table::from_rows("talks", talks.into()).unwrap();
        pack.set_quest(quest);

        let mut weapon = weapon_tables();
        let forms = [(1, 20, 0, 0), (2, 40, 1, 1), (3, 60, 3, 1)].map(
            |(count, level, promote_level, refinement)| SnezhnayaEnhanceRow {
                count,
                level,
                promote_level,
                refinement,
            },
        );
        weapon.snezhnaya_enhances = Table::from_rows("forms", forms.into()).unwrap();
        let ascensions =
            [(0, 0), (1, 15), (3, 30)].map(|(promote_level, required_player_level)| {
                WeaponPromoteRow {
                    weapon_promote_id: AQUILA_FAVONIA.0,
                    promote_level,
                    required_player_level,
                    ..Default::default()
                }
            });
        weapon.promotes = MultiTable::from_rows("ascensions", ascensions.into());
        pack.set_weapon(weapon);

        pack
    }

    fn with_weapon(item: ItemId) -> (Harness, Guid) {
        let mut harness = Harness::restored_on(pack(), &SaveEnvelope::default(), NOW, true);
        let player = harness.player;
        // The third form asks for Adventure Rank 30.
        set_prop(&mut harness.world, player, PlayerProp::PlayerLevel, 30);
        let report = grant_equipment(&mut harness.world, player, item, EquipInit::NEW_WEAPON);
        harness.settle();
        harness.sent();

        (harness, report.obtained[0].guid.unwrap())
    }

    fn ask(harness: &mut Harness, guid: Guid, point: u32) -> WeaponQuestSnezhnayaEnhanceRsp {
        let ctx = harness.ctx();
        let req = WeaponQuestSnezhnayaEnhanceReq {
            target_weapon_guid: guid.0,
            point_id: point,
            ..Default::default()
        };

        on_weapon_quest_snezhnaya_enhance(&mut harness.world, &ctx, req)
    }

    /// The first weapon a store change tells the client of.
    fn told_weapon(sent: &[Packet]) -> open_shen_proto::game::Weapon {
        sent.iter()
            .filter_map(|packet| match packet {
                Packet::StoreItemChangeNotify(notify) => Some(&notify.item_list),
                _ => None,
            })
            .flatten()
            .find_map(|item| match item.detail.as_ref()? {
                item::Detail::Equip(equip) => match equip.detail.as_ref()? {
                    equip::Detail::Weapon(weapon) => Some(weapon.clone()),
                    _ => None,
                },
                _ => None,
            })
            .unwrap()
    }

    fn weapon(harness: &Harness, guid: Guid) -> Weapon {
        let entity = harness.world.resource::<GuidIndex>().get(guid).unwrap();
        *harness.world.get::<Weapon>(entity).unwrap()
    }

    fn set_weapon(harness: &mut Harness, guid: Guid, weapon: Weapon) {
        let entity = harness.world.resource::<GuidIndex>().get(guid).unwrap();
        harness.world.entity_mut(entity).insert(weapon);
    }

    #[test]
    fn each_statue_brings_the_blade_to_its_next_form() {
        let (mut harness, guid) = with_weapon(AQUILA_FAVONIA);

        let first = ask(&mut harness, guid, STORY_STATUE);
        assert_eq!((first.retcode, first.target_weapon_guid), (0, guid.0));
        assert_eq!(first.enhanced_point_id_list, [STORY_STATUE]);
        assert_eq!(first.cur_affix_level_map, [(111_501, 0)].into());
        assert_eq!(weapon(&harness, guid).level, 20);

        let second = ask(&mut harness, guid, SVETLOLEDOVKA);
        assert_eq!(second.enhanced_point_id_list, [STORY_STATUE, SVETLOLEDOVKA]);
        assert_eq!(second.cur_affix_level_map, [(111_501, 1)].into());
        let after = weapon(&harness, guid);
        assert_eq!(
            (after.level, after.promote_level, after.refinement),
            (40, 1, 1)
        );
    }

    #[test]
    fn the_enhanced_blade_lists_its_statues_in_the_store_and_after_a_login() {
        let (mut harness, guid) = with_weapon(AQUILA_FAVONIA);
        ask(&mut harness, guid, STORY_STATUE);
        harness.settle();

        let told = told_weapon(&harness.sent());
        assert_eq!(told.enhanced_point_id_list, [STORY_STATUE]);
        assert_eq!(told.level, 20);

        let envelope = harness.snapshot();
        let mut restored = Harness::restored_on(pack(), &envelope, NOW, false);
        assert_eq!(weapon(&restored, guid).level, 20);
        let again = ask(&mut restored, guid, STORY_STATUE);
        assert_eq!(again.retcode, Retcode::FAIL.0);
        let next = ask(&mut restored, guid, SVETLOLEDOVKA);
        assert_eq!(next.enhanced_point_id_list, [STORY_STATUE, SVETLOLEDOVKA]);
    }

    #[test]
    fn another_weapon_another_point_or_a_missing_guid_is_refused_with_an_answer() {
        let (mut harness, blade) = with_weapon(AQUILA_FAVONIA);
        let elsewhere = ask(&mut harness, blade, 7);
        assert_eq!(elsewhere.retcode, Retcode::FAIL.0);
        assert!(elsewhere.enhanced_point_id_list.is_empty());
        assert_eq!(weapon(&harness, blade).level, 1);

        let missing = ask(&mut harness, Guid(0), STORY_STATUE);
        assert_eq!(missing.retcode, Retcode::ITEM_NOT_EXIST.0);

        let (mut harness, dull) = with_weapon(DULL_BLADE);
        let other = ask(&mut harness, dull, STORY_STATUE);
        assert_eq!(other.retcode, Retcode::FAIL.0);
        assert_eq!(weapon(&harness, dull).level, 1);
    }

    #[test]
    fn an_enhancement_needs_the_player_level_of_its_form_s_ascension() {
        let (mut harness, guid) = with_weapon(AQUILA_FAVONIA);
        let player = harness.player;
        set_prop(&mut harness.world, player, PlayerProp::PlayerLevel, 1);
        assert_eq!(ask(&mut harness, guid, STORY_STATUE).retcode, 0);

        set_prop(&mut harness.world, player, PlayerProp::PlayerLevel, 14);
        let refused = ask(&mut harness, guid, SVETLOLEDOVKA);
        assert_eq!(refused.retcode, Retcode::PLAYER_LEVEL_LESS_THAN.0);
        assert_eq!(weapon(&harness, guid).level, 20);

        set_prop(&mut harness.world, player, PlayerProp::PlayerLevel, 15);
        let enhanced = ask(&mut harness, guid, SVETLOLEDOVKA);
        assert_eq!(enhanced.retcode, 0);
        assert_eq!(
            enhanced.enhanced_point_id_list,
            [STORY_STATUE, SVETLOLEDOVKA]
        );
    }

    #[test]
    fn an_enhancement_emits_the_level_each_ascension_and_the_rank_it_brings() {
        let (mut harness, guid) = with_weapon(AQUILA_FAVONIA);
        for point in [STORY_STATUE, SVETLOLEDOVKA, THIRD_STATUE] {
            assert_eq!(ask(&mut harness, guid, point).retcode, 0);
        }

        harness.settle();
        let grown: Vec<_> = harness
            .events()
            .into_iter()
            .filter(|event| {
                matches!(
                    event,
                    PlayerEventKind::WeaponUpgraded { .. }
                        | PlayerEventKind::WeaponPromoted { .. }
                        | PlayerEventKind::WeaponRefined { .. }
                )
            })
            .collect();
        let upgraded =
            |old_level, new_level| PlayerEventKind::WeaponUpgraded { guid, old_level, new_level };
        let promoted = |promote_level| PlayerEventKind::WeaponPromoted { guid, promote_level };
        assert_eq!(
            grown,
            [
                upgraded(1, 20),
                upgraded(20, 40),
                promoted(1),
                PlayerEventKind::WeaponRefined { guid, refinement: 1 },
                upgraded(40, 60),
                promoted(2),
                promoted(3),
            ]
        );
    }

    #[test]
    fn an_enhancement_never_lowers_a_better_blade() {
        let (mut harness, guid) = with_weapon(AQUILA_FAVONIA);
        let better = Weapon {
            level: 85,
            exp: 777,
            promote_level: 6,
            refinement: 4,
            ..weapon(&harness, guid)
        };
        set_weapon(&mut harness, guid, better);

        for point in [STORY_STATUE, SVETLOLEDOVKA] {
            assert_eq!(ask(&mut harness, guid, point).retcode, 0);
            assert_eq!(weapon(&harness, guid), better);
        }
    }

    #[test]
    fn a_blade_raised_to_its_cap_keeps_no_exp() {
        let (mut harness, guid) = with_weapon(AQUILA_FAVONIA);
        let fed = Weapon { level: 12, exp: 777, ..weapon(&harness, guid) };
        set_weapon(&mut harness, guid, fed);

        ask(&mut harness, guid, STORY_STATUE);
        let after = weapon(&harness, guid);
        assert_eq!((after.level, after.exp), (20, 0));
    }

    #[test]
    fn enhancing_a_worn_blade_refreshes_its_wearer() {
        let (mut harness, guid) = with_weapon(AQUILA_FAVONIA);
        let player = harness.player;
        crate::avatar::obtain(
            &mut harness.world,
            player,
            OTHER_AVATAR,
            ActionReasonType::ADD_AVATAR,
            crate::avatar::AddNotify::Skip,
        );
        let avatar = crate::avatar::by_id(&harness.world, player, OTHER_AVATAR).unwrap();
        let avatar_guid = harness.world.get::<ObjectGuid>(avatar).unwrap().0;
        let plan = crate::equip::check_wear(&harness.world, player, avatar_guid, guid).unwrap();
        crate::equip::wear(&mut harness.world, plan);

        ask(&mut harness, guid, STORY_STATUE);
        ask(&mut harness, guid, SVETLOLEDOVKA);

        let info = &harness.world.get::<AvatarSceneInfo>(avatar).unwrap().0;
        let worn = info.weapon.as_ref().unwrap();
        assert_eq!((worn.level, worn.promote_level), (40, 1));
        assert_eq!(worn.affix_map, [(111_501, 1)].into());
        let talents = harness.world.get::<GrantedTalents>(avatar).unwrap();
        let params: Vec<_> = talents
            .iter()
            .filter(|(source, _)| *source == AbilitySource::EquipAffix)
            .map(|(_, talent)| talent.params.as_slice())
            .collect();
        assert_eq!(params, [&[0.25, 1.15, 2.3, 15.0][..]]);
    }
}
