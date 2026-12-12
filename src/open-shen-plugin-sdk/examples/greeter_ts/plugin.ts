import { command, error, later, listen, plain, runOp } from "@open-shen/plugin";
import type {
    CommandCall,
    CommandReply
} from "open-shen:plugin/commands@0.1.0";
import type { Event } from "open-shen:plugin/events@0.1.0";
import { sendSystemMessage } from "open-shen:plugin/game@0.1.0";
import type { AdminOp } from "open-shen:plugin/game@0.1.0";
import { log } from "open-shen:plugin/host@0.1.0";

export * from "@open-shen/plugin/exports";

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
}

export function onEvent(event: Event): void {
    if (event.tag !== "player-logged-in") {
        return;
    }

    try {
        sendSystemMessage(event.val.uid, "Welcome back.");
    } catch (failure) {
        log("warn", `no welcome for ${event.val.uid}: ${String(failure)}`);
    }
}

export function onCommand(call: CommandCall): CommandReply {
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
