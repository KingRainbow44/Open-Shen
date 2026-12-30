//! Login burst ranks: each component's notifies go out in rank order, in steps of 100.

use open_shen_ecs::prelude::LoginRank;

/// `PlayerDataNotify` goes before every other component's notifies, so basic comes first.
pub const RANK_BASIC: LoginRank = LoginRank(100);
pub const RANK_ITEM: LoginRank = LoginRank(400);
pub const RANK_AVATAR: LoginRank = LoginRank(500);
/// No 3.4 component: a held player's live fight props, after the avatar burst's snapshot.
pub const RANK_COMBAT: LoginRank = LoginRank(550);
/// After the avatars, not at 300: the team notifies need the avatars before them.
pub const RANK_SCENE: LoginRank = LoginRank(600);
pub const RANK_QUEST: LoginRank = LoginRank(700);
pub const RANK_TALK: LoginRank = LoginRank(800);
pub const RANK_MP: LoginRank = LoginRank(1200);
pub const RANK_COOK: LoginRank = LoginRank(1300);
pub const RANK_DAILY_TASK: LoginRank = LoginRank(1700);
pub const RANK_GACHA: LoginRank = LoginRank(1900);
pub const RANK_GIVING: LoginRank = LoginRank(2000);
pub const RANK_FORGE: LoginRank = LoginRank(2100);
pub const RANK_INVESTIGATION: LoginRank = LoginRank(2200);
pub const RANK_ACTIVITY: LoginRank = LoginRank(2300);
pub const RANK_WATCHER: LoginRank = LoginRank(2400);
pub const RANK_TOWER: LoginRank = LoginRank(2600);
pub const RANK_SIGN_IN: LoginRank = LoginRank(2700);
pub const RANK_RECHARGE: LoginRank = LoginRank(2800);
pub const RANK_BLOSSOM: LoginRank = LoginRank(2900);
pub const RANK_BATTLE_PASS: LoginRank = LoginRank(3000);
pub const RANK_TRIAL_AVATAR: LoginRank = LoginRank(3200);
pub const RANK_ACHIEVEMENT: LoginRank = LoginRank(3400);
pub const RANK_CODEX: LoginRank = LoginRank(3500);
pub const RANK_HUNTING: LoginRank = LoginRank(3700);
pub const RANK_REPUTATION: LoginRank = LoginRank(3900);
pub const RANK_WIDGET: LoginRank = LoginRank(4000);
pub const RANK_COOP: LoginRank = LoginRank(4100);
pub const RANK_SCENE_PLAY: LoginRank = LoginRank(4200);
pub const RANK_COMBINE: LoginRank = LoginRank(4300);
pub const RANK_OFFERING: LoginRank = LoginRank(4400);
pub const RANK_REUNION: LoginRank = LoginRank(4500);
pub const RANK_ROUTINE: LoginRank = LoginRank(4600);
pub const RANK_OP_ACTIVITY: LoginRank = LoginRank(4900);
pub const RANK_REGION_SEARCH: LoginRank = LoginRank(5200);
pub const RANK_HOME: LoginRank = LoginRank(5300);
/// Not a 3.4 rank: the rest of the home burst, after the seam's basic info outside the home.
pub const RANK_HOME_DATA: LoginRank = LoginRank(5350);
pub const RANK_H5_ACTIVITY: LoginRank = LoginRank(5500);
pub const RANK_GROUP_LINK: LoginRank = LoginRank(5800);
pub const RANK_FISHING: LoginRank = LoginRank(5900);
pub const RANK_FIREWORKS: LoginRank = LoginRank(6000);
pub const RANK_UGC: LoginRank = LoginRank(6300);
pub const RANK_ARANARA_COLLECTION: LoginRank = LoginRank(6700);
pub const RANK_GCG: LoginRank = LoginRank(6800);
/// No 3.4 component: the tribe data notify came later.
pub const RANK_TRIBE: LoginRank = LoginRank(6900);
/// No 3.4 component: the ice creatures came with Snezhnaya.
pub const RANK_ICE_CREATURE: LoginRank = LoginRank(6950);
/// No 3.4 component: the intel came with Nefer.
pub const RANK_INTELLIGENCE: LoginRank = LoginRank(6960);
/// No 3.4 component: the Theater came later still.
pub const RANK_ROLE_COMBAT: LoginRank = LoginRank(7000);
/// No 3.4 component: Envisaged Echoes came with the Theater's later seasons.
pub const RANK_CHAR_MASTER: LoginRank = LoginRank(7100);

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::{Entity, Registrar, Resource, World};

    use super::*;

    const ALL: [LoginRank; 49] = [
        RANK_BASIC,
        RANK_ITEM,
        RANK_AVATAR,
        RANK_COMBAT,
        RANK_SCENE,
        RANK_QUEST,
        RANK_TALK,
        RANK_MP,
        RANK_COOK,
        RANK_DAILY_TASK,
        RANK_GACHA,
        RANK_GIVING,
        RANK_FORGE,
        RANK_INVESTIGATION,
        RANK_ACTIVITY,
        RANK_WATCHER,
        RANK_TOWER,
        RANK_SIGN_IN,
        RANK_RECHARGE,
        RANK_BLOSSOM,
        RANK_BATTLE_PASS,
        RANK_TRIAL_AVATAR,
        RANK_ACHIEVEMENT,
        RANK_CODEX,
        RANK_HUNTING,
        RANK_REPUTATION,
        RANK_WIDGET,
        RANK_COOP,
        RANK_SCENE_PLAY,
        RANK_COMBINE,
        RANK_OFFERING,
        RANK_REUNION,
        RANK_ROUTINE,
        RANK_OP_ACTIVITY,
        RANK_REGION_SEARCH,
        RANK_HOME,
        RANK_HOME_DATA,
        RANK_H5_ACTIVITY,
        RANK_GROUP_LINK,
        RANK_FISHING,
        RANK_FIREWORKS,
        RANK_UGC,
        RANK_ARANARA_COLLECTION,
        RANK_GCG,
        RANK_TRIBE,
        RANK_ICE_CREATURE,
        RANK_INTELLIGENCE,
        RANK_ROLE_COMBAT,
        RANK_CHAR_MASTER,
    ];

    #[derive(Resource, Default)]
    struct Order(Vec<&'static str>);

    fn hook(name: &'static str) -> fn(&mut World, Entity) {
        match name {
            "basic" => |world, _| world.resource_mut::<Order>().0.push("basic"),
            "avatar" => |world, _| world.resource_mut::<Order>().0.push("avatar"),
            "scene" => |world, _| world.resource_mut::<Order>().0.push("scene"),
            "scene-too" => |world, _| world.resource_mut::<Order>().0.push("scene-too"),
            _ => |world, _| world.resource_mut::<Order>().0.push("item"),
        }
    }

    fn burst(registrations: &[(LoginRank, &'static str)]) -> Vec<&'static str> {
        let mut registrar = Registrar::new();
        for &(rank, name) in registrations {
            registrar.login_notify(rank, hook(name));
        }

        let registry = registrar.finish().unwrap();
        let mut world = World::new();
        world.init_resource::<Order>();
        let player = world.spawn_empty().id();
        registry.run_login_burst(&mut world, player);

        world.remove_resource::<Order>().unwrap().0
    }

    #[test]
    fn burst_hooks_run_in_rank_order_whatever_the_registration_order() {
        let order = burst(&[
            (RANK_SCENE, "scene"),
            (RANK_BASIC, "basic"),
            (RANK_AVATAR, "avatar"),
            (RANK_ITEM, "item"),
        ]);
        assert_eq!(order, ["basic", "item", "avatar", "scene"]);
    }

    #[test]
    fn equal_ranks_keep_registration_order() {
        let order = burst(&[(RANK_SCENE, "scene-too"), (RANK_SCENE, "scene")]);
        assert_eq!(order, ["scene-too", "scene"]);
    }

    #[test]
    fn player_data_rank_is_the_lowest() {
        assert!(ALL.iter().all(|&rank| rank >= RANK_BASIC));
        assert!(
            ALL.windows(2).all(|pair| pair[0] < pair[1]),
            "ranks are unique and sorted"
        );
    }
}
