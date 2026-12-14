//! Every subject constant, one module per serving service.

pub mod dbgate {
    use crate::address::identity::ServiceKind;
    use crate::address::typed::{Rpc, Topic};
    use crate::proto::{
        AppendGachaRecordsReq, AppendGachaRecordsRsp, AppendOfflineOpReq, AppendOfflineOpRsp,
        BanUidReq, DeleteDeadOfflineOpReq, DeleteDeadOfflineOpRsp, DeleteMultiBlobReq,
        DeleteMultiBlobRsp, FindPlayerReq, FindPlayerRsp, GetPlayerUidReq, GetPlayerUidRsp,
        ImportBlocksReq, ImportPlayerReq, ImportPlayerRsp, ListDeadOfflineOpsReq,
        ListDeadOfflineOpsRsp, ListGachaRecordsReq, ListGachaRecordsRsp, ListOfflineOpsReq,
        ListOfflineOpsRsp, LoadBlocksReq, LoadBlocksRsp, LoadHomeReq, LoadHomeRsp,
        LoadMultiBlobsReq, LoadMultiBlobsRsp, LoadPlayerReq, LoadPlayerRsp, ParkOfflineOpReq,
        ParkOfflineOpRsp, PlayerExistsRsp, PluginKvChanged, PluginKvReq, PluginKvRsp,
        SaveBlocksReq, SaveBlocksRsp, SaveHomeReq, SaveHomeRsp, SaveMultiBlobReq, SaveMultiBlobRsp,
        SavePlayerReq, SavePlayerRsp, TrimOfflineOpsReq, TrimOfflineOpsRsp, UidReq, UidStandingRsp,
    };

    pub const PLAYER_UID: Rpc<GetPlayerUidReq, GetPlayerUidRsp> =
        Rpc::new(ServiceKind::Dbgate, "player.uid");
    pub const PLAYER_LOAD: Rpc<LoadPlayerReq, LoadPlayerRsp> =
        Rpc::new(ServiceKind::Dbgate, "player.load");
    pub const PLAYER_SAVE: Rpc<SavePlayerReq, SavePlayerRsp> =
        Rpc::new(ServiceKind::Dbgate, "player.save");
    pub const PLAYER_FIND: Rpc<FindPlayerReq, FindPlayerRsp> =
        Rpc::new(ServiceKind::Dbgate, "player.find");
    pub const PLAYER_EXISTS: Rpc<UidReq, PlayerExistsRsp> =
        Rpc::new(ServiceKind::Dbgate, "player.exists");
    pub const PLAYER_IMPORT_BEGIN: Rpc<ImportPlayerReq, ImportPlayerRsp> =
        Rpc::new(ServiceKind::Dbgate, "player.import.begin");
    pub const PLAYER_IMPORT_BLOCKS: Rpc<ImportBlocksReq, ImportPlayerRsp> =
        Rpc::new(ServiceKind::Dbgate, "player.import.blocks");
    pub const PLAYER_IMPORT_COMMIT: Rpc<ImportPlayerReq, ImportPlayerRsp> =
        Rpc::new(ServiceKind::Dbgate, "player.import.commit");
    pub const PLAYER_BAN: Rpc<BanUidReq, UidStandingRsp> =
        Rpc::new(ServiceKind::Dbgate, "player.ban");
    pub const PLAYER_UNBAN: Rpc<UidReq, UidStandingRsp> =
        Rpc::new(ServiceKind::Dbgate, "player.unban");
    pub const PLAYER_DELETE: Rpc<UidReq, UidStandingRsp> =
        Rpc::new(ServiceKind::Dbgate, "player.delete");
    pub const PLAYER_REACTIVATE: Rpc<UidReq, UidStandingRsp> =
        Rpc::new(ServiceKind::Dbgate, "player.reactivate");
    pub const BLOCK_LOAD: Rpc<LoadBlocksReq, LoadBlocksRsp> =
        Rpc::new(ServiceKind::Dbgate, "block.load");
    pub const BLOCK_SAVE: Rpc<SaveBlocksReq, SaveBlocksRsp> =
        Rpc::new(ServiceKind::Dbgate, "block.save");
    pub const HOME_LOAD: Rpc<LoadHomeReq, LoadHomeRsp> = Rpc::new(ServiceKind::Dbgate, "home.load");
    pub const HOME_SAVE: Rpc<SaveHomeReq, SaveHomeRsp> = Rpc::new(ServiceKind::Dbgate, "home.save");
    pub const OFFLINE_OP_APPEND: Rpc<AppendOfflineOpReq, AppendOfflineOpRsp> =
        Rpc::new(ServiceKind::Dbgate, "offline_op.append");
    pub const OFFLINE_OP_LIST: Rpc<ListOfflineOpsReq, ListOfflineOpsRsp> =
        Rpc::new(ServiceKind::Dbgate, "offline_op.list");
    pub const OFFLINE_OP_TRIM: Rpc<TrimOfflineOpsReq, TrimOfflineOpsRsp> =
        Rpc::new(ServiceKind::Dbgate, "offline_op.trim");
    pub const OFFLINE_OP_PARK: Rpc<ParkOfflineOpReq, ParkOfflineOpRsp> =
        Rpc::new(ServiceKind::Dbgate, "offline_op.park");
    pub const OFFLINE_OP_DEAD_LIST: Rpc<ListDeadOfflineOpsReq, ListDeadOfflineOpsRsp> =
        Rpc::new(ServiceKind::Dbgate, "offline_op.dead.list");
    pub const OFFLINE_OP_DEAD_DELETE: Rpc<DeleteDeadOfflineOpReq, DeleteDeadOfflineOpRsp> =
        Rpc::new(ServiceKind::Dbgate, "offline_op.dead.delete");
    pub const MULTI_LOAD: Rpc<LoadMultiBlobsReq, LoadMultiBlobsRsp> =
        Rpc::new(ServiceKind::Dbgate, "multi.load");
    pub const MULTI_SAVE: Rpc<SaveMultiBlobReq, SaveMultiBlobRsp> =
        Rpc::new(ServiceKind::Dbgate, "multi.save");
    /// Inserts only: a taken key answers `STALE` and keeps its row.
    pub const MULTI_CREATE: Rpc<SaveMultiBlobReq, SaveMultiBlobRsp> =
        Rpc::new(ServiceKind::Dbgate, "multi.create");
    pub const MULTI_DELETE: Rpc<DeleteMultiBlobReq, DeleteMultiBlobRsp> =
        Rpc::new(ServiceKind::Dbgate, "multi.delete");
    pub const GACHA_APPEND: Rpc<AppendGachaRecordsReq, AppendGachaRecordsRsp> =
        Rpc::new(ServiceKind::Dbgate, "gacha.append");
    pub const GACHA_LIST: Rpc<ListGachaRecordsReq, ListGachaRecordsRsp> =
        Rpc::new(ServiceKind::Dbgate, "gacha.list");
    pub const PLUGIN_KV: Rpc<PluginKvReq, PluginKvRsp> =
        Rpc::new(ServiceKind::Dbgate, "plugin.kv.call");
    /// Fan-out to the region's plugin hosts with a plugin that holds `storage.kv`.
    pub const PLUGIN_KV_CHANGED: Topic<PluginKvChanged> =
        Topic::new(ServiceKind::Dbgate, "plugin.kv");
}

