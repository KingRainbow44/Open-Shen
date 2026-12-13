//! The `storage.kv-*` imports: the key-value rows over the broker, and `kv-watch` copies.

use std::collections::{HashMap, VecDeque};
use std::fmt::Display;
use std::sync::Arc;

use open_shen_data::check_plugin_kv;
use open_shen_transport::catalogue::{dbgate, sdk};
use open_shen_transport::proto::{
    PluginKvChanged, PluginKvEntry, PluginKvOp, PluginKvReq, PluginKvResult, PluginKvRsp,
};
use open_shen_transport::{Broker, BrokerError, FailStatus, Route, Subscription, TopicRoute};
use tracing::warn;

use crate::imports::messages::Outgoing;
use crate::instance::state::InstanceState;
use crate::plugin::LoadedPlugin;
use crate::wit::replies::Reply;
use crate::wit::storage::KvEntry;
use crate::wit::types::{HostError, InstanceKind};

pub(crate) const STORAGE_KV: &str = "storage.kv";
const STORAGE_LOCAL: &str = "storage.local";
/// Prefixes one plugin may watch.
const MAX_WATCHES: usize = 16;
/// Deleted keys whose version is kept, against a stale write arriving after the delete.
const MAX_DELETES: usize = 1024;

/// Takes a key-value call's answer, or why there is none.
pub(crate) type KvAnswer = Box<dyn FnOnce(Result<PluginKvRsp, HostError>) + Send>;

/// A plugin's watched prefixes, and the version each watched key was last copied at.
#[derive(Debug, Default)]
pub(crate) struct Watches {
    watches: Vec<Watch>,
    /// Kept past a delete, so a write that lost the race on another dbgate can't bring it back.
    versions: HashMap<String, u64>,
    /// The deleted keys and their delete's version, oldest first.
    deletes: VecDeque<(String, u64)>,
    /// Rows not copied, which throttle the warning.
    failures: u32,
}

#[derive(Debug)]
struct Watch {
    prefix: String,
    /// The first copy landed; until then a repeated `kv-watch` copies again.
    loaded: bool,
}

impl Watches {
    /// True when `prefix` still waits for its first copy.
    fn add(&mut self, prefix: &str) -> Result<bool, HostError> {
        if let Some(watch) = self.watches.iter().find(|watch| watch.prefix == prefix) {
            return Ok(!watch.loaded);
        }
        if self.watches.len() >= MAX_WATCHES {
            return Err(HostError::LimitReached("watched prefixes".into()));
        }

        let prefix = prefix.to_owned();
        self.watches.push(Watch { prefix, loaded: false });

        Ok(true)
    }

    fn unloaded(&self) -> Vec<String> {
        let unloaded = self.watches.iter().filter(|watch| !watch.loaded);

        unloaded.map(|watch| watch.prefix.clone()).collect()
    }

    fn loaded(&mut self, prefix: &str) {
        if let Some(watch) = self.watches.iter_mut().find(|watch| watch.prefix == prefix) {
            watch.loaded = true;
        }
    }

    /// True when a watch covers `key` and `version` is past the last one copied for it.
    fn newer(&mut self, key: &str, version: u64) -> bool {
        if !self
            .watches
            .iter()
            .any(|watch| key.starts_with(&watch.prefix))
        {
            return false;
        }

        let copied = self.versions.entry(key.to_owned()).or_default();
        if version <= *copied {
            return false;
        }
        *copied = version;

        true
    }

    /// Remembers a delete applied at `version`, forgetting the oldest one past `MAX_DELETES`.
    fn deleted(&mut self, key: String, version: u64) {
        self.deletes.push_back((key, version));
        if self.deletes.len() <= MAX_DELETES {
            return;
        }

        let Some((oldest, at)) = self.deletes.pop_front() else {
            return;
        };
        if self.versions.get(&oldest) == Some(&at) {
            self.versions.remove(&oldest);
        }
    }

    /// The count so far, on the first failure and each power of two after it.
    fn failed(&mut self) -> Option<u32> {
        self.failures += 1;

        (self.failures == 1 || self.failures.is_power_of_two()).then_some(self.failures)
    }
}

