/// <reference path="./open-shen-plugin-types.d.ts" />
declare module 'open-shen:plugin/events@0.1.0' {
  export type CommandStatus = import('open-shen:plugin/types@0.1.0').CommandStatus;
  export type ItemCount = import('open-shen:plugin/types@0.1.0').ItemCount;
  export type ServerRef = import('open-shen:plugin/types@0.1.0').ServerRef;
  export type Vec3 = import('open-shen:plugin/types@0.1.0').Vec3;
  /**
   * # Variants
   * 
   * ## `"sync"`
   * 
   * On the world task during settle, with the world readable and writable.
   * ## `"deferred"`
   * 
   * Copied to the service instance; the world moves on.
   */
  export type Mode = "sync" | "deferred";
  /**
   * # Variants
   * 
   * ## `"player-logged-in"`
   * 
   * ## `"player-first-login"`
   * 
   * ## `"player-leaving"`
   * 
   * ## `"player-joined-world"`
   * 
   * ## `"player-left-world"`
   * 
   * ## `"player-level-up"`
   * 
   * ## `"player-prop-changed"`
   * 
   * ## `"player-open-state-changed"`
   * 
   * ## `"player-profile-changed"`
   * 
   * ## `"player-saved"`
   * 
   * ## `"scene-entered"`
   * 
   * ## `"scene-left"`
   * 
   * ## `"scene-enter-done"`
   * 
   * ## `"scene-transfer-finished"`
   * 
   * ## `"entity-spawned"`
   * 
   * ## `"entity-despawned"`
   * 
   * ## `"entity-died"`
   * 
   * ## `"monster-died"`
   * 
   * ## `"gadget-died"`
   * 
   * ## `"avatar-died"`
   * 
   * ## `"entity-damaged"`
   * 
   * ## `"avatar-hp-changed"`
   * 
   * ## `"gadget-state-changed"`
   * 
   * ## `"group-trigger-fired"`
   * 
   * ## `"quest-state-changed"`
   * 
   * ## `"quest-parent-state-changed"`
   * 
   * ## `"item-obtained"`
   * 
   * ## `"item-lost"`
   * 
   * ## `"item-used"`
   * 
   * ## `"avatar-obtained"`
   * 
   * ## `"avatar-level-up"`
   * 
   * ## `"avatar-current-changed"`
   * 
   * ## `"team-changed"`
   * 
   * ## `"dungeon-started"`
   * 
   * ## `"dungeon-left"`
   * 
   * ## `"dungeon-settled"`
   * 
   * ## `"gacha-pulled"`
   * 
   * ## `"mail-claimed"`
   * 
   * ## `"chat-sent"`
   * 
   * ## `"command-executed"`
   * 
   * ## `"world-started"`
   * 
   * ## `"world-stopped"`
   * 
   * ## `"server-stopping"`
   * 
   * ## `"session-opened"`
   * 
   * ## `"session-version-detected"`
   * 
   * ## `"session-logged-in"`
   * 
   * ## `"session-closed"`
   * 
   * ## `"account-registered"`
   * 
   * ## `"node-server-changed"`
   * 
   * ## `"node-player-online"`
   * 
   * ## `"node-player-offline"`
   * 
   * ## `"social-friend-requested"`
   * 
   * ## `"match-matched"`
   */
  export type EventKind = "player-logged-in" | "player-first-login" | "player-leaving" | "player-joined-world" | "player-left-world" | "player-level-up" | "player-prop-changed" | "player-open-state-changed" | "player-profile-changed" | "player-saved" | "scene-entered" | "scene-left" | "scene-enter-done" | "scene-transfer-finished" | "entity-spawned" | "entity-despawned" | "entity-died" | "monster-died" | "gadget-died" | "avatar-died" | "entity-damaged" | "avatar-hp-changed" | "gadget-state-changed" | "group-trigger-fired" | "quest-state-changed" | "quest-parent-state-changed" | "item-obtained" | "item-lost" | "item-used" | "avatar-obtained" | "avatar-level-up" | "avatar-current-changed" | "team-changed" | "dungeon-started" | "dungeon-left" | "dungeon-settled" | "gacha-pulled" | "mail-claimed" | "chat-sent" | "command-executed" | "world-started" | "world-stopped" | "server-stopping" | "session-opened" | "session-version-detected" | "session-logged-in" | "session-closed" | "account-registered" | "node-server-changed" | "node-player-online" | "node-player-offline" | "social-friend-requested" | "match-matched";
  /**
   * # Variants
   * 
   * ## `"scene-enter"`
   * 
   * ## `"gacha-pull"`
   * 
   * ## `"chat-send"`
   * 
   * ## `"command-run"`
   * 
   * ## `"session-token"`
   * 
   * ## `"account-login"`
   * 
   * ## `"account-register"`
   * 
   * ## `"region-list"`
   * 
   * ## `"region-current"`
   * 
   * ## `"mail-send"`
   */
  export type CheckKind = "scene-enter" | "gacha-pull" | "chat-send" | "command-run" | "session-token" | "account-login" | "account-register" | "region-list" | "region-current" | "mail-send";
  export interface PlayerRef {
    uid: number,
  }
  export interface PlayerLogin {
    uid: number,
    /**
     * 0 before the first login.
     */
    lastMs: bigint,
    nowMs: bigint,
  }
  export interface WorldMembership {
    host: number,
    uid: number,
  }
  export interface LevelChange {
    uid: number,
    old: number,
    "new": number,
  }
  export interface PropChange {
    uid: number,
    prop: number,
    old: bigint,
    "new": bigint,
  }
  export interface OpenStateChange {
    uid: number,
    id: number,
    value: number,
  }
  /**
   * # Variants
   * 
   * ## `"nickname"`
   * 
   * ## `"signature"`
   * 
   * ## `"head-image"`
   * 
   * ## `"name-card"`
   * 
   * ## `"birthday"`
   */
  export type ProfileField = "nickname" | "signature" | "head-image" | "name-card" | "birthday";
  export interface ProfileChange {
    uid: number,
    field: ProfileField,
  }
  export interface SceneEntry {
    uid: number,
    sceneId: number,
    ownerUid: number,
    enterType: number,
  }
  export interface SceneRef {
    uid: number,
    sceneId: number,
  }
  export interface Transfer {
    uid: number,
    sceneId: number,
    reason: number,
  }
  export interface SceneEnterRequest {
    uid: number,
    fromScene: number,
    toScene: number,
    pos: Vec3,
    reason: number,
  }
  /**
   * # Variants
   * 
   * ## `"avatar"`
   * 
   * ## `"monster"`
   * 
   * ## `"gadget"`
   * 
   * ## `"npc"`
   * 
   * ## `"other"`
   */
  export type EntityKind = "avatar" | "monster" | "gadget" | "npc" | "other";
  export interface EntityRef {
    entityId: number,
    kind: EntityKind,
    /**
     * The avatar, monster or gadget id; 0 for the rest.
     */
    typeId: number,
    groupId: number,
    configId: number,
  }
  export interface EntityBatch {
    sceneId: number,
    entities: Array<EntityRef>,
  }
  export interface EntityDeath {
    entityId: number,
    sceneId: number,
    /**
     * The player the killer belongs to, through gadget owners.
     */
    killer?: number,
    killerEntity?: number,
  }
  export interface MonsterDeath {
    entityId: number,
    monsterId: number,
    groupId: number,
    configId: number,
    sceneId: number,
    pos: Vec3,
    killer?: number,
    /**
     * The engaged players, else the killer, else the world owner.
     */
    owners: Uint32Array,
  }
  export interface GadgetDeath {
    entityId: number,
    gadgetId: number,
    groupId: number,
    configId: number,
    sceneId: number,
    pos: Vec3,
    killer?: number,
  }
  export interface AvatarDeath {
    uid: number,
    avatarGuid: bigint,
    sceneId: number,
    killerEntity?: number,
    teamWiped: boolean,
  }
  export interface Damage {
    target: number,
    attacker?: number,
    attackerUid?: number,
    amount: number,
    element: number,
    critical: boolean,
  }
  export interface AvatarHp {
    uid: number,
    avatarGuid: bigint,
    curHp: number,
    maxHp: number,
  }
  export interface GadgetStateChange {
    entityId: number,
    gadgetId: number,
    groupId: number,
    configId: number,
    old: number,
    "new": number,
  }
  export interface TriggerFired {
    owner: number,
    uid?: number,
    sceneId: number,
    groupId: number,
    triggerConfigId: number,
    triggerName: string,
  }
  /**
   * # Variants
   * 
   * ## `"unstarted"`
   * 
   * ## `"unfinished"`
   * 
   * ## `"finished"`
   * 
   * ## `"failed"`
   */
  export type QuestState = "unstarted" | "unfinished" | "finished" | "failed";
  export interface QuestChange {
    uid: number,
    questId: number,
    state: QuestState,
  }
  /**
   * # Variants
   * 
   * ## `"running"`
   * 
   * ## `"finished"`
   * 
   * ## `"failed"`
   * 
   * ## `"canceled"`
   */
  export type ParentQuestState = "running" | "finished" | "failed" | "canceled";
  export interface ParentQuestChange {
    uid: number,
    mainId: number,
    state: ParentQuestState,
  }
  export interface ItemsChange {
    uid: number,
    items: Array<ItemCount>,
    reason: number,
  }
  export interface ItemUse {
    uid: number,
    item: number,
    count: number,
  }
  export interface AvatarGain {
    uid: number,
    guid: bigint,
    avatarId: number,
    reason: number,
  }
  export interface AvatarLevelChange {
    uid: number,
    guid: bigint,
    old: number,
    "new": number,
  }
  export interface AvatarSwitch {
    uid: number,
    old: bigint,
    "new": bigint,
  }
  export interface DungeonStart {
    dungeonId: number,
    players: Uint32Array,
  }
  export interface DungeonLeave {
    uid: number,
    dungeonId: number,
    reason: number,
  }
  export interface DungeonSettle {
    dungeonId: number,
    success: boolean,
    players: Uint32Array,
  }
  export interface GachaRequest {
    uid: number,
    scheduleId: number,
    gachaType: number,
    times: number,
  }
  export interface GachaResult {
    uid: number,
    scheduleId: number,
    gachaType: number,
    items: Array<ItemCount>,
    fourStarPity: number,
    fiveStarPity: number,
  }
  export interface MailClaim {
    uid: number,
    mailIds: Uint32Array,
    items: Array<ItemCount>,
  }
  export type ChatChannel = ChatChannelPrivate | ChatChannelWorld;
  export interface ChatChannelPrivate {
    tag: 'private',
    val: number,
  }
  /**
   * The co-op world's chat.
   */
  export interface ChatChannelWorld {
    tag: 'world',
  }
  export interface ChatLine {
    uid: number,
    channel: ChatChannel,
    text: string,
  }
  export interface CommandAttempt {
    /**
     * None for the console and the admin service.
     */
    caller?: number,
    target?: number,
    line: string,
  }
  export interface CommandResult {
    caller?: number,
    target?: number,
    line: string,
    status: CommandStatus,
  }
  export interface WorldLifecycle {
    world: bigint,
    owner: number,
  }
  export interface SessionOpen {
    session: bigint,
    address: string,
  }
  export interface SessionVersion {
    session: bigint,
    version: string,
  }
  /**
   * Asked after sdk verified the token, which a plugin never sees.
   */
  export interface SessionToken {
    session: bigint,
    uid: number,
    accountId: string,
    address: string,
  }
  export interface SessionLogin {
    session: bigint,
    uid: number,
  }
  export interface SessionClose {
    session: bigint,
    uid?: number,
  }
  /**
   * Never the password or a token.
   */
  export interface Account {
    accountId: string,
    name: string,
    address: string,
  }
  export interface Registration {
    name: string,
    address: string,
  }
  export interface RegionEntry {
    name: string,
    title: string,
    dispatchUrl: string,
  }
  export interface RegionListRequest {
    address: string,
    version: string,
    regions: Array<RegionEntry>,
  }
  export interface GateAddress {
    host: string,
    port: number,
  }
  export type Replacement = ReplacementText | ReplacementRegions | ReplacementGate;
  export interface ReplacementText {
    tag: 'text',
    val: string,
  }
  export interface ReplacementRegions {
    tag: 'regions',
    val: Array<RegionEntry>,
  }
  export interface ReplacementGate {
    tag: 'gate',
    val: GateAddress,
  }
  export type Verdict = VerdictAllow | VerdictDeny | VerdictReplace;
  export interface VerdictAllow {
    tag: 'allow',
  }
  /**
   * The reason is logged and, where the client shows one, shown.
   */
  export interface VerdictDeny {
    tag: 'deny',
    val: string,
  }
  export interface VerdictReplace {
    tag: 'replace',
    val: Replacement,
  }
  export interface RegionCurrentRequest {
    region: string,
    address: string,
    version: string,
    gate: GateAddress,
  }
  /**
   * # Variants
   * 
   * ## `"up"`
   * 
   * ## `"down"`
   */
  export type ServerState = "up" | "down";
  export interface ServerChange {
    server: ServerRef,
    state: ServerState,
  }
  export interface PlayerPresence {
    uid: number,
    gameId: number,
  }
  export interface MailSend {
    sender: string,
    receivers: Uint32Array,
    title: string,
    items: Array<ItemCount>,
  }
  export type Check = CheckSceneEnter | CheckGachaPull | CheckChatSend | CheckCommandRun | CheckSessionToken | CheckAccountLogin | CheckAccountRegister | CheckRegionList | CheckRegionCurrent | CheckMailSend;
  export interface CheckSceneEnter {
    tag: 'scene-enter',
    val: SceneEnterRequest,
  }
  export interface CheckGachaPull {
    tag: 'gacha-pull',
    val: GachaRequest,
  }
  /**
   * Answers `replace(text)` to rewrite the line.
   */
  export interface CheckChatSend {
    tag: 'chat-send',
    val: ChatLine,
  }
  export interface CheckCommandRun {
    tag: 'command-run',
    val: CommandAttempt,
  }
  export interface CheckSessionToken {
    tag: 'session-token',
    val: SessionToken,
  }
  export interface CheckAccountLogin {
    tag: 'account-login',
    val: Account,
  }
  export interface CheckAccountRegister {
    tag: 'account-register',
    val: Registration,
  }
  /**
   * Answers `replace(regions)` to change the list.
   */
  export interface CheckRegionList {
    tag: 'region-list',
    val: RegionListRequest,
  }
  /**
   * Answers `replace(gate)` to send the client elsewhere.
   */
  export interface CheckRegionCurrent {
    tag: 'region-current',
    val: RegionCurrentRequest,
  }
  export interface CheckMailSend {
    tag: 'mail-send',
    val: MailSend,
  }
  export interface FriendRequest {
    requester: number,
    target: number,
  }
  export interface MatchResult {
    matchId: number,
    players: Uint32Array,
  }
  export type Event = EventPlayerLoggedIn | EventPlayerFirstLogin | EventPlayerLeaving | EventPlayerJoinedWorld | EventPlayerLeftWorld | EventPlayerLevelUp | EventPlayerPropChanged | EventPlayerOpenStateChanged | EventPlayerProfileChanged | EventPlayerSaved | EventSceneEntered | EventSceneLeft | EventSceneEnterDone | EventSceneTransferFinished | EventEntitySpawned | EventEntityDespawned | EventEntityDied | EventMonsterDied | EventGadgetDied | EventAvatarDied | EventEntityDamaged | EventAvatarHpChanged | EventGadgetStateChanged | EventGroupTriggerFired | EventQuestStateChanged | EventQuestParentStateChanged | EventItemObtained | EventItemLost | EventItemUsed | EventAvatarObtained | EventAvatarLevelUp | EventAvatarCurrentChanged | EventTeamChanged | EventDungeonStarted | EventDungeonLeft | EventDungeonSettled | EventGachaPulled | EventMailClaimed | EventChatSent | EventCommandExecuted | EventWorldStarted | EventWorldStopped | EventServerStopping | EventSessionOpened | EventSessionVersionDetected | EventSessionLoggedIn | EventSessionClosed | EventAccountRegistered | EventNodeServerChanged | EventNodePlayerOnline | EventNodePlayerOffline | EventSocialFriendRequested | EventMatchMatched;
  export interface EventPlayerLoggedIn {
    tag: 'player-logged-in',
    val: PlayerLogin,
  }
  export interface EventPlayerFirstLogin {
    tag: 'player-first-login',
    val: PlayerRef,
  }
  export interface EventPlayerLeaving {
    tag: 'player-leaving',
    val: PlayerRef,
  }
  export interface EventPlayerJoinedWorld {
    tag: 'player-joined-world',
    val: WorldMembership,
  }
  export interface EventPlayerLeftWorld {
    tag: 'player-left-world',
    val: WorldMembership,
  }
  export interface EventPlayerLevelUp {
    tag: 'player-level-up',
    val: LevelChange,
  }
  export interface EventPlayerPropChanged {
    tag: 'player-prop-changed',
    val: PropChange,
  }
  export interface EventPlayerOpenStateChanged {
    tag: 'player-open-state-changed',
    val: OpenStateChange,
  }
  export interface EventPlayerProfileChanged {
    tag: 'player-profile-changed',
    val: ProfileChange,
  }
  export interface EventPlayerSaved {
    tag: 'player-saved',
    val: PlayerRef,
  }
  export interface EventSceneEntered {
    tag: 'scene-entered',
    val: SceneEntry,
  }
  export interface EventSceneLeft {
    tag: 'scene-left',
    val: SceneRef,
  }
  export interface EventSceneEnterDone {
    tag: 'scene-enter-done',
    val: SceneRef,
  }
  export interface EventSceneTransferFinished {
    tag: 'scene-transfer-finished',
    val: Transfer,
  }
  export interface EventEntitySpawned {
    tag: 'entity-spawned',
    val: EntityBatch,
  }
  export interface EventEntityDespawned {
    tag: 'entity-despawned',
    val: EntityBatch,
  }
  export interface EventEntityDied {
    tag: 'entity-died',
    val: EntityDeath,
  }
  export interface EventMonsterDied {
    tag: 'monster-died',
    val: MonsterDeath,
  }
  export interface EventGadgetDied {
    tag: 'gadget-died',
    val: GadgetDeath,
  }
  export interface EventAvatarDied {
    tag: 'avatar-died',
    val: AvatarDeath,
  }
  export interface EventEntityDamaged {
    tag: 'entity-damaged',
    val: Damage,
  }
  export interface EventAvatarHpChanged {
    tag: 'avatar-hp-changed',
    val: AvatarHp,
  }
  export interface EventGadgetStateChanged {
    tag: 'gadget-state-changed',
    val: GadgetStateChange,
  }
  export interface EventGroupTriggerFired {
    tag: 'group-trigger-fired',
    val: TriggerFired,
  }
  export interface EventQuestStateChanged {
    tag: 'quest-state-changed',
    val: QuestChange,
  }
  export interface EventQuestParentStateChanged {
    tag: 'quest-parent-state-changed',
    val: ParentQuestChange,
  }
  export interface EventItemObtained {
    tag: 'item-obtained',
    val: ItemsChange,
  }
  export interface EventItemLost {
    tag: 'item-lost',
    val: ItemsChange,
  }
  export interface EventItemUsed {
    tag: 'item-used',
    val: ItemUse,
  }
  export interface EventAvatarObtained {
    tag: 'avatar-obtained',
    val: AvatarGain,
  }
  export interface EventAvatarLevelUp {
    tag: 'avatar-level-up',
    val: AvatarLevelChange,
  }
  export interface EventAvatarCurrentChanged {
    tag: 'avatar-current-changed',
    val: AvatarSwitch,
  }
  export interface EventTeamChanged {
    tag: 'team-changed',
    val: PlayerRef,
  }
  export interface EventDungeonStarted {
    tag: 'dungeon-started',
    val: DungeonStart,
  }
  export interface EventDungeonLeft {
    tag: 'dungeon-left',
    val: DungeonLeave,
  }
  export interface EventDungeonSettled {
    tag: 'dungeon-settled',
    val: DungeonSettle,
  }
  export interface EventGachaPulled {
    tag: 'gacha-pulled',
    val: GachaResult,
  }
  export interface EventMailClaimed {
    tag: 'mail-claimed',
    val: MailClaim,
  }
  export interface EventChatSent {
    tag: 'chat-sent',
    val: ChatLine,
  }
  export interface EventCommandExecuted {
    tag: 'command-executed',
    val: CommandResult,
  }
  export interface EventWorldStarted {
    tag: 'world-started',
    val: WorldLifecycle,
  }
  export interface EventWorldStopped {
    tag: 'world-stopped',
    val: WorldLifecycle,
  }
  export interface EventServerStopping {
    tag: 'server-stopping',
  }
  export interface EventSessionOpened {
    tag: 'session-opened',
    val: SessionOpen,
  }
  export interface EventSessionVersionDetected {
    tag: 'session-version-detected',
    val: SessionVersion,
  }
  export interface EventSessionLoggedIn {
    tag: 'session-logged-in',
    val: SessionLogin,
  }
  export interface EventSessionClosed {
    tag: 'session-closed',
    val: SessionClose,
  }
  export interface EventAccountRegistered {
    tag: 'account-registered',
    val: Account,
  }
  export interface EventNodeServerChanged {
    tag: 'node-server-changed',
    val: ServerChange,
  }
  export interface EventNodePlayerOnline {
    tag: 'node-player-online',
    val: PlayerPresence,
  }
  export interface EventNodePlayerOffline {
    tag: 'node-player-offline',
    val: PlayerRef,
  }
  export interface EventSocialFriendRequested {
    tag: 'social-friend-requested',
    val: FriendRequest,
  }
  export interface EventMatchMatched {
    tag: 'match-matched',
    val: MatchResult,
  }
}
