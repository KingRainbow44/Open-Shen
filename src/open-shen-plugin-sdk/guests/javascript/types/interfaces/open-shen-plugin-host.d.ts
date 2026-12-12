/// <reference path="./open-shen-plugin-events.d.ts" />
/// <reference path="./open-shen-plugin-types.d.ts" />
declare module 'open-shen:plugin/host@0.1.0' {
  export function context(): PluginContext;
  /**
   * The region's servers of a kind, from node's server list.
   */
  export function peers(kind: ServiceKind): Array<Peer>;
  /**
   * Only from the service instance's `init`; holds for every instance in the process.
   *
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function subscribe(kind: EventKind, mode: Mode): void;
  /**
   * Only from the service instance's `init`.
   *
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function subscribeCheck(kind: CheckKind): void;
  export function log(level: LogLevel, message: string): void;
  /**
   * The world's clock in a world or thread instance, else the process clock.
   */
  export function nowMs(): bigint;
  /**
   * A per-instance stream seeded by the host, never the world's own.
   */
  export function randomU64(): bigint;
  /**
   * Fires `on-timer(id, tag)` on the calling instance.
   *
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function setTimer(delayMs: bigint, repeat: TimerRepeat, tag: bigint): bigint;
  export function cancelTimer(id: bigint): void;
  /**
   * Arrives through `on-message` with no broker hop.
   *
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function postLocal(to: LocalTarget, channel: string, payload: Uint8Array): void;
  export type PluginContext = import('open-shen:plugin/types@0.1.0').Context;
  export type HostError = import('open-shen:plugin/types@0.1.0').HostError;
  export type Peer = import('open-shen:plugin/types@0.1.0').Peer;
  export type ServiceKind = import('open-shen:plugin/types@0.1.0').ServiceKind;
  export type CheckKind = import('open-shen:plugin/events@0.1.0').CheckKind;
  export type EventKind = import('open-shen:plugin/events@0.1.0').EventKind;
  export type Mode = import('open-shen:plugin/events@0.1.0').Mode;
  /**
   * # Variants
   * 
   * ## `"trace"`
   * 
   * ## `"debug"`
   * 
   * ## `"info"`
   * 
   * ## `"warn"`
   * 
   * ## `"error"`
   */
  export type LogLevel = "trace" | "debug" | "info" | "warn" | "error";
  /**
   * # Variants
   * 
   * ## `"once"`
   * 
   * ## `"every"`
   * 
   * Fires every `delay-ms` until cancelled.
   */
  export type TimerRepeat = "once" | "every";
  export type LocalTarget = LocalTargetService | LocalTargetWorld;
  /**
   * This plugin's service instance in the same process.
   */
  export interface LocalTargetService {
    tag: 'service',
  }
  /**
   * This plugin's instance for that world in the same process.
   */
  export interface LocalTargetWorld {
    tag: 'world',
    val: bigint,
  }
}