/// The rows this host's role reads: sdk's global ones on sdk and dispatch, else dbgate's.
pub(crate) fn kv_route(broker: &Broker) -> Route<PluginKvReq, PluginKvRsp> {
    if broker.identity().kind.is_global() {
        broker.route(&sdk::PLUGIN_KV)
    } else {
        broker.route(&dbgate::PLUGIN_KV)
    }
}

pub(crate) fn kv_changes(broker: &Broker) -> TopicRoute<PluginKvChanged> {
    if broker.identity().kind.is_global() {
        broker.topic(&sdk::PLUGIN_KV_CHANGED)
    } else {
        broker.topic(&dbgate::PLUGIN_KV_CHANGED)
    }
}

pub(crate) fn kv_answer(
    replied: Result<PluginKvRsp, BrokerError>,
) -> Result<PluginKvRsp, HostError> {
    let reply = match replied {
        Ok(reply) => reply,
        Err(BrokerError::Timeout { .. }) => return Err(HostError::Timeout),
        Err(BrokerError::Remote { status: FailStatus::BadRequest, error, .. }) => {
            return Err(HostError::InvalidArgument(error));
        }
        Err(error) => return Err(HostError::Unavailable(error.to_string())),
    };

    match reply.result {
        PluginKvResult::FULL => Err(HostError::LimitReached("key-value rows".into())),
        PluginKvResult::TOO_LARGE => Err(HostError::LimitReached("key-value list bytes".into())),
        _ => Ok(reply),
    }
}

fn entry(entry: PluginKvEntry) -> KvEntry {
    KvEntry {
        key: entry.key,
        value: entry.value,
        version: entry.version,
    }
}

fn value(answered: Result<PluginKvRsp, HostError>) -> Reply {
    Reply::Value(answered.map(|reply| reply.entries.into_iter().next().map(entry)))
}

fn entries(answered: Result<PluginKvRsp, HostError>) -> Reply {
    Reply::Entries(answered.map(|reply| reply.entries.into_iter().map(entry).collect()))
}

fn written(answered: Result<PluginKvRsp, HostError>) -> Reply {
    Reply::Written(answered.map(|reply| reply.result == PluginKvResult::OK))
}

fn check(state: &InstanceState, key: &str, value: Option<&[u8]>) -> Result<(), HostError> {
    check_plugin_kv(state.plugin().id().as_str(), key, value)
        .map_err(|refused| HostError::InvalidArgument(refused.to_string()))
}

/// One call's request, before the host stamps the plugin id.
struct KvCall {
    op: PluginKvOp,
    key: String,
    value: Option<Vec<u8>>,
    expected: Option<u64>,
}

impl KvCall {
    fn new(op: PluginKvOp, key: String) -> Self {
        Self { op, key, value: None, expected: None }
    }
}

impl InstanceState {
    /// Sends `call` and hands its answer to the asking instance's `on-reply`, as `reply` makes it.
    fn kv(
        &mut self,
        call: KvCall,
        reply: fn(Result<PluginKvRsp, HostError>) -> Reply,
    ) -> Result<u64, HostError> {
        self.require(STORAGE_KV)?;
        check(self, &call.key, call.value.as_deref())?;
        if !matches!(call.op, PluginKvOp::GET | PluginKvOp::LIST) {
            self.mutate()?;
        }
        let asker = self.asker()?;

        let request = PluginKvReq {
            plugin: self.plugin().id().to_string(),
            op: call.op,
            key: call.key,
            value: call.value,
            expected: call.expected,
            ..PluginKvReq::default()
        };
        let ticket = self.plugin().next_ticket();
        let plugin = Arc::clone(self.plugin());
        let answer: KvAnswer =
            Box::new(move |answered| plugin.reply_to(asker, ticket, reply(answered)));
        self.plugin().send(Outgoing::Kv { request, answer })?;

        Ok(ticket)
    }
}

pub(crate) fn get(state: &mut InstanceState, key: String) -> Result<u64, HostError> {
    state.kv(KvCall::new(PluginKvOp::GET, key), value)
}

pub(crate) fn put(
    state: &mut InstanceState,
    key: String,
    value: Vec<u8>,
) -> Result<u64, HostError> {
    let call = KvCall {
        value: Some(value),
        ..KvCall::new(PluginKvOp::PUT, key)
    };
    state.kv(call, written)
}

