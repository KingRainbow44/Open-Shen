//! The `packets` imports and what a hook may do: message names, the deny list and the grants.

use std::collections::HashMap;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};

use bytes::Bytes;
use open_shen_proto::{DESCRIPTORS, DecodeError, MessageKind, Packet};
use open_shen_protobuf::reflect::{DescriptorSet, FieldDescriptor, FieldKind};
use open_shen_types::PermissionNode;
use tracing::warn;

use crate::imports::game;
use crate::instance::session::Sent;
use crate::instance::state::InstanceState;
use crate::plugin::LoadedPlugin;
use crate::plugin::registrations::{PacketHook, Registrations};
use crate::wit::packets::{self, Direction, PacketAction, PacketTarget};
use crate::wit::types::{HostError, InstanceKind};

/// A message holding one of these, at any depth, is never shown to a plugin.
const CREDENTIAL_FIELDS: &[&str] = &[
    "client_rand_key",
    "server_rand_key",
    "secret_key",
    "sign",
    "token",
];
/// Tokens and authkeys under other names, client code, and `UnionCmdNotify`, hooked by its parts.
const NEVER_HOOKED: &[MessageKind] = &[
    MessageKind::GetAuthkeyReq,
    MessageKind::GetAuthkeyRsp,
    MessageKind::GetPlayerTokenReq,
    MessageKind::GetPlayerTokenRsp,
    MessageKind::PlayerInjectFixNotify,
    MessageKind::PlayerLoginReq,
    MessageKind::PlayerLuaShellNotify,
    MessageKind::PlayerNormalLuaShellNotify,
    MessageKind::PlayerSecurityLuaShellNotify,
    MessageKind::PlayerShellCodeLuaShellNotify,
    MessageKind::UnionCmdNotify,
    MessageKind::WindSeedClientNotify,
];
/// feature-social's `SERVER_CONTACT_UID`, which the game pins in a test.
const SERVER_CONTACT: u32 = 99;
/// Receivers one `exclude` or `send-to-client` may name.
pub(crate) const MAX_PLAYERS: usize = 256;
const MAX_KIND: u16 = max_kind(MessageKind::ALL);
const KIND_WORDS: usize = MAX_KIND as usize / u64::BITS as usize + 1;

static NAMES: LazyLock<Names> = LazyLock::new(Names::new);
static DENIED: LazyLock<KindSet> = LazyLock::new(|| denied(&DESCRIPTORS));

/// One bit per base message kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KindSet([u64; KIND_WORDS]);

/// The plugins hooking one direction: every kind one of them hears, then who, by priority.
#[derive(Debug, Default)]
pub struct PacketHooks {
    heard: KindSet,
    plugins: HashMap<MessageKind, Vec<usize>>,
}

/// Snake-case base message names both ways, as plugins name messages.
struct Names {
    kinds: HashMap<String, MessageKind>,
    names: HashMap<MessageKind, String>,
}

/// A hook's answer the host accepted.
#[derive(Debug)]
pub enum Hooked {
    Pass,
    Drop,
    /// These uids no longer receive the entry.
    Exclude(Vec<u32>),
    /// Decoded as the hooked kind; `body` is what the plugin gave.
    Replace {
        packet: Packet,
        body: Bytes,
    },
}

/// What the hooks left of a packet.
#[derive(Debug)]
pub enum Kept {
    Passed,
    Dropped,
    Replaced(Packet),
}

/// Why a hook's answer was ignored and the packet passed unchanged.
#[derive(Debug, thiserror::Error)]
pub enum Refused {
    #[error("only `packet.read.{0}` was granted, so it may only pass")]
    ReadOnly(&'static str),
    #[error("the replacement does not decode as `{name}`: {error}")]
    Undecodable {
        name: &'static str,
        error: DecodeError,
    },
    #[error("the replacement would run a server command as the player")]
    RunsCommands,
    #[error("an exclude names at most {MAX_PLAYERS} players")]
    TooManyPlayers,
}

impl Default for KindSet {
    fn default() -> Self {
        Self([0; KIND_WORDS])
    }
}

impl KindSet {
    pub fn insert(&mut self, kind: MessageKind) {
        let (word, bit) = position(kind);
        self.0[word] |= bit;
    }

