//! Contents on the bag: held counts, obtained and lost amounts, used items.

use std::collections::BTreeSet;

use open_shen_player_core::item::{self, ItemStacks};
use open_shen_resources::QuestContent;
use open_shen_types::ItemId;

use super::{ContentCx, ContentEvent, ItemChange, Step, first_is};
use crate::reads::WorldReads;
use crate::tables;
use crate::trigger::QuestTrigger;

fn held(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    let item = u32::try_from(*content.params.first()?).ok()?;
    Some(item::count(cx.world, cx.player, ItemId(item)))
}

/// The counter is the held count, so items held before the quest count at once.
pub(super) fn obtain_item(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::Item { item, held, .. } = *event else {
        return None;
    };
    first_is(content, item.0).then_some(Step::Set(held))
}

pub(super) fn obtain_item_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    held(cx, content)
}

/// Only the refresh writes 0 back once items return.
pub(super) fn item_less_than(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::Item { item, held, .. } = *event else {
        return None;
    };
    let below = *content.params.get(1)?;
    (first_is(content, item.0) && i64::from(held) < below).then_some(Step::Set(1))
}

pub(super) fn item_less_than_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    let [_, below] = content.params[..] else {
        return None;
    };
    Some(u32::from(below > i64::from(held(cx, content)?)))
}

/// Recovered from `ITEM_LESS_THAN`, but any change of the item rewrites it, so it can drop to 0.
fn item_num(
    content: &QuestContent,
    event: &ContentEvent,
    holds: fn(i64, i64) -> bool,
) -> Option<Step> {
    let ContentEvent::Item { item, held, .. } = *event else {
        return None;
    };
    let wanted = *content.params.get(1)?;
    first_is(content, item.0).then(|| Step::Set(u32::from(holds(i64::from(held), wanted))))
}

fn item_num_now(
    cx: &ContentCx,
    content: &QuestContent,
    holds: fn(i64, i64) -> bool,
) -> Option<u32> {
    let [_, wanted] = content.params[..] else {
        return None;
    };
    Some(u32::from(holds(i64::from(held(cx, content)?), wanted)))
}

pub(super) fn item_num_equal(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    item_num(content, event, |held, wanted| held == wanted)
}

pub(super) fn item_num_equal_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    item_num_now(cx, content, |held, wanted| held == wanted)
}

pub(super) fn item_num_greater(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    item_num(content, event, |held, wanted| held > wanted)
}

pub(super) fn item_num_greater_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    item_num_now(cx, content, |held, wanted| held > wanted)
}

pub(super) fn item_num_less(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    item_num(content, event, |held, wanted| held < wanted)
}

pub(super) fn item_num_less_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    item_num_now(cx, content, |held, wanted| held < wanted)
}

/// Official `rewriteQuestContent` swaps `param` for the `param_str` list: `"120223,120224"`.
pub(super) fn obtain_various_item(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::Item { item, change, .. } = *event else {
        return None;
    };
    let mut listed = content.param_str.split(',').map(|id| id.trim().parse());
    if !listed.any(|id| id == Ok(item.0)) {
        return None;
    }
    Some(match change {
        ItemChange::Obtained(count) => Step::Add(count),
        ItemChange::Lost(count) => Step::Sub(count),
    })
}

/// Official `onObtainItem` and `onLoseItem`: `params[0]` a 3.4 material type code, by the amount.
pub(super) fn obtain_material_with_subtype(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::Item { item, change, .. } = *event else {
        return None;
    };
    let code = tables(cx.world)
        .item()
        .materials
        .get(item)?
        .material_type
        .code()?;
    if !first_is(content, code) {
        return None;
    }

    Some(match change {
        ItemChange::Obtained(count) => Step::Add(count),
        ItemChange::Lost(count) => Step::Sub(count),
    })
}

/// Official `getPackMaterialCountWithSubtype`: every held material of the type.
pub(super) fn obtain_material_with_subtype_now(
    cx: &ContentCx,
    content: &QuestContent,
) -> Option<u32> {
    let wanted = *content.params.first()?;
    let data = tables(cx.world);
    let of_type = |item| {
        let code = data
            .item()
            .materials
            .get(item)
            .and_then(|row| row.material_type.code());
        code.map(i64::from) == Some(wanted)
    };
    let Some(stacks) = cx.world.get::<ItemStacks>(cx.player) else {
        return Some(0);
    };
    let held = stacks.iter().filter(|(item, _)| of_type(*item));

    Some(held.map(|(_, stack)| stack.count).sum())
}

