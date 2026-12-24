//! The quest fights that put another avatar in front or change the lent Traveler's element.

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::{change_element, check_change_trial_depot};
use open_shen_player_core::team::replace_current;
use open_shen_player_quest::api;
use open_shen_player_quest::state::QuestState;
use open_shen_resources::{ActionKind, ActionParams, AvatarByQuestParams, ConfigAction};
use open_shen_world_ability::{ExecCtx, ExecError, Executors};
use open_shen_world_combat::zero_energy;
use open_shen_world_scene::enter::is_entering;
use tracing::debug;

use crate::seam::avatar::team::dead_avatars;

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        let mut executors = world.resource_mut::<Executors>();
        executors
            .action(ActionKind::ChangeAvatarByQuest, change_avatar_by_quest)
            .expect("one executor per ability action kind");
        executors
            .action(ActionKind::SwitchTrialPlayerElement, switch_trial_element)
            .expect("one executor per ability action kind");
    });
}

/// Switches the sender's own team alone, whatever caster and target its client names.
fn change_avatar_by_quest(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::AvatarByQuest(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };

    let Some(player) = sender(world, ctx) else {
        return Ok(());
    };

    if let Err(refused) = switch(world, player, params) {
        debug!("{player} keeps its avatar: {refused}");
    }

    Ok(())
}

/// Changes the sender's lent Traveler alone, the player's own keeps its element.
fn switch_trial_element(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::TrialElement(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };

    let Some(player) = sender(world, ctx) else {
        return Ok(());
    };

    match check_change_trial_depot(world, player, params.depot) {
        Ok(plan) => {
            zero_energy(world, plan.avatar());
            change_element(world, plan);
        }
        Err(refused) => debug!("{player}'s lent Traveler keeps its element: {refused:?}"),
    }

    Ok(())
}