    pub fn contains(&self, kind: MessageKind) -> bool {
        let (word, bit) = position(kind);
        self.0[word] & bit != 0
    }
}

impl PacketHooks {
    /// `registrations` by plugin index, highest priority first.
    pub fn new(registrations: &[Registrations], direction: Direction) -> Self {
        let mut hooks = Self::default();
        for (plugin, registration) in registrations.iter().enumerate() {
            let hooked = registration.packet_hooks().iter();
            for hook in hooked.filter(|hook| hook.direction == direction) {
                hooks.heard.insert(hook.kind);
                hooks.plugins.entry(hook.kind).or_default().push(plugin);
            }
        }

        hooks
    }

    pub fn hears(&self, kind: MessageKind) -> bool {
        self.heard.contains(kind)
    }

    /// By plugin index, highest priority first.
    pub fn plugins(&self, kind: MessageKind) -> &[usize] {
        self.plugins.get(&kind).map_or(&[], Vec::as_slice)
    }

    /// Runs the hooks on `body` in priority order, each seeing the last one's rewrite.
    ///
    /// An `exclude` naming `uid`, the player the packet is from or for, drops it.
    /// `injected_by`, the plugin that injected the packet, never sees it.
    /// `call` hooks one plugin by index, None when it gave no answer.
    pub fn run(
        &self,
        kind: MessageKind,
        body: &[u8],
        uid: Option<u32>,
        injected_by: Option<usize>,
        mut call: impl FnMut(usize, &[u8]) -> Option<Hooked>,
    ) -> Kept {
        let mut replaced: Option<(Packet, Bytes)> = None;
        let hooking = self.plugins(kind).iter().copied();
        for plugin in hooking.filter(|&plugin| Some(plugin) != injected_by) {
            let current = replaced.as_ref().map_or(body, |(_, body)| body);
            let Some(hooked) = call(plugin, current) else {
                continue;
            };

            match hooked {
                Hooked::Pass => {}
                Hooked::Drop => return Kept::Dropped,
                Hooked::Exclude(uids) if uid.is_some_and(|uid| uids.contains(&uid)) => {
                    return Kept::Dropped;
                }
                Hooked::Exclude(_) => {}
                Hooked::Replace { packet, body } => replaced = Some((packet, body)),
            }
        }

        replaced.map_or(Kept::Passed, |(packet, _)| Kept::Replaced(packet))
    }
}

fn position(kind: MessageKind) -> (usize, u64) {
    let value = usize::from(kind.to_u16());
    let bits = u64::BITS as usize;

    (value / bits, 1 << (value % bits))
}

const fn max_kind(kinds: &[MessageKind]) -> u16 {
    let mut max = 0;
    let mut index = 0;
    while index < kinds.len() {
        let value = kinds[index].to_u16();
        if value > max {
            max = value;
        }
        index += 1;
    }

    max
}

impl Names {
    fn new() -> Self {
        let mut kinds = HashMap::with_capacity(MessageKind::ALL.len());
        let mut names = HashMap::with_capacity(MessageKind::ALL.len());
        for &kind in MessageKind::ALL {
            let name = snake_case(kind.name());
            kinds.insert(name.clone(), kind);
            names.insert(kind, name);
        }

        Self { kinds, names }
    }
}

/// `PrivateChatNotify` as `private_chat_notify`, an acronym kept as one word.
fn snake_case(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let mut snake = String::with_capacity(name.len() + chars.len() / 2);
    for (index, &letter) in chars.iter().enumerate() {
        if index > 0 && letter.is_ascii_uppercase() {
            let previous = chars[index - 1];
            let acronym_ends = previous.is_ascii_uppercase()
                && chars.get(index + 1).is_some_and(char::is_ascii_lowercase);
            if previous.is_ascii_lowercase() || previous.is_ascii_digit() || acronym_ends {
                snake.push('_');
            }
        }

        snake.push(letter.to_ascii_lowercase());
    }

    snake
}

/// The kind a plugin names `name`, such as `private_chat_notify`.
pub fn kind_of(name: &str) -> Option<MessageKind> {
    NAMES.kinds.get(name).copied()
}

pub fn name_of(kind: MessageKind) -> &'static str {
    NAMES
        .names
        .get(&kind)
        .expect("every kind is named at start")
}

