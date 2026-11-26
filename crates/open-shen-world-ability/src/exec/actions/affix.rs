use std::sync::atomic::{AtomicU32, Ordering};

use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::{AffixCooldown, AffixCooldowns, Avatar};
use open_shen_proto::game::{AvatarEquipAffixInfo, AvatarEquipAffixStartNotify};
use open_shen_resources::{ActionParams, ConfigAction};
use tracing::{debug, warn};

use crate::exec::{ExecCtx, ExecError, eval};

/// Official `equipAffixStartHandler`; a start inside a running cooldown still restarts it.
pub(super) fn equip_affix_start(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    static EARLY: AtomicU32 = AtomicU32::new(0);

    let ActionParams::AffixStart(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let avatar = ctx.entity;
    let guid = world
        .get::<ObjectGuid>(avatar)
        .filter(|_| world.get::<Avatar>(avatar).is_some());
    let (Some(guid), Some((player, uid))) = (guid, owner_of(world, avatar)) else {
        debug!("{avatar}: equip affix start on an entity that is no player's avatar");
        return Ok(());
    };
    let guid = guid.0.0;

    let affix = params.equip_affix_data_id;
    let cd_ms = (eval(world, ctx, &action.type_name, &params.cd) * 1000.0) as u32;
    let now = world
        .get::<PausableClock>(player)
        .map_or(0, PausableClock::now_ms);
    let mut cooldowns = world.entity_mut(avatar);
    let mut cooldowns = cooldowns.entry::<AffixCooldowns>().or_default().into_mut();
    if cooldowns
        .0
        .get(&affix)
        .is_some_and(|cooling| now < cooling.end_ms())
    {
        let count = EARLY.fetch_add(1, Ordering::Relaxed) + 1;
        if count == 1 || count.is_power_of_two() {
            warn!("{avatar}: equip affix {affix} restarted inside its cooldown ({count} so far)");
        }
    }
    let cooling = AffixCooldown {
        start_ms: now,
        cd_ms,
    };
    cooldowns.0.insert(affix, cooling);

    let notify = AvatarEquipAffixStartNotify {
        avatar_guid: guid,
        equip_affix_info: Some(AvatarEquipAffixInfo {
            equip_affix_id: affix,
            left_cd_time: cd_ms,
            ..AvatarEquipAffixInfo::default()
        }),
        ..AvatarEquipAffixStartNotify::default()
    };
    send(world, Recipient::Player(uid), notify);
    Ok(())
}

/// Official `EquipComp::toClient`'s `equip_affix_list`: each affix still cooling, by affix id.
pub fn equip_affix_list(world: &World, avatar: Entity) -> Vec<AvatarEquipAffixInfo> {
    let Some(cooldowns) = world.get::<AffixCooldowns>(avatar) else {
        return Vec::new();
    };
    let now = owner_of(world, avatar)
        .and_then(|(player, _)| world.get::<PausableClock>(player))
        .map_or(0, PausableClock::now_ms);

    cooldowns
        .0
        .iter()
        .filter(|(_, cooling)| now < cooling.end_ms())
        .map(|(&affix, cooling)| AvatarEquipAffixInfo {
            equip_affix_id: affix,
            left_cd_time: u32::try_from(cooling.end_ms() - now).unwrap_or(u32::MAX),
            ..AvatarEquipAffixInfo::default()
        })
        .collect()
}

/// Re-arms each cooling affix: the 7.2 client resets them to ready when it creates the avatar.
pub fn notify_affix_cooldowns(world: &mut World, avatar: Entity) {
    let (Some(guid), Some((_, uid))) = (world.get::<ObjectGuid>(avatar), owner_of(world, avatar))
    else {
        return;
    };
    let guid = guid.0.0;

    for info in equip_affix_list(world, avatar) {
        let notify = AvatarEquipAffixStartNotify {
            avatar_guid: guid,
            equip_affix_info: Some(info),
            ..AvatarEquipAffixStartNotify::default()
        };
        send(world, Recipient::Player(uid), notify);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_resources::{ActionKind, AffixStartParams, DynamicFloat};
    use open_shen_types::{FightProp, UnixMillis};

    use super::*;
    use crate::exec::testing::{Stage, action, on_added};
    use crate::testing::OWNER;

    const AFFIX: u32 = 115401;

    fn affix_start(stage: &mut Stage) -> crate::ids::InstancedAbilityId {
        let params = AffixStartParams {
            equip_affix_data_id: AFFIX,
            cd: DynamicFloat::Key(open_shen_resources::key_hash("CDTime")),
        };
        let site = action(
            ActionKind::EquipAffixStart,
            ActionParams::AffixStart(params),
        );
        let avatar = stage.avatar;
        stage.ability(avatar, vec![(on_added(1), site)], &[("CDTime", 6.0)])
    }

    fn set_player_time(stage: &mut Stage, ms: u64) {
        let player = stage.harness.player(OWNER);
        let clock = PausableClock::new(ms, UnixMillis(0));
        stage.harness.world.entity_mut(player).insert(clock);
    }

    fn cooldown_end(stage: &Stage) -> Option<u64> {
        let cooldowns = stage.harness.world.get::<AffixCooldowns>(stage.avatar)?;
        cooldowns.0.get(&AFFIX).map(AffixCooldown::end_ms)
    }

    #[test]
    fn equip_affix_start_notifies_the_owner_with_the_cd() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let avatar = stage.avatar;
        set_player_time(&mut stage, 1_000);
        let id = affix_start(&mut stage);
        stage.harness.clear_sent();

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        let guid = stage.harness.world.get::<ObjectGuid>(avatar).unwrap().0.0;
        let expected = AvatarEquipAffixStartNotify {
            avatar_guid: guid,
            equip_affix_info: Some(AvatarEquipAffixInfo {
                equip_affix_id: AFFIX,
                left_cd_time: 6_000,
                ..AvatarEquipAffixInfo::default()
            }),
            ..AvatarEquipAffixStartNotify::default()
        };
        let sent = stage.harness.sent::<AvatarEquipAffixStartNotify>();
        assert_eq!(sent, [(Recipient::Player(OWNER), expected)]);
        assert_eq!(cooldown_end(&stage), Some(7_000));
    }

    #[test]
    fn a_start_inside_the_cooldown_restarts_it() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let avatar = stage.avatar;
        set_player_time(&mut stage, 1_000);
        let id = affix_start(&mut stage);
        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());
        set_player_time(&mut stage, 3_000);
        stage.harness.clear_sent();

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        assert_eq!(cooldown_end(&stage), Some(9_000));
        assert_eq!(stage.harness.sent::<AvatarEquipAffixStartNotify>().len(), 1);
    }

    #[test]
    fn the_equip_affix_list_holds_each_cooling_affix_with_its_left_time() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let avatar = stage.avatar;
        let cooling = |start_ms, cd_ms| AffixCooldown { start_ms, cd_ms };
        let cooldowns =
            AffixCooldowns([(AFFIX, cooling(1_000, 6_000)), (115402, cooling(0, 5_000))].into());
        stage.harness.world.entity_mut(avatar).insert(cooldowns);
        set_player_time(&mut stage, 5_000);

        let listed = equip_affix_list(&stage.harness.world, avatar);

        let cooling = AvatarEquipAffixInfo {
            equip_affix_id: AFFIX,
            left_cd_time: 2_000,
            ..AvatarEquipAffixInfo::default()
        };
        assert_eq!(listed, [cooling]);
        set_player_time(&mut stage, 7_000);
        assert!(equip_affix_list(&stage.harness.world, avatar).is_empty());
    }

    #[test]
    fn the_cooling_affixes_are_notified_again_with_their_left_time() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let avatar = stage.avatar;
        let cooling = |start_ms, cd_ms| AffixCooldown { start_ms, cd_ms };
        let cooldowns =
            AffixCooldowns([(AFFIX, cooling(1_000, 6_000)), (115402, cooling(0, 5_000))].into());
        stage.harness.world.entity_mut(avatar).insert(cooldowns);
        set_player_time(&mut stage, 5_000);
        stage.harness.clear_sent();

        notify_affix_cooldowns(&mut stage.harness.world, avatar);

        let guid = stage.harness.world.get::<ObjectGuid>(avatar).unwrap().0.0;
        let expected = AvatarEquipAffixStartNotify {
            avatar_guid: guid,
            equip_affix_info: Some(AvatarEquipAffixInfo {
                equip_affix_id: AFFIX,
                left_cd_time: 2_000,
                ..AvatarEquipAffixInfo::default()
            }),
            ..AvatarEquipAffixStartNotify::default()
        };
        let sent = stage.harness.sent::<AvatarEquipAffixStartNotify>();
        assert_eq!(sent, [(Recipient::Player(OWNER), expected)]);
    }

    #[test]
    fn an_avatar_without_affix_cooldowns_lists_none() {
        let stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        assert!(equip_affix_list(&stage.harness.world, stage.avatar).is_empty());
    }
}
