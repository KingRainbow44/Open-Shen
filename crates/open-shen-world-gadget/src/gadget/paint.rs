//! Objects that take paint: the board their client saves and asks back, and what it must show.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    GadgetDrawPlayLoadReq, GadgetDrawPlayLoadRsp, GadgetDrawPlaySaveReq, GadgetDrawPlaySaveRsp,
    Retcode,
};
use open_shen_resources::key_hash;
use open_shen_types::{AbilityHash, EntityId};
use open_shen_world_ability::values::ServerGlobalValues;
use open_shen_world_ability::{Abilities, ExecCtx, PaintBoard, synced_paint};

use crate::gadget::Gadget;
use crate::interact::visible_gadget;

/// The ability whose client compares the colors of a board and asks for the finished state.
const SCORE_ABILITY: &str = "SceneObj_Area_Nt_Property_Ani_Prop_Paintprop_SplashDraw_ScoreState";
const COMPARE_TYPE: &str = "SGV_ColorScore_CompareType";
const CHECK_COLOR: &str = "SGV_ColorScore_CheckColor";
/// The color the object is painted in from the start.
const SET_COLOR: &str = "SGV_ColorScore_SetColor";

/// `SGV_ColorScore_CompareType` for "at least that much of the color", any other is "at most".
const AT_LEAST: f32 = 1.0;

/// The board its client last saved, which outlives the object's entity where its state does.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct SavedPaint(pub PaintBoard);

pub(crate) fn on_load(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GadgetDrawPlayLoadReq,
) -> GadgetDrawPlayLoadRsp {
    let found = paintable(world, ctx, req.entity_id);
    let board = found.as_ref().ok().map(|gadget| shown(world, *gadget));
    let board = board.unwrap_or_default();

    GadgetDrawPlayLoadRsp {
        retcode: found.err().unwrap_or(Retcode::SUCC).0,
        entity_id: req.entity_id,
        paint_info_list: board.shots().to_vec(),
        paint_count_list: board.receiver_counts().to_vec(),
        ..GadgetDrawPlayLoadRsp::default()
    }
}

/// The client saves a board five seconds after its last shot, or as the object is finished.
pub(crate) fn on_save(
    world: &mut World,
    ctx: &HandlerCtx,
    req: GadgetDrawPlaySaveReq,
) -> GadgetDrawPlaySaveRsp {
    let entity_id = req.entity_id;
    let saved = paintable(world, ctx, entity_id).and_then(|gadget| {
        let board = PaintBoard::new(req.paint_info_list, req.paint_count_list)
            .ok_or(Retcode::GADGET_DRAW_PLAY_OVER_LIMIT)?;
        world.entity_mut(gadget).insert(SavedPaint(board));

        Ok(())
    });

    GadgetDrawPlaySaveRsp {
        retcode: saved.err().unwrap_or(Retcode::SUCC).0,
        entity_id,
        ..GadgetDrawPlaySaveRsp::default()
    }
}

/// The gadget of that id in the player's view, if it takes paint.
fn paintable(world: &World, ctx: &HandlerCtx, entity_id: u32) -> Result<Entity, Retcode> {
    let gadget = visible_gadget(world, ctx.player, EntityId::from_raw(entity_id))
        .filter(|entity| world.get::<Gadget>(*entity).is_some())
        .ok_or(Retcode::GADGET_DRAW_PLAY_GADGET_NOT_EXIST)?;

    match synced_paint(world, gadget) {
        Some(_) => Ok(gadget),
        None => Err(Retcode::GADGET_DRAW_PLAY_COMP_NOT_EXIST),
    }
}

/// The synced board, or the saved one while that has no color.
fn shown(world: &World, gadget: Entity) -> PaintBoard {
    let synced = synced_paint(world, gadget).unwrap_or_default();

    match world.get::<SavedPaint>(gadget) {
        Some(saved) if synced.is_blank() => saved.0.clone(),
        _ => synced,
    }
}