/// Does `packet` run server commands as its player: a line to the server contact, or GM talk?
pub fn runs_commands(packet: &Packet) -> bool {
    match packet {
        Packet::GmTalkReq(_) => true,
        Packet::PrivateChatReq(line) => line.target_uid == SERVER_CONTACT,
        _ => false,
    }
}

/// Never hooked, sent or injected, whatever the grants.
pub fn is_denied(kind: MessageKind) -> bool {
    DENIED.contains(kind)
}

/// The commands carrying a credential field anywhere inside them, and `NEVER_HOOKED`.
fn denied(set: &DescriptorSet) -> KindSet {
    let carries = carrying_credentials(set);
    let mut denied = KindSet::default();
    for (message, carries) in set.messages.iter().zip(carries) {
        let kind = message.command.and_then(MessageKind::from_u16);
        if let Some(kind) = kind
            && carries
        {
            denied.insert(kind);
        }
    }

    for &kind in NEVER_HOOKED {
        denied.insert(kind);
    }

    denied
}

/// By message index: does it hold a credential field, itself or in a message it holds?
fn carrying_credentials(set: &DescriptorSet) -> Vec<bool> {
    let mut carries: Vec<bool> = set
        .messages
        .iter()
        .map(|message| {
            let named = |field: &FieldDescriptor| CREDENTIAL_FIELDS.contains(&&*field.name);
            message.fields.iter().any(named)
        })
        .collect();

    // Spreads outward one nesting level per pass, until a pass marks nothing new.
    loop {
        let mut marked = false;
        for (index, message) in set.messages.iter().enumerate() {
            if carries[index] {
                continue;
            }

            let held = message.fields.iter().flat_map(held_messages);
            if held.into_iter().any(|inner| carries[inner]) {
                carries[index] = true;
                marked = true;
            }
        }

        if !marked {
            return carries;
        }
    }
}

/// The messages a field holds: its own type, and those its typed payload decodes as.
fn held_messages(field: &FieldDescriptor) -> Vec<usize> {
    let mut held = Vec::new();
    if let FieldKind::Message(inner) = field.kind {
        held.push(inner as usize);
    }
    if let Some(payload) = &field.payload {
        held.extend(payload.messages.iter().map(|&(_, inner)| inner as usize));
    }

    held
}

fn read_node(kind: MessageKind) -> String {
    format!("packet.read.{}", name_of(kind))
}

fn write_node(kind: MessageKind) -> String {
    format!("packet.write.{}", name_of(kind))
}

impl LoadedPlugin {
    fn may_write(&self, kind: MessageKind) -> bool {
        let may = |node| self.code().capabilities().allows(&node);

        PermissionNode::parse(&write_node(kind)).is_ok_and(may)
    }

    /// What a hook's `action` on a `kind` packet does, given the plugin's grants.
    pub fn accept(&self, kind: MessageKind, action: PacketAction) -> Result<Hooked, Refused> {
        if !matches!(action, PacketAction::Pass) && !self.may_write(kind) {
            return Err(Refused::ReadOnly(name_of(kind)));
        }

        match action {
            PacketAction::Pass => Ok(Hooked::Pass),
            PacketAction::Drop => Ok(Hooked::Drop),
            PacketAction::Exclude(uids) if uids.len() > MAX_PLAYERS => Err(Refused::TooManyPlayers),
            PacketAction::Exclude(uids) => Ok(Hooked::Exclude(uids)),
            PacketAction::Replace(body) => match Packet::decode_base(kind, &body) {
                Ok(packet) if runs_commands(&packet) => Err(Refused::RunsCommands),
                Ok(packet) => Ok(Hooked::Replace { packet, body: body.into() }),
                Err(error) => Err(Refused::Undecodable { name: name_of(kind), error }),
            },
        }
    }