pub mod game {
    use crate::address::identity::ServiceKind;
    use crate::address::typed::{InstanceRpc, InstanceTopic, Topic};
    use crate::proto::{
        ActivityChangedNotify, AdminCommandReq, AdminCommandRsp, DropHomeNotify, GachaReloadReq,
        GachaReloadRsp, GcgPushNotify, GlobalMailNotify, HomeEnterReq, HomeEnterRsp,
        HomeOwnerFactsReq, HomeOwnerFactsRsp, KickPlayerNotify, MatchResultNotify, MpApplyReq,
        MpApplyResultNotify, MpApplyRsp, MpMatchJoinReq, MpMatchJoinRsp, NewMailNotify,
        OfflineOpNotify, RunCommandReq, RunCommandRsp, ServerAnnounce, SocialPushNotify,
        SuggestCommandReq, SuggestCommandRsp, TunnelOpenReq, TunnelOpenRsp,
    };

    /// `R.game.activity.changed`, fan-out: every game refetches the calendar once.
    pub const ACTIVITY_CHANGED: Topic<ActivityChangedNotify> =
        Topic::new(ServiceKind::Game, "activity.changed");
    /// `R.game.{id}.admin.command`, an op for a player on that game, or for the game itself.
    pub const ADMIN_COMMAND: InstanceRpc<AdminCommandReq, AdminCommandRsp> =
        InstanceRpc::new(ServiceKind::Game, "admin.command");
    /// `R.game.{id}.admin.run`, a raw command line parsed by the game the router picked.
    pub const ADMIN_RUN: InstanceRpc<RunCommandReq, RunCommandRsp> =
        InstanceRpc::new(ServiceKind::Game, "admin.run");
    /// `R.game.{id}.admin.suggest`, completion of a line through the game's names and players.
    pub const ADMIN_SUGGEST: InstanceRpc<SuggestCommandReq, SuggestCommandRsp> =
        InstanceRpc::new(ServiceKind::Game, "admin.suggest");

    /// `R.game.{id}.gacha.reload`, from the game running `gacha reload` to each game of the region.
    pub const GACHA_RELOAD: InstanceRpc<GachaReloadReq, GachaReloadRsp> =
        InstanceRpc::new(ServiceKind::Game, "gacha.reload");
    /// `R.game.{id}.home.drop`, from node when a re-announce gave the home to another game.
    pub const HOME_DROP: InstanceTopic<DropHomeNotify> =
        InstanceTopic::new(ServiceKind::Game, "home.drop");
    /// `R.game.mail.global`, fan-out: every game refetches its players' mailboxes.
    pub const MAIL_GLOBAL: Topic<GlobalMailNotify> = Topic::new(ServiceKind::Game, "mail.global");
    /// `R.game.{id}.home.enter`, from a visitor's game to the game hosting the home.
    pub const HOME_ENTER: InstanceRpc<HomeEnterReq, HomeEnterRsp> =
        InstanceRpc::new(ServiceKind::Game, "home.enter");
    /// `R.game.{id}.home.owner_facts`, from a visitor's or a home's game to the owner's.
    pub const HOME_OWNER_FACTS: InstanceRpc<HomeOwnerFactsReq, HomeOwnerFactsRsp> =
        InstanceRpc::new(ServiceKind::Game, "home.owner_facts");
    /// `R.game.{id}.match.result`, from multi for a player of a match unit on that game.
    pub const MATCH_RESULT: InstanceTopic<MatchResultNotify> =
        InstanceTopic::new(ServiceKind::Game, "match.result");
    /// `R.game.{id}.mp.apply`, from the applicant's game to the host's.
    pub const MP_APPLY: InstanceRpc<MpApplyReq, MpApplyRsp> =
        InstanceRpc::new(ServiceKind::Game, "mp.apply");
    /// `R.game.{id}.mp.apply_result`, back to the game named by `MpApplyReq.reply_game_id`.
    pub const MP_APPLY_RESULT: InstanceTopic<MpApplyResultNotify> =
        InstanceTopic::new(ServiceKind::Game, "mp.apply_result");
    /// `R.game.{id}.mp.match_join`, from a matched guest's game to its host's.
    pub const MP_MATCH_JOIN: InstanceRpc<MpMatchJoinReq, MpMatchJoinRsp> =
        InstanceRpc::new(ServiceKind::Game, "mp.match_join");
    pub const PLAYER_KICK: InstanceTopic<KickPlayerNotify> =
        InstanceTopic::new(ServiceKind::Game, "player.kick");
    /// `R.game.{id}.push.gcg`, from the multi hosting a duel to a seat's game, in client order.
    pub const PUSH_GCG: InstanceTopic<GcgPushNotify> =
        InstanceTopic::new(ServiceKind::Game, "push.gcg");
    /// `R.game.{id}.push.mail`, from multi once a mailbox online there gained mails.
    pub const PUSH_MAIL: InstanceTopic<NewMailNotify> =
        InstanceTopic::new(ServiceKind::Game, "push.mail");
    /// `R.game.{id}.push.offline_op`, from multi once it queued an op for a player online there.
    pub const PUSH_OFFLINE_OP: InstanceTopic<OfflineOpNotify> =
        InstanceTopic::new(ServiceKind::Game, "push.offline_op");
    /// `R.game.{id}.push.social`, from multi for a player online there.
    pub const PUSH_SOCIAL: InstanceTopic<SocialPushNotify> =
        InstanceTopic::new(ServiceKind::Game, "push.social");
    /// `R.game.server.announce`, fan-out: every game shows it to its own players.
    pub const SERVER_ANNOUNCE: Topic<ServerAnnounce> =
        Topic::new(ServiceKind::Game, "server.announce");
    /// `R.game.{id}.tunnel.open`, asked by a gate before it dials that game.
    pub const TUNNEL_OPEN: InstanceRpc<TunnelOpenReq, TunnelOpenRsp> =
        InstanceRpc::new(ServiceKind::Game, "tunnel.open");
}

pub mod gate {
    use crate::address::identity::ServiceKind;
    use crate::address::typed::InstanceRpc;
    use crate::proto::{
        ProtoClearRemapsReq, ProtoClearRemapsRsp, ProtoLoadSchemaReq, ProtoLoadSchemaRsp,
        ProtoRemapReq, ProtoRemapRsp,
    };

    pub const PROTO_REMAP: InstanceRpc<ProtoRemapReq, ProtoRemapRsp> =
        InstanceRpc::new(ServiceKind::Gate, "proto.remap");
    pub const PROTO_CLEAR_REMAPS: InstanceRpc<ProtoClearRemapsReq, ProtoClearRemapsRsp> =
        InstanceRpc::new(ServiceKind::Gate, "proto.clear_remaps");
    pub const PROTO_LOAD_SCHEMA: InstanceRpc<ProtoLoadSchemaReq, ProtoLoadSchemaRsp> =
        InstanceRpc::new(ServiceKind::Gate, "proto.load_schema");
}

