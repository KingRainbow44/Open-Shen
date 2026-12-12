/// <reference path="../types/plugin.d.ts" />
import type {
    CommandCall,
    CommandReply
} from "open-shen:plugin/commands@0.1.0";
import type { Check, Event, Verdict } from "open-shen:plugin/events@0.1.0";
import type { HttpReply, HttpRequest } from "open-shen:plugin/http@0.1.0";
import type { Message } from "open-shen:plugin/messages@0.1.0";
import type {
    Direction,
    PacketAction,
    PacketTarget
} from "open-shen:plugin/packets@0.1.0";
import type { Reply } from "open-shen:plugin/replies@0.1.0";
import type { LuaValues, ScriptContext } from "open-shen:plugin/script@0.1.0";

import { error } from "./commands";
import { resolve } from "./tickets";

const HTTP_NOT_FOUND = 404;

/** As `PluginExports<typeof import("./plugin")>`, `tsc` refuses an async `onCheck`. */
export type PluginExports<
    T extends Partial<typeof import("open-shen:plugin/plugin@0.1.0")>
> = T;

export function init(_config: string): void {}

export function onEvent(_event: Event): void {}

export function onCheck(_check: Check): Verdict {
    return { tag: "allow" };
}

export function onPacket(
    _direction: Direction,
    _target: PacketTarget,
    _kind: number,
    _body: Uint8Array
): PacketAction {
    return { tag: "pass" };
}

export function onMessage(_message: Message): void {}

export function onRequest(_message: Message): Uint8Array {
    throw "no request handler";
}

/** A plugin that exports its own `onReply` calls `resolve` first. */
export function onReply(ticket: bigint, reply: Reply): void {
    resolve(ticket, reply);
}

export function onTimer(_id: bigint, _tag: bigint): void {}

export function onCommand(_call: CommandCall): CommandReply {
    return error("This plugin has no command handler.");
}

export function onScriptCall(
    _name: string,
    _cx: ScriptContext,
    _args: LuaValues
): LuaValues {
    throw "no script handler";
}

export function onHttp(_request: HttpRequest): HttpReply {
    const response = {
        status: HTTP_NOT_FOUND,
        headers: [],
        body: new Uint8Array()
    };

    return { tag: "response", val: response };
}

export function onSnapshot(): Uint8Array {
    return new Uint8Array();
}

export function onRestore(_state: Uint8Array): void {}

export function onUnload(): void {}