    /// `accept`, or a pass logged as refused when the plugin may not give that answer.
    pub fn accepted(&self, kind: MessageKind, action: PacketAction) -> Hooked {
        static REFUSED: AtomicU64 = AtomicU64::new(0);

        self.accept(kind, action).unwrap_or_else(|refused| {
            let count = REFUSED.fetch_add(1, Ordering::Relaxed) + 1;
            if count.is_power_of_two() {
                let id = self.id();
                warn!(plugin = %id, "passed {} unchanged ({count} so far): {refused}", kind.name());
            }

            Hooked::Pass
        })
    }
}

impl InstanceState {
    /// The packet a plugin sends or injects, refused unless it may write `kind` and it decodes.
    fn writable(&mut self, kind: u16, body: &[u8]) -> Result<(MessageKind, Packet), HostError> {
        let kind = MessageKind::from_u16(kind)
            .ok_or_else(|| HostError::InvalidArgument(format!("{kind} is no message kind")))?;
        if is_denied(kind) {
            return Err(HostError::Denied(write_node(kind)));
        }
        self.require(&write_node(kind))?;

        let packet = Packet::decode_base(kind, body).map_err(|error| {
            let name = name_of(kind);
            HostError::InvalidArgument(format!("the body does not decode as `{name}`: {error}"))
        })?;
        self.mutate()?;

        Ok((kind, packet))
    }
}

impl packets::Host for InstanceState {
    /// `packet.write.<name>` grants reading too.
    fn subscribe(&mut self, name: String, direction: Direction) -> Result<(), HostError> {
        self.registering()?;
        let kind = kind_of(&name)
            .ok_or_else(|| HostError::InvalidArgument(format!("`{name}` is no base message")))?;
        if is_denied(kind) {
            return Err(HostError::Denied(read_node(kind)));
        }
        if self.require(&write_node(kind)).is_err() {
            self.require(&read_node(kind))?;
        }

        let hook = PacketHook { kind, direction };
        self.code().registrations_mut().subscribe_packet(hook);

        Ok(())
    }

    fn kind_of(&mut self, name: String) -> Option<u16> {
        kind_of(&name).map(MessageKind::to_u16)
    }

    fn name_of(&mut self, kind: u16) -> Option<String> {
        MessageKind::from_u16(kind).map(|kind| name_of(kind).to_owned())
    }

    fn send_to_client(
        &mut self,
        target: PacketTarget,
        kind: u16,
        body: Vec<u8>,
    ) -> Result<(), HostError> {
        if matches!(&target, PacketTarget::Players(uids) if uids.len() > MAX_PLAYERS) {
            let why = format!("a packet goes to at most {MAX_PLAYERS} players");
            return Err(HostError::InvalidArgument(why));
        }
        let (_, packet) = self.writable(kind, &body)?;
        if matches!(self.kind(), InstanceKind::Worker(_)) {
            return self.send_in_session(&target, Sent::ToClient(packet));
        }

        (game::imports(self.kind())?.send_to_client)(target, packet)
    }

    fn inject_from_client(
        &mut self,
        target: PacketTarget,
        kind: u16,
        body: Vec<u8>,
    ) -> Result<(), HostError> {
        let (kind, packet) = self.writable(kind, &body)?;
        if runs_commands(&packet) {
            let why = "an injected packet never runs the server's commands";
            return Err(HostError::InvalidArgument(why.into()));
        }
        if matches!(self.kind(), InstanceKind::Worker(_)) {
            return self.send_in_session(&target, Sent::ToServer(packet));
        }

        (game::imports(self.kind())?.inject_from_client)(target, kind, body.into())
    }
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use open_shen_proto::game::{
        GmTalkReq, PrivateChatReq, ServerAnnounceNotify, private_chat_req,
    };
    use open_shen_protobuf::reflect::{FieldRule, MessageDescriptor};

    use super::*;
    use crate::instance::PluginInstance;
    use crate::testing::{Loaded, clock};

