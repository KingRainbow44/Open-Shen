//! The chat of the glasses' page: topics a quest opens and the player reads and answers.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::game as wire;
use open_shen_protobuf::Message;
use open_shen_types::Retcode;
use tracing::debug;

use super::assignments::now_secs;
use crate::proto::{GlassesChatBin, GlassesTopicBin};
use crate::{notify, tables};

pub const GLASSES_CHAT: PersistEntry = PersistEntry {
    tag: "player-quest/glasses-chat",
    scope: PersistScope::Player,
    schema: SchemaVersion(1),
    steps: &[],
    changed: |cx| changed_on_root::<GlassesChat>(cx),
    save,
    load,
};

/// The open topics by id.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
struct GlassesChat(BTreeMap<u32, Topic>);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Topic {
    /// The step of the last message shown.
    progress: u32,
    /// The step the player read up to, under `progress` for a topic marked new.
    viewed: u32,
    /// The answers given, in order.
    options: Vec<u32>,
    updated_secs: u32,
}

fn save(cx: &SaveCx, out: &mut Vec<u8>) -> Result<(), PartError> {
    let chat = cx.root().get::<GlassesChat>().cloned().unwrap_or_default();
    to_bin(chat).encode(out);

    Ok(())
}

fn load(cx: &mut LoadCx, bytes: &[u8]) -> Result<(), PartError> {
    let chat = from_bin(GlassesChatBin::decode(bytes)?);
    let root = cx.root();
    cx.world().entity_mut(root).insert(chat);

    Ok(())
}

fn to_bin(chat: GlassesChat) -> GlassesChatBin {
    let topic = |(topic_id, topic): (u32, Topic)| GlassesTopicBin {
        topic_id,
        progress: topic.progress,
        viewed: topic.viewed,
        options: topic.options,
        updated_secs: topic.updated_secs,
        ..Default::default()
    };

    GlassesChatBin {
        topics: chat.0.into_iter().map(topic).collect(),
        ..Default::default()
    }
}

fn from_bin(bin: GlassesChatBin) -> GlassesChat {
    let topic = |bin: GlassesTopicBin| {
        let topic = Topic {
            progress: bin.progress,
            viewed: bin.viewed,
            options: bin.options,
            updated_secs: bin.updated_secs,
        };

        (bin.topic_id, topic)
    };

    GlassesChat(bin.topics.into_iter().map(topic).collect())
}

/// Sends every open topic, as the client drops the ones a notify leaves out.
pub(crate) fn notify_all(world: &mut World, player: Entity) {
    let Some(uid) = notify::uid(world, player) else {
        return;
    };

    let chat = world.get::<GlassesChat>(player).cloned();
    let topic = |(topic_id, topic): (u32, Topic)| wire::TpsGlassesChatTopic {
        topic_id,
        progress: topic.progress,
        viewed_progress: topic.viewed,
        option_list: topic.options,
        update_time: topic.updated_secs,
        ..Default::default()
    };
    let data = wire::TpsGlassesChatData {
        topic_list: chat.unwrap_or_default().0.into_iter().map(topic).collect(),
        ..Default::default()
    };
    let notify = wire::TpsGlassesChatDataNotify { data: Some(data), ..Default::default() };
    send(world, Recipient::Player(uid), notify);
}

/// Shows a topic up to `step`, and never takes messages back.
///
/// A topic without messages is refused.
pub(crate) fn show(
    world: &mut World,
    player: Entity,
    topic: u32,
    step: u32,
) -> Result<(), Retcode> {
    let last = tables(world).quest().glasses_chat.last_step(topic);
    let last = last.ok_or(Retcode::NOT_FOUND_CONFIG)?;
    // Two quests name a step past the last message, to show a whole talk.
    let step = step.min(last);
    let now = now_secs(world);

    let mut entity = world.entity_mut(player);
    let mut chat = entity.entry::<GlassesChat>().or_default().into_mut();
    let held = chat.0.entry(topic).or_default();
    if held.progress >= step {
        return Ok(());
    }
    held.progress = step;
    held.updated_secs = now;

    if notify::audience(world, player).is_some() {
        notify_all(world, player);
    }

    Ok(())
}

/// The page tells how far the player got as it leaves a topic.
pub(crate) fn on_update(
    world: &mut World,
    ctx: &HandlerCtx,
    req: wire::TpsGlassesChatUpdateReq,
) -> wire::TpsGlassesChatUpdateRsp {
    let topic = req.topic_id;
    let updated = update(world, ctx.player, req);
    match updated {
        Ok(()) => notify_all(world, ctx.player),
        Err(retcode) => debug!("{}: glasses topic {topic} not updated: {retcode}", ctx.uid),
    }

    wire::TpsGlassesChatUpdateRsp {
        retcode: updated.err().unwrap_or(Retcode::SUCC).0,
        ..Default::default()
    }
}

