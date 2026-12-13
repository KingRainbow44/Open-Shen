//! `widget`: clear a player's gadget cooldowns, or catch an animal with Linnea's or a gadget net.

use open_shen_commands::{
    ArgType, Args, Failure, LookupKey, Reply, TargetRule, Text, arg, command, literal, player, text,
};
use open_shen_ecs::prelude::{Avatar, Entity, PlayerUid, World, WorldCommand, WorldExec};
use open_shen_feature_widget::slot::WidgetSlots;
use open_shen_proto::game::WidgetCaptureAnimalReq;
use open_shen_transport::admin::AdminError;
use open_shen_types::{MonsterId, Retcode};
use open_shen_world_ability::AvatarCaptureRequested;
use open_shen_world_gadget::monster::Monster;
use open_shen_world_scene::aoi::PlayerView;
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::team::current_avatar;

/// Linnea's `CaptureAnimalByAvatar` tags in the 7.2 data.
const AVATAR_NET_TAGS: [u32; 3] = [1001, 1002, 1003];

pub(crate) fn widget() -> WorldCommand {
    let monster = || arg("monster", ArgType::lookup(LookupKey::CatchableMonster));

    command("widget", "command.widget")
        .summary("Clear a player's gadget cooldowns, or catch an animal with a net.")
        .target(TargetRule::Online)
        .then(
            literal("clearcd")
                .summary("Clear every gadget cooldown, as after a rewound clock.")
                .then(player().runs(clear_cooldowns as WorldExec)),
        )
        .then(
            literal("catch")
                .summary("Settle Linnea's net from the current avatar at the nearest such monster.")
                .then(player().then(monster().runs(avatar_catch as WorldExec))),
        )
        .then(
            literal("net")
                .summary("Send the slotted gadget net's catch at the nearest such monster.")
                .then(player().then(monster().runs(net_catch as WorldExec))),
        )
}

fn clear_cooldowns(world: &mut World, player: Entity, _: &Args) -> Result<Reply, Failure> {
    let cleared = open_shen_feature_widget::cooldown::clear(world, player);
    let cleared = Text::new()
        .plain("Cleared ")
        .counted(
            i64::try_from(cleared).unwrap_or(i64::MAX),
            "group",
            "groups",
        )
        .plain(" of gadget cooldowns.");

    Ok(Reply::success(cleared))
}

/// Linnea's arrow settled at once, for a catch tested without aiming it.
fn avatar_catch(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let monster = MonsterId(args.id("monster")?);
    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);
    let uid = uid.ok_or_else(|| Failure::not_found("The target is not a player."))?;
    let avatar = field_avatar(world, player)?;
    let avatar_id = world
        .get::<Avatar>(avatar)
        .ok_or_else(no_field_avatar)?
        .avatar_id;
    let target = nearest_in_view(world, player, avatar, monster)?;

    let requested = AvatarCaptureRequested {
        uid,
        avatar: avatar_id,
        target,
        capture_tags: AVATAR_NET_TAGS.to_vec(),
    };

    crate::seam::settle_avatar_catch(world, &requested)
        .map_err(|error| Failure::refused(format!("The net caught nothing: {error}.")))?;

    Ok(Reply::success(text!(
        "Player {uid:player} caught monster {monster:value}.",
        uid,
        monster = monster.0
    )))
}

/// The slotted net's `WidgetCaptureAnimalReq`, as the client sends it once the net hits.
fn net_catch(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let monster = MonsterId(args.id("monster")?);
    let material = world
        .get::<WidgetSlots>(player)
        .and_then(|slots| slots.quick_use)
        .ok_or_else(|| Failure::refused("The player has no gadget slotted."))?;
    let avatar = field_avatar(world, player)?;
    let target = nearest_in_view(world, player, avatar, monster)?;
    let entity_id = world
        .get::<InScene>(target)
        .ok_or_else(|| Failure::not_found(format!("Monster {} left the scene.", monster.0)))?
        .id;

    let req = WidgetCaptureAnimalReq {
        entity_id: entity_id.raw(),
        material_id: material.0,
        ..WidgetCaptureAnimalReq::default()
    };

    match Retcode(crate::seam::capture_by_console(world, player, req)) {
        retcode if retcode.is_success() => Ok(Reply::success(text!(
            "Net {net:value} caught monster {monster:value}.",
            net = material.0,
            monster = monster.0
        ))),
        retcode => Err(Failure::refused(
            AdminError::Rejected(retcode).message(args.locale()),
        )),
    }
}

fn field_avatar(world: &World, player: Entity) -> Result<Entity, Failure> {
    current_avatar(world, player).ok_or_else(no_field_avatar)
}

fn no_field_avatar() -> Failure {
    Failure::refused("The player has no avatar on the field.")
}

/// The player's visible monster of that id closest to `avatar`.
fn nearest_in_view(
    world: &World,
    player: Entity,
    avatar: Entity,
    monster: MonsterId,
) -> Result<Entity, Failure> {
    let not_in_view = || Failure::not_found(format!("No monster {} is in view.", monster.0));
    let from = world.get::<Transform>(avatar).ok_or_else(not_in_view)?.pos;
    let view = world.get::<PlayerView>(player).ok_or_else(not_in_view)?;
    let mut candidates = Vec::new();
    for &entity in view.visible.keys() {
        let is_it = world
            .get::<Monster>(entity)
            .is_some_and(|it| it.monster_id == monster);
        if let (true, Some(at)) = (is_it, world.get::<Transform>(entity)) {
            candidates.push((from.distance(at.pos), entity));
        }
    }

    let nearest = candidates.into_iter().min_by(|a, b| a.0.total_cmp(&b.0));

    nearest.map(|(_, entity)| entity).ok_or_else(not_in_view)
}

#[cfg(test)]
mod tests {
    use open_shen_commands::CommandDef;

    use crate::commands::line::handler::Handler;
    use crate::commands::testing::parsed;

    fn widget() -> CommandDef<Handler> {
        super::widget().map_runs(Handler::World)
    }

    #[test]
    fn widget_takes_clearcd_or_a_net_with_the_target_then_one_monster() {
        assert!(
            parsed(widget(), "widget CLEARCD @s")
                .unwrap()
                .has("clearcd")
        );
        let caught = parsed(widget(), "widget catch @s 28021403").unwrap();
        let net = parsed(widget(), "widget Net Lumine 28050101").unwrap();

        assert_eq!(caught.id("monster").unwrap(), 28021403);
        assert!(net.has("net"));
        assert_eq!(net.id("monster").unwrap(), 28050101);
        for line in [
            "widget clearcd",
            "widget clearcd @s 1",
            "widget catch 28021403",
            "widget catch 28021403 @s",
            "widget catch @s",
            "widget net @s 1 2",
            "widget clear @s",
        ] {
            assert!(
                parsed(widget(), line).unwrap_err().starts_with("Error: "),
                "{line}"
            );
        }
    }
}