    const READ_CHAT: &str = "packet.read.private_chat_notify";
    const WRITE_CHAT: &str = "packet.write.private_chat_notify";
    const WRITE_CHAT_REQ: &str = "packet.write.private_chat_req";
    const WRITE_GM: &str = "packet.write.gm_talk_req";
    const WRITE_ANNOUNCE: &str = "packet.write.server_announce_notify";
    /// A varint whose continuation bit runs off the end.
    const UNDECODABLE: &[u8] = &[0x08, 0xff];

    fn announce_body() -> Vec<u8> {
        let mut body = Vec::new();
        Packet::from(ServerAnnounceNotify::default()).encode_base(&mut body);
        body
    }

    fn service(loaded: &Loaded) -> PluginInstance {
        loaded.plugin().instance(InstanceKind::Service, clock())
    }

    /// As the service instance's `init` would.
    fn subscribe(service: &mut PluginInstance, name: &str) -> Result<(), HostError> {
        let name = name.to_owned();
        service
            .call(|_, store| {
                let state = store.data_mut();
                state.in_init = true;
                Ok(packets::Host::subscribe(state, name, Direction::ToClient))
            })
            .unwrap()
    }

    fn field(name: &'static str, kind: FieldKind) -> FieldDescriptor {
        FieldDescriptor {
            name: Cow::Borrowed(name),
            alts: Cow::Borrowed(&[]),
            number: 1,
            kind,
            rule: FieldRule::Implicit,
            oneof: None,
            mask: None,
            entity_id: false,
            payload: None,
        }
    }

    fn message(
        name: &'static str,
        command: Option<u16>,
        fields: Vec<FieldDescriptor>,
    ) -> MessageDescriptor {
        MessageDescriptor {
            name: Cow::Borrowed(name),
            command,
            shared: false,
            fields: Cow::Owned(fields),
        }
    }

    #[test]
    fn every_kind_round_trips_through_its_name() {
        for &kind in MessageKind::ALL {
            assert_eq!(kind_of(name_of(kind)), Some(kind), "{}", kind.name());
        }
        assert_eq!(
            name_of(MessageKind::PrivateChatNotify),
            "private_chat_notify"
        );
        assert_eq!(kind_of("PrivateChatNotify"), None);
    }

    #[test]
    fn snake_case_splits_words_and_keeps_acronyms_whole() {
        assert_eq!(snake_case("GetAuthkeyReq"), "get_authkey_req");
        assert_eq!(
            snake_case("GCGMessagePackNotify"),
            "gcg_message_pack_notify"
        );
        assert_eq!(snake_case("Unk2700_ABCReq"), "unk2700_abc_req");
    }

    #[test]
    fn every_schema_message_with_a_credential_field_is_denied() {
        for message in DESCRIPTORS.messages.iter() {
            let Some(kind) = message.command.and_then(MessageKind::from_u16) else {
                continue;
            };
            let carries = message
                .fields
                .iter()
                .any(|field| CREDENTIAL_FIELDS.contains(&&*field.name));
            if carries {
                assert!(is_denied(kind), "{} carries a credential", message.name);
            }
        }
        for &kind in NEVER_HOOKED {
            assert!(is_denied(kind), "{}", kind.name());
        }
        assert!(!is_denied(MessageKind::PrivateChatNotify));
    }

    #[test]
    fn a_credential_nested_in_a_field_denies_the_command_holding_it() {
        let held = MessageKind::PrivateChatNotify;
        let set = DescriptorSet {
            messages: Cow::Owned(vec![
                message(
                    "Outer",
                    Some(held.to_u16()),
                    vec![field("inner", FieldKind::Message(1))],
                ),
                message("Inner", None, vec![field("deeper", FieldKind::Message(2))]),
                message("Deeper", None, vec![field("token", FieldKind::String)]),
            ]),
            enums: Cow::Borrowed(&[]),
        };

        assert!(denied(&set).contains(held));
        assert!(!denied(&set).contains(MessageKind::ServerAnnounceNotify));
    }

    #[test]
    fn a_denied_kind_is_refused_even_under_a_wildcard_grant() {
        let loaded = Loaded::new("packet-deny", "noop", &["packet.*"]);
        let mut service = service(&loaded);

        let refused = subscribe(&mut service, "get_player_token_rsp");

        assert!(matches!(refused, Err(HostError::Denied(_))));
        assert!(loaded.plugin().registrations().packet_hooks().is_empty());
    }