pub(crate) fn delete(state: &mut InstanceState, key: String) -> Result<u64, HostError> {
    state.kv(KvCall::new(PluginKvOp::DELETE, key), written)
}

pub(crate) fn list(state: &mut InstanceState, prefix: String) -> Result<u64, HostError> {
    state.kv(KvCall::new(PluginKvOp::LIST, prefix), entries)
}

pub(crate) fn cas(
    state: &mut InstanceState,
    key: String,
    expected: Option<u64>,
    value: Option<Vec<u8>>,
) -> Result<u64, HostError> {
    let call = KvCall {
        value,
        expected,
        ..KvCall::new(PluginKvOp::CAS, key)
    };
    state.kv(call, written)
}

/// Copies now if the broker link is up, else once it is.
pub(crate) fn watch(state: &mut InstanceState, prefix: String) -> Result<(), HostError> {
    state.require(STORAGE_KV)?;
    state.require(STORAGE_LOCAL)?;
    if !matches!(state.kind(), InstanceKind::Service) {
        return Err(HostError::WrongInstance);
    }
    check(state, &prefix, None)?;
    state.mutate()?;

    let plugin = state.plugin();
    let unloaded = plugin.watches().add(&prefix)?;
    if unloaded && plugin.messaging.link().is_some() {
        plugin.load_watch(prefix)?;
    }

    Ok(())
}

impl LoadedPlugin {
    /// The watched prefixes whose first copy has not landed.
    pub(crate) fn unloaded_watches(&self) -> Vec<String> {
        self.watches().unloaded()
    }

    /// Copies the rows under `prefix` into the local store, skipping keys a change already set.
    ///
    /// Not rate limited: the plugin's `kv-watch` paid for it.
    pub(crate) fn load_watch(self: &Arc<Self>, prefix: String) -> Result<(), HostError> {
        let Some(link) = self.messaging.link() else {
            return Err(HostError::Unavailable(
                "key-value rows before the broker link is up".into(),
            ));
        };

        let request = PluginKvReq {
            plugin: self.id().to_string(),
            op: PluginKvOp::LIST,
            key: prefix.clone(),
            ..PluginKvReq::default()
        };
        let plugin = Arc::clone(self);
        let answer: KvAnswer = Box::new(move |answered| plugin.copy_watched(&prefix, answered));

        link.outbox
            .try_send(Outgoing::Kv { request, answer })
            .map_err(|_| HostError::LimitReached("message queue".into()))
    }

    /// Holds the watches while it copies, so a change that lands meanwhile waits for it.
    fn copy_watched(&self, prefix: &str, answered: Result<PluginKvRsp, HostError>) {
        let mut watches = self.watches();
        let rows = match answered {
            Ok(reply) => reply.entries,
            Err(error) => {
                let _entered = self.log.span().enter();
                warn!("kv-watch of {prefix:?} not copied until it is called again: {error:?}");
                return;
            }
        };

        watches.loaded(prefix);
        let cap = self.store_cap();
        let mut local = self.local();
        for row in rows {
            if !watches.newer(&row.key, row.version) {
                continue;
            }
            if let Err(error) = local.set(row.key, Some(row.value), cap) {
                self.watch_failed(&mut watches, &error);
            }
        }
    }

    /// Applies a fan-out change when a watch covers its key and no newer one was copied.
    pub(crate) fn follow_change(&self, change: PluginKvChanged) {
        let mut watches = self.watches();
        if !watches.newer(&change.key, change.version) {
            return;
        }

        if change.value.is_none() {
            watches.deleted(change.key.clone(), change.version);
        }

        let cap = self.store_cap();
        if let Err(error) = self.local().set(change.key, change.value, cap) {
            self.watch_failed(&mut watches, &error);
        }
    }

    fn watch_failed(&self, watches: &mut Watches, error: &impl Display) {
        if let Some(count) = watches.failed() {
            let _entered = self.log.span().enter();
            warn!("a watched row was not copied ({count} so far): {error}");
        }
    }
}