pub mod multi {
    use crate::address::identity::ServiceKind;
    use crate::address::typed::{PartitionRpc, PartitionTopic, Topic};
    use crate::proto::{
        AddBlacklistReq, AddBlacklistRsp, AddMatchUnitReq, AddMatchUnitRsp, AddOfflineOpReq,
        AddOfflineOpRsp, AskFriendReq, AskFriendRsp, ClaimMailsReq, ClaimMailsRsp, ConfirmMatchReq,
        ConfirmMatchRsp, CreateGcgDuelReq, CreateGcgDuelRsp, DealFriendReq, DealFriendRsp,
        DeleteBlueprintReq, DeleteBlueprintRsp, DeleteFriendReq, DeleteFriendRsp, GcgAskDuelReq,
        GcgAskDuelRsp, GcgBackToDuelReq, GcgBackToDuelRsp, GcgGiveUpReq, GcgGiveUpRsp, GcgGmReq,
        GcgGmRsp, GcgInitFinishNotify, GcgOperateNotify, GcgPickCallReq, GcgPickCallRsp,
        GetFriendsReq, GetFriendsRsp, GetGlobalActivityReq, GetGlobalActivityRsp, GetMailsReq,
        GetMailsRsp, GetMpStatusListReq, GetMpStatusListRsp, GetMpStatusReq, GetMpStatusRsp,
        GetPlayerBriefsReq, GetPlayerBriefsRsp, GetShowAvatarsReq, GetShowAvatarsRsp,
        GlobalMailChangedNotify, LookupBlueprintReq, LookupBlueprintRsp, MatchMemberNotify,
        PeekBriefsReq, PeekBriefsRsp, PeekChatsReq, PeekChatsRsp, PeerEditReq, PeerEditRsp,
        PublishBlueprintReq, PublishBlueprintRsp, PullPrivateChatReq, PullPrivateChatRsp,
        PullRecentChatReq, PullRecentChatRsp, ReadPrivateChatNotify, RemoveBlacklistReq,
        RemoveBlacklistRsp, RemoveCalendarEntriesReq, RemoveCalendarEntriesRsp, RemoveMatchUnitReq,
        RemoveMatchUnitRsp, RemoveMpStatusNotify, RevokeGlobalMailReq, RevokeGlobalMailRsp,
        SendGlobalMailReq, SendGlobalMailRsp, SendMailReq, SendMailRsp, SendPrivateChatReq,
        SendPrivateChatRsp, SetCalendarEntriesReq, SetCalendarEntriesRsp, SetFriendRemarkReq,
        SetFriendRemarkRsp, SyncMatchUnitReq, SyncMatchUnitRsp, UpdateBlueprintReq,
        UpdateBlueprintRsp, UpdateMailsReq, UpdateMailsRsp, UpdateMpStatusNotify,
        UpdatePlayerBriefNotify,
    };

    const MULTI: ServiceKind = ServiceKind::Multi;

    /// Player-keyed: the partition is `PartitionMap::of_uid` of the mailbox owner.
    pub const MAIL_LIST: PartitionRpc<GetMailsReq, GetMailsRsp> =
        PartitionRpc::new(MULTI, "mail.list");
    pub const MAIL_SEND: PartitionRpc<SendMailReq, SendMailRsp> =
        PartitionRpc::new(MULTI, "mail.send");
    pub const MAIL_UPDATE: PartitionRpc<UpdateMailsReq, UpdateMailsRsp> =
        PartitionRpc::new(MULTI, "mail.update");
    pub const MAIL_CLAIM: PartitionRpc<ClaimMailsReq, ClaimMailsRsp> =
        PartitionRpc::new(MULTI, "mail.claim");
    /// Served by partition 0 only.
    pub const MAIL_GLOBAL_SEND: PartitionRpc<SendGlobalMailReq, SendGlobalMailRsp> =
        PartitionRpc::new(MULTI, "mail.global.send");
    /// Served by partition 0 only.
    pub const MAIL_GLOBAL_REVOKE: PartitionRpc<RevokeGlobalMailReq, RevokeGlobalMailRsp> =
        PartitionRpc::new(MULTI, "mail.global.revoke");
    /// Fan-out to every mail partition, which reloads the global mail list.
    pub const MAIL_GLOBAL_CHANGED: Topic<GlobalMailChangedNotify> =
        Topic::new(MULTI, "mail.global.changed");

