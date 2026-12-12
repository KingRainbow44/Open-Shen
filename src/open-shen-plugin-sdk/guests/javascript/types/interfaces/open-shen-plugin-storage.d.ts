/// <reference path="./open-shen-plugin-types.d.ts" />
declare module 'open-shen:plugin/storage@0.1.0' {
  /**
   * This plugin's entry in the player's save; world and thread instances only.
   *
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function playerGet(uid: number): Uint8Array | undefined;
  /**
   * None removes the entry.
   *
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function playerSet(uid: number, value: Uint8Array | undefined): void;
  /**
   * The regional table, or the global one on sdk and dispatch; answers through `on-reply`.
   *
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function kvGet(key: string): bigint;
  /**
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function kvPut(key: string, value: Uint8Array): bigint;
  /**
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function kvDelete(key: string): bigint;
  /**
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function kvList(prefix: string): bigint;
  /**
   * Writes only while the row is at `expected` (none: absent); a none value deletes.
   *
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function kvCas(key: string, expected: bigint | undefined, value: Uint8Array | undefined): bigint;
  /**
   * Keeps the rows under `prefix` mirrored in the process-local store, for checks.
   *
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function kvWatch(prefix: string): void;
  /**
   * Shared by this plugin's instances in the process, gone on restart.
   *
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function localGet(key: string): Uint8Array | undefined;
  /**
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function localSet(key: string, value: Uint8Array | undefined): void;
  /**
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function localCas(key: string, expected: Uint8Array | undefined, value: Uint8Array | undefined): boolean;
  /**
   * Per world, dropped with the world; world and thread instances only.
   *
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function worldGet(key: string): Uint8Array | undefined;
  /**
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function worldSet(key: string, value: Uint8Array | undefined): void;
  export type HostError = import('open-shen:plugin/types@0.1.0').HostError;
  export interface KvEntry {
    key: string,
    value: Uint8Array,
    version: bigint,
  }
}