    #[test]
    fn a_subscription_needs_the_read_or_write_node_of_its_message() {
        let loaded = Loaded::new("packet-grants", "noop", &[READ_CHAT, WRITE_ANNOUNCE]);
        let mut service = service(&loaded);

        assert!(subscribe(&mut service, "private_chat_notify").is_ok());
        assert!(subscribe(&mut service, "server_announce_notify").is_ok());
        let denied = subscribe(&mut service, "player_chat_notify");

        assert!(
            matches!(denied, Err(HostError::Denied(node)) if node == "packet.read.player_chat_notify")
        );
        assert_eq!(loaded.plugin().registrations().packet_hooks().len(), 2);
    }

    #[test]
    fn a_read_only_plugin_may_only_pass() {
        let loaded = Loaded::new("packet-read-only", "noop", &[READ_CHAT]);
        let kind = MessageKind::PrivateChatNotify;

        let dropped = loaded.plugin().accept(kind, PacketAction::Drop);
        let excluded = loaded.plugin().accept(kind, PacketAction::Exclude(vec![1]));

        assert!(matches!(dropped, Err(Refused::ReadOnly(_))));
        assert!(matches!(excluded, Err(Refused::ReadOnly(_))));
        assert!(matches!(
            loaded.plugin().accept(kind, PacketAction::Pass),
            Ok(Hooked::Pass)
        ));
    }

    #[test]
    fn a_replacement_that_does_not_decode_is_refused() {
        let loaded = Loaded::new("packet-undecodable", "noop", &[WRITE_ANNOUNCE]);
        let kind = MessageKind::ServerAnnounceNotify;

        let refused = loaded
            .plugin()
            .accept(kind, PacketAction::Replace(UNDECODABLE.to_vec()));
        let replaced = loaded
            .plugin()
            .accept(kind, PacketAction::Replace(announce_body()));

        assert!(matches!(refused, Err(Refused::Undecodable { .. })));
        assert!(matches!(replaced, Ok(Hooked::Replace { packet, .. }) if packet.kind() == kind));
    }

    #[test]
    fn send_to_client_checks_its_grant_and_its_body() {
        let loaded = Loaded::new("packet-send", "noop", &[WRITE_ANNOUNCE]);
        let kind = MessageKind::ServerAnnounceNotify.to_u16();
        let chat = MessageKind::PrivateChatNotify.to_u16();
        let player = || PacketTarget::Player(10_001);

        let sent = loaded.world(1).call(|_, store| {
            let state = store.data_mut();
            Ok([
                packets::Host::send_to_client(state, player(), chat, Vec::new()),
                packets::Host::send_to_client(state, player(), kind, UNDECODABLE.to_vec()),
                packets::Host::send_to_client(state, player(), kind, announce_body()),
            ])
        });

        let [denied, undecodable, sent] = sent.unwrap();
        assert!(matches!(denied, Err(HostError::Denied(node)) if node == WRITE_CHAT));
        assert!(matches!(undecodable, Err(HostError::InvalidArgument(_))));
        assert!(matches!(sent, Err(HostError::Unavailable(_))), "{sent:?}");
    }

    #[test]
    fn messages_carrying_client_code_are_never_hooked() {
        let shell = [
            MessageKind::PlayerInjectFixNotify,
            MessageKind::PlayerLuaShellNotify,
            MessageKind::PlayerNormalLuaShellNotify,
            MessageKind::PlayerSecurityLuaShellNotify,
            MessageKind::PlayerShellCodeLuaShellNotify,
            MessageKind::WindSeedClientNotify,
        ];

        for kind in shell {
            assert!(is_denied(kind), "{}", kind.name());
        }
    }

    fn contact_line(text: &str) -> PrivateChatReq {
        PrivateChatReq {
            target_uid: SERVER_CONTACT,
            content: Some(private_chat_req::Content::Text(text.into())),
            ..PrivateChatReq::default()
        }
    }