    /// One-record edits and reads: the partition of the record's owner.
    pub const SOCIAL_FRIEND_LIST: PartitionRpc<GetFriendsReq, GetFriendsRsp> =
        PartitionRpc::new(MULTI, "social.friend.list");
    pub const SOCIAL_FRIEND_REMARK: PartitionRpc<SetFriendRemarkReq, SetFriendRemarkRsp> =
        PartitionRpc::new(MULTI, "social.friend.remark");
    pub const SOCIAL_BLOCK_REMOVE: PartitionRpc<RemoveBlacklistReq, RemoveBlacklistRsp> =
        PartitionRpc::new(MULTI, "social.block.remove");
    /// Pair operations: the partition of the pair's lower uid.
    pub const SOCIAL_FRIEND_ASK: PartitionRpc<AskFriendReq, AskFriendRsp> =
        PartitionRpc::new(MULTI, "social.friend.ask");
    pub const SOCIAL_FRIEND_DEAL: PartitionRpc<DealFriendReq, DealFriendRsp> =
        PartitionRpc::new(MULTI, "social.friend.deal");
    pub const SOCIAL_FRIEND_DELETE: PartitionRpc<DeleteFriendReq, DeleteFriendRsp> =
        PartitionRpc::new(MULTI, "social.friend.delete");
    pub const SOCIAL_BLOCK_ADD: PartitionRpc<AddBlacklistReq, AddBlacklistRsp> =
        PartitionRpc::new(MULTI, "social.block.add");
    /// Multi to multi: the higher uid's half of a pair operation, on that uid's partition.
    pub const SOCIAL_PEER_APPLY: PartitionRpc<PeerEditReq, PeerEditRsp> =
        PartitionRpc::new(MULTI, "social.peer.apply");
    /// The viewer's partition.
    pub const SOCIAL_BRIEF_GET: PartitionRpc<GetPlayerBriefsReq, GetPlayerBriefsRsp> =
        PartitionRpc::new(MULTI, "social.brief.get");
    /// Multi to multi, and the game judging a visit to an offline owner's home: stored briefs.
    pub const SOCIAL_BRIEF_PEEK: PartitionRpc<PeekBriefsReq, PeekBriefsRsp> =
        PartitionRpc::new(MULTI, "social.brief.peek");
    /// The shown player's partition.
    pub const SOCIAL_BRIEF_AVATARS: PartitionRpc<GetShowAvatarsReq, GetShowAvatarsRsp> =
        PartitionRpc::new(MULTI, "social.brief.avatars");
    /// Queue group of the owner's partition.
    pub const SOCIAL_BRIEF_UPDATE: PartitionTopic<UpdatePlayerBriefNotify> =
        PartitionTopic::new(MULTI, "social.brief.update");
    /// Chat: the partition of the pair's lower uid, except `chat.recent` (the caller's).
    pub const SOCIAL_CHAT_SEND: PartitionRpc<SendPrivateChatReq, SendPrivateChatRsp> =
        PartitionRpc::new(MULTI, "social.chat.send");
    pub const SOCIAL_CHAT_PULL: PartitionRpc<PullPrivateChatReq, PullPrivateChatRsp> =
        PartitionRpc::new(MULTI, "social.chat.pull");
    pub const SOCIAL_CHAT_RECENT: PartitionRpc<PullRecentChatReq, PullRecentChatRsp> =
        PartitionRpc::new(MULTI, "social.chat.recent");
    /// Multi to multi: the last line and unread count of conversations the partition owns.
    pub const SOCIAL_CHAT_PEEK: PartitionRpc<PeekChatsReq, PeekChatsRsp> =
        PartitionRpc::new(MULTI, "social.chat.peek");
    pub const SOCIAL_CHAT_READ: PartitionTopic<ReadPrivateChatNotify> =
        PartitionTopic::new(MULTI, "social.chat.read");
    /// Player-keyed, by the uid the op is queued for.
    pub const OFFLINE_OP_ADD: PartitionRpc<AddOfflineOpReq, AddOfflineOpRsp> =
        PartitionRpc::new(MULTI, "offline_op.add");
    /// Served by partition 0 only.
    pub const ACTIVITY_GLOBAL_GET: PartitionRpc<GetGlobalActivityReq, GetGlobalActivityRsp> =
        PartitionRpc::new(MULTI, "activity.global.get");
    /// Served by partition 0 only.
    ///
    /// Multi sets each entry's origin to operator.
    pub const ACTIVITY_CALENDAR_SET: PartitionRpc<SetCalendarEntriesReq, SetCalendarEntriesRsp> =
        PartitionRpc::new(MULTI, "activity.calendar.set");
    /// Served by partition 0 only.
    pub const ACTIVITY_CALENDAR_REMOVE: PartitionRpc<
        RemoveCalendarEntriesReq,
        RemoveCalendarEntriesRsp,
    > = PartitionRpc::new(MULTI, "activity.calendar.remove");
    /// Served by partition 0 only.
    pub const BLUEPRINT_PUBLISH: PartitionRpc<PublishBlueprintReq, PublishBlueprintRsp> =
        PartitionRpc::new(MULTI, "blueprint.publish");
    /// Served by partition 0 only.
    pub const BLUEPRINT_LOOKUP: PartitionRpc<LookupBlueprintReq, LookupBlueprintRsp> =
        PartitionRpc::new(MULTI, "blueprint.lookup");
    /// Served by partition 0 only.
    pub const BLUEPRINT_DELETE: PartitionRpc<DeleteBlueprintReq, DeleteBlueprintRsp> =
        PartitionRpc::new(MULTI, "blueprint.delete");
    /// Served by partition 0 only.
    pub const BLUEPRINT_UPDATE: PartitionRpc<UpdateBlueprintReq, UpdateBlueprintRsp> =
        PartitionRpc::new(MULTI, "blueprint.update");
    /// Partition 0 only, like every `mp` and `match` subject.
    pub const MP_STATUS_UPDATE: PartitionTopic<UpdateMpStatusNotify> =
        PartitionTopic::new(MULTI, "mp.status.update");
    pub const MP_STATUS_REMOVE: PartitionTopic<RemoveMpStatusNotify> =
        PartitionTopic::new(MULTI, "mp.status.remove");
    pub const MP_STATUS_LIST: PartitionRpc<GetMpStatusListReq, GetMpStatusListRsp> =
        PartitionRpc::new(MULTI, "mp.status.list");
    pub const MP_STATUS_GET: PartitionRpc<GetMpStatusReq, GetMpStatusRsp> =
        PartitionRpc::new(MULTI, "mp.status.get");
    pub const MATCH_UNIT_ADD: PartitionRpc<AddMatchUnitReq, AddMatchUnitRsp> =
        PartitionRpc::new(MULTI, "match.unit.add");
    pub const MATCH_UNIT_REMOVE: PartitionRpc<RemoveMatchUnitReq, RemoveMatchUnitRsp> =
        PartitionRpc::new(MULTI, "match.unit.remove");
    pub const MATCH_UNIT_CONFIRM: PartitionRpc<ConfirmMatchReq, ConfirmMatchRsp> =
        PartitionRpc::new(MULTI, "match.unit.confirm");
    pub const MATCH_UNIT_MEMBER: PartitionTopic<MatchMemberNotify> =
        PartitionTopic::new(MULTI, "match.unit.member");
    pub const MATCH_UNIT_SYNC: PartitionRpc<SyncMatchUnitReq, SyncMatchUnitRsp> =
        PartitionRpc::new(MULTI, "match.unit.sync");
    /// To the first player's partition, which allocates a duel id it owns.
    pub const GCG_DUEL_CREATE: PartitionRpc<CreateGcgDuelReq, CreateGcgDuelRsp> =
        PartitionRpc::new(MULTI, "gcg.duel.create");
    /// Duel-keyed, like every other `gcg` subject: the partition is `of_key(duel_id)`.
    pub const GCG_DUEL_INIT: PartitionTopic<GcgInitFinishNotify> =
        PartitionTopic::new(MULTI, "gcg.duel.init");
    /// A topic, so it keeps its place among the room's pushes.
    ///
    /// A reply would race them.
    pub const GCG_DUEL_OPERATE: PartitionTopic<GcgOperateNotify> =
        PartitionTopic::new(MULTI, "gcg.duel.operate");
    pub const GCG_DUEL_ASK: PartitionRpc<GcgAskDuelReq, GcgAskDuelRsp> =
        PartitionRpc::new(MULTI, "gcg.duel.ask");
    pub const GCG_DUEL_BACK: PartitionRpc<GcgBackToDuelReq, GcgBackToDuelRsp> =
        PartitionRpc::new(MULTI, "gcg.duel.back");
    pub const GCG_DUEL_GIVE_UP: PartitionRpc<GcgGiveUpReq, GcgGiveUpRsp> =
        PartitionRpc::new(MULTI, "gcg.duel.give_up");
    /// The console's HP or dice change inside the duel.
    ///
    /// Refused with the operation retcodes.
    pub const GCG_DUEL_GM: PartitionRpc<GcgGmReq, GcgGmRsp> =
        PartitionRpc::new(MULTI, "gcg.duel.gm");
    /// Draft-keyed: a two-player pick draft's id comes from the duel ids of its partition.
    pub const GCG_PICK_CALL: PartitionRpc<GcgPickCallReq, GcgPickCallRsp> =
        PartitionRpc::new(MULTI, "gcg.pick.call");
}

pub mod node {
    use crate::address::identity::ServiceKind;
    use crate::address::typed::{InstanceRpc, PartitionRpc, Rpc, Topic};
    use crate::proto::{
        ClaimHomeReq, ClaimHomeRsp, CommandServersReq, CommandServersRsp, HoldLoginsReq,
        HoldLoginsRsp, KickPlayerReq, KickPlayerRsp, ListCommandsReq, ListCommandsRsp,
        ListOnlineReq, ListOnlineRsp, ListServersReq, ListServersRsp, LocateHomeReq, LocateHomeRsp,
        LocatePlayersReq, LocatePlayersRsp, LoginAbortNotify, LoginBeginReq, LoginBeginRsp,
        LoginCommitReq, LoginCommitRsp, NicknameChangedNotify, NodeReannounceNotify, NodeRelayReq,
        NodeRelayRsp, NodeResyncNotify, NodeStartedNotify, OnlineCountReq, OnlineCountRsp,
        PlayerStatusNotify, ReannounceReq, ReannounceRsp, RegisterServerReq, RegisterServerRsp,
        ReleaseHomeNotify, SdkBackNotify, ServerChangedNotify, ServerHeartbeatReq,
        ServerHeartbeatRsp, ServerUnreachableNotify, UnregisterServerNotify,
    };

    const NODE: ServiceKind = ServiceKind::Node;

    /// Node's default `server_ttl_ms`.
    ///
    /// Dispatch's gate list expiry ignores a `[node]` override.
    pub const DEFAULT_SERVER_TTL_MS: u64 = 15_000;