pub(super) fn use_item(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::ItemUsed { item, count } = *event else {
        return None;
    };
    first_is(content, item.0).then_some(Step::Add(count))
}

/// Official `onUseWidgetEvent`: one per use, matched on the widget's material.
pub(super) fn use_widget(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::UseWidget { material_id }) = *event else {
        return None;
    };
    first_is(content, material_id.0).then_some(Step::Add(1))
}

/// Assumed: `params[0]` a widget material sitting in a widget slot, set 1 once it does.
pub(super) fn specific_widget_attached(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    if *event != ContentEvent::World(QuestTrigger::WidgetSlotsChanged) {
        return None;
    }
    widget_attached(cx, content)?.then_some(Step::Set(1))
}

pub(super) fn specific_widget_attached_now(cx: &ContentCx, content: &QuestContent) -> Option<u32> {
    widget_attached(cx, content).map(u32::from)
}

fn widget_attached(cx: &ContentCx, content: &QuestContent) -> Option<bool> {
    let material = ItemId(u32::try_from(*content.params.first()?).ok()?);
    (WorldReads::of(cx.world).widget_attached)(cx.world, cx.player, material)
}

/// Official `CAPTURE_SUCC`: one per capture of a listed monster.
pub(super) fn capture_succ(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::CaptureSucc { monster_id, .. }) = *event else {
        return None;
    };
    listed(content, monster_id.0).then_some(Step::Add(1))
}

/// Assumed: `"10000130;28021403"`, the avatar, then the animal it catches.
pub(super) fn avatar_capture_animal(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::AvatarCaptureAnimal {
        avatar_id,
        monster_id,
    }) = *event
    else {
        return None;
    };
    let (avatar, monster) = content.param_str.split_once(';')?;
    let named: (u32, u32) = (avatar.trim().parse().ok()?, monster.trim().parse().ok()?);

    (named == (avatar_id.0, monster_id.0)).then_some(Step::Add(1))
}

/// Official `CAPTURE_USE_MATERIAL_LIST`: one per capture with a listed widget.
pub(super) fn capture_use_material_list(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::CaptureSucc { material_id, .. }) = *event else {
        return None;
    };
    listed(content, material_id.0).then_some(Step::Add(1))
}

/// Official `CAPTURE_USE_CAPTURETAG_LIST`: a listed tag among the widget's the monster also has.
pub(super) fn capture_use_capture_tag_list(
    cx: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::CaptureSucc {
        monster_id,
        material_id,
    }) = *event
    else {
        return None;
    };
    let data = tables(cx.world);
    let widget_tags = data.widget().widget(material_id);
    let widget_tags = widget_tags.map_or(&[][..], |row| row.capture_tag_array.as_slice());
    let monster_tags = data.monster().capture_tags(monster_id);

    tag_listed(content, widget_tags, &monster_tags).then_some(Step::Add(1))
}

/// Official `FISHING_SUCC`: param 0 is 1 to refuse furniture fish, 2 to refuse the rest.
pub(super) fn fishing_succ(
    _: &ContentCx,
    content: &QuestContent,
    event: &ContentEvent,
) -> Option<Step> {
    let ContentEvent::World(QuestTrigger::FishingSucc { furniture, .. }) = *event else {
        return None;
    };
    let refused = match *content.params.first()? {
        1 => furniture,
        2 => !furniture,
        _ => false,
    };

    (!refused).then_some(Step::Add(1))
}

/// Official reads every param, not only the first; no param at all matches anything.
fn listed(content: &QuestContent, value: u32) -> bool {
    content.params.is_empty() || content.params.contains(&i64::from(value))
}

/// The widget is a capture widget by now, so its tags need no kind check here.
fn tag_listed(content: &QuestContent, widget_tags: &[u32], monster_tags: &BTreeSet<u32>) -> bool {
    if content.params.is_empty() {
        return true;
    }
    let mut matched = widget_tags
        .iter()
        .filter(|tag| **tag != 0 && monster_tags.contains(tag));
    matched.any(|tag| content.params.contains(&i64::from(*tag)))
}

#[cfg(test)]
mod tests {
    use open_shen_player_core::item::{Cost, check_cost, grant, pay};
    use open_shen_proto::game::ActionReasonType;
    use open_shen_resources::QuestContentType;
    use open_shen_types::{AvatarId, ItemCount, MonsterId};

    use super::*;
    use crate::content::{ContentCx, content_handler};
    use crate::testing::{CRICKET, Harness, MAIN, MATERIAL, OTHER_CRICKET, QUEST, content};

