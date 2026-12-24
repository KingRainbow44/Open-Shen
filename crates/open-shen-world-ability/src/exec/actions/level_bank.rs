use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_resources::{ActionParams, ConfigAction, LevelBankParams};
use open_shen_world_combat::original_player;
use tracing::debug;

use crate::exec::{ExecCtx, ExecError, eval};
use crate::level_bank;

pub(super) fn add_stuff(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let params = params(action)?;
    let Some(player) = keeper(world, ctx) else {
        return Ok(());
    };

    let count = eval(world, ctx, &action.type_name, &params.count) as u32;
    let lasts = eval(world, ctx, &action.type_name, &params.duration);
    // -1 is for good.
    let lasts = Duration::try_from_secs_f32(lasts).ok();
    let stuff = (params.bank_id, params.stuff.as_str());
    level_bank::add(world, player, stuff, count, lasts);

    Ok(())
}

pub(super) fn remove_stuff(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let params = params(action)?;
    let Some(player) = keeper(world, ctx) else {
        return Ok(());
    };

    let count = eval(world, ctx, &action.type_name, &params.count) as u32;
    level_bank::remove(world, player, params.bank_id, &params.stuff, count);

    Ok(())
}

pub(super) fn clear_zone(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let params = params(action)?;
    if let Some(player) = keeper(world, ctx) {
        level_bank::clear(world, player, params.bank_id);
    }

    Ok(())
}

fn params(action: &ConfigAction) -> Result<&LevelBankParams, ExecError> {
    match &action.params {
        ActionParams::LevelBank(params) => Ok(params),
        _ => Err(ExecError::Invalid(action.type_name.clone())),
    }
}

/// The player of the target: in co-op the sender may only hold the gadget's authority.
fn keeper(world: &World, ctx: &ExecCtx) -> Option<Entity> {
    let player =
        original_player(world, ctx.target).and_then(|uid| world.resource::<PlayerIndex>().get(uid));
    if player.is_none() {
        debug!("{}: a level bank action on no player's entity", ctx.target);
    }

    player
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_resources::{
        ActionKind, DynamicFloat, LuaCallParams, LuaCallType, Site, key_hash,
    };
    use open_shen_types::AbilityHash;

    use super::*;
    use crate::exec::testing::{Stage, action, on_added};
    use crate::instance::Abilities;
    use crate::testing::{BANK, BANK_ABILITY, OWNER};
    use crate::values::dynamic_value;

    struct Banked {
        stage: Stage,
        team: Entity,
    }

    fn banked() -> Banked {
        let mut stage = Stage::new(&[]);
        let scene = stage.harness.big_world();
        let team = stage.harness.team_entity(OWNER, scene);

        Banked { stage, team }
    }

    impl Banked {
        /// The action on the team entity, as a pickup gadget aims it.
        fn run(&mut self, kind: ActionKind, stuff: &str, duration: f32) {
            let params = LevelBankParams {
                bank_id: BANK,
                stuff: stuff.to_owned(),
                count: DynamicFloat::Const(1.0),
                duration: DynamicFloat::Const(duration),
            };
            let site = action(kind, ActionParams::LevelBank(params));
            self.invoke(site);
        }

        fn invoke(&mut self, site: Site) {
            let gadget = self.stage.monster;
            let id = self.stage.ability(gadget, vec![(on_added(1), site)], &[]);
            let team = self.team;
            self.stage
                .invoke(gadget, id, on_added(1), Some(team), AbilityData::default());
        }

        fn pass(&mut self, time: Duration) {
            let harness = &mut self.stage.harness;
            let now = harness.world.resource::<WallClock>().now();
            let later = now.saturating_add(time);
            harness.world.resource_mut::<WallClock>().set(later);
            fire_due(&mut harness.world, &mut |_| {});
            harness.settle();
        }

        /// The red, blue and total values, and whether the team holds the bank's ability.
        fn state(&self) -> ([f32; 3], bool) {
            let world = &self.stage.harness.world;
            let value = |key| dynamic_value(world, self.team, key_hash(key)).unwrap_or(0.0);
            let holds = world
                .get::<Abilities>(self.team)
                .is_some_and(|held| held.find_by_hash(AbilityHash::of(BANK_ABILITY)).is_some());

            (
                [value("SGV_Red"), value("SGV_Blue"), value("SGV_Total")],
                holds,
            )
        }
    }

    #[test]
    fn stuff_adds_to_its_values_up_to_its_most_and_brings_the_ability() {
        let mut banked = banked();
        assert_eq!(banked.state(), ([0.0; 3], false));

        for stuff in ["Red", "Red", "Blue", "Unknown"] {
            banked.run(ActionKind::LevelBankAddStuff, stuff, -1.0);
        }

        assert_eq!(banked.state(), ([1.0, 1.0, 2.0], true));
    }

    #[test]
    fn spent_stuff_leaves_its_values_and_the_last_takes_the_ability() {
        let mut banked = banked();
        banked.run(ActionKind::LevelBankAddStuff, "Red", -1.0);
        banked.run(ActionKind::LevelBankAddStuff, "Blue", -1.0);

        banked.run(ActionKind::LevelBankRemoveStuff, "Red", 0.0);
        assert_eq!(banked.state(), ([0.0, 1.0, 1.0], true));

        banked.run(ActionKind::LevelBankClearZone, "", 0.0);
        assert_eq!(banked.state(), ([0.0; 3], false));
    }

    #[test]
    fn stuff_with_a_duration_is_gone_after_it() {
        let mut banked = banked();
        banked.run(ActionKind::LevelBankAddStuff, "Red", 60.0);
        banked.run(ActionKind::LevelBankAddStuff, "Blue", -1.0);

        banked.pass(Duration::from_secs(59));
        assert_eq!(banked.state(), ([1.0, 1.0, 2.0], true));
        banked.pass(Duration::from_secs(1));
        assert_eq!(banked.state(), ([0.0, 1.0, 1.0], true));
    }

    #[test]
    fn the_lua_call_a_bank_names_empties_it() {
        let mut banked = banked();
        for (function, left) in [("SLC_Other", 1.0), ("SLC_Shoot", 0.0)] {
            banked.run(ActionKind::LevelBankAddStuff, "Red", -1.0);

            let call = LuaCallParams {
                func_name: function.to_owned(),
                lua_call_type: LuaCallType::LevelBankZoneContainsGroup,
                call_param_list: vec![BANK],
                ..LuaCallParams::default()
            };
            banked.invoke(action(
                ActionKind::ServerLuaCall,
                ActionParams::Lua(Box::new(call)),
            ));

            assert_eq!(banked.state().0[0], left, "{function}");
        }
    }
}
