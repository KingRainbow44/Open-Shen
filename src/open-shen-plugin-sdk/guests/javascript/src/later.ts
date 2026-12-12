import { runOp as runOpNow } from "open-shen:plugin/game@0.1.0";
import type { AdminOp, OpError } from "open-shen:plugin/game@0.1.0";
import { request as requestNow } from "open-shen:plugin/messages@0.1.0";
import type { Target } from "open-shen:plugin/messages@0.1.0";
import type { Reply } from "open-shen:plugin/replies@0.1.0";
import {
    kvCas as kvCasNow,
    kvDelete as kvDeleteNow,
    kvGet as kvGetNow,
    kvList as kvListNow,
    kvPut as kvPutNow
} from "open-shen:plugin/storage@0.1.0";
import type { KvEntry } from "open-shen:plugin/storage@0.1.0";
import type { HostError } from "open-shen:plugin/types@0.1.0";

import { ticket } from "./tickets";

/** A failed answer, its WIT error as `payload` like the errors host calls throw. */
export class ReplyError extends Error {
    constructor(readonly payload: HostError | OpError) {
        super(`the host answered ${payload.tag}`);
    }
}

type Answer<T> =
    { tag: "ok"; val: T } | { tag: "err"; val: HostError | OpError };

function unwrap<T>(answer: Answer<T>): T {
    if (answer.tag === "err") {
        throw new ReplyError(answer.val);
    }

    return answer.val;
}

function unexpected(call: string, reply: Reply): ReplyError {
    const text = `${call} was answered with ${reply.tag}`;

    return new ReplyError({ tag: "unavailable", val: text });
}

/** Runs `op` on `uid`, waiting on the router when the player is in another world. */
export async function runOp(uid: number, op: AdminOp): Promise<string[]> {
    const outcome = runOpNow(uid, op);
    if (outcome.tag === "done") {
        return outcome.val;
    }

    const reply = await ticket(outcome.val);
    if (reply.tag !== "op") {
        throw unexpected("run-op", reply);
    }

    return unwrap(reply.val);
}

/** Waits for `toPlugin`'s `on-request` answer; a `timeoutMs` of 0 waits 5 s, 30 s at most. */
export async function request(
    toPlugin: string,
    target: Target,
    channel: string,
    payload: Uint8Array,
    timeoutMs: number
): Promise<Uint8Array> {
    const reply = await ticket(
        requestNow(toPlugin, target, channel, payload, timeoutMs)
    );
    if (reply.tag !== "message") {
        throw unexpected("a request", reply);
    }

    return unwrap(reply.val);
}

export async function kvGet(key: string): Promise<KvEntry | undefined> {
    const reply = await ticket(kvGetNow(key));
    if (reply.tag !== "value") {
        throw unexpected("kv-get", reply);
    }

    return unwrap(reply.val);
}

/** Every row whose key starts with `prefix`, in key order. */
export async function kvList(prefix: string): Promise<KvEntry[]> {
    const reply = await ticket(kvListNow(prefix));
    if (reply.tag !== "entries") {
        throw unexpected("kv-list", reply);
    }

    return unwrap(reply.val);
}

async function written(call: string, id: bigint): Promise<boolean> {
    const reply = await ticket(id);
    if (reply.tag !== "written") {
        throw unexpected(call, reply);
    }

    return unwrap(reply.val);
}

/** Fails when racing writers kept beating the put to the row. */
export async function kvPut(key: string, value: Uint8Array): Promise<void> {
    if (!(await written("kv-put", kvPutNow(key, value)))) {
        throw new ReplyError({
            tag: "failed",
            val: "kv-put lost to racing writers"
        });
    }
}

export async function kvDelete(key: string): Promise<void> {
    await written("kv-delete", kvDeleteNow(key));
}

/** Writes only while the row is at `expected` (undefined: absent); false when another write won. */
export async function kvCas(
    key: string,
    expected: bigint | undefined,
    value: Uint8Array | undefined
): Promise<boolean> {
    return written("kv-cas", kvCasNow(key, expected, value));
}