/// Hands every change to the plugin that owns its row.
pub(crate) async fn follow(
    plugins: Arc<[Arc<LoadedPlugin>]>,
    mut changes: Subscription<PluginKvChanged>,
) {
    while let Some(incoming) = changes.next().await {
        let change = incoming.message;
        let owner = plugins
            .iter()
            .find(|plugin| plugin.id().as_str() == change.plugin);
        if let Some(owner) = owner {
            owner.follow_change(change);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use open_shen_transport::{
        BrokerConfig, Context, Delivery, Identity, InProcessBus, QueueGroup, Region, Scope,
        ServerId, ServiceKind, Subject,
    };

    use open_shen_data::{PLUGIN_KV_MAX_KEY_BYTES, PLUGIN_KV_MAX_VALUE_BYTES};

    use super::*;
    use crate::imports::messages::ToWorld;
    use crate::testing::{LOGIN, TestPlugins, broker, eventually, local, plugin, state, worlds};
    use crate::wit::messages::{Message, Sender};
    use crate::wit::storage::Host as _;
    use crate::wit::types::ServiceKind as WitKind;

    const KV: &str = "requires = [\"storage.kv\", \"storage.local\"]";
    const KV_GRANTS: &str = "storage.kv,storage.local";
    const WORLD: u64 = 7;

    type RowKey = (String, String);
    type RowValue = (Vec<u8>, u64);
    type Rows = Arc<Mutex<HashMap<RowKey, RowValue>>>;

    /// A dbgate stand-in serving `plugin.kv` from a map and fanning out its writes.
    async fn serve_rows(bus: &InProcessBus, rows: &[(&str, &str, &[u8])]) -> Rows {
        let scope = Scope::Region(Region::new("dev").unwrap());
        let identity = Identity::new(scope, ServiceKind::Dbgate, ServerId::new(1).unwrap());
        let config: BrokerConfig = toml::from_str("kind = \"in_process\"").unwrap();
        let dbgate = Broker::in_process(bus, identity.unwrap(), &config);
        let delivery = Delivery::Queue(QueueGroup::service(ServiceKind::Dbgate));
        let route = dbgate.route(&dbgate::PLUGIN_KV);
        let mut service = dbgate.serve(&route, delivery).await.unwrap();

        let held = rows.iter().map(|(plugin, key, value)| {
            ((plugin.to_string(), key.to_string()), (value.to_vec(), 1))
        });
        let rows: Rows = Arc::new(Mutex::new(held.collect()));
        let served = Arc::clone(&rows);
        tokio::spawn(async move {
            while let Some(request) = service.next().await {
                let (call, _, _, responder) = request.into_parts();
                let (reply, changed) = answer_call(&served, call);
                if let Some(changed) = changed {
                    let topic = dbgate.topic(&dbgate::PLUGIN_KV_CHANGED);
                    dbgate
                        .publish(&topic, &changed, &Context::default())
                        .await
                        .unwrap();
                }
                responder.reply(&reply).await.unwrap();
            }
        });

        rows
    }

    fn answer_call(rows: &Rows, call: PluginKvReq) -> (PluginKvRsp, Option<PluginKvChanged>) {
        let mut rows = rows.lock().unwrap();
        let reply = |result| PluginKvRsp { result, ..PluginKvRsp::default() };
        let entries = |listed: Vec<(&RowKey, &RowValue)>| PluginKvRsp {
            entries: listed
                .into_iter()
                .map(|((_, key), (value, version))| PluginKvEntry {
                    key: key.clone(),
                    value: value.clone(),
                    version: *version,
                    ..PluginKvEntry::default()
                })
                .collect(),
            ..PluginKvRsp::default()
        };

        let id = (call.plugin.clone(), call.key.clone());
        let held = |(plugin, _): &(String, String)| *plugin == call.plugin;
        match call.op {
            PluginKvOp::GET => {
                return (entries(rows.get_key_value(&id).into_iter().collect()), None);
            }
            PluginKvOp::LIST => {
                let mut listed: Vec<_> = rows
                    .iter()
                    .filter(|(row, _)| held(row) && row.1.starts_with(&call.key))
                    .collect();
                listed.sort();
                return (entries(listed), None);
            }
            _ => {}
        }

        let current = rows.get(&id).map(|(_, version)| *version);
        if call.op == PluginKvOp::CAS && call.expected != current {
            return (reply(PluginKvResult::LOST), None);
        }
        let value = call.value.filter(|_| call.op != PluginKvOp::DELETE);
        let version = current.unwrap_or_default() + 1;
        match &value {
            Some(value) => rows.insert(id, (value.clone(), version)),
            None => rows.remove(&id),
        };
        let changed = PluginKvChanged {
            plugin: call.plugin,
            key: call.key,
            value,
            version,
            ..PluginKvChanged::default()
        };

        (reply(PluginKvResult::OK), Some(changed))
    }

    fn one_plugin(test: &str, id: &str) -> TestPlugins {
        let mut plugins = TestPlugins::new(test);
        plugins.add(id, "ponger", KV, KV_GRANTS);
        plugins
    }

    #[tokio::test]
    async fn a_kv_put_then_get_answers_the_asking_world_with_the_row() {
        let bus = InProcessBus::new();
        serve_rows(&bus, &[]).await;
        let host = one_plugin("kv-put-get", "guard").host();
        let (post, delivered) = worlds();
        host.connect(&broker(&bus, 1), Some(post)).await.unwrap();
        let mut world = state(&host, "guard", InstanceKind::World(WORLD));

        let put = world.kv_put("ip/1".into(), b"3".to_vec()).unwrap();
        let (_, _, _, put_reply) = eventually(|| delivered.try_recv().ok()).await;
        let get = world.kv_get("ip/1".into()).unwrap();
        let (plugin, at, _, get_reply) = eventually(|| delivered.try_recv().ok()).await;

        assert!(
            matches!(put_reply, ToWorld::Reply(ticket, Reply::Written(Ok(true))) if ticket == put)
        );
        assert_eq!((plugin.as_str(), at), ("guard", WORLD));
        let ToWorld::Reply(ticket, Reply::Value(Ok(Some(row)))) = get_reply else {
            panic!("{get_reply:?}");
        };
        assert_eq!(ticket, get);
        assert_eq!(
            (row.key.as_str(), &row.value[..], row.version),
            ("ip/1", &b"3"[..], 1)
        );
    }

    #[tokio::test]
    async fn the_host_stamps_its_plugin_id_so_another_plugin_reads_nothing() {
        let bus = InProcessBus::new();
        let rows = serve_rows(&bus, &[("guard", "secret", b"mine")]).await;
        let mut plugins = one_plugin("kv-own-rows", "guard");
        plugins.add("other", "ponger", KV, KV_GRANTS);
        let host = plugins.host();
        let (post, delivered) = worlds();
        host.connect(&broker(&bus, 1), Some(post)).await.unwrap();

        let mut other = state(&host, "other", InstanceKind::World(WORLD));
        other.kv_get("secret".into()).unwrap();
        let (_, _, _, got) = eventually(|| delivered.try_recv().ok()).await;
        other.kv_list(String::new()).unwrap();
        let (_, _, _, listed) = eventually(|| delivered.try_recv().ok()).await;
        other.kv_put("secret".into(), b"theirs".to_vec()).unwrap();
        eventually(|| delivered.try_recv().ok()).await;

        assert!(matches!(got, ToWorld::Reply(_, Reply::Value(Ok(None)))));
        assert!(matches!(listed, ToWorld::Reply(_, Reply::Entries(Ok(rows))) if rows.is_empty()));
        let rows = rows.lock().unwrap();
        assert_eq!(rows[&("guard".into(), "secret".into())].0, b"mine");
        assert_eq!(rows[&("other".into(), "secret".into())].0, b"theirs");
    }

    #[tokio::test]
    async fn a_kv_cas_at_a_stale_version_answers_written_false() {
        let bus = InProcessBus::new();
        serve_rows(&bus, &[("guard", "n", b"1")]).await;
        let host = one_plugin("kv-cas", "guard").host();
        let (post, delivered) = worlds();
        host.connect(&broker(&bus, 1), Some(post)).await.unwrap();
        let mut world = state(&host, "guard", InstanceKind::World(WORLD));

        world
            .kv_cas("n".into(), Some(9), Some(b"2".to_vec()))
            .unwrap();
        let (_, _, _, stale) = eventually(|| delivered.try_recv().ok()).await;
        world
            .kv_cas("n".into(), Some(1), Some(b"2".to_vec()))
            .unwrap();
        let (_, _, _, current) = eventually(|| delivered.try_recv().ok()).await;

        assert!(matches!(
            stale,
            ToWorld::Reply(_, Reply::Written(Ok(false)))
        ));
        assert!(matches!(
            current,
            ToWorld::Reply(_, Reply::Written(Ok(true)))
        ));
    }

    #[tokio::test]
    async fn kv_watch_copies_the_rows_under_its_prefix_and_follows_later_writes() {
        let bus = InProcessBus::new();
        let held: &[(&str, &str, &[u8])] = &[
            ("guard", "ip/1", b"a"),
            ("guard", "uid/1", b"b"),
            ("other", "ip/9", b"c"),
        ];
        serve_rows(&bus, held).await;
        let host = one_plugin("kv-watch", "guard").host();
        let (post, _delivered) = worlds();
        host.connect(&broker(&bus, 1), Some(post)).await.unwrap();

        let mut service = state(&host, "guard", InstanceKind::Service);
        service.kv_watch("ip/".into()).unwrap();
        let copied = eventually(|| local(&host, "guard", "ip/1")).await;
        let mut world = state(&host, "guard", InstanceKind::World(WORLD));
        world.kv_put("ip/2".into(), b"d".to_vec()).unwrap();
        let followed = eventually(|| local(&host, "guard", "ip/2")).await;
        world.kv_delete("ip/1".into()).unwrap();
        eventually(|| local(&host, "guard", "ip/1").is_none().then_some(())).await;

        assert_eq!((copied.as_str(), followed.as_str()), ("a", "d"));
        assert_eq!(local(&host, "guard", "uid/1"), None);
        assert_eq!(local(&host, "guard", "ip/9"), None);
    }

    #[tokio::test]
    async fn a_kv_watch_whose_copy_failed_copies_when_called_again() {
        let bus = InProcessBus::new();
        let host = one_plugin("kv-watch-again", "guard").host();
        let (post, _delivered) = worlds();
        host.connect(&broker(&bus, 1), Some(post)).await.unwrap();
        let mut service = state(&host, "guard", InstanceKind::Service);
        let guard = plugin(&host, "guard");

        service.kv_watch("ip/".into()).unwrap();
        // No dbgate answers yet, so the first copy fails at once.
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        serve_rows(&bus, &[("guard", "ip/1", b"a")]).await;
        service.kv_watch("ip/".into()).unwrap();
        let copied = eventually(|| local(&host, "guard", "ip/1")).await;

        assert_eq!(copied, "a");
        assert!(guard.unloaded_watches().is_empty());
    }

    #[test]
    fn a_watched_key_keeps_its_newest_version_whatever_order_the_changes_arrive_in() {
        let host = one_plugin("kv-watch-order", "guard").host();
        let guard = plugin(&host, "guard");
        guard.watches().add("ip/").unwrap();
        let change = |version, value: Option<&[u8]>| PluginKvChanged {
            plugin: "guard".into(),
            key: "ip/1".into(),
            value: value.map(<[u8]>::to_vec),
            version,
            ..PluginKvChanged::default()
        };

        guard.follow_change(change(5, Some(b"new")));
        guard.follow_change(change(3, Some(b"old")));
        let kept = local(&host, "guard", "ip/1");
        guard.follow_change(change(6, None));
        guard.follow_change(change(5, Some(b"new")));

        assert_eq!(kept.as_deref(), Some("new"));
        assert_eq!(local(&host, "guard", "ip/1"), None);
    }

    #[test]
    fn only_the_newest_deletes_are_remembered_past_the_cap() {
        let mut watches = Watches::default();
        watches.add("ip/").unwrap();
        let key = |index: usize| format!("ip/{index}");
        for index in 0..=MAX_DELETES {
            assert!(watches.newer(&key(index), 2));
            watches.deleted(key(index), 2);
        }

        assert_eq!(watches.versions.len(), MAX_DELETES);
        assert!(watches.newer(&key(0), 1), "the oldest delete was forgotten");
        assert!(!watches.newer(&key(MAX_DELETES), 1));
    }

    #[test]
    fn a_key_written_again_after_its_delete_outlives_the_delete() {
        let mut watches = Watches::default();
        watches.add("ip/").unwrap();
        watches.newer("ip/0", 2);
        watches.deleted("ip/0".into(), 2);
        watches.newer("ip/0", 3);
        for index in 1..=MAX_DELETES {
            let key = format!("ip/{index}");
            watches.newer(&key, 2);
            watches.deleted(key, 2);
        }

        assert!(!watches.newer("ip/0", 3));
    }

    #[tokio::test]
    async fn kv_counter_watches_from_init_and_counts_through_the_sdk_futures() {
        let bus = InProcessBus::new();
        let four = 4_u64.to_le_bytes();
        serve_rows(&bus, &[("kv_counter", "logins/5", &four)]).await;
        let mut plugins = TestPlugins::new("kv-counter");
        let requires = format!("requires = [\"{LOGIN}\", \"storage.kv\", \"storage.local\"]");
        plugins.add(
            "kv_counter",
            "kv_counter",
            &requires,
            &format!("{LOGIN},{KV_GRANTS}"),
        );
        let host = plugins.host();
        assert!(host.failed().is_empty(), "{:?}", host.failed());
        let (post, _delivered) = worlds();
        host.connect(&broker(&bus, 1), Some(post)).await.unwrap();
        let counter = plugin(&host, "kv_counter");
        let watched = || counter.local().get("logins/5");

        let copied = eventually(watched).await;
        let sender = Sender {
            plugin: "test".into(),
            service: WitKind::Game,
            server_id: 1,
            region: None,
            incarnation: 0,
            world: None,
        };
        let count = Message {
            sender,
            channel: "count".into(),
            payload: b"logins/5".to_vec(),
        };
        counter.post_to_service(count).unwrap();
        let counted = eventually(|| local(&host, "kv_counter", "count")).await;
        let five = 5_u64.to_le_bytes();
        eventually(|| (watched()? == five).then_some(())).await;

        assert_eq!(copied, four);
        assert_eq!(counted, "5");
    }

    #[test]
    fn a_kv_call_needs_its_grant_its_bounds_and_the_right_instance() {
        let mut plugins = TestPlugins::new("kv-refused");
        plugins.add(
            "bare",
            "ponger",
            "requires = [\"storage.local\"]",
            "storage.local",
        );
        plugins.add("guard", "ponger", KV, KV_GRANTS);
        let host = plugins.host();
        let mut bare = state(&host, "bare", InstanceKind::World(WORLD));
        let mut world = state(&host, "guard", InstanceKind::World(WORLD));
        let mut thread = state(&host, "guard", InstanceKind::Thread(0));
        let long = "k".repeat(PLUGIN_KV_MAX_KEY_BYTES + 1);

        let ungranted = bare.kv_get("k".into());
        let too_long = world.kv_get(long);
        let too_large = world.kv_put("k".into(), vec![0; PLUGIN_KV_MAX_VALUE_BYTES + 1]);
        let from_thread = thread.kv_get("k".into());
        let watched_by_world = world.kv_watch("ip/".into());
        let unlinked = world.kv_get("k".into());

        assert!(matches!(ungranted, Err(HostError::Denied(node)) if node == STORAGE_KV));
        assert!(matches!(too_long, Err(HostError::InvalidArgument(_))));
        assert!(matches!(too_large, Err(HostError::InvalidArgument(_))));
        assert!(matches!(from_thread, Err(HostError::WrongInstance)));
        assert!(matches!(watched_by_world, Err(HostError::WrongInstance)));
        assert!(matches!(unlinked, Err(HostError::Unavailable(_))));
        assert!(plugin(&host, "guard").unloaded_watches().is_empty());
    }

    #[test]
    fn a_full_table_and_a_refused_call_reach_the_plugin_as_host_errors() {
        let subject = Subject::parse("dev.dbgate.plugin.kv.call").unwrap();
        let full = PluginKvRsp {
            result: PluginKvResult::FULL,
            ..PluginKvRsp::default()
        };
        let refused = BrokerError::Remote {
            subject: subject.clone(),
            status: FailStatus::BadRequest,
            error: "plugin key of 200 bytes is over 128".into(),
        };
        let nobody = BrokerError::NoResponders { subject };

        assert!(matches!(
            kv_answer(Ok(full)),
            Err(HostError::LimitReached(_))
        ));
        assert!(matches!(
            kv_answer(Err(refused)),
            Err(HostError::InvalidArgument(_))
        ));
        assert!(matches!(
            kv_answer(Err(nobody)),
            Err(HostError::Unavailable(_))
        ));
    }
}
