import { register } from "open-shen:plugin/commands@0.1.0";
import type { CommandSpec } from "open-shen:plugin/commands@0.1.0";
import type { CheckKind, EventKind, Mode } from "open-shen:plugin/events@0.1.0";
import {
    context,
    subscribe,
    subscribeCheck
} from "open-shen:plugin/host@0.1.0";
import { subscribe as subscribePacket } from "open-shen:plugin/packets@0.1.0";
import type { Direction } from "open-shen:plugin/packets@0.1.0";
import { define as defineScript } from "open-shen:plugin/script@0.1.0";

/** Only the service instance's registrations reach the host; the others skip them. */
function registers(): boolean {
    return context().instance.tag === "service";
}

export function listen(kind: EventKind, mode: Mode = "sync"): void {
    if (registers()) {
        subscribe(kind, mode);
    }
}

export function check(kind: CheckKind): void {
    if (registers()) {
        subscribeCheck(kind);
    }
}

export function command(spec: CommandSpec): void {
    if (registers()) {
        register(spec);
    }
}

/** `name` is the base message's snake-case name, such as `private_chat_notify`. */
export function packet(name: string, direction: Direction): void {
    if (registers()) {
        subscribePacket(name, direction);
    }
}

/** Adds `ScriptLib.<name>` for scene Lua, answered by `onScriptCall`. */
export function define(name: string): void {
    if (registers()) {
        defineScript(name);
    }
}
