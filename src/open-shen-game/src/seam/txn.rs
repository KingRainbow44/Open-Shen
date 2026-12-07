//! Check, then apply: a refused request answers its retcode and changes nothing else.

use open_shen_ecs::prelude::World;
use open_shen_proto::game::Retcode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rejected(pub Retcode);

impl From<Retcode> for Rejected {
    fn from(retcode: Retcode) -> Self {
        Self(retcode)
    }
}

/// `check` writes only its refusal notify.
///
/// `apply` runs once it passed and cannot fail.
pub(crate) fn transact<P>(
    world: &mut World,
    check: impl FnOnce(&mut World) -> Result<P, Rejected>,
    apply: impl FnOnce(&mut World, P),
) -> Result<(), Rejected> {
    let plan = check(world)?;
    apply(world, plan);

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::Resource;

    use super::*;

    #[derive(Resource, Default)]
    struct Applied(Vec<u32>);

    fn world() -> World {
        let mut world = World::new();
        world.init_resource::<Applied>();

        world
    }

    fn record(world: &mut World, plan: u32) {
        world.resource_mut::<Applied>().0.push(plan);
    }

    #[test]
    fn transact_applies_nothing_when_a_check_rejects() {
        let mut world = world();
        let refused = Rejected(Retcode::ITEM_EXCEED_LIMIT);
        let result = transact(&mut world, |_| Err::<u32, _>(refused), record);
        assert_eq!(result, Err(refused));
        assert!(world.resource::<Applied>().0.is_empty());
    }

    #[test]
    fn transact_applies_once_after_every_check_passed() {
        let mut world = world();
        let result = transact(&mut world, |_| Ok(7), record);
        assert_eq!(result, Ok(()));
        assert_eq!(world.resource::<Applied>().0, [7]);
    }
}