    fn body_of(packet: impl Into<Packet>) -> Vec<u8> {
        let mut body = Vec::new();
        packet.into().encode_base(&mut body);
        body
    }

    #[test]
    fn an_injection_never_reaches_the_server_contact_or_gm_talk() {
        let loaded = Loaded::new(
            "packet-inject-commands",
            "noop",
            &[WRITE_CHAT_REQ, WRITE_GM],
        );
        let chat = MessageKind::PrivateChatReq.to_u16();
        let gm = MessageKind::GmTalkReq.to_u16();
        let friend = PrivateChatReq { target_uid: 10_002, ..contact_line("hi") };
        let player = || PacketTarget::Player(10_001);

        let injected = loaded.world(1).call(|_, store| {
            let state = store.data_mut();
            let give = body_of(contact_line("give 201 x999999"));
            let talk = body_of(GmTalkReq {
                msg: "give 201 x999999".into(),
                ..Default::default()
            });
            Ok([
                packets::Host::inject_from_client(state, player(), chat, give),
                packets::Host::inject_from_client(state, player(), gm, talk),
                packets::Host::inject_from_client(state, player(), chat, body_of(friend)),
            ])
        });

        let [contact, talk, friend] = injected.unwrap();
        assert!(
            matches!(contact, Err(HostError::InvalidArgument(_))),
            "{contact:?}"
        );
        assert!(
            matches!(talk, Err(HostError::InvalidArgument(_))),
            "{talk:?}"
        );
        assert!(
            matches!(friend, Err(HostError::Unavailable(_))),
            "{friend:?}"
        );
    }

    #[test]
    fn a_rewrite_into_a_command_line_is_refused() {
        let loaded = Loaded::new("packet-rewrite-commands", "noop", &[WRITE_CHAT_REQ]);
        let kind = MessageKind::PrivateChatReq;
        let friend = PrivateChatReq { target_uid: 10_002, ..contact_line("hi") };

        let command = PacketAction::Replace(body_of(contact_line("give 201 x999999")));
        let refused = loaded.plugin().accept(kind, command);
        let chat = loaded
            .plugin()
            .accept(kind, PacketAction::Replace(body_of(friend)));

        assert!(matches!(refused, Err(Refused::RunsCommands)), "{refused:?}");
        assert!(matches!(chat, Ok(Hooked::Replace { .. })));
    }

    #[test]
    fn an_exclude_past_the_player_cap_is_refused() {
        let loaded = Loaded::new("packet-exclude-cap", "noop", &[WRITE_CHAT]);
        let kind = MessageKind::PrivateChatNotify;
        let uids = |count: u32| PacketAction::Exclude((0..count).collect());

        let capped = loaded.plugin().accept(kind, uids(MAX_PLAYERS as u32));
        let refused = loaded.plugin().accept(kind, uids(MAX_PLAYERS as u32 + 1));

        assert!(matches!(capped, Ok(Hooked::Exclude(_))));
        assert!(
            matches!(refused, Err(Refused::TooManyPlayers)),
            "{refused:?}"
        );
    }

    #[test]
    fn send_to_client_refuses_more_players_than_the_cap() {
        let loaded = Loaded::new("packet-send-cap", "noop", &[WRITE_ANNOUNCE]);
        let kind = MessageKind::ServerAnnounceNotify.to_u16();
        let players = PacketTarget::Players((0..=MAX_PLAYERS as u32).collect());

        let sent = loaded.world(1).call(|_, store| {
            let state = store.data_mut();
            Ok(packets::Host::send_to_client(
                state,
                players,
                kind,
                announce_body(),
            ))
        });

        assert!(
            matches!(sent, Ok(Err(HostError::InvalidArgument(_)))),
            "{sent:?}"
        );
    }

    #[test]
    fn a_kind_set_holds_the_highest_kind() {
        let mut set = KindSet::default();
        let highest = MessageKind::from_u16(MAX_KIND).unwrap();
        set.insert(highest);

        assert!(set.contains(highest));
        assert!(!set.contains(MessageKind::PrivateChatNotify));
    }
}