fn sender(world: &World, ctx: &ExecCtx) -> Option<Entity> {
    world.resource::<PlayerIndex>().get(ctx.sender?)
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
enum SwitchRefused {
    #[error("no quest of the switch is running")]
    NoQuest,
    #[error("a scene entry is under way")]
    Entering,
    #[error("the team has no avatar at position {0}")]
    NoAvatar(u32),
    #[error("the avatar at position {0} is dead")]
    Dead(u32),
}

fn switch(
    world: &mut World,
    player: Entity,
    params: &AvatarByQuestParams,
) -> Result<(), SwitchRefused> {
    let running = |quest| api::state(world, player, quest) == QuestState::Unfinished;
    if !params.quest_ids.iter().copied().any(running) {
        return Err(SwitchRefused::NoQuest);
    }

    if is_entering(world, player) {
        return Err(SwitchRefused::Entering);
    }

    let position = params.position;
    let absent = SwitchRefused::NoAvatar(position);
    let index = position.checked_sub(1).map(|index| index as usize);
    let avatar = index.and_then(|index| {
        let team = world.get::<ActiveTeam>(player)?;
        team.avatars.get(index).copied()
    });
    let Some(avatar) = avatar else {
        return Err(absent);
    };

    if dead_avatars(world).contains(&avatar) {
        return Err(SwitchRefused::Dead(position));
    }

    replace_current(world, player, avatar).map_err(|_| absent)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, OnceLock};

    use open_shen_player_core::team::lock::lock_guids;
    use open_shen_player_quest::{Gate, force_accept};
    use open_shen_resources::{
        MainQuestRow, QuestContent, QuestContentType, QuestTables, ResourcePack, SubQuestRow,
        Table, TypeName,
    };
    use open_shen_types::{LifeState, MainQuestId, QuestId};
    use open_shen_world_combat::Life;
    use open_shen_world_scene::kind::SceneKind;

    use super::*;
    use crate::coop::testing::{self, HOST};
    use crate::seam::facts::tests::{ELECTRO, HYDRO, PYRO, build_resonance_pack, obtained};

    /// Dottore's fight takes the lent team's avatars away one after another in this step.
    const FIGHT: QuestId = QuestId(601618);
    const LATER: QuestId = QuestId(601620);

    /// The avatars of the resonance tests, and main 6016's two steps.
    fn fight_pack() -> Arc<ResourcePack> {
        static PACK: OnceLock<Arc<ResourcePack>> = OnceLock::new();

        PACK.get_or_init(|| {
            let main = MainQuestId(6016);
            let row = MainQuestRow { id: main, ..MainQuestRow::default() };
            let never = || QuestContent {
                kind: TypeName::Known(QuestContentType::FinishPlot),
                ..QuestContent::default()
            };
            let step = |id| SubQuestRow {
                id,
                main,
                finish_cond: vec![never()],
                ..SubQuestRow::default()
            };
            let mut pack = build_resonance_pack("quest-fight");
            pack.set_quest(QuestTables::new(
                Table::from_rows("mains", vec![row]).unwrap(),
                Table::from_rows("subs", vec![step(FIGHT), step(LATER)]).unwrap(),
                Table::default(),
                Table::default(),
            ));

            Arc::new(pack)
        })
        .clone()
    }

    struct Fight {
        world: World,
        host: Entity,
        team: Vec<Entity>,
    }

    impl Fight {
        /// The host locked to a team of three led by its first, with `FIGHT` running.
        fn new() -> Self {
            let mut registrar = Registrar::new();
            registrar.add(open_shen_player_quest::PLUGIN);
            registrar.add(open_shen_world_ability::PLUGIN);
            testing::add_game(&mut registrar);
            let registry = Arc::new(registrar.finish().unwrap());

            let mut world = testing::world(&registry, HOST);
            world.insert_resource(GameData(fight_pack()));
            let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
            let team = obtained(&mut world, host, &[PYRO, HYDRO, ELECTRO]);
            let guids: Vec<_> = team
                .iter()
                .map(|avatar| world.get::<ObjectGuid>(*avatar).unwrap().0)
                .collect();
            lock_guids(&mut world, host, &guids).unwrap();
            force_accept(&mut world, host, FIGHT, Gate::Skip).unwrap();

            Self { world, host, team }
        }

        fn switch(&mut self, position: u32, quest: QuestId) -> Result<(), SwitchRefused> {
            let params = AvatarByQuestParams { position, quest_ids: vec![quest] };
            switch(&mut self.world, self.host, &params)
        }

        fn current(&self) -> Entity {
            self.world.get::<ActiveTeam>(self.host).unwrap().current
        }
    }

    #[test]
    fn a_running_fight_puts_the_avatar_at_its_position_in_front() {
        let mut fight = Fight::new();
        assert_eq!(fight.current(), fight.team[0]);

        for position in [3, 2, 1] {
            assert_eq!(fight.switch(position, FIGHT), Ok(()));
            assert_eq!(fight.current(), fight.team[position as usize - 1]);
        }
    }

    #[test]
    fn a_quest_that_does_not_run_switches_nobody() {
        let mut fight = Fight::new();

        assert_eq!(fight.switch(2, LATER), Err(SwitchRefused::NoQuest));
        assert_eq!(fight.current(), fight.team[0]);
    }

    #[test]
    fn a_position_outside_the_team_or_of_a_dead_avatar_switches_nobody() {
        let mut fight = Fight::new();
        let dead = Life { state: LifeState::Dead, ..Life::ALIVE };
        fight.world.entity_mut(fight.team[1]).insert(dead);

        assert_eq!(fight.switch(0, FIGHT), Err(SwitchRefused::NoAvatar(0)));
        assert_eq!(fight.switch(4, FIGHT), Err(SwitchRefused::NoAvatar(4)));
        assert_eq!(fight.switch(2, FIGHT), Err(SwitchRefused::Dead(2)));
        assert_eq!(fight.current(), fight.team[0]);
    }
}