/// Whether the paint on the object allows the state its score ability asks for.
///
/// True for every other ability. Only the client can measure how much of the object it covers.
/// A sanity check, no protection: the board is the client's word too.
pub(super) fn allows_state(world: &World, ctx: &ExecCtx) -> bool {
    let from_score = world
        .get::<Abilities>(ctx.caster)
        .and_then(|abilities| abilities.get(ctx.ability))
        .is_some_and(|instance| instance.config.hash == AbilityHash::of(SCORE_ABILITY));
    if !from_score {
        return true;
    }

    if ctx.target != ctx.caster {
        return false;
    }

    let held_value = |name| {
        world
            .get::<ServerGlobalValues>(ctx.caster)
            .and_then(|values| values.get(key_hash(name)))
    };
    let wanted = held_value(CHECK_COLOR).unwrap_or_default();
    // Below 0 the object wants no color.
    if wanted < 0.0 {
        return true;
    }

    let wanted = wanted as u32;
    let board = shown(world, ctx.caster);
    let set_color = held_value(SET_COLOR).map(|color| color as u32);
    let mut colors = board.colors().chain(set_color);

    if held_value(COMPARE_TYPE) == Some(AT_LEAST) {
        colors.any(|color| color == wanted)
    } else {
        colors.any(|color| color != wanted)
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_proto::game::{
        AbilityInvocationsNotify, AbilityInvokeArgument, AbilityInvokeEntry,
        AbilityInvokeEntryHead, AbilityMixinAvatarDrawPlaySyncMixin,
    };
    use open_shen_resources::{ActionParams, GadgetStateParams, MixinKind, Site};
    use open_shen_types::{Uid, Vec3};
    use open_shen_world_group::group::{FromGroup, Group};

    use super::*;
    use crate::gadget::state::{gadget_state, revert_to_script};
    use crate::testing::{GUEST, HARNESS_AREAS, Harness, OWNER, PLAIN, test_pack};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    const OUT_OF_SIGHT: Vec3 = Vec3::new(1900.0, 0.0, 1900.0);
    /// The alpaca statue of `SceneObj_Area_Nt_Property_Ani_Prop_Paintprop_SplashDraw_02_06`.
    const STATUE: u32 = 73_021_144;
    const FINISHED: u32 = 201;
    const RED: u32 = 0x01EC_1800;
    /// The same shot in blue, color 4.
    const BLUE: u32 = RED + 4;
    const BLANK: u32 = 0x01FB_F7E7;
    const BLANK_COLOR: f32 = 7.0;

    const WANTS_RED: [(&str, f32); 2] = [(COMPARE_TYPE, AT_LEAST), (CHECK_COLOR, 0.0)];

    /// Two gadgets of `gadget_id` side by side, configs 1 and 2.
    fn script(gadget_id: u32, fields: &str) -> String {
        let gadget = |config: u32| {
            format!(
                "{{ config_id = {config}, gadget_id = {gadget_id}, \
                   pos = {{ x = {}, y = 0, z = 150 }}, level = 1, state = 0{fields} }}",
                149 + config
            )
        };

        format!(
            "gadgets = {{ {}, {} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1, 2 }}, rand_weight = 100 }} }}\n",
            gadget(1),
            gadget(2)
        )
    }

    /// A statue whose line gives it `values`, None without a pack.
    fn statue(values: &[(&str, f32)]) -> Option<(Harness, Entity)> {
        let given: String = values
            .iter()
            .map(|(name, value)| format!("[\"{name}\"] = {value}, "))
            .collect();
        let fields = format!(", server_global_value_config = {{ {given} }}");
        let source = script(STATUE, &fields);
        let data = test_pack(&HARNESS_AREAS)?;
        let mut harness = Harness::with_data(&[(7, AT, source.as_str())], data);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let statue = harness.gadget(group, 1).expect("the statue");

        Some((harness, statue))
    }

    /// The statue beside the first one.
    fn neighbour(harness: &Harness, statue: Entity) -> Entity {
        let group = harness.world.get::<FromGroup>(statue).expect("its group");

        harness.gadget(group.group, 2).expect("the second statue")
    }

    fn ctx(harness: &Harness, uid: Uid) -> HandlerCtx {
        HandlerCtx {
            uid,
            player: harness.player(uid),
            client_seq: Default::default(),
            sent_ms: None,
        }
    }

    fn save(harness: &mut Harness, uid: Uid, statue: Entity, shots: &[u32]) -> Retcode {
        let req = GadgetDrawPlaySaveReq {
            entity_id: harness.entity_id(statue).raw(),
            paint_info_list: shots.to_vec(),
            paint_count_list: vec![shots.len() as u32],
            ..GadgetDrawPlaySaveReq::default()
        };
        let ctx = ctx(harness, uid);

        Retcode(on_save(&mut harness.world, &ctx, req).retcode)
    }

    fn load(harness: &mut Harness, uid: Uid, entity: Entity) -> Result<Vec<u32>, Retcode> {
        let entity_id = harness.entity_id(entity).raw();
        let req = GadgetDrawPlayLoadReq { entity_id, ..Default::default() };
        let ctx = ctx(harness, uid);
        let rsp = on_load(&mut harness.world, &ctx, req);
        assert_eq!(rsp.entity_id, entity_id);
        let total: u32 = rsp.paint_count_list.iter().sum();
        assert_eq!(total as usize, rsp.paint_info_list.len());

        match Retcode(rsp.retcode) {
            Retcode::SUCC => Ok(rsp.paint_info_list),
            refused => Err(refused),
        }
    }

    /// The instance and local id of the first site `matches` picks among the gadget's abilities.
    fn site_of(harness: &Harness, gadget: Entity, matches: fn(&Site) -> bool) -> (u32, i32) {
        let abilities = harness.world.get::<Abilities>(gadget).expect("abilities");
        abilities
            .iter()
            .find_map(|instance| {
                let mut sites = instance.config.sites.iter();
                let (local_id, _) = sites.find(|(_, site)| matches(site))?;
                Some((instance.id.0, local_id))
            })
            .expect("the config names the site")
    }

    fn is_sync(site: &Site) -> bool {
        matches!(site, Site::Mixin(mixin) if mixin.kind == MixinKind::DrawPlaySync)
    }

    fn finishes(site: &Site) -> bool {
        let Site::Action(action) = site else {
            return false;
        };

        matches!(
            action.params,
            ActionParams::GadgetState(GadgetStateParams { state: FINISHED, .. })
        )
    }

    fn invoke(
        harness: &mut Harness,
        gadget: Entity,
        target: Entity,
        site: (u32, i32),
        data: AbilityData,
    ) {
        let (instanced_ability_id, local_id) = site;
        let head = AbilityInvokeEntryHead {
            instanced_ability_id,
            local_id,
            target_id: harness.entity_id(target).raw(),
            ..AbilityInvokeEntryHead::default()
        };
        let entry = AbilityInvokeEntry {
            entity_id: harness.entity_id(gadget).raw(),
            head: Some(head),
            ability_data: data,
            ..AbilityInvokeEntry::default()
        };

        let notify = AbilityInvocationsNotify {
            invokes: vec![entry],
            ..AbilityInvocationsNotify::default()
        };
        harness.notify(OWNER, notify);
        harness.settle();
    }

    fn paint(harness: &mut Harness, gadget: Entity, shot: u32) {
        let site = site_of(harness, gadget, is_sync);
        let sync = AbilityMixinAvatarDrawPlaySyncMixin {
            paint_info_list: vec![shot],
            paint_count_list: vec![1],
            is_host: true,
            ..AbilityMixinAvatarDrawPlaySyncMixin::default()
        };

        invoke(
            harness,
            gadget,
            gadget,
            site,
            AbilityData::AbilityMixinAvatarDrawPlaySyncMixin(sync),
        );
    }

    /// Asks for the finished state of `target` with the score ability of `gadget`.
    fn finish(harness: &mut Harness, gadget: Entity, target: Entity) -> bool {
        let site = site_of(harness, gadget, finishes);
        let argument = AbilityInvokeArgument::ABILITY_NONE;
        let data = AbilityData::Raw { argument, origin: 0, bytes: Vec::new() };
        invoke(harness, gadget, target, site, data);

        gadget_state(&harness.world, target) == Some(FINISHED)
    }

    #[test]
    fn a_statue_is_finished_only_with_a_shot_of_the_color_it_wants() {
        let Some((mut harness, statue)) = statue(&WANTS_RED) else {
            return;
        };

        assert!(!finish(&mut harness, statue, statue));
        for shot in [BLANK, BLUE] {
            paint(&mut harness, statue, shot);
            assert!(!finish(&mut harness, statue, statue), "{shot:#x}");
        }

        paint(&mut harness, statue, RED);
        assert!(finish(&mut harness, statue, statue));
    }

    #[test]
    fn a_painted_statue_finishes_itself_but_not_the_one_beside_it() {
        let Some((mut harness, statue)) = statue(&WANTS_RED) else {
            return;
        };

        let beside = neighbour(&harness, statue);
        paint(&mut harness, statue, RED);

        assert!(!finish(&mut harness, statue, beside));
        assert!(finish(&mut harness, statue, statue));
    }

    #[test]
    fn a_statue_that_wants_little_blank_is_finished_by_any_color() {
        let at_most_blank = [(COMPARE_TYPE, 2.0), (CHECK_COLOR, BLANK_COLOR)];
        let Some((mut harness, statue)) = statue(&at_most_blank) else {
            return;
        };

        paint(&mut harness, statue, BLANK);
        assert!(!finish(&mut harness, statue, statue));
        paint(&mut harness, statue, BLUE);
        assert!(finish(&mut harness, statue, statue));
    }

    #[test]
    fn a_statue_set_to_its_color_or_wanting_none_needs_no_shot() {
        let set_to_red = [WANTS_RED[0], WANTS_RED[1], (SET_COLOR, 0.0)];
        let wants_none = [(COMPARE_TYPE, AT_LEAST), (CHECK_COLOR, -1.0)];
        for values in [&set_to_red[..], &wants_none] {
            let Some((mut harness, statue)) = statue(values) else {
                return;
            };

            assert!(finish(&mut harness, statue, statue), "{values:?}");
        }
    }

    #[test]
    fn a_saved_board_finishes_a_statue_whose_synced_one_is_blank() {
        let Some((mut harness, statue)) = statue(&WANTS_RED) else {
            return;
        };

        save(&mut harness, OWNER, statue, &[RED]);
        paint(&mut harness, statue, BLANK);
        assert!(finish(&mut harness, statue, statue));
    }

    #[test]
    fn the_config_of_a_statue_names_every_value_its_score_reads() {
        let Some((harness, statue)) = statue(&[]) else {
            return;
        };

        let values = harness.world.get::<ServerGlobalValues>(statue);
        let held = |name| values.expect("start values").get(key_hash(name));
        assert_eq!(held(COMPARE_TYPE), Some(0.0));
        assert_eq!(held(CHECK_COLOR), Some(0.0));
        assert_eq!(held(SET_COLOR), Some(BLANK_COLOR));
    }

    #[test]
    fn a_load_gives_the_synced_board_and_the_saved_one_while_that_is_blank() {
        let Some((mut harness, statue)) = statue(&WANTS_RED) else {
            return;
        };

        assert_eq!(load(&mut harness, OWNER, statue), Ok(vec![]));
        let saved = save(&mut harness, OWNER, statue, &[RED, BLUE]);
        assert_eq!(saved, Retcode::SUCC);
        assert_eq!(load(&mut harness, OWNER, statue), Ok(vec![RED, BLUE]));

        paint(&mut harness, statue, BLANK);
        assert_eq!(load(&mut harness, OWNER, statue), Ok(vec![RED, BLUE]));

        paint(&mut harness, statue, BLUE);
        assert_eq!(load(&mut harness, OWNER, statue), Ok(vec![BLUE]));
    }

    #[test]
    fn only_a_player_who_sees_the_statue_saves_or_loads_its_board() {
        let Some((mut harness, statue)) = statue(&WANTS_RED) else {
            return;
        };

        let scene = harness.big_world();
        harness.add_guest();
        let guest = harness.enter(GUEST, scene, OUT_OF_SIGHT);
        let unseen = Retcode::GADGET_DRAW_PLAY_GADGET_NOT_EXIST;
        assert_eq!(save(&mut harness, GUEST, statue, &[RED]), unseen);
        assert_eq!(load(&mut harness, GUEST, statue), Err(unseen));

        harness.walk(guest, AT);
        assert_eq!(save(&mut harness, GUEST, statue, &[RED]), Retcode::SUCC);
        assert_eq!(load(&mut harness, GUEST, statue), Ok(vec![RED]));
    }

    #[test]
    fn a_painted_statue_is_built_anew_when_its_group_starts_over() {
        let Some((mut harness, statue)) = statue(&WANTS_RED) else {
            return;
        };

        let group = harness.world.get::<FromGroup>(statue).expect("its group");
        let script = &harness.world.get::<Group>(group.group).expect("it").script;
        let line = script.gadgets[0].clone();
        assert!(!revert_to_script(&mut harness.world, statue, &line));
    }

    #[test]
    fn a_save_past_the_limits_keeps_the_old_board() {
        let Some((mut harness, statue)) = statue(&WANTS_RED) else {
            return;
        };

        assert_eq!(save(&mut harness, OWNER, statue, &[RED]), Retcode::SUCC);
        let refused = save(&mut harness, OWNER, statue, &[u32::MAX]);
        assert_eq!(refused, Retcode::GADGET_DRAW_PLAY_OVER_LIMIT);
        assert_eq!(load(&mut harness, OWNER, statue), Ok(vec![RED]));
    }

    #[test]
    fn an_object_that_takes_no_paint_has_no_board() {
        let source = script(PLAIN.0, "");
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let plain = harness.gadget(group, 1).expect("the gadget");

        assert_eq!(
            save(&mut harness, OWNER, plain, &[RED]),
            Retcode::GADGET_DRAW_PLAY_COMP_NOT_EXIST
        );
        let missing = Retcode::GADGET_DRAW_PLAY_GADGET_NOT_EXIST;
        assert_eq!(load(&mut harness, OWNER, avatar), Err(missing));
    }
}
