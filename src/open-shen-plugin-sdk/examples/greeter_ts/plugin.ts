import {
    command,
    error,
    later,
    line,
    listen,
    plain,
    runOp
} from "@open-shen/plugin";
import type { PluginExports } from "@open-shen/plugin/exports";
import type {
    CommandCall,
    CommandReply
} from "open-shen:plugin/commands@0.1.0";
import type { Event } from "open-shen:plugin/events@0.1.0";
import { sendSystemMessage } from "open-shen:plugin/game@0.1.0";
import type { AdminOp } from "open-shen:plugin/game@0.1.0";
import { log } from "open-shen:plugin/host@0.1.0";
import { worldGet, worldSet } from "open-shen:plugin/storage@0.1.0";

export * from "@open-shen/plugin/exports";

export type Checked = PluginExports<typeof import("./plugin")>;

/** Mora. */
const GIFT_ITEM = 202;
const GIFT_COUNT = 1000;
const GIFT: AdminOp = {
    tag: "grant-items",
    val: [{ item: GIFT_ITEM, count: GIFT_COUNT }]
};

export function init(_config: string): void {
    listen("player-logged-in", "sync");
    command({
        path: ["gift"],
        summary: "Sends another player a welcome gift",
        args: [{ name: "to", kind: "player", optional: false }],
        targetsPlayer: true
    });

    // Optional: without `event.game.monster.died` the greeter still greets and gifts.
    try {
        listen("monster-died", "sync");
        command({
            path: ["kills"],
            summary: "Shows how many monsters a player killed in their world",
            args: [],
            targetsPlayer: true
        });
    } catch (failure) {
        log("info", `no kill counting: ${String(failure)}`);
    }
}

export function onEvent(event: Event): void {
    if (event.tag === "player-logged-in") {
        welcome(event.val.uid);
    } else if (event.tag === "monster-died" && event.val.killer !== undefined) {
        countKill(event.val.killer);
    }
}

function welcome(uid: number): void {
    try {
        sendSystemMessage(uid, "Welcome back.");
    } catch (failure) {
        log("warn", `no welcome for ${uid}: ${String(failure)}`);
    }
}

/** A little-endian u32 per killer in the world's rows: this instance serves other worlds too. */
function kills(uid: number): number {
    const row = worldGet(`kills/${uid}`);
    if (row === undefined) {
        return 0;
    }

    const view = new DataView(row.buffer, row.byteOffset, row.byteLength);

    return view.getUint32(0, true);
}

function countKill(uid: number): void {
    const row = new Uint8Array(Uint32Array.BYTES_PER_ELEMENT);
    new DataView(row.buffer).setUint32(0, kills(uid) + 1, true);
    worldSet(`kills/${uid}`, row);
}

export function onCommand(call: CommandCall): CommandReply {
    if (call.path[0] === "kills") {
        const uid = call.target ?? call.caller;

        return uid === undefined
            ? error("Name a player.")
            : line(`${uid} killed ${kills(uid)} monsters.`);
    }

    const to = call.args.find((arg) => arg.value.tag === "player")?.value;
    if (to?.tag !== "player") {
        return error("Name who gets the gift.");
    }

    // The player may be in another world, so the op can answer through the router later.
    return later(call, async () => {
        await runOp(to.val, GIFT);

        return plain("success", `Sent ${to.val} the gift.`);
    });
}