    pub const SERVER_REGISTER: Rpc<RegisterServerReq, RegisterServerRsp> =
        Rpc::new(NODE, "server.register");
    pub const SERVER_HEARTBEAT: Rpc<ServerHeartbeatReq, ServerHeartbeatRsp> =
        Rpc::new(NODE, "server.heartbeat");
    pub const SERVER_UNREGISTER: Topic<UnregisterServerNotify> =
        Topic::new(NODE, "server.unregister");
    pub const SERVER_LIST: Rpc<ListServersReq, ListServersRsp> = Rpc::new(NODE, "server.list");
    pub const SERVER_UNREACHABLE: Topic<ServerUnreachableNotify> =
        Topic::new(NODE, "server.unreachable");
    /// Fanned out to every subscriber.
    pub const SERVER_CHANGED: Topic<ServerChangedNotify> = Topic::new(NODE, "server.changed");
    /// Fanned out to every subscriber.
    pub const STARTED: Topic<NodeStartedNotify> = Topic::new(NODE, "started");
    /// Fanned out when node reads its state back, so games resend what it may have missed.
    pub const RESYNC: Topic<NodeResyncNotify> = Topic::new(NODE, "resync");
    /// Fanned out when an sdk registers while none was live, as after a cut link.
    pub const SDK_BACK: Topic<SdkBackNotify> = Topic::new(NODE, "sdk.back");
    /// Fanned out when node opens partitions empty, so games re-announce the uids in them.
    pub const REANNOUNCE_ASK: Topic<NodeReannounceNotify> = Topic::new(NODE, "reannounce.ask");
    pub const LOGIN_BEGIN: Rpc<LoginBeginReq, LoginBeginRsp> = Rpc::new(NODE, "login.begin");
    pub const LOGIN_COMMIT: Rpc<LoginCommitReq, LoginCommitRsp> = Rpc::new(NODE, "login.commit");
    pub const LOGIN_ABORT: Topic<LoginAbortNotify> = Topic::new(NODE, "login.abort");
    pub const PLAYER_STATUS: Topic<PlayerStatusNotify> = Topic::new(NODE, "player.status");
    pub const PLAYER_REANNOUNCE: Rpc<ReannounceReq, ReannounceRsp> =
        Rpc::new(NODE, "player.reannounce");
    pub const PLAYER_LOCATE: Rpc<LocatePlayersReq, LocatePlayersRsp> =
        Rpc::new(NODE, "player.locate");
    pub const PLAYER_KICK: Rpc<KickPlayerReq, KickPlayerRsp> = Rpc::new(NODE, "player.kick");
    pub const PLAYER_COUNT: Rpc<OnlineCountReq, OnlineCountRsp> = Rpc::new(NODE, "player.count");
    pub const PLAYER_HOLD: Rpc<HoldLoginsReq, HoldLoginsRsp> = Rpc::new(NODE, "player.hold");
    pub const PLAYER_NICKNAME: Topic<NicknameChangedNotify> = Topic::new(NODE, "player.nickname");
    pub const PLAYER_ONLINE: Rpc<ListOnlineReq, ListOnlineRsp> = Rpc::new(NODE, "player.online");
    pub const HOME_CLAIM: Rpc<ClaimHomeReq, ClaimHomeRsp> = Rpc::new(NODE, "home.claim");
    pub const HOME_RELEASE: Topic<ReleaseHomeNotify> = Topic::new(NODE, "home.release");
    pub const HOME_LOCATE: Rpc<LocateHomeReq, LocateHomeRsp> = Rpc::new(NODE, "home.locate");
    pub const COMMANDS_LIST: Rpc<ListCommandsReq, ListCommandsRsp> =
        Rpc::new(NODE, "commands.list");
    pub const COMMAND_SERVERS: Rpc<CommandServersReq, CommandServersRsp> =
        Rpc::new(NODE, "command.servers");
    /// Served by the node owning the partition, and sent by nodes alone.
    pub const RELAY: PartitionRpc<NodeRelayReq, NodeRelayRsp> = PartitionRpc::new(NODE, "relay");
    /// Answered by one node for each asked partition it serves, and sent by nodes alone.
    pub const GATHER: InstanceRpc<NodeRelayReq, NodeRelayRsp> = InstanceRpc::new(NODE, "gather");
}

pub mod sdk {
    use crate::address::identity::ServiceKind;
    use crate::address::typed::{Rpc, Topic};
    use crate::proto::{
        AccountChangedNotify, AccountIdReq, AccountRsp, AppendAuditReq, AppendAuditRsp,
        BanAccountReq, CreateAccountReq, CreateAccountRsp, CreateApiKeyReq, CreateApiKeyRsp,
        GetAccountReq, GetAccountRsp, GetAccountsReq, GetAccountsRsp, IssueAuthkeyReq,
        IssueAuthkeyRsp, ListApiKeysReq, ListApiKeysRsp, ListAuditReq, ListAuditRsp,
        ListSettingsReq, ListSettingsRsp, PluginKvChanged, PluginKvReq, PluginKvRsp, PutSettingReq,
        PutSettingRsp, ReplacePermissionsReq, ReplacePermissionsRsp, RevokeApiKeyReq,
        RevokeApiKeyRsp, SetPermissionsReq, SetPermissionsRsp, SettingChangedNotify,
        VerifyAuthkeyReq, VerifyAuthkeyRsp, VerifyTokenReq, VerifyTokenRsp,
    };

    const SDK: ServiceKind = ServiceKind::Sdk;

    pub const TOKEN_VERIFY: Rpc<VerifyTokenReq, VerifyTokenRsp> = Rpc::new(SDK, "token.verify");
    pub const ACCOUNT_GET: Rpc<GetAccountReq, GetAccountRsp> = Rpc::new(SDK, "account.get");
    pub const ACCOUNT_GET_MANY: Rpc<GetAccountsReq, GetAccountsRsp> =
        Rpc::new(SDK, "account.get_many");
    /// Ids one `account.get_many` may carry; sdk refuses a longer list as a bad request.
    pub const ACCOUNT_GET_MANY_MAX: usize = 100;
    pub const ACCOUNT_CREATE: Rpc<CreateAccountReq, CreateAccountRsp> =
        Rpc::new(SDK, "account.create");
    pub const ACCOUNT_SET_PERMISSIONS: Rpc<SetPermissionsReq, SetPermissionsRsp> =
        Rpc::new(SDK, "account.set_permissions");
    pub const ACCOUNT_REPLACE_PERMISSIONS: Rpc<ReplacePermissionsReq, ReplacePermissionsRsp> =
        Rpc::new(SDK, "account.replace_permissions");
    pub const ACCOUNT_BAN: Rpc<BanAccountReq, AccountRsp> = Rpc::new(SDK, "account.ban");
    pub const ACCOUNT_UNBAN: Rpc<AccountIdReq, AccountRsp> = Rpc::new(SDK, "account.unban");
    pub const ACCOUNT_DELETE: Rpc<AccountIdReq, AccountRsp> = Rpc::new(SDK, "account.delete");
    pub const ACCOUNT_REACTIVATE: Rpc<AccountIdReq, AccountRsp> =
        Rpc::new(SDK, "account.reactivate");
    /// Fan-out: every gate and game subscribes.
    pub const ACCOUNT_CHANGED: Topic<AccountChangedNotify> = Topic::new(SDK, "account.changed");
    pub const AUTHKEY_ISSUE: Rpc<IssueAuthkeyReq, IssueAuthkeyRsp> = Rpc::new(SDK, "authkey.issue");
    pub const AUTHKEY_VERIFY: Rpc<VerifyAuthkeyReq, VerifyAuthkeyRsp> =
        Rpc::new(SDK, "authkey.verify");
    pub const SETTING_LIST: Rpc<ListSettingsReq, ListSettingsRsp> = Rpc::new(SDK, "setting.list");
    pub const SETTING_PUT: Rpc<PutSettingReq, PutSettingRsp> = Rpc::new(SDK, "setting.put");
    /// Fanned out to every subscriber.
    pub const SETTING_CHANGED: Topic<SettingChangedNotify> = Topic::new(SDK, "setting.changed");
    pub const AUDIT_APPEND: Rpc<AppendAuditReq, AppendAuditRsp> = Rpc::new(SDK, "audit.append");
    pub const AUDIT_LIST: Rpc<ListAuditReq, ListAuditRsp> = Rpc::new(SDK, "audit.list");
    pub const API_KEY_CREATE: Rpc<CreateApiKeyReq, CreateApiKeyRsp> =
        Rpc::new(SDK, "api_key.create");
    pub const API_KEY_LIST: Rpc<ListApiKeysReq, ListApiKeysRsp> = Rpc::new(SDK, "api_key.list");
    pub const API_KEY_REVOKE: Rpc<RevokeApiKeyReq, RevokeApiKeyRsp> =
        Rpc::new(SDK, "api_key.revoke");
    pub const PLUGIN_KV: Rpc<PluginKvReq, PluginKvRsp> = Rpc::new(SDK, "plugin.kv.call");
    /// Fan-out to the sdk and dispatch plugin hosts with a plugin that holds `storage.kv`.
    pub const PLUGIN_KV_CHANGED: Topic<PluginKvChanged> = Topic::new(SDK, "plugin.kv");

