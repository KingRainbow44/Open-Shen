/// <reference path="./open-shen-plugin-game.d.ts" />
/// <reference path="./open-shen-plugin-storage.d.ts" />
/// <reference path="./open-shen-plugin-types.d.ts" />
declare module 'open-shen:plugin/replies@0.1.0' {
  export type HostError = import('open-shen:plugin/types@0.1.0').HostError;
  export type OpError = import('open-shen:plugin/game@0.1.0').OpError;
  export type KvEntry = import('open-shen:plugin/storage@0.1.0').KvEntry;
  export type Reply = ReplyMessage | ReplyValue | ReplyEntries | ReplyWritten | ReplyOp;
  /**
   * `messages.request`: the target plugin's answer.
   */
  export interface ReplyMessage {
    tag: 'message',
    val: Result<Uint8Array, HostError>,
  }
  /**
   * `storage.kv-get`.
   */
  export interface ReplyValue {
    tag: 'value',
    val: Result<KvEntry | undefined, HostError>,
  }
  /**
   * `storage.kv-list`.
   */
  export interface ReplyEntries {
    tag: 'entries',
    val: Result<Array<KvEntry>, HostError>,
  }
  /**
   * `kv-put`, `kv-delete` and `kv-cas`; false when a cas lost.
   */
  export interface ReplyWritten {
    tag: 'written',
    val: Result<boolean, HostError>,
  }
  /**
   * `game.run-op` on a player elsewhere: the op's output lines.
   */
  export interface ReplyOp {
    tag: 'op',
    val: Result<Array<string>, OpError>,
  }
  export type Result<T, E> = { tag: 'ok', val: T } | { tag: 'err', val: E };
}
