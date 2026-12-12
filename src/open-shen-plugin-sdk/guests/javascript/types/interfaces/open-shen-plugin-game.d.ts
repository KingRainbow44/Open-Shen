/// <reference path="./open-shen-plugin-events.d.ts" />
/// <reference path="./open-shen-plugin-types.d.ts" />
declare module 'open-shen:plugin/game@0.1.0' {
  /**
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function player(uid: number): PlayerInfo | undefined;
  /**
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function playersInWorld(): Uint32Array;
  /**
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function entity(entityId: number): EntityInfo | undefined;
  /**
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function entitiesNear(sceneId: number, pos: Vec3, radius: number): Array<EntityInfo>;
  /**
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function countItem(uid: number, item: number): number;
  /**
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function questStateOf(uid: number, questId: number): QuestState | undefined;
  /**
   * Synchronous for a player in the calling world; elsewhere it needs `admin.op`.
   *
   * @throws {Error & { payload: OpError }} The error of the result, as the `payload` of the thrown error.
   */
  export function runOp(uid: number, op: AdminOp): OpOutcome;
  /**
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function sendSystemMessage(uid: number, text: string): void;
  export type HostError = import('open-shen:plugin/types@0.1.0').HostError;
  export type ItemCount = import('open-shen:plugin/types@0.1.0').ItemCount;
  export type Vec3 = import('open-shen:plugin/types@0.1.0').Vec3;
  export type EntityKind = import('open-shen:plugin/events@0.1.0').EntityKind;
  export type QuestState = import('open-shen:plugin/events@0.1.0').QuestState;
  export interface PlayerInfo {
    uid: number,
    nickname: string,
    level: number,
    worldLevel: number,
    sceneId: number,
    pos: Vec3,
    /**
     * The avatar on the field.
     */
    avatarGuid: bigint,
  }
  export interface EntityInfo {
    entityId: number,
    kind: EntityKind,
    typeId: number,
    sceneId: number,
    pos: Vec3,
    groupId: number,
    configId: number,
    /**
     * The player it belongs to, for avatars and owned gadgets.
     */
    owner?: number,
  }
  export type TeleportDest = TeleportDestPosition | TeleportDestBorn;
  export interface TeleportDestPosition {
    tag: 'position',
    val: Vec3,
  }
  /**
   * The scene's born point.
   */
  export interface TeleportDestBorn {
    tag: 'born',
  }
  export interface TeleportOp {
    /**
     * 0 for the player's current scene.
     */
    sceneId: number,
    dest: TeleportDest,
  }
  /**
   * # Variants
   * 
   * ## `"monster"`
   * 
   * ## `"gadget"`
   */
  export type SpawnKind = "monster" | "gadget";
  export interface SpawnOp {
    kind: SpawnKind,
    id: number,
    count: number,
    level: number,
    /**
     * Monsters only.
     */
    affixes: Uint32Array,
    /**
     * Metres along the avatar's facing; 0 at its feet.
     */
    aheadM: number,
  }
  export interface SetPropOp {
    prop: string,
    value: bigint,
  }
  /**
   * # Variants
   * 
   * ## `"accept"`
   * 
   * ## `"finish"`
   * 
   * ## `"clear"`
   * 
   * ## `"finish-parent"`
   * 
   * ## `"fail"`
   * 
   * ## `"rollback"`
   * 
   * ## `"var"`
   * 
   * ## `"global"`
   * 
   * ## `"state"`
   * 
   * ## `"content"`
   */
  export type QuestAction = "accept" | "finish" | "clear" | "finish-parent" | "fail" | "rollback" | "var" | "global" | "state" | "content";
  /**
   * # Variants
   * 
   * ## `"unstarted"`
   * 
   * ## `"running"`
   * 
   * ## `"finished"`
   * 
   * ## `"failed"`
   */
  export type QuestStepState = "unstarted" | "running" | "finished" | "failed";
  /**
   * # Variants
   * 
   * ## `"finish"`
   * 
   * ## `"fail"`
   */
  export type QuestContentList = "finish" | "fail";
  export interface QuestOp {
    action: QuestAction,
    /**
     * A quest, main quest or global var id, by action.
     */
    questId: number,
    /**
     * Accept past the startability gate.
     */
    force: boolean,
    /**
     * Var and content only.
     */
    index: number,
    /**
     * Var, global and content progress.
     */
    value: number,
    state?: QuestStepState,
    contentList?: QuestContentList,
  }
  export interface AnnounceOp {
    text: string,
    seconds: number,
  }
  export interface SendMailOp {
    title: string,
    content: string,
    sender: string,
    items: Array<ItemCount>,
    /**
     * 0 for multi's default.
     */
    expireDays: number,
    /**
     * 0 for none.
     */
    itemLimitType: number,
  }
  /**
   * # Variants
   * 
   * ## `"mcoin"`
   * 
   * ## `"card"`
   * 
   * ## `"battle-pass"`
   * 
   * `config-id` is ignored.
   */
  export type ProductKind = "mcoin" | "card" | "battle-pass";
  export interface GrantProductOp {
    kind: ProductKind,
    configId: number,
  }
  /**
   * # Variants
   * 
   * ## `"all"`
   * 
   * ## `"waypoints"`
   * 
   * ## `"statues"`
   * 
   * ## `"domains"`
   * 
   * ## `"world"`
   */
  export type UnlockMapCategory = "all" | "waypoints" | "statues" | "domains" | "world";
  /**
   * The player operations of the admin catalogue; each kind is its own `game.write.<op>`.
   */
  export type AdminOp = AdminOpGrantItems | AdminOpTeleport | AdminOpTeleportToPlayer | AdminOpSpawn | AdminOpSetProp | AdminOpQuest | AdminOpHeal | AdminOpKick | AdminOpAnnounce | AdminOpSendMail | AdminOpGrantProduct | AdminOpUnlockMap | AdminOpGodmode;
  export interface AdminOpGrantItems {
    tag: 'grant-items',
    val: Array<ItemCount>,
  }
  export interface AdminOpTeleport {
    tag: 'teleport',
    val: TeleportOp,
  }
  export interface AdminOpTeleportToPlayer {
    tag: 'teleport-to-player',
    val: number,
  }
  export interface AdminOpSpawn {
    tag: 'spawn',
    val: SpawnOp,
  }
  export interface AdminOpSetProp {
    tag: 'set-prop',
    val: SetPropOp,
  }
  export interface AdminOpQuest {
    tag: 'quest',
    val: QuestOp,
  }
  export interface AdminOpHeal {
    tag: 'heal',
  }
  export interface AdminOpKick {
    tag: 'kick',
  }
  export interface AdminOpAnnounce {
    tag: 'announce',
    val: AnnounceOp,
  }
  export interface AdminOpSendMail {
    tag: 'send-mail',
    val: SendMailOp,
  }
  export interface AdminOpGrantProduct {
    tag: 'grant-product',
    val: GrantProductOp,
  }
  export interface AdminOpUnlockMap {
    tag: 'unlock-map',
    val: UnlockMapCategory,
  }
  export interface AdminOpGodmode {
    tag: 'godmode',
    val: boolean,
  }
  export type OpOutcome = OpOutcomeDone | OpOutcomePending;
  /**
   * Ran in the calling world; the op's output lines.
   */
  export interface OpOutcomeDone {
    tag: 'done',
    val: Array<string>,
  }
  /**
   * Routed to the player's game; the lines arrive through `on-reply`.
   */
  export interface OpOutcomePending {
    tag: 'pending',
    val: bigint,
  }
  export interface OpRejection {
    retcode: number,
    message: string,
  }
  export type OpError = OpErrorDenied | OpErrorPlayerOffline | OpErrorNotFound | OpErrorBadArgument | OpErrorRejected | OpErrorUnavailable | OpErrorTimeout;
  /**
   * The capability node the op needed.
   */
  export interface OpErrorDenied {
    tag: 'denied',
    val: string,
  }
  export interface OpErrorPlayerOffline {
    tag: 'player-offline',
  }
  export interface OpErrorNotFound {
    tag: 'not-found',
  }
  export interface OpErrorBadArgument {
    tag: 'bad-argument',
    val: string,
  }
  export interface OpErrorRejected {
    tag: 'rejected',
    val: OpRejection,
  }
  export interface OpErrorUnavailable {
    tag: 'unavailable',
    val: string,
  }
  export interface OpErrorTimeout {
    tag: 'timeout',
  }
}