    /// What a region in its own NATS account may call; sdk refuses it everything else.
    pub const REGION_RPCS: [&str; 8] = [
        TOKEN_VERIFY.operation(),
        ACCOUNT_GET.operation(),
        ACCOUNT_GET_MANY.operation(),
        AUTHKEY_ISSUE.operation(),
        SETTING_LIST.operation(),
        SETTING_PUT.operation(),
        AUDIT_APPEND.operation(),
        AUDIT_LIST.operation(),
    ];
    /// What sdk serves a region in its own NATS account once an operator's login token signed it.
    pub const SIGNED_RPCS: [&str; 11] = [
        ACCOUNT_CREATE.operation(),
        ACCOUNT_SET_PERMISSIONS.operation(),
        ACCOUNT_REPLACE_PERMISSIONS.operation(),
        ACCOUNT_BAN.operation(),
        ACCOUNT_UNBAN.operation(),
        ACCOUNT_DELETE.operation(),
        ACCOUNT_REACTIVATE.operation(),
        API_KEY_CREATE.operation(),
        API_KEY_LIST.operation(),
        API_KEY_REVOKE.operation(),
        SETTING_PUT.operation(),
    ];
    /// The fan-outs a region in its own NATS account receives.
    pub const REGION_TOPICS: [&str; 2] = [ACCOUNT_CHANGED.operation(), SETTING_CHANGED.operation()];
}

pub mod server {
    use open_shen_common::proto::{PingReq, PingRsp};

    use crate::address::typed::KindRpc;

    /// `R.<kind>.{id}.server.ping`, answered by every regional server.
    pub const PING: KindRpc<PingReq, PingRsp> = KindRpc::new("server.ping");
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::address::identity::{Region, Scope, ServerId, ServiceKind};
    use crate::address::subject::Subject;

    fn catalogue_subjects() -> Vec<Subject> {
        let dev = Scope::Region(Region::new("dev").unwrap());
        let id = ServerId::new(1).unwrap();
        let regional = ServiceKind::ALL
            .into_iter()
            .filter(|kind| !kind.is_global());
        let mut subjects: Vec<Subject> = regional
            .map(|kind| server::PING.to(&dev, kind, id).unwrap().subject)
            .collect();
        subjects.push(game::ACTIVITY_CHANGED.to(&dev).unwrap().subject);
        subjects.push(game::ADMIN_COMMAND.to(&dev, id).unwrap().subject);
        subjects.push(game::ADMIN_RUN.to(&dev, id).unwrap().subject);
        subjects.push(game::ADMIN_SUGGEST.to(&dev, id).unwrap().subject);
        subjects.push(game::GACHA_RELOAD.to(&dev, id).unwrap().subject);
        subjects.push(game::HOME_DROP.to(&dev, id).unwrap().subject);
        subjects.push(game::MAIL_GLOBAL.to(&dev).unwrap().subject);
        subjects.push(game::HOME_ENTER.to(&dev, id).unwrap().subject);
        subjects.push(game::HOME_OWNER_FACTS.to(&dev, id).unwrap().subject);
        subjects.push(game::MATCH_RESULT.to(&dev, id).unwrap().subject);
        subjects.push(game::MP_APPLY.to(&dev, id).unwrap().subject);
        subjects.push(game::MP_APPLY_RESULT.to(&dev, id).unwrap().subject);
        subjects.push(game::MP_MATCH_JOIN.to(&dev, id).unwrap().subject);
        subjects.push(game::PLAYER_KICK.to(&dev, id).unwrap().subject);
        subjects.push(game::PUSH_GCG.to(&dev, id).unwrap().subject);
        subjects.push(game::PUSH_MAIL.to(&dev, id).unwrap().subject);
        subjects.push(game::PUSH_OFFLINE_OP.to(&dev, id).unwrap().subject);
        subjects.push(game::PUSH_SOCIAL.to(&dev, id).unwrap().subject);
        subjects.push(game::SERVER_ANNOUNCE.to(&dev).unwrap().subject);
        subjects.push(game::TUNNEL_OPEN.to(&dev, id).unwrap().subject);
        subjects.extend(gate_subjects(&dev, id));
        subjects.extend(multi_subjects(&dev));
        subjects.extend(node_subjects(&dev));
        subjects.extend(sdk_subjects());

        subjects
    }

    fn gate_subjects(dev: &Scope, id: ServerId) -> Vec<Subject> {
        vec![
            gate::PROTO_REMAP.to(dev, id).unwrap().subject,
            gate::PROTO_CLEAR_REMAPS.to(dev, id).unwrap().subject,
            gate::PROTO_LOAD_SCHEMA.to(dev, id).unwrap().subject,
        ]
    }

