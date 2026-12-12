/// <reference path="./open-shen-plugin-types.d.ts" />
declare module 'open-shen:plugin/script@0.1.0' {
  /**
   * Runs an existing `ScriptLib` function; world and thread instances only, during a call.
   *
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function call(name: string, args: LuaValues): LuaValues;
  /**
   * Only from the service instance's `init`; scene Lua then reaches `on-script-call`.
   *
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function define(name: string): void;
  export type HostError = import('open-shen:plugin/types@0.1.0').HostError;
  /**
   * `table` indexes `lua-values.tables`: WIT types cannot nest themselves.
   */
  export type LuaValue = LuaValueNil | LuaValueBoolean | LuaValueInteger | LuaValueNumber | LuaValueText | LuaValueTable;
  export interface LuaValueNil {
    tag: 'nil',
  }
  export interface LuaValueBoolean {
    tag: 'boolean',
    val: boolean,
  }
  export interface LuaValueInteger {
    tag: 'integer',
    val: bigint,
  }
  export interface LuaValueNumber {
    tag: 'number',
    val: number,
  }
  export interface LuaValueText {
    tag: 'text',
    val: string,
  }
  export interface LuaValueTable {
    tag: 'table',
    val: number,
  }
  export interface LuaTable {
    entries: Array<[LuaValue, LuaValue]>,
  }
  export interface LuaValues {
    values: Array<LuaValue>,
    tables: Array<LuaTable>,
  }
  /**
   * The Lua `context` of a call from scene Lua.
   */
  export interface ScriptContext {
    sceneId: number,
    groupId: number,
    /**
     * The entity the call came from, when there is one.
     */
    entityId?: number,
  }
}
