import { reply } from "open-shen:plugin/commands@0.1.0";
import type {
    CommandCall,
    CommandOutput,
    CommandReply
} from "open-shen:plugin/commands@0.1.0";
import type { CommandStatus } from "open-shen:plugin/types@0.1.0";

export function plain(status: CommandStatus, text: string): CommandOutput {
    const span = { text, style: "plain" as const };

    return { status, lines: [{ spans: [span] }] };
}

export function line(text: string): CommandReply {
    return { tag: "output", val: plain("success", text) };
}

export function error(text: string): CommandReply {
    return { tag: "output", val: plain("error", text) };
}

async function answer(
    call: CommandCall,
    work: () => Promise<CommandOutput>
): Promise<void> {
    let output: CommandOutput;
    try {
        output = await work();
    } catch (failure) {
        output = plain("error", String(failure));
    }

    reply(call.id, output);
}

/** Answers pending now and sends `work`'s output through `commands.reply` once it settles. */
export function later(
    call: CommandCall,
    work: () => Promise<CommandOutput>
): CommandReply {
    void answer(call, work);

    return { tag: "pending" };
}