    fn multi_subjects(dev: &Scope) -> Vec<Subject> {
        use multi::*;
        vec![
            MAIL_LIST.to(dev, 1).unwrap().subject,
            MAIL_SEND.to(dev, 1).unwrap().subject,
            MAIL_UPDATE.to(dev, 1).unwrap().subject,
            MAIL_CLAIM.to(dev, 1).unwrap().subject,
            MAIL_GLOBAL_SEND.to(dev, 0).unwrap().subject,
            MAIL_GLOBAL_REVOKE.to(dev, 0).unwrap().subject,
            MAIL_GLOBAL_CHANGED.to(dev).unwrap().subject,
            SOCIAL_FRIEND_LIST.to(dev, 1).unwrap().subject,
            SOCIAL_FRIEND_REMARK.to(dev, 1).unwrap().subject,
            SOCIAL_BLOCK_REMOVE.to(dev, 1).unwrap().subject,
            SOCIAL_FRIEND_ASK.to(dev, 1).unwrap().subject,
            SOCIAL_FRIEND_DEAL.to(dev, 1).unwrap().subject,
            SOCIAL_FRIEND_DELETE.to(dev, 1).unwrap().subject,
            SOCIAL_BLOCK_ADD.to(dev, 1).unwrap().subject,
            SOCIAL_PEER_APPLY.to(dev, 1).unwrap().subject,
            SOCIAL_BRIEF_GET.to(dev, 1).unwrap().subject,
            SOCIAL_BRIEF_PEEK.to(dev, 1).unwrap().subject,
            SOCIAL_BRIEF_AVATARS.to(dev, 1).unwrap().subject,
            SOCIAL_BRIEF_UPDATE.to(dev, 1).unwrap().subject,
            SOCIAL_CHAT_SEND.to(dev, 1).unwrap().subject,
            SOCIAL_CHAT_PULL.to(dev, 1).unwrap().subject,
            SOCIAL_CHAT_RECENT.to(dev, 1).unwrap().subject,
            SOCIAL_CHAT_PEEK.to(dev, 1).unwrap().subject,
            SOCIAL_CHAT_READ.to(dev, 1).unwrap().subject,
            OFFLINE_OP_ADD.to(dev, 1).unwrap().subject,
            ACTIVITY_GLOBAL_GET.to(dev, 0).unwrap().subject,
            ACTIVITY_CALENDAR_SET.to(dev, 0).unwrap().subject,
            ACTIVITY_CALENDAR_REMOVE.to(dev, 0).unwrap().subject,
            BLUEPRINT_PUBLISH.to(dev, 0).unwrap().subject,
            BLUEPRINT_LOOKUP.to(dev, 0).unwrap().subject,
            BLUEPRINT_DELETE.to(dev, 0).unwrap().subject,
            BLUEPRINT_UPDATE.to(dev, 0).unwrap().subject,
            MP_STATUS_UPDATE.to(dev, 0).unwrap().subject,
            MP_STATUS_REMOVE.to(dev, 0).unwrap().subject,
            MP_STATUS_LIST.to(dev, 0).unwrap().subject,
            MP_STATUS_GET.to(dev, 0).unwrap().subject,
            MATCH_UNIT_ADD.to(dev, 0).unwrap().subject,
            MATCH_UNIT_REMOVE.to(dev, 0).unwrap().subject,
            MATCH_UNIT_CONFIRM.to(dev, 0).unwrap().subject,
            MATCH_UNIT_MEMBER.to(dev, 0).unwrap().subject,
            MATCH_UNIT_SYNC.to(dev, 0).unwrap().subject,
            GCG_DUEL_CREATE.to(dev, 1).unwrap().subject,
            GCG_DUEL_INIT.to(dev, 1).unwrap().subject,
            GCG_DUEL_OPERATE.to(dev, 1).unwrap().subject,
            GCG_DUEL_ASK.to(dev, 1).unwrap().subject,
            GCG_DUEL_BACK.to(dev, 1).unwrap().subject,
            GCG_DUEL_GIVE_UP.to(dev, 1).unwrap().subject,
            GCG_DUEL_GM.to(dev, 1).unwrap().subject,
            GCG_PICK_CALL.to(dev, 1).unwrap().subject,
        ]
    }

    fn node_subjects(dev: &Scope) -> Vec<Subject> {
        use node::*;
        vec![
            SERVER_REGISTER.to(dev).unwrap().subject,
            SERVER_HEARTBEAT.to(dev).unwrap().subject,
            SERVER_UNREGISTER.to(dev).unwrap().subject,
            SERVER_LIST.to(dev).unwrap().subject,
            SERVER_UNREACHABLE.to(dev).unwrap().subject,
            SERVER_CHANGED.to(dev).unwrap().subject,
            STARTED.to(dev).unwrap().subject,
            SDK_BACK.to(dev).unwrap().subject,
            LOGIN_BEGIN.to(dev).unwrap().subject,
            LOGIN_COMMIT.to(dev).unwrap().subject,
            LOGIN_ABORT.to(dev).unwrap().subject,
            PLAYER_STATUS.to(dev).unwrap().subject,
            PLAYER_REANNOUNCE.to(dev).unwrap().subject,
            PLAYER_LOCATE.to(dev).unwrap().subject,
            PLAYER_KICK.to(dev).unwrap().subject,
            PLAYER_COUNT.to(dev).unwrap().subject,
            PLAYER_HOLD.to(dev).unwrap().subject,
            PLAYER_NICKNAME.to(dev).unwrap().subject,
            PLAYER_ONLINE.to(dev).unwrap().subject,
            HOME_CLAIM.to(dev).unwrap().subject,
            HOME_RELEASE.to(dev).unwrap().subject,
            HOME_LOCATE.to(dev).unwrap().subject,
            COMMANDS_LIST.to(dev).unwrap().subject,
            COMMAND_SERVERS.to(dev).unwrap().subject,
        ]
    }

    fn dbgate_subjects() -> Vec<Subject> {
        let dev = Scope::Region(Region::new("dev").unwrap());
        vec![
            dbgate::PLAYER_UID.to(&dev).unwrap().subject,
            dbgate::PLAYER_LOAD.to(&dev).unwrap().subject,
            dbgate::PLAYER_SAVE.to(&dev).unwrap().subject,
            dbgate::PLAYER_FIND.to(&dev).unwrap().subject,
            dbgate::PLAYER_EXISTS.to(&dev).unwrap().subject,
            dbgate::PLAYER_IMPORT_BEGIN.to(&dev).unwrap().subject,
            dbgate::PLAYER_IMPORT_BLOCKS.to(&dev).unwrap().subject,
            dbgate::PLAYER_IMPORT_COMMIT.to(&dev).unwrap().subject,
            dbgate::PLAYER_BAN.to(&dev).unwrap().subject,
            dbgate::PLAYER_UNBAN.to(&dev).unwrap().subject,
            dbgate::PLAYER_DELETE.to(&dev).unwrap().subject,
            dbgate::PLAYER_REACTIVATE.to(&dev).unwrap().subject,
            dbgate::BLOCK_LOAD.to(&dev).unwrap().subject,
            dbgate::BLOCK_SAVE.to(&dev).unwrap().subject,
            dbgate::HOME_LOAD.to(&dev).unwrap().subject,
            dbgate::HOME_SAVE.to(&dev).unwrap().subject,
            dbgate::OFFLINE_OP_APPEND.to(&dev).unwrap().subject,
            dbgate::OFFLINE_OP_LIST.to(&dev).unwrap().subject,
            dbgate::OFFLINE_OP_TRIM.to(&dev).unwrap().subject,
            dbgate::OFFLINE_OP_PARK.to(&dev).unwrap().subject,
            dbgate::OFFLINE_OP_DEAD_LIST.to(&dev).unwrap().subject,
            dbgate::OFFLINE_OP_DEAD_DELETE.to(&dev).unwrap().subject,
            dbgate::GACHA_APPEND.to(&dev).unwrap().subject,
            dbgate::GACHA_LIST.to(&dev).unwrap().subject,
            dbgate::MULTI_LOAD.to(&dev).unwrap().subject,
            dbgate::MULTI_SAVE.to(&dev).unwrap().subject,
            dbgate::MULTI_CREATE.to(&dev).unwrap().subject,
            dbgate::MULTI_DELETE.to(&dev).unwrap().subject,
            dbgate::PLUGIN_KV.to(&dev).unwrap().subject,
            dbgate::PLUGIN_KV_CHANGED.to(&dev).unwrap().subject,
        ]
    }

