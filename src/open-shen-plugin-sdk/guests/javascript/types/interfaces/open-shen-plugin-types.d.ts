declare module 'open-shen:plugin/types@0.1.0' {
  /**
   * # Variants
   * 
   * ## `"sdk"`
   * 
   * ## `"dispatch"`
   * 
   * ## `"gate"`
   * 
   * ## `"node"`
   * 
   * ## `"game"`
   * 
   * ## `"dbgate"`
   * 
   * ## `"multi"`
   * 
   * ## `"admin"`
   */
  export type ServiceKind = "sdk" | "dispatch" | "gate" | "node" | "game" | "dbgate" | "multi" | "admin";
  export type InstanceKind = InstanceKindService | InstanceKindWorld | InstanceKindThread | InstanceKindWorker;
  export interface InstanceKindService {
    tag: 'service',
  }
  /**
   * The world task's id.
   */
  export interface InstanceKindWorld {
    tag: 'world',
    val: bigint,
  }
  /**
   * The tokio worker thread's index.
   */
  export interface InstanceKindThread {
    tag: 'thread',
    val: number,
  }
  /**
   * The gate worker's index.
   */
  export interface InstanceKindWorker {
    tag: 'worker',
    val: number,
  }
  export interface Mount {
    /**
     * Where the guest sees the directory, e.g. `/data`.
     */
    path: string,
    writable: boolean,
  }
  /**
   * What the operator opened for this plugin; a plugin can never ask for these.
   */
  export interface SandboxGrants {
    filesystem: Array<Mount>,
    /**
     * `host:port` entries, or `*` for any address.
     */
    network: Array<string>,
    env: Array<string>,
  }
  export interface Context {
    plugin: string,
    pluginVersion: string,
    api: string,
    service: ServiceKind,
    serverId: number,
    /**
     * None on sdk and dispatch, which serve every region.
     */
    region?: string,
    incarnation: bigint,
    instance: InstanceKind,
    /**
     * The calling world, in world and thread instances.
     */
    world?: bigint,
    sandbox: SandboxGrants,
  }
  export interface ServerRef {
    kind: ServiceKind,
    serverId: number,
  }
  export interface Peer {
    serverId: number,
    incarnation: bigint,
  }
  export interface Vec3 {
    x: number,
    y: number,
    z: number,
  }
  export interface ItemCount {
    item: number,
    count: number,
  }
  /**
   * # Variants
   * 
   * ## `"success"`
   * 
   * ## `"info"`
   * 
   * ## `"warning"`
   * 
   * ## `"error"`
   */
  export type CommandStatus = "success" | "info" | "warning" | "error";
  export type HostError = HostErrorDenied | HostErrorInvalidArgument | HostErrorLimitReached | HostErrorNotFound | HostErrorNotLoaded | HostErrorTimeout | HostErrorWrongInstance | HostErrorFailed | HostErrorUnavailable;
  /**
   * The capability node the call needed.
   */
  export interface HostErrorDenied {
    tag: 'denied',
    val: string,
  }
  export interface HostErrorInvalidArgument {
    tag: 'invalid-argument',
    val: string,
  }
  /**
   * The limit that was hit, e.g. `timers`.
   */
  export interface HostErrorLimitReached {
    tag: 'limit-reached',
    val: string,
  }
  export interface HostErrorNotFound {
    tag: 'not-found',
  }
  /**
   * The target plugin is not loaded where the message went.
   */
  export interface HostErrorNotLoaded {
    tag: 'not-loaded',
  }
  export interface HostErrorTimeout {
    tag: 'timeout',
  }
  /**
   * A world-only call from a service instance, or the reverse.
   */
  export interface HostErrorWrongInstance {
    tag: 'wrong-instance',
  }
  /**
   * The other side answered with an error: a plugin's `on-request` or a Lua error.
   */
  export interface HostErrorFailed {
    tag: 'failed',
    val: string,
  }
  /**
   * The service behind the call is down; the text names it.
   */
  export interface HostErrorUnavailable {
    tag: 'unavailable',
    val: string,
  }
}