fn update(
    world: &mut World,
    player: Entity,
    req: wire::TpsGlassesChatUpdateReq,
) -> Result<(), Retcode> {
    let data = tables(world);
    let rows = &data.quest().glasses_chat;
    let last = rows.last_step(req.topic_id).ok_or(Retcode::FAIL)?;

    let mut given = BTreeSet::new();
    let fits = |id: &u32| {
        let row = rows.options.get(*id);
        let asked = row.is_some_and(|row| row.topic == req.topic_id && row.step <= req.progress);
        asked && given.insert(*id)
    };
    if req.progress > last || !req.option_list.iter().all(fits) {
        return Err(Retcode::FAIL);
    }

    let now = now_secs(world);
    let mut chat = world.get_mut::<GlassesChat>(player).ok_or(Retcode::FAIL)?;
    let topic = chat.0.get_mut(&req.topic_id).ok_or(Retcode::FAIL)?;
    // A quest may have shown more since the page was opened.
    if req.progress >= topic.progress {
        if req.progress > topic.progress {
            topic.updated_secs = now;
        }
        topic.progress = req.progress;
        topic.options = req.option_list;
    }
    topic.viewed = topic.viewed.max(req.viewed_progress.min(topic.progress));

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec::{ExecError, set_glasses_chat_progress};
    use crate::testing::{GLASSES_OPTION, GLASSES_TOPIC, Harness, MAIN, QUEST, of, run_exec};

    /// The step of `GLASSES_TOPIC`'s last message.
    const END: u32 = 8;

    fn set(harness: &mut Harness, topic: u32, step: &str) -> Result<(), ExecError> {
        let topic = topic.to_string();
        let params = [topic.as_str(), step];

        run_exec(harness, QUEST, MAIN, set_glasses_chat_progress, &params)
    }

    fn read(harness: &mut Harness, progress: u32, option_list: &[u32]) -> Retcode {
        let ctx = harness.ctx();
        let req = wire::TpsGlassesChatUpdateReq {
            topic_id: GLASSES_TOPIC,
            progress,
            viewed_progress: progress,
            option_list: option_list.to_vec(),
            ..Default::default()
        };

        Retcode(on_update(&mut harness.world, &ctx, req).retcode)
    }

    fn only_topic(progress: u32, viewed: u32, options: &[u32]) -> GlassesChat {
        let topic = Topic {
            progress,
            viewed,
            options: options.to_vec(),
            updated_secs: 0,
        };

        GlassesChat(BTreeMap::from([(GLASSES_TOPIC, topic)]))
    }

    /// The chat of each notify sent, without its times.
    fn sent_chats(harness: &mut Harness) -> Vec<GlassesChat> {
        let sent: Vec<wire::TpsGlassesChatDataNotify> = of(&harness.sent());
        let chat = |notify: wire::TpsGlassesChatDataNotify| {
            let topics = notify.data.unwrap_or_default().topic_list.into_iter();
            let topic = |sent: wire::TpsGlassesChatTopic| {
                let topic = Topic {
                    progress: sent.progress,
                    viewed: sent.viewed_progress,
                    options: sent.option_list,
                    updated_secs: 0,
                };

                (sent.topic_id, topic)
            };

            GlassesChat(topics.map(topic).collect())
        };

        sent.into_iter().map(chat).collect()
    }

    #[test]
    fn a_quest_opens_a_topic_the_burst_then_lists() {
        let mut harness = Harness::new();

        set(&mut harness, GLASSES_TOPIC, "1").unwrap();
        notify_all(&mut harness.world, harness.player);

        let opened = only_topic(1, 0, &[]);
        assert_eq!(sent_chats(&mut harness), [opened.clone(), opened]);
        assert!(set(&mut harness, 999, "1").is_err());
    }

    #[test]
    fn a_step_past_the_last_message_shows_the_whole_talk() {
        let mut harness = Harness::new();

        set(&mut harness, GLASSES_TOPIC, "32").unwrap();

        assert_eq!(sent_chats(&mut harness), [only_topic(END, 0, &[])]);
    }

    #[test]
    fn a_topic_read_to_its_end_keeps_its_answer_when_a_quest_opens_it_again() {
        let mut harness = Harness::new();
        set(&mut harness, GLASSES_TOPIC, "1").unwrap();
        harness.sent();

        assert_eq!(read(&mut harness, END, &[GLASSES_OPTION]), Retcode::SUCC);
        set(&mut harness, GLASSES_TOPIC, "1").unwrap();

        let ended = only_topic(END, END, &[GLASSES_OPTION]);
        assert_eq!(sent_chats(&mut harness), [ended]);
    }

    #[test]
    fn a_topic_not_open_and_steps_or_answers_it_lacks_are_refused() {
        let mut harness = Harness::new();
        let unopened = read(&mut harness, 1, &[]);
        set(&mut harness, GLASSES_TOPIC, "1").unwrap();

        assert_eq!(unopened, Retcode::FAIL);
        assert_eq!(read(&mut harness, END + 1, &[]), Retcode::FAIL);
        assert_eq!(read(&mut harness, END, &[1_001_011]), Retcode::FAIL);
        assert_eq!(read(&mut harness, 1, &[GLASSES_OPTION]), Retcode::FAIL);
        let twice = [GLASSES_OPTION, GLASSES_OPTION];
        assert_eq!(read(&mut harness, END, &twice), Retcode::FAIL);
    }

    #[test]
    fn a_page_left_late_takes_back_nothing_a_quest_showed_since() {
        let mut harness = Harness::new();
        set(&mut harness, GLASSES_TOPIC, "8").unwrap();
        harness.sent();

        assert_eq!(read(&mut harness, 1, &[]), Retcode::SUCC);

        assert_eq!(sent_chats(&mut harness), [only_topic(END, 1, &[])]);
    }

    #[test]
    fn the_topics_round_trip_through_the_save() {
        let mut chat = only_topic(END, 3, &[GLASSES_OPTION]);
        chat.0.entry(GLASSES_TOPIC).or_default().updated_secs = 1_795_003_200;

        assert_eq!(from_bin(to_bin(chat.clone())), chat);
    }
}