    fn sdk_subjects() -> Vec<Subject> {
        use sdk::*;
        let dev = Scope::Region(Region::new("dev").unwrap());

        vec![
            TOKEN_VERIFY.to(&dev).unwrap().subject,
            ACCOUNT_GET.to(&dev).unwrap().subject,
            ACCOUNT_GET_MANY.to(&dev).unwrap().subject,
            ACCOUNT_CREATE.to(&dev).unwrap().subject,
            ACCOUNT_SET_PERMISSIONS.to(&dev).unwrap().subject,
            ACCOUNT_REPLACE_PERMISSIONS.to(&dev).unwrap().subject,
            ACCOUNT_BAN.to(&dev).unwrap().subject,
            ACCOUNT_UNBAN.to(&dev).unwrap().subject,
            ACCOUNT_DELETE.to(&dev).unwrap().subject,
            ACCOUNT_REACTIVATE.to(&dev).unwrap().subject,
            ACCOUNT_CHANGED.to(&dev).unwrap().subject,
            AUTHKEY_ISSUE.to(&dev).unwrap().subject,
            AUTHKEY_VERIFY.to(&dev).unwrap().subject,
            SETTING_LIST.to(&dev).unwrap().subject,
            SETTING_PUT.to(&dev).unwrap().subject,
            SETTING_CHANGED.to(&dev).unwrap().subject,
            AUDIT_APPEND.to(&dev).unwrap().subject,
            AUDIT_LIST.to(&dev).unwrap().subject,
            API_KEY_CREATE.to(&dev).unwrap().subject,
            API_KEY_LIST.to(&dev).unwrap().subject,
            API_KEY_REVOKE.to(&dev).unwrap().subject,
            PLUGIN_KV.to(&dev).unwrap().subject,
            PLUGIN_KV_CHANGED.to(&dev).unwrap().subject,
        ]
    }

    #[test]
    fn every_catalogue_subject_is_valid_and_unique() {
        let subjects = catalogue_subjects();
        let unique: HashSet<_> = subjects.iter().collect();
        assert_eq!(unique.len(), subjects.len());
        for subject in &subjects {
            assert_eq!(&Subject::parse(subject.as_str()).unwrap(), subject);
        }
    }

    #[test]
    fn every_dbgate_subject_is_valid_and_unique_in_the_catalogue() {
        let mut subjects = catalogue_subjects();
        subjects.extend(dbgate_subjects());
        let unique: HashSet<_> = subjects.iter().collect();
        assert_eq!(unique.len(), subjects.len());
        for subject in &subjects {
            assert_eq!(&Subject::parse(subject.as_str()).unwrap(), subject);
        }
    }

    #[test]
    fn gate_subjects_are_addressed_to_one_gate_instance() {
        let dev = Scope::Region(Region::new("dev").unwrap());
        let subjects: Vec<String> = gate_subjects(&dev, ServerId::new(3).unwrap())
            .iter()
            .map(|subject| subject.as_str().to_owned())
            .collect();
        let table = [
            "dev.gate.3.proto.remap",
            "dev.gate.3.proto.clear_remaps",
            "dev.gate.3.proto.load_schema",
        ];
        assert_eq!(subjects, table);
    }

    #[test]
    fn admin_subjects_are_addressed_to_one_game_and_announce_to_all() {
        let dev = Scope::Region(Region::new("dev").unwrap());
        let id = ServerId::new(3).unwrap();
        let subjects = [
            game::ADMIN_COMMAND.to(&dev, id).unwrap().subject,
            game::ADMIN_RUN.to(&dev, id).unwrap().subject,
            game::ADMIN_SUGGEST.to(&dev, id).unwrap().subject,
            game::SERVER_ANNOUNCE.to(&dev).unwrap().subject,
        ];
        let table = [
            "dev.game.3.admin.command",
            "dev.game.3.admin.run",
            "dev.game.3.admin.suggest",
            "dev.game.server.announce",
        ];
        assert_eq!(subjects.map(|subject| subject.as_str().to_owned()), table);
    }

    #[test]
    fn multi_subjects_carry_their_partition_token() {
        let dev = Scope::Region(Region::new("dev").unwrap());
        let subjects: Vec<String> = multi_subjects(&dev)
            .iter()
            .map(|subject| subject.as_str().to_owned())
            .collect();
        let table = [
            "dev.multi.p1.mail.list",
            "dev.multi.p1.mail.send",
            "dev.multi.p1.mail.update",
            "dev.multi.p1.mail.claim",
            "dev.multi.p0.mail.global.send",
            "dev.multi.p0.mail.global.revoke",
            "dev.multi.mail.global.changed",
            "dev.multi.p1.social.friend.list",
            "dev.multi.p1.social.friend.remark",
            "dev.multi.p1.social.block.remove",
            "dev.multi.p1.social.friend.ask",
            "dev.multi.p1.social.friend.deal",
            "dev.multi.p1.social.friend.delete",
            "dev.multi.p1.social.block.add",
            "dev.multi.p1.social.peer.apply",
            "dev.multi.p1.social.brief.get",
            "dev.multi.p1.social.brief.peek",
            "dev.multi.p1.social.brief.avatars",
            "dev.multi.p1.social.brief.update",
            "dev.multi.p1.social.chat.send",
            "dev.multi.p1.social.chat.pull",
            "dev.multi.p1.social.chat.recent",
            "dev.multi.p1.social.chat.peek",
            "dev.multi.p1.social.chat.read",
            "dev.multi.p1.offline_op.add",
            "dev.multi.p0.activity.global.get",
            "dev.multi.p0.activity.calendar.set",
            "dev.multi.p0.activity.calendar.remove",
            "dev.multi.p0.blueprint.publish",
            "dev.multi.p0.blueprint.lookup",
            "dev.multi.p0.blueprint.delete",
            "dev.multi.p0.blueprint.update",
            "dev.multi.p0.mp.status.update",
            "dev.multi.p0.mp.status.remove",
            "dev.multi.p0.mp.status.list",
            "dev.multi.p0.mp.status.get",
            "dev.multi.p0.match.unit.add",
            "dev.multi.p0.match.unit.remove",
            "dev.multi.p0.match.unit.confirm",
            "dev.multi.p0.match.unit.member",
            "dev.multi.p0.match.unit.sync",
            "dev.multi.p1.gcg.duel.create",
            "dev.multi.p1.gcg.duel.init",
            "dev.multi.p1.gcg.duel.operate",
            "dev.multi.p1.gcg.duel.ask",
            "dev.multi.p1.gcg.duel.back",
            "dev.multi.p1.gcg.duel.give_up",
            "dev.multi.p1.gcg.duel.gm",
            "dev.multi.p1.gcg.pick.call",
        ];
        assert_eq!(subjects, table);
    }

    #[test]
    fn sdk_subjects_match_the_catalogue_table_in_the_global_scope() {
        let subjects: Vec<String> = sdk_subjects()
            .iter()
            .map(|subject| subject.as_str().to_owned())
            .collect();
        let table = [
            "global.sdk.token.verify",
            "global.sdk.account.get",
            "global.sdk.account.get_many",
            "global.sdk.account.create",
            "global.sdk.account.set_permissions",
            "global.sdk.account.replace_permissions",
            "global.sdk.account.ban",
            "global.sdk.account.unban",
            "global.sdk.account.delete",
            "global.sdk.account.reactivate",
            "global.sdk.account.changed",
            "global.sdk.authkey.issue",
            "global.sdk.authkey.verify",
            "global.sdk.setting.list",
            "global.sdk.setting.put",
            "global.sdk.setting.changed",
            "global.sdk.audit.append",
            "global.sdk.audit.list",
            "global.sdk.api_key.create",
            "global.sdk.api_key.list",
            "global.sdk.api_key.revoke",
            "global.sdk.plugin.kv.call",
            "global.sdk.plugin.kv",
        ];
        assert_eq!(subjects, table);
    }
}
