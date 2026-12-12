//! `gallery start|stop`: a gallery in a player's scene, as official GM `GALLERY`.

use open_shen_commands::{
    ArgType, Args, Failure, LookupKey, NodeDef, Reply, TargetRule, arg, command, literal, player,
    text,
};
use open_shen_ecs::prelude::{Entity, World, WorldCommand, WorldExec};
use open_shen_world_scene::enter::ScenePresence;
use tracing::warn;

use crate::PlayError;
use crate::gallery::{self, GalleryId, StopReason};

pub(crate) fn gallery() -> WorldCommand {
    command::<WorldExec>("gallery", "command.gallery")
        .summary("Start or stop a gallery in a player's scene.")
        .target(TargetRule::Online)
        .then(
            literal("start")
                .summary("Initialise and start a gallery for every player in the scene.")
                .then(player().then(gallery_id().runs(start))),
        )
        .then(
            literal("stop")
                .summary("Stop a running or only initialised gallery, uninterrupted.")
                .then(player().then(gallery_id().runs(stop))),
        )
}

fn gallery_id() -> NodeDef<WorldExec> {
    arg("gallery", ArgType::lookup(LookupKey::Gallery))
}

fn scene_of(world: &World, player: Entity) -> Result<Entity, Failure> {
    let presence = world.get::<ScenePresence>(player);

    presence.map(|presence| presence.scene).ok_or_else(|| {
        Failure::refused("The player is not in a scene. Try again once their scene has loaded.")
    })
}

fn start(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let id = args.id("gallery")?;
    let scene = scene_of(world, player)?;
    gallery::start(world, scene, GalleryId(id)).map_err(|error| not_started(id, &error))?;

    Ok(Reply::success(text!("Started gallery {id:value}.", id)))
}

fn not_started(id: u32, error: &PlayError) -> Failure {
    match error {
        PlayError::UnknownGallery(_) => Failure::not_found(format!("No gallery has the id {id}.")),
        PlayError::GalleryRefused { code, .. } => Failure::refused(format!(
            "Gallery {id} did not start ({code}). Check that it is not running already and \
             that the player is in its scene, outside a home and in no other gallery, then try \
             again."
        )),
        other => {
            warn!(%other, "gallery {id} did not start");
            Failure::refused(format!(
                "Gallery {id} did not start. The server log has the reason."
            ))
        }
    }
}

fn stop(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let id = args.id("gallery")?;
    let scene = scene_of(world, player)?;
    let held = gallery::find(world, scene, GalleryId(id)).ok_or_else(|| {
        Failure::not_found(format!(
            "Gallery {id} is not running in the player's scene."
        ))
    })?;
    gallery::stop(world, held, StopReason::None, false);

    Ok(Reply::success(text!("Stopped gallery {id:value}.", id)))
}

#[cfg(test)]
mod tests {
    use open_shen_commands::{
        ArgValue, Caller, Candidate, CommandRegistry, Context, HelpLayout, Lookup, LookupCx,
        OnlinePlayer, Players, Resolved, TargetSource,
    };
    use open_shen_types::{PermissionSet, Retcode, Uid};

    use super::*;
    use crate::testing::{Harness, OWNER, TIMED};

    const ME: Uid = Uid(100_000_001);

    /// Any decimal id of any table.
    struct Ids;

    impl Lookup for Ids {
        fn resolve(&self, _: LookupKey, word: &str, _: &LookupCx<'_>) -> Resolved {
            word.parse()
                .map_or(Resolved::None { closest: Vec::new() }, Resolved::One)
        }

        fn suggest(&self, _: LookupKey, _: &str, _: &LookupCx<'_>) -> Vec<Candidate> {
            Vec::new()
        }
    }

    struct Nobody;

    impl Players for Nobody {
        fn online(&self, _: &str) -> Vec<OnlinePlayer> {
            Vec::new()
        }

        fn known(&self, _: Uid) -> bool {
            false
        }
    }

    fn parsed(line: &str) -> Result<Args, String> {
        let trees = CommandRegistry::new(vec![gallery()]).unwrap();
        let held = PermissionSet::all();
        let cx = Context {
            caller: Caller::Player(ME),
            permissions: &held,
            target: TargetSource::None,
            lookup: &Ids,
            players: &Nobody,
            help: HelpLayout::Unpaged,
            locale: Default::default(),
        };

        let parsed = trees.commands()[0].parse(line, &cx);
        parsed
            .map(|parsed| parsed.args)
            .map_err(|error| error.kind.to_string())
    }

    #[test]
    fn gallery_takes_the_verb_then_the_target_then_the_gallery() {
        let start = parsed("gallery START @s 89305").unwrap();
        let stop = parsed("gallery stop @100000002 89305").unwrap();

        assert!(start.has("start"));
        assert_eq!(start.id("gallery").unwrap(), 89_305);
        assert!(stop.has("stop"));
        for line in [
            "gallery start 89305",
            "gallery start 89305 @s",
            "gallery stop @s",
            "gallery start @s 1 2",
            "gallery init @s 1",
            "gallery 89305",
        ] {
            assert!(parsed(line).is_err(), "{line}");
        }
    }

    #[test]
    fn a_refused_start_reads_as_a_sentence_with_its_retcode() {
        let refused = PlayError::GalleryRefused { id: GalleryId(89_305), code: Retcode::FAIL };
        let unknown = PlayError::UnknownGallery(GalleryId(1));

        let refused = not_started(89_305, &refused).text.to_plain();
        assert!(
            refused.starts_with("Gallery 89305 did not start (retcode -1, RET_FAIL). "),
            "{refused}"
        );
        assert_eq!(
            not_started(1, &unknown).text.to_plain(),
            "No gallery has the id 1."
        );
    }

    #[test]
    fn a_started_gallery_reply_styles_its_id_as_a_value() {
        let mut harness = Harness::new();
        harness.load_control_group();
        let owner = harness.player(OWNER);
        let args: Args = [("gallery", ArgValue::Id(TIMED.0))].into_iter().collect();

        let started = start(&mut harness.world, owner, &args).unwrap();

        assert_eq!(started.lines[0].to_plain(), "Started gallery 1001.");
        assert_eq!(
            started.lines[0],
            text!("Started gallery {id:value}.", id = 1001)
        );
    }
}
