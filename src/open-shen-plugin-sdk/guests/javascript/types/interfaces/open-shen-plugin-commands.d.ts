/// <reference path="./open-shen-plugin-types.d.ts" />
declare module 'open-shen:plugin/commands@0.1.0' {
  /**
   * Only from the service instance's `init`.
   *
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function register(spec: CommandSpec): void;
  /**
   * @throws {Error & { payload: HostError }} The error of the result, as the `payload` of the thrown error.
   */
  export function reply(callId: bigint, output: CommandOutput): void;
  export type CommandStatus = import('open-shen:plugin/types@0.1.0').CommandStatus;
  export type HostError = import('open-shen:plugin/types@0.1.0').HostError;
  /**
   * # Variants
   * 
   * ## `"int"`
   * 
   * ## `"float"`
   * 
   * ## `"word"`
   * 
   * ## `"rest"`
   * 
   * The rest of the line.
   * ## `"item"`
   * 
   * ## `"avatar"`
   * 
   * ## `"quest"`
   * 
   * ## `"player"`
   */
  export type ArgKind = "int" | "float" | "word" | "rest" | "item" | "avatar" | "quest" | "player";
  export interface ArgSpec {
    name: string,
    kind: ArgKind,
    optional: boolean,
  }
  /**
   * One path through the tree; specs sharing leading words share those nodes.
   */
  export interface CommandSpec {
    /**
     * The literal words, e.g. `["motd", "set"]`.
     * 
     * A `-` in the first word is `_` in its node: `hello-world` needs `plugin.<id>.hello_world`.
     */
    path: Array<string>,
    summary: string,
    args: Array<ArgSpec>,
    /**
     * Takes a player target like the stock commands.
     */
    targetsPlayer: boolean,
  }
  export type ArgValue = ArgValueInt | ArgValueFloat | ArgValueWord | ArgValueRest | ArgValueItem | ArgValueAvatar | ArgValueQuest | ArgValuePlayer;
  export interface ArgValueInt {
    tag: 'int',
    val: bigint,
  }
  export interface ArgValueFloat {
    tag: 'float',
    val: number,
  }
  export interface ArgValueWord {
    tag: 'word',
    val: string,
  }
  export interface ArgValueRest {
    tag: 'rest',
    val: string,
  }
  export interface ArgValueItem {
    tag: 'item',
    val: number,
  }
  export interface ArgValueAvatar {
    tag: 'avatar',
    val: number,
  }
  export interface ArgValueQuest {
    tag: 'quest',
    val: number,
  }
  export interface ArgValuePlayer {
    tag: 'player',
    val: number,
  }
  export interface CommandArg {
    name: string,
    value: ArgValue,
  }
  export interface CommandCall {
    /**
     * For `reply` after a `pending` answer.
     */
    id: bigint,
    path: Array<string>,
    /**
     * Absent optional arguments are left out.
     */
    args: Array<CommandArg>,
    /**
     * None for the console and the admin service.
     */
    caller?: number,
    target?: number,
  }
  /**
   * # Variants
   * 
   * ## `"plain"`
   * 
   * ## `"muted"`
   * 
   * ## `"heading"`
   * 
   * ## `"command"`
   * 
   * ## `"argument"`
   * 
   * ## `"value"`
   * 
   * ## `"player"`
   * 
   * ## `"success"`
   * 
   * ## `"warning"`
   * 
   * ## `"error"`
   */
  export type TextStyle = "plain" | "muted" | "heading" | "command" | "argument" | "value" | "player" | "success" | "warning" | "error";
  export interface StyledSpan {
    text: string,
    style: TextStyle,
  }
  export interface StyledLine {
    spans: Array<StyledSpan>,
  }
  export interface CommandOutput {
    status: CommandStatus,
    lines: Array<StyledLine>,
  }
  export type CommandReply = CommandReplyOutput | CommandReplyPending;
  export interface CommandReplyOutput {
    tag: 'output',
    val: CommandOutput,
  }
  /**
   * The answer follows through `reply`; the host fails the call after 8 s.
   */
  export interface CommandReplyPending {
    tag: 'pending',
  }
}
