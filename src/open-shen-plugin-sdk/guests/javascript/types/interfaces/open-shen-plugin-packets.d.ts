/// <reference path="./open-shen-plugin-types.d.ts" />
declare module 'open-shen:plugin/packets@0.1.0' {
  /**
   * Only from the service instance's `init`; `name` is the snake-case base message name.
   *
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function subscribe(name: string, direction: Direction): void;
  export function kindOf(name: string): number | undefined;
  export function nameOf(kind: number): string | undefined;
  /**
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function sendToClient(target: PacketTarget, kind: number, body: Uint8Array): void;
  /**
   * Goes through dispatch and the other plugins' hooks as if the client sent it.
   *
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function injectFromClient(target: PacketTarget, kind: number, body: Uint8Array): void;
  export type HostError = import('open-shen:plugin/types@0.1.0').HostError;
  /**
   * # Variants
   * 
   * ## `"to-server"`
   * 
   * ## `"to-client"`
   */
  export type Direction = "to-server" | "to-client";
  export type PacketTarget = PacketTargetPlayer | PacketTargetPlayers | PacketTargetSession;
  export interface PacketTargetPlayer {
    tag: 'player',
    val: number,
  }
  /**
   * One outbound entry sent to several players.
   */
  export interface PacketTargetPlayers {
    tag: 'players',
    val: Uint32Array,
  }
  /**
   * A gate session before login, which has no uid yet.
   */
  export interface PacketTargetSession {
    tag: 'session',
    val: bigint,
  }
  export type PacketAction = PacketActionPass | PacketActionDrop | PacketActionExclude | PacketActionReplace;
  export interface PacketActionPass {
    tag: 'pass',
  }
  export interface PacketActionDrop {
    tag: 'drop',
  }
  /**
   * Removes these receivers from an outbound entry and keeps it for the rest.
   */
  export interface PacketActionExclude {
    tag: 'exclude',
    val: Uint32Array,
  }
  /**
   * Must decode as the same base message; applies to every receiver of the entry.
   */
  export interface PacketActionReplace {
    tag: 'replace',
    val: Uint8Array,
  }
}