    fn cx(harness: &Harness) -> ContentCx<'_> {
        ContentCx {
            world: &harness.world,
            player: harness.player,
            quest: QUEST,
            main: MAIN,
            start_game_minutes: 0,
        }
    }

    #[test]
    fn a_widget_attached_content_sets_once_its_widget_sits_in_a_slot() {
        let mut harness = Harness::new();
        let lamp = content(QuestContentType::SpecificWidgetAttached, &[220133, 0]);
        let changed = ContentEvent::World(QuestTrigger::WidgetSlotsChanged);
        let used = ContentEvent::World(QuestTrigger::UseWidget {
            material_id: ItemId(220133),
        });
        let unread = specific_widget_attached(&cx(&harness), &lamp, &changed);
        let unread_now = specific_widget_attached_now(&cx(&harness), &lamp);

        harness.world.insert_resource(WorldReads {
            widget_attached: |_, _, material| Some(material == ItemId(220133)),
            ..WorldReads::default()
        });

        assert_eq!(unread, None);
        assert_eq!(unread_now, None);
        let other = content(QuestContentType::SpecificWidgetAttached, &[220009, 0]);
        let got =
            |content, event: &ContentEvent| specific_widget_attached(&cx(&harness), content, event);
        assert_eq!(got(&lamp, &changed), Some(Step::Set(1)));
        assert_eq!(got(&other, &changed), None);
        assert_eq!(got(&lamp, &used), None);
        let now = |content| specific_widget_attached_now(&cx(&harness), content);
        assert_eq!(now(&lamp), Some(1));
        assert_eq!(now(&other), Some(0));
    }

    fn give(harness: &mut Harness, count: u32) {
        let line = ItemCount {
            item: MATERIAL,
            count,
        };
        grant(
            &mut harness.world,
            harness.player,
            &[line],
            ActionReasonType::GM.into(),
        );
    }

    fn take(harness: &mut Harness, count: u32) {
        let cost = Cost(vec![ItemCount {
            item: MATERIAL,
            count,
        }]);
        let token = check_cost(
            &harness.world,
            harness.player,
            &cost,
            ActionReasonType::QUEST_ITEM,
        )
        .unwrap();
        pay(&mut harness.world, token);
    }

    fn changed(held: u32, change: ItemChange) -> ContentEvent {
        ContentEvent::Item {
            item: MATERIAL,
            held,
            change,
        }
    }

    #[test]
    fn a_material_type_content_moves_by_the_amount_of_any_material_of_its_type() {
        let harness = Harness::new();
        let crickets = content(QuestContentType::ObtainMaterialWithSubtype, &[9, 0]);
        let moved = |item, change| ContentEvent::Item {
            item,
            held: 0,
            change,
        };
        let got = |event| obtain_material_with_subtype(&cx(&harness), &crickets, &event);

        let caught = moved(CRICKET, ItemChange::Obtained(2));
        assert_eq!(got(caught), Some(Step::Add(2)));
        let released = moved(OTHER_CRICKET, ItemChange::Lost(1));
        assert_eq!(got(released), Some(Step::Sub(1)));
        assert_eq!(got(moved(MATERIAL, ItemChange::Obtained(2))), None);
        assert_eq!(got(moved(ItemId(4242), ItemChange::Obtained(2))), None);
    }

    #[test]
    fn a_material_type_content_refreshes_to_the_held_count_of_its_type() {
        let mut harness = Harness::new();
        let crickets = content(QuestContentType::ObtainMaterialWithSubtype, &[9, 0]);
        let fruit = content(QuestContentType::ObtainMaterialWithSubtype, &[6, 0]);
        assert_eq!(
            obtain_material_with_subtype_now(&cx(&harness), &crickets),
            Some(0)
        );

        let lines = [(CRICKET, 2), (OTHER_CRICKET, 1), (MATERIAL, 5)]
            .map(|(item, count)| ItemCount { item, count });
        grant(
            &mut harness.world,
            harness.player,
            &lines,
            ActionReasonType::GM.into(),
        );

        let held = |wanted| obtain_material_with_subtype_now(&cx(&harness), wanted);
        assert_eq!(held(&crickets), Some(3));
        assert_eq!(held(&fruit), Some(0));
    }

    #[test]
    fn obtain_item_progress_is_the_held_count() {
        let mut harness = Harness::new();
        let wanted = content(QuestContentType::ObtainItem, &[i64::from(MATERIAL.0), 0]);
        give(&mut harness, 4);
        let other = ContentEvent::Item {
            item: ItemId(102),
            held: 9,
            change: ItemChange::Obtained(9),
        };

        assert_eq!(obtain_item_now(&cx(&harness), &wanted), Some(4));
        let event = changed(6, ItemChange::Obtained(2));
        assert_eq!(
            obtain_item(&cx(&harness), &wanted, &event),
            Some(Step::Set(6))
        );
        let lost = changed(1, ItemChange::Lost(5));
        assert_eq!(
            obtain_item(&cx(&harness), &wanted, &lost),
            Some(Step::Set(1))
        );
        assert_eq!(obtain_item(&cx(&harness), &wanted, &other), None);
    }

    #[test]
    fn item_less_than_flips_back_when_items_return() {
        let mut harness = Harness::new();
        let fewer = content(QuestContentType::ItemLessThan, &[i64::from(MATERIAL.0), 2]);
        give(&mut harness, 3);
        assert_eq!(item_less_than_now(&cx(&harness), &fewer), Some(0));

        take(&mut harness, 2);
        assert_eq!(item_less_than_now(&cx(&harness), &fewer), Some(1));
        let lost = changed(1, ItemChange::Lost(2));
        assert_eq!(
            item_less_than(&cx(&harness), &fewer, &lost),
            Some(Step::Set(1))
        );
        let back = changed(2, ItemChange::Obtained(1));
        assert_eq!(item_less_than(&cx(&harness), &fewer, &back), None);
    }

    #[test]
    fn item_num_equal_holds_only_at_the_exact_count() {
        let mut harness = Harness::new();
        let three = content(QuestContentType::ItemNumEqual, &[i64::from(MATERIAL.0), 3]);
        give(&mut harness, 4);
        assert_eq!(item_num_equal_now(&cx(&harness), &three), Some(0));

        take(&mut harness, 1);
        assert_eq!(item_num_equal_now(&cx(&harness), &three), Some(1));
        let lost = changed(3, ItemChange::Lost(1));
        assert_eq!(
            item_num_equal(&cx(&harness), &three, &lost),
            Some(Step::Set(1))
        );
        let more = changed(4, ItemChange::Obtained(1));
        assert_eq!(
            item_num_equal(&cx(&harness), &three, &more),
            Some(Step::Set(0))
        );
        let other = ContentEvent::Item {
            item: ItemId(102),
            held: 3,
            change: ItemChange::Obtained(3),
        };
        assert_eq!(item_num_equal(&cx(&harness), &three, &other), None);
    }

    #[test]
    fn item_num_greater_and_less_are_strict_and_follow_every_count_change() {
        let mut harness = Harness::new();
        let id = i64::from(MATERIAL.0);
        let above = content(QuestContentType::ItemNumGreater, &[id, 3]);
        let below = content(QuestContentType::ItemNumLess, &[id, 3]);
        give(&mut harness, 3);
        assert_eq!(item_num_greater_now(&cx(&harness), &above), Some(0));
        assert_eq!(item_num_less_now(&cx(&harness), &below), Some(0));

        give(&mut harness, 1);
        assert_eq!(item_num_greater_now(&cx(&harness), &above), Some(1));
        let more = changed(4, ItemChange::Obtained(1));
        assert_eq!(
            item_num_greater(&cx(&harness), &above, &more),
            Some(Step::Set(1))
        );
        assert_eq!(
            item_num_less(&cx(&harness), &below, &more),
            Some(Step::Set(0))
        );

        let fewer = changed(2, ItemChange::Lost(2));
        assert_eq!(
            item_num_greater(&cx(&harness), &above, &fewer),
            Some(Step::Set(0))
        );
        assert_eq!(
            item_num_less(&cx(&harness), &below, &fewer),
            Some(Step::Set(1))
        );
    }

    #[test]
    fn obtain_various_item_adds_and_takes_back_any_listed_item() {
        let harness = Harness::new();
        let either = QuestContent {
            param_str: format!("7,{}", MATERIAL.0).into(),
            ..content(QuestContentType::ObtainVariousItem, &[0, 0])
        };
        let in_params = content(
            QuestContentType::ObtainVariousItem,
            &[7, i64::from(MATERIAL.0)],
        );

        let got = changed(3, ItemChange::Obtained(3));
        assert_eq!(
            obtain_various_item(&cx(&harness), &either, &got),
            Some(Step::Add(3))
        );
        let lost = changed(1, ItemChange::Lost(2));
        assert_eq!(
            obtain_various_item(&cx(&harness), &either, &lost),
            Some(Step::Sub(2))
        );
        assert_eq!(Step::Sub(5).apply(3), 0);
        assert_eq!(obtain_various_item(&cx(&harness), &in_params, &got), None);
    }

    #[test]
    fn use_widget_counts_one_per_use_of_its_material() {
        let harness = Harness::new();
        let widget = content(QuestContentType::UseWidget, &[220009, 0]);
        let used = |material| {
            ContentEvent::World(QuestTrigger::UseWidget {
                material_id: ItemId(material),
            })
        };
        let from_bag = ContentEvent::ItemUsed {
            item: ItemId(220009),
            count: 2,
        };

        let got = |event| use_widget(&cx(&harness), &widget, &event);
        assert_eq!(got(used(220009)), Some(Step::Add(1)));
        assert_eq!(got(used(220010)), None);
        assert_eq!(got(from_bag), None);
    }

    #[test]
    fn a_capture_counts_for_a_listed_monster_or_widget_and_an_empty_list_takes_any() {
        let harness = Harness::new();
        let caught = ContentEvent::World(QuestTrigger::CaptureSucc {
            monster_id: MonsterId(28030301),
            material_id: ItemId(220043),
        });
        let step = |kind, params: &[i64]| {
            let update = content_handler(kind).unwrap().update;
            update(&cx(&harness), &content(kind, params), &caught)
        };

        let monster = step(QuestContentType::CaptureSucc, &[28010101, 28030301]);
        let other = step(QuestContentType::CaptureSucc, &[28010101, 0]);
        let any = step(QuestContentType::CaptureSucc, &[]);
        let net = step(QuestContentType::CaptureUseMaterialList, &[220043, 0]);

        assert_eq!(monster, Some(Step::Add(1)));
        assert_eq!(other, None);
        assert_eq!(any, Some(Step::Add(1)));
        assert_eq!(net, Some(Step::Add(1)));
    }

    #[test]
    fn fishing_succ_filters_furniture_by_param_0_and_an_empty_list_never_counts() {
        let harness = Harness::new();
        let caught = |furniture| {
            ContentEvent::World(QuestTrigger::FishingSucc {
                fish_id: 1,
                furniture,
            })
        };
        let step = |params: &[i64], furniture| {
            let fishing = content(QuestContentType::FishingSucc, params);
            fishing_succ(&cx(&harness), &fishing, &caught(furniture))
        };

        assert_eq!(step(&[0, 0], true), Some(Step::Add(1)));
        assert_eq!(step(&[0, 0], false), Some(Step::Add(1)));
        assert_eq!(step(&[1, 0], true), None);
        assert_eq!(step(&[1, 0], false), Some(Step::Add(1)));
        assert_eq!(step(&[2, 0], true), Some(Step::Add(1)));
        assert_eq!(step(&[2, 0], false), None);
        assert_eq!(step(&[], false), None);
        let other = ContentEvent::World(QuestTrigger::UseWidget {
            material_id: ItemId(220009),
        });
        let any = content(QuestContentType::FishingSucc, &[0, 0]);
        assert_eq!(fishing_succ(&cx(&harness), &any, &other), None);
    }

    #[test]
    fn a_tag_list_needs_a_listed_tag_the_widget_and_monster_share() {
        let shared = BTreeSet::from([1001, 1002]);
        let tags = |params: &[i64]| content(QuestContentType::CaptureUseCapturetagList, params);

        assert!(tag_listed(&tags(&[1001]), &[1001, 0, 1003], &shared));
        assert!(!tag_listed(&tags(&[1002]), &[1001, 0, 1003], &shared));
        assert!(!tag_listed(&tags(&[1003]), &[1001, 0, 1003], &shared));
        assert!(tag_listed(&tags(&[]), &[], &shared));
    }

    #[test]
    fn avatar_capture_animal_counts_a_catch_of_its_animal_by_its_avatar() {
        let harness = Harness::new();
        let named = |text: &str| QuestContent {
            param_str: text.into(),
            ..content(QuestContentType::AvatarCaptureAnimal, &[0, 0])
        };
        let badger = named("10000130;28021403");
        let caught = |avatar, monster| {
            ContentEvent::World(QuestTrigger::AvatarCaptureAnimal {
                avatar_id: AvatarId(avatar),
                monster_id: MonsterId(monster),
            })
        };

        let step = |content, event| avatar_capture_animal(&cx(&harness), content, &event);
        assert_eq!(
            step(&badger, caught(10000130, 28021403)),
            Some(Step::Add(1))
        );
        assert_eq!(step(&badger, caught(10000130, 28010223)), None);
        assert_eq!(step(&badger, caught(10000002, 28021403)), None);
        assert_eq!(step(&named("10000130"), caught(10000130, 28021403)), None);
    }
}
