import type { Reply } from "open-shen:plugin/replies@0.1.0";

const waiting = new Map<bigint, (reply: Reply) => void>();

/** Settles once `on-reply` brings the answer to ticket `id`. */
export function ticket(id: bigint): Promise<Reply> {
    return new Promise((settle) => {
        waiting.set(id, settle);
    });
}

/** Hands `reply` to the promise waiting on ticket `id`; false when none waits. */
export function resolve(id: bigint, reply: Reply): boolean {
    const settle = waiting.get(id);
    if (settle === undefined) {
        return false;
    }

    waiting.delete(id);
    settle(reply);

    return true;
}
