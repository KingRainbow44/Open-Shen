/// <reference path="./interfaces/open-shen-plugin-commands.d.ts" />
/// <reference path="./interfaces/open-shen-plugin-events.d.ts" />
/// <reference path="./interfaces/open-shen-plugin-game.d.ts" />
/// <reference path="./interfaces/open-shen-plugin-host.d.ts" />
/// <reference path="./interfaces/open-shen-plugin-http.d.ts" />
/// <reference path="./interfaces/open-shen-plugin-messages.d.ts" />
/// <reference path="./interfaces/open-shen-plugin-metrics.d.ts" />
/// <reference path="./interfaces/open-shen-plugin-packets.d.ts" />
/// <reference path="./interfaces/open-shen-plugin-replies.d.ts" />
/// <reference path="./interfaces/open-shen-plugin-script.d.ts" />
/// <reference path="./interfaces/open-shen-plugin-storage.d.ts" />
/// <reference path="./interfaces/open-shen-plugin-types.d.ts" />
declare module 'open-shen:plugin/plugin@0.1.0' {
  export type Check = import('open-shen:plugin/events@0.1.0').Check;
  export type Event = import('open-shen:plugin/events@0.1.0').Event;
  export type Verdict = import('open-shen:plugin/events@0.1.0').Verdict;
  export type Direction = import('open-shen:plugin/packets@0.1.0').Direction;
  export type PacketAction = import('open-shen:plugin/packets@0.1.0').PacketAction;
  export type PacketTarget = import('open-shen:plugin/packets@0.1.0').PacketTarget;
  export type Message = import('open-shen:plugin/messages@0.1.0').Message;
  export type Reply = import('open-shen:plugin/replies@0.1.0').Reply;
  export type CommandCall = import('open-shen:plugin/commands@0.1.0').CommandCall;
  export type CommandReply = import('open-shen:plugin/commands@0.1.0').CommandReply;
  export type LuaValues = import('open-shen:plugin/script@0.1.0').LuaValues;
  export type ScriptContext = import('open-shen:plugin/script@0.1.0').ScriptContext;
  export type HttpReply = import('open-shen:plugin/http@0.1.0').HttpReply;
  export type HttpRequest = import('open-shen:plugin/http@0.1.0').HttpRequest;
  export type * as OpenShenPluginCommands010 from 'open-shen:plugin/commands@0.1.0'; // import open-shen:plugin/commands@0.1.0
  export type * as OpenShenPluginEvents010 from 'open-shen:plugin/events@0.1.0'; // import open-shen:plugin/events@0.1.0
  export type * as OpenShenPluginGame010 from 'open-shen:plugin/game@0.1.0'; // import open-shen:plugin/game@0.1.0
  export type * as OpenShenPluginHost010 from 'open-shen:plugin/host@0.1.0'; // import open-shen:plugin/host@0.1.0
  export type * as OpenShenPluginHttp010 from 'open-shen:plugin/http@0.1.0'; // import open-shen:plugin/http@0.1.0
  export type * as OpenShenPluginMessages010 from 'open-shen:plugin/messages@0.1.0'; // import open-shen:plugin/messages@0.1.0
  export type * as OpenShenPluginMetrics010 from 'open-shen:plugin/metrics@0.1.0'; // import open-shen:plugin/metrics@0.1.0
  export type * as OpenShenPluginPackets010 from 'open-shen:plugin/packets@0.1.0'; // import open-shen:plugin/packets@0.1.0
  export type * as OpenShenPluginReplies010 from 'open-shen:plugin/replies@0.1.0'; // import open-shen:plugin/replies@0.1.0
  export type * as OpenShenPluginScript010 from 'open-shen:plugin/script@0.1.0'; // import open-shen:plugin/script@0.1.0
  export type * as OpenShenPluginStorage010 from 'open-shen:plugin/storage@0.1.0'; // import open-shen:plugin/storage@0.1.0
  export type * as OpenShenPluginTypes010 from 'open-shen:plugin/types@0.1.0'; // import open-shen:plugin/types@0.1.0
  /**
  * Runs on every new instance; `config` is the operator's text, parsed by the plugin.
  *
  * @throws {string} To return the error of the result, throw it, or an `Error` that has it as its `payload`.
  */
  export function init(config: string): void;
  export function onEvent(event: Event): void;
  /**
  * Never awaits: the verdict is needed at once.
  */
  export function onCheck(check: Check): Verdict;
  export function onPacket(direction: Direction, target: PacketTarget, kind: number, body: Uint8Array): PacketAction;
  export function onMessage(message: Message): void;
  /**
  * @throws {string} To return the error of the result, throw it, or an `Error` that has it as its `payload`.
  */
  export function onRequest(message: Message): Uint8Array;
  export function onReply(ticket: bigint, reply: Reply): void;
  export function onTimer(id: bigint, tag: bigint): void;
  export function onCommand(call: CommandCall): CommandReply;
  /**
  * @throws {string} To return the error of the result, throw it, or an `Error` that has it as its `payload`.
  */
  export function onScriptCall(name: string, cx: ScriptContext, args: LuaValues): LuaValues;
  export function onHttp(request: HttpRequest): HttpReply;
  /**
  * Before a hot reload; the bytes go to the replacement's `on-restore`.
  */
  export function onSnapshot(): Uint8Array;
  export function onRestore(state: Uint8Array): void;
  export function onUnload(): void;
  export type Result<T, E> = { tag: 'ok', val: T } | { tag: 'err', val: E };
}
