/// <reference path="./open-shen-plugin-types.d.ts" />
declare module 'open-shen:plugin/messages@0.1.0' {
  /**
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function send(toPlugin: string, target: Target, channel: string, payload: Uint8Array): void;
  /**
   * The answer arrives through `on-reply` with the returned ticket.
   *
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function request(toPlugin: string, target: Target, channel: string, payload: Uint8Array, timeoutMs: number): bigint;
  export type HostError = import('open-shen:plugin/types@0.1.0').HostError;
  export type ServerRef = import('open-shen:plugin/types@0.1.0').ServerRef;
  export type ServiceKind = import('open-shen:plugin/types@0.1.0').ServiceKind;
  export type Target = TargetInstance | TargetAny | TargetEvery;
  export interface TargetInstance {
    tag: 'instance',
    val: ServerRef,
  }
  /**
   * One instance of the kind, load-balanced.
   */
  export interface TargetAny {
    tag: 'any',
    val: ServiceKind,
  }
  /**
   * Every instance of the kind in the region; one-way only.
   */
  export interface TargetEvery {
    tag: 'every',
    val: ServiceKind,
  }
  /**
   * Stamped by the sending host; a plugin cannot claim another identity.
   */
  export interface Sender {
    /**
     * `admin` for an operator's message.
     */
    plugin: string,
    service: ServiceKind,
    serverId: number,
    region?: string,
    incarnation: bigint,
    /**
     * The posting world, for a `post-local` from a world or thread instance.
     */
    world?: bigint,
  }
  export interface Message {
    sender: Sender,
    /**
     * The plugin's own label, at most 64 bytes.
     */
    channel: string,
    payload: Uint8Array,
  }
}
